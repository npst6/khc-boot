use super::imaging::RawBlockReader;
use crate::modules::platform::fmt_err;
use crate::modules::updater::Sha256Hasher;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const MAGIC: &[u8; 8] = b"KHCIMG01";
const TRAILER_MAGIC: &[u8; 8] = b"KHCEND01";
const TAG_ZERO: u8 = 0x00;
const TAG_RAW: u8 = 0x01;
const TAG_RLE: u8 = 0x02;
const TAG_LZ4: u8 = 0x03;
const TAG_SAME: u8 = 0x04;
const TAG_EOF: u8 = 0xFF;
const CHUNK_SIZE: usize = 1024 * 1024; // 1 MiB streaming window

#[derive(Debug, Clone)]
pub struct CompressedImageReport {
    pub raw_bytes: u64,
    pub compressed_bytes: u64,
    pub zero_chunks: usize,
    pub lz4_chunks: usize,
    pub raw_chunks: usize,
    pub unchanged_chunks: usize,
    pub bad_blocks: usize,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct RestoreImageReport {
    pub restored_bytes: u64,
    pub sha256: String,
}

/// Pure-Rust PackBits-style byte RLE encoder (0 external crates).
/// Control byte `n`:
/// - `0..=127`: copy next `n + 1` literal bytes
/// - `128..=255`: repeat the next single byte `(257 - n)` times (2..=129 repeats)
#[cfg(test)]
pub fn rle_encode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 2 + 16);
    let mut i = 0usize;
    let len = input.len();
    while i < len {
        let mut run = 1usize;
        while i + run < len && run < 129 && input[i + run] == input[i] {
            run += 1;
        }
        if run >= 3 {
            out.push((257 - run) as u8);
            out.push(input[i]);
            i += run;
        } else {
            let lit_start = i;
            let mut lit_len = 0usize;
            while i < len && lit_len < 128 {
                if i + 2 < len && input[i] == input[i + 1] && input[i] == input[i + 2] {
                    break;
                }
                i += 1;
                lit_len += 1;
            }
            out.push((lit_len - 1) as u8);
            out.extend_from_slice(&input[lit_start..lit_start + lit_len]);
        }
    }
    out
}

/// Pure-Rust PackBits-style RLE decoder with strict output size bound.
pub fn rle_decode(input: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(expected_len);
    let mut i = 0usize;
    while i < input.len() {
        let ctrl = input[i];
        i += 1;
        if ctrl <= 127 {
            let count = (ctrl as usize) + 1;
            if i + count > input.len() || out.len() + count > expected_len {
                return Err("Dữ liệu RLE bị hỏng (literal vượt giới hạn).".to_string());
            }
            out.extend_from_slice(&input[i..i + count]);
            i += count;
        } else {
            let count = 257usize - (ctrl as usize);
            if i >= input.len() || out.len() + count > expected_len {
                return Err("Dữ liệu RLE bị hỏng (repeat vượt giới hạn).".to_string());
            }
            let val = input[i];
            i += 1;
            out.resize(out.len() + count, val);
        }
    }
    if out.len() != expected_len {
        return Err(format!(
            "Kích thước giải nén RLE không khớp ({} != {expected_len}).",
            out.len()
        ));
    }
    Ok(out)
}

#[inline]
fn lz4_hash4(data: &[u8], pos: usize) -> usize {
    let v = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
    ((v.wrapping_mul(2_654_435_761u32)) >> 20) as usize // 12-bit hash (4096 slots)
}

fn push_lz4_ext_len(out: &mut Vec<u8>, mut extra: usize) {
    while extra >= 255 {
        out.push(255);
        extra -= 255;
    }
    out.push(extra as u8);
}

/// Pure-Rust LZ4 Block compressor (0 external crates, 0 unsafe).
/// Delivers 2-5x better compression than RLE on OS/NTFS/executable data at high streaming speed.
pub fn lz4_compress(input: &[u8]) -> Vec<u8> {
    let len = input.len();
    let mut out = Vec::with_capacity(len / 2 + 32);
    if len == 0 {
        return out;
    }
    let mut table = vec![usize::MAX; 4096];
    let mut anchor = 0usize;
    let mut i = 0usize;
    let limit = len.saturating_sub(12);

    while i < limit {
        let h = lz4_hash4(input, i);
        let candidate = table[h];
        table[h] = i;

        if candidate != usize::MAX
            && i > candidate
            && i - candidate <= 65_535
            && input[candidate..candidate + 4] == input[i..i + 4]
        {
            let offset = (i - candidate) as u16;
            let mut mlen = 4usize;
            while i + mlen < len.saturating_sub(5) && input[candidate + mlen] == input[i + mlen] {
                mlen += 1;
            }
            let lit_len = i - anchor;
            let match_extra = mlen - 4;
            let token = ((lit_len.min(15) as u8) << 4) | (match_extra.min(15) as u8);
            out.push(token);
            if lit_len >= 15 {
                push_lz4_ext_len(&mut out, lit_len - 15);
            }
            out.extend_from_slice(&input[anchor..i]);
            out.extend_from_slice(&offset.to_le_bytes());
            if match_extra >= 15 {
                push_lz4_ext_len(&mut out, match_extra - 15);
            }
            i += mlen;
            anchor = i;
        } else {
            i += 1;
        }
    }

    // Emit final literals sequence
    let last_lit = len - anchor;
    let token = (last_lit.min(15) as u8) << 4;
    out.push(token);
    if last_lit >= 15 {
        push_lz4_ext_len(&mut out, last_lit - 15);
    }
    out.extend_from_slice(&input[anchor..len]);
    out
}

fn read_lz4_ext_len(input: &[u8], i: &mut usize, err_msg: &str) -> Result<usize, String> {
    let mut extra = 0usize;
    loop {
        if *i >= input.len() {
            return Err(err_msg.to_string());
        }
        let b = input[*i] as usize;
        *i += 1;
        extra += b;
        if b != 255 {
            return Ok(extra);
        }
    }
}

