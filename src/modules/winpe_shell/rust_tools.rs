//! Pure-Rust disk usage analyzer (WizTree-style NTFS `$MFT` fast scan + `dust` fallback)
//! and 3-stage duplicate file finder (inspired by `czkawka`: size -> head+tail -> streaming SHA-256).

#[cfg(any(target_os = "windows", test))]
use crate::modules::disk_forensics::ntfs::{
    apply_ntfs_usa_fixup_with_sector, parse_mft_dir_record_with_sector, NtfsBootInfo,
};
use crate::modules::updater::sha256_file_hex;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct DirUsageItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone)]
pub struct DupGroup {
    pub size_bytes: u64,
    pub sha256_short: String,
    pub files: Vec<PathBuf>,
}

/// Scans `root` iteratively (safe against deep recursion & symlinks) and returns
/// `(total_bytes, top_n immediate children sorted by descending size)`.
pub fn scan_disk_usage_top(
    root: &Path,
    max_files: usize,
    top_n: usize,
) -> (u64, Vec<DirUsageItem>) {
    let Ok(rd) = fs::read_dir(root) else {
        return (0, Vec::new());
    };
    let mut items: Vec<DirUsageItem> = Vec::new();
    let mut visited_files = 0usize;
    let mut total_bytes = 0u64;

    for ent in rd.flatten() {
        if visited_files >= max_files {
            break;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().into_owned();
        if meta.is_file() {
            let sz = meta.len();
            visited_files += 1;
            total_bytes = total_bytes.saturating_add(sz);
            items.push(DirUsageItem {
                name,
                path,
                is_dir: false,
                size_bytes: sz,
                file_count: 1,
            });
        } else if meta.is_dir() {
            let mut dir_bytes = 0u64;
            let mut dir_files = 0usize;
            let mut stack = vec![path.clone()];
            while let Some(cur) = stack.pop() {
                if visited_files >= max_files {
                    break;
                }
                let Ok(sub) = fs::read_dir(&cur) else {
                    continue;
                };
                for child in sub.flatten() {
                    if visited_files >= max_files {
                        break;
                    }
                    let cp = child.path();
                    let Ok(cm) = fs::symlink_metadata(&cp) else {
                        continue;
                    };
                    if cm.file_type().is_symlink() {
                        continue;
                    }
                    if cm.is_dir() {
                        stack.push(cp);
                    } else if cm.is_file() {
                        dir_bytes = dir_bytes.saturating_add(cm.len());
                        dir_files += 1;
                        visited_files += 1;
                    }
                }
            }
            total_bytes = total_bytes.saturating_add(dir_bytes);
            items.push(DirUsageItem {
                name,
                path,
                is_dir: true,
                size_bytes: dir_bytes,
                file_count: dir_files,
            });
        }
    }

    items.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    items.truncate(top_n.max(1));
    (total_bytes, items)
}

/// Fast 4 KiB head + 4 KiB tail fingerprint (hashed via SHA-256; skips 99% of non-matching same-size files).
fn quick_head_tail_fp(path: &Path, size: u64) -> Option<([u8; 32], [u8; 32])> {
    let mut f = File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n1 = f.read(&mut buf).ok()?;
    if n1 == 0 {
        return None;
    }
    let mut h1 = crate::modules::updater::Sha256Hasher::new();
    h1.update(&buf[..n1]);
    let head = h1.finalize_bytes();
    let tail = if size > 4096 {
        let _ = f.seek(SeekFrom::Start(size.saturating_sub(4096)));
        let n2 = f.read(&mut buf).unwrap_or(0);
        let mut h2 = crate::modules::updater::Sha256Hasher::new();
        h2.update(&buf[..n2]);
        h2.finalize_bytes()
    } else {
        head
    };
    Some((head, tail))
}

/// 3-stage pure-Rust duplicate file finder (size -> head/tail sample -> streaming SHA-256).
/// Returns `(reclaimable_bytes, duplicate_groups)` sorted by wasted bytes descending.
pub fn find_duplicate_files(root: &Path, min_bytes: u64, max_files: usize) -> (u64, Vec<DupGroup>) {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    let mut scanned = 0usize;

    while let Some(cur) = stack.pop() {
        if scanned >= max_files {
            break;
        }
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for ent in rd.flatten() {
            if scanned >= max_files {
                break;
            }
            let p = ent.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else if m.is_file() {
                scanned += 1;
                let sz = m.len();
                if sz >= min_bytes {
                    by_size.entry(sz).or_default().push(p);
                }
            }
        }
    }

    let mut groups: Vec<DupGroup> = Vec::new();
    let mut reclaimable = 0u64;

    for (sz, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        // Stage 2: quick head+tail sample
        let mut by_fp: HashMap<([u8; 32], [u8; 32]), Vec<PathBuf>> = HashMap::new();
        for p in paths {
            if let Some(fp) = quick_head_tail_fp(&p, sz) {
                by_fp.entry(fp).or_default().push(p);
            }
        }
        // Stage 3: full SHA-256 verification on surviving candidates
        for (_, cand) in by_fp {
            if cand.len() < 2 {
                continue;
            }
            let mut by_sha: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for p in cand {
                if let Ok(hex) = sha256_file_hex(&p) {
                    by_sha.entry(hex).or_default().push(p);
                }
            }
            for (sha, files) in by_sha {
                if files.len() >= 2 {
                    reclaimable =
                        reclaimable.saturating_add(sz.saturating_mul((files.len() - 1) as u64));
                    groups.push(DupGroup {
                        size_bytes: sz,
                        sha256_short: sha.chars().take(12).collect(),
                        files,
                    });
                }
            }
        }
    }

    groups.sort_by(|a, b| {
        let wa = a.size_bytes.saturating_mul((a.files.len() - 1) as u64);
        let wb = b.size_bytes.saturating_mul((b.files.len() - 1) as u64);
        wb.cmp(&wa)
    });
    (reclaimable, groups)
}

/// Parses a single in-use, non-directory NTFS `$MFT` file record and returns `(parent_ref, name, size_bytes)`.
#[cfg(any(target_os = "windows", test))]
pub fn parse_mft_live_file_size(raw_rec: &[u8], sector_bytes: usize) -> Option<(u64, String, u64)> {
    if raw_rec.len() < 48 || &raw_rec[0..4] != b"FILE" {
        return None;
    }
    let mut owned = raw_rec.to_vec();
    if !apply_ntfs_usa_fixup_with_sector(&mut owned, sector_bytes) {
        return None;
    }
    let rec = owned.as_slice();
    let flags = u16::from_le_bytes([rec[22], rec[23]]);
    // Must be in-use (0x0001) and NOT a directory (0x0002)
    if (flags & 0x0001) == 0 || (flags & 0x0002) != 0 {
        return None;
    }
    let mut off = u16::from_le_bytes([rec[20], rec[21]]) as usize;
    let mut best_name: Option<(u8, u64, String)> = None;
    let mut data_size: u64 = 0;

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
                let mut u16s = Vec::with_capacity(fn_len);
                for j in 0..fn_len {
                    let p = body + 66 + j * 2;
                    u16s.push(u16::from_le_bytes([rec[p], rec[p + 1]]));
                }
                let name = String::from_utf16_lossy(&u16s);
                let prefer = !name.starts_with('$')
                    && best_name
                        .as_ref()
                        .map(|(old_ns, _, _)| *old_ns == 2 && ns != 2)
                        .unwrap_or(true);
                if prefer {
                    best_name = Some((ns, parent_ref, name));
                }
            }
        } else if attr_type == 0x80 && name_len == 0 {
            if non_resident == 0 && attr_len >= 20 {
                data_size = u32::from_le_bytes(rec[off + 16..off + 20].try_into().ok()?) as u64;
            } else if non_resident == 1 && attr_len >= 56 {
                data_size = u64::from_le_bytes(rec[off + 48..off + 56].try_into().ok()?);
            }
        }
        off += attr_len;
    }
    best_name.map(|(_, parent_ref, name)| (parent_ref, name, data_size))
}

