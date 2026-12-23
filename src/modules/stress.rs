use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

pub struct StressController {
    running: Arc<AtomicBool>,
    ops: Arc<AtomicU64>,
    started_at: Option<Instant>,
    pub target_threads: usize,
    pub ram_test_mb: usize,
    pub last_ram_result: String,
}

impl StressController {
    pub fn new(default_threads: usize) -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            ops: Arc::new(AtomicU64::new(0)),
            started_at: None,
            target_threads: default_threads.max(1),
            ram_test_mb: 256,
            last_ram_result: "Chua chay kiem tra RAM.".to_string(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn elapsed_secs(&self) -> f64 {
        self.started_at
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0)
    }

    pub fn total_ops(&self) -> u64 {
        self.ops.load(Ordering::Relaxed)
    }

    pub fn start_cpu(&mut self) {
        if self.is_running() {
            return;
        }
        self.running.store(true, Ordering::SeqCst);
        self.ops.store(0, Ordering::SeqCst);
        self.started_at = Some(Instant::now());

        for _ in 0..self.target_threads.max(1) {
            let flag = Arc::clone(&self.running);
            let counter = Arc::clone(&self.ops);
            thread::spawn(move || {
                let mut acc: u64 = 0x9e37_79b9_7f4a_7c15;
                while flag.load(Ordering::Relaxed) {
                    for _ in 0..50_000 {
                        acc = acc.wrapping_mul(6364136223846793005).wrapping_add(1);
                        acc ^= acc >> 33;
                    }
                    counter.fetch_add(50_000, Ordering::Relaxed);
                }
                std::hint::black_box(acc);
            });
        }
    }

    pub fn stop_cpu(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }

    pub fn run_ram_pattern_test(&mut self) {
        let mb = self.ram_test_mb.clamp(16, 4096);
        let t0 = Instant::now();
        let errors = verify_ram_pattern(mb);
        let secs = t0.elapsed().as_secs_f64();
        if errors == 0 {
            self.last_ram_result = format!(
                "DAT (0 loi) - da ghi & doi chieu mau bit 0xAA/0x55 tren {} MB trong {:.2}s",
                mb, secs
            );
        } else {
            self.last_ram_result = format!(
                "LOI RAM: phat hien {} byte sai lech tren {} MB ({:.2}s)!",
                errors, mb, secs
            );
        }
    }
}

impl Drop for StressController {
    fn drop(&mut self) {
        self.stop_cpu();
    }
}

/// Allocates `size_mb` megabytes and verifies 0xAA and 0x55 bit patterns.
pub fn verify_ram_pattern(size_mb: usize) -> usize {
    let bytes = size_mb * 1024 * 1024;
    let mut buf = vec![0xAAu8; bytes];
    let mut errors = 0usize;

    for &b in &buf {
        if b != 0xAA {
            errors += 1;
        }
    }
    buf.fill(0x55);
    for &b in &buf {
        if b != 0x55 {
            errors += 1;
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ram_pattern_verification_passes_small_buffer() {
        assert_eq!(verify_ram_pattern(1), 0);
    }
}
