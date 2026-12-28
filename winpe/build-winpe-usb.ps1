<#
.SYNOPSIS
  KHC Boot-WinPE-Pro Builder: Builds a clean Win11PE amd64 ISO from Microsoft ADK
  with WMI/PowerShell/StorageWMI/Wi-Fi + Vietnamese Fonts + Drivers + khc-boot.exe.
#>
param(
  [string]$WorkDir     = (Join-Path $env:TEMP "KHC-Boot-WinPE-Work"),
  [string]$ToolsSource = (Join-Path (Split-Path -Parent $PSScriptRoot) "target\release"),
  [string]$DriverDir   = (Join-Path $env:TEMP "KHC-Boot-Drivers-WinPE"),
  [string]$MesaDir     = (Join-Path $env:TEMP "KHC-Boot-Mesa3D-x64"),
  [string]$OutIso      = (Join-Path $env:TEMP "KHC-Boot-WinPE-Pro.iso"),
  [string]$UsbLetter   = "",
  [switch]$LiteMode,
  [switch]$UltraLiteMode,
  [switch]$IncludeNetFX,
  [switch]$StorageNetDriversOnly,
  [switch]$ExportHostDrivers,
  [switch]$AllowUnsignedDrivers,
  [string]$MesaSha256 = "",
  [string]$BaseWim = "",
  [string]$SaveBaseWim = "",
  [switch]$SkipMaxCompress,
  [switch]$UseWinRE,
  [string]$WinReWim = ""
)

$ErrorActionPreference = 'Stop'

# 1) Check Administrator privileges
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
  Write-Host "LOI: Can mo PowerShell bang quyen Administrator (Run as Administrator) de mount boot.wim!" -ForegroundColor Red
  exit 1
}

# 2) Ensure Windows ADK + WinPE Add-on are installed
$adkRoot   = "C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit"
$winpeRoot = Join-Path $adkRoot "Windows Preinstallation Environment"
if (-not (Test-Path $winpeRoot)) {
  Write-Host "[0/6] Dang tu dong cai Windows ADK + WinPE Add-on qua winget (chinh chu Microsoft)..." -ForegroundColor Cyan
  winget install --id Microsoft.WindowsADK -e --silent --accept-package-agreements --accept-source-agreements
  winget install --id Microsoft.WindowsADK.WinPEAddon -e --silent --accept-package-agreements --accept-source-agreements
  if (-not (Test-Path $winpeRoot)) {
    throw "Chua tim thay WinPE Add-on tai $winpeRoot sau khi cai. Hay khoi dong lai PowerShell Admin roi chay lai."
  }
}

$adkDism = Join-Path $adkRoot "Deployment Tools\AMD64\DISM\Dism.exe"
if (-not (Test-Path $adkDism)) { $adkDism = "dism.exe" }

# 3) Create clean amd64 WinPE workspace (auto-dismount stale mount using ADK DISM)
Write-Host "[1/6] Tao cay WinPE amd64 sach tai $WorkDir..." -ForegroundColor Cyan
$staleMnt = Join-Path $WorkDir "mount"
if (Test-Path $staleMnt) {
  & $adkDism /Unmount-Image /MountDir:"$staleMnt" /Discard | Out-Null
  & $adkDism /Cleanup-Wim | Out-Null
}
if (Test-Path $WorkDir) { Remove-Item $WorkDir -Recurse -Force }
$copyCmd = Join-Path $env:TEMP "khc_boot_copype.cmd"
@"
@echo off
call "$adkRoot\Deployment Tools\DandISetEnv.bat"
call copype amd64 "$WorkDir"
"@ | Set-Content -Path $copyCmd -Encoding ASCII
& cmd.exe /c $copyCmd
if ($LASTEXITCODE -ne 0) { throw "copype that bai (exit $LASTEXITCODE)" }

