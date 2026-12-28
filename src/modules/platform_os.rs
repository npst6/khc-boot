#[cfg(test)]
use super::platform::mock_store;
#[cfg(all(not(target_os = "windows"), not(test)))]
use super::platform::run_cmd_with_timeout;
use super::platform::{fmt_err, silent_cmd};
#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Syncs Windows 11 native titlebar color with Apple Light/Dark theme via DWM (no black bar on Light UI).
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn sync_windows_titlebar_theme(dark: bool) {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentThreadId() -> u32;
        }
        #[link(name = "user32")]
        extern "system" {
            fn EnumThreadWindows(
                thread_id: u32,
                enum_func: extern "system" fn(*mut core::ffi::c_void, isize) -> i32,
                lparam: isize,
            ) -> i32;
            fn IsWindowVisible(hwnd: *mut core::ffi::c_void) -> i32;
            fn SetWindowPos(
                hwnd: *mut core::ffi::c_void,
                insert_after: *mut core::ffi::c_void,
                x: i32,
                y: i32,
                cx: i32,
                cy: i32,
                flags: u32,
            ) -> i32;
        }
        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmSetWindowAttribute(
                hwnd: *mut core::ffi::c_void,
                dw_attribute: u32,
                pv_attribute: *const core::ffi::c_void,
                cb_attribute: u32,
            ) -> i32;
        }
        extern "system" fn apply_to_hwnd(hwnd: *mut core::ffi::c_void, lparam: isize) -> i32 {
            unsafe {
                if IsWindowVisible(hwnd) == 0 {
                    return 1;
                }
                let dark = lparam != 0;
                let dark_flag: i32 = i32::from(dark);
                // COLORREF is 0x00BBGGRR: match macOS toolbar (#1C1C20 Dark / #ECECF0 Light)
                let caption_color: u32 = if dark { 0x0020_1C1C } else { 0x00F0_ECEC };
                let text_color: u32 = if dark { 0x00F7_F5F5 } else { 0x001F_1D1D };
                let border_color: u32 = if dark { 0x003A_3434 } else { 0x00EA_E4E4 };
                let mica_backdrop: i32 = 2; // DWMSBT_MAINWINDOW (Win11 Mica; ignored on Win10)
                const SWP_REDRAW_FRAME: u32 = 0x0037;
                let _ = DwmSetWindowAttribute(hwnd, 20, &dark_flag as *const _ as _, 4);
                let _ = DwmSetWindowAttribute(hwnd, 34, &border_color as *const _ as _, 4);
                let _ = DwmSetWindowAttribute(hwnd, 35, &caption_color as *const _ as _, 4);
                let _ = DwmSetWindowAttribute(hwnd, 36, &text_color as *const _ as _, 4);
                let _ = DwmSetWindowAttribute(hwnd, 38, &mica_backdrop as *const _ as _, 4);
                let _ = SetWindowPos(hwnd, core::ptr::null_mut(), 0, 0, 0, 0, SWP_REDRAW_FRAME);
            }
            1
        }
        unsafe {
            let tid = GetCurrentThreadId();
            let _ = EnumThreadWindows(tid, apply_to_hwnd, isize::from(dark));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = dark;
    }
}

