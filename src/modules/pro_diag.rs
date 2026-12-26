use crate::modules::platform::{lock_mut, run_cmd_with_timeout, silent_cmd};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuRamBenchResult {
    pub single_core_score: u64,
    pub multi_core_score: u64,
    pub ram_bandwidth_gb_s: f64,
    #[serde(default)]
    pub ram_latency_ns: f64,
    pub threads_used: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ThermalSample {
    pub current_c: Option<f32>,
    pub peak_c: f32,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

pub fn parse_smart_cards(report: &str) -> Vec<SmartDiskCard> {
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
        thread::spawn(move || {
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
        });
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
        thread::spawn(move || {
            let report = query_battery_health();
            {
                let mut g = lock_mut(&shared);
                g.scanning_battery = false;
                g.battery_report = Arc::from(report);
            }
        });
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
        thread::spawn(move || {
            let msg = run_auto_install_missing_drivers();
            {
                let mut g = lock_mut(&shared);
                g.installing_drivers = false;
                g.driver_install_status = msg;
            }
        });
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
        thread::spawn(move || {
            let txt = query_main_and_drivers();
            {
                let mut g = lock_mut(&shared);
                g.scanning_main = false;
                g.main_report = Arc::from(txt);
            }
        });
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
        thread::spawn(move || {
            let txt = query_ssd_smart();
            let cards = parse_smart_cards(&txt);
            {
                let mut g = lock_mut(&shared);
                g.scanning_smart = false;
                g.smart_cards = cards;
                g.smart_report = Arc::from(txt);
            }
        });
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
        thread::spawn(move || {
            let txt = query_network_diag();
            {
                let mut g = lock_mut(&shared);
                g.scanning_net = false;
                g.net_report = Arc::from(txt);
            }
        });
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
        thread::spawn(move || {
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
        });
    }
}

fn cpu_math_kernel(iters: u64) -> u64 {
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut acc: u64 = 0;
    for i in 0..iters {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        acc = acc.wrapping_add(x.wrapping_mul(i | 1));
    }
    acc
}

pub fn run_cpu_ram_benchmark(threads: usize) -> CpuRamBenchResult {
    let t_count = threads.max(1);
    let single_iters: u64 = 30_000_000;

    // 1) Single-core score
    let t0 = Instant::now();
    let s_chk = cpu_math_kernel(single_iters);
    let s_sec = t0.elapsed().as_secs_f64().max(0.001);
    std::hint::black_box(s_chk);
    let single_score = ((single_iters as f64 / s_sec) / 100_000.0).round() as u64;

    // 2) Multi-core score
    let t1 = Instant::now();
    let mut handles = Vec::with_capacity(t_count);
    for _ in 0..t_count {
        handles.push(thread::spawn(move || cpu_math_kernel(single_iters)));
    }
    let mut total_chk = 0u64;
    for h in handles {
        total_chk = total_chk.wrapping_add(h.join().unwrap_or(0));
    }
    std::hint::black_box(total_chk);
    let m_sec = t1.elapsed().as_secs_f64().max(0.001);
    let multi_score = (((single_iters as f64 * t_count as f64) / m_sec) / 100_000.0).round() as u64;

    // 3) OOM-safe multi-thread RAM bandwidth with pre-fault warm-up (avoids panic=abort on low-RAM WinPE)
    let ram_threads = t_count.clamp(1, 4);
    let per_thread_bytes = 32 * 1024 * 1024;
    let passes = 6usize;
    let mut ram_handles = Vec::with_capacity(ram_threads);
    for _ in 0..ram_threads {
        ram_handles.push(thread::spawn(move || -> (f64, usize) {
            run_ram_bench_worker(per_thread_bytes, passes)
        }));
    }
    let mut max_thread_sec = 0.001_f64;
    let mut total_bytes_moved = 0usize;
    for h in ram_handles {
        let (s, sz) = h.join().unwrap_or((0.001, 0));
        max_thread_sec = max_thread_sec.max(s);
        total_bytes_moved = total_bytes_moved.saturating_add(sz * 2 * passes);
    }
    let total_gb = (total_bytes_moved as f64) / (1024.0 * 1024.0 * 1024.0);
    let ram_bw = total_gb / max_thread_sec.max(0.001);

    // 4) Random pointer-chasing RAM latency (16 MB buffer > typical L2/L3 cache to measure true DRAM ns)
    let ram_latency_ns = measure_ram_latency_ns();

    CpuRamBenchResult {
        single_core_score: single_score,
        multi_core_score: multi_score,
        ram_bandwidth_gb_s: ram_bw,
        ram_latency_ns,
        threads_used: t_count,
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn alloc_ram_bench_pair(per_thread_bytes: usize) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut sz = per_thread_bytes;
    let mut src: Vec<u8> = Vec::new();
    let mut dst: Vec<u8> = Vec::new();
    while sz >= 4 * 1024 * 1024 {
        if src.try_reserve_exact(sz).is_ok() && dst.try_reserve_exact(sz).is_ok() {
            src.resize(sz, 0xA5u8);
            dst.resize(sz, 0x5Au8);
            return Some((src, dst));
        }
        src.clear();
        dst.clear();
        sz /= 2;
    }
    None
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn alloc_latency_buf(len: usize) -> Option<Vec<u32>> {
    let mut buf: Vec<u32> = Vec::new();
    if buf.try_reserve_exact(len).is_err() {
        return None;
    }
    buf.resize(len, 0);
    Some(buf)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_ram_bench_worker(per_thread_bytes: usize, passes: usize) -> (f64, usize) {
    let Some((src, mut dst)) = alloc_ram_bench_pair(per_thread_bytes) else {
        return (0.001, 0);
    };
    // Warm-up pass to fault all physical pages before measuring
    dst.copy_from_slice(&src);
    std::hint::black_box(dst[0]);
    let t_local = Instant::now();
    for _ in 0..passes {
        dst.copy_from_slice(&src);
        std::hint::black_box(dst[0]);
    }
    (t_local.elapsed().as_secs_f64(), src.len())
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn measure_ram_latency_ns() -> f64 {
    // 262_144 cache-line strides (64 bytes each) = 16 MB working set
    const SLOTS: usize = 262_144;
    const STRIDE: usize = 16; // 16 * u32 = 64 bytes
    let Some(mut buf) = alloc_latency_buf(SLOTS * STRIDE) else {
        return 0.0;
    };
    // Build a single full-period Sattolo random cycle across cache lines
    let mut perm: Vec<usize> = (0..SLOTS).collect();
    let mut rng: u64 = 0xD1B5_4A32_D192_ED03;
    for i in (1..SLOTS).rev() {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let j = (rng as usize) % i;
        perm.swap(i, j);
    }
    for i in 0..SLOTS {
        let next = perm[(i + 1) % SLOTS];
        buf[perm[i] * STRIDE] = (next * STRIDE) as u32;
    }
    let hops = 500_000usize;
    let mut cur = 0usize;
    let t0 = Instant::now();
    for _ in 0..hops {
        cur = buf[cur] as usize;
    }
    let elapsed_ns = t0.elapsed().as_nanos() as f64;
    std::hint::black_box(cur);
    elapsed_ns / (hops as f64)
}

fn read_system_temp_celsius() -> Option<f32> {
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

fn query_nvidia_smi() -> Option<GpuTelemetry> {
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

fn run_auto_install_missing_drivers() -> String {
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

fn query_main_and_drivers() -> String {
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

fn query_ssd_smart() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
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

fn query_network_diag() -> String {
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

fn query_battery_health() -> String {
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

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn cpu_ram_benchmark_returns_positive_scores_and_bandwidth() {
        let res = run_cpu_ram_benchmark(2);
        assert!(res.single_core_score > 0);
        assert!(res.multi_core_score > 0);
        assert!(res.ram_bandwidth_gb_s > 0.1);
        assert_eq!(res.threads_used, 2);
    }

    #[test]
    fn gpu_stress_toggle_tracks_state_cleanly() {
        let mut st = ProDiagState::default();
        assert!(!st.gpu_stress_active);
        st.toggle_gpu_stress();
        assert!(st.gpu_stress_active);
        st.tick_gpu_frame();
        assert!(st.gpu_fps > 0.0);
        st.toggle_gpu_stress();
        assert!(!st.gpu_stress_active);
    }

    #[test]
    fn nvidia_smi_csv_parses_temp_watt_fan_vram() {
        let csv = "NVIDIA GeForce RTX 4070, 68, 99, 198.50, 200.00, 62, 4120, 12288, 2610";
        let g = parse_nvidia_smi_csv(csv).expect("parsed");
        assert!(g.available);
        assert_eq!(g.load_pct, 99);
        assert!((g.temp_c - 68.0).abs() < 0.01);
        assert!((g.power_w - 198.5).abs() < 0.01);
        assert_eq!(g.fan_pct, 62);
        assert_eq!(g.vram_used_mb, 4120);
        assert_eq!(g.clock_mhz, 2610);
    }

    #[test]
    fn smart_card_parser_extracts_health_temp_wear_and_hours() {
        let sample = "Samsung SSD 980 PRO 1TB [932 GB · SSD · NVMe]\n   Suc khoe: Healthy | Nhiet do: 41 C | Do mon: 6% da mon | Gio chay: 1420 gio | Loi: Doc=0 / Ghi=0";
        let cards = parse_smart_cards(sample);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].health_pct, 94);
        assert_eq!(cards[0].temp_c, Some(41));
        assert_eq!(cards[0].wear_pct, Some(6));
        assert_eq!(cards[0].power_on_hours, Some(1420));
    }

    #[test]
    fn battery_health_pct_calculates_and_clamps_safely() {
        assert_eq!(compute_battery_health_pct(50000, 42500), Some(85));
        assert_eq!(compute_battery_health_pct(50000, 52000), Some(100));
        assert_eq!(compute_battery_health_pct(0, 40000), None);
    }

    #[test]
    fn smart_card_parser_handles_warning_unhealthy_and_linux_smartctl() {
        let win_warn = "Old HDD [1000 GB · HDD · SATA]\n   Suc khoe: Warning | Nhiet do: 55 C | Do mon: N/A | Gio chay: 9000 gio | Loi: Doc=12 / Ghi=0\nBad SSD [256 GB · SSD · NVMe]\n   Suc khoe: Unhealthy | Nhiet do: 68 C | Do mon: 95% da mon | Gio chay: 25000 gio | Loi: Doc=50 / Ghi=10";
        let c1 = parse_smart_cards(win_warn);
        assert_eq!(c1.len(), 2);
        assert_eq!(c1[0].health_pct, 55);
        assert_eq!(c1[1].health_pct, 5);

        let linux_out = "=== /dev/nvme0n1 ===\nSMART overall-health self-assessment test result: PASSED\nTemperature: 39 Celsius\nPercentage Used: 4%\n=== /dev/sda ===\nSMART overall-health self-assessment test result: FAILED\n";
        let c2 = parse_smart_cards(linux_out);
        assert_eq!(c2.len(), 2);
        assert_eq!(c2[0].health_pct, 96);
        assert_eq!(c2[0].temp_c, Some(39));
        assert_eq!(c2[1].health_pct, 10);
        assert_eq!(c2[1].status_label, "FAILED");
    }

    #[test]
    fn mocked_pro_diag_probes_execute_without_real_hardware_calls() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        set_test_cmd_mock(|prog, _args| {
            Ok(make_mock_output(
                true,
                &format!("SMART Status: Verified (MOCK-DIAG:{prog})\nModel: MOCK-DIAG:{prog}\nSamsung NVMe [500 GB · SSD · NVMe]\n   Suc khoe: Healthy | Nhiet do: 40 C | Do mon: 2% da mon | Gio chay: 500 gio | Loi: 0"),
                "",
            ))
        });
        assert!(query_ssd_smart().contains("MOCK-DIAG"));
        assert!(query_battery_health().contains("MOCK-DIAG"));
        assert!(query_main_and_drivers().contains("MOCK-DIAG"));
        assert!(!run_auto_install_missing_drivers().is_empty());
        assert!(!query_network_diag().is_empty());

        // Mock thermal + nvidia-smi probes
        set_test_cmd_mock(|prog, _| {
            if prog.contains("nvidia-smi") {
                Ok(make_mock_output(
                    true,
                    "RTX 4080, 62, 95, 250.0, 320.0, 55, 6000, 16384, 2550\n",
                    "",
                ))
            } else {
                Ok(make_mock_output(true, "48.5\n", ""))
            }
        });
        let _ = read_system_temp_celsius();
        assert!(query_nvidia_smi().is_some());

        let mut pd = ProDiagState {
            psu_combo_active: true,
            psu_combo_start: Some(Instant::now()),
            ..Default::default()
        };
        assert_eq!(pd.psu_elapsed_secs(), 0);
        pd.toggle_gpu_stress();
        assert_eq!(pd.gpu_elapsed_secs(), 0);
        pd.start_cpu_ram_bench(2);
        for _ in 0..100 {
            if !pd.is_benching_cpu_ram() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(pd.bench_result().is_some());

        // Exercise ALL async scan & driver install dispatchers cleanly with mock
        pd.start_auto_install_drivers();
        pd.start_main_driver_scan();
        pd.start_smart_scan();
        pd.start_battery_scan();
        pd.start_network_test();
        pd.last_thermal_poll = Instant::now() - Duration::from_secs(10);
        pd.poll_thermal_if_due();
        for _ in 0..80 {
            if !pd.is_installing_drivers()
                && !pd.is_scanning_main()
                && !pd.is_scanning_smart()
                && !pd.is_scanning_battery()
                && !pd.is_scanning_net()
            {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(!pd.driver_install_status().is_empty());
        assert!(!pd.main_report().is_empty());
        assert!(!pd.smart_report().is_empty());
        assert!(!pd.battery_report().is_empty());
        assert!(!pd.net_report().is_empty());

        // Exercise warm (>=75C), hot (>=90C), lower-than-peak, missing ACPI temp, and no-GPU
        for (temp_str, gpu_ok) in [("90.0\n", true), ("82.0\n", false), ("\n", false)] {
            set_test_cmd_mock(move |prog, _| {
                if prog.contains("nvidia-smi") {
                    if gpu_ok {
                        Ok(make_mock_output(
                            true,
                            "RTX, 72, 99, 200, 250, 60, 4000, 8000, 2100\n",
                            "",
                        ))
                    } else {
                        Ok(make_mock_output(false, "", "no gpu"))
                    }
                } else {
                    Ok(make_mock_output(true, temp_str, ""))
                }
            });
            pd.last_thermal_poll = Instant::now() - Duration::from_secs(10);
            pd.poll_thermal_if_due();
            for _ in 0..40 {
                if !pd.thermal_polling.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
        }
        // Out-of-range ACPI temp & bad nvidia-smi CSV
        set_test_cmd_mock(|prog, _| {
            if prog.contains("nvidia-smi") {
                Ok(make_mock_output(true, "bad_csv\n", ""))
            } else {
                Ok(make_mock_output(true, "999.0\n", ""))
            }
        });
        #[cfg(target_os = "windows")]
        assert!(read_system_temp_celsius().is_none());
        #[cfg(not(target_os = "windows"))]
        let _ = read_system_temp_celsius();
        assert!(query_nvidia_smi().is_none());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "fail")));
        assert!(query_nvidia_smi().is_none());
        // Busy guards
        pd.thermal_polling.store(true, Ordering::SeqCst);
        {
            let mut g = lock_mut(&pd.shared);
            g.installing_drivers = true;
            g.scanning_main = true;
            g.scanning_smart = true;
            g.scanning_battery = true;
            g.scanning_net = true;
            g.benching_cpu_ram = true;
        }
        pd.last_thermal_poll = Instant::now() - Duration::from_secs(10);
        pd.poll_thermal_if_due();
        pd.start_auto_install_drivers();
        pd.start_main_driver_scan();
        pd.start_smart_scan();
        pd.start_battery_scan();
        pd.start_network_test();
        pd.start_cpu_ram_bench(2);
        assert!(parse_nvidia_smi_csv("short,csv").is_none());
        let _ = parse_smart_cards("Random line\nDisk A [500 GB]\n   Suc khoe: Healthy | Nhiet do: N/A | Do mon: N/A | Gio chay: N/A | Extra: 1\n=== /dev/nvme0 ===\nTemperature: bad\nPercentage Used: bad\n");

        // Empty-stdout & Err paths for all probe functions
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
        #[cfg(target_os = "windows")]
        assert!(read_system_temp_celsius().is_none());
        #[cfg(not(target_os = "windows"))]
        let _ = read_system_temp_celsius();
        assert!(query_nvidia_smi().is_none());
        assert!(!run_auto_install_missing_drivers().is_empty());
        assert!(!query_battery_health().is_empty());
        set_test_cmd_mock(|_, _| Err("mock probe err".into()));
        #[cfg(target_os = "windows")]
        assert!(read_system_temp_celsius().is_none());
        #[cfg(not(target_os = "windows"))]
        let _ = read_system_temp_celsius();
        assert!(query_nvidia_smi().is_none());
        #[cfg(target_os = "windows")]
        assert!(run_auto_install_missing_drivers().contains("Lỗi"));
        #[cfg(not(target_os = "windows"))]
        assert!(!run_auto_install_missing_drivers().is_empty());
        assert!(query_main_and_drivers().contains("Lỗi"));
        assert!(query_ssd_smart().contains("Lỗi"));
        assert!(query_network_diag().contains("Lỗi"));
        assert!(query_battery_health().contains("Lỗi"));

        clear_test_cmd_mock();
    }
}
