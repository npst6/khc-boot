use super::SharedForensics;
use crate::modules::platform::lock_mut;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Deleted file recovered from NTFS $MFT (preserves original UTF-16 filename & parent folder reference).
#[derive(Debug, Clone)]
pub struct MftDeletedEntry {
    pub record_id: u64,
    pub parent_ref: u64,
    pub name: String,
    pub size_bytes: u64,
    pub resident_data: Option<Vec<u8>>,
    pub data_runs: Vec<(i64, u64)>,
    pub saved_path: Option<PathBuf>,
}

/// Reconstruct original folder path (e.g. `Users/Admin/Desktop/file.pdf`) from NTFS MFT parent references.
/// Cycle-safe (caps at 16 levels and stops at NTFS root record #5).
pub fn resolve_mft_relative_path(
    parent_ref: u64,
    filename: &str,
    dir_map: &std::collections::HashMap<u64, (u64, String)>,
) -> String {
    let mut parts = vec![filename.to_string()];
    let mut cur = parent_ref;
    let mut visited = std::collections::HashSet::new();
    for _ in 0..16 {
        if cur == 5 || cur == 0 || !visited.insert(cur) {
            break;
        }
        let Some((next_parent, dir_name)) = dir_map.get(&cur) else {
            break;
        };
        parts.push(dir_name.clone());
        cur = *next_parent;
    }
    parts.reverse();
    parts.join("/")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtfsBootInfo {
    pub bytes_per_sector: u64,
    pub sectors_per_cluster: u64,
    pub cluster_size: u64,
    pub mft_lcn: u64,
    pub mft_record_size: usize,
}

impl NtfsBootInfo {
    pub fn parse(sector0: &[u8]) -> Result<Self, String> {
        if sector0.len() < 84 || &sector0[3..11] != b"NTFS    " {
            return Err(
                "Không phải phân vùng NTFS hợp lệ (thiếu chữ ký OEM 'NTFS    ').".to_string(),
            );
        }
        let bytes_per_sector = u16::from_le_bytes([sector0[11], sector0[12]]) as u64;
        let sectors_per_cluster = sector0[13] as u64;
        if bytes_per_sector == 0 || sectors_per_cluster == 0 {
            return Err("Thông số sector/cluster NTFS không hợp lệ.".to_string());
        }
        let mft_lcn = u64::from_le_bytes(sector0[48..56].try_into().unwrap_or([0; 8]));
        let raw_rec = sector0[64] as i8;
        let cluster_size = bytes_per_sector.saturating_mul(sectors_per_cluster);
        let mft_record_size = if raw_rec < 0 {
            let shift = raw_rec.unsigned_abs() as u32;
            if shift >= 32 {
                return Err(format!("Kích thước bản ghi $MFT bất thường (2^{shift})"));
            }
            1usize << shift
        } else {
            (raw_rec as usize).saturating_mul(cluster_size as usize)
        };
        if !(512..=8192).contains(&mft_record_size) {
            return Err(format!(
                "Kích thước bản ghi $MFT bất thường: {mft_record_size} bytes"
            ));
        }
        Ok(Self {
            bytes_per_sector,
            sectors_per_cluster,
            cluster_size,
            mft_lcn,
            mft_record_size,
        })
    }
}

/// Decodes NTFS non-resident $DATA runlist into `(lcn_start, cluster_count)` pairs (skips sparse runs).
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn decode_ntfs_runlist(runlist: &[u8]) -> Vec<(i64, u64)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut prev_lcn: i64 = 0;
    while i < runlist.len() {
        let header = runlist[i];
        if header == 0 {
            break;
        }
        let len_sz = (header & 0x0F) as usize;
        let off_sz = ((header >> 4) & 0x0F) as usize;
        i += 1;
        if len_sz == 0 || len_sz > 8 || off_sz > 8 || i + len_sz + off_sz > runlist.len() {
            break;
        }
        let mut count: u64 = 0;
        for b in 0..len_sz {
            count |= (runlist[i + b] as u64) << (8 * b);
        }
        i += len_sz;
        if off_sz == 0 {
            continue;
        }
        let mut rel: i64 = 0;
        for b in 0..off_sz {
            rel |= (runlist[i + b] as i64) << (8 * b);
        }
        if off_sz < 8 && (runlist[i + off_sz - 1] & 0x80) != 0 {
            rel |= !0i64 << (8 * off_sz);
        }
        i += off_sz;
        prev_lcn = prev_lcn.saturating_add(rel);
        if prev_lcn > 0 && count > 0 {
            out.push((prev_lcn, count));
        }
    }
    out
}

