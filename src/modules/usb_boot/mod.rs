mod raw_flash;
mod win_disk;
mod zero_adk;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests;

pub use zero_adk::{validate_zero_adk_config, ZeroAdkConfig};

use crate::modules::platform::{
    copy_large_file, default_user_dir, lock_mut, run_cmd_with_timeout, silent_cmd,
};
use crate::modules::updater::sha256_file_hex;
use raw_flash::run_flash_hybrid_raw_iso;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use win_disk::{detect_physical_usb_disks, detect_removable_drives, run_create_bootable_usb};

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
         menuentry \"KHC Boot Live Rescue OS - Run in RAM (toram · Rut USB van dung binh thuong)\" {\n\
           linux /live/vmlinuz boot=live toram components quiet splash\n\
           initrd /live/initrd\n\
         }\n\n\
         menuentry \"KHC Boot Live Rescue OS (Safe Graphics - nomodeset)\" {\n\
           linux /live/vmlinuz boot=live components nomodeset\n\
           initrd /live/initrd\n\
         }\n\n\
         menuentry \"KHC Boot Ultra-Light GUI Rescue (512 MB RAM Legacy PC · KHC Boot GUI Only)\" {\n\
           linux /live/vmlinuz boot=live components nomodeset khc_ultralight=1\n\
           initrd /live/initrd\n\
         }\n\n\
         menuentry \"KHC Boot Low-RAM Console Rescue (512 MB RAM Legacy PC · CLI Tools)\" {\n\
           linux /live/vmlinuz boot=live components nomodeset systemd.unit=multi-user.target\n\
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

