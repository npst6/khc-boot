use super::CpuRamBenchResult;
use std::thread;
use std::time::Instant;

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