/// Zero-dependency native OS file picker dialog (Win32 `GetOpenFileNameW` / macOS `osascript` / Linux `zenity`).
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn pick_file_dialog(title: &str) -> Option<String> {
    #[cfg(test)]
    {
        let _ = title;
        None
    }
    #[cfg(all(not(test), target_os = "windows"))]
    {
        #[repr(C)]
        struct OpenFileNameW {
            l_struct_size: u32,
            hwnd_owner: *mut core::ffi::c_void,
            h_instance: *mut core::ffi::c_void,
            lpstr_filter: *const u16,
            lpstr_custom_filter: *mut u16,
            n_max_cust_filter: u32,
            n_filter_index: u32,
            lpstr_file: *mut u16,
            n_max_file: u32,
            lpstr_file_title: *mut u16,
            n_max_file_title: u32,
            lpstr_initial_dir: *const u16,
            lpstr_title: *const u16,
            flags: u32,
            n_file_offset: u16,
            n_file_extension: u16,
            lpstr_def_ext: *const u16,
            l_cust_data: usize,
            lpfn_hook: *const core::ffi::c_void,
            lp_template_name: *const u16,
            pv_reserved: *mut core::ffi::c_void,
            dw_reserved: u32,
            flags_ex: u32,
        }
        #[link(name = "comdlg32")]
        extern "system" {
            fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        }
        let mut buf = vec![0u16; 4096];
        let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let filter_w: Vec<u16> = "All Files (*.*)\0*.*\0ISO / WIM / ESD\0*.iso;*.wim;*.esd\0KHC Vault (*.khcenc;*.khcimg)\0*.khcenc;*.khcimg\0\0"
            .encode_utf16()
            .collect();
        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: core::ptr::null_mut(),
            h_instance: core::ptr::null_mut(),
            lpstr_filter: filter_w.as_ptr(),
            lpstr_custom_filter: core::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: buf.as_mut_ptr(),
            n_max_file: buf.len() as u32,
            lpstr_file_title: core::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: core::ptr::null(),
            lpstr_title: title_w.as_ptr(),
            flags: 0x0008_1008, // OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: core::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: core::ptr::null(),
            lp_template_name: core::ptr::null(),
            pv_reserved: core::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        if unsafe { GetOpenFileNameW(&mut ofn) } != 0 {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]);
            if !s.trim().is_empty() {
                return Some(s);
            }
        }
        None
    }
    #[cfg(all(not(test), target_os = "macos"))]
    {
        let mut c = silent_cmd("osascript");
        let esc = title.replace('"', "'");
        c.args([
            "-e",
            &format!("POSIX path of (choose file with prompt \"{esc}\")"),
        ]);
        let out = run_cmd_with_timeout(c, std::time::Duration::from_secs(120)).ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !s.is_empty() {
            Some(s)
        } else {
            None
        }
    }
    #[cfg(all(not(test), not(target_os = "windows"), not(target_os = "macos")))]
    {
        for (bin, args) in [
            (
                "zenity",
                vec!["--file-selection".to_string(), format!("--title={title}")],
            ),
            (
                "kdialog",
                vec![
                    "--getopenfilename".to_string(),
                    ".".to_string(),
                    "--title".to_string(),
                    title.to_string(),
                ],
            ),
            (
                "yad",
                vec!["--file".to_string(), format!("--title={title}")],
            ),
        ] {
            let mut c = silent_cmd(bin);
            c.args(&args);
            if let Ok(out) = run_cmd_with_timeout(c, std::time::Duration::from_secs(120)) {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if out.status.success() && !s.is_empty() {
                    return Some(s);
                }
                return None;
            }
        }
        None
    }
}

