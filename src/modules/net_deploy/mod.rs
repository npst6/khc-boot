mod auto_install;
mod http_server;
mod proxy_dhcp;
mod tftp_server;
mod win_deploy;
pub mod wintune_slim;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests;

use crate::modules::platform::{default_user_dir, lock_mut, run_cmd_with_timeout, silent_cmd};
use std::fs;
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::thread;
use std::time::Duration;

use http_server::run_http_loop;
use tftp_server::run_tftp_loop;
#[cfg(target_os = "windows")]
use win_deploy::execute_windows_online_deploy;
pub use win_deploy::WinDeployProOptions;
use win_deploy::{
    build_diskpart_uefi_script_with_letters, generate_lan_partclone_sh,
    generate_pro_post_install_apps_ps1, generate_pro_unattend_xml, inspect_wim_editions,
};

#[derive(Debug, Clone)]
pub struct PhysicalDiskInfo {
    pub number: u32,
    pub name: String,
    pub size_gb: f64,
    pub bus_type: String,
    pub is_boot_or_usb: bool,
}

#[derive(Default)]
struct SharedDeploy {
    running: bool,
    status: String,
    log: Vec<String>,
    log_text: Arc<str>,
    disks: Vec<PhysicalDiskInfo>,
}

pub struct NetDeployState {
    // Online OS Deploy config
    pub image_source: String,
    pub driver_dir: String,
    pub target_disk: u32,
    pub edition_index: u32,
    pub computer_name: String,
    pub enable_unattend: bool,
    pub enable_auto_driver: bool,
    pub pro_opts: WinDeployProOptions,
    pub confirm_wipe: bool,
    pub magic_username: String,
    pub magic_auto_reboot: bool,
    pub magic_confirm: bool,
    pub unattend_export_dir: String,
    pub unattend_export_status: String,
    pub wintune_preset: wintune_slim::WinTunePreset,
    pub wintune_update: wintune_slim::UpdatePolicy,
    pub wintune_dns_cf: bool,
    pub slim_opts: wintune_slim::SlimIsoOptions,
    pub direct_iso_path: String,
    pub direct_iso_mode: wintune_slim::DirectIsoInstallMode,
    pub direct_iso_confirm: bool,
    deploy_shared: Arc<Mutex<SharedDeploy>>,

    // LAN HTTP ISO/Image Server
    pub http_root: String,
    pub http_bind_ip: String,
    pub http_port: u16,
    pub http_pin: String,
    http_wake_ip: Arc<Mutex<String>>,
    http_running: Arc<AtomicBool>,
    http_hits: Arc<AtomicU64>,
    http_status: Arc<Mutex<String>>,

    // LAN PXE TFTP Boot Server
    pub tftp_root: String,
    pub tftp_port: u16,
    tftp_running: Arc<AtomicBool>,
    tftp_hits: Arc<AtomicU64>,
    tftp_status: Arc<Mutex<String>>,

    // Multi-PC LAN Partclone / WIM Broadcast Kit
    pub lan_clone_image: String,
    pub lan_clone_fs: String,
    pub lan_clone_target_dev: String,
    pub lan_clone_status: String,

    local_ips: Arc<Mutex<Vec<String>>>,
}

