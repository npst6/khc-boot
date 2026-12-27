mod apple_fs;
mod ext4_browser;
mod fat_recovery;
mod gpt_recovery;
mod hex_inspector;
mod imaging;
mod khc_image;
pub(crate) mod ntfs;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests;

use crate::modules::platform::{default_user_dir, lock_mut};
use apple_fs::{browse_apple_fs, extract_apple_fs_file, AppleFsEntry};
use ext4_browser::{
    browse_ext4_files, extract_ext4_file, reassemble_raid0_two_disks, reassemble_raid5_disks,
    rescue_bad_disk_multipass, Ext4FileEntry,
};
use fat_recovery::{run_fat_exfat_undelete, run_lost_partition_scan};
use gpt_recovery::{
    backup_mbr_sector, inspect_advanced_fs_or_raid, inspect_ext4_superblock, inspect_gpt_headers,
    recover_gpt_from_backup, restore_mbr_sector,
};
use hex_inspector::{inspect_image_container, read_sector_hex};
use imaging::{carve_from_path, create_verified_image, format_carve_status};
use khc_image::{
    browse_khc_image_files, create_compressed_image, extract_khc_image_file,
    restore_or_verify_khc_image_with_base, KhcImageFileEntry,
};
use ntfs::{export_mft_list_csv, preview_bytes_text_or_hex, run_ntfs_mft_undelete};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::thread;
use std::time::Instant;

pub use fat_recovery::{FatDeletedEntry, FoundPartition};
pub use ntfs::MftDeletedEntry;

/// Shared read-only exact file reader & endian decoders for filesystem/RAID parsers.
pub(super) fn read_exact_at(f: &mut File, offset: u64, buf: &mut [u8]) -> Result<(), String> {
    f.seek(SeekFrom::Start(offset))
        .map_err(crate::modules::platform::fmt_err)?;
    f.read_exact(buf).map_err(crate::modules::platform::fmt_err)
}
#[inline]
pub(super) fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
#[inline]
pub(super) fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
#[inline]
pub(super) fn le64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([
        b[o],
        b[o + 1],
        b[o + 2],
        b[o + 3],
        b[o + 4],
        b[o + 5],
        b[o + 6],
        b[o + 7],
    ])
}
#[inline]
pub(super) fn be16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}
#[inline]
pub(super) fn be32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
#[inline]
pub(super) fn be64(b: &[u8], o: usize) -> u64 {
    u64::from_be_bytes([
        b[o],
        b[o + 1],
        b[o + 2],
        b[o + 3],
        b[o + 4],
        b[o + 5],
        b[o + 6],
        b[o + 7],
    ])
}

/// Clinical read-latency classification for each scanned disk block (Victoria / HD Tune style).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockGrade {
    Fast,     // < 5 ms (Healthy NVMe / SSD)
    Good,     // 5..20 ms
    Normal,   // 20..50 ms (Healthy HDD)
    Slow,     // 50..200 ms (Aging / Weak)
    Degraded, // 200..500 ms (Warning)
    Bad,      // >= 500 ms or I/O Read Error
}

