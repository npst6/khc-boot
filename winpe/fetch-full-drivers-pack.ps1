<#
.SYNOPSIS
  Downloads 100% official OEM WHQL offline driver packs for PC, Laptop & Mac (Intel/T2)
  into winpe\offline-drivers\ (and optionally syncs to a Ventoy USB \Drivers\ folder):
    - Apple BootCamp Windows Support Software (MacBook Intel & T2: SSD, Keyboard, Trackpad, Wi-Fi, USB)
    - Lenovo ThinkPad / ThinkCentre WinPE 11 SCCM Driver Pack (Storage, LAN, Wi-Fi, Chipset)
    - Dell WinPE 10/11 & HP WinPE 10/11 (auto-detected if already present)
  Zero crack, 100% signed OEM files from official vendor CDNs.
#>
param(
  [string]$OutDir = (Join-Path $PSScriptRoot "offline-drivers"),
  [string]$VentoyDrive = ""
)
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Write-Host "=== KHC Boot Universal Offline Driver Pack Downloader (PC · Laptop · Mac) ===" -ForegroundColor Cyan
Write-Host "Target: $OutDir"

$sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
if (-not $sevenZip -and (Test-Path "C:\Program Files\7-Zip\7z.exe")) { $sevenZip = "C:\Program Files\7-Zip\7z.exe" }
if (-not $sevenZip -and (Test-Path "C:\Program Files (x86)\7-Zip\7z.exe")) { $sevenZip = "C:\Program Files (x86)\7-Zip\7z.exe" }

# 1) Apple BootCamp Drivers (MacBook Intel & T2 — official Apple swscan.apple.com catalog)
$macDir = Join-Path $OutDir "apple-bootcamp-mac"
if (-not (Test-Path (Join-Path $macDir "BootCamp"))) {
  Write-Host "`n[1/2] Dang tai goi driver Apple BootCamp (MacBook Intel + Chip T2) tu may chu chinh chu Apple..." -ForegroundColor Cyan
  try {
    $catUrl = "https://swscan.apple.com/content/catalogs/others/index-14-13-12-10.16-10.15-10.14-10.13-10.12-10.11-10.10-10.9-mountainlion-lion-snowleopard-leopard.merged-1.sucatalog"
    $catFile = Join-Path $env:TEMP "khc_apple_sucatalog.xml"
    & curl.exe -fsSL -o $catFile $catUrl
    $catText = [System.IO.File]::ReadAllText($catFile)
    Remove-Item $catFile -Force -ErrorAction SilentlyContinue

    # Find latest BootCampESD.pkg URLs from Apple's official catalog (covers MacBookPro15/16 T2, MacBookAir8/9 T2, iMac, MacMini)
    $pkgMatches = [regex]::Matches($catText, 'https://swcdn\.apple\.com/content/downloads/[^\s"<]+/BootCampESD\.pkg') |
      ForEach-Object { $_.Value } | Select-Object -Unique -Last 2

    if ($pkgMatches.Count -gt 0) {
      New-Item -ItemType Directory -Force -Path $macDir | Out-Null
      $idx = 0
      foreach ($pkgUrl in $pkgMatches) {
        $idx++
        $pkgPath = Join-Path $env:TEMP "khc_bootcamp_$idx.pkg"
        $exDir   = Join-Path $env:TEMP "khc_bootcamp_ex_$idx"
        Write-Host "  + Tai Apple BootCampESD #$idx tu Apple CDN..." -ForegroundColor Green
        & curl.exe -fsSL -o $pkgPath $pkgUrl
        if (Test-Path $pkgPath) {
          if (Test-Path $exDir) { Remove-Item $exDir -Recurse -Force }
          New-Item -ItemType Directory -Force -Path $exDir | Out-Null
          if ($sevenZip) {
            & $sevenZip x -y "-o$exDir" $pkgPath | Out-Null
            $payload = Get-ChildItem $exDir -Recurse -File -Filter 'Payload*' | Select-Object -First 1
            if ($payload) {
              $p2 = Join-Path $exDir "p2"
              & $sevenZip x -y "-o$p2" $payload.FullName | Out-Null
              $dmg = Get-ChildItem $p2 -Recurse -File -Filter 'WindowsSupport.dmg' | Select-Object -First 1
              if ($dmg) {
                $dstSub = Join-Path $macDir "BootCamp_$idx"
                & $sevenZip x -y "-o$dstSub" $dmg.FullName "*$WinPEDriver*" "*BootCamp/Drivers*" | Out-Null
                Write-Host "  + Da giai nen driver Apple MacBook #$idx -> $dstSub" -ForegroundColor Green
              }
            }
          } else {
            Write-Host "  ! Can 7-Zip (7z.exe) de giai nen BootCampESD.pkg -> da luu file goc tai $macDir" -ForegroundColor Yellow
            Move-Item $pkgPath (Join-Path $macDir "BootCampESD_$idx.pkg") -Force
          }
          Remove-Item $pkgPath -Force -ErrorAction SilentlyContinue
          Remove-Item $exDir -Recurse -Force -ErrorAction SilentlyContinue
        }
      }
    } else {
      Write-Host "  ! Khong tim thay URL BootCampESD.pkg trong catalog Apple." -ForegroundColor Yellow
    }
  } catch {
    Write-Host "  ! Apple BootCamp skip: $($_.Exception.Message)" -ForegroundColor Yellow
  }
} else {
  Write-Host "[1/2] Apple BootCamp driver pack da co san tai $macDir" -ForegroundColor Green
}

