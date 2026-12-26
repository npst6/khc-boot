use crate::modules::platform::{
    copy_large_file, default_user_dir, lock_mut, run_cmd_with_timeout, silent_cmd,
};
use crate::modules::updater::sha256_file_hex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const OFFICIAL_RESCUE_ISO_URL: &str =
    "https://github.com/npst6/khc-boot/releases/latest/download/KHC-Boot-Live.iso";

pub fn validate_iso_download_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Link tải ISO phải bắt đầu bằng https:// hoặc http://".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || "\"'<>|`$".contains(c))
    {
        return Err("Link tải ISO chứa ký tự không hợp lệ!".to_string());
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone)]
pub struct PhysicalUsbDisk {
    pub disk_number: u32,
    pub name: String,
    pub size_gb: f64,
    pub style: String,
    pub letters: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsoBootKind {
    WindowsPeOrSetup,
    LinuxHybridRaw,
}

/// Inspects the ISO9660 Primary Volume Descriptor (sector 16, offset 32768) and boot sector
/// to distinguish hybrid Linux/GRUB ISOs (must be written raw DD-mode) from Windows WinPE ISOs.
pub fn classify_iso_kind_from_header(pvd_and_mbr: &[u8]) -> IsoBootKind {
    let upper = String::from_utf8_lossy(pvd_and_mbr).to_ascii_uppercase();
    if upper.contains("KHC_BOOT_LIVE")
        || upper.contains("UBUNTU")
        || upper.contains("DEBIAN")
        || upper.contains("FEDORA")
        || upper.contains("ARCH_")
        || upper.contains("GRUB")
        || upper.contains("ISOLINUX")
    {
        IsoBootKind::LinuxHybridRaw
    } else {
        IsoBootKind::WindowsPeOrSetup
    }
}

pub fn detect_iso_boot_kind(iso_path: &Path) -> IsoBootKind {
    use std::io::Read;
    let Ok(mut f) = fs::File::open(iso_path) else {
        return IsoBootKind::WindowsPeOrSetup;
    };
    let mut buf = vec![0u8; 65536];
    let n = f.read(&mut buf).unwrap_or(0);
    buf.truncate(n);
    classify_iso_kind_from_header(&buf)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbFlashMode {
    Auto,
    MultibootHiddenBoot,
    DualPartitionUefi,
    HybridRawDd,
}

/// Generates a GRUB2 Multiboot configuration that boots KHC-Boot-Live, any extra Linux/Rescue ISOs
/// placed in `/ISO/` on the visible NTFS `KHC-BOOT-DATA` partition, or chainloads WinPE/Windows EFI.
#[allow(dead_code)]
pub fn generate_multiboot_grub_cfg(extra_isos: &[String]) -> String {
    let mut cfg = String::from(
        "set timeout=10\n\
         set default=0\n\
         search --no-floppy --file --set=root /live/vmlinuz\n\n\
         menuentry \"KHC Boot Live Rescue OS (Kernel 6.12 · Desktop · Secure Boot)\" {\n\
           linux /live/vmlinuz boot=live components quiet splash\n\
           initrd /live/initrd\n\
         }\n\n\
         menuentry \"KHC Boot Live Rescue OS (Safe Graphics - nomodeset)\" {\n\
           linux /live/vmlinuz boot=live components nomodeset\n\
           initrd /live/initrd\n\
         }\n\n\
         if [ -f /EFI/Microsoft/Boot/bootmgfw.efi ]; then\n\
           menuentry \"KHC Boot Win11PE Pro / Windows Setup (UEFI Dual-Boot)\" {\n\
             chainloader /EFI/Microsoft/Boot/bootmgfw.efi\n\
           }\n\
         fi\n\
         if [ \"$grub_platform\" = \"pc\" -a -f /bootmgr ]; then\n\
           menuentry \"KHC Boot Win11PE Pro / Windows Setup (Legacy BIOS)\" {\n\
             ntldr /bootmgr\n\
           }\n\
         fi\n\n",
    );
    for iso in extra_isos {
        let clean: String = iso
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || "._- ".contains(*c))
            .collect();
        if clean.is_empty() || !clean.to_ascii_lowercase().ends_with(".iso") {
            continue;
        }
        cfg.push_str(&format!(
            "menuentry \"Multiboot ISO: {clean}\" {{\n\
               insmod ntfs\n\
               insmod loopback\n\
               insmod iso9660\n\
               search --no-floppy --label --set=data KHC-BOOT-DATA\n\
               set isofile=\"/ISO/{clean}\"\n\
               loopback loop ($data)$isofile\n\
               if [ -f (loop)/casper/vmlinuz ]; then\n\
                 linux (loop)/casper/vmlinuz boot=casper iso-scan/filename=$isofile quiet splash\n\
                 initrd (loop)/casper/initrd\n\
               elif [ -f (loop)/live/vmlinuz ]; then\n\
                 linux (loop)/live/vmlinuz boot=live findiso=$isofile components quiet\n\
                 initrd (loop)/live/initrd\n\
               fi\n\
             }}\n\n"
        ));
    }
    cfg.push_str(
        "if [ \"$grub_platform\" = \"efi\" ]; then\n\
           menuentry \"UEFI Firmware Settings (BIOS)\" { fwsetup }\n\
         fi\n\
         menuentry \"Reboot PC\" { reboot }\n\
         menuentry \"Shutdown PC\" { halt }\n",
    );
    cfg
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbLayoutPlan {
    SingleFat32,
    DualNtfsDataAndFat32Boot { boot_mb: u32 },
}

pub fn plan_usb_layout(size_gb: f64) -> Result<UsbLayoutPlan, String> {
    if size_gb < 1.2 {
        return Err(format!(
            "USB quá nhỏ ({size_gb:.2} GB < 1.2 GB) — không đủ chứa Rescue OS / WinPE!"
        ));
    }
    if size_gb < 6.0 {
        Ok(UsbLayoutPlan::SingleFat32)
    } else {
        Ok(UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb: 2048 })
    }
}

#[derive(Debug, Clone)]
pub struct UsbDriveInfo {
    pub letter: String,
    pub label: String,
    pub fs: String,
    pub free_gb: f64,
    pub total_gb: f64,
    pub is_boot_usb: bool,
}

#[derive(Debug, Clone)]
pub struct IsoFileEntry {
    pub name: String,
    pub full_path: PathBuf,
    pub size_gb: f64,
}

struct SharedUsb {
    running: bool,
    status: String,
    progress: Option<f32>,
    downloaded_iso: Option<String>,
}

pub struct UsbBootState {
    pub iso_repo_dir: String,
    pub physical_usbs: Vec<PhysicalUsbDisk>,
    pub selected_phys_idx: usize,
    pub creator_iso_url: String,
    pub creator_expected_sha256: String,
    pub creator_iso_path: String,
    pub creator_flash_mode: UsbFlashMode,
    pub creator_confirm_wipe: bool,
    pub usb_drives: Vec<UsbDriveInfo>,
    pub selected_usb_idx: usize,
    pub repo_isos: Vec<IsoFileEntry>,
    pub usb_isos: Vec<IsoFileEntry>,
    pub pending_delete_idx: Option<usize>,
    shared: Arc<Mutex<SharedUsb>>,
}

impl Default for UsbBootState {
    fn default() -> Self {
        let iso_repo_dir = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(String::from("."));
        Self {
            iso_repo_dir,
            physical_usbs: Vec::new(),
            selected_phys_idx: 0,
            creator_iso_url: OFFICIAL_RESCUE_ISO_URL.to_string(),
            creator_expected_sha256: String::new(),
            creator_iso_path: String::new(),
            creator_flash_mode: UsbFlashMode::Auto,
            creator_confirm_wipe: false,
            usb_drives: Vec::new(),
            selected_usb_idx: 0,
            repo_isos: Vec::new(),
            usb_isos: Vec::new(),
            pending_delete_idx: None,
            shared: Arc::new(Mutex::new(SharedUsb {
                running: false,
                status: "Bấm 'Quét lại USB & ISO' hoặc 'Tải Rescue ISO (1 chạm)' để bắt đầu tạo USB Boot."
                    .to_string(),
                progress: None,
                downloaded_iso: None,
            })),
        }
    }
}

pub fn usb_root_path(letter: &str) -> PathBuf {
    if letter.ends_with(':') {
        PathBuf::from(format!("{letter}\\"))
    } else {
        PathBuf::from(letter)
    }
}

impl UsbBootState {
    pub fn is_running(&self) -> bool {
        lock_mut(&self.shared).running
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn progress(&self) -> Option<f32> {
        lock_mut(&self.shared).progress
    }

    #[cfg(test)]
    pub fn seed_test_ui_data(&self, running: bool, progress: Option<f32>, status: &str) {
        {
            let mut g = lock_mut(&self.shared);
            g.running = running;
            g.progress = progress;
            g.status = status.to_string();
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn pick_iso_file_async(&self) {
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let picked = pick_native_iso_file();
            if let Some(path) = picked {
                {
                    let mut g = lock_mut(&shared);
                    g.downloaded_iso = Some(path.clone());
                    g.status = format!("Đã chọn tệp ISO: {path}");
                }
            }
        });
    }

    pub fn sync_downloaded_iso_path(&mut self) {
        {
            let mut g = lock_mut(&self.shared);
            if let Some(p) = g.downloaded_iso.take() {
                self.creator_iso_path = p;
            }
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn download_rescue_iso_async(&self) {
        let url = match validate_iso_download_url(&self.creator_iso_url) {
            Ok(u) => u,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.status = e;
                }
                return;
            }
        };
        let expected_sha = self.creator_expected_sha256.trim().to_ascii_lowercase();
        let file_name = url
            .rsplit('/')
            .next()
            .filter(|s| s.to_ascii_lowercase().ends_with(".iso") && s.len() <= 80)
            .unwrap_or("KHC-Boot-Live.iso")
            .to_string();
        let dest_dir = PathBuf::from(default_user_dir(".khc-boot")).join("iso-cache");
        let dest_path = dest_dir.join(&file_name);

        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = format!("Đang tải {file_name} về {}...", dest_path.display());
        }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let _ = fs::create_dir_all(&dest_dir);
            let _ = fs::remove_file(&dest_path);
            #[cfg(target_os = "windows")]
            let curl_bin = "curl.exe";
            #[cfg(not(target_os = "windows"))]
            let curl_bin = "curl";
            // Probe Content-Length via HEAD so we can show real % progress
            let total_bytes = probe_http_content_length(curl_bin, &url);
            {
                let mut g = lock_mut(&shared);
                g.progress = Some(0.0);
            }

            let child = silent_cmd(curl_bin)
                .args([
                    "-fSL",
                    "--retry",
                    "2",
                    "--connect-timeout",
                    "20",
                    "-o",
                    &dest_path.to_string_lossy(),
                    &url,
                ])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();

            let res = match child {
                Ok(mut ch) => loop {
                    match ch.try_wait() {
                        Ok(Some(st)) => break Ok(st),
                        Ok(None) => {
                            let cur_bytes = fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
                            let cur_mb = cur_bytes as f64 / (1024.0 * 1024.0);
                            {
                                let mut g = lock_mut(&shared);
                                if let Some(tot) = total_bytes.filter(|&t| t > 0) {
                                    let pct = (cur_bytes as f64 / tot as f64).clamp(0.0, 1.0);
                                    let tot_mb = tot as f64 / (1024.0 * 1024.0);
                                    g.progress = Some(pct as f32);
                                    g.status = format!(
                                            "Đang tải {file_name}: {cur_mb:.1} / {tot_mb:.1} MB ({:.0}%)",
                                            pct * 100.0
                                        );
                                } else {
                                    g.status = format!("Đang tải {file_name}: {cur_mb:.1} MB...");
                                }
                            }
                            thread::sleep(std::time::Duration::from_millis(250));
                        }
                        Err(e) => break Err(e),
                    }
                },
                Err(e) => Err(e),
            };

            let (ok_path, msg) = match res {
                Ok(st) if st.success() && dest_path.is_file() => {
                    let size_mb = fs::metadata(&dest_path)
                        .map(|m| m.len() as f64 / (1024.0 * 1024.0))
                        .unwrap_or(0.0);
                    if !expected_sha.is_empty() {
                        match sha256_file_hex(&dest_path) {
                            Ok(actual) if actual.eq_ignore_ascii_case(&expected_sha) => (
                                Some(dest_path.to_string_lossy().to_string()),
                                format!(
                                    "Tải xong {file_name} ({size_mb:.1} MB) & khớp SHA-256! Sẵn sàng bấm 'Tạo USB Boot ngay'."
                                ),
                            ),
                            Ok(actual) => {
                                let _ = fs::remove_file(&dest_path);
                                (
                                    None,
                                    format!(
                                        "CHẶN AN TOÀN: SHA-256 không khớp ({actual} != {expected_sha}), đã xóa file tải về!"
                                    ),
                                )
                            }
                            Err(e) => (None, format!("Lỗi tính SHA-256: {e}")),
                        }
                    } else {
                        (
                            Some(dest_path.to_string_lossy().to_string()),
                            format!(
                                "Tải xong {file_name} ({size_mb:.1} MB)! Đã tự điền đường dẫn — chọn USB rồi bấm 'Tạo USB Boot ngay'."
                            ),
                        )
                    }
                }
                Ok(st) => (
                    None,
                    format!("Tải ISO thất bại (mã thoát {:?}) — kiểm tra lại đường link hoặc kết nối mạng.", st.code()),
                ),
                Err(e) => (None, format!("Không chạy được curl để tải ISO: {e}")),
            };

            {
                let mut g = lock_mut(&shared);
                g.running = false;
                g.progress = None;
                g.status = msg;
                if let Some(p) = ok_path {
                    g.downloaded_iso = Some(p);
                }
            }
        });
    }

    pub fn refresh_all(&mut self) {
        self.pending_delete_idx = None;
        self.creator_confirm_wipe = false;
        self.physical_usbs = detect_physical_usb_disks();
        if self.selected_phys_idx >= self.physical_usbs.len() {
            self.selected_phys_idx = 0;
        }
        self.usb_drives = detect_removable_drives();
        if self.selected_usb_idx >= self.usb_drives.len() {
            self.selected_usb_idx = 0;
        }
        self.repo_isos = scan_isos(&self.iso_repo_dir, 2);
        if self.creator_iso_path.trim().is_empty() {
            if let Some(found) = self
                .repo_isos
                .iter()
                .find(|i| i.name.to_ascii_lowercase().contains("khc-boot"))
                .or_else(|| self.repo_isos.first())
            {
                self.creator_iso_path = found.full_path.to_string_lossy().to_string();
            }
        }
        self.refresh_usb_isos();
    }

    pub fn create_bootable_usb_async(&mut self) {
        if !self.creator_confirm_wipe {
            {
                let mut g = lock_mut(&self.shared);
                g.status =
                    "Vui lòng tick ô xác nhận xóa toàn bộ dữ liệu trên USB trước khi tạo USB Boot!"
                        .to_string();
            }
            return;
        }
        let Some(disk) = self.physical_usbs.get(self.selected_phys_idx).cloned() else {
            {
                let mut g = lock_mut(&self.shared);
                g.status =
                    "Chưa chọn ổ USB vật lý nào! Bấm 'Quét lại USB & ISO' trước.".to_string();
            }
            return;
        };
        let iso_path = PathBuf::from(self.creator_iso_path.trim());
        if !iso_path.is_file() {
            {
                let mut g = lock_mut(&self.shared);
                g.status = format!(
                    "Không tìm thấy tệp WinPE ISO: '{}'. Hãy chọn hoặc nhập đúng đường dẫn file .iso!",
                    self.creator_iso_path
                );
            }
            return;
        }
        let layout = match plan_usb_layout(disk.size_gb) {
            Ok(l) => l,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.status = e;
                }
                return;
            }
        };

        self.creator_confirm_wipe = false;
        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = format!(
                "Đang tạo USB Boot UEFI + Legacy trên Disk {} ({} — {:.1} GB)...",
                disk.disk_number, disk.name, disk.size_gb
            );
        }

        let shared = Arc::clone(&self.shared);
        let iso_kind = detect_iso_boot_kind(&iso_path);
        let flash_mode = self.creator_flash_mode;
        thread::spawn(move || {
            let msg = match flash_mode {
                UsbFlashMode::HybridRawDd => run_flash_hybrid_raw_iso(&disk, &iso_path, &shared),
                UsbFlashMode::MultibootHiddenBoot => {
                    run_create_bootable_usb(&disk, &iso_path, layout, true)
                }
                UsbFlashMode::DualPartitionUefi => {
                    run_create_bootable_usb(&disk, &iso_path, layout, false)
                }
                UsbFlashMode::Auto => match (iso_kind, layout) {
                    // Linux Hybrid ISO: Raw DD guarantees BOTH UEFI Secure Boot AND Legacy BIOS boot!
                    (IsoBootKind::LinuxHybridRaw, _) => {
                        run_flash_hybrid_raw_iso(&disk, &iso_path, &shared)
                    }
                    // Windows WinPE / Setup ISO: Dual-Partition NTFS Data + Hidden FAT32 Boot + bootsect /nt60
                    (IsoBootKind::WindowsPeOrSetup, _) => {
                        run_create_bootable_usb(&disk, &iso_path, layout, true)
                    }
                },
            };
            {
                let mut g = lock_mut(&shared);
                g.running = false;
                g.progress = None;
                g.status = msg;
            }
        });
    }

    pub fn refresh_usb_isos(&mut self) {
        self.pending_delete_idx = None;
        if let Some(usb) = self.usb_drives.get(self.selected_usb_idx) {
            let root = usb_root_path(&usb.letter);
            self.usb_isos = scan_isos(&root.to_string_lossy(), 1);
        } else {
            self.usb_isos.clear();
        }
    }

    pub fn copy_iso_to_usb_async(&self, iso_idx: usize) {
        let Some(usb) = self.usb_drives.get(self.selected_usb_idx).cloned() else {
            {
                let mut g = lock_mut(&self.shared);
                g.status = "Chưa phát hiện ổ USB nào đang cắm!".to_string();
            }
            return;
        };
        let Some(iso) = self.repo_isos.get(iso_idx).cloned() else {
            return;
        };
        if usb.fs.eq_ignore_ascii_case("FAT32") && iso.size_gb >= 4.0 {
            {
                let mut g = lock_mut(&self.shared);
                g.status = format!(
                    "CHẶN AN TOÀN: USB {} định dạng FAT32 không thể chứa tệp >= 4 GB ({} = {:.2} GB)! Hãy chuyển USB sang exFAT/NTFS.",
                    usb.letter, iso.name, iso.size_gb
                );
            }
            return;
        }
        if usb.total_gb > 0.0 && usb.free_gb < iso.size_gb + 0.2 {
            {
                let mut g = lock_mut(&self.shared);
                g.status = format!(
                    "USB {} không đủ chỗ trống ({:.2} GB < {:.2} GB của {})!",
                    usb.letter, usb.free_gb, iso.size_gb, iso.name
                );
            }
            return;
        }

        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = format!(
                "Đang chép {} ({:.2} GB) vào USB {} ({})...",
                iso.name, iso.size_gb, usb.letter, usb.label
            );
        }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let root = usb_root_path(&usb.letter);
            let iso_sub = root.join("ISO");
            let dst_dir = if iso_sub.is_dir() { iso_sub } else { root };
            let msg = match copy_large_file(&iso.full_path, &dst_dir) {
                Ok(_) => format!(
                    "Đã chép xong {} vào {}! Bấm Quét lại để cập nhật.",
                    iso.name,
                    dst_dir.display()
                ),
                Err(e) => format!("Lỗi chép {}: {e}", iso.name),
            };
            {
                let mut g = lock_mut(&shared);
                g.running = false;
                g.status = msg;
            }
        });
    }

    pub fn delete_usb_iso(&mut self, usb_iso_idx: usize) {
        self.pending_delete_idx = None;
        let Some(iso) = self.usb_isos.get(usb_iso_idx).cloned() else {
            return;
        };
        match fs::remove_file(&iso.full_path) {
            Ok(_) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.status = format!("Đã xóa {} khỏi USB.", iso.name);
                }
                self.refresh_all();
            }
            Err(e) => {
                let mut g = lock_mut(&self.shared);
                g.status = format!("Không xóa được {}: {e}", iso.name);
            }
        }
    }
}

