use crate::modules::partition_pro::is_4k_aligned;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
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

fn decode_lfn_chunk(ent: &[u8]) -> String {
    let mut u16s = Vec::with_capacity(13);
    for &(start, count) in &[(1usize, 5usize), (14, 6), (28, 2)] {
        for i in 0..count {
            let ch = u16::from_le_bytes([ent[start + i * 2], ent[start + i * 2 + 1]]);
            if ch == 0x0000 || ch == 0xFFFF {
                return String::from_utf16_lossy(&u16s);
            }
            u16s.push(ch);
        }
    }
    String::from_utf16_lossy(&u16s)
}

/// Scan an in-memory FAT32 volume image slice for deleted file entries (0xE5),
/// reconstructing Long File Names (LFN, attr 0x0F) when present.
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
    let mut lfn_parts: Vec<String> = Vec::new();
    let mut off = root_offset as usize;
    while off + 32 <= buf.len() {
        let ent = &buf[off..off + 32];
        let first = ent[0];
        let attr = ent[11];
        if first == 0xE5 && attr == 0x0F {
            lfn_parts.push(decode_lfn_chunk(ent));
            off += 32;
            continue;
        }
        if first == 0xE5 && attr != 0x0F && (attr & 0x18) == 0 {
            let hi = u16::from_le_bytes([ent[20], ent[21]]) as u32;
            let lo = u16::from_le_bytes([ent[26], ent[27]]) as u32;
            let clus = (hi << 16) | lo;
            let size = u32::from_le_bytes([ent[28], ent[29], ent[30], ent[31]]) as u64;
            let name = if !lfn_parts.is_empty() {
                lfn_parts.reverse();
                let joined = lfn_parts.concat();
                lfn_parts.clear();
                if joined.trim().is_empty() {
                    format_fat_83_name(ent)
                } else {
                    joined
                }
            } else {
                format_fat_83_name(ent)
            };
            if clus >= 2 && size > 0 {
                let data_off = data_start.saturating_add(
                    (clus as u64)
                        .saturating_sub(2)
                        .saturating_mul(cluster_bytes),
                );
                out.push(FatDeletedEntry {
                    fs_kind: "FAT32",
                    name,
                    size_bytes: size,
                    first_cluster: clus,
                    data_offset: data_off,
                    saved_path: None,
                });
            }
        } else {
            lfn_parts.clear();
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

/// Follows a FAT32 cluster chain in the FAT table (returns up to `max_clusters` cluster numbers).
/// If the entry was zeroed on deletion, falls back to returning `[start_cluster]` contiguously.
pub fn follow_fat32_cluster_chain(
    f: &mut File,
    fat_offset: u64,
    start_cluster: u32,
    max_clusters: usize,
) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut cur = start_cluster;
    let mut b4 = [0u8; 4];
    for _ in 0..max_clusters.max(1) {
        if !(2..0x0FFF_FFF8).contains(&cur) {
            break;
        }
        chain.push(cur);
        let pos = fat_offset.saturating_add((cur as u64) * 4);
        if f.seek(SeekFrom::Start(pos)).is_err() || f.read_exact(&mut b4).is_err() {
            break;
        }
        let next = u32::from_le_bytes(b4) & 0x0FFF_FFFF;
        if !(2..0x0FFF_FFF8).contains(&next) || chain.contains(&next) {
            break;
        }
        cur = next;
    }
    chain
}

/// Auto-detect FAT32 vs exFAT volume and optionally extract deleted files to `dest_dir`.
/// Uses bounded metadata buffer (<= 32 MiB) + streaming seek extraction (following FAT32 cluster chains
/// when intact, falling back to contiguous sectors when zeroed) so RAM stays < 45 MB.
pub fn run_fat_exfat_undelete(
    volume_path: &str,
    dest_dir: &str,
    limit_mb: usize,
    write_files: bool,
) -> Result<Vec<FatDeletedEntry>, String> {
    let meta_bytes = limit_mb.clamp(1, 32) * 1024 * 1024;
    let buf = read_prefix_bytes(volume_path, meta_bytes)?;

    let is_exfat = buf.len() >= 11 && &buf[3..11] == b"EXFAT   ";
    let fat32_geom = if !is_exfat && buf.len() >= 512 {
        let bps = u16::from_le_bytes([buf[11], buf[12]]) as u64;
        let spc = buf[13] as u64;
        let rsvd = u16::from_le_bytes([buf[14], buf[15]]) as u64;
        let num_fats = buf[16] as u64;
        let fat_sz32 = u32::from_le_bytes([buf[36], buf[37], buf[38], buf[39]]) as u64;
        let cluster_bytes = bps.saturating_mul(spc);
        let fat_offset = rsvd.saturating_mul(bps);
        let data_start = rsvd
            .saturating_add(num_fats.saturating_mul(fat_sz32))
            .saturating_mul(bps);
        if cluster_bytes > 0 {
            Some((fat_offset, data_start, cluster_bytes))
        } else {
            None
        }
    } else {
        None
    };

    let mut entries = if is_exfat {
        scan_exfat_deleted_entries(&buf)?
    } else {
        scan_fat32_deleted_entries(&buf)?
    };
    drop(buf);

    if write_files && !entries.is_empty() {
        fs::create_dir_all(dest_dir).map_err(|e| format!("Tạo thư mục lưu: {e}"))?;
        let mut src = File::open(volume_path).map_err(|e| format!("Mở {volume_path}: {e}"))?;
        let mut copy_buf = vec![0u8; 256 * 1024];
        for (idx, ent) in entries.iter_mut().enumerate() {
            let mut remain = ent.size_bytes.min(256 * 1024 * 1024);
            if remain == 0 {
                continue;
            }
            let out_path = PathBuf::from(dest_dir).join(sanitize_out_name(&ent.name, idx + 1));
            if let Ok(mut dst) = File::create(&out_path) {
                let mut wrote_any = false;
                if let Some((fat_off, data_start, clus_bytes)) = fat32_geom {
                    let max_clus = (remain.div_ceil(clus_bytes) as usize).min(65_536);
                    let chain =
                        follow_fat32_cluster_chain(&mut src, fat_off, ent.first_cluster, max_clus);
                    if chain.len() > 1 {
                        for clus in chain {
                            if remain == 0 {
                                break;
                            }
                            let off = data_start.saturating_add(
                                (clus as u64).saturating_sub(2).saturating_mul(clus_bytes),
                            );
                            if src.seek(SeekFrom::Start(off)).is_err() {
                                break;
                            }
                            let mut clus_rem = remain.min(clus_bytes);
                            while clus_rem > 0 {
                                let want = (clus_rem as usize).min(copy_buf.len());
                                match src.read(&mut copy_buf[..want]) {
                                    Ok(0) | Err(_) => break,
                                    Ok(n) => {
                                        if dst.write_all(&copy_buf[..n]).is_err() {
                                            wrote_any = false;
                                            remain = 0;
                                            break;
                                        }
                                        wrote_any = true;
                                        clus_rem -= n as u64;
                                        remain -= n as u64;
                                    }
                                }
                            }
                        }
                    }
                }
                if !wrote_any && remain > 0 && src.seek(SeekFrom::Start(ent.data_offset)).is_ok() {
                    while remain > 0 {
                        let want = (remain as usize).min(copy_buf.len());
                        match src.read(&mut copy_buf[..want]) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                if dst.write_all(&copy_buf[..n]).is_err() {
                                    wrote_any = false;
                                    break;
                                }
                                wrote_any = true;
                                remain -= n as u64;
                            }
                        }
                    }
                }
                if wrote_any {
                    ent.saved_path = Some(out_path);
                } else {
                    let _ = fs::remove_file(&out_path);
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

/// Stream-scan up to `limit_mb` (up to 4096 MB) from a disk/image path using a 4 MiB sliding
/// buffer (< 5 MB RAM) to locate lost partitions (read-only).
pub fn run_lost_partition_scan(
    source_path: &str,
    limit_mb: usize,
) -> Result<Vec<FoundPartition>, String> {
    let max_bytes = (limit_mb.clamp(1, 4096) as u64) * 1024 * 1024;
    let mut f = File::open(source_path).map_err(|e| format!("Mở {source_path}: {e}"))?;
    const CHUNK: usize = 4 * 1024 * 1024;
    let mut buf = vec![0u8; CHUNK];
    let mut scanned: u64 = 0;
    let mut all = Vec::new();
    while scanned < max_bytes {
        let want = ((max_bytes - scanned) as usize).min(CHUNK);
        let mut filled = 0usize;
        while filled < want {
            match f.read(&mut buf[filled..want]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) => return Err(format!("Đọc dữ liệu từ {source_path}: {e}")),
            }
        }
        if filled < 512 {
            break;
        }
        let aligned = filled & !511;
        let base_lba = scanned / 512;
        all.extend(scan_lost_partitions(&buf[..aligned], base_lba));
        scanned += aligned as u64;
        if filled < want {
            break;
        }
    }
    Ok(all)
}
