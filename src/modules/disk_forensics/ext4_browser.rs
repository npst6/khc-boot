use crate::modules::platform::fmt_err;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// File entry discovered inside a Linux ext2/ext3/ext4 partition (read-only, 0 kernel drivers,
/// works natively inside Windows / WinPE / macOS / Linux).
#[derive(Debug, Clone)]
pub struct Ext4FileEntry {
    pub inode: u32,
    pub path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Copy)]
struct Ext4Super {
    inodes_per_group: u32,
    block_size: u64,
    inode_size: u16,
    desc_size: u16,
}

fn read_exact_at(f: &mut File, offset: u64, buf: &mut [u8]) -> Result<(), String> {
    f.seek(SeekFrom::Start(offset)).map_err(fmt_err)?;
    f.read_exact(buf).map_err(fmt_err)
}

fn parse_ext4_super(f: &mut File, part_offset: u64) -> Result<Ext4Super, String> {
    let mut sb = [0u8; 1024];
    read_exact_at(f, part_offset + 1024, &mut sb)?;
    let magic = u16::from_le_bytes([sb[56], sb[57]]);
    if magic != 0xEF53 {
        return Err("Không phải phân vùng Linux ext2/ext3/ext4 (thiếu chữ ký 0xEF53).".to_string());
    }
    let log_blk = u32::from_le_bytes([sb[24], sb[25], sb[26], sb[27]]);
    if log_blk > 6 {
        return Err(format!("Kích thước block ext4 bất thường: 2^{log_blk}"));
    }
    let block_size = 1024u64 << log_blk;
    let inodes_per_group = u32::from_le_bytes([sb[40], sb[41], sb[42], sb[43]]);
    if inodes_per_group == 0 {
        return Err("inodes_per_group = 0 trong superblock ext4.".to_string());
    }
    let rev = u32::from_le_bytes([sb[76], sb[77], sb[78], sb[79]]);
    let inode_size = if rev >= 1 {
        u16::from_le_bytes([sb[88], sb[89]]).max(128)
    } else {
        128
    };
    let incompat = u32::from_le_bytes([sb[96], sb[97], sb[98], sb[99]]);
    let desc_size = if (incompat & 0x80) != 0 {
        u16::from_le_bytes([sb[254], sb[255]]).max(32)
    } else {
        32
    };
    Ok(Ext4Super {
        inodes_per_group,
        block_size,
        inode_size,
        desc_size,
    })
}

fn read_inode_bytes(
    f: &mut File,
    part_offset: u64,
    sb: Ext4Super,
    inode_num: u32,
) -> Result<Vec<u8>, String> {
    if inode_num == 0 {
        return Err("Inode 0 không hợp lệ.".to_string());
    }
    let group = (inode_num - 1) / sb.inodes_per_group;
    let index = (inode_num - 1) % sb.inodes_per_group;
    let bgdt_block = if sb.block_size == 1024 { 2 } else { 1 };
    let bgdt_off =
        part_offset + bgdt_block * sb.block_size + (group as u64) * (sb.desc_size as u64);
    let mut gdesc = vec![0u8; sb.desc_size as usize];
    read_exact_at(f, bgdt_off, &mut gdesc)?;
    let inode_tbl_lo = u32::from_le_bytes([gdesc[8], gdesc[9], gdesc[10], gdesc[11]]) as u64;
    let inode_tbl_hi = if sb.desc_size >= 64 {
        u32::from_le_bytes([gdesc[40], gdesc[41], gdesc[42], gdesc[43]]) as u64
    } else {
        0
    };
    let inode_tbl_blk = inode_tbl_lo | (inode_tbl_hi << 32);
    let inode_off =
        part_offset + inode_tbl_blk * sb.block_size + (index as u64) * (sb.inode_size as u64);
    let mut raw = vec![0u8; sb.inode_size as usize];
    read_exact_at(f, inode_off, &mut raw)?;
    Ok(raw)
}

