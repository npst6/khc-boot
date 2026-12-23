use std::path::PathBuf;
use std::process::Command;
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
        let default_dir = if PathBuf::from("D:\\04_Cai-Dat\\01_OS-ISO").exists() {
            "D:\\04_Cai-Dat\\01_OS-ISO".to_string()
        } else {
            std::env::temp_dir().to_string_lossy().to_string()
        };

        let items = vec![
            DownloadItem {
                name: "KHC TechKit – Tải bản đa nền tảng (Windows / Linux / macOS)",
                category: "Bộ công cụ KHC TechKit (Đa nền tảng)",
                desc: "Mở trang phát hành chính thức tải bản Windows (.exe), Linux (x64) và macOS",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/KH-Company/khc-techkit/releases/latest",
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
                name: "Ubuntu 24.04 LTS Desktop (ISO 64-bit)",
                category: "Hệ điều hành Linux",
                desc: "Tải trực tiếp bản cài đặt Ubuntu 24.04 LTS chính chủ",
                kind: DownloadKind::DirectUrl,
                url: "https://releases.ubuntu.com/24.04/ubuntu-24.04.2-desktop-amd64.iso",
                out_filename: "ubuntu-24.04-desktop-amd64.iso",
            },
            DownloadItem {
                name: "Fedora Workstation (Trang tải chính chủ)",
                category: "Hệ điều hành Linux",
                desc: "Mở trang tải ISO Fedora Workstation 64-bit chính chủ",
                kind: DownloadKind::OpenBrowser,
                url: "https://fedoraproject.org/workstation/download",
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
            #[cfg(target_os = "windows")]
            let _ = Command::new("cmd")
                .args(["/c", "start", "", item.url])
                .spawn();
            #[cfg(target_os = "macos")]
            let _ = Command::new("open").arg(item.url).spawn();
            #[cfg(target_os = "linux")]
            let _ = Command::new("xdg-open").arg(item.url).spawn();
            if let Ok(mut g) = self.shared.lock() {
                g.status = format!("Đã mở trang tải chính chủ: {}", item.url);
            }
            return;
        }

        {
            let Ok(mut g) = self.shared.lock() else {
                return;
            };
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
                let curl_bin = if cfg!(target_os = "windows") {
                    "curl.exe"
                } else {
                    "curl"
                };
                match Command::new(curl_bin)
                    .args(["-sSL", item.url, "-o", &out_str])
                    .status()
                {
                    Ok(s) if s.success() => format!("Tải thành công: {}", out_file.display()),
                    Ok(s) => format!("Tải thất bại (mã thoát {}): {}", s, item.name),
                    Err(e) => format!("Lỗi chạy {curl_bin}: {e}"),
                }
            };
            if let Ok(mut g) = shared.lock() {
                g.running = false;
                g.status = msg;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloader_has_official_os_items() {
        let d = DownloaderState::default();
        assert!(d.items.len() >= 5);
    }
}
