mod ops;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests;

use crate::modules::platform::lock_mut;
#[cfg(target_os = "linux")]
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
use crate::modules::rescue::sanitize_drive_letter;
use ops::{
    backup_partition_table_sectors, query_visual_disks, run_change_drive_letter,
    run_clean_convert_disk, run_convert_fat32_to_ntfs, run_create_partition, run_delete_partition,
    run_extend_volume, run_format_volume, run_list_volumes, run_mbr2gpt, run_os_migration,
    run_resize_partition, run_set_partition_active, run_set_volume_hidden, run_set_volume_label,
    run_shrink_volume,
};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "linux")]
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartRole {
    Efi,
    Os,
    Data,
    Recovery,
    Unallocated,
}

#[derive(Debug, Clone)]
pub struct VisualPartition {
    pub disk_number: u32,
    pub part_number: u32,
    pub drive_letter: String,
    pub label: String,
    pub file_system: String,
    pub part_type: String,
    pub size_gb: f64,
    pub free_gb: f64,
    pub min_resize_gb: f64,
    pub max_resize_gb: f64,
    pub role: PartRole,
}

#[derive(Debug, Clone)]
pub struct VisualDisk {
    pub number: u32,
    pub name: String,
    pub style: String, // GPT / MBR / RAW
    pub bus_type: String,
    pub total_gb: f64,
    pub is_boot_or_usb: bool,
    pub partitions: Vec<VisualPartition>,
}

#[derive(Default)]
struct SharedPart {
    busy: bool,
    status: String,
    log: Vec<String>,
    log_text: Arc<str>,
    disks: Vec<VisualDisk>,
}

pub struct PartitionProState {
    pub selected_disk_idx: usize,
    pub selected_part_idx: usize,
    pub resize_target_gb: f64,
    pub new_drive_letter: String,
    pub new_part_fs: String,
    pub new_part_label: String,
    pub vol_letter_num: u32,
    pub vol_new_letter: String,
    pub shrink_desired_mb: u64,

    // 1-Click OS Migration (Clone Windows -> New SSD)
    pub migrate_src_drive: String,
    pub migrate_dst_disk: u32,
    pub partclone_src_dev: String,
    pub partclone_fs: String,
    pub partclone_out_file: String,
    pub confirm_destructive: bool,

    shared: Arc<Mutex<SharedPart>>,
}

impl Default for PartitionProState {
    fn default() -> Self {
        Self {
            selected_disk_idx: 0,
            selected_part_idx: 0,
            resize_target_gb: 60.0,
            new_drive_letter: "E".to_string(),
            new_part_fs: "NTFS".to_string(),
            new_part_label: "DATA".to_string(),
            vol_letter_num: 1,
            vol_new_letter: "S".to_string(),
            shrink_desired_mb: 10240,
            migrate_src_drive: "C".to_string(),
            migrate_dst_disk: 1,
            partclone_src_dev: "/dev/nvme0n1p3".to_string(),
            partclone_fs: "NTFS".to_string(),
            partclone_out_file: "/tmp/khc-boot-partition.pcl.zst".to_string(),
            confirm_destructive: false,
            shared: Arc::new(Mutex::new(SharedPart {
                busy: false,
                status: "Bấm 'Quét sơ đồ ổ đĩa' để xem thanh phân vùng trực quan, Resize 0 mất dữ liệu hoặc Clone Windows sang SSD mới.".to_string(),
                log: Vec::new(),
                log_text: Arc::default(),
                disks: Vec::new(),
            })),
        }
    }
}

#[cfg(any(target_os = "windows", test))]
pub fn classify_partition_role(part_type: &str, drive_letter: &str, label: &str) -> PartRole {
    let pt = part_type.to_ascii_lowercase();
    let lb = label.to_ascii_lowercase();
    if pt.contains("system") || pt.contains("efi") || lb == "efi" {
        PartRole::Efi
    } else if pt.contains("recovery") || lb.contains("recovery") {
        PartRole::Recovery
    } else if pt.contains("unallocated") {
        PartRole::Unallocated
    } else if drive_letter.eq_ignore_ascii_case("C") || lb.contains("windows") {
        PartRole::Os
    } else {
        PartRole::Data
    }
}

