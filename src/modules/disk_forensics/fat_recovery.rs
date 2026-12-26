use crate::modules::partition_pro::is_4k_aligned;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;

/// A deleted file entry discovered in a FAT32 or exFAT volume (read-only).
#[derive(Debug, Clone)]
pub struct FatDeletedEntry {
    pub fs_kind: &'static str,
    pub name: String,
    pub size_bytes: u64,
    pub first_cluster: u32,
    pub data_offset: u64,
    pub saved_path: Option<PathBuf>,
}

/// A filesystem or partition-table signature found during lost-partition scanning.
#[derive(Debug, Clone)]
pub struct FoundPartition {
    pub fs_kind: &'static str,
    pub lba_start: u64,
    pub size_gb: f64,
    pub note: String,
}

fn format_fat_83_name(raw: &[u8]) -> String {
    let mut base = String::new();
    for (idx, &b) in raw[0..8].iter().enumerate() {
        let ch = if idx == 0 && b == 0xE5 {
            '_'
        } else if (0x20..=0x7E).contains(&b) {
            b as char
        } else {
            '_'
        };
        base.push(ch);
    }
    let base = base.trim_end().to_string();
    let mut ext = String::new();
    for &b in &raw[8..11] {
        if (0x20..=0x7E).contains(&b) {
            ext.push(b as char);
        }
    }
    let ext = ext.trim_end();
    if ext.is_empty() {
        base
    } else {
        format!("{base}.{ext}")
    }
}

fn sanitize_out_name(name: &str, fallback_idx: usize) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.').trim();
    if trimmed.is_empty() {
        format!("recovered_{fallback_idx:04}.bin")
    } else {
        trimmed.to_string()
    }
}

/// Scan an in-memory FAT32 volume image slice for deleted file entries (0xE5).
pub fn scan_fat32_deleted_entries(buf: &[u8]) -> Result<Vec<FatDeletedEntry>, String> {
    if buf.len() < 512 || buf[510] != 0x55 || buf[511] != 0xAA {
        return Err("Không phải Boot Sector FAT32 hợp lệ (thiếu chữ ký 0x55AA).".into());
    }
    let bps = u16::from_le_bytes([buf[11], buf[12]]) as u64;
    let spc = buf[13] as u64;
    let rsvd = u16::from_le_bytes([buf[14], buf[15]]) as u64;
    let num_fats = buf[16] as u64;
    let fat_sz32 = u32::from_le_bytes([buf[36], buf[37], buf[38], buf[39]]) as u64;
    let root_clus = u32::from_le_bytes([buf[44], buf[45], buf[46], buf[47]]) as u64;
    if !matches!(bps, 512 | 1024 | 2048 | 4096)
        || spc == 0
        || rsvd == 0
        || num_fats == 0
        || fat_sz32 == 0
        || root_clus < 2
    {
        return Err("Tham số BPB FAT32 không hợp lệ.".into());
    }
    let cluster_bytes = bps.saturating_mul(spc);
    let data_start = rsvd
        .saturating_add(num_fats.saturating_mul(fat_sz32))
        .saturating_mul(bps);
    let root_offset =
        data_start.saturating_add(root_clus.saturating_sub(2).saturating_mul(cluster_bytes));
    if root_offset as usize >= buf.len() {
        return Err("Vùng Root Cluster FAT32 nằm ngoài phạm vi đã đọc.".into());
    }

    let mut out = Vec::new();
    let mut off = root_offset as usize;
    while off + 32 <= buf.len() {
        let ent = &buf[off..off + 32];
        let first = ent[0];
        let attr = ent[11];
        if first == 0xE5 && attr != 0x0F && (attr & 0x18) == 0 {
            let hi = u16::from_le_bytes([ent[20], ent[21]]) as u32;
            let lo = u16::from_le_bytes([ent[26], ent[27]]) as u32;
            let clus = (hi << 16) | lo;
            let size = u32::from_le_bytes([ent[28], ent[29], ent[30], ent[31]]) as u64;
            if clus >= 2 && size > 0 {
                let data_off = data_start.saturating_add(
                    (clus as u64)
                        .saturating_sub(2)
                        .saturating_mul(cluster_bytes),
                );
                out.push(FatDeletedEntry {
                    fs_kind: "FAT32",
                    name: format_fat_83_name(ent),
                    size_bytes: size,
                    first_cluster: clus,
                    data_offset: data_off,
                    saved_path: None,
                });
            }
        }
        off += 32;
    }
    Ok(out)
}

