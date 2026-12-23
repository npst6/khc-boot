$ErrorActionPreference = 'Stop'
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$builder = Join-Path $scriptDir 'build-winpe-usb.ps1'

Write-Host "=== [1/2] DANG DUNG KHC-WinPE-Pro.iso ===" -ForegroundColor Cyan
& $builder

Write-Host "=== [2/2] DANG DUNG KHC-WinPE-Lite.iso (USB 2 GB) ===" -ForegroundColor Cyan
& $builder -LiteMode -OutIso "D:\04_Cai-Dat\01_OS-ISO\Boot_Rescue\KHC-WinPE-Lite.iso"

Write-Host "=== HOAN TAT CA 2 BAN WINPE! ===" -ForegroundColor Green