/// Zero-dependency native OS folder picker dialog (Win32 `SHBrowseForFolderW` / macOS `osascript` / Linux `zenity`).
#[cfg_attr(coverage_nightly, coverage(off))]
#[inline(never)]
pub fn pick_folder_dialog(title: &str) -> Option<String> {
    #[cfg(test)]
    {
        let _ = title;
        None
    }
    #[cfg(all(not(test), target_os = "windows"))]
    {
        #[repr(C)]
        struct BrowseInfoW {
            hwnd_owner: *mut core::ffi::c_void,
            pidl_root: *const core::ffi::c_void,
            psz_display_name: *mut u16,
            lpsz_title: *const u16,
            ul_flags: u32,
            lpfn: *const core::ffi::c_void,
            l_param: isize,
            i_image: i32,
        }
        #[link(name = "shell32")]
        extern "system" {
            fn SHBrowseForFolderW(lpbi: *mut BrowseInfoW) -> *mut core::ffi::c_void;
            fn SHGetPathFromIDListW(pidl: *const core::ffi::c_void, psz_path: *mut u16) -> i32;
        }
        #[link(name = "ole32")]
        extern "system" {
            fn CoTaskMemFree(pv: *mut core::ffi::c_void);
        }
        let mut display = [0u16; 260];
        let mut path_buf = [0u16; 4096];
        let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let mut bi = BrowseInfoW {
            hwnd_owner: core::ptr::null_mut(),
            pidl_root: core::ptr::null(),
            psz_display_name: display.as_mut_ptr(),
            lpsz_title: title_w.as_ptr(),
            ul_flags: 0x0041, // BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE
            lpfn: core::ptr::null(),
            l_param: 0,
            i_image: 0,
        };
        // SAFETY: `bi` and `path_buf` are valid stack buffers for the duration of the Win32 calls,
        // and the returned PIDL (when non-null) is freed via `CoTaskMemFree`.
        let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
        if pidl.is_null() {
            return None;
        }
        let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) } != 0;
        unsafe { CoTaskMemFree(pidl) };
        if ok {
            let len = path_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(path_buf.len());
            let s = String::from_utf16_lossy(&path_buf[..len]);
            if !s.trim().is_empty() {
                return Some(s);
            }
        }
        None
    }
    #[cfg(all(not(test), target_os = "macos"))]
    {
        let mut c = silent_cmd("osascript");
        let esc = title.replace('"', "'");
        c.args([
            "-e",
            &format!("POSIX path of (choose folder with prompt \"{esc}\")"),
        ]);
        let out = run_cmd_with_timeout(c, std::time::Duration::from_secs(120)).ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !s.is_empty() {
            Some(s)
        } else {
            None
        }
    }
    #[cfg(all(not(test), not(target_os = "windows"), not(target_os = "macos")))]
    {
        for (bin, args) in [
            (
                "zenity",
                vec![
                    "--file-selection".to_string(),
                    "--directory".to_string(),
                    format!("--title={title}"),
                ],
            ),
            (
                "kdialog",
                vec![
                    "--getexistingdirectory".to_string(),
                    ".".to_string(),
                    "--title".to_string(),
                    title.to_string(),
                ],
            ),
            (
                "yad",
                vec![
                    "--file".to_string(),
                    "--directory".to_string(),
                    format!("--title={title}"),
                ],
            ),
        ] {
            let mut c = silent_cmd(bin);
            c.args(&args);
            if let Ok(out) = run_cmd_with_timeout(c, std::time::Duration::from_secs(120)) {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if out.status.success() && !s.is_empty() {
                    return Some(s);
                }
                return None;
            }
        }
        None
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn spawn_power_cmd(mut cmd: Command) -> Result<(), String> {
    use std::process::Stdio;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(fmt_err)
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn open_target_os(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut core::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let op: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file: Vec<u16> = std::ffi::OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let ret = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            )
        };
        if ret > 32 {
            Ok(())
        } else {
            Err(format!("ShellExecuteW thất bại (mã {ret})"))
        }
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(fmt_err)
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(fmt_err)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = target;
        Err("Hệ điều hành không hỗ trợ mở trực tiếp.".to_string())
    }
}

/// Rejects dangerous URI schemes (`javascript:`, `vbscript:`, `data:`, `ms-msdt:`, `search-ms:`)
/// and control characters before delegating to OS shell launchers.
pub fn is_safe_open_target(target: &str) -> bool {
    let t = target.trim();
    if t.is_empty() || t.chars().any(|c| matches!(c, '\0' | '\r' | '\n')) {
        return false;
    }
    let low = t.to_ascii_lowercase();
    for bad in [
        "javascript:",
        "vbscript:",
        "data:",
        "ms-msdt:",
        "search-ms:",
        "file://",
    ] {
        if low.starts_with(bad) {
            return false;
        }
    }
    true
}

/// Cross-platform open URL or local file/directory in the OS default handler.
/// On Windows, uses Win32 ShellExecuteW directly (zero CMD flash, zero command injection).
pub fn open_target(target: &str) -> Result<(), String> {
    if !is_safe_open_target(target) {
        return Err("Đường dẫn hoặc giao thức không an toàn bị chặn.".to_string());
    }
    #[cfg(test)]
    {
        let mock_fn = mock_store().read().ok().and_then(|g| g.clone());
        if let Some(f) = mock_fn {
            let out = f("open_target", &[target.to_string()])?;
            return if out.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).into_owned())
            };
        }
    }
    open_target_os(target)
}

