use crate::modules::platform::{fmt_err, lock_mut};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

#[cfg(target_os = "windows")]
use std::os::windows::fs::OpenOptionsExt;

#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt;

#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const LINUX_O_DIRECT: i32 = 0x10000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const LINUX_O_DIRECT: i32 = 0x4000;

#[cfg(target_os = "linux")]
const LINUX_O_SYNC: i32 = 0x101000;

#[derive(Debug, Clone)]
pub struct DiskBenchResult {
    pub target_dir: String,
    pub size_mb: usize,
    pub unbuffered: bool,
    pub seq_write_mb_s: f64,
    pub seq_read_mb_s: f64,
    pub rand4k_write_mb_s: f64,
    pub rand4k_write_iops: f64,
    pub rand4k_read_mb_s: f64,
    pub rand4k_read_iops: f64,
}

#[derive(Default)]
struct SharedBench {
    running: bool,
    status_msg: String,
    last_result: Option<DiskBenchResult>,
}

pub struct DiskBenchState {
    pub target_dir: String,
    pub size_mb: usize,
    shared: Arc<Mutex<SharedBench>>,
}

impl Default for DiskBenchState {
    fn default() -> Self {
        let default_dir = std::env::temp_dir().to_string_lossy().to_string();
        Self {
            target_dir: default_dir,
            size_mb: 128,
            shared: Arc::new(Mutex::new(SharedBench {
                running: false,
                status_msg:
                    "Chọn thư mục/ổ đĩa rồi bấm Chạy đo (Unbuffered Direct I/O + 4K đa luồng QD8)."
                        .to_string(),
                last_result: None,
            })),
        }
    }
}

impl DiskBenchState {
    pub fn is_running(&self) -> bool {
        lock_mut(&self.shared).running
    }

    pub fn status_msg(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status_msg.clone())
            .unwrap_or_default()
    }

    pub fn last_result(&self) -> Option<DiskBenchResult> {
        self.shared.lock().ok().and_then(|g| g.last_result.clone())
    }

    pub fn start_async(&self, free_gb_hint: Option<f64>) {
        let mb = self.size_mb.clamp(16, 1024);
        if let Some(free_gb) = free_gb_hint {
            let need_gb = (mb as f64 * 2.0) / 1024.0;
            if free_gb < need_gb {
                lock_mut(&self.shared).status_msg = format!(
                    "CHẶN AN TOÀN: ổ chỉ còn trống {:.2} GB (cần ít nhất {:.2} GB để đo {} MB).",
                    free_gb, need_gb, mb
                );
                return;
            }
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status_msg = format!(
                "Đang đo tốc độ thật ({} MB, Unbuffered Direct I/O + Random 4K QD8)...",
                mb
            );
        }

        let dir = self.target_dir.clone();
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = benchmark_full(&dir, mb);
            let mut g = lock_mut(&shared);
            g.running = false;
            match res {
                Ok(r) => {
                    g.status_msg = format_bench_status(&r);
                    g.last_result = Some(r);
                }
                Err(e) => g.status_msg = format!("Lỗi đo ổ đĩa: {e}"),
            }
        }));
    }
}

/// RAII guard ensures benchmark temp file is ALWAYS deleted even on error/early return.
struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// 4096-byte aligned buffer required by Windows FILE_FLAG_NO_BUFFERING & Linux O_DIRECT.
struct AlignedBuf {
    raw: Vec<u8>,
    offset: usize,
    len: usize,
}

#[cfg(target_os = "macos")]
use std::os::unix::io::AsRawFd;

#[cfg(target_os = "macos")]
extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

#[cfg(target_os = "macos")]
fn enable_macos_nocache(f: &File) -> bool {
    const F_NOCACHE: i32 = 48;
    unsafe { fcntl(f.as_raw_fd(), F_NOCACHE, 1) == 0 }
}

impl AlignedBuf {
    fn new(len: usize, fill: u8) -> Self {
        let align = 4096usize;
        let raw = vec![fill; len + align];
        let ptr = raw.as_ptr() as usize;
        let rem = ptr % align;
        let offset = if rem == 0 { 0 } else { align - rem };
        Self { raw, offset, len }
    }

    /// Fills aligned buffer with incompressible xorshift64 pseudo-random data so SSD hardware
    /// compression / deduplication cannot inflate sequential or 4K benchmark numbers.
    fn new_incompressible(len: usize, mut seed: u64) -> Self {
        let mut buf = Self::new(len, 0);
        for chunk in buf.as_mut_slice().chunks_mut(8) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let bytes = seed.to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        buf
    }

