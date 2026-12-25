# KHC Boot Win11PE 1-Click Builder & Host Driver Harvester
# Self-elevates to Administrator, exports signed host drivers (Wi-Fi/NVMe/Touchpad) into PhoenixPE,
# syncs latest khc-boot.exe, mounts Windows 11 ISO if provided, and launches PEBakery ready to build.
param(
    [string]$PhoenixDir = "",
    [string]$Win11IsoPath = "",
    [string]$KhcBootExe = "",
    [switch]$HarvestHostDrivers
)

$ErrorActionPreference = "Stop"

# Auto-elevate to Administrator (required by DISM / PEBakery WIM mount)
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator
)
if (-not $isAdmin) {
    $argList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"")
    if ($PhoenixDir) { $argList += @("-PhoenixDir", "`"$PhoenixDir`"") }
    if ($Win11IsoPath) { $argList += @("-Win11IsoPath", "`"$Win11IsoPath`"") }
    if ($KhcBootExe) { $argList += @("-KhcBootExe", "`"$KhcBootExe`"") }
    if ($HarvestHostDrivers) { $argList += "-HarvestHostDrivers" }
    Write-Host "Yeu cau quyen Administrator de mount WIM va build Win11PE..." -ForegroundColor Cyan
    Start-Process powershell.exe -Verb RunAs -ArgumentList ($argList -join " ")
    exit 0
}

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $PhoenixDir) {
    $PhoenixDir = Join-Path $repoRoot "..\PhoenixPE"
}
if (-not (Test-Path $PhoenixDir)) {
    throw "Khong tim thay thu muc PhoenixPE tai '$PhoenixDir'. Truyen -PhoenixDir <duong-dan>."
}

# 1. Sync latest khc-boot.exe into PhoenixPE Workbench stage
$stageDir = Join-Path $PhoenixDir "Workbench\KHC-Boot-Stage"
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
if (-not $KhcBootExe) {
    $cand = Join-Path $repoRoot "target\release\khc-boot.exe"
    if (Test-Path $cand) { $KhcBootExe = $cand }
}
if ($KhcBootExe -and (Test-Path $KhcBootExe)) {
    Copy-Item $KhcBootExe (Join-Path $stageDir "khc-boot.exe") -Force
    Write-Host "[OK] Da cap nhat khc-boot.exe vao $stageDir" -ForegroundColor Green
}

# 2. Sync KHC_Boot scripts into PhoenixPE Projects
$appScriptSrc = Join-Path $PSScriptRoot "phoenixpe\KHC_Boot.script"
$drvScriptSrc = Join-Path $PSScriptRoot "phoenixpe\KHC_Boot_Drivers.script"
$appDst = Join-Path $PhoenixDir "Projects\PhoenixPE\Applications\System"
$drvDst = Join-Path $PhoenixDir "Projects\PhoenixPE\Drivers"
if (Test-Path $appScriptSrc) {
    New-Item -ItemType Directory -Force -Path $appDst | Out-Null
    Copy-Item $appScriptSrc (Join-Path $appDst "KHC_Boot.script") -Force
}
if (Test-Path $drvScriptSrc) {
    New-Item -ItemType Directory -Force -Path $drvDst | Out-Null
    Copy-Item $drvScriptSrc (Join-Path $drvDst "KHC_Boot_Drivers.script") -Force
}

# 3. Optional: Harvest signed host drivers (Wi-Fi / NVMe / Touchpad / LAN) for real-world WinPE support
$drvPackDir = Join-Path $PhoenixDir "Workbench\KHC-Drivers"
New-Item -ItemType Directory -Force -Path $drvPackDir | Out-Null
if ($HarvestHostDrivers) {
    Write-Host "[*] Dang trich xuat kho Driver chinh chu cua may hien tai -> $drvPackDir ..." -ForegroundColor Cyan
    & dism.exe /Online /Export-Driver /Destination:"$drvPackDir"
    Write-Host "[OK] Da gom xong Driver Pack vao $drvPackDir" -ForegroundColor Green
}

# 4. Mount Windows 11 ISO if provided and not yet mounted
if ($Win11IsoPath -and (Test-Path $Win11IsoPath)) {
    $img = Get-DiskImage -ImagePath $Win11IsoPath -ErrorAction SilentlyContinue
    if (-not $img -or -not $img.Attached) {
        Mount-DiskImage -ImagePath $Win11IsoPath | Out-Null
        Start-Sleep -Seconds 2
    }
    $drv = (Get-DiskImage -ImagePath $Win11IsoPath | Get-Volume).DriveLetter
    Write-Host "[OK] Windows 11 ISO da mount tai ${drv}:\" -ForegroundColor Green
}

# 5. Launch PEBakeryLauncher.exe ready for 1-click Play
$launcher = Join-Path $PhoenixDir "PEBakeryLauncher.exe"
if (-not (Test-Path $launcher)) {
    throw "Khong tim thay PEBakeryLauncher.exe trong $PhoenixDir"
}
Write-Host "[OK] Khoi dong PEBakeryLauncher.exe — bam nut Play (Build) de xuat KHC_Boot.iso!" -ForegroundColor Green
Start-Process -FilePath $launcher -WorkingDirectory $PhoenixDir
