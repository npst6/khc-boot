#[cfg(target_os = "windows")]
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
#[cfg(target_os = "windows")]
use std::fs;
#[cfg(target_os = "windows")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::time::Duration;

#[cfg(test)]
pub fn build_diskpart_uefi_script(disk_number: u32) -> Result<String, String> {
    build_diskpart_uefi_script_with_letters(disk_number, 'S', 'W')
}

pub fn build_diskpart_uefi_script_with_letters(
    disk_number: u32,
    efi_letter: char,
    win_letter: char,
) -> Result<String, String> {
    if disk_number > 32 {
        return Err(format!("Số ổ đĩa {disk_number} không hợp lệ (0..32)."));
    }
    Ok(format!(
        "select disk {disk_number}\n\
clean\n\
convert gpt\n\
create partition efi size=260\n\
format quick fs=fat32 label=\"EFI\"\n\
assign letter=\"{efi_letter}\"\n\
create partition msr size=16\n\
create partition primary\n\
shrink minimum=650\n\
format quick fs=ntfs label=\"Windows\"\n\
assign letter=\"{win_letter}\"\n\
create partition primary\n\
format quick fs=ntfs label=\"Recovery\"\n\
set id=\"de94bba4-06d1-4d40-a16a-bfd50179d6ac\"\n\
gpt attributes=0x8000000000000001\n\
exit\n"
    ))
}

/// Technician-grade 1-click Windows deployment & ISO/Unattend customizer options (100% clean, zero cracks).
#[derive(Debug, Clone)]
pub struct WinDeployProOptions {
    /// Prevent Windows 11 24H2+ automatic BitLocker Device Encryption (`PreventDeviceEncryption = 1`).
    pub disable_bitlocker_auto_encrypt: bool,
    /// Inject `LabConfig` (BypassTPM/SecureBoot/RAM/CPU) + `BypassNRO` (local account without Microsoft Account).
    pub bypass_win11_reqs: bool,
    /// Skip all OOBE screens, create a local Administrator account, and AutoLogon straight to Desktop.
    pub skip_oobe_autologon: bool,
    /// Local Administrator username created by `autounattend.xml` (default: `"User"`).
    pub local_username: String,
    /// Remove preinstalled Windows bloatware Appx packages & provisioned packages (keeps Store/Calculator/Notepad/Photos).
    pub debloat_remove_bloat_apps: bool,
    /// Uninstall OneDrive cleanly and prevent automatic reinstall.
    pub remove_onedrive: bool,
    /// Disable Windows Copilot, Windows Recall (AI Snapshot), Widgets & News/Interests.
    pub disable_copilot_recall_widgets: bool,
    /// Disable Windows Telemetry, Start Menu ads, Lockscreen tips & silent background app installs.
    pub disable_telemetry_ads: bool,
    /// Set High Performance power plan automatically.
    pub enable_high_perf_power: bool,
    /// Optional drive letter of the existing Windows installation (e.g. `"C"`) to harvest drivers from BEFORE wiping.
    pub harvest_old_drivers_drive: String,
    /// Apply clean technician tweaks (classic Win10 context menu, show file extensions, show This PC icon).
    pub apply_pro_tweaks: bool,
    /// Automatically run selected official `winget` post-install apps on first boot.
    pub run_post_apps_auto: bool,
    pub app_7zip: bool,
    pub app_vcredist: bool,
    pub app_chrome: bool,
    pub app_firefox: bool,
    pub app_evkey_vn: bool,
    pub app_notepadpp: bool,
    pub app_libreoffice: bool,
    pub app_powertoys: bool,
    pub app_vlc: bool,
    pub app_localsend: bool,
    pub app_sharex: bool,
    pub app_bleachbit: bool,
    pub app_unigetui: bool,
    pub app_bitwarden: bool,
    pub app_flow_launcher: bool,
    pub app_obs: bool,
    pub app_sumatrapdf: bool,
    pub app_qbittorrent: bool,
    pub app_win_terminal: bool,
    pub app_vscode: bool,
}

impl Default for WinDeployProOptions {
    fn default() -> Self {
        Self {
            disable_bitlocker_auto_encrypt: true,
            bypass_win11_reqs: true,
            skip_oobe_autologon: true,
            local_username: "User".to_string(),
            debloat_remove_bloat_apps: true,
            remove_onedrive: false,
            disable_copilot_recall_widgets: true,
            disable_telemetry_ads: true,
            enable_high_perf_power: true,
            harvest_old_drivers_drive: String::new(),
            apply_pro_tweaks: true,
            run_post_apps_auto: false,
            app_7zip: true,
            app_vcredist: true,
            app_chrome: true,
            app_firefox: false,
            app_evkey_vn: true,
            app_notepadpp: true,
            app_libreoffice: false,
            app_powertoys: false,
            app_vlc: true,
            app_localsend: true,
            app_sharex: false,
            app_bleachbit: false,
            app_unigetui: false,
            app_bitwarden: false,
            app_flow_launcher: false,
            app_obs: false,
            app_sumatrapdf: true,
            app_qbittorrent: false,
            app_win_terminal: false,
            app_vscode: false,
        }
    }
}

#[cfg(test)]
pub fn generate_unattend_xml(computer_name: &str) -> String {
    generate_pro_unattend_xml(computer_name, &WinDeployProOptions::default())
}

