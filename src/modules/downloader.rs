use crate::modules::platform::{default_user_dir, lock_mut, open_target, silent_cmd};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadKind {
    DirectUrl,
    OpenBrowser,
}

#[derive(Debug, Clone)]
pub struct DownloadItem {
    pub name: &'static str,
    pub category: &'static str,
    pub desc: &'static str,
    pub kind: DownloadKind,
    pub url: &'static str,
    pub out_filename: &'static str,
}

struct SharedDl {
    running: bool,
    status: String,
}

pub struct DownloaderState {
    pub save_dir: String,
    pub items: Vec<DownloadItem>,
    shared: Arc<Mutex<SharedDl>>,
}

impl Default for DownloaderState {
    fn default() -> Self {
        let default_dir = default_user_dir("KHC Boot-ISOs");

        let items = vec![
            DownloadItem {
                name: "KHC Boot – Tải bản đa nền tảng (Windows / Linux / macOS)",
                category: "Bộ công cụ Đa nền tảng",
                desc: "Mở trang phát hành chính thức tải bản Windows (.exe), Linux (x64) và macOS",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/npst6/khc-boot/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Windows 11 Media Creation Tool (Chính chủ Microsoft)",
                category: "Hệ điều hành Windows & Office",
                desc: "Tải trực tiếp công cụ tạo ISO / USB Windows 11 chính chủ",
                kind: DownloadKind::DirectUrl,
                url: "https://go.microsoft.com/fwlink/?linkid=2156295",
                out_filename: "MediaCreationTool_Win11.exe",
            },
            DownloadItem {
                name: "Windows 11 ISO (Trang tải chính chủ Microsoft)",
                category: "Hệ điều hành Windows & Office",
                desc: "Mở trang tải bộ cài Windows 11 64-bit trực tiếp từ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.microsoft.com/software-download/windows11",
                out_filename: "",
            },
            DownloadItem {
                name: "Windows 10 ISO (Trang tải chính chủ Microsoft)",
                category: "Hệ điều hành Windows & Office",
                desc: "Mở trang tải bộ cài Windows 10 trực tiếp từ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.microsoft.com/software-download/windows10",
                out_filename: "",
            },
            DownloadItem {
                name: "Microsoft Office Deployment Tool (Chính chủ MS)",
                category: "Hệ điều hành Windows & Office",
                desc: "Mở trang tải bộ cài Office chính chủ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.microsoft.com/en-us/download/details.aspx?id=49117",
                out_filename: "",
            },
            DownloadItem {
                name: "Ubuntu 24.04 LTS Desktop (Trang tải chính chủ)",
                category: "Hệ điều hành Linux",
                desc:
                    "Mở trang tải bản cài đặt Ubuntu 24.04 LTS 64-bit mới nhất (không bị lỗi 404)",
                kind: DownloadKind::OpenBrowser,
                url: "https://ubuntu.com/download/desktop",
                out_filename: "",
            },
            DownloadItem {
                name: "Fedora Workstation (Trang tải chính chủ)",
                category: "Hệ điều hành Linux",
                desc: "Mở trang tải ISO Fedora Workstation 64-bit chính chủ",
                kind: DownloadKind::OpenBrowser,
                url: "https://fedoraproject.org/workstation/download",
                out_filename: "",
            },
            DownloadItem {
                name: "Microsoft Safety Scanner (MSERT 64-bit — Quét Virus Offline)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Tải trực tiếp công cụ diệt virus chính chủ Microsoft (chạy độc lập, không cần cài đặt)",
                kind: DownloadKind::DirectUrl,
                url: "https://go.microsoft.com/fwlink/?LinkId=212732",
                out_filename: "msert_x64.exe",
            },
            DownloadItem {
                name: "Intel VMD / RST Storage Driver (Chính chủ Intel Gen 11–14+)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang tải driver Intel VMD/RST để bơm vào WinPE / sửa lỗi không nhận ổ NVMe",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.intel.com/content/www/us/en/download/720755/intel-rapid-storage-technology-driver-installation-software-with-intel-optane-memory-11th-up-to-13th-gen-platforms.html",
                out_filename: "",
            },
            DownloadItem {
                name: "VirtIO-Win Stable Drivers ISO (Server / KVM / Proxmox)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở link tải chính thức bộ driver ổ cứng & mạng VirtIO cho máy chủ ảo hóa",
                kind: DownloadKind::OpenBrowser,
                url: "https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/stable-virtio/virtio-win.iso",
                out_filename: "",
            },
            DownloadItem {
                name: "RustDesk Portable (Điều khiển từ xa Mã Nguồn Mở — Thay AnyDesk/UltraViewer)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang phát hành chính thức RustDesk (chạy được trong Windows & WinPE, 100% open-source)",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/rustdesk/rustdesk/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "AMD Chipset & NVMe/RAID Storage Drivers (Chính chủ AMD)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang tải driver AMD RAID/NVMe & Chipset chính thức cho dòng Ryzen/AM4/AM5",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.amd.com/en/support/download/drivers.html",
                out_filename: "",
            },
            DownloadItem {
                name: "Realtek PCIe/USB Ethernet & Wi-Fi Drivers (Chính chủ Realtek)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang tải driver mạng LAN 1G/2.5G/5G & Wi-Fi chính chủ Realtek cho WinPE",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.realtek.com/Download/Index?cate_id=194",
                out_filename: "",
            },
        ];

        Self {
            save_dir: default_dir,
            items,
            shared: Arc::new(Mutex::new(SharedDl {
                running: false,
                status: "Chọn hệ điều hành chính chủ cần tải về kho ISO / USB.".to_string(),
            })),
        }
    }
}

