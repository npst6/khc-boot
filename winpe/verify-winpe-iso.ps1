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

# Verify El Torito Boot Catalog directly in ISO9660 sector 17 (Legacy BIOS 0x00 + UEFI 0xEF)
$resolvedIso = (Resolve-Path $IsoPath).Path
$isoStream = [System.IO.File]::OpenRead($resolvedIso)
try {
  $sec = New-Object byte[] 2048
  [void]$isoStream.Seek(17 * 2048, [System.IO.SeekOrigin]::Begin)
  [void]$isoStream.Read($sec, 0, 2048)
  $elTorito = [System.Text.Encoding]::ASCII.GetString($sec, 7, 23)
  if ($elTorito -ne "EL TORITO SPECIFICATION") {
    throw "ISO thieu ban ghi El Torito Boot Record (sector 17)!"
  }
  $catLba = [BitConverter]::ToUInt32($sec, 71)
  [void]$isoStream.Seek([int64]$catLba * 2048, [System.IO.SeekOrigin]::Begin)
  [void]$isoStream.Read($sec, 0, 2048)
  $hasLegacy = ($sec[32] -eq 0x88 -and $sec[1] -eq 0x00)
  $hasUefi = $false
  for ($off = 32; $off -lt 256; $off += 32) {
    if (($sec[$off] -eq 0x90 -or $sec[$off] -eq 0x91) -and $sec[$off + 1] -eq 0xEF) {
      $hasUefi = $true; break
    }
  }
  if (-not ($hasLegacy -and $hasUefi)) {
    throw "El Torito Boot Catalog khong du ca Legacy BIOS ($hasLegacy) va UEFI ($hasUefi)!"
  }
  Write-Host "  [OK] El Torito Boot Catalog (LBA $catLba): Legacy BIOS (0x00) + UEFI x64 (0xEF)" -ForegroundColor Green
} finally {
  $isoStream.Dispose()
}

$img = Mount-DiskImage -ImagePath $resolvedIso -PassThru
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
  $bootx64 = Join-Path "$drv\" "EFI\BOOT\BOOTX64.EFI"
  $cert = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new(
    [System.Security.Cryptography.X509Certificates.X509Certificate]::CreateFromSignedFile($bootx64)
  )
  $chain = New-Object System.Security.Cryptography.X509Certificates.X509Chain
  $chain.ChainPolicy.RevocationMode = [System.Security.Cryptography.X509Certificates.X509RevocationMode]::NoCheck
  $chainOk = $chain.Build($cert)
  if (-not $cert.Subject -or ($cert.Subject -notmatch 'Microsoft') -or (-not $chainOk)) {
    throw "EFI\BOOT\BOOTX64.EFI khong mang chu ky Microsoft Secure Boot hop le (Signer=$($cert.Subject), ChainOK=$chainOk)!"
  }
  Write-Host "  [OK] UEFI Secure Boot Authenticode: $($cert.Subject)" -ForegroundColor Green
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
