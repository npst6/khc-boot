mod bench;
mod probes;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests;

use crate::modules::platform::{
    json_get_bool, json_get_str, json_get_u64, json_value_after, lock_mut,
};
use bench::run_cpu_ram_benchmark;
use probes::{
    query_battery_health, query_main_and_drivers, query_network_diag, query_nvidia_smi,
    query_ssd_smart, read_system_temp_celsius, run_auto_install_missing_drivers,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct CpuRamBenchResult {
    pub single_core_score: u64,
    pub multi_core_score: u64,
    pub ram_bandwidth_gb_s: f64,
    pub ram_latency_ns: f64,
    pub threads_used: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ThermalSample {
    pub current_c: Option<f32>,
    pub peak_c: f32,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct GpuTelemetry {
    pub available: bool,
    pub name: String,
    pub temp_c: f32,
    pub peak_temp_c: f32,
    pub load_pct: u32,
    pub power_w: f32,
    pub power_limit_w: f32,
    pub fan_pct: u32,
    pub vram_used_mb: u32,
    pub vram_total_mb: u32,
    pub clock_mhz: u32,
}

#[derive(Debug, Clone, Default)]
pub struct SmartDiskCard {
    pub name: String,
    pub health_pct: u8,
    pub status_label: String,
    pub temp_c: Option<u32>,
    pub wear_pct: Option<u8>,
    pub power_on_hours: Option<u64>,
    pub error_note: String,
}

#[allow(dead_code)]
pub fn compute_battery_health_pct(design_mwh: u64, full_mwh: u64) -> Option<u8> {
    if design_mwh == 0 || full_mwh == 0 {
        return None;
    }
    let pct = ((full_mwh as f64 / design_mwh as f64) * 100.0).round();
    Some(pct.clamp(1.0, 100.0) as u8)
}

/// Pure-Rust `smartctl -a -j` JSON parser (supports both NVMe & SATA drives, including USB-bridge / VMD passthrough).
pub fn parse_smartctl_json(raw_json: &str) -> Option<SmartDiskCard> {
    if !raw_json.trim_start().starts_with('{') {
        return None;
    }
    let name = json_get_str(raw_json, "model_name")
        .or_else(|| json_value_after(raw_json, "device").and_then(|d| json_get_str(d, "name")))?
        .trim()
        .to_string();
    let passed = json_value_after(raw_json, "smart_status")
        .and_then(|s| json_get_bool(s, "passed"))
        .unwrap_or(true);
    let temp_c = json_value_after(raw_json, "temperature")
        .and_then(|t| json_get_u64(t, "current"))
        .map(|t| t as u32);
    let power_on_hours =
        json_value_after(raw_json, "power_on_time").and_then(|p| json_get_u64(p, "hours"));
    let nvme_used = json_value_after(raw_json, "nvme_smart_health_information_log")
        .and_then(|n| json_get_u64(n, "percentage_used"))
        .map(|u| u.min(100) as u8);
    let media_errs = json_value_after(raw_json, "nvme_smart_health_information_log")
        .and_then(|n| json_get_u64(n, "media_errors"))
        .unwrap_or(0);

    let mut reallocated: u64 = 0;
    if let Some(mut cur) = json_value_after(raw_json, "ata_smart_attributes")
        .and_then(|a| json_value_after(a, "table"))
    {
        while let Some(pos) = cur.find("\"id\"") {
            let slice = &cur[pos..];
            let end = slice
                .find("\"flags\"")
                .or_else(|| slice.find("},"))
                .unwrap_or(slice.len());
            let obj = &slice[..end.min(slice.len())];
            let id = json_get_u64(obj, "id").unwrap_or(0);
            if id == 5 || id == 197 {
                if let Some(raw_sec) = json_value_after(slice, "raw") {
                    reallocated =
                        reallocated.saturating_add(json_get_u64(raw_sec, "value").unwrap_or(0));
                }
            }
            cur = &slice[4..];
        }
    }

    let mut health_pct = match nvme_used {
        Some(used) => 100u8.saturating_sub(used),
        None => 100,
    };
    let bad_total = media_errs.saturating_add(reallocated);
    if !passed {
        health_pct = health_pct.min(15);
    } else if bad_total > 0 {
        health_pct = health_pct.min(60);
    }
    let status_label = if !passed {
        "NGUY HIỂM (SMART FAIL)".to_string()
    } else if bad_total > 0 {
        format!("Cảnh báo ({bad_total} lỗi sector/media)")
    } else {
        "Tốt (SMART PASS)".to_string()
    };
    let error_note = if bad_total > 0 {
        format!("Media/Reallocated={bad_total}")
    } else {
        "0".to_string()
    };

    Some(SmartDiskCard {
        name,
        health_pct,
        status_label,
        temp_c,
        wear_pct: nvme_used,
        power_on_hours,
        error_note,
    })
}

pub fn parse_smart_cards(report: &str) -> Vec<SmartDiskCard> {
    if report.trim_start().starts_with('{') {
        if let Some(card) = parse_smartctl_json(report) {
            return vec![card];
        }
    }
    let mut cards = Vec::new();
    let lines: Vec<&str> = report
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        // Windows Get-PhysicalDisk format: "Model [512 GB · SSD · NVMe]" followed by "Suc khoe: ..."
        if line.contains('[')
            && line.contains(']')
            && i + 1 < lines.len()
            && lines[i + 1].starts_with("Suc khoe:")
        {
            let detail = lines[i + 1];
            let mut status_label = "Tốt".to_string();
            let mut health_pct: u8 = 100;
            let mut temp_c = None;
            let mut wear_pct = None;
            let mut power_on_hours = None;
            let mut error_note = "0".to_string();
            for part in detail.split('|').map(str::trim) {
                if let Some(v) = part.strip_prefix("Suc khoe:") {
                    let s = v.trim();
                    status_label = s.to_string();
                    if s.eq_ignore_ascii_case("Unhealthy") {
                        health_pct = 15;
                    } else if s.eq_ignore_ascii_case("Warning") {
                        health_pct = 55;
                    }
                } else if let Some(v) = part.strip_prefix("Nhiet do:") {
                    temp_c = v
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse::<u32>().ok());
                } else if let Some(v) = part.strip_prefix("Do mon:") {
                    if let Some(w) = v
                        .split('%')
                        .next()
                        .and_then(|n| n.trim().parse::<u8>().ok())
                    {
                        wear_pct = Some(w);
                        health_pct = health_pct.min(100u8.saturating_sub(w));
                    }
                } else if let Some(v) = part.strip_prefix("Gio chay:") {
                    power_on_hours = v
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse::<u64>().ok());
                } else if let Some(v) = part.strip_prefix("Loi:") {
                    error_note = v.trim().to_string();
                }
            }
            cards.push(SmartDiskCard {
                name: line.to_string(),
                health_pct,
                status_label,
                temp_c,
                wear_pct,
                power_on_hours,
                error_note,
            });
            i += 2;
            continue;
        }
        // Linux smartctl format: "=== /dev/nvme0n1 ==="
        if line.starts_with("=== /dev/") && line.ends_with(" ===") {
            let dev = line.trim_matches('=').trim().to_string();
            let mut health_pct: u8 = 100;
            let mut status_label = "PASSED".to_string();
            let mut temp_c = None;
            let mut wear_pct = None;
            let mut j = i + 1;
            while j < lines.len() && !lines[j].starts_with("=== /dev/") {
                let l = lines[j];
                let low = l.to_ascii_lowercase();
                if low.contains("failed") {
                    status_label = "FAILED".to_string();
                    health_pct = 10;
                } else if low.contains("temperature") {
                    temp_c = l
                        .split(|c: char| !c.is_ascii_digit())
                        .find(|s| !s.is_empty())
                        .and_then(|n| n.parse::<u32>().ok())
                        .filter(|&t| t > 10 && t < 120);
                } else if low.contains("percentage used") {
                    if let Some(w) = l
                        .split(|c: char| !c.is_ascii_digit())
                        .find(|s| !s.is_empty())
                        .and_then(|n| n.parse::<u8>().ok())
                    {
                        wear_pct = Some(w);
                        health_pct = health_pct.min(100u8.saturating_sub(w));
                    }
                }
                j += 1;
            }
            cards.push(SmartDiskCard {
                name: dev,
                health_pct,
                status_label,
                temp_c,
                wear_pct,
                power_on_hours: None,
                error_note: "SMART".to_string(),
            });
            i = j;
            continue;
        }
        i += 1;
    }
    cards
}

