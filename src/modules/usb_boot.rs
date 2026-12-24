use crate::modules::platform::{copy_large_file, silent_cmd};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone)]
pub struct UsbDriveInfo {
    pub letter: String,
    pub label: String,
    pub fs: String,
    pub free_gb: f64,
    pub total_gb: f64,
    pub is_boot_usb: bool,
}

#[derive(Debug, Clone)]
pub struct IsoFileEntry {
    pub name: String,
    pub full_path: PathBuf,
    pub size_gb: f64,
}

struct SharedUsb {
    running: bool,
    status: String,
}

pub struct UsbBootState {
    pub iso_repo_dir: String,
    pub usb_drives: Vec<UsbDriveInfo>,
    pub selected_usb_idx: usize,
    pub repo_isos: Vec<IsoFileEntry>,
    pub usb_isos: Vec<IsoFileEntry>,
    shared: Arc<Mutex<SharedUsb>>,
}

impl Default for UsbBootState {
    fn default() -> Self {
        let iso_repo_dir = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string());
        Self {
            iso_repo_dir,
            usb_drives: Vec::new(),
            selected_usb_idx: 0,
            repo_isos: Vec::new(),
            usb_isos: Vec::new(),
            shared: Arc::new(Mutex::new(SharedUsb {
                running: false,
                status: "Bấm 'Quét lại USB & ISO' để nhận diện ổ USB (không chặn khởi động app)."
                    .to_string(),
            })),
        }
    }
}

impl UsbBootState {
    pub fn is_running(&self) -> bool {
        self.shared.lock().map(|g| g.running).unwrap_or(false)
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn refresh_all(&mut self) {
        self.usb_drives = detect_removable_drives();
        if self.selected_usb_idx >= self.usb_drives.len() {
            self.selected_usb_idx = 0;
        }
        self.repo_isos = scan_isos(&self.iso_repo_dir, 2);
        self.refresh_usb_isos();
    }

    pub fn refresh_usb_isos(&mut self) {
        if let Some(usb) = self.usb_drives.get(self.selected_usb_idx) {
            let root = format!("{}\\", usb.letter);
            self.usb_isos = scan_isos(&root, 1);
        } else {
            self.usb_isos.clear();
        }
    }

    pub fn copy_iso_to_usb_async(&self, iso_idx: usize) {
        let Some(usb) = self.usb_drives.get(self.selected_usb_idx).cloned() else {
            if let Ok(mut g) = self.shared.lock() {
                g.status = "Chưa phát hiện ổ USB nào đang cắm!".to_string();
            }
            return;
        };
        let Some(iso) = self.repo_isos.get(iso_idx).cloned() else {
            return;
        };
        if usb.fs.eq_ignore_ascii_case("FAT32") && iso.size_gb >= 4.0 {
            if let Ok(mut g) = self.shared.lock() {
                g.status = format!(
                    "CHẶN AN TOÀN: USB {} định dạng FAT32 không thể chứa tệp >= 4 GB ({} = {:.2} GB)! Hãy chuyển USB sang exFAT/NTFS.",
                    usb.letter, iso.name, iso.size_gb
                );
            }
            return;
        }
        if usb.free_gb < iso.size_gb + 0.2 {
            if let Ok(mut g) = self.shared.lock() {
                g.status = format!(
                    "USB {} không đủ chỗ trống ({:.2} GB < {:.2} GB của {})!",
                    usb.letter, usb.free_gb, iso.size_gb, iso.name
                );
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
            g.status = format!(
                "Đang chép {} ({:.2} GB) vào USB {} ({}) bằng robocopy /J...",
                iso.name, iso.size_gb, usb.letter, usb.label
            );
        }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let dst_dir = if cfg!(target_os = "windows") {
                PathBuf::from(format!("{}\\", usb.letter))
            } else {
                PathBuf::from(&usb.letter)
            };
            let msg = match copy_large_file(&iso.full_path, &dst_dir) {
                Ok(_) => format!(
                    "Đã chép xong {} vào USB {}! Bấm Quét lại để cập nhật.",
                    iso.name, usb.letter
                ),
                Err(e) => format!("Lỗi chép {}: {e}", iso.name),
            };
            if let Ok(mut g) = shared.lock() {
                g.running = false;
                g.status = msg;
            }
        });
    }