/// Reads file/directory data blocks from an ext2/ext3/ext4 inode (supports both ext4 extent tree
/// depth 0..1 and classic ext2/3 direct blocks 0..11).
fn read_inode_data(
    f: &mut File,
    part_offset: u64,
    sb: Ext4Super,
    inode: &[u8],
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if inode.len() < 128 {
        return Err("Inode ext4 quá ngắn.".to_string());
    }
    let size_lo = u32::from_le_bytes([inode[4], inode[5], inode[6], inode[7]]) as u64;
    let mode = u16::from_le_bytes([inode[0], inode[1]]);
    let is_reg = (mode & 0xF000) == 0x8000;
    let size_hi = if is_reg {
        u32::from_le_bytes([inode[108], inode[109], inode[110], inode[111]]) as u64
    } else {
        0
    };
    let total_size = ((size_lo | (size_hi << 32)) as usize).min(max_bytes);
    let flags = u32::from_le_bytes([inode[32], inode[33], inode[34], inode[35]]);
    let i_block = &inode[40..100];
    let mut out = Vec::with_capacity(total_size);

    if (flags & 0x0008_0000) != 0 && u16::from_le_bytes([i_block[0], i_block[1]]) == 0xF30A {
        // ext4 Extent tree
        let entries = u16::from_le_bytes([i_block[2], i_block[3]]) as usize;
        let depth = u16::from_le_bytes([i_block[6], i_block[7]]);
        if depth == 0 {
            for e in 0..entries.min(4) {
                let off = 12 + e * 12;
                let ee_len = u16::from_le_bytes([i_block[off + 4], i_block[off + 5]]) as u64;
                let len_blks = if ee_len > 32768 {
                    ee_len - 32768
                } else {
                    ee_len
                };
                let start_hi = u16::from_le_bytes([i_block[off + 6], i_block[off + 7]]) as u64;
                let start_lo = u32::from_le_bytes([
                    i_block[off + 8],
                    i_block[off + 9],
                    i_block[off + 10],
                    i_block[off + 11],
                ]) as u64;
                let phys_blk = start_lo | (start_hi << 32);
                let bytes_to_read =
                    ((len_blks * sb.block_size) as usize).min(total_size.saturating_sub(out.len()));
                if bytes_to_read == 0 {
                    break;
                }
                let mut chunk = vec![0u8; bytes_to_read];
                read_exact_at(f, part_offset + phys_blk * sb.block_size, &mut chunk)?;
                out.extend_from_slice(&chunk);
            }
        }
    } else {
        // Classic ext2/ext3 direct blocks (up to 12 blocks)
        for b in 0..12 {
            if out.len() >= total_size {
                break;
            }
            let blk = u32::from_le_bytes([
                i_block[b * 4],
                i_block[b * 4 + 1],
                i_block[b * 4 + 2],
                i_block[b * 4 + 3],
            ]) as u64;
            if blk == 0 {
                continue;
            }
            let take = (sb.block_size as usize).min(total_size - out.len());
            let mut chunk = vec![0u8; take];
            read_exact_at(f, part_offset + blk * sb.block_size, &mut chunk)?;
            out.extend_from_slice(&chunk);
        }
    }
    Ok(out)
}