pub fn parse_nvidia_smi_csv(line: &str) -> Option<GpuTelemetry> {
    let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if parts.len() < 9 {
        return None;
    }
    let temp_c = parts[1].parse::<f32>().ok()?;
    Some(GpuTelemetry {
        available: true,
        name: parts[0].to_string(),
        temp_c,
        peak_temp_c: temp_c,
        load_pct: parts[2].parse().unwrap_or(0),
        power_w: parts[3].parse().unwrap_or(0.0),
        power_limit_w: parts[4].parse().unwrap_or(0.0),
        fan_pct: parts[5].parse().unwrap_or(0),
        vram_used_mb: parts[6].parse().unwrap_or(0),
        vram_total_mb: parts[7].parse().unwrap_or(0),
        clock_mhz: parts[8].parse().unwrap_or(0),
    })
}

#[derive(Default)]
struct SharedProDiag {
    scanning_main: bool,
    main_report: Arc<str>,
    installing_drivers: bool,
    driver_install_status: String,
    scanning_smart: bool,
    smart_report: Arc<str>,
    smart_cards: Vec<SmartDiskCard>,
    scanning_battery: bool,
    battery_report: Arc<str>,
    scanning_net: bool,
    net_report: Arc<str>,
    ping_samples: Vec<Option<f32>>,
    benching_cpu_ram: bool,
    bench_result: Option<CpuRamBenchResult>,
    bench_status: String,
    thermal: ThermalSample,
    gpu_telem: GpuTelemetry,
}

