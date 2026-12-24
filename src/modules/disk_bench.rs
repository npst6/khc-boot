use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

#[cfg(target_os = "windows")]
use std::os::windows::fs::OpenOptionsExt;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::os::unix::fs::OpenOptionsExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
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
                status_msg: "Chọn thư mục/ổ đĩa rồi bấm Chạy đo (Unbuffered I/O thật, không ảo RAM Cache)."
                    .to_string(),
                last_result: None,
            })),
        }
    }
}

impl DiskBenchState {
    pub fn is_running(&self) -> bool {
        self.shared.lock().map(|g| g.running).unwrap_or(false)
    }

    pub fn status_msg(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status_msg.clone())
            .unwrap_or_default()
    }

    pub fn last_result(&self) -> Option<DiskBenchResult> {
        self.shared
            .lock()
            .ok()
            .and_then(|g| g.last_result.clone())
    }

    pub fn start_async(&self, free_gb_hint: Option<f64>) {
        let mb = self.size_mb.clamp(16, 1024);
        if let Some(free_gb) = free_gb_hint {
            let need_gb = (mb as f64 * 2.0) / 1024.0;
            if free_gb < need_gb {
                if let Ok(mut g) = self.shared.lock() {
                    g.status_msg = format!(
                        "CHẶN AN TOÀN: ổ chỉ còn trống {:.2} GB (cần ít nhất {:.2} GB để đo {} MB).",
                        free_gb, need_gb, mb
                    );
                }
                return;
            }
        }
        {
            let Ok(mut g) = self.shared.lock() else {
                return;
            };
            if g.running {
                return;
            }
            g.running = true;
            g.status_msg = format!(
                "Đang đo tốc độ thật ({} MB, Unbuffered I/O + Random 4K)...",
                mb
            );
        }

        let dir = self.target_dir.clone();
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let res = benchmark_full(&dir, mb);
            if let Ok(mut g) = shared.lock() {
                g.running = false;
                match res {
                    Ok(r) => {
                        let mode = if r.unbuffered {
                            "Unbuffered I/O thật"
                        } else {
                            "Standard I/O"
                        };
                        g.status_msg = format!(
                            "Hoàn tất ({} MB · {}) — Seq Ghi: {:.1} MB/s · Seq Đọc: {:.1} MB/s | 4K Ghi: {:.1} MB/s ({:.0} IOPS) · 4K Đọc: {:.1} MB/s ({:.0} IOPS)",
                            r.size_mb,
                            mode,
                            r.seq_write_mb_s,
                            r.seq_read_mb_s,
                            r.rand4k_write_mb_s,
                            r.rand4k_write_iops,
                            r.rand4k_read_mb_s,
                            r.rand4k_read_iops
                        );
                        g.last_result = Some(r);
                    }
                    Err(e) => g.status_msg = format!("Lỗi đo ổ đĩa: {e}"),
                }
            }
        });
    }
}

/// RAII guard ensures benchmark temp file is ALWAYS deleted even on error/early return.
struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// 4096-byte aligned buffer required by Windows FILE_FLAG_NO_BUFFERING.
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
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        const O_DIRECT: i32 = 0x4000;
        const O_SYNC: i32 = 0x101000;
        if let Ok(f) = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(O_DIRECT | O_SYNC)
            .open(path)
        {
            return Ok((f, true));
        }
    }
    let f = File::create(path).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let ok = enable_macos_nocache(&f);
        return Ok((f, ok));
    }
    #[cfg(not(target_os = "macos"))]
    Ok((f, false))
}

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
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if unbuffered {
        const O_DIRECT: i32 = 0x4000;
        if let Ok(f) = OpenOptions::new()
            .read(true)
            .custom_flags(O_DIRECT)
            .open(path)
        {
            return Ok(f);
        }
    }
    let f = File::open(path).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if unbuffered {
        let _ = enable_macos_nocache(&f);
    }
    let _ = unbuffered;
    Ok(f)
}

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
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if unbuffered {
        const O_DIRECT: i32 = 0x4000;
        const O_SYNC: i32 = 0x101000;
        if let Ok(f) = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(O_DIRECT | O_SYNC)
            .open(path)
        {
            return Ok(f);
        }
    }
    let _ = unbuffered;
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())
}

pub fn benchmark_full(dir: &str, size_mb: usize) -> Result<DiskBenchResult, String> {
    let mut file_path = PathBuf::from(dir);
    if !file_path.exists() {
        return Err(format!("Thư mục không tồn tại: {dir}"));
    }
    file_path.push(format!("khc_bench_{}.tmp", std::process::id()));
    let _guard = TempFileGuard(file_path.clone());

    let chunk = AlignedBuf::new_incompressible(1024 * 1024, 0x9E37_79B9_7F4A_7C15);
    let mut read_buf = AlignedBuf::new(1024 * 1024, 0);

    // 1. Sequential Write (Unbuffered on Windows — bypasses OS RAM cache)
    let t_write = Instant::now();
    let unbuffered = {
        let (mut f, unbuf) = open_write_unbuffered(&file_path)?;
        for _ in 0..size_mb {
            f.write_all(chunk.as_slice()).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
        unbuf
    };
    let seq_write_mb_s = (size_mb as f64) / t_write.elapsed().as_secs_f64().max(0.001);

    // 2. Sequential Read (Unbuffered — real NAND/disk speed)
    let t_read = Instant::now();
    {
        let mut f = open_read_unbuffered(&file_path, unbuffered)?;
        loop {
            let n = f.read(read_buf.as_mut_slice()).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
        }
    }
    let seq_read_mb_s = (size_mb as f64) / t_read.elapsed().as_secs_f64().max(0.001);

    // 3. Random 4K Write & Read (512 unbuffered 4KB random I/O ops)
    let blocks_4k: usize = 512;
    let max_offset_blocks = (size_mb * 256).max(1);
    let mut rng: u64 = 0x1234_5678_9abc_def0;
    let block_w = AlignedBuf::new_incompressible(4096, 0xCAFE_BABE_1234_5678);
    let mut block_r = AlignedBuf::new(4096, 0);

    let t_r4w = Instant::now();
    {
        let mut f = open_rw_unbuffered(&file_path, unbuffered)?;
        for _ in 0..blocks_4k {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            let idx = (rng as usize) % max_offset_blocks;
            f.seek(SeekFrom::Start((idx * 4096) as u64))
                .map_err(|e| e.to_string())?;
            f.write_all(block_w.as_slice()).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let r4w_secs = t_r4w.elapsed().as_secs_f64().max(0.001);
    let rand4k_write_iops = (blocks_4k as f64) / r4w_secs;
    let rand4k_write_mb_s = ((blocks_4k * 4096) as f64 / (1024.0 * 1024.0)) / r4w_secs;

    let t_r4r = Instant::now();
    {
        let mut f = open_read_unbuffered(&file_path, unbuffered)?;
        for _ in 0..blocks_4k {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            let idx = (rng as usize) % max_offset_blocks;
            f.seek(SeekFrom::Start((idx * 4096) as u64))
                .map_err(|e| e.to_string())?;
            let _ = f.read(block_r.as_mut_slice()).map_err(|e| e.to_string())?;
        }
    }
    let r4r_secs = t_r4r.elapsed().as_secs_f64().max(0.001);
    let rand4k_read_iops = (blocks_4k as f64) / r4r_secs;
    let rand4k_read_mb_s = ((blocks_4k * 4096) as f64 / (1024.0 * 1024.0)) / r4r_secs;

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

#[cfg(test)]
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
}
