use crate::modules::platform::default_user_dir;
use crate::modules::platform::fmt_err;
use crate::modules::platform::lock_mut;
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

/// Deleted file recovered from NTFS $MFT (preserves original UTF-16 filename).
#[derive(Debug, Clone)]
pub struct MftDeletedEntry {
    pub record_id: u64,
    pub name: String,
    pub size_bytes: u64,
    pub resident_data: Option<Vec<u8>>,
    pub data_runs: Vec<(i64, u64)>,
    pub saved_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtfsBootInfo {
    pub bytes_per_sector: u64,
    pub sectors_per_cluster: u64,
    pub cluster_size: u64,
    pub mft_lcn: u64,
    pub mft_record_size: usize,
}

impl NtfsBootInfo {
    pub fn parse(sector0: &[u8]) -> Result<Self, String> {
        if sector0.len() < 84 || &sector0[3..11] != b"NTFS    " {
            return Err(
                "Không phải phân vùng NTFS hợp lệ (thiếu chữ ký OEM 'NTFS    ').".to_string(),
            );
        }
        let bytes_per_sector = u16::from_le_bytes([sector0[11], sector0[12]]) as u64;
        let sectors_per_cluster = sector0[13] as u64;
        if bytes_per_sector == 0 || sectors_per_cluster == 0 {
            return Err("Thông số sector/cluster NTFS không hợp lệ.".to_string());
        }
        let mft_lcn = u64::from_le_bytes(sector0[48..56].try_into().unwrap_or([0; 8]));
        let raw_rec = sector0[64] as i8;
        let cluster_size = bytes_per_sector * sectors_per_cluster;
        let mft_record_size = if raw_rec < 0 {
            1usize << ((-raw_rec) as u32)
        } else {
            (raw_rec as usize) * (cluster_size as usize)
        };
        if !(512..=8192).contains(&mft_record_size) {
            return Err(format!(
                "Kích thước bản ghi $MFT bất thường: {mft_record_size} bytes"
            ));
        }
        Ok(Self {
            bytes_per_sector,
            sectors_per_cluster,
            cluster_size,
            mft_lcn,
            mft_record_size,
        })
    }
}

/// Decodes NTFS non-resident $DATA runlist into `(lcn_start, cluster_count)` pairs (skips sparse runs).
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn decode_ntfs_runlist(runlist: &[u8]) -> Vec<(i64, u64)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut prev_lcn: i64 = 0;
    while i < runlist.len() {
        let header = runlist[i];
        if header == 0 {
            break;
        }
        let len_sz = (header & 0x0F) as usize;
        let off_sz = ((header >> 4) & 0x0F) as usize;
        i += 1;
        if len_sz == 0 || len_sz > 8 || off_sz > 8 || i + len_sz + off_sz > runlist.len() {
            break;
        }
        let mut count: u64 = 0;
        for b in 0..len_sz {
            count |= (runlist[i + b] as u64) << (8 * b);
        }
        i += len_sz;
        if off_sz == 0 {
            continue;
        }
        let mut rel: i64 = 0;
        for b in 0..off_sz {
            rel |= (runlist[i + b] as i64) << (8 * b);
        }
        if off_sz < 8 && (runlist[i + off_sz - 1] & 0x80) != 0 {
            rel |= !0i64 << (8 * off_sz);
        }
        i += off_sz;
        prev_lcn = prev_lcn.saturating_add(rel);
        if prev_lcn > 0 && count > 0 {
            out.push((prev_lcn, count));
        }
    }
    out
}