pub struct ProDiagState {
    // GPU Stress & Artifact test
    pub gpu_stress_active: bool,
    pub gpu_extreme_mode: bool,
    pub gpu_phase: f32,
    pub gpu_fps: f32,
    pub gpu_frame_ms: f32,
    pub gpu_start: Option<Instant>,
    last_frame: Instant,

    // PSU + Cooler Combined Load
    pub psu_combo_active: bool,
    pub psu_combo_start: Option<Instant>,
    last_thermal_poll: Instant,
    thermal_polling: Arc<AtomicBool>,

    // Repair-shop Screen Dead-Pixel & Keyboard Testers
    pub dead_pixel_color_idx: Option<usize>,
    pub kbd_test_active: bool,
    pub tested_keys: Vec<String>,
    pub ping_target: String,

    shared: Arc<Mutex<SharedProDiag>>,
}

impl Default for ProDiagState {
    fn default() -> Self {
        Self {
            gpu_stress_active: false,
            gpu_extreme_mode: false,
            gpu_phase: 0.0,
            gpu_fps: 0.0,
            gpu_frame_ms: 0.0,
            gpu_start: None,
            last_frame: Instant::now(),
            psu_combo_active: false,
            psu_combo_start: None,
            last_thermal_poll: Instant::now(),
            thermal_polling: Arc::new(AtomicBool::new(false)),
            dead_pixel_color_idx: None,
            kbd_test_active: false,
            tested_keys: Vec::new(),
            ping_target: "1.1.1.1".to_string(),
            shared: Arc::new(Mutex::new(SharedProDiag {
                main_report: Arc::from(
                    "Bấm 'Quét MAIN · Driver lỗi · TPM · USB · Camera/Mic' để kiểm tra toàn diện.",
                ),
                driver_install_status: "Bấm 'Tự cài Driver thiếu' để tự tải & cài driver chính chủ Microsoft Update + pnputil."
                    .to_string(),
                smart_report: Arc::from(
                    "Bấm 'Quét SMART SSD/HDD' để đọc nhiệt độ, % độ mòn và lỗi sector.",
                ),
                battery_report: Arc::from(
                    "Bấm 'Kiểm tra Pin Laptop' để đọc độ chai pin, chu kỳ sạc & dung lượng thiết kế.",
                ),
                net_report: Arc::from(
                    "Bấm 'Kiểm tra Mạng LAN/Wi-Fi' để đo tốc độ link, Ping, Jitter và mất gói.",
                ),
                bench_status: "Bấm 'Chấm điểm CPU & Băng thông RAM' (mất ~2 giây).".to_string(),
                thermal: ThermalSample {
                    current_c: None,
                    peak_c: 0.0,
                    note: "Chưa đọc cảm biến nhiệt độ.".to_string(),
                },
                ..Default::default()
            })),
        }
    }
}

