use crate::modules::platform::{default_user_dir, lock_mut, run_cmd_with_timeout, silent_cmd};
use crate::modules::rescue::sanitize_drive_letter;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WimEdition {
    pub index: u32,
    pub name: String,
}

/// Parses `dism /Get-WimInfo` (Windows) or `wimlib-imagex info` (Linux) output into selectable editions.
pub fn parse_wim_editions(raw: &str) -> Vec<WimEdition> {
    let mut out = Vec::new();
    let mut cur_idx: Option<u32> = None;
    for line in raw.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Index :") {
            cur_idx = rest.trim().parse::<u32>().ok();
        } else if let Some(rest) = t.strip_prefix("Index:") {
            cur_idx = rest.trim().parse::<u32>().ok();
        } else if let Some(idx) = cur_idx {
            let name = t
                .strip_prefix("Name :")
                .or_else(|| t.strip_prefix("Name:"))
                .map(|s| s.trim().to_string());
            if let Some(n) = name.filter(|s| !s.is_empty()) {
                out.push(WimEdition {
                    index: idx,
                    name: n,
                });
                cur_idx = None;
            }
        }
    }
    out
}

#[derive(Default)]
struct SharedOffline {
    busy: bool,
    output: String,
    wim_editions: Vec<WimEdition>,
}

pub struct OfflineWinState {
    // 1) BitLocker unlock (48-digit recovery key)
    pub bitlocker_drive: String,
    pub recovery_key: String,

    // 2) BCD Boot Manager, BootRepair & UEFI Firmware Setup (BootICE / EasyUEFI replacement)
    pub bcd_backup_path: String,
    pub boot_repair_win_drive: String,
    pub boot_repair_efi_drive: String,
    pub boot_repair_mode: String,
    pub uefi_bootnext_hex: String,

    // 3) WinDeploy (.WIM/.ESD Windows Installer — WinNTSetup / DISM++ replacement)
    pub wim_capture_drive: String,
    pub wim_file_path: String,
    pub wim_apply_drive: String,
    pub wim_selected_index: u32,
    pub wim_bypass_win11: bool,
    pub wim_inject_drivers: bool,
    pub confirm_dangerous_op: bool,

    // 4) Driver Harvester & Offline Registry BSOD Service/Driver Disabler
    pub driver_export_dir: String,
    pub offline_win_drive: String,
    pub offline_reg_service: String,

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
            boot_repair_win_drive: "C".to_string(),
            boot_repair_efi_drive: String::new(),
            boot_repair_mode: "ALL".to_string(),
            uefi_bootnext_hex: "0001".to_string(),
            wim_capture_drive: "C".to_string(),
            wim_file_path: default_user_dir("KHC Boot-WinBackup.wim"),
            wim_apply_drive: "W".to_string(),
            wim_selected_index: 1,
            wim_bypass_win11: true,
            wim_inject_drivers: false,
            confirm_dangerous_op: false,
            driver_export_dir: default_user_dir("KHC Boot-Drivers"),
            offline_win_drive: "C".to_string(),
            offline_reg_service: String::new(),
            linux_win_mount: "/mnt/win".to_string(),
            sam_username: "Administrator".to_string(),
            linux_bl_dev: "/dev/nvme0n1p3".to_string(),
            ddrescue_src: "/dev/sda".to_string(),
            ddrescue_dst: "/mnt/backup/disk.img".to_string(),
            detected_linux_parts: Vec::new(),
            shared: Arc::new(Mutex::new(SharedOffline {
                busy: false,
                output: "Sẵn sàng Cài Windows (.WIM/.ESD), Sửa Boot UEFI/Legacy, Mở khóa BitLocker, Sao lưu BCD & Trích xuất Driver."
                    .to_string(),
                wim_editions: Vec::new(),
            })),
        }
    }
}

