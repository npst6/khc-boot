#[cfg(target_os = "windows")]
use super::commands::run_tool_fmt;
#[cfg(target_os = "windows")]
use crate::modules::platform::{fmt_cmd_output, run_cmd_with_timeout, silent_cmd};
#[cfg(target_os = "windows")]
use std::time::Duration;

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
            "$ErrorActionPreference='Stop'; if(-not (Test-Path '{bak}')){{ Copy-Item '{hive}' '{bak}' -Force }}; reg load HKLM\\KHC_OFFLINE_SAM '{hive}' | Out-Null; try {{ $nk=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\Names\\{username}', $false); if(-not $nk){{ throw 'Khong tim thay tai khoan {username} trong SAM!' }}; $rid=[int]$nk.GetValueKind(''); $nk.Close(); $ridHex=$rid.ToString('X8'); $uk=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey(\"KHC_OFFLINE_SAM\\SAM\\Domains\\Account\\Users\\$ridHex\", $true); if(-not $uk){{ throw \"Khong mo duoc RID $ridHex!\" }}; [byte[]]$f=$uk.GetValue('F'); if($f.Length -ge 68){{ $f[0x38]=$f[0x38] -band 0xEE; $f[0x40]=0; $f[0x41]=0; $uk.SetValue('F', $f, [Microsoft.Win32.RegistryValueKind]::Binary) }}; [byte[]]$v=$uk.GetValue('V'); if($v.Length -lt 204){{ throw 'SAM V-value khong hop le!' }}; for($i=0;$i -lt 4;$i++){{ $v[0xA0+$i]=0; $v[0xAC+$i]=0 }}; $uk.SetValue('V', $v, [Microsoft.Win32.RegistryValueKind]::Binary); $uk.Close(); Write-Output \"HOAN TAT: Da xoa trang mat khau & mo khoa tai khoan '{username}' (RID 0x$ridHex)! Luu y: neu tai khoan co file ma hoa EFS, hay khoi phuc SAM.khc_bak neu can khoa cu. Ban sao du phong: {bak}\" }} finally {{ [gc]::Collect(); Start-Sleep -Milliseconds 150; reg unload HKLM\\KHC_OFFLINE_SAM | Out-Null }}"
        );
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 60)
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
             Write-Output 'HOAN TAT: O man hinh khoa Windows Server/Domain, bam bieu tuong Accessibility (Win+U) de mo CMD SYSTEM (net user / net localgroup). LUU Y: Windows Defender/EDR co the canh bao file utilman.exe bi thay the — xong viec hay bam [Hoan tac Server Shell] ngay!'"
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 60)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
pub(super) fn run_diskpart_script_text(path: &std::path::Path, body: &str) -> String {
    fmt_cmd_output(crate::modules::platform::run_diskpart_file(
        path,
        body,
        Duration::from_secs(30),
    ))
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
        run_tool_fmt(
            "dism",
            &[
                &format!("/Image:{win_drv}:\\"),
                "/Get-Packages",
                "/Format:Table",
            ],
            60,
        )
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
        run_tool_fmt(
            "dism",
            &[
                &format!("/Image:{win_drv}:\\"),
                "/Remove-Package",
                &format!("/PackageName:{pkg_name}"),
            ],
            300,
        )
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
        run_tool_fmt("chkdsk", &[&format!("{win_drv}:"), "/f", "/x"], 300)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 30)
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
        run_tool_fmt("bcdedit", &["/enum", "firmware"], 15)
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
        run_tool_fmt(
            "bcdedit",
            &["/set", "{bootmgr}", "path", efi_path.trim()],
            15,
        )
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
        run_tool_fmt("powershell", &["-NoProfile", "-Command", &ps], 300)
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
