#[cfg(not(target_os = "windows"))]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg_attr(coverage_nightly, coverage(off))]
fn recover_poison<T>(e: std::sync::PoisonError<T>) -> T {
    e.into_inner()
}

/// Converts any Display error into String without generating uncalled per-callsite closures.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn fmt_err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Locks a mutex and recovers inner state if a worker thread ever panicked.
#[allow(dead_code)]
pub fn lock_mut<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(recover_poison)
}

/// Escapes single quotes (`'` -> `''`) for safe interpolation inside PowerShell single-quoted literals.
pub fn ps_escape_single_quoted(s: &str) -> String {
    s.replace('\'', "''")
}

/// Zero-dependency JSON string escaper (replaces `serde_json` to keep binary < 2.50 MB).
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Proper JSON key scanner: skips string literal contents (respecting escapes) so a `"key":`
/// sequence inside a string value can NEVER falsely match an object key.
pub fn json_value_after<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let bytes = json.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                // Parse string token boundaries
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i = (i + 2).min(bytes.len());
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                let raw_tok = &json[start..i];
                // Check if this string token is followed by ':' (making it an object key)
                let after = json[i..].trim_start();
                if let Some(val) = after.strip_prefix(':') {
                    if let Some((decoded, _)) = json_parse_str_lit(raw_tok) {
                        if decoded == key {
                            return Some(val.trim_start());
                        }
                    }
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// Parses a JSON string literal at the start of `s` (unescaping `\"`, `\\`, `\n`, `\r`, `\t`, `\/`, `\uXXXX`).
pub fn json_parse_str_lit(s: &str) -> Option<(String, &str)> {
    let mut chars = s.strip_prefix('"')?.char_indices();
    let mut out = String::new();
    while let Some((i, ch)) = chars.next() {
        if ch == '"' {
            return Some((out, &s[i + 2..]));
        }
        if ch == '\\' {
            let (_, esc) = chars.next()?;
            match esc {
                '"' | '\\' | '/' => out.push(esc),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let mut hex = String::with_capacity(4);
                    for _ in 0..4 {
                        hex.push(chars.next()?.1);
                    }
                    if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                        if let Some(c) = char::from_u32(cp) {
                            out.push(c);
                        }
                    }
                }
                other => out.push(other),
            }
        } else {
            out.push(ch);
        }
    }
    None
}

pub fn json_get_str(json: &str, key: &str) -> Option<String> {
    json_parse_str_lit(json_value_after(json, key)?).map(|(v, _)| v)
}

pub fn json_get_bool(json: &str, key: &str) -> Option<bool> {
    let v = json_value_after(json, key)?;
    if v.starts_with("true") {
        Some(true)
    } else if v.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

pub fn json_get_u64(json: &str, key: &str) -> Option<u64> {
    let v = json_value_after(json, key)?;
    let end = v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len());
    v[..end].parse().ok()
}

pub fn json_get_f32(json: &str, key: &str) -> Option<f32> {
    let v = json_value_after(json, key)?;
    let end = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(v.len());
    v[..end].parse().ok()
}

/// Safely cleans leftover KHC Boot temporary files (`khc_*`, `khc-boot-*`, `KHC_Slim_*`, `.khc-boot_dl_*`)
/// in `dir` older than `min_age` across Windows (`%TEMP%`), macOS (`$TMPDIR`) & Linux (`/tmp`).
pub fn cleanup_khc_temp_junk_in_older_than(dir: &Path, min_age: std::time::Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    let mut removed = 0usize;
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if name.starts_with("khc_")
            || name.starts_with("khc-boot-")
            || name.starts_with("KHC_Slim_")
            || name.starts_with(".khc-boot_dl_")
        {
            if !min_age.is_zero() {
                let stale = ent
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| now.duration_since(t).ok())
                    .map(|age| age >= min_age)
                    .unwrap_or(false);
                if !stale {
                    continue;
                }
            }
            let p = ent.path();
            let ok = if p.is_dir() {
                std::fs::remove_dir_all(&p).is_ok()
            } else {
                std::fs::remove_file(&p).is_ok()
            };
            if ok {
                removed += 1;
            }
        }
    }
    removed
}