pub(super) struct SharedUsb {
    pub(super) running: bool,
    pub(super) status: String,
    pub(super) progress: Option<f32>,
    pub(super) downloaded_iso: Option<String>,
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
    pub zero_adk: ZeroAdkConfig,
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
            zero_adk: ZeroAdkConfig::default_with_dir(&default_user_dir("Downloads")),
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
        crate::modules::platform::spawn_bg(Box::new(move || {
            let picked = pick_native_iso_file();
            if let Some(path) = picked {
                {
                    let mut g = lock_mut(&shared);
                    g.downloaded_iso = Some(path.clone());
                    g.status = format!("Đã chọn tệp ISO: {path}");
                }
            }
        }));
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
        crate::modules::platform::spawn_bg(Box::new(move || {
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
                    "--speed-time",
                    "30",
                    "--speed-limit",
                    "1024",
                    "--max-time",
                    "1800",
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
        }));
    }

    /// Builds a clean, Microsoft-signed WinPE/WinRE rescue environment directly from the
    /// running Windows 10/11 host (0 MB Windows ADK download) and optionally flashes it to USB.
    pub fn build_zero_adk_winpe_async(&mut self) {
        if self.is_running() {
            return;
        }
        if let Err(e) = validate_zero_adk_config(&self.zero_adk) {
            lock_mut(&self.shared).status = e;
            return;
        }
        let target_usb = if self.zero_adk.flash_to_selected_usb {
            if !self.creator_confirm_wipe {
                lock_mut(&self.shared).status =
                    "CHẶN AN TOÀN: Hãy tích xác nhận XÓA SẠCH ổ USB ở khung trên trước khi nạp Zero-ADK lên USB!"
                        .to_string();
                return;
            }
            let Some(disk) = self.physical_usbs.get(self.selected_phys_idx).cloned() else {
                lock_mut(&self.shared).status =
                    "Chưa chọn ổ USB vật lý nào! Hãy cắm USB rồi bấm 'Quét lại USB & Kho ISO'."
                        .to_string();
                return;
            };
            self.creator_confirm_wipe = false;
            Some(disk)
        } else {
            None
        };

        let cfg = self.zero_adk.clone();
        {
            let mut g = lock_mut(&self.shared);
            g.running = true;
            g.progress = None;
            g.status = if let Some(ref d) = target_usb {
                format!(
                    "Đang dựng WinPE Zero-ADK từ Winre.wim & nạp thẳng lên USB Disk {} ({})...",
                    d.disk_number, d.name
                )
            } else {
                format!(
                    "Đang dựng WinPE Zero-ADK (không cần ADK 10 GB) ra thư mục {}...",
                    cfg.out_dir
                )
            };
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            crate::modules::platform::append_app_log(
                "ZERO_ADK_WINPE",
                &format!(
                    "out={} export_host={} flash_usb={}",
                    cfg.out_dir, cfg.export_host_drivers, cfg.flash_to_selected_usb
                ),
            );
            let msg = zero_adk::run_zero_adk_build(&cfg, target_usb.as_ref());
            let built_iso = PathBuf::from(cfg.out_dir.trim()).join("KHC-Boot-WinPE-ZeroADK.iso");
            let mut g = lock_mut(&shared);
            g.running = false;
            g.progress = None;
            if built_iso.is_file() {
                g.downloaded_iso = Some(built_iso.to_string_lossy().into_owned());
            }
            g.status = msg;
        }));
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

    /// Build safe `diskpart` script to lock (`readonly=true`, anti-ransomware/autorun) or unlock a USB disk.
    pub fn build_usb_readonly_script(disk_num: u32, readonly: bool) -> Result<String, String> {
        if disk_num > 32 {
            return Err(format!("Số Disk USB không hợp lệ: {disk_num} (tối đa 32)."));
        }
        let op = if readonly { "set" } else { "clear" };
        Ok(format!(
            "select disk {disk_num}\nattributes disk {op} readonly\nexit\n"
        ))
    }

    /// Generates a safe PowerShell script to update ONLY the Hidden Boot Partition (FAT32)
    /// of a Dual-Partition USB from a new ISO while 100% preserving the Data Partition (ISOs, Drivers, Files).
    pub fn build_update_hidden_boot_ps(disk_num: u32, iso_path: &str) -> Result<String, String> {
        if disk_num > 32 {
            return Err(format!("Số Disk USB không hợp lệ: {disk_num}."));
        }
        let iso = iso_path.trim();
        if iso.is_empty() || !iso.to_ascii_lowercase().ends_with(".iso") {
            return Err("Hãy chọn tệp .iso Boot mới hợp lệ để cập nhật phân vùng Boot ẩn.".into());
        }
        let iso_q = crate::modules::platform::ps_escape_single_quoted(iso);
        Ok(format!(
            "$ErrorActionPreference='Stop'\r\n\
             $disk = Get-Disk -Number {disk_num} -ErrorAction Stop\r\n\
             if ($disk.BusType -ne 'USB') {{ throw 'CHAN AN TOAN: Disk {disk_num} khong phai o USB!' }}\r\n\
             $bootPart = Get-Partition -DiskNumber {disk_num} | Where-Object {{ $_.Size -lt 6GB -and ($_.MbrType -in @(11,12,23) -or $_.GptType -eq '{{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}}') }} | Select-Object -First 1\r\n\
             if (-not $bootPart) {{ throw 'Khong tim thay phan vung Boot FAT32 an tren USB Disk {disk_num}!' }}\r\n\
             $used = (Get-Volume | Where-Object {{ $_.DriveLetter }}).DriveLetter\r\n\
             $tmpLtr = ([char[]]([char]'Z'..[char]'N') | Where-Object {{ $used -notcontains $_ }} | Select-Object -First 1).ToString()\r\n\
             $wasHidden = -not [bool]$bootPart.DriveLetter\r\n\
             if ($wasHidden) {{ Set-Partition -DiskNumber {disk_num} -PartitionNumber $bootPart.PartitionNumber -NewDriveLetter $tmpLtr }} else {{ $tmpLtr = $bootPart.DriveLetter.ToString() }}\r\n\
             $img = Mount-DiskImage -ImagePath '{iso_q}' -PassThru\r\n\
             try {{\r\n\
               Start-Sleep -Seconds 1\r\n\
               $isoLtr = ($img | Get-Volume | Select-Object -First 1).DriveLetter\r\n\
               if (-not $isoLtr) {{ throw 'Khong mount duoc ISO!' }}\r\n\
               & robocopy.exe \"${{isoLtr}}:\\\" \"${{tmpLtr}}:\\\" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null\r\n\
               if ($LASTEXITCODE -ge 8) {{ throw \"robocopy loi (exit $LASTEXITCODE)!\" }}\r\n\
               Write-Output \"HOAN TAT: Da cap nhat phan vung Boot an tren Disk {disk_num} (giu nguyen 100% phan vung Data & kho ISO)!\"\r\n\
             }} finally {{\r\n\
               Dismount-DiskImage -ImagePath '{iso_q}' -ErrorAction SilentlyContinue | Out-Null\r\n\
               if ($wasHidden) {{ Remove-PartitionAccessPath -DiskNumber {disk_num} -PartitionNumber $bootPart.PartitionNumber -AccessPath \"${{tmpLtr}}:\\\" -ErrorAction SilentlyContinue }}\r\n\
             }}\r\n"
        ))
    }

    /// Updates ONLY the Hidden Boot Partition of the selected USB from `creator_iso_path`,
    /// preserving Partition 2 (Data / ISOs / Drivers / Tools) untouched.
    pub fn update_hidden_boot_preserve_data_async(&self) {
        if self.is_running() {
            return;
        }
        let Some(disk) = self.physical_usbs.get(self.selected_phys_idx).cloned() else {
            lock_mut(&self.shared).status =
                "Chưa chọn ổ USB vật lý nào! Bấm 'Quét lại USB & ISO' trước.".to_string();
            return;
        };
        let ps = match Self::build_update_hidden_boot_ps(disk.disk_number, &self.creator_iso_path) {
            Ok(s) => s,
            Err(e) => {
                lock_mut(&self.shared).status = e;
                return;
            }
        };
        {
            let mut g = lock_mut(&self.shared);
            g.running = true;
            g.status = format!(
                "Đang cập nhật phân vùng Boot ẩn trên USB Disk {} (giữ nguyên 100% Data & ISO)...",
                disk.disk_number
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            crate::modules::platform::append_app_log(
                "USB_UPDATE_HIDDEN_BOOT",
                &format!("Disk {} ({})", disk.disk_number, disk.name),
            );
            #[cfg(target_os = "windows")]
            let msg = {
                let mut cmd = silent_cmd("powershell");
                cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
                match run_cmd_with_timeout(cmd, Duration::from_secs(300)) {
                    Ok(o) if o.status.success() => {
                        let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
                        if out.is_empty() {
                            format!(
                                "HOÀN TẤT: Đã cập nhật phân vùng Boot ẩn trên USB Disk {} (giữ nguyên Data)!",
                                disk.disk_number
                            )
                        } else {
                            out
                        }
                    }
                    Ok(o) => format!(
                        "Lỗi cập nhật phân vùng Boot ẩn: {}",
                        String::from_utf8_lossy(&o.stderr).trim()
                    ),
                    Err(e) => format!("Lỗi chạy PowerShell cập nhật Boot ẩn: {e}"),
                }
            };
            #[cfg(not(target_os = "windows"))]
            let msg = {
                let _ = ps;
                "Cập nhật phân vùng Boot ẩn (giữ nguyên Data) hỗ trợ trên Windows / WinPE."
                    .to_string()
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg;
        }));
    }

    /// Lock or unlock the selected physical USB disk as Read-Only (`diskpart attributes disk set/clear readonly`).
    pub fn set_selected_usb_readonly_async(&self, readonly: bool) {
        if self.is_running() {
            return;
        }
        let Some(disk) = self.physical_usbs.get(self.selected_phys_idx).cloned() else {
            lock_mut(&self.shared).status =
                "Chưa chọn ổ USB vật lý nào! Bấm 'Quét lại USB & ISO' trước.".to_string();
            return;
        };
        let script = match Self::build_usb_readonly_script(disk.disk_number, readonly) {
            Ok(s) => s,
            Err(e) => {
                lock_mut(&self.shared).status = e;
                return;
            }
        };
        {
            let mut g = lock_mut(&self.shared);
            g.running = true;
            g.status = if readonly {
                format!(
                    "Đang khóa chỉ-đọc chống virus cho USB Disk {} ({})...",
                    disk.disk_number, disk.name
                )
            } else {
                format!(
                    "Đang mở khóa ghi cho USB Disk {} ({})...",
                    disk.disk_number, disk.name
                )
            };
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = {
                crate::modules::platform::append_app_log(
                    "USB_READONLY",
                    &format!("Disk {} readonly={readonly}", disk.disk_number),
                );
                #[cfg(target_os = "windows")]
                {
                    let tmp = std::env::temp_dir().join(format!(
                        "khc_usb_ro_{}_{}.txt",
                        std::process::id(),
                        disk.disk_number
                    ));
                    match crate::modules::platform::run_diskpart_file(
                        &tmp,
                        &script,
                        Duration::from_secs(30),
                    ) {
                        Ok(o) if o.status.success() => {
                            if readonly {
                                format!(
                                    "ĐÃ KHÓA CHỈ-ĐỌC (CHỐNG VIRUS) cho USB Disk {} ({})!",
                                    disk.disk_number, disk.name
                                )
                            } else {
                                format!(
                                    "ĐÃ MỞ KHÓA GHI cho USB Disk {} ({})!",
                                    disk.disk_number, disk.name
                                )
                            }
                        }
                        Ok(o) => format!(
                            "diskpart báo lỗi mã {:?}: {}",
                            o.status.code(),
                            String::from_utf8_lossy(&o.stderr).trim()
                        ),
                        Err(e) => format!("Lỗi chạy diskpart: {e}"),
                    }
                }
                #[cfg(target_os = "linux")]
                {
                    let _ = script;
                    let dev = disk.letters.trim();
                    if !dev.starts_with("/dev/sd") {
                        format!("CHẶN AN TOÀN: Thiết bị '{dev}' không phải ổ USB /dev/sdX hợp lệ!")
                    } else {
                        let flag = if readonly { "--setro" } else { "--setrw" };
                        let mut c = silent_cmd("blockdev");
                        c.args([flag, dev]);
                        match run_cmd_with_timeout(c, Duration::from_secs(15)) {
                            Ok(o) if o.status.success() => format!(
                                "ĐÃ {} cho USB {dev} ({}) trên Linux!",
                                if readonly {
                                    "KHÓA CHỈ-ĐỌC"
                                } else {
                                    "MỞ KHÓA GHI"
                                },
                                disk.name
                            ),
                            Ok(o) => format!(
                                "blockdev lỗi (cần sudo): {}",
                                String::from_utf8_lossy(&o.stderr).trim()
                            ),
                            Err(e) => format!("Lỗi chạy blockdev: {e}"),
                        }
                    }
                }
                #[cfg(target_os = "macos")]
                {
                    let _ = script;
                    let dev = disk.letters.trim();
                    if !dev.starts_with("/dev/disk") || dev == "/dev/disk0" {
                        format!("CHẶN AN TOÀN: Thiết bị '{dev}' không phải ổ USB rời hợp lệ!")
                    } else {
                        let mut c = silent_cmd("diskutil");
                        if readonly {
                            c.args(["mountDisk", "readOnly", dev]);
                        } else {
                            c.args(["mountDisk", dev]);
                        }
                        match run_cmd_with_timeout(c, Duration::from_secs(15)) {
                            Ok(o) if o.status.success() => format!(
                                "ĐÃ {} cho USB {dev} trên macOS!",
                                if readonly {
                                    "GẮN CHỈ-ĐỌC"
                                } else {
                                    "MỞ KHÓA GHI"
                                }
                            ),
                            Ok(o) => format!(
                                "diskutil lỗi: {}",
                                String::from_utf8_lossy(&o.stderr).trim()
                            ),
                            Err(e) => format!("Lỗi chạy diskutil: {e}"),
                        }
                    }
                }
                #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
                {
                    let _ = script;
                    "Khóa chỉ-đọc USB chưa hỗ trợ trên nền tảng này.".to_string()
                }
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg;
        }));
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
        crate::modules::platform::spawn_bg(Box::new(move || {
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
        }));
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
        crate::modules::platform::spawn_bg(Box::new(move || {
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
        }));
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
