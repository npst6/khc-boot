<#
.SYNOPSIS
  Verifies that a built KHC Boot WinPE ISO has valid UEFI + Legacy boot loaders and a bootable boot.wim.
#>
param(
  [Parameter(Mandatory = $true)]
  [string]$IsoPath
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path $IsoPath)) { throw "Khong tim thay ISO tai: $IsoPath" }

$sizeMb = [math]::Round((Get-Item $IsoPath).Length / 1MB, 1)
Write-Host "=== Kiem tra cau truc ISO: $IsoPath ($sizeMb MB) ===" -ForegroundColor Cyan

$img = Mount-DiskImage -ImagePath (Resolve-Path $IsoPath).Path -PassThru
try {
  Start-Sleep -Seconds 1
  $vol = $img | Get-Volume
  $drv = "$($vol.DriveLetter):"
  $required = @(
    "EFI\BOOT\BOOTX64.EFI",
    "bootmgr",
    "boot\boot.sdi",
    "boot\BCD",
    "EFI\Microsoft\Boot\BCD",
    "sources\boot.wim"
  )
  $missing = @()
  foreach ($rel in $required) {
    $p = Join-Path "$drv\" $rel
    if (Test-Path $p) {
      $kb = [math]::Round((Get-Item $p).Length / 1KB, 1)
      Write-Host "  [OK] $rel ($kb KB)" -ForegroundColor Green
    } else {
      Write-Host "  [THIEU] $rel" -ForegroundColor Red
      $missing += $rel
    }
  }
  if ($missing.Count -gt 0) {
    throw "ISO thieu thanh phan boot bat buoc: $($missing -join ', ')"
  }
  $wimPath = Join-Path "$drv\" "sources\boot.wim"
  $hdr = New-Object byte[] 8
  $fs = [System.IO.File]::OpenRead($wimPath)
  try { [void]$fs.Read($hdr, 0, 8) } finally { $fs.Dispose() }
  if ([System.Text.Encoding]::ASCII.GetString($hdr, 0, 5) -ne "MSWIM") {
    throw "sources\boot.wim khong co chu ky MSWIM hop le!"
  }
  $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if ($isAdmin) {
    & dism.exe /Get-WimInfo /WimFile:"$wimPath" /Index:1
    if ($LASTEXITCODE -ne 0) { throw "dism /Get-WimInfo that bai (exit $LASTEXITCODE)" }
  } else {
    Write-Host "  [OK] sources\boot.wim co chu ky MSWIM hop le (chay Admin de xem chi tiet dism /Get-WimInfo)" -ForegroundColor Yellow
  }
  Write-Host "PASS: ISO hop le ca UEFI x64 lan Legacy BIOS!" -ForegroundColor Green
} finally {
  Dismount-DiskImage -ImagePath (Resolve-Path $IsoPath).Path | Out-Null
}