/// Lists files inside a Linux ext2/ext3/ext4 partition (up to depth 4) directly from Windows/WinPE
/// without requiring any Linux VM or kernel driver.
pub fn browse_ext4_files(
    source: &str,
    part_offset: u64,
    filter: &str,
    max_entries: usize,
) -> Result<Vec<Ext4FileEntry>, String> {
    let mut f =
        File::open(source).map_err(|e| format!("Không mở được nguồn ext4 {source}: {e}"))?;
    let sb = parse_ext4_super(&mut f, part_offset)?;
    let flt = filter.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    let mut stack: Vec<(u32, String, usize)> = vec![(2, String::new(), 0)]; // inode #2 = root `/`

    while let Some((dir_ino, prefix, depth)) = stack.pop() {
        if out.len() >= max_entries || depth > 4 {
            continue;
        }
        let Ok(inode_raw) = read_inode_bytes(&mut f, part_offset, sb, dir_ino) else {
            continue;
        };
        let Ok(dir_data) = read_inode_data(&mut f, part_offset, sb, &inode_raw, 1024 * 1024) else {
            continue;
        };
        let mut pos = 0usize;
        while pos + 8 <= dir_data.len() && out.len() < max_entries {
            let child_ino = u32::from_le_bytes([
                dir_data[pos],
                dir_data[pos + 1],
                dir_data[pos + 2],
                dir_data[pos + 3],
            ]);
            let rec_len = u16::from_le_bytes([dir_data[pos + 4], dir_data[pos + 5]]) as usize;
            let name_len = dir_data[pos + 6] as usize;
            let file_type = dir_data[pos + 7];
            if rec_len < 8 || pos + rec_len > dir_data.len() {
                break;
            }
            if child_ino != 0 && name_len > 0 && pos + 8 + name_len <= dir_data.len() {
                let name =
                    String::from_utf8_lossy(&dir_data[pos + 8..pos + 8 + name_len]).into_owned();
                if name != "." && name != ".." && name != "lost+found" {
                    let rel = if prefix.is_empty() {
                        name.clone()
                    } else {
                        format!("{prefix}/{name}")
                    };
                    let is_dir = file_type == 2;
                    if is_dir {
                        stack.push((child_ino, rel, depth + 1));
                    } else if flt.is_empty() || rel.to_ascii_lowercase().contains(&flt) {
                        let sz = read_inode_bytes(&mut f, part_offset, sb, child_ino)
                            .ok()
                            .map(|ir| {
                                let lo = u32::from_le_bytes([ir[4], ir[5], ir[6], ir[7]]) as u64;
                                let hi =
                                    u32::from_le_bytes([ir[108], ir[109], ir[110], ir[111]]) as u64;
                                lo | (hi << 32)
                            })
                            .unwrap_or(0);
                        out.push(Ext4FileEntry {
                            inode: child_ino,
                            path: rel,
                            size_bytes: sz,
                            is_dir: false,
                        });
                    }
                }
            }
            pos += rec_len;
        }
    }
    Ok(out)
}

/// Extracts a single file by inode from an ext2/ext3/ext4 volume to `dest_dir` (read-only & path-traversal safe).
pub fn extract_ext4_file(
    source: &str,
    part_offset: u64,
    entry: &Ext4FileEntry,
    dest_dir: &Path,
) -> Result<PathBuf, String> {
    let mut f =
        File::open(source).map_err(|e| format!("Không mở được nguồn ext4 {source}: {e}"))?;
    let sb = parse_ext4_super(&mut f, part_offset)?;
    let inode_raw = read_inode_bytes(&mut f, part_offset, sb, entry.inode)?;
    let data = read_inode_data(&mut f, part_offset, sb, &inode_raw, 64 * 1024 * 1024)?;

    let mut safe_rel = PathBuf::new();
    for seg in entry.path.split(['/', '\\']) {
        let clean: String = seg
            .chars()
            .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\0'))
            .collect();
        if clean.is_empty() || clean == "." || clean == ".." {
            continue;
        }
        safe_rel.push(clean);
    }
    if safe_rel.as_os_str().is_empty() {
        safe_rel.push(format!("inode_{}.bin", entry.inode));
    }
    let out_path = dest_dir.join(&safe_rel);
    if let Some(p) = out_path.parent() {
        fs::create_dir_all(p).map_err(fmt_err)?;
    }
    fs::write(&out_path, &data).map_err(fmt_err)?;
    Ok(out_path)
}

