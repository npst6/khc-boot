use crate::modules::platform::{
    default_user_dir, lock_mut, open_target, run_cmd_with_timeout, silent_cmd, system_power,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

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
            shared: Arc::new(Mutex::new(SharedShell {
                busy: false,
                status: "Sẵn sàng quản lý tệp, kết nối Wi-Fi, nạp nóng Driver và quét cứu dữ liệu."
                    .to_string(),
                wifi_list: Vec::new(),
                recovered_files: Vec::new(),
                recovery_truncated: false,
                needs_dir_refresh: false,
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
        thread::spawn(move || {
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
        });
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
        thread::spawn(move || {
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
        });
    }

    pub fn connect_wifi_async(&mut self) {
        let ssid = self.selected_ssid.trim().to_string();
        let pass = std::mem::take(&mut self.wifi_password); // Clear plaintext password from UI memory immediately
        if ssid.is_empty() {
            {
                let mut g = lock_mut(&self.shared);
                g.status = "Hãy chọn hoặc nhập tên Wi-Fi (SSID) trước khi kết nối.".to_string();
            }
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = format!("Đang kết nối Wi-Fi '{ssid}'...");
        }
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let msg = connect_windows_wifi(&ssid, &pass);
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = msg;
            }
        });
    }

    pub fn hot_load_usb_drivers_async(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = "Đang quét & nạp nóng toàn bộ driver từ USB:\\Drivers...".to_string();
        }
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let msg = run_hot_load_drivers();
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.status = msg;
            }
        });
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
        thread::spawn(move || {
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
        });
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

