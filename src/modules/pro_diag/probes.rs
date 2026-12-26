use super::{parse_nvidia_smi_csv, GpuTelemetry};
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
use std::time::Duration;

pub(super) fn read_system_temp_celsius() -> Option<f32> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$t = Get-CimInstance -Namespace root\wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue | Select-Object -First 1
if ($t -and $t.CurrentTemperature -gt 2732) {
  [math]::Round(($t.CurrentTemperature - 2732) / 10.0, 1)
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        if let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(8)) {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if let Ok(val) = s.parse::<f32>() {
                if val > 5.0 && val < 130.0 {
                    return Some(val);
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Prefer coretemp / k10temp / zenpower hwmon sensors over generic thermal_zone0
        if let Ok(rd) = std::fs::read_dir("/sys/class/hwmon") {
            let mut fallback_c: Option<f32> = None;
            for entry in rd.flatten() {
                let p = entry.path();
                let name = std::fs::read_to_string(p.join("name"))
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                if let Ok(raw) = std::fs::read_to_string(p.join("temp1_input")) {
                    if let Ok(milli) = raw.trim().parse::<f32>() {
                        let c = milli / 1000.0;
                        if c > 5.0 && c < 130.0 {
                            if name.contains("coretemp")
                                || name.contains("k10temp")
                                || name.contains("zenpower")
                            {
                                return Some(c);
                            }
                            if fallback_c.is_none() {
                                fallback_c = Some(c);
                            }
                        }
                    }
                }
            }
            if fallback_c.is_some() {
                return fallback_c;
            }
        }
        if let Ok(raw) = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp") {
            if let Ok(milli) = raw.trim().parse::<f32>() {
                return Some(milli / 1000.0);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = run_cmd_with_timeout(silent_cmd("osx-cpu-temp"), Duration::from_secs(5)) {
            let s = String::from_utf8_lossy(&out.stdout);
            let digits: String = s
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(c) = digits.parse::<f32>() {
                if c > 5.0 && c < 130.0 {
                    return Some(c);
                }
            }
        }
    }
    None
}

pub(super) fn query_nvidia_smi() -> Option<GpuTelemetry> {
    let mut nv_cmd = silent_cmd("nvidia-smi");
    nv_cmd.args([
        "--query-gpu=name,temperature.gpu,utilization.gpu,power.draw,power.limit,fan.speed,memory.used,memory.total,clocks.gr",
        "--format=csv,noheader,nounits",
    ]);
    if let Ok(out) = run_cmd_with_timeout(nv_cmd, Duration::from_secs(6)) {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Some(first_line) = stdout.lines().next() {
                if let Some(gt) = parse_nvidia_smi_csv(first_line.trim()) {
                    return Some(gt);
                }
            }
        }
    }
    // Linux AMD / Intel DRM sysfs fallback (amdgpu / i915 / xe)
    #[cfg(target_os = "linux")]
    {
        for card in ["card0", "card1"] {
            let dev = std::path::PathBuf::from(format!("/sys/class/drm/{card}/device"));
            if !dev.exists() {
                continue;
            }
            let busy = std::fs::read_to_string(dev.join("gpu_busy_percent"))
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(0);
            let mut temp_c = 0.0_f32;
            if let Ok(hw) = std::fs::read_dir(dev.join("hwmon")) {
                for e in hw.flatten() {
                    if let Ok(raw) = std::fs::read_to_string(e.path().join("temp1_input")) {
                        if let Ok(m) = raw.trim().parse::<f32>() {
                            temp_c = m / 1000.0;
                            break;
                        }
                    }
                }
            }
            let vram_used = std::fs::read_to_string(dev.join("mem_info_vram_used"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|b| (b / (1024 * 1024)) as u32)
                .unwrap_or(0);
            let vram_total = std::fs::read_to_string(dev.join("mem_info_vram_total"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|b| (b / (1024 * 1024)) as u32)
                .unwrap_or(0);
            if temp_c > 0.0 || vram_total > 0 {
                return Some(GpuTelemetry {
                    available: true,
                    name: format!("Linux DRM GPU ({card})"),
                    temp_c,
                    peak_temp_c: temp_c,
                    load_pct: busy,
                    power_w: 0.0,
                    power_limit_w: 0.0,
                    fan_pct: 0,
                    vram_used_mb: vram_used,
                    vram_total_mb: vram_total,
                    clock_mhz: 0,
                });
            }
        }
    }
    None
}

pub(super) fn run_auto_install_missing_drivers() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
pnputil /scan-devices | Out-Null
try {
  $session = New-Object -ComObject Microsoft.Update.Session
  $searcher = $session.CreateUpdateSearcher()
  $res = $searcher.Search("IsInstalled=0 and Type='Driver'")
  if ($res.Updates.Count -eq 0) {
    Write-Output "DA DAY DU: Khong con driver thieu nao tren Windows Update."
  } else {
    $col = New-Object -ComObject Microsoft.Update.UpdateColl
    foreach ($u in $res.Updates) { $col.Add($u) | Out-Null }
    $dl = $session.CreateUpdateDownloader(); $dl.Updates = $col; $dl.Download() | Out-Null
    $inst = $session.CreateUpdateInstaller(); $inst.Updates = $col; $r = $inst.Install()
    Write-Output "HOAN TAT: Da tai va cai $($col.Count) goi driver chinh chu Microsoft (ResultCode=$($r.ResultCode))."
  }
} catch {
  Write-Output "Loi goi Windows Update Driver: $_"
}
pnputil /scan-devices | Out-Null
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(300)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "Đã quét lại PnP (cần kết nối Internet để tải driver từ Windows Update)."
                        .to_string()
                } else {
                    s
                }
            }
            Err(e) => format!("Lỗi chạy cài driver tự động: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "Tự cài driver Microsoft Update chỉ áp dụng trên Windows.".to_string()
    }
}