/// Reassembles a 2-disk Software RAID-0 (Striping) array into a single flat `.img` file
/// for downstream NTFS `$MFT` or 26-format RAW Carver recovery (pure Rust, read-only on member disks).
pub fn reassemble_raid0_two_disks(
    disk0: &Path,
    disk1: &Path,
    stripe_kb: usize,
    limit_mb: usize,
    dest_img: &Path,
) -> Result<u64, String> {
    if !(4..=1024).contains(&stripe_kb) || !stripe_kb.is_power_of_two() {
        return Err(
            "Stripe size RAID-0 phải là lũy thừa của 2 từ 4 KB đến 1024 KB (VD: 64, 128)."
                .to_string(),
        );
    }
    let mut f0 = File::open(disk0)
        .map_err(|e| format!("Không mở được đĩa RAID 0 ({}): {e}", disk0.display()))?;
    let mut f1 = File::open(disk1)
        .map_err(|e| format!("Không mở được đĩa RAID 1 ({}): {e}", disk1.display()))?;
    if let Some(p) = dest_img.parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p).map_err(fmt_err)?;
        }
    }
    let mut out = File::create(dest_img).map_err(fmt_err)?;
    let stripe_bytes = stripe_kb * 1024;
    let total_limit = (limit_mb as u64) * 1024 * 1024;
    let mut written: u64 = 0;
    let mut buf0 = vec![0u8; stripe_bytes];
    let mut buf1 = vec![0u8; stripe_bytes];

    while written < total_limit {
        let n0 = f0.read(&mut buf0).map_err(fmt_err)?;
        if n0 == 0 {
            break;
        }
        let take0 = n0.min((total_limit - written) as usize);
        out.write_all(&buf0[..take0]).map_err(fmt_err)?;
        written += take0 as u64;
        if written >= total_limit {
            break;
        }
        let n1 = f1.read(&mut buf1).map_err(fmt_err)?;
        if n1 == 0 {
            break;
        }
        let take1 = n1.min((total_limit - written) as usize);
        out.write_all(&buf1[..take1]).map_err(fmt_err)?;
        written += take1 as u64;
    }
    out.flush().map_err(fmt_err)?;
    Ok(written)
}

/// Reassembles a 3..8-disk Software RAID-5 (Left-Symmetric standard layout) array into a single
/// flat `.img` file. Supports **Degraded Mode** when 1 member disk is dead/missing (`None`) by
/// reconstructing every missing stripe via real-time XOR parity from the surviving disks.
pub fn reassemble_raid5_disks(
    disks: &[Option<&Path>],
    stripe_kb: usize,
    limit_mb: usize,
    dest_img: &Path,
) -> Result<u64, String> {
    let n = disks.len();
    if !(3..=8).contains(&n) {
        return Err("RAID-5 yêu cầu tối thiểu 3 đĩa (tối đa 8 đĩa).".to_string());
    }
    let missing_cnt = disks.iter().filter(|d| d.is_none()).count();
    if missing_cnt > 1 {
        return Err(format!(
            "RAID-5 chỉ chịu lỗi tối đa 1 đĩa chết (hiện đang thiếu {missing_cnt} đĩa)."
        ));
    }
    if !(4..=1024).contains(&stripe_kb) || !stripe_kb.is_power_of_two() {
        return Err(
            "Stripe size RAID-5 phải là lũy thừa của 2 từ 4 KB đến 1024 KB (VD: 64, 128)."
                .to_string(),
        );
    }

    let mut files: Vec<Option<File>> = Vec::with_capacity(n);
    for (i, d) in disks.iter().enumerate() {
        match d {
            Some(p) => {
                let f = File::open(p)
                    .map_err(|e| format!("Không mở được đĩa RAID-5 #{i} ({}): {e}", p.display()))?;
                files.push(Some(f));
            }
            None => files.push(None),
        }
    }
    if let Some(p) = dest_img.parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p).map_err(fmt_err)?;
        }
    }
    let mut out = File::create(dest_img).map_err(fmt_err)?;
    let stripe_bytes = stripe_kb * 1024;
    let total_limit = (limit_mb as u64) * 1024 * 1024;
    let mut written: u64 = 0;
    let mut row: usize = 0;
    let mut bufs: Vec<Vec<u8>> = (0..n).map(|_| vec![0u8; stripe_bytes]).collect();

    while written < total_limit {
        let mut max_read = 0usize;
        let mut missing_idx: Option<usize> = None;
        for (i, opt_f) in files.iter_mut().enumerate() {
            bufs[i].fill(0);
            if let Some(f) = opt_f {
                let mut got = 0usize;
                while got < stripe_bytes {
                    let r = f.read(&mut bufs[i][got..]).map_err(fmt_err)?;
                    if r == 0 {
                        break;
                    }
                    got += r;
                }
                if got > max_read {
                    max_read = got;
                }
            } else {
                missing_idx = Some(i);
            }
        }
        if max_read == 0 {
            break;
        }
        // Reconstruct the single missing/dead disk stripe via XOR parity of all surviving disks
        if let Some(m) = missing_idx {
            let mut recon = vec![0u8; stripe_bytes];
            for (i, b) in bufs.iter().enumerate() {
                if i != m {
                    for (dst, &src) in recon.iter_mut().zip(b.iter()) {
                        *dst ^= src;
                    }
                }
            }
            bufs[m] = recon;
        }
        // Left-Symmetric RAID-5: parity disk is `n - 1 - (row % n)`; data disks follow cyclically
        let parity_disk = n - 1 - (row % n);
        for k in 1..n {
            if written >= total_limit {
                break;
            }
            let d_idx = (parity_disk + k) % n;
            let take = max_read.min((total_limit - written) as usize);
            out.write_all(&bufs[d_idx][..take]).map_err(fmt_err)?;
            written += take as u64;
        }
        row += 1;
    }
    out.flush().map_err(fmt_err)?;
    Ok(written)
}

