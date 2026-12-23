use std::process::Command;

pub struct RescueState {
    pub backup_dest: String,
    pub last_output: String,
}

impl Default for RescueState {
    fn default() -> Self {
        Self {
            backup_dest: "D:\\KHC-Customer-Backup".to_string(),
            last_output: "San sang thuc hien cac tac vu cuu ho Windows.".to_string(),
        }
    }
}

impl RescueState {
    pub fn open_tool(&mut self, program: &str, args: &[&str]) {
        match Command::new(program).args(args).spawn() {
            Ok(_) => self.last_output = format!("Da mo: {} {}", program, args.join(" ")),
            Err(e) => self.last_output = format!("Khong mo duoc {}: {}", program, e),
        }
    }

    pub fn backup_user_profile(&mut self) {
        #[cfg(target_os = "windows")]
        {
            let dest = self.backup_dest.trim();
            if dest.is_empty() {
                self.last_output = "Chua nhap thu muc dich sao luu!".to_string();
                return;
            }
            let cmd = format!(
                "$u=$env:USERPROFILE; foreach($f in @('Desktop','Documents','Downloads')){{ $s=Join-Path $u $f; if(Test-Path $s){{ robocopy $s (Join-Path '{}' $f) /E /R:1 /W:1 /MT:8 /NFL /NDL /NJH /NJS | Out-Null }} }}; Write-Output 'Sao luu Desktop/Documents/Downloads HOAN TAT!'",
                dest.replace('\'', "''")
            );
            match Command::new("powershell")
                .args(["-NoProfile", "-Command", &cmd])
                .output()
            {
                Ok(out) => {
                    self.last_output = String::from_utf8_lossy(&out.stdout).trim().to_string();
                }
                Err(e) => self.last_output = format!("Loi sao luu: {e}"),
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.last_output = "Sao luu ho so nguoi dung chi ho tro tren Windows.".to_string();
        }
    }
}