pub(super) fn query_main_and_drivers() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
$mb = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$bios = Get-CimInstance Win32_BIOS | Select-Object -First 1
$tpm = Get-Tpm
$sb = try { Confirm-SecureBootUEFI } catch { 'Khong ro / Legacy' }
$badDevs = Get-CimInstance Win32_PnPEntity | Where-Object { $_.ConfigManagerErrorCode -ne 0 }
$cams = Get-CimInstance Win32_PnPEntity | Where-Object { $_.PNPClass -in @('Camera','Image') -and $_.Status -eq 'OK' } | Select-Object -ExpandProperty Name
$mics = Get-CimInstance Win32_SoundDevice | Where-Object { $_.Status -eq 'OK' } | Select-Object -ExpandProperty Name
$usbs = (Get-CimInstance Win32_USBHub).Count
$lic = Get-CimInstance SoftwareLicensingProduct | Where-Object { $_.PartialProductKey -and $_.Name -like 'Windows*' } | Select-Object -First 1
Write-Output ("Mainboard   : $($mb.Manufacturer) $($mb.Product) (Ver: $($mb.Version))")
Write-Output ("BIOS        : $($bios.SMBIOSBIOSVersion) | Ngay: $($bios.ReleaseDate)")
Write-Output ("Secure Boot : $sb | TPM 2.0: $(if ($tpm.TpmReady) { 'San sang (OK)' } else { 'Tat / Khong co' })")
Write-Output ("Ban quyen   : $(if ($lic.LicenseStatus -eq 1) { 'Da kich hoat (Licensed)' } else { 'Chua kich hoat / Khong ro' })")
Write-Output ("Cong USB    : $usbs USB Hub/Controller dang hoat dong")
Write-Output ("Webcam      : " + $(if ($cams) { $cams -join ' ; ' } else { 'Khong phat hien Camera' }))
Write-Output ("Am thanh    : " + $(if ($mics) { $mics -join ' ; ' } else { 'Khong phat hien Audio' }))
if ($badDevs) {
  Write-Output "=== CANH BAO LOI DRIVER / PHAN CUNG (CHAM THAN VANG) ==="
  $badDevs | ForEach-Object { Write-Output "  [LOI Code $($_.ConfigManagerErrorCode)] $($_.Name)" }
} else {
  Write-Output "Driver/PnP  : SACH 100% (0 thiet bi loi, khong co Code 43/28)"
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(20)) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi quét Mainboard/Driver: {e}"),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let script = r#"
echo "Mainboard   : $(cat /sys/class/dmi/id/board_vendor 2>/dev/null) $(cat /sys/class/dmi/id/board_name 2>/dev/null)"
echo "BIOS        : $(cat /sys/class/dmi/id/bios_version 2>/dev/null) | Date: $(cat /sys/class/dmi/id/bios_date 2>/dev/null)"
echo "TPM 2.0     : $(if [ -e /dev/tpm0 ] || [ -e /dev/tpmrm0 ]; then echo 'San sang (OK)'; else echo 'Khong co / Tat'; fi)"
echo "USB Devices : $(lsusb 2>/dev/null | wc -l) thiet bi USB"
echo "Webcam      : $(ls /dev/video* 2>/dev/null | tr '\n' ' ' || echo 'Khong co')"
echo "Audio/PCI   : $(lspci 2>/dev/null | grep -iE 'audio|vga|3d|network|ethernet' | cut -d: -f3 | head -n 6 | tr '\n' ';')"
"#;
        let mut cmd = silent_cmd("sh");
        cmd.args(["-c", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi quét phần cứng Linux: {e}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("system_profiler");
        cmd.args(["SPHardwareDataType", "SPCameraDataType", "SPAudioDataType"]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .filter(|l| {
                        l.contains("Model")
                            || l.contains("Chip")
                            || l.contains("Serial")
                            || l.contains("Memory")
                            || l.contains("Camera")
                            || l.contains("Audio")
                    })
                    .take(18)
                    .collect::<Vec<_>>()
                    .join("\n");
                if s.is_empty() {
                    "Không đọc được thông tin phần cứng macOS.".to_string()
                } else {
                    s
                }
            }
            Err(e) => format!("Lỗi quét phần cứng macOS: {e}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "Quét sâu phần cứng chưa hỗ trợ hệ điều hành này.".to_string()
    }
}

pub(super) fn query_ssd_smart() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
$smartExe = (Get-Command smartctl.exe -ErrorAction SilentlyContinue).Source
if (-not $smartExe) {
  $cands = @("X:\KHC_Boot\smartctl.exe", "X:\KHC_Boot\smartmontools\bin\smartctl.exe")
  foreach ($dl in [char[]](67..90)) {
    $cands += "${dl}:\Apps\smartmontools\bin\smartctl.exe"
    $cands += "${dl}:\Apps\smartmontools\smartctl.exe"
    $cands += "${dl}:\Tools\smartmontools\smartctl.exe"
  }
  $smartExe = $cands | Where-Object { Test-Path $_ } | Select-Object -First 1
}
$foundSmartctl = $false
if ($smartExe) {
  $scan = & $smartExe --scan-open 2>$null
  foreach ($line in $scan) {
    if ($line -match '^(\S+)\s+-d\s+(\S+)') {
      $j = & $smartExe -a -j -d $Matches[2] $Matches[1] 2>$null | Out-String
      if ($j -and $j.Trim().StartsWith('{')) {
        try {
          $o = $j | ConvertFrom-Json
          $name = if ($o.model_name) { $o.model_name } else { $Matches[1] }
          $pass = if ($null -ne $o.smart_status.passed -and -not $o.smart_status.passed) { "Unhealthy" } else { "Healthy" }
          $temp = if ($o.temperature.current) { "$($o.temperature.current) C" } else { "N/A" }
          $wear = if ($null -ne $o.nvme_smart_health_information_log.percentage_used) { "$($o.nvme_smart_health_information_log.percentage_used)% da mon" } else { "N/A" }
          $hrs  = if ($o.power_on_time.hours) { "$($o.power_on_time.hours) gio" } else { "N/A" }
          $errs = if ($null -ne $o.nvme_smart_health_information_log.media_errors) { "$($o.nvme_smart_health_information_log.media_errors)" } else { "0" }
          Write-Output "$name [smartctl · $($Matches[2])]"
          Write-Output "   Suc khoe: $pass | Nhiet do: $temp | Do mon: $wear | Gio chay: $hrs | Loi: $errs"
          $foundSmartctl = $true
        } catch {}
      }
    }
  }
}
if (-not $foundSmartctl) {
  $disks = Get-PhysicalDisk
  if (-not $disks) { Write-Output "Khong doc duoc danh sach PhysicalDisk."; exit }
  foreach ($d in $disks) {
    $rel = $d | Get-StorageReliabilityCounter
    $temp = if ($rel.Temperature -gt 0) { "$($rel.Temperature) C" } else { "N/A" }
    $wear = if ($null -ne $rel.Wear) { "$($rel.Wear)% da mon" } else { "N/A" }
    $hrs  = if ($null -ne $rel.PowerOnHours) { "$($rel.PowerOnHours) gio" } else { "N/A" }
    $err  = if ($null -ne $rel.ReadErrorsTotal -or $null -ne $rel.WriteErrorsTotal) { "Doc=$($rel.ReadErrorsTotal) / Ghi=$($rel.WriteErrorsTotal)" } else { "0" }
    Write-Output ("$($d.FriendlyName) [$([math]::Round($d.Size/1GB,0)) GB · $($d.MediaType) · $($d.BusType)]")
    Write-Output ("   Suc khoe: $($d.HealthStatus) | Nhiet do: $temp | Do mon: $wear | Gio chay: $hrs | Loi: $err")
  }
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(20)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "Không đọc được SMART (cần quyền Administrator hoặc chạy trên ổ hỗ trợ StorageWMI).".to_string()
                } else {
                    s
                }
            }
            Err(e) => format!("Lỗi đọc SMART: {e}"),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let script = r#"