    pub fn delete_usb_iso(&mut self, usb_iso_idx: usize) {
        let Some(iso) = self.usb_isos.get(usb_iso_idx).cloned() else {
            return;
        };
        match fs::remove_file(&iso.full_path) {
            Ok(_) => {
                if let Ok(mut g) = self.shared.lock() {
                    g.status = format!("Đã xóa {} khỏi USB.", iso.name);
                }
                self.refresh_all();
            }
            Err(e) => {
                if let Ok(mut g) = self.shared.lock() {
                    g.status = format!("Không xóa được {}: {e}", iso.name);
                }
            }
        }
    }
}

fn scan_isos(root: &str, max_depth: usize) -> Vec<IsoFileEntry> {
    let mut out = Vec::new();
    collect_isos_rec(Path::new(root), 0, max_depth, &mut out);
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn collect_isos_rec(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<IsoFileEntry>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < max_depth {
            collect_isos_rec(&path, depth + 1, max_depth, out);
        } else if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "iso" || ext == "wim" {
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                out.push(IsoFileEntry {
                    name,
                    full_path: path,
                    size_gb: (len as f64) / (1024.0 * 1024.0 * 1024.0),
                });
            }
        }
    }
}

fn detect_removable_drives() -> Vec<UsbDriveInfo> {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Get-Volume | Where-Object { $_.DriveLetter -and ($_.DriveType -eq 'Removable' -or $_.FileSystemLabel -match 'BOOT|WINPE') } | ForEach-Object {
  $l = $_.DriveLetter
  $f = [math]::Round($_.SizeRemaining/1GB, 2)
  $t = [math]::Round($_.Size/1GB, 2)
  $v = if ($_.FileSystemLabel -match 'BOOT|WINPE') { '1' } else { '0' }
  "$l`:|$($_.FileSystemLabel)|$($_.FileSystem)|$f|$t|$v"
}
"#;
        let Ok(out) = silent_cmd("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let p: Vec<&str> = line.trim().split('|').collect();
                if p.len() < 6 {
                    return None;
                }
                Some(UsbDriveInfo {
                    letter: p[0].to_string(),
                    label: p[1].to_string(),
                    fs: p[2].to_string(),
                    free_gb: p[3].parse().unwrap_or(0.0),
                    total_gb: p[4].parse().unwrap_or(0.0),
                    is_boot_usb: p[5] == "1",
                })
            })
            .collect()
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(rd) = fs::read_dir("/Volumes") else {
            return Vec::new();
        };
        rd.flatten()
            .filter_map(|e| {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if !p.is_dir() || name == "Macintosh HD" {
                    return None;
                }
                Some(UsbDriveInfo {
                    letter: p.to_string_lossy().to_string(),
                    label: name,
                    fs: "Volume".to_string(),
                    free_gb: 0.0,
                    total_gb: 0.0,
                    is_boot_usb: false,
                })
            })
            .collect()
    }
    #[cfg(target_os = "linux")]
    {
        let mut out = Vec::new();
        for base in ["/media", "/mnt", "/run/media"] {
            if let Ok(rd) = fs::read_dir(base) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        out.push(UsbDriveInfo {
                            letter: p.to_string_lossy().to_string(),
                            label: e.file_name().to_string_lossy().to_string(),
                            fs: "Mount".to_string(),
                            free_gb: 0.0,
                            total_gb: 0.0,
                            is_boot_usb: false,
                        });
                    }
                }
            }
        }
        out
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_isos_handles_missing_dir_gracefully() {
        let res = scan_isos("Z:\\khc_nonexistent_dir_12345", 1);
        assert!(res.is_empty());
    }
}
