use crate::modules::platform::{default_user_dir, run_cmd_with_timeout, silent_cmd};
use crate::modules::rescue::sanitize_drive_letter;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Default)]
struct SharedOffline {
    busy: bool,
    output: String,
}

pub struct OfflineWinState {
    // 1) BitLocker unlock (48-digit recovery key)
    pub bitlocker_drive: String,
    pub recovery_key: String,

    // 2) BCD Boot Manager & Backup/Restore
    pub bcd_backup_path: String,

    // 3) WIM Partition Backup & Restore (DISM Capture/Apply — clean Microsoft Ghost alternative)
    pub wim_capture_drive: String,
    pub wim_file_path: String,
    pub wim_apply_drive: String,
    pub confirm_dangerous_op: bool,

    // 4) Driver Harvester (export signed host/offline drivers to USB)
    pub driver_export_dir: String,
    pub offline_win_drive: String,

    // 5) 1-Click Rescue OS GUI Wrappers (chntpw, dislocker, ddrescue — zero CLI typing!)
    pub linux_win_mount: String,
    pub sam_username: String,
    pub linux_bl_dev: String,
    pub ddrescue_src: String,
    pub ddrescue_dst: String,
    pub detected_linux_parts: Vec<String>,

    shared: Arc<Mutex<SharedOffline>>,
}

impl Default for OfflineWinState {
    fn default() -> Self {
        Self {
            bitlocker_drive: "C".to_string(),
            recovery_key: String::new(),
            bcd_backup_path: default_user_dir("KHC Boot-BCD.bak"),
            wim_capture_drive: "C".to_string(),
            wim_file_path: default_user_dir("KHC Boot-WinBackup.wim"),
            wim_apply_drive: "W".to_string(),
            confirm_dangerous_op: false,
            driver_export_dir: default_user_dir("KHC Boot-Drivers"),
            offline_win_drive: "C".to_string(),
            linux_win_mount: "/mnt/win".to_string(),
            sam_username: "Administrator".to_string(),
            linux_bl_dev: "/dev/nvme0n1p3".to_string(),
            ddrescue_src: "/dev/sda".to_string(),
            ddrescue_dst: "/mnt/backup/disk.img".to_string(),
            detected_linux_parts: Vec::new(),
            shared: Arc::new(Mutex::new(SharedOffline {
                busy: false,
                output: "Sẵn sàng kiểm tra/mở khóa BitLocker, sao lưu BCD, sao lưu phân vùng .WIM, trích xuất Driver & kiểm tra tài khoản."
                    .to_string(),
            })),
        }
    }
}

/// Validates a legitimate 48-digit BitLocker recovery password (8 groups of 6 digits separated by `-`).
pub fn is_valid_bitlocker_key(raw: &str) -> bool {
    let groups: Vec<&str> = raw.trim().split('-').collect();
    groups.len() == 8
        && groups
            .iter()
            .all(|g| g.len() == 6 && g.bytes().all(|b| b.is_ascii_digit()))
}

fn is_safe_shell_path(p: &str) -> bool {
    let s = p.trim();
    !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || ";|&$`\"'<>".contains(c))
}

pub fn build_chntpw_unlock_cmd(win_mount: &str, username: &str) -> Result<String, String> {
    if !is_safe_shell_path(win_mount) {
        return Err("Đường dẫn mount Windows không hợp lệ!".to_string());
    }
    let user: String = username
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "._- ".contains(*c))
        .collect();
    if user.is_empty() {
        return Err("Tên tài khoản Windows không hợp lệ!".to_string());
    }
    let mnt = win_mount.trim_end_matches('/');
    let sam = format!("{mnt}/Windows/System32/config/SAM");
    // Option 1 is always "Clear (blank) user password" across all chntpw versions
    Ok(format!(
        "printf '1\\nq\\ny\\n' | chntpw -u '{}' '{}'",
        user.replace('\'', ""),
        sam
    ))
}

