param(
  [switch]$FastRepack,
  [switch]$ProOnly
)
$ErrorActionPreference = 'Stop'
$logPath = Join-Path $env:TEMP "khc-boot-winpe-build.log"
Start-Transcript -Path $logPath -Force | Out-Null
try {
  $scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
  $syncDrv   = Join-Path $scriptDir 'sync-universal-drivers.ps1'
  $builder   = Join-Path $scriptDir 'build-winpe-usb.ps1'
  $verifier  = Join-Path $scriptDir 'verify-winpe-iso.ps1'
  $drvDir    = Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE"
  $cacheDir  = Join-Path $env:TEMP "KHC-Boot-BaseWim-Cache"
  $proBase   = Join-Path $cacheDir "KHC-Boot-Base-Pro.wim"
  $liteBase  = Join-Path $cacheDir "KHC-Boot-Base-Lite.wim"
  $proOut    = Join-Path $env:TEMP "KHC-Boot-WinPE-Pro.iso"
  $liteOut   = Join-Path $env:TEMP "KHC-Boot-WinPE-Lite.iso"

  if (-not $FastRepack -or -not (Test-Path $proBase)) {
    Write-Host "=== [1/4] GOM KHO DRIVER PHO QUAT (Intel VMD/RST, AMD RAID, NVMe, Wi-Fi, LAN, Touchpad I2C) ===" -ForegroundColor Cyan
    & $syncDrv -OutDir $drvDir
  }

  Write-Host "=== [2/4] DUNG KHC-Boot-WinPE-Pro.iso ===" -ForegroundColor Cyan
  if ($FastRepack -and (Test-Path $proBase)) {
    & $builder -BaseWim $proBase -SkipMaxCompress -OutIso $proOut
  } else {
    & $builder -DriverDir $drvDir -SaveBaseWim $proBase -OutIso $proOut
  }

  if (-not $ProOnly) {
    Write-Host "=== [3/4] DUNG KHC-Boot-WinPE-Lite.iso (UltraLite · USB 2 GB · RAM 1 GB) ===" -ForegroundColor Cyan
    if ($FastRepack -and (Test-Path $liteBase)) {
      & $builder -UltraLiteMode -BaseWim $liteBase -SkipMaxCompress -OutIso $liteOut
    } else {
      & $builder -UltraLiteMode -DriverDir $drvDir -SaveBaseWim $liteBase -OutIso $liteOut
    }
  }

  Write-Host "=== [4/4] KIEM CHUNG CAU TRUC BOOT UEFI + LEGACY ===" -ForegroundColor Cyan
  & $verifier -IsoPath $proOut
  if (-not $ProOnly) { & $verifier -IsoPath $liteOut }

  Write-Host "=== HOAN TAT WINPE! Log: $logPath ===" -ForegroundColor Green
} finally {
  Stop-Transcript | Out-Null
}
