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

# 3) 7-Zip Standalone Console 7zr.exe (Official 7-zip.org)
try {
  $zDir = Join-Path $AppsDir "7-Zip"
  New-Item -ItemType Directory -Force -Path $zDir | Out-Null
  $zOut = Join-Path $zDir "7zr.exe"
  Write-Host "  + Downloading 7-Zip Console (7zr.exe)..." -ForegroundColor Green
  curl.exe -fsSL -o $zOut "https://www.7-zip.org/a/7zr.exe"
} catch {
  Write-Host "  ! 7-Zip skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 4) SumatraPDF Portable x64 (Open-Source PDF/Document Viewer for WinPE)
try {
  $spDir = Join-Path $AppsDir "SumatraPDF"
  $spZip = Join-Path $env:TEMP "SumatraPDF-portable.zip"
  New-Item -ItemType Directory -Force -Path $spDir | Out-Null
  Write-Host "  + Downloading SumatraPDF 3.5.2 Portable x64..." -ForegroundColor Green
  curl.exe -fsSL -o $spZip "https://www.sumatrapdfreader.org/dl/rel/3.5.2/SumatraPDF-3.5.2-64.zip"
  tar.exe -xf $spZip -C $spDir
  Remove-Item $spZip -Force -ErrorAction SilentlyContinue
} catch {
  Write-Host "  ! SumatraPDF skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 5) OpenKey Portable (Open-Source Vietnamese IME for WinPE)
try {
  $okDir = Join-Path $AppsDir "OpenKey"
  $okZip = Join-Path $env:TEMP "OpenKey-portable.zip"
  New-Item -ItemType Directory -Force -Path $okDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/tuyenvm/OpenKey/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match 'Windows.*\.zip$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading OpenKey $($rel.tag_name) (Vietnamese IME)..." -ForegroundColor Green
    curl.exe -fsSL -o $okZip $asset.browser_download_url
    tar.exe -xf $okZip -C $okDir
    Remove-Item $okZip -Force -ErrorAction SilentlyContinue
  }
} catch {
  Write-Host "  ! OpenKey skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 6) LibreHardwareMonitor Portable (Open-Source Sensors/SMART/Voltage Monitor)
try {
  $lhDir = Join-Path $AppsDir "LibreHardwareMonitor"
  $lhZip = Join-Path $env:TEMP "LibreHardwareMonitor-portable.zip"
  New-Item -ItemType Directory -Force -Path $lhDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match '\.zip$' -and $_.name -notmatch 'net472' } | Select-Object -First 1
  if (-not $asset) { $asset = $rel.assets | Where-Object { $_.name -match '\.zip$' } | Select-Object -First 1 }
  if ($asset) {
    Write-Host "  + Downloading LibreHardwareMonitor $($rel.tag_name)..." -ForegroundColor Green
    curl.exe -fsSL -o $lhZip $asset.browser_download_url
    tar.exe -xf $lhZip -C $lhDir
    Remove-Item $lhZip -Force -ErrorAction SilentlyContinue
  }
} catch {
  Write-Host "  ! LibreHardwareMonitor skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 7) Notepad++ Portable x64 (Open-Source Text/XML/Log Editor for WinPE)
try {
  $npDir = Join-Path $AppsDir "NotepadPlusPlus"
  $npZip = Join-Path $env:TEMP "npp-portable.zip"
  New-Item -ItemType Directory -Force -Path $npDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/notepad-plus-plus/notepad-plus-plus/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match 'portable\.x64\.zip$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading Notepad++ $($rel.tag_name) Portable x64..." -ForegroundColor Green
    curl.exe -fsSL -o $npZip $asset.browser_download_url
    tar.exe -xf $npZip -C $npDir
    Remove-Item $npZip -Force -ErrorAction SilentlyContinue
  }
} catch {
  Write-Host "  ! Notepad++ skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 8) WinXShell (Open-Source Lightweight WinPE Desktop / Taskbar / System Tray Shell)
try {
  $wxDir = Join-Path $AppsDir "WinXShell"
  $wxZip = Join-Path $env:TEMP "WinXShell-portable.zip"
  New-Item -ItemType Directory -Force -Path $wxDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/slorelee/WinXShell/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match '\.(zip|7z)$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading WinXShell $($rel.tag_name) (WinPE Taskbar/Tray Shell)..." -ForegroundColor Green
    curl.exe -fsSL -o $wxZip $asset.browser_download_url
    tar.exe -xf $wxZip -C $wxDir
    Remove-Item $wxZip -Force -ErrorAction SilentlyContinue
  }
} catch {
  Write-Host "  ! WinXShell skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 9) smartmontools / smartctl (Open-Source GPLv2 USB-Bridge & VMD SMART JSON Reader)
try {
  $smDir = Join-Path $AppsDir "smartmontools"
  $smZip = Join-Path $env:TEMP "smartmontools-win.zip"
  New-Item -ItemType Directory -Force -Path $smDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/smartmontools/smartmontools/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match 'win32-setup|win64.*\.zip$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading smartmontools $($rel.tag_name)..." -ForegroundColor Green
    curl.exe -fsSL -o $smZip $asset.browser_download_url
    if ($asset.name -match '\.zip$') {
      tar.exe -xf $smZip -C $smDir
      Remove-Item $smZip -Force -ErrorAction SilentlyContinue
    } else {
      Move-Item $smZip (Join-Path $smDir $asset.name) -Force
    }
  }
} catch {
  Write-Host "  ! smartmontools skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 10) LibreWolf Portable x64 (Open-Source Clean-AV Web Browser for WinPE)
try {
  $lwDir = Join-Path $AppsDir "LibreWolf"
  $lwZip = Join-Path $env:TEMP "librewolf-portable.zip"
  New-Item -ItemType Directory -Force -Path $lwDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://gitlab.com/api/v4/projects/44042130/releases/permalink/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets.links | Where-Object { $_.name -match 'windows-x86_64-portable\.zip$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading LibreWolf $($rel.tag_name) Portable x64..." -ForegroundColor Green
    curl.exe -fsSL -o $lwZip $asset.direct_asset_url
    tar.exe -xf $lwZip -C $lwDir
    Remove-Item $lwZip -Force -ErrorAction SilentlyContinue
  }
} catch {
  Write-Host "  ! LibreWolf skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 11) LocalSend Portable (Open-Source Cross-Platform AirDrop over Wi-Fi — >60k GitHub Stars)
try {
  $lsDir = Join-Path $AppsDir "LocalSend"
  $lsZip = Join-Path $env:TEMP "localsend-portable.zip"
  New-Item -ItemType Directory -Force -Path $lsDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/localsend/localsend/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match 'windows-x86-64\.zip$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading LocalSend $($rel.tag_name) Portable x64..." -ForegroundColor Green
    curl.exe -fsSL -o $lsZip $asset.browser_download_url
    tar.exe -xf $lsZip -C $lsDir
    Remove-Item $lsZip -Force -ErrorAction SilentlyContinue
  }
} catch {
  Write-Host "  ! LocalSend skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 12) Rufus Portable (Open-Source Bootable USB Creator — >30k GitHub Stars)
try {
  $rfDir = Join-Path $AppsDir "Rufus"
  New-Item -ItemType Directory -Force -Path $rfDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/pbatard/rufus/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match 'rufus-[0-9.]+p\.exe$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading Rufus $($rel.tag_name) Portable..." -ForegroundColor Green
    curl.exe -fsSL -o (Join-Path $rfDir "rufus-portable.exe") $asset.browser_download_url
  }
} catch {
  Write-Host "  ! Rufus skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

# 13) Bulk Crap Uninstaller Portable (Open-Source Deep App Uninstaller — >12k GitHub Stars)
try {
  $bcDir = Join-Path $AppsDir "BCUninstaller"
  $bcZip = Join-Path $env:TEMP "bcu-portable.zip"
  New-Item -ItemType Directory -Force -Path $bcDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/Klocman/Bulk-Crap-Uninstaller/releases/latest" -Headers @{ "User-Agent" = "KHC-Boot" }
  $asset = $rel.assets | Where-Object { $_.name -match 'portable\.zip$' } | Select-Object -First 1
  if ($asset) {
    Write-Host "  + Downloading BCUninstaller $($rel.tag_name) Portable..." -ForegroundColor Green
    curl.exe -fsSL -o $bcZip $asset.browser_download_url
    tar.exe -xf $bcZip -C $bcDir
    Remove-Item $bcZip -Force -ErrorAction SilentlyContinue
  }
} catch {
  Write-Host "  ! BCUninstaller skip: $($_.Exception.Message)" -ForegroundColor Yellow
}

Write-Host "HOAN TAT! Copy thu muc '$AppsDir' vao goc USB (\Apps\) de KHC Boot tu dong hien nut mo 1 cham." -ForegroundColor Cyan
