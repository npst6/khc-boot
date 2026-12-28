#[cfg(target_os = "windows")]
use super::generate_multiboot_grub_cfg;
use super::{PhysicalUsbDisk, UsbDriveInfo, UsbLayoutPlan};
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
#[cfg(not(target_os = "windows"))]
use std::fs;
use std::path::Path;
use std::time::Duration;

#[cfg(not(target_os = "windows"))]
fn query_unix_mount_space_gb(mount: &Path) -> (f64, f64) {
    // df -Pk outputs 1024-byte blocks: Filesystem 1024-blocks Used Available Capacity Mounted
    let mut c = silent_cmd("df");
    c.args(["-Pk", &mount.to_string_lossy()]);
    if let Ok(out) = run_cmd_with_timeout(c, Duration::from_secs(10)) {
        if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().nth(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4 {
                let total_kb: f64 = cols[1].parse().unwrap_or(0.0);
                let avail_kb: f64 = cols[3].parse().unwrap_or(0.0);
                return (avail_kb / (1024.0 * 1024.0), total_kb / (1024.0 * 1024.0));
            }
        }
    }
    (0.0, 0.0)
}

/// Parses Linux `lsblk -b -d -n -P -o NAME,MODEL,SIZE,TRAN,PTTYPE` output for physical USB disks (> 500 MB).
#[cfg(any(target_os = "linux", test))]
pub(super) fn parse_linux_lsblk_usb_lines(raw: &str) -> Vec<PhysicalUsbDisk> {
    let extract = |line: &str, key: &str| -> String {
        let pat = format!("{key}=\"");
        let Some(start) = line.find(&pat) else {
            return String::new();
        };
        let rest = &line[start + pat.len()..];
        rest.find('"')
            .map(|e| rest[..e].trim().to_string())
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let tran = extract(line, "TRAN");
        if !tran.eq_ignore_ascii_case("usb") {
            continue;
        }
        let bytes: u64 = extract(line, "SIZE").parse().unwrap_or(0);
        if bytes <= 500 * 1024 * 1024 {
            continue;
        }
        let dev = extract(line, "NAME");
        if dev.is_empty() {
            continue;
        }
        let model = extract(line, "MODEL");
        let pttype = extract(line, "PTTYPE");
        out.push(PhysicalUsbDisk {
            disk_number: idx as u32,
            name: if model.is_empty() {
                format!("USB Disk ({dev})")
            } else {
                model
            },
            size_gb: (bytes as f64) / (1024.0 * 1024.0 * 1024.0),
            style: if pttype.is_empty() {
                "RAW".to_string()
            } else {
                pttype.to_ascii_uppercase()
            },
            letters: format!("/dev/{dev}"),
        });
    }
    out
}

/// Parses macOS `diskutil list external physical` output for external USB disks.
#[cfg(any(target_os = "macos", test))]
pub(super) fn parse_macos_diskutil_usb_output(raw: &str) -> Vec<PhysicalUsbDisk> {
    let mut out = Vec::new();
    let mut cur_dev: Option<(u32, String)> = None;
    for line in raw.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("/dev/disk") {
            let num_str: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(num) = num_str.parse::<u32>() {
                cur_dev = Some((num, format!("/dev/disk{num}")));
            }
        } else if let Some((num, ref dev)) = cur_dev {
            if t.starts_with("0:") {
                let style = if t.contains("GUID_partition_scheme") {
                    "GPT"
                } else if t.contains("FDisk_partition_scheme") {
                    "MBR"
                } else {
                    "RAW"
                };
                // Extract size token like "*31.5 GB" or "64.0 GB"
                let mut size_gb = 0.0_f64;
                let parts: Vec<&str> = t.split_whitespace().collect();
                for w in parts.windows(2) {
                    if let Ok(v) = w[0].trim_start_matches('*').parse::<f64>() {
                        if w[1].eq_ignore_ascii_case("GB") {
                            size_gb = v;
                            break;
                        } else if w[1].eq_ignore_ascii_case("TB") {
                            size_gb = v * 1024.0;
                            break;
                        }
                    }
                }
                if size_gb >= 0.5 {
                    out.push(PhysicalUsbDisk {
                        disk_number: num,
                        name: format!("External USB ({dev})"),
                        size_gb,
                        style: style.to_string(),
                        letters: dev.clone(),
                    });
                }
                cur_dev = None;
            }
        }
    }
    out
}