pub fn scan_linux_block_partitions() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("lsblk");
        cmd.args(["-nrpo", "NAME,SIZE,FSTYPE,LABEL"]);
        if let Ok(out) = cmd.output() {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter(|l| l.starts_with("/dev/") && !l.contains("loop"))
                .map(|l| l.trim().to_string())
                .collect();
        }
        Vec::new()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

pub fn build_dislocker_mount_cmd(dev: &str, recovery_key: &str, mount_dir: &str) -> Result<String, String> {
    if !dev.trim().starts_with("/dev/") || !is_safe_shell_path(dev) || !is_safe_shell_path(mount_dir) {
        return Err("Thiết bị /dev/... hoặc thư mục đích không hợp lệ!".to_string());
    }
    if !is_valid_bitlocker_key(recovery_key) {
        return Err("Mã khôi phục BitLocker phải gồm đúng 48 số dạng 123456-...".to_string());
    }
    Ok(format!(
        "mkdir -p /tmp/khc-bl-raw '{mount_dir}' && dislocker -V '{}' -p'{}' -- /tmp/khc-bl-raw && mount -o loop,ro /tmp/khc-bl-raw/dislocker-file '{mount_dir}'",
        dev.trim(),
        recovery_key.trim()
    ))
}

pub fn build_ddrescue_cmd(src: &str, dst: &str) -> Result<String, String> {
    if !is_safe_shell_path(src) || !is_safe_shell_path(dst) {
        return Err("Đường dẫn nguồn hoặc đích ddrescue không hợp lệ!".to_string());
    }
    Ok(format!("ddrescue -f -n '{}' '{}' '{}.mapfile'", src.trim(), dst.trim(), dst.trim()))
}

impl OfflineWinState {
    pub fn is_busy(&self) -> bool {
        self.shared.lock().map(|g| g.busy).unwrap_or(false)
    }

