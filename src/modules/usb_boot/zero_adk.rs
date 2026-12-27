#[cfg(any(target_os = "windows", test))]
use super::UsbLayoutPlan;
use super::{plan_usb_layout, PhysicalUsbDisk};
#[cfg(any(target_os = "windows", test))]
use crate::modules::platform::ps_escape_single_quoted;
#[cfg(target_os = "windows")]
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
#[cfg(target_os = "windows")]
use std::time::Duration;

/// Configuration for building a clean, 100% Microsoft-signed WinPE/WinRE rescue environment
/// directly from the running Windows 10/11 host — zero Windows ADK download required.
#[derive(Debug, Clone)]
pub struct ZeroAdkConfig {
    /// Optional custom path to `Winre.wim` or `boot.wim`. Leave empty to auto-detect from Windows Recovery.
    pub source_wim: String,
    /// Output folder for the assembled UEFI + Legacy BIOS media tree (`sources\boot.wim`, `Boot\boot.sdi`, BCDs).
    pub out_dir: String,
    /// Optional extra driver folder (NVMe / VMD / Wi-Fi / LAN / Touchpad `.inf` drivers).
    pub driver_dir: String,
    /// Automatically export host drivers via `dism /Online /Export-Driver` and inject them into `boot.wim`.
    pub export_host_drivers: bool,
    /// Re-export `boot.wim` with `/Compress:max /Bootable` to shrink image size by 20–35%.
    pub compress_max: bool,
    /// Flash the built media tree directly to the selected physical USB disk (UEFI + Legacy BIOS).
    pub flash_to_selected_usb: bool,
    /// Hide the FAT32 EFI/Boot partition on USB >= 6 GB to shield boot files from malware.
    pub hide_boot_partition: bool,
    /// UI toggle for progressive disclosure of advanced Winre/Driver/USB options.
    pub show_advanced: bool,
}

impl ZeroAdkConfig {
    pub fn default_with_dir(base_dir: &str) -> Self {
        let sep = if cfg!(target_os = "windows") {
            "\\"
        } else {
            "/"
        };
        let trimmed = base_dir.trim_end_matches(['\\', '/']);
        Self {
            source_wim: String::new(),
            out_dir: format!("{trimmed}{sep}KHC-Boot-WinPE-ZeroADK"),
            driver_dir: String::new(),
            export_host_drivers: true,
            compress_max: true,
            flash_to_selected_usb: false,
            hide_boot_partition: true,
            show_advanced: false,
        }
    }
}

/// Probes the running Windows host for `Winre.wim` via standard path or `reagentc /info`.
#[cfg(target_os = "windows")]
pub fn detect_host_winre_path() -> Option<String> {
    let std_path = "C:\\Windows\\System32\\Recovery\\Winre.wim";
    if std::path::Path::new(std_path).exists() {
        return Some(std_path.to_string());
    }
    let mut cmd = silent_cmd("reagentc");
    cmd.arg("/info");
    let out = run_cmd_with_timeout(cmd, Duration::from_secs(10)).ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    parse_reagentc_winre_path(&combined)
}

/// Extracts the `Winre.wim` path from `reagentc /info` output (locale-agnostic: searches for
/// `\\?\GLOBALROOT\...` or `<drive>:\...\WindowsRE` regardless of Windows UI language).
#[cfg(any(target_os = "windows", test))]
pub fn parse_reagentc_winre_path(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let t = line.trim();
        if let Some(pos) = t.find("\\\\?\\GLOBALROOT\\") {
            let loc = t[pos..].trim().trim_end_matches(['\\', '/']);
            if !loc.is_empty() {
                if loc.to_ascii_lowercase().ends_with("winre.wim") {
                    return Some(loc.to_string());
                }
                return Some(format!("{loc}\\Winre.wim"));
            }
        }
        // Fallback: match standard drive path ending in WindowsRE or Winre.wim
        if let Some(colon) = t.find(":\\") {
            if colon > 0 && t.as_bytes()[colon - 1].is_ascii_alphabetic() {
                let candidate = t[colon - 1..].trim().trim_end_matches(['\\', '/']);
                let lower = candidate.to_ascii_lowercase();
                if lower.ends_with("winre.wim") {
                    return Some(candidate.to_string());
                }
                if lower.ends_with("windowsre") || lower.ends_with("recovery") {
                    return Some(format!("{candidate}\\Winre.wim"));
                }
            }
        }
    }
    None
}

