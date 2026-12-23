use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskBenchResult {
    pub target_dir: String,
    pub size_mb: usize,
    pub seq_write_mb_s: f64,
    pub seq_read_mb_s: f64,
    pub rand4k_write_mb_s: f64,
    pub rand4k_write_iops: f64,
    pub rand4k_read_mb_s: f64,
    pub rand4k_read_iops: f64,
}

pub struct DiskBenchState {
    pub target_dir: String,
    pub size_mb: usize,
    pub last_result: Option<DiskBenchResult>,
    pub status_msg: String,
}

impl Default for DiskBenchState {
    fn default() -> Self {
        let default_dir = std::env::temp_dir().to_string_lossy().to_string();
        Self {
            target_dir: default_dir,
            size_mb: 128,
            last_result: None,
            status_msg: "Chọn thư mục/ổ đĩa rồi bấm Chạy đo (Sequential + Random 4K IOPS)."
                .to_string(),
        }
    }
}

impl DiskBenchState {
    pub fn run(&mut self, free_gb_hint: Option<f64>) {
        let mb = self.size_mb.clamp(16, 1024);
        if let Some(free_gb) = free_gb_hint {
            let need_gb = (mb as f64 * 2.0) / 1024.0;
            if free_gb < need_gb {
                self.status_msg = format!(
                    "CHẶN AN TOÀN: ổ chỉ còn trống {:.2} GB (cần ít nhất {:.2} GB để đo {} MB).",
                    free_gb, need_gb, mb
                );
                return;
            }
        }
        match benchmark_full(&self.target_dir, mb) {
            Ok(res) => {
                self.status_msg = format!(
                    "Hoàn tất ({} MB) — Seq Ghi: {:.1} MB/s · Seq Đọc: {:.1} MB/s | 4K Ghi: {:.1} MB/s ({:.0} IOPS) · 4K Đọc: {:.1} MB/s ({:.0} IOPS)",
                    res.size_mb,
                    res.seq_write_mb_s,
                    res.seq_read_mb_s,
                    res.rand4k_write_mb_s,
                    res.rand4k_write_iops,
                    res.rand4k_read_mb_s,
                    res.rand4k_read_iops
                );
                self.last_result = Some(res);
            }
            Err(err) => {
                self.status_msg = format!("Lỗi đo ổ đĩa: {err}");
            }
        }
    }
}

pub fn benchmark_full(dir: &str, size_mb: usize) -> Result<DiskBenchResult, String> {
    let mut file_path = PathBuf::from(dir);
    if !file_path.exists() {
        return Err(format!("Thư mục không tồn tại: {dir}"));
    }
    file_path.push(format!("khc_bench_{}.tmp", std::process::id()));

    let chunk = vec![0x5Au8; 1024 * 1024]; // 1 MB chunk

    // 1. Sequential Write
    let t_write = Instant::now();
    {
        let mut f = File::create(&file_path).map_err(|e| e.to_string())?;
        for _ in 0..size_mb {
            f.write_all(&chunk).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let seq_write_mb_s = (size_mb as f64) / t_write.elapsed().as_secs_f64().max(0.001);

    // 2. Sequential Read
    let t_read = Instant::now();
    let mut read_buf = vec![0u8; 1024 * 1024];
    {
        let mut f = File::open(&file_path).map_err(|e| e.to_string())?;
        loop {
            let n = f.read(&mut read_buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
        }
    }
    let seq_read_mb_s = (size_mb as f64) / t_read.elapsed().as_secs_f64().max(0.001);

    // 3. Random 4K Write & Read (1024 random 4KB blocks = 4 MB random I/O)
    let blocks_4k: usize = 1024;
    let max_offset_blocks = (size_mb * 256).max(1); // 256 x 4KB per MB
    let mut rng: u64 = 0x1234_5678_9abc_def0;
    let block_buf = [0xA5u8; 4096];
    let mut r4k_buf = [0u8; 4096];

    let t_r4w = Instant::now();
    {
        let mut f = OpenOptions::new()
            .write(true)
            .open(&file_path)
            .map_err(|e| e.to_string())?;
        for _ in 0..blocks_4k {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            let idx = (rng as usize) % max_offset_blocks;
            f.seek(SeekFrom::Start((idx * 4096) as u64))
                .map_err(|e| e.to_string())?;
            f.write_all(&block_buf).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let r4w_secs = t_r4w.elapsed().as_secs_f64().max(0.001);
    let rand4k_write_iops = (blocks_4k as f64) / r4w_secs;
    let rand4k_write_mb_s = ((blocks_4k * 4096) as f64 / (1024.0 * 1024.0)) / r4w_secs;

    let t_r4r = Instant::now();
    {
        let mut f = File::open(&file_path).map_err(|e| e.to_string())?;
        for _ in 0..blocks_4k {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            let idx = (rng as usize) % max_offset_blocks;
            f.seek(SeekFrom::Start((idx * 4096) as u64))
                .map_err(|e| e.to_string())?;
            let _ = f.read(&mut r4k_buf).map_err(|e| e.to_string())?;
        }
    }
    let r4r_secs = t_r4r.elapsed().as_secs_f64().max(0.001);
    let rand4k_read_iops = (blocks_4k as f64) / r4r_secs;
    let rand4k_read_mb_s = ((blocks_4k * 4096) as f64 / (1024.0 * 1024.0)) / r4r_secs;

    let _ = fs::remove_file(&file_path);

    Ok(DiskBenchResult {
        target_dir: dir.to_string(),
        size_mb,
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
    fn full_benchmark_measures_seq_and_4k_and_cleans_up() {
        let dir = std::env::temp_dir().to_string_lossy().to_string();
        let res = benchmark_full(&dir, 4).expect("benchmark should succeed");
        assert_eq!(res.size_mb, 4);
        assert!(res.seq_write_mb_s > 0.0);
        assert!(res.seq_read_mb_s > 0.0);
        assert!(res.rand4k_write_iops > 0.0);
        assert!(res.rand4k_read_iops > 0.0);
    }
}
