use crate::modules::platform::{make_executable, silent_cmd};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

const RELEASE_API: &str = "https://api.github.com/repos/npst6/techkit-pro/releases/latest";

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    assets: Vec<GhAsset>,
}

struct SharedUpdater {
    busy: bool,
    status: String,
}

pub struct SelfUpdater {
    shared: Arc<Mutex<SharedUpdater>>,
}

impl Default for SelfUpdater {
    fn default() -> Self {
        Self {
            shared: Arc::new(Mutex::new(SharedUpdater {
                busy: false,
                status: String::new(),
            })),
        }
    }
}

impl SelfUpdater {
    pub fn is_busy(&self) -> bool {
        self.shared.lock().map(|g| g.busy).unwrap_or(false)
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn check_and_download_async(&self) {
        {
            let Ok(mut g) = self.shared.lock() else { return };
            if g.busy {
                return;
            }
            g.busy = true;
            g.status = "Đang kiểm tra bản mới từ GitHub (npst6/techkit-pro)...".to_string();
        }
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let msg = run_self_update();
            if let Ok(mut g) = shared.lock() {
                g.busy = false;
                g.status = msg;
            }
        });
    }
}

pub fn select_asset_suffix() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows-x64.exe"
    } else if cfg!(target_os = "macos") {
        "macos-arm64"
    } else {
        "linux-x64"
    }
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.trim_start_matches('v')
            .split('.')
            .filter_map(|p| p.parse::<u32>().ok())
            .collect()
    };
    parse(latest_tag) > parse(current)
}

fn run_self_update() -> String {
    let curl = if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    };
    let out = match silent_cmd(curl)
        .args(["-fsSL", "-H", "User-Agent: TechKitPro", RELEASE_API])
        .output()
    {
        Ok(o) if o.status.success() => o.stdout,
        Ok(o) => {
            return format!(
                "Không kết nối được GitHub ({}): kiểm tra mạng.",
                o.status
            );
        }
        Err(e) => return format!("Lỗi chạy {curl}: {e}"),
    };

    let rel: GhRelease = match serde_json::from_slice(&out) {
        Ok(r) => r,
        Err(e) => return format!("Lỗi đọc thông tin bản phát hành: {e}"),
    };

    let current = env!("CARGO_PKG_VERSION");
    if !is_newer_version(current, &rel.tag_name) {
        return format!("Bạn đang dùng bản mới nhất (v{current})!");
    }

    let suffix = select_asset_suffix();
    let Some(asset) = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with(suffix) || (cfg!(target_os = "windows") && a.name.ends_with(".exe")))
    else {
        return format!("Bản {} chưa có tệp cài cho hệ điều hành này.", rel.tag_name);
    };

    let dest_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::env::temp_dir());
    let mut out_path = dest_dir.join(&asset.name);
    // Fallback to temp/home if current_exe directory is read-only (e.g. Program Files)
    if std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&out_path)
        .is_err()
    {
        out_path = std::env::temp_dir().join(&asset.name);
    }

    match silent_cmd(curl)
        .args([
            "-fsSL",
            "-H",
            "User-Agent: TechKitPro",
            &asset.browser_download_url,
            "-o",
            &out_path.to_string_lossy(),
        ])
        .status()
    {
        Ok(s) if s.success() => {
            make_executable(&out_path);
            format!(
                "Đã tải xong bản mới {} -> {} (mở tệp mới để dùng ngay!)",
                rel.tag_name,
                out_path.display()
            )
        }
        Ok(s) => format!("Tải {} thất bại (mã thoát {}).", rel.tag_name, s),
        Err(e) => format!("Lỗi tải bản mới: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_v_prefix() {
        assert!(is_newer_version("1.3.1", "v1.4.0"));
        assert!(is_newer_version("1.3.1", "v2.0.0"));
        assert!(!is_newer_version("1.4.0", "v1.4.0"));
        assert!(!is_newer_version("1.4.0", "v1.3.9"));
    }
}