/// Generates a full Microsoft-standard `autounattend.xml` usable BOTH inside KHC Boot WinPE deploy
/// AND dropped directly onto the root of any official Microsoft Windows 10/11 USB/ISO.
pub fn generate_pro_unattend_xml(computer_name: &str, pro: &WinDeployProOptions) -> String {
    let clean_name: String = computer_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(15)
        .collect();
    let final_name = if clean_name.is_empty() {
        "TECH-PC".to_string()
    } else {
        clean_name
    };
    let clean_user: String = pro
        .local_username
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(20)
        .collect();
    let final_user = if clean_user.is_empty() {
        "User".to_string()
    } else {
        clean_user
    };

    let winpe_pass = if pro.bypass_win11_reqs {
        r#"  <settings pass="windowsPE">
    <component name="Microsoft-Windows-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add">
          <Order>1</Order>
          <Description>Bypass TPM</Description>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassTPMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add">
          <Order>2</Order>
          <Description>Bypass SecureBoot</Description>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassSecureBootCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add">
          <Order>3</Order>
          <Description>Bypass RAM</Description>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add">
          <Order>4</Order>
          <Description>Bypass CPU</Description>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassCPUCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>
"#
    } else {
        ""
    };

    let mut spec_cmds: Vec<&'static str> = Vec::new();
    if pro.disable_bitlocker_auto_encrypt {
        spec_cmds.push(
            "reg add HKLM\\SYSTEM\\CurrentControlSet\\Control\\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f",
        );
    }
    if pro.bypass_win11_reqs {
        spec_cmds.push(
            "reg add HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\OOBE /v BypassNRO /t REG_DWORD /d 1 /f",
        );
    }
    if pro.disable_telemetry_ads {
        spec_cmds.push(
            "reg add HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection /v AllowTelemetry /t REG_DWORD /d 0 /f",
        );
        spec_cmds.push(
            "reg add HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\CloudContent /v DisableWindowsConsumerFeatures /t REG_DWORD /d 1 /f",
        );
    }
    if pro.disable_copilot_recall_widgets {
        spec_cmds.push(
            "reg add HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsCopilot /v TurnOffWindowsCopilot /t REG_DWORD /d 1 /f",
        );
        spec_cmds.push(
            "reg add HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsAI /v DisableAIDataAnalysis /t REG_DWORD /d 1 /f",
        );
        spec_cmds.push(
            "reg add HKLM\\SOFTWARE\\Policies\\Microsoft\\Dsh /v AllowNewsAndInterests /t REG_DWORD /d 0 /f",
        );
    }
    let spec_deploy_block = if spec_cmds.is_empty() {
        String::new()
    } else {
        let mut s = String::from(
            "\n    <component name=\"Microsoft-Windows-Deployment\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n      <RunSynchronous>\n",
        );
        for (i, cmd) in spec_cmds.iter().enumerate() {
            let ord = i + 1;
            s.push_str(&format!(
                "        <RunSynchronousCommand wcm:action=\"add\">\n          <Order>{ord}</Order>\n          <Description>KHC Tweaks {ord}</Description>\n          <Path>{cmd}</Path>\n        </RunSynchronousCommand>\n"
            ));
        }
        s.push_str("      </RunSynchronous>\n    </component>");
        s
    };

    let oobe_account_block = if pro.skip_oobe_autologon {
        format!(
            r#"        <HideLocalAccountScreen>true</HideLocalAccountScreen>
        <SkipMachineOOBE>true</SkipMachineOOBE>
        <SkipUserOOBE>true</SkipUserOOBE>
      </OOBE>
      <UserAccounts>
        <LocalAccounts>
          <LocalAccount wcm:action="add" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
            <Name>{final_user}</Name>
            <DisplayName>{final_user}</DisplayName>
            <Group>Administrators</Group>
            <Password>
              <Value></Value>
              <PlainText>true</PlainText>
            </Password>
          </LocalAccount>
        </LocalAccounts>
      </UserAccounts>
      <AutoLogon>
        <Enabled>true</Enabled>
        <LogonCount>1</LogonCount>
        <Username>{final_user}</Username>
        <Password>
          <Value></Value>
          <PlainText>true</PlainText>
        </Password>
      </AutoLogon>"#
        )
    } else {
        "      </OOBE>".to_string()
    };

    let intl_core_block = if pro.skip_oobe_autologon {
        r#"    <component name="Microsoft-Windows-International-Core" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <InputLocale>0409:00000409</InputLocale>
      <SystemLocale>en-US</SystemLocale>
      <UILanguage>en-US</UILanguage>
      <UserLocale>en-US</UserLocale>
    </component>
"#
    } else {
        ""
    };

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend">
{winpe_pass}  <settings pass="specialize">
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <ComputerName>{final_name}</ComputerName>
      <TimeZone>SE Asia Standard Time</TimeZone>
    </component>{spec_deploy_block}
  </settings>
  <settings pass="oobeSystem">
{intl_core_block}    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <OOBE>
        <HideEULAPage>true</HideEULAPage>
        <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
        <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>
        <ProtectYourPC>3</ProtectYourPC>
{oobe_account_block}
    </component>
  </settings>
</unattend>
"#
    )
}