/// Extracts non-resident `$DATA (0x80)` cluster runs `(lcn, cluster_count)` from `$MFT` Record 0
/// so fragmented `$MFT` volumes are scanned completely across all extents.
#[cfg(any(target_os = "windows", test))]
fn parse_mft0_data_runs(rec0: &[u8], sector_size: usize) -> Vec<(u64, u64)> {
    let mut rec = rec0.to_vec();
    if &rec[0..4] != b"FILE" || !apply_ntfs_usa_fixup_with_sector(&mut rec, sector_size) {
        return Vec::new();
    }
    let first_attr = u16::from_le_bytes([rec[20], rec[21]]) as usize;
    let mut off = first_attr;
    while off + 16 <= rec.len() {
        let attr_type = u32::from_le_bytes([rec[off], rec[off + 1], rec[off + 2], rec[off + 3]]);
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len =
            u32::from_le_bytes([rec[off + 4], rec[off + 5], rec[off + 6], rec[off + 7]]) as usize;
        if attr_len < 16 || off + attr_len > rec.len() {
            break;
        }
        let non_resident = rec[off + 8];
        let name_len = rec[off + 9];
        if attr_type == 0x80 && name_len == 0 && non_resident == 1 && attr_len >= 40 {
            let run_off = u16::from_le_bytes([rec[off + 32], rec[off + 33]]) as usize;
            if run_off < attr_len {
                let runs_slice = &rec[off + run_off..off + attr_len];
                let mut out = Vec::new();
                let mut cur_lcn: i64 = 0;
                let mut pos = 0usize;
                while pos < runs_slice.len() {
                    let hdr = runs_slice[pos];
                    if hdr == 0 {
                        break;
                    }
                    let len_sz = (hdr & 0x0F) as usize;
                    let off_sz = (hdr >> 4) as usize;
                    pos += 1;
                    if len_sz == 0
                        || len_sz > 8
                        || off_sz > 8
                        || pos + len_sz + off_sz > runs_slice.len()
                    {
                        break;
                    }
                    let mut clus_len = 0u64;
                    for b in 0..len_sz {
                        clus_len |= (runs_slice[pos + b] as u64) << (b * 8);
                    }
                    pos += len_sz;
                    if off_sz > 0 {
                        let mut rel: i64 = 0;
                        for b in 0..off_sz {
                            rel |= (runs_slice[pos + b] as i64) << (b * 8);
                        }
                        if (runs_slice[pos + off_sz - 1] & 0x80) != 0 && off_sz < 8 {
                            rel |= !0i64 << (off_sz * 8);
                        }
                        cur_lcn = cur_lcn.saturating_add(rel);
                        if cur_lcn > 0 && clus_len > 0 {
                            out.push((cur_lcn as u64, clus_len));
                        }
                    }
                    pos += off_sz;
                }
                return out;
            }
        }
        off += attr_len;
    }
    Vec::new()
}