impl DownloaderState {
    pub fn is_running(&self) -> bool {
        self.shared.lock().map(|g| g.running).unwrap_or(false)
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn trigger_item(&self, idx: usize) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };

        if item.kind == DownloadKind::OpenBrowser {
            let msg = match open_target(item.url) {
                Ok(()) => format!("Đã mở trang tải chính chủ: {}", item.url),
                Err(e) => format!("Không mở được trình duyệt: {e}"),
            };
            lock_mut(&self.shared).status = msg;
            return;
        }

        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = format!("Đang tải {} về {}...", item.name, self.save_dir);
        }

        let save_dir = self.save_dir.clone();
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let dir = PathBuf::from(&save_dir);
            let msg = if let Err(e) = std::fs::create_dir_all(&dir) {
                format!("Không tạo được thư mục đích {save_dir}: {e}")
            } else {
                let out_file = dir.join(item.out_filename);
                let out_str = out_file.to_string_lossy().to_string();
                #[cfg(target_os = "windows")]
                let curl_bin = "curl.exe";
                #[cfg(not(target_os = "windows"))]
                let curl_bin = "curl";
                let mut c = silent_cmd(curl_bin);
                c.args([
                    "-fsSL",
                    "--connect-timeout",
                    "15",
                    "--max-time",
                    "300",
                    item.url,
                    "-o",
                    &out_str,
                ]);
                match crate::modules::platform::run_cmd_with_timeout(
                    c,
                    std::time::Duration::from_secs(310),
                ) {
                    Ok(o) if o.status.success() => {
                        let sig_note = verify_downloaded_authenticode(&out_file);
                        format!("Tải thành công: {}{sig_note}", out_file.display())
                    }
                    Ok(o) => {
                        let _ = std::fs::remove_file(&out_file);
                        format!("Tải thất bại (HTTP/curl lỗi {}): {}", o.status, item.name)
                    }
                    Err(e) => format!("Lỗi chạy {curl_bin}: {e}"),
                }
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg;
        });
    }
}