pub(super) fn detect_physical_usb_disks() -> Vec<PhysicalUsbDisk> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Get-Disk | Where-Object { $_.BusType -eq 'USB' -and $_.Size -gt 500MB -and -not $_.IsSystem -and -not $_.IsBoot } | Sort-Object Number | ForEach-Object {
  $n = $_.Number
  $letters = (Get-Partition -DiskNumber $n -ErrorAction SilentlyContinue | Where-Object { $_.DriveLetter } | ForEach-Object { "$($_.DriveLetter):" }) -join ','
  if (-not $letters) { $letters = 'RAW/Chưa gắn chữ' }
  $gb = [math]::Round($_.Size / 1GB, 2)
  "$n|$($_.FriendlyName)|$gb|$($_.PartitionStyle)|$letters"
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(20)) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let p: Vec<&str> = line.trim().split('|').collect();
                if p.len() < 5 {
                    return None;
                }
                Some(PhysicalUsbDisk {
                    disk_number: p[0].parse().ok()?,
                    name: p[1].to_string(),
                    size_gb: p[2].parse().unwrap_or(0.0),
                    style: p[3].to_string(),
                    letters: p[4].to_string(),
                })
            })
            .collect()
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("lsblk");
        cmd.args(["-b", "-d", "-n", "-P", "-o", "NAME,MODEL,SIZE,TRAN,PTTYPE"]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(10)) else {
            return Vec::new();
        };
        parse_linux_lsblk_usb_lines(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("diskutil");
        cmd.args(["list", "external", "physical"]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(10)) else {
            return Vec::new();
        };
        parse_macos_diskutil_usb_output(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        Vec::new()
    }
}