/// Cross-platform check for Administrator (Windows) or root (Linux / macOS).
/// On Windows, queries Win32 `GetTokenInformation(TokenElevation)` directly (instant, zero subprocess,
/// works reliably on WinPE and Windows machines where `LanmanServer` is disabled).
pub fn is_elevated() -> bool {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
        }
        #[link(name = "advapi32")]
        extern "system" {
            fn OpenProcessToken(
                process_handle: *mut core::ffi::c_void,
                desired_access: u32,
                token_handle: *mut *mut core::ffi::c_void,
            ) -> i32;
            fn GetTokenInformation(
                token_handle: *mut core::ffi::c_void,
                token_information_class: u32,
                token_information: *mut core::ffi::c_void,
                token_information_length: u32,
                return_length: *mut u32,
            ) -> i32;
        }
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_ELEVATION_CLASS: u32 = 20;
        let mut token: *mut core::ffi::c_void = core::ptr::null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0
            || token.is_null()
        {
            return false;
        }
        let mut elevated: u32 = 0;
        let mut ret_len: u32 = 0;
        let ok = unsafe {
            GetTokenInformation(
                token,
                TOKEN_ELEVATION_CLASS,
                (&mut elevated as *mut u32).cast(),
                core::mem::size_of::<u32>() as u32,
                &mut ret_len,
            )
        };
        unsafe { CloseHandle(token) };
        ok != 0 && elevated != 0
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
/// On Windows, calls Win32 PlaySoundW (winmm.dll) directly — works in WinPE Lite with 0 .NET/PowerShell!
pub fn play_wav_async(wav_path: PathBuf) -> Result<(), String> {
    #[cfg(test)]
    {
        let mock_fn = mock_store().read().ok().and_then(|g| g.clone());
        if let Some(f) = mock_fn {
            let _ = std::fs::remove_file(&wav_path);
            let out = f("play_wav_async", &[wav_path.to_string_lossy().into_owned()])?;
            return if out.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).into_owned())
            };
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "winmm")]
        extern "system" {
            fn PlaySoundW(
                psz_sound: *const u16,
                hmod: *mut core::ffi::c_void,
                fdw_sound: u32,
            ) -> i32;
        }
        const SND_FILENAME: u32 = 0x0002_0000;
        const SND_SYNC: u32 = 0x0000_0000;
        const SND_NODEFAULT: u32 = 0x0000_0002;
        std::thread::spawn(move || {
            let wide: Vec<u16> = wav_path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            unsafe {
                let _ = PlaySoundW(
                    wide.as_ptr(),
                    std::ptr::null_mut(),
                    SND_FILENAME | SND_SYNC | SND_NODEFAULT,
                );
            }
            let _ = std::fs::remove_file(&wav_path);
        });
        Ok(())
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
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = std::fs::remove_file(&wav_path);
        Err("Không hỗ trợ phát âm thanh trên nền tảng này.".to_string())
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn system_power(reboot: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let cmd = {
        let mut c = silent_cmd("shutdown");
        c.args([if reboot { "/r" } else { "/s" }, "/t", "3"]);
        c
    };
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = silent_cmd("osascript");
        c.args([
            "-e",
            if reboot {
                "tell app \"System Events\" to restart"
            } else {
                "tell app \"System Events\" to shut down"
            },
        ]);
        c
    };
    #[cfg(target_os = "linux")]
    let cmd = {
        let mut c = silent_cmd("systemctl");
        c.arg(if reboot { "reboot" } else { "poweroff" });
        c
    };
    #[cfg(test)]
    {
        let mock_fn = mock_store().read().ok().and_then(|g| g.clone());
        if let Some(f) = mock_fn {
            let prog = cmd.get_program().to_string_lossy().into_owned();
            let args: Vec<String> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let out = f(&prog, &args)?;
            return if out.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).into_owned())
            };
        }
    }
    spawn_power_cmd(cmd)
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
