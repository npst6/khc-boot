use crate::modules::platform::open_target;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct CustomTool {
    pub name: String,
    pub path: PathBuf,
}

pub struct ToolLauncher {
    pub tools: Vec<CustomTool>,
    pub last_status: String,
}

impl ToolLauncher {
    pub fn discover() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let tools_dir = exe_dir.join("Tools");

        let mut tools = Vec::new();
        scan_custom_tools(&tools_dir, 0, 2, &mut tools);
        tools.sort_by(|a, b| a.name.cmp(&b.name));

        let hint = if cfg!(target_os = "windows") {
            ".exe"
        } else if cfg!(target_os = "macos") {
            ".app / tệp thực thi"
        } else {
            ".sh / tệp thực thi"
        };
        let last_status = if tools.is_empty() {
            format!(
                "Thư mục công cụ mở rộng: {} (thả thêm {hint} vào đây để hiện nút mở nhanh).",
                tools_dir.display()
            )
        } else {
            format!(
                "Đã tìm thấy {} công cụ mở rộng trong thư mục Tools.",
                tools.len()
            )
        };

        Self {
            tools,
            last_status,
        }
    }

    pub fn launch(&mut self, index: usize) {
        let Some(tool) = self.tools.get(index) else {
            return;
        };
        if cfg!(target_os = "macos")
            && tool
                .path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("app"))
                .unwrap_or(false)
        {
            match open_target(&tool.path.to_string_lossy()) {
                Ok(()) => self.last_status = format!("Đã mở: {}", tool.name),
                Err(e) => self.last_status = format!("Lỗi khi mở {}: {}", tool.name, e),
            }
            return;
        }
        let mut cmd = Command::new(&tool.path);
        if let Some(dir) = tool.path.parent() {
            cmd.current_dir(dir);
        }
        match cmd.spawn() {
            Ok(_) => self.last_status = format!("Đã mở: {}", tool.name),
            Err(e) => self.last_status = format!("Lỗi khi mở {}: {}", tool.name, e),
        }
    }
}

fn is_launchable_tool(path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("exe"))
                .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.is_dir()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("app"))
                .unwrap_or(false)
        {
            return true;
        }
        if !path.is_file() {
            return false;
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("sh"))
            .unwrap_or(false)
        {
            return true;
        }
        fs::metadata(path)
            .map(|m| (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
}

fn scan_custom_tools(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<CustomTool>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if is_launchable_tool(&path) {
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Tool".to_string());
            out.push(CustomTool { name, path });
        } else if path.is_dir() && depth < max_depth {
            scan_custom_tools(&path, depth + 1, max_depth, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_handles_missing_tools_dir_gracefully() {
        let mut out = Vec::new();
        scan_custom_tools(Path::new("Z:\\khc_boot_missing_tools_999"), 0, 1, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn launcher_discovers_nested_tools_and_handles_invalid_launch() {
        let tmp = std::env::temp_dir().join(format!("khc_launch_test_{}", std::process::id()));
        let sub = tmp.join("sub");
        let _ = fs::create_dir_all(&sub);
        let fake_tool = if cfg!(target_os = "windows") {
            sub.join("DummyTool.exe")
        } else {
            sub.join("DummyTool.sh")
        };
        fs::write(&fake_tool, b"not a real binary").unwrap();
        let ignored = tmp.join("readme.txt");
        fs::write(&ignored, b"ignore").unwrap();

        let mut out = Vec::new();
        scan_custom_tools(&tmp, 0, 2, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "DummyTool");

        let mut tl = ToolLauncher {
            tools: out,
            last_status: String::new(),
        };
        // Out-of-bounds launch is a safe no-op
        tl.launch(99);
        // Launching non-executable dummy file cleanly records error without panic
        tl.launch(0);
        assert!(!tl.last_status.is_empty());

        // Also test successful launch of a harmless system binary
        #[cfg(target_os = "windows")]
        {
            tl.tools.push(CustomTool {
                name: "WhoAmI".into(),
                path: PathBuf::from("C:\\Windows\\System32\\whoami.exe"),
            });
            tl.launch(tl.tools.len() - 1);
            assert!(tl.last_status.contains("WhoAmI"));
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
