<#
.SYNOPSIS
  KHC Delta Updater (sieu nhe ~3.7 MB): Chi tai duy nhat file khc-techkit.exe moi nhat tu GitHub Release
  va tu dong cap nhat vao tat ca USB ky thuat (K:\, H:\) + o T5 (D:\) ma KHONG can build lai ISO WinPE!
#>
param(
  [string]$Repo = "npst6/techkit-pro"
)
$ErrorActionPreference = 'Stop'

Write-Host "=== TechKit Pro - Cap nhat nhanh sieu nhe (~2 MB, 0 can build lai ISO) ===" -ForegroundColor Cyan

$tmpExe = Join-Path $env:TEMP "techkit-pro-latest.exe"
$tmpDir = Join-Path $env:TEMP "techkit_delta_dl"
if (Test-Path $tmpDir) { Remove-Item $tmpDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

if (Get-Command gh -ErrorAction SilentlyContinue) {
  $tag = (gh release view --repo $Repo --json tagName --jq ".tagName").Trim()
  Write-Host "[1/2] Phien ban moi nhat tren GitHub: $tag -> dang tai file .exe (~3.6 MB) + SHA256SUMS..." -ForegroundColor Cyan
  gh release download $tag --repo $Repo --pattern "*.exe" --dir $tmpDir
  gh release download $tag --repo $Repo --pattern "SHA256SUMS.txt" --dir $tmpDir 2>$null
  $dl = Get-ChildItem $tmpDir -Filter "*.exe" | Select-Object -First 1
  if (-not $dl) { throw "Khong tim thay file .exe trong Release $tag!" }
  Copy-Item $dl.FullName $tmpExe -Force
} else {
  $api = Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest"
  $asset = $api.assets | Where-Object { $_.name -like "*.exe" } | Select-Object -First 1
  if (-not $asset) { throw "Khong tim thay tep .exe trong ban phat hanh moi nhat!" }
  Write-Host "[1/2] Dang tai $($api.tag_name) ($($asset.name))..." -ForegroundColor Cyan
  Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $tmpExe
  $shaAsset = $api.assets | Where-Object { $_.name -eq "SHA256SUMS.txt" } | Select-Object -First 1
  if ($shaAsset) {
    Invoke-WebRequest -Uri $shaAsset.browser_download_url -OutFile (Join-Path $tmpDir "SHA256SUMS.txt")
  }
}

# Verify SHA-256 integrity if SHA256SUMS.txt is present in the release
$shaFile = Join-Path $tmpDir "SHA256SUMS.txt"
if (Test-Path $shaFile) {
  $actualHash = (Get-FileHash $tmpExe -Algorithm SHA256).Hash.ToUpper()
  $expectedText = (Get-Content $shaFile -Raw).ToUpper()
  if ($expectedText -notmatch $actualHash) {
    throw "CANH BAO: Ma bam SHA-256 KHONG KHOP ($actualHash)! Huy cap nhat de bao ve USB."
  }
  $shortHash = $actualHash.Substring(0, 16)
  Write-Host "  + Xac minh SHA-256 HOP LE ($shortHash)" -ForegroundColor Green
}

$mb = [math]::Round((Get-Item $tmpExe).Length / 1MB, 2)
Write-Host "[2/2] Tai xong ($mb MB). Dang cap nhat dong loat vao T5 & moi USB ky thuat..." -ForegroundColor Cyan

$updated = 0
# Update D:\05_Portable-Tools if present
foreach ($fixed in @(
  "D:\05_Portable-Tools\techkit-pro.exe",
  "D:\05_Portable-Tools\02_Ky-Thuat-PC\Test-Phan-Cung\techkit-pro.exe"
)) {
  if (Test-Path (Split-Path $fixed -Parent)) {
    Copy-Item $tmpExe $fixed -Force
    Unblock-File $fixed -ErrorAction SilentlyContinue
    Write-Host "  + Da cap nhat: $fixed" -ForegroundColor Green
    $updated++
  }
}

# Auto-detect every mounted USB drive containing KHC-WINPE or 05_Portable-Tools
Get-Volume | Where-Object { $_.DriveLetter -and ($_.DriveType -eq 'Removable' -or $_.FileSystemLabel -match 'WINPE|BOOT') } | ForEach-Object {
  $dl = $_.DriveLetter
  if ((Test-Path "${dl}:\techkit-pro.exe") -or (Test-Path "${dl}:\khc-techkit.exe") -or (Test-Path "${dl}:\sources\boot.wim")) {
    Copy-Item $tmpExe "${dl}:\techkit-pro.exe" -Force
    Unblock-File "${dl}:\techkit-pro.exe" -ErrorAction SilentlyContinue
    Write-Host "  + Da cap nhat USB Boot: ${dl}:\techkit-pro.exe" -ForegroundColor Green
    $updated++
  }
  if (Test-Path "${dl}:\05_Portable-Tools") {
    Copy-Item $tmpExe "${dl}:\05_Portable-Tools\techkit-pro.exe" -Force
    Unblock-File "${dl}:\05_Portable-Tools\techkit-pro.exe" -ErrorAction SilentlyContinue
    Write-Host "  + Da cap nhat USB Tools: ${dl}:\05_Portable-Tools\techkit-pro.exe" -ForegroundColor Green
    $updated++
  }
}

Remove-Item $tmpExe -Force -ErrorAction SilentlyContinue
Write-Host "HOAN TAT! Da cap nhat nhanh $updated vi tri chi voi $mb MB (khong mat du lieu, khong can tao lai USB)!" -ForegroundColor Green