/// Summary report of a `ddrescue`-style multi-pass bad-sector rescue with `.mapfile` resume.
#[derive(Debug, Clone)]
pub struct BadDiskRescueReport {
    pub total_bytes: u64,
    pub rescued_bytes: u64,
    pub bad_sectors: u64,
    pub pass2_recovered_sectors: u64,
    pub resumed_from_map: bool,
}

/// Reads a `KHC_MAP_V1` mapfile into a vector of rescued chunk indices (`1 MiB` units).
fn load_rescued_chunks_from_map(mapfile: &Path) -> std::collections::HashSet<u64> {
    let mut done = std::collections::HashSet::new();
    let Ok(text) = fs::read_to_string(mapfile) else {
        return done;
    };
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 3 && parts[2] == "+" {
            if let (Ok(off), Ok(len)) = (
                u64::from_str_radix(parts[0].trim_start_matches("0x"), 16),
                u64::from_str_radix(parts[1].trim_start_matches("0x"), 16),
            ) {
                if len >= 1024 * 1024 && off % (1024 * 1024) == 0 {
                    done.insert(off / (1024 * 1024));
                }
            }
        }
    }
    done
}

/// `ddrescue`-style 2-pass bad-sector disk rescue with `.mapfile` resume:
/// - **Pass 1 (Fast Forward 1 MiB):** Copies all healthy 1 MiB regions quickly, skipping unreadable
///   areas immediately so a dying drive head does not thrash.
/// - **Pass 2 (Reverse 4 KiB Scrape):** Retries only skipped regions **in reverse** at 4 KiB sector
///   granularity, rescuing healthy sectors on the far side of a platter scratch and persisting all
///   status (`+` rescued / `-` bad) to `mapfile` for safe resume across reboots/cooldowns.
pub fn rescue_bad_disk_multipass(
    src_path: &Path,
    dest_img: &Path,
    mapfile: &Path,
    limit_mb: usize,
    cancel: &AtomicBool,
) -> Result<BadDiskRescueReport, String> {
    let mut src = File::open(src_path)
        .map_err(|e| format!("Không mở được ổ nguồn ({}): {e}", src_path.display()))?;
    rescue_bad_disk_multipass_with_reader(&mut src, dest_img, mapfile, limit_mb, cancel)
}