/// Validates user-supplied paths before launching the elevated Zero-ADK WinPE builder.
pub fn validate_zero_adk_config(cfg: &ZeroAdkConfig) -> Result<(), String> {
    let out = cfg.out_dir.trim();
    if out.is_empty() {
        return Err("Thư mục xuất WinPE Zero-ADK không được để trống!".to_string());
    }
    let norm = out
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if norm.len() <= 2 && norm.ends_with(':') {
        return Err(
            "CHẶN AN TOÀN: Không được chọn trực tiếp thư mục gốc ổ đĩa (ví dụ C:\\) làm thư mục tạm!"
                .to_string(),
        );
    }
    if norm == "c:\\windows" || norm.starts_with("c:\\windows\\") {
        return Err("CHẶN AN TOÀN: Không được xuất WinPE vào thư mục C:\\Windows!".to_string());
    }
    for (label, val) in [
        ("Thư mục xuất", out),
        ("Tệp Winre/boot.wim", cfg.source_wim.trim()),
        ("Thư mục Driver", cfg.driver_dir.trim()),
    ] {
        if val.contains('\0') || val.contains('\n') || val.contains('\r') {
            return Err(format!("{label} chứa ký tự điều khiển không hợp lệ!"));
        }
    }
    Ok(())
}

/// Generates the standardized `X:\Windows\System32\startnet.cmd` for Zero-ADK WinPE/WinRE:
/// initializes network/Wi-Fi (`wpeinit`, `wlansvc`), auto-loads drivers from `X:\KHC_Boot\Drivers`
/// and any attached USB `\Drivers`, enables Mesa3D software OpenGL fallback, and launches `khc-boot.exe`.
#[cfg(any(target_os = "windows", test))]
pub fn build_zero_adk_startnet_cmd() -> String {
    [
        "@echo off",
        "title KHC Boot WinPE Rescue Console (Zero-ADK)",
        "echo ============================================================",
        "echo   KHC Boot WinPE Rescue Environment - Dang khoi tao phan cung...",
        "echo ============================================================",
        "wpeinit",
        "net start wlansvc >nul 2>&1",
        "if exist \"X:\\KHC_Boot\\Drivers\" pnputil /add-driver \"X:\\KHC_Boot\\Drivers\\*.inf\" /subdirs /install >nul 2>&1",
        "set \"GALLIUM_DRIVER=llvmpipe\"",
        "set \"LIBGL_ALWAYS_SOFTWARE=1\"",
        "set \"KHC_BOOT_APP=X:\\KHC_Boot\\khc-boot.exe\"",
        "for %%D in (C D E F G H I J K L M N O P Q R S T U V W Y Z) do (",
        "  if exist \"%%D:\\Drivers\" pnputil /add-driver \"%%D:\\Drivers\\*.inf\" /subdirs /install >nul 2>&1",
        "  if exist \"%%D:\\khc-boot.exe\" copy /y \"%%D:\\khc-boot.exe\" \"X:\\KHC_Boot\\khc-boot.exe\" >nul 2>&1",
        "  if exist \"%%D:\\Portable\\khc-boot.exe\" copy /y \"%%D:\\Portable\\khc-boot.exe\" \"X:\\KHC_Boot\\khc-boot.exe\" >nul 2>&1",
        ")",
        "echo [OK] Da nap 100%% vao RAM (X:\\) - Co the rut USB ra dung binh thuong!",
        "start \"\" \"%KHC_BOOT_APP%\"",
        "",
        ":MENU",
        "echo.",
        "echo ---------------- KHC Boot WinPE Rescue Menu ----------------",
        "echo   [1] Mo lai KHC Boot GUI        [5] Notepad",
        "echo   [2] Command Prompt (CMD)       [6] Task Manager",
        "echo   [3] PowerShell                 [7] Regedit",
        "echo   [4] DiskPart                   [8] Khoi dong lai (Reboot)",
        "echo                                  [9] Tat may (Shutdown)",
        "echo ------------------------------------------------------------",
        "set /p \"CH=Chon phim (1-9): \"",
        "if \"%CH%\"==\"1\" start \"\" \"%KHC_BOOT_APP%\"",
        "if \"%CH%\"==\"2\" start \"\" cmd.exe",
        "if \"%CH%\"==\"3\" start \"\" powershell.exe",
        "if \"%CH%\"==\"4\" start \"\" diskpart.exe",
        "if \"%CH%\"==\"5\" start \"\" notepad.exe",
        "if \"%CH%\"==\"6\" start \"\" taskmgr.exe",
        "if \"%CH%\"==\"7\" start \"\" regedit.exe",
        "if \"%CH%\"==\"8\" wpeutil reboot",
        "if \"%CH%\"==\"9\" wpeutil shutdown",
        "goto MENU",
        "",
    ]
    .join("\r\n")
}

