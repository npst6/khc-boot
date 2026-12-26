<#
.SYNOPSIS
  Collects Universal Storage (Intel VMD/RST NVMe), LAN, Wi-Fi & USB drivers from the Windows DriverStore
  into OutDir and optionally syncs them to a USB drive's Drivers\ folder.
#>
param(
  [string]$OutDir = (Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE"),
  [string]$UsbLetter = ""
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Write-Host "[1/2] Gom toan bo driver Storage (Intel VMD/RST Gen 11-15, AMD RAID, NVMe), LAN 1G/2.5G/5G, Wi-Fi 6E/7, USB4, Touchpad I2C tu DriverStore..." -ForegroundColor Cyan
$regex = '^(iastor|iastorvd|iastorac|vmd|stornvme|storahci|nvme|c_nvme|rcraid|rcbottom|netrt|netwtw|rtwlane|e1d|e1r|e2f|rt640|rt25cx|rt68cx|rtux|rtcx|ndis|rndis|mtkwl|mtk|rz6|qca|qcx|athw|bcmdhd|usbhub|usbxhci|usb4|hidi2c|ialpss2|amdi2c|etd|elan|synpd|alps|goodix|asusptp)'
$dirs = Get-ChildItem 'C:\Windows\System32\DriverStore\FileRepository' -Directory -ErrorAction SilentlyContinue |
  Where-Object { $_.Name -match $regex }

$count = 0
$pkgNames = @()
foreach ($d in $dirs) {
  $target = Join-Path $OutDir $d.Name
  if (!(Test-Path $target)) {
    Copy-Item $d.FullName $target -Recurse -Force -ErrorAction SilentlyContinue
  }
  $pkgNames += $d.Name
  $count++
}
$mb = [math]::Round(((Get-ChildItem $OutDir -Recurse -File | Measure-Object Length -Sum).Sum / 1MB), 1)
@{
  generated_at = (Get-Date).ToString("s")
  package_count = $count
  total_mb = $mb
  packages = $pkgNames
} | ConvertTo-Json -Depth 3 | Set-Content -Path (Join-Path $OutDir "drivers-manifest.json") -Encoding UTF8
Write-Host ("  -> Tong cong: {0} goi driver ({1:N1} MB) tai {2} (da ghi drivers-manifest.json)" -f $count, $mb, $OutDir) -ForegroundColor Green

if ($UsbLetter -and (Test-Path "$UsbLetter\")) {
  $usbDrv = "$UsbLetter\Drivers"
  Write-Host "[2/2] Dong bo kho driver sang $usbDrv..." -ForegroundColor Cyan
  New-Item -ItemType Directory -Force -Path $usbDrv | Out-Null
  robocopy $OutDir $usbDrv /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
  Write-Host "HOAN TAT! WinPE se tu dong nap toan bo driver khi khoi dong." -ForegroundColor Green
}
