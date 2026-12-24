#[cfg(not(target_os = "windows"))]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Creates a Command that NEVER flashes a black console window on Windows GUI builds.
pub fn silent_cmd(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Cross-platform open URL or local file/directory in the OS default handler.
pub fn open_target(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let res = Command::new("cmd")
        .args(["/c", "start", "", target])
        .spawn();
    #[cfg(target_os = "macos")]
    let res = Command::new("open").arg(target).spawn();
    #[cfg(target_os = "linux")]
    let res = Command::new("xdg-open").arg(target).spawn();

    res.map(|_| ()).map_err(|e| e.to_string())
}

/// Cross-platform check for Administrator (Windows) or root (Linux / macOS).
pub fn is_elevated() -> bool {
    #[cfg(target_os = "windows")]
    {
        silent_cmd("net")
            .args(["session"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        silent_cmd("id")
            .arg("-u")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
            .unwrap_or(false)
    }
}

/// Cross-platform offline WAV playback with automatic temp-file cleanup on background thread.
pub fn play_wav_async(wav_path: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let p_str = wav_path.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$p=New-Object System.Media.SoundPlayer '{p_str}'; $p.PlaySync(); Remove-Item -LiteralPath '{p_str}' -Force -ErrorAction SilentlyContinue"
        );
        silent_cmd("powershell")
            .args(["-NoProfile", "-Command", &script])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::thread::spawn(move || {
            let _ = silent_cmd("afplay").arg(&wav_path).status();
            let _ = fs::remove_file(&wav_path);
        });
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        std::thread::spawn(move || {
            let ok = silent_cmd("paplay")
                .arg(&wav_path)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                let _ = silent_cmd("aplay").arg(&wav_path).status();
            }
            let _ = fs::remove_file(&wav_path);
        });
        Ok(())
    }
}

/// Cross-platform fast large-file copy (robocopy /J on Windows, std::fs::copy on Linux/macOS).
pub fn copy_large_file(src: &Path, dst_dir: &Path) -> Result<PathBuf, String> {
    let fname = src
        .file_name()
        .ok_or_else(|| "Đường dẫn tệp nguồn không hợp lệ".to_string())?;
    let dst_file = dst_dir.join(fname);

    #[cfg(target_os = "windows")]
    {
        let src_dir = src
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let dst_str = dst_dir.to_string_lossy().to_string();
        let name_str = fname.to_string_lossy().to_string();
        let st = silent_cmd("robocopy")
            .args([&src_dir, &dst_str, &name_str, "/J", "/NP", "/R:1", "/W:1"])
            .status()
            .map_err(|e| format!("Lỗi chạy robocopy: {e}"))?;
        if st.code().unwrap_or(99) < 8 {
            return Ok(dst_file);
        }
        return Err(format!("robocopy lỗi (mã {:?})", st.code()));
    }

    #[cfg(not(target_os = "windows"))]
    {
        fs::copy(src, &dst_file).map_err(|e| e.to_string())?;
        Ok(dst_file)
    }
}

/// Cross-platform reboot / shutdown command.
pub fn system_power(reboot: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let res = silent_cmd("shutdown")
        .args([if reboot { "/r" } else { "/s" }, "/t", "3"])
        .spawn();
    #[cfg(target_os = "macos")]
    let res = silent_cmd("osascript")
        .args([
            "-e",
            if reboot {
                "tell app \"System Events\" to restart"
            } else {
                "tell app \"System Events\" to shut down"
            },
        ])
        .spawn();
    #[cfg(target_os = "linux")]
    let res = silent_cmd("systemctl")
        .arg(if reboot { "reboot" } else { "poweroff" })
        .spawn();

    res.map(|_| ()).map_err(|e| e.to_string())
}

/// Marks a downloaded binary as executable on Unix platforms (no-op on Windows).
pub fn make_executable(_path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(_path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(_path, perms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_cmd_builds_valid_command() {
        let cmd = silent_cmd("echo");
        assert_eq!(cmd.get_program(), "echo");
    }
}