pub(super) fn run_create_bootable_usb(
    disk: &PhysicalUsbDisk,
    iso_path: &Path,
    layout: UsbLayoutPlan,
    hide_boot_partition: bool,
) -> String {
    #[cfg(target_os = "windows")]
    {
        let exe_path = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let iso_str = iso_path.to_string_lossy().replace('\'', "''");
        let exe_str = exe_path.replace('\'', "''");
        let dual_mode = matches!(layout, UsbLayoutPlan::DualNtfsDataAndFat32Boot { .. });
        let boot_mb = match layout {
            UsbLayoutPlan::SingleFat32 => 0,
            UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb } => boot_mb,
        };
        let multiboot_grub = generate_multiboot_grub_cfg(&[]).replace('\'', "''");
        let ps = format!(
            r#"
$ErrorActionPreference = 'Stop'
$diskNum = {disk_num}
$isoPath = '{iso}'
$exePath = '{exe}'
$dualMode = ${dual}
$hideBoot = ${hide_boot}
$bootMb = {boot_mb}

$d = Get-Disk -Number $diskNum
if ($d.BusType -ne 'USB' -or $d.IsSystem -or $d.IsBoot) {{
  throw "CHẶN AN TOÀN: Disk $diskNum không phải USB rời hợp lệ!"
}}

$used = (Get-Volume | Where-Object {{ $_.DriveLetter }}).DriveLetter
$freeLetters = [char[]]([char]'Z'..[char]'E') | Where-Object {{ $used -notcontains $_ }}
if ($freeLetters.Count -lt 2) {{ throw "Không đủ ký tự ổ đĩa trống để gán cho USB!" }}
$bootLetter = $freeLetters[0]
$dataLetter = $freeLetters[1]

$dpFile = Join-Path $env:TEMP "khc_boot_usb_create_$diskNum.txt"
if ($dualMode) {{
  $totalMb = [math]::Floor($d.Size / 1MB)
  $dataMb = [math]::Max(1024, $totalMb - $bootMb - 16)
  @"
select disk $diskNum
clean
convert mbr
create partition primary size=$dataMb
format fs=ntfs quick label="KHC-BOOT-DATA"
assign letter=$dataLetter
create partition primary
format fs=fat32 quick label="KHC-BOOT-EFI"
active
assign letter=$bootLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
}} else {{
  @"
select disk $diskNum
clean
convert mbr
create partition primary
format fs=fat32 quick label="KHC-BOOT-EFI"
active
assign letter=$bootLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
}}

& diskpart.exe /s $dpFile | Out-Null
$dpRc = $LASTEXITCODE
Remove-Item -Force $dpFile -ErrorAction SilentlyContinue
if ($dpRc -ne 0) {{ throw "diskpart thất bại (mã $dpRc) — hãy chạy KHC Boot bằng quyền Administrator!" }}
Start-Sleep -Seconds 2

$mounted = Mount-DiskImage -ImagePath $isoPath -PassThru
try {{
  $isoDrive = ($mounted | Get-Volume).DriveLetter
  if (-not $isoDrive) {{ throw "Không lấy được ký tự ổ sau khi mount ISO!" }}
  $wimPath = "${{isoDrive}}:\sources\install.wim"
  $needSplit = (Test-Path $wimPath) -and ((Get-Item $wimPath).Length -gt 3800MB)
  if ($needSplit) {{
    & robocopy.exe "${{isoDrive}}:\" "${{bootLetter}}:\" /E /XF install.wim /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
    if ($LASTEXITCODE -ge 8) {{ throw "robocopy thất bại khi chép tệp boot từ ISO (mã $LASTEXITCODE)" }}
    New-Item -ItemType Directory -Force -Path "${{bootLetter}}:\sources" | Out-Null
    & dism.exe /Split-Image /ImageFile:"$wimPath" /SWMFile:"${{bootLetter}}:\sources\install.swm" /FileSize:3800 | Out-Null
    if ($LASTEXITCODE -ne 0) {{ throw "DISM Split-Image thất bại cho install.wim > 4 GB (mã $LASTEXITCODE)" }}
  }} else {{
    & robocopy.exe "${{isoDrive}}:\" "${{bootLetter}}:\" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
    if ($LASTEXITCODE -ge 8) {{ throw "robocopy thất bại khi chép tệp boot từ ISO (mã $LASTEXITCODE)" }}
  }}
}} finally {{
  Dismount-DiskImage -ImagePath $isoPath | Out-Null
}}

# Write Legacy BIOS MBR + PBR boot sector (bootsect /nt60) so BOTH UEFI and Legacy BIOS boot!
$bootsect = @(
  "${{bootLetter}}:\boot\bootsect.exe",
  "C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\AMD64\BCDBoot\bootsect.exe",
  "C:\Windows\System32\bootsect.exe"
) | Where-Object {{ Test-Path $_ }} | Select-Object -First 1
if ($bootsect) {{
  & $bootsect /nt60 "${{bootLetter}}:" /force /mbr | Out-Null
}}

if ($dualMode) {{
  New-Item -ItemType Directory -Force -Path "${{dataLetter}}:\ISO","${{dataLetter}}:\Drivers","${{dataLetter}}:\Tools" | Out-Null
  if (Test-Path "${{bootLetter}}:\boot\grub") {{
    @'
{multiboot_grub}
'@ | Set-Content -Path "${{bootLetter}}:\boot\grub\grub.cfg" -Encoding UTF8
  }}
}}

$appDest = if ($dualMode) {{ "${{dataLetter}}:\khc-boot.exe" }} else {{ "${{bootLetter}}:\khc-boot.exe" }}
$markerDest = if ($dualMode) {{ "${{dataLetter}}:\KHC-Boot-USB.marker" }} else {{ "${{bootLetter}}:\KHC-Boot-USB.marker" }}
Set-Content -Path $markerDest -Value "KHC-BOOT-TRUSTED-USB" -Encoding ASCII -ErrorAction SilentlyContinue
if ($exePath -and (Test-Path $exePath)) {{
  Copy-Item $exePath $appDest -Force -ErrorAction SilentlyContinue
}}

if ($dualMode -and $hideBoot) {{
  $dpHide = Join-Path $env:TEMP "khc_boot_usb_hide_$diskNum.txt"
  @"
select volume $bootLetter
remove letter=$bootLetter noerr
exit
"@ | Set-Content -Path $dpHide -Encoding ASCII
  & diskpart.exe /s $dpHide | Out-Null
  Remove-Item -Force $dpHide -ErrorAction SilentlyContinue
  Write-Output "HOÀN TẤT 100%! USB Multiboot Ẩn phân vùng Boot (Data NTFS ${{dataLetter}}:\ có sẵn thư mục \ISO\ · Boot FAT32 đã ẩn chống virus) — sẵn sàng boot UEFI & Legacy!"
}} elseif ($dualMode) {{
  Write-Output "HOÀN TẤT 100%! USB Dual-Partition (Data NTFS ${{dataLetter}}:\ + Boot FAT32 ${{bootLetter}}:\) đã sẵn sàng boot UEFI & Legacy BIOS!"
}} else {{
  Write-Output "HOÀN TẤT 100%! USB FAT32 Boot (${{bootLetter}}:\) đã sẵn sàng boot UEFI & Legacy BIOS!"
}}
"#,
            disk_num = disk.disk_number,
            iso = iso_str,
            exe = exe_str,
            dual = if dual_mode { "true" } else { "false" },
            hide_boot = if hide_boot_partition { "true" } else { "false" },
            boot_mb = boot_mb,
            multiboot_grub = multiboot_grub,
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(600)) {
            Ok(out) if out.status.success() => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "Đã tạo USB Boot thành công! Bấm Quét lại để kiểm tra.".to_string()
                } else {
                    s
                }
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                format!(
                    "Tạo USB Boot thất bại (cần chạy Administrator): {}",
                    if !err.is_empty() { err } else { stdout }
                )
            }
            Err(e) => format!("Không chạy được PowerShell tạo USB Boot: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (disk, iso_path, layout, hide_boot_partition);
        "Tạo USB Boot WinPE 1 chạm hiện hỗ trợ trên Windows (chạy với quyền Administrator)."
            .to_string()
    }
}