/// Pure-Rust LZ4 Block decompressor with strict bounds checking (handles overlapping back-refs).
pub fn lz4_decompress(input: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(expected_len);
    let mut i = 0usize;
    while i < input.len() {
        let token = input[i];
        i += 1;
        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            lit_len += read_lz4_ext_len(input, &mut i, "Dữ liệu LZ4 bị cắt cụt ở độ dài literal.")?;
        }
        if i + lit_len > input.len() || out.len() + lit_len > expected_len {
            return Err("Dữ liệu LZ4 bị hỏng (literal vượt giới hạn).".to_string());
        }
        out.extend_from_slice(&input[i..i + lit_len]);
        i += lit_len;
        if i == input.len() {
            break;
        }
        if i + 2 > input.len() {
            return Err("Dữ liệu LZ4 thiếu offset 2 byte.".to_string());
        }
        let offset = u16::from_le_bytes([input[i], input[i + 1]]) as usize;
        i += 2;
        if offset == 0 || offset > out.len() {
            return Err(format!("Offset LZ4 không hợp lệ: {offset}."));
        }
        let mut match_len = ((token & 0x0F) as usize) + 4;
        if (token & 0x0F) == 15 {
            match_len += read_lz4_ext_len(input, &mut i, "Dữ liệu LZ4 bị cắt cụt ở độ dài match.")?;
        }
        if out.len() + match_len > expected_len {
            return Err("Dữ liệu LZ4 bị hỏng (match vượt giới hạn).".to_string());
        }
        let start = out.len() - offset;
        for k in 0..match_len {
            let byte = out[start + k];
            out.push(byte);
        }
    }
    if out.len() != expected_len {
        return Err(format!(
            "Kích thước giải nén LZ4 không khớp ({} != {expected_len}).",
            out.len()
        ));
    }
    Ok(out)
}

fn read_chunk_resilient(
    src: &mut dyn RawBlockReader,
    offset: u64,
    buf: &mut [u8],
    bad_blocks: &mut usize,
) -> usize {
    match src.read_at(offset, buf) {
        Ok(n) => n,
        Err(_) => {
            const FINE: usize = 4096;
            let mut pos = 0usize;
            while pos < buf.len() {
                let step = (buf.len() - pos).min(FINE);
                match src.read_at(offset + pos as u64, &mut buf[pos..pos + step]) {
                    Ok(k) if k > 0 => {
                        if k < step {
                            buf[pos + k..pos + step].fill(0);
                        }
                    }
                    _ => {
                        *bad_blocks += 1;
                        buf[pos..pos + step].fill(0);
                    }
                }
                pos += step;
            }
            buf.len()
        }
    }
}