/// Cleans stale KHC Boot temp junk (>10 min old so active sibling instances/jobs are untouched)
/// in OS temp dir (Windows/macOS/Linux) + stale `.old` / `.khc-boot_dl_*` next to binary.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn cleanup_khc_temp_junk() {
    let _ = cleanup_khc_temp_junk_in_older_than(
        &std::env::temp_dir(),
        std::time::Duration::from_secs(600),
    );
    if let Ok(exe) = std::env::current_exe() {
        for suffix in ["exe.old", "old"] {
            let old = exe.with_extension(suffix);
            if old.is_file() {
                let _ = std::fs::remove_file(&old);
            }
        }
        if let Some(parent) = exe.parent() {
            if let Ok(entries) = std::fs::read_dir(parent) {
                for ent in entries.flatten() {
                    let name = ent.file_name().to_string_lossy().into_owned();
                    if name.starts_with(".khc-boot_dl_") && name.ends_with(".tmp") {
                        let _ = std::fs::remove_file(ent.path());
                    }
                }
            }
        }
    }
}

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

/// Overwrites a heap `String` buffer with zeros using volatile writes before dropping it.
#[inline(never)]
pub fn zeroize_string(mut s: String) {
    // SAFETY: We overwrite every byte of the owned UTF-8 buffer with 0x00 (valid UTF-8 NUL)
    // using volatile writes so the compiler cannot optimize away secret wiping before drop.
    unsafe {
        let bytes = s.as_bytes_mut();
        for b in bytes.iter_mut() {
            std::ptr::write_volatile(b, 0);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    drop(s);
}

/// Non-generic background thread spawner to avoid monomorphizing `std::thread::spawn` across 50+ call sites.
#[inline(never)]
pub fn spawn_bg(work: Box<dyn FnOnce() + Send>) {
    let _ = std::thread::spawn(work);
}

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

#[cfg(test)]
type CmdMockFn =
    std::sync::Arc<dyn Fn(&str, &[String]) -> Result<std::process::Output, String> + Send + Sync>;

#[cfg(test)]
static GLOBAL_TEST_CMD_MOCK: std::sync::OnceLock<std::sync::RwLock<Option<CmdMockFn>>> =
    std::sync::OnceLock::new();

#[cfg(test)]
fn mock_store() -> &'static std::sync::RwLock<Option<CmdMockFn>> {
    GLOBAL_TEST_CMD_MOCK.get_or_init(|| std::sync::RwLock::new(None))
}

#[cfg(test)]
static TEST_CMD_MOCK_SERIAL: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();

/// RAII guard that serializes tests using `set_test_cmd_mock` under multi-threaded `cargo test`
/// and automatically clears the mock on drop (even on panic).
#[cfg(test)]
pub struct TestCmdMockGuard {
    _guard: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
impl Drop for TestCmdMockGuard {
    fn drop(&mut self) {
        clear_test_cmd_mock();
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn lock_test_cmd_mock() -> TestCmdMockGuard {
    let m = TEST_CMD_MOCK_SERIAL.get_or_init(|| std::sync::Mutex::new(()));
    let _guard = m.lock().unwrap_or_else(|e| e.into_inner());
    clear_test_cmd_mock();
    TestCmdMockGuard { _guard }
}

/// Installs a process-scoped mock for `run_cmd_with_timeout` under `#[cfg(test)]` only
/// (safe across spawned worker threads and isolated per-process under `cargo nextest`).
/// Zero bytes and zero runtime overhead in release builds.
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn set_test_cmd_mock<F>(f: F)
where
    F: Fn(&str, &[String]) -> Result<std::process::Output, String> + Send + Sync + 'static,
{
    if let Ok(mut g) = mock_store().write() {
        *g = Some(std::sync::Arc::new(f));
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn clear_test_cmd_mock() {
    if let Ok(mut g) = mock_store().write() {
        *g = None;
    }
}

#[cfg(test)]
pub fn make_mock_output(success: bool, stdout: &str, stderr: &str) -> std::process::Output {
    #[cfg(target_os = "windows")]
    let status = {
        use std::os::windows::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(if success { 0 } else { 1 })
    };
    #[cfg(unix)]
    let status = {
        use std::os::unix::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(if success { 0 } else { 1 << 8 })
    };
    std::process::Output {
        status,
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn read_pipe_to_vec(mut pipe: Option<impl std::io::Read>) -> Vec<u8> {
    use std::io::Read;
    let mut buf = Vec::new();
    if let Some(ref mut p) = pipe {
        // Cap retained child stdout/stderr at 4 MiB to prevent OOM on low-RAM PCs & WinPE,
        // then drain any excess bytes without closing the pipe (avoids SIGPIPE / ERROR_BROKEN_PIPE).
        const MAX_CAP: u64 = 4 * 1024 * 1024;
        let _ = p.take(MAX_CAP).read_to_end(&mut buf);
        if buf.len() as u64 >= MAX_CAP {
            let mut sink = [0u8; 4096];
            while let Ok(n) = p.read(&mut sink) {
                if n == 0 {
                    break;
                }
            }
        }
    }
    buf
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub fn apply_proxy_env(proxy: &str) {
    let p = proxy.trim();
    if p.is_empty() {
        std::env::remove_var("HTTP_PROXY");
        std::env::remove_var("HTTPS_PROXY");
    } else if p.starts_with("http://") || p.starts_with("https://") || p.starts_with("socks5://") {
        std::env::set_var("HTTP_PROXY", p);
        std::env::set_var("HTTPS_PROXY", p);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn home_env_fallback() -> Option<std::ffi::OsString> {
    std::env::var_os("HOME")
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
fn wait_child_with_timeout(
    child: &mut std::process::Child,
    timeout: std::time::Duration,
) -> Result<std::process::ExitStatus, String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ok(st),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Hết thời gian chờ ({}s)", timeout.as_secs()));
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(e) => return Err(fmt_err(e)),
        }
    }
}

/// Runs a command with a hard wall-clock timeout so hung WMI/SMART/network subprocesses
/// on failing customer hardware can never freeze background scans or Quick Pass forever.
pub fn run_cmd_with_timeout(
    mut cmd: Command,
    timeout: std::time::Duration,
) -> Result<std::process::Output, String> {
    #[cfg(test)]
    {
        let mock_fn = mock_store().read().ok().and_then(|g| g.clone());
        if let Some(f) = mock_fn {
            let prog = cmd.get_program().to_string_lossy().into_owned();
            let args: Vec<String> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            return f(&prog, &args);
        }
    }
    use std::process::Stdio;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(fmt_err)?;
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || read_pipe_to_vec(out_pipe));
    let err_handle = std::thread::spawn(move || read_pipe_to_vec(err_pipe));

    let status = wait_child_with_timeout(&mut child, timeout)?;
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

/// Returns a sensible cross-platform default directory under the user's home/temp folder
/// (never hardcodes personal drive letters like D:\ or H:\).
pub fn default_user_dir(sub: &str) -> String {
    let base = std::env::var_os("USERPROFILE")
        .or_else(home_env_fallback)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    if sub.is_empty() {
        base.to_string_lossy().into_owned()
    } else {
        base.join(sub).to_string_lossy().into_owned()
    }
}

/// Redacts 48-digit BitLocker recovery keys, 25-char Windows product keys, and inline passwords
/// before writing to any diagnostic or crash log (Apple/EnVi privacy-by-default standard).
pub fn redact_sensitive_log(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for token in input.split_inclusive(|c: char| c.is_whitespace()) {
        let trimmed = token.trim();
        let ws = &token[trimmed.len()..];
        let is_bitlocker = trimmed.split('-').count() == 8
            && trimmed
                .split('-')
                .all(|g| g.len() == 6 && g.bytes().all(|b| b.is_ascii_digit()));
        let is_win_key = trimmed.split('-').count() == 5
            && trimmed
                .split('-')
                .all(|g| g.len() == 5 && g.bytes().all(|b| b.is_ascii_alphanumeric()));
        let lower = trimmed.to_ascii_lowercase();
        if is_bitlocker {
            out.push_str("[REDACTED-BITLOCKER-KEY]");
            out.push_str(ws);
        } else if is_win_key {
            out.push_str("[REDACTED-PRODUCT-KEY]");
            out.push_str(ws);
        } else if lower.starts_with("password=")
            || lower.starts_with("pass=")
            || lower.starts_with("token=")
            || lower.starts_with("secret=")
            || lower.starts_with("apikey=")
            || lower.starts_with("api_key=")
            || lower.starts_with("ghp_")
            || lower.starts_with("github_pat_")
            || (lower.starts_with("-p") && trimmed.len() > 20)
        {
            out.push_str("[REDACTED-SECRET]");
            out.push_str(ws);
        } else {
            out.push_str(token);
        }
    }
    out
}

/// Appends a timestamped, secret-redacted diagnostic entry to `~/.khc-boot/khc-boot.log` (capped at 1 MB).
pub fn append_app_log(category: &str, message: &str) {
    append_app_log_in(
        &PathBuf::from(default_user_dir(".khc-boot")),
        category,
        message,
    );
}

/// Reads the last `max_lines` of `~/.khc-boot/khc-boot.log` for the in-app Log Viewer.
#[inline(never)]
pub fn read_recent_app_log(max_lines: usize) -> String {
    let p = PathBuf::from(default_user_dir(".khc-boot")).join("khc-boot.log");
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return "Chưa có nhật ký sự cố/hoạt động nào (~/.khc-boot/khc-boot.log trống).".to_string();
    };
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines.len().saturating_sub(max_lines.max(1));
    lines[start..].join("\n")
}

/// Clears `~/.khc-boot/khc-boot.log`.
pub fn clear_app_log() {
    let p = PathBuf::from(default_user_dir(".khc-boot")).join("khc-boot.log");
    let _ = std::fs::remove_file(p);
}

/// Picks two currently unmounted Windows drive letters (descending Z..=E) so diskpart scripts
/// never collide with an existing S: or W: volume (AUD-04).
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn pick_two_free_drive_letters() -> (char, char) {
    let mut free = Vec::with_capacity(2);
    for c in ('E'..='Z').rev() {
        if !Path::new(&format!("{c}:\\")).exists() {
            free.push(c);
            if free.len() == 2 {
                break;
            }
        }
    }
    if free.len() == 2 {
        (free[0], free[1])
    } else {
        ('S', 'W')
    }
}

/// Formats stdout + stderr of a completed command into a clean single string.
#[inline(never)]
pub fn fmt_cmd_output(res: Result<std::process::Output, String>) -> String {
    match res {
        Ok(o) => {
            let txt = format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
            .trim()
            .to_string();
            if txt.is_empty() {
                format!("Hoàn tất (mã thoát {:?}).", o.status.code())
            } else {
                txt
            }
        }
        Err(e) => format!("Lỗi thực thi: {e}"),
    }
}

/// Writes `script` to `path`, runs `diskpart /s <path>` with `timeout`, and deletes the temp file.
#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn run_diskpart_file(
    path: &Path,
    script: &str,
    timeout: std::time::Duration,
) -> Result<std::process::Output, String> {
    std::fs::write(path, script).map_err(|e| format!("Không tạo được script diskpart tạm: {e}"))?;
    let mut cmd = silent_cmd("diskpart");
    cmd.args(["/s", &path.to_string_lossy()]);
    let res = run_cmd_with_timeout(cmd, timeout);
    let _ = std::fs::remove_file(path);
    res
}

/// Escapes XML/HTML special characters (`&`, `<`, `>`, `"`).
pub fn escape_xml_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Sanitizes a relative archive/filesystem path against directory traversal (`..`) and
/// Windows-invalid filename characters, falling back to `fallback` if empty.
pub fn sanitize_rel_path(rel: &str, fallback: &str) -> PathBuf {
    let mut safe_rel = PathBuf::new();
    for seg in rel.split(['/', '\\']) {
        let clean: String = seg
            .chars()
            .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\0'))
            .collect();
        if clean.is_empty() || clean == "." || clean == ".." {
            continue;
        }
        safe_rel.push(clean);
    }
    if safe_rel.as_os_str().is_empty() {
        safe_rel.push(fallback);
    }
    safe_rel
}

/// Zero-dependency UTC timestamp formatter (`YYYY-MM-DD HH:MM:SS` or compact `YYYYMMDD_HHMMSS`).
pub fn now_timestamp(compact: bool) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    if compact {
        format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{ss:02}")
    } else {
        format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}")
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn append_app_log_in(dir: &Path, category: &str, message: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("khc-boot.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 1024 * 1024 {
            let rotated = path.with_extension("log.1");
            let _ = std::fs::remove_file(&rotated);
            if std::fs::rename(&path, &rotated).is_err() {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        let ts = now_timestamp(false);
        let safe_msg = redact_sensitive_log(message);
        let _ = writeln!(f, "[{ts}] [{category}] {safe_msg}");
    }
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

/// Cross-platform fast large-file copy (robocopy /J on Windows, std::fs::copy on Linux/macOS).
pub fn copy_large_file(src: &Path, dst_dir: &Path) -> Result<PathBuf, String> {
    let fname = src
        .file_name()
        .ok_or_else(|| "Đường dẫn tệp nguồn không hợp lệ".to_string())?;
    let dst_file = dst_dir.join(fname);

    #[cfg(all(target_os = "windows", not(test)))]
    {
        let src_dir = src
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let dst_str = dst_dir.to_string_lossy().to_string();
        let name_str = fname.to_string_lossy().to_string();
        let mut cmd = silent_cmd("robocopy");
        cmd.args([&src_dir, &dst_str, &name_str, "/J", "/NP", "/R:1", "/W:1"]);
        let out = run_cmd_with_timeout(cmd, std::time::Duration::from_secs(1800))?;
        if out.status.code().unwrap_or(99) < 8 {
            return Ok(dst_file);
        }
        Err(format!("robocopy lỗi (mã {:?})", out.status.code()))
    }

    #[cfg(any(not(target_os = "windows"), test))]
    {
        std::fs::copy(src, &dst_file).map_err(|e| e.to_string())?;
        Ok(dst_file)
    }
}

/// Cross-platform reboot / shutdown command with non-systemd Linux & headless macOS fallbacks.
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

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn silent_cmd_builds_valid_command() {
        assert_eq!(
            ps_escape_single_quoted("D:\\Khach's Data"),
            "D:\\Khach''s Data"
        );
        let cmd = silent_cmd("echo");
        assert_eq!(cmd.get_program(), "echo");
    }

    #[test]
    fn default_user_dir_returns_non_empty_path() {
        let d = default_user_dir("KHC Boot-Test");
        assert!(d.contains("KHC Boot-Test"));
        assert!(!default_user_dir("").is_empty());
    }

    #[test]
    fn mock_hook_intercepts_run_cmd_with_timeout_safely() {
        let _mock_lock = lock_test_cmd_mock();
        set_test_cmd_mock(|prog, args| {
            Ok(make_mock_output(
                true,
                &format!("MOCK:{prog}:{}", args.join(",")),
                "",
            ))
        });
        let mut cmd = silent_cmd("bcdboot");
        cmd.args(["C:\\Windows", "/f", "ALL"]);
        let out = run_cmd_with_timeout(cmd, std::time::Duration::from_secs(5)).unwrap();
        clear_test_cmd_mock();
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "MOCK:bcdboot:C:\\Windows,/f,ALL"
        );
    }

    #[test]
    fn append_app_log_and_copy_large_file_and_make_executable_work() {
        append_app_log("TEST", "coverage check");
        let tmp = std::env::temp_dir().join(format!("khc_plat_test_{}", std::process::id()));
        let dst = tmp.join("dst");
        let _ = std::fs::create_dir_all(&dst);
        let src = tmp.join("sample.bin");
        std::fs::write(&src, b"khc-boot-payload").unwrap();
        make_executable(&src);
        let copied = copy_large_file(&src, &dst).expect("copy_large_file should succeed");
        assert!(copied.is_file());
        assert_eq!(std::fs::read(&copied).unwrap(), b"khc-boot-payload");
        assert!(copy_large_file(Path::new(""), &dst).is_err());
        // Exercise append_app_log_in >1MB rotation & unwritable dir
        let log_dir = tmp.join("rot");
        let _ = std::fs::create_dir_all(&log_dir);
        std::fs::write(log_dir.join("khc-boot.log"), vec![b'X'; 1024 * 1024 + 10]).unwrap();
        append_app_log_in(&log_dir, "ROT", "rotated");
        let blocked_log_dir = tmp.join("blocked_log");
        let _ = std::fs::create_dir_all(blocked_log_dir.join("khc-boot.log"));
        append_app_log_in(&blocked_log_dir, "BLK", "blocked");
        let _ = is_elevated();
        let (d1, d2) = pick_two_free_drive_letters();
        assert_ne!(d1, d2);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cleanup_khc_temp_junk_removes_only_khc_prefixed_entries() {
        let dir = std::env::temp_dir().join(format!("cleanup_guard_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("khc_tmp_1.ps1"), b"1").unwrap();
        std::fs::write(dir.join(".khc-boot_dl_99.tmp"), b"2").unwrap();
        let _ = std::fs::create_dir_all(dir.join("KHC_Slim_99"));
        std::fs::write(dir.join("keep_user_doc.txt"), b"safe").unwrap();
        // Fresh entries must be preserved when min_age > 0 (prevents clobbering active sibling instances/tests)
        assert_eq!(
            cleanup_khc_temp_junk_in_older_than(&dir, std::time::Duration::from_secs(600)),
            0
        );
        let n = cleanup_khc_temp_junk_in_older_than(&dir, std::time::Duration::ZERO);
        assert_eq!(n, 3);
        assert!(dir.join("keep_user_doc.txt").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_mini_helpers_handle_unicode_escapes_and_types() {
        let raw = r#"{"name":"Ti\u1ebfng Vi\u1ec7t \"KHC\"","ok":true,"n":42,"z":1.25}"#;
        assert_eq!(
            json_get_str(raw, "name").as_deref(),
            Some("Tiếng Việt \"KHC\"")
        );
        assert_eq!(json_get_bool(raw, "ok"), Some(true));
        assert_eq!(json_get_u64(raw, "n"), Some(42));
        assert_eq!(json_get_f32(raw, "z"), Some(1.25));
        assert_eq!(json_escape("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    }

    #[test]
    fn redact_sensitive_log_masks_bitlocker_product_keys_and_passwords() {
        let raw = "Unlock 123456-234567-345678-456789-567890-678901-789012-890123 key ABCDE-12345-FGHIJ-67890-KLMNO password=mySecret123 ok";
        let red = redact_sensitive_log(raw);
        assert!(red.contains("[REDACTED-BITLOCKER-KEY]"));
        assert!(red.contains("[REDACTED-PRODUCT-KEY]"));
        assert!(red.contains("[REDACTED-SECRET]"));
        assert!(!red.contains("123456-234567"));
        assert!(!red.contains("ABCDE-12345"));
        assert!(!red.contains("mySecret123"));
        assert!(red.ends_with("ok"));
    }

    #[test]
    fn real_run_cmd_with_timeout_handles_success_timeout_and_spawn_error() {
        let _mock_lock = lock_test_cmd_mock();
        clear_test_cmd_mock();
        #[cfg(target_os = "windows")]
        let ok_cmd = {
            let mut c = silent_cmd("cmd");
            c.args(["/C", "echo", "KHC_REAL_OK"]);
            c
        };
        #[cfg(not(target_os = "windows"))]
        let ok_cmd = {
            let mut c = silent_cmd("echo");
            c.arg("KHC_REAL_OK");
            c
        };
        let out = run_cmd_with_timeout(ok_cmd, std::time::Duration::from_secs(5)).unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("KHC_REAL_OK"));

        // Non-existent program returns Err
        let bad = silent_cmd("khc_nonexistent_binary_99999");
        assert!(run_cmd_with_timeout(bad, std::time::Duration::from_secs(1)).is_err());

        // Timeout branch kills hung process cleanly
        #[cfg(target_os = "windows")]
        let slow_cmd = {
            let mut c = silent_cmd("ping");
            c.args(["127.0.0.1", "-n", "4"]);
            c
        };
        #[cfg(not(target_os = "windows"))]
        let slow_cmd = {
            let mut c = silent_cmd("sleep");
            c.arg("3");
            c
        };
        let err = run_cmd_with_timeout(slow_cmd, std::time::Duration::from_millis(80)).unwrap_err();
        assert!(err.contains("Hết thời gian chờ"));

        // open_target & system_power mocked safely (never reboots or opens Explorer)
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
        assert!(open_target("https://example.com").is_ok());
        assert!(system_power(true).is_ok());
        assert!(system_power(false).is_ok());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "mock err")));
        assert!(open_target("https://example.com").is_err());
        assert!(system_power(true).is_err());
        let wav_err = std::env::temp_dir().join(format!("khc_wav_err_{}.wav", std::process::id()));
        let _ = std::fs::write(&wav_err, b"RIFF");
        assert!(play_wav_async(wav_err).is_err());
        clear_test_cmd_mock();

        // open_target on non-existent file returns Err without popping a window
        #[cfg(target_os = "windows")]
        assert!(open_target("Z:\\khc_nonexistent_99999\\missing.xyz").is_err());

        // play_wav_async with a non-existent temp path exits cleanly on background thread
        let wav = std::env::temp_dir().join(format!("khc_silent_{}.wav", std::process::id()));
        let _ = std::fs::write(&wav, b"RIFF\x24\x00\x00\x00WAVE");
        assert!(play_wav_async(wav).is_ok());
        std::thread::sleep(std::time::Duration::from_millis(80));

        // Security: expanded secret redaction catches tokens, API keys & GitHub PATs
        let red = redact_sensitive_log(
            "token=abc123 secret=xyz apikey=999 ghp_secretToken123456789 github_pat_xyz",
        );
        assert!(!red.contains("abc123") && !red.contains("ghp_") && !red.contains("github_pat_"));

        // Security: open_target blocks dangerous URI schemes & control characters
        assert!(is_safe_open_target("https://github.com/npst6/khc-boot"));
        assert!(!is_safe_open_target("javascript:alert(1)"));
        assert!(!is_safe_open_target("ms-msdt:/id PCWDiagnostic"));
        assert!(!is_safe_open_target("search-ms:query=test"));
        assert!(!is_safe_open_target("https://example.com\r\nInjected"));
        assert!(open_target("javascript:alert(1)").is_err());
    }
}
