use super::{be16, be32, be64, le16, le32, le64, read_exact_at as read_at};
use crate::modules::platform::{fmt_err, sanitize_rel_path};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

/// File or volume entry discovered inside a macOS HFS+ or APFS container (pure Rust,
/// read-only, 0 kernel drivers — works directly inside Windows / WinPE / Linux / macOS).
#[derive(Debug, Clone)]
pub struct AppleFsEntry {
    pub fs_kind: &'static str,
    pub id: u64,
    pub path: String,
    pub size_bytes: u64,
    /// Physical `(byte_offset, byte_len)` extents inside the source disk/image.
    pub extents: Vec<(u64, u64)>,
}

/// Summary of an Apple HFS+ or APFS container/volume discovered at `part_offset`.
#[derive(Debug, Clone)]
pub struct AppleFsSummary {
    pub info: String,
    pub files: Vec<AppleFsEntry>,
}

type RawHfsFile = (u32, String, u64, u64, Vec<(u64, u64)>);

/// Parses an HFS+ (`H+`) or HFSX (`HX`) volume header + Catalog B-Tree leaf nodes.
fn browse_hfs_plus(
    f: &mut File,
    part_offset: u64,
    vh: &[u8; 512],
    filter_low: &str,
    max_entries: usize,
) -> Result<AppleFsSummary, String> {
    let block_size = be32(vh, 40) as u64;
    let total_blocks = be32(vh, 44) as u64;
    if !(512..=1_048_576).contains(&block_size) || !block_size.is_power_of_two() {
        return Err(format!("HFS+ block_size không hợp lệ: {block_size}"));
    }
    // Catalog File HFSPlusForkData starts at offset 272 in Volume Header
    let cat_logical_size = be64(vh, 272).min(32 * 1024 * 1024);
    let mut cat_bytes = Vec::with_capacity(cat_logical_size as usize);
    for i in 0..8 {
        let eo = 272 + 16 + i * 8;
        let start_blk = be32(vh, eo) as u64;
        let blk_cnt = be32(vh, eo + 4) as u64;
        if blk_cnt == 0 || cat_bytes.len() as u64 >= cat_logical_size {
            break;
        }
        let need = ((blk_cnt * block_size) as usize)
            .min((cat_logical_size as usize).saturating_sub(cat_bytes.len()));
        let mut chunk = vec![0u8; need];
        read_at(f, part_offset + start_blk * block_size, &mut chunk)?;
        cat_bytes.extend_from_slice(&chunk);
    }
    if cat_bytes.len() < 512 {
        return Err("Catalog B-Tree của HFS+ quá nhỏ hoặc bị hỏng.".to_string());
    }
    // B-Tree Header Node (node 0): descriptor is 14 bytes, BTHeaderRec follows at +14
    let node_size = be16(&cat_bytes, 14 + 18) as usize; // offset 32
    if !(512..=65536).contains(&node_size) || !node_size.is_power_of_two() {
        return Err(format!("HFS+ B-Tree node_size không hợp lệ: {node_size}"));
    }

    let mut folders: HashMap<u32, (u32, String)> = HashMap::new();
    let mut raw_files: Vec<RawHfsFile> = Vec::new();
    let total_nodes = cat_bytes.len() / node_size;

    for n in 0..total_nodes {
        let node = &cat_bytes[n * node_size..(n + 1) * node_size];
        if node[8] != 0xFF {
            continue; // only Leaf nodes (kind = -1 = 0xFF)
        }
        let num_recs = be16(node, 10) as usize;
        for r in 0..num_recs {
            let off_pos = node_size.saturating_sub((r + 1) * 2);
            if off_pos + 2 > node_size {
                break;
            }
            let rec_off = be16(node, off_pos) as usize;
            if rec_off + 10 > node_size {
                continue;
            }
            let key_len = be16(node, rec_off) as usize;
            if key_len < 6 || rec_off + 2 + key_len + 2 > node_size {
                continue;
            }
            let parent_id = be32(node, rec_off + 2);
            let name_chars = be16(node, rec_off + 6) as usize;
            let name_bytes_end = rec_off + 8 + name_chars * 2;
            if name_bytes_end > rec_off + 2 + key_len {
                continue;
            }
            let mut u16s = Vec::with_capacity(name_chars);
            for ci in 0..name_chars {
                u16s.push(be16(node, rec_off + 8 + ci * 2));
            }
            let name = String::from_utf16_lossy(&u16s);
            let data_off = rec_off + 2 + key_len + (key_len & 1);
            if data_off + 12 > node_size {
                continue;
            }
            let rec_type = be16(node, data_off);
            if rec_type == 0x0001 {
                // HFSPlusCatalogFolder: folderID at data_off + 8
                let folder_id = be32(node, data_off + 8);
                folders.insert(folder_id, (parent_id, name));
            } else if rec_type == 0x0002 && data_off + 168 <= node_size {
                // HFSPlusCatalogFile: fileID at +8, dataFork at +88 (80 bytes)
                let file_id = be32(node, data_off + 8) as u64;
                let logical_size = be64(node, data_off + 88);
                let mut exts = Vec::new();
                for ei in 0..8 {
                    let eo = data_off + 88 + 16 + ei * 8;
                    let sb = be32(node, eo) as u64;
                    let bc = be32(node, eo + 4) as u64;
                    if bc == 0 {
                        break;
                    }
                    exts.push((part_offset + sb * block_size, bc * block_size));
                }
                raw_files.push((parent_id, name, file_id, logical_size, exts));
            }
        }
    }

    let mut files = Vec::new();
    for (parent_id, name, file_id, logical_size, exts) in raw_files {
        let mut parts = vec![name];
        let mut cur = parent_id;
        for _ in 0..16 {
            if cur <= 2 {
                break;
            }
            if let Some((p, n)) = folders.get(&cur) {
                parts.push(n.clone());
                cur = *p;
            } else {
                break;
            }
        }
        parts.reverse();
        let rel = parts.join("/");
        if filter_low.is_empty() || rel.to_ascii_lowercase().contains(filter_low) {
            files.push(AppleFsEntry {
                fs_kind: "HFS+",
                id: file_id,
                path: rel,
                size_bytes: logical_size,
                extents: exts,
            });
            if files.len() >= max_entries {
                break;
            }
        }
    }

    let cap_gb = (total_blocks as f64 * block_size as f64) / (1024.0 * 1024.0 * 1024.0);
    Ok(AppleFsSummary {
        info: format!(
            "macOS HFS+ · Block {} B · Dung lượng {:.2} GB · Tìm thấy {} tệp",
            block_size,
            cap_gb,
            files.len()
        ),
        files,
    })
}