$wim = Join-Path $WorkDir "media\sources\boot.wim"
$mnt = Join-Path $WorkDir "mount"
$useFastBase = ($BaseWim -and (Test-Path $BaseWim))
$usingWinRE = $false
if ($useFastBase) {
  Write-Host "[2/6] Che do FAST REPACK (~20s): dung Base WIM cache tu $BaseWim..." -ForegroundColor Green
  Copy-Item $BaseWim $wim -Force
} elseif ($UseWinRE -or ($WinReWim -and (Test-Path $WinReWim))) {
  $reSrc = if ($WinReWim -and (Test-Path $WinReWim)) { $WinReWim } else { "C:\Windows\System32\Recovery\Winre.wim" }
  if (Test-Path $reSrc) {
    Write-Host "[2/6] Su dung nhan WinRE.wim (ho tro Wi-Fi wlansvc that + WoW64): $reSrc" -ForegroundColor Green
    Copy-Item $reSrc $wim -Force
    $usingWinRE = $true
  } else {
    Write-Host "[2/6] Khong tim thay Winre.wim tai $reSrc -> dung mac dinh ADK boot.wim" -ForegroundColor Yellow
  }
} else {
  Write-Host "[2/6] Mount boot.wim bang ADK DISM..." -ForegroundColor Cyan
}
& $adkDism /Mount-Image /ImageFile:"$wim" /Index:1 /MountDir:"$mnt"
if ($LASTEXITCODE -ne 0) { throw "Mount-Image that bai (exit $LASTEXITCODE)" }