if command -v lsblk >/dev/null 2>&1; then
  lsblk -dn -o NAME,SIZE,MODEL,TRAN,ROTA
fi
if command -v smartctl >/dev/null 2>&1; then
  for d in /dev/nvme*n1 /dev/sd?; do
    [ -e "$d" ] && echo "=== $d ===" && smartctl -H "$d" 2>/dev/null | grep -iE 'result|health|temperature|percentage'
  done
fi
"#;
        let mut cmd = silent_cmd("sh");
        cmd.args(["-c", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi đọc ổ đĩa/SMART Linux: {e}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("diskutil");
        cmd.args(["info", "/"]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .filter(|l| {
                        l.contains("Device / Media Name")
                            || l.contains("Protocol")
                            || l.contains("Disk Size")
                            || l.contains("Solid State")
                            || l.contains("SMART Status")
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                if s.is_empty() {
                    "Không đọc được SMART macOS.".to_string()
                } else {
                    s
                }
            }
            Err(e) => format!("Lỗi đọc SMART macOS: {e}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "Đọc SMART chưa hỗ trợ hệ điều hành này.".to_string()
    }
}

pub(super) fn query_network_diag() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
$nics = Get-NetAdapter | Where-Object { $_.Status -eq 'Up' } | ForEach-Object {
  "$($_.Name) ($($_.InterfaceDescription)) | Link: $($_.LinkSpeed) | MAC: $($_.MacAddress)"
}
Write-Output ("Card mang UP : " + $(if ($nics) { $nics -join "`n               " } else { "Khong co card mang nao ket noi!" }))
$pings = Test-Connection -ComputerName 1.1.1.1 -Count 5 -ErrorAction SilentlyContinue
if ($pings) {
  $times = $pings | ForEach-Object { $_.ResponseTime }
  $avg = [math]::Round(($times | Measure-Object -Average).Average, 1)
  $min = ($times | Measure-Object -Minimum).Minimum
  $max = ($times | Measure-Object -Maximum).Maximum
  $loss = [math]::Round((5 - $times.Count) / 5 * 100, 0)
  $jitter = [math]::Round($max - $min, 1)
  Write-Output ("Ping 1.1.1.1 : TB ${avg}ms (Min ${min}ms / Max ${max}ms) | Jitter: ${jitter}ms | Mat goi: ${loss}%")
} else {
  Write-Output "Ping 1.1.1.1 : THAT BAI (Mat mang hoac bi chan ICMP)"
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(20)) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi kiểm tra mạng: {e}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut nic_cmd = silent_cmd("sh");
        nic_cmd.args([
            "-c",
            "ifconfig | awk '/^[a-z0-9]+:/{iface=$1} /inet /{if($2!=\"127.0.0.1\") print iface, $2}'",
        ]);
        let nic = run_cmd_with_timeout(nic_cmd, Duration::from_secs(10))
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let mut ping_cmd = silent_cmd("ping");
        ping_cmd.args(["-c", "4", "1.1.1.1"]);
        let ping = run_cmd_with_timeout(ping_cmd, Duration::from_secs(15))
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|e| format!("Lỗi chạy ping: {e}"));
        format!("Giao diện mạng:\n{nic}\n\n{ping}")
    }
    #[cfg(target_os = "linux")]
    {
        let mut nic_cmd = silent_cmd("ip");
        nic_cmd.args(["-br", "addr", "show", "up"]);
        let nic = run_cmd_with_timeout(nic_cmd, Duration::from_secs(10))
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let mut ping_cmd = silent_cmd("ping");
        ping_cmd.args(["-c", "4", "1.1.1.1"]);
        let ping = run_cmd_with_timeout(ping_cmd, Duration::from_secs(15))
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|e| format!("Lỗi chạy ping: {e}"));
        format!("Giao diện mạng:\n{nic}\n\n{ping}")
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "Kiểm tra mạng chưa hỗ trợ hệ điều hành này.".to_string()
    }
}