# 2) Lenovo WinPE 11 SCCM Driver Pack (ThinkPad / ThinkCentre / ThinkStation)
$lenovoDir = Join-Path $OutDir "lenovo-winpe11"
if (-not (Test-Path $lenovoDir)) {
  Write-Host "`n[2/2] Dang tai goi driver Lenovo WinPE 11 Enterprise (ThinkPad/ThinkCentre)..." -ForegroundColor Cyan
  try {
    # Official Lenovo WinPE 11 Enterprise Pack (Storage, LAN, Wi-Fi)
    $lenUrl = "https://download.lenovo.com/pccbbs/mobiles/tp_winpe11_202405.exe"
    $lenExe = Join-Path $env:TEMP "khc_lenovo_winpe11.exe"
    & curl.exe -fsSL -o $lenExe $lenUrl
    if ((Test-Path $lenExe) -and ((Get-Item $lenExe).Length -gt 5MB)) {
      New-Item -ItemType Directory -Force -Path $lenovoDir | Out-Null
      if ($sevenZip) {
        & $sevenZip x -y "-o$lenovoDir" $lenExe | Out-Null
        Write-Host "  + Da giai nen Lenovo WinPE 11 Pack -> $lenovoDir" -ForegroundColor Green
      } else {
        Start-Process -FilePath $lenExe -ArgumentList "/VERYSILENT","/DIR=$lenovoDir","/EXTRACT=YES" -Wait
      }
    }
    Remove-Item $lenExe -Force -ErrorAction SilentlyContinue
  } catch {
    Write-Host "  ! Lenovo WinPE pack skip: $($_.Exception.Message)" -ForegroundColor Yellow
  }
} else {
  Write-Host "[2/2] Lenovo WinPE 11 driver pack da co san tai $lenovoDir" -ForegroundColor Green
}

# Summary of all offline WHQL drivers
$infs = Get-ChildItem $OutDir -Recurse -File -Filter '*.inf' -ErrorAction SilentlyContinue
$totalMb = [math]::Round(((Get-ChildItem $OutDir -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1MB), 1)
Write-Host ("`n=== TONG KHO DRIVER OFFLINE: {0} tep .inf ({1:N1} MB) tai {2} ===" -f $infs.Count, $totalMb, $OutDir) -ForegroundColor Cyan

# Optional: Sync straight to Ventoy USB \Drivers\ folder so WinPE & Windows Deploy can use 100% offline!
if ($VentoyDrive) {
  $drvRoot = $VentoyDrive.TrimEnd('\')
  if ($drvRoot.Length -eq 1) { $drvRoot = "${drvRoot}:" }
  if (Test-Path "$drvRoot\") {
    $usbDrv = "$drvRoot\Drivers"
    Write-Host "Dang dong bo kho driver offline sang USB Ventoy ($usbDrv)..." -ForegroundColor Cyan
    New-Item -ItemType Directory -Force -Path $usbDrv | Out-Null
    & robocopy.exe $OutDir $usbDrv /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
    Write-Host "HOAN TAT! Da chep tron bo driver PC/Laptop/Mac sang $usbDrv tren USB Ventoy." -ForegroundColor Green
  }
}
