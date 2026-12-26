use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
#[cfg(target_os = "windows")]
use std::path::PathBuf;
use std::time::Duration;

pub(super) fn fmt_cmd_output(res: Result<std::process::Output, String>) -> String {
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

pub(super) fn run_bitlocker_status() -> String {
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

pub(super) fn run_bitlocker_unlock(drive: char, key: &str) -> String {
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

pub(super) fn run_bitlocker_turn_off(drive: char) -> String {
    crate::modules::platform::append_app_log(
        "BITLOCKER_OFF",
        &format!("Turn off BitLocker decryption requested on {drive}:"),
    );
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("manage-bde");
        cmd.args(["-off", &format!("{drive}:")]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = drive;
        "Tắt mã hóa BitLocker (manage-bde -off) chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

/// Build safe `bcdedit` command plan to register KHC Boot WinPE on internal HDD (no USB needed).
pub(super) fn build_hdd_boot_plan(drive: char) -> Vec<Vec<String>> {
    let drv = drive.to_ascii_uppercase();
    let dev = format!("ramdisk=[{drv}:]\\KHC-Boot\\boot.wim,{{ramdiskoptions}}");
    vec![
        vec![
            "/create".into(),
            "{ramdiskoptions}".into(),
            "/d".into(),
            "KHC Boot Ramdisk".into(),
        ],
        vec![
            "/set".into(),
            "{ramdiskoptions}".into(),
            "ramdisksdidevice".into(),
            format!("partition={drv}:"),
        ],
        vec![
            "/set".into(),
            "{ramdiskoptions}".into(),
            "ramdisksdipath".into(),
            "\\KHC-Boot\\boot.sdi".into(),
        ],
        vec![
            "/create".into(),
            "/d".into(),
            "KHC Boot WinPE".into(),
            "/application".into(),
            "osloader".into(),
        ],
        vec!["/set".into(), "{ID}".into(), "device".into(), dev.clone()],
        vec!["/set".into(), "{ID}".into(), "osdevice".into(), dev],
        vec![
            "/set".into(),
            "{ID}".into(),
            "path".into(),
            "\\windows\\system32\\boot\\winload.efi".into(),
        ],
        vec![
            "/set".into(),
            "{ID}".into(),
            "systemroot".into(),
            "\\windows".into(),
        ],
        vec![
            "/set".into(),
            "{ID}".into(),
            "detecthal".into(),
            "yes".into(),
        ],
        vec!["/set".into(), "{ID}".into(), "winpe".into(), "yes".into()],
        vec!["/displayorder".into(), "{ID}".into(), "/addlast".into()],
    ]
}

pub(super) fn run_install_hdd_boot(
    drive: char,
    wim_src: &str,
    sdi_src: &str,
    dry_run: bool,
) -> String {
    let drv = drive.to_ascii_uppercase();
    let plan = build_hdd_boot_plan(drv);
    if dry_run {
        let preview = plan
            .iter()
            .map(|a| format!("bcdedit {}", a.join(" ")))
            .collect::<Vec<_>>()
            .join("\n");
        return format!(
            "MÔ PHỎNG CÀI HDD BOOT (ổ {drv}:\\KHC-Boot\\ — chưa ghi gì):\nNguồn WIM: {wim_src}\nNguồn SDI: {sdi_src}\n{preview}"
        );
    }
    crate::modules::platform::append_app_log(
        "HDD_BOOT",
        &format!("Install KHC Boot WinPE HDD Boot on {drv}:\\KHC-Boot"),
    );
    #[cfg(target_os = "windows")]
    {
        execute_hdd_boot_windows(drv, wim_src, sdi_src, plan)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (wim_src, sdi_src);
        "Cài HDD Boot WinPE vào BCD chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn execute_hdd_boot_windows(
    drv: char,
    wim_src: &str,
    sdi_src: &str,
    plan: Vec<Vec<String>>,
) -> String {
    if !PathBuf::from(wim_src).is_file() || !PathBuf::from(sdi_src).is_file() {
        return format!("Không tìm thấy tệp boot.wim ({wim_src}) hoặc boot.sdi ({sdi_src}).");
    }
    let dst_dir = PathBuf::from(format!("{drv}:\\KHC-Boot"));
    if let Err(e) = std::fs::create_dir_all(&dst_dir) {
        return format!("Không tạo được thư mục {}: {e}", dst_dir.display());
    }
    if let Err(e) = std::fs::copy(wim_src, dst_dir.join("boot.wim")) {
        return format!("Lỗi chép boot.wim: {e}");
    }
    if let Err(e) = std::fs::copy(sdi_src, dst_dir.join("boot.sdi")) {
        return format!("Lỗi chép boot.sdi: {e}");
    }
    let mut created_id = String::new();
    for args in plan {
        let resolved: Vec<String> = args
            .into_iter()
            .map(|a| if a == "{ID}" { created_id.clone() } else { a })
            .collect();
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(&resolved);
        let out = match run_cmd_with_timeout(cmd, Duration::from_secs(15)) {
            Ok(o) => o,
            Err(e) => return format!("Lỗi chạy bcdedit: {e}"),
        };
        let txt = String::from_utf8_lossy(&out.stdout);
        if resolved.iter().any(|a| a == "osloader") {
            if let (Some(s), Some(e)) = (txt.find('{'), txt.find('}')) {
                if e > s {
                    created_id = txt[s..=e].to_string();
                }
            }
            if created_id.is_empty() {
                return format!("Không lấy được GUID mục boot từ bcdedit: {}", txt.trim());
            }
        }
    }
    format!(
        "HOÀN TẤT CÀI HDD BOOT ({created_id}) trên {drv}:\\KHC-Boot\\! Khởi động lại máy để chọn 'KHC Boot WinPE' mà không cần cắm USB."
    )
}

pub(super) fn run_list_boot_entries() -> String {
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

pub(super) fn run_bcd_export(dest: &str) -> String {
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

pub(super) fn run_bcd_import(src: &str) -> String {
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

pub(super) fn run_wim_capture(drive: char, out_wim: &str) -> String {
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

pub(super) fn run_wim_info(in_wim: &str) -> String {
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

pub(super) fn query_bios_oem_edition() -> String {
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

pub(super) fn run_boot_repair_pro(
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

pub(super) fn run_boot_repair(win_drive: char, efi_drive: Option<char>, mode: &str) -> String {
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

pub(super) fn run_set_uefi_bootnext(hex: &str) -> String {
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

pub(super) fn run_reboot_to_firmware() -> String {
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

pub(super) fn run_win_deploy(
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
        let apply_res = run_cmd_with_timeout(cmd, Duration::from_secs(1800));
        let apply_ok = matches!(&apply_res, Ok(o) if o.status.success());
        log.push_str(&fmt_cmd_output(apply_res));
        if !apply_ok {
            log.push_str("\n\nCHẶN AN TOÀN: DISM /Apply-Image thất bại — đã dừng trước khi sửa Registry/BCD!");
            return log;
        }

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
  try {{
    & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassTPMCheck /t REG_DWORD /d 1 /f | Out-Null
    & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassSecureBootCheck /t REG_DWORD /d 1 /f | Out-Null
    & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassRAMCheck /t REG_DWORD /d 1 /f | Out-Null
    & reg.exe add "HKLM\KHC_SYS\Setup\LabConfig" /v BypassCPUCheck /t REG_DWORD /d 1 /f | Out-Null
    Write-Output "Đã ghi LabConfig Bypass TPM/RAM/SecureBoot."
  }} finally {{
    [gc]::Collect(); Start-Sleep -Milliseconds 150
    & reg.exe unload HKLM\KHC_SYS | Out-Null
  }}
}}
if (Test-Path '{soft_hive}') {{
  & reg.exe load HKLM\KHC_SOFT '{soft_hive}' | Out-Null
  try {{
    & reg.exe add "HKLM\KHC_SOFT\Microsoft\Windows\CurrentVersion\OOBE" /v BypassNRO /t REG_DWORD /d 1 /f | Out-Null
    Write-Output "Đã ghi OOBE BypassNRO (bỏ qua đăng nhập tài khoản Microsoft)."
  }} finally {{
    [gc]::Collect(); Start-Sleep -Milliseconds 150
    & reg.exe unload HKLM\KHC_SOFT | Out-Null
  }}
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

pub(super) fn run_wim_apply(in_wim: &str, drive: char) -> String {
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

pub(super) fn run_export_drivers(dest: &str, offline: bool, drv: char) -> String {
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

pub(super) fn run_list_offline_boot_drivers(win_drv: char) -> String {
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

pub(super) fn run_disable_offline_service(win_drv: char, service_name: &str) -> String {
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

pub(super) fn run_list_accounts() -> String {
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

pub(super) fn run_rescue_shell_cmd(label: &str, cmd_str: &str) -> String {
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

/// Validates a `.vhd` / `.vhdx` / `.iso` path before passing to DiskPart or PowerShell (blocks injection).
pub(super) fn validate_mount_image_path(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("Đường dẫn tệp ảnh (.vhd / .vhdx / .iso) đang trống.".to_string());
    }
    if t.chars()
        .any(|c| matches!(c, '"' | '\'' | ';' | '|' | '&' | '`' | '$' | '\r' | '\n'))
    {
        return Err("Đường dẫn chứa ký tự điều khiển không an toàn.".to_string());
    }
    let lower = t.to_ascii_lowercase();
    if !(lower.ends_with(".vhd") || lower.ends_with(".vhdx") || lower.ends_with(".iso")) {
        return Err("Chỉ hỗ trợ gắn tệp định dạng .vhd, .vhdx hoặc .iso.".to_string());
    }
    Ok(t.to_string())
}

pub(super) fn run_mount_virtual_image(raw_path: &str, unmount: bool) -> String {
    let path = match validate_mount_image_path(raw_path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    crate::modules::platform::append_app_log(
        "VIRTUAL_IMAGE",
        &format!(
            "{} virtual image: {path}",
            if unmount { "Unmount" } else { "Mount" }
        ),
    );
    #[cfg(target_os = "windows")]
    {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".iso") {
            let ps = if unmount {
                format!(
                    "$ErrorActionPreference='Stop'; Dismount-DiskImage -ImagePath '{path}'; Write-Output 'Da go (Unmount) ISO: {path}'"
                )
            } else {
                format!(
                    "$ErrorActionPreference='Stop'; $img=Mount-DiskImage -ImagePath '{path}' -PassThru; $vol=$img | Get-Volume; Write-Output (\"Da gan ISO: {path} -> O {{0}}: ({{1}})\" -f $vol.DriveLetter,$vol.FileSystemLabel)"
                )
            };
            let mut cmd = silent_cmd("powershell");
            cmd.args(["-NoProfile", "-Command", &ps]);
            fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
        } else {
            let script_path = std::env::temp_dir().join("khc_boot_vdisk.txt");
            let dp_body = if unmount {
                format!("select vdisk file=\"{path}\"\ndetach vdisk\nexit\n")
            } else {
                format!("select vdisk file=\"{path}\"\nattach vdisk readonly\nexit\n")
            };
            run_diskpart_script_text(&script_path, &dp_body)
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if unmount {
            format!("Gỡ ảnh ảo trên Linux/macOS: sudo umount /mnt/khc_img (tệp: {path})")
        } else {
            format!("Gắn ảnh ảo trên Linux/macOS: sudo mount -o loop,ro \"{path}\" /mnt/khc_img")
        }
    }
}

pub(super) fn run_list_offline_startup(win_drv: char) -> String {
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SOFTWARE");
        let ps = format!(
            "$ErrorActionPreference='Stop'; reg load HKLM\\KHC_OFFLINE_SW '{hive}' | Out-Null; try {{ foreach($sub in @('Microsoft\\Windows\\CurrentVersion\\Run','WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run')){{ $k=\"HKLM:\\KHC_OFFLINE_SW\\$sub\"; if(Test-Path $k){{ Write-Output \"=== $sub ===\"; $p=Get-ItemProperty $k; $p.PSObject.Properties | Where-Object {{ $_.Name -notlike 'PS*' }} | ForEach-Object {{ \"  $($_.Name) = $($_.Value)\" }} }} }} }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SW | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Đọc danh sách Startup Offline (SOFTWARE hive) hỗ trợ trực tiếp trên Windows / WinPE."
            .to_string()
    }
}

/// Inspects a Windows `RegBack` folder for non-empty Registry hive backups (`0xc000021a` rescue).
pub(super) fn inspect_regback_dir(dir: &std::path::Path) -> String {
    if !dir.exists() {
        return format!("Không tìm thấy thư mục RegBack tại {}.", dir.display());
    }
    let hives = ["SYSTEM", "SOFTWARE", "SAM", "SECURITY", "DEFAULT"];
    let mut lines = vec![format!(
        "=== Kiểm tra Registry Backup ({}) ===",
        dir.display()
    )];
    let mut valid = 0usize;
    for h in hives {
        let p = dir.join(h);
        match std::fs::metadata(&p) {
            Ok(m) if m.len() > 0 => {
                valid += 1;
                lines.push(format!("  [SẴN SÀNG] {h:<10} ({} KB)", m.len() / 1024));
            }
            Ok(_) => lines.push(format!("  [TRỐNG 0B] {h:<10}")),
            Err(_) => lines.push(format!("  [KHÔNG CÓ] {h:<10}")),
        }
    }
    if valid > 0 {
        lines.push(format!(
            "Kết luận: Có {valid}/5 tệp Registry dự phòng hợp lệ — có thể chép đè lên config\\ để cứu lỗi BAD_SYSTEM_CONFIG_INFO / 0xc000021a."
        ));
    } else {
        lines.push(
            "Kết luận: Windows 10/11 mặc định không tự tạo RegBack (0 byte). Hãy dùng System Restore hoặc tắt Driver BSOD ở trên."
                .to_string(),
        );
    }
    lines.join("\n")
}

pub(super) fn run_inspect_regback(win_drv: char) -> String {
    let dir = std::path::PathBuf::from(format!("{win_drv}:\\Windows\\System32\\config\\RegBack"));
    inspect_regback_dir(&dir)
}

/// Pure-Rust Windows SAM `F`-value binary patcher: clears `ACB_DISABLED` (0x0001) & `ACB_AUTOLOCK` (0x0010)
/// at offset `0x38` and resets `FailedCount` at `0x40` to 0. Returns `Ok(true)` if the account was locked/disabled.
#[cfg(test)]
pub(super) fn patch_sam_f_value_unlock(f_bytes: &mut [u8]) -> Result<bool, String> {
    if f_bytes.len() < 0x44 {
        return Err("Cấu trúc SAM F-value không hợp lệ (nhỏ hơn 68 byte).".to_string());
    }
    let flags = u16::from_le_bytes([f_bytes[0x38], f_bytes[0x39]]);
    let was_locked = (flags & 0x0011) != 0;
    let new_flags = flags & !0x0011;
    f_bytes[0x38..0x3A].copy_from_slice(&new_flags.to_le_bytes());
    f_bytes[0x40..0x42].copy_from_slice(&0u16.to_le_bytes());
    Ok(was_locked)
}

/// Pure-Rust Windows SAM `V`-value binary patcher: zeroes LM hash length (0xA0) & NT hash length (0xAC)
/// so Windows treats the local account password as blank (same mechanism as NTPWEdit/chntpw).
#[cfg(test)]
pub(super) fn patch_sam_v_value_blank_password(v_bytes: &mut [u8]) -> Result<bool, String> {
    if v_bytes.len() < 0xCC {
        return Err("Cấu trúc SAM V-value không hợp lệ (nhỏ hơn 204 byte).".to_string());
    }
    let lm_len = u32::from_le_bytes([v_bytes[0xA0], v_bytes[0xA1], v_bytes[0xA2], v_bytes[0xA3]]);
    let nt_len = u32::from_le_bytes([v_bytes[0xAC], v_bytes[0xAD], v_bytes[0xAE], v_bytes[0xAF]]);
    let had_pass = lm_len > 0 || nt_len > 0;
    v_bytes[0xA0..0xA4].copy_from_slice(&0u32.to_le_bytes());
    v_bytes[0xAC..0xB0].copy_from_slice(&0u32.to_le_bytes());
    Ok(had_pass)
}

pub(super) fn run_blank_offline_sam_password(win_drv: char, username: &str) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_SAM_BLANK_PW",
        &format!("Blank offline SAM password for '{username}' on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SAM");
        let bak = format!("{win_drv}:\\Windows\\System32\\config\\SAM.khc_bak");
        let ps = format!(
            "$ErrorActionPreference='Stop'; if(-not (Test-Path '{bak}')){{ Copy-Item '{hive}' '{bak}' -Force }}; reg load HKLM\\KHC_OFFLINE_SAM '{hive}' | Out-Null; try {{ $nk=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\Names\\{username}', $false); if(-not $nk){{ throw 'Khong tim thay tai khoan {username} trong SAM!' }}; $rid=[int]$nk.GetValueKind(''); $nk.Close(); $ridHex=$rid.ToString('X8'); $uk=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey(\"KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\$ridHex\", $true); if(-not $uk){{ throw \"Khong mo duoc RID $ridHex!\" }}; [byte[]]$f=$uk.GetValue('F'); if($f.Length -ge 68){{ $f[0x38]=$f[0x38] -band 0xEE; $f[0x40]=0; $f[0x41]=0; $uk.SetValue('F', $f, [Microsoft.Win32.RegistryValueKind]::Binary) }}; [byte[]]$v=$uk.GetValue('V'); if($v.Length -lt 204){{ throw 'SAM V-value khong hop le!' }}; for($i=0;$i -lt 4;$i++){{ $v[0xA0+$i]=0; $v[0xAC+$i]=0 }}; $uk.SetValue('V', $v, [Microsoft.Win32.RegistryValueKind]::Binary); $uk.Close(); Write-Output \"HOAN TAT: Da xoa trang mat khau & mo khoa tai khoan '{username}' (RID 0x$ridHex)! Ban sao du phong: {bak}\" }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SAM | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drv, username);
        "Xóa trắng mật khẩu SAM Offline trực tiếp hỗ trợ trên Windows / WinPE (hoặc dùng chntpw trên Linux Live)."
            .to_string()
    }
}

/// Enable, unlock, and blank password for the built-in Windows Administrator account (RID 0x01F4 / 500)
/// directly in the offline `SAM` hive without touching the customer's Microsoft Account / Windows Hello PIN.
pub(super) fn run_enable_builtin_admin_sam(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_SAM_ENABLE_ADMIN",
        &format!("Enable built-in Administrator (RID 0x01F4) on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SAM");
        let bak = format!("{win_drv}:\\Windows\\System32\\config\\SAM.khc_bak");
        let ps = format!(
            "$ErrorActionPreference='Stop'; if(-not (Test-Path '{bak}')){{ Copy-Item '{hive}' '{bak}' -Force }}; reg load HKLM\\KHC_OFFLINE_SAM '{hive}' | Out-Null; try {{ $uk=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\000001F4', $true); if(-not $uk){{ throw 'Khong tim thay tai khoan Administrator mac dinh (RID 000001F4) trong SAM!' }}; [byte[]]$f=$uk.GetValue('F'); if($f.Length -ge 68){{ $f[0x38]=$f[0x38] -band 0xEE; $f[0x40]=0; $f[0x41]=0; $uk.SetValue('F', $f, [Microsoft.Win32.RegistryValueKind]::Binary) }}; [byte[]]$v=$uk.GetValue('V'); if($v.Length -ge 204){{ for($i=0;$i -lt 4;$i++){{ $v[0xA0+$i]=0; $v[0xAC+$i]=0 }}; $uk.SetValue('V', $v, [Microsoft.Win32.RegistryValueKind]::Binary) }}; $uk.Close(); Write-Output \"HOAN TAT: Da bat & mo khoa tai khoan Administrator an (RID 0x01F4) — giu nguyen Microsoft Account/PIN cua khach! Sao luu: {bak}\" }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SAM | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Bật tài khoản Administrator ẩn (RID 0x01F4) trong SAM Offline chỉ hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

/// Builds a safe PowerShell script to disable forced Windows Hello PIN / Passwordless login
/// (`DevicePasswordLessBuildVersion = 0` in offline `SOFTWARE` hive, with `try/finally reg unload`)
/// and archive the locked/corrupt `Ngc` PIN container to `Ngc.khc_bak` so the user can sign in
/// with password or local admin without losing data. Always creates `.khc_pin_bak` before editing.
#[cfg(any(target_os = "windows", test))]
pub(super) fn build_disable_hello_pin_ps(win_drv: char) -> String {
    let sw_hive = format!("{win_drv}:\\Windows\\System32\\config\\SOFTWARE");
    let sw_bak = format!("{win_drv}:\\Windows\\System32\\config\\SOFTWARE.khc_pin_bak");
    let ngc_dir = format!(
        "{win_drv}:\\Windows\\ServiceProfiles\\LocalService\\AppData\\Local\\Microsoft\\Ngc"
    );
    let ngc_bak = format!("{ngc_dir}.khc_bak");
    format!(
        "$ErrorActionPreference='Stop'; \
         if(-not (Test-Path '{sw_hive}')){{ throw 'Khong tim thay SOFTWARE hive tai {sw_hive}!' }}; \
         if(-not (Test-Path '{sw_bak}')){{ Copy-Item '{sw_hive}' '{sw_bak}' -Force }}; \
         reg load HKLM\\KHC_OFFLINE_PIN_SW '{sw_hive}' | Out-Null; \
         try {{ \
           $p='HKLM:\\KHC_OFFLINE_PIN_SW\\Microsoft\\Windows NT\\CurrentVersion\\PasswordLess\\Device'; \
           if(-not (Test-Path $p)){{ New-Item -Path $p -Force | Out-Null }}; \
           Set-ItemProperty -Path $p -Name 'DevicePasswordLessBuildVersion' -Type DWord -Value 0; \
           Write-Output 'Da tat che do ep dang nhap Passwordless/PIN (DevicePasswordLessBuildVersion=0).' \
         }} finally {{ \
           [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_PIN_SW | Out-Null \
         }}; \
         if(Test-Path '{ngc_dir}'){{ \
           if(-not (Test-Path '{ngc_bak}')){{ \
             & takeown.exe /F '{ngc_dir}' /R /D Y 2>$null | Out-Null; \
             & icacls.exe '{ngc_dir}' /grant Administrators:F /T /C /Q 2>$null | Out-Null; \
             Rename-Item -LiteralPath '{ngc_dir}' -NewName 'Ngc.khc_bak' -Force; \
             Write-Output 'Da tam an kho Windows Hello PIN (Ngc -> Ngc.khc_bak) de go ket PIN/0x80090016.' \
           }} else {{ \
             Write-Output 'Da co san ban sao Ngc.khc_bak (giu nguyen ban sao goc).' \
           }} \
         }}; \
         Write-Output 'HOAN TAT: Co the dang nhap bang mat khau/Admin an va bam [Hoan tac SAM & PIN] sau khi cuu du lieu!'"
    )
}

/// Disables forced Windows Hello PIN / Passwordless lock on an offline Windows 10/11 drive
/// with automatic backup (`SOFTWARE.khc_pin_bak` + `Ngc.khc_bak`) for 1-click restoration.
pub(super) fn run_disable_hello_pin_offline(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_DISABLE_HELLO_PIN",
        &format!("Disable Windows Hello PIN / Passwordless on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let ps = build_disable_hello_pin_ps(win_drv);
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(60)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Gỡ khóa Windows Hello PIN / Passwordless Offline chỉ hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

/// Builds a PowerShell script that cleanly restores `SAM.khc_bak`, `SOFTWARE.khc_pin_bak`,
/// and `Ngc.khc_bak` back to their original state after rescue work is finished.
#[cfg(any(target_os = "windows", test))]
pub(super) fn build_restore_account_pin_backup_ps(win_drv: char) -> String {
    let sam_hive = format!("{win_drv}:\\Windows\\System32\\config\\SAM");
    let sam_bak = format!("{sam_hive}.khc_bak");
    let sw_hive = format!("{win_drv}:\\Windows\\System32\\config\\SOFTWARE");
    let sw_bak = format!("{sw_hive}.khc_pin_bak");
    let ngc_dir = format!(
        "{win_drv}:\\Windows\\ServiceProfiles\\LocalService\\AppData\\Local\\Microsoft\\Ngc"
    );
    let ngc_bak = format!("{ngc_dir}.khc_bak");
    format!(
        "$ErrorActionPreference='Stop'; $restored=0; \
         if(Test-Path '{sam_bak}'){{ Copy-Item '{sam_bak}' '{sam_hive}' -Force; Remove-Item '{sam_bak}' -Force; $restored++; Write-Output 'Da hoan tac SAM tu SAM.khc_bak.' }}; \
         if(Test-Path '{sw_bak}'){{ Copy-Item '{sw_bak}' '{sw_hive}' -Force; Remove-Item '{sw_bak}' -Force; $restored++; Write-Output 'Da hoan tac SOFTWARE tu SOFTWARE.khc_pin_bak.' }}; \
         if(Test-Path '{ngc_bak}'){{ \
           if(Test-Path '{ngc_dir}'){{ Remove-Item -LiteralPath '{ngc_dir}' -Recurse -Force -ErrorAction SilentlyContinue }}; \
           Rename-Item -LiteralPath '{ngc_bak}' -NewName 'Ngc' -Force; $restored++; Write-Output 'Da hoan tac kho Windows Hello PIN (Ngc.khc_bak -> Ngc).' \
         }}; \
         if($restored -eq 0){{ Write-Output 'Khong tim thay ban sao luu SAM.khc_bak / SOFTWARE.khc_pin_bak / Ngc.khc_bak nao tren o {win_drv}:\\' }} \
         else {{ Write-Output \"HOAN TAT: Da hoan tac $restored thanh phan ve nguyen trang ban dau!\" }}"
    )
}

/// Builds a PowerShell script to install or cleanly restore a temporary SYSTEM Rescue Shell
/// (`utilman.exe` -> `cmd.exe` with automatic `utilman.exe.khc_bak` backup) for locked
/// Windows Server / Domain-joined PCs where local SAM edits are insufficient.
#[cfg(any(target_os = "windows", test))]
pub(super) fn build_domain_rescue_shell_ps(win_drv: char, restore: bool) -> String {
    let sys32 = format!("{win_drv}:\\Windows\\System32");
    let utilman = format!("{sys32}\\utilman.exe");
    let bak = format!("{sys32}\\utilman.exe.khc_bak");
    let cmd_exe = format!("{sys32}\\cmd.exe");
    if restore {
        format!(
            "$ErrorActionPreference='Stop'; \
             if(-not (Test-Path '{bak}')){{ Write-Output 'Khong tim thay ban sao utilman.exe.khc_bak tren o {win_drv}:\\ (he thong dang o nguyen trang).'; exit 0 }}; \
             & takeown.exe /F '{utilman}' 2>$null | Out-Null; \
             & icacls.exe '{utilman}' /grant Administrators:F /Q 2>$null | Out-Null; \
             Copy-Item '{bak}' '{utilman}' -Force; Remove-Item '{bak}' -Force; \
             Write-Output 'HOAN TAT: Da hoan tac utilman.exe goc (chu ky Microsoft) ve nguyen trang!'"
        )
    } else {
        format!(
            "$ErrorActionPreference='Stop'; \
             if(-not (Test-Path '{utilman}') -or -not (Test-Path '{cmd_exe}')){{ throw 'Khong tim thay utilman.exe hoac cmd.exe trong {sys32}!' }}; \
             & takeown.exe /F '{utilman}' 2>$null | Out-Null; \
             & icacls.exe '{utilman}' /grant Administrators:F /Q 2>$null | Out-Null; \
             if(-not (Test-Path '{bak}')){{ Copy-Item '{utilman}' '{bak}' -Force }}; \
             Copy-Item '{cmd_exe}' '{utilman}' -Force; \
             Write-Output 'HOAN TAT: O man hinh khoa Windows Server/Domain, bam bieu tuong Accessibility (Win+U) de mo CMD SYSTEM (net user / net localgroup). Xong viec bam [Hoan tac Server Shell]!'"
        )
    }
}

/// Enables or restores the temporary SYSTEM Rescue Shell (`utilman.exe`) for Windows Server / Domain recovery.
pub(super) fn run_domain_rescue_shell(win_drv: char, restore: bool) -> String {
    crate::modules::platform::append_app_log(
        if restore {
            "OFFLINE_DOMAIN_SHELL_RESTORE"
        } else {
            "OFFLINE_DOMAIN_SHELL_ENABLE"
        },
        &format!("Domain/Server Rescue Shell restore={restore} on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let ps = build_domain_rescue_shell_ps(win_drv, restore);
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drv, restore);
        "Bật/Hoàn tác Rescue Shell cho Windows Server/Domain chỉ hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

/// Restores backed-up offline SAM, SOFTWARE, and Windows Hello `Ngc` state cleanly.
pub(super) fn run_restore_account_pin_backup(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_RESTORE_SAM_PIN",
        &format!("Restore backed-up SAM/SOFTWARE/Ngc on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let ps = build_restore_account_pin_backup_ps(win_drv);
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(60)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Hoàn tác bản sao lưu SAM & Windows Hello PIN chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

pub(super) fn run_delete_offline_startup(win_drv: char, entry_name: &str) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_STARTUP_DEL",
        &format!("Delete offline startup '{entry_name}' on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SOFTWARE");
        let ps = format!(
            "$ErrorActionPreference='Stop'; reg load HKLM\\KHC_OFFLINE_SW '{hive}' | Out-Null; try {{ $removed=0; foreach($sub in @('Microsoft\\Windows\\CurrentVersion\\Run','WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run')){{ $k=\"HKLM:\\KHC_OFFLINE_SW\\$sub\"; if((Test-Path $k) -and (Get-ItemProperty -Path $k -Name '{entry_name}' -ErrorAction SilentlyContinue)){{ Remove-ItemProperty -Path $k -Name '{entry_name}' -Force; $removed++; Write-Output \"Da xoa '{entry_name}' khoi $sub\" }} }}; if($removed -eq 0){{ Write-Output \"Khong tim thay muc Startup '{entry_name}' trong SOFTWARE hive.\" }} }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SW | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drv, entry_name);
        "Xóa mục Startup Offline (SOFTWARE hive) hỗ trợ trực tiếp trên Windows / WinPE.".to_string()
    }
}

pub(super) fn run_list_offline_sam_users(win_drv: char) -> String {
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SAM");
        let ps = format!(
            "$ErrorActionPreference='Stop'; reg load HKLM\\KHC_OFFLINE_SAM '{hive}' | Out-Null; try {{ $names='HKLM:\\KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\Names'; if(-not (Test-Path $names)){{ throw 'Khong doc duoc danh sach tai khoan trong SAM (can quyen SYSTEM/WinPE)!' }}; Get-ChildItem $names | ForEach-Object {{ \"  • $($_.PSChildName)\" }} }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SAM | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Đọc tài khoản Local trong SAM Offline hỗ trợ trực tiếp trên Windows / WinPE.".to_string()
    }
}

pub(super) fn run_unlock_offline_sam_user(win_drv: char, username: &str) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_SAM_UNLOCK",
        &format!("Unlock/Enable offline SAM account '{username}' on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SAM");
        let ps = format!(
            "$ErrorActionPreference='Stop'; reg load HKLM\\KHC_OFFLINE_SAM '{hive}' | Out-Null; try {{ $nk=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\Names\\{username}', $false); if(-not $nk){{ throw 'Khong tim thay tai khoan {username} trong SAM!' }}; $rid=[int]$nk.GetValueKind(''); $nk.Close(); $ridHex=$rid.ToString('X8'); $uk=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey(\"KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\$ridHex\", $true); if(-not $uk){{ throw \"Khong mo duoc RID $ridHex!\" }}; [byte[]]$f=$uk.GetValue('F'); if($f.Length -lt 68){{ throw 'SAM F-value khong hop le!' }}; $f[0x38]=$f[0x38] -band 0xEE; $f[0x40]=0; $f[0x41]=0; $uk.SetValue('F', $f, [Microsoft.Win32.RegistryValueKind]::Binary); $uk.Close(); Write-Output \"HOAN TAT: Da mo khoa & bat tai khoan '{username}' (RID 0x$ridHex) trong {hive}!\" }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SAM | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drv, username);
        "Mở khóa tài khoản SAM Offline hỗ trợ trực tiếp trên Windows / WinPE (hoặc dùng chntpw trên Linux Live)."
            .to_string()
    }
}

/// Restores valid (>0B) Registry hives from `config_dir/RegBack` into `config_dir`
/// after safely backing up existing hives into `config_dir/KHC_RegBak_BeforeRestore`.
pub(super) fn restore_regback_hives(
    config_dir: &std::path::Path,
    dry_run: bool,
) -> Result<String, String> {
    let regback = config_dir.join("RegBack");
    if !regback.exists() {
        return Err(format!(
            "Không tìm thấy thư mục RegBack tại {}.",
            regback.display()
        ));
    }
    let hives = ["SYSTEM", "SOFTWARE", "SAM", "SECURITY", "DEFAULT"];
    let mut valid_hives = Vec::new();
    for h in hives {
        let p = regback.join(h);
        if std::fs::metadata(&p).is_ok_and(|m| m.len() > 0) {
            valid_hives.push(h);
        }
    }
    if valid_hives.is_empty() {
        return Err(
            "CHẶN AN TOÀN: Không có tệp Registry hợp lệ (>0 byte) nào trong RegBack để khôi phục."
                .to_string(),
        );
    }
    if dry_run {
        return Ok(format!(
            "MÔ PHỎNG KHÔI PHỤC REGBACK ĐẠT: tìm thấy {} hive hợp lệ ({}) tại {}. Chưa chép đè.",
            valid_hives.len(),
            valid_hives.join(", "),
            regback.display()
        ));
    }
    let bak_dir = config_dir.join("KHC_RegBak_BeforeRestore");
    std::fs::create_dir_all(&bak_dir).map_err(crate::modules::platform::fmt_err)?;
    crate::modules::platform::append_app_log(
        "REGBACK_RESTORE",
        &format!(
            "Restoring {} hives ({}) into {}",
            valid_hives.len(),
            valid_hives.join(","),
            config_dir.display()
        ),
    );
    for h in &valid_hives {
        let cur = config_dir.join(h);
        if cur.exists() {
            std::fs::copy(&cur, bak_dir.join(h)).map_err(crate::modules::platform::fmt_err)?;
        }
        std::fs::copy(regback.join(h), &cur).map_err(crate::modules::platform::fmt_err)?;
    }
    Ok(format!(
        "HOÀN TẤT KHÔI PHỤC REGBACK: Đã phục hồi {} hive ({}) vào {} (bản cũ đã lưu an toàn tại {}).",
        valid_hives.len(),
        valid_hives.join(", "),
        config_dir.display(),
        bak_dir.display()
    ))
}

pub(super) fn run_restore_regback(win_drv: char, dry_run: bool) -> String {
    let config_dir = std::path::PathBuf::from(format!("{win_drv}:\\Windows\\System32\\config"));
    restore_regback_hives(&config_dir, dry_run).unwrap_or_else(std::convert::identity)
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn run_diskpart_script_text(path: &std::path::Path, body: &str) -> String {
    if let Err(e) = std::fs::write(path, body) {
        return format!("Không tạo được script diskpart tạm: {e}");
    }
    let mut cmd = silent_cmd("diskpart");
    cmd.args(["/s", &path.to_string_lossy()]);
    let out = fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)));
    let _ = std::fs::remove_file(path);
    out
}

/// Validates a DISM Windows Update package identity (e.g. `Package_for_RollupFix~31bf3856ad364e35~amd64~~22621.1.1.1`).
pub(super) fn is_valid_dism_package_name(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty()
        && t.len() <= 160
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '~'))
}

pub(super) fn run_list_offline_updates(win_drv: char) -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("dism");
        cmd.args([
            &format!("/Image:{win_drv}:\\"),
            "/Get-Packages",
            "/Format:Table",
        ]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(60)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Liệt kê gói Windows Update Offline (DISM /Get-Packages) hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

pub(super) fn run_remove_offline_update(win_drv: char, pkg_name: &str) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_UPDATE_REMOVE",
        &format!("Remove offline Windows Update package '{pkg_name}' on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("dism");
        cmd.args([
            &format!("/Image:{win_drv}:\\"),
            "/Remove-Package",
            &format!("/PackageName:{pkg_name}"),
        ]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(300)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drv, pkg_name);
        "Gỡ gói Windows Update lỗi Offline (DISM /Remove-Package) hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

pub(super) fn run_offline_sfc_dism(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_SFC_DISM",
        &format!("Run offline SFC + DISM RestoreHealth on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let mut sfc = silent_cmd("sfc");
        sfc.args([
            "/SCANNOW",
            &format!("/OFFBOOTDIR={win_drv}:\\"),
            &format!("/OFFWINDIR={win_drv}:\\Windows"),
        ]);
        let sfc_out = fmt_cmd_output(run_cmd_with_timeout(sfc, Duration::from_secs(300)));

        let mut dism = silent_cmd("dism");
        dism.args([
            &format!("/Image:{win_drv}:\\"),
            "/Cleanup-Image",
            "/RestoreHealth",
        ]);
        let dism_out = fmt_cmd_output(run_cmd_with_timeout(dism, Duration::from_secs(300)));
        format!("=== [1/2] SFC Offline ({win_drv}:\\) ===\n{sfc_out}\n\n=== [2/2] DISM RestoreHealth Offline ===\n{dism_out}")
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Sửa lỗi hệ thống Windows Offline (SFC /OFFWINDIR + DISM) hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

pub(super) fn run_offline_chkdsk(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_CHKDSK",
        &format!("Run chkdsk {win_drv}: /f /x"),
    );
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("chkdsk");
        cmd.args([&format!("{win_drv}:"), "/f", "/x"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(300)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Sửa lỗi phân vùng NTFS (chkdsk /f /x) hỗ trợ trực tiếp trên Windows / WinPE.".to_string()
    }
}

/// Pure-Rust 1-Click Offline Windows Boot & Health Diagnostics (no external CLI needed).
/// Inspects bootloader files, Registry hives, RegBack, Hibernate dirty state, and BSOD Minidumps
/// to give technicians an exact Vietnamese action plan.
pub(super) fn diagnose_windows_root(root: &std::path::Path) -> String {
    let win = root.join("Windows");
    if !win.is_dir() {
        return format!(
            "CHẨN ĐOÁN ({}) : Không tìm thấy thư mục Windows\\ tại ổ này.\nGợi ý: Hãy kiểm tra lại đúng ký tự ổ chứa Windows (trong WinPE ổ Windows thường đổi thành D: hoặc E:), hoặc ổ đang bị khóa BitLocker.",
            root.display()
        );
    }
    let sys32 = win.join("System32");
    let cfg = sys32.join("config");
    let has_efi_loader = sys32.join("winload.efi").is_file();
    let has_bios_loader = sys32.join("winload.exe").is_file();
    let has_sys = std::fs::metadata(cfg.join("SYSTEM")).is_ok_and(|m| m.len() > 0);
    let has_sw = std::fs::metadata(cfg.join("SOFTWARE")).is_ok_and(|m| m.len() > 0);
    let has_sam = std::fs::metadata(cfg.join("SAM")).is_ok_and(|m| m.len() > 0);
    let has_regback =
        std::fs::metadata(cfg.join("RegBack").join("SYSTEM")).is_ok_and(|m| m.len() > 0);
    let hibernated = root.join("hiberfil.sys").is_file();
    let dmp_count = std::fs::read_dir(win.join("Minidump"))
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("dmp"))
                })
                .count()
        })
        .unwrap_or(0);

    let mut lines = vec![format!(
        "=== CHẨN ĐOÁN NHANH WINDOWS OFFLINE ({}) ===",
        root.display()
    )];
    lines.push(format!(
        "• Bootloader: winload.efi={} | winload.exe={}",
        if has_efi_loader { "OK" } else { "THIẾU" },
        if has_bios_loader { "OK" } else { "THIẾU" }
    ));
    lines.push(format!(
        "• Registry Hives: SYSTEM={} | SOFTWARE={} | SAM={} | RegBack={}",
        if has_sys { "OK" } else { "LỖI/TRỐNG" },
        if has_sw { "OK" } else { "LỖI/TRỐNG" },
        if has_sam { "OK" } else { "LỖI/TRỐNG" },
        if has_regback {
            "Sẵn sàng"
        } else {
            "Không có"
        }
    ));
    lines.push(format!(
        "• Trạng thái ngủ đông (hiberfil.sys): {} | Số file BSOD Minidump: {dmp_count}",
        if hibernated {
            "CÓ (Fast Startup đang khóa NTFS)"
        } else {
            "Sạch"
        }
    ));

    let mut advice = Vec::new();
    if !has_efi_loader && !has_bios_loader {
        advice.push("1) Thiếu tệp khởi động hệ thống -> Chạy 'SFC + DISM Offline' rồi 'Sửa Boot Pro (bcdboot)'.");
    }
    if !has_sys || !has_sw {
        if has_regback {
            advice.push(
                "2) Registry gốc bị lỗi/trống nhưng CÓ RegBack -> Bấm 'Khôi phục RegBack' ngay!",
            );
        } else {
            advice.push("2) Registry gốc bị lỗi/trống -> Chạy 'Sửa NTFS (chkdsk)' hoặc sao lưu dữ liệu khách trước khi cài lại.");
        }
    }
    if dmp_count > 0 {
        advice.push("3) Phát hiện lịch sử màn hình xanh (BSOD Minidump) -> Bấm 'Xem gói Update' để gỡ KB lỗi gần nhất hoặc 'Liệt kê Boot Drivers' để tắt driver gây BSOD (Start=4).");
    }
    if hibernated {
        advice.push("4) Ổ đang chứa hiberfil.sys -> Tránh sửa phân vùng/clone trước khi tắt Fast Startup hoặc chạy chkdsk.");
    }
    if advice.is_empty() {
        advice.push("Tệp lõi Windows & Registry nguyên vẹn -> Nếu máy không vào được Win, nguyên nhân cao nhất là hỏng BCD/EFI: bấm 'Sửa Boot Pro (bcdboot)' là xử lý được ngay.");
    }
    lines.push("--- KHUYẾN NGHỊ XỬ LÝ ---".to_string());
    for a in advice {
        lines.push(format!("  -> {a}"));
    }
    lines.join("\n")
}

pub(super) fn run_auto_diagnose_windows(win_drv: char) -> String {
    let root = std::path::PathBuf::from(format!("{win_drv}:\\"));
    diagnose_windows_root(&root)
}

/// 1-Click BSOD `0x7B / INACCESSIBLE_BOOT_DEVICE` Cure: sets `Start = 0` (Boot Start) for
/// `storahci`, `stornvme`, `iaStorV`, `iaStorVD`, `iaStorAVC` in offline `SYSTEM\ControlSet001\Services`
/// with automatic `SYSTEM.khc_bak` backup.
pub(super) fn run_fix_bsod_7b_storage(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_BSOD_7B_FIX",
        &format!("Enable AHCI/NVMe/VMD boot-start drivers on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SYSTEM");
        let bak = format!("{win_drv}:\\Windows\\System32\\config\\SYSTEM.khc_bak");
        let ps = format!(
            "$ErrorActionPreference='Stop'; if(-not (Test-Path '{bak}')){{ Copy-Item '{hive}' '{bak}' -Force }}; reg load HKLM\\KHC_OFFLINE_SYS '{hive}' | Out-Null; try {{ $fixed=@(); foreach($s in @('storahci','stornvme','iaStorV','iaStorVD','iaStorAVC')){{ $k=\"HKLM:\\KHC_OFFLINE_SYS\\ControlSet001\\Services\\$s\"; if(Test-Path $k){{ Set-ItemProperty -Path $k -Name Start -Type DWord -Value 0; $fixed+=$s }} }}; Write-Output \"HOAN TAT: Da bat Start=0 (Boot Start) cho: $($fixed -join ', ') tren o {win_drv}:\\! Sao luu: {bak}\" }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SYS | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Sửa BSOD 7B (bật AHCI/NVMe/VMD Start=0 trong SYSTEM Offline) chỉ hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

/// 1-Click Black-Screen / Locker Malware Cure: restores default `Shell = "explorer.exe"` and
/// `Userinit = "C:\Windows\system32\userinit.exe,"` in offline `SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon`.
pub(super) fn run_repair_winlogon_shell(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_WINLOGON_FIX",
        &format!("Restore default Shell/Userinit on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let hive = format!("{win_drv}:\\Windows\\System32\\config\\SOFTWARE");
        let bak = format!("{win_drv}:\\Windows\\System32\\config\\SOFTWARE.khc_bak");
        let ps = format!(
            "$ErrorActionPreference='Stop'; if(-not (Test-Path '{bak}')){{ Copy-Item '{hive}' '{bak}' -Force }}; reg load HKLM\\KHC_OFFLINE_SW '{hive}' | Out-Null; try {{ $k='HKLM:\\KHC_OFFLINE_SW\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon'; if(-not (Test-Path $k)){{ throw 'Khong tim thay Winlogon key trong SOFTWARE!' }}; Set-ItemProperty -Path $k -Name Shell -Value 'explorer.exe'; Set-ItemProperty -Path $k -Name Userinit -Value 'C:\\Windows\\system32\\userinit.exe,'; Write-Output \"HOAN TAT: Da khoi phuc Shell='explorer.exe' & Userinit mac dinh tren o {win_drv}:\\! Sao luu: {bak}\" }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SW | Out-Null }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(30)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Khôi phục Shell/Userinit mặc định trong SOFTWARE Offline chỉ hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

/// Validate a UEFI `.efi` relative boot path (e.g. `\EFI\ubuntu\grubx64.efi`).
pub(super) fn is_valid_efi_boot_path(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() < 6 || s.len() > 160 || !s.starts_with('\\') {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    lower.ends_with(".efi")
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '\\' | '_' | '-' | '.'))
}

pub(super) fn run_list_uefi_firmware_entries() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(["/enum", "firmware"]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        "Quản lý UEFI Firmware Entries (bcdedit /enum firmware) chỉ hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

pub(super) fn run_set_uefi_boot_path(efi_path: &str) -> String {
    if !is_valid_efi_boot_path(efi_path) {
        return "Đường dẫn tệp .efi không hợp lệ (vd: \\EFI\\ubuntu\\grubx64.efi hoặc \\EFI\\Microsoft\\Boot\\bootmgfw.efi).".to_string();
    }
    crate::modules::platform::append_app_log("UEFI_SET_BOOT_PATH", efi_path);
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(["/set", "{bootmgr}", "path", efi_path.trim()]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(15)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        format!(
            "Đặt đường dẫn boot UEFI ({efi_path}) bằng bcdedit chỉ hỗ trợ trên Windows / WinPE."
        )
    }
}

/// Build safe `diskpart` script to prepare a brand-new blank SSD for UEFI Windows deployment
/// (GPT + EFI 260MB FAT32 S: + MSR 16MB + Windows NTFS W:).
pub(super) fn build_prep_uefi_blank_disk_script(disk_num: u32) -> Result<String, String> {
    if disk_num > 32 {
        return Err(format!("Số Disk không hợp lệ: {disk_num} (tối đa 32)."));
    }
    Ok(format!(
        "select disk {disk_num}\nclean\nconvert gpt\ncreate partition efi size=260\nformat quick fs=fat32 label=\"SYSTEM\"\nassign letter=S\ncreate partition msr size=16\ncreate partition primary\nformat quick fs=ntfs label=\"Windows\"\nassign letter=W\nexit\n"
    ))
}

pub(super) fn run_prep_uefi_blank_disk(disk_num: u32) -> String {
    let script = match build_prep_uefi_blank_disk_script(disk_num) {
        Ok(s) => s,
        Err(e) => return e,
    };
    crate::modules::platform::append_app_log(
        "PREP_UEFI_BLANK_DISK",
        &format!("Prepare Disk {disk_num} for UEFI GPT Windows (S: EFI + W: Windows)"),
    );
    #[cfg(target_os = "windows")]
    {
        let tmp = std::env::temp_dir().join(format!(
            "khc_prep_uefi_{}_{}.txt",
            std::process::id(),
            disk_num
        ));
        let out = run_diskpart_script_text(&tmp, &script);
        format!(
            "Chuẩn bị ổ trắng Disk {disk_num} chuẩn UEFI (EFI 260MB S: + MSR 16MB + Windows NTFS W:):\n{out}"
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = script;
        "Chuẩn bị ổ trắng UEFI GPT (diskpart) chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

/// Run Windows Defender `MpCmdRun.exe` custom scan against an offline Windows drive.
pub(super) fn run_offline_defender_scan(win_drv: char) -> String {
    crate::modules::platform::append_app_log(
        "OFFLINE_DEFENDER_SCAN",
        &format!("Defender scan on {win_drv}:\\"),
    );
    #[cfg(target_os = "windows")]
    {
        let ps = format!(
            "$ErrorActionPreference='SilentlyContinue'; $mp = Get-ChildItem 'C:\\ProgramData\\Microsoft\\Windows Defender\\Platform' -Recurse -Filter 'MpCmdRun.exe' | Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName; if(-not $mp){{ $mp = 'C:\\Program Files\\Windows Defender\\MpCmdRun.exe' }}; if(-not (Test-Path $mp)){{ Write-Output 'Khong tim thay MpCmdRun.exe (hay tai ClamAV Portable vao \\Apps\\ de quet virus tren WinPE).'; exit 0 }}; & $mp -Scan -ScanType 3 -File '{win_drv}:\\' -DisableRemediation"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &ps]);
        fmt_cmd_output(run_cmd_with_timeout(cmd, Duration::from_secs(300)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drv;
        "Quét Virus Offline bằng Windows Defender (MpCmdRun.exe) chỉ hỗ trợ trên Windows / WinPE."
            .to_string()
    }
}

/// 1-Click Offline `C:\` Space Reclaim (rescues Windows stuck on 0 MB free):
/// safely scans/removes `pagefile.sys`, `hiberfil.sys`, `swapfile.sys`, `Windows\Temp\*`,
/// and `Windows\SoftwareDistribution\Download\*` without touching any user data.
pub(super) fn reclaim_offline_c_space(root: &std::path::Path, dry_run: bool) -> String {
    let mut total_bytes: u64 = 0;
    let mut item_count: usize = 0;
    let mut details = Vec::new();

    for sys_file in ["pagefile.sys", "hiberfil.sys", "swapfile.sys"] {
        let p = root.join(sys_file);
        if p.is_file() {
            let sz = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            total_bytes = total_bytes.saturating_add(sz);
            item_count += 1;
            details.push(format!(
                "  • {} ({:.1} MB)",
                sys_file,
                sz as f64 / (1024.0 * 1024.0)
            ));
            if !dry_run {
                let _ = std::fs::remove_file(&p);
            }
        }
    }

    for rel_dir in [
        std::path::Path::new("Windows").join("Temp"),
        std::path::Path::new("Windows")
            .join("SoftwareDistribution")
            .join("Download"),
    ] {
        let dir = root.join(&rel_dir);
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                let sz = ent.metadata().map(|m| m.len()).unwrap_or(0);
                total_bytes = total_bytes.saturating_add(sz);
                item_count += 1;
                if !dry_run {
                    if p.is_dir() {
                        let _ = std::fs::remove_dir_all(&p);
                    } else {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
    }

    let mb = total_bytes as f64 / (1024.0 * 1024.0);
    let mode = if dry_run {
        "MÔ PHỎNG GIẢI PHÓNG Ổ C OFFLINE (chưa xóa)"
    } else {
        "ĐÃ GIẢI PHÓNG Ổ C OFFLINE (0 đụng dữ liệu khách)"
    };
    let mut out = format!(
        "{mode} tại {}: {item_count} mục · Tổng {:.1} MB ({:.2} GB).",
        root.display(),
        mb,
        mb / 1024.0
    );
    if !details.is_empty() {
        out.push('\n');
        out.push_str(&details.join("\n"));
    }
    out
}

pub(super) fn run_reclaim_offline_c_space(win_drv: char, dry_run: bool) -> String {
    let root = std::path::PathBuf::from(format!("{win_drv}:\\"));
    reclaim_offline_c_space(&root, dry_run)
}