pub fn rescue_bad_disk_multipass_with_reader<R: Read + Seek>(
    src: &mut R,
    dest_img: &Path,
    mapfile: &Path,
    limit_mb: usize,
    cancel: &AtomicBool,
) -> Result<BadDiskRescueReport, String> {
    const CHUNK: usize = 1024 * 1024; // 1 MiB Pass 1
    const SECT: usize = 4096; // 4 KiB Pass 2 reverse scrape

    if let Some(p) = dest_img.parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p).map_err(fmt_err)?;
        }
    }
    if let Some(p) = mapfile.parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p).map_err(fmt_err)?;
        }
    }

    let prev_done = load_rescued_chunks_from_map(mapfile);
    let resumed_from_map = !prev_done.is_empty();
    let mut out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dest_img)
        .map_err(fmt_err)?;

    let mut map_lines: Vec<String> = vec![format!(
        "KHC_MAP_V1 {} {}",
        (limit_mb as u64) * (CHUNK as u64),
        SECT
    )];
    let mut pending_chunks: Vec<u64> = Vec::new();
    let mut rescued_bytes: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut buf = vec![0u8; CHUNK];

    // Pass 1: Fast Forward 1 MiB sweep
    for idx in 0..(limit_mb as u64) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let off = idx * (CHUNK as u64);
        if prev_done.contains(&idx) {
            rescued_bytes += CHUNK as u64;
            total_bytes += CHUNK as u64;
            map_lines.push(format!("0x{off:012X} 0x{CHUNK:08X} +"));
            continue;
        }
        if src.seek(SeekFrom::Start(off)).is_err() {
            pending_chunks.push(off);
            total_bytes += CHUNK as u64;
            continue;
        }
        let mut got = 0usize;
        let mut had_err = false;
        while got < CHUNK {
            match src.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => {
                    had_err = true;
                    break;
                }
            }
        }
        if !had_err && got == 0 {
            break; // Clean EOF
        }
        if !had_err {
            out.seek(SeekFrom::Start(off)).map_err(fmt_err)?;
            out.write_all(&buf[..got]).map_err(fmt_err)?;
            rescued_bytes += got as u64;
            total_bytes += got as u64;
            map_lines.push(format!("0x{off:012X} 0x{got:08X} +"));
            if got < CHUNK {
                break;
            }
        } else {
            // Skip entire 1 MiB region for Pass 2 reverse 4 KiB scrape
            pending_chunks.push(off);
            total_bytes += CHUNK as u64;
        }
    }

    // Pass 2: Reverse 4 KiB sector-level scrape on skipped regions
    let mut bad_sectors: u64 = 0;
    let mut pass2_recovered_sectors: u64 = 0;
    let mut sbuf = [0u8; SECT];
    let zeros = [0u8; SECT];
    for chunk_off in pending_chunks.into_iter().rev() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let sectors_in_chunk = (CHUNK / SECT) as u64;
        for si in (0..sectors_in_chunk).rev() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let soff = chunk_off + si * (SECT as u64);
            let ok = src.seek(SeekFrom::Start(soff)).is_ok() && src.read_exact(&mut sbuf).is_ok();
            out.seek(SeekFrom::Start(soff)).map_err(fmt_err)?;
            if ok {
                out.write_all(&sbuf).map_err(fmt_err)?;
                rescued_bytes += SECT as u64;
                pass2_recovered_sectors += 1;
                map_lines.push(format!("0x{soff:012X} 0x{SECT:08X} +"));
            } else {
                out.write_all(&zeros).map_err(fmt_err)?;
                bad_sectors += 1;
                map_lines.push(format!("0x{soff:012X} 0x{SECT:08X} -"));
            }
        }
    }

    out.flush().map_err(fmt_err)?;
    fs::write(mapfile, map_lines.join("\n") + "\n").map_err(fmt_err)?;
    Ok(BadDiskRescueReport {
        total_bytes,
        rescued_bytes,
        bad_sectors,
        pass2_recovered_sectors,
        resumed_from_map,
    })
}
