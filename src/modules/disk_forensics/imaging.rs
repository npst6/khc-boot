use super::CarvedFile;
use crate::modules::platform::fmt_err;
use crate::modules::updater::Sha256Hasher;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Pure-Rust file signature carver scanning a raw buffer (sector-aligned at 512 bytes)
/// for deleted/formatted JPG, PNG, PDF, ZIP/DOCX/XLSX, GIF, and MP4 files.
#[cfg_attr(coverage_nightly, coverage(off))]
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
                .map(|i| {
                    let len = (i + 26).min(end_limit);
                    let probe = &slice[..len.min(4096)];
                    let ext = if probe.windows(5).any(|w| w == b"word/") {
                        "docx"
                    } else if probe.windows(3).any(|w| w == b"xl/") {
                        "xlsx"
                    } else if probe.windows(4).any(|w| w == b"ppt/") {
                        "pptx"
                    } else {
                        "zip"
                    };
                    (ext, len)
                })
        } else if slice.starts_with(b"SQLite format 3\0") && slice.len() >= 100 {
            let page_sz = u16::from_be_bytes([slice[16], slice[17]]) as usize;
            let page_sz = if page_sz == 1 { 65536 } else { page_sz };
            let page_cnt =
                u32::from_be_bytes([slice[28], slice[29], slice[30], slice[31]]) as usize;
            let est = page_sz.saturating_mul(page_cnt);
            if (512..=max_single).contains(&est) {
                Some(("sqlite", est.min(slice.len())))
            } else {
                None
            }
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

#[cfg_attr(coverage_nightly, coverage(off))]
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
        let mut batch = carve_signatures_in_buffer(&buf[..n], scanned, out_dir, remain, &mut seq);
        all.append(&mut batch);
        scanned += n as u64;
        on_progress(((scanned as f32) / (total_bytes as f32) * 100.0).min(100.0));
    }
    Ok((all, cancelled))
}

pub(super) fn format_carve_status(
    extract_files: bool,
    count: usize,
    saved: usize,
    cancelled: bool,
    dest: &Path,
) -> String {
    let tag = if cancelled {
        " (đã dừng theo yêu cầu)"
    } else {
        ""
    };
    if extract_files {
        format!(
            "HOÀN TẤT CARVING{tag}: phát hiện {count} tệp, đã khôi phục {saved} tệp vào {}!",
            dest.display()
        )
    } else {
        format!(
            "Quét thử hoàn tất{tag}: tìm thấy {count} tệp có thể khôi phục (JPG/PNG/PDF/ZIP/GIF/MP4)."
        )
    }
}

/// Hardware Abstraction Layer for sector-level raw disk imaging (enables deterministic bad-sector fault injection).
pub trait RawBlockReader {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize>;
}

impl RawBlockReader for File {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        self.seek(SeekFrom::Start(offset))?;
        self.read(buf)
    }
}

pub fn create_verified_image<F: FnMut(f32)>(
    source: &str,
    dest: &Path,
    limit_mb: usize,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(f64, String, usize), String> {
    let mut src = File::open(source).map_err(|e| format!("Không mở được nguồn {source}: {e}"))?;
    create_verified_image_from_reader(&mut src, dest, limit_mb, cancel, &mut on_progress)
}

pub fn create_verified_image_from_reader(
    src: &mut dyn RawBlockReader,
    dest: &Path,
    limit_mb: usize,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<(f64, String, usize), String> {
    dest.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(fs::create_dir_all)
        .transpose()
        .map_err(fmt_err)?;
    let mut dst = File::create(dest).map_err(fmt_err)?;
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
        let n = match src.read_at(written, &mut buf[..to_read]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => {
                // AUD-05: Step down to 4096-byte granularity instead of zero-filling the whole 4 MB chunk!
                const FINE: usize = 4096;
                let mut pos = 0usize;
                while pos < to_read {
                    let step = (to_read - pos).min(FINE);
                    let off = written + pos as u64;
                    match src.read_at(off, &mut buf[pos..pos + step]) {
                        Ok(k) if k > 0 => {
                            if k < step {
                                buf[pos + k..pos + step].fill(0);
                            }
                        }
                        _ => {
                            bad_blocks += 1;
                            buf[pos..pos + step].fill(0);
                        }
                    }
                    pos += step;
                }
                to_read
            }
        };
        dst.write_all(&buf[..n]).map_err(fmt_err)?;
        hasher.update(&buf[..n]);
        written += n as u64;
        on_progress(((written as f32) / (total_bytes.max(1) as f32) * 100.0).min(100.0));
    }
    dst.sync_all().map_err(fmt_err)?;
    let sha = hasher.finalize_hex();
    let sha_path = PathBuf::from(format!("{}.sha256", dest.display()));
    let fname = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(String::from("image.img"));
    let _ = fs::write(&sha_path, format!("{sha}  {fname}\n"));
    Ok(((written as f64) / (1024.0 * 1024.0), sha, bad_blocks))
}
