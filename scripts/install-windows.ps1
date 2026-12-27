# KHC Boot 1-Line Installer for Windows (SHA-256 Verified · Zero Bloat)
# Usage: irm https://raw.githubusercontent.com/npst6/khc-boot/main/scripts/install-windows.ps1 | iex
$ErrorActionPreference = "Stop"
$Repo = "npst6/khc-boot"
$InstallDir = Join-Path $env:LOCALAPPDATA "KHC-Boot"
$Asset = "khc-boot-windows-x64.exe"

Write-Host "=== KHC Boot Installer (Windows x64 · SHA-256 Verified · 0 API Rate-Limit) ===" -ForegroundColor Cyan
$BaseUrl = "https://github.com/$Repo/releases/latest/download"

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$tmpExe = Join-Path $InstallDir "khc-boot.exe.downloading"
$finalExe = Join-Path $InstallDir "khc-boot.exe"

Write-Host "[1/3] Dang tai ban KHC Boot moi nhat..." -ForegroundColor Cyan
Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile $tmpExe -UseBasicParsing

Write-Host "[2/3] Dang xac minh SHA-256 (Fail-Closed)..." -ForegroundColor Cyan
$manifest = (Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -UseBasicParsing).Content
$expected = ($manifest -replace "`r", "" -split "`n" | Where-Object { $_ -match "\s+\*?$([regex]::Escape($Asset))\s*$" } | Select-Object -First 1) -replace "\s+.*", ""
$actual = (Get-FileHash $tmpExe -Algorithm SHA256).Hash.ToLower()
if (-not $expected -or ($expected.Trim().ToLower() -ne $actual)) {
    Remove-Item $tmpExe -Force -ErrorAction SilentlyContinue
    throw "CANH BAO: SHA-256 khong khop! Da huy cai dat."
}
Write-Host "  [OK] SHA-256 khop chinh xac: $actual" -ForegroundColor Green

Move-Item -Path $tmpExe -Destination $finalExe -Force

# Add $InstallDir to user PATH if not already present (lets users run `khc-boot` anywhere)
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $userPath -or ($userPath -split ';' | Where-Object { $_.TrimEnd('\') -ieq $InstallDir.TrimEnd('\') }).Count -eq 0) {
    $newPath = if ($userPath) { "$userPath;$InstallDir" } else { $InstallDir }
    [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
}

Write-Host "[3/3] Dang tao loi tat Start Menu & Desktop..." -ForegroundColor Cyan
$ws = New-Object -ComObject WScript.Shell
foreach ($lnkDir in @([Environment]::GetFolderPath("Desktop"), (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"))) {
    $sc = $ws.CreateShortcut((Join-Path $lnkDir "KHC Boot.lnk"))
    $sc.TargetPath = $finalExe
    $sc.WorkingDirectory = $InstallDir
    $sc.Description = "KHC Boot - Hardware Lab, OS Deploy & Rescue Suite"
    $sc.Save()
}

Write-Host "`nHOAN TAT! Da cai KHC Boot -> $finalExe (da them vao PATH)" -ForegroundColor Green
Start-Process $finalExe