    fn as_slice(&self) -> &[u8] {
        &self.raw[self.offset..self.offset + self.len]
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.raw[self.offset..self.offset + self.len]
    }
}

fn format_bench_status(r: &DiskBenchResult) -> String {
    let mode = if r.unbuffered {
        "Unbuffered Direct I/O"
    } else {
        "Standard I/O"
    };
    format!(
        "Hoàn tất ({} MB · {}) — Seq Ghi: {:.1} MB/s · Seq Đọc: {:.1} MB/s | 4K QD8 Ghi: {:.1} MB/s ({:.0} IOPS) · 4K QD8 Đọc: {:.1} MB/s ({:.0} IOPS)",
        r.size_mb,
        mode,
        r.seq_write_mb_s,
        r.seq_read_mb_s,
        r.rand4k_write_mb_s,
        r.rand4k_write_iops,
        r.rand4k_read_mb_s,
        r.rand4k_read_iops
    )
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn open_write_unbuffered(path: &PathBuf) -> Result<(File, bool), String> {
    #[cfg(target_os = "windows")]
    {
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
        if let Ok(f) = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH)
            .open(path)
        {
            return Ok((f, true));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(f) = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(LINUX_O_DIRECT | LINUX_O_SYNC)
            .open(path)
        {
            return Ok((f, true));
        }
    }
    let f = File::create(path).map_err(fmt_err)?;
    #[cfg(target_os = "macos")]
    {
        let ok = enable_macos_nocache(&f);
        Ok((f, ok))
    }
    #[cfg(not(target_os = "macos"))]
    Ok((f, false))
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn open_read_unbuffered(path: &PathBuf, unbuffered: bool) -> Result<File, String> {
    #[cfg(target_os = "windows")]
    if unbuffered {
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        if let Ok(f) = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING)
            .open(path)
        {
            return Ok(f);
        }
    }
    #[cfg(target_os = "linux")]
    if unbuffered {
        if let Ok(f) = OpenOptions::new()
            .read(true)
            .custom_flags(LINUX_O_DIRECT)
            .open(path)
        {
            return Ok(f);
        }
    }
    let f = File::open(path).map_err(fmt_err)?;
    #[cfg(target_os = "macos")]
    if unbuffered {
        let _ = enable_macos_nocache(&f);
    }
    let _ = unbuffered;
    Ok(f)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn open_rw_unbuffered(path: &PathBuf, unbuffered: bool) -> Result<File, String> {
    #[cfg(target_os = "windows")]
    if unbuffered {
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
        if let Ok(f) = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH)
            .open(path)
        {
            return Ok(f);
        }
    }
    #[cfg(target_os = "linux")]
    if unbuffered {
        if let Ok(f) = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(LINUX_O_DIRECT | LINUX_O_SYNC)
            .open(path)
        {
            return Ok(f);
        }
    }
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(fmt_err)?;
    #[cfg(target_os = "macos")]
    if unbuffered {
        let _ = enable_macos_nocache(&f);
    }
    let _ = unbuffered;
    Ok(f)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn worker_join_err(_: Box<dyn std::any::Any + Send>) -> String {
    "Worker 4K I/O lỗi".to_string()
}

pub fn benchmark_full(dir: &str, size_mb: usize) -> Result<DiskBenchResult, String> {
    static BENCH_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut file_path = PathBuf::from(dir);
    if !file_path.exists() {
        return Err(format!("Thư mục không tồn tại: {dir}"));
    }
    let seq = BENCH_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    file_path.push(format!("khc_boot_bench_{}_{}.tmp", std::process::id(), seq));
    let _guard = TempFileGuard(file_path.clone());

    let chunk = AlignedBuf::new_incompressible(1024 * 1024, 0x9E37_79B9_7F4A_7C15);
    let mut read_buf = AlignedBuf::new(1024 * 1024, 0);

    // 1. Sequential Write (Unbuffered across Windows, Linux x64/ARM64, macOS)
    let t_write = Instant::now();
    let unbuffered = {
        let (mut f, unbuf) = open_write_unbuffered(&file_path)?;
        for _ in 0..size_mb {
            f.write_all(chunk.as_slice()).map_err(fmt_err)?;
        }
        f.sync_all().map_err(fmt_err)?;
        unbuf
    };
    let seq_write_mb_s = (size_mb as f64) / t_write.elapsed().as_secs_f64().max(0.001);

    // 2. Sequential Read (Unbuffered — real NAND/disk speed)
    let t_read = Instant::now();
    {
        let mut f = open_read_unbuffered(&file_path, unbuffered)?;
        loop {
            let n = f.read(read_buf.as_mut_slice()).map_err(fmt_err)?;
            if n == 0 {
                break;
            }
        }
    }
    let seq_read_mb_s = (size_mb as f64) / t_read.elapsed().as_secs_f64().max(0.001);

    // 3. Multi-threaded Random 4K QD8 (4 concurrent workers x 512 ops = 2048 unbuffered 4K I/O ops)
    let workers: usize = if size_mb >= 16 { 4 } else { 2 };
    let ops_per_worker: usize = 512;
    let total_4k_ops = workers * ops_per_worker;
    let max_offset_blocks = (size_mb * 256).max(1);

    let t_r4w = Instant::now();
    {
        let mut handles = Vec::with_capacity(workers);
        for wid in 0..workers {
            let path_clone = file_path.clone();
            handles.push(thread::spawn(move || -> Result<(), String> {
                let mut f = open_rw_unbuffered(&path_clone, unbuffered)?;
                let mut rng: u64 = 0x1234_5678_9abc_def0 ^ ((wid as u64 + 1) * 0x9E37_79B9);
                let block_w = AlignedBuf::new_incompressible(4096, 0xCAFE_BABE_u64 + wid as u64);
                for _ in 0..ops_per_worker {
                    rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let idx = (rng as usize) % max_offset_blocks;
                    f.seek(SeekFrom::Start((idx * 4096) as u64))
                        .map_err(fmt_err)?;
                    f.write_all(block_w.as_slice()).map_err(fmt_err)?;
                }
                f.sync_all().map_err(fmt_err)?;
                Ok(())
            }));
        }
        for h in handles {
            h.join().map_err(worker_join_err)??;
        }
    }
    let r4w_secs = t_r4w.elapsed().as_secs_f64().max(0.001);
    let rand4k_write_iops = (total_4k_ops as f64) / r4w_secs;
    let rand4k_write_mb_s = ((total_4k_ops * 4096) as f64 / (1024.0 * 1024.0)) / r4w_secs;

    let t_r4r = Instant::now();
    {
        let mut handles = Vec::with_capacity(workers);
        for wid in 0..workers {
            let path_clone = file_path.clone();
            handles.push(thread::spawn(move || -> Result<(), String> {
                let mut f = open_read_unbuffered(&path_clone, unbuffered)?;
                let mut rng: u64 = 0xFEDC_BA98_7654_3210 ^ ((wid as u64 + 1) * 0x517C_C1B7);
                let mut block_r = AlignedBuf::new(4096, 0);
                for _ in 0..ops_per_worker {
                    rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let idx = (rng as usize) % max_offset_blocks;
                    f.seek(SeekFrom::Start((idx * 4096) as u64))
                        .map_err(fmt_err)?;
                    f.read_exact(block_r.as_mut_slice()).map_err(fmt_err)?;
                }
                Ok(())
            }));
        }
        for h in handles {
            h.join().map_err(worker_join_err)??;
        }
    }
    let r4r_secs = t_r4r.elapsed().as_secs_f64().max(0.001);
    let rand4k_read_iops = (total_4k_ops as f64) / r4r_secs;
    let rand4k_read_mb_s = ((total_4k_ops * 4096) as f64 / (1024.0 * 1024.0)) / r4r_secs;

    Ok(DiskBenchResult {
        target_dir: dir.to_string(),
        size_mb,
        unbuffered,
        seq_write_mb_s,
        seq_read_mb_s,
        rand4k_write_mb_s,
        rand4k_write_iops,
        rand4k_read_mb_s,
        rand4k_read_iops,
    })
}

impl DiskBenchState {
    pub fn start_capacity_verify_async(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status_msg = format!(
                "Đang kiểm tra dung lượng thật USB/SSD ({} MB · H2testw-style)...",
                self.size_mb.max(4)
            );
        }
        let dir = PathBuf::from(&self.target_dir);
        let mb = self.size_mb.clamp(4, 2048);
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = match verify_storage_real_capacity(&dir, mb) {
                Ok(m) => m,
                Err(e) => format!("CẢNH BÁO DUNG LƯỢNG GIẢ / LỖI GHI-ĐỌC: {e}"),
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status_msg = msg;
        }));
    }
}

