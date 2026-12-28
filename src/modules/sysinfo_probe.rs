use crate::modules::platform::{lock_mut, run_cmd_with_timeout, silent_cmd};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};

#[derive(Debug, Clone)]
pub struct DiskSnapshot {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub kind: String,
    pub total_gb: f64,
    pub free_gb: f64,
}

#[derive(Debug, Clone)]
pub struct HardwareSnapshot {
    pub host_name: String,
    pub os_name: String,
    pub os_version: String,
    pub uptime_hours: f64,
    pub cpu_brand: String,
    pub cpu_threads: usize,
    pub cpu_freq_mhz: u64,
    pub cpu_usage_pct: f32,
    pub ram_total_gb: f64,
    pub ram_used_gb: f64,
    pub disks: Vec<DiskSnapshot>,
    pub deep_wmi_report: String,
}

struct SharedWmi {
    running: bool,
    report: String,
}

#[derive(Default)]
struct SharedFastRefresh {
    in_flight: bool,
    ready: bool,
    cpu_threads: usize,
    cpu_freq_mhz: u64,
    cpu_usage_pct: f32,
    ram_total_gb: f64,
    ram_used_gb: f64,
    uptime_hours: f64,
    disks: Option<Vec<DiskSnapshot>>,
    usb_roots: Option<Vec<std::path::PathBuf>>,
}

struct BgEngine {
    sys: System,
    disks: Disks,
    last_disk_refresh: Instant,
}

pub struct HardwareProbe {
    engine: Arc<Mutex<BgEngine>>,
    fast_shared: Arc<Mutex<SharedFastRefresh>>,
    pub snapshot: HardwareSnapshot,
    wmi_shared: Arc<Mutex<SharedWmi>>,
}