pub(super) fn query_battery_health() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
$b = Get-CimInstance -ClassName Win32_Battery | Select-Object -First 1
if (-not $b) { Write-Output "Máy bàn (Desktop) hoặc không phát hiện Pin Laptop."; exit }
$st = Get-CimInstance -Namespace root\wmi -ClassName BatteryStaticData | Select-Object -First 1
$fc = Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity | Select-Object -First 1
$cc = Get-CimInstance -Namespace root\wmi -ClassName BatteryCycleCount | Select-Object -First 1
$design = if ($st.DesignedCapacity) { [uint64]$st.DesignedCapacity } else { 0 }
$full   = if ($fc.FullChargedCapacity) { [uint64]$fc.FullChargedCapacity } else { 0 }
$health = if ($design -gt 0 -and $full -gt 0) { "$([math]::Round($full * 100.0 / $design, 1))%" } else { "N/A" }
$wear   = if ($design -gt 0 -and $full -gt 0) { "$([math]::Max(0, [math]::Round(100.0 - ($full * 100.0 / $design), 1)))%" } else { "N/A" }
$cycles = if ($cc.CycleCount) { $cc.CycleCount } else { "N/A" }
Write-Output "Pin: $($b.Name) | Mức hiện tại: $($b.EstimatedChargeRemaining)% | Trạng thái: $($b.Status)"
Write-Output "Sức khỏe Pin: $health (Độ chai: $wear) | Chu kỳ sạc: $cycles"
Write-Output "Dung lượng thiết kế: $design mWh | Sạc đầy thực tế: $full mWh"
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "Không đọc được thông tin Pin (máy bàn hoặc driver ACPI ẩn).".to_string()
                } else {
                    s
                }
            }
            Err(e) => format!("Lỗi đọc Pin: {e}"),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let script = r#"