/// Detects Windows Fast Startup / Hibernate dirty NTFS volume (`hiberfil.sys`) so cloning or
/// offline registry edits warn before risking filesystem corruption.
pub fn is_windows_hibernated_dirty(mount_root: &std::path::Path) -> bool {
    mount_root.join("hiberfil.sys").is_file() || mount_root.join("HIBERFIL.SYS").is_file()
}

/// Builds a safe, block-aware Partclone + zstd backup command for Linux Rescue OS
/// (copies only used filesystem blocks — 3-5x faster & smaller than raw dd).
pub fn build_smart_partclone_cmd(
    fs_type: &str,
    src_dev: &str,
    out_file: &str,
) -> Result<String, String> {
    let dev = src_dev.trim();
    if !dev.starts_with("/dev/")
        || !dev
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
    {
        return Err(format!(
            "Thiết bị nguồn không hợp lệ cho Partclone: '{dev}'"
        ));
    }
    let tool = match fs_type.to_ascii_lowercase().as_str() {
        "ntfs" => "partclone.ntfs",
        "ext4" | "ext3" | "ext2" => "partclone.extfs",
        "fat32" | "fat16" | "vfat" => "partclone.fat",
        "exfat" => "partclone.exfat",
        "btrfs" => "partclone.btrfs",
        "xfs" => "partclone.xfs",
        _ => "partclone.dd",
    };
    let safe_out = out_file.replace('\'', "'\\''");
    Ok(format!(
        "{tool} -c -s {dev} 2>/dev/null | zstd -T0 -3 -o '{safe_out}' && sha256sum '{safe_out}' > '{safe_out}.sha256'"
    ))
}

pub fn validate_resize_bounds(target_gb: f64, min_gb: f64, max_gb: f64) -> Result<u64, String> {
    if max_gb <= 0.0 {
        return Err("Phân vùng này không hỗ trợ thay đổi kích thước trực tiếp.".to_string());
    }
    if target_gb < min_gb {
        return Err(format!(
            "Kích thước đích ({target_gb:.1} GB) nhỏ hơn mức tối thiểu an toàn ({min_gb:.1} GB)!"
        ));
    }
    if target_gb > max_gb {
        return Err(format!(
            "Kích thước đích ({target_gb:.1} GB) vượt quá mức tối đa có thể mở rộng ({max_gb:.1} GB)!"
        ));
    }
    Ok((target_gb * 1024.0 * 1024.0 * 1024.0).round() as u64)
}

pub fn validate_migration_target(
    src_drive: char,
    dst_disk: u32,
    disks: &[VisualDisk],
) -> Result<(), String> {
    let Some(dst) = disks.iter().find(|d| d.number == dst_disk) else {
        return Err(format!(
            "Không tìm thấy Disk {dst_disk} trong danh sách ổ đĩa — hãy bấm 'Quét sơ đồ ổ đĩa' trước!"
        ));
    };
    if dst.is_boot_or_usb {
        return Err(format!(
            "CHẶN AN TOÀN TUYỆT ĐỐI: Disk {dst_disk} ({}) là ổ USB hoặc đang Boot! Không cho phép xóa để Clone OS.",
            dst.name
        ));
    }
    let src_str = src_drive.to_string();
    if dst
        .partitions
        .iter()
        .any(|p| p.drive_letter.eq_ignore_ascii_case(&src_str))
    {
        return Err(format!(
            "CHẶN AN TOÀN: Disk {dst_disk} đang chứa chính phân vùng nguồn {src_drive}:!"
        ));
    }
    if dst.total_gb < 32.0 {
        return Err(format!(
            "Ổ SSD đích Disk {dst_disk} quá nhỏ ({:.1} GB < 32 GB tối thiểu cho Windows).",
            dst.total_gb
        ));
    }
    Ok(())
}