fn verify_downloaded_authenticode(path: &std::path::Path) -> String {
    #[cfg(target_os = "windows")]
    {
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
        {
            return String::new();
        }
        let escaped = crate::modules::platform::ps_escape_single_quoted(&path.to_string_lossy());
        let script = format!(
            "$s = Get-AuthenticodeSignature -LiteralPath '{escaped}'; Write-Output \"$($s.Status)|$($s.SignerCertificate.Subject)\""
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &script]);
        match crate::modules::platform::run_cmd_with_timeout(
            cmd,
            std::time::Duration::from_secs(15),
        ) {
            Ok(o) if o.status.success() => {
                let raw = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if raw.starts_with("Valid|") {
                    format!(" · Chữ ký số hợp lệ ({raw})")
                } else {
                    format!(" · CẢNH BÁO chữ ký số: {raw}")
                }
            }
            _ => " · Chưa xác minh được chữ ký số Authenticode".to_string(),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        String::new()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn downloader_has_official_os_items() {
        use crate::modules::platform::{
            clear_test_cmd_mock, lock_test_cmd_mock, make_mock_output, set_test_cmd_mock,
        };
        let _mock_lock = lock_test_cmd_mock();
        let tmp = std::env::temp_dir().join(format!("khc_dl_test_{}", std::process::id()));
        let d = DownloaderState {
            save_dir: tmp.to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert!(d.items.len() >= 5);
        // Find a DirectCurl item and exercise success + fail + error via mock
        if let Some(idx) = d
            .items
            .iter()
            .position(|i| i.kind == DownloadKind::DirectUrl)
        {
            set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
            d.trigger_item(idx);
            for _ in 0..50 {
                if !d.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d.status().contains("Tải thành công"));

            set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "404")));
            d.trigger_item(idx);
            for _ in 0..50 {
                if !d.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d.status().contains("thất bại"));

            set_test_cmd_mock(|_, _| Err("mock err".into()));
            d.trigger_item(idx);
            for _ in 0..50 {
                if !d.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d.status().contains("Lỗi chạy"));

            // Exercise re-entrancy guard (running=true) & create_dir_all Err (file-as-dir)
            lock_mut(&d.shared).running = true;
            d.trigger_item(idx);
            lock_mut(&d.shared).running = false;

            let blocker = tmp.join("file_not_dir");
            std::fs::write(&blocker, b"x").unwrap();
            let d_bad = DownloaderState {
                save_dir: blocker.to_string_lossy().into_owned(),
                ..Default::default()
            };
            d_bad.trigger_item(idx);
            for _ in 0..50 {
                if !d_bad.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d_bad.status().contains("Không tạo được"));
            clear_test_cmd_mock();
        }
        // Exercise out-of-bounds index + OpenBrowser item (both Ok and Err via mock)
        d.trigger_item(999);
        if let Some(b_idx) = d
            .items
            .iter()
            .position(|i| i.kind == DownloadKind::OpenBrowser)
        {
            set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
            d.trigger_item(b_idx);
            assert!(d.status().contains("Đã mở trang tải"));
            set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "no browser")));
            d.trigger_item(b_idx);
            assert!(d.status().contains("Không mở được"));
            clear_test_cmd_mock();
        }
        // Verify Authenticode helper branches (non-exe, Valid, NotSigned, Err)
        assert!(verify_downloaded_authenticode(std::path::Path::new("x.iso")).is_empty());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "Valid|CN=Microsoft Corporation", "")));
        let v_ok = verify_downloaded_authenticode(std::path::Path::new("msert_x64.exe"));
        #[cfg(target_os = "windows")]
        assert!(v_ok.contains("Chữ ký số hợp lệ"));
        #[cfg(not(target_os = "windows"))]
        assert!(v_ok.is_empty());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "NotSigned|", "")));
        let v_warn = verify_downloaded_authenticode(std::path::Path::new("msert_x64.exe"));
        #[cfg(target_os = "windows")]
        assert!(v_warn.contains("CẢNH BÁO"));
        #[cfg(not(target_os = "windows"))]
        assert!(v_warn.is_empty());
        set_test_cmd_mock(|_, _| Err("pwsh err".into()));
        let v_err = verify_downloaded_authenticode(std::path::Path::new("msert_x64.exe"));
        #[cfg(target_os = "windows")]
        assert!(v_err.contains("Chưa xác minh"));
        #[cfg(not(target_os = "windows"))]
        assert!(v_err.is_empty());
        clear_test_cmd_mock();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