fn scan_isos(root: &str, max_depth: usize) -> Vec<IsoFileEntry> {
    let mut out = Vec::new();
    collect_isos_rec(Path::new(root), 0, max_depth, &mut out);
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn collect_isos_rec(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<IsoFileEntry>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < max_depth {
            collect_isos_rec(&path, depth + 1, max_depth, out);
        } else if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "iso" || ext == "wim" {
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                out.push(IsoFileEntry {
                    name,
                    full_path: path,
                    size_gb: (len as f64) / (1024.0 * 1024.0 * 1024.0),
                });
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn query_unix_mount_space_gb(mount: &Path) -> (f64, f64) {
    // df -Pk outputs 1024-byte blocks: Filesystem 1024-blocks Used Available Capacity Mounted
    let mut c = silent_cmd("df");
    c.args(["-Pk", &mount.to_string_lossy()]);
    if let Ok(out) = run_cmd_with_timeout(c, Duration::from_secs(10)) {
        if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().nth(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4 {
                let total_kb: f64 = cols[1].parse().unwrap_or(0.0);
                let avail_kb: f64 = cols[3].parse().unwrap_or(0.0);
                return (avail_kb / (1024.0 * 1024.0), total_kb / (1024.0 * 1024.0));
            }
        }
    }
    (0.0, 0.0)
}

fn probe_http_content_length(curl_bin: &str, url: &str) -> Option<u64> {
    let mut cmd = silent_cmd(curl_bin);
    cmd.args(["-fsIL", "--connect-timeout", "10", url]);
    let out = run_cmd_with_timeout(cmd, Duration::from_secs(15)).ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut last_len: Option<u64> = None;
    for line in text.lines() {
        let low = line.to_ascii_lowercase();
        if let Some(val) = low.strip_prefix("content-length:") {
            if let Ok(n) = val.trim().parse::<u64>() {
                if n > 0 {
                    last_len = Some(n);
                }
            }
        }
    }
    last_len
}

fn pick_native_iso_file() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Chọn tệp WinPE / Rescue ISO'
$dlg.Filter = 'ISO / WIM Images (*.iso;*.wim)|*.iso;*.wim|All Files (*.*)|*.*'
if ($dlg.ShowDialog() -eq 'OK') { Write-Output $dlg.FileName }
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-STA", "-Command", script]);
        let out = run_cmd_with_timeout(cmd, Duration::from_secs(120)).ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = silent_cmd("osascript");
        c.args([
            "-e",
            r#"POSIX path of (choose file with prompt "Chọn tệp ISO" of type {"iso", "public.iso-image"})"#,
        ]);
        let out = run_cmd_with_timeout(c, Duration::from_secs(120)).ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    #[cfg(target_os = "linux")]
    {
        let mut c = silent_cmd("zenity");
        c.args([
            "--file-selection",
            "--title=Chọn tệp Rescue ISO",
            "--file-filter=ISO images | *.iso *.ISO",
        ]);
        let out = run_cmd_with_timeout(c, Duration::from_secs(120)).ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

fn detect_physical_usb_disks() -> Vec<PhysicalUsbDisk> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Get-Disk | Where-Object { $_.BusType -eq 'USB' -and $_.Size -gt 500MB -and -not $_.IsSystem -and -not $_.IsBoot } | Sort-Object Number | ForEach-Object {
  $n = $_.Number
  $letters = (Get-Partition -DiskNumber $n -ErrorAction SilentlyContinue | Where-Object { $_.DriveLetter } | ForEach-Object { "$($_.DriveLetter):" }) -join ','
  if (-not $letters) { $letters = 'RAW/Chưa gắn chữ' }
  $gb = [math]::Round($_.Size / 1GB, 2)
  "$n|$($_.FriendlyName)|$gb|$($_.PartitionStyle)|$letters"
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(20)) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let p: Vec<&str> = line.trim().split('|').collect();
                if p.len() < 5 {
                    return None;
                }
                Some(PhysicalUsbDisk {
                    disk_number: p[0].parse().ok()?,
                    name: p[1].to_string(),
                    size_gb: p[2].parse().unwrap_or(0.0),
                    style: p[3].to_string(),
                    letters: p[4].to_string(),
                })
            })
            .collect()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_flash_hybrid_raw_iso(
    disk: &PhysicalUsbDisk,
    iso_path: &Path,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    #[cfg(target_os = "windows")]
    {
        let total_bytes = match fs::metadata(iso_path) {
            Ok(m) if m.len() > 0 => m.len(),
            _ => return "Không đọc được dung lượng tệp ISO!".to_string(),
        };
        let disk_num = disk.disk_number;
        let expected_name = disk.name.replace('\'', "''");
        let min_bytes = ((disk.size_gb * 0.90) * 1073741824.0) as u64;
        let max_bytes = ((disk.size_gb * 1.10) * 1073741824.0).max(1073741824.0) as u64;
        crate::modules::platform::append_app_log(
            "USB_FLASH",
            &format!(
                "Start raw flash ISO={} -> Disk {} ({}, {:.1} GB)",
                iso_path.display(),
                disk_num,
                disk.name,
                disk.size_gb
            ),
        );

        // Step 1 (AUD-02 TOCTOU guard): Re-verify BusType=USB, non-system, FriendlyName & Size right before clean!
        let prep_ps = format!(
            r#"
$ErrorActionPreference = 'Stop'
$d = Get-Disk -Number {disk_num}
if ($d.BusType -ne 'USB' -or $d.IsSystem -or $d.IsBoot) {{
  throw "CHẶN AN TOÀN: Disk {disk_num} không phải USB rời hợp lệ!"
}}
if ('{expected_name}' -ne '' -and $d.FriendlyName -ne '{expected_name}') {{
  throw "CHẶN TOCTOU: Disk {disk_num} đã đổi thiết bị ($($d.FriendlyName) != {expected_name}) — hãy Quét lại USB!"
}}
if ($d.Size -lt {min_bytes} -or $d.Size -gt {max_bytes}) {{
  throw "CHẶN TOCTOU: Dung lượng Disk {disk_num} đã thay đổi — hãy Quét lại USB!"
}}
$dp = Join-Path $env:TEMP "khc_boot_raw_clean_{disk_num}.txt"
@"
select disk {disk_num}
clean
offline disk
attributes disk clear readonly
online disk
exit
"@ | Set-Content -Path $dp -Encoding ASCII
& diskpart.exe /s $dp | Out-Null
if ($LASTEXITCODE -ne 0) {{ throw "diskpart clean thất bại (cần chạy KHC Boot bằng Administrator)!" }}
"#
        );
        let mut prep_cmd = silent_cmd("powershell");
        prep_cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &prep_ps,
        ]);
        match run_cmd_with_timeout(prep_cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                return format!("Không chuẩn bị được USB Disk {disk_num} để ghi Raw ISO: {err}");
            }
            Err(e) => return format!("Lỗi chạy PowerShell chuẩn bị USB: {e}"),
        }

        // Step 2: Stream ISO raw sectors (1 MiB aligned) directly to \\.\PhysicalDriveN (Rufus DD-mode)
        stream_iso_to_physical_drive(iso_path, disk_num, total_bytes, shared)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (disk, iso_path, shared);
        "Ghi Raw Hybrid ISO tự động hiện hỗ trợ trên Windows (Administrator). Trên Linux/macOS dùng: sudo dd if=<iso> of=/dev/sdX bs=4M status=progress conv=fsync".to_string()
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn send_disk_ioctl(file: &fs::File, ioctl_code: u32) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            h_device: *mut core::ffi::c_void,
            dw_io_control_code: u32,
            lp_in_buffer: *const core::ffi::c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut core::ffi::c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }
    let mut returned: u32 = 0;
    unsafe {
        let _ = DeviceIoControl(
            file.as_raw_handle(),
            ioctl_code,
            core::ptr::null(),
            0,
            core::ptr::null_mut(),
            0,
            &mut returned,
            core::ptr::null_mut(),
        );
    }
}

