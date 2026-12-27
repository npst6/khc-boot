use super::{le16, le32, read_exact_at};
use crate::modules::platform::{fmt_err, sanitize_rel_path};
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

fn parse_ext4_super(f: &mut File, part_offset: u64) -> Result<Ext4Super, String> {
    let mut sb = [0u8; 1024];
    read_exact_at(f, part_offset + 1024, &mut sb)?;
    if le16(&sb, 56) != 0xEF53 {
        return Err("Không phải phân vùng Linux ext2/ext3/ext4 (thiếu chữ ký 0xEF53).".to_string());
    }
    let log_blk = le32(&sb, 24);
    if log_blk > 6 {
        return Err(format!("Kích thước block ext4 bất thường: 2^{log_blk}"));
    }
    let block_size = 1024u64 << log_blk;
    let inodes_per_group = le32(&sb, 40);
    if inodes_per_group == 0 {
        return Err("inodes_per_group = 0 trong superblock ext4.".to_string());
    }
    let inode_size = if le32(&sb, 76) >= 1 {
        le16(&sb, 88).max(128)
    } else {
        128
    };
    let desc_size = if (le32(&sb, 96) & 0x80) != 0 {
        le16(&sb, 254).max(32)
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

fn collect_ext4_extents(
    f: &mut File,
    part_offset: u64,
    sb: Ext4Super,
    node: &[u8],
    out: &mut Vec<u8>,
    total_size: usize,
    recursion: u8,
) -> Result<(), String> {
    if node.len() < 12 || recursion > 5 || out.len() >= total_size {
        return Ok(());
    }
    if u16::from_le_bytes([node[0], node[1]]) != 0xF30A {
        return Ok(());
    }
    let entries = u16::from_le_bytes([node[2], node[3]]) as usize;
    let depth = u16::from_le_bytes([node[6], node[7]]);
    let max_entries = ((node.len().saturating_sub(12)) / 12).min(entries);
    if depth == 0 {
        for e in 0..max_entries {
            if out.len() >= total_size {
                break;
            }
            let off = 12 + e * 12;
            let ee_len = u16::from_le_bytes([node[off + 4], node[off + 5]]) as u64;
            let len_blks = if ee_len > 32768 {
                ee_len - 32768
            } else {
                ee_len
            };
            let start_hi = u16::from_le_bytes([node[off + 6], node[off + 7]]) as u64;
            let start_lo =
                u32::from_le_bytes([node[off + 8], node[off + 9], node[off + 10], node[off + 11]])
                    as u64;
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
    } else {
        let mut child_buf = vec![0u8; sb.block_size as usize];
        for e in 0..max_entries {
            if out.len() >= total_size {
                break;
            }
            let off = 12 + e * 12;
            let leaf_lo =
                u32::from_le_bytes([node[off + 4], node[off + 5], node[off + 6], node[off + 7]])
                    as u64;
            let leaf_hi = u16::from_le_bytes([node[off + 8], node[off + 9]]) as u64;
            let child_blk = leaf_lo | (leaf_hi << 32);
            if child_blk == 0 {
                continue;
            }
            read_exact_at(f, part_offset + child_blk * sb.block_size, &mut child_buf)?;
            collect_ext4_extents(
                f,
                part_offset,
                sb,
                &child_buf,
                out,
                total_size,
                recursion + 1,
            )?;
        }
    }
    Ok(())
}

fn read_ext2_indirect(
    f: &mut File,
    part_offset: u64,
    sb: Ext4Super,
    blk: u64,
    level: u8,
    out: &mut Vec<u8>,
    total_size: usize,
) -> Result<(), String> {
    if blk == 0 || out.len() >= total_size {
        return Ok(());
    }
    if level == 0 {
        let take = (sb.block_size as usize).min(total_size - out.len());
        let mut chunk = vec![0u8; take];
        read_exact_at(f, part_offset + blk * sb.block_size, &mut chunk)?;
        out.extend_from_slice(&chunk);
        return Ok(());
    }
    let mut ptr_buf = vec![0u8; sb.block_size as usize];
    read_exact_at(f, part_offset + blk * sb.block_size, &mut ptr_buf)?;
    for &[b0, b1, b2, b3] in ptr_buf.as_chunks::<4>().0 {
        if out.len() >= total_size {
            break;
        }
        let child = u32::from_le_bytes([b0, b1, b2, b3]) as u64;
        if child != 0 {
            read_ext2_indirect(f, part_offset, sb, child, level - 1, out, total_size)?;
        }
    }
    Ok(())
}

/// Reads file/directory data blocks from an ext2/ext3/ext4 inode (supports ext4 extent trees
/// of any depth up to 5, plus classic ext2/3 direct blocks 0..11 and single/double indirect blocks).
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
    let mut out = Vec::with_capacity(total_size.min(4 * 1024 * 1024));

    if (flags & 0x0008_0000) != 0 && u16::from_le_bytes([i_block[0], i_block[1]]) == 0xF30A {
        collect_ext4_extents(f, part_offset, sb, i_block, &mut out, total_size, 0)?;
    } else {
        // Classic ext2/ext3 direct blocks (0..11) + single indirect (12) + double indirect (13)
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
            read_ext2_indirect(f, part_offset, sb, blk, 0, &mut out, total_size)?;
        }
        let s_ind = u32::from_le_bytes([i_block[48], i_block[49], i_block[50], i_block[51]]) as u64;
        read_ext2_indirect(f, part_offset, sb, s_ind, 1, &mut out, total_size)?;
        let d_ind = u32::from_le_bytes([i_block[52], i_block[53], i_block[54], i_block[55]]) as u64;
        read_ext2_indirect(f, part_offset, sb, d_ind, 2, &mut out, total_size)?;
        let t_ind = u32::from_le_bytes([i_block[56], i_block[57], i_block[58], i_block[59]]) as u64;
        read_ext2_indirect(f, part_offset, sb, t_ind, 3, &mut out, total_size)?;
    }
    Ok(out)
}

/// Streams file data blocks from an ext2/ext3/ext4 inode directly to a `Write` sink without
/// holding large files in RAM (supports ext4 extents up to depth 5 & ext2/3 direct+indirect).
fn stream_inode_to_writer(
    f: &mut File,
    part_offset: u64,
    sb: Ext4Super,
    inode: &[u8],
    sink: &mut dyn Write,
    max_bytes: u64,
) -> Result<u64, String> {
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
    let total_size = (size_lo | (size_hi << 32)).min(max_bytes);
    if total_size <= 4 * 1024 * 1024 {
        let data = read_inode_data(f, part_offset, sb, inode, total_size as usize)?;
        sink.write_all(&data).map_err(fmt_err)?;
        return Ok(data.len() as u64);
    }
    // For large files (> 4 MiB), stream extent runs in 256 KiB chunks to keep RAM < 1 MB
    let flags = u32::from_le_bytes([inode[32], inode[33], inode[34], inode[35]]);
    let i_block = &inode[40..100];
    if (flags & 0x0008_0000) != 0 && u16::from_le_bytes([i_block[0], i_block[1]]) == 0xF30A {
        let mut written = 0u64;
        let mut copy_buf = vec![0u8; 256 * 1024];
        let mut stack: Vec<(Vec<u8>, u8)> = vec![(i_block.to_vec(), 0)];
        while let Some((node, rec)) = stack.pop() {
            if node.len() < 12 || rec > 5 || written >= total_size {
                continue;
            }
            if u16::from_le_bytes([node[0], node[1]]) != 0xF30A {
                continue;
            }
            let entries = u16::from_le_bytes([node[2], node[3]]) as usize;
            let depth = u16::from_le_bytes([node[6], node[7]]);
            let max_e = ((node.len().saturating_sub(12)) / 12).min(entries);
            if depth == 0 {
                for e in 0..max_e {
                    if written >= total_size {
                        break;
                    }
                    let off = 12 + e * 12;
                    let ee_len = u16::from_le_bytes([node[off + 4], node[off + 5]]) as u64;
                    let len_blks = if ee_len > 32768 {
                        ee_len - 32768
                    } else {
                        ee_len
                    };
                    let hi = u16::from_le_bytes([node[off + 6], node[off + 7]]) as u64;
                    let lo = u32::from_le_bytes([
                        node[off + 8],
                        node[off + 9],
                        node[off + 10],
                        node[off + 11],
                    ]) as u64;
                    let phys_off = part_offset + (lo | (hi << 32)) * sb.block_size;
                    let mut remain = (len_blks * sb.block_size).min(total_size - written);
                    let mut cur_off = phys_off;
                    while remain > 0 {
                        let take = (remain as usize).min(copy_buf.len());
                        read_exact_at(f, cur_off, &mut copy_buf[..take])?;
                        sink.write_all(&copy_buf[..take]).map_err(fmt_err)?;
                        cur_off += take as u64;
                        remain -= take as u64;
                        written += take as u64;
                    }
                }
            } else {
                for e in (0..max_e).rev() {
                    let off = 12 + e * 12;
                    let lo = u32::from_le_bytes([
                        node[off + 4],
                        node[off + 5],
                        node[off + 6],
                        node[off + 7],
                    ]) as u64;
                    let hi = u16::from_le_bytes([node[off + 8], node[off + 9]]) as u64;
                    let child_blk = lo | (hi << 32);
                    if child_blk != 0 {
                        let mut child_buf = vec![0u8; sb.block_size as usize];
                        read_exact_at(f, part_offset + child_blk * sb.block_size, &mut child_buf)?;
                        stack.push((child_buf, rec + 1));
                    }
                }
            }
        }
        Ok(written)
    } else {
        let data = read_inode_data(
            f,
            part_offset,
            sb,
            inode,
            total_size.min(64 * 1024 * 1024) as usize,
        )?;
        sink.write_all(&data).map_err(fmt_err)?;
        Ok(data.len() as u64)
    }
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
        if out.len() >= max_entries || depth > 12 {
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

    let safe_rel = sanitize_rel_path(&entry.path, &format!("inode_{}.bin", entry.inode));
    let out_path = dest_dir.join(&safe_rel);
    if let Some(p) = out_path.parent() {
        fs::create_dir_all(p).map_err(fmt_err)?;
    }
    let mut out_file = File::create(&out_path).map_err(fmt_err)?;
    stream_inode_to_writer(
        &mut f,
        part_offset,
        sb,
        &inode_raw,
        &mut out_file,
        512 * 1024 * 1024,
    )?;
    out_file.flush().map_err(fmt_err)?;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raid5Detected {
    pub order: [usize; 3],
    pub stripe_kb: usize,
    pub score: u32,
    pub signature: &'static str,
}

fn score_fs_header(head: &[u8]) -> (u32, &'static str) {
    let mut score = 0u32;
    let mut sig = "Raw/Unknown";
    if head.len() >= 520 && &head[512..520] == b"EFI PART" {
        score += 50;
        sig = "GPT (EFI PART)";
    }
    if head.len() >= 512 && head[510] == 0x55 && head[511] == 0xAA {
        score += 20;
        if sig == "Raw/Unknown" {
            sig = "MBR (0x55AA)";
        }
    }
    if head.len() >= 11 && &head[3..11] == b"NTFS    " {
        score += 45;
        sig = "NTFS";
    } else if head.len() >= 11 && &head[3..11] == b"EXFAT   " {
        score += 35;
        sig = "exFAT";
    } else if head.len() >= 36 && &head[32..36] == b"NXSB" {
        score += 45;
        sig = "Apple APFS";
    } else if head.len() >= 1082 && head[1080] == 0x53 && head[1081] == 0xEF {
        score += 40;
        sig = "Linux ext2/3/4";
    }
    (score, sig)
}

/// Pure-Rust RAID-5 Auto-Detector: tests all 6 disk-order permutations × `[16, 32, 64, 128]` KiB
/// stripes (including degraded mode with 1 missing disk) and picks the highest-scoring layout.
pub fn auto_detect_raid5_layout(disks: &[Option<&Path>; 3]) -> Result<Raid5Detected, String> {
    let missing = disks.iter().filter(|d| d.is_none()).count();
    if missing > 1 {
        return Err("Cần tối thiểu 2/3 đĩa để tự dò RAID-5.".to_string());
    }
    const SAMPLE: usize = 256 * 1024;
    let mut raw: [Option<Vec<u8>>; 3] = [None, None, None];
    for i in 0..3 {
        if let Some(p) = disks[i] {
            let mut f = File::open(p).map_err(fmt_err)?;
            let mut buf = vec![0u8; SAMPLE];
            let n = f.read(&mut buf).map_err(fmt_err)?;
            buf.truncate(n.max(4096));
            raw[i] = Some(buf);
        }
    }
    const PERMS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut best: Option<Raid5Detected> = None;
    for perm in PERMS {
        for &stripe_kb in &[64usize, 128, 32, 16] {
            let sb = stripe_kb * 1024;
            let mut stripes: [Vec<u8>; 3] = [vec![0u8; sb], vec![0u8; sb], vec![0u8; sb]];
            let mut miss_slot = None;
            for (slot, &orig) in perm.iter().enumerate() {
                if let Some(ref data) = raw[orig] {
                    let take = sb.min(data.len());
                    stripes[slot][..take].copy_from_slice(&data[..take]);
                } else {
                    miss_slot = Some(slot);
                }
            }
            if let Some(m) = miss_slot {
                let mut recon = vec![0u8; sb];
                for (slot, b) in stripes.iter().enumerate() {
                    if slot != m {
                        for (dst, &src) in recon.iter_mut().zip(b.iter()) {
                            *dst ^= src;
                        }
                    }
                }
                stripes[m] = recon;
            }
            // Left-Symmetric row 0: parity is on disk 2, data starts at disk 0 then disk 1
            let (mut sc, sig) = score_fs_header(&stripes[0]);
            if sc > 0 && miss_slot.is_none() {
                // Verify XOR parity holds for row 0
                let xor_zero =
                    (0..512.min(sb)).all(|j| (stripes[0][j] ^ stripes[1][j] ^ stripes[2][j]) == 0);
                if xor_zero {
                    sc += 25;
                }
            }
            if best.as_ref().is_none_or(|b| sc > b.score) {
                best = Some(Raid5Detected {
                    order: perm,
                    stripe_kb,
                    score: sc,
                    signature: sig,
                });
            }
        }
    }
    best.ok_or_else(|| "Không tìm thấy cấu trúc RAID-5 hợp lệ.".to_string())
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