/// Generates the PowerShell build pipeline that assembles a complete UEFI + Legacy BIOS WinPE
/// rescue media tree from the running Windows 10/11 host (`Winre.wim` + `C:\Windows\Boot\*`
/// + `dism.exe` + `bcdedit.exe`) without installing the 10 GB Windows ADK.
#[cfg(any(target_os = "windows", test))]
pub fn build_zero_adk_ps_script(
    cfg: &ZeroAdkConfig,
    exe_path: &str,
    target_usb: Option<(&PhysicalUsbDisk, UsbLayoutPlan)>,
) -> String {
    let src_wim = ps_escape_single_quoted(cfg.source_wim.trim());
    let out_dir = ps_escape_single_quoted(cfg.out_dir.trim());
    let drv_dir = ps_escape_single_quoted(cfg.driver_dir.trim());
    let exe_esc = ps_escape_single_quoted(exe_path.trim());
    let startnet_esc = ps_escape_single_quoted(&build_zero_adk_startnet_cmd());
    let export_host = if cfg.export_host_drivers {
        "$true"
    } else {
        "$false"
    };
    let compress_max = if cfg.compress_max { "$true" } else { "$false" };

    let usb_block = if let Some((disk, layout)) = target_usb {
        let dual_mode = matches!(layout, UsbLayoutPlan::DualNtfsDataAndFat32Boot { .. });
        let boot_mb = match layout {
            UsbLayoutPlan::SingleFat32 => 0,
            UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb } => boot_mb,
        };
        let hide_boot = if cfg.hide_boot_partition {
            "$true"
        } else {
            "$false"
        };
        let expected_name = ps_escape_single_quoted(&disk.name);
        format!(
            r#"
Write-Host "[6/6] Dang nap Zero-ADK WinPE truc tiep len USB Disk {disk_num} ({expected_name})..."
$diskNum = {disk_num}
$dualMode = ${dual_mode}
$bootMb = {boot_mb}
$hideBoot = {hide_boot}
$d = Get-Disk -Number $diskNum
if ($d.BusType -ne 'USB' -or $d.IsSystem -or $d.IsBoot) {{
  throw "CHẶN AN TOÀN: Disk $diskNum không phải USB rời hợp lệ!"
}}
if ($d.FriendlyName -ne '{expected_name}') {{
  throw "CHẶN AN TOÀN: Tên ổ USB Disk $diskNum đã thay đổi ($($d.FriendlyName) != '{expected_name}')!"
}}
$used = (Get-Volume | Where-Object {{ $_.DriveLetter }}).DriveLetter
$freeLetters = [char[]]([char]'Z'..[char]'E') | Where-Object {{ $used -notcontains $_ }}
if ($freeLetters.Count -lt 2) {{ throw "Không đủ ký tự ổ đĩa trống để tạo USB Boot!" }}
$bootLetter = $freeLetters[0]
$dataLetter = $freeLetters[1]
$dpFile = Join-Path $env:TEMP "khc_zero_adk_usb_$diskNum.txt"
if ($dualMode) {{
  $totalMb = [math]::Floor($d.Size / 1MB)
  $dataMb = [math]::Max(1024, $totalMb - $bootMb - 16)
  @"
select disk $diskNum
clean
convert mbr
create partition primary size=$dataMb
format fs=ntfs quick label="KHC-BOOT-DATA"
assign letter=$dataLetter
create partition primary
format fs=fat32 quick label="KHC-BOOT-EFI"
active
assign letter=$bootLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
}} else {{
  @"
select disk $diskNum
clean
convert mbr
create partition primary
format fs=fat32 quick label="KHC-BOOT-EFI"
active
assign letter=$bootLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
}}
& diskpart.exe /s $dpFile | Out-Null
if ($LASTEXITCODE -ne 0) {{ throw "diskpart thất bại (mã $LASTEXITCODE)!" }}
Start-Sleep -Seconds 2
& robocopy.exe $mediaDir "${{bootLetter}}:\" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
if ($LASTEXITCODE -ge 8) {{ throw "robocopy sang USB thất bại (mã $LASTEXITCODE)!" }}
$bootsect = Join-Path $env:SystemRoot "System32\bootsect.exe"
if (Test-Path $bootsect) {{ & $bootsect /nt60 "${{bootLetter}}:" /mbr | Out-Null }}
if ($dualMode) {{
  New-Item -ItemType Directory -Force -Path "${{dataLetter}}:\ISO" | Out-Null
  New-Item -ItemType Directory -Force -Path "${{dataLetter}}:\Drivers" | Out-Null
  if (Test-Path $exePath) {{ Copy-Item $exePath "${{dataLetter}}:\khc-boot.exe" -Force -ErrorAction SilentlyContinue }}
  if ($hideBoot) {{
    $bp = Get-Partition -DriveLetter $bootLetter -ErrorAction SilentlyContinue
    if ($bp) {{ Remove-PartitionAccessPath -InputObject $bp -AccessPath "${{bootLetter}}:\" -ErrorAction SilentlyContinue }}
  }}
}}
Write-Host "HOÀN TẤT ZERO-ADK WINPE! USB Disk $diskNum đã sẵn sàng boot UEFI + Legacy BIOS."
"#,
            disk_num = disk.disk_number,
            expected_name = expected_name,
            dual_mode = if dual_mode { "true" } else { "false" },
            boot_mb = boot_mb,
            hide_boot = hide_boot,
        )
    } else {
        r#"
$isoPath = Join-Path $outDir "KHC-Boot-WinPE-ZeroADK.iso"
Write-Host "[6/6] Đang đóng gói file bootable ISO: $isoPath ..."
$oscdimg = "C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe"
$efiBin = @("C:\Windows\Boot\DVD\EFI\en-US\efisys_noprompt.bin","C:\Windows\Boot\DVD\EFI\en-US\efisys.bin") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $efiBin) { $efiBin = (Get-ChildItem "C:\Windows\Boot\DVD\EFI" -Recurse -Filter "efisys*.bin" -ErrorAction SilentlyContinue | Select-Object -First 1).FullName }
if ((Test-Path $oscdimg) -and $efiBin) {
  $etfs = "C:\Windows\Boot\DVD\PCAT\etfsboot.com"
  if (Test-Path $etfs) {
    & $oscdimg -m -o -u2 -udfver102 -bootdata:"2#p0,e,b$etfs#pEF,e,b$efiBin" "$mediaDir" "$isoPath" | Out-Null
  } else {
    & $oscdimg -m -o -u2 -udfver102 -bootdata:"1#pEF,e,b$efiBin" "$mediaDir" "$isoPath" | Out-Null
  }
} else {
  $fsi = New-Object -ComObject IMAPI2FS.MsftFileSystemImage
  $fsi.FileSystemsToCreate = 7
  $fsi.VolumeName = "KHC_BOOT_WINPE"
  $fsi.FreeMediaBlocks = 0
  if ($efiBin) {
    $boot = New-Object -ComObject IMAPI2FS.BootOptions
    $boot.PlatformId = 0xEF
    $boot.Emulation = 0
    $adodb = New-Object -ComObject ADODB.Stream
    $adodb.Type = 1
    $adodb.Open()
    $adodb.LoadFromFile($efiBin)
    $boot.AssignBootImage($adodb)
    $fsi.BootImageOptions = $boot
  }
  $fsi.Root.AddTree($mediaDir, $false)
  $res = $fsi.CreateResultImage()
  if (-not ([System.Management.Automation.PSTypeName]'KhcIsoWriter').Type) {
    Add-Type -TypeDefinition @"
using System;using System.IO;using System.Runtime.InteropServices;using System.Runtime.InteropServices.ComTypes;
public static class KhcIsoWriter {
  public static void Save(object s, string p) {
    var src = (IStream)s; var buf = new byte[1048576]; var ptr = Marshal.AllocCoTaskMem(4);
    try { using (var fs = File.Create(p)) { while (true) { src.Read(buf, buf.Length, ptr); int n = Marshal.ReadInt32(ptr); if (n <= 0) break; fs.Write(buf, 0, n); } } }
    finally { Marshal.FreeCoTaskMem(ptr); }
  }
}
"@
  }
  [KhcIsoWriter]::Save($res.ImageStream, $isoPath)
  if ($adodb) { $adodb.Close() }
}
if (-not (Test-Path $isoPath)) { throw "Không tạo được file ISO tại $isoPath!" }
$isoMb = [math]::Round((Get-Item $isoPath).Length / 1MB, 1)
Write-Host "HOÀN TẤT ZERO-ADK WINPE! Đã tạo file ISO ($isoMb MB): $isoPath"
Write-Host "  + Copy thẳng file .iso này vào USB Ventoy hoặc dùng nút 'Tạo USB Boot ngay' ở trên!"
"#
        .to_string()
    };

    format!(
        r#"
$ErrorActionPreference = 'Stop'
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {{
  throw "Cần chạy KHC Boot bằng quyền Administrator để mount Winre.wim và cấu hình BCD!"
}}

$srcWimArg  = '{src_wim}'
$outDir     = '{out_dir}'
$driverDir  = '{drv_dir}'
$exePath    = '{exe_esc}'
$exportHost = {export_host}
$compressMx = {compress_max}

Write-Host "[1/6] Đang tìm nhân Winre.wim chính chủ trên Windows hiện tại..."
$winreSrc = $null
if ($srcWimArg -and (Test-Path -LiteralPath $srcWimArg)) {{
  $winreSrc = $srcWimArg
}} elseif (Test-Path -LiteralPath "C:\Windows\System32\Recovery\Winre.wim") {{
  $winreSrc = "C:\Windows\System32\Recovery\Winre.wim"
}} else {{
  $reInfo = (& reagentc.exe /info 2>&1 | Out-String)
  if ($reInfo -match '(\\\\\?\\GLOBALROOT\\[^\r\n]+)') {{
    $cand = $Matches[1].Trim().TrimEnd('\') + '\Winre.wim'
    if (Test-Path -LiteralPath $cand) {{ $winreSrc = $cand }}
  }}
}}
if (-not $winreSrc) {{
  throw "Không tìm thấy Winre.wim tự động (WinRE có thể đang tắt). Hãy chọn thủ công tệp Winre.wim hoặc boot.wim ở ô nguồn!"
}}
Write-Host "  + Nguồn WinPE/WinRE: $winreSrc"

$mediaDir = Join-Path $outDir "media"
$mntDir   = Join-Path $outDir "mount"
if (Test-Path $mntDir) {{
  & dism.exe /Unmount-Image /MountDir:"$mntDir" /Discard | Out-Null
  & dism.exe /Cleanup-Wim | Out-Null
}}
New-Item -ItemType Directory -Force -Path (Join-Path $mediaDir "EFI\BOOT") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $mediaDir "EFI\Microsoft\Boot\Fonts") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $mediaDir "Boot\Fonts") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $mediaDir "sources") | Out-Null
New-Item -ItemType Directory -Force -Path $mntDir | Out-Null