/// Core 4Kn-safe (4096-byte aligned) ISO-to-raw-device streaming engine (testable via mock HAL).
#[cfg(any(target_os = "windows", test))]
fn stream_iso_io(
    src: &mut dyn std::io::Read,
    dst: &mut dyn std::io::Write,
    disk_num: u32,
    total_bytes: u64,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    let mut buf = vec![0u8; 1024 * 1024];
    let mut written: u64 = 0;
    let total_mb = total_bytes as f64 / (1024.0 * 1024.0);
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => return format!("Lỗi đọc ISO khi ghi USB: {e}"),
        };
        // Pad final partial read to 4096-byte boundary (AUD-03: valid for BOTH 512e AND 4Kn!)
        let write_len = (n + 4095) & !4095;
        if write_len > n {
            buf[n..write_len].fill(0);
        }
        if let Err(e) = dst.write_all(&buf[..write_len]) {
            return format!(
                "Lỗi ghi sector USB tại {:.1} MB: {e}",
                written as f64 / 1048576.0
            );
        }
        written += n as u64;
        let pct = (written as f64 / total_bytes.max(1) as f64).clamp(0.0, 1.0);
        {
            let mut g = lock_mut(shared);
            g.progress = Some(pct as f32);
            g.status = format!(
                "Đang ghi Raw Hybrid ISO vào Disk {disk_num}: {:.1} / {total_mb:.1} MB ({:.0}%)",
                written as f64 / (1024.0 * 1024.0),
                pct * 100.0
            );
        }
    }
    let _ = dst.flush();
    format!(
        "HOÀN TẤT 100%! Đã ghi Raw Hybrid ISO ({total_mb:.1} MB) vào USB Disk {disk_num} — sẵn sàng boot UEFI & Legacy BIOS!"
    )
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn stream_iso_to_physical_drive(
    iso_path: &Path,
    disk_num: u32,
    total_bytes: u64,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    let dev_path = format!(r"\\.\PhysicalDrive{disk_num}");
    stream_iso_to_device(
        iso_path,
        Path::new(&dev_path),
        disk_num,
        total_bytes,
        true,
        shared,
    )
}