/// Generates a 100% official `winget` Post-Install Essential Apps PowerShell script
/// (7-Zip, VC++ Runtime, Google Chrome, Notepad++) to run after Windows setup.
#[cfg(test)]
pub fn generate_post_install_apps_ps1() -> &'static str {
    r#"# KHC Boot - Post-Install Essential Apps (100% Official winget packages)
$ErrorActionPreference = 'Continue'
$pkgs = @(
  '7zip.7zip',
  'Microsoft.VCRedist.2015+.x64',
  'Google.Chrome',
  'Notepad++.Notepad++'
)
foreach ($id in $pkgs) {
  Write-Host ">>> Installing $id ..."
  winget install --id $id -e --silent --accept-package-agreements --accept-source-agreements
}
Write-Host "HOAN TAT cai bo phan mem hau ky chuan!"
"#
}

/// Generates a customized, 100% official post-install + 1-Click Debloat PowerShell script
/// matching the user's checkboxes (Appx debloat, OneDrive removal, Copilot/Recall/Widgets off,
/// Telemetry/Ads off, High Performance power plan, technician tweaks, and official `winget` apps).
pub fn generate_pro_post_install_apps_ps1(pro: &WinDeployProOptions) -> String {
    let mut out = String::from(
        "# KHC Boot Pro - 1-Click Windows Debloat, Optimization & Official Apps\r\n\
         $ErrorActionPreference = 'Continue'\r\n",
    );

    if pro.debloat_remove_bloat_apps {
        out.push_str(
            "# 1) Remove preinstalled Windows bloatware (preserves Store, Calculator, Notepad, Photos)\r\n\
             $bloat = @(\r\n\
               'Microsoft.BingNews','Microsoft.BingWeather','Microsoft.BingSearch',\r\n\
               'Clipchamp.Clipchamp','MicrosoftTeams','MSTeams','Microsoft.MicrosoftSolitaireCollection',\r\n\
               'Microsoft.GetHelp','Microsoft.Getstarted','Microsoft.Todos','Microsoft.People',\r\n\
               'Microsoft.WindowsFeedbackHub','Microsoft.549981C3F5F10','Microsoft.PowerAutomateDesktop',\r\n\
               'Microsoft.ZuneMusic','Microsoft.ZuneVideo','Microsoft.XboxGamingOverlay',\r\n\
               'Microsoft.Xbox.TCUI','Microsoft.GamingApp','Microsoft.YourPhone','Microsoft.OutlookForWindows'\r\n\
             )\r\n\
             foreach ($app in $bloat) {\r\n\
               Get-AppxPackage -AllUsers -Name $app -ErrorAction SilentlyContinue | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue\r\n\
               Get-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq $app } | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Out-Null\r\n\
             }\r\n",
        );
    }

    if pro.remove_onedrive {
        out.push_str(
            "# 2) Cleanly uninstall OneDrive\r\n\
             Stop-Process -Name OneDrive -Force -ErrorAction SilentlyContinue\r\n\
             foreach ($od in @(\"$env:SystemRoot\\System32\\OneDriveSetup.exe\",\"$env:SystemRoot\\SysWOW64\\OneDriveSetup.exe\")) {\r\n\
               if (Test-Path $od) { & $od /uninstall | Out-Null }\r\n\
             }\r\n\
             reg add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\OneDrive\" /v DisableFileSyncNGSC /t REG_DWORD /d 1 /f | Out-Null\r\n",
        );
    }

    if pro.disable_copilot_recall_widgets {
        out.push_str(
            "# 3) Disable Copilot, Windows Recall & Widgets\r\n\
             reg add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsCopilot\" /v TurnOffWindowsCopilot /t REG_DWORD /d 1 /f | Out-Null\r\n\
             reg add \"HKCU\\Software\\Policies\\Microsoft\\Windows\\WindowsCopilot\" /v TurnOffWindowsCopilot /t REG_DWORD /d 1 /f | Out-Null\r\n\
             reg add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsAI\" /v DisableAIDataAnalysis /t REG_DWORD /d 1 /f | Out-Null\r\n\
             reg add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Dsh\" /v AllowNewsAndInterests /t REG_DWORD /d 0 /f | Out-Null\r\n",
        );
    }

    if pro.disable_telemetry_ads {
        out.push_str(
            "# 4) Disable Telemetry, Start Ads & Silent Background App Installs\r\n\
             reg add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection\" /v AllowTelemetry /t REG_DWORD /d 0 /f | Out-Null\r\n\
             reg add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\CloudContent\" /v DisableWindowsConsumerFeatures /t REG_DWORD /d 1 /f | Out-Null\r\n\
             reg add \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager\" /v SilentInstalledAppsEnabled /t REG_DWORD /d 0 /f | Out-Null\r\n\
             reg add \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager\" /v SystemPaneSuggestionsEnabled /t REG_DWORD /d 0 /f | Out-Null\r\n",
        );
    }

    if pro.enable_high_perf_power {
        out.push_str("powercfg /s 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c 2>$null | Out-Null\r\n");
    }

    if pro.disable_bitlocker_auto_encrypt {
        out.push_str(
            "reg add \"HKLM\\SYSTEM\\CurrentControlSet\\Control\\BitLocker\" /v PreventDeviceEncryption /t REG_DWORD /d 1 /f | Out-Null\r\n",
        );
    }
    if pro.apply_pro_tweaks {
        out.push_str(
            "# Clean Technician Tweaks (Show file extensions, Classic Win10 context menu, This PC icon)\r\n\
             reg add \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced\" /v HideFileExt /t REG_DWORD /d 0 /f | Out-Null\r\n\
             reg add \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\HideDesktopIcons\\NewStartPanel\" /v \"{20D04FE0-3AEA-1069-A2D8-08002B30309D}\" /t REG_DWORD /d 0 /f | Out-Null\r\n\
             reg add \"HKCU\\Software\\Classes\\CLSID\\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\\InprocServer32\" /f /ve | Out-Null\r\n",
        );
    }

    let mut pkgs: Vec<&'static str> = Vec::new();
    if pro.app_7zip {
        pkgs.push("7zip.7zip");
    }
    if pro.app_vcredist {
        pkgs.push("Microsoft.VCRedist.2015+.x64");
    }
    if pro.app_chrome {
        pkgs.push("Google.Chrome");
    }
    if pro.app_firefox {
        pkgs.push("Mozilla.Firefox");
    }
    if pro.app_evkey_vn {
        pkgs.push("lamquangminh.EVKey");
    }
    if pro.app_notepadpp {
        pkgs.push("Notepad++.Notepad++");
    }
    if pro.app_libreoffice {
        pkgs.push("TheDocumentFoundation.LibreOffice");
    }
    if pro.app_powertoys {
        pkgs.push("Microsoft.PowerToys");
    }
    if pro.app_vlc {
        pkgs.push("VideoLAN.VLC");
    }
    if pro.app_localsend {
        pkgs.push("LocalSend.LocalSend");
    }
    if pro.app_sharex {
        pkgs.push("ShareX.ShareX");
    }
    if pro.app_bleachbit {
        pkgs.push("BleachBit.BleachBit");
    }
    if pro.app_unigetui {
        pkgs.push("MartiCliment.UniGetUI");
    }
    if pro.app_bitwarden {
        pkgs.push("Bitwarden.Bitwarden");
    }
    if pro.app_flow_launcher {
        pkgs.push("Flow-Launcher.Flow-Launcher");
    }
    if pro.app_obs {
        pkgs.push("OBSProject.OBSStudio");
    }
    if pro.app_sumatrapdf {
        pkgs.push("SumatraPDF.SumatraPDF");
    }
    if pro.app_qbittorrent {
        pkgs.push("qBittorrent.qBittorrent");
    }
    if pro.app_win_terminal {
        pkgs.push("Microsoft.WindowsTerminal");
    }
    if pro.app_vscode {
        pkgs.push("Microsoft.VisualStudioCode");
    }
    if !pkgs.is_empty() {
        let pkg_lines = pkgs
            .iter()
            .map(|id| format!("  '{id}'"))
            .collect::<Vec<_>>()
            .join(",\r\n");
        out.push_str(&format!(
            "$pkgs = @(\r\n{pkg_lines}\r\n)\r\n\
             foreach ($id in $pkgs) {{\r\n\
               Write-Host \">>> Installing $id ...\"\r\n\
               winget install --id $id -e --silent --accept-package-agreements --accept-source-agreements\r\n\
             }}\r\n"
        ));
    }
    out.push_str("Write-Host \"HOAN TAT toi uu & cai dat hau ky KHC Boot Pro!\"\r\n");
    out
}