    pub fn output(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.output.clone())
            .unwrap_or_default()
    }

    fn spawn_task<F>(&self, start_msg: String, task: F)
    where
        F: FnOnce() -> String + Send + 'static,
    {
        {
            let Ok(mut g) = self.shared.lock() else { return };
            if g.busy {
                return;
            }
            g.busy = true;
            g.output = start_msg;
        }
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let out = task();
            if let Ok(mut g) = shared.lock() {
                g.busy = false;
                g.output = out;
            }
        });
    }

    pub fn check_bitlocker_status_async(&self) {
        self.spawn_task(
            "Đang kiểm tra trạng thái mã hóa BitLocker / FileVault / LUKS...".to_string(),
            run_bitlocker_status,
        );
    }

    pub fn refresh_linux_partitions(&mut self) {
        self.detected_linux_parts = scan_linux_block_partitions();
        if self.detected_linux_parts.is_empty() {
            if let Ok(mut g) = self.shared.lock() {
                g.output = "Quét phân vùng /dev/... hoạt động trực tiếp trong KHC-Boot-Live.iso (Linux Rescue OS).".to_string();
            }
        }
    }

    pub fn auto_mount_windows_ntfs_async(&self) {
        let mnt = self.linux_win_mount.trim().to_string();
        if !is_safe_shell_path(&mnt) {
            return;
        }
        let cmd = format!(
            "mkdir -p '{mnt}' && for p in $(lsblk -nrpo NAME,FSTYPE | awk '$2==\"ntfs\"{{print $1}}'); do mount -t ntfs-3g -o remove_hiberfile=0 \"$p\" '{mnt}' 2>/dev/null || mount -t ntfs-3g -o ro \"$p\" '{mnt}' 2>/dev/null; if [ -f '{mnt}/Windows/System32/config/SAM' ]; then echo \"MOUNTED_WIN=$p -> {mnt}\"; exit 0; fi; umount '{mnt}' 2>/dev/null || true; done; echo 'Không tìm thấy phân vùng Windows (SAM) nào!'"
        );
        self.spawn_task(
            format!("Đang tự dò & mount phân vùng Windows NTFS vào {mnt}..."),
            move || run_rescue_shell_cmd("Auto-Mount Windows NTFS", &cmd),
        );
    }

    pub fn start_chntpw_unlock_async(&self) {
        if !self.confirm_dangerous_op {
            if let Ok(mut g) = self.shared.lock() {
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi sửa tệp SAM (chntpw).".to_string();
            }
            return;
        }
        let mnt = self.linux_win_mount.trim().to_string();
        if crate::modules::partition_pro::is_windows_hibernated_dirty(std::path::Path::new(&mnt)) {
            if let Ok(mut g) = self.shared.lock() {
                g.output = format!(
                    "CHẶN AN TOÀN: Phát hiện hiberfil.sys tại {mnt}! Không sửa SAM khi Windows đang Hibernate để tránh hỏng NTFS."
                );
            }
            return;
        }
        let cmd = match build_chntpw_unlock_cmd(&mnt, &self.sam_username) {
            Ok(c) => c,
            Err(e) => {
                if let Ok(mut g) = self.shared.lock() {
                    g.output = e;
                }
                return;
            }
        };
        self.spawn_task(
            format!("Đang xóa mật khẩu & mở khóa tài khoản '{}' (chntpw)...", self.sam_username),
            move || run_rescue_shell_cmd("chntpw (Xóa pass Windows Offline)", &cmd),
        );
    }

    pub fn start_dislocker_mount_async(&mut self) {
        let key = std::mem::take(&mut self.recovery_key);
        let cmd = match build_dislocker_mount_cmd(&self.linux_bl_dev, &key, "/mnt/khc-bitlocker") {
            Ok(c) => c,
            Err(e) => {
                if let Ok(mut g) = self.shared.lock() {
                    g.output = e;
                }
                return;
            }
        };
        self.spawn_task(
            format!("Đang mở khóa & mount BitLocker {} -> /mnt/khc-bitlocker (Read-Only)...", self.linux_bl_dev),
            move || run_rescue_shell_cmd("dislocker (Mở BitLocker Linux)", &cmd),
        );
    }

    pub fn start_ddrescue_clone_async(&self) {
        if !self.confirm_dangerous_op {
            if let Ok(mut g) = self.shared.lock() {
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi chạy ddrescue ghi tệp đích.".to_string();
            }
            return;
        }
        let cmd = match build_ddrescue_cmd(&self.ddrescue_src, &self.ddrescue_dst) {
            Ok(c) => c,
            Err(e) => {
                if let Ok(mut g) = self.shared.lock() {
                    g.output = e;
                }
                return;
            }
        };
        self.spawn_task(
            format!("Đang cứu ổ bad sector (ddrescue + .mapfile) {} -> {}...", self.ddrescue_src, self.ddrescue_dst),
            move || run_rescue_shell_cmd("ddrescue (Cứu ổ Bad Sector có Resume)", &cmd),
        );
    }

    pub fn unlock_bitlocker_async(&mut self) {
        let Some(drv) = sanitize_drive_letter(&self.bitlocker_drive) else {
            if let Ok(mut g) = self.shared.lock() {
                g.output = "Ký tự ổ BitLocker không hợp lệ (nhập 1 chữ cái A-Z).".to_string();
            }
            return;
        };
        let key = std::mem::take(&mut self.recovery_key);
        if !is_valid_bitlocker_key(&key) {
            if let Ok(mut g) = self.shared.lock() {
                g.output = "Mã khôi phục BitLocker phải gồm đúng 48 chữ số dạng 123456-123456-... (8 nhóm 6 số).".to_string();
            }
            return;
        }
        self.spawn_task(
            format!("Đang mở khóa BitLocker ổ {drv}: bằng khóa khôi phục 48 số..."),
            move || run_bitlocker_unlock(drv, &key),
        );
    }

    pub fn list_bcd_entries_async(&self) {
        self.spawn_task(
            "Đang đọc bảng khởi động hệ thống (BCD / UEFI Boot Entries)...".to_string(),
            run_list_boot_entries,
        );
    }

    pub fn backup_bcd_async(&self) {
        let dst = self.bcd_backup_path.trim().to_string();
        if dst.is_empty() {
            return;
        }
        self.spawn_task(format!("Đang sao lưu bảng khởi động BCD -> {dst}..."), move || {
            run_bcd_export(&dst)
        });
    }

    pub fn restore_bcd_async(&self) {
        if !self.confirm_dangerous_op {
            if let Ok(mut g) = self.shared.lock() {
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi khôi phục BCD.".to_string();
            }
            return;
        }
        let src = self.bcd_backup_path.trim().to_string();
        if src.is_empty() {
            return;
        }
        self.spawn_task(format!("Đang khôi phục BCD từ {src}..."), move || {
            run_bcd_import(&src)
        });
    }

    pub fn capture_wim_backup_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.wim_capture_drive) else {
            return;
        };
        let wim = self.wim_file_path.trim().to_string();
        if wim.is_empty() {
            return;
        }
        self.spawn_task(
            format!("Đang tạo ảnh sao lưu hệ thống {drv}:\\ -> {wim} (DISM /Capture-Image)..."),
            move || run_wim_capture(drv, &wim),
        );
    }

    pub fn apply_wim_restore_async(&self) {
        if !self.confirm_dangerous_op {
            if let Ok(mut g) = self.shared.lock() {
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi bung ảnh .WIM.".to_string();
            }
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.wim_apply_drive) else {
            return;
        };
        let wim = self.wim_file_path.trim().to_string();
        if wim.is_empty() {
            return;
        }
        self.spawn_task(
            format!("Đang khôi phục ảnh {wim} -> {drv}:\\ (DISM /Apply-Image)..."),
            move || run_wim_apply(&wim, drv),
        );
    }

    pub fn export_drivers_async(&self, offline: bool) {
        let dir = self.driver_export_dir.trim().to_string();
        let drv = sanitize_drive_letter(&self.offline_win_drive).unwrap_or('C');
        if dir.is_empty() {
            return;
        }
        let label = if offline {
            format!("Đang trích xuất driver từ Windows offline {drv}:\\ -> {dir}...")
        } else {
            format!("Đang trích xuất toàn bộ driver đang cài trên máy -> {dir}...")
        };
        self.spawn_task(label, move || run_export_drivers(&dir, offline, drv));
    }

    pub fn list_local_accounts_async(&self) {
        self.spawn_task(
            "Đang liệt kê tài khoản cục bộ trên hệ thống...".to_string(),
            run_list_accounts,
        );
    }
}