impl BlockGrade {
    pub fn from_ms(ms: f64) -> Self {
        if ms < 5.0 {
            Self::Fast
        } else if ms < 20.0 {
            Self::Good
        } else if ms < 50.0 {
            Self::Normal
        } else if ms < 200.0 {
            Self::Slow
        } else if ms < 500.0 {
            Self::Degraded
        } else {
            Self::Bad
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SurfaceStats {
    pub blocks_scanned: usize,
    pub total_blocks: usize,
    pub fast: usize,
    pub good: usize,
    pub normal: usize,
    pub slow: usize,
    pub degraded: usize,
    pub bad: usize,
    pub speed_mb_s: f64,
    pub blocks: Vec<BlockGrade>,
}

#[derive(Debug, Clone)]
pub struct CarvedFile {
    pub kind: &'static str,
    pub offset: u64,
    pub size_bytes: usize,
    pub saved_path: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct SharedForensics {
    pub(super) busy: bool,
    pub(super) progress_pct: f32,
    pub(super) status: String,
    pub(super) surface: SurfaceStats,
    pub(super) carved: Vec<CarvedFile>,
    pub(super) mft_recovered: Vec<MftDeletedEntry>,
    pub(super) fat_recovered: Vec<FatDeletedEntry>,
    pub(super) found_partitions: Vec<FoundPartition>,
    pub(super) image_sha256: String,
    pub(super) hex_dump: String,
    pub(super) khc_browse_files: Vec<KhcImageFileEntry>,
    pub(super) ext4_files: Vec<Ext4FileEntry>,
    pub(super) apple_files: Vec<AppleFsEntry>,
}

pub struct DiskForensicsState {
    // Surface Scanner
    pub scan_source: String,
    pub scan_limit_mb: usize,

    // Deleted File Carver
    pub carve_source: String,
    pub carve_dest: String,
    pub carve_limit_mb: usize,
    pub carve_max_files: usize,

    // Read-Only NTFS $MFT Undelete (preserves original filename & folder tree + dry-run/filter)
    pub mft_volume: String,
    pub mft_dest: String,
    pub mft_filter: String,
    pub mft_max_records: usize,

    // Read-Only FAT32 / exFAT Undelete (USB / SD Card) & Lost Partition Scanner + GPT Recovery
    pub fat_volume: String,
    pub fat_dest: String,
    pub fat_limit_mb: usize,
    pub part_scan_source: String,
    pub part_scan_limit_mb: usize,
    pub mbr_backup_path: String,
    pub confirm_gpt_write: bool,
    pub hex_source: String,
    pub hex_lba: u64,
    pub hex_sectors: usize,

    // Verified Disk/Partition Image (.img / .khcimg + .sha256)
    pub img_source: String,
    pub img_dest: String,
    pub img_restore_dest: String,
    pub img_base_raw: String,
    pub img_limit_mb: usize,
    pub confirm_img_write: bool,
    pub khc_browse_filter: String,
    pub khc_extract_dest: String,
    pub ext4_source: String,
    pub ext4_part_offset: u64,
    pub ext4_filter: String,
    pub raid_disk0: String,
    pub raid_disk1: String,
    pub raid_disk2: String,
    pub raid_stripe_kb: usize,
    pub raid_limit_mb: usize,
    pub raid_out_img: String,
    pub bad_rescue_mapfile: String,
    pub apple_source: String,
    pub apple_part_offset: u64,
    pub apple_filter: String,
    pub vault_src: String,
    pub vault_dst: String,
    pub vault_password: String,
    pub vault_show_pw: bool,

    cancel: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedForensics>>,
}

impl Default for DiskForensicsState {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        let default_src = "\\\\.\\PhysicalDrive0".to_string();
        #[cfg(target_os = "macos")]
        let default_src = "/dev/rdisk0".to_string();
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let default_src = "/dev/sda".to_string();
        #[cfg(target_os = "windows")]
        let mft_volume = "\\\\.\\D:".to_string();
        #[cfg(not(target_os = "windows"))]
        let mft_volume = "/dev/sda2".to_string();
        Self {
            scan_source: default_src.clone(),
            scan_limit_mb: 256,
            carve_source: default_src.clone(),
            carve_dest: default_user_dir("KHC-Boot-Carved"),
            carve_limit_mb: 256,
            carve_max_files: 200,
            mft_volume: mft_volume.clone(),
            mft_dest: default_user_dir("KHC-Boot-MFT-Undelete"),
            mft_filter: String::new(),
            mft_max_records: 50_000,
            fat_volume: mft_volume,
            fat_dest: default_user_dir("KHC-Boot-FAT-Undelete"),
            fat_limit_mb: 64,
            part_scan_source: default_src.clone(),
            part_scan_limit_mb: 64,
            mbr_backup_path: default_user_dir("KHC-Boot-MBR.khcmbr"),
            confirm_gpt_write: false,
            hex_source: default_src.clone(),
            hex_lba: 0,
            hex_sectors: 1,
            img_source: default_src,
            img_dest: default_user_dir("KHC-Boot-Backup.khcimg"),
            img_restore_dest: default_user_dir("KHC-Boot-Restored.img"),
            img_base_raw: String::new(),
            img_limit_mb: 512,
            confirm_img_write: false,
            khc_browse_filter: String::new(),
            khc_extract_dest: default_user_dir("KHC-Boot-Extracted"),
            ext4_source: String::new(),
            ext4_part_offset: 0,
            ext4_filter: String::new(),
            raid_disk0: String::new(),
            raid_disk1: String::new(),
            raid_disk2: String::new(),
            raid_stripe_kb: 64,
            raid_limit_mb: 256,
            raid_out_img: default_user_dir("KHC-RAID-Reassembled.img"),
            bad_rescue_mapfile: default_user_dir("KHC-BadDisk.mapfile"),
            apple_source: String::new(),
            apple_part_offset: 0,
            apple_filter: String::new(),
            vault_src: default_user_dir("KHC-Boot-Backup.khcimg"),
            vault_dst: default_user_dir("KHC-Boot-Backup.khcenc"),
            vault_password: String::new(),
            vault_show_pw: false,
            cancel: Arc::new(AtomicBool::new(false)),
            shared: Arc::new(Mutex::new(SharedForensics {
                busy: false,
                progress_pct: 0.0,
                status: "Sẵn sàng quét bề mặt Bad Sector, cứu tệp đã xóa (Carving) hoặc sao ảnh ổ đĩa có SHA-256.".to_string(),
                ..Default::default()
            })),
        }
    }
}

impl DiskForensicsState {
    pub fn start_vault_crypto(&mut self, encrypt: bool) {
        if self.is_busy() {
            return;
        }
        let src = PathBuf::from(self.vault_src.trim());
        let dst = PathBuf::from(self.vault_dst.trim());
        if self.vault_src.trim().is_empty() || self.vault_dst.trim().is_empty() {
            lock_mut(&self.shared).status =
                "Nhập đường dẫn tệp nguồn và đích cho KHC Vault.".into();
            return;
        }
        let pw = std::mem::take(&mut self.vault_password);
        let shared = Arc::clone(&self.shared);
        {
            let mut g = lock_mut(&shared);
            g.busy = true;
            g.progress_pct = 15.0;
            g.status = if encrypt {
                "Đang mã hóa ChaCha20-Poly1305 AEAD (PBKDF2-SHA256 100k)...".into()
            } else {
                "Đang giải mã & xác thực toàn vẹn AEAD (.khcenc)...".into()
            };
        }
        crate::modules::platform::spawn_bg(Box::new(move || {
            let t0 = Instant::now();
            let res = if encrypt {
                crate::modules::crypto_vault::encrypt_file_streaming(
                    &src,
                    &dst,
                    &pw,
                    crate::modules::crypto_vault::DEFAULT_PBKDF2_ITERS,
                )
            } else {
                crate::modules::crypto_vault::decrypt_file_streaming(&src, &dst, &pw)
            };
            crate::modules::platform::zeroize_string(pw);
            let msg = match res {
                Ok(n) => format!(
                    "{} HOÀN TẤT ({:.2} MB trong {:.2}s) → {}",
                    if encrypt {
                        "MÃ HÓA AEAD .khcenc"
                    } else {
                        "GIẢI MÃ & XÁC THỰC AEAD"
                    },
                    (n as f64) / 1_048_576.0,
                    t0.elapsed().as_secs_f64(),
                    dst.display()
                ),
                Err(e) => format!("LỖI KHC VAULT: {e}"),
            };
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            g.status = msg;
        }));
    }
}

impl DiskForensicsState {
    #[cfg(test)]
    pub fn seed_test_ui_data(&self) {
        {
            let mut g = lock_mut(&self.shared);
            g.surface.blocks = vec![
                BlockGrade::Fast,
                BlockGrade::Good,
                BlockGrade::Normal,
                BlockGrade::Slow,
                BlockGrade::Degraded,
                BlockGrade::Bad,
            ];
            g.surface.blocks_scanned = 6;
            g.surface.total_blocks = 6;
            g.surface.bad = 1;
            g.carved = vec![CarvedFile {
                kind: "jpg",
                offset: 512,
                size_bytes: 4096,
                saved_path: Some(PathBuf::from("carved_0001.jpg")),
            }];
            g.mft_recovered = vec![MftDeletedEntry {
                record_id: 42,
                parent_ref: 5,
                name: "HopDong.pdf".into(),
                size_bytes: 8192,
                resident_data: None,
                data_runs: vec![],
                saved_path: Some(PathBuf::from("42_HopDong.pdf")),
            }];
            g.fat_recovered = vec![FatDeletedEntry {
                fs_kind: "exFAT",
                name: "AnhGiaDinh.jpg".into(),
                size_bytes: 4096,
                first_cluster: 3,
                data_offset: 8192,
                saved_path: Some(PathBuf::from("AnhGiaDinh.jpg")),
            }];
            g.found_partitions = vec![FoundPartition {
                fs_kind: "NTFS",
                lba_start: 2048,
                size_gb: 238.5,
                note: "VBR NTFS · 500170752 sectors".into(),
            }];
            g.progress_pct = 55.0;
        }
    }

    pub fn is_busy(&self) -> bool {
        lock_mut(&self.shared).busy
    }

    #[cfg(test)]
    pub fn set_test_busy(&self, busy: bool) {
        {
            let mut g = lock_mut(&self.shared);
            g.busy = busy;
            g.progress_pct = if busy { 42.0 } else { 100.0 };
        }
    }

    pub fn progress_pct(&self) -> f32 {
        lock_mut(&self.shared).progress_pct
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn surface_snapshot(&self) -> SurfaceStats {
        self.shared
            .lock()
            .map(|g| g.surface.clone())
            .unwrap_or_default()
    }

    pub fn carved_files(&self) -> Vec<CarvedFile> {
        self.shared
            .lock()
            .map(|g| g.carved.clone())
            .unwrap_or_default()
    }

    pub fn fat_snapshot(&self) -> Vec<FatDeletedEntry> {
        self.shared
            .lock()
            .map(|g| g.fat_recovered.clone())
            .unwrap_or_default()
    }

    pub fn found_partitions_snapshot(&self) -> Vec<FoundPartition> {
        self.shared
            .lock()
            .map(|g| g.found_partitions.clone())
            .unwrap_or_default()
    }

    pub fn start_fat_exfat_undelete(&self, write_files: bool) {
        let vol = self.fat_volume.clone();
        let dest = self.fat_dest.clone();
        let limit_mb = self.fat_limit_mb.clamp(1, 512);
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 15.0;
            g.fat_recovered.clear();
            g.status = format!("Đang quét FAT32/exFAT {vol} (tối đa {limit_mb} MB)...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = run_fat_exfat_undelete(&vol, &dest, limit_mb, write_files);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            match res {
                Ok(items) => {
                    let saved = items.iter().filter(|e| e.saved_path.is_some()).count();
                    g.status = format!(
                        "HOÀN TẤT FAT32/exFAT: tìm thấy {} tệp đã xóa (đã cứu {} tệp ra {}).",
                        items.len(),
                        saved,
                        dest
                    );
                    g.fat_recovered = items;
                }
                Err(e) => g.status = format!("Lỗi quét FAT32/exFAT: {e}"),
            }
        }));
    }

    pub fn start_lost_partition_scan(&self) {
        let src = self.part_scan_source.clone();
        let limit_mb = self.part_scan_limit_mb.clamp(1, 512);
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 15.0;
            g.found_partitions.clear();
            g.status =
                format!("Đang quét tìm phân vùng bị xóa (GPT/NTFS/FAT32/exFAT/ext4) trên {src}...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = run_lost_partition_scan(&src, limit_mb);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            match res {
                Ok(items) => {
                    g.status = format!(
                        "HOÀN TẤT QUÉT PHÂN VÙNG: phát hiện {} chữ ký bảng/phân vùng (GPT/NTFS/FAT32/exFAT/ext4).",
                        items.len()
                    );
                    g.found_partitions = items;
                }
                Err(e) => g.status = format!("Lỗi quét phân vùng: {e}"),
            }
        }));
    }

    pub fn mft_snapshot(&self) -> Vec<MftDeletedEntry> {
        self.shared
            .lock()
            .map(|g| g.mft_recovered.clone())
            .unwrap_or_default()
    }

    pub fn start_ntfs_mft_undelete(&self) {
        self.start_ntfs_mft_scan(false);
    }

    pub fn start_ntfs_mft_scan(&self, dry_run: bool) {
        let vol = self.mft_volume.trim().to_string();
        let dest = PathBuf::from(self.mft_dest.trim());
        let filter = self.mft_filter.trim().to_string();
        let max_rec = self.mft_max_records.clamp(100, 500_000);
        if vol.is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.mft_recovered.clear();
            g.status = format!(
                "Đang {} bảng $MFT (chỉ đọc) trên {vol} (tối đa {max_rec} bản ghi)...",
                if dry_run {
                    "quét thử"
                } else {
                    "quét & cứu"
                }
            );
        }
        self.cancel.store(false, Ordering::Relaxed);
        let cancel = Arc::clone(&self.cancel);
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg =
                run_ntfs_mft_undelete(&vol, &dest, max_rec, &filter, dry_run, &cancel, &shared);
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.progress_pct = 100.0;
                g.status = msg;
            }
        }));
    }

    /// Preview the first 256 bytes of a recovered/resident MFT entry (or saved file) in the status/hex panel.
    pub fn preview_mft_entry(&self, idx: usize) {
        let entries = self.mft_snapshot();
        let Some(entry) = entries.get(idx) else {
            return;
        };
        let bytes = if let Some(ref data) = entry.resident_data {
            data.clone()
        } else if let Some(ref sp) = entry.saved_path {
            std::fs::read(sp).unwrap_or_default()
        } else {
            Vec::new()
        };
        let preview = preview_bytes_text_or_hex(&bytes);
        let mut g = lock_mut(&self.shared);
        g.hex_dump = preview;
        g.status = format!("Xem trước tệp #{} ({})", entry.record_id, entry.name);
    }

    /// Export current `$MFT` scan results to a CSV file inside `mft_dest` (`mft_scan_report.csv`).
    pub fn export_mft_csv_report(&self) {
        let entries = self.mft_snapshot();
        let out_path = PathBuf::from(self.mft_dest.trim()).join("mft_scan_report.csv");
        let msg = match export_mft_list_csv(&entries, &out_path) {
            Ok(n) => format!(
                "Đã xuất danh sách {n} tệp $MFT ra CSV -> {}",
                out_path.display()
            ),
            Err(e) => e,
        };
        lock_mut(&self.shared).status = msg;
    }

    pub fn image_sha256(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.image_sha256.clone())
            .unwrap_or_default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// 1) Read-only Surface Bad-Block Scanner (1 MB blocks, safe on dying drives, builds live heatmap).
    pub fn start_surface_scan(&self) {
        let source = self.scan_source.trim().to_string();
        let limit_mb = self.scan_limit_mb.clamp(8, 16_384);
        if source.is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.surface = SurfaceStats {
                total_blocks: limit_mb,
                ..Default::default()
            };
            g.status =
                format!("Đang quét bề mặt {source} ({limit_mb} MB · chế độ chỉ đọc an toàn)...");
        }
        self.cancel.store(false, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = run_surface_scan(&source, limit_mb, &cancel, &shared);
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = msg;
            }
        }));
    }

    /// 2) Signature-based Deleted File Carver (JPG / PNG / PDF / ZIP-Office / GIF / MP4).
    pub fn start_file_carving(&self, extract_files: bool) {
        let source = self.carve_source.trim().to_string();
        let dest = PathBuf::from(self.carve_dest.trim());
        let limit_mb = self.carve_limit_mb.clamp(4, 16_384);
        let max_files = self.carve_max_files.clamp(1, 5000);
        if source.is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.carved.clear();
            g.status = if extract_files {
                format!(
                    "Đang quét chữ ký & khôi phục tệp đã xóa từ {source} ({limit_mb} MB) -> {}...",
                    dest.display()
                )
            } else {
                format!("Đang quét thử chữ ký tệp đã xóa trên {source} ({limit_mb} MB)...")
            };
        }
        self.cancel.store(false, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let out_opt = if extract_files {
                Some(dest.as_path())
            } else {
                None
            };
            let res = carve_from_path(&source, out_opt, limit_mb, max_files, &cancel, |pct| {
                let mut g = lock_mut(&shared);
                g.progress_pct = pct;
            });
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.progress_pct = 100.0;
                match res {
                    Ok((files, cancelled)) => {
                        let count = files.len();
                        let saved = files.iter().filter(|f| f.saved_path.is_some()).count();
                        g.carved = files;
                        g.status =
                            format_carve_status(extract_files, count, saved, cancelled, &dest);
                    }
                    Err(e) => g.status = format!("Lỗi quét Carving: {e}"),
                }
            }
        }));
    }

    /// 3) Verified Raw Disk/Partition Imaging (.img + streaming SHA-256 sidecar).
    pub fn start_verified_imaging(&self) {
        if !self.confirm_img_write {
            {
                let mut g = lock_mut(&self.shared);
                g.status = "CHẶN AN TOÀN: hãy tick xác nhận trước khi ghi tệp ảnh ổ đĩa (.img)."
                    .to_string();
            }
            return;
        }
        let source = self.img_source.trim().to_string();
        let dest = PathBuf::from(self.img_dest.trim());
        let limit_mb = self.img_limit_mb.clamp(4, 65_536);
        if source.is_empty() || self.img_dest.trim().is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.image_sha256.clear();
            g.status = format!(
                "Đang sao ảnh nguyên khối {source} ({limit_mb} MB) -> {} kèm băm SHA-256...",
                dest.display()
            );
        }
        self.cancel.store(false, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = create_verified_image(&source, &dest, limit_mb, &cancel, |pct| {
                let mut g = lock_mut(&shared);
                g.progress_pct = pct;
            });
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.progress_pct = 100.0;
                match res {
                    Ok((written_mb, sha, bad_blocks)) => {
                        g.image_sha256 = sha.clone();
                        g.status = format!(
                            "HOÀN TẤT SAO ẢNH ({written_mb:.1} MB · {bad_blocks} block lỗi) -> {} | SHA-256: {}...",
                            dest.display(),
                            &sha[..16.min(sha.len())]
                        );
                    }
                    Err(e) => g.status = format!("Lỗi sao ảnh ổ đĩa: {e}"),
                }
            }
        }));
    }

    /// 3b) Compressed Streaming Disk Image (.khcimg: sparse zero-skip + RLE + SHA-256).
    pub fn start_compressed_imaging(&self) {
        if !self.confirm_img_write {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi ghi tệp ảnh nén (.khcimg).".to_string();
            return;
        }
        let source = self.img_source.trim().to_string();
        let dest = PathBuf::from(self.img_dest.trim());
        let limit_mb = self.img_limit_mb.clamp(1, 65_536);
        if source.is_empty() || self.img_dest.trim().is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.image_sha256.clear();
            g.status = format!(
                "Đang sao ảnh nén {source} ({limit_mb} MB) -> {} (bỏ qua vùng trống + RLE + SHA-256)...",
                dest.display()
            );
        }
        self.cancel.store(false, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let mut on_prog = |pct: f32| {
                lock_mut(&shared).progress_pct = pct;
            };
            let res = create_compressed_image(&source, &dest, limit_mb, &cancel, &mut on_prog);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            match res {
                Ok(rep) => {
                    let raw_mb = rep.raw_bytes as f64 / (1024.0 * 1024.0);
                    let cmp_mb = rep.compressed_bytes as f64 / (1024.0 * 1024.0);
                    g.image_sha256 = rep.sha256.clone();
                    g.status = format!(
                        "HOÀN TẤT ẢNH NÉN LZ4 ({raw_mb:.1} MB -> {cmp_mb:.2} MB · {} same, {} zero, {} LZ4, {} raw · {} bad) | SHA-256: {}...",
                        rep.unchanged_chunks,
                        rep.zero_chunks,
                        rep.lz4_chunks,
                        rep.raw_chunks,
                        rep.bad_blocks,
                        &rep.sha256[..16.min(rep.sha256.len())]
                    );
                }
                Err(e) => g.status = format!("Lỗi sao ảnh nén: {e}"),
            }
        }));
    }

    /// 3c) Verify or Restore a `.khcimg` archive with fail-closed SHA-256 check.
    pub fn ext4_files_snapshot(&self) -> Vec<Ext4FileEntry> {
        lock_mut(&self.shared).ext4_files.clone()
    }

    /// Browses files inside a Linux ext2/ext3/ext4 partition directly from Windows / WinPE (0 drivers).
    pub fn start_browse_ext4(&self) {
        let src = self.ext4_source.trim().to_string();
        if src.is_empty() {
            lock_mut(&self.shared).status =
                "Hãy nhập đường dẫn phân vùng hoặc ảnh đĩa Linux ext4!".to_string();
            return;
        }
        let off = self.ext4_part_offset;
        let flt = self.ext4_filter.clone();
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.ext4_files.clear();
            g.status = format!("Đang duyệt phân vùng Linux ext4 ({src})...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = browse_ext4_files(&src, off, &flt, 500);
            let mut g = lock_mut(&shared);
            g.busy = false;
            match res {
                Ok(list) => {
                    let n = list.len();
                    g.ext4_files = list;
                    g.status = format!("Tìm thấy {n} tệp trong phân vùng Linux ext4 (bấm Trích xuất để cứu về Windows/USB).");
                }
                Err(e) => g.status = format!("Lỗi đọc Linux ext4: {e}"),
            }
        }));
    }

    /// Extracts a single file from a Linux ext2/ext3/ext4 partition into `khc_extract_dest`.
    pub fn start_extract_ext4_file(&self, idx: usize) {
        let src = self.ext4_source.trim().to_string();
        let off = self.ext4_part_offset;
        let dest_dir = PathBuf::from(self.khc_extract_dest.trim());
        let entry = {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            let Some(e) = g.ext4_files.get(idx).cloned() else {
                return;
            };
            g.busy = true;
            g.status = format!("Đang trích xuất '{}' từ Linux ext4...", e.path);
            e
        };
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = extract_ext4_file(&src, off, &entry, &dest_dir);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.status = match res {
                Ok(p) => format!("TRÍCH XUẤT EXT4 THÀNH CÔNG: {}", p.display()),
                Err(e) => format!("Trích xuất ext4 thất bại: {e}"),
            };
        }));
    }

    /// Reassembles a 2-disk Software RAID-0 array into a single flat `.img` for recovery.
    pub fn start_reassemble_raid0(&self) {
        let d0 = PathBuf::from(self.raid_disk0.trim());
        let d1 = PathBuf::from(self.raid_disk1.trim());
        let out = PathBuf::from(self.raid_out_img.trim());
        if self.raid_disk0.trim().is_empty() || self.raid_disk1.trim().is_empty() {
            lock_mut(&self.shared).status =
                "Hãy nhập đường dẫn Đĩa RAID 0 và Đĩa RAID 1 trước khi ghép ảo!".to_string();
            return;
        }
        let stripe_kb = self.raid_stripe_kb;
        let limit_mb = self.raid_limit_mb;
        let msg = format!(
            "Đang ghép ảo RAID-0 (stripe {stripe_kb} KB) -> {}...",
            out.display()
        );
        self.spawn_status_task(
            20.0,
            msg,
            Box::new(
                move || match reassemble_raid0_two_disks(&d0, &d1, stripe_kb, limit_mb, &out) {
                    Ok(bytes) => format!(
                        "GHÉP ẢO RAID-0 THÀNH CÔNG ({:.1} MB) -> {}! Sẵn sàng quét $MFT / RAW Carver.",
                        (bytes as f64) / 1_048_576.0,
                        out.display()
                    ),
                    Err(e) => format!("Ghép ảo RAID-0 thất bại: {e}"),
                },
            ),
        );
    }

    /// Reassembles a 3-disk Software RAID-5 array (supports 1 dead/blank disk via XOR parity!).
    pub fn auto_detect_raid5_sync(&mut self) {
        let p0 = self.raid_disk0.trim().to_string();
        let p1 = self.raid_disk1.trim().to_string();
        let p2 = self.raid_disk2.trim().to_string();
        let b0 = (!p0.is_empty()).then(|| PathBuf::from(&p0));
        let b1 = (!p1.is_empty()).then(|| PathBuf::from(&p1));
        let b2 = (!p2.is_empty()).then(|| PathBuf::from(&p2));
        let refs = [b0.as_deref(), b1.as_deref(), b2.as_deref()];
        match ext4_browser::auto_detect_raid5_layout(&refs) {
            Ok(det) => {
                let orig = [p0, p1, p2];
                self.raid_disk0 = orig[det.order[0]].clone();
                self.raid_disk1 = orig[det.order[1]].clone();
                self.raid_disk2 = orig[det.order[2]].clone();
                self.raid_stripe_kb = det.stripe_kb;
                lock_mut(&self.shared).status = format!(
                    "TỰ DÒ RAID-5 THÀNH CÔNG: Thứ tự đĩa {:?} · Stripe {} KB · Phát hiện {} (Điểm {}). Đã tự sắp xếp lại ô đĩa!",
                    det.order, det.stripe_kb, det.signature, det.score
                );
            }
            Err(e) => {
                lock_mut(&self.shared).status = format!("Tự dò RAID-5 thất bại: {e}");
            }
        }
    }

    pub fn start_reassemble_raid5(&self) {
        let p0 = self.raid_disk0.trim().to_string();
        let p1 = self.raid_disk1.trim().to_string();
        let p2 = self.raid_disk2.trim().to_string();
        let out = PathBuf::from(self.raid_out_img.trim());
        let stripe_kb = self.raid_stripe_kb;
        let limit_mb = self.raid_limit_mb;
        let msg = format!(
            "Đang tái tạo RAID-5 (XOR Parity · stripe {stripe_kb} KB) -> {}...",
            out.display()
        );
        self.spawn_status_task(
            20.0,
            msg,
            Box::new(move || {
                let b0 = (!p0.is_empty()).then(|| PathBuf::from(&p0));
                let b1 = (!p1.is_empty()).then(|| PathBuf::from(&p1));
                let b2 = (!p2.is_empty()).then(|| PathBuf::from(&p2));
                let refs = [b0.as_deref(), b1.as_deref(), b2.as_deref()];
                match reassemble_raid5_disks(&refs, stripe_kb, limit_mb, &out) {
                    Ok(bytes) => format!(
                        "TÁI TẠO RAID-5 THÀNH CÔNG ({:.1} MB) -> {}! Sẵn sàng quét $MFT / RAW Carver.",
                        (bytes as f64) / 1_048_576.0,
                        out.display()
                    ),
                    Err(e) => format!("Tái tạo RAID-5 thất bại: {e}"),
                }
            }),
        );
    }

    /// Runs `ddrescue`-style 2-pass bad-sector rescue (1 MiB forward + 4 KiB reverse + `.mapfile` resume).
    pub fn start_bad_disk_multipass_rescue(&self) {
        if !self.confirm_img_write {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận ghi ảnh trước khi chạy cứu ổ chết cơ (Multi-Pass)."
                    .to_string();
            return;
        }
        let src = PathBuf::from(self.img_source.trim());
        let dst = PathBuf::from(self.img_dest.trim());
        let map = PathBuf::from(self.bad_rescue_mapfile.trim());
        let limit_mb = self.img_limit_mb.clamp(1, 65_536);
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = format!(
                "Đang cứu ổ bad sector nặng (Pass 1 thuận 1MB + Pass 2 ngược 4KB + mapfile) -> {}...",
                dst.display()
            );
        }
        self.cancel.store(false, Ordering::Relaxed);
        let cancel = Arc::clone(&self.cancel);
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = rescue_bad_disk_multipass(&src, &dst, &map, limit_mb, &cancel);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.status = match res {
                Ok(r) => format!(
                    "CỨU Ổ BAD SECTOR XONG: {:.1}/{:.1} MB · Pass 2 cứu ngược {} sector 4KB · {} bad · {} -> {}",
                    r.rescued_bytes as f64 / 1_048_576.0,
                    r.total_bytes as f64 / 1_048_576.0,
                    r.pass2_recovered_sectors,
                    r.bad_sectors,
                    if r.resumed_from_map { "Đã nối tiếp mapfile" } else { "Tạo mapfile mới" },
                    map.display()
                ),
                Err(e) => format!("Lỗi cứu ổ bad sector Multi-Pass: {e}"),
            };
        }));
    }

    pub fn apple_files_snapshot(&self) -> Vec<AppleFsEntry> {
        lock_mut(&self.shared).apple_files.clone()
    }

    /// Browses files inside a macOS APFS (`NXSB`) or HFS+ (`H+`/`HX`) partition directly in WinPE/Windows.
    pub fn start_browse_apple_fs(&self) {
        let src = self.apple_source.trim().to_string();
        if src.is_empty() {
            lock_mut(&self.shared).status =
                "Hãy nhập đường dẫn ổ đĩa hoặc tệp ảnh macOS APFS / HFS+!".to_string();
            return;
        }
        let off = self.apple_part_offset;
        let flt = self.apple_filter.clone();
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.apple_files.clear();
            g.status = format!("Đang quét macOS APFS / HFS+ ({src})...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = browse_apple_fs(&src, off, &flt, 500);
            let mut g = lock_mut(&shared);
            g.busy = false;
            match res {
                Ok(sum) => {
                    g.apple_files = sum.files;
                    g.status = sum.info;
                }
                Err(e) => g.status = format!("Lỗi đọc macOS APFS/HFS+: {e}"),
            }
        }));
    }

    /// Extracts a single file from a macOS APFS / HFS+ partition into `khc_extract_dest`.
    pub fn start_extract_apple_file(&self, idx: usize) {
        let src = self.apple_source.trim().to_string();
        let dest_dir = PathBuf::from(self.khc_extract_dest.trim());
        let entry = {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            let Some(e) = g.apple_files.get(idx).cloned() else {
                return;
            };
            g.busy = true;
            g.status = format!("Đang trích xuất '{}' từ macOS {}...", e.path, e.fs_kind);
            e
        };
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = extract_apple_fs_file(&src, &entry, &dest_dir);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.status = match res {
                Ok(p) => format!("TRÍCH XUẤT MACOS THÀNH CÔNG: {}", p.display()),
                Err(e) => format!("Trích xuất macOS thất bại: {e}"),
            };
        }));
    }

    pub fn khc_browse_snapshot(&self) -> Vec<KhcImageFileEntry> {
        lock_mut(&self.shared).khc_browse_files.clone()
    }

    /// Browses files inside `.khcimg` backup archive without full decompression or kernel mount.
    pub fn start_browse_khc_image(&self) {
        let src = PathBuf::from(self.img_dest.trim());
        let base_trimmed = self.img_base_raw.trim().to_string();
        let filter = self.khc_browse_filter.clone();
        if self.img_dest.trim().is_empty() {
            lock_mut(&self.shared).status =
                "Hãy nhập đường dẫn tệp ảnh .khcimg trước khi duyệt tệp.".to_string();
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.khc_browse_files.clear();
            g.status = format!("Đang mở mục lục & duyệt tệp trong {}...", src.display());
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let base_opt = (!base_trimmed.is_empty()).then(|| PathBuf::from(&base_trimmed));
            let res = browse_khc_image_files(&src, base_opt.as_deref(), &filter, 20_000);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            match res {
                Ok(list) => {
                    let count = list.len();
                    g.khc_browse_files = list;
                    g.status = format!(
                        "Tìm thấy {count} tệp trong ảnh .khcimg (bấm 'Trích xuất' để lấy lẻ 1 tệp không cần bung cả ổ)."
                    );
                }
                Err(e) => {
                    g.status = format!("Không duyệt được ảnh .khcimg: {e}");
                }
            }
        }));
    }

    /// Extracts a single selected file from `.khcimg` directly to `khc_extract_dest`.
    pub fn start_extract_khc_file(&self, idx: usize) {
        let src = PathBuf::from(self.img_dest.trim());
        let base_trimmed = self.img_base_raw.trim().to_string();
        let dest_dir = PathBuf::from(self.khc_extract_dest.trim());
        let entry = {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            let Some(e) = g.khc_browse_files.get(idx).cloned() else {
                return;
            };
            g.busy = true;
            g.progress_pct = 0.0;
            g.status = format!(
                "Đang trích xuất tệp '{}' ra {}...",
                e.rel_path,
                dest_dir.display()
            );
            e
        };
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let base_opt = (!base_trimmed.is_empty()).then(|| PathBuf::from(&base_trimmed));
            let res = extract_khc_image_file(&src, base_opt.as_deref(), &entry, &dest_dir);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            match res {
                Ok(out_p) => {
                    g.status = format!("TRÍCH XUẤT THÀNH CÔNG: {}", out_p.display());
                }
                Err(e) => {
                    g.status = format!("Trích xuất tệp thất bại: {e}");
                }
            }
        }));
    }

    pub fn start_restore_khc_image(&self, verify_only: bool) {
        if !verify_only && !self.confirm_img_write {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi khôi phục tệp ảnh nén (.khcimg)."
                    .to_string();
            return;
        }
        let src = PathBuf::from(self.img_dest.trim());
        let dst = PathBuf::from(self.img_restore_dest.trim());
        let base_trimmed = self.img_base_raw.trim().to_string();
        if self.img_dest.trim().is_empty()
            || (!verify_only && self.img_restore_dest.trim().is_empty())
        {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.status = if verify_only {
                format!("Đang kiểm tra toàn vẹn SHA-256 cho {}...", src.display())
            } else {
                format!("Đang khôi phục {} -> {}...", src.display(), dst.display())
            };
        }
        self.cancel.store(false, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let mut on_prog = |pct: f32| {
                lock_mut(&shared).progress_pct = pct;
            };
            let base_pb = (!base_trimmed.is_empty()).then(|| PathBuf::from(base_trimmed));
            let dest_opt = (!verify_only).then_some(dst.as_path());
            let res = restore_or_verify_khc_image_with_base(
                &src,
                base_pb.as_deref(),
                dest_opt,
                &cancel,
                &mut on_prog,
            );
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            match res {
                Ok(rep) => {
                    let mb = rep.restored_bytes as f64 / (1024.0 * 1024.0);
                    g.image_sha256 = rep.sha256.clone();
                    g.status = if verify_only {
                        format!(
                            "XÁC MINH ẢNH NÉN ĐẠT ({mb:.1} MB · SHA-256 khớp 100%: {}...)",
                            &rep.sha256[..16.min(rep.sha256.len())]
                        )
                    } else {
                        format!(
                            "KHÔI PHỤC ẢNH NÉN ĐẠT ({mb:.1} MB -> {} · SHA-256 khớp 100%)",
                            dst.display()
                        )
                    };
                }
                Err(e) => g.status = format!("Lỗi ảnh nén .khcimg: {e}"),
            }
        }));
    }

    /// Shared non-blocking worker launcher for simple status-reporting forensics tasks.
    #[inline(never)]
    fn spawn_status_task(
        &self,
        initial_pct: f32,
        start_msg: String,
        work: Box<dyn FnOnce() -> String + Send>,
    ) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = initial_pct;
            g.status = start_msg;
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = work();
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            g.status = msg;
        }));
    }

    /// 6b) Inspect Primary & Backup GPT Headers (CRC32 verification).
    pub fn start_gpt_inspect(&self) {
        let src = PathBuf::from(self.part_scan_source.trim());
        if self.part_scan_source.trim().is_empty() {
            return;
        }
        let msg = format!(
            "Đang kiểm tra GPT Primary & Backup (CRC32) trên {}...",
            src.display()
        );
        self.spawn_status_task(
            20.0,
            msg,
            Box::new(move || match inspect_gpt_headers(&src) {
                Ok(rep) => rep.summary,
                Err(e) => format!("Lỗi kiểm tra GPT: {e}"),
            }),
        );
    }

    /// 6c) Recover damaged Primary GPT Header + Entries from verified Backup GPT.
    pub fn start_gpt_recover(&self, dry_run: bool) {
        if !dry_run && !self.confirm_gpt_write {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi ghi khôi phục GPT chính (LBA 1)."
                    .to_string();
            return;
        }
        let src = PathBuf::from(self.part_scan_source.trim());
        if self.part_scan_source.trim().is_empty() {
            return;
        }
        let msg = format!(
            "Đang {} khôi phục GPT từ Backup Header trên {}...",
            if dry_run { "mô phỏng" } else { "ghi" },
            src.display()
        );
        self.spawn_status_task(
            30.0,
            msg,
            Box::new(move || match recover_gpt_from_backup(&src, dry_run) {
                Ok(rep) => rep.summary,
                Err(e) => format!("Lỗi khôi phục GPT: {e}"),
            }),
        );
    }

    /// 6d) Backup 512B MBR sector (LBA 0) with `.sha256` sidecar.
    pub fn start_mbr_backup(&self) {
        let src = PathBuf::from(self.part_scan_source.trim());
        let out = PathBuf::from(self.mbr_backup_path.trim());
        if self.part_scan_source.trim().is_empty() || self.mbr_backup_path.trim().is_empty() {
            return;
        }
        let msg = format!("Đang sao lưu MBR (512B) từ {}...", src.display());
        self.spawn_status_task(
            30.0,
            msg,
            Box::new(move || match backup_mbr_sector(&src, &out) {
                Ok(m) => m,
                Err(e) => format!("Lỗi sao lưu MBR: {e}"),
            }),
        );
    }

    /// 6e) Restore 512B MBR sector (LBA 0) with fail-closed `.sha256` verification.
    pub fn start_mbr_restore(&self, dry_run: bool) {
        if !dry_run && !self.confirm_gpt_write {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi ghi khôi phục MBR (LBA 0).".to_string();
            return;
        }
        let dst = PathBuf::from(self.part_scan_source.trim());
        let bak = PathBuf::from(self.mbr_backup_path.trim());
        if self.part_scan_source.trim().is_empty() || self.mbr_backup_path.trim().is_empty() {
            return;
        }
        let msg = format!("Đang kiểm tra & khôi phục MBR cho {}...", dst.display());
        self.spawn_status_task(
            30.0,
            msg,
            Box::new(move || match restore_mbr_sector(&dst, &bak, dry_run) {
                Ok(m) => m,
                Err(e) => format!("Lỗi khôi phục MBR: {e}"),
            }),
        );
    }

    /// 6f) Read-only Linux ext2/ext3/ext4 Superblock Inspector.
    pub fn start_ext4_inspect(&self) {
        let src = PathBuf::from(self.part_scan_source.trim());
        if self.part_scan_source.trim().is_empty() {
            return;
        }
        let msg = format!("Đang đọc Superblock Linux ext2/3/4 từ {}...", src.display());
        self.spawn_status_task(
            30.0,
            msg,
            Box::new(move || match inspect_ext4_superblock(&src) {
                Ok(m) => m,
                Err(e) => format!("Lỗi đọc ext4: {e}"),
            }),
        );
    }

    /// 6g) Read-only Apple APFS / Windows ReFS / Linux mdadm RAID / Windows LDM Inspector.
    pub fn start_advanced_fs_raid_inspect(&self) {
        let src = PathBuf::from(self.hex_source.trim());
        if self.hex_source.trim().is_empty() {
            return;
        }
        let msg = format!("Đang soi APFS / ReFS / RAID từ {}...", src.display());
        self.spawn_status_task(
            30.0,
            msg,
            Box::new(move || match inspect_advanced_fs_or_raid(&src) {
                Ok(m) => m,
                Err(e) => format!("Soi APFS/ReFS/RAID: {e}"),
            }),
        );
    }

    pub fn hex_dump_snapshot(&self) -> String {
        lock_mut(&self.shared).hex_dump.clone()
    }

    /// 7) Read-only Raw Sector Hex + Boot-Record Signature Inspector (LBA 0 MBR / LBA 1 GPT / VBR).
    pub fn start_hex_inspect(&self) {
        let src = PathBuf::from(self.hex_source.trim());
        if self.hex_source.trim().is_empty() {
            return;
        }
        let lba = self.hex_lba;
        let sectors = self.hex_sectors.clamp(1, 4);
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 30.0;
            g.status = format!(
                "Đang đọc {sectors} sector tại LBA {lba} từ {}...",
                src.display()
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = read_sector_hex(&src, lba, sectors);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            match res {
                Ok(dump) => {
                    g.status = format!(
                        "LBA {} ({} sector) · Chữ ký: {}",
                        dump.lba, dump.sector_count, dump.signature
                    );
                    g.hex_dump = dump.dump_text;
                }
                Err(e) => {
                    g.hex_dump.clear();
                    g.status = format!("Lỗi đọc Hex Sector: {e}");
                }
            }
        }));
    }

    /// 7b) Quick read-only container/format identifier for `.khcimg`, `.wim`, `.vhdx`, `.vhd`, `.iso`, `.qcow2`, `.vmdk`, raw disks.
    pub fn start_identify_image(&self) {
        let src = PathBuf::from(self.hex_source.trim());
        if self.hex_source.trim().is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 40.0;
            g.status = format!("Đang nhận diện định dạng ảnh/ổ {}...", src.display());
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = inspect_image_container(&src);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.progress_pct = 100.0;
            g.status = match res {
                Ok(msg) => msg,
                Err(e) => format!("Lỗi nhận diện tệp ảnh: {e}"),
            };
        }));
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_surface_scan(
    source: &str,
    limit_mb: usize,
    cancel: &AtomicBool,
    shared: &Arc<Mutex<SharedForensics>>,
) -> String {
    let mut f = match File::open(source) {
        Ok(f) => f,
        Err(e) => {
            return format!("Không mở được {source} (cần quyền Admin/root đối với ổ vật lý): {e}");
        }
    };
    const BLOCK: usize = 1024 * 1024; // 1 MB per block
    let mut buf = vec![0u8; BLOCK];
    let t_start = Instant::now();
    let mut scanned = 0usize;
    let mut bad_cnt = 0usize;

    for blk in 0..limit_mb {
        if cancel.load(Ordering::Relaxed) {
            return format!(
                "Đã dừng quét bề mặt tại {scanned}/{limit_mb} MB ({bad_cnt} block lỗi)."
            );
        }
        let offset = (blk as u64) * (BLOCK as u64);
        let t0 = Instant::now();
        let read_res = f.read(&mut buf);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;

        let grade = match read_res {
            Ok(0) => break, // EOF reached cleanly
            Ok(_) => BlockGrade::from_ms(ms),
            Err(_) => {
                // Seek past unreadable bad sector so scan continues on failing HDD
                let _ = f.seek(SeekFrom::Start(offset + BLOCK as u64));
                BlockGrade::Bad
            }
        };
        if grade == BlockGrade::Bad {
            bad_cnt += 1;
        }
        scanned += 1;
        let elapsed = t_start.elapsed().as_secs_f64().max(0.001);
        let speed = (scanned as f64) / elapsed;

        {
            let mut g = lock_mut(shared);
            g.progress_pct = ((scanned as f32) / (limit_mb as f32) * 100.0).min(100.0);
            g.surface.blocks_scanned = scanned;
            g.surface.speed_mb_s = speed;
            match grade {
                BlockGrade::Fast => g.surface.fast += 1,
                BlockGrade::Good => g.surface.good += 1,
                BlockGrade::Normal => g.surface.normal += 1,
                BlockGrade::Slow => g.surface.slow += 1,
                BlockGrade::Degraded => g.surface.degraded += 1,
                BlockGrade::Bad => g.surface.bad += 1,
            }
            // Cap visual heatmap cells at 4096 to keep UI ultra-fast at 60 FPS
            if g.surface.blocks.len() < 4096 {
                g.surface.blocks.push(grade);
            }
        }
    }
    let elapsed = t_start.elapsed().as_secs_f64().max(0.001);
    let avg = (scanned as f64) / elapsed;
    format!(
        "HOÀN TẤT QUÉT BỀ MẶT: {scanned} MB trong {elapsed:.1}s (TB {avg:.0} MB/s) — Block lỗi/Bad: {bad_cnt}"
    )
}
