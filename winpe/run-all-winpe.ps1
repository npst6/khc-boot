$ErrorActionPreference = 'Stop'
$logPath = Join-Path $env:TEMP "khc-boot-winpe-build.log"
Start-Transcript -Path $logPath -Force | Out-Null
try {
  $scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
  $syncDrv   = Join-Path $scriptDir 'sync-universal-drivers.ps1'
  $builder   = Join-Path $scriptDir 'build-winpe-usb.ps1'
  $verifier  = Join-Path $scriptDir 'verify-winpe-iso.ps1'
  $drvDir    = Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE"
  $proOut    = Join-Path $env:TEMP "KHC-Boot-WinPE-Pro.iso"
  $liteOut   = Join-Path $env:TEMP "KHC-Boot-WinPE-Lite.iso"

  Write-Host "=== [1/4] GOM KHO DRIVER PHO QUAT (Intel VMD/RST, AMD RAID, NVMe, Wi-Fi, LAN, Touchpad I2C) ===" -ForegroundColor Cyan
  & $syncDrv -OutDir $drvDir

  Write-Host "=== [2/4] DUNG KHC-Boot-WinPE-Pro.iso (Full WMI/PowerShell/BitLocker/WinRE + Drivers) ===" -ForegroundColor Cyan
  & $builder -DriverDir $drvDir -OutIso $proOut

  Write-Host "=== [3/4] DUNG KHC-Boot-WinPE-Lite.iso (USB 2 GB) ===" -ForegroundColor Cyan
  & $builder -LiteMode -DriverDir $drvDir -OutIso $liteOut

  Write-Host "=== [4/4] KIEM CHUNG CAU TRUC BOOT UEFI + LEGACY ===" -ForegroundColor Cyan
  & $verifier -IsoPath $proOut
  & $verifier -IsoPath $liteOut

  Write-Host "=== HOAN TAT CA 2 BAN WINPE! Log: $logPath ===" -ForegroundColor Green
} finally {
  Stop-Transcript | Out-Null
}
