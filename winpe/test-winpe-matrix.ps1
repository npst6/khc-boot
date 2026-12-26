<#
.SYNOPSIS
  Automated Headless QEMU Multi-Hardware Boot Matrix for KHC Boot WinPE ISOs.
  Tests 3 profiles: (1) UEFI x64 + NVMe virtual disk, (2) Legacy BIOS + AHCI SATA disk,
  (3) Low-RAM WinPE Lite (1536 MB) and saves PNG screenshots for visual verification.
#>
param(
  [string]$ProIso = (Join-Path $env:TEMP "KHC-Boot-WinPE-Pro.iso"),
  [string]$LiteIso = (Join-Path $env:TEMP "KHC-Boot-WinPE-Lite.iso"),
  [string]$OutDir = (Join-Path $env:TEMP "khc-boot-qemu-matrix"),
  [int]$BootWaitSec = 34
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$qemu = (Get-Command qemu-system-x86_64 -ErrorAction SilentlyContinue).Source
if (-not $qemu -and (Test-Path "C:\Program Files\qemu\qemu-system-x86_64.exe")) {
  $qemu = "C:\Program Files\qemu\qemu-system-x86_64.exe"
}
if (-not $qemu) { throw "Chua cai QEMU (winget install SoftwareFreedomConservancy.QEMU)." }

$ovmfSrc = "C:\Program Files\qemu\share\edk2-x86_64-code.fd"
$ovmfLocal = Join-Path $env:TEMP "khc-boot-ovmf-code.fd"
if (Test-Path $ovmfSrc) { Copy-Item $ovmfSrc $ovmfLocal -Force }

$vDisk = Join-Path $OutDir "virtual-test-disk.img"
if (-not (Test-Path $vDisk)) {
  $fs = [System.IO.File]::Create($vDisk)
  try { $fs.SetLength(64MB) } finally { $fs.Dispose() }
}

function Convert-PpmToPng([string]$ppm, [string]$png) {
  $bytes = [System.IO.File]::ReadAllBytes($ppm)
  $idx = 0; $tokens = @()
  while ($tokens.Count -lt 4) {
    while ($idx -lt $bytes.Length -and ($bytes[$idx] -in 32,10,13,9)) { $idx++ }
    if ($bytes[$idx] -eq 35) { while ($idx -lt $bytes.Length -and $bytes[$idx] -ne 10) { $idx++ }; continue }
    $start = $idx
    while ($idx -lt $bytes.Length -and $bytes[$idx] -gt 32) { $idx++ }
    $tokens += [System.Text.Encoding]::ASCII.GetString($bytes, $start, $idx - $start)
  }
  $idx++
  $w = [int]$tokens[1]; $h = [int]$tokens[2]
  $bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $rect = New-Object System.Drawing.Rectangle(0, 0, $w, $h)
  $bd = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::WriteOnly, $bmp.PixelFormat)
  $stride = $bd.Stride
  $rowBuf = New-Object byte[] ($stride * $h)
  for ($y = 0; $y -lt $h; $y++) {
    $srcRow = $idx + $y * $w * 3; $dstRow = $y * $stride
    for ($x = 0; $x -lt $w; $x++) {
      $rowBuf[$dstRow + $x * 3]     = $bytes[$srcRow + $x * 3 + 2]
      $rowBuf[$dstRow + $x * 3 + 1] = $bytes[$srcRow + $x * 3 + 1]
      $rowBuf[$dstRow + $x * 3 + 2] = $bytes[$srcRow + $x * 3]
    }
  }
  [System.Runtime.InteropServices.Marshal]::Copy($rowBuf, 0, $bd.Scan0, $rowBuf.Length)
  $bmp.UnlockBits($bd)
  $bmp.Save($png, [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  return "${w}x${h}"
}

function Invoke-QemuCase([string]$Name, [string]$Iso, [bool]$Uefi, [int]$RamMb, [string]$DiskMode, [int]$Port) {
  if (-not (Test-Path $Iso)) { Write-Host "[SKIP] $Name (khong co $Iso)" -ForegroundColor Yellow; return }
  $ppm = Join-Path $OutDir "$Name.ppm"
  $png = Join-Path $OutDir "$Name.png"
  Remove-Item $ppm, $png -ErrorAction SilentlyContinue

  $args = @(
    "-accel", "whpx", "-cpu", "host", "-machine", "q35",
    "-m", "$RamMb", "-smp", "2",
    "-cdrom", (Resolve-Path $Iso).Path, "-boot", "d",
    "-vga", "std", "-display", "none",
    "-monitor", "tcp:127.0.0.1:$Port,server,nowait"
  )
  if ($Uefi) { $args += @("-drive", "if=pflash,format=raw,readonly=on,file=$ovmfLocal") }
  if ($DiskMode -eq "nvme") {
    $args += @("-drive", "file=$vDisk,format=raw,if=none,id=nvm0", "-device", "nvme,serial=KHC001,drive=nvm0")
  } else {
    $args += @("-drive", "file=$vDisk,format=raw,if=none,id=sata0", "-device", "ide-hd,drive=sata0")
  }

  Write-Host "=== Booting [$Name] (UEFI=$Uefi, RAM=${RamMb}MB, Disk=$DiskMode) ===" -ForegroundColor Cyan
  $proc = Start-Process -FilePath $qemu -PassThru -WindowStyle Hidden -ArgumentList $args
  try {
    Start-Sleep -Milliseconds 1200
    $client = New-Object System.Net.Sockets.TcpClient("127.0.0.1", $Port)
    $writer = New-Object System.IO.StreamWriter($client.GetStream())
    $writer.AutoFlush = $true
    if ($Uefi) {
      for ($i = 0; $i -lt 8; $i++) { $writer.WriteLine("sendkey ret"); Start-Sleep -Milliseconds 600 }
    }
    Start-Sleep -Seconds $BootWaitSec
    $writer.WriteLine("screendump $ppm")
    Start-Sleep -Seconds 2
    $writer.WriteLine("quit")
    Start-Sleep -Seconds 1
    $client.Close()
  } finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
  }
  if (-not (Test-Path $ppm)) { throw "Khong chup duoc man hinh cho $Name!" }
  $res = Convert-PpmToPng $ppm $png
  Remove-Item $ppm -ErrorAction SilentlyContinue
  Write-Host "  [PASS] $Name -> $png ($res)" -ForegroundColor Green
}

Invoke-QemuCase "01-uefi-nvme-pro"   $ProIso  $true  3072 "nvme" 4461
Invoke-QemuCase "02-legacy-sata-pro" $ProIso  $false 3072 "sata" 4462
Invoke-QemuCase "03-uefi-lowram-lite" $LiteIso $true 1536 "nvme" 4463
Write-Host "=== HOAN TAT MA TRAN KIEM CHUNG QEMU! Anh luu tai: $OutDir ===" -ForegroundColor Green
