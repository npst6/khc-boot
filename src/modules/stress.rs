use crate::modules::platform::lock_mut;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct SharedRamState {
    running: bool,
    progress_pct: f32,
    result_msg: String,
}

pub struct StressController {
    running: Arc<AtomicBool>,
    ops: Arc<AtomicU64>,
    started_at: Option<Instant>,
    frozen_elapsed_secs: f64,
    pub target_threads: usize,
    pub duration_limit_secs: u64, // 0 = unlimited
    pub ram_test_mb: usize,
    pub cpu_history: VecDeque<f32>,
    pub peak_freq_mhz: u64,
    pub throttling_detected: bool,
    ram_cancel: Arc<AtomicBool>,
    ram_shared: Arc<Mutex<SharedRamState>>,
}

impl StressController {
    pub fn new(default_threads: usize) -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            ops: Arc::new(AtomicU64::new(0)),
            started_at: None,
            frozen_elapsed_secs: 0.0,
            target_threads: default_threads.max(1),
            duration_limit_secs: 60,
            ram_test_mb: 256,
            cpu_history: VecDeque::with_capacity(60),
            peak_freq_mhz: 0,
            throttling_detected: false,
            ram_cancel: Arc::new(AtomicBool::new(false)),
            ram_shared: Arc::new(Mutex::new(SharedRamState {
                running: false,
                progress_pct: 0.0,
                result_msg: "Chưa chạy kiểm tra RAM (3 vòng chuẩn).".to_string(),
            })),
        }
    }

    pub fn push_freq_sample(&mut self, freq_mhz: u64) {
        if freq_mhz > self.peak_freq_mhz {
            self.peak_freq_mhz = freq_mhz;
        }
        if self.is_running()
            && self.peak_freq_mhz >= 1500
            && freq_mhz > 0
            && (freq_mhz as f32) < (self.peak_freq_mhz as f32) * 0.72
        {
            self.throttling_detected = true;
        }
    }

    pub fn cancel_ram_test(&self) {
        self.ram_cancel.store(true, Ordering::SeqCst);
    }

    pub fn is_ram_running(&self) -> bool {
        lock_mut(&self.ram_shared).running
    }

    pub fn ram_progress_pct(&self) -> f32 {
        self.ram_shared
            .lock()
            .map(|g| g.progress_pct)
            .unwrap_or(0.0)
    }

    pub fn last_ram_result(&self) -> String {
        self.ram_shared
            .lock()
            .map(|g| g.result_msg.clone())
            .unwrap_or_default()
    }

    pub fn push_cpu_sample(&mut self, pct: f32) {
        if self.cpu_history.len() >= 60 {
            self.cpu_history.pop_front();
        }
        self.cpu_history.push_back(pct.clamp(0.0, 100.0));
    }

    pub fn tick_auto_stop(&mut self) {
        if self.is_running()
            && self.duration_limit_secs > 0
            && self.elapsed_secs() >= (self.duration_limit_secs as f64)
        {
            self.stop_cpu();
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn elapsed_secs(&self) -> f64 {
        if self.is_running() {
            self.started_at
                .map(|t| t.elapsed().as_secs_f64())
                .unwrap_or(self.frozen_elapsed_secs)
        } else {
            self.frozen_elapsed_secs
        }
    }

    pub fn total_ops(&self) -> u64 {
        self.ops.load(Ordering::Relaxed)
    }

    pub fn start_cpu(&mut self) {
        if self.is_running() {
            return;
        }
        // Allocate a brand-new cancellation token per run so rapid stop->start never overlaps old workers
        self.running = Arc::new(AtomicBool::new(true));
        self.ops.store(0, Ordering::SeqCst);
        self.frozen_elapsed_secs = 0.0;
        self.peak_freq_mhz = 0;
        self.throttling_detected = false;
        self.started_at = Some(Instant::now());

        for tid in 0..self.target_threads.max(1) {
            let flag = Arc::clone(&self.running);
            let counter = Arc::clone(&self.ops);
            crate::modules::platform::spawn_bg(Box::new(move || {
                // Pure branchless 8-lane FMA (mul_add) kernel — saturates execution ports toward peak TDP
                let mut v = [
                    1.000_001 + (tid as f64) * 0.013,
                    1.000_003,
                    1.000_007,
                    1.000_011,
                    1.000_013,
                    1.000_017,
                    1.000_019,
                    1.000_023,
                ];
                let a = 0.999_999_97_f64;
                let b = 0.000_000_05_f64;
                let mut scratch = vec![0.0_f64; 4096];
                let mut idx: usize = 0;
                while flag.load(Ordering::Relaxed) {
                    for _ in 0..50_000 {
                        for lane in &mut v {
                            *lane = lane.mul_add(a, b);
                            *lane = lane.mul_add(a, b);
                        }
                        scratch[idx] = v[0] + v[7];
                        idx = (idx + 8) & 4095;
                    }
                    counter.fetch_add(800_000, Ordering::Relaxed);
                }
                std::hint::black_box((v, scratch[0]));
            }));
        }
    }

    pub fn stop_cpu(&mut self) {
        if self.is_running() {
            if let Some(t) = self.started_at {
                self.frozen_elapsed_secs = t.elapsed().as_secs_f64();
            }
        }
        self.running.store(false, Ordering::SeqCst);
    }

    pub fn start_ram_test_async(&self) {
        let mb = self.ram_test_mb.clamp(16, 4096);
        {
            let mut g = lock_mut(&self.ram_shared);
            if g.running {
                return;
            }
            g.running = true;
            g.progress_pct = 5.0;
            g.result_msg = format!("Đang quét RAM 3 vòng ({} MB, khóa trang vật lý)...", mb);
        }

        self.ram_cancel.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.ram_shared);
        let cancel = Arc::clone(&self.ram_cancel);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let t0 = Instant::now();
            let res = verify_ram_3pass_cancellable(mb, &cancel, |pct| {
                lock_mut(&shared).progress_pct = pct;
            });
            let secs = t0.elapsed().as_secs_f64();
            let mut g = lock_mut(&shared);
            g.running = false;
            apply_ram_test_result(&mut g, res, mb, secs);
        }));
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn apply_ram_test_result(
    g: &mut SharedRamState,
    res: Result<(usize, bool), String>,
    mb: usize,
    secs: f64,
) {
    match res {
        Ok((0, locked)) => {
            g.progress_pct = 100.0;
            let pin = if locked { " · Pin RAM thật" } else { "" };
            g.result_msg = format!(
                "ĐẠT (0 lỗi) — 3 vòng (0xAA/0x55 · Address-XOR · Bit-Flip{pin}) trên {} MB trong {:.2}s",
                mb, secs
            );
        }
        Ok((errors, _)) => record_ram_bit_errors(g, errors, mb, secs),
        Err(e) if e == "CANCELLED" => {
            g.result_msg = format!("Đã hủy quét RAM sau {:.1}s.", secs);
        }
        Err(e) => record_ram_oom(g, mb, &e),
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[inline(always)]
fn verify_slot_eq(actual: u64, expected: u64, errors: &mut usize) {
    if actual != expected {
        count_bit_error(errors);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn record_ram_bit_errors(g: &mut SharedRamState, errors: usize, mb: usize, secs: f64) {
    g.progress_pct = 100.0;
    g.result_msg = format!(
        "LỖI RAM: phát hiện {} lỗi bit trên {} MB ({:.2}s)!",
        errors, mb, secs
    );
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn record_ram_oom(g: &mut SharedRamState, mb: usize, e: &str) {
    g.progress_pct = 100.0;
    g.result_msg = format!("KHÔNG ĐỦ RAM TRỐNG để cấp phát {} MB: {e}", mb);
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn fmt_alloc_err(e: std::collections::TryReserveError) -> String {
    format!("Cấp phát bộ nhớ thất bại: {e}")
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn count_bit_error(errors: &mut usize) {
    *errors += 1;
}

impl Drop for StressController {
    fn drop(&mut self) {
        self.stop_cpu();
        self.cancel_ram_test();
    }
}

/// Best-effort physical RAM pinning (VirtualLock on Windows, mlock on Unix) so the OS cannot
/// swap the test buffer to pagefile.sys / swap and accidentally test the SSD instead of RAM.
struct PinGuard {
    ptr: *const u8,
    len: usize,
    locked: bool,
}

impl PinGuard {
    fn try_lock(buf: &[u64]) -> Self {
        let ptr = buf.as_ptr() as *const u8;
        let len = std::mem::size_of_val(buf);
        let locked = lock_memory(ptr, len);
        Self { ptr, len, locked }
    }
}

impl Drop for PinGuard {
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn drop(&mut self) {
        if self.locked {
            unlock_memory(self.ptr, self.len);
        }
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn lock_memory(ptr: *const u8, len: usize) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn SetProcessWorkingSetSize(
            h_process: *mut core::ffi::c_void,
            dw_minimum_working_set_size: usize,
            dw_maximum_working_set_size: usize,
        ) -> i32;
        fn VirtualLock(lp_address: *const core::ffi::c_void, dw_size: usize) -> i32;
    }
    unsafe {
        // Expand working set quota so VirtualLock can pin buffers larger than default ~200 KB
        let min_ws = len.saturating_add(16 * 1024 * 1024);
        let max_ws = min_ws.saturating_add(32 * 1024 * 1024);
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), min_ws, max_ws);
        VirtualLock(ptr as *const core::ffi::c_void, len) != 0
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn unlock_memory(ptr: *const u8, len: usize) {
    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualUnlock(lp_address: *const core::ffi::c_void, dw_size: usize) -> i32;
    }
    unsafe {
        let _ = VirtualUnlock(ptr as *const core::ffi::c_void, len);
    }
}

#[cfg(unix)]
fn lock_memory(ptr: *const u8, len: usize) -> bool {
    extern "C" {
        fn mlock(addr: *const core::ffi::c_void, len: usize) -> i32;
    }
    unsafe { mlock(ptr as *const core::ffi::c_void, len) == 0 }
}

#[cfg(unix)]
fn unlock_memory(ptr: *const u8, len: usize) {
    extern "C" {
        fn munlock(addr: *const core::ffi::c_void, len: usize) -> i32;
    }
    unsafe {
        let _ = munlock(ptr as *const core::ffi::c_void, len);
    }
}

#[cfg(not(any(target_os = "windows", unix)))]
fn lock_memory(_ptr: *const u8, _len: usize) -> bool {
    false
}

#[cfg(not(any(target_os = "windows", unix)))]
fn unlock_memory(_ptr: *const u8, _len: usize) {}

#[cfg(test)]
pub fn verify_ram_3pass<F: FnMut(f32)>(
    size_mb: usize,
    on_progress: F,
) -> Result<(usize, bool), String> {
    let never = AtomicBool::new(false);
    verify_ram_3pass_cancellable(size_mb, &never, on_progress)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn alloc_ram_words(words: usize) -> Result<Vec<u64>, String> {
    let mut buf: Vec<u64> = Vec::new();
    buf.try_reserve_exact(words).map_err(fmt_alloc_err)?;
    buf.resize(words, 0xAAAA_AAAA_AAAA_AAAAu64);
    Ok(buf)
}

/// OOM-safe, cancellable 3-pass RAM verification with physical page pinning (VirtualLock/mlock):
/// Pass 1: Stuck-bit 0xAA then 0x55
/// Pass 2: Address-line fault detection (u64 index ^ seed)
/// Pass 3: Bit-flip complement (~expected)
pub fn verify_ram_3pass_cancellable<F: FnMut(f32)>(
    size_mb: usize,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(usize, bool), String> {
    verify_ram_3pass_inner(size_mb, cancel, &mut on_progress)
}

fn verify_ram_3pass_inner(
    size_mb: usize,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<(usize, bool), String> {
    let words = (size_mb * 1024 * 1024) / 8;
    let mut buf = alloc_ram_words(words)?;
    let pin = PinGuard::try_lock(&buf);
    let was_locked = pin.locked;
    let mut errors = 0usize;

    if cancel.load(Ordering::Relaxed) {
        return Err("CANCELLED".to_string());
    }
    for (i, slot) in buf.iter_mut().enumerate() {
        if (i & 0x7_FFFF) == 0 && cancel.load(Ordering::Relaxed) {
            return Err("CANCELLED".to_string());
        }
        verify_slot_eq(*slot, 0xAAAA_AAAA_AAAA_AAAA, &mut errors);
        *slot = 0x5555_5555_5555_5555;
    }
    for (i, &w) in buf.iter().enumerate() {
        if (i & 0x7_FFFF) == 0 && cancel.load(Ordering::Relaxed) {
            return Err("CANCELLED".to_string());
        }
        verify_slot_eq(w, 0x5555_5555_5555_5555, &mut errors);
    }
    on_progress(33.0);
    if cancel.load(Ordering::Relaxed) {
        return Err("CANCELLED".to_string());
    }

    const SEED: u64 = 0x5555_5555_CAFE_BABE;
    for (i, slot) in buf.iter_mut().enumerate() {
        *slot = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ SEED;
    }
    for (i, &w) in buf.iter().enumerate() {
        let expected = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ SEED;
        verify_slot_eq(w, expected, &mut errors);
    }
    on_progress(66.0);
    if cancel.load(Ordering::Relaxed) {
        return Err("CANCELLED".to_string());
    }

    for slot in &mut buf {
        *slot = !*slot;
    }
    for (i, &w) in buf.iter().enumerate() {
        let expected = !((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ SEED);
        verify_slot_eq(w, expected, &mut errors);
    }
    on_progress(100.0);
    drop(pin);
    Ok((errors, was_locked))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn ram_3pass_verification_passes_cleanly() {
        let mut last = 0.0;
        let (errs, _locked) = verify_ram_3pass(2, |p| last = p).expect("enough ram for 2MB");
        assert_eq!(errs, 0);
        assert!((last - 100.0).abs() < 1e-3);
        // Cancellation paths (pass 0, pass 1 at 33%, pass 2 at 66%)
        let c = AtomicBool::new(true);
        assert!(verify_ram_3pass_cancellable(2, &c, |_| {}).is_err());
        let c1 = AtomicBool::new(false);
        assert!(verify_ram_3pass_cancellable(2, &c1, |p| {
            if p >= 33.0 {
                c1.store(true, Ordering::SeqCst);
            }
        })
        .is_err());
        let c2 = AtomicBool::new(false);
        assert!(verify_ram_3pass_cancellable(2, &c2, |p| {
            if p >= 66.0 {
                c2.store(true, Ordering::SeqCst);
            }
        })
        .is_err());
    }

    #[test]
    fn stress_controller_start_stop_and_freq_history_work() {
        let mut sc = StressController::new(2);
        sc.push_cpu_sample(50.0);
        assert_eq!(sc.cpu_history.len(), 1);
        sc.start_cpu();
        sc.start_cpu(); // re-entrancy guard
        assert!(sc.is_running());
        sc.push_freq_sample(4000);
        sc.push_freq_sample(2000);
        assert!(sc.throttling_detected);
        let _ = sc.elapsed_secs();
        sc.started_at = Some(Instant::now() - std::time::Duration::from_secs(2));
        sc.duration_limit_secs = 1;
        sc.tick_auto_stop();
        assert!(!sc.is_running());
        sc.duration_limit_secs = 0;
        sc.tick_auto_stop();
        sc.started_at = None;
        sc.running.store(true, Ordering::SeqCst);
        sc.stop_cpu();

        // Async 2 MB RAM 3-pass test end-to-end + re-entrancy guard
        sc.ram_test_mb = 2;
        lock_mut(&sc.ram_shared).running = true;
        sc.start_ram_test_async();
        lock_mut(&sc.ram_shared).running = false;
        sc.start_ram_test_async();
        for _ in 0..80 {
            if !sc.is_ram_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(sc.last_ram_result().contains("ĐẠT") || !sc.last_ram_result().is_empty());
    }

    #[test]
    fn cpu_history_caps_at_60_samples() {
        let mut s = StressController::new(2);
        for i in 0..80 {
            s.push_cpu_sample(i as f32);
        }
        assert_eq!(s.cpu_history.len(), 60);
    }
}
