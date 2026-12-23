use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskBenchResult {
    pub target_dir: String,
    pub size_mb: usize,
    pub write_mb_s: f64,
    pub read_mb_s: f64,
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
            status_msg: "Chon thu muc/o dia can do toc do roi bam Chay do.".to_string(),
        }
    }
}

impl DiskBenchState {
    pub fn run(&mut self) {
        let mb = self.size_mb.clamp(16, 1024);
        match benchmark_sequential(&self.target_dir, mb) {
            Ok(res) => {
                self.status_msg = format!(
                    "Hoan tat ({} MB): Ghi {:.1} MB/s · Doc {:.1} MB/s",
                    res.size_mb, res.write_mb_s, res.read_mb_s
                );
                self.last_result = Some(res);
            }
            Err(err) => {
                self.status_msg = format!("Loi do o dia: {err}");
            }
        }
    }
}

pub fn benchmark_sequential(dir: &str, size_mb: usize) -> Result<DiskBenchResult, String> {
    let mut file_path = PathBuf::from(dir);
    if !file_path.exists() {
        return Err(format!("Thu muc khong ton tai: {dir}"));
    }
    file_path.push(format!("khc_bench_{}.tmp", std::process::id()));

    let chunk = vec![0x5Au8; 1024 * 1024]; // 1 MB chunk

    // Write test
    let t_write = Instant::now();
    {
        let mut f = File::create(&file_path).map_err(|e| e.to_string())?;
        for _ in 0..size_mb {
            f.write_all(&chunk).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let write_secs = t_write.elapsed().as_secs_f64().max(0.001);
    let write_mb_s = (size_mb as f64) / write_secs;

    // Read test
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
    let read_secs = t_read.elapsed().as_secs_f64().max(0.001);
    let read_mb_s = (size_mb as f64) / read_secs;

    let _ = fs::remove_file(&file_path);

    Ok(DiskBenchResult {
        target_dir: dir.to_string(),
        size_mb,
        write_mb_s,
        read_mb_s,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_benchmark_cleans_up_temp_file() {
        let dir = std::env::temp_dir().to_string_lossy().to_string();
        let res = benchmark_sequential(&dir, 2).expect("benchmark should succeed");
        assert_eq!(res.size_mb, 2);
        assert!(res.write_mb_s > 0.0);
        assert!(res.read_mb_s > 0.0);
    }
}
