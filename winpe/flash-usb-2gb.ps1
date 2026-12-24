<#
.SYNOPSIS
  Nap thang KHC-WinPE-Lite.iso (627 MB) + 32 goi Driver (207 MB) + khc-techkit.exe (3.7 MB)
  len USB 2 GB (tu khoa an toan: chi chon USB < 4 GB, tuyet doi khong dung C:/D:/H:).
#>
param(
  [string]$IsoPath   = "D:\04_Cai-Dat\01_OS-ISO\Boot_Rescue\KHC-WinPE-Lite.iso",
  [string]$DriverDir = "D:\04_Cai-Dat\02_Drivers-WinPE",
  [string]$ExePath   = "D:\05_Portable-Tools\khc-techkit.exe",
  [string]$TargetLetter = "K"
)
$ErrorActionPreference = 'Stop'
Start-Transcript -Path "D:\Dev-Data\Cache\flash-usb-2gb.log" -Force | Out-Null

try {
  $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if (-not $isAdmin) { throw "Can chay bang quyen Administrator!" }

  if (-not (Test-Path $IsoPath)) { throw "Khong tim thay $IsoPath" }

  # Safety lock: ONLY select a USB disk smaller than 4 GB
  $usb = Get-Disk | Where-Object { $_.BusType -eq 'USB' -and $_.Size -gt 500MB -and $_.Size -lt 4GB } | Select-Object -First 1
  if (-not $usb) {
    throw "KHONG TIM THAY USB 2 GB (< 4 GB) dang cam! (An toan: khong dung o C:, D: T5 hay USB H: 64GB)"
  }

  $diskNum = $usb.Number
  $sizeGb  = [math]::Round($usb.Size / 1GB, 2)
  Write-Host "[1/4] Da khoa dung USB 2 GB: Disk $diskNum ($($usb.FriendlyName) - $sizeGb GB)" -ForegroundColor Cyan

  # Format FAT32 + Active (boots both UEFI and Legacy BIOS)
  Write-Host "[2/4] Dang tao phan vung FAT32 bootable (UEFI + Legacy) -> ${TargetLetter}: ..." -ForegroundColor Cyan
  $dpFile = Join-Path $env:TEMP "khc_flash_2gb.txt"
@"
select disk $diskNum
clean
convert mbr
create partition primary
format fs=fat32 quick label="KHC-WINPE"
active
assign letter=$TargetLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
  & diskpart.exe /s $dpFile
  if ($LASTEXITCODE -ne 0) { throw "diskpart that bai (exit $LASTEXITCODE)" }
  Start-Sleep -Seconds 2

  # Mount KHC-WinPE-Lite.iso and copy all boot files to USB root
  Write-Host "[3/4] Dang nap KHC-WinPE-Lite.iso vao ${TargetLetter}:\ ..." -ForegroundColor Cyan
  $mounted = Mount-DiskImage -ImagePath $IsoPath -PassThru
  try {
    $isoDrive = ($mounted | Get-Volume).DriveLetter
    if (-not $isoDrive) { throw "Khong lay duoc ky tu o sau khi mount ISO!" }
    & robocopy.exe "${isoDrive}:\" "${TargetLetter}:\" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
  } finally {
    Dismount-DiskImage -ImagePath $IsoPath | Out-Null
  }

  # Copy khc-techkit.exe (v1.1.0) + 32 driver packages onto USB 2 GB
  Write-Host "[4/4] Dang chep khc-techkit.exe + 32 goi Driver VMD/LAN/Wi-Fi vao ${TargetLetter}:\ ..." -ForegroundColor Cyan
  if (Test-Path $ExePath) {
    Copy-Item $ExePath "${TargetLetter}:\khc-techkit.exe" -Force
  }
  if (Test-Path $DriverDir) {
    New-Item -ItemType Directory -Force -Path "${TargetLetter}:\Drivers" | Out-Null
    & robocopy.exe $DriverDir "${TargetLetter}:\Drivers" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
  }

  $freeMb = [math]::Round(((Get-Volume -DriveLetter $TargetLetter).SizeRemaining / 1MB), 1)
  Write-Host "HOAN TAT 100%! USB 2 GB (${TargetLetter}:\) da san sang boot UEFI & Legacy (con trong $freeMb MB)!" -ForegroundColor Green
} finally {
  Stop-Transcript | Out-Null
}