/// Resolves a physical block address from an APFS Object Map (`omap_phys_t` -> `omap_tree_oid` B-Tree).
/// Allows locating APFS volume superblocks (`APSB`) anywhere on multi-TB containers without linear scanning.
fn resolve_apfs_omap_paddr(
    f: &mut File,
    part_offset: u64,
    block_size: u64,
    omap_phys_blk: u64,
    target_oid: u64,
) -> Option<u64> {
    if omap_phys_blk == 0 || target_oid == 0 {
        return None;
    }
    let mut blk = vec![0u8; block_size as usize];
    read_at(f, part_offset + omap_phys_blk * block_size, &mut blk).ok()?;
    // omap_phys_t: om_tree_oid at offset 48 (after 32B obj_phys_t + 16B flags/snap/tree_type/snap_type)
    let tree_blk = le64(&blk, 48);
    if tree_blk == 0 {
        return None;
    }
    let mut cur_blk = tree_blk;
    for _ in 0..8 {
        read_at(f, part_offset + cur_blk * block_size, &mut blk).ok()?;
        let btn_flags = le16(&blk, 32);
        let btn_level = le16(&blk, 34);
        let btn_nkeys = le32(&blk, 36) as usize;
        if btn_nkeys == 0 || btn_nkeys > 512 {
            return None;
        }
        let toc_off = 56 + le16(&blk, 40) as usize;
        let toc_len = le16(&blk, 42) as usize;
        let key_area = toc_off + toc_len;
        let val_end = if (btn_flags & 0x0001) != 0 {
            block_size as usize - 40
        } else {
            block_size as usize
        };
        let is_fixed = (btn_flags & 0x0004) != 0;
        let entry_sz = if is_fixed { 4 } else { 8 };
        let mut best_child: Option<u64> = None;
        let mut found_paddr: Option<u64> = None;
        for ki in 0..btn_nkeys {
            let te = toc_off + ki * entry_sz;
            if te + entry_sz > key_area || key_area > val_end {
                break;
            }
            let (k_off, v_off) = if is_fixed {
                (le16(&blk, te) as usize, le16(&blk, te + 2) as usize)
            } else {
                (le16(&blk, te) as usize, le16(&blk, te + 4) as usize)
            };
            let kp = key_area + k_off;
            if kp + 16 > val_end || v_off == 0 || v_off > val_end {
                continue;
            }
            let vp = val_end - v_off;
            let k_oid = le64(&blk, kp);
            if btn_level == 0 {
                if k_oid == target_oid && vp + 16 <= val_end {
                    // omap_val_t: flags(4), size(4), paddr(8)
                    found_paddr = Some(le64(&blk, vp + 8));
                }
            } else if k_oid <= target_oid && vp + 8 <= val_end {
                best_child = Some(le64(&blk, vp));
            }
        }
        if btn_level == 0 {
            return found_paddr;
        }
        cur_blk = best_child?;
    }
    None
}

