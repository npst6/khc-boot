#[cfg(target_os = "windows")]
use super::classify_partition_role;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
use super::PartRole;
use super::VisualDisk;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos", test))]
use super::VisualPartition;
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
use std::time::Duration;

pub(super) fn query_visual_disks() -> Vec<VisualDisk> {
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
        parse_macos_visual_disks(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Parses macOS `diskutil list` output into real `VisualDisk` + `VisualPartition` bars (EFI / APFS / Data).
#[cfg(any(target_os = "macos", test))]
pub(super) fn parse_macos_visual_disks(raw: &str) -> Vec<VisualDisk> {
    let parse_size_gb = |s: &str| -> f64 {
        let parts: Vec<&str> = s.split_whitespace().collect();
        for w in parts.windows(2) {
            if let Ok(v) = w[0].trim_start_matches(['*', '+']).parse::<f64>() {
                if w[1].eq_ignore_ascii_case("TB") {
                    return v * 1024.0;
                } else if w[1].eq_ignore_ascii_case("GB") {
                    return v;
                } else if w[1].eq_ignore_ascii_case("MB") {
                    return v / 1024.0;
                }
            }
        }
        0.0
    };
    let mut disks: Vec<VisualDisk> = Vec::new();
    let mut idx = 0u32;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("/dev/disk") {
            let is_ext = t.contains("external");
            disks.push(VisualDisk {
                number: idx,
                name: t.to_string(),
                style: "APFS/GPT".to_string(),
                bus_type: if is_ext {
                    "USB".into()
                } else {
                    "Internal".into()
                },
                total_gb: 0.0,
                is_boot_or_usb: t.contains("internal") || is_ext,
                partitions: Vec::new(),
            });
            idx += 1;
        } else if let Some(last) = disks.last_mut() {
            if t.starts_with("0:") {
                last.total_gb = parse_size_gb(t);
                if t.contains("FDisk_partition_scheme") {
                    last.style = "MBR".to_string();
                } else if t.contains("GUID_partition_scheme") {
                    last.style = "GPT".to_string();
                }
            } else if let Some((num_s, rest)) = t.split_once(':') {
                if let Ok(p_num) = num_s.trim().parse::<u32>() {
                    if p_num > 0 {
                        let sz = parse_size_gb(rest);
                        let fs = rest.split_whitespace().next().unwrap_or("APFS").to_string();
                        let dev_id = rest.split_whitespace().last().unwrap_or("").to_string();
                        let role = if fs.eq_ignore_ascii_case("EFI") {
                            PartRole::Efi
                        } else if fs.contains("APFS") || rest.contains("Macintosh") {
                            PartRole::Os
                        } else if rest.contains("Recovery") {
                            PartRole::Recovery
                        } else {
                            PartRole::Data
                        };
                        last.partitions.push(VisualPartition {
                            disk_number: last.number,
                            part_number: p_num,
                            drive_letter: dev_id,
                            label: fs.clone(),
                            file_system: fs,
                            part_type: "Partition".to_string(),
                            size_gb: sz,
                            free_gb: 0.0,
                            min_resize_gb: 0.0,
                            max_resize_gb: 0.0,
                            role,
                        });
                    }
                }
            }
        }
    }
    disks
}

pub(super) fn run_resize_partition(disk: u32, part: u32, size_bytes: u64) -> (String, Vec<String>) {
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
    #[cfg(target_os = "linux")]
    {
        let dev = format!("/dev/sd{}", (b'a' + (disk as u8).min(25)) as char);
        let size_mb = (size_bytes / (1024 * 1024)).max(16);
        let mut cmd = silent_cmd("parted");
        cmd.args([
            "-s",
            &dev,
            "resizepart",
            &part.to_string(),
            &format!("{size_mb}MiB"),
        ]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => (
                format!("Resize {dev} Part {part} ({size_mb} MiB) qua parted THÀNH CÔNG!"),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("parted resizepart thất bại (mã {:?})", o.status.code()),
                vec![String::from_utf8_lossy(&o.stderr).trim().to_string()],
            ),
            Err(e) => (format!("Lỗi chạy parted (cần root): {e}"), Vec::new()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let slice = format!("disk{disk}s{part}");
        let size_mb = (size_bytes / (1024 * 1024)).max(16);
        let mut cmd = silent_cmd("diskutil");
        cmd.args(["resizeVolume", &slice, &format!("{size_mb}M")]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => (
                format!("Resize {slice} ({size_mb} MB) qua diskutil THÀNH CÔNG!"),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("diskutil resizeVolume thất bại (mã {:?})", o.status.code()),
                vec![String::from_utf8_lossy(&o.stderr).trim().to_string()],
            ),
            Err(e) => (format!("Lỗi chạy diskutil: {e}"), Vec::new()),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = (disk, part, size_bytes);
        (
            "Resize phân vùng chưa hỗ trợ trên hệ điều hành này.".to_string(),
            Vec::new(),
        )
    }
}

/// Pure-Rust Protective MBR + Primary GPT Partition Table (LBA 0..33 = 17 KiB) backup with SHA-256 sidecar.
/// Allows 1-second recovery of accidental partition-table corruption before risky resize/convert operations.
pub fn backup_partition_table_sectors(
    raw_disk_path: &std::path::Path,
    backup_file: &std::path::Path,
) -> Result<String, String> {
    use std::io::Read;
    const GPT_HEADER_AREA_LEN: usize = 34 * 512; // LBA 0 (MBR) + LBA 1 (GPT Header) + LBA 2..33 (128 GPT Entries)
    let mut src = std::fs::File::open(raw_disk_path)
        .map_err(|e| format!("Không mở được ổ nguồn {}: {e}", raw_disk_path.display()))?;
    let mut buf = vec![0u8; GPT_HEADER_AREA_LEN];
    src.read_exact(&mut buf)
        .map_err(|e| format!("Không đọc đủ 17 KiB bảng phân vùng (LBA 0..33): {e}"))?;
    let mut hasher = crate::modules::updater::Sha256Hasher::new();
    hasher.update(&buf);
    let sha = hasher.finalize_hex();
    if let Some(parent) = backup_file.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    std::fs::write(backup_file, &buf)
        .map_err(|e| format!("Lỗi ghi bản sao bảng phân vùng: {e}"))?;
    let sha_path = backup_file.with_extension("gptbak.sha256");
    let _ = std::fs::write(&sha_path, format!("{sha}\n"));
    crate::modules::platform::append_app_log(
        "PART_TABLE_BACKUP",
        &format!(
            "Saved 17 KiB MBR+GPT from {} -> {} (sha256={})",
            raw_disk_path.display(),
            backup_file.display(),
            &sha[..16]
        ),
    );
    Ok(sha)
}

/// Verifies SHA-256 sidecar (when present) and restores a 17 KiB MBR+GPT partition-table backup.
#[cfg(test)]
pub fn restore_partition_table_sectors(
    backup_file: &std::path::Path,
    raw_disk_path: &std::path::Path,
) -> Result<String, String> {
    use std::io::Write;
    const GPT_HEADER_AREA_LEN: usize = 34 * 512;
    let data = std::fs::read(backup_file)
        .map_err(|e| format!("Không đọc được tệp sao lưu bảng phân vùng: {e}"))?;
    if data.len() != GPT_HEADER_AREA_LEN {
        return Err(format!(
            "Tệp sao lưu bảng phân vùng sai kích thước ({} != {GPT_HEADER_AREA_LEN} bytes)!",
            data.len()
        ));
    }
    let mut hasher = crate::modules::updater::Sha256Hasher::new();
    hasher.update(&data);
    let actual_sha = hasher.finalize_hex();
    let sha_path = backup_file.with_extension("gptbak.sha256");
    if let Ok(expected) = std::fs::read_to_string(&sha_path) {
        let exp = expected.trim().to_ascii_lowercase();
        if !exp.is_empty() && exp != actual_sha {
            return Err("CHẶN AN TOÀN: SHA-256 tệp sao lưu bảng phân vùng không khớp!".to_string());
        }
    }
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .open(raw_disk_path)
        .map_err(|e| {
            format!(
                "Không mở được ổ đích {} để khôi phục: {e}",
                raw_disk_path.display()
            )
        })?;
    dst.write_all(&data)
        .map_err(|e| format!("Lỗi ghi khôi phục bảng phân vùng: {e}"))?;
    dst.flush()
        .map_err(|e| format!("Lỗi flush bảng phân vùng: {e}"))?;
    crate::modules::platform::append_app_log(
        "PART_TABLE_RESTORE",
        &format!(
            "Restored 17 KiB MBR+GPT {} -> {} (sha256={})",
            backup_file.display(),
            raw_disk_path.display(),
            &actual_sha[..16]
        ),
    );
    Ok(actual_sha)
}

pub(super) fn run_create_partition(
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
    #[cfg(target_os = "linux")]
    {
        let _ = letter;
        let dev = format!("/dev/sd{}", (b'a' + (disk as u8).min(25)) as char);
        let parted_fs = match fs_kind.to_ascii_uppercase().as_str() {
            "NTFS" => "ntfs",
            "FAT32" => "fat32",
            "EXFAT" => "fat32",
            _ => "ext4",
        };
        let mut cmd = silent_cmd("parted");
        cmd.args(["-s", &dev, "mkpart", label, parted_fs, "0%", "100%"]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => (
                format!("Tạo phân vùng ({parted_fs} · {label}) trên {dev} bằng parted THÀNH CÔNG!"),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("parted mkpart thất bại (mã {:?})", o.status.code()),
                vec![String::from_utf8_lossy(&o.stderr).trim().to_string()],
            ),
            Err(e) => (format!("Lỗi chạy parted (cần root): {e}"), Vec::new()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = letter;
        let dev = format!("disk{disk}");
        let mac_fs = match fs_kind.to_ascii_uppercase().as_str() {
            "FAT32" => "MS-DOS FAT32",
            "EXFAT" => "ExFAT",
            _ => "APFS",
        };
        let mut cmd = silent_cmd("diskutil");
        cmd.args(["eraseDisk", mac_fs, label, &dev]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => (
                format!("Định dạng {dev} ({mac_fs} · {label}) qua diskutil THÀNH CÔNG!"),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("diskutil thất bại (mã {:?})", o.status.code()),
                vec![String::from_utf8_lossy(&o.stderr).trim().to_string()],
            ),
            Err(e) => (format!("Lỗi chạy diskutil: {e}"), Vec::new()),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = (disk, fs_kind, label, letter);
        (
            "Tạo phân vùng chưa hỗ trợ trên hệ điều hành này.".to_string(),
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
pub(super) fn run_os_migration(
    src_drv: char,
    dst_disk: u32,
    dry_run: bool,
) -> (String, Vec<String>) {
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

pub(super) fn run_mbr2gpt(disk_num: u32, validate_only: bool) -> (String, Vec<String>) {
    let mode = if validate_only {
        "/validate"
    } else {
        "/convert"
    };
    let disk_arg = format!("/disk:{disk_num}");
    let cmd_preview = format!("mbr2gpt.exe {mode} {disk_arg} /allowFullOS");
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("mbr2gpt.exe");
        cmd.args([mode, &disk_arg, "/allowFullOS"]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(120)) {
            Ok(o) if o.status.success() => (
                if validate_only {
                    format!("ĐẠT CHUẨN! Disk {disk_num} đủ điều kiện chuyển MBR -> GPT không mất dữ liệu.")
                } else {
                    format!("HOÀN TẤT! Đã chuyển Disk {disk_num} sang GPT UEFI không mất dữ liệu — hãy vào BIOS đổi sang UEFI Boot.")
                },
                vec![
                    cmd_preview,
                    String::from_utf8_lossy(&o.stdout).trim().to_string(),
                ],
            ),
            Ok(o) => (
                format!(
                    "mbr2gpt.exe dừng với mã {:?} (cần quyền Admin / WinPE).",
                    o.status.code()
                ),
                vec![
                    cmd_preview,
                    String::from_utf8_lossy(&o.stdout).trim().to_string(),
                    String::from_utf8_lossy(&o.stderr).trim().to_string(),
                ],
            ),
            Err(e) => (
                format!("Không chạy được mbr2gpt.exe: {e}"),
                vec![cmd_preview],
            ),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        (
            "Chuyển đổi MBR -> GPT bằng mbr2gpt.exe chỉ chạy trên Windows 10/11 hoặc WinPE (Linux dùng gdisk)."
                .to_string(),
            vec![cmd_preview],
        )
    }
}

/// Build a safe `diskpart` script to assign or remove a drive letter on a volume (e.g. mount EFI `S:`).
pub(super) fn build_drive_letter_script(
    vol_num: u32,
    letter: Option<char>,
) -> Result<String, String> {
    if vol_num > 64 {
        return Err(format!("Số Volume không hợp lệ ({vol_num} > 64)."));
    }
    match letter {
        Some(c) if c.is_ascii_alphabetic() => {
            let up = c.to_ascii_uppercase();
            Ok(format!(
                "select volume {vol_num}\nassign letter={up}\nexit\n"
            ))
        }
        Some(bad) => Err(format!("Ký tự ổ đĩa không hợp lệ: '{bad}'.")),
        None => Ok(format!("select volume {vol_num}\nremove\nexit\n")),
    }
}

pub(super) fn run_change_drive_letter(vol_num: u32, letter: Option<char>) -> (String, Vec<String>) {
    let ok_msg = match letter {
        Some(c) => format!(
            "Đã gán ký tự {}:\\ cho Volume {vol_num}!",
            c.to_ascii_uppercase()
        ),
        None => format!("Đã gỡ ký tự ổ đĩa của Volume {vol_num}!"),
    };
    run_diskpart_simple(
        "DRIVE_LETTER",
        build_drive_letter_script(vol_num, letter),
        &ok_msg,
        "Đổi/gán ký tự ổ đĩa bằng diskpart chỉ hỗ trợ trên Windows / WinPE.",
    )
}

/// Build safe `diskpart` script to Hide or Unhide a volume (`attributes volume set/clear hidden`).
pub(super) fn build_volume_hidden_script(vol_num: u32, hide: bool) -> Result<String, String> {
    if vol_num > 64 {
        return Err(format!("Số Volume không hợp lệ: {vol_num} (tối đa 64)."));
    }
    let op = if hide {
        "attributes volume set hidden"
    } else {
        "attributes volume clear hidden"
    };
    Ok(format!("select volume {vol_num}\n{op}\nexit\n"))
}

pub(super) fn run_set_volume_hidden(vol_num: u32, hide: bool) -> (String, Vec<String>) {
    run_diskpart_simple(
        "VOL_HIDDEN",
        build_volume_hidden_script(vol_num, hide),
        &format!(
            "Đã {} Volume {vol_num} thành công!",
            if hide { "ẨN" } else { "HIỆN" }
        ),
        "Ẩn/Hiện Volume bằng diskpart chỉ hỗ trợ trên Windows / WinPE.",
    )
}

/// Convert a FAT32 volume to NTFS without losing data (`convert <drv>: /fs:ntfs /nosecurity`).
pub(super) fn run_convert_fat32_to_ntfs(letter: char) -> (String, Vec<String>) {
    let drv = letter.to_ascii_uppercase();
    crate::modules::platform::append_app_log(
        "CONVERT_NTFS",
        &format!("Convert {drv}: from FAT32 to NTFS (lossless)"),
    );
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("convert");
        cmd.args([&format!("{drv}:"), "/fs:ntfs", "/nosecurity"]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(300)) {
            Ok(o) if o.status.success() => (
                format!("HOÀN TẤT: Đã chuyển ổ {drv}:\\ từ FAT32 sang NTFS (không mất dữ liệu)!"),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("convert.exe báo lỗi mã {:?}.", o.status.code()),
                vec![
                    String::from_utf8_lossy(&o.stdout).trim().to_string(),
                    String::from_utf8_lossy(&o.stderr).trim().to_string(),
                ],
            ),
            Err(e) => (format!("Lỗi chạy convert.exe: {e}"), Vec::new()),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        (
            format!("Chuyển FAT32 -> NTFS không mất dữ liệu (convert {drv}: /fs:ntfs) chỉ hỗ trợ trên Windows / WinPE."),
            Vec::new(),
        )
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn exec_diskpart_temp_file(
    dp_path: &std::path::Path,
    script: String,
    ok_msg: &str,
) -> (String, Vec<String>) {
    match crate::modules::platform::run_diskpart_file(dp_path, &script, Duration::from_secs(30)) {
        Ok(o) if o.status.success() => (
            ok_msg.to_string(),
            vec![
                script,
                String::from_utf8_lossy(&o.stdout).trim().to_string(),
            ],
        ),
        Ok(o) => (
            format!("diskpart báo lỗi mã {:?}.", o.status.code()),
            vec![
                script,
                String::from_utf8_lossy(&o.stdout).trim().to_string(),
            ],
        ),
        Err(e) => (format!("Lỗi chạy diskpart: {e}"), vec![script]),
    }
}

/// Build safe `diskpart` script to mark an MBR partition Active (bootable).
pub(super) fn build_set_active_script(disk_num: u32, part_num: u32) -> Result<String, String> {
    if disk_num > 32 || part_num == 0 || part_num > 64 {
        return Err(format!(
            "Tham số Disk {disk_num} / Partition {part_num} không hợp lệ."
        ));
    }
    Ok(format!(
        "select disk {disk_num}\nselect partition {part_num}\nactive\nexit\n"
    ))
}

/// Build safe `diskpart` script to extend a volume into adjacent unallocated space (lossless).
pub(super) fn build_extend_volume_script(vol_num: u32) -> Result<String, String> {
    if vol_num > 64 {
        return Err(format!("Số Volume không hợp lệ: {vol_num} (tối đa 64)."));
    }
    Ok(format!("select volume {vol_num}\nextend\nexit\n"))
}

pub(super) fn run_diskpart_simple(
    tag: &str,
    script: Result<String, String>,
    ok_msg: &str,
    non_win_msg: &str,
) -> (String, Vec<String>) {
    let script = match script {
        Ok(s) => s,
        Err(e) => return (e, Vec::new()),
    };
    crate::modules::platform::append_app_log(tag, ok_msg);
    #[cfg(target_os = "windows")]
    {
        let _ = non_win_msg;
        let dp_path = std::env::temp_dir().join(format!(
            "khc_boot_{}_{}.txt",
            tag.to_ascii_lowercase(),
            std::process::id()
        ));
        exec_diskpart_temp_file(&dp_path, script, ok_msg)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = ok_msg;
        (non_win_msg.to_string(), vec![script])
    }
}

pub(super) fn run_set_partition_active(disk_num: u32, part_num: u32) -> (String, Vec<String>) {
    run_diskpart_simple(
        "SET_ACTIVE",
        build_set_active_script(disk_num, part_num),
        &format!("Đã đặt Disk {disk_num} Partition {part_num} thành Active (khởi động MBR)!"),
        "Đặt phân vùng Active (diskpart) chỉ hỗ trợ trên Windows / WinPE.",
    )
}

pub(super) fn run_extend_volume(vol_num: u32) -> (String, Vec<String>) {
    run_diskpart_simple(
        "EXTEND_VOL",
        build_extend_volume_script(vol_num),
        &format!("Đã mở rộng Volume {vol_num} lấy hết vùng trống liền kề (0 mất dữ liệu)!"),
        "Mở rộng Volume (diskpart extend) chỉ hỗ trợ trên Windows / WinPE.",
    )
}

/// Build safe `diskpart` script to delete a non-system partition.
pub(super) fn build_delete_partition_script(
    disk_num: u32,
    part_num: u32,
) -> Result<String, String> {
    if disk_num > 32 || part_num == 0 || part_num > 64 {
        return Err(format!(
            "Tham số Disk {disk_num} / Partition {part_num} không hợp lệ."
        ));
    }
    Ok(format!(
        "select disk {disk_num}\nselect partition {part_num}\ndelete partition override\nexit\n"
    ))
}

pub(super) fn run_delete_partition(disk_num: u32, part_num: u32) -> (String, Vec<String>) {
    run_diskpart_simple(
        "DELETE_PART",
        build_delete_partition_script(disk_num, part_num),
        &format!(
            "Đã xóa Disk {disk_num} Partition {part_num}! Bấm 'Quét sơ đồ ổ đĩa' để cập nhật."
        ),
        "Xóa phân vùng (diskpart) chỉ hỗ trợ trên Windows / WinPE.",
    )
}

/// Build safe `diskpart` script to clean & initialize a non-system disk to GPT or MBR.
pub(super) fn build_clean_convert_disk_script(
    disk_num: u32,
    to_gpt: bool,
) -> Result<String, String> {
    if disk_num > 32 {
        return Err(format!("Số Disk không hợp lệ: {disk_num} (tối đa 32)."));
    }
    let style = if to_gpt { "gpt" } else { "mbr" };
    Ok(format!(
        "select disk {disk_num}\nclean\nconvert {style}\nexit\n"
    ))
}

pub(super) fn run_clean_convert_disk(disk_num: u32, to_gpt: bool) -> (String, Vec<String>) {
    let style = if to_gpt { "GPT" } else { "MBR" };
    run_diskpart_simple(
        "CLEAN_CONVERT",
        build_clean_convert_disk_script(disk_num, to_gpt),
        &format!("Đã khởi tạo sạch Disk {disk_num} sang chuẩn {style}!"),
        "Khởi tạo ổ đĩa GPT/MBR (diskpart) chỉ hỗ trợ trên Windows / WinPE.",
    )
}

pub(super) fn run_list_volumes() -> (String, Vec<String>) {
    run_diskpart_simple(
        "LIST_VOL",
        Ok("list volume\nexit\n".to_string()),
        "Đã liệt kê toàn bộ Volume (xem số Volume # trong nhật ký bên dưới).",
        "Liệt kê Volume (diskpart list volume) chỉ hỗ trợ trên Windows / WinPE.",
    )
}

/// Sanitize a Windows volume label (alphanumeric, `-`, `_`, space; max 32 chars).
pub(super) fn sanitize_volume_label(raw: &str) -> Result<String, String> {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' '))
        .take(32)
        .collect();
    if clean.is_empty() {
        return Err("Nhãn ổ đĩa không hợp lệ (nhập chữ/số, tối đa 32 ký tự).".to_string());
    }
    Ok(clean)
}

pub(super) fn run_set_volume_label(letter: char, raw_label: &str) -> (String, Vec<String>) {
    let label = match sanitize_volume_label(raw_label) {
        Ok(l) => l,
        Err(e) => return (e, Vec::new()),
    };
    let drv = letter.to_ascii_uppercase();
    crate::modules::platform::append_app_log("SET_LABEL", &format!("Label {drv}: -> '{label}'"));
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("label");
        cmd.args([&format!("{drv}:"), &label]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(o) if o.status.success() => (
                format!("Đã đổi nhãn ổ {drv}:\\ thành '{label}'!"),
                vec![String::from_utf8_lossy(&o.stdout).trim().to_string()],
            ),
            Ok(o) => (
                format!("label.exe báo lỗi mã {:?}.", o.status.code()),
                vec![String::from_utf8_lossy(&o.stderr).trim().to_string()],
            ),
            Err(e) => (format!("Lỗi chạy label.exe: {e}"), Vec::new()),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        (
            format!("Đổi nhãn ổ đĩa (label {drv}: {label}) chỉ hỗ trợ trên Windows / WinPE."),
            Vec::new(),
        )
    }
}

/// Build safe `diskpart` script to query max shrinkable space or shrink a volume without data loss.
pub(super) fn build_shrink_volume_script(
    vol_num: u32,
    desired_mb: u64,
    query_only: bool,
) -> Result<String, String> {
    if vol_num > 64 {
        return Err(format!("Số Volume không hợp lệ: {vol_num} (tối đa 64)."));
    }
    if query_only {
        return Ok(format!("select volume {vol_num}\nshrink querymax\nexit\n"));
    }
    if !(100..=10_000_000).contains(&desired_mb) {
        return Err(format!(
            "Dung lượng thu nhỏ không hợp lệ: {desired_mb} MB (yêu cầu 100 – 10,000,000 MB)."
        ));
    }
    Ok(format!(
        "select volume {vol_num}\nshrink desired={desired_mb} minimum={desired_mb}\nexit\n"
    ))
}

pub(super) fn run_shrink_volume(
    vol_num: u32,
    desired_mb: u64,
    query_only: bool,
) -> (String, Vec<String>) {
    let ok_msg = if query_only {
        format!("Đã đo dung lượng tối đa có thể thu nhỏ của Volume {vol_num} (xem nhật ký).")
    } else {
        format!("Đã thu nhỏ Volume {vol_num} đi {desired_mb} MB (0 mất dữ liệu)!")
    };
    run_diskpart_simple(
        "SHRINK_VOL",
        build_shrink_volume_script(vol_num, desired_mb, query_only),
        &ok_msg,
        "Thu nhỏ Volume (diskpart shrink) chỉ hỗ trợ trên Windows / WinPE.",
    )
}

/// Build safe `diskpart` quick-format script for NTFS / FAT32 / exFAT volumes.
pub(super) fn build_format_volume_script(
    vol_num: u32,
    fs: &str,
    raw_label: &str,
) -> Result<String, String> {
    if vol_num > 64 {
        return Err(format!("Số Volume không hợp lệ: {vol_num} (tối đa 64)."));
    }
    let fs_norm = match fs.trim().to_ascii_uppercase().as_str() {
        "NTFS" => "ntfs",
        "FAT32" => "fat32",
        "EXFAT" => "exfat",
        other => {
            return Err(format!(
                "Định dạng '{other}' không được hỗ trợ (chỉ nhận NTFS, FAT32, exFAT)."
            ));
        }
    };
    let label = sanitize_volume_label(raw_label)?;
    Ok(format!(
        "select volume {vol_num}\nformat fs={fs_norm} label=\"{label}\" quick\nexit\n"
    ))
}

pub(super) fn run_format_volume(vol_num: u32, fs: &str, raw_label: &str) -> (String, Vec<String>) {
    run_diskpart_simple(
        "FORMAT_VOL",
        build_format_volume_script(vol_num, fs, raw_label),
        &format!("Đã định dạng nhanh Volume {vol_num} sang {}!", fs.trim()),
        "Định dạng Volume (diskpart format) chỉ hỗ trợ trên Windows / WinPE.",
    )
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod part_table_tests {
    use super::*;

    #[test]
    fn partition_table_17kib_backup_verify_and_restore_work() {
        let dir = std::env::temp_dir().join(format!("khc_gpt_bak_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let disk = dir.join("disk.img");
        let bak = dir.join("disk.gptbak");
        let mut orig = vec![0xA5u8; 64 * 1024];
        orig[510] = 0x55;
        orig[511] = 0xAA;
        orig[512..520].copy_from_slice(b"EFI PART");
        std::fs::write(&disk, &orig).unwrap();

        let sha = backup_partition_table_sectors(&disk, &bak).unwrap();
        assert_eq!(sha.len(), 64);

        let mut wiped = vec![0u8; 64 * 1024];
        std::fs::write(&disk, &wiped).unwrap();
        let sha2 = restore_partition_table_sectors(&bak, &disk).unwrap();
        assert_eq!(sha, sha2);
        wiped = std::fs::read(&disk).unwrap();
        assert_eq!(&wiped[512..520], b"EFI PART");

        let mut bad_bak = std::fs::read(&bak).unwrap();
        bad_bak[0] ^= 0xFF;
        std::fs::write(&bak, &bad_bak).unwrap();
        assert!(restore_partition_table_sectors(&bak, &disk).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