pub(super) fn detect_removable_drives() -> Vec<UsbDriveInfo> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Get-Volume | Where-Object { $_.DriveLetter -and ($_.DriveType -eq 'Removable' -or $_.FileSystemLabel -match 'BOOT|WINPE') } | ForEach-Object {
  $l = $_.DriveLetter
  $f = [math]::Round($_.SizeRemaining/1GB, 2)
  $t = [math]::Round($_.Size/1GB, 2)
  $v = if ($_.FileSystemLabel -match 'BOOT|WINPE') { '1' } else { '0' }
  "$l`:|$($_.FileSystemLabel)|$($_.FileSystem)|$f|$t|$v"
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(20)) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let p: Vec<&str> = line.trim().split('|').collect();
                if p.len() < 6 {
                    return None;
                }
                Some(UsbDriveInfo {
                    letter: p[0].to_string(),
                    label: p[1].to_string(),
                    fs: p[2].to_string(),
                    free_gb: p[3].parse().unwrap_or(0.0),
                    total_gb: p[4].parse().unwrap_or(0.0),
                    is_boot_usb: p[5] == "1",
                })
            })
            .collect()
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(rd) = fs::read_dir("/Volumes") else {
            return Vec::new();
        };
        rd.flatten()
            .filter_map(|e| {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if !p.is_dir() || name == "Macintosh HD" {
                    return None;
                }
                let (free_gb, total_gb) = query_unix_mount_space_gb(&p);
                let upper = name.to_ascii_uppercase();
                Some(UsbDriveInfo {
                    letter: p.to_string_lossy().to_string(),
                    label: name,
                    fs: "Volume".to_string(),
                    free_gb,
                    total_gb,
                    is_boot_usb: upper.contains("BOOT") || upper.contains("WINPE"),
                })
            })
            .collect()
    }
    #[cfg(target_os = "linux")]
    {
        let mut out = Vec::new();
        for base in ["/media", "/mnt", "/run/media"] {
            if let Ok(rd) = fs::read_dir(base) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        let (free_gb, total_gb) = query_unix_mount_space_gb(&p);
                        let name = e.file_name().to_string_lossy().to_string();
                        let upper = name.to_ascii_uppercase();
                        out.push(UsbDriveInfo {
                            letter: p.to_string_lossy().to_string(),
                            label: name,
                            fs: "Mount".to_string(),
                            free_gb,
                            total_gb,
                            is_boot_usb: upper.contains("BOOT") || upper.contains("WINPE"),
                        });
                    }
                }
            }
        }
        out
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Vec::new()
    }
}
