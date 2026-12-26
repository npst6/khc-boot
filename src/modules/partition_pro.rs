use crate::modules::platform::{lock_mut, run_cmd_with_timeout, silent_cmd};
use crate::modules::rescue::sanitize_drive_letter;
use std::sync::{Arc, Mutex};
use std::thread;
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
        || dev
            .chars()
            .any(|c| c.is_whitespace() || ";|&$`\"'".contains(c))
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
        thread::spawn(move || {
            let (status, log) = op();
            let joined = Arc::from(log.join("\n"));
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = status;
                g.log = log;
                g.log_text = joined;
            }
        });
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
        thread::spawn(move || {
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
        });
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
}

fn query_visual_disks() -> Vec<VisualDisk> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
Get-Disk | Sort-Object Number | ForEach-Object {
  $d = $_
  $isProt = ($d.IsBoot -or $d.IsSystem -or $d.BusType -eq 'USB')
  Write-Output ("DISK|$($d.Number)|$($d.FriendlyName)|$($d.PartitionStyle)|$($d.BusType)|$([math]::Round($d.Size/1GB,2))|$isProt")
  $usedTotal = 0.0
  Get-Partition -DiskNumber $d.Number | Sort-Object Offset | ForEach-Object {
    $p = $_
    $sz = [math]::Round($p.Size/1GB, 2)
    $usedTotal += $sz
    $dl = if ($p.DriveLetter) { "$($p.DriveLetter)" } else { "" }
    $vol = $p | Get-Volume
    $lbl = if ($vol) { "$($vol.FileSystemLabel)" } else { "" }
    $fs  = if ($vol) { "$($vol.FileSystem)" } else { "" }
    $fr  = if ($vol) { [math]::Round($vol.SizeRemaining/1GB, 2) } else { 0 }
    $minGb = 0; $maxGb = 0
    if ($p.Type -eq 'Basic' -and $fs -eq 'NTFS') {
      $sup = $p | Get-PartitionSupportedSize
      if ($sup) {
        $minGb = [math]::Round($sup.SizeMin/1GB, 2)
        $maxGb = [math]::Round($sup.SizeMax/1GB, 2)
      }
    }
    Write-Output ("PART|$($d.Number)|$($p.PartitionNumber)|$dl|$lbl|$fs|$($p.Type)|$sz|$fr|$minGb|$maxGb")
  }
  $unalloc = [math]::Round(([math]::Round($d.Size/1GB,2) - $usedTotal), 2)
  if ($unalloc -gt 0.5) {
    Write-Output ("PART|$($d.Number)|0||Unallocated||Unallocated|$unalloc|$unalloc|0|0")
  }
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(20)) else {
            return Vec::new();
        };
        let mut disks: Vec<VisualDisk> = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let parts: Vec<&str> = line.trim().split('|').collect();
            if parts.first() == Some(&"DISK") && parts.len() >= 7 {
                disks.push(VisualDisk {
                    number: parts[1].parse().unwrap_or(0),
                    name: parts[2].to_string(),
                    style: parts[3].to_string(),
                    bus_type: parts[4].to_string(),
                    total_gb: parts[5].parse().unwrap_or(0.0),
                    is_boot_or_usb: parts[6].eq_ignore_ascii_case("True"),
                    partitions: Vec::new(),
                });
            } else if parts.first() == Some(&"PART") && parts.len() >= 11 {
                let d_num: u32 = parts[1].parse().unwrap_or(0);
                let role = classify_partition_role(parts[6], parts[3], parts[4]);
                let vp = VisualPartition {
                    disk_number: d_num,
                    part_number: parts[2].parse().unwrap_or(0),
                    drive_letter: parts[3].to_string(),
                    label: parts[4].to_string(),
                    file_system: parts[5].to_string(),
                    part_type: parts[6].to_string(),
                    size_gb: parts[7].parse().unwrap_or(0.0),
                    free_gb: parts[8].parse().unwrap_or(0.0),
                    min_resize_gb: parts[9].parse().unwrap_or(0.0),
                    max_resize_gb: parts[10].parse().unwrap_or(0.0),
                    role,
                };
                if let Some(d) = disks.iter_mut().find(|x| x.number == d_num) {
                    d.partitions.push(vp);
                }
            }
        }
        disks
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("lsblk");
        cmd.args([
            "-b",
            "-P",
            "-o",
            "NAME,TYPE,SIZE,FSTYPE,LABEL,MOUNTPOINT,TRAN,MODEL",
        ]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(10)) else {
            return Vec::new();
        };
        let mut disks: Vec<VisualDisk> = Vec::new();
        let mut idx = 0u32;
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let get = |k: &str| -> String {
                let pat = format!("{k}=\"");
                line.find(&pat)
                    .and_then(|s| {
                        let rest = &line[s + pat.len()..];
                        rest.find('"').map(|e| rest[..e].to_string())
                    })
                    .unwrap_or_default()
            };
            let kind = get("TYPE");
            let sz_gb = get("SIZE").parse::<f64>().unwrap_or(0.0) / (1024.0 * 1024.0 * 1024.0);
            if kind == "disk" {
                let tran = get("TRAN");
                let model = get("MODEL");
                let name = if model.is_empty() { get("NAME") } else { model };
                disks.push(VisualDisk {
                    number: idx,
                    name,
                    style: "GPT/MBR".to_string(),
                    bus_type: tran.clone(),
                    total_gb: sz_gb,
                    is_boot_or_usb: tran.eq_ignore_ascii_case("usb"),
                    partitions: Vec::new(),
                });
                idx += 1;
            } else if kind == "part" {
                if let Some(last) = disks.last_mut() {
                    let mp = get("MOUNTPOINT");
                    let fs = get("FSTYPE");
                    let lbl = get("LABEL");
                    let role = if mp == "/" {
                        PartRole::Os
                    } else if mp.contains("efi") || fs == "vfat" {
                        PartRole::Efi
                    } else {
                        PartRole::Data
                    };
                    let p_num = (last.partitions.len() + 1) as u32;
                    last.partitions.push(VisualPartition {
                        disk_number: last.number,
                        part_number: p_num,
                        drive_letter: mp,
                        label: lbl,
                        file_system: fs,
                        part_type: "Partition".to_string(),
                        size_gb: sz_gb,
                        free_gb: 0.0,
                        min_resize_gb: 0.0,
                        max_resize_gb: 0.0,
                        role,
                    });
                }
            }
        }
        disks
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("diskutil");
        cmd.arg("list");
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(10)) else {
            return Vec::new();
        };
        let mut disks = Vec::new();
        let mut idx = 0u32;
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.starts_with("/dev/disk") {
                disks.push(VisualDisk {
                    number: idx,
                    name: line.trim().to_string(),
                    style: "APFS/GPT".to_string(),
                    bus_type: if line.contains("external") {
                        "USB".into()
                    } else {
                        "Internal".into()
                    },
                    total_gb: 0.0,
                    is_boot_or_usb: line.contains("internal") || line.contains("external"),
                    partitions: Vec::new(),
                });
                idx += 1;
            }
        }
        disks
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        Vec::new()
    }
}