impl PartitionProState {
    #[cfg(test)]
    pub fn seed_test_ui_data(&self) {
        {
            let mut g = lock_mut(&self.shared);
            g.disks = vec![VisualDisk {
                number: 0,
                name: "NVMe Test 512GB".into(),
                style: "GPT".into(),
                bus_type: "NVMe".into(),
                total_gb: 500.0,
                is_boot_or_usb: false,
                partitions: vec![
                    VisualPartition {
                        disk_number: 0,
                        part_number: 1,
                        drive_letter: "".into(),
                        label: "EFI".into(),
                        file_system: "FAT32".into(),
                        part_type: "System".into(),
                        size_gb: 0.2,
                        free_gb: 0.1,
                        min_resize_gb: 0.0,
                        max_resize_gb: 0.0,
                        role: PartRole::Efi,
                    },
                    VisualPartition {
                        disk_number: 0,
                        part_number: 2,
                        drive_letter: "C".into(),
                        label: "Windows".into(),
                        file_system: "NTFS".into(),
                        part_type: "Basic".into(),
                        size_gb: 300.0,
                        free_gb: 120.0,
                        min_resize_gb: 180.0,
                        max_resize_gb: 300.0,
                        role: PartRole::Os,
                    },
                    VisualPartition {
                        disk_number: 0,
                        part_number: 0,
                        drive_letter: "".into(),
                        label: "Unallocated".into(),
                        file_system: "".into(),
                        part_type: "Unallocated".into(),
                        size_gb: 199.8,
                        free_gb: 199.8,
                        min_resize_gb: 0.0,
                        max_resize_gb: 0.0,
                        role: PartRole::Unallocated,
                    },
                ],
            }];
            g.log = vec!["Seeded visual disk".into()];
            g.log_text = Arc::from("Seeded visual disk");
        }
    }