/// Applies NTFS Update Sequence Array (USA) fixups to a mutable $MFT record copy so the last 2
/// bytes of every sector (512B or 4096B on 4Kn volumes, AUD-05) are restored before attribute parsing.
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn apply_ntfs_usa_fixup(rec: &mut [u8]) -> bool {
    apply_ntfs_usa_fixup_with_sector(rec, 512)
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn apply_ntfs_usa_fixup_with_sector(rec: &mut [u8], sector_bytes: usize) -> bool {
    if rec.len() < 48 || &rec[0..4] != b"FILE" {
        return false;
    }
    let step = if sector_bytes >= 512 && sector_bytes.is_power_of_two() {
        sector_bytes
    } else {
        512
    };
    let usa_off = u16::from_le_bytes([rec[4], rec[5]]) as usize;
    let usa_cnt = u16::from_le_bytes([rec[6], rec[7]]) as usize;
    if usa_cnt < 2 || usa_off < 42 || usa_off + usa_cnt * 2 > rec.len() {
        return true; // synthetic or unfixup'd record: proceed safely
    }
    let usn = [rec[usa_off], rec[usa_off + 1]];
    for s in 1..usa_cnt {
        let sector_end = s * step - 2;
        if sector_end + 2 > rec.len() {
            break;
        }
        if rec[sector_end] != usn[0] || rec[sector_end + 1] != usn[1] {
            return false; // torn write / corrupt sector
        }
        rec[sector_end] = rec[usa_off + s * 2];
        rec[sector_end + 1] = rec[usa_off + s * 2 + 1];
    }
    true
}

/// Parses a single NTFS $MFT directory record (`flags & 0x0002 != 0`) and returns `(parent_ref, dir_name)`.
pub fn parse_mft_dir_record_with_sector(
    raw_rec: &[u8],
    sector_bytes: usize,
) -> Option<(u64, String)> {
    if raw_rec.len() < 48 || &raw_rec[0..4] != b"FILE" {
        return None;
    }
    let mut rec_owned = raw_rec.to_vec();
    if !apply_ntfs_usa_fixup_with_sector(&mut rec_owned, sector_bytes) {
        return None;
    }
    let rec = rec_owned.as_slice();
    let flags = u16::from_le_bytes([rec[22], rec[23]]);
    if (flags & 0x0002) == 0 {
        return None;
    }
    let mut off = u16::from_le_bytes([rec[20], rec[21]]) as usize;
    let mut best_name: Option<(u8, u64, String)> = None;
    while off + 16 <= rec.len() {
        let attr_type = u32::from_le_bytes(rec[off..off + 4].try_into().ok()?);
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len = u32::from_le_bytes(rec[off + 4..off + 8].try_into().ok()?) as usize;
        if attr_len < 16 || off + attr_len > rec.len() {
            break;
        }
        let non_resident = rec[off + 8];
        if attr_type == 0x30 && non_resident == 0 && attr_len >= 22 {
            let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
            let body = off + val_off;
            let fn_len = if body + 66 <= off + attr_len {
                rec[body + 64] as usize
            } else {
                0
            };
            if fn_len > 0 && body + 66 + fn_len * 2 <= off + attr_len {
                let parent_ref = u64::from_le_bytes([
                    rec[body],
                    rec[body + 1],
                    rec[body + 2],
                    rec[body + 3],
                    rec[body + 4],
                    rec[body + 5],
                    0,
                    0,
                ]);
                let ns = rec[body + 65];
                let mut utf16 = Vec::with_capacity(fn_len);
                for j in 0..fn_len {
                    let p = body + 66 + j * 2;
                    utf16.push(u16::from_le_bytes([rec[p], rec[p + 1]]));
                }
                let name = String::from_utf16_lossy(&utf16);
                let prefer = !name.starts_with('$')
                    && best_name
                        .as_ref()
                        .map(|(old_ns, _, _)| *old_ns == 2 && ns != 2)
                        .unwrap_or(true);
                if prefer {
                    best_name = Some((ns, parent_ref, name));
                }
            }
        }
        off += attr_len;
    }
    best_name.map(|(_, parent_ref, name)| (parent_ref, name))
}

/// Converts a resolved NTFS relative path (`Docs/Sub/report.docx`) into a safe output path under `dest_dir`
/// while preserving the reconstructed directory hierarchy and preventing path traversal (`..`).
pub fn safe_mft_output_path(dest_dir: &Path, record_id: u64, rel_path: &str) -> PathBuf {
    let mut parts: Vec<String> = rel_path
        .split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .map(|seg| {
            seg.chars()
                .map(|c| if ":*?\"<>|".contains(c) { '_' } else { c })
                .collect::<String>()
        })
        .collect();
    let file_name = parts.pop().unwrap_or_else(|| "recovered.bin".to_string());
    let mut out = dest_dir.to_path_buf();
    for dir in parts {
        out.push(dir);
    }
    out.push(format!("{record_id}_{file_name}"));
    out
}

/// Parses a single NTFS $MFT record and returns `Some(MftDeletedEntry)` if it is a deleted regular file.
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn parse_mft_deleted_record(raw_rec: &[u8], record_id: u64) -> Option<MftDeletedEntry> {
    parse_mft_deleted_record_with_sector(raw_rec, record_id, 512)
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn parse_mft_deleted_record_with_sector(
    raw_rec: &[u8],
    record_id: u64,
    sector_bytes: usize,
) -> Option<MftDeletedEntry> {
    parse_mft_file_record(raw_rec, record_id, sector_bytes, false).map(|(entry, _)| entry)
}

/// Unified NTFS `$MFT` file-record parser (handles USA fixup, `0x30` filename, and `0x80` resident
/// or non-resident data runs). When `include_active` is true, returns both active and deleted files
/// along with `is_deleted`.
#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn parse_mft_file_record(
    raw_rec: &[u8],
    record_id: u64,
    sector_bytes: usize,
    include_active: bool,
) -> Option<(MftDeletedEntry, bool)> {
    if raw_rec.len() < 48 || &raw_rec[0..4] != b"FILE" {
        return None;
    }
    let mut rec_owned = raw_rec.to_vec();
    if !apply_ntfs_usa_fixup_with_sector(&mut rec_owned, sector_bytes) {
        return None;
    }
    let rec = rec_owned.as_slice();
    let flags = u16::from_le_bytes([rec[22], rec[23]]);
    if (flags & 0x0002) != 0 {
        return None;
    }
    let is_deleted = (flags & 0x0001) == 0;
    if !include_active && !is_deleted {
        return None;
    }
    let mut off = u16::from_le_bytes([rec[20], rec[21]]) as usize;
    let mut best_name: Option<(u8, u64, String)> = None;
    let mut size_bytes: u64 = 0;
    let mut resident_data: Option<Vec<u8>> = None;
    let mut data_runs: Vec<(i64, u64)> = Vec::new();

    while off + 16 <= rec.len() {
        let attr_type = u32::from_le_bytes(rec[off..off + 4].try_into().ok()?);
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len = u32::from_le_bytes(rec[off + 4..off + 8].try_into().ok()?) as usize;
        if attr_len < 16 || off + attr_len > rec.len() {
            break;
        }
        let non_resident = rec[off + 8];
        let name_len = rec[off + 9];

        if attr_type == 0x30 && non_resident == 0 && attr_len >= 22 && off + 22 <= rec.len() {
            let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
            let body = off + val_off;
            if body + 66 <= off + attr_len {
                let parent_ref = u64::from_le_bytes([
                    rec[body],
                    rec[body + 1],
                    rec[body + 2],
                    rec[body + 3],
                    rec[body + 4],
                    rec[body + 5],
                    0,
                    0,
                ]);
                let fn_len = rec[body + 64] as usize;
                let ns = rec[body + 65];
                let str_end = body + 66 + fn_len * 2;
                if fn_len > 0 && str_end <= off + attr_len {
                    let mut utf16 = Vec::with_capacity(fn_len);
                    for j in 0..fn_len {
                        let p = body + 66 + j * 2;
                        utf16.push(u16::from_le_bytes([rec[p], rec[p + 1]]));
                    }
                    let name = String::from_utf16_lossy(&utf16);
                    if !name.starts_with('$') {
                        let prefer = best_name
                            .as_ref()
                            .map(|(old_ns, _, _)| *old_ns == 2 && ns != 2)
                            .unwrap_or(true);
                        if prefer {
                            best_name = Some((ns, parent_ref, name));
                        }
                    }
                }
            }
        } else if attr_type == 0x80 && name_len == 0 {
            if non_resident == 0 && attr_len >= 22 && off + 24 <= rec.len() {
                let val_len = u32::from_le_bytes(rec[off + 16..off + 20].try_into().ok()?) as usize;
                let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
                if off + val_off + val_len <= off + attr_len {
                    size_bytes = val_len as u64;
                    resident_data = Some(rec[off + val_off..off + val_off + val_len].to_vec());
                }
            } else if non_resident != 0 && attr_len >= 56 && off + 56 <= rec.len() {
                let run_off = u16::from_le_bytes([rec[off + 32], rec[off + 33]]) as usize;
                size_bytes = u64::from_le_bytes(rec[off + 48..off + 56].try_into().ok()?);
                if off + run_off < off + attr_len {
                    data_runs = decode_ntfs_runlist(&rec[off + run_off..off + attr_len]);
                }
            }
        }
        off += attr_len;
    }

    let (_, parent_ref, name) = best_name?;
    if (!include_active && size_bytes == 0) || (resident_data.is_none() && data_runs.is_empty()) {
        return None;
    }
    Some((
        MftDeletedEntry {
            record_id,
            parent_ref,
            name,
            size_bytes,
            resident_data,
            data_runs,
            saved_path: None,
        },
        is_deleted,
    ))
}

/// Formats up to the first 256 bytes of a recovered file as clean UTF-8 text (if mostly printable)
/// or compact Hex + ASCII preview so technicians can verify file integrity before extraction.
pub fn preview_bytes_text_or_hex(data: &[u8]) -> String {
    if data.is_empty() {
        return "(Không có dữ liệu xem trước — tệp non-resident hoặc rỗng)".to_string();
    }
    let slice = &data[..data.len().min(256)];
    if let Ok(text) = std::str::from_utf8(slice) {
        let printable = text
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
            .count();
        if printable * 10 >= text.chars().count().max(1) * 8 {
            return format!("[TEXT PREVIEW]\n{text}");
        }
    }
    let hex: Vec<String> = slice.iter().take(64).map(|b| format!("{b:02X}")).collect();
    format!("[HEX PREVIEW {}B]\n{}", slice.len(), hex.join(" "))
}

/// Exports an NTFS `$MFT` scan result list to a standard RFC-4180 CSV file for customer reporting or filtering.
pub fn export_mft_list_csv(entries: &[MftDeletedEntry], out_path: &Path) -> Result<usize, String> {
    if entries.is_empty() {
        return Err("Chưa có kết quả quét $MFT nào để xuất CSV.".to_string());
    }
    out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(fs::create_dir_all)
        .transpose()
        .map_err(crate::modules::platform::fmt_err)?;
    let mut csv = String::from("record_id,parent_ref,size_bytes,relative_path,saved_path\n");
    for e in entries {
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let saved = e
            .saved_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            e.record_id,
            e.parent_ref,
            e.size_bytes,
            esc(&e.name),
            esc(&saved)
        ));
    }
    fs::write(out_path, csv).map_err(crate::modules::platform::fmt_err)?;
    Ok(entries.len())
}