Write-Host "[2/6] Đang dựng cây Bootloader UEFI + Legacy BIOS từ C:\Windows\Boot (0 MB ADK)..."
$efiBoot = "C:\Windows\Boot\EFI\bootmgfw.efi"
if (-not (Test-Path $efiBoot)) {{ throw "Không tìm thấy $efiBoot trên máy chủ!" }}
Copy-Item $efiBoot (Join-Path $mediaDir "EFI\BOOT\BOOTX64.EFI") -Force
Copy-Item $efiBoot (Join-Path $mediaDir "EFI\Microsoft\Boot\bootmgfw.efi") -Force

$pcatBoot = "C:\Windows\Boot\PCAT\bootmgr"
if (Test-Path $pcatBoot) {{ Copy-Item $pcatBoot (Join-Path $mediaDir "bootmgr") -Force }}

$bootSdiSrc = @("C:\Windows\Boot\DVD\EFI\boot.sdi", "C:\Windows\Boot\DVD\PCAT\boot.sdi") | Where-Object {{ Test-Path $_ }} | Select-Object -First 1
if (-not $bootSdiSrc) {{ throw "Không tìm thấy boot.sdi trong C:\Windows\Boot\DVD!" }}
$bootSdi = Join-Path $mediaDir "Boot\boot.sdi"
Copy-Item $bootSdiSrc $bootSdi -Force