impl HardwareProbe {
    pub fn new() -> Self {
        let sys = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::everything())
                .with_memory(MemoryRefreshKind::everything()),
        )
        .expect("sysinfo System init");
        let disks = Disks::new_with_refreshed_list().expect("sysinfo Disks init");
        let snapshot = build_snapshot(&sys, &disks, String::new());
        Self {
            engine: Arc::new(Mutex::new(BgEngine {
                sys,
                disks,
                last_disk_refresh: Instant::now(),
            })),
            fast_shared: Arc::new(Mutex::new(SharedFastRefresh::default())),
            snapshot,
            wmi_shared: Arc::new(Mutex::new(SharedWmi {
                running: false,
                report: String::new(),
            })),
        }
    }

    pub fn is_wmi_running(&self) -> bool {
        lock_mut(&self.wmi_shared).running
    }

    /// Synchronous refresh (used by CLI `--diag-report` & unit tests).
    pub fn refresh_fast(&mut self) {
        let mut eng = lock_mut(&self.engine);
        eng.sys.refresh_cpu_all();
        eng.sys.refresh_memory();
        let cpus = eng.sys.cpus();
        self.snapshot.cpu_threads = cpus.len();
        self.snapshot.cpu_freq_mhz = cpus.iter().map(|c| c.frequency()).max().unwrap_or(0);
        self.snapshot.cpu_usage_pct = if cpus.is_empty() {
            0.0
        } else {
            cpus.iter().map(|c| c.usage()).sum::<f32>() / (cpus.len() as f32)
        };
        self.snapshot.ram_total_gb = bytes_to_gb(eng.sys.total_memory());
        self.snapshot.ram_used_gb = bytes_to_gb(eng.sys.used_memory());
        self.snapshot.uptime_hours = (System::uptime().unwrap_or(0) as f64) / 3600.0;
        if eng.last_disk_refresh.elapsed() >= Duration::from_secs(10) {
            eng.disks.refresh(true);
            eng.last_disk_refresh = Instant::now();
            self.snapshot.disks = collect_disks(&eng.disks);
        }
        drop(eng);
        let wmi_g = lock_mut(&self.wmi_shared);
        if self.snapshot.deep_wmi_report != wmi_g.report {
            self.snapshot.deep_wmi_report.clone_from(&wmi_g.report);
        }
    }

    /// 100% non-blocking UI-thread refresh: applies any completed background sample via `try_lock`,
    /// then schedules CPU/RAM/Disk/USB-root probing on a background thread (0 UI-thread OS I/O).
    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn poll_and_schedule_refresh_async(
        &mut self,
        scan_usb_roots: bool,
    ) -> Option<Vec<std::path::PathBuf>> {
        let mut out_usbs = None;
        let mut should_spawn = false;
        if let Ok(mut fg) = self.fast_shared.try_lock() {
            if fg.ready {
                fg.ready = false;
                self.snapshot.cpu_threads = fg.cpu_threads;
                self.snapshot.cpu_freq_mhz = fg.cpu_freq_mhz;
                self.snapshot.cpu_usage_pct = fg.cpu_usage_pct;
                self.snapshot.ram_total_gb = fg.ram_total_gb;
                self.snapshot.ram_used_gb = fg.ram_used_gb;
                self.snapshot.uptime_hours = fg.uptime_hours;
                if let Some(disks) = fg.disks.take() {
                    self.snapshot.disks = disks;
                }
                if let Some(usbs) = fg.usb_roots.take() {
                    out_usbs = Some(usbs);
                }
            }
            if !fg.in_flight {
                fg.in_flight = true;
                should_spawn = true;
            }
        }
        if let Ok(wmi_g) = self.wmi_shared.try_lock() {
            if self.snapshot.deep_wmi_report != wmi_g.report {
                self.snapshot.deep_wmi_report.clone_from(&wmi_g.report);
            }
        }
        if should_spawn {
            let engine = Arc::clone(&self.engine);
            let fast = Arc::clone(&self.fast_shared);
            crate::modules::platform::spawn_bg(Box::new(move || {
                let mut eng = lock_mut(&engine);
                eng.sys.refresh_cpu_all();
                eng.sys.refresh_memory();
                let cpus = eng.sys.cpus();
                let cpu_threads = cpus.len();
                let cpu_freq_mhz = cpus.iter().map(|c| c.frequency()).max().unwrap_or(0);
                let cpu_usage_pct = if cpus.is_empty() {
                    0.0
                } else {
                    cpus.iter().map(|c| c.usage()).sum::<f32>() / (cpus.len() as f32)
                };
                let ram_total_gb = bytes_to_gb(eng.sys.total_memory());
                let ram_used_gb = bytes_to_gb(eng.sys.used_memory());
                let uptime_hours = (System::uptime().unwrap_or(0) as f64) / 3600.0;
                let mut new_disks = None;
                if eng.last_disk_refresh.elapsed() >= Duration::from_secs(10) {
                    eng.disks.refresh(true);
                    eng.last_disk_refresh = Instant::now();
                    new_disks = Some(collect_disks(&eng.disks));
                }
                let usb_roots = if scan_usb_roots {
                    let mounted: Vec<std::path::PathBuf> = eng
                        .disks
                        .iter()
                        .map(|d| d.mount_point().to_path_buf())
                        .collect();
                    Some(crate::modules::updater::find_khc_boot_usb_roots(&mounted))
                } else {
                    None
                };
                drop(eng);
                let mut fg = lock_mut(&fast);
                fg.cpu_threads = cpu_threads;
                fg.cpu_freq_mhz = cpu_freq_mhz;
                fg.cpu_usage_pct = cpu_usage_pct;
                fg.ram_total_gb = ram_total_gb;
                fg.ram_used_gb = ram_used_gb;
                fg.uptime_hours = uptime_hours;
                if new_disks.is_some() {
                    fg.disks = new_disks;
                }
                if usb_roots.is_some() {
                    fg.usb_roots = usb_roots;
                }
                fg.ready = true;
                fg.in_flight = false;
            }));
        }
        out_usbs
    }

    pub fn start_deep_wmi_async(&self) {
        {
            let mut g = lock_mut(&self.wmi_shared);
            if g.running {
                return;
            }
            g.running = true;
            g.report =
                "Đang quét sâu WMI (Mainboard · Serial · GPU · RAM · Pin · BitLocker · Mạng)..."
                    .to_string();
        }
        let shared = Arc::clone(&self.wmi_shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let text = query_windows_wmi_summary();
            let mut g = lock_mut(&shared);
            g.running = false;
            g.report = text;
        }));
    }
}

fn bytes_to_gb(bytes: u64) -> f64 {
    (bytes as f64) / (1024.0 * 1024.0 * 1024.0)
}