try {
  if (-not $useFastBase) {
  # 4) Add essential WinPE Optional Components (trimmed by edition to keep ISO compact)
  Write-Host "[3/6] Nhung goi WinPE thiet yeu theo phien ban (Pro / Lite / UltraLite)..." -ForegroundColor Cyan
  $ocDir = Join-Path $winpeRoot "amd64\WinPE_OCs"
  if ($UltraLiteMode) {
    $cabs = @(
      "WinPE-SecureStartup.cab", "en-us\WinPE-SecureStartup_en-us.cab",
      "WinPE-ArchiveTools.cab",
      "WinPE-RNDIS.cab", "en-us\WinPE-RNDIS_en-us.cab"
    )
    Write-Host "  + UltraLiteMode: chi giu BitLocker SecureStartup + RNDIS + ArchiveTools (giam ~260 MB)"
  } elseif ($LiteMode) {
    $cabs = @(
      "WinPE-WMI.cab", "en-us\WinPE-WMI_en-us.cab",
      "WinPE-StorageWMI.cab", "en-us\WinPE-StorageWMI_en-us.cab",
      "WinPE-SecureStartup.cab", "en-us\WinPE-SecureStartup_en-us.cab",
      "WinPE-ArchiveTools.cab",
      "WinPE-RNDIS.cab", "en-us\WinPE-RNDIS_en-us.cab"
    )
    Write-Host "  + LiteMode: bo NetFX/PowerShell/WinRE/SRT/Dot3Svc (giam ~220 MB, giu WMI + BitLocker + RNDIS)"
  } else {
    $cabs = @(
      "WinPE-WMI.cab", "en-us\WinPE-WMI_en-us.cab",
      "WinPE-Scripting.cab", "en-us\WinPE-Scripting_en-us.cab",
      "WinPE-PowerShell.cab", "en-us\WinPE-PowerShell_en-us.cab",
      "WinPE-StorageWMI.cab", "en-us\WinPE-StorageWMI_en-us.cab",
      "WinPE-DismCmdlets.cab", "en-us\WinPE-DismCmdlets_en-us.cab",
      "WinPE-EnhancedStorage.cab", "en-us\WinPE-EnhancedStorage_en-us.cab",
      "WinPE-SecureStartup.cab", "en-us\WinPE-SecureStartup_en-us.cab",
      "WinPE-WinReCfg.cab", "en-us\WinPE-WinReCfg_en-us.cab",
      "WinPE-SRT.cab", "en-us\WinPE-SRT_en-us.cab",
      "WinPE-ArchiveTools.cab",
      "WinPE-RNDIS.cab", "en-us\WinPE-RNDIS_en-us.cab",
      "WinPE-Dot3Svc.cab", "en-us\WinPE-Dot3Svc_en-us.cab"
    )
    if ($IncludeNetFX) {
      $cabs = @("WinPE-NetFX.cab", "en-us\WinPE-NetFX_en-us.cab") + $cabs
    } else {
      Write-Host "  + Mac dinh bo WinPE-NetFX (~150 MB) vi KHC Boot 100% thuan Rust (truyen -IncludeNetFX neu can .NET)"
    }
  }
  $installedPkgs = if ($usingWinRE) { (& $adkDism /Image:"$mnt" /Get-Packages 2>$null | Out-String) } else { "" }
  foreach ($c in $cabs) {
    $p = Join-Path $ocDir $c
    if (Test-Path $p) {
      $pkgKey = ([System.IO.Path]::GetFileNameWithoutExtension($c)) -replace '_en-us$', ''
      if ($usingWinRE -and $installedPkgs -match [regex]::Escape($pkgKey)) {
        Write-Host "  = $c (da co san trong WinRE.wim)"
        continue
      }
      & $adkDism /Image:"$mnt" /Add-Package /PackagePath:"$p" | Out-Null
      if ($LASTEXITCODE -ne 0) {
        if ($usingWinRE) {
          Write-Host "  ! Bo qua $c tren WinRE.wim (lech build ADK, ma $LASTEXITCODE)" -ForegroundColor Yellow
        } else {
          throw "DISM Add-Package $c that bai (exit $LASTEXITCODE)"
        }
      } else {
        Write-Host "  + $c"
      }
    }
  }

  # Optional: Export host drivers (NVMe/VMD/LAN/Wi-Fi) if requested
  if ($ExportHostDrivers) {
    New-Item -ItemType Directory -Force -Path $DriverDir | Out-Null
    Write-Host "  + Dang trich xuat driver tu may chu vao $DriverDir..."
    & $adkDism /Online /Export-Driver /Destination:"$DriverDir" | Out-Null
  }

  # Inject signed NVMe / VMD / LAN / Wi-Fi / Chipset drivers offline into boot.wim (Secure Boot safe by default)
  # In Lite/UltraLite (or -StorageNetDriversOnly), filter strictly to Storage/NVMe/RAID + Network + HID Touchpad drivers (skips heavy GPU/Audio/BT bloat!)
  if ($DriverDir -and (Test-Path $DriverDir)) {
    $filterEssential = $StorageNetDriversOnly -or $LiteMode -or $UltraLiteMode
    if ($filterEssential) {
      Write-Host "  + Loc nhung chi driver thiet yeu (NVMe/VMD/RAID + LAN/Wi-Fi + Touchpad) de ep gon ISO..." -ForegroundColor Cyan
      $infFiles = Get-ChildItem -Path $DriverDir -Filter *.inf -Recurse -File -ErrorAction SilentlyContinue
      $injected = 0
      foreach ($inf in $infFiles) {
        $head = (Get-Content -Path $inf.FullName -TotalCount 40 -ErrorAction SilentlyContinue) -join "`n"
        if ($head -match '(?im)^\s*Class\s*=\s*(SCSIAdapter|HDC|DiskDrive|Net|HIDClass|Mouse|System)\b') {
          $drvArgs = @("/Image:$mnt", "/Add-Driver", "/Driver:$($inf.FullName)")
          if ($AllowUnsignedDrivers) { $drvArgs += "/ForceUnsigned" }
          & $adkDism @drvArgs | Out-Null
          if ($LASTEXITCODE -eq 0) { $injected++ }
        }
      }
      Write-Host "  + Da nhung $injected goi driver thiet yeu (bo qua driver Display/Audio/Bluetooth nang)." -ForegroundColor Green
    } else {
      Write-Host "  + Dang nhung toan bo driver (NVMe/VMD/LAN/Wi-Fi) tu $DriverDir vao WinPE..."
      $drvArgs = @("/Image:$mnt", "/Add-Driver", "/Driver:$DriverDir", "/Recurse")
      if ($AllowUnsignedDrivers) { $drvArgs += "/ForceUnsigned" }
      & $adkDism @drvArgs | Out-Null
    }
  }

  # 5) Embed missing WinPE system & portable-app runtime DLLs + Mesa3D Software OpenGL + Fonts + KHC Boot
  Write-Host "[4/6] Nhung DLL WinPE (VC++/DXGI/D3D11/Audio/pdh, Mesa3D OpenGL), Font Tieng Viet & KHC Boot..." -ForegroundColor Cyan
  $sys32Mnt = Join-Path $mnt "Windows\System32"
  $sysDlls = if ($LiteMode -or $UltraLiteMode) {
    @("pdh.dll", "glu32.dll", "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "ucrtbase.dll")
  } else {
    @(
      "pdh.dll", "glu32.dll",
      "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll", "ucrtbase.dll",
      "d3d11.dll", "dxgi.dll", "winmm.dll", "avrt.dll", "oledlg.dll"
    )
  }
  foreach ($sysDll in $sysDlls) {
    $srcDll = Join-Path "C:\Windows\System32" $sysDll
    $dstDll = Join-Path $sys32Mnt $sysDll
    if ((Test-Path $srcDll) -and -not (Test-Path $dstDll)) {
      Copy-Item $srcDll $dstDll -Force
      Write-Host "  + Da bo sung $sysDll vao X:\Windows\System32"
    }
  }

  # Embed Mesa3D LLVMpipe software OpenGL into X:\Windows\System32 so KHC Boot GUI renders 100% without GPU drivers
  if (-not (Test-Path (Join-Path $MesaDir "opengl32.dll"))) {
    New-Item -ItemType Directory -Force -Path $MesaDir | Out-Null
    $mesaUrl = "https://github.com/pal1000/mesa-dist-win/releases/download/26.3.3/mesa3d-26.3.3-release-mingw.7z"
    $mesaArc = Join-Path $MesaDir "mesa3d-release-mingw.7z"
    $sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
    if (-not $sevenZip -and (Test-Path "C:\Program Files\7-Zip\7z.exe")) { $sevenZip = "C:\Program Files\7-Zip\7z.exe" }
    if ($sevenZip) {
      Write-Host "  + Dang tai Mesa3D LLVMpipe (open-source software OpenGL) cho WinPE..."
      & curl.exe -fsSL -o $mesaArc $mesaUrl
      if ($LASTEXITCODE -ne 0) { throw "Tai Mesa3D that bai (exit $LASTEXITCODE)" }
      $mesaActualHash = (Get-FileHash -Algorithm SHA256 -Path $mesaArc).Hash.ToLowerInvariant()
      Write-Host "  + Mesa3D SHA-256: $mesaActualHash"
      if (-not $MesaSha256) {
        if ($env:CI -eq "true") {
          Remove-Item $mesaArc -Force -ErrorAction SilentlyContinue
          throw "CHẶN AN TOÀN (CI): Bắt buộc truyền -MesaSha256 để xác minh Mesa3D!"
        }
        Write-Warning "Chua truyen -MesaSha256 de ghim hash Mesa3D (khuyen nghi truyen -MesaSha256 '$mesaActualHash' cho lan build sau)."
      } elseif ($mesaActualHash -ne $MesaSha256.Trim().ToLowerInvariant()) {
        Remove-Item $mesaArc -Force -ErrorAction SilentlyContinue
        throw "CHẶN AN TOÀN: SHA-256 Mesa3D khong khop ($mesaActualHash != $MesaSha256)!"
      }
      & $sevenZip e $mesaArc "x64\opengl32.dll" "x64\libgallium_wgl.dll" "x64\libglapi.dll" -o"$MesaDir" -y | Out-Null
    } else {
      Write-Host "  ! Khong co 7z.exe de giai nen Mesa3D; hay cai 7-Zip hoac truyen -MesaDir chua opengl32.dll" -ForegroundColor Yellow
    }
  }
  foreach ($mDll in @("opengl32.dll", "libgallium_wgl.dll", "libglapi.dll")) {
    $srcMesa = Join-Path $MesaDir $mDll
    if (Test-Path $srcMesa) {
      Copy-Item $srcMesa (Join-Path $sys32Mnt $mDll) -Force
      Write-Host "  + Da nhung Mesa3D $mDll vao X:\Windows\System32"
    }
  }

  $fontList = if ($LiteMode -or $UltraLiteMode) {
    @("segoeui.ttf","segoeuib.ttf","consola.ttf")
  } else {
    @("segoeui.ttf","segoeuib.ttf","seguisym.ttf","consola.ttf","tahoma.ttf","arial.ttf")
  }
  foreach ($f in $fontList) {
    $srcFont = Join-Path "C:\Windows\Fonts" $f
    $dstFont = Join-Path $mnt "Windows\Fonts\$f"
    if ((Test-Path $srcFont) -and -not (Test-Path $dstFont)) {
      Copy-Item $srcFont $dstFont -Force -ErrorAction SilentlyContinue
    }
  }

  # Use X:\KHC_Boot (no spaces) so startnet.cmd & pnputil paths match 100% cleanly!
  } # end if (-not $useFastBase)
  $rkDir = Join-Path $mnt "KHC_Boot"
  New-Item -ItemType Directory -Force -Path $rkDir | Out-Null
  New-Item -ItemType Directory -Force -Path (Join-Path $rkDir "Tools") | Out-Null
  if ($LiteMode -or $UltraLiteMode) {
    $exeOnly = Join-Path $ToolsSource "khc-boot.exe"
    if (-not (Test-Path $exeOnly)) {
      throw "Khong tim thay khc-boot.exe tai $exeOnly! Hay build release truoc."
    }
    Copy-Item $exeOnly (Join-Path $rkDir "khc-boot.exe") -Force
    Write-Host "  + Che do Lite/UltraLite: nhung X:\KHC_Boot\khc-boot.exe + Mesa3D OpenGL + pdh.dll"
  } else {
    $exeOnly = Join-Path $ToolsSource "khc-boot.exe"
    if (Test-Path $exeOnly) {
      Copy-Item $exeOnly (Join-Path $rkDir "khc-boot.exe") -Force
    }
    $extraTools = Join-Path $ToolsSource "Tools"
    if (Test-Path $extraTools) {
      robocopy $extraTools (Join-Path $rkDir "Tools") /E /MT:16 /R:1 /W:1 /NFL /NDL /NJH /NJS | Out-Null
    }
    if (-not (Test-Path (Join-Path $rkDir "khc-boot.exe"))) {
      throw "Khong tim thay khc-boot.exe trong $ToolsSource!"
    }
  }

  # Configure WinPE auto-launch (startnet.cmd): adaptive ScratchSpace + trusted-USB-only Delta Update
  $scratchMb = if ($UltraLiteMode) { 128 } elseif ($LiteMode) { 256 } else { 512 }
  & $adkDism /Image:"$mnt" /Set-ScratchSpace:$scratchMb | Out-Null
  $startnet = Join-Path $mnt "Windows\System32\startnet.cmd"
  $startBody = @"
@echo off
title KHC Boot WinPE Rescue Console
echo ============================================================
echo   KHC Boot WinPE Rescue Environment - Dang khoi tao phan cung...
echo ============================================================
wpeinit
net start wlansvc >nul 2>&1
if exist "X:\KHC_Boot\Drivers" pnputil /add-driver "X:\KHC_Boot\Drivers\*.inf" /subdirs /install >nul 2>&1
set "GALLIUM_DRIVER=llvmpipe"
set "LIBGL_ALWAYS_SOFTWARE=1"
set "KHC_BOOT_APP=X:\KHC_Boot\khc-boot.exe"
set "KHC_WINXSHELL="
if exist "X:\KHC_Boot\WinXShell\WinXShell.exe" set "KHC_WINXSHELL=X:\KHC_Boot\WinXShell\WinXShell.exe"
REM Security: ONLY load drivers/delta binaries from verified KHC Boot USB (never arbitrary customer C:\ drive!)
for %%D in (D E F G H I J K L M N O P Q R S T U V W Y Z) do (
  if exist "%%D:\KHC-Boot-USB.marker" (
    if exist "%%D:\Drivers" pnputil /add-driver "%%D:\Drivers\*.inf" /subdirs /install >nul 2>&1
    if exist "%%D:\khc-boot.exe" copy /y "%%D:\khc-boot.exe" "X:\KHC_Boot\khc-boot.exe" >nul 2>&1
    if exist "%%D:\Portable\khc-boot.exe" copy /y "%%D:\Portable\khc-boot.exe" "X:\KHC_Boot\khc-boot.exe" >nul 2>&1
    if exist "%%D:\Apps\WinXShell\WinXShell.exe" set "KHC_WINXSHELL=%%D:\Apps\WinXShell\WinXShell.exe"
    if exist "%%D:\Tools\WinXShell\WinXShell.exe" set "KHC_WINXSHELL=%%D:\Tools\WinXShell\WinXShell.exe"
  )
)
if defined KHC_WINXSHELL (
  echo [OK] Khoi dong WinXShell Taskbar/Desktop: %KHC_WINXSHELL%
  start "" "%KHC_WINXSHELL%" -winpe
)
echo [OK] Da nap 100%% vao RAM (X:\) - Co the rut USB ra van dung binh thuong!
start "" "%KHC_BOOT_APP%"

:MENU
echo.
echo ---------------- KHC Boot WinPE Rescue Menu ----------------
echo   [1] Mo lai KHC Boot GUI        [5] Notepad
echo   [2] Command Prompt (CMD)     [6] Task Manager
echo   [3] PowerShell               [7] Regedit
echo   [4] DiskPart                 [8] Khoi dong lai (Reboot)
echo                                [9] Tat may (Shutdown)
echo ----------------------------------------------------------
set /p "CH=Chon phim (1-9): "
if "%CH%"=="1" start "" "%KHC_BOOT_APP%"
if "%CH%"=="2" start "" cmd.exe
if "%CH%"=="3" start "" powershell.exe
if "%CH%"=="4" start "" diskpart.exe
if "%CH%"=="5" start "" notepad.exe
if "%CH%"=="6" start "" taskmgr.exe
if "%CH%"=="7" start "" regedit.exe
if "%CH%"=="8" wpeutil reboot
if "%CH%"=="9" wpeutil shutdown
goto MENU
"@
  [System.IO.File]::WriteAllText($startnet, $startBody, (New-Object System.Text.UTF8Encoding $false))

  # Lossless WinSxS & unused Help/Web/Backup cleanup (0 features lost)
  if (-not $useFastBase) {
    foreach ($junk in @("Windows\Help", "Windows\Web", "Windows\WinSxS\Backup")) {
      $jp = Join-Path $mnt $junk
      if (Test-Path $jp) { Remove-Item $jp -Recurse -Force -ErrorAction SilentlyContinue }
    }
    Write-Host "  + Don WinSxS (/StartComponentCleanup /ResetBase) giam dung luong boot.wim..." -ForegroundColor Cyan
    & $adkDism /Image:"$mnt" /Cleanup-Image /StartComponentCleanup /ResetBase | Out-Null
  }

  Write-Host "[5/6] Luu boot.wim..." -ForegroundColor Cyan
  & $adkDism /Unmount-Image /MountDir:"$mnt" /Commit
  if ($LASTEXITCODE -ne 0) { throw "Unmount-Image /Commit that bai (exit $LASTEXITCODE)" }

  # Optionally cache the ready-to-repack Base WIM for future ~20s -FastRepack builds
  if ($SaveBaseWim) {
    $baseParent = Split-Path -Parent $SaveBaseWim
    if ($baseParent) { New-Item -ItemType Directory -Force -Path $baseParent | Out-Null }
    Copy-Item $wim $SaveBaseWim -Force
    Write-Host "  + Da luu Base WIM cache tai: $SaveBaseWim (lan sau build chi ~20 giay!)" -ForegroundColor Green
  }

  # Re-export boot.wim with maximum LZX compression to strip dead blocks & shrink ISO by 20-35%
  if (-not $SkipMaxCompress) {
    $wimOpt = Join-Path $WorkDir "media\sources\boot_opt.wim"
    & $adkDism /Export-Image /SourceImageFile:"$wim" /SourceIndex:1 /DestinationImageFile:"$wimOpt" /Compress:max /Bootable
    if ($LASTEXITCODE -eq 0 -and (Test-Path $wimOpt)) {
      Remove-Item $wim -Force
      Rename-Item $wimOpt "boot.wim"
      $wimMb = [math]::Round((Get-Item $wim).Length / 1MB, 1)
      Write-Host "  + Da toi uu nen boot.wim -> $wimMb MB" -ForegroundColor Green
    }
  } else {
    Write-Host "  + SkipMaxCompress: bo qua buoc nen LZX de xuat ISO nhanh" -ForegroundColor Yellow
  }
} catch {
  Write-Host "Co loi xay ra, dang dismount bo thay doi de tranh hong mount..." -ForegroundColor Red
  & $adkDism /Unmount-Image /MountDir:"$mnt" /Discard | Out-Null
  throw
}

# 6) Build bootable UEFI+Legacy ISO & copy directly to USB Boot
New-Item -ItemType Directory -Force -Path (Split-Path $OutIso -Parent) | Out-Null
Write-Host "[6/6] Tao file ISO boot UEFI/Legacy -> $OutIso..." -ForegroundColor Cyan
$isoCmd = Join-Path $env:TEMP "khc_boot_makeiso.cmd"
@"
@echo off
call "$adkRoot\Deployment Tools\DandISetEnv.bat"
call MakeWinPEMedia /ISO /F "$WorkDir" "$OutIso"
"@ | Set-Content -Path $isoCmd -Encoding ASCII
& cmd.exe /c $isoCmd
if ($LASTEXITCODE -ne 0) { throw "MakeWinPEMedia that bai (exit $LASTEXITCODE)" }

if ($UsbLetter -and (Test-Path "$UsbLetter\")) {
  $isoName = Split-Path $OutIso -Leaf
  Write-Host "Dang chep $isoName vao USB Boot ($UsbLetter\)..." -ForegroundColor Cyan
  robocopy (Split-Path $OutIso -Parent) "$UsbLetter\" $isoName /J /NP /R:1 /W:1 | Out-Null
  Write-Host "HOAN TAT! Da co $UsbLetter\$isoName san sang boot tren moi may khach!" -ForegroundColor Green
} else {
  Write-Host "HOAN TAT! File ISO tai: $OutIso" -ForegroundColor Green
}
