//! KHC WinTune Pro (100% Offline, reversible with System Restore Point)
//! & KHC SlimISO / Offline WIM-to-ESD Trimmer (Zero-ADK, preserves Windows Update).

use crate::modules::platform::ps_escape_single_quoted;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinTunePreset {
    Standard,
    LaptopBattery,
    GamingMax,
    UndoRestore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePolicy {
    Default,
    SecurityOnly,
    PauseUpdates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectIsoInstallMode {
    /// Keep all personal files & installed apps while replacing broken Windows core (In-Place Repair).
    InPlaceRepairKeepApps,
    /// Clean reinstall Windows directly on this PC without USB or WinPE (uses setupprep /product server + Unattend).
    CleanReinstallNoUsb,
}

#[derive(Debug, Clone)]
pub struct SlimIsoOptions {
    pub source_wim_or_iso: String,
    pub edition_index: u32,
    pub output_esd_path: String,
    pub remove_bloat_appx: bool,
    pub remove_onedrive: bool,
    pub remove_edge: bool,
    pub bypass_win11_checks: bool,
    /// When true, uses fast LZX `/Compress:max` (~5 min); when false, ultra-compact LZMS `/Compress:recovery` (~35 min).
    pub fast_lzx: bool,
}

impl Default for SlimIsoOptions {
    fn default() -> Self {
        Self {
            source_wim_or_iso: String::new(),
            edition_index: 6,
            output_esd_path: crate::modules::platform::default_user_dir("KHC-SlimWin11.esd"),
            remove_bloat_appx: true,
            remove_onedrive: true,
            remove_edge: false,
            bypass_win11_checks: true,
            fast_lzx: false,
        }
    }
}

/// Generates a 100% offline PowerShell optimization / undo script (creates a Restore Point first).
pub fn build_wintune_script(
    preset: WinTunePreset,
    update_policy: UpdatePolicy,
    dns_cloudflare: bool,
) -> String {
    let mut s = String::from(
        "$ErrorActionPreference='SilentlyContinue'\r\n\
         Write-Output '[KHC WinTune Pro] Bat dau toi uu Offline...'\r\n",
    );
    if preset == WinTunePreset::UndoRestore {
        s.push_str(
            "# Undo: Restore Microsoft defaults for Telemetry, AI/Copilot, Services, Update, DNS & Power\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection' /v AllowTelemetry /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\CloudContent' /v DisableWindowsConsumerFeatures /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsCopilot' /v TurnOffWindowsCopilot /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsAI' /v DisableAIDataAnalysis /f | Out-Null\r\n\
             reg delete 'HKLM\\SYSTEM\\CurrentControlSet\\Control\\BitLocker' /v PreventDeviceEncryption /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate' /v DeferFeatureUpdates /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate' /v DeferFeatureUpdatesPeriodInDays /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate' /v DeferQualityUpdatesPeriodInDays /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate\\AU' /v NoAutoUpdate /f | Out-Null\r\n\
             reg delete 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\BackgroundAccessApplications' /v GlobalUserDisabled /f | Out-Null\r\n\
             reg delete 'HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile' /v NetworkThrottlingIndex /f | Out-Null\r\n\
             reg delete 'HKCU\\System\\GameConfigStore' /v GameDVR_Enabled /f | Out-Null\r\n\
             reg delete 'HKCU\\Software\\Classes\\CLSID\\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}' /f | Out-Null\r\n\
             foreach($svc in @('DiagTrack','dmwappushservice','MapsBroker','RetailDemo')){ Set-Service -Name $svc -StartupType Manual }\r\n\
             Set-Service -Name 'DiagTrack' -StartupType Automatic\r\n\
             Get-NetAdapter | Where-Object Status -eq 'Up' | ForEach-Object { Set-DnsClientServerAddress -InterfaceIndex $_.ifIndex -ResetServerAddresses }\r\n\
             powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e | Out-Null\r\n\
             Write-Output 'HOAN TAT HOAN TAC MAC DINH MICROSOFT.'\r\n",
        );
        return s;
    }

    s.push_str(
        "Enable-ComputerRestore -Drive 'C:\\' | Out-Null\r\n\
         Checkpoint-Computer -Description 'KHC-WinTune-Backup' -RestorePointType 'MODIFY_SETTINGS' | Out-Null\r\n\
         reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection' /v AllowTelemetry /t REG_DWORD /d 0 /f | Out-Null\r\n\
         reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\CloudContent' /v DisableWindowsConsumerFeatures /t REG_DWORD /d 1 /f | Out-Null\r\n\
         reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsCopilot' /v TurnOffWindowsCopilot /t REG_DWORD /d 1 /f | Out-Null\r\n\
         reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsAI' /v DisableAIDataAnalysis /t REG_DWORD /d 1 /f | Out-Null\r\n\
         reg add 'HKLM\\SYSTEM\\CurrentControlSet\\Control\\BitLocker' /v PreventDeviceEncryption /t REG_DWORD /d 1 /f | Out-Null\r\n\
         reg add 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced' /v HideFileExt /t REG_DWORD /d 0 /f | Out-Null\r\n\
         foreach($svc in @('DiagTrack','dmwappushservice','MapsBroker','RetailDemo')){ Stop-Service $svc -Force; Set-Service $svc -StartupType Disabled }\r\n",
    );

    match preset {
        WinTunePreset::Standard => {
            s.push_str("powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e | Out-Null\r\n");
        }
        WinTunePreset::LaptopBattery => {
            s.push_str(
                "powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e | Out-Null\r\n\
                 powercfg /change standby-timeout-dc 10 | Out-Null\r\n\
                 reg add 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\BackgroundAccessApplications' /v GlobalUserDisabled /t REG_DWORD /d 1 /f | Out-Null\r\n",
            );
        }
        WinTunePreset::GamingMax => {
            s.push_str(
                "powercfg -duplicatescheme e9a42b02-d5df-448d-aa00-03f14749eb61 | Out-Null\r\n\
                 powercfg /setactive 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c | Out-Null\r\n\
                 reg add 'HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile' /v NetworkThrottlingIndex /t REG_DWORD /d 0xffffffff /f | Out-Null\r\n\
                 reg add 'HKCU\\System\\GameConfigStore' /v GameDVR_Enabled /t REG_DWORD /d 0 /f | Out-Null\r\n",
            );
        }
        WinTunePreset::UndoRestore => {}
    }

    match update_policy {
        UpdatePolicy::Default => {}
        UpdatePolicy::SecurityOnly => {
            s.push_str(
                "# Security Updates Only (defer Feature Updates 2 years, keep Security Patches)\r\n\
                 reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate' /v DeferFeatureUpdates /t REG_DWORD /d 1 /f | Out-Null\r\n\
                 reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate' /v DeferFeatureUpdatesPeriodInDays /t REG_DWORD /d 730 /f | Out-Null\r\n\
                 reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate' /v DeferQualityUpdatesPeriodInDays /t REG_DWORD /d 4 /f | Out-Null\r\n",
            );
        }
        UpdatePolicy::PauseUpdates => {
            s.push_str(
                "reg add 'HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate\\AU' /v NoAutoUpdate /t REG_DWORD /d 1 /f | Out-Null\r\n",
            );
        }
    }

    if dns_cloudflare {
        s.push_str(
            "Get-NetAdapter | Where-Object Status -eq 'Up' | ForEach-Object { Set-DnsClientServerAddress -InterfaceIndex $_.ifIndex -ServerAddresses ('1.1.1.1','8.8.8.8') }\r\n",
        );
    }
    s.push_str("Write-Output 'HOAN TAT KHC WINTUNE PRO.'\r\n");
    s
}

/// Generates a zero-ADK offline WIM-to-Slim-ESD PowerShell pipeline (preserves Windows Update).
pub fn build_slim_wim_script(opts: &SlimIsoOptions) -> Result<String, String> {
    let src = opts.source_wim_or_iso.trim();
    let dst = opts.output_esd_path.trim();
    if src.is_empty() || dst.is_empty() {
        return Err("Cần nhập đường dẫn ISO/WIM gốc và đường dẫn file .esd đích.".into());
    }
    let idx = opts.edition_index.max(1);
    let src_q = ps_escape_single_quoted(src);
    let dst_q = ps_escape_single_quoted(dst);
    let mut s = format!(
        "$ErrorActionPreference='Stop'\r\n\
         $src='{src_q}'; $dst='{dst_q}'; $idx={idx}\r\n\
         $work=Join-Path $env:TEMP ('KHC_Slim_'+(Get-Random)); $mnt=Join-Path $work 'mnt'; $tmpWim=Join-Path $work 'work.wim'\r\n\
         New-Item -ItemType Directory -Force -Path $mnt | Out-Null\r\n\
         $mountedIso=$false; $wim=$src\r\n\
         try {{\r\n\
           if ($src.ToLower().EndsWith('.iso')) {{\r\n\
             $img=Mount-DiskImage -ImagePath $src -PassThru; $mountedIso=$true\r\n\
             $drv=($img | Get-Volume).DriveLetter\r\n\
             $wim=\"${{drv}}:\\sources\\install.wim\"; if (!(Test-Path $wim)) {{ $wim=\"${{drv}}:\\sources\\install.esd\" }}\r\n\
           }}\r\n\
           Write-Output \"[1/4] Trich xuat Index $idx -> $tmpWim ...\"\r\n\
           dism /Export-Image /SourceImageFile:\"$wim\" /SourceIndex:$idx /DestinationImageFile:\"$tmpWim\" /Compress:fast\r\n\
           Write-Output '[2/4] Mount WIM offline & cat bloat (giu nguyen Windows Update)...'\r\n\
           dism /Mount-Wim /WimFile:\"$tmpWim\" /Index:1 /MountDir:\"$mnt\"\r\n\
           try {{\r\n"
    );
    if opts.remove_bloat_appx {
        s.push_str(
            "             $pkgs = Get-AppxProvisionedPackage -Path $mnt | Where-Object { $_.DisplayName -match 'Clipchamp|BingNews|BingWeather|Solitaire|Xbox|Teams|Todos|FeedbackHub|GetHelp|Getstarted|PowerAutomate|QuickAssist|DevHome|OutlookForWindows|Copilot|Zune' }\r\n\
                          foreach($p in $pkgs){ Remove-AppxProvisionedPackage -Path $mnt -PackageName $p.PackageName -ErrorAction SilentlyContinue | Out-Null }\r\n",
        );
    }
    if opts.remove_onedrive {
        s.push_str(
            "             Remove-Item (Join-Path $mnt 'Windows\\SysWOW64\\OneDriveSetup.exe') -Force -ErrorAction SilentlyContinue\r\n",
        );
    }
    if opts.remove_edge {
        s.push_str(
            "             Remove-Item (Join-Path $mnt 'Program Files (x86)\\Microsoft\\Edge') -Recurse -Force -ErrorAction SilentlyContinue\r\n",
        );
    }
    if opts.bypass_win11_checks {
        s.push_str(
            "             reg load HKLM\\KHC_SLIM_SYS (Join-Path $mnt 'Windows\\System32\\config\\SYSTEM') | Out-Null\r\n\
                          try {\r\n\
                            reg add 'HKLM\\KHC_SLIM_SYS\\Setup\\LabConfig' /v BypassTPMCheck /t REG_DWORD /d 1 /f | Out-Null\r\n\
                            reg add 'HKLM\\KHC_SLIM_SYS\\Setup\\LabConfig' /v BypassSecureBootCheck /t REG_DWORD /d 1 /f | Out-Null\r\n\
                            reg add 'HKLM\\KHC_SLIM_SYS\\Setup\\LabConfig' /v BypassRAMCheck /t REG_DWORD /d 1 /f | Out-Null\r\n\
                            reg add 'HKLM\\KHC_SLIM_SYS\\ControlSet001\\Control\\BitLocker' /v PreventDeviceEncryption /t REG_DWORD /d 1 /f | Out-Null\r\n\
                          } finally { [GC]::Collect(); reg unload HKLM\\KHC_SLIM_SYS | Out-Null }\r\n",
        );
    }
    let (compress_flag, compress_lbl) = if opts.fast_lzx {
        ("max", "LZX nhanh (~5p)")
    } else {
        ("recovery", "LZMS sieu gon (~35p)")
    };
    s.push_str(&format!(
        "             Write-Output '[3/4] Don Component Store (/ResetBase) & luu WIM...'\r\n\
                      dism /Image:\"$mnt\" /Cleanup-Image /StartComponentCleanup /ResetBase\r\n\
                      dism /Unmount-Wim /MountDir:\"$mnt\" /Commit\r\n\
                    }} catch {{ dism /Unmount-Wim /MountDir:\"$mnt\" /Discard; throw }}\r\n\
                    Write-Output \"[4/4] Nen {compress_lbl} -> $dst ...\"\r\n\
                    dism /Export-Image /SourceImageFile:\"$tmpWim\" /SourceIndex:1 /DestinationImageFile:\"$dst\" /Compress:{compress_flag}\r\n\
                    Write-Output \"HOAN TAT SLIM IMAGE: $dst\"\r\n\
                  }} finally {{\r\n\
                    if ($mountedIso) {{ Dismount-DiskImage -ImagePath $src -ErrorAction SilentlyContinue | Out-Null }}\r\n\
                    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue\r\n\
                  }}\r\n"
    ));
    Ok(s)
}

/// Generates a Zero-USB, Zero-WinPE PowerShell launcher to repair or cleanly reinstall Windows
/// directly from a local `.iso` using Microsoft's `setupprep.exe /product server` (bypasses TPM/RAM/SB on Win11 24H2/25H2).
pub fn build_direct_iso_reinstall_script(
    iso_path: &str,
    mode: DirectIsoInstallMode,
    unattend_xml_path: Option<&str>,
) -> Result<String, String> {
    let iso = iso_path.trim();
    if iso.is_empty() || !iso.to_ascii_lowercase().ends_with(".iso") {
        return Err("Hãy chọn tệp .iso Windows 10/11 hợp lệ trước khi chạy.".into());
    }
    let iso_q = ps_escape_single_quoted(iso);
    let mut args = match mode {
        DirectIsoInstallMode::InPlaceRepairKeepApps => {
            "/auto upgrade /migratedrivers all /dynamicupdate disable /eula accept".to_string()
        }
        DirectIsoInstallMode::CleanReinstallNoUsb => {
            "/auto clean /migratedrivers all /dynamicupdate disable /eula accept".to_string()
        }
    };
    if mode == DirectIsoInstallMode::CleanReinstallNoUsb {
        if let Some(xml) = unattend_xml_path.filter(|s| !s.trim().is_empty()) {
            // Use escaped double quotes (`\"`) so Win32 CommandLineToArgvW handles spaces in %TEMP%
            let xml_q = xml.trim().replace('"', "");
            args.push_str(&format!(" /unattend:`\"{xml_q}`\""));
        }
    }
    Ok(format!(
        "$ErrorActionPreference='Stop'\r\n\
         $iso='{iso_q}'\r\n\
         Write-Output \"[KHC Direct Install] Dang mount ISO: $iso ...\"\r\n\
         $img = Mount-DiskImage -ImagePath $iso -PassThru\r\n\
         try {{\r\n\
           Start-Sleep -Seconds 1\r\n\
           $drv = ($img | Get-Volume | Select-Object -First 1).DriveLetter\r\n\
           if (-not $drv) {{ throw 'Khong lay duoc ky tu o ISO sau khi mount.' }}\r\n\
           $prep = \"${{drv}}:\\sources\\setupprep.exe\"\r\n\
           if (Test-Path $prep) {{\r\n\
             Write-Output \"[KHC Direct Install] Khoi chay $prep /product server {args}\"\r\n\
             Start-Process -FilePath $prep -ArgumentList \"/product server {args}\" -Wait\r\n\
           }} else {{\r\n\
             $setup = \"${{drv}}:\\setup.exe\"\r\n\
             Write-Output \"[KHC Direct Install] Khoi chay $setup {args}\"\r\n\
             Start-Process -FilePath $setup -ArgumentList \"{args}\" -Wait\r\n\
           }}\r\n\
         }} finally {{\r\n\
           Dismount-DiskImage -ImagePath $iso -ErrorAction SilentlyContinue | Out-Null\r\n\
         }}\r\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_iso_reinstall_supports_repair_and_clean_with_win11_bypass() {
        assert!(build_direct_iso_reinstall_script(
            "",
            DirectIsoInstallMode::InPlaceRepairKeepApps,
            None
        )
        .is_err());
        assert!(build_direct_iso_reinstall_script(
            "D:\\win.wim",
            DirectIsoInstallMode::CleanReinstallNoUsb,
            None
        )
        .is_err());

        let rep = build_direct_iso_reinstall_script(
            "D:\\Win11_25H2.iso",
            DirectIsoInstallMode::InPlaceRepairKeepApps,
            None,
        )
        .unwrap();
        assert!(rep.contains("setupprep.exe") && rep.contains("/product server"));
        assert!(rep.contains("/auto upgrade"));

        let clean = build_direct_iso_reinstall_script(
            "D:\\Win11_25H2.iso",
            DirectIsoInstallMode::CleanReinstallNoUsb,
            Some("C:\\Temp\\unattend.xml"),
        )
        .unwrap();
        assert!(
            clean.contains("/auto clean")
                && clean.contains("/unattend:`\"C:\\Temp\\unattend.xml`\"")
                && clean.contains("Dismount-DiskImage")
        );
    }

    #[test]
    fn wintune_presets_undo_and_slim_wim_scripts_are_safe_and_complete() {
        let std_ps =
            build_wintune_script(WinTunePreset::Standard, UpdatePolicy::SecurityOnly, true);
        assert!(std_ps.contains("Checkpoint-Computer"));
        assert!(std_ps.contains("DeferFeatureUpdatesPeriodInDays"));
        assert!(std_ps.contains("1.1.1.1"));

        let game_ps = build_wintune_script(WinTunePreset::GamingMax, UpdatePolicy::Default, false);
        assert!(game_ps.contains("NetworkThrottlingIndex"));

        let undo_ps =
            build_wintune_script(WinTunePreset::UndoRestore, UpdatePolicy::Default, false);
        assert!(undo_ps.contains("reg delete"));
        assert!(undo_ps.contains("HOAN TAC MAC DINH MICROSOFT"));

        let mut slim = SlimIsoOptions::default();
        assert!(build_slim_wim_script(&slim).is_err());
        slim.source_wim_or_iso = "D:\\Win11.iso".into();
        let slim_ps = build_slim_wim_script(&slim).unwrap();
        assert!(slim_ps.contains("/Cleanup-Image /StartComponentCleanup /ResetBase"));
        assert!(slim_ps.contains("/Compress:recovery"));
        assert!(slim_ps.contains("BypassTPMCheck"));
        slim.fast_lzx = true;
        let fast_ps = build_slim_wim_script(&slim).unwrap();
        assert!(fast_ps.contains("/Compress:max"));
    }
}