/// Scan an in-memory exFAT volume image slice for deleted file sets (0x05 / 0x40 / 0x41).
pub fn scan_exfat_deleted_entries(buf: &[u8]) -> Result<Vec<FatDeletedEntry>, String> {
    if buf.len() < 512 || &buf[3..11] != b"EXFAT   " || buf[510] != 0x55 || buf[511] != 0xAA {
        return Err("Không phải Boot Sector exFAT hợp lệ.".into());
    }
    let bps_shift = buf[108];
    let spc_shift = buf[109];
    if !(9..=12).contains(&bps_shift) || spc_shift > 20 {
        return Err("Tham số kích thước sector/cluster exFAT không hợp lệ.".into());
    }
    let bps = 1u64 << bps_shift;
    let cluster_bytes = bps << spc_shift;
    let heap_off = u32::from_le_bytes([buf[88], buf[89], buf[90], buf[91]]) as u64;
    let root_clus = u32::from_le_bytes([buf[96], buf[97], buf[98], buf[99]]) as u64;
    if root_clus < 2 {
        return Err("Root cluster exFAT không hợp lệ.".into());
    }
    let data_start = heap_off.saturating_mul(bps);
    let root_offset =
        data_start.saturating_add(root_clus.saturating_sub(2).saturating_mul(cluster_bytes));
    if root_offset as usize >= buf.len() {
        return Err("Vùng Root Cluster exFAT nằm ngoài phạm vi đã đọc.".into());
    }

    let mut out = Vec::new();
    let mut off = root_offset as usize;
    while off + 96 <= buf.len() {
        let e0 = &buf[off..off + 32];
        if e0[0] == 0x05 {
            let sec_count = e0[1] as usize;
            let e1 = &buf[off + 32..off + 64];
            if sec_count >= 2 && e1[0] == 0x40 {
                let name_len = e1[3] as usize;
                let clus = u32::from_le_bytes([e1[20], e1[21], e1[22], e1[23]]);
                let data_len = u64::from_le_bytes([
                    e1[24], e1[25], e1[26], e1[27], e1[28], e1[29], e1[30], e1[31],
                ]);
                let mut u16_chars = Vec::new();
                let mut k = 2usize;
                while k <= sec_count && off + (k + 1) * 32 <= buf.len() {
                    let ek = &buf[off + k * 32..off + (k + 1) * 32];
                    if ek[0] != 0x41 {
                        break;
                    }
                    for &[b0, b1] in ek[2..32].as_chunks::<2>().0 {
                        let ch = u16::from_le_bytes([b0, b1]);
                        if ch == 0 {
                            break;
                        }
                        u16_chars.push(ch);
                    }
                    k += 1;
                }
                if name_len > 0 && u16_chars.len() > name_len {
                    u16_chars.truncate(name_len);
                }
                let name = String::from_utf16_lossy(&u16_chars);
                if clus >= 2 && data_len > 0 && !name.is_empty() {
                    let data_off = data_start.saturating_add(
                        (clus as u64)
                            .saturating_sub(2)
                            .saturating_mul(cluster_bytes),
                    );
                    out.push(FatDeletedEntry {
                        fs_kind: "exFAT",
                        name,
                        size_bytes: data_len,
                        first_cluster: clus,
                        data_offset: data_off,
                        saved_path: None,
                    });
                }
                off += (sec_count + 1) * 32;
                continue;
            }
        }
        off += 32;
    }
    Ok(out)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn read_prefix_bytes(path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut f = File::open(path).map_err(|e| format!("Mở {path}: {e}"))?;
    let mut buf = Vec::new();
    (&mut f)
        .take(max_bytes as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Đọc dữ liệu từ {path}: {e}"))?;
    Ok(buf)
}

/// Auto-detect FAT32 vs exFAT volume and optionally extract deleted files to `dest_dir`.
pub fn run_fat_exfat_undelete(
    volume_path: &str,
    dest_dir: &str,
    limit_mb: usize,
    write_files: bool,
) -> Result<Vec<FatDeletedEntry>, String> {
    let max_bytes = limit_mb.clamp(1, 512) * 1024 * 1024;
    let buf = read_prefix_bytes(volume_path, max_bytes)?;

    let mut entries = if buf.len() >= 11 && &buf[3..11] == b"EXFAT   " {
        scan_exfat_deleted_entries(&buf)?
    } else {
        scan_fat32_deleted_entries(&buf)?
    };

    if write_files && !entries.is_empty() {
        fs::create_dir_all(dest_dir).map_err(|e| format!("Tạo thư mục lưu: {e}"))?;
        for (idx, ent) in entries.iter_mut().enumerate() {
            let start = ent.data_offset as usize;
            let len = (ent.size_bytes as usize).min(64 * 1024 * 1024);
            if start < buf.len() && len > 0 {
                let end = start.saturating_add(len).min(buf.len());
                let out_path = PathBuf::from(dest_dir).join(sanitize_out_name(&ent.name, idx + 1));
                if fs::write(&out_path, &buf[start..end]).is_ok() {
                    ent.saved_path = Some(out_path);
                }
            }
        }
    }
    Ok(entries)
}

/// Scan a raw disk/image buffer (512-byte sector aligned) for GPT headers & NTFS/FAT32/exFAT/ext4 boot records.
pub fn scan_lost_partitions(buf: &[u8], base_lba: u64) -> Vec<FoundPartition> {
    let mut found = Vec::new();
    let sectors = buf.len() / 512;
    for s_idx in 0..sectors {
        let s = &buf[s_idx * 512..(s_idx + 1) * 512];
        let lba = base_lba.saturating_add(s_idx as u64);
        if &s[0..8] == b"EFI PART" {
            let first_u =
                u64::from_le_bytes([s[40], s[41], s[42], s[43], s[44], s[45], s[46], s[47]]);
            let last_u =
                u64::from_le_bytes([s[48], s[49], s[50], s[51], s[52], s[53], s[54], s[55]]);
            let gb = (last_u.saturating_sub(first_u) as f64) * 512.0 / 1_073_741_824.0;
            found.push(FoundPartition {
                fs_kind: "GPT-HEADER",
                lba_start: lba,
                size_gb: gb.max(0.0),
                note: format!("Bảng phân vùng GPT (usable LBA {first_u}..{last_u})"),
            });
            continue;
        }
        if s[510] == 0x55 && s[511] == 0xAA {
            let align_tag = if is_4k_aligned(lba.saturating_mul(512)) {
                "4K-OK"
            } else {
                "Lệch 4K"
            };
            if &s[3..11] == b"NTFS    " {
                let total_sec =
                    u64::from_le_bytes([s[40], s[41], s[42], s[43], s[44], s[45], s[46], s[47]]);
                let gb = (total_sec as f64) * 512.0 / 1_073_741_824.0;
                found.push(FoundPartition {
                    fs_kind: "NTFS",
                    lba_start: lba,
                    size_gb: gb,
                    note: format!("VBR NTFS · {total_sec} sectors · {align_tag}"),
                });
            } else if &s[3..11] == b"EXFAT   " {
                let total_sec =
                    u64::from_le_bytes([s[72], s[73], s[74], s[75], s[76], s[77], s[78], s[79]]);
                let gb = (total_sec as f64) * 512.0 / 1_073_741_824.0;
                found.push(FoundPartition {
                    fs_kind: "exFAT",
                    lba_start: lba,
                    size_gb: gb,
                    note: format!("VBR exFAT · {total_sec} sectors · {align_tag}"),
                });
            } else if &s[82..90] == b"FAT32   " {
                let total_sec = u32::from_le_bytes([s[32], s[33], s[34], s[35]]) as u64;
                let gb = (total_sec as f64) * 512.0 / 1_073_741_824.0;
                found.push(FoundPartition {
                    fs_kind: "FAT32",
                    lba_start: lba,
                    size_gb: gb,
                    note: format!("VBR FAT32 · {total_sec} sectors · {align_tag}"),
                });
            }
        }
        // Linux ext2/3/4 superblock sits at +1024 bytes (+2 sectors) from partition start
        if s_idx >= 2 && s[56] == 0x53 && s[57] == 0xEF {
            let blocks = u32::from_le_bytes([s[4], s[5], s[6], s[7]]) as u64;
            let log_bs = u32::from_le_bytes([s[24], s[25], s[26], s[27]]);
            if blocks > 0 && log_bs <= 6 {
                let blk_sz = 1024u64 << log_bs;
                let gb = (blocks.saturating_mul(blk_sz) as f64) / 1_073_741_824.0;
                found.push(FoundPartition {
                    fs_kind: "ext4/Linux",
                    lba_start: lba.saturating_sub(2),
                    size_gb: gb,
                    note: format!("Superblock ext2/3/4 · {blocks} blocks ({blk_sz} B)"),
                });
            }
        }
    }
    found
}

/// Read up to `limit_mb` from a disk/image path and locate lost partitions (read-only).
pub fn run_lost_partition_scan(
    source_path: &str,
    limit_mb: usize,
) -> Result<Vec<FoundPartition>, String> {
    let max_bytes = limit_mb.clamp(1, 512) * 1024 * 1024;
    let buf = read_prefix_bytes(source_path, max_bytes)?;
    Ok(scan_lost_partitions(&buf, 0))
}