/// Validates a Windows service/driver key name for Offline Registry BSOD rescue (blocks injection).
pub fn is_valid_service_name(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty()
        && t.len() <= 64
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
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
    !s.is_empty()
        && !s
            .chars()
            .any(|c| c.is_whitespace() || ";|&$`\"'<>".contains(c))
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
        if let Ok(out) = run_cmd_with_timeout(cmd, Duration::from_secs(10)) {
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

pub fn build_dislocker_mount_cmd(
    dev: &str,
    recovery_key: &str,
    mount_dir: &str,
) -> Result<String, String> {
    if !dev.trim().starts_with("/dev/")
        || !is_safe_shell_path(dev)
        || !is_safe_shell_path(mount_dir)
    {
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
    Ok(format!(
        "ddrescue -f -n '{}' '{}' '{}.mapfile'",
        src.trim(),
        dst.trim(),
        dst.trim()
    ))
}

impl OfflineWinState {
    #[cfg(test)]
    pub fn seed_test_ui_data(&self) {
        {
            let mut g = lock_mut(&self.shared);
            g.wim_editions = vec![
                WimEdition {
                    index: 1,
                    name: "Windows 11 Home".into(),
                },
                WimEdition {
                    index: 6,
                    name: "Windows 11 Pro".into(),
                },
            ];
        }
    }

    pub fn is_busy(&self) -> bool {
        lock_mut(&self.shared).busy
    }

    pub fn output(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.output.clone())
            .unwrap_or_default()
    }

    pub fn wim_editions(&self) -> Vec<WimEdition> {
        self.shared
            .lock()
            .map(|g| g.wim_editions.clone())
            .unwrap_or_default()
    }

    pub fn inspect_wim_editions_async(&self) {
        let wim = self.wim_file_path.trim().to_string();
        if wim.is_empty() {
            return;
        }
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.output = format!("Đang đọc danh sách bản Windows (Index) từ {wim}...");
        }
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let raw = run_wim_info(&wim);
            let editions = parse_wim_editions(&raw);
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.wim_editions = editions;
                g.output = raw;
            }
        });
    }

    pub fn repair_windows_boot_async(&self) {
        if !self.confirm_dangerous_op {
            {
                let mut g = lock_mut(&self.shared);
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi sửa Boot Windows (bcdboot)."
                    .to_string();
            }
            return;
        }
        let Some(win_drv) = sanitize_drive_letter(&self.boot_repair_win_drive) else {
            return;
        };
        let efi_drv = sanitize_drive_letter(&self.boot_repair_efi_drive);
        let mode = match self.boot_repair_mode.as_str() {
            "UEFI" => "UEFI",
            "BIOS" => "BIOS",
            _ => "ALL",
        };
        self.spawn_task(
            format!("Đang sửa Boot Windows ({win_drv}:\\Windows · Chế độ {mode})..."),
            move || run_boot_repair(win_drv, efi_drv, mode),
        );
    }

    /// Fix Boot Windows Pro: injects missing storage/VMD/NVMe drivers from driver folder + rebuilds BCD.
    pub fn repair_boot_pro_with_drivers_async(&self) {
        if !self.confirm_dangerous_op {
            {
                let mut g = lock_mut(&self.shared);
                g.output =
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi chạy Sửa Boot Pro (+ Bơm Driver)."
                        .to_string();
            }
            return;
        }
        let Some(win_drv) = sanitize_drive_letter(&self.boot_repair_win_drive) else {
            return;
        };
        let efi_drv = sanitize_drive_letter(&self.boot_repair_efi_drive);
        let mode = match self.boot_repair_mode.as_str() {
            "UEFI" => "UEFI",
            "BIOS" => "BIOS",
            _ => "ALL",
        };
        let drv_dir = self.driver_export_dir.trim().to_string();
        self.spawn_task(
            format!(
                "Đang chạy Sửa Boot Pro ({win_drv}:\\Windows · {mode}) + bơm driver VMD/NVMe từ '{drv_dir}'..."
            ),
            move || run_boot_repair_pro(win_drv, efi_drv, mode, &drv_dir),
        );
    }

    /// Reads BIOS ACPI MSDM OEM license edition hint and reports matching WIM/ESD Edition index.
    pub fn detect_oem_edition_async(&self) {
        let editions = self.wim_editions();
        self.spawn_task(
            "Đang đọc thông tin bản quyền OEM (ACPI MSDM) từ BIOS để tự gợi ý bản Windows..."
                .to_string(),
            move || {
                let raw = query_bios_oem_edition();
                if let Some(idx) = match_oem_edition_index(&editions, &raw) {
                    format!("{raw}\n\n★ Khớp tự động với WIM Index [{idx}] — hãy chọn Index [{idx}] để cài đúng bản quyền gốc theo máy!")
                } else {
                    raw
                }
            },
        );
    }

    pub fn set_uefi_bootnext_async(&self) {
        let hex: String = self
            .uefi_bootnext_hex
            .trim()
            .chars()
            .filter(|c| c.is_ascii_hexdigit())
            .take(4)
            .collect();
        if hex.len() != 4 {
            {
                let mut g = lock_mut(&self.shared);
                g.output = "Mã BootNext UEFI phải gồm đúng 4 ký tự hex (ví dụ: 0001).".to_string();
            }
            return;
        }
        self.spawn_task(
            format!("Đang đặt UEFI BootNext = {hex} (boot 1 lần)..."),
            move || run_set_uefi_bootnext(&hex),
        );
    }

    pub fn reboot_to_firmware_async(&self) {
        if !self.confirm_dangerous_op {
            {
                let mut g = lock_mut(&self.shared);
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi khởi động lại vào BIOS/UEFI."
                    .to_string();
            }
            return;
        }
        self.spawn_task(
            "Đang khởi động lại trực tiếp vào màn hình BIOS / UEFI Firmware Setup...".to_string(),
            run_reboot_to_firmware,
        );
    }

    pub fn deploy_windows_wim_async(&self) {
        if !self.confirm_dangerous_op {
            {
                let mut g = lock_mut(&self.shared);
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi cài Windows (.WIM/.ESD)."
                    .to_string();
            }
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.wim_apply_drive) else {
            return;
        };
        let efi_drv = sanitize_drive_letter(&self.boot_repair_efi_drive);
        let wim = self.wim_file_path.trim().to_string();
        if wim.is_empty() {
            return;
        }
        let index = self.wim_selected_index.max(1);
        let bypass = self.wim_bypass_win11;
        let inject_dir = if self.wim_inject_drivers {
            Some(self.driver_export_dir.trim().to_string())
        } else {
            None
        };
        self.spawn_task(
            format!(
                "Đang cài Windows từ {wim} (Index {index}) -> {drv}:\\ (Bypass Win11={bypass})..."
            ),
            move || run_win_deploy(&wim, index, drv, efi_drv, bypass, inject_dir.as_deref()),
        );
    }

    fn spawn_task<F>(&self, start_msg: String, task: F)
    where
        F: FnOnce() -> String + Send + 'static,
    {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.output = start_msg;
        }
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let out = task();
            {
                let mut g = lock_mut(&shared);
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
        #[cfg(target_os = "linux")]
        {
            self.detected_linux_parts = scan_linux_block_partitions();
            if self.detected_linux_parts.is_empty() {
                let mut g = lock_mut(&self.shared);
                g.output = "Không phát hiện phân vùng block nào (/dev/...).".to_string();
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.detected_linux_parts = scan_linux_block_partitions();
            let mut g = lock_mut(&self.shared);
            g.output = "Quét phân vùng /dev/... hoạt động trực tiếp trong KHC-Boot-Live.iso (Linux Rescue OS).".to_string();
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
            {
                let mut g = lock_mut(&self.shared);
                g.output =
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi sửa tệp SAM (chntpw).".to_string();
            }
            return;
        }
        let mnt = self.linux_win_mount.trim().to_string();
        if crate::modules::partition_pro::is_windows_hibernated_dirty(std::path::Path::new(&mnt)) {
            {
                let mut g = lock_mut(&self.shared);
                g.output = format!(
                    "CHẶN AN TOÀN: Phát hiện hiberfil.sys tại {mnt}! Không sửa SAM khi Windows đang Hibernate để tránh hỏng NTFS."
                );
            }
            return;
        }
        let cmd = match build_chntpw_unlock_cmd(&mnt, &self.sam_username) {
            Ok(c) => c,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.output = e;
                }
                return;
            }
        };
        self.spawn_task(
            format!(
                "Đang xóa mật khẩu & mở khóa tài khoản '{}' (chntpw)...",
                self.sam_username
            ),
            move || run_rescue_shell_cmd("chntpw (Xóa pass Windows Offline)", &cmd),
        );
    }

    pub fn start_dislocker_mount_async(&mut self) {
        let key = std::mem::take(&mut self.recovery_key);
        let cmd = match build_dislocker_mount_cmd(&self.linux_bl_dev, &key, "/mnt/khc-bitlocker") {
            Ok(c) => c,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.output = e;
                }
                return;
            }
        };
        self.spawn_task(
            format!(
                "Đang mở khóa & mount BitLocker {} -> /mnt/khc-bitlocker (Read-Only)...",
                self.linux_bl_dev
            ),
            move || run_rescue_shell_cmd("dislocker (Mở BitLocker Linux)", &cmd),
        );
    }

    pub fn start_ddrescue_clone_async(&self) {
        if !self.confirm_dangerous_op {
            {
                let mut g = lock_mut(&self.shared);
                g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi chạy ddrescue ghi tệp đích."
                    .to_string();
            }
            return;
        }
        let cmd = match build_ddrescue_cmd(&self.ddrescue_src, &self.ddrescue_dst) {
            Ok(c) => c,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.output = e;
                }
                return;
            }
        };
        self.spawn_task(
            format!(
                "Đang cứu ổ bad sector (ddrescue + .mapfile) {} -> {}...",
                self.ddrescue_src, self.ddrescue_dst
            ),
            move || run_rescue_shell_cmd("ddrescue (Cứu ổ Bad Sector có Resume)", &cmd),
        );
    }

    pub fn unlock_bitlocker_async(&mut self) {
        let Some(drv) = sanitize_drive_letter(&self.bitlocker_drive) else {
            {
                let mut g = lock_mut(&self.shared);
                g.output = "Ký tự ổ BitLocker không hợp lệ (nhập 1 chữ cái A-Z).".to_string();
            }
            return;
        };
        let key = std::mem::take(&mut self.recovery_key);
        if !is_valid_bitlocker_key(&key) {
            {
                let mut g = lock_mut(&self.shared);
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
        self.spawn_task(
            format!("Đang sao lưu bảng khởi động BCD -> {dst}..."),
            move || run_bcd_export(&dst),
        );
    }

    pub fn restore_bcd_async(&self) {
        if !self.confirm_dangerous_op {
            {
                let mut g = lock_mut(&self.shared);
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
            {
                let mut g = lock_mut(&self.shared);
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

    pub fn list_offline_boot_drivers_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang đọc danh sách Driver/Service khởi động từ {drv}:\\Windows\\System32\\config\\SYSTEM..."),
            move || run_list_offline_boot_drivers(drv),
        );
    }

    pub fn disable_offline_service_async(&self) {
        if !self.confirm_dangerous_op {
            let mut g = lock_mut(&self.shared);
            g.output = "CHẶN AN TOÀN: hãy tick xác nhận trước khi tắt Driver/Service trong Registry Offline.".to_string();
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        let svc = self.offline_reg_service.trim().to_string();
        if !is_valid_service_name(&svc) {
            let mut g = lock_mut(&self.shared);
            g.output =
                "Tên Service/Driver không hợp lệ (chỉ cho phép chữ, số, _, -, . tối đa 64 ký tự)!"
                    .to_string();
            return;
        }
        crate::modules::platform::append_app_log(
            "OFFLINE_REG",
            &format!("Disable service '{svc}' (Start=4) on {drv}:\\"),
        );
        self.spawn_task(
            format!(
                "Đang tắt Driver/Service '{svc}' (Start=4) trong Registry Offline ổ {drv}:\\..."
            ),
            move || run_disable_offline_service(drv, &svc),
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

fn run_wim_info(in_wim: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        if !PathBuf::from(in_wim).is_file() {
            return format!("Không tìm thấy tệp .WIM/.ESD: {in_wim}");
        }
        let mut cmd = silent_cmd("dism");
        cmd.args(["/Get-WimInfo", &format!("/WimFile:{in_wim}")]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(target_os = "linux")]
    {
        if !std::path::Path::new(in_wim).is_file() {
            return format!("Không tìm thấy tệp .WIM/.ESD: {in_wim}");
        }
        let mut cmd = silent_cmd("wimlib-imagex");
        cmd.args(["info", in_wim]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = in_wim;
        "Đọc thông tin WIM/ESD hỗ trợ trên Windows/WinPE (dism) và KHC-Boot-Live Linux (wimlib-imagex).".to_string()
    }
}

/// Maps BIOS ACPI MSDM OEM edition description (e.g. "CoreSingleLanguage", "Professional", "Core")
/// to the closest matching WIM/ESD Edition index (Anhdv WinSetup parity).
pub fn match_oem_edition_index(editions: &[WimEdition], oem_hint: &str) -> Option<u32> {
    let hint = oem_hint.to_ascii_lowercase();
    let needle = if hint.contains("singlelanguage") || hint.contains("single language") {
        "single language"
    } else if hint.contains("education") {
        "education"
    } else if hint.contains("enterprise") {
        "enterprise"
    } else if hint.contains("professional") || hint.contains(" pro") || hint == "pro" {
        "pro"
    } else if hint.contains("core") || hint.contains("home") {
        "home"
    } else {
        return None;
    };
    editions
        .iter()
        .find(|e| {
            let n = e.name.to_ascii_lowercase();
            if needle == "home" {
                n.contains("home") && !n.contains("single language")
            } else {
                n.contains(needle)
            }
        })
        .map(|e| e.index)
}

fn query_bios_oem_edition() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
$sls = Get-CimInstance -ClassName SoftwareLicensingService | Select-Object -First 1
$desc = if ($sls.OA3xOriginalProductKeyDescription) { $sls.OA3xOriginalProductKeyDescription } else { 'Khong tim thay OEM MSDM trong BIOS' }
$hasKey = if ($sls.OA3xOriginalProductKey) { 'Co OEM Key tich hop san trong Mainboard (da an de bao mat)' } else { 'Khong co OEM Key tich hop' }
Write-Output "BIOS OEM Edition : $desc"
Write-Output "Trang thai Key   : $hasKey"
"#;
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", script]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        "Đọc OEM Key / Edition BIOS (ACPI MSDM) hỗ trợ trực tiếp trên Windows / WinPE.".to_string()
    }
}

fn run_boot_repair_pro(
    win_drive: char,
    efi_drive: Option<char>,
    mode: &str,
    driver_dir: &str,
) -> String {
    #[cfg(target_os = "windows")]
    {
        let mut log = String::new();
        if !driver_dir.is_empty() && std::path::Path::new(driver_dir).exists() {
            let mut dism = silent_cmd("dism.exe");
            dism.args([
                &format!("/Image:{win_drive}:\\"),
                "/Add-Driver",
                &format!("/Driver:{driver_dir}"),
                "/Recurse",
            ]);
            log.push_str(&format!(
                "[1/2 Bơm Driver VMD/NVMe/Storage (DISM)]\n{}\n\n",
                fmt_cmd_output(run_cmd_with_timeout(dism, Duration::from_secs(120)))
            ));
        } else {
            log.push_str(
                "[1/2 Bơm Driver VMD/NVMe] Bỏ qua (thư mục Driver trống hoặc chưa tồn tại).\n\n",
            );
        }
        log.push_str("[2/2 Sửa Bootloader Windows (bootsect + bcdboot)]\n");
        log.push_str(&run_boot_repair(win_drive, efi_drv_or(efi_drive), mode));
        log
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drive, efi_drive, mode, driver_dir);
        "Sửa Boot Pro (+ bơm driver VMD/NVMe bằng DISM & bcdboot) chạy trực tiếp trong Windows hoặc Win11PE."
            .to_string()
    }
}

#[cfg(target_os = "windows")]
fn efi_drv_or(efi_drive: Option<char>) -> Option<char> {
    efi_drive
}

fn run_boot_repair(win_drive: char, efi_drive: Option<char>, mode: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let mut log = String::new();
        if mode == "BIOS" || mode == "ALL" {
            let boot_target = efi_drive.unwrap_or(win_drive);
            let mut bs = silent_cmd("bootsect");
            bs.args(["/nt60", &format!("{boot_target}:"), "/mbr"]);
            if let Ok(o) = run_cmd_with_timeout(bs, Duration::from_secs(20)) {
                log.push_str(&format!(
                    "[bootsect]\n{}\n",
                    String::from_utf8_lossy(&o.stdout).trim()
                ));
            }
        }
        let mut cmd = silent_cmd("bcdboot");
        cmd.arg(format!("{win_drive}:\\Windows"));
        if let Some(efi) = efi_drive {
            cmd.args(["/s", &format!("{efi}:")]);
        }
        cmd.args(["/f", mode]);
        log.push_str(&format!(
            "[bcdboot]\n{}",
            fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
        ));
        log
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drive, efi_drive, mode);
        "Sửa Boot Windows bằng bcdboot/bootsect chạy trực tiếp trong Windows hoặc Win11PE (KHC Boot WinPE).".to_string()
    }
}

fn run_set_uefi_bootnext(hex: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("efibootmgr");
        cmd.args(["-n", hex]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(target_os = "windows")]
    {
        let _ = hex;
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(["/enum", "firmware"]);
        format!(
            "Danh sách UEFI Firmware Entries (trên Windows dùng bcdedit /set {{fwbootmgr}} displayorder ...):\n{}",
            fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
        )
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = hex;
        "UEFI BootNext hỗ trợ trên KHC-Boot-Live Linux (efibootmgr) và Windows (bcdedit)."
            .to_string()
    }
}

fn run_reboot_to_firmware() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("shutdown");
        cmd.args(["/r", "/fw", "/t", "0"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("systemctl");
        cmd.args(["reboot", "--firmware-setup"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(10)))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        "Khởi động vào UEFI Firmware Setup hỗ trợ trên Windows & Linux.".to_string()
    }
}

fn run_win_deploy(
    in_wim: &str,
    index: u32,
    drive: char,
    efi_drive: Option<char>,
    bypass_win11: bool,
    inject_drivers_dir: Option<&str>,
) -> String {
    #[cfg(target_os = "windows")]
    {
        if !PathBuf::from(in_wim).is_file() {
            return format!("Không tìm thấy tệp cài đặt Windows (.WIM/.ESD): {in_wim}");
        }
        let mut log = String::new();
        let mut cmd = silent_cmd("dism");
        cmd.args([
            "/Apply-Image",
            &format!("/ImageFile:{in_wim}"),
            &format!("/Index:{index}"),
            &format!("/ApplyDir:{drive}:\\"),
        ]);
        log.push_str("=== [1/4] Giải nén Windows (.WIM/.ESD) ===\n");
        log.push_str(&fmt_cmd_output(run_cmd_with_timeout(
            cmd,
            Duration::from_secs(1800),
        )));

        if bypass_win11 {
            log.push_str(
                "\n\n=== [2/4] Bơm Bypass TPM 2.0 / RAM / Secure Boot & OOBE BypassNRO ===\n",
            );
            let sys_hive = format!("{drive}:\\Windows\\System32\\config\\SYSTEM");
            let soft_hive = format!("{drive}:\\Windows\\System32\\config\\SOFTWARE");
            let ps = format!(
                r#"
$ErrorActionPreference = 'Continue'
if (Test-Path '{sys_hive}') {{
  & reg.exe load HKLM\KHC_SYS '{sys_hive}' | Out-Null
  & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassTPMCheck /t REG_DWORD /d 1 /f | Out-Null
  & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassSecureBootCheck /t REG_DWORD /d 1 /f | Out-Null
  & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassRAMCheck /t REG_DWORD /d 1 /f | Out-Null
  & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassCPUCheck /t REG_DWORD /d 1 /f | Out-Null
  & reg.exe unload HKLM\KHC_SYS | Out-Null
  Write-Output "Đã ghi LabConfig Bypass TPM/RAM/SecureBoot."
}}
if (Test-Path '{soft_hive}') {{
  & reg.exe load HKLM\KHC_SOFT '{soft_hive}' | Out-Null
  & reg.exe add "HKLM\KHC_SOFT\Microsoft\Windows\CurrentVersion\OOBE" /v BypassNRO /t REG_DWORD /d 1 /f | Out-Null
  & reg.exe unload HKLM\KHC_SOFT | Out-Null
  Write-Output "Đã ghi OOBE BypassNRO (bỏ qua đăng nhập tài khoản Microsoft)."
}}
"#
            );
            let mut rcmd = silent_cmd("powershell");
            rcmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
            log.push_str(&fmt_cmd_output(run_cmd_with_timeout(
                rcmd,
                Duration::from_secs(30),
            )));
        }

        if let Some(dir) = inject_drivers_dir.filter(|d| !d.is_empty() && PathBuf::from(d).is_dir())
        {
            log.push_str("\n\n=== [3/4] Bơm kho Driver vào Windows mới ===\n");
            let mut dcmd = silent_cmd("dism");
            dcmd.args([
                &format!("/Image:{drive}:\\"),
                "/Add-Driver",
                &format!("/Driver:{dir}"),
                "/Recurse",
            ]);
            log.push_str(&fmt_cmd_output(run_cmd_with_timeout(
                dcmd,
                Duration::from_secs(300),
            )));
        }

        log.push_str("\n\n=== [4/4] Ghi Bootloader Windows (bcdboot) ===\n");
        log.push_str(&run_boot_repair(drive, efi_drive, "ALL"));
        log
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            in_wim,
            index,
            drive,
            efi_drive,
            bypass_win11,
            inject_drivers_dir,
        );
        "WinDeploy tự động cài Windows + Bypass Win11 + Bơm Driver + bcdboot hỗ trợ trên Windows / Win11PE. Trên Linux Live có thể dùng: wimlib-imagex apply <install.wim> <index> /dev/sdXN".to_string()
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

fn run_list_offline_boot_drivers(win_drv: char) -> String {
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SYSTEM");
        let ps = format!(
            "$ErrorActionPreference='Stop'; reg load HKLM\\KHC_OFFLINE_SYS '{hive}' | Out-Null; try {{ $cs=(Get-ItemProperty 'HKLM:\\KHC_OFFLINE_SYS\\Select').Current; if(-not $cs){{$cs=1}}; $key=(\"HKLM:\\KHC_OFFLINE_SYS\\ControlSet{{0:D3}}\\Services\" -f $cs); Get-ChildItem $key -ErrorAction SilentlyContinue | ForEach-Object {{ $p=Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue; if($p.Start -in 0,1,2 -and $p.ImagePath){{ \"{{0}} [Start={{1}}] -> {{2}}\" -f $_.PSChildName,$p.Start,$p.ImagePath }} }} | Select-Object -First 80 }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SYS | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Đọc Registry Offline (SYSTEM hive) hỗ trợ trực tiếp trên Windows / WinPE.".to_string()
    }
}

fn run_disable_offline_service(win_drv: char, service_name: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SYSTEM");
        let ps = format!(
            "$ErrorActionPreference='Stop'; reg load HKLM\\KHC_OFFLINE_SYS '{hive}' | Out-Null; try {{ $cs=(Get-ItemProperty 'HKLM:\\KHC_OFFLINE_SYS\\Select').Current; if(-not $cs){{$cs=1}}; $svcPath=(\"HKLM:\\KHC_OFFLINE_SYS\\ControlSet{{0:D3}}\\Services\\{service_name}\" -f $cs); if(-not (Test-Path $svcPath)){{ throw 'Khong tim thay Service/Driver {service_name} trong SYSTEM hive!' }}; Set-ItemProperty -Path $svcPath -Name Start -Value 4 -Type DWord; Write-Output \"HOAN TAT: Da tat '{service_name}' (Start=4) trong {hive}!\" }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SYS | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drv, service_name);
        "Tắt Driver/Service trong Registry Offline hỗ trợ trực tiếp trên Windows / WinPE."
            .to_string()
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
        cmd.args([
            "-c",
            "awk -F: '$3>=1000 && $3<65534 {print $1 \" (uid=\" $3 \")\"}' /etc/passwd",
        ]);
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
#[cfg_attr(coverage_nightly, coverage(off))]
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
        assert!(c3.contains(
            "ddrescue -f -n '/dev/sda' '/mnt/backup/disk.img' '/mnt/backup/disk.img.mapfile'"
        ));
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

    #[test]
    fn wim_edition_parser_extracts_dism_and_wimlib_indexes() {
        let dism_out = "Index : 1\nName : Windows 11 Home\nIndex : 6\nName : Windows 11 Pro\n";
        let eds = parse_wim_editions(dism_out);
        assert_eq!(
            eds,
            vec![
                WimEdition {
                    index: 1,
                    name: "Windows 11 Home".to_string()
                },
                WimEdition {
                    index: 6,
                    name: "Windows 11 Pro".to_string()
                },
            ]
        );
    }

    #[test]
    fn offline_win_safety_guards_and_mocked_commands_execute_cleanly() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};

        // Safety guards block dangerous ops without confirmation
        let mut st = OfflineWinState {
            confirm_dangerous_op: false,
            ..Default::default()
        };
        st.start_chntpw_unlock_async();
        assert!(st.output().contains("CHẶN AN TOÀN"));
        st.start_ddrescue_clone_async();
        assert!(st.output().contains("CHẶN AN TOÀN"));
        st.restore_bcd_async();
        assert!(st.output().contains("CHẶN AN TOÀN"));
        st.apply_wim_restore_async();
        assert!(st.output().contains("CHẶN AN TOÀN"));
        st.repair_windows_boot_async();
        assert!(st.output().contains("CHẶN AN TOÀN"));
        st.reboot_to_firmware_async();
        assert!(st.output().contains("CHẶN AN TOÀN"));
        st.deploy_windows_wim_async();
        assert!(st.output().contains("CHẶN AN TOÀN"));
        st.uefi_bootnext_hex = "ZZ".into();
        st.set_uefi_bootnext_async();
        assert!(st.output().contains("4 ký tự hex"));
        st.recovery_key = "BAD".into();
        st.unlock_bitlocker_async();
        assert!(st.output().contains("48 chữ số"));

        // Exercise ALL OS command wrappers safely via thread-local mock (zero real disk/system impact)
        set_test_cmd_mock(|prog, args| {
            Ok(make_mock_output(
                true,
                &format!("OK:{prog}:{}", args.join(" ")),
                "",
            ))
        });
        assert!(!run_bitlocker_status().is_empty());
        assert!(!run_bitlocker_unlock(
            'C',
            "123456-234567-345678-456789-567890-678901-789012-890123"
        )
        .is_empty());
        assert!(!run_list_boot_entries().is_empty());
        assert!(!run_bcd_export("bcd.bak").is_empty());
        assert!(!run_bcd_import("nonexistent_bcd_999.bak").is_empty());
        assert!(!run_wim_info("nonexistent_999.wim").is_empty());
        assert!(!run_boot_repair('C', Some('S'), "ALL").is_empty());
        assert!(!run_set_uefi_bootnext("0001").is_empty());
        assert!(!run_reboot_to_firmware().is_empty());
        assert!(!run_wim_capture('C', "out.wim").is_empty());
        assert!(!run_wim_apply("nonexistent_999.wim", 'W').is_empty());
        assert!(!run_export_drivers("drivers_out", false, 'C').is_empty());
        assert!(!run_export_drivers("drivers_out", true, 'D').is_empty());
        assert!(!run_list_accounts().is_empty());

        let tmp_wim = std::env::temp_dir().join(format!("khc_mock_{}.wim", std::process::id()));
        let _ = std::fs::write(&tmp_wim, b"MSWIM");
        let wim_s = tmp_wim.to_string_lossy().to_string();
        assert!(!run_wim_info(&wim_s).is_empty());
        assert!(!run_wim_apply(&wim_s, 'W').is_empty());
        assert!(!run_win_deploy(&wim_s, 6, 'W', Some('S'), true, None).is_empty());
        let _ = std::fs::remove_file(&tmp_wim);
        clear_test_cmd_mock();

        // Test hibernation guard in chntpw + rescue shell command wrapper
        let h_dir = std::env::temp_dir().join(format!("khc_hib_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&h_dir);
        let _ = std::fs::write(h_dir.join("hiberfil.sys"), b"HIBR");
        st.confirm_dangerous_op = true;
        st.linux_win_mount = h_dir.to_string_lossy().into_owned();
        st.start_chntpw_unlock_async();
        assert!(st.output().contains("hiberfil.sys"));
        let _ = std::fs::remove_dir_all(&h_dir);

        st.refresh_linux_partitions();
        let sh_out = run_rescue_shell_cmd("TestLabel", "echo ok");
        assert!(!sh_out.is_empty());

        // Exercise ALL async dispatchers safely with process-scoped mock
        set_test_cmd_mock(|prog, _| {
            Ok(make_mock_output(
                true,
                &format!("ASYNC-OK:{prog}\nIndex : 1\nName : Win11 Pro\n"),
                "",
            ))
        });
        let wait_idle = |s: &OfflineWinState| {
            for _ in 0..50 {
                if !s.is_busy() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        };
        let tmp_w = std::env::temp_dir().join(format!("khc_ow_async_{}.wim", std::process::id()));
        let _ = std::fs::write(&tmp_w, b"MSWIM");
        st.wim_file_path = tmp_w.to_string_lossy().into_owned();
        st.bcd_backup_path = tmp_w.to_string_lossy().into_owned();
        st.confirm_dangerous_op = true;
        st.uefi_bootnext_hex = "0001".into();
        st.boot_repair_efi_drive = "S".into();
        st.recovery_key = "123456-234567-345678-456789-567890-678901-789012-890123".into();

        st.check_bitlocker_status_async();
        wait_idle(&st);
        st.unlock_bitlocker_async();
        wait_idle(&st);
        st.list_bcd_entries_async();
        wait_idle(&st);
        st.backup_bcd_async();
        wait_idle(&st);
        st.restore_bcd_async();
        wait_idle(&st);
        st.capture_wim_backup_async();
        wait_idle(&st);
        st.apply_wim_restore_async();
        wait_idle(&st);
        st.export_drivers_async(false);
        wait_idle(&st);
        st.export_drivers_async(true);
        wait_idle(&st);
        st.list_local_accounts_async();
        wait_idle(&st);
        st.inspect_wim_editions_async();
        wait_idle(&st);
        st.repair_windows_boot_async();
        wait_idle(&st);
        st.set_uefi_bootnext_async();
        wait_idle(&st);
        st.reboot_to_firmware_async();
        wait_idle(&st);
        let drv_dir = std::env::temp_dir();
        st.driver_export_dir = drv_dir.to_string_lossy().into_owned();
        st.wim_inject_drivers = true;
        st.deploy_windows_wim_async();
        wait_idle(&st);
        st.auto_mount_windows_ntfs_async();
        wait_idle(&st);
        st.recovery_key = "123456-234567-345678-456789-567890-678901-789012-890123".into();
        st.start_dislocker_mount_async();
        wait_idle(&st);
        st.start_ddrescue_clone_async();
        wait_idle(&st);

        // Exercise invalid input guards across OfflineWinState
        st.confirm_dangerous_op = false;
        st.restore_bcd_async();
        st.apply_wim_restore_async();
        st.deploy_windows_wim_async();
        st.reboot_to_firmware_async();
        st.start_ddrescue_clone_async();
        st.confirm_dangerous_op = true;
        st.bitlocker_drive = "".into();
        st.boot_repair_win_drive = "".into();
        st.check_bitlocker_status_async();
        st.unlock_bitlocker_async();
        st.repair_windows_boot_async();
        st.uefi_bootnext_hex = "ZZZ".into();
        st.set_uefi_bootnext_async();
        st.recovery_key = "bad-key".into();
        st.start_dislocker_mount_async();
        st.ddrescue_src = "bad;path".into();
        st.start_ddrescue_clone_async();
        st.wim_file_path = "Z:\\missing_999.wim".into();
        st.deploy_windows_wim_async();
        wait_idle(&st);

        // Cover remaining parser, validator, format, firmware, and busy re-entrancy branches
        let eds = parse_wim_editions(
            "Name: OrphanNoIndex\nIndex: 1\nName:   \nIndex: 2\nName: Win10 Pro\n",
        );
        assert_eq!(eds.len(), 1);
        assert_eq!(eds[0].index, 2);
        assert_eq!(eds[0].name, "Win10 Pro");
        assert!(build_chntpw_unlock_cmd("/mnt/win", "!!!").is_err());
        assert!(fmt_cmd_output(Ok(make_mock_output(true, "", ""))).contains("Hoàn tất"));
        assert!(fmt_cmd_output(Err("boom".into())).contains("Lỗi thực thi"));
        #[cfg(target_os = "windows")]
        assert!(
            run_win_deploy("Z:\\no_such_install_999.wim", 1, 'W', None, false, None)
                .contains("Không tìm thấy")
        );
        #[cfg(not(target_os = "windows"))]
        assert!(!run_win_deploy("/nonexistent/install.wim", 1, 'W', None, false, None).is_empty());
        assert!(!run_wim_capture('W', "Z:\\cap.wim").is_empty());

        let clean_mnt = std::env::temp_dir().join(format!("khc_chntpw_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&clean_mnt);
        st.linux_win_mount = clean_mnt.to_string_lossy().into_owned();
        st.sam_username = "!!!".into();
        st.start_chntpw_unlock_async();
        st.sam_username = "Administrator".into();
        st.start_chntpw_unlock_async();
        wait_idle(&st);
        let _ = std::fs::remove_dir_all(&clean_mnt);

        st.boot_repair_win_drive = "C".into();
        st.boot_repair_efi_drive = "".into();
        st.boot_repair_mode = "UEFI".into();
        st.repair_windows_boot_async();
        wait_idle(&st);
        st.boot_repair_mode = "BIOS".into();
        st.repair_windows_boot_async();
        wait_idle(&st);
        st.wim_file_path = tmp_w.to_string_lossy().into_owned();
        st.wim_inject_drivers = false;
        st.deploy_windows_wim_async();
        wait_idle(&st);

        // Busy re-entrancy guards (with valid non-empty paths!)
        st.wim_file_path = tmp_w.to_string_lossy().into_owned();
        st.wim_apply_drive = "W".into();
        st.confirm_dangerous_op = true;
        lock_mut(&st.shared).busy = true;
        st.inspect_wim_editions_async();
        st.deploy_windows_wim_async();
        st.capture_wim_backup_async();
        st.apply_wim_restore_async();
        lock_mut(&st.shared).busy = false;

        // Empty-path & invalid-drive guards & run_boot_repair / run_win_deploy / run_wim_capture extra branches
        st.wim_apply_drive = "123".into();
        st.wim_capture_drive = "123".into();
        st.capture_wim_backup_async();
        st.apply_wim_restore_async();
        st.deploy_windows_wim_async();
        st.wim_apply_drive = "W".into();
        st.wim_capture_drive = "C".into();
        st.wim_file_path = "".into();
        st.inspect_wim_editions_async();
        st.capture_wim_backup_async();
        st.apply_wim_restore_async();
        st.deploy_windows_wim_async();
        st.bcd_backup_path = "".into();
        st.backup_bcd_async();
        st.restore_bcd_async();
        st.driver_export_dir = "".into();
        st.export_drivers_async(false);
        st.linux_win_mount = "".into();
        st.auto_mount_windows_ntfs_async();
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "fail")));
        let _ = run_boot_repair('C', Some('S'), "ALL");
        let _ = run_boot_repair('C', None, "UEFI");
        set_test_cmd_mock(|_, _| Err("bootsect err".into()));
        let _ = run_boot_repair('C', None, "ALL");
        let _ = run_win_deploy(
            &tmp_w.to_string_lossy(),
            1,
            'W',
            None,
            false,
            Some("Z:\\drv_999"),
        );
        let _ = run_wim_capture('W', "");
        let _ = scan_linux_block_partitions();

        // Offline Registry BSOD service/driver disabler validation + mocked execution
        assert!(is_valid_service_name("nvlddmkm"));
        assert!(is_valid_service_name("iaStorVD_1.0"));
        assert!(!is_valid_service_name(""));
        assert!(!is_valid_service_name("bad;rm -rf"));
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "HOAN TAT: Da tat 'nvlddmkm'", "")));
        st.confirm_dangerous_op = false;
        st.disable_offline_service_async();
        st.confirm_dangerous_op = true;
        st.offline_win_drive = "123".into();
        st.list_offline_boot_drivers_async();
        st.disable_offline_service_async();
        st.offline_win_drive = "C".into();
        st.offline_reg_service = "bad;svc".into();
        st.disable_offline_service_async();
        st.offline_reg_service = "nvlddmkm".into();
        st.list_offline_boot_drivers_async();
        wait_idle(&st);
        st.disable_offline_service_async();
        wait_idle(&st);
        #[cfg(target_os = "windows")]
        assert!(st.output().contains("nvlddmkm"));
        #[cfg(not(target_os = "windows"))]
        assert!(!st.output().is_empty());

        // OEM Edition Matcher + BIOS OEM Detection + Fix Boot Pro (+ VMD/NVMe driver injection)
        let eds = vec![
            WimEdition {
                index: 1,
                name: "Windows 11 Home".into(),
            },
            WimEdition {
                index: 2,
                name: "Windows 11 Home Single Language".into(),
            },
            WimEdition {
                index: 3,
                name: "Windows 11 Education".into(),
            },
            WimEdition {
                index: 6,
                name: "Windows 11 Pro".into(),
            },
            WimEdition {
                index: 7,
                name: "Windows 11 Enterprise".into(),
            },
        ];
        assert_eq!(
            match_oem_edition_index(&eds, "OEM_DM: CoreSingleLanguage"),
            Some(2)
        );
        assert_eq!(match_oem_edition_index(&eds, "OEM_DM: Core"), Some(1));
        assert_eq!(
            match_oem_edition_index(&eds, "OEM_DM: Professional"),
            Some(6)
        );
        assert_eq!(match_oem_edition_index(&eds, "Education"), Some(3));
        assert_eq!(match_oem_edition_index(&eds, "Enterprise"), Some(7));
        assert_eq!(match_oem_edition_index(&eds, "Unknown"), None);

        st.seed_test_ui_data();
        set_test_cmd_mock(|_, _| {
            Ok(make_mock_output(
                true,
                "BIOS OEM Edition : Professional",
                "",
            ))
        });
        st.detect_oem_edition_async();
        wait_idle(&st);
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "BIOS OEM Edition : Unknown", "")));
        st.detect_oem_edition_async();
        wait_idle(&st);

        st.confirm_dangerous_op = false;
        st.repair_boot_pro_with_drivers_async();
        st.confirm_dangerous_op = true;
        st.boot_repair_win_drive = "123".into();
        st.repair_boot_pro_with_drivers_async();
        st.boot_repair_win_drive = "C".into();
        st.boot_repair_mode = "UEFI".into();
        st.driver_export_dir = std::env::temp_dir().to_string_lossy().into_owned();
        st.repair_boot_pro_with_drivers_async();
        wait_idle(&st);
        st.boot_repair_mode = "BIOS".into();
        st.driver_export_dir = String::new();
        st.repair_boot_pro_with_drivers_async();
        wait_idle(&st);
        st.boot_repair_mode = "ALL".into();
        st.repair_boot_pro_with_drivers_async();
        wait_idle(&st);

        let _ = std::fs::remove_file(&tmp_w);
        clear_test_cmd_mock();
    }
}
