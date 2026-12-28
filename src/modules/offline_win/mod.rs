mod commands;
mod commands_repair;
mod uefi_boot;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests;

pub use uefi_boot::UefiBootEntry;

use crate::modules::platform::{default_user_dir, lock_mut};
#[cfg(target_os = "linux")]
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
use crate::modules::rescue::sanitize_drive_letter;
use commands::{
    is_valid_dism_package_name, query_bios_oem_edition, run_auto_diagnose_windows, run_bcd_export,
    run_bcd_import, run_bitlocker_status, run_bitlocker_turn_off, run_bitlocker_unlock,
    run_blank_offline_sam_password, run_boot_repair, run_boot_repair_pro,
    run_delete_offline_startup, run_disable_hello_pin_offline, run_disable_offline_service,
    run_domain_rescue_shell, run_enable_builtin_admin_sam, run_export_drivers,
    run_fix_bsod_7b_storage, run_inspect_regback, run_install_hdd_boot, run_list_accounts,
    run_list_boot_entries, run_list_offline_boot_drivers, run_list_offline_sam_users,
    run_list_offline_startup, run_list_offline_updates, run_list_uefi_firmware_entries,
    run_mount_virtual_image, run_offline_chkdsk, run_offline_defender_scan, run_offline_sfc_dism,
    run_prep_uefi_blank_disk, run_reboot_to_firmware, run_reclaim_offline_c_space,
    run_remove_offline_update, run_repair_winlogon_shell, run_rescue_shell_cmd,
    run_restore_account_pin_backup, run_restore_regback, run_set_uefi_boot_path,
    run_set_uefi_bootnext, run_unlock_offline_sam_user, run_wim_apply, run_wim_capture,
    run_wim_info, run_win_deploy,
};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "linux")]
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

/// Maps BIOS ACPI MSDM OEM edition description (e.g. "CoreSingleLanguage", "Professional", "Core")
/// to the closest matching WIM/ESD Edition index.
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

#[derive(Default)]
struct SharedOffline {
    busy: bool,
    output: Arc<str>,
    wim_editions: Vec<WimEdition>,
    uefi_entries: Vec<UefiBootEntry>,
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
    pub hdd_boot_drive: String,
    pub hdd_boot_wim: String,
    pub hdd_boot_sdi: String,

    // 3) WinDeploy (.WIM/.ESD Windows Installer — WinNTSetup / DISM++ replacement)
    pub wim_capture_drive: String,
    pub wim_file_path: String,
    pub wim_apply_drive: String,
    pub wim_selected_index: u32,
    pub wim_bypass_win11: bool,
    pub wim_inject_drivers: bool,
    pub confirm_dangerous_op: bool,

