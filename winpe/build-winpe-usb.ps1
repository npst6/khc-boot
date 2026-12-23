<#
.SYNOPSIS
  KHC-WinPE-Pro Builder: Tao file KHC-WinPE-Pro.iso (Win11PE amd64 sach tu Microsoft ADK)
  nhung san WMI/PowerShell/StorageWMI + Font Tieng Viet + Driver + khc-techkit.exe
  va tu chep thang vao USB Boot (H:\).

.NOTES
  CHAY BANG POWERSHELL ADMINISTRATOR:
    powershell -ExecutionPolicy Bypass -File D:\Dev-Data\repos\khc-techkit\winpe\build-winpe-usb.ps1
#>
param(
  [string]$WorkDir     = "D:\Dev-Data\Cache\KHC-WinPE-Work",
  [string]$ToolsSource = "D:\05_Portable-Tools",
  [string]$DriverDir   = "D:\04_Cai-Dat\02_Drivers-WinPE",
  [string]$OutIso      = "D:\04_Cai-Dat\01_OS-ISO\Boot_Rescue\KHC-WinPE-Pro.iso",
  [string]$UsbLetter   = "H:",
  [switch]$LiteMode,
  [switch]$ExportHostDrivers
)

$ErrorActionPreference = 'Stop'

# 1) Check Administrator privileges
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
  Write-Host "LOI: Can mo PowerShell bang quyen Administrator (Run as Administrator) de mount boot.wim!" -ForegroundColor Red
  exit 1
}

# 2) Ensure Windows ADK + WinPE Add-on are installed
$adkRoot   = "C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit"
$winpeRoot = Join-Path $adkRoot "Windows Preinstallation Environment"
if (-not (Test-Path $winpeRoot)) {
  Write-Host "[0/6] Dang tu dong cai Windows ADK + WinPE Add-on qua winget (chinh chu Microsoft)..." -ForegroundColor Cyan
  winget install --id Microsoft.WindowsADK -e --silent --accept-package-agreements --accept-source-agreements
  winget install --id Microsoft.WindowsADK.WinPEAddon -e --silent --accept-package-agreements --accept-source-agreements
  if (-not (Test-Path $winpeRoot)) {
    throw "Chua tim thay WinPE Add-on tai $winpeRoot sau khi cai. Hay khoi dong lai PowerShell Admin roi chay lai."
  }
}

# 3) Create clean amd64 WinPE workspace (auto-dismount stale mount if previous run was interrupted)
Write-Host "[1/6] Tao cay WinPE amd64 sach tai $WorkDir..." -ForegroundColor Cyan
$staleMnt = Join-Path $WorkDir "mount"
if (Test-Path $staleMnt) {
  try { Dismount-WindowsImage -Path $staleMnt -Discard -ErrorAction SilentlyContinue | Out-Null } catch {}
  try { & dism.exe /Cleanup-Wim | Out-Null } catch {}
}
if (Test-Path $WorkDir) { Remove-Item $WorkDir -Recurse -Force }
$copyCmd = Join-Path $env:TEMP "khc_copype.cmd"
@"
@echo off
call "$adkRoot\Deployment Tools\DandISetEnv.bat"
call copype amd64 "$WorkDir"
"@ | Set-Content -Path $copyCmd -Encoding ASCII
& cmd.exe /c $copyCmd
if ($LASTEXITCODE -ne 0) { throw "copype that bai (exit $LASTEXITCODE)" }

$wim = Join-Path $WorkDir "media\sources\boot.wim"
$mnt = Join-Path $WorkDir "mount"
Write-Host "[2/6] Mount boot.wim..." -ForegroundColor Cyan
Mount-WindowsImage -ImagePath $wim -Index 1 -Path $mnt