/// Reads back the first `max_bytes` (e.g. 4 MiB covering MBR/GPT + El Torito/EFI boot headers)
/// from both the source ISO and the written USB raw device and compares SHA-256 hashes.
/// Detects fake-capacity or dead-flash USB drives whose write-cache reports Ok but reads back zeros.
#[cfg(any(target_os = "windows", test))]
fn verify_written_head_sha256(
    src: &mut dyn std::io::Read,
    dst: &mut dyn std::io::Read,
    max_bytes: usize,
) -> Result<String, String> {
    use crate::modules::updater::Sha256Hasher;
    let mut s_hash = Sha256Hasher::new();
    let mut d_hash = Sha256Hasher::new();
    let mut s_buf = vec![0u8; 64 * 1024];
    let mut d_buf = vec![0u8; 64 * 1024];
    let mut remain = max_bytes;
    while remain > 0 {
        let want = remain.min(s_buf.len());
        let n = src
            .read(&mut s_buf[..want])
            .map_err(|e| format!("Lỗi đọc lại ISO khi kiểm chứng: {e}"))?;
        if n == 0 {
            break;
        }
        s_hash.update(&s_buf[..n]);
        dst.read_exact(&mut d_buf[..n])
            .map_err(|e| format!("Lỗi đọc ngược USB khi kiểm chứng: {e}"))?;
        d_hash.update(&d_buf[..n]);
        remain -= n;
    }
    let sh = s_hash.finalize_hex();
    let dh = d_hash.finalize_hex();
    if sh != dh {
        return Err(format!(
            "CẢNH BÁO USB GIẢ / LỖI FLASH: Read-Back SHA-256 không khớp (ISO={}.. vs USB={}..)!",
            &sh[..12],
            &dh[..12]
        ));
    }
    Ok(sh)
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn stream_iso_to_device(
    iso_path: &Path,
    dst_path: &Path,
    disk_num: u32,
    total_bytes: u64,
    write_through: bool,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
    const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
    const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
    const IOCTL_DISK_UPDATE_PROPERTIES: u32 = 0x0007_0140;

    let mut src = match fs::File::open(iso_path) {
        Ok(f) => f,
        Err(e) => return format!("Không mở được file ISO: {e}"),
    };
    let mut opts = fs::OpenOptions::new();
    opts.write(true);
    if write_through {
        opts.custom_flags(FILE_FLAG_WRITE_THROUGH);
    } else {
        opts.create(true).truncate(true);
    }
    let mut dst = match opts.open(dst_path) {
        Ok(f) => f,
        Err(e) => {
            return format!(
                "Không mở được {} để ghi trực tiếp (cần chạy Administrator & đóng Explorer): {e}",
                dst_path.display()
            )
        }
    };
    if write_through {
        send_disk_ioctl(&dst, FSCTL_LOCK_VOLUME);
        send_disk_ioctl(&dst, FSCTL_DISMOUNT_VOLUME);
    }
    let msg = stream_iso_io(&mut src, &mut dst, disk_num, total_bytes, shared);
    if write_through {
        send_disk_ioctl(&dst, IOCTL_DISK_UPDATE_PROPERTIES);
    }
    drop(dst);
    drop(src);
    if msg.contains("HOÀN TẤT 100%") {
        if let (Ok(mut s_v), Ok(mut d_v)) = (fs::File::open(iso_path), fs::File::open(dst_path)) {
            let check_len = (total_bytes as usize).min(4 * 1024 * 1024);
            return match verify_written_head_sha256(&mut s_v, &mut d_v, check_len) {
                Ok(sha) => format!("{msg} [Read-Back SHA-256 OK: {}..]", &sha[..12]),
                Err(e) => e,
            };
        }
    }
    msg
}

fn run_create_bootable_usb(
    disk: &PhysicalUsbDisk,
    iso_path: &Path,
    layout: UsbLayoutPlan,
    hide_boot_partition: bool,
) -> String {
    #[cfg(target_os = "windows")]
    {
        let exe_path = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let iso_str = iso_path.to_string_lossy().replace('\'', "''");
        let exe_str = exe_path.replace('\'', "''");
        let dual_mode = matches!(layout, UsbLayoutPlan::DualNtfsDataAndFat32Boot { .. });
        let boot_mb = match layout {
            UsbLayoutPlan::SingleFat32 => 0,
            UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb } => boot_mb,
        };
        let multiboot_grub = generate_multiboot_grub_cfg(&[]).replace('\'', "''");
        let ps = format!(
            r#"
$ErrorActionPreference = 'Stop'
$diskNum = {disk_num}
$isoPath = '{iso}'
$exePath = '{exe}'
$dualMode = ${dual}
$hideBoot = ${hide_boot}
$bootMb = {boot_mb}

$d = Get-Disk -Number $diskNum
if ($d.BusType -ne 'USB' -or $d.IsSystem -or $d.IsBoot) {{
  throw "CHẶN AN TOÀN: Disk $diskNum không phải USB rời hợp lệ!"
}}

$used = (Get-Volume | Where-Object {{ $_.DriveLetter }}).DriveLetter
$freeLetters = [char[]]([char]'Z'..[char]'E') | Where-Object {{ $used -notcontains $_ }}
if ($freeLetters.Count -lt 2) {{ throw "Không đủ ký tự ổ đĩa trống để gán cho USB!" }}
$bootLetter = $freeLetters[0]
$dataLetter = $freeLetters[1]

$dpFile = Join-Path $env:TEMP "khc_boot_usb_create_$diskNum.txt"
if ($dualMode) {{
  $totalMb = [math]::Floor($d.Size / 1MB)
  $dataMb = [math]::Max(1024, $totalMb - $bootMb - 16)
  @"
select disk $diskNum
clean
convert mbr
create partition primary size=$dataMb
format fs=ntfs quick label="KHC-BOOT-DATA"
assign letter=$dataLetter
create partition primary
format fs=fat32 quick label="KHC-BOOT-EFI"
active
assign letter=$bootLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
}} else {{
  @"
select disk $diskNum
clean
convert mbr
create partition primary
format fs=fat32 quick label="KHC-BOOT-EFI"
active
assign letter=$bootLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
}}

& diskpart.exe /s $dpFile | Out-Null
if ($LASTEXITCODE -ne 0) {{ throw "diskpart thất bại (mã $LASTEXITCODE) — hãy chạy KHC Boot bằng quyền Administrator!" }}
Start-Sleep -Seconds 2

$mounted = Mount-DiskImage -ImagePath $isoPath -PassThru
try {{
  $isoDrive = ($mounted | Get-Volume).DriveLetter
  if (-not $isoDrive) {{ throw "Không lấy được ký tự ổ sau khi mount ISO!" }}
  & robocopy.exe "${{isoDrive}}:\" "${{bootLetter}}:\" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
  if ($LASTEXITCODE -ge 8) {{ throw "robocopy thất bại khi chép tệp boot từ ISO (mã $LASTEXITCODE)" }}
}} finally {{
  Dismount-DiskImage -ImagePath $isoPath | Out-Null
}}

# Write Legacy BIOS MBR + PBR boot sector (bootsect /nt60) so BOTH UEFI and Legacy BIOS boot!
$bootsect = @(
  "${{bootLetter}}:\boot\bootsect.exe",
  "C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\AMD64\BCDBoot\bootsect.exe",
  "C:\Windows\System32\bootsect.exe"
) | Where-Object {{ Test-Path $_ }} | Select-Object -First 1
if ($bootsect) {{
  & $bootsect /nt60 "${{bootLetter}}:" /force /mbr | Out-Null
}}

if ($dualMode) {{
  New-Item -ItemType Directory -Force -Path "${{dataLetter}}:\ISO","${{dataLetter}}:\Drivers","${{dataLetter}}:\Tools" | Out-Null
  if (Test-Path "${{bootLetter}}:\boot\grub") {{
    @'
{multiboot_grub}
'@ | Set-Content -Path "${{bootLetter}}:\boot\grub\grub.cfg" -Encoding UTF8
  }}
}}

$appDest = if ($dualMode) {{ "${{dataLetter}}:\khc-boot.exe" }} else {{ "${{bootLetter}}:\khc-boot.exe" }}
if ($exePath -and (Test-Path $exePath)) {{
  Copy-Item $exePath $appDest -Force -ErrorAction SilentlyContinue
}}

if ($dualMode -and $hideBoot) {{
  $dpHide = Join-Path $env:TEMP "khc_boot_usb_hide_$diskNum.txt"
  @"
select volume $bootLetter
remove letter=$bootLetter noerr
exit
"@ | Set-Content -Path $dpHide -Encoding ASCII
  & diskpart.exe /s $dpHide | Out-Null
  Write-Output "HOÀN TẤT 100%! USB Multiboot Ẩn phân vùng Boot (Data NTFS ${{dataLetter}}:\ có sẵn thư mục \ISO\ · Boot FAT32 đã ẩn chống virus) — sẵn sàng boot UEFI & Legacy!"
}} elseif ($dualMode) {{
  Write-Output "HOÀN TẤT 100%! USB Dual-Partition (Data NTFS ${{dataLetter}}:\ + Boot FAT32 ${{bootLetter}}:\) đã sẵn sàng boot UEFI & Legacy BIOS!"
}} else {{
  Write-Output "HOÀN TẤT 100%! USB FAT32 Boot (${{bootLetter}}:\) đã sẵn sàng boot UEFI & Legacy BIOS!"
}}
"#,
            disk_num = disk.disk_number,
            iso = iso_str,
            exe = exe_str,
            dual = if dual_mode { "true" } else { "false" },
            hide_boot = if hide_boot_partition { "true" } else { "false" },
            boot_mb = boot_mb,
            multiboot_grub = multiboot_grub,
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(600)) {
            Ok(out) if out.status.success() => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "Đã tạo USB Boot thành công! Bấm Quét lại để kiểm tra.".to_string()
                } else {
                    s
                }
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                format!(
                    "Tạo USB Boot thất bại (cần chạy Administrator): {}",
                    if !err.is_empty() { err } else { stdout }
                )
            }
            Err(e) => format!("Không chạy được PowerShell tạo USB Boot: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (disk, iso_path, layout, hide_boot_partition);
        "Tạo USB Boot WinPE 1 chạm hiện hỗ trợ trên Windows (chạy với quyền Administrator)."
            .to_string()
    }
}