/// Returns `true` if a recovered NTFS filename/path matches a comma/semicolon-separated filter
/// (e.g., `".docx, .xlsx, hoadon"`). An empty filter matches everything.
pub fn matches_mft_filter(rel_path: &str, filter: &str) -> bool {
    let trimmed = filter.trim();
    if trimmed.is_empty() {
        return true;
    }
    let hay = rel_path.to_ascii_lowercase();
    trimmed
        .split([',', ';'])
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .any(|needle| hay.contains(&needle))
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn run_ntfs_mft_undelete(
    vol_path: &str,
    dest_dir: &Path,
    max_records: usize,
    filter: &str,
    dry_run: bool,
    cancel: &AtomicBool,
    shared: &Arc<Mutex<SharedForensics>>,
) -> String {
    let mut f = match File::open(vol_path) {
        Ok(file) => file,
        Err(e) => {
            return format!(
                "Không mở được phân vùng NTFS {vol_path} (cần quyền Administrator/root): {e}"
            )
        }
    };
    let mut boot = [0u8; 512];
    if let Err(e) = f.read_exact(&mut boot) {
        return format!("Không đọc được Boot Sector NTFS: {e}");
    }
    let info = match NtfsBootInfo::parse(&boot) {
        Ok(i) => i,
        Err(e) => return e,
    };
    let mft_offset = info.mft_lcn.saturating_mul(info.cluster_size);
    if let Err(e) = f.seek(SeekFrom::Start(mft_offset)) {
        return format!("Không nhảy được tới $MFT (offset {mft_offset}): {e}");
    }
    let _ = fs::create_dir_all(dest_dir);

    let mut rec_buf = vec![0u8; info.mft_record_size];
    let mut dir_map: std::collections::HashMap<u64, (u64, String)> =
        std::collections::HashMap::new();
    // Pass 1: Build directory tree map from MFT directory records so recovered files keep original folders.
    for idx in 0..max_records {
        if cancel.load(Ordering::Relaxed) {
            return format!("Đã dừng quét cây thư mục $MFT sau {idx} bản ghi.");
        }
        let rec_off = mft_offset + (idx as u64) * (info.mft_record_size as u64);
        if f.seek(SeekFrom::Start(rec_off)).is_err() || f.read_exact(&mut rec_buf).is_err() {
            break;
        }
        if let Some(dir_info) =
            parse_mft_dir_record_with_sector(&rec_buf, info.bytes_per_sector as usize)
        {
            dir_map.insert(idx as u64, dir_info);
        }
    }

    let mut recovered = 0usize;
    let max_single_recover: u64 = 64 * 1024 * 1024;

    // Pass 2: Recover deleted regular files into their reconstructed folder hierarchy.
    for idx in 0..max_records {
        if cancel.load(Ordering::Relaxed) {
            return format!("Đã dừng quét $MFT sau {idx} bản ghi — cứu được {recovered} tệp.");
        }
        let rec_off = mft_offset + (idx as u64) * (info.mft_record_size as u64);
        if f.seek(SeekFrom::Start(rec_off)).is_err() || f.read_exact(&mut rec_buf).is_err() {
            break;
        }
        if let Some(mut entry) = parse_mft_deleted_record_with_sector(
            &rec_buf,
            idx as u64,
            info.bytes_per_sector as usize,
        ) {
            let rel = resolve_mft_relative_path(entry.parent_ref, &entry.name, &dir_map);
            if !matches_mft_filter(&rel, filter) {
                continue;
            }
            entry.name = rel.clone();
            if dry_run {
                entry.resident_data = None;
                entry.data_runs.clear();
                recovered += 1;
                let mut g = lock_mut(shared);
                if g.mft_recovered.len() < 500 {
                    g.mft_recovered.push(entry);
                }
                continue;
            }
            let out_path = safe_mft_output_path(dest_dir, entry.record_id, &rel);
            if let Some(parent) = out_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let ok = if let Some(ref data) = entry.resident_data {
                fs::write(&out_path, data).is_ok()
            } else if entry.size_bytes <= max_single_recover {
                recover_non_resident_runs(
                    &mut f,
                    &info,
                    &entry.data_runs,
                    entry.size_bytes,
                    &out_path,
                )
            } else {
                false
            };
            if ok {
                entry.saved_path = Some(out_path);
                entry.resident_data = None;
                entry.data_runs.clear();
                recovered += 1;
                {
                    let mut g = lock_mut(shared);
                    if g.mft_recovered.len() < 500 {
                        g.mft_recovered.push(entry);
                    }
                }
            }
        }
        if idx % 256 == 0 {
            {
                let mut g = lock_mut(shared);
                g.progress_pct = ((idx as f32) / (max_records as f32) * 100.0).min(100.0);
                g.status = format!(
                    "Quét $MFT: {idx}/{max_records} bản ghi · Đã cứu {recovered} tệp còn nguyên tên gốc..."
                );
            }
        }
    }
    if dry_run {
        format!(
            "QUÉT THỬ $MFT (chỉ đọc · 0 ghi ổ): Tìm thấy {recovered} tệp đã xóa khớp bộ lọc (hiển thị tối đa 500)."
        )
    } else {
        format!(
            "HOÀN TẤT QUÉT $MFT (chỉ đọc): Đã khôi phục {recovered} tệp còn nguyên cây thư mục gốc vào {}",
            dest_dir.display()
        )
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn recover_non_resident_runs(
    vol: &mut File,
    info: &NtfsBootInfo,
    runs: &[(i64, u64)],
    real_size: u64,
    out_path: &Path,
) -> bool {
    let Ok(mut dst) = File::create(out_path) else {
        return false;
    };
    let mut remaining = real_size;
    let mut chunk = vec![0u8; 256 * 1024];
    for &(lcn, clusters) in runs {
        if remaining == 0 {
            break;
        }
        let start = (lcn as u64).saturating_mul(info.cluster_size);
        let run_bytes = clusters.saturating_mul(info.cluster_size).min(remaining);
        if vol.seek(SeekFrom::Start(start)).is_err() {
            return false;
        }
        let mut left = run_bytes;
        while left > 0 {
            let n = (left as usize).min(chunk.len());
            if vol.read_exact(&mut chunk[..n]).is_err() {
                return false;
            }
            if dst.write_all(&chunk[..n]).is_err() {
                return false;
            }
            left -= n as u64;
            remaining -= n as u64;
        }
    }
    true
}