impl Drop for NetDeployState {
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn drop(&mut self) {
        if self.http_running.swap(false, Ordering::SeqCst) {
            let wake_ip = lock_mut(&self.http_wake_ip).clone();
            let _ = TcpStream::connect((wake_ip.as_str(), self.http_port));
        }
        self.tftp_running.store(false, Ordering::SeqCst);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn default_winpe_drivers_dir() -> String {
    if PathBuf::from("X:\\KHC_Boot\\Drivers").exists() {
        "X:\\KHC_Boot\\Drivers".to_string()
    } else if PathBuf::from("X:\\KHC Boot\\Drivers").exists() {
        "X:\\KHC Boot\\Drivers".to_string()
    } else {
        String::new()
    }
}

impl Default for NetDeployState {
    fn default() -> Self {
        let default_iso_dir = default_user_dir("KHC Boot-ISOs");
        let default_tftp_dir = default_iso_dir.clone();

        let fast_ip = detect_fast_primary_ip();
        let ips_arc = Arc::new(Mutex::new(vec![fast_ip.clone()]));
        let ips_bg = Arc::clone(&ips_arc);
        // Non-blocking background enumeration of all LAN + Wi-Fi IPv4s (0ms startup delay)
        crate::modules::platform::spawn_bg(Box::new(move || {
            let all = detect_local_ipv4s();
            {
                let mut g = lock_mut(&ips_bg);
                *g = all;
            }
        }));

        let default_drv_dir = default_winpe_drivers_dir();

        Self {
            image_source: format!("http://{}:8090/install.esd", fast_ip),
            driver_dir: default_drv_dir,
            target_disk: 0,
            edition_index: 6, // Windows 11 Pro default in official ESD/WIM
            computer_name: "TECH-PC".to_string(),
            enable_unattend: true,
            enable_auto_driver: true,
            pro_opts: WinDeployProOptions::default(),
            confirm_wipe: false,
            magic_username: "User".to_string(),
            magic_auto_reboot: true,
            magic_confirm: false,
            unattend_export_dir: default_user_dir("KHC-Boot-Unattend"),
            unattend_export_status: String::new(),
            wintune_preset: wintune_slim::WinTunePreset::Standard,
            wintune_update: wintune_slim::UpdatePolicy::SecurityOnly,
            wintune_dns_cf: true,
            slim_opts: wintune_slim::SlimIsoOptions::default(),
            direct_iso_path: String::new(),
            direct_iso_mode: wintune_slim::DirectIsoInstallMode::InPlaceRepairKeepApps,
            direct_iso_confirm: false,
            deploy_shared: Arc::new(Mutex::new(SharedDeploy {
                running: false,
                status:
                    "Sẵn sàng quét ổ đĩa hoặc cài Windows Online (khuyên chạy trong WinPE Pro)."
                        .to_string(),
                log: Vec::new(),
                log_text: Arc::default(),
                disks: Vec::new(),
            })),
            http_root: default_iso_dir,
            http_bind_ip: "0.0.0.0".to_string(),
            http_port: 8090,
            http_pin: String::new(),
            http_wake_ip: Arc::new(Mutex::new("127.0.0.1".to_string())),
            http_running: Arc::new(AtomicBool::new(false)),
            http_hits: Arc::new(AtomicU64::new(0)),
            http_status: Arc::new(Mutex::new("Máy chủ HTTP LAN đang tắt.".to_string())),
            tftp_root: default_tftp_dir,
            tftp_port: 69,
            tftp_running: Arc::new(AtomicBool::new(false)),
            tftp_hits: Arc::new(AtomicU64::new(0)),
            tftp_status: Arc::new(Mutex::new(
                "Máy chủ PXE TFTP (UDP 69) đang tắt.".to_string(),
            )),
            lan_clone_image: "win11-master.pcl.zst".to_string(),
            lan_clone_fs: "ntfs".to_string(),
            lan_clone_target_dev: "/dev/nvme0n1p3".to_string(),
            lan_clone_status: String::new(),
            local_ips: ips_arc,
        }
    }
}

impl NetDeployState {
    pub fn local_ips(&self) -> Vec<String> {
        lock_mut(&self.local_ips).clone()
    }

    pub fn is_deploy_running(&self) -> bool {
        self.deploy_shared
            .lock()
            .map(|g| g.running)
            .unwrap_or(false)
    }

    pub fn deploy_status(&self) -> String {
        self.deploy_shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub fn deploy_log(&self) -> Vec<String> {
        self.deploy_shared
            .lock()
            .map(|g| g.log.clone())
            .unwrap_or_default()
    }

    pub fn deploy_log_text(&self) -> Arc<str> {
        self.deploy_shared
            .lock()
            .map(|g| Arc::clone(&g.log_text))
            .unwrap_or_default()
    }

    pub fn physical_disks(&self) -> Vec<PhysicalDiskInfo> {
        self.deploy_shared
            .lock()
            .map(|g| g.disks.clone())
            .unwrap_or_default()
    }

    pub fn is_http_running(&self) -> bool {
        self.http_running.load(Ordering::Relaxed)
    }

    pub fn http_hits(&self) -> u64 {
        self.http_hits.load(Ordering::Relaxed)
    }

    pub fn http_status(&self) -> String {
        self.http_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn is_tftp_running(&self) -> bool {
        self.tftp_running.load(Ordering::Relaxed)
    }

    pub fn tftp_hits(&self) -> u64 {
        self.tftp_hits.load(Ordering::Relaxed)
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn export_lan_clone_scripts(&mut self) {
        let ip = self
            .local_ips()
            .into_iter()
            .next()
            .unwrap_or_else(|| "127.0.0.1".to_string());
        let port = self.http_port;
        let sh = match generate_lan_partclone_sh(
            &ip,
            port,
            &self.lan_clone_image,
            &self.lan_clone_fs,
            &self.lan_clone_target_dev,
        ) {
            Ok(s) => s,
            Err(e) => {
                self.lan_clone_status = e;
                return;
            }
        };
        let root = PathBuf::from(&self.http_root);
        let _ = fs::create_dir_all(&root);
        let sh_path = root.join("deploy-partclone.sh");
        match fs::write(&sh_path, sh) {
            Ok(()) => {
                self.lan_clone_status = format!(
                    "Đã tạo {}. Trên các máy trạm (KHC-Boot-Live), chạy: curl -fsSL http://{ip}:{port}/deploy-partclone.sh | sh",
                    sh_path.display()
                );
            }
            Err(e) => {
                self.lan_clone_status = format!("Lỗi ghi deploy-partclone.sh: {e}");
            }
        }
    }

    pub fn tftp_status(&self) -> String {
        self.tftp_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn scan_disks_async(&self) {
        let shared = Arc::clone(&self.deploy_shared);
        {
            let mut g = lock_mut(&shared);
            g.status = "Đang quét danh sách ổ cứng vật lý...".to_string();
        }
        crate::modules::platform::spawn_bg(Box::new(move || {
            let disks = query_physical_disks();
            {
                let mut g = lock_mut(&shared);
                let count = disks.len();
                g.disks = disks;
                g.status = format!("Đã quét thấy {count} ổ cứng vật lý.");
            }
        }));
    }

    /// Reads Edition Index list from a local .wim/.esd/.iso using `dism /Get-WimInfo`
    /// so the technician never has to guess which Index is Windows 11 Pro.
    pub fn inspect_editions_async(&self) {
        let source = self.image_source.trim().to_string();
        let shared = Arc::clone(&self.deploy_shared);
        {
            let mut g = lock_mut(&shared);
            if g.running {
                return;
            }
            g.running = true;
            g.log.clear();
            g.log_text = Arc::default();
            g.status = format!("Đang đọc danh sách Edition Index từ {source}...");
        }
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = inspect_wim_editions(&source);
            {
                let mut g = lock_mut(&shared);
                g.running = false;
                g.status =
                    "Đã đọc xong danh sách phiên bản Windows (xem nhật ký bên dưới).".to_string();
                for line in msg.lines() {
                    g.log.push(line.to_string());
                }
                g.log_text = Arc::from(g.log.join("\n"));
            }
        }));
    }

    /// Exports customized `autounattend.xml` + `KHC-Debloat-Apps.ps1` directly to a folder
    /// or the root of an official Microsoft Windows 10/11 USB installer.
    pub fn export_custom_unattend_pack(&mut self) {
        let dir = PathBuf::from(self.unattend_export_dir.trim());
        if self.unattend_export_dir.trim().is_empty() {
            self.unattend_export_status =
                "Hãy nhập thư mục xuất (hoặc gốc ổ USB cài Win, VD E:\\)!".to_string();
            return;
        }
        if let Err(e) = fs::create_dir_all(&dir) {
            self.unattend_export_status = format!("Không tạo được thư mục {}: {e}", dir.display());
            return;
        }
        let xml = generate_pro_unattend_xml(&self.computer_name, &self.pro_opts);
        let ps1 = generate_pro_post_install_apps_ps1(&self.pro_opts);
        let xml_path = dir.join("autounattend.xml");
        let ps1_path = dir.join("KHC-Debloat-Apps.ps1");
        if let Err(e) = fs::write(&xml_path, xml) {
            self.unattend_export_status = format!("Lỗi ghi autounattend.xml: {e}");
            return;
        }
        if let Err(e) = fs::write(&ps1_path, ps1) {
            self.unattend_export_status = format!("Lỗi ghi KHC-Debloat-Apps.ps1: {e}");
            return;
        }
        self.unattend_export_status = format!(
            "ĐÃ XUẤT THÀNH CÔNG: {} & {} (Thả autounattend.xml vào gốc USB cài Win chính chủ Microsoft là tự chạy 100%!)",
            xml_path.display(),
            ps1_path.display()
        );
    }

    /// Runs Zero-USB, Zero-WinPE Direct-ISO Windows Repair (keep files/apps) or Clean Reinstall right on this PC.
    pub fn run_direct_iso_reinstall_async(&mut self, dry_run: bool) {
        if self.is_deploy_running() {
            return;
        }
        if !dry_run && !self.direct_iso_confirm {
            lock_mut(&self.deploy_shared).status =
                "CHẶN AN TOÀN: Hãy tick xác nhận trước khi cài/sửa Windows trực tiếp từ ISO!"
                    .to_string();
            return;
        }
        let xml_path = std::env::temp_dir().join("khc_direct_unattend.xml");
        let xml_str = xml_path.to_string_lossy().into_owned();
        let unattend_opt =
            if self.direct_iso_mode == wintune_slim::DirectIsoInstallMode::CleanReinstallNoUsb {
                Some(xml_str.as_str())
            } else {
                None
            };
        let script = match wintune_slim::build_direct_iso_reinstall_script(
            &self.direct_iso_path,
            self.direct_iso_mode,
            unattend_opt,
        ) {
            Ok(s) => s,
            Err(e) => {
                lock_mut(&self.deploy_shared).status = e;
                return;
            }
        };
        let shared = Arc::clone(&self.deploy_shared);
        if dry_run {
            let mut g = lock_mut(&shared);
            g.status = "Dry-Run Cài/Sửa Windows trực tiếp (0 USB · 0 WinPE) — kịch bản hợp lệ."
                .to_string();
            g.log_text = Arc::from(script);
            return;
        }
        let unattend_body = generate_pro_unattend_xml(&self.computer_name, &self.pro_opts);
        let write_xml =
            self.direct_iso_mode == wintune_slim::DirectIsoInstallMode::CleanReinstallNoUsb;
        {
            let mut g = lock_mut(&shared);
            g.running = true;
            g.status =
                "Đang khởi chạy Windows Setup trực tiếp từ ISO (0 USB · 0 WinPE)...".to_string();
        }
        crate::modules::platform::spawn_bg(Box::new(move || {
            if write_xml {
                let _ = fs::write(&xml_path, unattend_body);
            }
            let tmp = std::env::temp_dir().join("khc_direct_iso_install.ps1");
            let msg = match fs::write(&tmp, &script) {
                Err(e) => format!("Lỗi ghi script: {e}"),
                Ok(()) => {
                    let mut cmd = silent_cmd("powershell");
                    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
                    cmd.arg(&tmp);
                    let res = run_cmd_with_timeout(cmd, Duration::from_secs(1800));
                    let _ = fs::remove_file(&tmp);
                    if write_xml {
                        let _ = fs::remove_file(&xml_path);
                    }
                    match res {
                        Ok(o) => {
                            let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                            if o.status.success() {
                                format!("HOÀN TẤT KHỞI CHẠY CÀI WIN TRỰC TIẾP!\n{out}")
                            } else {
                                format!("LỖI CÀI WIN TRỰC TIẾP: {err}\n{out}")
                            }
                        }
                        Err(e) => format!("Lỗi thực thi: {e}"),
                    }
                }
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg
                .lines()
                .next()
                .unwrap_or("Cài Win trực tiếp")
                .to_string();
            g.log_text = Arc::from(msg);
        }));
    }

    /// Runs KHC WinTune Pro (100% Offline, reversible with Restore Point) or SlimISO WIM-to-ESD Trimmer.
    pub fn run_wintune_or_slim_async(&mut self, is_slim: bool, dry_run: bool) {
        if self.is_deploy_running() {
            return;
        }
        let script = if is_slim {
            match wintune_slim::build_slim_wim_script(&self.slim_opts) {
                Ok(s) => s,
                Err(e) => {
                    lock_mut(&self.deploy_shared).status = e;
                    return;
                }
            }
        } else {
            wintune_slim::build_wintune_script(
                self.wintune_preset,
                self.wintune_update,
                self.wintune_dns_cf,
            )
        };
        let shared = Arc::clone(&self.deploy_shared);
        let label = if is_slim {
            "KHC SlimISO / WIM-to-ESD"
        } else {
            "KHC WinTune Pro (Offline)"
        };
        if dry_run {
            let mut g = lock_mut(&shared);
            g.status = format!("Dry-Run {label} — đã kiểm tra kịch bản hợp lệ.");
            g.log_text = Arc::from(script);
            return;
        }
        {
            let mut g = lock_mut(&shared);
            g.running = true;
            g.status = format!("Đang chạy {label}...");
        }
        crate::modules::platform::spawn_bg(Box::new(move || {
            let tmp = std::env::temp_dir().join(if is_slim {
                "khc_slim_wim.ps1"
            } else {
                "khc_wintune_pro.ps1"
            });
            let msg = match fs::write(&tmp, &script) {
                Err(e) => format!("Lỗi ghi script tạm: {e}"),
                Ok(()) => {
                    let mut cmd = silent_cmd("powershell");
                    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
                    cmd.arg(&tmp);
                    let res = run_cmd_with_timeout(
                        cmd,
                        Duration::from_secs(if is_slim { 3600 } else { 180 }),
                    );
                    let _ = fs::remove_file(&tmp);
                    match res {
                        Ok(o) => {
                            let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                            if o.status.success() {
                                format!("HOÀN TẤT {label}!\n{out}")
                            } else {
                                format!("LỖI {label}: {err}\n{out}")
                            }
                        }
                        Err(e) => format!("Lỗi thực thi {label}: {e}"),
                    }
                }
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg.lines().next().unwrap_or(label).to_string();
            g.log_text = Arc::from(msg);
        }));
    }

    /// 1-Click Zero-Touch Windows Auto-Install: automatically discovers target internal SSD,
    /// locates & validates a real Windows 10/11 ISO/WIM/ESD (or falls back to official Microsoft
    /// online ESD), harvests old drivers, installs UEFI GPT, disables BitLocker 24H2, skips OOBE
    /// completely with AutoLogon, optimizes Windows, installs essential apps, and reboots to Desktop.
    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn start_one_click_magic_install(&self, dry_run: bool) {
        if !dry_run && !self.magic_confirm {
            lock_mut(&self.deploy_shared).status =
                "CHẶN AN TOÀN: Hãy tích xác nhận cài mới Windows lên ổ cứng nội bộ trước khi bấm nút 1 chạm!"
                    .to_string();
            return;
        }
        {
            let mut g = lock_mut(&self.deploy_shared);
            if g.running {
                return;
            }
            g.running = true;
            g.log.clear();
            g.log_text = Arc::default();
            g.status = if dry_run {
                "Đang tự động quét ổ đĩa, tìm ISO/ESD Windows chuẩn & kiểm tra bản Win..."
                    .to_string()
            } else {
                "⚡ ĐANG CÀI WINDOWS TỰ ĐỘNG 1 CHẠM (Zero-Touch -> Vào thẳng Desktop)..."
                    .to_string()
            };
        }

        let username = self.magic_username.trim().to_string();
        let auto_reboot = self.magic_auto_reboot;
        let shared = Arc::clone(&self.deploy_shared);

        crate::modules::platform::spawn_bg(Box::new(move || {
            let push_log = |msg: String| {
                let mut g = lock_mut(&shared);
                if g.log.len() >= 1500 {
                    g.log.remove(0);
                }
                g.log.push(msg);
                g.log_text = Arc::from(g.log.join("\n"));
            };

            let disks = query_physical_disks();
            {
                let mut g = lock_mut(&shared);
                g.disks = disks.clone();
            }
            let plan = match auto_install::build_auto_install_plan(&disks, &username) {
                Ok(p) => p,
                Err(e) => {
                    let mut g = lock_mut(&shared);
                    g.running = false;
                    g.status = e;
                    return;
                }
            };

            push_log(format!(
                "• Ổ đích tự chọn (An toàn, bỏ qua USB): {}",
                plan.target_disk_label
            ));
            push_log(format!("• Nguồn Windows tự tìm: {}", plan.source_label));
            push_log(format!(
                "• Phiên bản Windows tự chọn: {} (Index {})",
                plan.edition_name, plan.edition_index
            ));
            if !plan.old_win_drive.is_empty() {
                push_log(format!(
                    "• Tự động gom Driver từ Windows cũ ({}:\\) trước khi cài → bơm sang Win mới",
                    plan.old_win_drive
                ));
            }
            push_log(format!(
                "• Zero-Touch OOBE: Tự tạo tài khoản '{}' (Admin), AutoLogon vào thẳng Desktop + Tắt BitLocker 24H2 + Bypass Win11 + Tối ưu & Cài 7-Zip/Chrome/EVKey/VC++",
                if plan.local_username.is_empty() { "User" } else { &plan.local_username }
            ));

            if dry_run {
                let mut g = lock_mut(&shared);
                g.running = false;
                g.status =
                    "KIỂM TRA SẴN SÀNG! Bấm 'CÀI WINDOWS TỰ ĐỘNG (1 NÚT BẤM)' để chạy.".to_string();
                return;
            }

            #[cfg(not(target_os = "windows"))]
            {
                let _ = auto_reboot;
                push_log(
                    "Cài Windows tự động 1 chạm chạy trực tiếp trong môi trường Windows / WinPE."
                        .to_string(),
                );
                let mut g = lock_mut(&shared);
                g.running = false;
                g.status = "Hãy khởi động vào WinPE để chạy Cài Windows 1 nút bấm.".to_string();
            }

            #[cfg(target_os = "windows")]
            {
                let res =
                    auto_install::execute_one_click_auto_install(&plan, auto_reboot, &push_log);
                let mut g = lock_mut(&shared);
                g.running = false;
                g.status = match res {
                    Ok(()) => "HOÀN TẤT 100%! Windows mới đã sẵn sàng lên thẳng màn hình Desktop."
                        .to_string(),
                    Err(e) => format!("Cài Windows tự động thất bại: {e}"),
                };
            }
        }));
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn start_online_deploy(&self, dry_run: bool) {
        if !dry_run && !self.confirm_wipe {
            {
                let mut g = lock_mut(&self.deploy_shared);
                g.status = "CHẶN AN TOÀN: hãy tick xác nhận xóa sạch ổ đích trước khi cài thật."
                    .to_string();
            }
            return;
        }
        // Hard safety lock: refuse to wipe any disk flagged as Boot or USB (even if cache was empty)
        if !dry_run {
            let disks = self.physical_disks();
            if is_disk_protected(self.target_disk, &disks) {
                {
                    let mut g = lock_mut(&self.deploy_shared);
                    g.status = format!(
                        "CHẶN AN TOÀN TUYỆT ĐỐI: Disk {} là ổ USB hoặc đang Boot Windows! Không cho phép xóa.",
                        self.target_disk
                    );
                }
                return;
            }
        }
        {
            let mut g = lock_mut(&self.deploy_shared);
            if g.running {
                return;
            }
            g.running = true;
            g.log.clear();
            g.log_text = Arc::default();
            g.status = if dry_run {
                "Đang tạo kịch bản kiểm thử (Dry-Run, không đụng ổ đĩa)...".to_string()
            } else {
                format!(
                    "Đang cài Windows Online lên Disk {} (Edition #{})...",
                    self.target_disk, self.edition_index
                )
            };
        }

        let source = self.image_source.trim().to_string();
        let drv_dir = self.driver_dir.trim().to_string();
        let disk = self.target_disk;
        let idx = self.edition_index.max(1);
        let pc_name = self.computer_name.trim().to_string();
        let unattend = self.enable_unattend;
        let auto_driver = self.enable_auto_driver;
        let pro_opts = self.pro_opts.clone();
        let shared = Arc::clone(&self.deploy_shared);

        crate::modules::platform::spawn_bg(Box::new(move || {
            let push_log = |msg: String| {
                let mut g = lock_mut(&shared);
                if g.log.len() >= 1500 {
                    g.log.remove(0);
                }
                g.log.push(msg);
                g.log_text = Arc::from(g.log.join("\n"));
            };

            let (efi_drv, win_drv) = crate::modules::platform::pick_two_free_drive_letters();
            let dp_script = match build_diskpart_uefi_script_with_letters(disk, efi_drv, win_drv) {
                Ok(s) => s,
                Err(e) => {
                    {
                        let mut g = lock_mut(&shared);
                        g.running = false;
                        g.status = format!("Lỗi cấu hình ổ đĩa: {e}");
                    }
                    return;
                }
            };

            let unattend_xml = if unattend {
                Some(generate_pro_unattend_xml(&pc_name, &pro_opts))
            } else {
                None
            };

            if dry_run {
                push_log(format!("[DRY-RUN] Nguồn ảnh Windows: {source}"));
                if !pro_opts.harvest_old_drivers_drive.trim().is_empty() {
                    push_log(format!(
                        "[DRY-RUN] Gom Driver Windows cũ từ ổ {}: trước khi xóa ổ → bơm sang Win mới",
                        pro_opts.harvest_old_drivers_drive.trim()
                    ));
                }
                push_log(format!(
                    "[DRY-RUN] Kịch bản phân vùng UEFI GPT cho Disk {disk} (EFI={efi_drv}:, Win={win_drv}:):\n{dp_script}"
                ));
                push_log(format!(
                    "[DRY-RUN] Lệnh bung hệ điều hành: dism /Apply-Image /ImageFile:<image> /Index:{idx} /ApplyDir:{win_drv}:\\"
                ));
                push_log(format!(
                    "[DRY-RUN] Lệnh nạp Boot UEFI: bcdboot {win_drv}:\\Windows /s {efi_drv}: /f UEFI"
                ));
                if pro_opts.disable_bitlocker_auto_encrypt || pro_opts.bypass_win11_reqs {
                    push_log(format!(
                        "[DRY-RUN] Bơm Registry Offline: Tắt BitLocker tự mã hóa={}, Bypass Win11/MS Account={}",
                        pro_opts.disable_bitlocker_auto_encrypt, pro_opts.bypass_win11_reqs
                    ));
                }
                if unattend_xml.is_some() {
                    push_log(format!(
                        "[DRY-RUN] Ghi Unattend.xml (bỏ qua MS Account, múi giờ VN, tên máy '{pc_name}') vào {win_drv}:\\Windows\\Panther\\Unattend.xml"
                    ));
                }
                if !drv_dir.is_empty() {
                    push_log(format!(
                        "[DRY-RUN] Nhúng driver offline: dism /Image:{win_drv}:\\ /Add-Driver /Driver:\"{drv_dir}\" /Recurse"
                    ));
                }
                if auto_driver {
                    push_log(format!(
                        "[DRY-RUN] Ghi {win_drv}:\\Windows\\Setup\\Scripts\\SetupComplete.cmd + KHC Boot-AutoDriver.ps1 + KHC-PostInstall-Apps.ps1."
                    ));
                }
                {
                    let mut g = lock_mut(&shared);
                    g.running = false;
                    g.status = "Dry-Run hoàn tất! Xem nhật ký bên dưới trước khi chạy cài thật."
                        .to_string();
                }
                return;
            }

            #[cfg(not(target_os = "windows"))]
            {
                let _ = unattend_xml;
                push_log(
                    "Cài Windows trực tiếp (DISM/diskpart) chỉ chạy trên Windows / WinPE Pro."
                        .to_string(),
                );
                {
                    let mut g = lock_mut(&shared);
                    g.running = false;
                    g.status = "Hãy boot máy khách vào WinPE Pro để cài thật.".to_string();
                }
            }

            #[cfg(target_os = "windows")]
            {
                // Always verify live physical disks right before touching diskpart (blocks stale/empty cache bypass)
                let live_disks = query_physical_disks();
                if live_disks.is_empty() {
                    {
                        let mut g = lock_mut(&shared);
                        g.running = false;
                        g.status = "CHẶN AN TOÀN: Không đọc được danh sách ổ cứng vật lý — hủy cài để bảo vệ dữ liệu!".to_string();
                    }
                    return;
                }
                if is_disk_protected(disk, &live_disks) {
                    {
                        let mut g = lock_mut(&shared);
                        g.running = false;
                        g.disks = live_disks;
                        g.status = format!(
                            "CHẶN AN TOÀN TUYỆT ĐỐI: Disk {disk} là ổ USB hoặc đang Boot Windows! Đã hủy trước khi chạy diskpart."
                        );
                    }
                    return;
                }
                let res = execute_windows_online_deploy(
                    &source,
                    &drv_dir,
                    &dp_script,
                    efi_drv,
                    win_drv,
                    idx,
                    unattend_xml.as_deref(),
                    auto_driver,
                    &pro_opts,
                    &push_log,
                );
                {
                    let mut g = lock_mut(&shared);
                    g.running = false;
                    match res {
                        Ok(()) => {
                            g.status =
                                "HOÀN TẤT CÀI WINDOWS ONLINE! Rút USB/dây mạng và khởi động lại máy."
                                    .to_string();
                        }
                        Err(e) => {
                            g.status = format!("Lỗi cài Windows Online: {e}");
                        }
                    }
                }
            }
        }));
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn toggle_http_server(&mut self) {
        if self.http_running.load(Ordering::Relaxed) {
            self.http_running.store(false, Ordering::SeqCst);
            let wake_ip = lock_mut(&self.http_wake_ip).clone();
            let _ = TcpStream::connect((wake_ip.as_str(), self.http_port));
            {
                let mut s = lock_mut(&self.http_status);
                *s = "Đang dừng máy chủ HTTP LAN...".to_string();
            }
            return;
        }

        let root = PathBuf::from(self.http_root.trim());
        if !root.is_dir() {
            {
                let mut s = lock_mut(&self.http_status);
                *s = format!("Thư mục chia sẻ không tồn tại: {}", root.display());
            }
            return;
        }
        if is_dangerous_root_share(&root) {
            {
                let mut s = lock_mut(&self.http_status);
                *s = format!(
                    "CHẶN AN TOÀN: Không chia sẻ toàn bộ ổ gốc ({}) qua HTTP! Hãy chọn một thư mục ISO riêng.",
                    root.display()
                );
            }
            return;
        }

        let port = self.http_port;
        let bind_ip = self.http_bind_ip.trim().to_string();
        let bind_addr = if bind_ip.is_empty() {
            "0.0.0.0".to_string()
        } else {
            bind_ip
        };
        let running = Arc::clone(&self.http_running);
        let hits = Arc::clone(&self.http_hits);
        let status = Arc::clone(&self.http_status);
        let ip_hint = if bind_addr != "0.0.0.0" {
            bind_addr.clone()
        } else {
            self.local_ips()
                .first()
                .cloned()
                .unwrap_or_else(|| "127.0.0.1".to_string())
        };

        match TcpListener::bind((bind_addr.as_str(), port)) {
            Ok(listener) => {
                let wake = if bind_addr == "0.0.0.0" {
                    "127.0.0.1".to_string()
                } else {
                    bind_addr.clone()
                };
                *lock_mut(&self.http_wake_ip) = wake;
                running.store(true, Ordering::SeqCst);
                let pin = self.http_pin.trim().to_string();
                let pin_hint = if pin.is_empty() {
                    String::new()
                } else {
                    format!("?pin={pin}")
                };
                {
                    let mut s = lock_mut(&status);
                    *s = format!(
                        "ĐANG CHẠY: http://{}:{}/{}  (chia sẻ {})",
                        ip_hint,
                        port,
                        pin_hint,
                        root.display()
                    );
                }
                crate::modules::platform::spawn_bg(Box::new(move || {
                    run_http_loop(listener, root, pin, running, hits, status);
                }));
            }
            Err(e) => {
                let mut s = lock_mut(&status);
                *s = format!("Không mở được cổng HTTP {port}: {e}");
            }
        }
    }

    pub fn toggle_tftp_server(&mut self) {
        if self.tftp_running.load(Ordering::Relaxed) {
            self.tftp_running.store(false, Ordering::SeqCst);
            {
                let mut s = lock_mut(&self.tftp_status);
                *s = "Đang dừng máy chủ PXE TFTP...".to_string();
            }
            return;
        }

        let root = PathBuf::from(self.tftp_root.trim());
        if !root.is_dir() {
            {
                let mut s = lock_mut(&self.tftp_status);
                *s = format!("Thư mục PXE TFTP không tồn tại: {}", root.display());
            }
            return;
        }
        if is_dangerous_root_share(&root) {
            {
                let mut s = lock_mut(&self.tftp_status);
                *s = format!(
                    "CHẶN AN TOÀN: Không chia sẻ toàn bộ ổ gốc ({}) qua TFTP! Hãy chọn một thư mục PXE riêng.",
                    root.display()
                );
            }
            return;
        }

        let port = self.tftp_port;
        let running = Arc::clone(&self.tftp_running);
        let hits = Arc::clone(&self.tftp_hits);
        let status = Arc::clone(&self.tftp_status);

        match UdpSocket::bind(("0.0.0.0", port)) {
            Ok(socket) => {
                let _ = socket.set_read_timeout(Some(Duration::from_millis(300)));
                running.store(true, Ordering::SeqCst);
                let proxy_note = match UdpSocket::bind(("0.0.0.0", 4011)) {
                    Ok(psock) => {
                        let _ = psock.set_read_timeout(Some(Duration::from_millis(300)));
                        let _ = psock.set_broadcast(true);
                        let srv_ip = self
                            .http_bind_ip
                            .parse::<std::net::Ipv4Addr>()
                            .ok()
                            .filter(|ip| !ip.is_unspecified())
                            .or_else(|| {
                                detect_fast_primary_ip()
                                    .parse::<std::net::Ipv4Addr>()
                                    .ok()
                                    .filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
                            })
                            .unwrap_or(std::net::Ipv4Addr::new(127, 0, 0, 1));
                        let p_run = Arc::clone(&running);
                        let p_hits = Arc::clone(&hits);
                        let p_st = Arc::clone(&status);
                        crate::modules::platform::spawn_bg(Box::new(move || {
                            proxy_dhcp::run_proxy_dhcp_loop(psock, srv_ip, p_run, p_hits, p_st);
                        }));
                        " + ProxyDHCP (UDP 4011)"
                    }
                    Err(_) => "",
                };
                {
                    let mut s = lock_mut(&status);
                    *s = format!(
                        "ĐANG CHẠY PXE TFTP (UDP {port}){proxy_note} — gốc: {}",
                        root.display()
                    );
                }
                crate::modules::platform::spawn_bg(Box::new(move || {
                    run_tftp_loop(socket, root, running, hits, status);
                }));
            }
            Err(e) => {
                let mut s = lock_mut(&status);
                *s = format!("Không mở được cổng UDP {port} (cần quyền Admin): {e}");
            }
        }
    }
}

fn query_physical_disks() -> Vec<PhysicalDiskInfo> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Get-Disk | Sort-Object Number | ForEach-Object {
  "$($_.Number)|$($_.FriendlyName)|$([math]::Round($_.Size/1GB,1))|$($_.BusType)|$($_.IsBoot -or $_.BusType -eq 'USB')"
}
"#;
        let mut pc = silent_cmd("powershell");
        pc.args(["-NoProfile", "-Command", script]);
        if let Ok(out) = run_cmd_with_timeout(pc, Duration::from_secs(15)) {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|line| {
                    let parts: Vec<&str> = line.split('|').collect();
                    if parts.len() < 5 {
                        return None;
                    }
                    Some(PhysicalDiskInfo {
                        number: parts[0].trim().parse().ok()?,
                        name: parts[1].trim().to_string(),
                        size_gb: parts[2].trim().parse().unwrap_or(0.0),
                        bus_type: parts[3].trim().to_string(),
                        is_boot_or_usb: parts[4].trim().eq_ignore_ascii_case("True"),
                    })
                })
                .collect();
        }
    }
    Vec::new()
}

pub fn is_dangerous_root_share(path: &Path) -> bool {
    // Reject filesystem root ("/", "C:\", "D:\") to prevent accidentally exposing entire OS/data drives
    path.parent().is_none()
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn detect_fast_primary_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn detect_local_ipv4s() -> Vec<String> {
    let mut ips: Vec<String> = Vec::new();
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("powershell");
        cmd.args([
            "-NoProfile",
            "-Command",
            "(Get-NetIPAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' }).IPAddress",
        ]);
        if let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(10)) {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let ip = line.trim();
                if !ip.is_empty() && !ips.iter().any(|x| x == ip) {
                    ips.push(ip.to_string());
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("sh");
        cmd.args(["-c", "hostname -I 2>/dev/null"]);
        if let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(5)) {
            for tok in String::from_utf8_lossy(&out.stdout).split_whitespace() {
                if !tok.contains(':') && !tok.starts_with("127.") && !ips.iter().any(|x| x == tok) {
                    ips.push(tok.to_string());
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("sh");
        cmd.args([
            "-c",
            "ifconfig | awk '/inet /{if($2!=\"127.0.0.1\") print $2}'",
        ]);
        if let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(5)) {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let ip = line.trim();
                if !ip.is_empty() && !ips.iter().any(|x| x == ip) {
                    ips.push(ip.to_string());
                }
            }
        }
    }
    if ips.is_empty() {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect("8.8.8.8:80").is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    ips.push(addr.ip().to_string());
                }
            }
        }
    }
    if ips.is_empty() {
        ips.push("127.0.0.1".to_string());
    }
    ips
}

pub fn is_disk_protected(disk_num: u32, disks: &[PhysicalDiskInfo]) -> bool {
    disks
        .iter()
        .any(|d| d.number == disk_num && d.is_boot_or_usb)
}