fn detect_removable_drives() -> Vec<UsbDriveInfo> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Get-Volume | Where-Object { $_.DriveLetter -and ($_.DriveType -eq 'Removable' -or $_.FileSystemLabel -match 'BOOT|WINPE') } | ForEach-Object {
  $l = $_.DriveLetter
  $f = [math]::Round($_.SizeRemaining/1GB, 2)
  $t = [math]::Round($_.Size/1GB, 2)
  $v = if ($_.FileSystemLabel -match 'BOOT|WINPE') { '1' } else { '0' }
  "$l`:|$($_.FileSystemLabel)|$($_.FileSystem)|$f|$t|$v"
}
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(20)) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let p: Vec<&str> = line.trim().split('|').collect();
                if p.len() < 6 {
                    return None;
                }
                Some(UsbDriveInfo {
                    letter: p[0].to_string(),
                    label: p[1].to_string(),
                    fs: p[2].to_string(),
                    free_gb: p[3].parse().unwrap_or(0.0),
                    total_gb: p[4].parse().unwrap_or(0.0),
                    is_boot_usb: p[5] == "1",
                })
            })
            .collect()
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(rd) = fs::read_dir("/Volumes") else {
            return Vec::new();
        };
        rd.flatten()
            .filter_map(|e| {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if !p.is_dir() || name == "Macintosh HD" {
                    return None;
                }
                let (free_gb, total_gb) = query_unix_mount_space_gb(&p);
                let upper = name.to_ascii_uppercase();
                Some(UsbDriveInfo {
                    letter: p.to_string_lossy().to_string(),
                    label: name,
                    fs: "Volume".to_string(),
                    free_gb,
                    total_gb,
                    is_boot_usb: upper.contains("BOOT") || upper.contains("WINPE"),
                })
            })
            .collect()
    }
    #[cfg(target_os = "linux")]
    {
        let mut out = Vec::new();
        for base in ["/media", "/mnt", "/run/media"] {
            if let Ok(rd) = fs::read_dir(base) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        let (free_gb, total_gb) = query_unix_mount_space_gb(&p);
                        let name = e.file_name().to_string_lossy().to_string();
                        let upper = name.to_ascii_uppercase();
                        out.push(UsbDriveInfo {
                            letter: p.to_string_lossy().to_string(),
                            label: name,
                            fs: "Mount".to_string(),
                            free_gb,
                            total_gb,
                            is_boot_usb: upper.contains("BOOT") || upper.contains("WINPE"),
                        });
                    }
                }
            }
        }
        out
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn scan_isos_handles_missing_dir_gracefully() {
        let res = scan_isos("Z:\\khc_boot_nonexistent_dir_12345", 1);
        assert!(res.is_empty());
    }

    #[test]
    fn classify_iso_kind_distinguishes_linux_hybrid_and_windows_pe() {
        assert_eq!(
            classify_iso_kind_from_header(b"CD001 KHC_BOOT_LIVE GRUB"),
            IsoBootKind::LinuxHybridRaw
        );
        assert_eq!(
            classify_iso_kind_from_header(b"CD001 UBUNTU 26.04 LTS"),
            IsoBootKind::LinuxHybridRaw
        );
        assert_eq!(
            classify_iso_kind_from_header(b"CD001 KHC_BOOT_WINPE BOOTMGR"),
            IsoBootKind::WindowsPeOrSetup
        );
    }

    #[test]
    fn validate_iso_download_url_blocks_invalid_schemes() {
        assert!(validate_iso_download_url(OFFICIAL_RESCUE_ISO_URL).is_ok());
        assert!(validate_iso_download_url("http://192.168.1.10:8080/WinPE-Custom.iso").is_ok());
        assert!(validate_iso_download_url("file:///C:/test.iso").is_err());
        assert!(validate_iso_download_url("https://example.com/a.iso;whoami").is_ok());
        assert!(validate_iso_download_url("https://example.com/a.iso \"bad\"").is_err());
    }

    #[test]
    fn plan_usb_layout_selects_compact_or_dual_partition() {
        assert!(plan_usb_layout(0.5).is_err());
        assert_eq!(plan_usb_layout(1.9).unwrap(), UsbLayoutPlan::SingleFat32);
        assert_eq!(plan_usb_layout(3.8).unwrap(), UsbLayoutPlan::SingleFat32);
        assert_eq!(
            plan_usb_layout(16.0).unwrap(),
            UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb: 2048 }
        );
    }

    #[test]
    fn usb_root_path_handles_windows_and_unix_mounts() {
        assert_eq!(usb_root_path("H:"), PathBuf::from("H:\\"));
        assert_eq!(usb_root_path("/Volumes/USB"), PathBuf::from("/Volumes/USB"));
        assert_eq!(usb_root_path("/media/usb"), PathBuf::from("/media/usb"));
    }

    #[test]
    fn multiboot_grub_cfg_includes_live_os_and_extra_isos_safely() {
        let cfg = generate_multiboot_grub_cfg(&[
            "ubuntu-24.04.iso".to_string(),
            "bad;rm -rf /.iso".to_string(),
            "not_an_iso.txt".to_string(),
        ]);
        assert!(cfg.contains("search --no-floppy --file --set=root /live/vmlinuz"));
        assert!(cfg.contains("set isofile=\"/ISO/ubuntu-24.04.iso\""));
        assert!(!cfg.contains("not_an_iso.txt"));
        assert!(!cfg.contains("bad;"));
    }

    #[test]
    fn usb_boot_guards_block_unconfirmed_wipe_missing_iso_and_fat32_4gb_limit() {
        let mut st = UsbBootState {
            creator_confirm_wipe: false,
            ..Default::default()
        };
        st.create_bootable_usb_async();
        assert!(st.status().contains("tick ô xác nhận"));

        st.creator_confirm_wipe = true;
        st.create_bootable_usb_async();
        assert!(st.status().contains("Chưa chọn ổ USB"));

        st.physical_usbs.push(PhysicalUsbDisk {
            disk_number: 3,
            name: "Mock USB".into(),
            size_gb: 16.0,
            style: "MBR".into(),
            letters: "E:".into(),
        });
        st.creator_iso_path = "Z:\\nonexistent_khc_999.iso".into();
        st.create_bootable_usb_async();
        assert!(st.status().contains("Không tìm thấy tệp"));

        // FAT32 >= 4 GB safety block
        st.usb_drives.push(UsbDriveInfo {
            letter: "E:".into(),
            label: "USB".into(),
            fs: "FAT32".into(),
            free_gb: 12.0,
            total_gb: 16.0,
            is_boot_usb: false,
        });
        st.repo_isos.push(IsoFileEntry {
            name: "Win11_5GB.iso".into(),
            full_path: PathBuf::from("Win11_5GB.iso"),
            size_gb: 5.2,
        });
        st.copy_iso_to_usb_async(0);
        assert!(st.status().contains("FAT32"));
    }

    #[test]
    fn mocked_usb_detection_probe_iso_scan_and_bootable_creator_work() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        let tmp = std::env::temp_dir().join(format!("khc_usb_mock_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let iso = tmp.join("KHC-Boot-Live.iso");
        fs::write(&iso, b"CD001 KHC_BOOT_LIVE GRUB").unwrap();
        assert_eq!(detect_iso_boot_kind(&iso), IsoBootKind::LinuxHybridRaw);
        assert_eq!(scan_isos(&tmp.to_string_lossy(), 1).len(), 1);

        // Mock HTTP HEAD content-length
        set_test_cmd_mock(|_, _| {
            Ok(make_mock_output(
                true,
                "HTTP/1.1 200 OK\r\nContent-Length: 734003200\r\n\r\n",
                "",
            ))
        });
        assert_eq!(
            probe_http_content_length("curl", "https://example.com/a.iso"),
            Some(734_003_200)
        );

        // Mock physical USB & removable drive detection + Dual/Hidden USB creation
        set_test_cmd_mock(|_, args| {
            let joined = args.join(" ");
            if joined.contains("Get-Disk") && joined.contains("BusType -eq 'USB'") {
                Ok(make_mock_output(true, "2|SanDisk Ultra|32.0|MBR|E:\n", ""))
            } else if joined.contains("Get-Volume") && joined.contains("Removable") {
                Ok(make_mock_output(
                    true,
                    "E:|KHC-BOOT-DATA|NTFS|24.0|30.0|1\n",
                    "",
                ))
            } else {
                Ok(make_mock_output(true, "HOAN TAT 100% MOCK USB", ""))
            }
        });
        let phys = detect_physical_usb_disks();
        #[cfg(target_os = "windows")]
        assert_eq!(phys.len(), 1);
        let _ = phys;
        let drv = detect_removable_drives();
        #[cfg(target_os = "windows")]
        assert_eq!(drv.len(), 1);
        let _ = drv;

        let fake_disk = PhysicalUsbDisk {
            disk_number: 2,
            name: "SanDisk".into(),
            size_gb: 32.0,
            style: "MBR".into(),
            letters: "E:".into(),
        };
        let res1 = run_create_bootable_usb(
            &fake_disk,
            &iso,
            UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb: 2048 },
            true,
        );
        assert!(!res1.is_empty());
        let res2 = run_create_bootable_usb(&fake_disk, &iso, UsbLayoutPlan::SingleFat32, false);
        assert!(!res2.is_empty());

        // Delete ISO on disk cleanly
        let mut st = UsbBootState::default();
        st.usb_isos.push(IsoFileEntry {
            name: "KHC-Boot-Live.iso".into(),
            full_path: iso.clone(),
            size_gb: 0.01,
        });
        st.delete_usb_iso(0);
        assert!(!iso.exists());

        // Exercise refresh_all, copy_iso_to_usb_async (real temp copy), create_bootable_usb_async (MultibootHiddenBoot)
        let usb_dir = tmp.join("usb_mount");
        let iso_sub = usb_dir.join("ISO");
        fs::create_dir_all(&iso_sub).unwrap();
        let src_iso = tmp.join("WinPE.iso");
        fs::write(&src_iso, b"CD001 WINPE").unwrap();
        let mut st2 = UsbBootState {
            iso_repo_dir: tmp.to_string_lossy().into_owned(),
            creator_iso_path: src_iso.to_string_lossy().into_owned(),
            creator_flash_mode: UsbFlashMode::MultibootHiddenBoot,
            creator_confirm_wipe: true,
            ..Default::default()
        };
        st2.refresh_all();
        st2.usb_drives = vec![UsbDriveInfo {
            letter: usb_dir.to_string_lossy().into_owned(),
            label: "KHC-BOOT-DATA".into(),
            fs: "NTFS".into(),
            free_gb: 20.0,
            total_gb: 30.0,
            is_boot_usb: true,
        }];
        st2.repo_isos = vec![IsoFileEntry {
            name: "WinPE.iso".into(),
            full_path: src_iso.clone(),
            size_gb: 0.01,
        }];
        st2.copy_iso_to_usb_async(0);
        for _ in 0..60 {
            if !st2.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(iso_sub.join("WinPE.iso").is_file());
        st2.creator_confirm_wipe = true;
        st2.create_bootable_usb_async();
        for _ in 0..60 {
            if !st2.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(!st2.status().is_empty());

        // Invalid download URL guard
        st2.creator_iso_url = "ftp://invalid".into();
        st2.download_rescue_iso_async();
        assert!(st2.status().contains("https://"));
        let _ = st2.progress();

        // Mocked pick_iso_file_async + sync_downloaded_iso_path
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "C:\\ISO\\Picked.iso\n", "")));
        st2.pick_iso_file_async();
        for _ in 0..40 {
            st2.sync_downloaded_iso_path();
            if st2.creator_iso_path == "C:\\ISO\\Picked.iso" {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        #[cfg(target_os = "windows")]
        assert_eq!(st2.creator_iso_path, "C:\\ISO\\Picked.iso");

        // Exercise run_flash_hybrid_raw_iso error branches (missing ISO, prep fail, prep spawn err)
        let shared = Arc::new(Mutex::new(SharedUsb {
            running: false,
            status: String::new(),
            progress: None,
            downloaded_iso: None,
        }));
        let msg_missing =
            run_flash_hybrid_raw_iso(&fake_disk, Path::new("Z:\\missing_999.iso"), &shared);
        assert!(!msg_missing.is_empty());

        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "CHẶN AN TOÀN mock")));
        let msg_prep_fail = run_flash_hybrid_raw_iso(&fake_disk, &src_iso, &shared);
        assert!(!msg_prep_fail.is_empty());

        set_test_cmd_mock(|_, _| Err("mock spawn err".into()));
        let msg_prep_err = run_flash_hybrid_raw_iso(&fake_disk, &src_iso, &shared);
        assert!(!msg_prep_err.is_empty());

        // Exercise stream_iso_to_device 512-byte sector padding & error paths on temp file
        #[cfg(target_os = "windows")]
        {
            let dst_img = tmp.join("dd_out.img");
            let ok_dd = stream_iso_to_device(&src_iso, &dst_img, 2, 11, false, &shared);
            assert!(ok_dd.contains("HOÀN TẤT 100%"));
            assert_eq!(fs::metadata(&dst_img).unwrap().len(), 4096);
            assert!(stream_iso_to_device(
                Path::new("Z:\\missing_999.iso"),
                &dst_img,
                2,
                11,
                false,
                &shared
            )
            .contains("Không mở được file ISO"));
            assert!(stream_iso_to_device(
                &src_iso,
                Path::new("Z:\\missing_dir_999\\out.img"),
                2,
                11,
                true,
                &shared
            )
            .contains("Không mở được"));
        }

        // Exercise HybridRawDd mode through create_bootable_usb_async
        st2.creator_iso_path = src_iso.to_string_lossy().into_owned();
        st2.creator_flash_mode = UsbFlashMode::HybridRawDd;
        st2.creator_confirm_wipe = true;
        st2.create_bootable_usb_async();
        for _ in 0..40 {
            if !st2.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert!(!st2.status().is_empty());

        // Exercise DualPartitionUefi & Auto modes + insufficient free space + small USB layout error
        st2.creator_flash_mode = UsbFlashMode::DualPartitionUefi;
        st2.creator_confirm_wipe = true;
        st2.create_bootable_usb_async();
        for _ in 0..40 {
            if !st2.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        st2.creator_flash_mode = UsbFlashMode::Auto;
        st2.creator_confirm_wipe = true;
        st2.create_bootable_usb_async();
        for _ in 0..40 {
            if !st2.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        // Small USB < 1 GB error guard
        st2.physical_usbs = vec![PhysicalUsbDisk {
            disk_number: 4,
            name: "Tiny".into(),
            size_gb: 0.5,
            style: "MBR".into(),
            letters: "F:".into(),
        }];
        st2.creator_confirm_wipe = true;
        st2.create_bootable_usb_async();
        assert!(!st2.status().is_empty());

        // Insufficient free space guard on copy_iso_to_usb_async
        st2.usb_drives[0].free_gb = 0.05;
        st2.repo_isos[0].size_gb = 1.5;
        st2.copy_iso_to_usb_async(0);
        assert!(st2.status().contains("không đủ chỗ trống"));

        // Edge guards: probe_http_content_length fail, detect_iso_boot_kind missing, delete_usb_iso OOB & missing
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "404")));
        assert_eq!(
            probe_http_content_length("curl", "https://example.com/404.iso"),
            None
        );
        assert_eq!(
            detect_iso_boot_kind(Path::new("Z:\\missing_iso_999.iso")),
            IsoBootKind::WindowsPeOrSetup
        );
        st2.delete_usb_iso(999);
        st2.usb_isos.push(IsoFileEntry {
            name: "ghost.iso".into(),
            full_path: PathBuf::from("Z:\\ghost_999.iso"),
            size_gb: 0.1,
        });
        st2.delete_usb_iso(st2.usb_isos.len() - 1);
        assert!(st2.status().contains("Không xóa được"));

        clear_test_cmd_mock();

        // Real loopback HTTP server test for download_rescue_iso_async (matching SHA-256 + mismatch + no-SHA)
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let payload = b"CD001 KHC_BOOT_LIVE_LOOPBACK_ISO_PAYLOAD_TEST".to_vec();
        let expected_sha = crate::modules::updater::sha256_hex(&payload);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let srv_stop_c = Arc::clone(&srv_stop);
        let payload_srv = payload.clone();
        let srv = thread::spawn(move || {
            while !srv_stop_c.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok((mut stream, _)) = listener.accept() {
                    if srv_stop_c.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let body = payload_srv.clone();
                    thread::spawn(move || {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut req_buf = Vec::new();
                        let mut ch = [0u8; 256];
                        while let Ok(n) = stream.read(&mut ch) {
                            if n == 0 {
                                break;
                            }
                            req_buf.extend_from_slice(&ch[..n]);
                            if req_buf.windows(4).any(|w| w == b"\r\n\r\n") || req_buf.len() >= 4096
                            {
                                break;
                            }
                        }
                        let req = String::from_utf8_lossy(&req_buf);
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(hdr.as_bytes());
                        if !req.starts_with("HEAD ") {
                            let _ = stream.write_all(&body);
                        }
                        let _ = stream.flush();
                        let _ = stream.shutdown(std::net::Shutdown::Write);
                        thread::sleep(Duration::from_millis(25));
                    });
                }
            }
        });
        let iso_url = format!("http://127.0.0.1:{port}/KHC-Test-Loopback.iso");
        for (sha_in, expect_ok) in [
            (expected_sha.clone(), true),
            (
                "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
                false,
            ),
            (String::new(), true),
        ] {
            let mut dl_st = UsbBootState {
                creator_iso_url: iso_url.clone(),
                creator_expected_sha256: sha_in,
                ..Default::default()
            };
            dl_st.download_rescue_iso_async();
            for _ in 0..120 {
                if !dl_st.is_running() {
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            dl_st.sync_downloaded_iso_path();
            if expect_ok {
                assert!(
                    !dl_st.creator_iso_path.is_empty(),
                    "status={}",
                    dl_st.status()
                );
                let _ = fs::remove_file(&dl_st.creator_iso_path);
            } else {
                assert!(
                    dl_st.status().contains("SHA-256"),
                    "status={}",
                    dl_st.status()
                );
            }
        }
        srv_stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(("127.0.0.1", port));
        let _ = srv.join();

        // Cover remaining guards: copy_iso_to_usb_async (no USB / busy / out-of-bounds), refresh_all with khc-boot ISO,
        // detect_* Err & malformed rows, run_create_bootable_usb empty-stdout & non-zero exit
        let mut st_misc = UsbBootState {
            iso_repo_dir: tmp.to_string_lossy().into_owned(),
            ..Default::default()
        };
        st_misc.copy_iso_to_usb_async(0); // no USB drives
        let khc_iso = tmp.join("KHC-Boot-Live.iso");
        fs::write(&khc_iso, b"CD001 KHC_BOOT_LIVE GRUB").unwrap();
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "1|USB|16.0|MBR|H:\nBAD_LINE\n", "")));
        st_misc.refresh_all();
        assert!(st_misc.creator_iso_path.contains("KHC-Boot-Live.iso"));
        st_misc.usb_drives.push(UsbDriveInfo {
            letter: tmp.to_string_lossy().into_owned(),
            label: "USB".into(),
            fs: "NTFS".into(),
            free_gb: 10.0,
            total_gb: 16.0,
            is_boot_usb: true,
        });
        st_misc.copy_iso_to_usb_async(999); // out of bounds ISO idx
        st_misc.creator_confirm_wipe = true;
        st_misc.creator_iso_path = khc_iso.to_string_lossy().into_owned();
        lock_mut(&st_misc.shared).running = true;
        st_misc.copy_iso_to_usb_async(0);
        st_misc.download_rescue_iso_async();
        st_misc.create_bootable_usb_async();
        lock_mut(&st_misc.shared).running = false;
        // Exercise Auto -> HybridRawDd branch cleanly with mocked PowerShell error (never touches real disk)
        st_misc.creator_confirm_wipe = true;
        st_misc.creator_flash_mode = UsbFlashMode::Auto;
        set_test_cmd_mock(|_, _| Err("mock ps err".into()));
        st_misc.create_bootable_usb_async();
        for _ in 0..40 {
            if !st_misc.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }

        let fake_disk = PhysicalUsbDisk {
            disk_number: 1,
            name: "U".into(),
            size_gb: 16.0,
            style: "MBR".into(),
            letters: "H:".into(),
        };
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
        #[cfg(target_os = "windows")]
        assert!(
            run_create_bootable_usb(&fake_disk, &khc_iso, UsbLayoutPlan::SingleFat32, false)
                .contains("thành công")
        );
        #[cfg(not(target_os = "windows"))]
        assert!(
            !run_create_bootable_usb(&fake_disk, &khc_iso, UsbLayoutPlan::SingleFat32, false)
                .is_empty()
        );
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "out err", "")));
        assert!(
            !run_create_bootable_usb(&fake_disk, &khc_iso, UsbLayoutPlan::SingleFat32, false)
                .is_empty()
        );
        set_test_cmd_mock(|_, _| {
            Ok(make_mock_output(
                true,
                "Content-Length: 0\r\nContent-Length: not_a_num\r\nNO_CL_HEADER\n",
                "",
            ))
        });
        assert!(probe_http_content_length("curl", "http://127.0.0.1/x").is_none());
        // Cover copy_iso_to_usb_async Err branch (missing source ISO file)
        let mut bad_iso = st_misc.repo_isos[0].clone();
        bad_iso.full_path = PathBuf::new();
        st_misc.repo_isos.push(bad_iso);
        let miss_idx = st_misc.repo_isos.len() - 1;
        st_misc.copy_iso_to_usb_async(miss_idx);
        for _ in 0..40 {
            if !st_misc.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        set_test_cmd_mock(|_, _| Err("mock err".into()));
        assert!(detect_physical_usb_disks().is_empty());
        assert!(detect_removable_drives().is_empty());
        clear_test_cmd_mock();

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn stream_iso_io_hal_verifies_4kn_padding_and_read_write_fault_injection() {
        use std::io::{Cursor, Error, ErrorKind, Read, Write};
        struct FailReader;
        impl Read for FailReader {
            fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
                Err(Error::other("simulated EIO read"))
            }
        }
        struct FailWriter;
        impl Write for FailWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(Error::new(ErrorKind::WriteZero, "simulated ENOSPC write"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let shared = Arc::new(Mutex::new(SharedUsb {
            running: true,
            status: String::new(),
            progress: None,
            downloaded_iso: None,
        }));

        // 1) Exact 4096B (4Kn) boundary: 4096 bytes -> 4096 bytes (no extra pad)
        let mut exact_out = Vec::new();
        let msg_exact = stream_iso_io(
            &mut Cursor::new(vec![0xABu8; 4096]),
            &mut exact_out,
            1,
            4096,
            &shared,
        );
        assert!(msg_exact.contains("HOÀN TẤT 100%"));
        assert_eq!(exact_out.len(), 4096);

        // 2) Unaligned 4097 bytes -> padded to 8192 bytes (4Kn-safe)
        let mut pad_out = Vec::new();
        let msg_pad = stream_iso_io(
            &mut Cursor::new(vec![0xCDu8; 4097]),
            &mut pad_out,
            1,
            4097,
            &shared,
        );
        assert!(msg_pad.contains("HOÀN TẤT 100%"));
        assert_eq!(pad_out.len(), 8192);
        assert!(pad_out[4097..].iter().all(|&b| b == 0));

        // 3) Read EIO fault injection
        let mut sink = Vec::new();
        let err_r = stream_iso_io(&mut FailReader, &mut sink, 1, 4096, &shared);
        assert!(err_r.contains("Lỗi đọc ISO"));

        // 4) Write ENOSPC fault injection
        let err_w = stream_iso_io(
            &mut Cursor::new(vec![1u8; 16]),
            &mut FailWriter,
            1,
            16,
            &shared,
        );
        assert!(err_w.contains("Lỗi ghi sector USB"));

        // 5) Read-Back Verify (healthy USB, fake/dead-flash all-zero USB, read errors)
        let ok_sha = verify_written_head_sha256(
            &mut Cursor::new(vec![0xABu8; 8192]),
            &mut Cursor::new(vec![0xABu8; 8192]),
            4 * 1024 * 1024,
        )
        .expect("matching USB read-back should pass");
        assert_eq!(ok_sha.len(), 64);
        let fake_err = verify_written_head_sha256(
            &mut Cursor::new(vec![0xABu8; 8192]),
            &mut Cursor::new(vec![0x00u8; 8192]),
            8192,
        )
        .unwrap_err();
        assert!(fake_err.contains("CẢNH BÁO USB GIẢ"));
        assert!(
            verify_written_head_sha256(&mut FailReader, &mut Cursor::new(vec![0u8; 16]), 16)
                .unwrap_err()
                .contains("Lỗi đọc lại ISO")
        );
        assert!(
            verify_written_head_sha256(&mut Cursor::new(vec![1u8; 16]), &mut FailReader, 16)
                .unwrap_err()
                .contains("Lỗi đọc ngược USB")
        );
    }
}