try {
  # 4) Add essential WinPE Optional Components (WMI, PowerShell, StorageWMI, NetFX, DismCmdlets)
  Write-Host "[3/6] Nhung goi WMI / PowerShell / StorageWMI / NetFX vao WinPE..." -ForegroundColor Cyan
  $ocDir = Join-Path $winpeRoot "amd64\WinPE_OCs"
  $cabs = @(
    "WinPE-WMI.cab", "en-us\WinPE-WMI_en-us.cab",
    "WinPE-NetFX.cab", "en-us\WinPE-NetFX_en-us.cab",
    "WinPE-Scripting.cab", "en-us\WinPE-Scripting_en-us.cab",
    "WinPE-PowerShell.cab", "en-us\WinPE-PowerShell_en-us.cab",
    "WinPE-StorageWMI.cab", "en-us\WinPE-StorageWMI_en-us.cab",
    "WinPE-DismCmdlets.cab", "en-us\WinPE-DismCmdlets_en-us.cab",
    "WinPE-EnhancedStorage.cab", "en-us\WinPE-EnhancedStorage_en-us.cab",
    "WinPE-RNDIS.cab", "en-us\WinPE-RNDIS_en-us.cab",
    "WinPE-Dot3Svc.cab", "en-us\WinPE-Dot3Svc_en-us.cab",
    "WinPE-WiFi.cab", "en-us\WinPE-WiFi_en-us.cab"
  )
  foreach ($c in $cabs) {
    $p = Join-Path $ocDir $c
    if (Test-Path $p) {
      Add-WindowsPackage -Path $mnt -PackagePath $p | Out-Null
      Write-Host "  + $c"
    }
  }

  # Optional: Export host drivers (NVMe/VMD/LAN/Wi-Fi) if requested
  if ($ExportHostDrivers) {
    New-Item -ItemType Directory -Force -Path $DriverDir | Out-Null
    Write-Host "  + Dang trich xuat driver tu may chu vao $DriverDir..."
    Export-WindowsDriver -Online -Destination $DriverDir | Out-Null
  }

  # Inject NVMe / VMD / LAN / Wi-Fi / Chipset drivers offline into boot.wim
  if ($DriverDir -and (Test-Path $DriverDir)) {
    Write-Host "  + Dang nhung toan bo driver (NVMe/VMD/LAN/Wi-Fi) tu $DriverDir vao WinPE..."
    Add-WindowsDriver -Path $mnt -Driver $DriverDir -Recurse -ForceUnsigned -ErrorAction SilentlyContinue | Out-Null
  }

  # 5) Embed Vietnamese system fonts + full KHC Portable Toolkit into X:\KHC\
  Write-Host "[4/6] Nhung Font Tieng Viet & toan bo bo cong cu KHC vao X:\KHC\..." -ForegroundColor Cyan
  foreach ($f in @("segoeui.ttf","segoeuib.ttf","tahoma.ttf","arial.ttf")) {
    $srcFont = Join-Path "C:\Windows\Fonts" $f
    if (Test-Path $srcFont) { Copy-Item $srcFont (Join-Path $mnt "Windows\Fonts\$f") -Force }
  }

  $khcDir = Join-Path $mnt "KHC"
  New-Item -ItemType Directory -Force -Path $khcDir | Out-Null
  if ($LiteMode) {
    $exeOnly = Join-Path $ToolsSource "khc-techkit.exe"
    if (Test-Path $exeOnly) { Copy-Item $exeOnly (Join-Path $khcDir "khc-techkit.exe") -Force }
    Write-Host "  + Che do LiteMode (~500 MB cho USB 2 GB): chi nhung khc-techkit.exe"
  } else {
    robocopy $ToolsSource $khcDir /E /MT:16 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
  }

  # Configure WinPE auto-launch (startnet.cmd): auto-load extra USB/local drivers + launch KHC TechKit
  dism /Image:"$mnt" /Set-ScratchSpace:512 | Out-Null
  $startnet = Join-Path $mnt "Windows\System32\startnet.cmd"
  $startBody = @"
@echo off
wpeinit
set "PATH=X:\KHC\01_Dev-Rust;%PATH%"
if exist "X:\KHC\Drivers" pnputil /add-driver "X:\KHC\Drivers\*.inf" /subdirs /install >nul 2>&1
for %%D in (C D E F G H I J K L M N O P Q R S T U V W Y Z) do (
  if exist "%%D:\Drivers" pnputil /add-driver "%%D:\Drivers\*.inf" /subdirs /install >nul 2>&1
)
start "" "X:\KHC\khc-techkit.exe"
"@
  [System.IO.File]::WriteAllText($startnet, $startBody, (New-Object System.Text.UTF8Encoding $false))

  Write-Host "[5/6] Luu & dong goi boot.wim..." -ForegroundColor Cyan
  Dismount-WindowsImage -Path $mnt -Save
} catch {
  Write-Host "Co loi xay ra, dang dismount bo thay doi de tranh hong mount..." -ForegroundColor Red
  Dismount-WindowsImage -Path $mnt -Discard -ErrorAction SilentlyContinue
  throw
}

# 6) Build bootable UEFI+Legacy ISO & copy directly to USB Boot
New-Item -ItemType Directory -Force -Path (Split-Path $OutIso -Parent) | Out-Null
Write-Host "[6/6] Tao file ISO boot UEFI/Legacy -> $OutIso..." -ForegroundColor Cyan
$isoCmd = Join-Path $env:TEMP "khc_makeiso.cmd"
@"
@echo off
call "$adkRoot\Deployment Tools\DandISetEnv.bat"
call MakeWinPEMedia /ISO /F "$WorkDir" "$OutIso"
"@ | Set-Content -Path $isoCmd -Encoding ASCII
& cmd.exe /c $isoCmd
if ($LASTEXITCODE -ne 0) { throw "MakeWinPEMedia that bai (exit $LASTEXITCODE)" }

if ($UsbLetter -and (Test-Path "$UsbLetter\")) {
  Write-Host "Dang chep KHC-WinPE-Pro.iso vao USB Boot ($UsbLetter\)..." -ForegroundColor Cyan
  robocopy (Split-Path $OutIso -Parent) "$UsbLetter\" (Split-Path $OutIso -Leaf) /J /NP /R:1 /W:1 | Out-Null
  Write-Host "HOAN TAT! Da co $UsbLetter\KHC-WinPE-Pro.iso san sang boot tren moi may khach!" -ForegroundColor Green
} else {
  Write-Host "HOAN TAT! File ISO tai: $OutIso" -ForegroundColor Green
}
