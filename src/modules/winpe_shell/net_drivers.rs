use super::WifiNetwork;
#[cfg(any(target_os = "windows", test))]
use crate::modules::platform::escape_xml_html;
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
#[cfg(target_os = "windows")]
use std::fs;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
use std::time::Duration;

#[cfg(any(target_os = "windows", test))]
pub fn generate_wifi_profile_xml(ssid: &str, password: &str) -> String {
    let s_esc = escape_xml_html(ssid);
    let p_esc = escape_xml_html(password);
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
pub(super) fn scan_wifi_networks() -> Vec<WifiNetwork> {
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
pub(super) fn connect_windows_wifi(ssid: &str, password: &str) -> String {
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
pub(super) fn run_hot_load_drivers() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut ok_dirs = Vec::new();
        let mut fail_dirs = Vec::new();
        let mut dirs = vec![PathBuf::from("X:\\KHC_Boot\\Drivers")];
        for c in b'C'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\Drivers", c as char));
            if p.is_dir() {
                dirs.push(p);
            }
            let p2 = PathBuf::from(format!("{}:\\KHC-Toolbox\\Drivers", c as char));
            if p2.is_dir() {
                dirs.push(p2);
            }
        }
        for d in dirs {
            if d.is_dir() {
                let pattern = format!("{}\\*.inf", d.display());
                let mut c = silent_cmd("pnputil");
                c.args(["/add-driver", &pattern, "/subdirs", "/install"]);
                match run_cmd_with_timeout(c, Duration::from_secs(180)) {
                    Ok(o) if o.status.success() || o.status.code() == Some(3010) => {
                        ok_dirs.push(d.display().to_string());
                    }
                    Ok(o) => {
                        fail_dirs.push(format!("{} (mã {:?})", d.display(), o.status.code()));
                    }
                    Err(e) => {
                        fail_dirs.push(format!("{} ({e})", d.display()));
                    }
                }
            }
        }
        let mut sc = silent_cmd("pnputil");
        sc.args(["/scan-devices"]);
        let _ = run_cmd_with_timeout(sc, Duration::from_secs(20));
        if ok_dirs.is_empty() && fail_dirs.is_empty() {
            "Đã quét lại PnP (không thấy thư mục Drivers\\ trên USB).".to_string()
        } else if fail_dirs.is_empty() {
            format!("Đã nạp nóng Driver THÀNH CÔNG từ: {}", ok_dirs.join(", "))
        } else {
            format!(
                "Nạp Driver xong: OK=[{}] · Lỗi/Hết giờ=[{}]",
                ok_dirs.join(", "),
                fail_dirs.join("; ")
            )
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "Nạp nóng driver pnputil chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

/// Enable / renew USB Tethering (RNDIS mobile data sharing over USB cable in WinPE/Windows).
pub(super) fn run_enable_usb_tethering() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut scan = silent_cmd("pnputil");
        scan.arg("/scan-devices");
        let _ = run_cmd_with_timeout(scan, Duration::from_secs(15));
        let mut renew = silent_cmd("ipconfig");
        renew.arg("/renew");
        match run_cmd_with_timeout(renew, Duration::from_secs(20)) {
            Ok(o) => {
                let txt = String::from_utf8_lossy(&o.stdout);
                let ips: Vec<&str> = txt
                    .lines()
                    .filter(|l| l.contains("IPv4"))
                    .map(str::trim)
                    .collect();
                if ips.is_empty() {
                    "Đã quét RNDIS USB Tethering nhưng chưa nhận IPv4 — hãy bật 'Chia sẻ kết nối qua USB' trên điện thoại rồi thử lại.".to_string()
                } else {
                    format!("USB Tethering / Mạng sẵn sàng: {}", ips.join(" | "))
                }
            }
            Err(e) => format!("Lỗi làm mới IP mạng USB Tethering: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "Kích hoạt USB Tethering RNDIS WinPE chỉ áp dụng trên Windows / WinPE (Linux/macOS tự nhận usb0).".to_string()
    }
}