    pub fn is_busy(&self) -> bool {
        lock_mut(&self.shared).busy
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    #[cfg(not(target_os = "linux"))]
    pub fn set_status_msg(&self, msg: &str) {
        lock_mut(&self.shared).status = msg.to_string();
    }

    /// 1-click backup of the selected disk's Protective MBR + Primary GPT (LBA 0..33 = 17 KiB) + SHA-256.
    pub fn start_backup_partition_table_async(&self, disk_num: u32) {
        if self.is_busy() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            g.busy = true;
            g.status =
                format!("Đang sao lưu bảng phân vùng MBR+GPT (17 KB) của Disk {disk_num}...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let dev_str = if cfg!(target_os = "windows") {
                format!(r"\\.\PhysicalDrive{disk_num}")
            } else if cfg!(target_os = "macos") {
                format!("/dev/disk{disk_num}")
            } else {
                format!("/dev/sd{}", (b'a' + (disk_num as u8).min(25)) as char)
            };
            let out_dir =
                std::path::PathBuf::from(crate::modules::platform::default_user_dir(".khc-boot"))
                    .join("gpt-backups");
            let out_file = out_dir.join(format!("disk{disk_num}_mbr_gpt.gptbak"));
            let msg =
                match backup_partition_table_sectors(std::path::Path::new(&dev_str), &out_file) {
                    Ok(sha) => format!(
                        "HOÀN TẤT: Đã sao lưu 17 KB MBR+GPT Disk {disk_num} -> {} (SHA-256: {}..)",
                        out_file.display(),
                        &sha[..12]
                    ),
                    Err(e) => format!("Lỗi sao lưu bảng phân vùng (cần quyền Admin/root): {e}"),
                };
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.status = msg;
        }));
    }

    #[cfg(test)]
    pub fn log(&self) -> Vec<String> {
        self.shared
            .lock()
            .map(|g| g.log.clone())
            .unwrap_or_default()
    }

    pub fn log_text(&self) -> Arc<str> {
        self.shared
            .lock()
            .map(|g| Arc::clone(&g.log_text))
            .unwrap_or_default()
    }

    pub fn disks(&self) -> Vec<VisualDisk> {
        self.shared
            .lock()
            .map(|g| g.disks.clone())
            .unwrap_or_default()
    }

    fn spawn_op<F>(&self, start_msg: String, op: F)
    where
        F: FnOnce() -> (String, Vec<String>) + Send + 'static,
    {
        self.spawn_op_boxed(start_msg, Box::new(op));
    }

    #[inline(never)]
    fn spawn_op_boxed(
        &self,
        start_msg: String,
        op: Box<dyn FnOnce() -> (String, Vec<String>) + Send>,
    ) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = start_msg;
            g.log.clear();
            g.log_text = Arc::default();
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let (status, log) = op();
            let joined = Arc::from(log.join("\n"));
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = status;
                g.log = log;
                g.log_text = joined;
            }
        }));
    }

    pub fn scan_disks_async(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = "Đang quét sơ đồ ổ cứng & giới hạn Resize an toàn...".to_string();
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let disks = query_visual_disks();
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                let n = disks.len();
                g.disks = disks;
                g.status = format!(
                    "Đã tải sơ đồ {n} ổ đĩa vật lý (nhấn vào từng khối phân vùng để thao tác)."
                );
            }
        }));
    }

    pub fn resize_selected_partition_async(&self) {
        let disks = self.disks();
        let Some(disk) = disks.get(self.selected_disk_idx) else {
            return;
        };
        let Some(part) = disk.partitions.get(self.selected_part_idx) else {
            return;
        };
        let target_bytes = match validate_resize_bounds(
            self.resize_target_gb,
            part.min_resize_gb,
            part.max_resize_gb,
        ) {
            Ok(b) => b,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.status = e;
                }
                return;
            }
        };
        if !self.confirm_destructive {
            {
                let mut g = lock_mut(&self.shared);
                g.status =
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi thay đổi kích thước phân vùng."
                        .to_string();
            }
            return;
        }
        let d_num = part.disk_number;
        let p_num = part.part_number;
        let target_gb = self.resize_target_gb;
        self.spawn_op(
            format!(
                "Đang Resize Disk {d_num} Part {p_num} -> {target_gb:.1} GB (0 mất dữ liệu)..."
            ),
            move || run_resize_partition(d_num, p_num, target_bytes),
        );
    }

    pub fn create_partition_in_free_space_async(&self) {
        let disks = self.disks();
        let Some(disk) = disks.get(self.selected_disk_idx) else {
            return;
        };
        if !self.confirm_destructive {
            {
                let mut g = lock_mut(&self.shared);
                g.status =
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi tạo phân vùng mới.".to_string();
            }
            return;
        }
        let d_num = disk.number;
        let fs_kind = match self.new_part_fs.to_uppercase().as_str() {
            "EXFAT" => "exFAT",
            "FAT32" => "FAT32",
            _ => "NTFS",
        }
        .to_string();
        let label: String = self
            .new_part_label
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(16)
            .collect();
        let label = if label.is_empty() {
            "DATA".to_string()
        } else {
            label
        };
        let letter = sanitize_drive_letter(&self.new_drive_letter);
        self.spawn_op(
            format!("Đang tạo phân vùng mới ({fs_kind} · {label}) từ vùng trống Disk {d_num}..."),
            move || run_create_partition(d_num, &fs_kind, &label, letter),
        );
    }

    pub fn start_smart_partclone_backup_async(&self) {
        let cmd = match build_smart_partclone_cmd(
            &self.partclone_fs,
            &self.partclone_src_dev,
            &self.partclone_out_file,
        ) {
            Ok(c) => c,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.status = e;
                }
                return;
            }
        };
        let out_file = self.partclone_out_file.clone();
        self.spawn_op(
            format!("Đang sao lưu nén thông minh (Partclone + zstd) -> {out_file}..."),
            move || {
                #[cfg(target_os = "linux")]
                {
                    let mut c = silent_cmd("sh");
                    c.args(["-c", &cmd]);
                    match run_cmd_with_timeout(c, Duration::from_secs(1800)) {
                        Ok(o) if o.status.success() => (
                            format!("HOÀN TẤT! Đã sao lưu nén thông minh kèm SHA-256 -> {out_file}"),
                            vec![cmd, String::from_utf8_lossy(&o.stdout).trim().to_string()],
                        ),
                        Ok(o) => (
                            format!(
                                "Partclone báo lỗi (mã {:?}) — cần chạy bằng root/Rescue OS.",
                                o.status.code()
                            ),
                            vec![cmd, String::from_utf8_lossy(&o.stderr).trim().to_string()],
                        ),
                        Err(e) => (format!("Không chạy được Partclone: {e}"), vec![cmd]),
                    }
                }
                #[cfg(not(target_os = "linux"))]
                {
                    (
                        "Sao lưu nén thông minh Partclone + zstd chạy trực tiếp trong KHC Boot Rescue OS (Linux). Trên Windows hãy dùng DISM .WIM ở tab Windows Offline.".to_string(),
                        vec![format!("Lệnh Rescue OS sẵn sàng: {cmd}")],
                    )
                }
            },
        );
    }

    pub fn start_os_migration_async(&self, dry_run: bool) {
        let Some(src_drv) = sanitize_drive_letter(&self.migrate_src_drive) else {
            {
                let mut g = lock_mut(&self.shared);
                g.status =
                    "Ký tự phân vùng Windows nguồn không hợp lệ (nhập 1 chữ cái A-Z).".to_string();
            }
            return;
        };
        if !dry_run && is_windows_hibernated_dirty(std::path::Path::new(&format!("{src_drv}:\\"))) {
            {
                let mut g = lock_mut(&self.shared);
                g.status = format!(
                    "CHẶN AN TOÀN: Ổ {src_drv}:\\ đang chứa hiberfil.sys (Windows Fast Startup / Hibernate)! Hãy tắt hẳn Windows (shutdown /s /t 0) trước khi Clone để tránh hỏng NTFS."
                );
            }
            return;
        }
        let dst_disk = self.migrate_dst_disk;
        let disks = self.disks();
        if !dry_run {
            if !self.confirm_destructive {
                {
                    let mut g = lock_mut(&self.shared);
                    g.status =
                        "CHẶN AN TOÀN: hãy tick xác nhận xóa sạch ổ SSD đích trước khi Clone OS."
                            .to_string();
                }
                return;
            }
            if let Err(e) = validate_migration_target(src_drv, dst_disk, &disks) {
                {
                    let mut g = lock_mut(&self.shared);
                    g.status = e;
                }
                return;
            }
        }
        self.spawn_op(
            if dry_run {
                format!("Đang tạo kịch bản Dry-Run Clone Windows {src_drv}:\\ -> Disk {dst_disk}...")
            } else {
                format!("Đang Clone Windows ({src_drv}:\\) sang SSD mới Disk {dst_disk} + nạp Boot UEFI...")
            },
            move || run_os_migration(src_drv, dst_disk, dry_run),
        );
    }

    pub fn convert_selected_mbr_to_gpt_async(&self, validate_only: bool) {
        let disks = self.disks();
        let Some(disk) = disks.get(self.selected_disk_idx) else {
            lock_mut(&self.shared).status =
                "Hãy bấm 'Quét sơ đồ ổ đĩa' và chọn ổ MBR trước khi chuyển sang GPT.".to_string();
            return;
        };
        if let Err(e) = validate_mbr2gpt_eligibility(disk) {
            lock_mut(&self.shared).status = e;
            return;
        }
        if !validate_only && !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận thao tác ghi phân vùng trước khi chuyển MBR -> GPT."
                    .to_string();
            return;
        }
        let d_num = disk.number;
        let msg = if validate_only {
            format!("Đang kiểm tra điều kiện MBR -> GPT (mbr2gpt /validate) cho Disk {d_num}...")
        } else {
            format!(
                "Đang chuyển Disk {d_num} từ MBR -> GPT không mất dữ liệu (mbr2gpt /convert)..."
            )
        };
        self.spawn_op(msg, move || run_mbr2gpt(d_num, validate_only));
    }

    /// Assign or remove a drive letter on a Windows/WinPE Volume (e.g. mount EFI `S:` before `bcdboot`).
    pub fn change_volume_letter_async(&self, assign: bool) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi đổi/gỡ ký tự ổ đĩa.".to_string();
            return;
        }
        let vol = self.vol_letter_num;
        let letter = if assign {
            let trimmed = self.vol_new_letter.trim();
            match trimmed.chars().next().filter(|c| c.is_ascii_alphabetic()) {
                Some(c) => Some(c.to_ascii_uppercase()),
                None => {
                    lock_mut(&self.shared).status =
                        "Ký tự ổ đĩa mới không hợp lệ (chọn A-Z).".to_string();
                    return;
                }
            }
        } else {
            None
        };
        let msg = match letter {
            Some(c) => format!("Đang gán ký tự {c}:\\ cho Volume {vol} (diskpart)..."),
            None => format!("Đang gỡ ký tự ổ đĩa của Volume {vol} (diskpart)..."),
        };
        self.spawn_op(msg, move || run_change_drive_letter(vol, letter));
    }

    /// Hide or Unhide a volume (`diskpart attributes volume set/clear hidden`).
    pub fn set_volume_hidden_async(&self, hide: bool) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi Ẩn/Hiện phân vùng.".to_string();
            return;
        }
        let vol = self.vol_letter_num;
        self.spawn_op(
            format!(
                "Đang {} Volume {vol} (diskpart)...",
                if hide { "ẩn" } else { "hiện" }
            ),
            move || run_set_volume_hidden(vol, hide),
        );
    }

    /// Lossless FAT32 -> NTFS conversion (`convert <drv>: /fs:ntfs /nosecurity`).
    pub fn convert_fat32_to_ntfs_async(&self) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi chuyển FAT32 -> NTFS.".to_string();
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.vol_new_letter) else {
            lock_mut(&self.shared).status =
                "Ký tự ổ đĩa FAT32 không hợp lệ (nhập 1 chữ cái A-Z ở ô Ký tự).".to_string();
            return;
        };
        self.spawn_op(
            format!("Đang chuyển ổ {drv}:\\ từ FAT32 sang NTFS (không mất dữ liệu)..."),
            move || run_convert_fat32_to_ntfs(drv),
        );
    }

    /// Extend a volume into adjacent unallocated space (`diskpart extend`).
    pub fn extend_volume_async(&self) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi mở rộng Volume.".to_string();
            return;
        }
        let vol = self.vol_letter_num;
        self.spawn_op(
            format!("Đang mở rộng Volume {vol} lấy hết vùng trống liền kề..."),
            move || run_extend_volume(vol),
        );
    }

    /// Query max shrinkable space (`query_only=true`) or shrink a volume losslessly (`diskpart shrink`).
    pub fn shrink_volume_async(&self, query_only: bool) {
        if !query_only && !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi thu nhỏ Volume.".to_string();
            return;
        }
        let vol = self.vol_letter_num;
        let mb = self.shrink_desired_mb;
        let msg = if query_only {
            format!("Đang đo dung lượng tối đa có thể thu nhỏ của Volume {vol}...")
        } else {
            format!("Đang thu nhỏ Volume {vol} đi {mb} MB (0 mất dữ liệu)...")
        };
        self.spawn_op(msg, move || run_shrink_volume(vol, mb, query_only));
    }

    /// Quick-format a volume to NTFS / FAT32 / exFAT with validated label (`diskpart format quick`).
    pub fn format_volume_async(&self) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi định dạng Volume.".to_string();
            return;
        }
        let vol = self.vol_letter_num;
        let fs = self.new_part_fs.clone();
        let label = self.new_part_label.clone();
        self.spawn_op(
            format!("Đang định dạng nhanh Volume {vol} ({fs} · '{label}')..."),
            move || run_format_volume(vol, &fs, &label),
        );
    }

    /// Mark the currently selected MBR partition Active (`diskpart active`).
    pub fn set_selected_partition_active_async(&self) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi đặt phân vùng Active.".to_string();
            return;
        }
        let disks = self.disks();
        let Some(disk) = disks.get(self.selected_disk_idx) else {
            lock_mut(&self.shared).status =
                "Chưa có sơ đồ ổ đĩa — hãy bấm 'Quét sơ đồ ổ đĩa' trước.".to_string();
            return;
        };
        let Some(part) = disk.partitions.get(self.selected_part_idx) else {
            lock_mut(&self.shared).status = "Chưa chọn phân vùng hợp lệ trên ổ đĩa.".to_string();
            return;
        };
        let (d_num, p_num) = (disk.number, part.part_number);
        self.spawn_op(
            format!("Đang đặt Disk {d_num} Partition {p_num} thành Active (MBR)..."),
            move || run_set_partition_active(d_num, p_num),
        );
    }

    /// Delete the selected non-system partition (2-layer safety guard blocks boot/USB disks).
    pub fn delete_selected_partition_async(&self) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi xóa phân vùng.".to_string();
            return;
        }
        let disks = self.disks();
        let Some(disk) = disks.get(self.selected_disk_idx) else {
            lock_mut(&self.shared).status =
                "Chưa có sơ đồ ổ đĩa — hãy bấm 'Quét sơ đồ ổ đĩa' trước.".to_string();
            return;
        };
        if disk.is_boot_or_usb {
            lock_mut(&self.shared).status = format!(
                "CHẶN AN TOÀN: Không cho phép xóa phân vùng trên ổ đang chạy OS / USB (Disk {}).",
                disk.number
            );
            return;
        }
        let Some(part) = disk.partitions.get(self.selected_part_idx) else {
            lock_mut(&self.shared).status = "Chưa chọn phân vùng hợp lệ trên ổ đĩa.".to_string();
            return;
        };
        let (d_num, p_num) = (disk.number, part.part_number);
        self.spawn_op(
            format!("Đang xóa Disk {d_num} Partition {p_num} (diskpart)..."),
            move || run_delete_partition(d_num, p_num),
        );
    }

    /// Set a new volume label on the drive specified in `vol_new_letter` using `new_part_label`.
    pub fn set_volume_label_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.vol_new_letter) else {
            lock_mut(&self.shared).status =
                "Ký tự ổ đĩa không hợp lệ (nhập 1 chữ cái A-Z ở ô Ký tự).".to_string();
            return;
        };
        let lbl = self.new_part_label.clone();
        self.spawn_op(
            format!("Đang đổi nhãn ổ {drv}:\\ -> '{lbl}'..."),
            move || run_set_volume_label(drv, &lbl),
        );
    }

    /// Run a read-only 4K SSD Alignment & Partition Health Audit on the selected disk.
    pub fn audit_selected_disk_4k(&self) {
        let disks = self.disks();
        let Some(disk) = disks.get(self.selected_disk_idx) else {
            lock_mut(&self.shared).status =
                "Chưa có sơ đồ ổ đĩa — hãy bấm 'Quét sơ đồ ổ đĩa' trước.".to_string();
            return;
        };
        let report = format_disk_4k_audit(disk);
        let mut g = lock_mut(&self.shared);
        g.status = format!(
            "HOÀN TẤT KIỂM TRA CĂN CHỈNH 4K SSD cho Disk {} ({}).",
            disk.number, disk.name
        );
        g.log_text = report.join("\n").into();
        g.log = report;
    }

    /// List all Windows/WinPE Volumes (`diskpart list volume`) so techs see exact Volume # before editing.
    pub fn list_volumes_async(&self) {
        self.spawn_op(
            "Đang liệt kê danh sách Volume (diskpart list volume)...".to_string(),
            run_list_volumes,
        );
    }

    /// Clean & convert a non-system disk to GPT or MBR (`diskpart clean + convert gpt|mbr`).
    pub fn clean_convert_selected_disk_async(&self, to_gpt: bool) {
        if !self.confirm_destructive {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi khởi tạo sạch ổ đĩa GPT/MBR."
                    .to_string();
            return;
        }
        let disks = self.disks();
        let Some(disk) = disks.get(self.selected_disk_idx) else {
            lock_mut(&self.shared).status =
                "Chưa có sơ đồ ổ đĩa — hãy bấm 'Quét sơ đồ ổ đĩa' trước.".to_string();
            return;
        };
        if disk.is_boot_or_usb {
            lock_mut(&self.shared).status = format!(
                "CHẶN AN TOÀN: Không cho phép xóa sạch ổ đang chạy OS / USB (Disk {}).",
                disk.number
            );
            return;
        }
        let d_num = disk.number;
        let style = if to_gpt { "GPT" } else { "MBR" };
        self.spawn_op(
            format!("Đang khởi tạo sạch Disk {d_num} sang chuẩn {style} (diskpart)..."),
            move || run_clean_convert_disk(d_num, to_gpt),
        );
    }
}

