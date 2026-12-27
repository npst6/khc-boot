<#
.SYNOPSIS
  Flashes KHC-Boot-WinPE-Lite.iso + Drivers + khc-boot.exe onto a 2 GB USB (< 4 GB safety lock).
#>
param(
  [string]$IsoPath      = "",
  [string]$DriverDir    = (Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE"),
  [string]$ExePath      = (Join-Path (Split-Path -Parent $PSScriptRoot) "target\release\khc-boot.exe"),
  [string]$TargetLetter = ""
)
$ErrorActionPreference = 'Stop'
Start-Transcript -Path (Join-Path $env:TEMP "khc-boot-flash-usb-2gb.log") -Force | Out-Null

try {
  $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if (-not $isAdmin) { throw "Can chay bang quyen Administrator!" }

  if (-not $IsoPath -or -not (Test-Path $IsoPath)) {
    $candidates = @(
      (Join-Path $env:TEMP "KHC-Boot-WinPE-Lite.iso"),
      (Join-Path $PSScriptRoot "KHC-Boot-WinPE-Lite.iso"),
      (Join-Path (Split-Path -Parent $PSScriptRoot) "KHC-Boot-WinPE-Lite.iso")
    )
    $IsoPath = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
  }
  if (-not $IsoPath -or -not (Test-Path $IsoPath)) {
    throw "Khong tim thay KHC-Boot-WinPE-Lite.iso! Hay truyen -IsoPath 'duong\dan\KHC-Boot-WinPE-Lite.iso' hoac dung tab Quan ly USB Boot trong KHC Boot."
  }

  # Safety lock: ONLY select a USB disk smaller than 4 GB
  $usb = Get-Disk | Where-Object { $_.BusType -eq 'USB' -and $_.Size -gt 500MB -and $_.Size -lt 4GB -and -not $_.IsSystem -and -not $_.IsBoot } | Select-Object -First 1
  if (-not $usb) {
    throw "KHONG TIM THAY USB 2 GB (< 4 GB) dang cam! (An toan: khong dung o he thong hay USB dung luong lon)"
  }

  if (-not $TargetLetter) {
    $used = (Get-Volume | Where-Object { $_.DriveLetter }).DriveLetter
    $TargetLetter = ([char[]]([char]'Z'..[char]'E') | Where-Object { $used -notcontains $_ } | Select-Object -First 1).ToString()
  }

  $diskNum = $usb.Number
  $sizeGb  = [math]::Round($usb.Size / 1GB, 2)
  Write-Host "[1/4] Da khoa dung USB 2 GB: Disk $diskNum ($($usb.FriendlyName) - $sizeGb GB)" -ForegroundColor Cyan
  if ($env:KHC_FORCE_FLASH -ne "1") {
    $ans = Read-Host "CANH BAO: Toan bo du lieu tren Disk $diskNum ($($usb.FriendlyName)) se bi XOA SACH! Go YES de tiep tuc"
    if ($ans -ne "YES") { throw "Da huy thao tac theo yeu cau nguoi dung." }
  }

  # Format FAT32 + Active (boots both UEFI and Legacy BIOS)
  Write-Host "[2/4] Dang tao phan vung FAT32 bootable (UEFI + Legacy) -> ${TargetLetter}: ..." -ForegroundColor Cyan
  $dpFile = Join-Path $env:TEMP "khc_boot_flash_2gb.txt"
@"
select disk $diskNum
clean
convert mbr
create partition primary
format fs=fat32 quick label="KHC-BOOT-PE"
active
assign letter=$TargetLetter
exit
"@ | Set-Content -Path $dpFile -Encoding ASCII
  & diskpart.exe /s $dpFile
  if ($LASTEXITCODE -ne 0) { throw "diskpart that bai (exit $LASTEXITCODE)" }
  Start-Sleep -Seconds 2

  # Mount KHC-Boot-WinPE-Lite.iso and copy all boot files to USB root
  Write-Host "[3/4] Dang nap KHC-Boot-WinPE-Lite.iso vao ${TargetLetter}:\ ..." -ForegroundColor Cyan
  $mounted = Mount-DiskImage -ImagePath $IsoPath -PassThru
  try {
    $isoDrive = ($mounted | Get-Volume).DriveLetter
    if (-not $isoDrive) { throw "Khong lay duoc ky tu o sau khi mount ISO!" }
    & robocopy.exe "${isoDrive}:\" "${TargetLetter}:\" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "robocopy nap ISO vao USB that bai (exit $LASTEXITCODE — kiem tra dung luong USB)!" }
  } finally {
    Dismount-DiskImage -ImagePath $IsoPath | Out-Null
  }

  # Write Legacy BIOS MBR + PBR boot sector so BOTH UEFI and Legacy BIOS boot cleanly
  $bootsect = @(
    "${TargetLetter}:\boot\bootsect.exe",
    "C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\AMD64\BCDBoot\bootsect.exe",
    "C:\Windows\System32\bootsect.exe"
  ) | Where-Object { Test-Path $_ } | Select-Object -First 1
  if ($bootsect) {
    & $bootsect /nt60 "${TargetLetter}:" /force /mbr | Out-Null
  }

  # Copy khc-boot.exe + driver packages onto USB 2 GB
  Write-Host "[4/4] Dang chep khc-boot.exe + Driver VMD/LAN/Wi-Fi vao ${TargetLetter}:\ ..." -ForegroundColor Cyan
  if (Test-Path $ExePath) {
    Copy-Item $ExePath "${TargetLetter}:\khc-boot.exe" -Force
  }
  if (Test-Path $DriverDir) {
    New-Item -ItemType Directory -Force -Path "${TargetLetter}:\Drivers" | Out-Null
    & robocopy.exe $DriverDir "${TargetLetter}:\Drivers" /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "robocopy chep Drivers vao USB that bai (exit $LASTEXITCODE — het dung luong USB 2 GB)!" }
  }

  $freeMb = [math]::Round(((Get-Volume -DriveLetter $TargetLetter).SizeRemaining / 1MB), 1)
  Write-Host "HOAN TAT 100%! USB 2 GB (${TargetLetter}:\) da san sang boot UEFI & Legacy (con trong $freeMb MB)!" -ForegroundColor Green
} finally {
  Stop-Transcript | Out-Null
}