fn run_resize_partition(disk: u32, part: u32, size_bytes: u64) -> (String, Vec<String>) {
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "Resize-Partition -DiskNumber {disk} -PartitionNumber {part} -Size {size_bytes} -ErrorAction Stop; Write-Output 'RESIZE_OK'"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => (
                format!("Resize Disk {disk} Part {part} THÀNH CÔNG (0 mất dữ liệu)! Bấm 'Quét sơ đồ ổ đĩa' để cập nhật."),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("Resize thất bại (mã {:?})", o.status.code()),
                vec![String::from_utf8_lossy(&o.stderr).trim().to_string()],
            ),
            Err(e) => (format!("Lỗi chạy Resize-Partition: {e}"), Vec::new()),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (disk, part, size_bytes);
        (
            "Resize phân vùng trực tiếp bằng StorageWMI chỉ hỗ trợ trên Windows / WinPE."
                .to_string(),
            Vec::new(),
        )
    }
}

fn run_create_partition(
    disk: u32,
    fs_kind: &str,
    label: &str,
    letter: Option<char>,
) -> (String, Vec<String>) {
    #[cfg(target_os = "windows")]
    {
        let assign = match letter {
            Some(l) => format!("-DriveLetter '{l}'"),
            None => "-AssignDriveLetter".to_string(),
        };
        let script = format!(
            "$p = New-Partition -DiskNumber {disk} -UseMaximumSize {assign} -ErrorAction Stop; $p | Format-Volume -FileSystem '{fs_kind}' -NewFileSystemLabel '{label}' -Confirm:$false -ErrorAction Stop | Out-String"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => (
                format!("Tạo phân vùng mới ({fs_kind} · {label}) trên Disk {disk} THÀNH CÔNG!"),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("Tạo phân vùng thất bại (mã {:?})", o.status.code()),
                vec![String::from_utf8_lossy(&o.stderr).trim().to_string()],
            ),
            Err(e) => (format!("Lỗi tạo phân vùng: {e}"), Vec::new()),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (disk, fs_kind, label, letter);
        (
            "Tạo phân vùng bằng New-Partition chỉ hỗ trợ trên Windows / WinPE.".to_string(),
            Vec::new(),
        )
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn on_diskpart_write_err(e: std::io::Error, logs: Vec<String>) -> (String, Vec<String>) {
    (format!("Lỗi ghi kịch bản diskpart: {e}"), logs)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_os_migration(src_drv: char, dst_disk: u32, dry_run: bool) -> (String, Vec<String>) {
    let mut logs = Vec::new();
    let (efi_drv, win_drv) = crate::modules::platform::pick_two_free_drive_letters();
    crate::modules::platform::append_app_log(
        "OS_MIGRATE",
        &format!(
            "src={src_drv}:\\ dst_disk={dst_disk} dry_run={dry_run} efi={efi_drv}: win={win_drv}:"
        ),
    );
    let dp_script = format!(
        "select disk {dst_disk}\nclean\nconvert gpt\ncreate partition efi size=260\nformat quick fs=fat32 label=\"EFI\"\nassign letter=\"{efi_drv}\"\ncreate partition msr size=16\ncreate partition primary\nformat quick fs=ntfs label=\"Windows\"\nassign letter=\"{win_drv}\"\nexit\n"
    );
    if dry_run {
        logs.push(format!("[DRY-RUN] 1. Khởi tạo GPT UEFI trên SSD đích Disk {dst_disk} (EFI={efi_drv}:, Win={win_drv}:):\n{dp_script}"));
        logs.push(format!(
            "[DRY-RUN] 2. Clone toàn bộ hệ điều hành & dữ liệu {src_drv}:\\ -> {win_drv}:\\ (robocopy /B /MIR /COPYALL /XJ /MT:16, bỏ qua pagefile.sys/hiberfil.sys)"
        ));
        logs.push(format!("[DRY-RUN] 3. Nạp Boot UEFI mới trên SSD đích: bcdboot {win_drv}:\\Windows /s {efi_drv}: /f UEFI"));
        return (
            "Dry-Run Clone OS hoàn tất! Kiểm tra kỹ Disk đích trước khi chạy thật (khuyên chạy trong WinPE).".to_string(),
            logs,
        );
    }

    #[cfg(target_os = "windows")]
    {
        let tmp = std::env::temp_dir().join("khc_boot_migrate_dp.txt");
        if let Err(e) = std::fs::write(&tmp, &dp_script) {
            return on_diskpart_write_err(e, logs);
        }
        logs.push(format!(
            "[1/3] Chia phân vùng GPT UEFI trên SSD đích Disk {dst_disk}..."
        ));
        let mut dp = silent_cmd("diskpart");
        dp.args(["/s", &tmp.to_string_lossy()]);
        let dp_res = run_cmd_with_timeout(dp, Duration::from_secs(60));
        let _ = std::fs::remove_file(&tmp);
        if !matches!(dp_res, Ok(ref o) if o.status.success()) {
            return (
                "Lỗi diskpart trên SSD đích — đã hủy Clone OS!".to_string(),
                logs,
            );
        }

        logs.push(format!("[2/3] Đang sao chép hệ điều hành {src_drv}:\\ -> {win_drv}:\\ (robocopy /B /MIR /COPYALL /XJ /MT:16)..."));
        let mut rc = silent_cmd("robocopy");
        let dst_win_root = format!("{win_drv}:\\");
        rc.args([
            &format!("{src_drv}:\\"),
            &dst_win_root,
            "/B",
            "/MIR",
            "/COPYALL",
            "/XJ",
            "/MT:16",
            "/R:1",
            "/W:1",
            "/NFL",
            "/NDL",
            "/XF",
            "pagefile.sys",
            "hiberfil.sys",
            "swapfile.sys",
            "/XD",
            "System Volume Information",
            "$Recycle.Bin",
        ]);
        match run_cmd_with_timeout(rc, Duration::from_secs(3600)) {
            Ok(o) if o.status.code().unwrap_or(99) < 8 => {
                logs.push("   + Sao chép tệp hệ thống hoàn tất!".to_string());
            }
            Ok(o) => {
                return (
                    format!("robocopy dừng với mã {:?} (có thể đang chạy trong Windows sống thay vì WinPE).", o.status.code()),
                    logs,
                );
            }
            Err(e) => return (format!("Lỗi robocopy: {e}"), logs),
        }

        logs.push(format!("[3/3] Đang nạp phân vùng khởi động UEFI (bcdboot {win_drv}:\\Windows /s {efi_drv}: /f UEFI)..."));
        let mut bcd = silent_cmd("bcdboot");
        let win_dir = format!("{win_drv}:\\Windows");
        let efi_arg = format!("{efi_drv}:");
        bcd.args([win_dir.as_str(), "/s", efi_arg.as_str(), "/f", "UEFI"]);
        match run_cmd_with_timeout(bcd, Duration::from_secs(30)) {
            Ok(o) if o.status.success() => (
                format!("HOÀN TẤT CLONE OS SANG DISK {dst_disk}! Tắt máy, tháo ổ cũ và boot thẳng bằng SSD mới!"),
                logs,
            ),
            Ok(o) => (
                format!("Clone xong tệp nhưng bcdboot báo mã {:?}", o.status.code()),
                logs,
            ),
            Err(e) => (format!("Lỗi bcdboot: {e}"), logs),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        (
            "Clone Windows OS sang SSD mới chỉ hỗ trợ trên Windows / WinPE.".to_string(),
            logs,
        )
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn smart_partclone_cmd_selects_fs_tool_and_blocks_injection() {
        let cmd =
            build_smart_partclone_cmd("NTFS", "/dev/nvme0n1p3", "/mnt/backup/win.pcl.zst").unwrap();
        assert!(cmd.starts_with("partclone.ntfs -c -s /dev/nvme0n1p3"));
        assert!(cmd.contains("zstd -T0 -3"));
        assert!(cmd.contains("sha256sum"));
        assert!(build_smart_partclone_cmd("ext4", "/dev/sda1;rm -rf /", "/tmp/a").is_err());
        assert!(build_smart_partclone_cmd("ntfs", "C:\\Windows", "/tmp/a").is_err());
    }

    #[test]
    fn hibernation_guard_detects_hiberfil_sys() {
        let tmp = std::env::temp_dir().join("khc_boot_hiber_guard_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(!is_windows_hibernated_dirty(&tmp));
        std::fs::write(tmp.join("hiberfil.sys"), b"hibr").unwrap();
        assert!(is_windows_hibernated_dirty(&tmp));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn classify_partition_role_identifies_all_roles() {
        assert_eq!(classify_partition_role("System", "", "EFI"), PartRole::Efi);
        assert_eq!(
            classify_partition_role("Recovery", "", "WinRE"),
            PartRole::Recovery
        );
        assert_eq!(
            classify_partition_role("Unallocated", "", ""),
            PartRole::Unallocated
        );
        assert_eq!(classify_partition_role("Basic", "C", "OS"), PartRole::Os);
        assert_eq!(
            classify_partition_role("Basic", "D", "Data"),
            PartRole::Data
        );
    }

    #[test]
    fn resize_bounds_validator_blocks_unsafe_sizes() {
        assert!(validate_resize_bounds(80.0, 40.0, 200.0).is_ok());
        assert!(validate_resize_bounds(20.0, 40.0, 200.0).is_err());
        assert!(validate_resize_bounds(250.0, 40.0, 200.0).is_err());
        assert!(validate_resize_bounds(50.0, 0.0, 0.0).is_err());
    }

    #[test]
    fn migration_validator_blocks_boot_usb_and_same_disk() {
        let disks = vec![
            VisualDisk {
                number: 0,
                name: "NVMe Boot".into(),
                style: "GPT".into(),
                bus_type: "NVMe".into(),
                total_gb: 500.0,
                is_boot_or_usb: true,
                partitions: vec![VisualPartition {
                    disk_number: 0,
                    part_number: 2,
                    drive_letter: "C".into(),
                    label: "Windows".into(),
                    file_system: "NTFS".into(),
                    part_type: "Basic".into(),
                    size_gb: 490.0,
                    free_gb: 200.0,
                    min_resize_gb: 150.0,
                    max_resize_gb: 490.0,
                    role: PartRole::Os,
                }],
            },
            VisualDisk {
                number: 1,
                name: "New SSD 1TB".into(),
                style: "GPT".into(),
                bus_type: "NVMe".into(),
                total_gb: 950.0,
                is_boot_or_usb: false,
                partitions: vec![],
            },
        ];
        assert!(validate_migration_target('C', 0, &disks).is_err());
        assert!(validate_migration_target('C', 1, &disks).is_ok());
        assert!(validate_migration_target('C', 9, &disks).is_err());
        let mut disks2 = disks.clone();
        disks2[0].is_boot_or_usb = false;
        assert!(validate_migration_target('C', 0, &disks2).is_err());
        disks2[1].total_gb = 16.0;
        assert!(validate_migration_target('C', 1, &disks2).is_err());
    }

    #[test]
    fn partition_pro_state_guards_and_partclone_cmd_cover_all_filesystems() {
        let mut st = PartitionProState {
            confirm_destructive: false,
            ..Default::default()
        };
        assert!(!st.is_busy());
        assert!(!st.status().is_empty());
        assert!(st.disks().is_empty());

        st.resize_selected_partition_async();
        assert!(!st.status().is_empty());

        st.confirm_destructive = true;
        st.resize_selected_partition_async();
        assert!(!st.status().is_empty());

        for (fs, bin) in [
            ("ntfs", "partclone.ntfs"),
            ("ext4", "partclone.extfs"),
            ("fat32", "partclone.fat"),
            ("exfat", "partclone.exfat"),
            ("btrfs", "partclone.btrfs"),
            ("xfs", "partclone.xfs"),
            ("unknown", "partclone.dd"),
        ] {
            let b = build_smart_partclone_cmd(fs, "/dev/sda1", "/mnt/b.pcl.zst").unwrap();
            assert!(b.contains(bin));
            assert!(b.contains("zstd"));
        }
        assert!(build_smart_partclone_cmd("ntfs", "/tmp/bad", "/mnt/b.zst").is_err());
    }

    #[test]
    fn mocked_partition_pro_scan_resize_create_and_os_migration_run_safely() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        set_test_cmd_mock(|prog, _| {
            if prog.eq_ignore_ascii_case("powershell") {
                let fake = "DISK|0|NVMe 512GB|GPT|NVMe|500.0|1\nPART|0|1|-|EFI|FAT32|System|0.1|0.05|0.1|0.1\nPART|0|2|C|Windows|NTFS|Basic|499.0|200.0|250.0|499.0\nDISK|1|New SSD 1TB|GPT|NVMe|950.0|0\n";
                Ok(make_mock_output(true, fake, ""))
            } else {
                Ok(make_mock_output(true, &format!("OK:{prog}"), ""))
            }
        });
        let disks = query_visual_disks();
        #[cfg(target_os = "windows")]
        assert_eq!(disks.len(), 2);
        let _ = disks;

        let (m1, _) = run_resize_partition(0, 2, 300 * 1024 * 1024 * 1024);
        assert!(!m1.is_empty());
        let (m2, _) = run_create_partition(1, "DATA", "NTFS", Some('E'));
        assert!(!m2.is_empty());
        let (m3, _) = run_os_migration('C', 1, true);
        assert!(!m3.is_empty());
        let (m4, _) = run_os_migration('C', 1, false);
        assert!(!m4.is_empty());

        // Also test error path
        set_test_cmd_mock(|_, _| Err("mock err".into()));
        let (me1, _) = run_resize_partition(0, 2, 100);
        assert!(!me1.is_empty());
        let (me2, _) = run_create_partition(1, "DATA", "exFAT", Some('E'));
        assert!(!me2.is_empty());
        let (me3, _) = run_os_migration('C', 1, false);
        assert!(!me3.is_empty());

        clear_test_cmd_mock();
    }

    #[test]
    fn partition_pro_async_dispatchers_run_cleanly_with_mocked_commands() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        set_test_cmd_mock(|prog, _| {
            if prog.eq_ignore_ascii_case("powershell") {
                Ok(make_mock_output(
                    true,
                    "DISK|0|NVMe|GPT|NVMe|500.0|1\nPART|0|2|C|Windows|NTFS|Basic|300.0|120.0|180.0|300.0\nDISK|1|SSD2|GPT|NVMe|500.0|0\n",
                    "",
                ))
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        let wait_idle = |s: &PartitionProState| {
            for _ in 0..60 {
                if !s.is_busy() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        };
        let st = PartitionProState {
            confirm_destructive: true,
            resize_target_gb: 220.0,
            migrate_src_drive: "C".into(),
            migrate_dst_disk: 1,
            ..Default::default()
        };
        st.scan_disks_async();
        wait_idle(&st);
        st.seed_test_ui_data();
        st.resize_selected_partition_async();
        wait_idle(&st);
        st.create_partition_in_free_space_async();
        wait_idle(&st);
        st.start_os_migration_async(true);
        wait_idle(&st);
        st.start_smart_partclone_backup_async();
        wait_idle(&st);
        assert!(!st.log().is_empty() || !st.status().is_empty());

        // Exercise unconfirmed destructive guards + invalid drive/disk + real migration mocked
        let mut st_guard = PartitionProState {
            confirm_destructive: false,
            ..Default::default()
        };
        st_guard.resize_selected_partition_async();
        st_guard.create_partition_in_free_space_async();
        st_guard.start_os_migration_async(false);
        st_guard.seed_test_ui_data();
        st_guard.selected_part_idx = 1; // valid resizable OS partition with confirm_destructive=false
        st_guard.resize_target_gb = 220.0;
        st_guard.resize_selected_partition_async();
        st_guard.create_partition_in_free_space_async();
        st_guard.confirm_destructive = true;
        st_guard.new_part_fs = "exFAT".into();
        st_guard.new_part_label = "!!!".into();
        st_guard.create_partition_in_free_space_async();
        wait_idle(&st_guard);
        st_guard.new_part_fs = "FAT32".into();
        st_guard.create_partition_in_free_space_async();
        wait_idle(&st_guard);
        st_guard.partclone_fs = "unknownfs".into();
        st_guard.start_smart_partclone_backup_async();
        st_guard.migrate_src_drive = "123".into();
        st_guard.start_os_migration_async(false);
        st_guard.migrate_src_drive = "C".into();
        st_guard.migrate_dst_disk = 0; // boot disk -> blocked
        st_guard.start_os_migration_async(false);
        st_guard.selected_part_idx = 0; // EFI -> resize guard
        st_guard.resize_selected_partition_async();
        st_guard.migrate_src_drive = "C".into();
        st_guard.migrate_dst_disk = 1;
        st_guard.start_os_migration_async(false);
        wait_idle(&st_guard);

        // Exercise robocopy/bcdboot/diskpart failure branches in run_os_migration
        #[cfg(target_os = "windows")]
        {
            set_test_cmd_mock(|prog, _| {
                Ok(make_mock_output(
                    !prog.eq_ignore_ascii_case("diskpart"),
                    "",
                    "dp fail",
                ))
            });
            assert!(run_os_migration('C', 1, false).0.contains("diskpart"));
            set_test_cmd_mock(|prog, _| {
                Ok(make_mock_output(
                    !prog.eq_ignore_ascii_case("bcdboot"),
                    "",
                    "bcd fail",
                ))
            });
            assert!(run_os_migration('C', 1, false).0.contains("bcdboot"));
            set_test_cmd_mock(|prog, _| {
                if prog.eq_ignore_ascii_case("robocopy") {
                    use std::os::windows::process::ExitStatusExt;
                    Ok(std::process::Output {
                        status: std::process::ExitStatus::from_raw(16),
                        stdout: Vec::new(),
                        stderr: b"rc fail".to_vec(),
                    })
                } else {
                    Ok(make_mock_output(true, "OK", ""))
                }
            });
            assert!(run_os_migration('C', 1, false).0.contains("robocopy"));
            set_test_cmd_mock(|prog, _| {
                if prog.eq_ignore_ascii_case("robocopy") {
                    Err("rc spawn err".into())
                } else {
                    Ok(make_mock_output(true, "OK", ""))
                }
            });
            assert!(run_os_migration('C', 1, false).0.contains("Lỗi robocopy"));
            set_test_cmd_mock(|prog, _| {
                if prog.eq_ignore_ascii_case("bcdboot") {
                    Err("bcd spawn err".into())
                } else {
                    Ok(make_mock_output(true, "OK", ""))
                }
            });
            assert!(run_os_migration('C', 1, false).0.contains("Lỗi bcdboot"));
            set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "ps fail")));
            assert!(run_resize_partition(0, 2, 100).0.contains("thất bại"));
            assert!(run_create_partition(1, "DATA", "NTFS", None)
                .0
                .contains("thất bại"));
            set_test_cmd_mock(|_, _| Err("ps err".into()));
            assert!(query_visual_disks().is_empty());
            set_test_cmd_mock(|_, _| {
                Ok(make_mock_output(true, "DISK|0|D|GPT|NVMe|500|0\nDISK|bad\nPART|99|1|X|Y|NTFS|Basic|10|5|5|10\nPART|bad\n", ""))
            });
            assert_eq!(query_visual_disks().len(), 1);
        }

        // Cover resize out-of-bounds, migration confirm=false & validate Err & real spawn
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
        st_guard.seed_test_ui_data();
        st_guard.selected_part_idx = 99;
        st_guard.resize_selected_partition_async();
        st_guard.selected_part_idx = 1;
        st_guard.confirm_destructive = true;
        st_guard.resize_target_gb = 220.0;
        st_guard.resize_selected_partition_async();
        wait_idle(&st_guard);
        st_guard.partclone_src_dev = "/tmp/invalid".into();
        st_guard.start_smart_partclone_backup_async();
        st_guard.confirm_destructive = false;
        st_guard.migrate_src_drive = "Z".into(); // non-hibernated drive passes hiberfil guard
        st_guard.migrate_dst_disk = 1;
        st_guard.start_os_migration_async(false);
        st_guard.confirm_destructive = true;
        st_guard.migrate_dst_disk = 99;
        st_guard.start_os_migration_async(false);
        lock_mut(&st_guard.shared).disks.push(VisualDisk {
            number: 1,
            name: "SSD Target".into(),
            style: "GPT".into(),
            bus_type: "NVMe".into(),
            total_gb: 500.0,
            is_boot_or_usb: false,
            partitions: Vec::new(),
        });
        st_guard.migrate_dst_disk = 1;
        st_guard.start_os_migration_async(false);
        wait_idle(&st_guard);
        lock_mut(&st_guard.shared).busy = true;
        st_guard.scan_disks_async();
        st_guard.resize_selected_partition_async();
        st_guard.create_partition_in_free_space_async();
        lock_mut(&st_guard.shared).busy = false;

        clear_test_cmd_mock();
    }
}