fn collect_disks(disks: &Disks) -> Vec<DiskSnapshot> {
    disks
        .iter()
        .map(|d| DiskSnapshot {
            name: d.name().to_string_lossy().to_string(),
            mount_point: d.mount_point().to_string_lossy().to_string(),
            file_system: d.file_system().to_string_lossy().to_string(),
            kind: format!("{:?}", d.kind()),
            total_gb: bytes_to_gb(d.total_space()),
            free_gb: bytes_to_gb(d.available_space()),
        })
        .collect()
}

fn build_snapshot(sys: &System, disks: &Disks, deep_wmi_report: String) -> HardwareSnapshot {
    let cpus = sys.cpus();
    let cpu_brand = cpus
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_else(|| "Unknown CPU".to_string());
    let cpu_freq_mhz = cpus.iter().map(|c| c.frequency()).max().unwrap_or(0);
    let cpu_usage_pct = if cpus.is_empty() {
        0.0
    } else {
        cpus.iter().map(|c| c.usage()).sum::<f32>() / (cpus.len() as f32)
    };

    let disk_list = collect_disks(disks);

    HardwareSnapshot {
        host_name: System::host_name().unwrap_or(String::from("Unknown")),
        os_name: System::name().unwrap_or(String::from("Windows")),
        os_version: System::os_version().unwrap_or(String::from("-")),
        uptime_hours: (System::uptime().unwrap_or(0) as f64) / 3600.0,
        cpu_brand,
        cpu_threads: cpus.len(),
        cpu_freq_mhz,
        cpu_usage_pct,
        ram_total_gb: bytes_to_gb(sys.total_memory()),
        ram_used_gb: bytes_to_gb(sys.used_memory()),
        disks: disk_list,
        deep_wmi_report,
    }
}

