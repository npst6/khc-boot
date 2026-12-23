use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadKind {
    DirectUrl,
    OpenBrowser,
    GitHubLatestZip,
}

#[derive(Debug, Clone)]
pub struct DownloadItem {
    pub name: &'static str,
    pub category: &'static str,
    pub desc: &'static str,
    pub kind: DownloadKind,
    pub url_or_repo: &'static str,
    pub file_or_regex: &'static str,
}

#[derive(Debug, Clone)]
pub struct EssentialApp {
    pub name: &'static str,
    pub winget_id: &'static str,
    pub selected: bool,
}

struct SharedDl {
    running: bool,
    status: String,
}

pub struct DownloaderState {
    pub save_dir: String,
    pub items: Vec<DownloadItem>,
    pub essential_apps: Vec<EssentialApp>,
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
            // Windows & Office (official Microsoft channels)
            DownloadItem {
                name: "Windows 11 Media Creation Tool (Chính chủ MS)",
                category: "Windows & Office",
                desc: "Công cụ chính chủ Microsoft tạo ISO / USB Windows 11 mới nhất",
                kind: DownloadKind::DirectUrl,
                url_or_repo: "https://go.microsoft.com/fwlink/?linkid=2156295",
                file_or_regex: "MediaCreationTool_Win11.exe",
            },
            DownloadItem {
                name: "Windows 11 ISO (Trang tải chính chủ Microsoft)",
                category: "Windows & Office",
                desc: "Mở trang tải ISO Windows 11 64-bit trực tiếp từ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url_or_repo: "https://www.microsoft.com/software-download/windows11",
                file_or_regex: "",
            },
            DownloadItem {
                name: "Windows 10 ISO (Trang tải chính chủ Microsoft)",
                category: "Windows & Office",
                desc: "Mở trang tải ISO Windows 10 trực tiếp từ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url_or_repo: "https://www.microsoft.com/software-download/windows10",
                file_or_regex: "",
            },
            DownloadItem {
                name: "Office Deployment Tool (ODT chính chủ MS)",
                category: "Windows & Office",
                desc: "Mở trang tải Office 365 / LTSC 2024 chính chủ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url_or_repo: "https://www.microsoft.com/en-us/download/details.aspx?id=49117",
                file_or_regex: "",
            },
            // Linux ISOs
            DownloadItem {
                name: "Ubuntu 24.04 LTS Desktop (ISO 64-bit)",
                category: "Linux & Cứu hộ",
                desc: "Tải trực tiếp Ubuntu 24.04 LTS chính chủ (chạy Live hoặc cài máy)",
                kind: DownloadKind::DirectUrl,
                url_or_repo: "https://releases.ubuntu.com/24.04/ubuntu-24.04.2-desktop-amd64.iso",
                file_or_regex: "ubuntu-24.04-desktop-amd64.iso",
            },
            DownloadItem {
                name: "Ventoy Latest (Tạo USB Multi-Boot)",
                category: "Linux & Cứu hộ",
                desc: "Tải bản Ventoy Windows mới nhất từ GitHub Releases",
                kind: DownloadKind::GitHubLatestZip,
                url_or_repo: "ventoy/Ventoy",
                file_or_regex: "windows\\.zip$",
            },
            DownloadItem {
                name: "Rufus Portable Latest",
                category: "Linux & Cứu hộ",
                desc: "Tải bản Rufus Portable mới nhất từ GitHub Releases",
                kind: DownloadKind::GitHubLatestZip,
                url_or_repo: "pbatard/rufus",
                file_or_regex: "rufus-.*p\\.exe$",
            },
            DownloadItem {
                name: "RustDesk Portable Latest",
                category: "Linux & Cứu hộ",
                desc: "Tải bản RustDesk x86_64 mới nhất từ GitHub Releases",
                kind: DownloadKind::GitHubLatestZip,
                url_or_repo: "rustdesk/rustdesk",
                file_or_regex: "x86_64\\.exe$",
            },
        ];

        let essential_apps = vec![
            EssentialApp { name: "Google Chrome", winget_id: "Google.Chrome", selected: true },
            EssentialApp { name: "NanaZip (thay WinRAR)", winget_id: "M2Team.NanaZip", selected: true },
            EssentialApp { name: "VC++ Redistributable x64", winget_id: "Microsoft.VCRedist.2015+.x64", selected: true },
            EssentialApp { name: "LocalSend (AirDrop đa nền tảng)", winget_id: "LocalSend.LocalSend", selected: false },
            EssentialApp { name: "VLC Media Player", winget_id: "VideoLAN.VLC", selected: false },
            EssentialApp { name: "SumatraPDF (Đọc PDF siêu nhẹ)", winget_id: "SumatraPDF.SumatraPDF", selected: false },
            EssentialApp { name: "MisterDownloadManager (Rust)", winget_id: "AhmedNefzaoui.MisterDownloadManager", selected: false },
            EssentialApp { name: "Zed Editor (Rust)", winget_id: "ZedIndustries.Zed", selected: false },
        ];

        Self {
            save_dir: default_dir,
            items,
            essential_apps,
            shared: Arc::new(Mutex::new(SharedDl {
                running: false,
                status: "Chọn Hệ điều hành / Công cụ muốn tải hoặc tick các app cần cài 1 chạm sau cài Win.".to_string(),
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
                .args(["/c", "start", "", item.url_or_repo])
                .spawn();
            if let Ok(mut g) = self.shared.lock() {
                g.status = format!("Đã mở trang tải chính chủ: {}", item.url_or_repo);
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
            let msg = download_item_worker(&item, &save_dir);
            if let Ok(mut g) = shared.lock() {
                g.running = false;
                g.status = msg;
            }
        });
    }

    pub fn install_selected_apps_async(&self) {
        let ids: Vec<(&'static str, &'static str)> = self
            .essential_apps
            .iter()
            .filter(|a| a.selected)
            .map(|a| (a.name, a.winget_id))
            .collect();
        if ids.is_empty() {
            if let Ok(mut g) = self.shared.lock() {
                g.status = "Chưa chọn phần mềm nào để cài.".to_string();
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
            g.status = format!("Đang cài tự động {} phần mềm qua winget...", ids.len());
        }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let mut ok_list = Vec::new();
            let mut fail_list = Vec::new();
            for (name, id) in ids {
                if let Ok(mut g) = shared.lock() {
                    g.status = format!("Đang cài {name} ({id})...");
                }
                let status = Command::new("winget")
                    .args([
                        "install",
                        "--id",
                        id,
                        "-e",
                        "--silent",
                        "--accept-package-agreements",
                        "--accept-source-agreements",
                    ])
                    .status();
                match status {
                    Ok(s) if s.success() => ok_list.push(name),
                    _ => fail_list.push(name),
                }
            }
            if let Ok(mut g) = shared.lock() {
                g.running = false;
                g.status = format!(
                    "Cài 1 chạm xong! Thành công ({}): {} | Lỗi ({}): {}",
                    ok_list.len(),
                    if ok_list.is_empty() { "-".to_string() } else { ok_list.join(", ") },
                    fail_list.len(),
                    if fail_list.is_empty() { "0".to_string() } else { fail_list.join(", ") }
                );
            }
        });
    }
}

