mod net_drivers;
pub mod rust_tools;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests;

use crate::modules::platform::{default_user_dir, lock_mut, open_target, system_power};
use net_drivers::{
    connect_windows_wifi, run_enable_usb_tethering, run_hot_load_drivers, scan_wifi_networks,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: String,
    pub auth: String,
}

#[derive(Default)]
struct SharedShell {
    busy: bool,
    status: String,
    wifi_list: Vec<WifiNetwork>,
    recovered_files: Vec<PathBuf>,
    recovery_truncated: bool,
    needs_dir_refresh: bool,
    disk_usage_total: u64,
    disk_usage_top: Vec<rust_tools::DirUsageItem>,
    dup_reclaimable: u64,
    dup_groups: Vec<rust_tools::DupGroup>,
}

pub struct WinPeShellState {
    // Built-in Rust File Manager (replaces Explorer in WinPE)
    pub current_dir: String,
    pub entries: Vec<FileEntry>,
    pub copy_source: Option<PathBuf>,
    pub new_folder_name: String,
    pub filter_query: String,
    pub pending_power_action: Option<bool>, // Some(true)=reboot, Some(false)=shutdown

    // Built-in Wi-Fi Connector GUI
    pub selected_ssid: String,
    pub wifi_password: String,

    // Customer Document/Photo Quick Scanner & Recovery
    pub scan_root: String,
    pub recover_dest: String,
    pub rename_target_name: String,
    pub confirm_delete: bool,
    pub smb_drive_letter: String,
    pub smb_unc_path: String,
    pub smb_user: String,
    pub smb_pass: String,
    pub net_iface_name: String,
    pub static_ip: String,
    pub static_mask: String,
    pub static_gw: String,

    shared: Arc<Mutex<SharedShell>>,
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn resolve_default_shell_dirs() -> (String, String) {
    let start_dir = if Path::new("C:\\").exists() {
        "C:\\".to_string()
    } else {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "/".to_string())
    };
    let scan_root = if cfg!(target_os = "windows") && Path::new("C:\\Users").exists() {
        "C:\\Users".to_string()
    } else {
        default_user_dir("")
    };
    (start_dir, scan_root)
}

impl Default for WinPeShellState {
    fn default() -> Self {
        let (start_dir, scan_root) = resolve_default_shell_dirs();
        let mut st = Self {
            current_dir: start_dir,
            entries: Vec::new(),
            copy_source: None,
            new_folder_name: "NewFolder".to_string(),
            filter_query: String::new(),
            pending_power_action: None,
            selected_ssid: String::new(),
            wifi_password: String::new(),
            scan_root,
            recover_dest: default_user_dir("KHC Boot-Recovered"),
            rename_target_name: String::new(),
            confirm_delete: false,
            smb_drive_letter: "Z".to_string(),
            smb_unc_path: "\\\\192.168.1.10\\ISO".to_string(),
            smb_user: String::new(),
            smb_pass: String::new(),
            net_iface_name: "Ethernet".to_string(),
            static_ip: "192.168.1.200".to_string(),
            static_mask: "255.255.255.0".to_string(),
            static_gw: "192.168.1.1".to_string(),
            shared: Arc::new(Mutex::new(SharedShell {
                busy: false,
                status: "Sẵn sàng quản lý tệp, kết nối Wi-Fi, nạp nóng Driver và quét cứu dữ liệu."
                    .to_string(),
                wifi_list: Vec::new(),
                recovered_files: Vec::new(),
                recovery_truncated: false,
                needs_dir_refresh: false,
                disk_usage_total: 0,
                disk_usage_top: Vec::new(),
                dup_reclaimable: 0,
                dup_groups: Vec::new(),
            })),
        };
        st.refresh_dir();
        st
    }
}

