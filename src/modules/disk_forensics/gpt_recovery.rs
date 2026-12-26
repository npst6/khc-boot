use crate::modules::platform::{append_app_log, fmt_err};
use crate::modules::updater::Sha256Hasher;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const GPT_SIG: &[u8; 8] = b"EFI PART";
const SECTOR: u64 = 512;
const MAX_ENTRIES_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB safety cap

/// Pure-Rust IEEE 802.3 CRC32 (standard GPT polynomial 0xEDB88320).
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGptHeader {
    pub header_size: u32,
    pub header_crc_ok: bool,
    pub current_lba: u64,
    pub backup_lba: u64,
    pub entries_lba: u64,
    pub num_entries: u32,
    pub entry_size: u32,
    pub entries_crc32: u32,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct GptHealthReport {
    pub primary_valid: bool,
    pub primary_entries_ok: bool,
    pub backup_valid: bool,
    pub backup_entries_ok: bool,
    pub active_partitions: usize,
    pub summary: String,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct GptRecoveryReport {
    pub dry_run: bool,
    pub active_partitions: usize,
    pub summary: String,
}

fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_u64(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

/// Parse and verify the CRC32 of a 512-byte GPT header sector.
pub fn parse_gpt_header(sector: &[u8; 512]) -> Option<ParsedGptHeader> {
    if &sector[0..8] != GPT_SIG {
        return None;
    }
    let header_size = read_u32(sector, 12);
    if !(92..=512).contains(&header_size) {
        return None;
    }
    let stored_crc = read_u32(sector, 16);
    let mut check = sector[..header_size as usize].to_vec();
    check[16..20].fill(0);
    let calc_crc = crc32_ieee(&check);

    Some(ParsedGptHeader {
        header_size,
        header_crc_ok: calc_crc == stored_crc,
        current_lba: read_u64(sector, 24),
        backup_lba: read_u64(sector, 32),
        entries_lba: read_u64(sector, 72),
        num_entries: read_u32(sector, 80),
        entry_size: read_u32(sector, 84),
        entries_crc32: read_u32(sector, 88),
    })
}

fn read_partition_array(
    file: &mut File,
    disk_bytes: u64,
    hdr: &ParsedGptHeader,
) -> Option<(Vec<u8>, usize)> {
    if hdr.entry_size < 128 || hdr.num_entries == 0 {
        return None;
    }
    let total_len = (hdr.num_entries as u64).checked_mul(hdr.entry_size as u64)?;
    if total_len == 0 || total_len > MAX_ENTRIES_BYTES {
        return None;
    }
    let start = hdr.entries_lba.checked_mul(SECTOR)?;
    if start.checked_add(total_len)? > disk_bytes {
        return None;
    }
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut entries = vec![0u8; total_len as usize];
    file.read_exact(&mut entries).ok()?;
    if crc32_ieee(&entries) != hdr.entries_crc32 {
        return None;
    }
    let step = hdr.entry_size as usize;
    let active = entries
        .chunks_exact(step)
        .filter(|e| e[0..16].iter().any(|&b| b != 0))
        .count();
    Some((entries, active))
}

fn read_sector_at(file: &mut File, lba: u64) -> Result<[u8; 512], String> {
    let mut sec = [0u8; 512];
    file.seek(SeekFrom::Start(lba * SECTOR)).map_err(fmt_err)?;
    file.read_exact(&mut sec).map_err(fmt_err)?;
    Ok(sec)
}

/// Inspect both Primary (LBA 1) and Backup (last LBA) GPT headers + partition entry CRC32.
pub fn inspect_gpt_headers(path: &Path) -> Result<GptHealthReport, String> {
    let mut file = File::open(path).map_err(|e| {
        format!(
            "Không mở được {} (cần quyền Admin với ổ vật lý): {e}",
            path.display()
        )
    })?;
    let disk_bytes = file.seek(SeekFrom::End(0)).map_err(fmt_err)?;
    if disk_bytes < SECTOR * 68 {
        return Err("Ổ đĩa / tệp ảnh quá nhỏ để chứa bảng phân vùng GPT (< 34 KB).".to_string());
    }
    let last_lba = (disk_bytes / SECTOR) - 1;

    let p_sec = read_sector_at(&mut file, 1)?;
    let b_sec = read_sector_at(&mut file, last_lba)?;
    let primary = parse_gpt_header(&p_sec);
    let backup = parse_gpt_header(&b_sec);

    let primary_valid = primary.as_ref().is_some_and(|h| h.header_crc_ok);
    let primary_arr = primary
        .as_ref()
        .filter(|h| h.header_crc_ok)
        .and_then(|h| read_partition_array(&mut file, disk_bytes, h));
    let backup_valid = backup.as_ref().is_some_and(|h| h.header_crc_ok);
    let backup_arr = backup
        .as_ref()
        .filter(|h| h.header_crc_ok)
        .and_then(|h| read_partition_array(&mut file, disk_bytes, h));

    let primary_entries_ok = primary_arr.is_some();
    let backup_entries_ok = backup_arr.is_some();
    let active_partitions = primary_arr
        .as_ref()
        .or(backup_arr.as_ref())
        .map(|(_, c)| *c)
        .unwrap_or(0);

    let summary = match (
        primary_valid && primary_entries_ok,
        backup_valid && backup_entries_ok,
    ) {
        (true, true) => format!(
            "GPT KHỎE MẠNH: cả Primary (LBA 1) và Backup (LBA {last_lba}) đều chuẩn CRC32 ({active_partitions} phân vùng)."
        ),
        (false, true) => format!(
            "PHÁT HIỆN HỎNG GPT CHÍNH (LBA 1) — Backup GPT (LBA {last_lba}) CÒN NGUYÊN VẸN ({active_partitions} phân vùng) → Có thể khôi phục!"
        ),
        (true, false) => format!(
            "GPT chính (LBA 1) hợp lệ ({active_partitions} phân vùng), nhưng Backup GPT cuối đĩa bị hỏng CRC32."
        ),
        (false, false) => {
            "Không tìm thấy bảng GPT hợp lệ ở cả LBA 1 và cuối đĩa (có thể ổ MBR hoặc hỏng toàn bộ).".to_string()
        }
    };

    Ok(GptHealthReport {
        primary_valid,
        primary_entries_ok,
        backup_valid,
        backup_entries_ok,
        active_partitions,
        summary,
    })
}

/// Reconstruct and restore Primary GPT (LBA 1 + LBA 2 entries) from a CRC32-verified Backup GPT header.
pub fn recover_gpt_from_backup(path: &Path, dry_run: bool) -> Result<GptRecoveryReport, String> {
    let mut file = if dry_run {
        File::open(path)
    } else {
        OpenOptions::new().read(true).write(true).open(path)
    }
    .map_err(|e| format!("Không mở được {}: {e}", path.display()))?;

    let disk_bytes = file.seek(SeekFrom::End(0)).map_err(fmt_err)?;
    if disk_bytes < SECTOR * 68 {
        return Err("Ổ đĩa / tệp ảnh quá nhỏ để khôi phục GPT (< 34 KB).".to_string());
    }
    let last_lba = (disk_bytes / SECTOR) - 1;
    let backup_sec = read_sector_at(&mut file, last_lba)?;
    let backup_hdr = parse_gpt_header(&backup_sec)
        .filter(|h| h.header_crc_ok)
        .ok_or_else(|| {
            "CHẶN AN TOÀN: Backup GPT Header cuối đĩa không hợp lệ hoặc sai CRC32.".to_string()
        })?;
    let (entries, active_partitions) = read_partition_array(&mut file, disk_bytes, &backup_hdr)
        .ok_or_else(|| {
            "CHẶN AN TOÀN: Bảng phân vùng của Backup GPT sai CRC32 hoặc bị hỏng.".to_string()
        })?;

    // Rebuild Primary GPT header from Backup header: swap current/backup LBA, point entries to LBA 2, recompute CRC32.
    let mut primary_sec = backup_sec;
    primary_sec[24..32].copy_from_slice(&1u64.to_le_bytes()); // current_lba = 1
    primary_sec[32..40].copy_from_slice(&last_lba.to_le_bytes()); // backup_lba = last_lba
    primary_sec[72..80].copy_from_slice(&2u64.to_le_bytes()); // partition_entries_lba = 2
    primary_sec[16..20].fill(0);
    let new_crc = crc32_ieee(&primary_sec[..backup_hdr.header_size as usize]);
    primary_sec[16..20].copy_from_slice(&new_crc.to_le_bytes());

    if !dry_run {
        append_app_log(
            "GPT_RECOVER",
            &format!(
                "Restoring Primary GPT on {} from LBA {last_lba} ({active_partitions} partitions, CRC32=0x{new_crc:08X})",
                path.display()
            ),
        );
        file.seek(SeekFrom::Start(2 * SECTOR)).map_err(fmt_err)?;
        file.write_all(&entries).map_err(fmt_err)?;
        file.seek(SeekFrom::Start(SECTOR)).map_err(fmt_err)?;
        file.write_all(&primary_sec).map_err(fmt_err)?;
        file.sync_all().map_err(fmt_err)?;
    }

    let summary = if dry_run {
        format!(
            "MÔ PHỎNG KHÔI PHỤC GPT ĐẠT: Backup LBA {last_lba} hợp lệ ({active_partitions} phân vùng, Primary CRC32 mới = 0x{new_crc:08X}). Chưa ghi lên ổ."
        )
    } else {
        format!(
            "ĐÃ KHÔI PHỤC GPT CHÍNH (LBA 1 + {active_partitions} phân vùng) từ Backup LBA {last_lba} · CRC32 = 0x{new_crc:08X}!"
        )
    };

    Ok(GptRecoveryReport {
        dry_run,
        active_partitions,
        summary,
    })
}

/// Backup the 512-byte MBR sector (LBA 0) with a fail-closed `.sha256` sidecar (BootICE replacement).
pub fn backup_mbr_sector(disk_path: &Path, out_path: &Path) -> Result<String, String> {
    let mut f = File::open(disk_path)
        .map_err(|e| format!("Không mở được ổ đĩa {}: {e}", disk_path.display()))?;
    let mut mbr = [0u8; 512];
    f.read_exact(&mut mbr).map_err(fmt_err)?;
    if mbr[510] != 0x55 || mbr[511] != 0xAA {
        return Err("LBA 0 không có chữ ký boot MBR hợp lệ (0x55AA).".to_string());
    }
    let parts = (0..4).filter(|i| mbr[446 + i * 16 + 4] != 0).count();
    out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(fs::create_dir_all)
        .transpose()
        .map_err(fmt_err)?;
    fs::write(out_path, mbr).map_err(fmt_err)?;
    let mut h = Sha256Hasher::new();
    h.update(&mbr);
    let sha = h.finalize_hex();
    let sha_path = PathBuf::from(format!("{}.sha256", out_path.display()));
    fs::write(&sha_path, format!("{sha}\n")).map_err(fmt_err)?;
    Ok(format!(
        "ĐÃ SAO LƯU MBR (512B · {parts} phân vùng) -> {} | SHA-256: {}...",
        out_path.display(),
        &sha[..16]
    ))
}

/// Restore a 512-byte MBR backup to LBA 0 with fail-closed `.sha256` integrity verification.
pub fn restore_mbr_sector(
    disk_path: &Path,
    bak_path: &Path,
    dry_run: bool,
) -> Result<String, String> {
    let data = fs::read(bak_path)
        .map_err(|e| format!("Không đọc được tệp sao lưu MBR {}: {e}", bak_path.display()))?;
    if data.len() != 512 || data[510] != 0x55 || data[511] != 0xAA {
        return Err(
            "CHẶN AN TOÀN: Tệp MBR không đúng 512 byte hoặc thiếu chữ ký 0x55AA.".to_string(),
        );
    }
    let sha_path = PathBuf::from(format!("{}.sha256", bak_path.display()));
    let expected = fs::read_to_string(&sha_path)
        .map_err(|_| "CHẶN AN TOÀN: Thiếu tệp kiểm chứng .sha256 đi kèm tệp MBR.".to_string())?;
    let expected_hex = expected.split_whitespace().next().unwrap_or("");
    let mut h = Sha256Hasher::new();
    h.update(&data);
    let actual = h.finalize_hex();
    if actual != expected_hex {
        return Err(format!(
            "CHẶN TOÀN VẸN MBR: SHA-256 không khớp (kỳ vọng {expected_hex}, thực tế {actual})."
        ));
    }
    if !dry_run {
        append_app_log(
            "MBR_RESTORE",
            &format!(
                "Restoring 512B MBR to {} from {} (SHA-256={actual})",
                disk_path.display(),
                bak_path.display()
            ),
        );
        let mut dst = OpenOptions::new()
            .read(true)
            .write(true)
            .open(disk_path)
            .map_err(|e| format!("Không mở ghi ổ đĩa {}: {e}", disk_path.display()))?;
        dst.seek(SeekFrom::Start(0)).map_err(fmt_err)?;
        dst.write_all(&data).map_err(fmt_err)?;
        dst.sync_all().map_err(fmt_err)?;
    }
    Ok(if dry_run {
        format!(
            "MÔ PHỎNG KHÔI PHỤC MBR ĐẠT (512B · SHA-256 khớp 100%: {}...). Chưa ghi lên ổ.",
            &actual[..16]
        )
    } else {
        format!(
            "ĐÃ KHÔI PHỤC MBR (LBA 0) thành công vào {} · SHA-256 khớp 100%!",
            disk_path.display()
        )
    })
}

/// Read-only Pure-Rust Linux `ext2/ext3/ext4` Superblock Inspector (offset 1024).
pub fn inspect_ext4_superblock(path: &Path) -> Result<String, String> {
    let mut f = File::open(path)
        .map_err(|e| format!("Không mở được phân vùng/ảnh {}: {e}", path.display()))?;
    f.seek(SeekFrom::Start(1024)).map_err(fmt_err)?;
    let mut sb = [0u8; 256];
    f.read_exact(&mut sb).map_err(fmt_err)?;
    let magic = u16::from_le_bytes([sb[56], sb[57]]);
    if magic != 0xEF53 {
        return Err(format!(
            "Không phải phân vùng Linux ext2/ext3/ext4 (magic tại offset 1080 = 0x{magic:04X}, cần 0xEF53)."
        ));
    }
    let blocks_lo = read_u32(&sb, 4) as u64;
    let free_lo = read_u32(&sb, 12) as u64;
    let log_blk = read_u32(&sb, 24).min(6);
    let block_size = 1024u64 << log_blk;
    let total_gb = (blocks_lo.saturating_mul(block_size)) as f64 / (1024.0 * 1024.0 * 1024.0);
    let free_gb = (free_lo.saturating_mul(block_size)) as f64 / (1024.0 * 1024.0 * 1024.0);
    let state = u16::from_le_bytes([sb[58], sb[59]]);
    let state_txt = if state == 1 {
        "Sạch (Clean)"
    } else {
        "Cảnh báo/Chưa unmount sạch"
    };
    let label = String::from_utf8_lossy(&sb[120..136])
        .trim_end_matches('\0')
        .to_string();
    let last_mnt = String::from_utf8_lossy(&sb[136..200])
        .trim_end_matches('\0')
        .to_string();
    Ok(format!(
        "LINUX EXT2/3/4 HỢP LỆ (0xEF53) · Nhãn: '{}' · Dung lượng: {:.2} GB (Trống: {:.2} GB) · Block: {}B · Trạng thái: {} · Mount gần nhất: '{}'",
        if label.is_empty() { "(Không tên)" } else { &label },
        total_gb,
        free_gb,
        block_size,
        state_txt,
        if last_mnt.is_empty() { "/" } else { &last_mnt }
    ))
}

/// Pure-Rust read-only inspector for Apple APFS (`NXSB`), Windows ReFS (`ReFS`),
/// Linux Software RAID (`mdadm` v1.2 `0xA92B4EFC`), and Windows Dynamic Disk / RAID (`LDM PRIVHEAD`).
pub fn inspect_advanced_fs_or_raid_bytes(buf: &[u8]) -> Result<String, String> {
    if buf.len() >= 104 && &buf[32..36] == b"NXSB" {
        let block_size = read_u32(buf, 36) as u64;
        let block_count = read_u64(buf, 40);
        let total_gb = (block_count.saturating_mul(block_size)) as f64 / (1024.0 * 1024.0 * 1024.0);
        return Ok(format!(
            "APPLE APFS CONTAINER (NXSB) · Block: {}B · Tổng: {:.2} GB ({block_count} blocks) · Lưu ý: chỉ đọc để chẩn đoán ổ Mac/Apple.",
            block_size, total_gb
        ));
    }
    if buf.len() >= 64 && &buf[3..7] == b"ReFS" {
        let total_sec = read_u64(buf, 24);
        let bps = read_u32(buf, 32) as u64;
        let spc = read_u32(buf, 36) as u64;
        let total_gb = (total_sec.saturating_mul(bps)) as f64 / (1024.0 * 1024.0 * 1024.0);
        return Ok(format!(
            "WINDOWS ReFS VOLUME · Sector: {bps}B · Cluster: {}B · Dung lượng: {:.2} GB",
            bps.saturating_mul(spc),
            total_gb
        ));
    }
    if buf.len() >= 4192 && read_u32(buf, 4096) == 0xA92B_4EFC {
        let level = i32::from_le_bytes([buf[4168], buf[4169], buf[4170], buf[4171]]);
        let chunk_kb = (read_u32(buf, 4184) as u64) / 2;
        let raid_disks = read_u32(buf, 4188);
        let name = String::from_utf8_lossy(&buf[4128..4160])
            .trim_end_matches('\0')
            .to_string();
        let name_show = if name.is_empty() {
            "(Không tên)"
        } else {
            &name
        };
        return Ok(format!(
            "LINUX MDADM RAID v1.2 · Tên mảng: '{name_show}' · RAID-{level} · {raid_disks} ổ · Chunk: {chunk_kb} KB"
        ));
    }
    if buf.len() >= 3104 && &buf[3072..3080] == b"PRIVHEAD" {
        return Ok(
            "WINDOWS DYNAMIC DISK / SOFTWARE RAID (LDM PRIVHEAD tại Sector 6) · CẢNH BÁO: Không ghi đè bảng MBR trực tiếp!"
                .to_string(),
        );
    }
    Err(
        "Không phát hiện chữ ký APFS (NXSB), ReFS, Linux RAID (mdadm v1.2) hay Windows Dynamic Disk (LDM) trong 8 KB đầu."
            .to_string(),
    )
}

/// Read up to 8 KB from a raw disk/partition/image and inspect for APFS, ReFS, or RAID metadata.
pub fn inspect_advanced_fs_or_raid(path: &Path) -> Result<String, String> {
    let mut f = File::open(path)
        .map_err(|e| format!("Không mở được phân vùng/ảnh {}: {e}", path.display()))?;
    let mut buf = vec![0u8; 8192];
    let n = f.read(&mut buf).map_err(fmt_err)?;
    buf.truncate(n);
    inspect_advanced_fs_or_raid_bytes(&buf)
}