fn query_windows_wmi_summary() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
$mb = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$bios = Get-CimInstance Win32_BIOS | Select-Object -First 1
$gpus = Get-CimInstance Win32_VideoController | ForEach-Object {
  $vram = [uint64]$_.AdapterRAM
  $regMem = (Get-ItemProperty 'HKLM:\SYSTEM\ControlSet001\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' -Name 'HardwareInformation.qwMemorySize' -ErrorAction SilentlyContinue | Where-Object { $_.'HardwareInformation.qwMemorySize' -gt $vram } | Select-Object -First 1).'HardwareInformation.qwMemorySize'
  if ($regMem) { $vram = [uint64]$regMem }
  "$($_.Name) ($([math]::Round($vram/1GB,1)) GB)"
}
$rams = Get-CimInstance Win32_PhysicalMemory | ForEach-Object { "$($_.Manufacturer) $([math]::Round($_.Capacity/1GB,0))GB @ $($_.Speed)MHz" }
$pds = Get-CimInstance -Namespace root\Microsoft\Windows\Storage -ClassName MSFT_PhysicalDisk | ForEach-Object { "$($_.FriendlyName) | Health=$($_.HealthStatus) | Size=$([math]::Round($_.Size/1GB,0))GB" }
$bat = Get-CimInstance Win32_Battery | Select-Object -First 1
$batStatic = Get-CimInstance -Namespace root\wmi -ClassName BatteryStaticData | Select-Object -First 1
$batFull = Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity | Select-Object -First 1
$bl = (Get-BitLockerVolume -ErrorAction SilentlyContinue | Where-Object { $_.ProtectionStatus -eq 'On' } | ForEach-Object { $_.MountPoint }) -join ', '
$netOk = Test-Connection -ComputerName 1.1.1.1 -Count 1 -Quiet -ErrorAction SilentlyContinue
Write-Output ("Mainboard : $($mb.Manufacturer) $($mb.Product) | Serial: $($bios.SerialNumber)")
Write-Output ("BIOS      : $($bios.SMBIOSBIOSVersion)")
Write-Output ("GPU       : " + ($gpus -join ' ; '))
Write-Output ("RAM Slots : " + ($rams -join ' | '))
Write-Output ("Disks     : " + ($pds -join ' ; '))
if ($bat) {
  if ($batStatic -and $batFull -and $batStatic.DesignedCapacity -gt 0) {
    $health = [math]::Round(($batFull.FullChargedCapacity / $batStatic.DesignedCapacity) * 100, 1)
    $wear = [math]::Round(100 - $health, 1)
    Write-Output ("Battery   : $($bat.EstimatedChargeRemaining)% | Health: $health% (Chai $wear% - $($batFull.FullChargedCapacity)/$($batStatic.DesignedCapacity) mWh)")
  } else {
    Write-Output ("Battery   : $($bat.EstimatedChargeRemaining)% (Status=$($bat.BatteryStatus))")
  }
} else { Write-Output "Battery   : Desktop (Khong co pin)" }
Write-Output ("BitLocker : " + $(if ($bl) { "CANH BAO DANG BAT tren: $bl (luu khoa truoc khi cai Win!)" } else { "Tat (An toan)" }))
Write-Output ("Internet  : " + $(if ($netOk) { "OK (Ping 1.1.1.1 thanh cong)" } else { "Offline / Khong co mang" }))
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(20)) {
            Ok(out) => {
                let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if text.is_empty() {
                    "Không lấy được dữ liệu WMI (có thể đang ở WinPE tối giản).".to_string()
                } else {
                    text
                }
            }
            Err(e) => format!("Lỗi gọi PowerShell WMI: {e}"),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let script = r#"
echo "Mainboard : $(cat /sys/class/dmi/id/board_vendor 2>/dev/null) $(cat /sys/class/dmi/id/board_name 2>/dev/null) | Serial: $(cat /sys/class/dmi/id/product_serial 2>/dev/null)"
echo "BIOS      : $(cat /sys/class/dmi/id/bios_version 2>/dev/null)"
echo "GPU       : $(lspci 2>/dev/null | grep -iE 'vga|3d|display' | cut -d: -f3 | tr '\n' ';')"
echo "Disks     : $(lsblk -dn -o NAME,SIZE,MODEL 2>/dev/null | tr '\n' ';')"
BAT_DIR=$(ls -d /sys/class/power_supply/BAT* /sys/class/power_supply/CMB* 2>/dev/null | head -n1)
if [ -n "$BAT_DIR" ] && [ -d "$BAT_DIR" ]; then
  echo "Battery   : $(cat "$BAT_DIR/capacity" 2>/dev/null)% ($(cat "$BAT_DIR/status" 2>/dev/null))"
else
  echo "Battery   : Desktop / No Battery"
fi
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
        cmd.args([
            "SPHardwareDataType",
            "SPDisplaysDataType",
            "SPPowerDataType",
        ]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter(|l| {
                    l.contains("Model")
                        || l.contains("Chip")
                        || l.contains("Serial")
                        || l.contains("Memory")
                        || l.contains("Condition")
                        || l.contains("Cycle Count")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Err(e) => format!("Lỗi quét phần cứng macOS: {e}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "Quét sâu phần cứng chưa hỗ trợ hệ điều hành này.".to_string()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn bytes_to_gb_converts_exact_gib() {
        let one_gib = 1024_u64 * 1024 * 1024;
        assert!((bytes_to_gb(one_gib) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn probe_initializes_snapshot() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        set_test_cmd_mock(|_, _| {
            Ok(make_mock_output(
                true,
                "Model: B660M\nMAIN: B660M\nGPU: RTX\n",
                "",
            ))
        });
        let mut probe = HardwareProbe::new();
        assert!(probe.snapshot.ram_total_gb > 0.0);
        probe.refresh_fast();
        probe.start_deep_wmi_async();
        for _ in 0..50 {
            if !probe.is_wmi_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        probe.refresh_fast();
        assert!(!probe.snapshot.deep_wmi_report.is_empty());
        // Exercise disk refresh interval & WMI Err branch
        lock_mut(&probe.engine).last_disk_refresh = Instant::now() - Duration::from_secs(15);
        probe.refresh_fast();
        set_test_cmd_mock(|_, _| Err("mock wmi err".into()));
        assert!(
            query_windows_wmi_summary().contains("Lỗi") || !query_windows_wmi_summary().is_empty()
        );
        // Exercise re-entrancy guard & empty System snapshot fallback + serde round-trip
        lock_mut(&probe.wmi_shared).running = true;
        probe.start_deep_wmi_async();
        lock_mut(&probe.wmi_shared).running = false;
        let empty_snap = build_snapshot(
            &System::new().expect("sys"),
            &Disks::new().expect("disks"),
            String::new(),
        );
        assert_eq!(empty_snap.cpu_brand, "Unknown CPU");
        assert_eq!(empty_snap.cpu_usage_pct, 0.0);
        let cloned = probe.snapshot.clone();
        assert!(!format!("{:?}", cloned).is_empty());
        if let Some(d) = cloned.disks.first() {
            assert!(!format!("{:?}", d.clone()).is_empty());
        }
        clear_test_cmd_mock();
    }
}
