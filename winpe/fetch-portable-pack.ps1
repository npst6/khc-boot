<#
.SYNOPSIS
  Downloads 100% official open-source Portable Companion Apps into a USB \Apps\ folder
  so KHC Boot WinPE automatically discovers and launches them with 1 click:
    - RustDesk Portable (Open-Source Remote Support for WinPE)
    - TestDisk & PhotoRec (Deep Partition & RAW Data Recovery)
    - 7-Zip Console (Archive extraction)
#>
param(
  [string]$AppsDir = (Join-Path $env:TEMP "KHC-Boot-USB-Apps")
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $AppsDir | Out-Null

Write-Host "=== KHC Boot Open-Source Portable Companion Pack ===" -ForegroundColor Cyan
Write-Host "Target: $AppsDir"

# 1) RustDesk Portable x64 (Official GitHub Release)
try {
  $rdDir = Join-Path $AppsDir "RustDesk"
  New-Item -ItemType Directory -Force -Path $rdDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/rustdesk/rustdesk/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match 'x86_64\.exe$' -and $_.name -notmatch 'msi' } | Select-Object -First 1
  if ($asset) {
    $out = Join-Path $rdDir "RustDesk-Portable.exe"
    Write-Host "  + Downloading RustDesk $($rel.tag_name) -> $out" -ForegroundColor Green
    curl.exe -fsSL -o $out $asset.browser_download_url
  }
} catch {
  Write-Host "  ! RustDesk skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 2) TestDisk & PhotoRec 7.2 Win64 (Official CGSecurity)
try {
  $tdDir = Join-Path $AppsDir "TestDisk-PhotoRec"
  $tdZip = Join-Path $env:TEMP "testdisk-7.2.win64.zip"
  New-Item -ItemType Directory -Force -Path $tdDir | Out-Null
  Write-Host "  + Downloading TestDisk & PhotoRec 7.2 Win64..." -ForegroundColor Green
  curl.exe -fsSL -o $tdZip "https://www.cgsecurity.org/testdisk-7.2.win64.zip"
  tar.exe -xf $tdZip -C $tdDir
  Remove-Item $tdZip -Force -ErrorAction SilentlyContinue
} catch {
  Write-Host "  ! TestDisk skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

Write-Host "HOAN TAT! Copy thu muc '$AppsDir' vao goc USB (\Apps\) de KHC Boot tu dong hien nut mo 1 cham." -ForegroundColor Cyan