/// Generates an offline registry injection script (with strict `try/finally reg unload`)
/// that disables Windows 11 24H2 automatic BitLocker encryption and/or injects LabConfig + BypassNRO
/// directly into the newly applied Windows image before first boot.
#[cfg(any(target_os = "windows", test))]
pub fn generate_offline_registry_pro_ps1(win_drv: char, pro: &WinDeployProOptions) -> String {
    let mut sys_cmds = String::new();
    let mut soft_cmds = String::new();
    if pro.disable_bitlocker_auto_encrypt {
        sys_cmds.push_str(
            "  & reg.exe add \"HKLM\\KHC_SYS\\ControlSet001\\Control\\BitLocker\" /v PreventDeviceEncryption /t REG_DWORD /d 1 /f | Out-Null\r\n",
        );
    }
    if pro.bypass_win11_reqs {
        sys_cmds.push_str(
            "  & reg.exe add \"HKLM\\KHC_SYS\\Setup\\LabConfig\" /v BypassTPMCheck /t REG_DWORD /d 1 /f | Out-Null\r\n\
             \x20 & reg.exe add \"HKLM\\KHC_SYS\\Setup\\LabConfig\" /v BypassSecureBootCheck /t REG_DWORD /d 1 /f | Out-Null\r\n\
             \x20 & reg.exe add \"HKLM\\KHC_SYS\\Setup\\LabConfig\" /v BypassRAMCheck /t REG_DWORD /d 1 /f | Out-Null\r\n\
             \x20 & reg.exe add \"HKLM\\KHC_SYS\\Setup\\LabConfig\" /v BypassCPUCheck /t REG_DWORD /d 1 /f | Out-Null\r\n",
        );
        soft_cmds.push_str(
            "  & reg.exe add \"HKLM\\KHC_SOFT\\Microsoft\\Windows\\CurrentVersion\\OOBE\" /v BypassNRO /t REG_DWORD /d 1 /f | Out-Null\r\n",
        );
    }
    format!(
        "$ErrorActionPreference = 'Stop'\r\n\
         $sysHive = '{win_drv}:\\Windows\\System32\\config\\SYSTEM'\r\n\
         $softHive = '{win_drv}:\\Windows\\System32\\config\\SOFTWARE'\r\n\
         if (Test-Path $sysHive) {{\r\n\
           & reg.exe load HKLM\\KHC_SYS $sysHive | Out-Null\r\n\
           try {{\r\n{sys_cmds}  }} finally {{\r\n\
             [GC]::Collect()\r\n\
             & reg.exe unload HKLM\\KHC_SYS | Out-Null\r\n\
           }}\r\n\
         }}\r\n\
         if (Test-Path $softHive) {{\r\n\
           & reg.exe load HKLM\\KHC_SOFT $softHive | Out-Null\r\n\
           try {{\r\n{soft_cmds}  }} finally {{\r\n\
             [GC]::Collect()\r\n\
             & reg.exe unload HKLM\\KHC_SOFT | Out-Null\r\n\
           }}\r\n\
         }}\r\n"
    )
}