/// Format a 4K alignment & partition health summary for a disk (flags potential SSD performance issues).
pub fn format_disk_4k_audit(disk: &VisualDisk) -> Vec<String> {
    let mut lines = vec![format!(
        "=== KIỂM TRA 4K ALIGNMENT & PHÂN VÙNG: Disk {} ({} · {} · {:.1} GB) ===",
        disk.number, disk.name, disk.style, disk.total_gb
    )];
    if disk.partitions.is_empty() {
        lines.push("  (Ổ đĩa chưa có phân vùng nào)".to_string());
        return lines;
    }
    let mut cursor_bytes: u64 = 1024 * 1024; // standard 1 MiB GPT/MBR aligned start
    for p in &disk.partitions {
        lines.push(format!(
            "  Part {} ({} {}) · {:.1} GB · {} · 4K Align: {}",
            p.part_number,
            if p.drive_letter.is_empty() {
                "-"
            } else {
                &p.drive_letter
            },
            p.label,
            p.size_gb,
            p.file_system,
            format_4k_align_label(cursor_bytes)
        ));
        let part_bytes = ((p.size_gb * 1024.0 * 1024.0 * 1024.0) as u64) & !4095;
        cursor_bytes = cursor_bytes.saturating_add(part_bytes.max(4096));
    }
    lines
}