    // 4) Driver Harvester, Virtual Image Mount (.vhd/.vhdx/.iso) & Offline Registry BSOD Rescue
    pub driver_export_dir: String,
    pub virtual_image_path: String,
    pub offline_win_drive: String,
    pub offline_reg_service: String,
    pub offline_startup_name: String,
    pub offline_sam_user: String,
    pub offline_update_pkg: String,
    pub uefi_efi_path: String,
    pub prep_blank_disk_num: u32,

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
            hdd_boot_drive: "C".to_string(),
            hdd_boot_wim: "D:\\sources\\boot.wim".to_string(),
            hdd_boot_sdi: "D:\\boot\\boot.sdi".to_string(),
            wim_capture_drive: "C".to_string(),
            wim_file_path: default_user_dir("KHC Boot-WinBackup.wim"),
            wim_apply_drive: "W".to_string(),
            wim_selected_index: 1,
            wim_bypass_win11: true,
            wim_inject_drivers: false,
            confirm_dangerous_op: false,
            driver_export_dir: default_user_dir("KHC Boot-Drivers"),
            virtual_image_path: String::new(),
            offline_win_drive: "C".to_string(),
            offline_reg_service: String::new(),
            offline_startup_name: String::new(),
            offline_sam_user: "Administrator".to_string(),
            offline_update_pkg: String::new(),
            uefi_efi_path: "\\EFI\\ubuntu\\grubx64.efi".to_string(),
            prep_blank_disk_num: 1,
            linux_win_mount: "/mnt/win".to_string(),
            sam_username: "Administrator".to_string(),
            linux_bl_dev: "/dev/nvme0n1p3".to_string(),
            ddrescue_src: "/dev/sda".to_string(),
            ddrescue_dst: "/mnt/backup/disk.img".to_string(),
            detected_linux_parts: Vec::new(),
            shared: Arc::new(Mutex::new(SharedOffline {
                busy: false,
                output: Arc::from("Sẵn sàng Cài Windows (.WIM/.ESD), Sửa Boot UEFI/Legacy, Mở khóa BitLocker, Sao lưu BCD & Trích xuất Driver."),
                wim_editions: Vec::new(),
                uefi_entries: Vec::new(),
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

    pub fn output(&self) -> Arc<str> {
        self.shared
            .lock()
            .map(|g| Arc::clone(&g.output))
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
            g.output = Arc::from(format!(
                "Đang đọc danh sách bản Windows (Index) từ {wim}..."
            ));
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let raw = run_wim_info(&wim);
            let editions = parse_wim_editions(&raw);
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.wim_editions = editions;
                g.output = Arc::from(raw);
            }
        }));
    }

    pub fn repair_windows_boot_async(&self) {
        if !self.confirm_dangerous_op {
            {
                let mut g = lock_mut(&self.shared);
                g.output = Arc::from(
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi sửa Boot Windows (bcdboot).",
                );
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
                g.output = Arc::from(
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi chạy Sửa Boot Pro (+ Bơm Driver).",
                );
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
                g.output = Arc::from("Mã BootNext UEFI phải gồm đúng 4 ký tự hex (ví dụ: 0001).");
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
                g.output = Arc::from(
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi khởi động lại vào BIOS/UEFI.",
                );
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
                g.output =
                    Arc::from("CHẶN AN TOÀN: hãy tick xác nhận trước khi cài Windows (.WIM/.ESD).");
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
        self.spawn_task_boxed(start_msg, Box::new(task));
    }

    #[inline(never)]
    fn spawn_task_boxed(&self, start_msg: String, task: Box<dyn FnOnce() -> String + Send>) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.output = Arc::from(start_msg);
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let out = task();
            {
                let mut g = lock_mut(&shared);
                g.busy = false;
                g.output = Arc::from(out);
            }
        }));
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
                g.output = Arc::from("Không phát hiện phân vùng block nào (/dev/...).");
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.detected_linux_parts = scan_linux_block_partitions();
            let mut g = lock_mut(&self.shared);
            g.output = Arc::from("Quét phân vùng /dev/... hoạt động trực tiếp trong KHC-Boot-Live.iso (Linux Rescue OS).");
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
                    Arc::from("CHẶN AN TOÀN: hãy tick xác nhận trước khi sửa tệp SAM (chntpw).");
            }
            return;
        }
        let mnt = self.linux_win_mount.trim().to_string();
        if crate::modules::partition_pro::is_windows_hibernated_dirty(std::path::Path::new(&mnt)) {
            {
                let mut g = lock_mut(&self.shared);
                g.output = Arc::from(format!(
                    "CHẶN AN TOÀN: Phát hiện hiberfil.sys tại {mnt}! Không sửa SAM khi Windows đang Hibernate để tránh hỏng NTFS."
                ));
            }
            return;
        }
        let cmd = match build_chntpw_unlock_cmd(&mnt, &self.sam_username) {
            Ok(c) => c,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.output = Arc::from(e);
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
                    g.output = Arc::from(e);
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
                g.output = Arc::from(
                    "CHẶN AN TOÀN: hãy tick xác nhận trước khi chạy ddrescue ghi tệp đích.",
                );
            }
            return;
        }
        let cmd = match build_ddrescue_cmd(&self.ddrescue_src, &self.ddrescue_dst) {
            Ok(c) => c,
            Err(e) => {
                {
                    let mut g = lock_mut(&self.shared);
                    g.output = Arc::from(e);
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
                g.output = Arc::from("Ký tự ổ BitLocker không hợp lệ (nhập 1 chữ cái A-Z).");
            }
            return;
        };
        let key = std::mem::take(&mut self.recovery_key);
        if !is_valid_bitlocker_key(&key) {
            {
                let mut g = lock_mut(&self.shared);
                g.output = Arc::from("Mã khôi phục BitLocker phải gồm đúng 48 chữ số dạng 123456-123456-... (8 nhóm 6 số).");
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
                g.output = Arc::from("CHẶN AN TOÀN: hãy tick xác nhận trước khi khôi phục BCD.");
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
                g.output = Arc::from("CHẶN AN TOÀN: hãy tick xác nhận trước khi bung ảnh .WIM.");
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
            g.output = Arc::from("CHẶN AN TOÀN: hãy tick xác nhận trước khi tắt Driver/Service trong Registry Offline.");
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        let svc = self.offline_reg_service.trim().to_string();
        if !is_valid_service_name(&svc) {
            let mut g = lock_mut(&self.shared);
            g.output = Arc::from(
                "Tên Service/Driver không hợp lệ (chỉ cho phép chữ, số, _, -, . tối đa 64 ký tự)!",
            );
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

    pub fn uefi_entries_snapshot(&self) -> Vec<UefiBootEntry> {
        lock_mut(&self.shared).uefi_entries.clone()
    }

    /// Query structured UEFI Firmware Boot Entries (`bcdedit /enum firmware` / `efibootmgr`).
    pub fn refresh_uefi_entries_async(&self) {
        {
            let mut g = lock_mut(&self.shared);
            if g.busy {
                return;
            }
            g.busy = true;
            g.output = Arc::from("Đang đọc danh sách mục khởi động UEFI Firmware...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let res = uefi_boot::list_uefi_boot_entries();
            let mut g = lock_mut(&shared);
            g.busy = false;
            match res {
                Ok(list) => {
                    g.output = Arc::from(format!(
                        "Tìm thấy {} mục khởi động UEFI Firmware (có thể chọn Boot kế tiếp hoặc đặt mặc định).",
                        list.len()
                    ));
                    g.uefi_entries = list;
                }
                Err(e) => {
                    g.uefi_entries.clear();
                    g.output = Arc::from(format!("Lỗi đọc UEFI Firmware: {e}"));
                }
            }
        }));
    }

    /// Set a specific UEFI boot entry as one-shot BootNext or first default BootOrder.
    pub fn set_uefi_entry_target_async(&self, entry_id: &str, one_shot: bool) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi thay đổi thứ tự khởi động UEFI.",
            );
            return;
        }
        let id = entry_id.trim().to_string();
        if id.is_empty() {
            return;
        }
        self.spawn_task(
            format!("Đang cập nhật mục UEFI {id} (one_shot={one_shot})..."),
            move || match uefi_boot::set_uefi_boot_target(&id, one_shot) {
                Ok(msg) => msg,
                Err(e) => e,
            },
        );
    }

    /// Turn off BitLocker encryption on an unlocked drive (`manage-bde -off`).
    pub fn turn_off_bitlocker_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi tắt mã hóa BitLocker (giải mã ổ đĩa).",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.bitlocker_drive) else {
            lock_mut(&self.shared).output = Arc::from("Ký tự ổ đĩa BitLocker không hợp lệ.");
            return;
        };
        self.spawn_task(
            format!("Đang tắt mã hóa BitLocker trên ổ {drv}: (manage-bde -off)..."),
            move || run_bitlocker_turn_off(drv),
        );
    }

    /// Mount or Unmount a `.vhd` / `.vhdx` / `.iso` virtual image (read-only safe in WinPE).
    pub fn mount_virtual_image_async(&self, unmount: bool) {
        let path = self.virtual_image_path.trim().to_string();
        if path.is_empty() {
            lock_mut(&self.shared).output =
                Arc::from("Hãy nhập đường dẫn tệp .vhd, .vhdx hoặc .iso cần gắn/gỡ.");
            return;
        }
        self.spawn_task(
            format!(
                "Đang {} tệp ảnh ảo {path}...",
                if unmount {
                    "gỡ (Unmount)"
                } else {
                    "gắn (Mount)"
                }
            ),
            move || run_mount_virtual_image(&path, unmount),
        );
    }

    /// List offline Windows Startup/Autoruns (`SOFTWARE\Microsoft\Windows\CurrentVersion\Run`).
    pub fn list_offline_startup_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang đọc danh sách Startup/Autoruns từ {drv}:\\Windows\\System32\\config\\SOFTWARE..."),
            move || run_list_offline_startup(drv),
        );
    }

    /// Inspect Windows Registry `RegBack` folder for valid offline hive backups.
    pub fn inspect_regback_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang kiểm tra kho dự phòng Registry RegBack trên ổ {drv}:\\..."),
            move || run_inspect_regback(drv),
        );
    }

    /// Delete a specific Startup/Autorun entry from offline `SOFTWARE\...\Run` hive.
    pub fn delete_offline_startup_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi xóa mục Startup trong Registry Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        let name = self.offline_startup_name.trim().to_string();
        if !is_valid_service_name(&name) {
            lock_mut(&self.shared).output = Arc::from(
                "Tên mục Startup không hợp lệ (chỉ cho phép chữ, số, _, -, . tối đa 64 ký tự)!",
            );
            return;
        }
        self.spawn_task(
            format!("Đang xóa mục Startup '{name}' trong SOFTWARE hive ổ {drv}:\\..."),
            move || run_delete_offline_startup(drv, &name),
        );
    }

    /// List local user accounts inside offline Windows `SAM` hive (WinPE-native).
    pub fn list_offline_sam_users_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!(
                "Đang đọc danh sách tài khoản Local từ {drv}:\\Windows\\System32\\config\\SAM..."
            ),
            move || run_list_offline_sam_users(drv),
        );
    }

    /// Unlock & enable a disabled/locked local user account directly inside offline `SAM` hive (WinPE-native).
    pub fn unlock_offline_sam_user_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi mở khóa tài khoản trong SAM Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        let user = self.offline_sam_user.trim().to_string();
        if !is_valid_service_name(&user) {
            lock_mut(&self.shared).output = Arc::from(
                "Tên tài khoản Local không hợp lệ (chỉ cho phép chữ, số, _, -, . tối đa 64 ký tự)!",
            );
            return;
        }
        self.spawn_task(
            format!("Đang mở khóa & bật tài khoản '{user}' trong SAM Offline ổ {drv}:\\..."),
            move || run_unlock_offline_sam_user(drv, &user),
        );
    }

    /// Blank (clear) a local account password directly in offline Windows `SAM` hive (WinPE-native, auto-backs up SAM).
    pub fn blank_offline_sam_password_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi xóa trắng mật khẩu trong SAM Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        let user = self.offline_sam_user.trim().to_string();
        if !is_valid_service_name(&user) {
            lock_mut(&self.shared).output = Arc::from(
                "Tên tài khoản Local không hợp lệ (chỉ cho phép chữ, số, _, -, . tối đa 64 ký tự)!",
            );
            return;
        }
        self.spawn_task(
            format!("Đang xóa trắng mật khẩu tài khoản '{user}' trong SAM Offline ổ {drv}:\\ (có sao lưu SAM.khc_bak)..."),
            move || run_blank_offline_sam_password(drv, &user),
        );
    }

    /// Enable & unlock built-in hidden Administrator (RID 0x01F4) in offline SAM (safe for Microsoft Account / PIN PCs).
    pub fn enable_builtin_admin_sam_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi bật tài khoản Administrator ẩn trong SAM Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang bật & mở khóa Administrator ẩn (RID 0x01F4) ổ {drv}:\\ (giữ nguyên Microsoft Account/PIN)..."),
            move || run_enable_builtin_admin_sam(drv),
        );
    }

    /// Disable forced Windows Hello PIN / Passwordless login & archive `Ngc` to `Ngc.khc_bak`
    /// (safe for Win 10/11 Microsoft Account PCs, with 1-click restore).
    pub fn disable_hello_pin_offline_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi gỡ khóa Windows Hello PIN / Passwordless Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang tắt ép đăng nhập Windows Hello PIN & sao lưu Ngc ổ {drv}:\\..."),
            move || run_disable_hello_pin_offline(drv),
        );
    }

    /// Enables (`restore=false`) or cleanly restores (`restore=true`) the temporary SYSTEM Rescue Shell
    /// (`utilman.exe`) for locked Windows Server / Domain-joined PCs.
    pub fn domain_rescue_shell_async(&self, restore: bool) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi bật/hoàn tác Rescue Shell cho Windows Server/Domain.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        let label = if restore {
            format!("Đang hoàn tác utilman.exe gốc trên ổ {drv}:\\...")
        } else {
            format!(
                "Đang bật SYSTEM Rescue Shell (Win+U) cho Windows Server/Domain trên ổ {drv}:\\..."
            )
        };
        self.spawn_task(label, move || run_domain_rescue_shell(drv, restore));
    }

    /// Restore backed-up `SAM.khc_bak`, `SOFTWARE.khc_pin_bak`, and `Ngc.khc_bak` cleanly.
    pub fn restore_account_pin_backup_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi hoàn tác bản sao lưu SAM & Windows Hello PIN.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang hoàn tác SAM & Windows Hello PIN về nguyên trạng trên ổ {drv}:\\..."),
            move || run_restore_account_pin_backup(drv),
        );
    }

    /// List installed Windows Update packages on an offline Windows partition (`DISM /Get-Packages`).
    pub fn list_offline_updates_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang đọc danh sách gói Windows Update Offline trên ổ {drv}:\\..."),
            move || run_list_offline_updates(drv),
        );
    }

    /// Remove a faulty Windows Update package from an offline Windows partition (`DISM /Remove-Package`).
    pub fn remove_offline_update_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi gỡ gói Windows Update Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        let pkg = self.offline_update_pkg.trim().to_string();
        if !is_valid_dism_package_name(&pkg) {
            lock_mut(&self.shared).output = Arc::from(
                "Tên gói Windows Update không hợp lệ (chỉ cho phép chữ, số, _, -, ., ~ tối đa 160 ký tự)!",
            );
            return;
        }
        self.spawn_task(
            format!("Đang gỡ gói Windows Update '{pkg}' trên ổ {drv}:\\ (DISM /Remove-Package)..."),
            move || run_remove_offline_update(drv, &pkg),
        );
    }

    /// Run Offline `SFC /SCANNOW /OFFWINDIR` + `DISM /Cleanup-Image /RestoreHealth` from WinPE.
    pub fn run_offline_sfc_dism_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi chạy SFC/DISM sửa hệ thống Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang chạy SFC Offline + DISM RestoreHealth cho ổ {drv}:\\..."),
            move || run_offline_sfc_dism(drv),
        );
    }

    /// 1-Click Offline Windows Boot & BSOD Auto-Diagnostics (read-only).
    pub fn auto_diagnose_windows_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang tự động chẩn đoán lỗi Windows Offline trên ổ {drv}:\\..."),
            move || run_auto_diagnose_windows(drv),
        );
    }

    /// Run `chkdsk <drv>: /f /x` 1-click NTFS dirty/corruption repair from WinPE.
    pub fn run_offline_chkdsk_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output =
                Arc::from("CHẶN AN TOÀN: hãy tick xác nhận trước khi chạy chkdsk /f /x.");
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang sửa lỗi hệ thống tệp NTFS (chkdsk {drv}: /f /x)..."),
            move || run_offline_chkdsk(drv),
        );
    }

    /// Restore valid Registry hives from `RegBack` (with automatic pre-restore backup).
    pub fn restore_regback_async(&self, dry_run: bool) {
        if !dry_run && !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi khôi phục Registry từ RegBack.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!(
                "Đang {} khôi phục Registry RegBack cho ổ {drv}:\\...",
                if dry_run {
                    "mô phỏng"
                } else {
                    "thực hiện"
                }
            ),
            move || run_restore_regback(drv, dry_run),
        );
    }

    /// Install KHC Boot WinPE onto internal HDD BCD menu (boot WinPE without USB stick).
    pub fn install_hdd_boot_async(&self, dry_run: bool) {
        if !dry_run && !self.confirm_dangerous_op {
            lock_mut(&self.shared).output =
                Arc::from("CHẶN AN TOÀN: hãy tick xác nhận trước khi cài HDD Boot WinPE vào BCD.");
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.hdd_boot_drive) else {
            lock_mut(&self.shared).output = Arc::from("Ký tự ổ đĩa cài HDD Boot không hợp lệ.");
            return;
        };
        let wim = self.hdd_boot_wim.trim().to_string();
        let sdi = self.hdd_boot_sdi.trim().to_string();
        if wim.is_empty() || sdi.is_empty() {
            return;
        }
        self.spawn_task(
            format!(
                "Đang {} cài HDD Boot WinPE trên {drv}:\\KHC-Boot\\...",
                if dry_run { "mô phỏng" } else { "ghi" }
            ),
            move || run_install_hdd_boot(drv, &wim, &sdi, dry_run),
        );
    }

    /// 1-Click BSOD `0x7B / INACCESSIBLE_BOOT_DEVICE` cure (enables AHCI/NVMe/VMD Boot Start=0).
    pub fn fix_bsod_7b_storage_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi sửa BSOD 7B (AHCI/NVMe/VMD) trong SYSTEM Offline.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang bật AHCI/NVMe/VMD (Start=0) sửa BSOD 7B trên ổ {drv}:\\..."),
            move || run_fix_bsod_7b_storage(drv),
        );
    }

    /// 1-Click Black-Screen / Locker Malware cure (restores Shell=explorer.exe & default Userinit).
    pub fn repair_winlogon_shell_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi khôi phục Shell/Userinit mặc định.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang khôi phục Shell/Userinit mặc định trên ổ {drv}:\\..."),
            move || run_repair_winlogon_shell(drv),
        );
    }

    /// List UEFI NVRAM firmware boot entries (`bcdedit /enum firmware`).
    pub fn list_uefi_firmware_entries_async(&self) {
        self.spawn_task(
            "Đang đọc danh sách UEFI Firmware Boot Entries (bcdedit /enum firmware)...".to_string(),
            run_list_uefi_firmware_entries,
        );
    }

    /// Set custom UEFI `.efi` boot path (e.g. `\EFI\ubuntu\grubx64.efi` to rescue Dual-Boot Linux GRUB2).
    pub fn set_uefi_boot_path_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi đổi đường dẫn boot UEFI (.efi).",
            );
            return;
        }
        let path = self.uefi_efi_path.trim().to_string();
        self.spawn_task(
            format!("Đang đặt đường dẫn UEFI Boot Manager -> {path}..."),
            move || run_set_uefi_boot_path(&path),
        );
    }

    /// Prepare a blank SSD for UEFI GPT Windows installation (EFI 260MB S: + MSR 16MB + Windows NTFS W:).
    pub fn prep_uefi_blank_disk_async(&self) {
        if !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận (sẽ xóa sạch Disk đích) trước khi chuẩn bị ổ trắng UEFI.",
            );
            return;
        }
        let d = self.prep_blank_disk_num;
        self.spawn_task(
            format!("Đang chuẩn bị ổ trắng Disk {d} chuẩn UEFI GPT (EFI S: + Windows W:)..."),
            move || run_prep_uefi_blank_disk(d),
        );
    }

    /// Run offline Windows Defender custom scan (`MpCmdRun.exe`) on the selected Windows partition.
    pub fn run_offline_defender_scan_async(&self) {
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!("Đang quét virus Offline (Windows Defender) trên ổ {drv}:\\..."),
            move || run_offline_defender_scan(drv),
        );
    }

    /// 1-Click Offline `C:\` space reclaim (`dry_run=true` previews MB/GB; `dry_run=false` cleans system temp/pagefile/hiberfil).
    pub fn reclaim_offline_c_space_async(&self, dry_run: bool) {
        if !dry_run && !self.confirm_dangerous_op {
            lock_mut(&self.shared).output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận trước khi xóa rác hệ thống (pagefile/hiberfil/Temp) giải phóng ổ C.",
            );
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.offline_win_drive) else {
            return;
        };
        self.spawn_task(
            format!(
                "Đang {} giải phóng dung lượng ổ {drv}:\\ Offline...",
                if dry_run {
                    "tính thử"
                } else {
                    "dọn sạch"
                }
            ),
            move || run_reclaim_offline_c_space(drv, dry_run),
        );
    }
}
