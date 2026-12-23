<#
.SYNOPSIS
  Huong dan & kich ban tu dong nhung khc-techkit.exe vao WinPE sach (Windows ADK) de boot qua USB Ventoy.
.NOTES
  Chay bang PowerShell Administrator tren may da cai Windows ADK + WinPE Add-on:
    winget install Microsoft.WindowsADK
    winget install Microsoft.WindowsADK.WinPEAddon
#>
param(
  [string]$WorkDir = "C:\KHC-WinPE-Build",
  [string]$TechKitExe = "D:\Dev-Data\repos\khc-techkit\target\release\khc-techkit.exe",
  [string]$OutIso = "D:\04_Cai-Dat\01_OS-ISO\Boot_Rescue\KHC-WinPE.iso"
)

$ErrorActionPreference = 'Stop'
if (-not (Test-Path $TechKitExe)) {
  Write-Error "Khong tim thay $TechKitExe. Hay tai khc-techkit-windows-x64.exe tu GitHub Actions hoac build bang cargo build --release."
}

$adkRoot = "C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit"
$winpeRoot = Join-Path $adkRoot "Windows Preinstallation Environment"
if (-not (Test-Path $winpeRoot)) {
  Write-Host "Chua cai Windows ADK + WinPE Add-on. Cai bang:" -ForegroundColor Yellow
  Write-Host "  winget install Microsoft.WindowsADK"
  Write-Host "  winget install Microsoft.WindowsADK.WinPEAddon"
  exit 1
}

Write-Host "[1/4] Tao cay WinPE amd64 tai $WorkDir..."
if (Test-Path $WorkDir) { Remove-Item $WorkDir -Recurse -Force }
cmd /c "`"$adkRoot\Deployment Tools\DandISetEnv.bat`" && copype amd64 `"$WorkDir`""

Write-Host "[2/4] Mount boot.wim va nhung khc-techkit.exe..."
$wim = Join-Path $WorkDir "media\sources\boot.wim"
$mnt = Join-Path $WorkDir "mount"
Mount-WindowsImage -ImagePath $wim -Index 1 -Path $mnt

New-Item -ItemType Directory -Force -Path (Join-Path $mnt "KHC") | Out-Null
Copy-Item $TechKitExe (Join-Path $mnt "KHC\khc-techkit.exe") -Force

# Tu dong mo KHC TechKit khi vao WinPE
$startnet = Join-Path $mnt "Windows\System32\startnet.cmd"
Add-Content -Path $startnet -Value "`r`nstart `"`" X:\KHC\khc-techkit.exe"

Write-Host "[3/4] Luu boot.wim..."
Dismount-WindowsImage -Path $mnt -Save

Write-Host "[4/4] Dong goi ISO -> $OutIso..."
cmd /c "`"$adkRoot\Deployment Tools\DandISetEnv.bat`" && MakeWinPEMedia /ISO `"$WorkDir`" `"$OutIso`""
Write-Host "HOAN TAT! Chep $OutIso vao USB Ventoy de boot truc tiep." -ForegroundColor Green