found=0
for b in /sys/class/power_supply/BAT*; do
  [ -d "$b" ] || continue
  found=1
  cap=$(cat "$b/capacity" 2>/dev/null || echo "N/A")
  st=$(cat "$b/status" 2>/dev/null || echo "N/A")
  ef=$(cat "$b/energy_full" 2>/dev/null || cat "$b/charge_full" 2>/dev/null || echo 0)
  ed=$(cat "$b/energy_full_design" 2>/dev/null || cat "$b/charge_full_design" 2>/dev/null || echo 0)
  cy=$(cat "$b/cycle_count" 2>/dev/null || echo "N/A")
  echo "Pin: $(basename "$b") | Mức: ${cap}% | Trạng thái: $st | Chu kỳ sạc: $cy"
  if [ "$ed" -gt 0 ] 2>/dev/null; then
    pct=$(( ef * 100 / ed ))
    echo "Sức khỏe Pin: ${pct}% (Full=${ef} / Design=${ed})"
  fi
done
[ "$found" -eq 0 ] && echo "Máy bàn (Desktop) hoặc không phát hiện Pin Laptop (/sys/class/power_supply/BAT*)."
"#;
        let mut cmd = silent_cmd("sh");
        cmd.args(["-c", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(10)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "Không đọc được thông tin Pin.".to_string()
                } else {
                    s
                }
            }
            Err(e) => format!("Lỗi đọc Pin Linux: {e}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("pmset");
        cmd.args(["-g", "batt"]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(10)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "Không đọc được thông tin Pin.".to_string()
                } else {
                    s
                }
            }
            Err(e) => format!("Lỗi đọc Pin macOS: {e}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "Kiểm tra Pin chưa hỗ trợ hệ điều hành này.".to_string()
    }
}
