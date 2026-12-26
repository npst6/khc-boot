<#
.SYNOPSIS
  Safe QEMU boot smoke-test launcher for KHC-Boot WinPE ISO (Legacy BIOS or UEFI OVMF).
  Never touches any physical disk; boots strictly in RAM from the read-only ISO.
#>
param(
  [string]$IsoPath = (Join-Path $env:TEMP "KHC-Boot-WinPE-Pro.iso"),
  [switch]$Uefi,
  [int]$RamMb = 3072,
  [switch]$NoWhpx
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path $IsoPath)) {
  throw "Khong tim thay ISO tai: $IsoPath"
}

$qemu = (Get-Command qemu-system-x86_64 -ErrorAction SilentlyContinue).Source
if (-not $qemu -and (Test-Path "C:\Program Files\qemu\qemu-system-x86_64.exe")) {
  $qemu = "C:\Program Files\qemu\qemu-system-x86_64.exe"
}
if (-not $qemu) {
  Write-Host "Chua cai QEMU. Cai nhanh bang: winget install --id SoftwareFreedomConservancy.QEMU -e" -ForegroundColor Yellow
  exit 1
}

$argsList = @(
  "-machine", "q35",
  "-m", "$RamMb",
  "-smp", "2",
  "-cdrom", (Resolve-Path $IsoPath).Path,
  "-boot", "d",
  "-vga", "std",
  "-netdev", "user,id=n0",
  "-device", "e1000,netdev=n0"
)
if ($NoWhpx) {
  $argsList = @("-accel", "tcg", "-cpu", "max") + $argsList
} else {
  $argsList = @("-accel", "whpx", "-cpu", "host") + $argsList
}

if ($Uefi) {
  $ovmf = @(
    "C:\Program Files\qemu\share\edk2-x86_64-code.fd",
    "C:\Program Files\qemu\share\OVMF.fd"
  ) | Where-Object { Test-Path $_ } | Select-Object -First 1
  if (-not $ovmf) {
    throw "Khong tim thay OVMF/EDK2 UEFI firmware trong C:\Program Files\qemu\share\"
  }
  $ovmfLocal = Join-Path $env:TEMP "khc-boot-ovmf-code.fd"
  Copy-Item -Path $ovmf -Destination $ovmfLocal -Force
  $argsList += @("-drive", "if=pflash,format=raw,readonly=on,file=$ovmfLocal")
  Write-Host "=== Booting $IsoPath in QEMU UEFI x64 ($RamMb MB RAM) ===" -ForegroundColor Cyan
} else {
  Write-Host "=== Booting $IsoPath in QEMU Legacy BIOS ($RamMb MB RAM) ===" -ForegroundColor Cyan
}

& $qemu @argsList