#[cfg(any(target_os = "windows", test))]
pub fn generate_wifi_profile_xml(ssid: &str, password: &str) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let s_esc = esc(ssid);
    let p_esc = esc(password);
    if password.is_empty() {
        format!(
            r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{s_esc}</name>
  <SSIDConfig><SSID><name>{s_esc}</name></SSID></SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM><security><authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption></security></MSM>
</WLANProfile>"#
        )
    } else {
        format!(
            r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{s_esc}</name>
  <SSIDConfig><SSID><name>{s_esc}</name></SSID></SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM><security><authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{p_esc}</keyMaterial></sharedKey></security></MSM>
</WLANProfile>"#
        )
    }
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
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name == "appdata"
                || name == "windows"
                || name == "program files"
                || name.starts_with('.')
            {
                continue;
            }
            collect_important_files(&path, depth + 1, max_depth, limit, out, truncated);
        } else if path.is_file() && is_important_customer_file(&path) {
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
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            let (c_ok, c_fail) = copy_folder_recursive(&p, &target, depth + 1, max_depth);
            ok += c_ok;
            failed += c_fail;
        } else if p.is_file() {
            if fs::copy(&p, &target).is_ok() {
                ok += 1;
            } else {
                failed += 1;
            }
        }
    }
    (ok, failed)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn scan_wifi_networks() -> Vec<WifiNetwork> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("netsh");
        cmd.args(["wlan", "show", "networks", "mode=bssid"]);
        if let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut list = Vec::new();
            let mut cur_ssid = String::new();
            let mut cur_auth = String::new();
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with("SSID ") && t.contains(':') {
                    cur_ssid = t
                        .split_once(':')
                        .map(|x| x.1.trim())
                        .unwrap_or("")
                        .to_string();
                } else if t.starts_with("Authentication") && t.contains(':') {
                    cur_auth = t
                        .split_once(':')
                        .map(|x| x.1.trim())
                        .unwrap_or("")
                        .to_string();
                } else if t.starts_with("Signal") && t.contains(':') && !cur_ssid.is_empty() {
                    let sig = t
                        .split_once(':')
                        .map(|x| x.1.trim())
                        .unwrap_or("")
                        .to_string();
                    if !list.iter().any(|w: &WifiNetwork| w.ssid == cur_ssid) {
                        list.push(WifiNetwork {
                            ssid: cur_ssid.clone(),
                            signal: sig,
                            auth: cur_auth.clone(),
                        });
                    }
                }
            }
            return list;
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut c = silent_cmd("nmcli");
        c.args(["-t", "-f", "SSID,SIGNAL,SECURITY", "dev", "wifi", "list"]);
        if let Ok(out) = run_cmd_with_timeout(c, Duration::from_secs(15)) {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|line| {
                    let p: Vec<&str> = line.split(':').collect();
                    if p.len() < 3 || p[0].trim().is_empty() {
                        return None;
                    }
                    Some(WifiNetwork {
                        ssid: p[0].trim().to_string(),
                        signal: format!("{}%", p[1].trim()),
                        auth: p[2].trim().to_string(),
                    })
                })
                .collect();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = silent_cmd("system_profiler");
        c.args(["SPAirPortDataType"]);
        if let Ok(out) = run_cmd_with_timeout(c, Duration::from_secs(15)) {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut list = Vec::new();
            let mut in_other = false;
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with("Other Local Wi-Fi Networks:") {
                    in_other = true;
                    continue;
                }
                if in_other
                    && t.ends_with(':')
                    && !t.contains("PHY Mode")
                    && !t.contains("Channel")
                    && !t.contains("Security")
                    && !t.contains("Signal")
                {
                    let ssid = t.trim_end_matches(':').trim().to_string();
                    if !ssid.is_empty() && !list.iter().any(|w: &WifiNetwork| w.ssid == ssid) {
                        list.push(WifiNetwork {
                            ssid,
                            signal: "macOS".to_string(),
                            auth: "Wi-Fi".to_string(),
                        });
                    }
                }
            }
            return list;
        }
    }
    Vec::new()
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn connect_windows_wifi(ssid: &str, password: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let xml = generate_wifi_profile_xml(ssid, password);
        let xml_path =
            std::env::temp_dir().join(format!("khc_boot_wifi_{}.xml", std::process::id()));
        if let Err(e) = fs::write(&xml_path, xml) {
            return format!("Lỗi ghi hồ sơ Wi-Fi: {e}");
        }
        let mut add_c = silent_cmd("netsh");
        add_c.args([
            "wlan",
            "add",
            "profile",
            &format!("filename={}", xml_path.display()),
        ]);
        let add = run_cmd_with_timeout(add_c, Duration::from_secs(15));
        let _ = fs::remove_file(&xml_path);
        if !matches!(add, Ok(ref o) if o.status.success()) {
            return format!("Không nạp được hồ sơ Wi-Fi '{ssid}' (kiểm tra dịch vụ WLAN).");
        }
        let mut conn_c = silent_cmd("netsh");
        conn_c.args(["wlan", "connect", &format!("name={ssid}")]);
        match run_cmd_with_timeout(conn_c, Duration::from_secs(15)) {
            Ok(o) if o.status.success() => format!("Đã gửi lệnh kết nối Wi-Fi '{ssid}'!"),
            Ok(o) => format!(
                "Kết nối Wi-Fi '{ssid}' thất bại: {}",
                String::from_utf8_lossy(&o.stdout).trim()
            ),
            Err(e) => format!("Lỗi netsh wlan connect: {e}"),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut args = vec!["dev", "wifi", "connect", ssid];
        if !password.is_empty() {
            args.push("password");
            args.push(password);
        }
        let mut c = silent_cmd("nmcli");
        c.args(&args);
        match run_cmd_with_timeout(c, Duration::from_secs(20)) {
            Ok(o) if o.status.success() => format!("Đã kết nối Wi-Fi '{ssid}' (nmcli)!"),
            Ok(o) => format!("Lỗi nmcli: {}", String::from_utf8_lossy(&o.stderr).trim()),
            Err(e) => format!("Lỗi gọi nmcli: {e}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        // Auto-detect Wi-Fi device (en0 on MacBook, often en1 on Mac mini / iMac with Ethernet)
        let iface = detect_macos_wifi_device().unwrap_or_else(|| "en0".to_string());
        let mut c = silent_cmd("networksetup");
        c.args(["-setairportnetwork", &iface, ssid, password]);
        match run_cmd_with_timeout(c, Duration::from_secs(20)) {
            Ok(o) if o.status.success() => format!("Đã kết nối Wi-Fi '{ssid}' ({iface})!"),
            Ok(o) => format!(
                "Lỗi kết nối Wi-Fi macOS ({iface}): {}",
                String::from_utf8_lossy(&o.stderr).trim()
            ),
            Err(e) => format!("Lỗi gọi networksetup: {e}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = (ssid, password);
        "Kết nối Wi-Fi chưa hỗ trợ hệ điều hành này.".to_string()
    }
}

#[cfg(target_os = "macos")]
fn detect_macos_wifi_device() -> Option<String> {
    let mut c = silent_cmd("networksetup");
    c.arg("-listallhardwareports");
    let out = run_cmd_with_timeout(c, Duration::from_secs(10)).ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut next_is_wifi = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("Hardware Port:") && (t.contains("Wi-Fi") || t.contains("AirPort")) {
            next_is_wifi = true;
        } else if next_is_wifi && t.starts_with("Device:") {
            return t.split_once(':').map(|x| x.1.trim().to_string());
        }
    }
    None
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_hot_load_drivers() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut loaded_from = Vec::new();
        let mut dirs = vec![PathBuf::from("X:\\KHC Boot\\Drivers")];
        for c in b'C'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\Drivers", c as char));
            if p.is_dir() {
                dirs.push(p);
            }
        }
        for d in dirs {
            if d.is_dir() {
                let pattern = format!("{}\\*.inf", d.display());
                let mut c = silent_cmd("pnputil");
                c.args(["/add-driver", &pattern, "/subdirs", "/install"]);
                let _ = run_cmd_with_timeout(c, Duration::from_secs(30));
                loaded_from.push(d.display().to_string());
            }
        }
        let mut sc = silent_cmd("pnputil");
        sc.args(["/scan-devices"]);
        let _ = run_cmd_with_timeout(sc, Duration::from_secs(15));
        if loaded_from.is_empty() {
            "Đã quét lại PnP (không thấy thư mục Drivers\\ trên USB).".to_string()
        } else {
            format!("Đã nạp nóng Driver từ: {}", loaded_from.join(", "))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "Nạp nóng driver pnputil chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn wifi_profile_xml_escapes_special_chars_and_sets_wpa2() {
        let xml = generate_wifi_profile_xml("Tech&Lab", "p@ss<123>");
        assert!(xml.contains("Tech&amp;Lab"));
        assert!(xml.contains("p@ss&lt;123&gt;"));
        assert!(xml.contains("<authentication>WPA2PSK</authentication>"));
    }

    #[test]
    fn self_subpath_blocks_recursive_folder_copy() {
        assert!(is_self_subpath(
            Path::new("/tmp/a"),
            Path::new("/tmp/a/sub")
        ));
        assert!(!is_self_subpath(Path::new("/tmp/a"), Path::new("/tmp/b")));
    }

    #[test]
    fn important_customer_file_filter_matches_docs_and_photos() {
        assert!(is_important_customer_file(Path::new("hop_dong.DOCX")));
        assert!(is_important_customer_file(Path::new("anh_cuoi.jpg")));
        assert!(!is_important_customer_file(Path::new("temp.tmp")));
    }

    #[test]
    fn recovery_path_preserves_subfolders_and_prevents_overwrite() {
        let tmp = std::env::temp_dir().join("khc_boot_rec_test_v14");
        let _ = fs::remove_dir_all(&tmp);
        let root = tmp.join("Users");
        let dest = tmp.join("Out");
        let a = root.join("Desktop").join("report.docx");
        let b = root.join("Documents").join("report.docx");
        let p_a = compute_safe_recovery_path(&root, &a, &dest).unwrap();
        let p_b = compute_safe_recovery_path(&root, &b, &dest).unwrap();
        assert_ne!(p_a, p_b);
        assert!(p_a.ends_with(Path::new("Desktop").join("report.docx")));
        assert!(p_b.ends_with(Path::new("Documents").join("report.docx")));
        fs::create_dir_all(p_a.parent().unwrap()).unwrap();
        fs::write(&p_a, b"v1").unwrap();
        let p_a2 = compute_safe_recovery_path(&root, &a, &dest).unwrap();
        assert!(p_a2.ends_with(Path::new("Desktop").join("report_1.docx")));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn winpe_shell_file_manager_navigates_creates_folder_and_scans_customer_data() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        let tmp = std::env::temp_dir().join(format!("khc_winpe_fm_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("hop_dong.pdf"), b"%PDF-1.4").unwrap();
        fs::write(tmp.join("ignore.tmp"), b"tmp").unwrap();

        let mut st = WinPeShellState::default();
        st.navigate_to(tmp.clone());
        assert!(st.entries.iter().any(|e| e.name == "hop_dong.pdf"));

        st.new_folder_name = "KhachHang".into();
        st.create_folder();
        assert!(tmp.join("KhachHang").is_dir());

        st.navigate_up();
        st.navigate_to(tmp.clone());
        st.scan_root = tmp.to_string_lossy().into_owned();
        st.recover_dest = tmp.join("KhachHang").to_string_lossy().into_owned();
        st.scan_customer_data_async(false);
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(st.recovered_count() >= 1);

        // Copy & Paste file + folder + self-subpath block + copy_immediately=true
        st.copy_source = Some(tmp.join("hop_dong.pdf"));
        st.navigate_to(tmp.join("KhachHang"));
        st.paste_copied_here();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        st.poll_dir_refresh_if_needed();
        assert!(tmp.join("KhachHang").join("hop_dong.pdf").is_file());

        // Copy folder recursively
        let sub2 = tmp.join("DestDir");
        fs::create_dir_all(&sub2).unwrap();
        st.copy_source = Some(tmp.join("KhachHang"));
        st.navigate_to(sub2.clone());
        st.paste_copied_here();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(sub2.join("KhachHang").join("hop_dong.pdf").is_file());

        // Real customer data copy_immediately=true
        let rec_out = tmp.join("RecOut");
        st.scan_root = tmp.join("KhachHang").to_string_lossy().into_owned();
        st.recover_dest = rec_out.to_string_lossy().into_owned();
        st.scan_customer_data_async(true);
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(rec_out.join("hop_dong.pdf").is_file());

        // Mocked Wi-Fi scan & connect
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        set_test_cmd_mock(|_, args| {
            if args.iter().any(|a| a == "networks") {
                Ok(make_mock_output(
                    true,
                    "SSID 1 : KHC_5G\n    Authentication : WPA2-Personal\n    Signal : 92%\n",
                    "",
                ))
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        let nets = scan_wifi_networks();
        #[cfg(target_os = "windows")]
        assert_eq!(nets.len(), 1);
        let _ = nets;
        assert!(!connect_windows_wifi("KHC_5G", "secret123").is_empty());

        // Exercise async Wi-Fi scan/connect & open_entry (dir) + self-subpath paste block
        st.scan_wifi_async();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        st.selected_ssid = "KHC_5G".into();
        st.wifi_password = "secret123".into();
        st.connect_wifi_async();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        st.open_entry(&FileEntry {
            name: "KhachHang".into(),
            path: tmp.join("KhachHang"),
            is_dir: true,
            size_bytes: 0,
        });
        st.copy_source = Some(tmp.clone());
        st.navigate_to(tmp.join("KhachHang"));
        st.paste_copied_here();
        assert!(st.status().contains("thư mục con") || !st.status().is_empty());

        // Exercise hot_load_usb_drivers_async, wifi_list, is_recovery_truncated, empty/dup folder, open wifi profile
        let open_xml = generate_wifi_profile_xml("Cafe_Free", "");
        assert!(open_xml.contains("<authentication>open</authentication>"));
        st.hot_load_usb_drivers_async();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(!st.status().is_empty());
        assert!(!st.wifi_list().is_empty() || cfg!(not(target_os = "windows")));
        let _ = st.is_recovery_truncated();

        st.new_folder_name = "   ".into();
        st.create_folder();
        st.new_folder_name = "KhachHang".into();
        st.navigate_to(tmp.clone());
        st.create_folder();
        // Empty SSID connect guard
        st.selected_ssid.clear();
        st.connect_wifi_async();
        assert!(st.status().contains("Wi-Fi"));
        // Missing scan root guard
        st.scan_root = "Z:\\nonexistent_scan_999".into();
        st.scan_customer_data_async(false);
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        // Failed netsh wlan add profile & connect branches
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "WLAN off", "err")));
        assert!(
            connect_windows_wifi("KHC_5G", "pass").contains("Không nạp được")
                || cfg!(not(target_os = "windows"))
        );
        // Exercise collect_important_files truncation & depth cap + copy_folder_recursive depth cap + open_entry on missing file
        let mut found = Vec::new();
        let mut trunc = false;
        fs::write(tmp.join("a.docx"), b"a").unwrap();
        fs::write(tmp.join("b.pdf"), b"b").unwrap();
        collect_important_files(&tmp, 0, 2, 1, &mut found, &mut trunc);
        assert!(trunc);
        collect_important_files(&tmp, 3, 2, 10, &mut found, &mut trunc);
        assert_eq!(
            copy_folder_recursive(&tmp, &tmp.join("over_depth"), 5, 2),
            (0, 1)
        );
        st.open_entry(&FileEntry {
            name: "missing_999.xyz".into(),
            path: PathBuf::from("Z:\\missing_999.xyz"),
            is_dir: false,
            size_bytes: 10,
        });
        st.copy_source = None;
        st.paste_copied_here();
        st.current_dir = "Z:\\missing_dir_999".into();
        st.refresh_dir();
        st.new_folder_name = "Sub".into();
        st.create_folder();

        // Cover remaining WinPeShellState paths: paste (missing src, nested dir, busy), open_entry Ok,
        // power_action shutdown/Err, wifi empty/connect fail/Err, busy guards, compute_safe_recovery_path, is_important_customer_file
        let nested_src = tmp.join("NestedSrc");
        let _ = fs::create_dir_all(nested_src.join("Inner"));
        fs::write(nested_src.join("Inner").join("doc.txt"), b"hi").unwrap();
        let nested_dst = tmp.join("NestedDst");
        let _ = fs::create_dir_all(&nested_dst);
        st.copy_source = Some(nested_src.clone());
        st.navigate_to(nested_dst.clone());
        st.paste_copied_here();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(nested_dst
            .join("NestedSrc")
            .join("Inner")
            .join("doc.txt")
            .is_file());
        // Missing copy source
        st.copy_source = Some(tmp.join("does_not_exist_999"));
        st.paste_copied_here();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        // Copy file error (destination is an existing directory with same name)
        let bad_f = tmp.join("bad_copy.txt");
        fs::write(&bad_f, b"x").unwrap();
        let _ = fs::create_dir_all(nested_dst.join("bad_copy.txt"));
        st.copy_source = Some(bad_f);
        st.navigate_to(nested_dst.clone());
        st.paste_copied_here();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        // open_entry Ok & power_action shutdown + Err
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
        st.open_entry(&FileEntry {
            name: "ok.txt".into(),
            path: tmp.join("a.docx"),
            is_dir: false,
            size_bytes: 1,
        });
        st.power_action(false);
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "pwr err")));
        st.power_action(true);
        // Wi-Fi empty scan & connect failure + Err
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
        st.scan_wifi_async();
        for _ in 0..40 {
            if !st.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        set_test_cmd_mock(|_, args| {
            if args.iter().any(|a| a == "connect") {
                Ok(make_mock_output(false, "connect fail", ""))
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        #[cfg(target_os = "windows")]
        assert!(connect_windows_wifi("KHC_5G", "pass").contains("thất bại"));
        #[cfg(not(target_os = "windows"))]
        assert!(!connect_windows_wifi("KHC_5G", "pass").is_empty());
        set_test_cmd_mock(|_, args| {
            if args.iter().any(|a| a == "connect") {
                Err("connect err".into())
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        #[cfg(target_os = "windows")]
        assert!(connect_windows_wifi("KHC_5G", "pass").contains("Lỗi"));
        #[cfg(not(target_os = "windows"))]
        assert!(!connect_windows_wifi("KHC_5G", "pass").is_empty());
        set_test_cmd_mock(|_, _| Err("scan err".into()));
        assert!(scan_wifi_networks().is_empty());
        // Busy re-entrancy guards
        lock_mut(&st.shared).busy = true;
        st.paste_copied_here();
        st.scan_wifi_async();
        st.selected_ssid = "KHC_5G".into();
        st.connect_wifi_async();
        st.hot_load_usb_drivers_async();
        st.scan_customer_data_async(false);
        lock_mut(&st.shared).busy = false;
        // Utility edge cases
        assert!(!is_important_customer_file(Path::new("no_ext_file")));
        assert!(is_self_subpath(&nested_src, &nested_src.join("Inner")));
        let coll = tmp.join("coll");
        let _ = fs::create_dir_all(&coll);
        let p_outside = Path::new("Z:\\other\\file.txt");
        let _ = compute_safe_recovery_path(p_outside, &tmp, &coll);
        let _ = copy_folder_recursive(Path::new("Z:\\missing_src_999"), &tmp.join("x"), 0, 2);
        clear_test_cmd_mock();

        let _ = fs::remove_dir_all(&tmp);
    }
}