/// WizTree-style pure-Rust NTFS `$MFT` fast disk usage scanner (reads ALL fragmented `$MFT` extents
/// via Record 0's `$DATA` runlist in 1 MiB bursts). Works on live Windows volumes (`\\.\C:`) and raw `.img`.
#[cfg(any(target_os = "windows", test))]
pub fn scan_ntfs_mft_usage_top(
    volume_path: &Path,
    max_records: usize,
    top_n: usize,
) -> Result<(u64, Vec<DirUsageItem>), String> {
    let mut f = File::open(volume_path).map_err(|e| format!("Không mở được volume NTFS: {e}"))?;
    let mut vbr = [0u8; 512];
    f.read_exact(&mut vbr)
        .map_err(|e| format!("Không đọc được VBR NTFS: {e}"))?;
    let boot = NtfsBootInfo::parse(&vbr)?;
    let rec_sz = boot.mft_record_size;
    let sec_sz = boot.bytes_per_sector as usize;
    let mft_offset = boot.mft_lcn.saturating_mul(boot.cluster_size);

    f.seek(SeekFrom::Start(mft_offset))
        .map_err(|e| format!("Không tìm tới $MFT: {e}"))?;

    // Read Record 0 to discover all fragmented `$MFT` data runs (falls back to single contiguous run on synthetic images)
    let mut rec0 = vec![0u8; rec_sz];
    let runs: Vec<(u64, u64)> = if f.read_exact(&mut rec0).is_ok() {
        let parsed = parse_mft0_data_runs(&rec0, sec_sz);
        if parsed.is_empty() {
            vec![(
                boot.mft_lcn,
                (max_records as u64 * rec_sz as u64)
                    .div_ceil(boot.cluster_size)
                    .max(1),
            )]
        } else {
            parsed
        }
    } else {
        vec![(
            boot.mft_lcn,
            (max_records as u64 * rec_sz as u64)
                .div_ceil(boot.cluster_size)
                .max(1),
        )]
    };

    let mut dirs: HashMap<u64, (u64, String)> = HashMap::new();
    let mut files: Vec<(u64, String, u64)> = Vec::new();
    let recs_per_chunk = (1024 * 1024 / rec_sz).max(1);
    let mut buf = vec![0u8; recs_per_chunk * rec_sz];
    let mut rec_id: u64 = 0;

    'extents: for (run_lcn, run_clusters) in runs {
        let mut ext_off = run_lcn.saturating_mul(boot.cluster_size);
        let mut ext_remain = run_clusters.saturating_mul(boot.cluster_size);
        while ext_remain >= rec_sz as u64 && (rec_id as usize) < max_records {
            if f.seek(SeekFrom::Start(ext_off)).is_err() {
                break;
            }
            let want = (ext_remain as usize).min(buf.len());
            let mut filled = 0usize;
            while filled < want {
                match f.read(&mut buf[filled..want]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(_) => break,
                }
            }
            let n_recs = filled / rec_sz;
            if n_recs == 0 {
                break;
            }
            let mut any_file_sig = false;
            for i in 0..n_recs {
                if (rec_id as usize) >= max_records {
                    break 'extents;
                }
                let slice = &buf[i * rec_sz..(i + 1) * rec_sz];
                if &slice[0..4] == b"FILE" {
                    any_file_sig = true;
                    if let Some((p_ref, name)) = parse_mft_dir_record_with_sector(slice, sec_sz) {
                        dirs.insert(rec_id, (p_ref, name));
                    } else if let Some(file_info) = parse_mft_live_file_size(slice, sec_sz) {
                        files.push(file_info);
                    }
                }
                rec_id += 1;
            }
            ext_off = ext_off.saturating_add((n_recs * rec_sz) as u64);
            ext_remain = ext_remain.saturating_sub((n_recs * rec_sz) as u64);
            if !any_file_sig {
                break;
            }
        }
    }

    // Aggregate every live file into its top-level entry directly under NTFS root (record 5)
    let mut agg: HashMap<(bool, String), (u64, usize)> = HashMap::new();
    let mut total_bytes = 0u64;
    for (parent_ref, fname, sz) in files {
        total_bytes = total_bytes.saturating_add(sz);
        if parent_ref == 5 {
            let e = agg.entry((false, fname)).or_insert((0, 0));
            e.0 = e.0.saturating_add(sz);
            e.1 += 1;
            continue;
        }
        let mut cur = parent_ref;
        let mut top_dir: Option<String> = None;
        for _ in 0..32 {
            if let Some((p, name)) = dirs.get(&cur) {
                if *p == 5 || *p == cur {
                    top_dir = Some(name.clone());
                    break;
                }
                cur = *p;
            } else {
                break;
            }
        }
        let key = match top_dir {
            Some(d) => (true, d),
            None => (true, "(Khác / Hệ thống)".to_string()),
        };
        let e = agg.entry(key).or_insert((0, 0));
        e.0 = e.0.saturating_add(sz);
        e.1 += 1;
    }

    let vp_str = volume_path.to_string_lossy();
    let vol_prefix = if vp_str.len() >= 6 && vp_str.starts_with(r"\\.\") {
        let ch = vp_str.as_bytes()[4] as char;
        if ch.is_ascii_alphabetic() {
            format!("{}:\\", ch.to_ascii_uppercase())
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let mut items: Vec<DirUsageItem> = agg
        .into_iter()
        .map(|((is_dir, name), (size_bytes, file_count))| DirUsageItem {
            path: if vol_prefix.is_empty() {
                PathBuf::from(&name)
            } else {
                PathBuf::from(format!("{vol_prefix}{name}"))
            },
            name,
            is_dir,
            size_bytes,
            file_count,
        })
        .collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    items.truncate(top_n.max(1));
    Ok((total_bytes, items))
}

/// Smart cross-platform disk usage scanner: uses instant NTFS `$MFT` scan (WizTree-style) on
/// Windows drive roots (`C:\`, `D:\`) when elevated, and falls back to `dust`-style walk everywhere else.
pub fn scan_disk_usage_smart(
    root: &Path,
    max_files: usize,
    top_n: usize,
) -> (u64, Vec<DirUsageItem>, &'static str) {
    #[cfg(target_os = "windows")]
    {
        let s = root.to_string_lossy();
        let bytes = s.as_bytes();
        let is_drive_root = bytes.len() >= 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && s[2..].trim_matches(['\\', '/']).is_empty();
        if is_drive_root {
            let drv = (bytes[0] as char).to_ascii_uppercase();
            let vol = PathBuf::from(format!("\\\\.\\{drv}:"));
            if let Ok((total, items)) = scan_ntfs_mft_usage_top(&vol, 300_000, top_n) {
                if !items.is_empty() {
                    return (total, items, "NTFS $MFT Siêu tốc (WizTree)");
                }
            }
        }
    }
    let (total, items) = scan_disk_usage_top(root, max_files, top_n);
    (total, items, "Quét thư mục (Rust dust)")
}

/// Formats bytes into human-readable B / KB / MB / GB string.
pub fn fmt_bytes_short(b: u64) -> String {
    if b >= 1_073_741_824 {
        format!("{:.2} GB", b as f64 / 1_073_741_824.0)
    } else if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn dust_usage_and_czkawka_duplicates_work_accurately() {
        let tmp = std::env::temp_dir().join(format!("khc_rust_tools_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let sub_a = tmp.join("BigDir");
        let sub_b = tmp.join("SmallDir");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();

        let dup_payload = vec![0xABu8; 4096];
        let diff_payload = vec![0xCDu8; 4096];
        fs::write(sub_a.join("photo1.jpg"), &dup_payload).unwrap();
        fs::write(sub_a.join("unique.bin"), &diff_payload).unwrap();
        fs::write(sub_b.join("photo1_copy.jpg"), &dup_payload).unwrap();
        fs::write(tmp.join("tiny.txt"), b"hi").unwrap();

        let (total, top) = scan_disk_usage_top(&tmp, 1000, 10);
        assert_eq!(total, 4096 * 3 + 2);
        assert_eq!(top[0].name, "BigDir");
        assert_eq!(top[0].size_bytes, 4096 * 2);

        let (reclaim, groups) = find_duplicate_files(&tmp, 1024, 1000);
        assert_eq!(reclaim, 4096);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(fmt_bytes_short(2_097_152), "2.0 MB");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ntfs_mft_wiztree_fast_usage_scanner_aggregates_top_dirs() {
        let tmp = std::env::temp_dir().join(format!("khc_mft_wiz_{}.img", std::process::id()));
        // Build a synthetic NTFS image: sector 0 VBR, cluster 1 (offset 4096) = $MFT with 34 records (1024B each)
        let mut img = vec![0u8; 4096 + 34 * 1024];
        img[3..11].copy_from_slice(b"NTFS    ");
        img[11..13].copy_from_slice(&512u16.to_le_bytes()); // bytes/sector
        img[13] = 8; // sectors/cluster = 4096B
        img[48..56].copy_from_slice(&1u64.to_le_bytes()); // MFT cluster = 1
        img[64] = (-10i8) as u8; // 2^10 = 1024B MFT record

        let make_rec = |buf: &mut [u8], is_dir: bool, parent: u64, name: &str, data_sz: u64| {
            buf[0..4].copy_from_slice(b"FILE");
            buf[4..6].copy_from_slice(&48u16.to_le_bytes()); // USA offset
            buf[6..8].copy_from_slice(&3u16.to_le_bytes()); // USA count (seq + 2 sectors)
            buf[20..22].copy_from_slice(&56u16.to_le_bytes()); // first attr offset
            buf[22..24].copy_from_slice(&(if is_dir { 3u16 } else { 1u16 }).to_le_bytes());
            buf[48..50].copy_from_slice(&1u16.to_le_bytes()); // USA seq
            buf[510..512].copy_from_slice(&1u16.to_le_bytes());
            buf[1022..1024].copy_from_slice(&1u16.to_le_bytes());

            // 0x30 $FILE_NAME resident attribute at offset 56
            let u16_name: Vec<u16> = name.encode_utf16().collect();
            let fn_body_len = 66 + u16_name.len() * 2;
            let attr30_len = ((24 + fn_body_len) + 7) & !7;
            let o = 56usize;
            buf[o..o + 4].copy_from_slice(&0x30u32.to_le_bytes());
            buf[o + 4..o + 8].copy_from_slice(&(attr30_len as u32).to_le_bytes());
            buf[o + 8] = 0; // resident
            buf[o + 20..o + 22].copy_from_slice(&24u16.to_le_bytes());
            let b = o + 24;
            buf[b..b + 6].copy_from_slice(&parent.to_le_bytes()[0..6]);
            buf[b + 64] = u16_name.len() as u8;
            buf[b + 65] = 1; // Win32 namespace
            for (i, ch) in u16_name.iter().enumerate() {
                buf[b + 66 + i * 2..b + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
            }

            let mut next = o + attr30_len;
            if !is_dir {
                // 0x80 $DATA non-resident attribute (64 bytes)
                buf[next..next + 4].copy_from_slice(&0x80u32.to_le_bytes());
                buf[next + 4..next + 8].copy_from_slice(&64u32.to_le_bytes());
                buf[next + 8] = 1; // non-resident
                buf[next + 48..next + 56].copy_from_slice(&data_sz.to_le_bytes());
                next += 64;
            }
            buf[next..next + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        };

        let mft_base = 4096usize;
        // Record 30: Dir "Users" under root (5)
        make_rec(
            &mut img[mft_base + 30 * 1024..mft_base + 31 * 1024],
            true,
            5,
            "Users",
            0,
        );
        // Record 31: File "video.mp4" (10 MiB) under Users (30)
        make_rec(
            &mut img[mft_base + 31 * 1024..mft_base + 32 * 1024],
            false,
            30,
            "video.mp4",
            10 * 1024 * 1024,
        );
        // Record 32: Dir "Games" under root (5)
        make_rec(
            &mut img[mft_base + 32 * 1024..mft_base + 33 * 1024],
            true,
            5,
            "Games",
            0,
        );
        // Record 33: File "pak.bin" (25 MiB) under Games (32)
        make_rec(
            &mut img[mft_base + 33 * 1024..mft_base + 34 * 1024],
            false,
            32,
            "pak.bin",
            25 * 1024 * 1024,
        );

        fs::write(&tmp, &img).unwrap();
        let (total, top) = scan_ntfs_mft_usage_top(&tmp, 100, 10).unwrap();
        assert_eq!(total, 35 * 1024 * 1024);
        assert_eq!(top[0].name, "Games");
        assert_eq!(top[0].size_bytes, 25 * 1024 * 1024);
        assert_eq!(top[1].name, "Users");
        assert_eq!(top[1].size_bytes, 10 * 1024 * 1024);
        let _ = fs::remove_file(&tmp);
    }
}