if (Test-Path "C:\Windows\Boot\Fonts") {{
  Copy-Item "C:\Windows\Boot\Fonts\*" (Join-Path $mediaDir "Boot\Fonts") -Force -ErrorAction SilentlyContinue
  Copy-Item "C:\Windows\Boot\Fonts\*" (Join-Path $mediaDir "EFI\Microsoft\Boot\Fonts") -Force -ErrorAction SilentlyContinue
}}

function New-WinPeBcd([string]$bcdPath, [bool]$isEfi) {{
  if (Test-Path $bcdPath) {{ Remove-Item $bcdPath -Force }}
  & bcdedit.exe /createstore $bcdPath | Out-Null
  & bcdedit.exe /store $bcdPath /create '{{ramdiskoptions}}' /d "KHC Boot Ramdisk" | Out-Null
  & bcdedit.exe /store $bcdPath /set '{{ramdiskoptions}}' ramdisksdidevice boot | Out-Null
  & bcdedit.exe /store $bcdPath /set '{{ramdiskoptions}}' ramdisksdipath \Boot\boot.sdi | Out-Null
  $guidOut = (& bcdedit.exe /store $bcdPath /create /d "KHC Boot WinPE Rescue (Zero-ADK)" /application osloader | Out-String)
  if ($guidOut -notmatch '(\{{[0-9a-fA-F\-]+\}})') {{ throw "bcdedit không tạo được mục osloader trong $bcdPath" }}
  $entry = $Matches[1]
  & bcdedit.exe /store $bcdPath /set $entry device "ramdisk=[boot]\sources\boot.wim,{{ramdiskoptions}}" | Out-Null
  & bcdedit.exe /store $bcdPath /set $entry osdevice "ramdisk=[boot]\sources\boot.wim,{{ramdiskoptions}}" | Out-Null
  $loaderPath = if ($isEfi) {{ '\Windows\System32\Boot\winload.efi' }} else {{ '\Windows\System32\Boot\winload.exe' }}
  & bcdedit.exe /store $bcdPath /set $entry path $loaderPath | Out-Null
  & bcdedit.exe /store $bcdPath /set $entry systemroot \Windows | Out-Null
  & bcdedit.exe /store $bcdPath /set $entry detecthal yes | Out-Null
  & bcdedit.exe /store $bcdPath /set $entry winpe yes | Out-Null
  & bcdedit.exe /store $bcdPath /create '{{bootmgr}}' /d "KHC Boot Manager" | Out-Null
  & bcdedit.exe /store $bcdPath /set '{{bootmgr}}' timeout 5 | Out-Null
  & bcdedit.exe /store $bcdPath /set '{{bootmgr}}' displayorder $entry | Out-Null
  & bcdedit.exe /store $bcdPath /set '{{bootmgr}}' default $entry | Out-Null
}}
New-WinPeBcd (Join-Path $mediaDir "EFI\Microsoft\Boot\BCD") $true
New-WinPeBcd (Join-Path $mediaDir "Boot\BCD") $false