fn fmt_cmd_output(res: Result<std::process::Output, String>) -> String {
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

fn run_bitlocker_status() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("manage-bde");
        cmd.arg("-status");
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("fdesetup");
        cmd.arg("status");
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("lsblk");
        cmd.args(["-o", "NAME,FSTYPE,SIZE,MOUNTPOINT,TYPE"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "Chưa hỗ trợ kiểm tra mã hóa trên hệ điều hành này.".to_string()
    }
}

fn run_bitlocker_unlock(drive: char, key: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("manage-bde");
        cmd.args(["-unlock", &format!("{drive}:"), "-RecoveryPassword", key]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(20)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (drive, key);
        "Mở khóa BitLocker (manage-bde) chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_list_boot_entries() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(["/enum", "all"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("efibootmgr");
        cmd.arg("-v");
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("bless");
        cmd.args(["--info"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "Chưa hỗ trợ đọc Boot Entries trên hệ điều hành này.".to_string()
    }
}

fn run_bcd_export(dest: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(["/export", dest]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = dest;
        "Sao lưu BCD chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_bcd_import(src: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        if !PathBuf::from(src).is_file() {
            return format!("Không tìm thấy tệp sao lưu BCD: {src}");
        }
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(["/import", src]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = src;
        "Khôi phục BCD chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_wim_capture(drive: char, out_wim: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let out_p = PathBuf::from(out_wim);
        if let Some(parent) = out_p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut cmd = silent_cmd("dism");
        cmd.args([
            "/Capture-Image",
            &format!("/ImageFile:{out_wim}"),
            &format!("/CaptureDir:{drive}:\\"),
            "/Name:KHC Boot-Backup",
            "/Compress:fast",
            "/CheckIntegrity",
        ]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(1800)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (drive, out_wim);
        "DISM /Capture-Image chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_wim_apply(in_wim: &str, drive: char) -> String {
    #[cfg(target_os = "windows")]
    {
        if !PathBuf::from(in_wim).is_file() {
            return format!("Không tìm thấy tệp ảnh .WIM: {in_wim}");
        }
        let mut cmd = silent_cmd("dism");
        cmd.args([
            "/Apply-Image",
            &format!("/ImageFile:{in_wim}"),
            "/Index:1",
            &format!("/ApplyDir:{drive}:\\"),
        ]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(1800)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (in_wim, drive);
        "DISM /Apply-Image chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_export_drivers(dest: &str, offline: bool, drv: char) -> String {
    #[cfg(target_os = "windows")]
    {
        let _ = std::fs::create_dir_all(dest);
        let mut cmd = silent_cmd("dism");
        if offline {
            cmd.args([
                &format!("/Image:{drv}:\\"),
                "/Export-Driver",
                &format!("/Destination:{dest}"),
            ]);
        } else {
            cmd.args(["/Online", "/Export-Driver", &format!("/Destination:{dest}")]);
        }
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(300)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (dest, offline, drv);
        "Trích xuất Driver bằng DISM chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_list_accounts() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("net");
        cmd.arg("user");
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = silent_cmd("dscl");
        cmd.args([".", "list", "/Users"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("sh");
        cmd.args(["-c", "awk -F: '$3>=1000 && $3<65534 {print $1 \" (uid=\" $3 \")\"}' /etc/passwd"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "Chưa hỗ trợ liệt kê tài khoản trên hệ điều hành này.".to_string()
    }
}

fn run_rescue_shell_cmd(label: &str, cmd_str: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        let mut c = silent_cmd("sh");
        c.args(["-c", cmd_str]);
        format!(
            "=== {label} ===\n{}",
            fmt_cmd_output(run_cmd_with_timeout(c, Duration::from_secs(600)))
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        format!(
            "{label} chạy trực tiếp bằng 1 chạm trong KHC-Boot-Live.iso (Linux Rescue OS).\nLệnh sẵn sàng: {cmd_str}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rescue_gui_command_builders_validate_inputs_and_block_injection() {
        let c1 = build_chntpw_unlock_cmd("/mnt/win", "Administrator").unwrap();
        assert!(c1.contains("chntpw -u 'Administrator' '/mnt/win/Windows/System32/config/SAM'"));
        assert!(build_chntpw_unlock_cmd("/mnt/win;rm -rf /", "Admin").is_err());

        let k = "123456-234567-345678-456789-567890-678901-789012-890123";
        let c2 = build_dislocker_mount_cmd("/dev/nvme0n1p3", k, "/mnt/khc-bitlocker").unwrap();
        assert!(c2.contains("dislocker -V '/dev/nvme0n1p3'"));
        assert!(c2.contains("mount -o loop,ro"));
        assert!(build_dislocker_mount_cmd("/dev/sda;id", k, "/mnt/x").is_err());

        let c3 = build_ddrescue_cmd("/dev/sda", "/mnt/backup/disk.img").unwrap();
        assert!(c3.contains("ddrescue -f -n '/dev/sda' '/mnt/backup/disk.img' '/mnt/backup/disk.img.mapfile'"));
    }

    #[test]
    fn bitlocker_key_validator_enforces_48_digit_format() {
        assert!(is_valid_bitlocker_key(
            "123456-234567-345678-456789-567890-678901-789012-890123"
        ));
        assert!(!is_valid_bitlocker_key("123456-SHORT"));
        assert!(!is_valid_bitlocker_key(
            "12345A-234567-345678-456789-567890-678901-789012-890123"
        ));
    }
}