impl WinPeShellState {
    pub fn is_busy(&self) -> bool {
        lock_mut(&self.shared).busy
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn wifi_list(&self) -> Vec<WifiNetwork> {
        self.shared
            .lock()
            .map(|g| g.wifi_list.clone())
            .unwrap_or_default()
    }

    pub fn recovered_count(&self) -> usize {
        self.shared
            .lock()
            .map(|g| g.recovered_files.len())
            .unwrap_or(0)
    }

    pub fn is_recovery_truncated(&self) -> bool {
        self.shared
            .lock()
            .map(|g| g.recovery_truncated)
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub fn set_test_busy(&self, busy: bool) {
        {
            let mut g = lock_mut(&self.shared);
            g.busy = busy;
        }
    }

    #[cfg(test)]
    pub fn seed_test_ui_data(&mut self) {
        {
            let mut g = lock_mut(&self.shared);
            g.wifi_list = vec![WifiNetwork {
                ssid: "KHC_Lab_5G".into(),
                signal: "95%".into(),
                auth: "WPA2-Personal".into(),
            }];
            g.recovered_files = vec![PathBuf::from("C:\\Users\\Demo\\report.docx")];
            g.recovery_truncated = true;
        }
    }

    pub fn poll_dir_refresh_if_needed(&mut self) {
        let should = self
            .shared
            .lock()
            .map(|mut g| {
                let v = g.needs_dir_refresh;
                g.needs_dir_refresh = false;
                v
            })
            .unwrap_or(false);
        if should {
            self.refresh_dir();
        }
    }

    pub fn refresh_dir(&mut self) {
        let p = PathBuf::from(self.current_dir.trim());
        self.entries = list_directory_entries(&p);
    }

    pub fn navigate_to(&mut self, path: PathBuf) {
        self.current_dir = path.to_string_lossy().to_string();
        self.refresh_dir();
    }

    pub fn navigate_up(&mut self) {
        let p = PathBuf::from(self.current_dir.trim());
        if let Some(parent) = p.parent() {
            self.navigate_to(parent.to_path_buf());
        }
    }

    pub fn create_folder(&mut self) {
        let name = self.new_folder_name.trim();
        if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
            {
                let mut g = lock_mut(&self.shared);
                g.status = "Tên thư mục không hợp lệ (không dùng .. / \\).".to_string();
            }
            return;
        }
        let target = PathBuf::from(&self.current_dir).join(name);
        let msg = match fs::create_dir_all(&target) {
            Ok(()) => format!("Đã tạo thư mục: {}", target.display()),
            Err(e) => format!("Lỗi tạo thư mục: {e}"),
        };
        {
            let mut g = lock_mut(&self.shared);
            g.status = msg;
        }
        self.refresh_dir();
    }

    /// Safely rename a file or folder in the current directory (blocks path traversal).
    pub fn rename_entry(&mut self, old_path: &Path) {
        let new_name = self.rename_target_name.trim();
        if new_name.is_empty()
            || new_name.contains("..")
            || new_name.contains('/')
            || new_name.contains('\\')
        {
            lock_mut(&self.shared).status =
                "Tên mới không hợp lệ (nhập tên tệp/thư mục, không dùng .. / \\).".to_string();
            return;
        }
        let Some(parent) = old_path.parent() else {
            lock_mut(&self.shared).status = "CHẶN AN TOÀN: Không thể đổi tên thư mục gốc.".into();
            return;
        };
        let dst = parent.join(new_name);
        let msg = match fs::rename(old_path, &dst) {
            Ok(()) => format!("Đã đổi tên -> {}", dst.display()),
            Err(e) => format!("Lỗi đổi tên: {e}"),
        };
        lock_mut(&self.shared).status = msg;
        self.refresh_dir();
    }

    /// Safely delete a file or folder (requires `confirm_delete` and blocks deleting drive roots).
    pub fn delete_entry(&mut self, target: &Path) {
        if !self.confirm_delete {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: hãy tick 'Cho phép Xóa tệp/thư mục' trước khi xóa.".to_string();
            return;
        }
        if target.parent().is_none() {
            lock_mut(&self.shared).status = "CHẶN AN TOÀN: Không thể xóa ổ đĩa gốc!".to_string();
            return;
        }
        let res = if target.is_dir() {
            fs::remove_dir_all(target)
        } else {
            fs::remove_file(target)
        };
        let msg = match res {
            Ok(()) => format!("Đã xóa: {}", target.display()),
            Err(e) => format!("Lỗi xóa {}: {e}", target.display()),
        };
        lock_mut(&self.shared).status = msg;
        self.refresh_dir();
    }

    /// Validate a Windows SMB UNC path (e.g. `\\192.168.1.10\ISO`).
    pub fn is_valid_smb_unc(raw: &str) -> bool {
        let s = raw.trim();
        if !s.starts_with("\\\\") || s.len() < 5 || s.len() > 200 {
            return false;
        }
        let rest = &s[2..];
        let mut parts = rest.split('\\');
        let host = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("");
        !host.is_empty()
            && !share.is_empty()
            && !s.contains("..")
            && s.chars()
                .all(|c| !c.is_control() && !matches!(c, ';' | '|' | '&' | '"' | '\''))
    }

    /// Validate a standard IPv4 address string.
    pub fn is_valid_ipv4(raw: &str) -> bool {
        raw.trim().parse::<std::net::Ipv4Addr>().is_ok()
    }

    /// Mount a LAN/NAS SMB network share (`net use Z: \\server\share`) in WinPE / Windows.
    pub fn mount_smb_share_async(&mut self) {
        let drv = self
            .smb_drive_letter
            .trim()
            .chars()
            .next()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_uppercase());
        let Some(drv) = drv else {
            lock_mut(&self.shared).status = "Ký tự ổ mạng không hợp lệ (nhập A-Z, vd: Z).".into();
            return;
        };
        let unc = self.smb_unc_path.trim().to_string();
        if !Self::is_valid_smb_unc(&unc) {
            lock_mut(&self.shared).status =
                "Đường dẫn SMB không hợp lệ (vd: \\\\192.168.1.10\\ISO).".to_string();
            return;
        }
        let user = self.smb_user.trim().to_string();
        let pass = std::mem::take(&mut self.smb_pass);
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = format!("Đang gắn ổ mạng SMB {drv}: -> {unc}...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = {
                #[cfg(target_os = "windows")]
                {
                    let mut cmd = crate::modules::platform::silent_cmd("net");
                    let drv_arg = format!("{drv}:");
                    let mut args = vec!["use".to_string(), drv_arg, unc.clone()];
                    if !user.is_empty() {
                        args.push(pass.clone());
                        args.push(format!("/user:{user}"));
                    }
                    args.push("/persistent:no".to_string());
                    cmd.args(&args);
                    crate::modules::platform::zeroize_string(pass);
                    for a in args {
                        crate::modules::platform::zeroize_string(a);
                    }
                    match crate::modules::platform::run_cmd_with_timeout(
                        cmd,
                        std::time::Duration::from_secs(20),
                    ) {
                        Ok(o) if o.status.success() => {
                            format!("ĐÃ GẮN Ổ MẠNG {drv}:\\ -> {unc} thành công!")
                        }
                        Ok(o) => format!(
                            "Gắn ổ mạng thất bại (mã {:?}): {}",
                            o.status.code(),
                            String::from_utf8_lossy(&o.stderr).trim()
                        ),
                        Err(e) => format!("Lỗi chạy net use: {e}"),
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = (user, pass);
                    format!("Gắn ổ mạng SMB ({drv}: -> {unc}) bằng net use chỉ hỗ trợ trên Windows / WinPE.")
                }
            };
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.status = msg;
            g.needs_dir_refresh = true;
        }));
    }

    /// Configure static IPv4 or restore DHCP on a network adapter (`netsh interface ip set address`).
    pub fn configure_ip_async(&self, use_dhcp: bool) {
        let iface = self.net_iface_name.trim().to_string();
        if iface.is_empty()
            || iface.len() > 64
            || !iface
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        {
            lock_mut(&self.shared).status =
                "Tên card mạng không hợp lệ (vd: Ethernet hoặc Wi-Fi).".to_string();
            return;
        }
        let (ip, mask, gw) = (
            self.static_ip.trim().to_string(),
            self.static_mask.trim().to_string(),
            self.static_gw.trim().to_string(),
        );
        if !use_dhcp
            && (!Self::is_valid_ipv4(&ip)
                || !Self::is_valid_ipv4(&mask)
                || !Self::is_valid_ipv4(&gw))
        {
            lock_mut(&self.shared).status =
                "Địa chỉ IP / Subnet Mask / Gateway không đúng chuẩn IPv4!".to_string();
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = if use_dhcp {
                format!("Đang đặt DHCP tự động cho '{iface}'...")
            } else {
                format!("Đang đặt IP tĩnh {ip}/{mask} (GW {gw}) cho '{iface}'...")
            };
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = {
                #[cfg(target_os = "windows")]
                {
                    let mut cmd = crate::modules::platform::silent_cmd("netsh");
                    let name_arg = format!("name={iface}");
                    if use_dhcp {
                        cmd.args(["interface", "ip", "set", "address", &name_arg, "dhcp"]);
                    } else {
                        cmd.args([
                            "interface",
                            "ip",
                            "set",
                            "address",
                            &name_arg,
                            "static",
                            &ip,
                            &mask,
                            &gw,
                        ]);
                    }
                    match crate::modules::platform::run_cmd_with_timeout(
                        cmd,
                        std::time::Duration::from_secs(15),
                    ) {
                        Ok(o) if o.status.success() => {
                            if use_dhcp {
                                format!("Đã đặt DHCP tự động cho '{iface}'!")
                            } else {
                                format!("Đã đặt IP tĩnh {ip} (GW {gw}) cho '{iface}'!")
                            }
                        }
                        Ok(o) => format!(
                            "netsh báo lỗi mã {:?}: {}",
                            o.status.code(),
                            String::from_utf8_lossy(&o.stderr).trim()
                        ),
                        Err(e) => format!("Lỗi chạy netsh: {e}"),
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = (use_dhcp, ip, mask, gw);
                    format!("Đặt IP tĩnh/DHCP cho '{iface}' bằng netsh chỉ hỗ trợ trên Windows / WinPE.")
                }
            };
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.status = msg;
        }));
    }

    /// Copies the selected file/folder into `current_dir` on a background thread (never freezes UI)
    /// and blocks copying a folder into itself or one of its own subdirectories.
    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn paste_copied_here(&mut self) {
        let Some(src) = self.copy_source.clone() else {
            return;
        };
        let Some(fname) = src.file_name().map(|f| f.to_os_string()) else {
            return;
        };
        let dst = PathBuf::from(&self.current_dir).join(&fname);
        if is_self_subpath(&src, &dst) {
            {
                let mut g = lock_mut(&self.shared);
                g.status =
                    "CHẶN AN TOÀN: Không thể dán thư mục vào chính nó hoặc thư mục con của nó!"
                        .to_string();
            }
            return;
        }
        {
            let Ok(mut g) = self.shared.lock() else {
                return;
            };
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = format!(
                "Đang dán {} -> {}...",
                fname.to_string_lossy(),
                dst.display()
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = if src.is_file() {
                match fs::copy(&src, &dst) {
                    Ok(bytes) => format!(
                        "Đã dán {} ({:.1} KB) -> {}",
                        fname.to_string_lossy(),
                        bytes as f64 / 1024.0,
                        dst.display()
                    ),
                    Err(e) => format!("Lỗi dán tệp: {e}"),
                }
            } else if src.is_dir() {
                let (ok_n, fail_n) = copy_folder_recursive(&src, &dst, 0, 12);
                if fail_n > 0 {
                    format!(
                        "Đã dán thư mục {} ({ok_n} tệp OK, {fail_n} tệp LỖI/bỏ qua) -> {}",
                        fname.to_string_lossy(),
                        dst.display()
                    )
                } else {
                    format!(
                        "Đã dán thư mục {} ({ok_n} tệp) -> {}",
                        fname.to_string_lossy(),
                        dst.display()
                    )
                }
            } else {
                "Nguồn sao chép không còn tồn tại.".to_string()
            };
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = msg;
                g.needs_dir_refresh = true;
            }
        }));
    }

    pub fn open_entry(&mut self, entry: &FileEntry) {
        if entry.is_dir {
            self.navigate_to(entry.path.clone());
        } else {
            let msg = match open_target(&entry.path.to_string_lossy()) {
                Ok(()) => format!("Đã mở: {}", entry.name),
                Err(e) => format!("Không mở được {}: {e}", entry.name),
            };
            {
                let mut g = lock_mut(&self.shared);
                g.status = msg;
            }
        }
    }

    pub fn scan_wifi_async(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = "Đang quét mạng Wi-Fi xung quanh...".to_string();
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let nets = scan_wifi_networks();
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                let count = nets.len();
                g.wifi_list = nets;
                g.status = if count == 0 {
                    "Không tìm thấy mạng Wi-Fi (kiểm tra driver Wi-Fi hoặc dùng dây LAN)."
                        .to_string()
                } else {
                    format!("Đã tìm thấy {count} mạng Wi-Fi.")
                };
            }
        }));
    }

    #[inline(never)]
    fn spawn_status_job(&self, start_msg: String, work: Box<dyn FnOnce() -> String + Send>) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = start_msg;
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = work();
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.status = msg;
        }));
    }

    pub fn connect_wifi_async(&mut self) {
        let ssid = self.selected_ssid.trim().to_string();
        let pass = std::mem::take(&mut self.wifi_password); // Clear plaintext password from UI memory immediately
        if ssid.is_empty() {
            lock_mut(&self.shared).status =
                "Hãy chọn hoặc nhập tên Wi-Fi (SSID) trước khi kết nối.".to_string();
            return;
        }
        let start_msg = format!("Đang kết nối Wi-Fi '{ssid}'...");
        self.spawn_status_job(
            start_msg,
            Box::new(move || connect_windows_wifi(&ssid, &pass)),
        );
    }

    pub fn hot_load_usb_drivers_async(&self) {
        self.spawn_status_job(
            "Đang quét & nạp nóng toàn bộ driver từ USB:\\Drivers...".to_string(),
            Box::new(run_hot_load_drivers),
        );
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    pub fn scan_customer_data_async(&self, copy_immediately: bool) {
        let root = PathBuf::from(self.scan_root.trim());
        let dest = PathBuf::from(self.recover_dest.trim());
        {
            let Ok(mut g) = self.shared.lock() else {
                return;
            };
            if g.busy {
                return;
            }
            g.busy = true;
            g.recovered_files.clear();
            g.status = if copy_immediately {
                format!(
                    "Đang quét & cứu tài liệu/ảnh (.docx/.xlsx/.pdf/.jpg/.png) từ {} -> {}...",
                    root.display(),
                    dest.display()
                )
            } else {
                format!(
                    "Đang quét tài liệu/ảnh khách hàng tại {}...",
                    root.display()
                )
            };
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let mut found = Vec::new();
            let mut truncated = false;
            collect_important_files(&root, 0, 8, 50_000, &mut found, &mut truncated);
            let mut copied = 0usize;
            if copy_immediately && fs::create_dir_all(&dest).is_ok() {
                for src in &found {
                    if let Some(out) = compute_safe_recovery_path(&root, src, &dest) {
                        if let Some(parent) = out.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        if fs::copy(src, &out).is_ok() {
                            copied += 1;
                        }
                    }
                }
            }
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                let total = found.len();
                g.recovered_files = found;
                g.recovery_truncated = truncated;
                let warn = if truncated {
                    " [CẢNH BÁO: Đã chạm trần 50.000 tệp — hãy quét thêm từng thư mục con để tránh sót dữ liệu!]"
                } else {
                    ""
                };
                g.status = if copy_immediately {
                    format!(
                        "HOÀN TẤT CỨU DỮ LIỆU: tìm thấy {total} tệp quan trọng, đã chép {copied} tệp vào {}!{warn}",
                        dest.display()
                    )
                } else {
                    format!(
                        "Đã quét thấy {total} tệp tài liệu/ảnh quan trọng (bấm 'Quét & Chép cứu sang USB' để sao lưu ngay).{warn}"
                    )
                };
            }
        }));
    }

    pub fn power_action(&self, reboot: bool) {
        let msg = match system_power(reboot) {
            Ok(()) => {
                if reboot {
                    "Đang khởi động lại máy...".to_string()
                } else {
                    "Đang tắt máy...".to_string()
                }
            }
            Err(e) => format!("Lỗi thực hiện lệnh nguồn: {e}"),
        };
        {
            let mut g = lock_mut(&self.shared);
            g.status = msg;
        }
    }

    /// 1-click USB Tethering (RNDIS mobile data sharing over USB cable in WinPE/Windows).
    pub fn enable_usb_tethering_async(&self) {
        self.spawn_status_job(
            "Đang kích hoạt USB Tethering (RNDIS) & xin cấp IPv4...".to_string(),
            Box::new(run_enable_usb_tethering),
        );
    }

    /// 1-click Remote Support (RustDesk open-source): launches local/USB `rustdesk.exe` if found,
    /// otherwise downloads the latest official release directly via GitHub API + `curl` (works in WinPE without a browser).
    pub fn launch_or_download_remote_support_async(&self) {
        self.spawn_status_job(
            "Đang tìm hoặc tải RustDesk Portable (Hỗ trợ từ xa 1 chạm)...".to_string(),
            Box::new(run_launch_or_download_rustdesk),
        );
    }

    pub fn disk_usage_snapshot(&self) -> (u64, Vec<rust_tools::DirUsageItem>) {
        let g = lock_mut(&self.shared);
        (g.disk_usage_total, g.disk_usage_top.clone())
    }

    pub fn dup_groups_snapshot(&self) -> (u64, Vec<rust_tools::DupGroup>) {
        let g = lock_mut(&self.shared);
        (g.dup_reclaimable, g.dup_groups.clone())
    }

    /// Pure-Rust disk usage analyzer (inspired by `dust`): ranks largest subfolders/files in `current_dir`.
    pub fn start_disk_usage_scan_async(&self) {
        let root = PathBuf::from(self.current_dir.trim());
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = format!(
                "Đang phân tích dung lượng (Rust dust): {}...",
                root.display()
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let (total, top, engine) = rust_tools::scan_disk_usage_smart(&root, 40_000, 12);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.disk_usage_total = total;
            g.status = format!(
                "{engine}: {} (Top {} mục lớn nhất).",
                rust_tools::fmt_bytes_short(total),
                top.len()
            );
            g.disk_usage_top = top;
        }));
    }

    /// Pure-Rust 3-stage duplicate file finder (inspired by `czkawka`: size -> head/tail -> SHA-256).
    pub fn start_duplicate_scan_async(&self) {
        let root = PathBuf::from(self.current_dir.trim());
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = format!(
                "Đang quét file trùng lặp SHA-256 (Rust czkawka): {}...",
                root.display()
            );
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let (reclaim, groups) = rust_tools::find_duplicate_files(&root, 4096, 30_000);
            let mut g = lock_mut(&shared);
            g.busy = false;
            g.dup_reclaimable = reclaim;
            g.status = format!(
                "Tìm thấy {} nhóm file trùng · Có thể giải phóng {}.",
                groups.len(),
                rust_tools::fmt_bytes_short(reclaim)
            );
            g.dup_groups = groups;
        }));
    }
}