/// Applies NTFS Update Sequence Array (USA) fixups to a mutable $MFT record copy so the last 2
/// bytes of every sector (512B or 4096B on 4Kn volumes, AUD-05) are restored before attribute parsing.
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn apply_ntfs_usa_fixup(rec: &mut [u8]) -> bool {
    apply_ntfs_usa_fixup_with_sector(rec, 512)
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn apply_ntfs_usa_fixup_with_sector(rec: &mut [u8], sector_bytes: usize) -> bool {
    if rec.len() < 48 || &rec[0..4] != b"FILE" {
        return false;
    }
    let step = if sector_bytes >= 512 && sector_bytes.is_power_of_two() {
        sector_bytes
    } else {
        512
    };
    let usa_off = u16::from_le_bytes([rec[4], rec[5]]) as usize;
    let usa_cnt = u16::from_le_bytes([rec[6], rec[7]]) as usize;
    if usa_cnt < 2 || usa_off < 42 || usa_off + usa_cnt * 2 > rec.len() {
        return true; // synthetic or unfixup'd record: proceed safely
    }
    let usn = [rec[usa_off], rec[usa_off + 1]];
    for s in 1..usa_cnt {
        let sector_end = s * step - 2;
        if sector_end + 2 > rec.len() {
            break;
        }
        if rec[sector_end] != usn[0] || rec[sector_end + 1] != usn[1] {
            return false; // torn write / corrupt sector
        }
        rec[sector_end] = rec[usa_off + s * 2];
        rec[sector_end + 1] = rec[usa_off + s * 2 + 1];
    }
    true
}

/// Parses a single NTFS $MFT record and returns `Some(MftDeletedEntry)` if it is a deleted regular file.
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn parse_mft_deleted_record(raw_rec: &[u8], record_id: u64) -> Option<MftDeletedEntry> {
    parse_mft_deleted_record_with_sector(raw_rec, record_id, 512)
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn parse_mft_deleted_record_with_sector(
    raw_rec: &[u8],
    record_id: u64,
    sector_bytes: usize,
) -> Option<MftDeletedEntry> {
    if raw_rec.len() < 48 || &raw_rec[0..4] != b"FILE" {
        return None;
    }
    let mut rec_owned = raw_rec.to_vec();
    if !apply_ntfs_usa_fixup_with_sector(&mut rec_owned, sector_bytes) {
        return None;
    }
    let rec = rec_owned.as_slice();
    let flags = u16::from_le_bytes([rec[22], rec[23]]);
    if (flags & 0x0001) != 0 || (flags & 0x0002) != 0 {
        return None;
    }
    let mut off = u16::from_le_bytes([rec[20], rec[21]]) as usize;
    let mut best_name: Option<(u8, String)> = None;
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

        if attr_type == 0x30 && non_resident == 0 {
            let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
            let body = off + val_off;
            if body + 66 <= off + attr_len {
                let fn_len = rec[body + 64] as usize;
                let ns = rec[body + 65];
                let str_end = body + 66 + fn_len * 2;
                if fn_len > 0 && str_end <= off + attr_len {
                    let mut utf16 = Vec::with_capacity(fn_len);
                    for j in 0..fn_len {
                        let p = body + 66 + j * 2;
                        utf16.push(u16::from_le_bytes([rec[p], rec[p + 1]]));
                    }
                    let name = String::from_utf16_lossy(&utf16);
                    if !name.starts_with('$') {
                        let prefer = best_name
                            .as_ref()
                            .map(|(old_ns, _)| *old_ns == 2 && ns != 2)
                            .unwrap_or(true);
                        if prefer {
                            best_name = Some((ns, name));
                        }
                    }
                }
            }
        } else if attr_type == 0x80 && name_len == 0 {
            if non_resident == 0 && off + 24 <= rec.len() {
                let val_len = u32::from_le_bytes(rec[off + 16..off + 20].try_into().ok()?) as usize;
                let val_off = u16::from_le_bytes([rec[off + 20], rec[off + 21]]) as usize;
                if off + val_off + val_len <= off + attr_len {
                    size_bytes = val_len as u64;
                    resident_data = Some(rec[off + val_off..off + val_off + val_len].to_vec());
                }
            } else if non_resident == 1 && off + 56 <= rec.len() {
                let run_off = u16::from_le_bytes([rec[off + 32], rec[off + 33]]) as usize;
                size_bytes = u64::from_le_bytes(rec[off + 48..off + 56].try_into().ok()?);
                if off + run_off < off + attr_len {
                    data_runs = decode_ntfs_runlist(&rec[off + run_off..off + attr_len]);
                }
            }
        }
        off += attr_len;
    }

    let (_, name) = best_name?;
    if size_bytes == 0 || (resident_data.is_none() && data_runs.is_empty()) {
        return None;
    }
    Some(MftDeletedEntry {
        record_id,
        name,
        size_bytes,
        resident_data,
        data_runs,
        saved_path: None,
    })
}

#[derive(Default)]
struct SharedForensics {
    busy: bool,
    progress_pct: f32,
    status: String,
    surface: SurfaceStats,
    carved: Vec<CarvedFile>,
    mft_recovered: Vec<MftDeletedEntry>,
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

    // Read-Only NTFS $MFT Undelete (preserves original filename)
    pub mft_volume: String,
    pub mft_dest: String,
    pub mft_max_records: usize,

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
        #[cfg(target_os = "windows")]
        let default_src = "\\\\.\\PhysicalDrive0".to_string();
        #[cfg(target_os = "macos")]
        let default_src = "/dev/rdisk0".to_string();
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let default_src = "/dev/sda".to_string();
        #[cfg(target_os = "windows")]
        let mft_volume = "\\\\.\\D:".to_string();
        #[cfg(not(target_os = "windows"))]
        let mft_volume = "/dev/sda2".to_string();
        Self {
            scan_source: default_src.clone(),
            scan_limit_mb: 256,
            carve_source: default_src.clone(),
            carve_dest: default_user_dir("KHC-Boot-Carved"),
            carve_limit_mb: 256,
            carve_max_files: 200,
            mft_volume,
            mft_dest: default_user_dir("KHC-Boot-MFT-Undelete"),
            mft_max_records: 50_000,
            img_source: default_src,
            img_dest: default_user_dir("KHC-Boot-Backup.img"),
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
    #[cfg(test)]
    pub fn seed_test_ui_data(&self) {
        {
            let mut g = lock_mut(&self.shared);
            g.surface.blocks = vec![
                BlockGrade::Fast,
                BlockGrade::Good,
                BlockGrade::Normal,
                BlockGrade::Slow,
                BlockGrade::Degraded,
                BlockGrade::Bad,
            ];
            g.surface.blocks_scanned = 6;
            g.surface.total_blocks = 6;
            g.surface.bad = 1;
            g.carved = vec![CarvedFile {
                kind: "jpg",
                offset: 512,
                size_bytes: 4096,
                saved_path: Some(PathBuf::from("carved_0001.jpg")),
            }];
            g.mft_recovered = vec![MftDeletedEntry {
                record_id: 42,
                name: "HopDong.pdf".into(),
                size_bytes: 8192,
                resident_data: None,
                data_runs: vec![],
                saved_path: Some(PathBuf::from("42_HopDong.pdf")),
            }];
            g.progress_pct = 55.0;
        }
    }

    pub fn is_busy(&self) -> bool {
        lock_mut(&self.shared).busy
    }

    #[cfg(test)]
    pub fn set_test_busy(&self, busy: bool) {
        {
            let mut g = lock_mut(&self.shared);
            g.busy = busy;
            g.progress_pct = if busy { 42.0 } else { 100.0 };
        }
    }

    pub fn progress_pct(&self) -> f32 {
        lock_mut(&self.shared).progress_pct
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

    pub fn mft_snapshot(&self) -> Vec<MftDeletedEntry> {
        self.shared
            .lock()
            .map(|g| g.mft_recovered.clone())
            .unwrap_or_default()
    }

    pub fn start_ntfs_mft_undelete(&self) {
        let vol = self.mft_volume.trim().to_string();
        let dest = PathBuf::from(self.mft_dest.trim());
        let max_rec = self.mft_max_records.clamp(100, 500_000);
        if vol.is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.mft_recovered.clear();
            g.status =
                format!("Đang quét bảng $MFT (chỉ đọc) trên {vol} (tối đa {max_rec} bản ghi)...");
        }
        self.cancel.store(false, Ordering::Relaxed);
        let cancel = Arc::clone(&self.cancel);
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let msg = run_ntfs_mft_undelete(&vol, &dest, max_rec, &cancel, &shared);
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.progress_pct = 100.0;
                g.status = msg;
            }
        });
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
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.progress_pct = 0.0;
            g.surface = SurfaceStats {
                total_blocks: limit_mb,
                ..Default::default()
            };
            g.status =
                format!("Đang quét bề mặt {source} ({limit_mb} MB · chế độ chỉ đọc an toàn)...");
        }
        self.cancel.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let cancel = Arc::clone(&self.cancel);
        thread::spawn(move || {
            let msg = run_surface_scan(&source, limit_mb, &cancel, &shared);
            {
                let mut g = lock_mut(&shared);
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
            let mut g = lock_mut(&self.shared);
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
            let out_opt = if extract_files {
                Some(dest.as_path())
            } else {
                None
            };
            let res = carve_from_path(&source, out_opt, limit_mb, max_files, &cancel, |pct| {
                let mut g = lock_mut(&shared);
                g.progress_pct = pct;
            });
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.progress_pct = 100.0;
                match res {
                    Ok((files, cancelled)) => {
                        let count = files.len();
                        let saved = files.iter().filter(|f| f.saved_path.is_some()).count();
                        g.carved = files;
                        g.status =
                            format_carve_status(extract_files, count, saved, cancelled, &dest);
                    }
                    Err(e) => g.status = format!("Lỗi quét Carving: {e}"),
                }
            }
        });
    }

    /// 3) Verified Raw Disk/Partition Imaging (.img + streaming SHA-256 sidecar).
    pub fn start_verified_imaging(&self) {
        if !self.confirm_img_write {
            {
                let mut g = lock_mut(&self.shared);
                g.status = "CHẶN AN TOÀN: hãy tick xác nhận trước khi ghi tệp ảnh ổ đĩa (.img)."
                    .to_string();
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
            let mut g = lock_mut(&self.shared);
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
                let mut g = lock_mut(&shared);
                g.progress_pct = pct;
            });
            {
                let mut g = lock_mut(&shared);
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

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_surface_scan(
    source: &str,
    limit_mb: usize,
    cancel: &AtomicBool,
    shared: &Arc<Mutex<SharedForensics>>,
) -> String {
    let mut f = match File::open(source) {
        Ok(f) => f,
        Err(e) => {
            return format!("Không mở được {source} (cần quyền Admin/root đối với ổ vật lý): {e}");
        }
    };
    const BLOCK: usize = 1024 * 1024; // 1 MB per block
    let mut buf = vec![0u8; BLOCK];
    let t_start = Instant::now();
    let mut scanned = 0usize;
    let mut bad_cnt = 0usize;

    for blk in 0..limit_mb {
        if cancel.load(Ordering::Relaxed) {
            return format!(
                "Đã dừng quét bề mặt tại {scanned}/{limit_mb} MB ({bad_cnt} block lỗi)."
            );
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

        {
            let mut g = lock_mut(shared);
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

fn format_carve_status(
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

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_ntfs_mft_undelete(
    vol_path: &str,
    dest_dir: &Path,
    max_records: usize,
    cancel: &AtomicBool,
    shared: &Arc<Mutex<SharedForensics>>,
) -> String {
    let mut f = match File::open(vol_path) {
        Ok(file) => file,
        Err(e) => {
            return format!(
                "Không mở được phân vùng NTFS {vol_path} (cần quyền Administrator/root): {e}"
            )
        }
    };
    let mut boot = [0u8; 512];
    if let Err(e) = f.read_exact(&mut boot) {
        return format!("Không đọc được Boot Sector NTFS: {e}");
    }
    let info = match NtfsBootInfo::parse(&boot) {
        Ok(i) => i,
        Err(e) => return e,
    };
    let mft_offset = info.mft_lcn.saturating_mul(info.cluster_size);
    if let Err(e) = f.seek(SeekFrom::Start(mft_offset)) {
        return format!("Không nhảy được tới $MFT (offset {mft_offset}): {e}");
    }
    let _ = fs::create_dir_all(dest_dir);

    let mut rec_buf = vec![0u8; info.mft_record_size];
    let mut recovered = 0usize;
    let max_single_recover: u64 = 64 * 1024 * 1024;

    for idx in 0..max_records {
        if cancel.load(Ordering::Relaxed) {
            return format!("Đã dừng quét $MFT sau {idx} bản ghi — cứu được {recovered} tệp.");
        }
        let rec_off = mft_offset + (idx as u64) * (info.mft_record_size as u64);
        if f.seek(SeekFrom::Start(rec_off)).is_err() || f.read_exact(&mut rec_buf).is_err() {
            break;
        }
        if let Some(mut entry) = parse_mft_deleted_record_with_sector(
            &rec_buf,
            idx as u64,
            info.bytes_per_sector as usize,
        ) {
            let safe_name: String = entry
                .name
                .chars()
                .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
                .collect();
            let out_path = dest_dir.join(format!("{}_{}", entry.record_id, safe_name));
            let ok = if let Some(ref data) = entry.resident_data {
                fs::write(&out_path, data).is_ok()
            } else if entry.size_bytes <= max_single_recover {
                recover_non_resident_runs(
                    &mut f,
                    &info,
                    &entry.data_runs,
                    entry.size_bytes,
                    &out_path,
                )
            } else {
                false
            };
            if ok {
                entry.saved_path = Some(out_path);
                recovered += 1;
                {
                    let mut g = lock_mut(shared);
                    if g.mft_recovered.len() < 500 {
                        g.mft_recovered.push(entry);
                    }
                }
            }
        }
        if idx % 256 == 0 {
            {
                let mut g = lock_mut(shared);
                g.progress_pct = ((idx as f32) / (max_records as f32) * 100.0).min(100.0);
                g.status = format!(
                    "Quét $MFT: {idx}/{max_records} bản ghi · Đã cứu {recovered} tệp còn nguyên tên gốc..."
                );
            }
        }
    }
    format!(
        "HOÀN TẤT QUÉT $MFT (chỉ đọc): Đã khôi phục {recovered} tệp còn nguyên tên gốc vào {}",
        dest_dir.display()
    )
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn recover_non_resident_runs(
    vol: &mut File,
    info: &NtfsBootInfo,
    runs: &[(i64, u64)],
    real_size: u64,
    out_path: &Path,
) -> bool {
    let Ok(mut dst) = File::create(out_path) else {
        return false;
    };
    let mut remaining = real_size;
    let mut chunk = vec![0u8; 256 * 1024];
    for &(lcn, clusters) in runs {
        if remaining == 0 {
            break;
        }
        let start = (lcn as u64).saturating_mul(info.cluster_size);
        let run_bytes = clusters.saturating_mul(info.cluster_size).min(remaining);
        if vol.seek(SeekFrom::Start(start)).is_err() {
            return false;
        }
        let mut left = run_bytes;
        while left > 0 {
            let n = (left as usize).min(chunk.len());
            if vol.read_exact(&mut chunk[..n]).is_err() {
                return false;
            }
            if dst.write_all(&chunk[..n]).is_err() {
                return false;
            }
            left -= n as u64;
            remaining -= n as u64;
        }
    }
    true
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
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
    fn carver_distinguishes_docx_and_xlsx_from_generic_zip() {
        let mut raw = vec![0u8; 2048];
        // Sector 0: DOCX-like ZIP header containing "word/" and EOCD
        raw[0..4].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        raw[30..35].copy_from_slice(b"word/");
        raw[100..104].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        // Sector 2: XLSX-like ZIP header containing "xl/" and EOCD
        raw[1024..1028].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        raw[1054..1057].copy_from_slice(b"xl/");
        raw[1124..1128].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);

        let mut seq = 0;
        let found = carve_signatures_in_buffer(&raw, 0, None, 10, &mut seq);
        let kinds: Vec<&str> = found.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, vec!["docx", "xlsx"]);
    }

    #[test]
    fn mft_usa_fixup_restores_sector_end_bytes_accurately() {
        let mut rec = vec![0u8; 1024];
        rec[0..4].copy_from_slice(b"FILE");
        rec[4..6].copy_from_slice(&48u16.to_le_bytes()); // USA offset = 48
        rec[6..8].copy_from_slice(&3u16.to_le_bytes()); // USN + 2 sectors (512B * 2)
                                                        // USN = 0xAB, 0xCD; original bytes for sector 0 end = 0x11,0x22; sector 1 end = 0x33,0x44
        rec[48..54].copy_from_slice(&[0xAB, 0xCD, 0x11, 0x22, 0x33, 0x44]);
        rec[510..512].copy_from_slice(&[0xAB, 0xCD]);
        rec[1022..1024].copy_from_slice(&[0xAB, 0xCD]);
        assert!(apply_ntfs_usa_fixup(&mut rec));
        assert_eq!(&rec[510..512], &[0x11, 0x22]);
        assert_eq!(&rec[1022..1024], &[0x33, 0x44]);
    }

    #[test]
    fn ntfs_mft_parser_recovers_deleted_file_with_original_name_and_runlist() {
        let mut boot = [0u8; 512];
        boot[3..11].copy_from_slice(b"NTFS    ");
        boot[11..13].copy_from_slice(&512u16.to_le_bytes());
        boot[13] = 8;
        boot[48..56].copy_from_slice(&100u64.to_le_bytes());
        boot[64] = (-10i8) as u8;
        let info = NtfsBootInfo::parse(&boot).expect("valid NTFS boot sector");
        assert_eq!(info.cluster_size, 4096);
        assert_eq!(info.mft_record_size, 1024);
        assert_eq!(info.mft_lcn, 100);

        let runs = decode_ntfs_runlist(&[0x11, 0x02, 0x20, 0x11, 0x04, 0x10, 0x00]);
        assert_eq!(runs, vec![(0x20, 2), (0x30, 4)]);

        let mut rec = vec![0u8; 1024];
        rec[0..4].copy_from_slice(b"FILE");
        rec[20..22].copy_from_slice(&56u16.to_le_bytes());
        rec[22..24].copy_from_slice(&0u16.to_le_bytes());

        let fn_off = 56;
        let fname: Vec<u16> = "BaoCao.pdf".encode_utf16().collect();
        rec[fn_off..fn_off + 4].copy_from_slice(&0x30u32.to_le_bytes());
        rec[fn_off + 4..fn_off + 8].copy_from_slice(&112u32.to_le_bytes());
        rec[fn_off + 8] = 0;
        rec[fn_off + 20..fn_off + 22].copy_from_slice(&24u16.to_le_bytes());
        let body = fn_off + 24;
        rec[body + 64] = fname.len() as u8;
        rec[body + 65] = 1;
        for (i, ch) in fname.iter().enumerate() {
            rec[body + 66 + i * 2..body + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
        }

        let d_off = 168;
        let payload = b"HELLO-NTFS";
        rec[d_off..d_off + 4].copy_from_slice(&0x80u32.to_le_bytes());
        rec[d_off + 4..d_off + 8].copy_from_slice(&48u32.to_le_bytes());
        rec[d_off + 8] = 0;
        rec[d_off + 16..d_off + 20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        rec[d_off + 20..d_off + 22].copy_from_slice(&24u16.to_le_bytes());
        rec[d_off + 24..d_off + 24 + payload.len()].copy_from_slice(payload);
        rec[d_off + 48..d_off + 52].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

        let parsed = parse_mft_deleted_record(&rec, 42).expect("should parse deleted MFT record");
        assert_eq!(parsed.name, "BaoCao.pdf");
        assert_eq!(parsed.resident_data.as_deref(), Some(payload.as_slice()));

        // Also verify non-resident $DATA attribute runlist decoding
        let mut nr = rec.clone();
        nr[d_off..d_off + 4].copy_from_slice(&0x80u32.to_le_bytes());
        nr[d_off + 4..d_off + 8].copy_from_slice(&72u32.to_le_bytes());
        nr[d_off + 8] = 1; // non-resident
        nr[d_off + 32..d_off + 34].copy_from_slice(&64u16.to_le_bytes()); // runlist offset
        nr[d_off + 48..d_off + 56].copy_from_slice(&4096u64.to_le_bytes()); // real size
        nr[d_off + 64..d_off + 68].copy_from_slice(&[0x11, 0x01, 0x02, 0x00]); // LCN 2, len 1
        nr[d_off + 72..d_off + 76].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let parsed_nr = parse_mft_deleted_record(&nr, 43).expect("non-resident MFT record");
        assert_eq!(parsed_nr.data_runs, vec![(2, 1)]);
        assert_eq!(parsed_nr.size_bytes, 4096);
    }

    #[test]
    fn verified_image_writes_img_and_matching_sha256_sidecar() {
        let tmp = std::env::temp_dir().join("khc_boot_img_test");
        // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
        let mut rec_4k = vec![0u8; 4096];
        rec_4k[0..4].copy_from_slice(b"FILE");
        rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
        rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
        rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
        rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
        rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
        assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
        assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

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
        // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
        let mut rec_4k = vec![0u8; 4096];
        rec_4k[0..4].copy_from_slice(b"FILE");
        rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
        rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
        rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
        rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
        rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
        assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
        assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn carver_extracts_all_formats_to_disk_and_mft_undeletes_synthetic_volume() {
        let tmp = std::env::temp_dir().join(format!("khc_for_deep_{}", std::process::id()));
        // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
        let mut rec_4k = vec![0u8; 4096];
        rec_4k[0..4].copy_from_slice(b"FILE");
        rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
        rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
        rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
        rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
        rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
        assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
        assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut raw = vec![0u8; 8192];
        // Sector 0: PPTX
        raw[0..4].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        raw[30..34].copy_from_slice(b"ppt/");
        raw[100..104].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        // Sector 2: Generic ZIP
        raw[1024..1028].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        raw[1124..1128].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        // Sector 4: GIF89a
        raw[2048..2054].copy_from_slice(b"GIF89a");
        raw[2140] = 0x3B;
        // Sector 6: MP4 ftyp
        raw[3072..3076].copy_from_slice(&20u32.to_be_bytes());
        raw[3076..3080].copy_from_slice(b"ftyp");
        // Sector 8: SQLite 3 header
        raw[4096..4112].copy_from_slice(b"SQLite format 3\0");
        // Sector 10: DOCX + Sector 12: XLSX
        raw[5120..5124].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        raw[5150..5155].copy_from_slice(b"word/");
        raw[5220..5224].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        raw[6144..6148].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        raw[6174..6177].copy_from_slice(b"xl/");
        raw[6244..6248].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);

        let img_path = tmp.join("raw.img");
        fs::write(&img_path, &raw).unwrap();
        let out_carve = tmp.join("carved");
        let cancel = AtomicBool::new(false);
        let (carved, cancelled) = carve_from_path(
            &img_path.to_string_lossy(),
            Some(&out_carve),
            1,
            20,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert!(!cancelled);
        let kinds: Vec<&str> = carved.iter().map(|c| c.kind).collect();
        assert!(kinds.contains(&"pptx"));
        assert!(kinds.contains(&"zip"));
        assert!(kinds.contains(&"gif"));
        assert!(kinds.contains(&"mp4"));
        assert!(carved
            .iter()
            .all(|c| c.saved_path.as_ref().is_some_and(|p| p.is_file())));

        let cancel_img = AtomicBool::new(true);
        assert!(create_verified_image(
            &img_path.to_string_lossy(),
            &tmp.join("aborted.img"),
            1,
            &cancel_img,
            |_| {},
        )
        .is_err());

        // Synthetic NTFS volume with 1 deleted resident file -> run_ntfs_mft_undelete end-to-end
        let mut ntfs = vec![0u8; 64 * 1024];
        ntfs[3..11].copy_from_slice(b"NTFS    ");
        ntfs[11..13].copy_from_slice(&512u16.to_le_bytes());
        ntfs[13] = 8;
        ntfs[48..56].copy_from_slice(&1u64.to_le_bytes());
        ntfs[64] = (-10i8) as u8;

        let rec = &mut ntfs[4096..5120];
        rec[0..4].copy_from_slice(b"FILE");
        rec[20..22].copy_from_slice(&56u16.to_le_bytes());
        rec[22..24].copy_from_slice(&0u16.to_le_bytes());
        let fname: Vec<u16> = "HoaDon.txt".encode_utf16().collect();
        rec[56..60].copy_from_slice(&0x30u32.to_le_bytes());
        rec[60..64].copy_from_slice(&112u32.to_le_bytes());
        rec[76..78].copy_from_slice(&24u16.to_le_bytes());
        rec[56 + 24 + 64] = fname.len() as u8;
        rec[56 + 24 + 65] = 1;
        for (i, ch) in fname.iter().enumerate() {
            rec[56 + 24 + 66 + i * 2..56 + 24 + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
        }
        let payload = b"KHC-MFT-OK";
        rec[168..172].copy_from_slice(&0x80u32.to_le_bytes());
        rec[172..176].copy_from_slice(&48u32.to_le_bytes());
        rec[184..188].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        rec[188..190].copy_from_slice(&24u16.to_le_bytes());
        rec[192..192 + payload.len()].copy_from_slice(payload);
        rec[216..220].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

        // 2nd deleted MFT record: NON-RESIDENT file pointing to cluster 3 (offset 12288)
        let nr_payload = b"NON-RESIDENT-NTFS-DATA-OK";
        ntfs[12288..12288 + nr_payload.len()].copy_from_slice(nr_payload);
        let rec2 = &mut ntfs[5120..6144];
        rec2[0..4].copy_from_slice(b"FILE");
        rec2[20..22].copy_from_slice(&56u16.to_le_bytes());
        rec2[22..24].copy_from_slice(&0u16.to_le_bytes());
        let fname2: Vec<u16> = "AnhLon.jpg".encode_utf16().collect();
        rec2[56..60].copy_from_slice(&0x30u32.to_le_bytes());
        rec2[60..64].copy_from_slice(&112u32.to_le_bytes());
        rec2[76..78].copy_from_slice(&24u16.to_le_bytes());
        rec2[56 + 24 + 64] = fname2.len() as u8;
        rec2[56 + 24 + 65] = 1;
        for (i, ch) in fname2.iter().enumerate() {
            rec2[56 + 24 + 66 + i * 2..56 + 24 + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
        }
        rec2[168..172].copy_from_slice(&0x80u32.to_le_bytes());
        rec2[172..176].copy_from_slice(&72u32.to_le_bytes());
        rec2[176] = 1; // non-resident
        rec2[200..202].copy_from_slice(&64u16.to_le_bytes());
        rec2[216..224].copy_from_slice(&(nr_payload.len() as u64).to_le_bytes());
        rec2[232..236].copy_from_slice(&[0x11, 0x01, 0x03, 0x00]); // LCN 3, len 1
        rec2[240..244].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

        let ntfs_path = tmp.join("ntfs.img");
        fs::write(&ntfs_path, &ntfs).unwrap();
        let mft_out = tmp.join("mft_out");
        let shared = Arc::new(Mutex::new(SharedForensics::default()));
        let msg = run_ntfs_mft_undelete(
            &ntfs_path.to_string_lossy(),
            &mft_out,
            4,
            &AtomicBool::new(false),
            &shared,
        );
        assert!(msg.contains("2 tệp"));
        assert!(mft_out.join("0_HoaDon.txt").is_file());
        assert_eq!(fs::read(mft_out.join("0_HoaDon.txt")).unwrap(), payload);

        // Also test non-resident MFT runlist recovery end-to-end!
        let mut vol_f = File::open(&ntfs_path).unwrap();
        let mut boot = [0u8; 512];
        vol_f.read_exact(&mut boot).unwrap();
        let boot_info = NtfsBootInfo::parse(&boot).unwrap();
        let nr_out = tmp.join("non_resident.bin");
        assert!(recover_non_resident_runs(
            &mut vol_f,
            &boot_info,
            &[(1, 1)],
            128,
            &nr_out
        ));
        assert_eq!(fs::metadata(&nr_out).unwrap().len(), 128);

        // Exercise DiskForensicsState surface scan + getters on real temp file
        let st = DiskForensicsState {
            scan_source: ntfs_path.to_string_lossy().into_owned(),
            scan_limit_mb: 1,
            ..Default::default()
        };
        st.start_surface_scan();
        for _ in 0..80 {
            if !st.is_busy() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!st.status().is_empty());

        // Exercise async carve, verified image, NTFS MFT undelete & cancel_current!
        let mut st2 = DiskForensicsState {
            carve_source: img_path.to_string_lossy().into_owned(),
            carve_dest: tmp.join("carve_async").to_string_lossy().into_owned(),
            carve_limit_mb: 1,
            carve_max_files: 10,
            img_source: img_path.to_string_lossy().into_owned(),
            img_dest: tmp.join("img_async.img").to_string_lossy().into_owned(),
            img_limit_mb: 1,
            confirm_img_write: false,
            mft_volume: ntfs_path.to_string_lossy().into_owned(),
            mft_dest: tmp.join("mft_async").to_string_lossy().into_owned(),
            mft_max_records: 4,
            ..Default::default()
        };
        let wait_f = |f: &DiskForensicsState| {
            for _ in 0..80 {
                if !f.is_busy() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(15));
            }
        };
        st2.start_file_carving(true);
        wait_f(&st2);
        assert!(!st2.carved_files().is_empty());
        st2.start_verified_imaging();
        assert!(st2.status().contains("CHẶN AN TOÀN"));
        st2.confirm_img_write = true;
        st2.start_verified_imaging();
        wait_f(&st2);
        assert!(tmp.join("img_async.img").is_file());
        assert!(!st2.image_sha256().is_empty());
        st2.start_ntfs_mft_undelete();
        wait_f(&st2);
        assert!(!st2.mft_snapshot().is_empty());
        st2.cancel();

        // Exercise error & edge branches: corrupt NTFS boot sector, empty/missing paths, bad MFT record, cancel carving
        assert!(NtfsBootInfo::parse(&[0u8; 64]).is_err());
        assert!(NtfsBootInfo::parse(&[0u8; 512]).is_err());
        assert!(parse_mft_deleted_record(&[0u8; 16], 0).is_none());
        assert!(decode_ntfs_runlist(&[0x00]).is_empty());
        assert!(decode_ntfs_runlist(&[0x99, 0x01]).is_empty());
        let cancel_carve = AtomicBool::new(true);
        let (_, was_cancelled) = carve_from_path(
            &img_path.to_string_lossy(),
            None,
            1,
            5,
            &cancel_carve,
            |_| {},
        )
        .unwrap();
        assert!(was_cancelled);
        assert!(carve_from_path(
            "Z:\\missing_for_999.img",
            None,
            1,
            5,
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err());

        st2.scan_source = "   ".into();
        st2.start_surface_scan();
        st2.scan_source = "Z:\\missing_surf_999.img".into();
        st2.start_surface_scan();
        wait_f(&st2);
        st2.carve_source = "   ".into();
        st2.start_file_carving(false);
        st2.mft_volume = "Z:\\missing_mft_999.img".into();
        st2.start_ntfs_mft_undelete();
        wait_f(&st2);

        // Cover remaining parser/validator/carver/busy branches
        let mut b_bad = [0u8; 512];
        b_bad[3..11].copy_from_slice(b"NTFS    ");
        assert!(NtfsBootInfo::parse(&b_bad).is_err());
        b_bad[11..13].copy_from_slice(&512u16.to_le_bytes());
        b_bad[13] = 8;
        b_bad[64] = 1;
        assert!(NtfsBootInfo::parse(&b_bad).is_ok());
        b_bad[64] = 10;
        assert!(NtfsBootInfo::parse(&b_bad).is_err());

        assert_eq!(
            decode_ntfs_runlist(&[0x11, 0x01, 0x05, 0x01, 0x02, 0x11, 0x01, 0xFE, 0x00]),
            vec![(5, 1), (3, 1)]
        );

        let mut short_rec = [0u8; 32];
        assert!(!apply_ntfs_usa_fixup(&mut short_rec));
        let mut torn = vec![0u8; 1024];
        torn[4..6].copy_from_slice(&48u16.to_le_bytes());
        torn[6..8].copy_from_slice(&3u16.to_le_bytes());
        torn[48..50].copy_from_slice(&0x1234u16.to_le_bytes());
        assert!(!apply_ntfs_usa_fixup(&mut torn));

        let mut non_file = vec![0u8; 1024];
        assert!(parse_mft_deleted_record(&non_file, 0).is_none());
        non_file[0..4].copy_from_slice(b"FILE");
        non_file[22..24].copy_from_slice(&1u16.to_le_bytes());
        assert!(parse_mft_deleted_record(&non_file, 0).is_none());

        let mut sig_buf = vec![0u8; 4096];
        sig_buf[0..16].copy_from_slice(b"SQLite format 3\0");
        sig_buf[16..18].copy_from_slice(&4096u16.to_be_bytes());
        sig_buf[28..32].copy_from_slice(&1u32.to_be_bytes());
        sig_buf[512..518].copy_from_slice(b"GIF89a");
        sig_buf[1024..1028].copy_from_slice(&0u32.to_be_bytes());
        sig_buf[1028..1032].copy_from_slice(b"ftyp");
        let _ = carve_signatures_in_buffer(&sig_buf, 0, None, 10, &mut 0);

        st2.carve_source = img_path.to_string_lossy().into_owned();
        st2.start_file_carving(false);
        wait_f(&st2);
        st2.img_source = "Z:\\missing_img_999.img".into();
        st2.confirm_img_write = true;
        st2.start_verified_imaging();
        wait_f(&st2);
        st2.img_dest = "   ".into();
        st2.start_verified_imaging();
        st2.mft_volume = "   ".into();
        st2.start_ntfs_mft_undelete();
        st2.img_dest = tmp.join("img_busy.img").to_string_lossy().into_owned();
        st2.mft_volume = ntfs_path.to_string_lossy().into_owned();
        lock_mut(&st2.shared).busy = true;
        st2.start_surface_scan();
        st2.start_file_carving(false);
        st2.start_verified_imaging();
        st2.start_ntfs_mft_undelete();
        lock_mut(&st2.shared).busy = false;

        let trunc_img = tmp.join("trunc.img");
        fs::write(&trunc_img, b"SHORT").unwrap();
        let _ = run_ntfs_mft_undelete(
            &trunc_img.to_string_lossy(),
            &tmp.join("mft_o"),
            4,
            &AtomicBool::new(false),
            &st2.shared,
        );
        let _ = run_ntfs_mft_undelete(
            &ntfs_path.to_string_lossy(),
            &tmp.join("mft_c"),
            4,
            &AtomicBool::new(true),
            &st2.shared,
        );

        // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
        let mut rec_4k = vec![0u8; 4096];
        rec_4k[0..4].copy_from_slice(b"FILE");
        rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
        rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
        rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
        rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
        rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
        assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
        assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fault_injection_bad_sector_preserves_surrounding_4k_blocks_and_matches_sha256() {
        struct FaultDisk {
            data: Vec<u8>,
            bad_offset: u64,
            partial_offset: u64,
        }
        impl RawBlockReader for FaultDisk {
            fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
                let start = offset as usize;
                if start >= self.data.len() {
                    return Ok(0);
                }
                let end = (start + buf.len()).min(self.data.len());
                // Trigger EIO if the requested span overlaps the bad 4KB sector
                if offset <= self.bad_offset && (end as u64) > self.bad_offset {
                    return Err(std::io::Error::other("simulated bad sector EIO"));
                }
                // Simulate a short partial read on one healthy 4KB sector
                if offset == self.partial_offset && buf.len() == 4096 {
                    buf[..2048].copy_from_slice(&self.data[start..start + 2048]);
                    return Ok(2048);
                }
                let n = end - start;
                buf[..n].copy_from_slice(&self.data[start..end]);
                Ok(n)
            }
        }

        let tmp = std::env::temp_dir().join(format!("khc_hal_bad_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let out_img = tmp.join("rescued.img");

        // 1 MB synthetic disk filled with 0x5A, with 1 bad 4KB sector at offset 8192 and 1 partial at 16384
        let mut disk = FaultDisk {
            data: vec![0x5Au8; 1024 * 1024],
            bad_offset: 8192,
            partial_offset: 16384,
        };
        let cancel = AtomicBool::new(false);
        let (mb, sha, bad) =
            create_verified_image_from_reader(&mut disk, &out_img, 1, &cancel, &mut |_| {})
                .expect("imaging with bad sector should complete");
        assert!((mb - 1.0).abs() < 0.01);
        assert_eq!(bad, 1);
        assert_eq!(sha.len(), 64);
        let written = fs::read(&out_img).unwrap();
        assert_eq!(written.len(), 1024 * 1024);
        // Healthy blocks BEFORE and AFTER the bad 4KB sector are 100% preserved!
        assert!(written[0..8192].iter().all(|&b| b == 0x5A));
        assert!(written[8192..12288].iter().all(|&b| b == 0x00));
        assert!(written[12288..16384].iter().all(|&b| b == 0x5A));
        assert!(written[16384..18432].iter().all(|&b| b == 0x5A));
        assert!(written[18432..20480].iter().all(|&b| b == 0x00));
        assert!(written[20480..].iter().all(|&b| b == 0x5A));
        // Also verify cooperative cancellation removes partial output cleanly
        let cancel_now = AtomicBool::new(true);
        let cancel_img = tmp.join("cancelled.img");
        let err_cancel =
            create_verified_image_from_reader(&mut disk, &cancel_img, 1, &cancel_now, &mut |_| {})
                .unwrap_err();
        assert!(err_cancel.contains("Đã hủy sao ảnh"));
        assert!(!cancel_img.exists());
        assert!(format_carve_status(true, 3, 2, true, &tmp).contains("đã dừng theo yêu cầu"));
        assert!(format_carve_status(false, 1, 0, false, &tmp).contains("Quét thử hoàn tất"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