impl ProDiagState {
    #[cfg(test)]
    pub fn seed_test_ui_data(&self) {
        {
            let mut g = lock_mut(&self.shared);
            g.smart_cards = vec![
                SmartDiskCard {
                    name: "Samsung 980 PRO [1000 GB]".into(),
                    health_pct: 96,
                    status_label: "Healthy".into(),
                    temp_c: Some(41),
                    wear_pct: Some(4),
                    power_on_hours: Some(1200),
                    error_note: "0".into(),
                },
                SmartDiskCard {
                    name: "Old HDD [500 GB]".into(),
                    health_pct: 42,
                    status_label: "Unhealthy".into(),
                    temp_c: Some(63),
                    wear_pct: Some(58),
                    power_on_hours: Some(22000),
                    error_note: "14".into(),
                },
            ];
            g.gpu_telem = GpuTelemetry {
                available: true,
                name: "NVIDIA RTX 4070".into(),
                temp_c: 66.0,
                peak_temp_c: 71.0,
                load_pct: 98,
                power_w: 195.0,
                power_limit_w: 200.0,
                fan_pct: 60,
                vram_used_mb: 4096,
                vram_total_mb: 12288,
                clock_mhz: 2610,
            };
        }
    }

    pub fn tick_gpu_frame(&mut self) {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_frame)
            .as_secs_f32()
            .max(0.0001);
        self.last_frame = now;
        let inst_fps = 1.0 / dt;
        self.gpu_fps = if self.gpu_fps == 0.0 {
            inst_fps
        } else {
            self.gpu_fps * 0.85 + inst_fps * 0.15
        };
        self.gpu_frame_ms = dt * 1000.0;
        self.gpu_phase = (self.gpu_phase + dt * 2.2) % (std::f32::consts::TAU * 100.0);
    }

    pub fn toggle_gpu_stress(&mut self) {
        self.gpu_stress_active = !self.gpu_stress_active;
        if self.gpu_stress_active {
            self.gpu_start = Some(Instant::now());
            self.last_frame = Instant::now();
        } else {
            self.gpu_start = None;
        }
    }

    pub fn gpu_elapsed_secs(&self) -> u64 {
        self.gpu_start.map(|t| t.elapsed().as_secs()).unwrap_or(0)
    }

    pub fn psu_elapsed_secs(&self) -> u64 {
        self.psu_combo_start
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0)
    }

    pub fn poll_thermal_if_due(&mut self) {
        if self.last_thermal_poll.elapsed().as_secs() < 2 {
            return;
        }
        // Prevent overlapping PowerShell/nvidia-smi threads if WMI hangs
        if self
            .thermal_polling
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        self.last_thermal_poll = Instant::now();
        let shared = Arc::clone(&self.shared);
        let busy_flag = Arc::clone(&self.thermal_polling);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let reading = read_system_temp_celsius();
            let gpu = query_nvidia_smi();
            {
                let mut g = lock_mut(&shared);
                if let Some(c) = reading {
                    g.thermal.current_c = Some(c);
                    if c > g.thermal.peak_c {
                        g.thermal.peak_c = c;
                    }
                    g.thermal.note = if c >= 90.0 {
                        format!(
                            "CẢNH BÁO NÓNG: {:.1}°C (Đỉnh {:.1}°C) – kiểm tra tản nhiệt / keo!",
                            c, g.thermal.peak_c
                        )
                    } else if c >= 80.0 {
                        format!(
                            "Nhiệt độ cao: {:.1}°C (Đỉnh {:.1}°C) – theo dõi thêm",
                            c, g.thermal.peak_c
                        )
                    } else {
                        format!("Ổn định: {:.1}°C (Đỉnh {:.1}°C)", c, g.thermal.peak_c)
                    };
                } else {
                    g.thermal.note =
                        "Cảm biến ACPI CPU không trả số liệu (bình thường trên mainboard desktop)."
                            .to_string();
                }
                if let Some(mut gt) = gpu {
                    let prev_peak = g.gpu_telem.peak_temp_c;
                    gt.peak_temp_c = prev_peak.max(gt.temp_c);
                    g.gpu_telem = gt;
                }
            }
            busy_flag.store(false, Ordering::SeqCst);
        }));
    }

    pub fn gpu_telemetry(&self) -> GpuTelemetry {
        self.shared
            .lock()
            .map(|g| g.gpu_telem.clone())
            .unwrap_or_default()
    }

    pub fn thermal_snapshot(&self) -> ThermalSample {
        self.shared
            .lock()
            .map(|g| g.thermal.clone())
            .unwrap_or_default()
    }

    pub fn is_scanning_main(&self) -> bool {
        lock_mut(&self.shared).scanning_main
    }
    pub fn main_report(&self) -> Arc<str> {
        self.shared
            .lock()
            .map(|g| Arc::clone(&g.main_report))
            .unwrap_or_default()
    }

    pub fn is_scanning_smart(&self) -> bool {
        lock_mut(&self.shared).scanning_smart
    }
    pub fn smart_report(&self) -> Arc<str> {
        self.shared
            .lock()
            .map(|g| Arc::clone(&g.smart_report))
            .unwrap_or_default()
    }

    pub fn smart_cards(&self) -> Vec<SmartDiskCard> {
        self.shared
            .lock()
            .map(|g| g.smart_cards.clone())
            .unwrap_or_default()
    }

    pub fn is_scanning_battery(&self) -> bool {
        lock_mut(&self.shared).scanning_battery
    }

    pub fn battery_report(&self) -> Arc<str> {
        self.shared
            .lock()
            .map(|g| Arc::clone(&g.battery_report))
            .unwrap_or_default()
    }

    pub fn start_battery_scan(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.scanning_battery {
                return;
            }
            g.scanning_battery = true;
            g.battery_report =
                Arc::from("Đang đọc thông số Pin Laptop (Design vs Full Charge & Cycle Count)...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let report = query_battery_health();
            {
                let mut g = lock_mut(&shared);
                g.scanning_battery = false;
                g.battery_report = Arc::from(report);
            }
        }));
    }

    pub fn is_scanning_net(&self) -> bool {
        lock_mut(&self.shared).scanning_net
    }
    pub fn net_report(&self) -> Arc<str> {
        self.shared
            .lock()
            .map(|g| Arc::clone(&g.net_report))
            .unwrap_or_default()
    }

    pub fn ping_samples(&self) -> Vec<Option<f32>> {
        self.shared
            .lock()
            .map(|g| g.ping_samples.clone())
            .unwrap_or_default()
    }

    /// Pure-Rust live ping latency sweep (inspired by `gping`): collects 12 samples for real-time sparkline.
    pub fn start_gping_sweep_async(&self) {
        let host = self.ping_target.trim().to_string();
        let target = if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        {
            "1.1.1.1".to_string()
        } else {
            host
        };
        {
            let mut g = lock_mut(&self.shared);
            if g.scanning_net {
                return;
            }
            g.scanning_net = true;
            g.ping_samples.clear();
            g.net_report = Arc::from(format!("Đang vẽ biểu đồ Ping (Rust gping) tới {target}..."));
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let mut ok_ms: Vec<f32> = Vec::new();
            let count = if cfg!(test) { 2 } else { 12 };
            for i in 0..count {
                let mut cmd = crate::modules::platform::silent_cmd("ping");
                if cfg!(target_os = "windows") {
                    cmd.args(["-n", "1", "-w", "1000", &target]);
                } else {
                    cmd.args(["-c", "1", "-W", "1", &target]);
                }
                let sample = crate::modules::platform::run_cmd_with_timeout(
                    cmd,
                    std::time::Duration::from_secs(2),
                )
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| parse_ping_latency_ms(&String::from_utf8_lossy(&o.stdout)));
                if let Some(ms) = sample {
                    ok_ms.push(ms);
                }
                {
                    let mut g = lock_mut(&shared);
                    g.ping_samples.push(sample);
                    if g.ping_samples.len() > 40 {
                        g.ping_samples.remove(0);
                    }
                }
                if !cfg!(test) && i + 1 < count {
                    thread::sleep(std::time::Duration::from_millis(250));
                }
            }
            let loss_pct = ((count - ok_ms.len()) as f32 / count as f32) * 100.0;
            let summary = if ok_ms.is_empty() {
                format!("Ping {target}: MẤT 100% GÓI (0/{count} phản hồi).")
            } else {
                let min = ok_ms.iter().copied().fold(f32::INFINITY, f32::min);
                let max = ok_ms.iter().copied().fold(0.0f32, f32::max);
                let avg = ok_ms.iter().sum::<f32>() / ok_ms.len() as f32;
                format!(
                    "Ping {target} ({count} gói): Min {min:.1} ms · Avg {avg:.1} ms · Max {max:.1} ms · Mất gói {loss_pct:.0}%"
                )
            };
            let mut g = lock_mut(&shared);
            g.scanning_net = false;
            g.net_report = Arc::from(summary);
        }));
    }

    pub fn is_benching_cpu_ram(&self) -> bool {
        self.shared
            .lock()
            .map(|g| g.benching_cpu_ram)
            .unwrap_or(false)
    }
    pub fn bench_status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.bench_status.clone())
            .unwrap_or_default()
    }
    pub fn bench_result(&self) -> Option<CpuRamBenchResult> {
        self.shared.lock().ok().and_then(|g| g.bench_result.clone())
    }

    pub fn is_installing_drivers(&self) -> bool {
        self.shared
            .lock()
            .map(|g| g.installing_drivers)
            .unwrap_or(false)
    }
    pub fn driver_install_status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.driver_install_status.clone())
            .unwrap_or_default()
    }

    pub fn start_auto_install_drivers(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.installing_drivers {
                return;
            }
            g.installing_drivers = true;
            g.driver_install_status =
                "Đang quét PnP & tải toàn bộ driver thiếu từ Microsoft Update Catalog..."
                    .to_string();
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = run_auto_install_missing_drivers();
            {
                let mut g = lock_mut(&shared);
                g.installing_drivers = false;
                g.driver_install_status = msg;
            }
        }));
    }

    pub fn start_main_driver_scan(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.scanning_main {
                return;
            }
            g.scanning_main = true;
            g.main_report = Arc::from(
                "Đang quét Mainboard · TPM · Secure Boot · Lỗi Driver (Code 43/28) · USB · Camera/Mic...",
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let txt = query_main_and_drivers();
            {
                let mut g = lock_mut(&shared);
                g.scanning_main = false;
                g.main_report = Arc::from(txt);
            }
        }));
    }

    pub fn start_smart_scan(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.scanning_smart {
                return;
            }
            g.scanning_smart = true;
            g.smart_report = Arc::from(
                "Đang đọc bộ đếm SMART (Nhiệt độ · % Độ mòn · Giờ chạy · Lỗi đọc/ghi)...",
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let txt = query_ssd_smart();
            let cards = parse_smart_cards(&txt);
            {
                let mut g = lock_mut(&shared);
                g.scanning_smart = false;
                g.smart_cards = cards;
                g.smart_report = Arc::from(txt);
            }
        }));
    }

    pub fn start_network_test(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.scanning_net {
                return;
            }
            g.scanning_net = true;
            g.net_report = Arc::from(
                "Đang kiểm tra Card mạng (LAN/Wi-Fi Link Speed) & Ping 5 gói tới 1.1.1.1...",
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let txt = query_network_diag();
            {
                let mut g = lock_mut(&shared);
                g.scanning_net = false;
                g.net_report = Arc::from(txt);
            }
        }));
    }

    pub fn start_cpu_ram_bench(&self, threads: usize) {
        {
            let mut g = lock_mut(&self.shared);
            if g.benching_cpu_ram {
                return;
            }
            g.benching_cpu_ram = true;
            g.bench_status =
                "Đang chấm điểm CPU (Đơn nhân + Đa nhân) & đo băng thông RAM...".to_string();
        }
        let shared = Arc::clone(&self.shared);
        let n_threads = threads.max(1);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = run_cpu_ram_benchmark(n_threads);
            {
                let mut g = lock_mut(&shared);
                g.benching_cpu_ram = false;
                g.bench_status = format!(
                    "HOÀN TẤT — CPU Đơn nhân: {} · Đa nhân ({} luồng): {} · Băng thông RAM: {:.1} GB/s · Độ trễ RAM: {:.1} ns",
                    res.single_core_score,
                    res.threads_used,
                    res.multi_core_score,
                    res.ram_bandwidth_gb_s,
                    res.ram_latency_ns
                );
                g.bench_result = Some(res);
            }
        }));
    }
}

