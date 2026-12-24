$ErrorActionPreference = 'Stop'
$logPath = Join-Path $env:TEMP "techkit-winpe-build.log"
Start-Transcript -Path $logPath -Force | Out-Null
try {
  $scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
  $builder = Join-Path $scriptDir 'build-winpe-usb.ps1'

  Write-Host "=== [1/2] DANG DUNG TechKit-WinPE-Pro.iso ===" -ForegroundColor Cyan
  & $builder

  Write-Host "=== [2/2] DANG DUNG TechKit-WinPE-Lite.iso (USB 2 GB) ===" -ForegroundColor Cyan
  $liteOut = Join-Path $env:TEMP "TechKit-WinPE-Lite.iso"
  & $builder -LiteMode -OutIso $liteOut

  Write-Host "=== HOAN TAT CA 2 BAN WINPE! Log: $logPath ===" -ForegroundColor Green
} finally {
  Stop-Transcript | Out-Null
}