/// Pure-Rust extractor for the official RustDesk portable asset URL from GitHub Releases API JSON.
pub fn extract_rustdesk_download_url(release_json: &str, is_windows: bool) -> Option<String> {
    let mut rest = release_json;
    let needle = "\"browser_download_url\":\"";
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let Some(end) = after.find('"') else {
            break;
        };
        let url = &after[..end];
        rest = &after[end + 1..];
        let low = url.to_ascii_lowercase();
        if !low.starts_with("https://github.com/rustdesk/rustdesk/releases/download/") {
            continue;
        }
        if is_windows {
            if low.ends_with("-x86_64.exe") && !low.contains("msi") {
                return Some(url.to_string());
            }
        } else if low.ends_with("x86_64.appimage") {
            return Some(url.to_string());
        }
    }
    None
}

fn run_launch_or_download_rustdesk() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut candidates: Vec<PathBuf> = vec![
            PathBuf::from("X:\\KHC_Boot\\Tools\\rustdesk.exe"),
            PathBuf::from("Tools\\rustdesk.exe"),
            PathBuf::from("rustdesk.exe"),
            std::env::temp_dir().join("khc_rustdesk_x64.exe"),
        ];
        for drv in 'C'..='Z' {
            candidates.push(PathBuf::from(format!("{drv}:\\Tools\\rustdesk.exe")));
            candidates.push(PathBuf::from(format!("{drv}:\\Portable\\rustdesk.exe")));
        }
        if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
            return match open_target(&found.to_string_lossy()) {
                Ok(()) => format!("Đã mở RustDesk hỗ trợ từ xa: {}", found.display()),
                Err(e) => format!("Không khởi chạy được {}: {e}", found.display()),
            };
        }
        let mut api = crate::modules::platform::silent_cmd("curl.exe");
        api.args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "-H",
            "User-Agent: KHC-Boot",
            "https://api.github.com/repos/rustdesk/rustdesk/releases/latest",
        ]);
        let Ok(out) =
            crate::modules::platform::run_cmd_with_timeout(api, std::time::Duration::from_secs(25))
        else {
            return "Không kết nối được GitHub để tải RustDesk (hãy kết nối Wi-Fi / LAN / USB Tethering trước)."
                .to_string();
        };
        if !out.status.success() {
            return "Không truy cập được GitHub Releases của RustDesk (kiểm tra kết nối mạng)."
                .to_string();
        }
        let body = String::from_utf8_lossy(&out.stdout);
        let Some(dl_url) = extract_rustdesk_download_url(&body, true) else {
            return "Không tìm thấy gói RustDesk x86_64.exe trong bản phát hành mới nhất."
                .to_string();
        };
        let dest = std::env::temp_dir().join("khc_rustdesk_x64.exe");
        let mut dl = crate::modules::platform::silent_cmd("curl.exe");
        dl.args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "--max-time",
            "300",
            &dl_url,
            "-o",
            &dest.to_string_lossy(),
        ]);
        match crate::modules::platform::run_cmd_with_timeout(
            dl,
            std::time::Duration::from_secs(310),
        ) {
            Ok(o) if o.status.success() => match open_target(&dest.to_string_lossy()) {
                Ok(()) => format!("Đã tải & mở RustDesk Portable: {}", dest.display()),
                Err(e) => format!("Đã tải RustDesk tại {} nhưng mở lỗi: {e}", dest.display()),
            },
            Ok(o) => format!("Tải RustDesk thất bại (mã {}): {dl_url}", o.status),
            Err(e) => format!("Lỗi chạy curl.exe tải RustDesk: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut api = crate::modules::platform::silent_cmd("curl");
        api.args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "-H",
            "User-Agent: KHC-Boot",
            "https://api.github.com/repos/rustdesk/rustdesk/releases/latest",
        ]);
        let Ok(out) =
            crate::modules::platform::run_cmd_with_timeout(api, std::time::Duration::from_secs(25))
        else {
            return "Không kết nối được GitHub để tải RustDesk (kiểm tra mạng LAN/Wi-Fi)."
                .to_string();
        };
        if !out.status.success() {
            return "Không truy cập được GitHub Releases của RustDesk.".to_string();
        }
        let body = String::from_utf8_lossy(&out.stdout);
        let Some(dl_url) = extract_rustdesk_download_url(&body, false) else {
            return "Không tìm thấy gói RustDesk AppImage cho Linux x86_64.".to_string();
        };
        let dest = std::env::temp_dir().join("khc_rustdesk_x86_64.AppImage");
        let mut dl = crate::modules::platform::silent_cmd("curl");
        dl.args(["-fsSL", &dl_url, "-o", &dest.to_string_lossy()]);
        match crate::modules::platform::run_cmd_with_timeout(
            dl,
            std::time::Duration::from_secs(310),
        ) {
            Ok(o) if o.status.success() => {
                format!(
                    "Đã tải RustDesk AppImage: {} — chạy chmod +x rồi mở để điều khiển từ xa.",
                    dest.display()
                )
            }
            Ok(o) => format!("Tải RustDesk AppImage thất bại (mã {}).", o.status),
            Err(e) => format!("Lỗi tải RustDesk AppImage: {e}"),
        }
    }
}