/// Parses an APFS container (`NXSB`) — extracts container capacity, all APFS volume names (`APSB`),
/// encryption status, and unencrypted file entries (inode/drec/extent B-Tree leaf nodes) directly
/// inside WinPE/Windows with 0 kernel drivers.
fn browse_apfs_container(
    f: &mut File,
    part_offset: u64,
    nx: &[u8; 4096],
    filter_low: &str,
    max_entries: usize,
) -> Result<AppleFsSummary, String> {
    let block_size = le32(nx, 36) as u64;
    let block_count = le64(nx, 40);
    if !(4096..=65536).contains(&block_size) || !block_size.is_power_of_two() {
        return Err(format!("APFS block_size không hợp lệ: {block_size}"));
    }

    let file_len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let total_avail_blocks = file_len.saturating_sub(part_offset) / block_size;
    // Scan up to 65,536 blocks (256 MiB for 4 KiB blocks) in 1 MiB sequential batches to stay fast & < 2 MiB RAM
    let max_scan_blocks = total_avail_blocks.min(65_536);
    let mut vol_names: Vec<String> = Vec::new();
    let mut encrypted_vols = 0usize;

    // Step 1: Walk Container OMAP (`nx_omap_oid` at +160, `nx_fs_oid[]` at +184) to discover APFS
    // volumes located anywhere on multi-TB containers beyond the 256 MiB prefix window.
    let nx_omap_oid = le64(nx, 160);
    if nx_omap_oid > 0 {
        let mut vblk = vec![0u8; block_size as usize];
        for vi in 0..8 {
            let fs_oid = le64(nx, 184 + vi * 8);
            if fs_oid == 0 {
                break;
            }
            if let Some(paddr) =
                resolve_apfs_omap_paddr(f, part_offset, block_size, nx_omap_oid, fs_oid)
            {
                if read_at(f, part_offset + paddr * block_size, &mut vblk).is_ok()
                    && &vblk[32..36] == b"APSB"
                {
                    if (le64(&vblk, 72) & 0x01) == 0 {
                        encrypted_vols += 1;
                    }
                    if vblk.len() >= 768 {
                        let raw_name = &vblk[704..768];
                        let end = raw_name
                            .iter()
                            .position(|&b| b == 0)
                            .unwrap_or(raw_name.len());
                        let vname = String::from_utf8_lossy(&raw_name[..end]).trim().to_string();
                        if !vname.is_empty() && !vol_names.contains(&vname) {
                            vol_names.push(vname);
                        }
                    }
                }
            }
        }
    }

    // Collect APFS File-System B-Tree records across scanned blocks:
    // dir_entries: (parent_oid, child_oid, name), extents: oid -> Vec<(phys_off, len)>, sizes: oid -> u64
    let mut dir_entries: Vec<(u64, u64, String)> = Vec::new();
    let mut file_extents: HashMap<u64, Vec<(u64, u64)>> = HashMap::new();
    let mut inode_sizes: HashMap<u64, u64> = HashMap::new();
    let mut dir_names: HashMap<u64, (u64, String)> = HashMap::new();

    let batch_blocks = (1024 * 1024 / block_size).max(1);
    let mut batch_buf = vec![0u8; (batch_blocks * block_size) as usize];
    let mut cur_bi = 1u64;
    while cur_bi < max_scan_blocks {
        let count = batch_blocks.min(max_scan_blocks - cur_bi);
        let byte_len = (count * block_size) as usize;
        if read_at(
            f,
            part_offset + cur_bi * block_size,
            &mut batch_buf[..byte_len],
        )
        .is_err()
        {
            break;
        }
        for sub in 0..(count as usize) {
            let blk = &batch_buf[sub * (block_size as usize)..(sub + 1) * (block_size as usize)];
            // Check for APFS Volume Superblock ("APSB" at +32)
            if &blk[32..36] == b"APSB" {
                let flags = le64(blk, 72);
                if (flags & 0x01) == 0 {
                    // Bit 0 clear = encrypted in APFS (APFS_FS_UNENCRYPTED = 0x1)
                    encrypted_vols += 1;
                }
                if blk.len() >= 768 {
                    let raw_name = &blk[704..768];
                    let end = raw_name
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(raw_name.len());
                    let vname = String::from_utf8_lossy(&raw_name[..end]).trim().to_string();
                    if !vname.is_empty() && !vol_names.contains(&vname) {
                        vol_names.push(vname);
                    }
                }
                continue;
            }

            // Check for APFS B-Tree Leaf Node (o_type low 16 bits == 0x0002/0x0003, o_subtype == 0x000E = FSTREE)
            let o_type = le32(blk, 24) & 0xFFFF;
            let o_subtype = le32(blk, 28);
            if (o_type == 0x0002 || o_type == 0x0003) && o_subtype == 0x000E {
                let btn_flags = le16(blk, 32);
                let btn_level = le16(blk, 34);
                let btn_nkeys = le32(blk, 36) as usize;
                if (btn_flags & 0x0002) == 0 || btn_level != 0 || btn_nkeys == 0 || btn_nkeys > 256
                {
                    continue;
                }
                let toc_off = 56 + le16(blk, 40) as usize;
                let toc_len = le16(blk, 42) as usize;
                let key_area = toc_off + toc_len;
                let val_end = if (btn_flags & 0x0001) != 0 {
                    block_size as usize - 40 // root node has btree_info_t trailer (40 bytes)
                } else {
                    block_size as usize
                };
                let is_fixed = (btn_flags & 0x0004) != 0;
                let entry_sz = if is_fixed { 4 } else { 8 };
                for ki in 0..btn_nkeys {
                    let te = toc_off + ki * entry_sz;
                    if te + entry_sz > key_area || key_area > val_end {
                        break;
                    }
                    let (k_off, k_len, v_off, v_len) = if is_fixed {
                        (
                            le16(blk, te) as usize,
                            8usize,
                            le16(blk, te + 2) as usize,
                            8usize,
                        )
                    } else {
                        (
                            le16(blk, te) as usize,
                            le16(blk, te + 2) as usize,
                            le16(blk, te + 4) as usize,
                            le16(blk, te + 6) as usize,
                        )
                    };
                    let kp = key_area + k_off;
                    if kp + k_len > val_end || k_len < 8 || v_off == 0 || v_off > val_end {
                        continue;
                    }
                    let vp = val_end - v_off;
                    if vp + v_len > val_end {
                        continue;
                    }
                    let obj_id_and_type = le64(blk, kp);
                    let rec_type = (obj_id_and_type >> 60) as u8;
                    let oid = obj_id_and_type & 0x0FFF_FFFF_FFFF_FFFF;

                    match rec_type {
                        // 3 = APFS_TYPE_INODE
                        3 if v_len >= 92 => {
                            let uncomp_sz = le64(blk, vp + 72);
                            if uncomp_sz > 0 {
                                inode_sizes.insert(oid, uncomp_sz);
                            }
                        }
                        // 8 = APFS_TYPE_FILE_EXTENT
                        8 if v_len >= 16 => {
                            let len_and_flags = le64(blk, vp);
                            let ext_len = len_and_flags & 0x00FF_FFFF_FFFF_FFFF;
                            let phys_blk = le64(blk, vp + 8);
                            if ext_len > 0 && phys_blk > 0 {
                                file_extents
                                    .entry(oid)
                                    .or_default()
                                    .push((part_offset + phys_blk * block_size, ext_len));
                            }
                        }
                        // 9 = APFS_TYPE_DIR_REC (drec_hashed_key: 8B hdr + 4B name_len_hash + UTF-8 name)
                        9 if k_len >= 13 && v_len >= 18 => {
                            let name_len = (le32(blk, kp + 8) & 0x03FF) as usize;
                            let n_start = kp + 12;
                            let n_end = (n_start + name_len).min(kp + k_len);
                            let raw_n = &blk[n_start..n_end];
                            let trimmed = raw_n.strip_suffix(&[0]).unwrap_or(raw_n);
                            let name = String::from_utf8_lossy(trimmed).into_owned();
                            let child_id = le64(blk, vp);
                            let flags = le16(blk, vp + 16) & 0x0F;
                            if !name.is_empty() {
                                if flags == 4 {
                                    // DT_DIR
                                    dir_names.insert(child_id, (oid, name));
                                } else {
                                    dir_entries.push((oid, child_id, name));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        cur_bi += count;
    }

    let mut files = Vec::new();
    for (parent_id, child_id, name) in dir_entries {
        let mut parts = vec![name];
        let mut cur = parent_id;
        for _ in 0..16 {
            if let Some((p, n)) = dir_names.get(&cur) {
                parts.push(n.clone());
                cur = *p;
            } else {
                break;
            }
        }
        parts.reverse();
        let rel = parts.join("/");
        if filter_low.is_empty() || rel.to_ascii_lowercase().contains(filter_low) {
            let exts = file_extents.get(&child_id).cloned().unwrap_or_default();
            let ext_sum: u64 = exts.iter().map(|(_, l)| *l).sum();
            let sz = inode_sizes.get(&child_id).copied().unwrap_or(ext_sum);
            files.push(AppleFsEntry {
                fs_kind: "APFS",
                id: child_id,
                path: rel,
                size_bytes: sz,
                extents: exts,
            });
            if files.len() >= max_entries {
                break;
            }
        }
    }

    let cap_gb = (block_count as f64 * block_size as f64) / (1024.0 * 1024.0 * 1024.0);
    let vols_str = if vol_names.is_empty() {
        "Không rõ tên volume".to_string()
    } else {
        vol_names.join(", ")
    };
    let enc_note = if encrypted_vols > 0 {
        format!(" · {encrypted_vols} volume có mã hóa FileVault")
    } else {
        String::new()
    };
    Ok(AppleFsSummary {
        info: format!(
            "macOS APFS (NXSB) · Block {} B · {:.2} GB · Volumes: [{}]{} · Tìm thấy {} tệp",
            block_size,
            cap_gb,
            vols_str,
            enc_note,
            files.len()
        ),
        files,
    })
}

/// Auto-detects macOS APFS (`NXSB`) or HFS+ (`H+` / `HX`) at `part_offset` and lists readable files
/// directly inside WinPE / Windows / Linux / macOS without any kernel driver.
pub fn browse_apple_fs(
    source: &str,
    part_offset: u64,
    filter: &str,
    max_entries: usize,
) -> Result<AppleFsSummary, String> {
    let mut f =
        File::open(source).map_err(|e| format!("Không mở được nguồn macOS {source}: {e}"))?;
    let filter_low = filter.trim().to_ascii_lowercase();

    // 1) Check APFS NXSB superblock at part_offset (4096 bytes, magic "NXSB" at +32)
    let mut nx = [0u8; 4096];
    if read_at(&mut f, part_offset, &mut nx).is_ok() && &nx[32..36] == b"NXSB" {
        return browse_apfs_container(&mut f, part_offset, &nx, &filter_low, max_entries);
    }

    // 2) Check HFS+ / HFSX Volume Header at part_offset + 1024 (magic "H+" or "HX")
    let mut vh = [0u8; 512];
    if read_at(&mut f, part_offset + 1024, &mut vh).is_ok()
        && (&vh[0..2] == b"H+" || &vh[0..2] == b"HX")
    {
        return browse_hfs_plus(&mut f, part_offset, &vh, &filter_low, max_entries);
    }

    Err(
        "Không thấy chữ ký macOS APFS (NXSB) hoặc HFS+ (H+/HX) tại offset này. Hãy kiểm tra Offset phân vùng (LBA × 512)!"
            .to_string(),
    )
}

/// Extracts a single file from a macOS HFS+ or APFS volume into `dest_dir` (read-only & path-traversal safe).
pub fn extract_apple_fs_file(
    source: &str,
    entry: &AppleFsEntry,
    dest_dir: &Path,
) -> Result<PathBuf, String> {
    if entry.extents.is_empty() {
        return Err(format!(
            "Tệp '{}' không có extent vật lý đọc được (có thể đang mã hóa FileVault hoặc rỗng).",
            entry.path
        ));
    }
    let mut f =
        File::open(source).map_err(|e| format!("Không mở được nguồn macOS {source}: {e}"))?;
    let target_len = (entry.size_bytes as usize).min(64 * 1024 * 1024);
    let mut out_bytes = Vec::with_capacity(target_len);
    for &(off, len) in &entry.extents {
        let rem = target_len.saturating_sub(out_bytes.len());
        if rem == 0 {
            break;
        }
        let take = (len as usize).min(rem);
        let mut chunk = vec![0u8; take];
        read_at(&mut f, off, &mut chunk)?;
        out_bytes.extend_from_slice(&chunk);
    }

    let safe_rel = sanitize_rel_path(&entry.path, &format!("apple_file_{}.bin", entry.id));
    let out_path = dest_dir.join(&safe_rel);
    if let Some(p) = out_path.parent() {
        fs::create_dir_all(p).map_err(fmt_err)?;
    }
    fs::write(&out_path, &out_bytes).map_err(fmt_err)?;
    Ok(out_path)
}
