use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

struct SharedRescue {
    running: bool,
    last_output: String,
}

pub struct RescueState {
    pub backup_dest: String,
    shared: Arc<Mutex<SharedRescue>>,
}

impl Default for RescueState {
    fn default() -> Self {
        Self {
            backup_dest: "D:\\KHC-Customer-Backup".to_string(),
            shared: Arc::new(Mutex::new(SharedRescue {
                running: false,
                last_output: "Sẵn sàng thực hiện các tác vụ cứu hộ Windows.".to_string(),
            })),
        }
    }
}

impl RescueState {
    pub fn is_running(&self) -> bool {
        self.shared.lock().map(|g| g.running).unwrap_or(false)
    }

    pub fn last_output(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.last_output.clone())
            .unwrap_or_default()
    }

    pub fn open_tool(&self, program: &str, args: &[&str]) {
        let msg = match Command::new(program).args(args).spawn() {
            Ok(_) => format!("Đã mở: {} {}", program, args.join(" ")),
            Err(e) => format!("Không mở được {}: {}", program, e),
        };
        if let Ok(mut g) = self.shared.lock() {
            g.last_output = msg;
        }
    }

    pub fn start_backup_async(&self) {
        let dest = self.backup_dest.trim().to_string();
        if dest.is_empty() {
            if let Ok(mut g) = self.shared.lock() {
                g.last_output = "Chưa nhập thư mục đích sao lưu!".to_string();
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
            g.last_output = format!("Đang sao lưu Desktop/Documents/Downloads -> {dest}...");
        }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let result_msg = run_windows_profile_backup(&dest);
            if let Ok(mut g) = shared.lock() {
                g.running = false;
                g.last_output = result_msg;
            }
        });
    }
}

fn run_windows_profile_backup(dest: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let cmd = format!(
            "$u=$env:USERPROFILE; foreach($f in @('Desktop','Documents','Downloads')){{ $s=Join-Path $u $f; if(Test-Path $s){{ robocopy $s (Join-Path '{}' $f) /E /R:1 /W:1 /MT:8 /NFL /NDL /NJH /NJS | Out-Null }} }}; Write-Output 'Sao lưu Desktop/Documents/Downloads HOÀN TẤT!'",
            dest.replace('\'', "''")
        );
        match Command::new("powershell")
            .args(["-NoProfile", "-Command", &cmd])
            .output()
        {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi sao lưu: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = dest;
        "Sao lưu hồ sơ người dùng chỉ hỗ trợ trên Windows.".to_string()
    }
}