#[cfg(any(target_os = "windows", test))]
pub fn generate_auto_driver_ps1() -> &'static str {
    r#"$ErrorActionPreference = 'SilentlyContinue'
Start-Transcript -Path 'C:\Windows\Setup\Scripts\KHC Boot-AutoDriver.log' -Force | Out-Null
Write-Output '[KHC Boot-AutoDriver] Quet PnP & kich hoat tai driver chinh chu Microsoft Update...'
pnputil /scan-devices | Out-Null
try {
  $session = New-Object -ComObject Microsoft.Update.Session
  $searcher = $session.CreateUpdateSearcher()
  $result = $searcher.Search("IsInstalled=0 and Type='Driver'")
  if ($result.Updates.Count -gt 0) {
    $toDownload = New-Object -ComObject Microsoft.Update.UpdateColl
    foreach ($u in $result.Updates) { $toDownload.Add($u) | Out-Null }
    $downloader = $session.CreateUpdateDownloader()
    $downloader.Updates = $toDownload
    $downloader.Download() | Out-Null
    $installer = $session.CreateUpdateInstaller()
    $installer.Updates = $toDownload
    $installer.Install() | Out-Null
    Write-Output "[KHC Boot-AutoDriver] Da cai xong $($toDownload.Count) goi driver chinh chu Microsoft."
  } else {
    Write-Output '[KHC Boot-AutoDriver] Khong con driver thieu tren Windows Update.'
  }
} catch {
  Write-Output "[KHC Boot-AutoDriver] Canh bao Windows Update: $_"
}
pnputil /scan-devices | Out-Null
Stop-Transcript | Out-Null
"#
}

#[cfg(target_os = "windows")]
pub(super) struct IsoMountGuard {
    iso_path: String,
}

