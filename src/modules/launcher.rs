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

        let last_status = if tools.is_empty() {
            format!(
                "Thư mục công cụ mở rộng: {} (thả thêm tệp .exe của KHC vào đây để hiện nút mở nhanh).",
                tools_dir.display()
            )
        } else {
            format!("Đã tìm thấy {} công cụ mở rộng trong thư mục Tools.", tools.len())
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

fn scan_custom_tools(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<CustomTool>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < max_depth {
            scan_custom_tools(&path, depth + 1, max_depth, out);
        } else if path.is_file() {
            let is_exe = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("exe"))
                .unwrap_or(false);
            if is_exe {
                let name = path
                    .file_stem()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Tool".to_string());
                out.push(CustomTool { name, path });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_handles_missing_tools_dir_gracefully() {
        let mut out = Vec::new();
        scan_custom_tools(Path::new("Z:\\khc_missing_tools_999"), 0, 1, &mut out);
        assert!(out.is_empty());
    }
}