Write-Host "[3/6] Đang sao chép và mount boot.wim bằng DISM..."
$bootWim = Join-Path $mediaDir "sources\boot.wim"
Copy-Item -LiteralPath $winreSrc -Destination $bootWim -Force
Set-ItemProperty -LiteralPath $bootWim -Name IsReadOnly -Value $false -ErrorAction SilentlyContinue
& dism.exe /Mount-Image /ImageFile:"$bootWim" /Index:1 /MountDir:"$mntDir"
if ($LASTEXITCODE -ne 0) {{ throw "DISM Mount-Image thất bại (mã $LASTEXITCODE)!" }}

try {{
  Write-Host "[4/6] Đang nhúng KHC Boot, DLL runtime, Font tiếng Việt & Driver..."
  $sys32Mnt = Join-Path $mntDir "Windows\System32"
  foreach ($dll in @("pdh.dll","glu32.dll","vcruntime140.dll","vcruntime140_1.dll","msvcp140.dll","msvcp140_1.dll","ucrtbase.dll","d3d11.dll","dxgi.dll","winmm.dll","avrt.dll","oledlg.dll")) {{
    $srcDll = Join-Path "C:\Windows\System32" $dll
    $dstDll = Join-Path $sys32Mnt $dll
    if ((Test-Path $srcDll) -and -not (Test-Path $dstDll)) {{ Copy-Item $srcDll $dstDll -Force }}
  }}
  $mesaCache = Join-Path $env:TEMP "KHC-Boot-Mesa3D-x64"
  if (-not (Test-Path (Join-Path $mesaCache "opengl32.dll"))) {{
    Write-Host "  + Chưa có Mesa3D LLVMpipe trong cache, đang tự tải từ GitHub (pal1000/mesa-dist-win)..."
    New-Item -ItemType Directory -Force -Path $mesaCache | Out-Null
    $mesaZip = Join-Path $env:TEMP "khc-mesa3d.7z"
    $mesaUrl = "https://github.com/pal1000/mesa-dist-win/releases/download/25.0.0/mesa3d-25.0.0-release-mingw.7z"
    & curl.exe -fL --connect-timeout 20 --max-time 180 -o "$mesaZip" "$mesaUrl" 2>$null
    if ((Test-Path $mesaZip) -and ((Get-Item $mesaZip).Length -gt 1048576)) {{
      $sevenZ = @("C:\Program Files\7-Zip\7z.exe","C:\Program Files (x86)\7-Zip\7z.exe") | Where-Object {{ Test-Path $_ }} | Select-Object -First 1
      if ($sevenZ) {{
        & $sevenZ e "$mesaZip" "-o$mesaCache" "x64/opengl32.dll" "x64/libgallium_wgl.dll" "x64/libglapi.dll" -y | Out-Null
      }} else {{
        & tar.exe -xf "$mesaZip" -C "$mesaCache" 2>$null
        Get-ChildItem -Path $mesaCache -Recurse -Include "opengl32.dll","libgallium_wgl.dll","libglapi.dll" | Where-Object {{ $_.DirectoryName -like "*x64*" }} | ForEach-Object {{ Copy-Item $_.FullName (Join-Path $mesaCache $_.Name) -Force }}
      }}
      Remove-Item $mesaZip -Force -ErrorAction SilentlyContinue
    }} else {{
      Write-Warning "Không tải được Mesa3D (máy offline). Nếu WinPE báo thiếu OpenGL 3.3, hãy đặt opengl32.dll (Mesa3D x64) vào $mesaCache rồi dựng lại."
    }}
  }}
  foreach ($mDll in @("opengl32.dll","libgallium_wgl.dll","libglapi.dll")) {{
    $srcM = Join-Path $mesaCache $mDll
    if (Test-Path $srcM) {{ Copy-Item $srcM (Join-Path $sys32Mnt $mDll) -Force }}
  }}
  foreach ($f in @("segoeui.ttf","segoeuib.ttf","seguisym.ttf","consola.ttf","tahoma.ttf","arial.ttf")) {{
    $sf = Join-Path "C:\Windows\Fonts" $f
    $df = Join-Path $mntDir "Windows\Fonts\$f"
    if ((Test-Path $sf) -and -not (Test-Path $df)) {{ Copy-Item $sf $df -Force -ErrorAction SilentlyContinue }}
  }}

  $khcDir = Join-Path $mntDir "KHC_Boot"
  New-Item -ItemType Directory -Force -Path $khcDir | Out-Null
  New-Item -ItemType Directory -Force -Path (Join-Path $khcDir "Tools") | Out-Null
  New-Item -ItemType Directory -Force -Path (Join-Path $khcDir "Drivers") | Out-Null
  if (-not (Test-Path $exePath)) {{ throw "Không tìm thấy tệp thực thi KHC Boot tại $exePath!" }}
  Copy-Item $exePath (Join-Path $khcDir "khc-boot.exe") -Force

  if ($exportHost) {{
    $hostDrv = Join-Path $outDir "host_drivers"
    New-Item -ItemType Directory -Force -Path $hostDrv | Out-Null
    Write-Host "  + Đang trích xuất driver phần cứng từ máy hiện tại (NVMe/VMD/Wi-Fi/LAN)..."
    & dism.exe /Online /Export-Driver /Destination:"$hostDrv" | Out-Null
    & dism.exe /Image:"$mntDir" /Add-Driver /Driver:"$hostDrv" /Recurse | Out-Null
  }}
  if ($driverDir -and (Test-Path $driverDir)) {{
    Write-Host "  + Đang nhúng driver bổ sung từ $driverDir..."
    & dism.exe /Image:"$mntDir" /Add-Driver /Driver:"$driverDir" /Recurse | Out-Null
  }}
  foreach ($dLtr in [char[]]([int][char]'C'..[int][char]'Z')) {{
    foreach ($sub in @("Drivers","KHC-Toolbox\Drivers")) {{
      $usbDrv = "$dLtr`:\$sub"
      if ((Test-Path $usbDrv) -and ($usbDrv -ne $driverDir)) {{
        Write-Host "  + Tự động phát hiện & nhúng kho driver từ $usbDrv..."
        & dism.exe /Image:"$mntDir" /Add-Driver /Driver:"$usbDrv" /Recurse | Out-Null
      }}
    }}
  }}

  & dism.exe /Image:"$mntDir" /Set-ScratchSpace:512 | Out-Null
  $startnetPath = Join-Path $sys32Mnt "startnet.cmd"
  [System.IO.File]::WriteAllText($startnetPath, '{startnet_esc}', (New-Object System.Text.UTF8Encoding $false))

  Write-Host "[5/6] Đang lưu & tối ưu boot.wim..."
  & dism.exe /Unmount-Image /MountDir:"$mntDir" /Commit
  if ($LASTEXITCODE -ne 0) {{ throw "DISM Unmount-Image /Commit thất bại (mã $LASTEXITCODE)!" }}
  Remove-Item $mntDir -Recurse -Force -ErrorAction SilentlyContinue

  if ($compressMx) {{
    $optWim = Join-Path $mediaDir "sources\boot_opt.wim"
    & dism.exe /Export-Image /SourceImageFile:"$bootWim" /SourceIndex:1 /DestinationImageFile:"$optWim" /Compress:max /Bootable
    if ($LASTEXITCODE -eq 0 -and (Test-Path $optWim)) {{
      Remove-Item $bootWim -Force
      Rename-Item $optWim "boot.wim"
    }}
  }}
  $wimMb = [math]::Round((Get-Item $bootWim).Length / 1MB, 1)
  Write-Host "  + Đã tạo boot.wim thành công: $wimMb MB"
}} catch {{
  & dism.exe /Unmount-Image /MountDir:"$mntDir" /Discard | Out-Null
  throw
}}
{usb_block}
"#
    )
}