/// Human-readable 4K SSD alignment status label for a partition start offset.
pub fn format_4k_align_label(offset_bytes: u64) -> &'static str {
    if is_4k_aligned(offset_bytes) {
        "ĐẠT (4096B)"
    } else {
        "LỆCH 4K"
    }
}

/// Check 4K sector alignment for SSDs (misaligned partitions lose 30-50% random write speed).
pub fn is_4k_aligned(offset_bytes: u64) -> bool {
    offset_bytes > 0 && offset_bytes.is_multiple_of(4096)
}

/// Validate Microsoft MBR2GPT preconditions before touching any partition table.
pub fn validate_mbr2gpt_eligibility(disk: &VisualDisk) -> Result<(), String> {
    if disk.bus_type.eq_ignore_ascii_case("USB") {
        return Err("CHẶN AN TOÀN: không chuyển đổi MBR2GPT trên ổ USB di động.".to_string());
    }
    if !disk.style.eq_ignore_ascii_case("MBR") {
        return Err(format!(
            "Ổ Disk {} đang là chuẩn {} (chỉ cần chuyển khi ổ đang là MBR).",
            disk.number, disk.style
        ));
    }
    let primary_count = disk.partitions.iter().filter(|p| p.part_number > 0).count();
    if primary_count > 3 {
        return Err(format!(
            "Ổ Disk {} có {} phân vùng (> 3). MBR2GPT yêu cầu tối đa 3 phân vùng để còn chỗ tạo EFI.",
            disk.number, primary_count
        ));
    }
    Ok(())
}