#[cfg(target_os = "windows")]
impl Drop for IsoMountGuard {
    fn drop(&mut self) {
        let script = format!(
            "Dismount-DiskImage -ImagePath '{}' -ErrorAction SilentlyContinue | Out-Null",
            self.iso_path.replace('\'', "''")
        );
        let mut c = silent_cmd("powershell");
        c.args(["-NoProfile", "-Command", &script]);
        let _ = run_cmd_with_timeout(c, Duration::from_secs(20));
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn mount_windows_iso(iso_path: &str) -> Result<(PathBuf, IsoMountGuard), String> {
    let script = format!(
        "$m = Mount-DiskImage -ImagePath '{}' -PassThru; ($m | Get-Volume).DriveLetter",
        iso_path.replace('\'', "''")
    );
    let mut c = silent_cmd("powershell");
    c.args(["-NoProfile", "-Command", &script]);
    let out = run_cmd_with_timeout(c, Duration::from_secs(30))
        .map_err(|e| format!("Lỗi mount ISO: {e}"))?;
    let letter = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if letter.is_empty() {
        return Err(format!("Không mount được tệp ISO: {iso_path}"));
    }
    let guard = IsoMountGuard {
        iso_path: iso_path.to_string(),
    };
    for rel in ["sources\\install.wim", "sources\\install.esd"] {
        let cand = PathBuf::from(format!("{letter}:\\{rel}"));
        if cand.is_file() {
            return Ok((cand, guard));
        }
    }
    Err(format!(
        "ISO {iso_path} không chứa sources\\install.wim hoặc sources\\install.esd!"
    ))
}

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn inspect_wim_editions(source: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        if source.starts_with("http://") || source.starts_with("https://") {
            return "Đọc danh sách Edition chỉ áp dụng cho tệp cục bộ (.iso / .wim / .esd)."
                .to_string();
        }
        if !Path::new(source).is_file() {
            return format!("Không tìm thấy tệp ảnh: {source}");
        }
        let mut _iso_guard = None;
        let target = if source.to_ascii_lowercase().ends_with(".iso") {
            match mount_windows_iso(source) {
                Ok((p, g)) => {
                    _iso_guard = Some(g);
                    p
                }
                Err(e) => return e,
            }
        } else {
            PathBuf::from(source)
        };
        let mut c = silent_cmd("dism");
        c.args(["/Get-WimInfo", &format!("/WimFile:{}", target.display())]);
        match run_cmd_with_timeout(c, Duration::from_secs(30)) {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            Err(e) => format!("Lỗi chạy dism /Get-WimInfo: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = source;
        "Đọc Edition Index bằng DISM chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_windows_online_deploy(
    source: &str,
    driver_dir: &str,
    diskpart_script: &str,
    efi_drv: char,
    win_drv: char,
    edition_index: u32,
    unattend_xml: Option<&str>,
    enable_auto_driver: bool,
    pro: &WinDeployProOptions,
    log: &dyn Fn(String),
) -> Result<(), String> {
    // 0) CRITICAL SAFETY PRE-CHECK: verify image source exists / is reachable BEFORE wiping the customer's disk!
    let is_http = source.starts_with("http://") || source.starts_with("https://");
    let mut _iso_guard: Option<IsoMountGuard> = None;
    let verified_local_image: Option<PathBuf> = if is_http {
        log(format!(
            "[0/4] Kiểm tra kết nối nguồn ảnh HTTP trước khi xóa ổ: {source}"
        ));
        let mut hc = silent_cmd("curl.exe");
        hc.args([
            "-fsSI",
            "--connect-timeout",
            "15",
            "--max-time",
            "30",
            source,
        ]);
        let head = run_cmd_with_timeout(hc, Duration::from_secs(35))
            .map_err(|e| format!("Không chạy được curl.exe: {e}"))?
            .status;
        if !head.success() {
            return Err(format!(
                "CHẶN AN TOÀN: Không truy cập được URL ảnh ({source}) — ĐÃ HỦY TRƯỚC KHI XÓA Ổ ĐĨA!"
            ));
        }
        None
    } else {
        if !Path::new(source).is_file() {
            return Err(format!(
                "CHẶN AN TOÀN: Không tìm thấy tệp ảnh '{source}' — ĐÃ HỦY TRƯỚC KHI XÓA Ổ ĐĨA!"
            ));
        }
        if source.to_ascii_lowercase().ends_with(".iso") {
            log(format!("[0/4] Tự động mount ISO Windows: {source}"));
            let (wim_path, guard) = mount_windows_iso(source)?;
            _iso_guard = Some(guard);
            Some(wim_path)
        } else {
            Some(PathBuf::from(source))
        }
    };

    let temp = std::env::temp_dir();

    // Optional Pro step: Harvest drivers from existing Windows installation BEFORE wiping the disk!
    let mut harvested_dir: Option<PathBuf> = None;
    let old_drv_letter: String = pro
        .harvest_old_drivers_drive
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .take(1)
        .collect::<String>()
        .to_ascii_uppercase();
    if !old_drv_letter.is_empty() {
        let old_win = PathBuf::from(format!("{old_drv_letter}:\\Windows"));
        if old_win.is_dir() {
            let h_dir = temp.join("khc_boot_harvested_drivers");
            let _ = fs::remove_dir_all(&h_dir);
            if fs::create_dir_all(&h_dir).is_ok() {
                log(format!(
                    "[0b/5] Đang gom Driver từ Windows cũ ({old_drv_letter}:\\) trước khi xóa ổ để bơm sang Win mới..."
                ));
                let mut hc = silent_cmd("dism");
                hc.args([
                    &format!("/Image:{old_drv_letter}:\\"),
                    "/Export-Driver",
                    &format!("/Destination:{}", h_dir.display()),
                ]);
                if let Ok(o) = run_cmd_with_timeout(hc, Duration::from_secs(300)) {
                    if o.status.success() {
                        harvested_dir = Some(h_dir);
                        log(
                            "  + Đã gom xong Driver Windows cũ (Wi-Fi/Touchpad/NVMe) an toàn!"
                                .to_string(),
                        );
                    }
                }
            }
        }
    }

    let dp_file = temp.join("khc_boot_diskpart.txt");
    fs::write(&dp_file, diskpart_script).map_err(|e| format!("Ghi diskpart script: {e}"))?;

    log("[1/4] Chia phân vùng UEFI GPT trên ổ đĩa đích...".to_string());
    let mut dpc = silent_cmd("diskpart");
    dpc.args(["/s", &dp_file.to_string_lossy()]);
    let dp_status = run_cmd_with_timeout(dpc, Duration::from_secs(120))
        .map_err(|e| format!("Chạy diskpart: {e}"))?
        .status;
    let _ = fs::remove_file(&dp_file);
    if !dp_status.success() {
        return Err(format!("diskpart thất bại (mã thoát {dp_status})"));
    }

    let image_path = if is_http {
        let dl_path = PathBuf::from(format!("{win_drv}:\\khc_boot_install_image.esd"));
        log(format!(
            "[2/4] Đang tải ảnh Windows từ {source} về {}...",
            dl_path.display()
        ));
        let mut cc = silent_cmd("curl.exe");
        cc.args([
            "-fsSL",
            "-C",
            "-",
            "--tcp-nodelay",
            "--retry",
            "3",
            "--retry-delay",
            "2",
            "--connect-timeout",
            "15",
            source,
            "-o",
            &dl_path.to_string_lossy(),
        ]);
        let st = run_cmd_with_timeout(cc, Duration::from_secs(1800))
            .map_err(|e| format!("Chạy curl.exe: {e}"))?
            .status;
        if !st.success() {
            return Err(format!("Tải ảnh thất bại (mã thoát {st})"));
        }
        dl_path
    } else {
        let p = verified_local_image.unwrap_or_else(|| PathBuf::from(source));
        log(format!(
            "[2/4] Dùng ảnh Windows đã xác minh: {}",
            p.display()
        ));
        p
    };

    // Unlock max CPU Turbo Boost before WIM/ESD decompression (1.5-3x faster on laptops & WinPE!)
    let mut pwr = silent_cmd("powercfg");
    pwr.args(["/s", "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"]);
    let _ = run_cmd_with_timeout(pwr, Duration::from_secs(10));

    // Prefer multi-threaded wimlib-imagex if bundled in Tools (1.5-2.5x faster than DISM), else DISM /Quiet
    let wimlib_cand = [
        "X:\\KHC_Boot\\Tools\\wimlib-imagex.exe",
        "Tools\\wimlib-imagex.exe",
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file());

    let apply_ok = if let Some(wimlib) = wimlib_cand {
        log(format!(
            "[3/4] Đang bung Windows siêu tốc đa luồng (wimlib-imagex · Index {edition_index}) vào {win_drv}:\\..."
        ));
        let mut wc = silent_cmd(wimlib);
        wc.args([
            "apply",
            &image_path.to_string_lossy(),
            &edition_index.to_string(),
            &format!("{win_drv}:\\"),
        ]);
        run_cmd_with_timeout(wc, Duration::from_secs(1800))
            .map(|o| o.status.success())
            .unwrap_or(false)
    } else {
        false
    };

    if !apply_ok {
        log(format!(
            "[3/4] Đang bung Windows (Index {edition_index} · High Performance CPU) vào {win_drv}:\\ bằng DISM..."
        ));
        let mut dc = silent_cmd("dism");
        dc.args([
            "/Apply-Image",
            &format!("/ImageFile:{}", image_path.display()),
            &format!("/Index:{edition_index}"),
            &format!("/ApplyDir:{win_drv}:\\"),
            "/Quiet",
        ]);
        let dism_status = run_cmd_with_timeout(dc, Duration::from_secs(1800))
            .map_err(|e| format!("Chạy dism: {e}"))?
            .status;
        if source.starts_with("http://") || source.starts_with("https://") {
            let _ = fs::remove_file(&image_path);
        }
        if !dism_status.success() {
            return Err(format!(
                "DISM Apply-Image thất bại (mã thoát {dism_status})"
            ));
        }
    } else if source.starts_with("http://") || source.starts_with("https://") {
        let _ = fs::remove_file(&image_path);
    }

    log(format!(
        "[4/4] Đang nạp phân vùng khởi động UEFI (bcdboot {win_drv}:\\Windows /s {efi_drv}: /f UEFI)..."
    ));
    let mut bc = silent_cmd("bcdboot");
    bc.args([
        &format!("{win_drv}:\\Windows"),
        "/s",
        &format!("{efi_drv}:"),
        "/f",
        "UEFI",
    ]);
    let bcd_status = run_cmd_with_timeout(bc, Duration::from_secs(60))
        .map_err(|e| format!("Chạy bcdboot: {e}"))?
        .status;
    if !bcd_status.success() {
        return Err(format!("bcdboot thất bại (mã thoát {bcd_status})"));
    }

    if let Some(ref h_dir) = harvested_dir {
        log(format!(
            "[4b/5] Đang bơm lại toàn bộ Driver vừa gom từ Windows cũ vào {win_drv}:\\..."
        ));
        let mut ac = silent_cmd("dism");
        ac.args([
            &format!("/Image:{win_drv}:\\"),
            "/Add-Driver",
            &format!("/Driver:{}", h_dir.display()),
            "/Recurse",
        ]);
        let _ = run_cmd_with_timeout(ac, Duration::from_secs(300));
        let _ = fs::remove_dir_all(h_dir);
    }

    if !driver_dir.is_empty() && Path::new(driver_dir).exists() {
        log(format!(
            "[4b/5] Đang nhúng driver offline từ {driver_dir} vào Windows mới ({win_drv}:\\)..."
        ));
        let mut ac = silent_cmd("dism");
        ac.args([
            &format!("/Image:{win_drv}:\\"),
            "/Add-Driver",
            &format!("/Driver:{driver_dir}"),
            "/Recurse",
        ]);
        let _ = run_cmd_with_timeout(ac, Duration::from_secs(300));
    }

    if pro.disable_bitlocker_auto_encrypt || pro.bypass_win11_reqs {
        log("[4c/5] Đang cấu hình Registry Offline (Tắt BitLocker tự mã hóa / Bypass Win11 & MS Account)...".to_string());
        let reg_ps = generate_offline_registry_pro_ps1(win_drv, pro);
        let mut rc = silent_cmd("powershell");
        rc.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &reg_ps,
        ]);
        let _ = run_cmd_with_timeout(rc, Duration::from_secs(60));
    }

    if let Some(xml) = unattend_xml {
        let panther = PathBuf::from(format!("{win_drv}:\\Windows\\Panther"));
        fs::create_dir_all(&panther).map_err(|e| format!("Tạo thư mục Panther: {e}"))?;
        fs::write(panther.join("Unattend.xml"), xml)
            .map_err(|e| format!("Ghi Unattend.xml: {e}"))?;
        log("Đã nạp sẵn Unattend.xml (bỏ qua MS Account, múi giờ Việt Nam).".to_string());
    }

    if enable_auto_driver || pro.run_post_apps_auto || pro.apply_pro_tweaks {
        let scripts_dir = PathBuf::from(format!("{win_drv}:\\Windows\\Setup\\Scripts"));
        fs::create_dir_all(&scripts_dir).map_err(|e| format!("Tạo thư mục Scripts: {e}"))?;
        fs::write(
            scripts_dir.join("KHC-PostInstall-Apps.ps1"),
            generate_pro_post_install_apps_ps1(pro),
        )
        .map_err(|e| format!("Ghi KHC-PostInstall-Apps.ps1: {e}"))?;

        // Run post-install scripts asynchronously in background so Desktop appears immediately!
        let mut setup_cmd = String::from(
            "@echo off\r\npowercfg /s 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c >nul 2>&1\r\n",
        );
        if enable_auto_driver {
            fs::write(
                scripts_dir.join("KHC Boot-AutoDriver.ps1"),
                generate_auto_driver_ps1(),
            )
            .map_err(|e| format!("Ghi KHC Boot-AutoDriver.ps1: {e}"))?;
            setup_cmd.push_str(
                "start \"\" /b powershell -NoProfile -ExecutionPolicy Bypass -File \"C:\\Windows\\Setup\\Scripts\\KHC Boot-AutoDriver.ps1\"\r\n",
            );
        }
        if pro.run_post_apps_auto || pro.apply_pro_tweaks {
            setup_cmd.push_str(
                "start \"\" /b powershell -NoProfile -ExecutionPolicy Bypass -File \"C:\\Windows\\Setup\\Scripts\\KHC-PostInstall-Apps.ps1\"\r\n",
            );
        }
        fs::write(scripts_dir.join("SetupComplete.cmd"), setup_cmd)
            .map_err(|e| format!("Ghi SetupComplete.cmd: {e}"))?;
        log("Đã nạp SetupComplete.cmd + Auto-Driver + Bộ phần mềm hậu kỳ & Tinh chỉnh KHC Boot Pro.".to_string());
    }

    Ok(())
}

pub fn generate_lan_partclone_sh(
    server_ip: &str,
    port: u16,
    image_file: &str,
    fs_type: &str,
    target_dev: &str,
) -> Result<String, String> {
    let img = image_file.trim();
    let dev = target_dev.trim();
    if img.is_empty()
        || img.contains("..")
        || img
            .chars()
            .any(|c| c.is_whitespace() || ";|&$`\"'<>\\".contains(c))
    {
        return Err("Tên tệp ảnh Partclone (.pcl.zst) không hợp lệ!".to_string());
    }
    if !dev.starts_with("/dev/")
        || dev
            .chars()
            .any(|c| c.is_whitespace() || ";|&$`\"'<>".contains(c))
    {
        return Err("Thiết bị đích phải có dạng /dev/nvme0n1p3 hoặc /dev/sda2!".to_string());
    }
    let pcl = match fs_type.trim().to_ascii_lowercase().as_str() {
        "ntfs" => "partclone.ntfs",
        "ext4" => "partclone.ext4",
        "fat32" => "partclone.fat32",
        "exfat" => "partclone.exfat",
        "btrfs" => "partclone.btrfs",
        _ => "partclone.dd",
    };
    Ok(format!(
        "#!/bin/sh\nset -eu\n# AUD-06: Verify optional .sha256 sidecar before flashing LAN Partclone image\necho \"=== KHC Boot LAN Multi-PC Clone: http://{server_ip}:{port}/{img} -> {dev} ===\"\numount '{dev}' 2>/dev/null || true\nif curl -fsSL 'http://{server_ip}:{port}/{img}.sha256' -o /tmp/khc_img.sha256 2>/dev/null; then\n  echo \"[*] Da tim thay .sha256 — dang tai & xac minh toan ven truoc khi ghi...\"\n  curl -fsSL 'http://{server_ip}:{port}/{img}' -o /tmp/khc_img.zst\n  EXP=$(awk '{{print $1}}' /tmp/khc_img.sha256)\n  ACT=$(sha256sum /tmp/khc_img.zst | awk '{{print $1}}')\n  [ \"$EXP\" = \"$ACT\" ] || {{ echo \"LOI SHA-256 KHONG KHOP!\"; rm -f /tmp/khc_img.zst; exit 1; }}\n  zstd -d -c -T0 /tmp/khc_img.zst | {pcl} -r -s - -o '{dev}'\n  rm -f /tmp/khc_img.zst /tmp/khc_img.sha256\nelse\n  curl -fsSL 'http://{server_ip}:{port}/{img}' | zstd -d -T0 | {pcl} -r -s - -o '{dev}'\nfi\nsync\necho \"HOAN TAT CLONE LAN -> {dev}!\"\n"
    ))
}