pub(super) fn run_zero_adk_build(
    cfg: &ZeroAdkConfig,
    target_usb: Option<&PhysicalUsbDisk>,
) -> String {
    if let Err(e) = validate_zero_adk_config(cfg) {
        return e;
    }
    let resolved_usb = if cfg.flash_to_selected_usb {
        match target_usb {
            Some(disk) => match plan_usb_layout(disk.size_gb) {
                Ok(layout) => Some((disk, layout)),
                Err(e) => return e,
            },
            None => {
                return "Chưa chọn ổ USB vật lý nào để nạp Zero-ADK WinPE!".to_string();
            }
        }
    } else {
        None
    };

    #[cfg(target_os = "windows")]
    {
        let mut effective_cfg = cfg.clone();
        if effective_cfg.source_wim.trim().is_empty() {
            if let Some(detected) = detect_host_winre_path() {
                effective_cfg.source_wim = detected;
            }
        }
        let exe_path = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let ps = build_zero_adk_ps_script(&effective_cfg, &exe_path, resolved_usb);
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
        match run_cmd_with_timeout(cmd, Duration::from_secs(1500)) {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if out.status.success() {
                    if s.is_empty() {
                        "HOÀN TẤT ZERO-ADK WINPE!".to_string()
                    } else {
                        s
                    }
                } else {
                    format!("Dựng WinPE Zero-ADK thất bại: {e} {s}")
                }
            }
            Err(e) => format!("Lỗi chạy PowerShell Zero-ADK WinPE: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = resolved_usb;
        "Zero-ADK WinPE Builder chỉ chạy trên Windows 10/11 (tận dụng Winre.wim & DISM chính chủ). Trên Linux/macOS, hãy dùng KHC-Boot-Live.iso.".to_string()
    }
}
