use crate::modules::platform::default_user_dir;
use crate::modules::updater::Sha256Hasher;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

/// Clinical read-latency classification for each scanned disk block (Victoria / HD Tune style).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockGrade {
    Fast,     // < 5 ms (Healthy NVMe / SSD)
    Good,     // 5..20 ms
    Normal,   // 20..50 ms (Healthy HDD)
    Slow,     // 50..200 ms (Aging / Weak)
    Degraded, // 200..500 ms (Warning)
    Bad,      // >= 500 ms or I/O Read Error
}

impl BlockGrade {
    pub fn from_ms(ms: f64) -> Self {
        if ms < 5.0 {
            Self::Fast
        } else if ms < 20.0 {
            Self::Good
        } else if ms < 50.0 {
            Self::Normal
        } else if ms < 200.0 {
            Self::Slow
        } else if ms < 500.0 {
            Self::Degraded
        } else {
            Self::Bad
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SurfaceStats {
    pub blocks_scanned: usize,
    pub total_blocks: usize,
    pub fast: usize,
    pub good: usize,
    pub normal: usize,
    pub slow: usize,
    pub degraded: usize,
    pub bad: usize,
    pub speed_mb_s: f64,
    pub blocks: Vec<BlockGrade>,
}

#[derive(Debug, Clone)]
pub struct CarvedFile {
    pub kind: &'static str,
    pub offset: u64,
    pub size_bytes: usize,
    pub saved_path: Option<PathBuf>,
}

#[derive(Default)]
struct SharedForensics {
    busy: bool,
    progress_pct: f32,
    status: String,
    surface: SurfaceStats,
    carved: Vec<CarvedFile>,
    image_sha256: String,
}

pub struct DiskForensicsState {
    // Surface Scanner
    pub scan_source: String,
    pub scan_limit_mb: usize,

    // Deleted File Carver
    pub carve_source: String,
    pub carve_dest: String,
    pub carve_limit_mb: usize,
    pub carve_max_files: usize,

    // Verified Disk/Partition Image (.img + .sha256)
    pub img_source: String,
    pub img_dest: String,
    pub img_limit_mb: usize,
    pub confirm_img_write: bool,

    cancel: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedForensics>>,
}

impl Default for DiskForensicsState {
    fn default() -> Self {
        let default_src = if cfg!(target_os = "windows") {
            "\\\\.\\PhysicalDrive0".to_string()
        } else if cfg!(target_os = "macos") {
            "/dev/rdisk0".to_string()
        } else {
            "/dev/sda".to_string()
        };
        Self {
            scan_source: default_src.clone(),
            scan_limit_mb: 256,
            carve_source: default_src.clone(),
            carve_dest: default_user_dir("RigKit-Carved"),
            carve_limit_mb: 256,
            carve_max_files: 200,
            img_source: default_src,
            img_dest: default_user_dir("RigKit-Backup.img"),
            img_limit_mb: 512,
            confirm_img_write: false,
            cancel: Arc::new(AtomicBool::new(false)),
            shared: Arc::new(Mutex::new(SharedForensics {
                busy: false,
                progress_pct: 0.0,
                status: "Sẵn sàng quét bề mặt Bad Sector, cứu tệp đã xóa (Carving) hoặc sao ảnh ổ đĩa có SHA-256.".to_string(),
                ..Default::default()
            })),
        }
    }
}

impl DiskForensicsState {
    pub fn is_busy(&self) -> bool {
        self.shared.lock().map(|g| g.busy).unwrap_or(false)
    }

    pub fn progress_pct(&self) -> f32 {
        self.shared.lock().map(|g| g.progress_pct).unwrap_or(0.0)
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn surface_snapshot(&self) -> SurfaceStats {
        self.shared
            .lock()
            .map(|g| g.surface.clone())
            .unwrap_or_default()
    }

    pub fn carved_files(&self) -> Vec<CarvedFile> {
        self.shared
            .lock()
            .map(|g| g.carved.clone())
            .unwrap_or_default()
    }

    pub fn image_sha256(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.image_sha256.clone())
            .unwrap_or_default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// 1) Read-only Surface Bad-Block Scanner (1 MB blocks, safe on dying drives, builds live heatmap).
    pub fn start_surface_scan(&self) {
        let source = self.scan_source.trim().to_string();
        let limit_mb = self.scan_limit_mb.clamp(8, 16_384);
        if source.is_empty() {
            return;
        }
        {
            let Ok(mut g) = self.shared.lock() else { return };
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.surface = SurfaceStats {
                total_blocks: limit_mb,
                ..Default::default()
            };
            g.status = format!("Đang quét bề mặt {source} ({limit_mb} MB · chế độ chỉ đọc an toàn)...");
        }
        self.cancel.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        thread::spawn(move || {
            let msg = run_surface_scan(&source, limit_mb, &cancel, &shared);
            if let Ok(mut g) = shared.lock() {
                g.busy = false;
                g.status = msg;
            }
        });
    }

    /// 2) Signature-based Deleted File Carver (JPG / PNG / PDF / ZIP-Office / GIF / MP4).
    pub fn start_file_carving(&self, extract_files: bool) {
        let source = self.carve_source.trim().to_string();
        let dest = PathBuf::from(self.carve_dest.trim());
        let limit_mb = self.carve_limit_mb.clamp(4, 16_384);
        let max_files = self.carve_max_files.clamp(1, 5000);
        if source.is_empty() {
            return;
        }
        {
            let Ok(mut g) = self.shared.lock() else { return };
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.carved.clear();
            g.status = if extract_files {
                format!(
                    "Đang quét chữ ký & khôi phục tệp đã xóa từ {source} ({limit_mb} MB) -> {}...",
                    dest.display()
                )
            } else {
                format!("Đang quét thử chữ ký tệp đã xóa trên {source} ({limit_mb} MB)...")
            };
        }
        self.cancel.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        thread::spawn(move || {
            let out_opt = if extract_files { Some(dest.as_path()) } else { None };
            let res = carve_from_path(&source, out_opt, limit_mb, max_files, &cancel, |pct| {
                if let Ok(mut g) = shared.lock() {
                    g.progress_pct = pct;
                }
            });
            if let Ok(mut g) = shared.lock() {
                g.busy = false;
                g.progress_pct = 100.0;
                match res {
                    Ok((files, cancelled)) => {
                        let count = files.len();
                        let saved = files.iter().filter(|f| f.saved_path.is_some()).count();
                        g.carved = files;
                        let tag = if cancelled { " (đã dừng theo yêu cầu)" } else { "" };
                        g.status = if extract_files {
                            format!(
                                "HOÀN TẤT CARVING{tag}: phát hiện {count} tệp, đã khôi phục {saved} tệp vào {}!",
                                dest.display()
                            )
                        } else {
                            format!(
                                "Quét thử hoàn tất{tag}: tìm thấy {count} tệp có thể khôi phục (JPG/PNG/PDF/ZIP/GIF/MP4)."
                            )
                        };
                    }
                    Err(e) => g.status = format!("Lỗi quét Carving: {e}"),
                }
            }
        });
    }

    /// 3) Verified Raw Disk/Partition Imaging (.img + streaming SHA-256 sidecar).
    pub fn start_verified_imaging(&self) {
        if !self.confirm_img_write {
            if let Ok(mut g) = self.shared.lock() {
                g.status = "CHẶN AN TOÀN: hãy tick xác nhận trước khi ghi tệp ảnh ổ đĩa (.img).".to_string();
            }
            return;
        }
        let source = self.img_source.trim().to_string();
        let dest = PathBuf::from(self.img_dest.trim());
        let limit_mb = self.img_limit_mb.clamp(4, 65_536);
        if source.is_empty() || self.img_dest.trim().is_empty() {
            return;
        }
        {
            let Ok(mut g) = self.shared.lock() else { return };
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.image_sha256.clear();
            g.status = format!(
                "Đang sao ảnh nguyên khối {source} ({limit_mb} MB) -> {} kèm băm SHA-256...",
                dest.display()
            );
        }
        self.cancel.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        thread::spawn(move || {
            let res = create_verified_image(&source, &dest, limit_mb, &cancel, |pct| {
                if let Ok(mut g) = shared.lock() {
                    g.progress_pct = pct;
                }
            });
            if let Ok(mut g) = shared.lock() {
                g.busy = false;
                g.progress_pct = 100.0;
                match res {
                    Ok((written_mb, sha, bad_blocks)) => {
                        g.image_sha256 = sha.clone();
                        g.status = format!(
                            "HOÀN TẤT SAO ẢNH ({written_mb:.1} MB · {bad_blocks} block lỗi) -> {} | SHA-256: {}...",
                            dest.display(),
                            &sha[..16.min(sha.len())]
                        );
                    }
                    Err(e) => g.status = format!("Lỗi sao ảnh ổ đĩa: {e}"),
                }
            }
        });
    }
}

fn run_surface_scan(
    source: &str,
    limit_mb: usize,
    cancel: &AtomicBool,
    shared: &Arc<Mutex<SharedForensics>>,
) -> String {
    let mut f = match File::open(source) {
        Ok(f) => f,
        Err(e) => {
            return format!(
                "Không mở được {source} (cần quyền Admin/root đối với ổ vật lý): {e}"
            );
        }
    };
    const BLOCK: usize = 1024 * 1024; // 1 MB per block
    let mut buf = vec![0u8; BLOCK];
    let t_start = Instant::now();
    let mut scanned = 0usize;
    let mut bad_cnt = 0usize;

    for blk in 0..limit_mb {
        if cancel.load(Ordering::Relaxed) {
            return format!("Đã dừng quét bề mặt tại {scanned}/{limit_mb} MB ({bad_cnt} block lỗi).");
        }
        let offset = (blk as u64) * (BLOCK as u64);
        let t0 = Instant::now();
        let read_res = f.read(&mut buf);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;

        let grade = match read_res {
            Ok(0) => break, // EOF reached cleanly
            Ok(_) => BlockGrade::from_ms(ms),
            Err(_) => {
                // Seek past unreadable bad sector so scan continues on failing HDD
                let _ = f.seek(SeekFrom::Start(offset + BLOCK as u64));
                BlockGrade::Bad
            }
        };
        if grade == BlockGrade::Bad {
            bad_cnt += 1;
        }
        scanned += 1;
        let elapsed = t_start.elapsed().as_secs_f64().max(0.001);
        let speed = (scanned as f64) / elapsed;

        if let Ok(mut g) = shared.lock() {
            g.progress_pct = ((scanned as f32) / (limit_mb as f32) * 100.0).min(100.0);
            g.surface.blocks_scanned = scanned;
            g.surface.speed_mb_s = speed;
            match grade {
                BlockGrade::Fast => g.surface.fast += 1,
                BlockGrade::Good => g.surface.good += 1,
                BlockGrade::Normal => g.surface.normal += 1,
                BlockGrade::Slow => g.surface.slow += 1,
                BlockGrade::Degraded => g.surface.degraded += 1,
                BlockGrade::Bad => g.surface.bad += 1,
            }
            // Cap visual heatmap cells at 4096 to keep UI ultra-fast at 60 FPS
            if g.surface.blocks.len() < 4096 {
                g.surface.blocks.push(grade);
            }
        }
    }
    let elapsed = t_start.elapsed().as_secs_f64().max(0.001);
    let avg = (scanned as f64) / elapsed;
    format!(
        "HOÀN TẤT QUÉT BỀ MẶT: {scanned} MB trong {elapsed:.1}s (TB {avg:.0} MB/s) — Block lỗi/Bad: {bad_cnt}"
    )
}

/// Pure-Rust file signature carver scanning a raw buffer (sector-aligned at 512 bytes)
/// for deleted/formatted JPG, PNG, PDF, ZIP/DOCX/XLSX, GIF, and MP4 files.
pub fn carve_signatures_in_buffer(
    data: &[u8],
    base_offset: u64,
    out_dir: Option<&Path>,
    max_files: usize,
    seq_start: &mut usize,
) -> Vec<CarvedFile> {
    let mut found = Vec::new();
    let mut pos = 0usize;
    let step = 512usize;
    let max_single = 16 * 1024 * 1024; // 16 MB safety cap per carved file

    while pos + 16 <= data.len() && found.len() < max_files {
        let slice = &data[pos..];
        let matched: Option<(&'static str, usize)> = if slice.starts_with(&[0xFF, 0xD8, 0xFF])
            && matches!(slice[3], 0xE0 | 0xE1 | 0xE2 | 0xDB | 0xFE)
        {
            // JPEG: locate EOI marker FF D9
            let end_limit = slice.len().min(max_single);
            slice[4..end_limit]
                .windows(2)
                .position(|w| w == [0xFF, 0xD9])
                .map(|i| ("jpg", i + 6))
        } else if slice.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            // PNG: locate IEND chunk + 4-byte CRC
            let end_limit = slice.len().min(max_single);
            slice[8..end_limit]
                .windows(8)
                .position(|w| w == [0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D'])
                .map(|i| ("png", (i + 20).min(end_limit)))
        } else if slice.starts_with(b"%PDF-") {
            // PDF: locate %%EOF marker
            let end_limit = slice.len().min(max_single);
            slice[5..end_limit]
                .windows(5)
                .position(|w| w == b"%%EOF")
                .map(|i| ("pdf", (i + 10).min(end_limit)))
        } else if slice.starts_with(&[0x50, 0x4B, 0x03, 0x04]) {
            // ZIP / DOCX / XLSX / PPTX: locate EOCD 50 4B 05 06 + 18-byte header
            let end_limit = slice.len().min(max_single);
            slice[4..end_limit]
                .windows(4)
                .position(|w| w == [0x50, 0x4B, 0x05, 0x06])
                .map(|i| ("zip", (i + 26).min(end_limit)))
        } else if slice.starts_with(b"GIF89a") || slice.starts_with(b"GIF87a") {
            let end_limit = slice.len().min(4 * 1024 * 1024);
            slice[6..end_limit]
                .iter()
                .rposition(|&b| b == 0x3B)
                .map(|i| ("gif", i + 7))
        } else if slice.len() >= 12 && &slice[4..8] == b"ftyp" {
            let box_sz = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize;
            if (16..=64).contains(&box_sz) {
                Some(("mp4", slice.len().min(4 * 1024 * 1024)))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((ext, len)) = matched {
            if len >= 64 {
                *seq_start += 1;
                let saved_path = if let Some(dir) = out_dir {
                    let sub = dir.join(ext);
                    if fs::create_dir_all(&sub).is_ok() {
                        let p = sub.join(format!("carved_{:04}.{ext}", *seq_start));
                        if fs::write(&p, &slice[..len]).is_ok() {
                            Some(p)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                found.push(CarvedFile {
                    kind: ext,
                    offset: base_offset + pos as u64,
                    size_bytes: len,
                    saved_path,
                });
                // Advance past the carved file aligned to 512-byte sector boundary
                let advance = len.div_ceil(step) * step;
                pos += advance.max(step);
                continue;
            }
        }
        pos += step;
    }
    found
}

pub fn carve_from_path<F: FnMut(f32)>(
    source: &str,
    out_dir: Option<&Path>,
    limit_mb: usize,
    max_files: usize,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(Vec<CarvedFile>, bool), String> {
    let mut f = File::open(source)
        .map_err(|e| format!("Không mở được {source} (cần quyền Admin/root với ổ vật lý): {e}"))?;
    const WINDOW: usize = 8 * 1024 * 1024; // 8 MB scan window
    let total_bytes = (limit_mb as u64) * 1024 * 1024;
    let mut scanned: u64 = 0;
    let mut seq = 0usize;
    let mut all = Vec::new();
    let mut buf = vec![0u8; WINDOW];
    let mut cancelled = false;

    while scanned < total_bytes && all.len() < max_files {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let to_read = ((total_bytes - scanned) as usize).min(WINDOW);
        let n = match f.read(&mut buf[..to_read]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => {
                scanned += 1024 * 1024;
                let _ = f.seek(SeekFrom::Start(scanned));
                continue;
            }
        };
        let remain = max_files.saturating_sub(all.len());
        let mut batch =
            carve_signatures_in_buffer(&buf[..n], scanned, out_dir, remain, &mut seq);
        all.append(&mut batch);
        scanned += n as u64;
        on_progress(((scanned as f32) / (total_bytes as f32) * 100.0).min(100.0));
    }
    Ok((all, cancelled))
}

pub fn create_verified_image<F: FnMut(f32)>(
    source: &str,
    dest: &Path,
    limit_mb: usize,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(f64, String, usize), String> {
    let mut src = File::open(source)
        .map_err(|e| format!("Không mở được nguồn {source}: {e}"))?;
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let mut dst = File::create(dest).map_err(|e| format!("Không tạo được tệp ảnh: {e}"))?;
    const CHUNK: usize = 4 * 1024 * 1024; // 4 MB streaming blocks
    let total_bytes = (limit_mb as u64) * 1024 * 1024;
    let mut buf = vec![0u8; CHUNK];
    let mut hasher = Sha256Hasher::new();
    let mut written: u64 = 0;
    let mut bad_blocks = 0usize;

    while written < total_bytes {
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(dest);
            return Err("Đã hủy sao ảnh theo yêu cầu người dùng.".to_string());
        }
        let to_read = ((total_bytes - written) as usize).min(CHUNK);
        let n = match src.read(&mut buf[..to_read]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => {
                // Zero-fill unreadable sector (ddrescue style) so imaging doesn't abort
                bad_blocks += 1;
                buf[..to_read].fill(0);
                let _ = src.seek(SeekFrom::Start(written + to_read as u64));
                to_read
            }
        };
        dst.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        hasher.update(&buf[..n]);
        written += n as u64;
        on_progress(((written as f32) / (total_bytes as f32) * 100.0).min(100.0));
    }
    dst.sync_all().map_err(|e| e.to_string())?;
    let sha = hasher.finalize_hex();
    let sha_path = PathBuf::from(format!("{}.sha256", dest.display()));
    let fname = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image.img".to_string());
    let _ = fs::write(&sha_path, format!("{sha}  {fname}\n"));
    Ok(((written as f64) / (1024.0 * 1024.0), sha, bad_blocks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_grade_classifies_latency_bands_accurately() {
        assert_eq!(BlockGrade::from_ms(1.2), BlockGrade::Fast);
        assert_eq!(BlockGrade::from_ms(12.0), BlockGrade::Good);
        assert_eq!(BlockGrade::from_ms(35.0), BlockGrade::Normal);
        assert_eq!(BlockGrade::from_ms(120.0), BlockGrade::Slow);
        assert_eq!(BlockGrade::from_ms(300.0), BlockGrade::Degraded);
        assert_eq!(BlockGrade::from_ms(650.0), BlockGrade::Bad);
    }

    #[test]
    fn carver_recovers_deleted_jpg_png_and_pdf_from_raw_sectors() {
        let mut raw = vec![0u8; 4096];
        // Sector 0: synthetic JPEG (FF D8 FF E0 ... FF D9)
        raw[0..4].copy_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0]);
        raw[120..122].copy_from_slice(&[0xFF, 0xD9]);
        // Sector 2 (offset 1024): synthetic PNG with IEND
        raw[1024..1032].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        raw[1100..1108].copy_from_slice(&[0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D']);
        // Sector 4 (offset 2048): synthetic PDF with %%EOF
        raw[2048..2053].copy_from_slice(b"%PDF-");
        raw[2150..2155].copy_from_slice(b"%%EOF");

        let mut seq = 0;
        let found = carve_signatures_in_buffer(&raw, 0, None, 10, &mut seq);
        let kinds: Vec<&str> = found.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, vec!["jpg", "png", "pdf"]);
    }

    #[test]
    fn verified_image_writes_img_and_matching_sha256_sidecar() {
        let tmp = std::env::temp_dir().join("rigkit_img_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("src.bin");
        let dst = tmp.join("out.img");
        fs::write(&src, vec![0x5Au8; 64 * 1024]).unwrap();

        let cancel = AtomicBool::new(false);
        let (mb, sha, bad) =
            create_verified_image(&src.to_string_lossy(), &dst, 4, &cancel, |_| {}).unwrap();
        assert!(mb > 0.0);
        assert_eq!(bad, 0);
        assert_eq!(sha.len(), 64);
        assert!(PathBuf::from(format!("{}.sha256", dst.display())).is_file());
        let _ = fs::remove_dir_all(&tmp);
    }
}
