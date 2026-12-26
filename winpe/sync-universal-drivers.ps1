<#
.SYNOPSIS
  Collects Universal Storage (Intel VMD/RST NVMe, AMD RAID), LAN, Wi-Fi, USB4 & Touchpad I2C drivers
  from both the local Windows DriverStore AND multi-vendor offline packs (winpe\offline-drivers\ or -ExtraDriverDirs).
#>
param(
  [string]$OutDir = (Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE"),
  [string[]]$ExtraDriverDirs = @(),
  [string]$UsbLetter = ""
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$defaultOffline = Join-Path $scriptDir "offline-drivers"
$allExtraDirs = @()
if (Test-Path $defaultOffline) { $allExtraDirs += $defaultOffline }
foreach ($ed in $ExtraDriverDirs) {
  if ($ed -and (Test-Path $ed)) { $allExtraDirs += $ed }
}

Write-Host "[1/3] Gom driver Storage (Intel VMD/RST Gen 11-15, AMD RAID, NVMe), LAN, Wi-Fi 6E/7, USB4, Touchpad I2C tu DriverStore..." -ForegroundColor Cyan
$regex = '^(iastor|iastorvd|iastorac|vmd|stornvme|storahci|nvme|c_nvme|rcraid|rcbottom|netrt|netwtw|rtwlane|e1d|e1r|e2f|rt640|rt25cx|rt68cx|rtux|rtcx|ndis|rndis|mtkwl|mtk|rz6|qca|qcx|athw|bcmdhd|usbhub|usbxhci|usb4|hidi2c|ialpss2|amdi2c|etd|elan|synpd|alps|goodix|asusptp)'
$dirs = Get-ChildItem 'C:\Windows\System32\DriverStore\FileRepository' -Directory -ErrorAction SilentlyContinue |
  Where-Object { $_.Name -match $regex }

function Get-DriverCategory([string]$name) {
  if ($name -match '^(iastor|vmd|stornvme|storahci|nvme|c_nvme|rcraid|rcbottom)') { return 'Storage' }
  if ($name -match '^(netwtw|rtwlane|mtkwl|mtk|rz6|qca|qcx|athw|bcmdhd)') { return 'WiFi' }
  if ($name -match '^(netrt|e1d|e1r|e2f|rt640|rt25cx|rt68cx|rtux|rtcx|ndis|rndis)') { return 'LAN' }
  if ($name -match '^(hidi2c|ialpss2|amdi2c|etd|elan|synpd|alps|goodix|asusptp)') { return 'Touchpad' }
  return 'USB'
}

$count = 0
$offlineCount = 0
$pkgNames = @()
$byCat = @{ Storage = 0; WiFi = 0; LAN = 0; Touchpad = 0; USB = 0 }
foreach ($d in $dirs) {
  $target = Join-Path $OutDir $d.Name
  if (!(Test-Path $target)) {
    Copy-Item $d.FullName $target -Recurse -Force -ErrorAction SilentlyContinue
  }
  $pkgNames += $d.Name
  $byCat[(Get-DriverCategory $d.Name)]++
  $count++
}

Write-Host "[2/3] Gop kho driver ngoai tuyen da hang (Intel VMD / AMD RAID / MediaTek / Qualcomm / Realtek)..." -ForegroundColor Cyan
foreach ($extraRoot in $allExtraDirs) {
  $infDirs = Get-ChildItem $extraRoot -Recurse -File -Filter '*.inf' -ErrorAction SilentlyContinue |
    Select-Object -ExpandProperty Directory -Unique
  foreach ($infDir in $infDirs) {
    $safeName = "offline_" + ($infDir.Name -replace '[^A-Za-z0-9_.-]', '_')
    $target = Join-Path $OutDir $safeName
    if (!(Test-Path $target)) {
      Copy-Item $infDir.FullName $target -Recurse -Force -ErrorAction SilentlyContinue
    }
    $pkgNames += $safeName
    $offlineCount++
  }
}

$mb = [math]::Round(((Get-ChildItem $OutDir -Recurse -File | Measure-Object Length -Sum).Sum / 1MB), 1)
@{
  generated_at = (Get-Date).ToString("s")
  package_count = $count + $offlineCount
  driverstore_count = $count
  offline_pack_count = $offlineCount
  categories = $byCat
  total_mb = $mb
  packages = $pkgNames
} | ConvertTo-Json -Depth 4 | Set-Content -Path (Join-Path $OutDir "drivers-manifest.json") -Encoding UTF8
Write-Host ("  -> Tong cong: {0} goi ({1} DriverStore + {2} Offline Pack · {3:N1} MB) tai {4}" -f ($count + $offlineCount), $count, $offlineCount, $mb, $OutDir) -ForegroundColor Green

if ($UsbLetter -and (Test-Path "$UsbLetter\")) {
  $usbDrv = "$UsbLetter\Drivers"
  Write-Host "[3/3] Dong bo kho driver sang $usbDrv..." -ForegroundColor Cyan
  New-Item -ItemType Directory -Force -Path $usbDrv | Out-Null
  robocopy $OutDir $usbDrv /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
  Write-Host "HOAN TAT! WinPE se tu dong nap toan bo driver khi khoi dong." -ForegroundColor Green
}
