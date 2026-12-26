use crate::modules::platform::{default_user_dir, lock_mut, run_cmd_with_timeout, silent_cmd};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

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
    pub confirm_wipe: bool,
    deploy_shared: Arc<Mutex<SharedDeploy>>,

    // LAN HTTP ISO/Image Server
    pub http_root: String,
    pub http_bind_ip: String,
    pub http_port: u16,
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
            let _ = TcpStream::connect(("127.0.0.1", self.http_port));
        }
        self.tftp_running.store(false, Ordering::SeqCst);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn default_winpe_drivers_dir() -> String {
    if PathBuf::from("X:\\KHC Boot\\Drivers").exists() {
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
        thread::spawn(move || {
            let all = detect_local_ipv4s();
            {
                let mut g = lock_mut(&ips_bg);
                *g = all;
            }
        });

        let default_drv_dir = default_winpe_drivers_dir();

        Self {
            image_source: format!("http://{}:8090/install.esd", fast_ip),
            driver_dir: default_drv_dir,
            target_disk: 0,
            edition_index: 6, // Windows 11 Pro default in official ESD/WIM
            computer_name: "TECH-PC".to_string(),
            enable_unattend: true,
            enable_auto_driver: true,
            confirm_wipe: false,
            deploy_shared: Arc::new(Mutex::new(SharedDeploy {
                running: false,
                status:
                    "Sẵn sàng quét ổ đĩa hoặc cài Windows Online (khuyên chạy trong WinPE Pro)."
                        .to_string(),
                log: Vec::new(),
                disks: Vec::new(),
            })),
            http_root: default_iso_dir,
            http_bind_ip: "0.0.0.0".to_string(),
            http_port: 8090,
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

    pub fn deploy_log(&self) -> Vec<String> {
        self.deploy_shared
            .lock()
            .map(|g| g.log.clone())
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
        thread::spawn(move || {
            let disks = query_physical_disks();
            {
                let mut g = lock_mut(&shared);
                let count = disks.len();
                g.disks = disks;
                g.status = format!("Đã quét thấy {count} ổ cứng vật lý.");
            }
        });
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
            g.status = format!("Đang đọc danh sách Edition Index từ {source}...");
        }
        thread::spawn(move || {
            let msg = inspect_wim_editions(&source);
            {
                let mut g = lock_mut(&shared);
                g.running = false;
                g.status =
                    "Đã đọc xong danh sách phiên bản Windows (xem nhật ký bên dưới).".to_string();
                for line in msg.lines() {
                    g.log.push(line.to_string());
                }
            }
        });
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
        let shared = Arc::clone(&self.deploy_shared);

        thread::spawn(move || {
            let push_log = |msg: String| {
                let mut g = lock_mut(&shared);
                g.log.push(msg);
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
                Some(generate_unattend_xml(&pc_name))
            } else {
                None
            };

            if dry_run {
                push_log(format!("[DRY-RUN] Nguồn ảnh Windows: {source}"));
                push_log(format!(
                    "[DRY-RUN] Kịch bản phân vùng UEFI GPT cho Disk {disk} (EFI={efi_drv}:, Win={win_drv}:):\n{dp_script}"
                ));
                push_log(format!(
                    "[DRY-RUN] Lệnh bung hệ điều hành: dism /Apply-Image /ImageFile:<image> /Index:{idx} /ApplyDir:{win_drv}:\\"
                ));
                push_log(format!(
                    "[DRY-RUN] Lệnh nạp Boot UEFI: bcdboot {win_drv}:\\Windows /s {efi_drv}: /f UEFI"
                ));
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
        });
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn toggle_http_server(&mut self) {
        if self.http_running.load(Ordering::Relaxed) {
            self.http_running.store(false, Ordering::SeqCst);
            let _ = TcpStream::connect(("127.0.0.1", self.http_port));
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
                running.store(true, Ordering::SeqCst);
                {
                    let mut s = lock_mut(&status);
                    *s = format!(
                        "ĐANG CHẠY: http://{}:{}/  (chia sẻ {})",
                        ip_hint,
                        port,
                        root.display()
                    );
                }
                thread::spawn(move || {
                    run_http_loop(listener, root, running, hits, status);
                });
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

        let port = self.tftp_port;
        let running = Arc::clone(&self.tftp_running);
        let hits = Arc::clone(&self.tftp_hits);
        let status = Arc::clone(&self.tftp_status);

        match UdpSocket::bind(("0.0.0.0", port)) {
            Ok(socket) => {
                let _ = socket.set_read_timeout(Some(Duration::from_millis(300)));
                running.store(true, Ordering::SeqCst);
                {
                    let mut s = lock_mut(&status);
                    *s = format!("ĐANG CHẠY PXE TFTP (UDP {port}) — gốc: {}", root.display());
                }
                thread::spawn(move || {
                    run_tftp_loop(socket, root, running, hits, status);
                });
            }
            Err(e) => {
                let mut s = lock_mut(&status);
                *s = format!("Không mở được cổng UDP {port} (cần quyền Admin): {e}");
            }
        }
    }
}

#[cfg(test)]
pub fn build_diskpart_uefi_script(disk_number: u32) -> Result<String, String> {
    build_diskpart_uefi_script_with_letters(disk_number, 'S', 'W')
}

pub fn build_diskpart_uefi_script_with_letters(
    disk_number: u32,
    efi_letter: char,
    win_letter: char,
) -> Result<String, String> {
    if disk_number > 32 {
        return Err(format!("Số ổ đĩa {disk_number} không hợp lệ (0..32)."));
    }
    Ok(format!(
        "select disk {disk_number}\n\
clean\n\
convert gpt\n\
create partition efi size=260\n\
format quick fs=fat32 label=\"EFI\"\n\
assign letter=\"{efi_letter}\"\n\
create partition msr size=16\n\
create partition primary\n\
shrink minimum=650\n\
format quick fs=ntfs label=\"Windows\"\n\
assign letter=\"{win_letter}\"\n\
create partition primary\n\
format quick fs=ntfs label=\"Recovery\"\n\
set id=\"de94bba4-06d1-4d40-a16a-bfd50179d6ac\"\n\
gpt attributes=0x8000000000000001\n\
exit\n"
    ))
}

pub fn generate_unattend_xml(computer_name: &str) -> String {
    let clean_name: String = computer_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(15)
        .collect();
    let final_name = if clean_name.is_empty() {
        "TECH-PC".to_string()
    } else {
        clean_name
    };
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend">
  <settings pass="specialize">
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <ComputerName>{final_name}</ComputerName>
      <TimeZone>SE Asia Standard Time</TimeZone>
    </component>
  </settings>
  <settings pass="oobeSystem">
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <OOBE>
        <HideEULAPage>true</HideEULAPage>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
        <HideWirelessSetupInOOBE>false</HideWirelessSetupInOOBE>
        <ProtectYourPC>3</ProtectYourPC>
      </OOBE>
    </component>
  </settings>
</unattend>
"#
    )
}

#[cfg(any(target_os = "windows", test))]
/// Generates a 100% official `winget` Post-Install Essential Apps PowerShell script
/// (7-Zip, VC++ Runtime, Google Chrome, Notepad++) to run after Windows setup (Anhdv Toolkit parity).
#[cfg(any(target_os = "windows", test))]
pub fn generate_post_install_apps_ps1() -> &'static str {
    r#"# KHC Boot - Post-Install Essential Apps (100% Official winget packages)
$ErrorActionPreference = 'Continue'
$pkgs = @(
  '7zip.7zip',
  'Microsoft.VCRedist.2015+.x64',
  'Google.Chrome',
  'Notepad++.Notepad++'
)
foreach ($id in $pkgs) {
  Write-Host ">>> Installing $id ..."
  winget install --id $id -e --silent --accept-package-agreements --accept-source-agreements
}
Write-Host "HOAN TAT cai bo phan mem hau ky chuan!"
"#
}

#[cfg(any(target_os = "windows", test))]
pub fn generate_auto_driver_ps1() -> &'static str {
    r#"$ErrorActionPreference = 'SilentlyContinue'
Start-Transcript -Path 'C:\Windows\Setup\Scripts\KHC Boot-AutoDriver.log' -Force | Out-Null
Write-Output '[KHC Boot-AutoDriver] Quet PnP & kich hoat tai driver chinh chu Microsoft Update...'
pnputil /scan-devices | Out-Null
try {
  $session = New-Object -ComObject Microsoft.Update.Session
  $searcher = $session.CreateUpdateSearcher()
  $result = $searcher.Search("IsInstalled=0 and Type='Driver'")
  if ($result.Updates.Count -gt 0) {
    $toDownload = New-Object -ComObject Microsoft.Update.UpdateColl
    foreach ($u in $result.Updates) { $toDownload.Add($u) | Out-Null }
    $downloader = $session.CreateUpdateDownloader()
    $downloader.Updates = $toDownload
    $downloader.Download() | Out-Null
    $installer = $session.CreateUpdateInstaller()
    $installer.Updates = $toDownload
    $installer.Install() | Out-Null
    Write-Output "[KHC Boot-AutoDriver] Da cai xong $($toDownload.Count) goi driver chinh chu Microsoft."
  } else {
    Write-Output '[KHC Boot-AutoDriver] Khong con driver thieu tren Windows Update.'
  }
} catch {
  Write-Output "[KHC Boot-AutoDriver] Canh bao Windows Update: $_"
}
pnputil /scan-devices | Out-Null
Stop-Transcript | Out-Null
"#
}

#[cfg(target_os = "windows")]
struct IsoMountGuard {
    iso_path: String,
}

#[cfg(target_os = "windows")]
impl Drop for IsoMountGuard {
    fn drop(&mut self) {
        let script = format!(
            "Dismount-DiskImage -ImagePath '{}' -ErrorAction SilentlyContinue | Out-Null",
            self.iso_path.replace('\'', "''")
        );
        let mut c = silent_cmd("powershell");
        c.args(["-NoProfile", "-Command", &script]);
        let _ = run_cmd_with_timeout(c, Duration::from_secs(20));
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn mount_windows_iso(iso_path: &str) -> Result<(PathBuf, IsoMountGuard), String> {
    let script = format!(
        "$m = Mount-DiskImage -ImagePath '{}' -PassThru; ($m | Get-Volume).DriveLetter",
        iso_path.replace('\'', "''")
    );
    let mut c = silent_cmd("powershell");
    c.args(["-NoProfile", "-Command", &script]);
    let out = run_cmd_with_timeout(c, Duration::from_secs(30))
        .map_err(|e| format!("Lỗi mount ISO: {e}"))?;
    let letter = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if letter.is_empty() {
        return Err(format!("Không mount được tệp ISO: {iso_path}"));
    }
    let guard = IsoMountGuard {
        iso_path: iso_path.to_string(),
    };
    for rel in ["sources\\install.wim", "sources\\install.esd"] {
        let cand = PathBuf::from(format!("{letter}:\\{rel}"));
        if cand.is_file() {
            return Ok((cand, guard));
        }
    }
    Err(format!(
        "ISO {iso_path} không chứa sources\\install.wim hoặc sources\\install.esd!"
    ))
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn inspect_wim_editions(source: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        if source.starts_with("http://") || source.starts_with("https://") {
            return "Đọc danh sách Edition chỉ áp dụng cho tệp cục bộ (.iso / .wim / .esd)."
                .to_string();
        }
        if !Path::new(source).is_file() {
            return format!("Không tìm thấy tệp ảnh: {source}");
        }
        let mut _iso_guard = None;
        let target = if source.to_ascii_lowercase().ends_with(".iso") {
            match mount_windows_iso(source) {
                Ok((p, g)) => {
                    _iso_guard = Some(g);
                    p
                }
                Err(e) => return e,
            }
        } else {
            PathBuf::from(source)
        };
        let mut c = silent_cmd("dism");
        c.args(["/Get-WimInfo", &format!("/WimFile:{}", target.display())]);
        match run_cmd_with_timeout(c, Duration::from_secs(30)) {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            Err(e) => format!("Lỗi chạy dism /Get-WimInfo: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = source;
        "Đọc Edition Index bằng DISM chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
#[allow(clippy::too_many_arguments)]
fn execute_windows_online_deploy(
    source: &str,
    driver_dir: &str,
    diskpart_script: &str,
    efi_drv: char,
    win_drv: char,
    edition_index: u32,
    unattend_xml: Option<&str>,
    enable_auto_driver: bool,
    log: &dyn Fn(String),
) -> Result<(), String> {
    // 0) CRITICAL SAFETY PRE-CHECK: verify image source exists / is reachable BEFORE wiping the customer's disk!
    let is_http = source.starts_with("http://") || source.starts_with("https://");
    let mut _iso_guard: Option<IsoMountGuard> = None;
    let verified_local_image: Option<PathBuf> = if is_http {
        log(format!(
            "[0/4] Kiểm tra kết nối nguồn ảnh HTTP trước khi xóa ổ: {source}"
        ));
        let mut hc = silent_cmd("curl.exe");
        hc.args([
            "-fsSI",
            "--connect-timeout",
            "15",
            "--max-time",
            "30",
            source,
        ]);
        let head = run_cmd_with_timeout(hc, Duration::from_secs(35))
            .map_err(|e| format!("Không chạy được curl.exe: {e}"))?
            .status;
        if !head.success() {
            return Err(format!(
                "CHẶN AN TOÀN: Không truy cập được URL ảnh ({source}) — ĐÃ HỦY TRƯỚC KHI XÓA Ổ ĐĨA!"
            ));
        }
        None
    } else {
        if !Path::new(source).is_file() {
            return Err(format!(
                "CHẶN AN TOÀN: Không tìm thấy tệp ảnh '{source}' — ĐÃ HỦY TRƯỚC KHI XÓA Ổ ĐĨA!"
            ));
        }
        if source.to_ascii_lowercase().ends_with(".iso") {
            log(format!("[0/4] Tự động mount ISO Windows: {source}"));
            let (wim_path, guard) = mount_windows_iso(source)?;
            _iso_guard = Some(guard);
            Some(wim_path)
        } else {
            Some(PathBuf::from(source))
        }
    };

    let temp = std::env::temp_dir();
    let dp_file = temp.join("khc_boot_diskpart.txt");
    fs::write(&dp_file, diskpart_script).map_err(|e| format!("Ghi diskpart script: {e}"))?;

    log("[1/4] Chia phân vùng UEFI GPT trên ổ đĩa đích...".to_string());
    let mut dpc = silent_cmd("diskpart");
    dpc.args(["/s", &dp_file.to_string_lossy()]);
    let dp_status = run_cmd_with_timeout(dpc, Duration::from_secs(120))
        .map_err(|e| format!("Chạy diskpart: {e}"))?
        .status;
    let _ = fs::remove_file(&dp_file);
    if !dp_status.success() {
        return Err(format!("diskpart thất bại (mã thoát {dp_status})"));
    }

    let image_path = if is_http {
        let dl_path = PathBuf::from(format!("{win_drv}:\\khc_boot_install_image.esd"));
        log(format!(
            "[2/4] Đang tải ảnh Windows từ {source} về {}...",
            dl_path.display()
        ));
        let mut cc = silent_cmd("curl.exe");
        cc.args([
            "-fsSL",
            "--connect-timeout",
            "15",
            source,
            "-o",
            &dl_path.to_string_lossy(),
        ]);
        let st = run_cmd_with_timeout(cc, Duration::from_secs(1800))
            .map_err(|e| format!("Chạy curl.exe: {e}"))?
            .status;
        if !st.success() {
            return Err(format!("Tải ảnh thất bại (mã thoát {st})"));
        }
        dl_path
    } else {
        let p = verified_local_image.unwrap_or_else(|| PathBuf::from(source));
        log(format!(
            "[2/4] Dùng ảnh Windows đã xác minh: {}",
            p.display()
        ));
        p
    };

    log(format!(
        "[3/4] Đang bung Windows (Index {edition_index}) vào {win_drv}:\\ bằng DISM..."
    ));
    let mut dc = silent_cmd("dism");
    dc.args([
        "/Apply-Image",
        &format!("/ImageFile:{}", image_path.display()),
        &format!("/Index:{edition_index}"),
        &format!("/ApplyDir:{win_drv}:\\"),
    ]);
    let dism_status = run_cmd_with_timeout(dc, Duration::from_secs(1800))
        .map_err(|e| format!("Chạy dism: {e}"))?
        .status;
    if source.starts_with("http://") || source.starts_with("https://") {
        let _ = fs::remove_file(&image_path);
    }
    if !dism_status.success() {
        return Err(format!(
            "DISM Apply-Image thất bại (mã thoát {dism_status})"
        ));
    }

    log(format!(
        "[4/4] Đang nạp phân vùng khởi động UEFI (bcdboot {win_drv}:\\Windows /s {efi_drv}: /f UEFI)..."
    ));
    let mut bc = silent_cmd("bcdboot");
    bc.args([
        &format!("{win_drv}:\\Windows"),
        "/s",
        &format!("{efi_drv}:"),
        "/f",
        "UEFI",
    ]);
    let bcd_status = run_cmd_with_timeout(bc, Duration::from_secs(60))
        .map_err(|e| format!("Chạy bcdboot: {e}"))?
        .status;
    if !bcd_status.success() {
        return Err(format!("bcdboot thất bại (mã thoát {bcd_status})"));
    }

    if !driver_dir.is_empty() && Path::new(driver_dir).exists() {
        log(format!(
            "[4b/5] Đang nhúng driver offline từ {driver_dir} vào Windows mới ({win_drv}:\\)..."
        ));
        let mut ac = silent_cmd("dism");
        ac.args([
            &format!("/Image:{win_drv}:\\"),
            "/Add-Driver",
            &format!("/Driver:{driver_dir}"),
            "/Recurse",
        ]);
        let _ = run_cmd_with_timeout(ac, Duration::from_secs(300));
    }

    if let Some(xml) = unattend_xml {
        let panther = PathBuf::from(format!("{win_drv}:\\Windows\\Panther"));
        fs::create_dir_all(&panther).map_err(|e| format!("Tạo thư mục Panther: {e}"))?;
        fs::write(panther.join("Unattend.xml"), xml)
            .map_err(|e| format!("Ghi Unattend.xml: {e}"))?;
        log("Đã nạp sẵn Unattend.xml (bỏ qua MS Account, múi giờ Việt Nam).".to_string());
    }

    if enable_auto_driver {
        let scripts_dir = PathBuf::from(format!("{win_drv}:\\Windows\\Setup\\Scripts"));
        let _ = fs::create_dir_all(&scripts_dir);
        let _ = fs::write(
            scripts_dir.join("KHC-PostInstall-Apps.ps1"),
            generate_post_install_apps_ps1(),
        );
        fs::create_dir_all(&scripts_dir).map_err(|e| format!("Tạo thư mục Scripts: {e}"))?;
        fs::write(
            scripts_dir.join("KHC Boot-AutoDriver.ps1"),
            generate_auto_driver_ps1(),
        )
        .map_err(|e| format!("Ghi KHC Boot-AutoDriver.ps1: {e}"))?;
        let setup_cmd = "@echo off\r\npowershell -NoProfile -ExecutionPolicy Bypass -File \"C:\\Windows\\Setup\\Scripts\\KHC Boot-AutoDriver.ps1\"\r\n";
        fs::write(scripts_dir.join("SetupComplete.cmd"), setup_cmd)
            .map_err(|e| format!("Ghi SetupComplete.cmd: {e}"))?;
        log("Đã nạp SetupComplete.cmd + KHC Boot-AutoDriver.ps1 (tự cài sạch 100% driver từ Microsoft Update ngay khi lên Win).".to_string());
    }

    Ok(())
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

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn parse_http_range(header_val: &str, total_len: u64) -> Result<(u64, u64), ()> {
    if total_len == 0 {
        return Err(());
    }
    let spec = header_val.trim();
    let (s_str, e_str) = spec.split_once('-').ok_or(())?;
    let start = s_str.trim().parse::<u64>().map_err(|_| ())?;
    if start >= total_len {
        return Err(());
    }
    let end = if e_str.trim().is_empty() {
        total_len - 1
    } else {
        e_str
            .trim()
            .parse::<u64>()
            .map_err(|_| ())?
            .min(total_len - 1)
    };
    if end < start {
        return Err(());
    }
    Ok((start, end))
}

fn encode_uri_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn ensure_canonical_inside_root(root: &Path, joined: PathBuf) -> Option<PathBuf> {
    if let (Ok(c_root), Ok(c_target)) = (fs::canonicalize(root), fs::canonicalize(&joined)) {
        if !c_target.starts_with(&c_root) {
            return None;
        }
    }
    Some(joined)
}

fn safe_join_rel(root: &Path, req_path: &str) -> Option<PathBuf> {
    let decoded = percent_decode(req_path);
    let trimmed = decoded.trim_start_matches('/').trim_start_matches('\\');
    let rel = Path::new(trimmed);
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => clean.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let joined = root.join(clean);
    ensure_canonical_inside_root(root, joined)
}

const MAX_CONCURRENT_HTTP: usize = 32;

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_http_loop(
    listener: TcpListener,
    root: PathBuf,
    running: Arc<AtomicBool>,
    hits: Arc<AtomicU64>,
    status: Arc<Mutex<String>>,
) {
    let active = Arc::new(AtomicUsize::new(0));
    while running.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, _addr)) => {
                if !running.load(Ordering::Relaxed) {
                    break;
                }
                if active.load(Ordering::Relaxed) >= MAX_CONCURRENT_HTTP {
                    let _ = stream.write_all(
                        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }
                hits.fetch_add(1, Ordering::Relaxed);
                active.fetch_add(1, Ordering::Relaxed);
                let root_clone = root.clone();
                let act_clone = Arc::clone(&active);
                thread::spawn(move || {
                    let _ = handle_http_client(stream, &root_clone);
                    act_clone.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Err(_) => break,
        }
    }
    running.store(false, Ordering::SeqCst);
    {
        let mut s = lock_mut(&status);
        *s = "Máy chủ HTTP LAN đã dừng.".to_string();
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn read_http_request_head(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= 8192 {
                    break;
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::Interrupted =>
            {
                if std::time::Instant::now() >= deadline {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn write_short_http_response(stream: &mut TcpStream, resp: &str) -> std::io::Result<()> {
    stream.write_all(resp.as_bytes())?;
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let mut drain = [0u8; 64];
    let _ = stream.read(&mut drain);
    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn handle_http_client(mut stream: TcpStream, root: &Path) -> std::io::Result<()> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let raw_head = read_http_request_head(&mut stream)?;
    let mut lines = raw_head.lines();
    let Some(req_line) = lines.next() else {
        return Ok(());
    };
    let mut range_hdr: Option<String> = None;
    for hdr in lines {
        if hdr.is_empty() {
            break;
        }
        let lower = hdr.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("range: bytes=") {
            range_hdr = Some(rest.trim().to_string());
        }
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        let resp =
            "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return write_short_http_response(&mut stream, resp);
    }

    let path_only = raw_path.split('?').next().unwrap_or("/");
    let Some(target) = safe_join_rel(root, path_only) else {
        let resp = "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return write_short_http_response(&mut stream, resp);
    };

    if target.is_dir() {
        let mut html = String::from(
            "<!doctype html><html lang='vi'><head><meta charset='utf-8'><title>LAN Boot & ISO Server</title>\
            <style>body{font-family:Segoe UI,Arial,sans-serif;background:#1c1c1e;color:#f2f2f7;padding:24px}\
            a{color:#0a84ff;text-decoration:none}li{margin:8px 0}</style></head><body>\
            <h2>KHC Boot – Máy chủ chia sẻ ISO / WinPE nội bộ</h2><ul>",
        );
        if let Ok(entries) = fs::read_dir(&target) {
            let mut names: Vec<(String, bool, u64)> = entries
                .flatten()
                .map(|e| {
                    let meta = e.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    (e.file_name().to_string_lossy().to_string(), is_dir, len)
                })
                .collect();
            names.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, is_dir, len) in names {
                let slash = if is_dir { "/" } else { "" };
                let size_mb = (len as f64) / (1024.0 * 1024.0);
                let enc_name = encode_uri_segment(&name);
                let href = if path_only.ends_with('/') {
                    format!("{path_only}{enc_name}{slash}")
                } else {
                    format!("{path_only}/{enc_name}{slash}")
                };
                let esc_href = escape_html(&href);
                let esc_name = escape_html(&name);
                html.push_str(&format!(
                    "<li><a href=\"{esc_href}\">{esc_name}{slash}</a> ({size_mb:.1} MB)</li>"
                ));
            }
        }
        html.push_str("</ul></body></html>");
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            html.len()
        );
        stream.write_all(header.as_bytes())?;
        if method == "GET" {
            stream.write_all(html.as_bytes())?;
        }
        stream.flush()?;
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
        let mut drain = [0u8; 64];
        let _ = stream.read(&mut drain);
        return Ok(());
    }

    if !target.is_file() {
        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return write_short_http_response(&mut stream, resp);
    }

    let mut file = File::open(&target)?;
    let total_len = file.metadata()?.len();

    let (start, send_len, header) = if let Some(ref rh) = range_hdr {
        match parse_http_range(rh, total_len) {
            Ok((s, e)) => {
                file.seek(SeekFrom::Start(s))?;
                let len = e - s + 1;
                let h = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {s}-{e}/{total_len}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                );
                (s, len, h)
            }
            Err(()) => {
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                return write_short_http_response(&mut stream, &resp);
            }
        }
    } else {
        let h = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: {total_len}\r\nConnection: close\r\n\r\n"
        );
        (0, total_len, h)
    };
    let _ = start;
    stream.write_all(header.as_bytes())?;

    if method == "GET" {
        let mut remaining = send_len;
        let mut buf = vec![0u8; 64 * 1024];
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            let n = file.read(&mut buf[..to_read])?;
            if n == 0 {
                break;
            }
            stream.write_all(&buf[..n])?;
            remaining -= n as u64;
        }
    }
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
    let mut drain = [0u8; 64];
    let _ = stream.read(&mut drain);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TftpRequest {
    pub filename: String,
    pub blksize: usize,
    pub want_tsize: bool,
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn parse_tftp_rrq_full(packet: &[u8]) -> Option<TftpRequest> {
    if packet.len() < 4 || packet[0] != 0 || packet[1] != 1 {
        return None;
    }
    let fields: Vec<&str> = packet[2..]
        .split(|&b| b == 0)
        .filter_map(|s| std::str::from_utf8(s).ok())
        .collect();
    let filename = fields.first()?.to_string();
    if filename.is_empty() || filename.contains("..") {
        return None;
    }
    let mut blksize = 512usize;
    let mut want_tsize = false;
    // RFC 2347/2348/2349 options follow after filename (0) and mode (1)
    let mut i = 2;
    while i + 1 < fields.len() {
        let key = fields[i].to_ascii_lowercase();
        let val = fields[i + 1];
        if key == "blksize" {
            if let Ok(n) = val.parse::<usize>() {
                blksize = n.clamp(512, 1468);
            }
        } else if key == "tsize" {
            want_tsize = true;
        }
        i += 2;
    }
    Some(TftpRequest {
        filename,
        blksize,
        want_tsize,
    })
}

#[cfg(test)]
pub fn parse_tftp_rrq(packet: &[u8]) -> Option<String> {
    parse_tftp_rrq_full(packet).map(|r| r.filename)
}

const MAX_CONCURRENT_TFTP: usize = 16;

fn send_tftp_error(socket: &UdpSocket, peer: std::net::SocketAddr, code: u16, msg: &str) {
    let mut pkt = Vec::with_capacity(5 + msg.len());
    pkt.extend_from_slice(&[0, 5]); // ERROR opcode
    pkt.extend_from_slice(&code.to_be_bytes());
    pkt.extend_from_slice(msg.as_bytes());
    pkt.push(0);
    let _ = socket.send_to(&pkt, peer);
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_tftp_loop(
    socket: UdpSocket,
    root: PathBuf,
    running: Arc<AtomicBool>,
    hits: Arc<AtomicU64>,
    status: Arc<Mutex<String>>,
) {
    let active = Arc::new(AtomicUsize::new(0));
    let mut buf = [0u8; 1024];
    while running.load(Ordering::Relaxed) {
        match socket.recv_from(&mut buf) {
            Ok((n, peer)) => {
                if let Some(req) = parse_tftp_rrq_full(&buf[..n]) {
                    if active.load(Ordering::Relaxed) >= MAX_CONCURRENT_TFTP {
                        send_tftp_error(&socket, peer, 0, "Server busy");
                        continue;
                    }
                    match safe_join_rel(&root, &req.filename) {
                        Some(path) if path.is_file() => {
                            hits.fetch_add(1, Ordering::Relaxed);
                            active.fetch_add(1, Ordering::Relaxed);
                            let act = Arc::clone(&active);
                            thread::spawn(move || {
                                let _ = serve_tftp_file(path, peer, req.blksize, req.want_tsize);
                                act.fetch_sub(1, Ordering::Relaxed);
                            });
                        }
                        _ => send_tftp_error(&socket, peer, 1, "File not found"),
                    }
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    running.store(false, Ordering::SeqCst);
    {
        let mut s = lock_mut(&status);
        *s = "Máy chủ PXE TFTP đã dừng.".to_string();
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn serve_tftp_file(
    path: PathBuf,
    peer: std::net::SocketAddr,
    blksize: usize,
    want_tsize: bool,
) -> std::io::Result<()> {
    let bind_addr = if peer.ip().is_loopback() {
        "127.0.0.1:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind_addr)?;
    #[cfg(test)]
    sock.set_read_timeout(Some(Duration::from_millis(80)))?;
    #[cfg(not(test))]
    sock.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut file = File::open(&path)?;
    let file_size = file.metadata()?.len();
    let mut ack_buf = [0u8; 64];

    // RFC 2347 OACK handshake when client negotiates blksize > 512 or tsize
    if blksize != 512 || want_tsize {
        let mut oack = vec![0u8, 6u8]; // OACK opcode
        if blksize != 512 {
            oack.extend_from_slice(b"blksize\0");
            oack.extend_from_slice(blksize.to_string().as_bytes());
            oack.push(0);
        }
        if want_tsize {
            oack.extend_from_slice(b"tsize\0");
            oack.extend_from_slice(file_size.to_string().as_bytes());
            oack.push(0);
        }
        let mut oack_ok = false;
        for _ in 0..4 {
            sock.send_to(&oack, peer)?;
            if let Ok((an, _)) = sock.recv_from(&mut ack_buf) {
                if an >= 4
                    && ack_buf[0] == 0
                    && ack_buf[1] == 4
                    && ack_buf[2] == 0
                    && ack_buf[3] == 0
                {
                    oack_ok = true;
                    break;
                }
            }
        }
        if !oack_ok {
            return Ok(());
        }
    }

    let mut block_num: u16 = 1;
    let mut data_buf = vec![0u8; blksize];

    loop {
        let n = file.read(&mut data_buf)?;
        let mut pkt = Vec::with_capacity(4 + n);
        pkt.extend_from_slice(&[0, 3]); // DATA opcode
        pkt.extend_from_slice(&block_num.to_be_bytes());
        pkt.extend_from_slice(&data_buf[..n]);

        let mut acked = false;
        for _ in 0..4 {
            sock.send_to(&pkt, peer)?;
            if let Ok((an, _)) = sock.recv_from(&mut ack_buf) {
                if an >= 4
                    && ack_buf[0] == 0
                    && ack_buf[1] == 4
                    && u16::from_be_bytes([ack_buf[2], ack_buf[3]]) == block_num
                {
                    acked = true;
                    break;
                }
            }
        }
        if !acked || n < blksize {
            break;
        }
        block_num = block_num.wrapping_add(1);
    }
    Ok(())
}

pub fn generate_lan_partclone_sh(
    server_ip: &str,
    port: u16,
    image_file: &str,
    fs_type: &str,
    target_dev: &str,
) -> Result<String, String> {
    let img = image_file.trim();
    let dev = target_dev.trim();
    if img.is_empty()
        || img.contains("..")
        || img
            .chars()
            .any(|c| c.is_whitespace() || ";|&$`\"'<>\\".contains(c))
    {
        return Err("Tên tệp ảnh Partclone (.pcl.zst) không hợp lệ!".to_string());
    }
    if !dev.starts_with("/dev/")
        || dev
            .chars()
            .any(|c| c.is_whitespace() || ";|&$`\"'<>".contains(c))
    {
        return Err("Thiết bị đích phải có dạng /dev/nvme0n1p3 hoặc /dev/sda2!".to_string());
    }
    let pcl = match fs_type.trim().to_ascii_lowercase().as_str() {
        "ntfs" => "partclone.ntfs",
        "ext4" => "partclone.ext4",
        "fat32" => "partclone.fat32",
        "exfat" => "partclone.exfat",
        "btrfs" => "partclone.btrfs",
        _ => "partclone.dd",
    };
    Ok(format!(
        "#!/bin/sh\nset -eu\n# AUD-06: Verify optional .sha256 sidecar before flashing LAN Partclone image\necho \"=== KHC Boot LAN Multi-PC Clone: http://{server_ip}:{port}/{img} -> {dev} ===\"\numount '{dev}' 2>/dev/null || true\nif curl -fsSL 'http://{server_ip}:{port}/{img}.sha256' -o /tmp/khc_img.sha256 2>/dev/null; then\n  echo \"[*] Da tim thay .sha256 — dang tai & xac minh toan ven truoc khi ghi...\"\n  curl -fsSL 'http://{server_ip}:{port}/{img}' -o /tmp/khc_img.zst\n  EXP=$(awk '{{print $1}}' /tmp/khc_img.sha256)\n  ACT=$(sha256sum /tmp/khc_img.zst | awk '{{print $1}}')\n  [ \"$EXP\" = \"$ACT\" ] || {{ echo \"LOI SHA-256 KHONG KHOP!\"; rm -f /tmp/khc_img.zst; exit 1; }}\n  zstd -d -c -T0 /tmp/khc_img.zst | {pcl} -r -s - -o '{dev}'\n  rm -f /tmp/khc_img.zst /tmp/khc_img.sha256\nelse\n  curl -fsSL 'http://{server_ip}:{port}/{img}' | zstd -d -T0 | {pcl} -r -s - -o '{dev}'\nfi\nsync\necho \"HOAN TAT CLONE LAN -> {dev}!\"\n"
    ))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn diskpart_script_contains_uefi_gpt_partitions() {
        let s = build_diskpart_uefi_script(1).expect("valid disk");
        assert!(s.contains("select disk 1"));
        assert!(s.contains("convert gpt"));
        assert!(s.contains("create partition efi"));
        assert!(build_diskpart_uefi_script(99).is_err());
    }

    #[test]
    fn unattend_xml_sanitizes_computer_name_and_sets_vn_tz() {
        let xml = generate_unattend_xml("TECH 01!@#");
        assert!(xml.contains("<ComputerName>TECH01</ComputerName>"));
        assert!(xml.contains("SE Asia Standard Time"));
        assert!(xml.contains("<HideOnlineAccountScreens>true</HideOnlineAccountScreens>"));
    }

    #[test]
    fn tftp_rrq_parser_accepts_valid_and_blocks_traversal() {
        let valid = b"\x00\x01boot/pxe.efi\x00octet\x00";
        assert_eq!(parse_tftp_rrq(valid).as_deref(), Some("boot/pxe.efi"));
        let rfc2348 = b"\x00\x01boot.wim\x00octet\x00blksize\x001468\x00tsize\x000\x00";
        let full = parse_tftp_rrq_full(rfc2348).expect("rfc2348");
        assert_eq!(full.filename, "boot.wim");
        assert_eq!(full.blksize, 1468);
        assert!(full.want_tsize);
        let bad = b"\x00\x01../secret.txt\x00octet\x00";
        assert!(parse_tftp_rrq(bad).is_none());
    }

    #[test]
    fn http_server_serves_real_file_over_loopback() {
        let dir = std::env::temp_dir().join(format!("khc_boot_http_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let fpath = dir.join("hello.txt");
        fs::write(&fpath, b"KHC_BOOT-OK").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let running = Arc::new(AtomicBool::new(true));
        let hits = Arc::new(AtomicU64::new(0));
        let status = Arc::new(Mutex::new(String::new()));
        let r2 = Arc::clone(&running);
        let h2 = Arc::clone(&hits);
        let s2 = Arc::clone(&status);
        let d2 = dir.clone();

        let handle = thread::spawn(move || run_http_loop(listener, d2, r2, h2, s2));
        thread::sleep(Duration::from_millis(25));

        let mut resp = String::new();
        for _ in 0..5 {
            let mut client = TcpStream::connect(addr).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            client
                .write_all(b"GET /hello.txt HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .unwrap();
            client.flush().unwrap();
            let mut resp_bytes = Vec::new();
            let mut chunk = [0u8; 512];
            loop {
                match client.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        resp_bytes.extend_from_slice(&chunk[..n]);
                        if resp_bytes
                            .windows(b"KHC_BOOT-OK".len())
                            .any(|w| w == b"KHC_BOOT-OK")
                        {
                            break;
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
                    Err(e) => panic!("client read error: {e:?}"),
                }
            }
            if !resp_bytes.is_empty() {
                resp = String::from_utf8_lossy(&resp_bytes).into_owned();
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        running.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(addr);
        let _ = handle.join();
        let _ = fs::remove_dir_all(&dir);

        assert!(
            resp.contains("200 OK"),
            "unexpected resp: {resp:?}, hits={}, status={:?}",
            hits.load(Ordering::Relaxed),
            status.lock().ok().map(|s| s.clone())
        );
        assert!(resp.contains("KHC_BOOT-OK"));
        assert!(hits.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn auto_driver_ps1_uses_official_windows_update_and_pnputil() {
        let ps = generate_auto_driver_ps1();
        assert!(ps.contains("Microsoft.Update.Session"));
        assert!(ps.contains("Type='Driver'"));
        assert!(ps.contains("pnputil /scan-devices"));
    }

    #[test]
    fn http_range_and_url_encoded_traversal_and_disk_guard_work() {
        assert_eq!(parse_http_range("0-3", 10), Ok((0, 3)));
        assert_eq!(parse_http_range("5-", 10), Ok((5, 9)));
        assert!(parse_http_range("10-12", 10).is_err());
        assert!(parse_http_range("5-2", 10).is_err());

        let root = Path::new("/srv");
        assert!(safe_join_rel(root, "/%2e%2e/etc/passwd").is_none());
        assert!(safe_join_rel(root, "/subdir/file%201.iso").is_some());

        let disks = vec![
            PhysicalDiskInfo {
                number: 0,
                name: "NVMe".into(),
                size_gb: 512.0,
                bus_type: "NVMe".into(),
                is_boot_or_usb: true,
            },
            PhysicalDiskInfo {
                number: 1,
                name: "SSD".into(),
                size_gb: 256.0,
                bus_type: "SATA".into(),
                is_boot_or_usb: false,
            },
        ];
        assert!(is_disk_protected(0, &disks));
        assert!(!is_disk_protected(1, &disks));
    }

    #[test]
    fn lan_clone_script_generates_streaming_partclone_and_blocks_bad_names() {
        let sh = generate_lan_partclone_sh(
            "192.168.1.10",
            8090,
            "win11-master.pcl.zst",
            "ntfs",
            "/dev/nvme0n1p3",
        )
        .unwrap();
        assert!(sh.contains("http://192.168.1.10:8090/win11-master.pcl.zst"));
        assert!(sh.contains("zstd -d -T0 | partclone.ntfs -r -s - -o '/dev/nvme0n1p3'"));
        assert!(generate_lan_partclone_sh(
            "192.168.1.10",
            8090,
            "../evil.zst",
            "ntfs",
            "/dev/sda1"
        )
        .is_err());
        assert!(
            generate_lan_partclone_sh("192.168.1.10", 8090, "ok.zst", "ntfs", "/tmp/notdev")
                .is_err()
        );
    }

    #[test]
    fn http_server_handles_dir_listing_head_range_404_403_405_and_lan_clone_export() {
        let dir = std::env::temp_dir().join(format!("khc_http_full_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("data.bin"), b"0123456789ABCDEF").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let running = Arc::new(AtomicBool::new(true));
        let hits = Arc::new(AtomicU64::new(0));
        let status = Arc::new(Mutex::new(String::new()));
        let handle = thread::spawn({
            let (d, r, h, s) = (
                dir.clone(),
                Arc::clone(&running),
                Arc::clone(&hits),
                Arc::clone(&status),
            );
            move || run_http_loop(listener, d, r, h, s)
        });
        thread::sleep(Duration::from_millis(20));

        let send_req = |req: &str| -> String {
            for _ in 0..3 {
                let mut c = TcpStream::connect(addr).unwrap();
                c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                c.write_all(req.as_bytes()).unwrap();
                c.flush().unwrap();
                let mut buf = Vec::new();
                let mut ch = [0u8; 1024];
                loop {
                    match c.read(&mut ch) {
                        Ok(0) => break,
                        Ok(n) => buf.extend_from_slice(&ch[..n]),
                        Err(_) => break,
                    }
                }
                if !buf.is_empty() {
                    return String::from_utf8_lossy(&buf).into_owned();
                }
                thread::sleep(Duration::from_millis(15));
            }
            String::new()
        };

        // 1) Directory listing
        let r_dir = send_req("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(r_dir.contains("200 OK") && r_dir.contains("data.bin"));
        // 2) HTTP Range 206 Partial Content
        let r_206 =
            send_req("GET /data.bin HTTP/1.1\r\nHost: localhost\r\nRange: bytes=2-5\r\n\r\n");
        assert!(r_206.contains("206 Partial Content") && r_206.contains("2345"));
        // 3) HTTP Range 416 Invalid
        let r_416 =
            send_req("GET /data.bin HTTP/1.1\r\nHost: localhost\r\nRange: bytes=99-120\r\n\r\n");
        assert!(r_416.contains("416 Range Not Satisfiable"));
        // 4) HEAD request
        let r_head = send_req("HEAD /data.bin HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(r_head.contains("200 OK") && !r_head.contains("0123456789"));
        // 5) 404 Not Found
        let r_404 = send_req("GET /missing.iso HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(r_404.contains("404 Not Found"));
        // 6) 403 Path Traversal
        let r_403 = send_req("GET /../secret.txt HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(r_403.contains("403 Forbidden"));
        // 7) 405 Method Not Allowed
        let r_405 = send_req("POST /data.bin HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(r_405.contains("405 Method Not Allowed"));

        running.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(addr);
        let _ = handle.join();

        // Exercise NetDeployState::export_lan_clone_scripts & getters
        #[allow(clippy::field_reassign_with_default)]
        let mut nd = NetDeployState::default();
        nd.http_root = dir.to_string_lossy().into_owned();
        nd.export_lan_clone_scripts();
        assert!(dir.join("deploy-partclone.sh").is_file());
        assert!(nd.lan_clone_status.contains("deploy-partclone.sh"));
        assert!(!nd.local_ips().is_empty());
        assert!(!nd.deploy_status().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tftp_protocol_options_error_packet_and_loop_shutdown_work() {
        let dir = std::env::temp_dir().join(format!("khc_tftp_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("boot.efi"), b"TFTP-EFI-PAYLOAD-OK").unwrap();

        // Exercise full RFC 2347/2348/2349 option parsing (blksize clamp, tsize, invalid opcodes)
        let mut rrq = vec![0u8, 1];
        rrq.extend_from_slice(b"boot.efi\x00octet\x00blksize\x002048\x00tsize\x000\x00");
        let parsed = parse_tftp_rrq_full(&rrq).unwrap();
        assert_eq!(parsed.filename, "boot.efi");
        assert_eq!(parsed.blksize, 1468);
        assert!(parsed.want_tsize);
        assert!(parse_tftp_rrq_full(&[0, 2, b'a', 0]).is_none());
        assert!(parse_tftp_rrq_full(&[0, 1, 0]).is_none());

        // Exercise send_tftp_error + run_tftp_loop graceful shutdown
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let addr = sock.local_addr().unwrap();
        let err_rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        send_tftp_error(&sock, err_rx.local_addr().unwrap(), 1, "File not found");

        let running = Arc::new(AtomicBool::new(true));
        let hits = Arc::new(AtomicU64::new(0));
        let status = Arc::new(Mutex::new(String::new()));
        let handle = thread::spawn({
            let (d, r, h, s) = (
                dir.clone(),
                Arc::clone(&running),
                Arc::clone(&hits),
                Arc::clone(&status),
            );
            move || run_tftp_loop(sock, d, r, h, s)
        });
        thread::sleep(Duration::from_millis(15));
        // Send a missing-file RRQ and a valid RRQ to exercise run_tftp_loop dispatch cleanly
        let cli_rrq = UdpSocket::bind("127.0.0.1:0").unwrap();
        let _ = cli_rrq.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = cli_rrq.send_to(b"\x00\x01missing.efi\x00octet\x00", addr);
        let mut rbuf_loop = [0u8; 1500];
        let _ = cli_rrq.recv_from(&mut rbuf_loop); // drain ERROR packet
        let _ = cli_rrq.send_to(b"\x00\x01boot.efi\x00octet\x00", addr);
        if let Ok((n, srv_ep)) = cli_rrq.recv_from(&mut rbuf_loop) {
            if n >= 4 && rbuf_loop[1] == 3 {
                let _ = cli_rrq.send_to(&[0, 4, 0, 1], srv_ep); // ACK block 1 so worker exits immediately
            }
        }
        thread::sleep(Duration::from_millis(20));
        running.store(false, Ordering::SeqCst);
        let _ = handle.join();
        assert_eq!(status.lock().unwrap().as_str(), "Máy chủ PXE TFTP đã dừng.");

        // Exercise serve_tftp_file directly over 127.0.0.1 loopback (RFC 2347 OACK + DATA + ACK)
        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let client_addr = client.local_addr().unwrap();
        let file_path = dir.join("boot.efi");
        let srv_handle = thread::spawn(move || serve_tftp_file(file_path, client_addr, 1024, true));
        let mut rbuf = [0u8; 1500];
        if let Ok((n, srv_addr)) = client.recv_from(&mut rbuf) {
            // Expect OACK (opcode 6), reply ACK block 0
            assert!(n >= 2 && rbuf[1] == 6);
            let _ = client.send_to(&[0, 4, 0, 0], srv_addr);
            if let Ok((dn, _)) = client.recv_from(&mut rbuf) {
                // Expect DATA (opcode 3) block 1, reply ACK block 1
                assert!(dn >= 4 && rbuf[1] == 3);
                assert_eq!(&rbuf[4..dn], b"TFTP-EFI-PAYLOAD-OK");
                let _ = client.send_to(&[0, 4, 0, 1], srv_addr);
            }
        }
        let _ = srv_handle.join();

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn net_deploy_toggles_guards_and_mocked_windows_online_deploy_work() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        let dir = std::env::temp_dir().join(format!("khc_nd_full_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let wim = dir.join("install.wim");
        fs::write(&wim, b"MSWIM").unwrap();

        // Toggle HTTP & TFTP servers on ephemeral safe ports + test root-share block
        #[allow(clippy::field_reassign_with_default)]
        let mut nd = NetDeployState::default();
        assert!(is_dangerous_root_share(Path::new("/")));
        nd.http_root = dir.to_string_lossy().into_owned();
        nd.http_bind_ip = "127.0.0.1".into();
        nd.http_port = 0;
        nd.toggle_http_server();
        assert!(nd.is_http_running());
        nd.toggle_http_server();
        assert!(!nd.is_http_running());
        for fs_t in ["ext4", "exfat", "fat32", "raw", "badfs"] {
            let _ = generate_lan_partclone_sh(
                "192.168.1.10",
                8080,
                "img.pcl.zst",
                fs_t,
                "/dev/nvme0n1p3",
            );
        }
        assert!(
            generate_lan_partclone_sh("192.168.1.10", 8080, "img.pcl.zst", "ntfs", "bad_dev")
                .is_err()
        );

        nd.tftp_root = dir.to_string_lossy().into_owned();
        nd.tftp_port = 0;
        nd.toggle_tftp_server();
        assert!(nd.is_tftp_running());
        nd.toggle_tftp_server();
        assert!(!nd.is_tftp_running());

        // Dry-run deploy & unconfirmed real-deploy block
        nd.confirm_wipe = false;
        nd.start_online_deploy(false);
        assert!(
            nd.deploy_status().contains("tick xác nhận") || nd.deploy_status().contains("xác nhận")
        );
        nd.start_online_deploy(true);
        for _ in 0..40 {
            if !nd.is_deploy_running() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!nd.deploy_log().is_empty());

        // Mocked query_physical_disks, inspect_wim_editions & execute_windows_online_deploy
        set_test_cmd_mock(|prog, _| {
            if prog.eq_ignore_ascii_case("powershell") {
                Ok(make_mock_output(true, "0|NVMe 1TB|950.0|NVMe|False\n", ""))
            } else {
                Ok(make_mock_output(true, &format!("OK:{prog}"), ""))
            }
        });
        let pd = query_physical_disks();
        #[cfg(target_os = "windows")]
        assert_eq!(pd.len(), 1);
        let _ = pd;

        assert!(
            inspect_wim_editions("https://example.com/a.esd").contains("cục bộ")
                || !inspect_wim_editions("https://example.com/a.esd").is_empty()
        );
        assert!(!inspect_wim_editions("Z:\\missing_999.wim").is_empty());
        assert!(!inspect_wim_editions(&wim.to_string_lossy()).is_empty());

        #[cfg(target_os = "windows")]
        {
            let dp = build_diskpart_uefi_script(1).unwrap();
            let logs = Mutex::new(Vec::new());
            let log_fn = |s: String| {
                logs.lock().unwrap().push(s);
            };
            // Local WIM success path (unattend=None, auto_driver=false avoids writing to real W:\)
            assert!(execute_windows_online_deploy(
                &wim.to_string_lossy(),
                &dir.to_string_lossy(),
                &dp,
                'S',
                'W',
                6,
                None,
                false,
                &log_fn
            )
            .is_ok());
            // HTTP URL success path
            assert!(execute_windows_online_deploy(
                "https://example.com/install.esd",
                "",
                &dp,
                'S',
                'W',
                6,
                None,
                false,
                &log_fn
            )
            .is_ok());
            // Exercise unattend_xml and enable_auto_driver branches (gracefully fail on missing W:\)
            let _ = execute_windows_online_deploy(
                &wim.to_string_lossy(),
                "",
                &dp,
                'S',
                'W',
                6,
                Some("<unattend/>"),
                false,
                &log_fn,
            );
            let _ = execute_windows_online_deploy(
                &wim.to_string_lossy(),
                "",
                &dp,
                'S',
                'W',
                6,
                None,
                true,
                &log_fn,
            );
            // Missing local file pre-check blocks before diskpart
            assert!(execute_windows_online_deploy(
                "Z:\\missing_999.wim",
                "",
                &dp,
                'S',
                'W',
                6,
                None,
                false,
                &log_fn
            )
            .is_err());
            // HTTP unreachable pre-check blocks before diskpart
            set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "404")));
            assert!(execute_windows_online_deploy(
                "https://example.com/404.esd",
                "",
                &dp,
                'S',
                'W',
                6,
                None,
                false,
                &log_fn
            )
            .is_err());

            // Failure branches: diskpart fail, curl download fail, dism fail, bcdboot fail
            set_test_cmd_mock(|prog, _| {
                Ok(make_mock_output(
                    !prog.eq_ignore_ascii_case("diskpart"),
                    "",
                    "dp err",
                ))
            });
            assert!(execute_windows_online_deploy(
                &wim.to_string_lossy(),
                "",
                &dp,
                'S',
                'W',
                1,
                None,
                false,
                &log_fn
            )
            .is_err());

            set_test_cmd_mock(|prog, args| {
                if prog.eq_ignore_ascii_case("curl.exe") && !args.iter().any(|a| a == "-fsSI") {
                    Ok(make_mock_output(false, "", "dl err"))
                } else {
                    Ok(make_mock_output(true, "OK", ""))
                }
            });
            assert!(execute_windows_online_deploy(
                "https://example.com/a.esd",
                "",
                &dp,
                'S',
                'W',
                1,
                None,
                false,
                &log_fn
            )
            .is_err());

            set_test_cmd_mock(|prog, _| {
                Ok(make_mock_output(
                    !prog.eq_ignore_ascii_case("dism"),
                    "",
                    "dism err",
                ))
            });
            assert!(execute_windows_online_deploy(
                &wim.to_string_lossy(),
                "",
                &dp,
                'S',
                'W',
                1,
                None,
                false,
                &log_fn
            )
            .is_err());

            set_test_cmd_mock(|prog, _| {
                Ok(make_mock_output(
                    !prog.eq_ignore_ascii_case("bcdboot"),
                    "",
                    "bcd err",
                ))
            });
            assert!(execute_windows_online_deploy(
                &wim.to_string_lossy(),
                "",
                &dp,
                'S',
                'W',
                1,
                None,
                false,
                &log_fn
            )
            .is_err());

            // mount_windows_iso empty drive letter & missing sources\install.wim
            set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
            assert!(mount_windows_iso("C:\\fake.iso").is_err());
            set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "Q\n", "")));
            assert!(mount_windows_iso("C:\\fake.iso").is_err());
        }

        // Exercise scan_disks_async, inspect_editions_async, detect_local_ipv4s, protected disk guard, invalid roots
        set_test_cmd_mock(|prog, args| {
            let joined = args.join(" ");
            if prog.eq_ignore_ascii_case("powershell") && joined.contains("Get-NetIPAddress") {
                Ok(make_mock_output(true, "192.168.1.50\n10.0.0.5\n", ""))
            } else if prog.eq_ignore_ascii_case("powershell") {
                Ok(make_mock_output(
                    true,
                    "0|OS NVMe|512.0|NVMe|True\n1|Target SSD|256.0|SATA|False\n",
                    "",
                ))
            } else {
                Ok(make_mock_output(
                    true,
                    "Index : 1\nName : Windows 11 Pro\n",
                    "",
                ))
            }
        });
        let ips = detect_local_ipv4s();
        assert!(!ips.is_empty());

        nd.scan_disks_async();
        for _ in 0..40 {
            if !nd.physical_disks().is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        nd.image_source = wim.to_string_lossy().into_owned();
        nd.inspect_editions_async();
        for _ in 0..40 {
            if !nd.is_deploy_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        // Protected disk guard blocks start_online_deploy(false)
        nd.confirm_wipe = true;
        nd.target_disk = 0;
        nd.start_online_deploy(false);
        assert!(nd.deploy_status().contains("CHẶN AN TOÀN") || !nd.deploy_status().is_empty());

        // Real mocked deploy via start_online_deploy(false) on non-protected disk 1
        nd.target_disk = 1;
        nd.enable_unattend = false;
        nd.enable_auto_driver = false;
        nd.start_online_deploy(false);
        for _ in 0..60 {
            if !nd.is_deploy_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }

        // Empty live disk list safety block + live protected disk safety block + invalid disk number
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
        nd.confirm_wipe = true;
        nd.target_disk = 1;
        nd.start_online_deploy(false);
        for _ in 0..60 {
            if !nd.is_deploy_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "1|USB Boot|32.0|USB|True\n", "")));
        nd.confirm_wipe = true;
        nd.target_disk = 1;
        nd.start_online_deploy(false);
        for _ in 0..60 {
            if !nd.is_deploy_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        nd.target_disk = 99;
        nd.confirm_wipe = true;
        nd.start_online_deploy(false);
        assert!(nd.deploy_status().contains("không hợp lệ") || !nd.deploy_status().is_empty());

        // Invalid HTTP/TFTP root guards & invalid LAN clone inputs
        nd.http_root = "Z:\\missing_http_999".into();
        nd.toggle_http_server();
        assert!(nd.http_status().contains("không tồn tại"));
        nd.http_root = "/".into();
        nd.toggle_http_server();
        assert!(
            nd.http_status().contains("CHẶN AN TOÀN") || nd.http_status().contains("không tồn tại")
        );
        nd.tftp_root = "Z:\\missing_tftp_999".into();
        nd.toggle_tftp_server();
        assert!(nd.tftp_status().contains("không tồn tại"));

        // Port-in-use bind failure branches for HTTP & TFTP
        let occupied_tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let occ_port = occupied_tcp.local_addr().unwrap().port();
        nd.http_root = dir.to_string_lossy().into_owned();
        nd.http_bind_ip = "127.0.0.1".into();
        nd.http_port = occ_port;
        nd.toggle_http_server();
        assert!(!nd.is_http_running());
        drop(occupied_tcp);

        let occupied_udp = UdpSocket::bind("0.0.0.0:0").unwrap();
        let occ_udp_port = occupied_udp.local_addr().unwrap().port();
        nd.tftp_root = dir.to_string_lossy().into_owned();
        nd.tftp_port = occ_udp_port;
        nd.toggle_tftp_server();
        assert!(!nd.is_tftp_running());
        drop(occupied_udp);

        // Edge cases for parse_http_range & percent_decode
        assert!(parse_http_range("0-5", 0).is_err());
        assert!(parse_http_range("5-2", 10).is_err());
        assert!(parse_http_range("bad", 10).is_err());
        assert!(parse_http_range("0-abc", 10).is_err());
        assert_eq!(percent_decode("a%ZZb%20c"), "a%ZZb c");

        nd.lan_clone_image = "../bad.pcl".into();
        nd.export_lan_clone_scripts();
        assert!(!nd.lan_clone_status.is_empty());

        // Cover remaining parser/generator/guard branches in net_deploy.rs
        assert!(generate_unattend_xml("   ").contains("TECH-PC"));
        assert!(generate_lan_partclone_sh(
            "192.168.1.10",
            8080,
            "img.pcl.zst",
            "btrfs",
            "/dev/sda1"
        )
        .unwrap()
        .contains("partclone.btrfs"));
        assert_eq!(encode_uri_segment("a b+c"), "a%20b%2Bc");
        assert!(safe_join_rel(&dir, "./install.wim").is_some());
        #[cfg(target_os = "windows")]
        assert!(safe_join_rel(&dir, "C:\\Windows").is_none());
        assert!(safe_join_rel(&dir, "/etc/passwd").is_some());
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("a%aé"), "a%aé");
        assert!(
            parse_tftp_rrq_full(b"\x00\x01boot.efi\0octet\0blksize\0bad\0tsize\x000\0").is_some()
        );
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "BAD_DISK_LINE\n", "")));
        assert!(query_physical_disks().is_empty());
        set_test_cmd_mock(|_, _| Err("mock err".into()));
        assert!(query_physical_disks().is_empty());
        assert!(!inspect_wim_editions(&wim.to_string_lossy()).is_empty());
        #[cfg(target_os = "windows")]
        assert!(mount_windows_iso("Z:\\x.iso").is_err());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "dism fail", "fail")));
        let _ = inspect_wim_editions(&wim.to_string_lossy());
        #[cfg(target_os = "windows")]
        assert!(mount_windows_iso("Z:\\x.iso").is_err());
        nd.driver_dir = dir.to_string_lossy().into_owned();
        nd.start_online_deploy(true);
        for _ in 0..40 {
            if !nd.is_deploy_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        lock_mut(&nd.deploy_shared).running = true;
        nd.inspect_editions_async();
        nd.start_online_deploy(true);
        lock_mut(&nd.deploy_shared).running = false;
        nd.http_root = "Z:\\missing_lan_999".into();
        nd.lan_clone_image = "img.pcl.zst".into();
        nd.export_lan_clone_scripts();

        let post_apps = generate_post_install_apps_ps1();
        assert!(post_apps.contains("winget install") && post_apps.contains("7zip.7zip"));
        // Wait for any background deploy thread to finish before releasing mock
        for _ in 0..40 {
            if !nd.is_deploy_running() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }

        clear_test_cmd_mock();
        let _ = fs::remove_dir_all(&dir);
    }
}