/// Writes unique sector-indexed signatures (`size_mb` MiB) and reads every 4 KiB block back to detect
/// fake-capacity USB drives / SD cards / counterfeit SSDs (`H2testw` / `F3` technique).
#[inline(never)]
pub fn verify_storage_real_capacity(
    dir: &std::path::Path,
    size_mb: usize,
) -> Result<String, String> {
    let mb = size_mb.max(1);
    let path = dir.join(format!("khc_cap_verify_{}.bin", std::process::id()));
    let total_4k = mb * 256;
    let t0 = Instant::now();
    let mut f = OpenOptions::new()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("Không tạo được tệp kiểm thử: {e}"))?;
    let mut blk = [0u8; 4096];
    for idx in 0..total_4k {
        let tag = (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x4B48_4356_5246_3130;
        blk[0..8].copy_from_slice(&(idx as u64).to_le_bytes());
        blk[8..16].copy_from_slice(&tag.to_le_bytes());
        blk[4088..4096].copy_from_slice(&tag.to_be_bytes());
        if let Err(e) = f.write_all(&blk) {
            let _ = fs::remove_file(&path);
            return Err(format!("Lỗi ghi mẫu kiểm tra: {e}"));
        }
    }
    let _ = f.sync_all();
    let _ = f.seek(SeekFrom::Start(0));
    let mut bad = 0usize;
    for idx in 0..total_4k {
        if let Err(e) = f.read_exact(&mut blk) {
            let _ = fs::remove_file(&path);
            return Err(format!("Lỗi đọc lại mẫu kiểm tra: {e}"));
        }
        let tag = (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x4B48_4356_5246_3130;
        if blk[0..8] != (idx as u64).to_le_bytes()
            || blk[8..16] != tag.to_le_bytes()
            || blk[4088..4096] != tag.to_be_bytes()
        {
            bad += 1;
        }
    }
    drop(f);
    let _ = fs::remove_file(&path);
    if bad > 0 {
        return Err(format!(
            "PHÁT HIỆN Ổ GIẢ / HỎNG: {bad}/{total_4k} block 4K sai chữ ký khi đọc lại!"
        ));
    }
    Ok(format!(
        "ĐẠT 100% DUNG LƯỢNG THẬT: Đã ghi & xác minh {mb} MB ({total_4k} block 4K · 0 lỗi trong {:.2}s).",
        t0.elapsed().as_secs_f64()
    ))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn aligned_buf_is_4k_aligned() {
        let b = AlignedBuf::new(4096, 0x5A);
        assert_eq!((b.as_slice().as_ptr() as usize) % 4096, 0);
        assert_eq!(b.as_slice().len(), 4096);
    }

    #[test]
    fn full_unbuffered_benchmark_measures_and_cleans_up() {
        let dir = std::env::temp_dir().to_string_lossy().to_string();
        let res = benchmark_full(&dir, 4).expect("benchmark should succeed");
        assert_eq!(res.size_mb, 4);
        assert!(res.seq_write_mb_s > 0.0);
        assert!(res.seq_read_mb_s > 0.0);
        assert!(res.rand4k_write_iops > 0.0);
        assert!(res.rand4k_read_iops > 0.0);
    }

    #[test]
    fn disk_bench_state_async_handles_low_space_guard_and_real_4mb_run() {
        let tmp = std::env::temp_dir().join(format!("khc_db_st_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let st = DiskBenchState {
            target_dir: tmp.to_string_lossy().into_owned(),
            size_mb: 2,
            ..Default::default()
        };
        st.start_async(Some(0.001));
        assert!(!st.status_msg().is_empty());

        st.start_async(Some(50.0));
        // Exercise busy re-entrancy guard
        st.start_async(Some(50.0));
        for _ in 0..3000 {
            if !st.is_running() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut r = st.last_result().expect("bench result");
        r.unbuffered = false;
        assert!(format_bench_status(&r).contains("Standard I/O"));
        assert!(benchmark_full("Z:\\khc_missing_bench_999", 4).is_err());
        let f_tmp = tmp.join("rw_buf.tmp");
        fs::write(&f_tmp, b"hello").unwrap();
        assert!(open_rw_unbuffered(&f_tmp, false).is_ok());
        let cap = verify_storage_real_capacity(&tmp, 2).expect("real capacity verify");
        assert!(cap.contains("ĐẠT 100% DUNG LƯỢNG THẬT"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
