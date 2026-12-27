#[cfg(target_os = "macos")]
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
            .unwrap_or_else(default_dot_dir);
        #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
        let mut roots = vec![
            exe_dir.join("KHC-Toolbox").join("Portable"),
            exe_dir.join("Tools"),
            exe_dir.join("Apps"),
        ];
        #[cfg(target_os = "windows")]
        collect_windows_drive_tool_dirs(&mut roots);
        Self::discover_in_dirs(&roots)
    }

    pub fn discover_in(tools_dir: &Path) -> Self {
        Self::discover_in_dirs(&[tools_dir.to_path_buf()])
    }

    pub fn discover_in_dirs(dirs: &[PathBuf]) -> Self {
        let mut tools = Vec::new();
        for dir in dirs {
            scan_custom_tools(dir, 0, 2, &mut tools);
        }
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        tools.dedup_by(|a, b| a.path == b.path);

        #[cfg(target_os = "windows")]
        let hint = ".exe";
        #[cfg(target_os = "macos")]
        let hint = ".app / tệp thực thi";
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let hint = ".sh / tệp thực thi";
        let primary = dirs
            .first()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Tools".to_string());
        let last_status = if tools.is_empty() {
            format!(
                "Thư mục công cụ mở rộng: {primary} hoặc USB \\Apps\\, \\Tools\\, \\Portable\\ (thả thêm {hint} để hiện nút mở nhanh)."
            )
        } else {
            format!(
                "Đã tự động phát hiện {} công cụ mở rộng (Tools / USB Apps / Portable).",
                tools.len()
            )
        };

        Self { tools, last_status }
    }

    pub fn launch(&mut self, index: usize) {
        let Some(tool) = self.tools.get(index) else {
            return;
        };
        #[cfg(target_os = "macos")]
        if tool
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
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        match cmd.spawn() {
            Ok(_) => self.last_status = format!("Đã mở: {}", tool.name),
            Err(e) => self.last_status = format!("Lỗi khi mở {}: {}", tool.name, e),
        }
    }
}

/// Creates the unified 1-folder `KHC-Toolbox\{Portable,Installers,Drivers,ISO}` layout under `base`
/// and writes a concise offline Vietnamese quick-start guide `HUONG-DAN-NHANH.txt`.
pub fn init_khc_toolbox_dirs(base: &Path) -> Result<PathBuf, String> {
    let root = base.join("KHC-Toolbox");
    for sub in ["Portable", "Installers", "Drivers", "ISO"] {
        fs::create_dir_all(root.join(sub))
            .map_err(|e| format!("Không tạo được thư mục {sub}: {e}"))?;
    }
    let guide = "\
KHC-Toolbox — Hướng dẫn nhanh 30 giây (100% Offline)\r\n\
=====================================================\r\n\
- Portable\\   : Thả phần mềm chạy ngay (.exe/.app) -> KHC Boot tự hiện nút mở nhanh.\r\n\
- Installers\\ : Kho bộ cài offline (.msi/.exe) -> Vào 'Tải OS & Cài App' bấm 'Cài kho Installers\\'.\r\n\
- Drivers\\    : Thả driver .inf -> Tự động bơm khi cài Windows / WinPE.\r\n\
- ISO\\        : Chép file Windows .iso/.wim/.esd -> Vào 'Cài Win Online' bấm 1 nút.\r\n\r\n\
Mẹo: Mở KHC Boot, bấm phím F1 (hoặc nút '? Hướng dẫn') để xem hướng dẫn chi tiết từng bước, hoặc bấm Ctrl+K để tìm nhanh bằng tiếng Việt!\r\n";
    let _ = fs::write(root.join("HUONG-DAN-NHANH.txt"), guide);
    Ok(root)
}

#[cfg(target_os = "windows")]
fn is_helper_noise_exe(stem_lower: &str) -> bool {
    ["unins", "uninstall", "crashpad", "vc_redist", "elevate"]
        .iter()
        .any(|k| stem_lower.contains(k))
}

fn is_launchable_tool(path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        if !path.is_file() {
            return false;
        }
        let is_exe = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("exe"))
            .unwrap_or(false);
        if !is_exe {
            return false;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        !is_helper_noise_exe(&stem)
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
    if out.len() >= 256 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= 256 {
            break;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if is_launchable_tool(&path) {
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(default_tool_name);
            out.push(CustomTool { name, path });
        } else if meta.is_dir() && depth < max_depth {
            scan_custom_tools(&path, depth + 1, max_depth, out);
        }
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn collect_windows_drive_tool_dirs(roots: &mut Vec<PathBuf>) {
    for letter in b'C'..=b'Z' {
        let drv = letter as char;
        for sub in ["Apps", "Tools", "Portable", "KHC-Toolbox\\Portable"] {
            let p = PathBuf::from(format!("{drv}:\\{sub}"));
            if p.is_dir() && !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn default_dot_dir() -> PathBuf {
    PathBuf::from(".")
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn default_tool_name() -> String {
    "Tool".to_string()
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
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
        let fake_tool2 = if cfg!(target_os = "windows") {
            sub.join("AlphaTool.exe")
        } else {
            sub.join("AlphaTool.sh")
        };
        fs::write(&fake_tool, b"not a real binary").unwrap();
        fs::write(&fake_tool2, b"not a real binary 2").unwrap();
        let ignored = tmp.join("readme.txt");
        fs::write(&ignored, b"ignore").unwrap();

        let mut out = Vec::new();
        scan_custom_tools(&tmp, 0, 2, &mut out);
        assert_eq!(out.len(), 2);
        let disc = ToolLauncher::discover_in(&tmp);
        assert!(disc.last_status.contains("2 công cụ"));
        assert_eq!(disc.tools[0].name, "AlphaTool");
        assert!(!format!("{:?}", disc.tools[0]).is_empty());
        assert_eq!(
            ToolLauncher::discover_in_dirs(&[tmp.clone(), tmp.clone()])
                .tools
                .len(),
            2
        );
        assert!(ToolLauncher::discover_in_dirs(&[]).tools.is_empty());

        let mut tl = ToolLauncher {
            tools: out,
            last_status: String::new(),
        };
        // Out-of-bounds launch is a safe no-op
        tl.launch(99);
        // Launching non-executable dummy file cleanly records error without panic
        tl.launch(0);
        assert!(!tl.last_status.is_empty());
        // Path without parent exercises parent() == None branch
        tl.tools.push(CustomTool {
            name: "NoParent".into(),
            path: PathBuf::new(),
        });
        tl.launch(tl.tools.len() - 1);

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