pub fn list_directory_entries(dir: &Path) -> Vec<FileEntry> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<FileEntry> = rd
        .flatten()
        .map(|e| {
            let meta = e.metadata().ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            FileEntry {
                name: e.file_name().to_string_lossy().to_string(),
                path: e.path(),
                is_dir,
                size_bytes,
            }
        })
        .collect();
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    out
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn compute_safe_recovery_path(root: &Path, src: &Path, dest: &Path) -> Option<PathBuf> {
    let rel = src.strip_prefix(root).ok().unwrap_or_else(|| {
        src.file_name()
            .map(Path::new)
            .unwrap_or_else(|| Path::new("file"))
    });
    let candidate = dest.join(rel);
    if !candidate.exists() {
        return Some(candidate);
    }
    let stem = candidate
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let ext = candidate
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = candidate.parent().unwrap_or(dest);
    for i in 1..10_000 {
        let alt = parent.join(format!("{stem}_{i}{ext}"));
        if !alt.exists() {
            return Some(alt);
        }
    }
    None
}

pub fn is_important_customer_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
            | "pdf"
            | "jpg"
            | "jpeg"
            | "png"
            | "heic"
            | "mp4"
            | "zip"
            | "rar"
            | "txt"
    )
}

pub fn is_self_subpath(src: &Path, dst: &Path) -> bool {
    if dst == src || dst.starts_with(src) {
        return true;
    }
    if let (Ok(cs), Ok(cd)) = (fs::canonicalize(src), fs::canonicalize(dst)) {
        return cd == cs || cd.starts_with(&cs);
    }
    false
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn collect_important_files(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    limit: usize,
    out: &mut Vec<PathBuf>,
    truncated: &mut bool,
) {
    if out.len() >= limit {
        *truncated = true;
        return;
    }
    if depth > max_depth {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= limit {
            *truncated = true;
            break;
        }
        let path = entry.path();
        // Use symlink_metadata so NTFS junctions (`Application Data`, `My Documents`) are NEVER followed!
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name == "appdata"
                || name == "windows"
                || name == "program files"
                || name.starts_with('.')
            {
                continue;
            }
            collect_important_files(&path, depth + 1, max_depth, limit, out, truncated);
        } else if meta.is_file() && is_important_customer_file(&path) {
            out.push(path);
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn copy_folder_recursive(src: &Path, dst: &Path, depth: usize, max_depth: usize) -> (usize, usize) {
    if depth > max_depth {
        return (0, 1);
    }
    if fs::create_dir_all(dst).is_err() {
        return (0, 1);
    }
    let Ok(rd) = fs::read_dir(src) else {
        return (0, 1);
    };
    let mut ok = 0usize;
    let mut failed = 0usize;
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            let (c_ok, c_fail) = copy_folder_recursive(&p, &target, depth + 1, max_depth);
            ok += c_ok;
            failed += c_fail;
        } else if meta.is_file() {
            if fs::copy(&p, &target).is_ok() {
                ok += 1;
            } else {
                failed += 1;
            }
        }
    }
    (ok, failed)
}
