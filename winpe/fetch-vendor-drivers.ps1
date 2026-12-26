<#
.SYNOPSIS
  Prepares and extracts official multi-vendor offline WinPE driver packs (Intel VMD/RST,
  AMD RAID/NVMe, Intel/Realtek/MediaTek/Qualcomm Wi-Fi & LAN, Touchpad I2C) into
  winpe\offline-drivers\ and runs sync-universal-drivers.ps1.
#>
param(
  [string]$SourceArchiveDir = "",
  [string]$OutDir = (Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE")
)
$ErrorActionPreference = 'Stop'
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$offlineRoot = Join-Path $scriptDir "offline-drivers"
$catalogPath = Join-Path $scriptDir "vendor-drivers-catalog.json"

New-Item -ItemType Directory -Force -Path $offlineRoot | Out-Null
$catalog = Get-Content $catalogPath -Raw -Encoding UTF8 | ConvertFrom-Json

Write-Host "=== KHC Boot Multi-Vendor Offline Driver Manager ===" -ForegroundColor Cyan
foreach ($pack in $catalog.packs) {
  $dir = Join-Path $offlineRoot $pack.folder
  New-Item -ItemType Directory -Force -Path $dir | Out-Null
  $infCount = (Get-ChildItem $dir -Recurse -Filter '*.inf' -ErrorAction SilentlyContinue | Measure-Object).Count
  $state = if ($infCount -gt 0) { "[OK: $infCount .inf]" } else { "[TRONG - tai tu: $($pack.official_url)]" }
  Write-Host ("  - {0,-24} ({1}) {2}" -f $pack.id, $pack.applies_to, $state)
}

if ($SourceArchiveDir -and (Test-Path $SourceArchiveDir)) {
  Write-Host "`nGiai nen cac goi .zip/.cab tu $SourceArchiveDir vao $offlineRoot..." -ForegroundColor Cyan
  foreach ($zip in Get-ChildItem $SourceArchiveDir -Filter '*.zip' -ErrorAction SilentlyContinue) {
    $dest = Join-Path $offlineRoot $zip.BaseName
    Expand-Archive -Path $zip.FullName -DestinationPath $dest -Force
    Write-Host "  + Da giai nen ZIP: $($zip.Name)" -ForegroundColor Green
  }
  foreach ($cab in Get-ChildItem $SourceArchiveDir -Filter '*.cab' -ErrorAction SilentlyContinue) {
    $dest = Join-Path $offlineRoot $cab.BaseName
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    & expand.exe $cab.FullName -F:* $dest | Out-Null
    Write-Host "  + Da giai nen CAB: $($cab.Name)" -ForegroundColor Green
  }
}

Write-Host "`nDang tong hop DriverStore + Offline Packs..." -ForegroundColor Cyan
& (Join-Path $scriptDir "sync-universal-drivers.ps1") -OutDir $OutDir