/// Stream a disk/partition into a compressed `.khcimg` archive (sparse zero-skip + LZ4 + SHA-256).
/// Automatically runs in Incremental mode (`TAG_SAME`) if a prior `<dest>.khcidx` chunk index exists.
pub fn create_compressed_image(
    source: &str,
    dest: &Path,
    limit_mb: usize,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<CompressedImageReport, String> {
    let mut src = File::open(source).map_err(|e| format!("Không mở được nguồn {source}: {e}"))?;
    let idx_path = PathBuf::from(format!("{}.khcidx", dest.display()));
    let base = load_chunk_index(&idx_path);
    let base_opt = (!base.is_empty()).then_some(base.as_slice());
    create_compressed_image_with_base(&mut src, dest, base_opt, limit_mb, cancel, on_progress)
}

#[cfg(test)]
pub fn create_compressed_image_from_reader(
    src: &mut dyn RawBlockReader,
    dest: &Path,
    limit_mb: usize,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<CompressedImageReport, String> {
    create_compressed_image_with_base(src, dest, None, limit_mb, cancel, on_progress)
}

/// Load a `.khcidx` chunk SHA-256 index file (1 hex hash per 1 MiB chunk) for incremental backups.
pub fn load_chunk_index(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .map(|s| s.lines().map(|l| l.trim().to_string()).collect())
        .unwrap_or_default()
}

/// Probes an NTFS volume at offset 0 and extracts the `$Bitmap` (MFT record #6) cluster allocation
/// table so `create_compressed_image_with_base` can skip unallocated/deleted-junk clusters
/// (Smart Sector-Only Backup — shrinks OS backups by 2-5x without losing a single live byte).
fn probe_ntfs_bitmap_from_reader(src: &mut dyn RawBlockReader) -> Option<(u64, Vec<u8>)> {
    let mut vbr = [0u8; 512];
    if src.read_at(0, &mut vbr).ok()? < 512 {
        return None;
    }
    let boot = super::ntfs::NtfsBootInfo::parse(&vbr).ok()?;
    let rec_sz = boot.mft_record_size;
    let mft6_off = boot
        .mft_lcn
        .saturating_mul(boot.cluster_size)
        .saturating_add(6u64.saturating_mul(rec_sz as u64));
    let mut rec = vec![0u8; rec_sz];
    if src.read_at(mft6_off, &mut rec).ok()? < rec_sz {
        return None;
    }
    if &rec[0..4] != b"FILE"
        || !super::ntfs::apply_ntfs_usa_fixup_with_sector(&mut rec, boot.bytes_per_sector as usize)
    {
        return None;
    }
    let mut off = u16::from_le_bytes([rec[20], rec[21]]) as usize;
    let mut bitmap: Option<Vec<u8>> = None;
    const MAX_BITMAP_BYTES: usize = 32 * 1024 * 1024; // covers up to 1 TB NTFS at 4 KB clusters

    while off + 16 <= rec.len() {
        let attr_type = u32::from_le_bytes(rec[off..off + 4].try_into().ok()?);
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len = u32::from_le_bytes(rec[off + 4..off + 8].try_into().ok()?) as usize;
        if attr_len < 16 || off + attr_len > rec.len() {
            break;
        }
        let non_resident = rec[off + 8];
        let name_len = rec[off + 9];
        if attr_type == 0x80 && name_len == 0 {
            if non_resident == 0 && attr_len >= 22 {
                let val_len = u32::from_le_bytes(rec[off + 16..off + 20].try_into().ok()?) as usize;
                let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
                if off + val_off + val_len <= off + attr_len && val_len > 0 {
                    bitmap = Some(rec[off + val_off..off + val_off + val_len].to_vec());
                }
            } else if non_resident != 0 && attr_len >= 56 {
                let run_off = u16::from_le_bytes([rec[off + 32], rec[off + 33]]) as usize;
                let data_sz = u64::from_le_bytes(rec[off + 48..off + 56].try_into().ok()?) as usize;
                if data_sz > 0 && data_sz <= MAX_BITMAP_BYTES && off + run_off < off + attr_len {
                    let runs =
                        super::ntfs::decode_ntfs_runlist(&rec[off + run_off..off + attr_len]);
                    let mut out = Vec::with_capacity(data_sz);
                    let mut ok = true;
                    for (lcn, count) in runs {
                        if out.len() >= data_sz {
                            break;
                        }
                        if lcn <= 0 || count == 0 {
                            continue;
                        }
                        let run_off_bytes = (lcn as u64).saturating_mul(boot.cluster_size);
                        let need = ((count.saturating_mul(boot.cluster_size)) as usize)
                            .min(data_sz - out.len());
                        let mut tmp = vec![0u8; need];
                        if src.read_at(run_off_bytes, &mut tmp).ok().unwrap_or(0) < need {
                            ok = false;
                            break;
                        }
                        out.extend_from_slice(&tmp);
                    }
                    if ok && out.len() == data_sz {
                        bitmap = Some(out);
                    }
                }
            }
            break;
        }
        off += attr_len;
    }
    bitmap.map(|bm| (boot.cluster_size, bm))
}

/// Zeroes out unallocated NTFS clusters (where `$Bitmap` bit == 0) inside `chunk` before compression,
/// turning stale deleted junk into pure `TAG_ZERO` runs while preserving cluster 0 (VBR) unconditionally.
pub fn zero_free_ntfs_clusters(
    chunk: &mut [u8],
    chunk_offset: u64,
    cluster_size: u64,
    bitmap: &[u8],
) {
    if cluster_size == 0 || bitmap.is_empty() {
        return;
    }
    let cs = cluster_size as usize;
    let first_cluster = chunk_offset / cluster_size;
    let end_cluster = (chunk_offset + chunk.len() as u64).div_ceil(cluster_size);
    for lcn in first_cluster..end_cluster {
        if lcn == 0 {
            continue; // always preserve NTFS Boot Sector
        }
        let byte_idx = (lcn / 8) as usize;
        let bit_mask = 1u8 << (lcn % 8);
        let allocated = bitmap
            .get(byte_idx)
            .map(|&b| (b & bit_mask) != 0)
            .unwrap_or(true);
        if !allocated {
            let cl_start = lcn.saturating_mul(cluster_size);
            let cl_end = cl_start.saturating_add(cluster_size);
            let s = cl_start.saturating_sub(chunk_offset) as usize;
            let e = cl_end.saturating_sub(chunk_offset).min(chunk.len() as u64) as usize;
            if s < e && e - s <= cs {
                chunk[s..e].fill(0);
            }
        }
    }
}

/// Stream a disk/partition into a compressed `.khcimg` archive (Full or Incremental when `base_index` is given).
/// Automatically uses Smart NTFS `$Bitmap` skipping on NTFS partitions to discard unallocated junk.
/// Always writes a `.khcidx` chunk-hash sidecar so subsequent runs can skip unchanged 1 MiB blocks (`TAG_SAME`).
pub fn create_compressed_image_with_base(
    src: &mut dyn RawBlockReader,
    dest: &Path,
    base_index: Option<&[String]>,
    limit_mb: usize,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<CompressedImageReport, String> {
    dest.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(fs::create_dir_all)
        .transpose()
        .map_err(fmt_err)?;
    let mut dst = File::create(dest).map_err(fmt_err)?;
    let total_bytes = (limit_mb as u64) * 1024 * 1024;
    let mut header = [0u8; 12];
    header[..8].copy_from_slice(MAGIC);
    header[8..12].copy_from_slice(&(CHUNK_SIZE as u32).to_le_bytes());
    dst.write_all(&header).map_err(fmt_err)?;

    let ntfs_bitmap = probe_ntfs_bitmap_from_reader(src);
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut hasher = Sha256Hasher::new();
    let mut chunk_hashes = Vec::new();
    let mut raw_bytes: u64 = 0;
    let mut compressed_bytes: u64 = header.len() as u64;
    let mut zero_chunks = 0usize;
    let mut lz4_chunks = 0usize;
    let mut raw_chunks = 0usize;
    let mut unchanged_chunks = 0usize;
    let mut bad_blocks = 0usize;
    let mut chunk_idx = 0usize;

    while raw_bytes < total_bytes {
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(dest);
            return Err("Đã hủy sao ảnh nén theo yêu cầu người dùng.".to_string());
        }
        let to_read = ((total_bytes - raw_bytes) as usize).min(CHUNK_SIZE);
        let n = read_chunk_resilient(src, raw_bytes, &mut buf[..to_read], &mut bad_blocks);
        if n == 0 {
            break;
        }
        if let Some((cluster_size, ref bitmap)) = ntfs_bitmap {
            zero_free_ntfs_clusters(&mut buf[..n], raw_bytes, cluster_size, bitmap);
        }
        let slice = &buf[..n];
        hasher.update(slice);
        let mut ch = Sha256Hasher::new();
        ch.update(slice);
        let chunk_sha = ch.finalize_hex();

        let is_same = base_index
            .and_then(|idx| idx.get(chunk_idx))
            .is_some_and(|prev| prev == &chunk_sha);
        chunk_hashes.push(chunk_sha);
        chunk_idx += 1;

        if is_same {
            dst.write_all(&[TAG_SAME]).map_err(fmt_err)?;
            dst.write_all(&(n as u32).to_le_bytes()).map_err(fmt_err)?;
            compressed_bytes += 5;
            unchanged_chunks += 1;
        } else if slice.iter().all(|&b| b == 0) {
            dst.write_all(&[TAG_ZERO]).map_err(fmt_err)?;
            dst.write_all(&(n as u32).to_le_bytes()).map_err(fmt_err)?;
            compressed_bytes += 5;
            zero_chunks += 1;
        } else {
            let encoded = lz4_compress(slice);
            if encoded.len() + 4 < n {
                dst.write_all(&[TAG_LZ4]).map_err(fmt_err)?;
                dst.write_all(&(n as u32).to_le_bytes()).map_err(fmt_err)?;
                dst.write_all(&(encoded.len() as u32).to_le_bytes())
                    .map_err(fmt_err)?;
                dst.write_all(&encoded).map_err(fmt_err)?;
                compressed_bytes += 9 + encoded.len() as u64;
                lz4_chunks += 1;
            } else {
                dst.write_all(&[TAG_RAW]).map_err(fmt_err)?;
                dst.write_all(&(n as u32).to_le_bytes()).map_err(fmt_err)?;
                dst.write_all(slice).map_err(fmt_err)?;
                compressed_bytes += 5 + n as u64;
                raw_chunks += 1;
            }
        }
        raw_bytes += n as u64;
        on_progress(((raw_bytes as f32) / (total_bytes.max(1) as f32) * 100.0).min(100.0));
    }

    let sha_hex = hasher.finalize_hex();
    dst.write_all(&[TAG_EOF]).map_err(fmt_err)?;
    dst.write_all(TRAILER_MAGIC).map_err(fmt_err)?;
    dst.write_all(&raw_bytes.to_le_bytes()).map_err(fmt_err)?;
    dst.write_all(sha_hex.as_bytes()).map_err(fmt_err)?;
    dst.sync_all().map_err(fmt_err)?;
    compressed_bytes += 1 + 8 + 8 + 64;

    let sha_path = PathBuf::from(format!("{}.sha256", dest.display()));
    let idx_path = PathBuf::from(format!("{}.khcidx", dest.display()));
    let fname = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(String::from("image.khcimg"));
    let _ = fs::write(&sha_path, format!("{sha_hex}  {fname} (raw)\n"));
    let _ = fs::write(&idx_path, chunk_hashes.join("\n"));

    Ok(CompressedImageReport {
        raw_bytes,
        compressed_bytes,
        zero_chunks,
        lz4_chunks,
        raw_chunks,
        unchanged_chunks,
        bad_blocks,
        sha256: sha_hex,
    })
}

fn read_u32_le(r: &mut dyn Read) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(fmt_err)?;
    Ok(u32::from_le_bytes(b))
}

/// Restore (or verify when `dest` is `None`) a `.khcimg` archive with fail-closed SHA-256 verification.
#[cfg(test)]
pub fn restore_or_verify_khc_image(
    src_img: &Path,
    dest: Option<&Path>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<RestoreImageReport, String> {
    restore_or_verify_khc_image_with_base(src_img, None, dest, cancel, on_progress)
}

/// Restore (or verify when `dest` is `None`) a full or incremental `.khcimg` archive.
/// When the archive contains `TAG_SAME` chunks (incremental backup), `base_raw` supplies the unchanged
/// 1 MiB chunks at matching byte offsets, and the final full-disk SHA-256 is verified fail-closed.
pub fn restore_or_verify_khc_image_with_base(
    src_img: &Path,
    base_raw: Option<&Path>,
    dest: Option<&Path>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<RestoreImageReport, String> {
    let mut src =
        File::open(src_img).map_err(|e| format!("Không mở được ảnh {}: {e}", src_img.display()))?;
    let mut base_file = match base_raw {
        Some(bp) => Some(
            File::open(bp)
                .map_err(|e| format!("Không mở được ảnh gốc base {}: {e}", bp.display()))?,
        ),
        None => None,
    };
    let total_file_len = src.metadata().map(|m| m.len()).unwrap_or(1).max(1);
    let mut header = [0u8; 12];
    src.read_exact(&mut header).map_err(fmt_err)?;
    if &header[..8] != MAGIC {
        return Err("Tệp không phải định dạng ảnh nén KHCIMG01 hợp lệ.".to_string());
    }
    let max_chunk = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
    if max_chunk == 0 || max_chunk > 16 * 1024 * 1024 {
        return Err(format!(
            "Kích thước chunk trong header không hợp lệ: {max_chunk}."
        ));
    }

    let mut out_file = match dest {
        Some(p) => {
            p.parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map(fs::create_dir_all)
                .transpose()
                .map_err(fmt_err)?;
            Some(File::create(p).map_err(fmt_err)?)
        }
        None => None,
    };

    let mut hasher = Sha256Hasher::new();
    let mut restored_bytes: u64 = 0;
    let mut consumed: u64 = 12;
    let zero_buf = vec![0u8; max_chunk.min(CHUNK_SIZE)];

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Đã hủy khôi phục ảnh theo yêu cầu người dùng.".to_string());
        }
        let mut tag = [0u8; 1];
        src.read_exact(&mut tag).map_err(fmt_err)?;
        consumed += 1;

        match tag[0] {
            TAG_ZERO => {
                let raw_len = read_u32_le(&mut src)? as usize;
                consumed += 4;
                if raw_len > max_chunk {
                    return Err("Chunk ZERO vượt quá kích thước tối đa.".to_string());
                }
                let mut left = raw_len;
                while left > 0 {
                    let step = left.min(zero_buf.len());
                    hasher.update(&zero_buf[..step]);
                    if let Some(f) = out_file.as_mut() {
                        f.write_all(&zero_buf[..step]).map_err(fmt_err)?;
                    }
                    left -= step;
                }
                restored_bytes += raw_len as u64;
            }
            TAG_RAW => {
                let raw_len = read_u32_le(&mut src)? as usize;
                consumed += 4 + raw_len as u64;
                if raw_len > max_chunk {
                    return Err("Chunk RAW vượt quá kích thước tối đa.".to_string());
                }
                let mut raw = vec![0u8; raw_len];
                src.read_exact(&mut raw).map_err(fmt_err)?;
                hasher.update(&raw);
                if let Some(f) = out_file.as_mut() {
                    f.write_all(&raw).map_err(fmt_err)?;
                }
                restored_bytes += raw_len as u64;
            }
            TAG_RLE | TAG_LZ4 => {
                let raw_len = read_u32_le(&mut src)? as usize;
                let enc_len = read_u32_le(&mut src)? as usize;
                consumed += 8 + enc_len as u64;
                if raw_len > max_chunk || enc_len > max_chunk * 2 {
                    return Err("Chunk nén vượt quá kích thước tối đa.".to_string());
                }
                let mut enc = vec![0u8; enc_len];
                src.read_exact(&mut enc).map_err(fmt_err)?;
                let raw = if tag[0] == TAG_LZ4 {
                    lz4_decompress(&enc, raw_len)?
                } else {
                    rle_decode(&enc, raw_len)?
                };
                hasher.update(&raw);
                if let Some(f) = out_file.as_mut() {
                    f.write_all(&raw).map_err(fmt_err)?;
                }
                restored_bytes += raw_len as u64;
            }
            TAG_SAME => {
                let raw_len = read_u32_le(&mut src)? as usize;
                consumed += 4;
                if raw_len > max_chunk {
                    return Err("Chunk SAME vượt quá kích thước tối đa.".to_string());
                }
                let Some(bf) = base_file.as_mut() else {
                    return Err(
                        "Ảnh tăng dần (.khcimg) chứa chunk SAME: cần chỉ định ảnh gốc (base raw) để ghép khôi phục."
                            .to_string(),
                    );
                };
                let mut raw = vec![0u8; raw_len];
                bf.seek(SeekFrom::Start(restored_bytes)).map_err(fmt_err)?;
                bf.read_exact(&mut raw).map_err(fmt_err)?;
                hasher.update(&raw);
                if let Some(f) = out_file.as_mut() {
                    f.write_all(&raw).map_err(fmt_err)?;
                }
                restored_bytes += raw_len as u64;
            }
            TAG_EOF => {
                let mut trailer = [0u8; 8 + 8 + 64];
                src.read_exact(&mut trailer).map_err(fmt_err)?;
                if &trailer[..8] != TRAILER_MAGIC {
                    return Err("Thiếu chữ ký kết thúc KHCEND01 (tệp ảnh bị cắt cụt).".to_string());
                }
                let expected_bytes = u64::from_le_bytes([
                    trailer[8],
                    trailer[9],
                    trailer[10],
                    trailer[11],
                    trailer[12],
                    trailer[13],
                    trailer[14],
                    trailer[15],
                ]);
                let expected_sha = String::from_utf8_lossy(&trailer[16..80]).into_owned();
                let actual_sha = hasher.finalize_hex();
                if expected_bytes != restored_bytes || actual_sha != expected_sha {
                    return Err(format!(
                        "CHẶN TOÀN VẸN: SHA-256 hoặc kích thước không khớp! Kỳ vọng {expected_sha} ({expected_bytes}B), thực tế {actual_sha} ({restored_bytes}B)."
                    ));
                }
                if let Some(f) = out_file.as_mut() {
                    f.sync_all().map_err(fmt_err)?;
                }
                on_progress(100.0);
                return Ok(RestoreImageReport {
                    restored_bytes,
                    sha256: actual_sha,
                });
            }
            other => {
                return Err(format!(
                    "Mã chunk không hợp lệ trong .khcimg: 0x{other:02X}."
                ));
            }
        }
        on_progress(((consumed as f32) / (total_file_len as f32) * 99.0).min(99.0));
    }
}

#[derive(Debug, Clone)]
struct ChunkIndexEntry {
    raw_offset: u64,
    raw_len: usize,
    file_offset: u64,
    enc_len: usize,
    tag: u8,
}

/// Random-access virtual disk reader over a compressed `.khcimg` archive (full or incremental).
/// Builds a lightweight chunk offset index without decompressing the archive, then decompresses
/// at most one 1 MiB chunk on demand with a 1-chunk LRU slot — zero kernel drivers required.
pub struct KhcImageReader {
    src: File,
    base: Option<File>,
    chunks: Vec<ChunkIndexEntry>,
    pub total_raw_bytes: u64,
    cached_idx: Option<usize>,
    cached_buf: Vec<u8>,
}

impl KhcImageReader {
    pub fn open(src_img: &Path, base_raw: Option<&Path>) -> Result<Self, String> {
        let mut src = File::open(src_img)
            .map_err(|e| format!("Không mở được ảnh {}: {e}", src_img.display()))?;
        let base = match base_raw {
            Some(bp) => Some(
                File::open(bp)
                    .map_err(|e| format!("Không mở được ảnh gốc base {}: {e}", bp.display()))?,
            ),
            None => None,
        };
        let mut header = [0u8; 12];
        src.read_exact(&mut header).map_err(fmt_err)?;
        if &header[..8] != MAGIC {
            return Err("Tệp không phải định dạng ảnh nén KHCIMG01 hợp lệ.".to_string());
        }
        let max_chunk = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
        if max_chunk == 0 || max_chunk > 16 * 1024 * 1024 {
            return Err(format!("Kích thước chunk không hợp lệ: {max_chunk}."));
        }

        let mut chunks = Vec::new();
        let mut raw_offset: u64 = 0;
        let mut file_pos: u64 = 12;

        loop {
            let mut tag = [0u8; 1];
            src.read_exact(&mut tag).map_err(fmt_err)?;
            file_pos += 1;
            match tag[0] {
                TAG_ZERO | TAG_SAME => {
                    let raw_len = read_u32_le(&mut src)? as usize;
                    file_pos += 4;
                    if raw_len > max_chunk {
                        return Err("Chunk ZERO/SAME vượt kích thước tối đa.".to_string());
                    }
                    chunks.push(ChunkIndexEntry {
                        raw_offset,
                        raw_len,
                        file_offset: file_pos,
                        enc_len: 0,
                        tag: tag[0],
                    });
                    raw_offset += raw_len as u64;
                }
                TAG_RAW => {
                    let raw_len = read_u32_le(&mut src)? as usize;
                    file_pos += 4;
                    if raw_len > max_chunk {
                        return Err("Chunk RAW vượt kích thước tối đa.".to_string());
                    }
                    chunks.push(ChunkIndexEntry {
                        raw_offset,
                        raw_len,
                        file_offset: file_pos,
                        enc_len: raw_len,
                        tag: TAG_RAW,
                    });
                    src.seek(SeekFrom::Current(raw_len as i64))
                        .map_err(fmt_err)?;
                    file_pos += raw_len as u64;
                    raw_offset += raw_len as u64;
                }
                TAG_RLE | TAG_LZ4 => {
                    let raw_len = read_u32_le(&mut src)? as usize;
                    let enc_len = read_u32_le(&mut src)? as usize;
                    file_pos += 8;
                    if raw_len > max_chunk || enc_len > max_chunk * 2 {
                        return Err("Chunk nén vượt kích thước tối đa.".to_string());
                    }
                    chunks.push(ChunkIndexEntry {
                        raw_offset,
                        raw_len,
                        file_offset: file_pos,
                        enc_len,
                        tag: tag[0],
                    });
                    src.seek(SeekFrom::Current(enc_len as i64))
                        .map_err(fmt_err)?;
                    file_pos += enc_len as u64;
                    raw_offset += raw_len as u64;
                }
                TAG_EOF => break,
                other => {
                    return Err(format!(
                        "Mã chunk không hợp lệ trong .khcimg: 0x{other:02X}."
                    ));
                }
            }
        }

        Ok(Self {
            src,
            base,
            chunks,
            total_raw_bytes: raw_offset,
            cached_idx: None,
            cached_buf: Vec::new(),
        })
    }

    fn load_chunk(&mut self, idx: usize) -> Result<&[u8], String> {
        if self.cached_idx == Some(idx) {
            return Ok(&self.cached_buf);
        }
        let c = self.chunks[idx].clone();
        let data = match c.tag {
            TAG_ZERO => vec![0u8; c.raw_len],
            TAG_RAW => {
                self.src
                    .seek(SeekFrom::Start(c.file_offset))
                    .map_err(fmt_err)?;
                let mut raw = vec![0u8; c.raw_len];
                self.src.read_exact(&mut raw).map_err(fmt_err)?;
                raw
            }
            TAG_RLE | TAG_LZ4 => {
                self.src
                    .seek(SeekFrom::Start(c.file_offset))
                    .map_err(fmt_err)?;
                let mut enc = vec![0u8; c.enc_len];
                self.src.read_exact(&mut enc).map_err(fmt_err)?;
                if c.tag == TAG_LZ4 {
                    lz4_decompress(&enc, c.raw_len)?
                } else {
                    rle_decode(&enc, c.raw_len)?
                }
            }
            TAG_SAME => {
                let Some(bf) = self.base.as_mut() else {
                    return Err(
                        "Ảnh tăng dần chứa chunk SAME: cần chỉ định ảnh gốc (base raw) để duyệt tệp."
                            .to_string(),
                    );
                };
                bf.seek(SeekFrom::Start(c.raw_offset)).map_err(fmt_err)?;
                let mut raw = vec![0u8; c.raw_len];
                bf.read_exact(&mut raw).map_err(fmt_err)?;
                raw
            }
            _ => return Err("Chunk không hợp lệ.".to_string()),
        };
        self.cached_buf = data;
        self.cached_idx = Some(idx);
        Ok(&self.cached_buf)
    }

    /// Reads bytes from the virtual uncompressed disk starting at `offset`.
    pub fn read_at(&mut self, mut offset: u64, out: &mut [u8]) -> Result<usize, String> {
        if offset >= self.total_raw_bytes || out.is_empty() {
            return Ok(0);
        }
        let mut written = 0usize;
        while written < out.len() && offset < self.total_raw_bytes {
            let idx = match self.chunks.binary_search_by_key(&offset, |c| c.raw_offset) {
                Ok(i) => i,
                Err(0) => break,
                Err(i) => i - 1,
            };
            let chunk_start = self.chunks[idx].raw_offset;
            let chunk_len = self.chunks[idx].raw_len as u64;
            if offset >= chunk_start + chunk_len {
                break;
            }
            let in_chunk = (offset - chunk_start) as usize;
            let buf = self.load_chunk(idx)?;
            let avail = buf.len().saturating_sub(in_chunk);
            let take = avail.min(out.len() - written);
            if take == 0 {
                break;
            }
            out[written..written + take].copy_from_slice(&buf[in_chunk..in_chunk + take]);
            written += take;
            offset += take as u64;
        }
        Ok(written)
    }
}

/// File entry discovered inside a `.khcimg` NTFS backup image for single-file browsing & extraction.
#[derive(Debug, Clone)]
pub struct KhcImageFileEntry {
    pub record_id: u64,
    pub rel_path: String,
    pub size_bytes: u64,
    pub is_deleted: bool,
    pub part_offset: u64,
    pub cluster_size: u64,
    pub resident_data: Option<Vec<u8>>,
    pub data_runs: Vec<(i64, u64)>,
}

fn find_ntfs_partition_offset(reader: &mut KhcImageReader) -> Result<u64, String> {
    let mut sec0 = [0u8; 512];
    if reader.read_at(0, &mut sec0)? < 512 {
        return Err("Ảnh .khcimg quá nhỏ để chứa phân vùng NTFS.".to_string());
    }
    if &sec0[3..11] == b"NTFS    " {
        return Ok(0);
    }
    // Check GPT header at LBA 1
    let mut lba1 = [0u8; 512];
    if reader.read_at(512, &mut lba1)? == 512 && &lba1[0..8] == b"EFI PART" {
        let part_lba = u64::from_le_bytes(lba1[72..80].try_into().unwrap_or([0; 8]));
        let num_entries = u32::from_le_bytes(lba1[80..84].try_into().unwrap_or([0; 4])).min(128);
        let entry_sz = u32::from_le_bytes(lba1[84..88].try_into().unwrap_or([0; 4])) as usize;
        if (128..=512).contains(&entry_sz) {
            let mut ent = vec![0u8; entry_sz];
            let mut vbr = [0u8; 512];
            for i in 0..num_entries as u64 {
                let off = part_lba
                    .saturating_mul(512)
                    .saturating_add(i.saturating_mul(entry_sz as u64));
                if reader.read_at(off, &mut ent)? < entry_sz {
                    break;
                }
                if ent[0..16].iter().all(|&b| b == 0) {
                    continue;
                }
                let first_lba = u64::from_le_bytes(ent[32..40].try_into().unwrap_or([0; 8]));
                let part_off = first_lba.saturating_mul(512);
                if reader.read_at(part_off, &mut vbr)? == 512 && &vbr[3..11] == b"NTFS    " {
                    return Ok(part_off);
                }
            }
        }
    }
    // Check MBR partition table (4 primary entries at offset 446)
    if sec0[510] == 0x55 && sec0[511] == 0xAA {
        let mut vbr = [0u8; 512];
        for i in 0..4usize {
            let e = &sec0[446 + i * 16..446 + (i + 1) * 16];
            let ptype = e[4];
            if ptype == 0 || ptype == 0xEE {
                continue;
            }
            let first_lba = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as u64;
            let part_off = first_lba.saturating_mul(512);
            if part_off > 0
                && reader.read_at(part_off, &mut vbr)? == 512
                && &vbr[3..11] == b"NTFS    "
            {
                return Ok(part_off);
            }
        }
    }
    Err("Không tìm thấy phân vùng NTFS trong ảnh .khcimg (hỗ trợ ảnh phân vùng NTFS trực tiếp, GPT hoặc MBR).".to_string())
}

struct ParsedMftFile {
    parent_ref: u64,
    name: String,
    size_bytes: u64,
    is_deleted: bool,
    resident_data: Option<Vec<u8>>,
    data_runs: Vec<(i64, u64)>,
}

fn parse_mft_any_file_record(raw_rec: &[u8], sector_bytes: usize) -> Option<ParsedMftFile> {
    if raw_rec.len() < 48 || &raw_rec[0..4] != b"FILE" {
        return None;
    }
    let mut rec_owned = raw_rec.to_vec();
    if !super::ntfs::apply_ntfs_usa_fixup_with_sector(&mut rec_owned, sector_bytes) {
        return None;
    }
    let rec = rec_owned.as_slice();
    let flags = u16::from_le_bytes([rec[22], rec[23]]);
    if (flags & 0x0002) != 0 {
        return None; // skip directories (handled separately for tree reconstruction)
    }
    let is_deleted = (flags & 0x0001) == 0;
    let mut off = u16::from_le_bytes([rec[20], rec[21]]) as usize;
    let mut best_name: Option<(u8, u64, String)> = None;
    let mut size_bytes: u64 = 0;
    let mut resident_data: Option<Vec<u8>> = None;
    let mut data_runs: Vec<(i64, u64)> = Vec::new();

    while off + 16 <= rec.len() {
        let attr_type = u32::from_le_bytes(rec[off..off + 4].try_into().ok()?);
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len = u32::from_le_bytes(rec[off + 4..off + 8].try_into().ok()?) as usize;
        if attr_len < 16 || off + attr_len > rec.len() {
            break;
        }
        let non_resident = rec[off + 8];
        let name_len = rec[off + 9];
        if attr_type == 0x30 && non_resident == 0 && attr_len >= 22 {
            let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
            let body = off + val_off;
            let fn_len = if body + 66 <= off + attr_len {
                rec[body + 64] as usize
            } else {
                0
            };
            if fn_len > 0 && body + 66 + fn_len * 2 <= off + attr_len {
                let parent_ref = u64::from_le_bytes([
                    rec[body],
                    rec[body + 1],
                    rec[body + 2],
                    rec[body + 3],
                    rec[body + 4],
                    rec[body + 5],
                    0,
                    0,
                ]);
                let ns = rec[body + 65];
                let mut utf16 = Vec::with_capacity(fn_len);
                for j in 0..fn_len {
                    let p = body + 66 + j * 2;
                    utf16.push(u16::from_le_bytes([rec[p], rec[p + 1]]));
                }
                let name = String::from_utf16_lossy(&utf16);
                let prefer = !name.starts_with('$')
                    && best_name
                        .as_ref()
                        .map(|(old_ns, _, _)| *old_ns == 2 && ns != 2)
                        .unwrap_or(true);
                if prefer {
                    best_name = Some((ns, parent_ref, name));
                }
            }
        } else if attr_type == 0x80 && name_len == 0 {
            if non_resident == 0 && attr_len >= 22 {
                let val_len = u32::from_le_bytes(rec[off + 16..off + 20].try_into().ok()?) as usize;
                let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
                if off + val_off + val_len <= off + attr_len {
                    size_bytes = val_len as u64;
                    resident_data = Some(rec[off + val_off..off + val_off + val_len].to_vec());
                }
            } else if non_resident != 0 && attr_len >= 56 {
                let run_off = u16::from_le_bytes([rec[off + 32], rec[off + 33]]) as usize;
                size_bytes = u64::from_le_bytes(rec[off + 48..off + 56].try_into().ok()?);
                if off + run_off < off + attr_len {
                    data_runs =
                        super::ntfs::decode_ntfs_runlist(&rec[off + run_off..off + attr_len]);
                }
            }
        }
        off += attr_len;
    }

    let (_, parent_ref, name) = best_name?;
    if name.starts_with('$') || (resident_data.is_none() && data_runs.is_empty()) {
        return None;
    }
    Some(ParsedMftFile {
        parent_ref,
        name,
        size_bytes,
        is_deleted,
        resident_data,
        data_runs,
    })
}

/// Browses files (both active and deleted) inside a `.khcimg` backup archive without full restore.
/// Supports NTFS volumes (direct, GPT, or MBR) with original folder tree; automatically falls back
/// to 26-format Deep RAW Carving directly over `.khcimg` when NTFS/MFT is missing or overwritten.
pub fn browse_khc_image_files(
    src_img: &Path,
    base_raw: Option<&Path>,
    filter: &str,
    max_records: usize,
) -> Result<Vec<KhcImageFileEntry>, String> {
    let mut reader = KhcImageReader::open(src_img, base_raw)?;
    let flt = filter.trim().to_ascii_lowercase();
    let part_offset = match find_ntfs_partition_offset(&mut reader) {
        Ok(off) => off,
        Err(_) => {
            // Deep RAW Carver fallback for FAT32/exFAT/corrupted/overwritten .khcimg archives
            let scan_limit = reader.total_raw_bytes.min(64 * 1024 * 1024);
            let mut offset = 0u64;
            let mut buf = vec![0u8; 4 * 1024 * 1024];
            let mut seq = 0usize;
            let mut carved_out = Vec::new();
            while offset < scan_limit && carved_out.len() < 200 {
                let want = ((scan_limit - offset) as usize).min(buf.len());
                let got = reader.read_at(offset, &mut buf[..want])?;
                if got == 0 {
                    break;
                }
                let batch = super::imaging::carve_signatures_in_buffer(
                    &buf[..got],
                    offset,
                    None,
                    200 - carved_out.len(),
                    &mut seq,
                );
                for cf in batch {
                    let rel_path = format!(
                        "RAW_Carved/{}/carved_{:04}.{}",
                        cf.kind,
                        carved_out.len() + 1,
                        cf.kind
                    );
                    if !flt.is_empty() && !rel_path.to_ascii_lowercase().contains(&flt) {
                        continue;
                    }
                    carved_out.push(KhcImageFileEntry {
                        record_id: cf.offset,
                        rel_path,
                        size_bytes: cf.size_bytes as u64,
                        is_deleted: true,
                        part_offset: cf.offset,
                        cluster_size: 1,
                        resident_data: None,
                        data_runs: vec![(0, cf.size_bytes as u64)],
                    });
                }
                offset += got as u64;
            }
            return Ok(carved_out);
        }
    };
    let mut vbr = [0u8; 512];
    reader.read_at(part_offset, &mut vbr)?;
    let boot = super::ntfs::NtfsBootInfo::parse(&vbr)?;
    let mft_offset = part_offset.saturating_add(boot.mft_lcn.saturating_mul(boot.cluster_size));
    let rec_sz = boot.mft_record_size;
    let sector_sz = boot.bytes_per_sector as usize;
    let cap = max_records.clamp(16, 100_000);

    let mut dir_map = std::collections::HashMap::<u64, (u64, String)>::new();
    let mut raw_files: Vec<(u64, ParsedMftFile)> = Vec::new();
    let mut rec_buf = vec![0u8; rec_sz];

    for rec_id in 0..cap as u64 {
        let off = mft_offset.saturating_add(rec_id.saturating_mul(rec_sz as u64));
        if off + (rec_sz as u64) > reader.total_raw_bytes {
            break;
        }
        if reader.read_at(off, &mut rec_buf)? < rec_sz {
            break;
        }
        if &rec_buf[0..4] != b"FILE" {
            if rec_id > 64 {
                break;
            }
            continue;
        }
        if let Some((p_ref, d_name)) =
            super::ntfs::parse_mft_dir_record_with_sector(&rec_buf, sector_sz)
        {
            dir_map.insert(rec_id, (p_ref, d_name));
            continue;
        }
        if let Some(parsed) = parse_mft_any_file_record(&rec_buf, sector_sz) {
            raw_files.push((rec_id, parsed));
        }
    }

    let mut out = Vec::new();
    for (rec_id, f) in raw_files {
        let rel_path = super::ntfs::resolve_mft_relative_path(f.parent_ref, &f.name, &dir_map);
        if !flt.is_empty() && !rel_path.to_ascii_lowercase().contains(&flt) {
            continue;
        }
        out.push(KhcImageFileEntry {
            record_id: rec_id,
            rel_path,
            size_bytes: f.size_bytes,
            is_deleted: f.is_deleted,
            part_offset,
            cluster_size: boot.cluster_size,
            resident_data: f.resident_data,
            data_runs: f.data_runs,
        });
    }
    Ok(out)
}

/// Extracts a single file directly from a `.khcimg` archive into `dest_dir`, preserving safe
/// relative folder structure (blocks path traversal).
pub fn extract_khc_image_file(
    src_img: &Path,
    base_raw: Option<&Path>,
    entry: &KhcImageFileEntry,
    dest_dir: &Path,
) -> Result<PathBuf, String> {
    let mut safe_rel = PathBuf::new();
    for part in entry.rel_path.split(['/', '\\']) {
        let clean: String = part
            .chars()
            .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\0'))
            .collect();
        if clean.is_empty() || clean == "." || clean == ".." {
            continue;
        }
        safe_rel.push(clean);
    }
    if safe_rel.as_os_str().is_empty() {
        safe_rel.push(format!("file_{}.bin", entry.record_id));
    }
    let out_path = dest_dir.join(&safe_rel);
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(fmt_err)?;
    }

    if let Some(ref res) = entry.resident_data {
        let to_write = res.len().min(entry.size_bytes as usize);
        fs::write(&out_path, &res[..to_write]).map_err(fmt_err)?;
        return Ok(out_path);
    }

    let mut reader = KhcImageReader::open(src_img, base_raw)?;
    let mut dst = File::create(&out_path).map_err(fmt_err)?;
    let mut remaining = entry.size_bytes;
    let mut buf = vec![0u8; 256 * 1024];

    for &(lcn, count) in &entry.data_runs {
        if remaining == 0 {
            break;
        }
        if lcn < 0 || count == 0 {
            continue;
        }
        let mut run_off = entry
            .part_offset
            .saturating_add((lcn as u64).saturating_mul(entry.cluster_size));
        let mut run_left = count.saturating_mul(entry.cluster_size).min(remaining);
        while run_left > 0 {
            let step = (run_left as usize).min(buf.len());
            let got = reader.read_at(run_off, &mut buf[..step])?;
            if got == 0 {
                break;
            }
            dst.write_all(&buf[..got]).map_err(fmt_err)?;
            run_off += got as u64;
            run_left -= got as u64;
            remaining -= got as u64;
        }
    }
    dst.flush().map_err(fmt_err)?;
    Ok(out_path)
}
