<#
.SYNOPSIS
  Harvests universal Storage/VMD/NVMe/LAN/Wi-Fi/USB4/Touchpad drivers and packs them into
  KHC-Drivers-Pack.7z (or .zip) + SHA256 for GitHub Releases & offline WinPE injection.
#>
param(
  [string]$DriverDir = (Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE"),
  [string]$OutArchive = (Join-Path $env:TEMP "KHC-Drivers-Pack.zip")
)
$ErrorActionPreference = 'Stop'

$syncScript = Join-Path $PSScriptRoot "sync-universal-drivers.ps1"
& $syncScript -OutDir $DriverDir

if (Test-Path $OutArchive) { Remove-Item $OutArchive -Force }
$sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
if (-not $sevenZip -and (Test-Path "C:\Program Files\7-Zip\7z.exe")) { $sevenZip = "C:\Program Files\7-Zip\7z.exe" }

if ($sevenZip -and $OutArchive.EndsWith(".7z")) {
  & $sevenZip a -t7z -mx=7 $OutArchive "$DriverDir\*" | Out-Null
} else {
  Compress-Archive -Path "$DriverDir\*" -DestinationPath $OutArchive -CompressionLevel Optimal -Force
}

$hash = (Get-FileHash -Algorithm SHA256 -Path $OutArchive).Hash.ToLowerInvariant()
$mb = [math]::Round((Get-Item $OutArchive).Length / 1MB, 1)
Write-Host "[OK] Da dong goi Driver Pack: $OutArchive ($mb MB)" -ForegroundColor Green
Write-Host "SHA-256: $hash" -ForegroundColor Cyan