fn download_item_worker(item: &DownloadItem, save_dir: &str) -> String {
    let dir = PathBuf::from(save_dir);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return format!("Không tạo được thư mục đích {save_dir}: {e}");
    }

    match item.kind {
        DownloadKind::DirectUrl => {
            let out_file = dir.join(item.file_or_regex);
            let out_str = out_file.to_string_lossy().to_string();
            match Command::new("curl.exe")
                .args(["-sSL", item.url_or_repo, "-o", &out_str])
                .status()
            {
                Ok(s) if s.success() => format!("Tải thành công: {}", out_file.display()),
                Ok(s) => format!("Tải thất bại (mã thoát {}): {}", s, item.name),
                Err(e) => format!("Lỗi chạy curl.exe: {e}"),
            }
        }
        DownloadKind::GitHubLatestZip => {
            let script = format!(
                "$r=Invoke-RestMethod 'https://api.github.com/repos/{}/releases/latest'; $a=$r.assets | Where-Object {{ $_.name -match '{}' }} | Select-Object -First 1; if(-not $a){{ throw 'Khong tim thay tep phu hop' }}; $out=Join-Path '{}' $a.name; curl.exe -sSL $a.browser_download_url -o $out; Write-Output ('Da tai xong: ' + $out)",
                item.url_or_repo,
                item.file_or_regex,
                save_dir.replace('\'', "''")
            );
            match Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()
            {
                Ok(o) if o.status.success() => {
                    String::from_utf8_lossy(&o.stdout).trim().to_string()
                }
                Ok(o) => format!(
                    "Lỗi tải {}: {}",
                    item.name,
                    String::from_utf8_lossy(&o.stderr).trim()
                ),
                Err(e) => format!("Lỗi PowerShell: {e}"),
            }
        }
        DownloadKind::OpenBrowser => "Đã mở trình duyệt.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloader_has_os_and_essential_apps() {
        let d = DownloaderState::default();
        assert!(d.items.len() >= 6);
        assert!(d.essential_apps.len() >= 6);
    }
}