/// Pure-Rust cross-platform `ping` latency parser (`time=12.4 ms`, `time=12ms`, `time<1ms`).
pub fn parse_ping_latency_ms(output: &str) -> Option<f32> {
    let low = output.to_ascii_lowercase();
    for needle in ["time=", "time<", "zeit=", "temps="] {
        if let Some(pos) = low.find(needle) {
            let rest = &low[pos + needle.len()..];
            let num: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(v) = num.parse::<f32>() {
                return Some(if needle == "time<" { v.min(0.5) } else { v });
            }
        }
    }
    None
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod gping_tests {
    use super::*;

    #[test]
    fn parse_ping_latency_handles_windows_unix_and_sub_ms() {
        assert_eq!(
            parse_ping_latency_ms("Reply from 1.1.1.1: bytes=32 time=14ms TTL=56"),
            Some(14.0)
        );
        assert_eq!(
            parse_ping_latency_ms("64 bytes from 1.1.1.1: icmp_seq=1 ttl=56 time=8.42 ms"),
            Some(8.42)
        );
        assert_eq!(
            parse_ping_latency_ms("Reply from 127.0.0.1: bytes=32 time<1ms TTL=128"),
            Some(0.5)
        );
        assert_eq!(parse_ping_latency_ms("Request timed out."), None);
    }
}
