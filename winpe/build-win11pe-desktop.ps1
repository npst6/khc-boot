<#
.SYNOPSIS
  KHC Boot Win11PE Desktop Builder (powered by open-source PhoenixPE + PEBakery).
  Builds a FULL Windows 11 Desktop Rescue OS (Explorer, Taskbar, Start Menu,
  Wi-Fi/LAN Tray, Audio, Device Manager, Disk Management, WoW64, Drivers,
  7-Zip, WinNTSetup, Mesa3D OpenGL & KHC Boot pinned + auto-launched).
#>
param(
  [string]$Win11Iso     = "",
  [string]$PhoenixDir   = (Join-Path $env:TEMP "PhoenixPE"),
  [string]$MesaDir      = (Join-Path $env:TEMP "KHC-Boot-Mesa3D-x64"),
  [string]$ExePath      = (Join-Path (Split-Path -Parent $PSScriptRoot) "target\release\khc-boot.exe"),
  [switch]$LaunchBuilder
)

$ErrorActionPreference = 'Stop'

Write-Host "==================================================================" -ForegroundColor Cyan
Write-Host "  KHC Boot Win11PE Desktop Builder (PhoenixPE Open-Source Engine)" -ForegroundColor Cyan
Write-Host "==================================================================" -ForegroundColor Cyan

# 1) Ensure PhoenixPE is downloaded & extracted
$launcher = Join-Path $PhoenixDir "PEBakeryLauncher.exe"
if (-not (Test-Path $launcher)) {
  Write-Host "[1/5] Dang tai PhoenixPE (MIT open-source Win11PE Desktop builder)..." -ForegroundColor Cyan
  New-Item -ItemType Directory -Force -Path $PhoenixDir | Out-Null
  $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/PhoenixPE/PhoenixPE/releases/latest" -Headers @{"User-Agent"="KHC Boot"}
  $asset = $rel.assets | Where-Object { $_.name -match '\.7z$|\.zip$' } | Select-Object -First 1
  if (-not $asset) { throw "Khong tim thay goi tai PhoenixPE tren GitHub!" }
  $pkg = Join-Path $PhoenixDir $asset.name
  & curl.exe -fsSL -o $pkg $asset.browser_download_url
  if ($LASTEXITCODE -ne 0) { throw "Tai PhoenixPE that bai (exit $LASTEXITCODE)" }
  $sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
  if (-not $sevenZip -and (Test-Path "C:\Program Files\7-Zip\7z.exe")) { $sevenZip = "C:\Program Files\7-Zip\7z.exe" }
  if (-not $sevenZip) { throw "Can cai 7-Zip (7z.exe) de giai nen PhoenixPE!" }
  & $sevenZip x $pkg -o"$PhoenixDir" -y | Out-Null
  Remove-Item $pkg -Force -ErrorAction SilentlyContinue
}
Write-Host "[1/5] PhoenixPE san sang tai: $PhoenixDir" -ForegroundColor Green

# 2) Stage KHC Boot.exe + pdh.dll + glu32.dll + Mesa3D LLVMpipe OpenGL
Write-Host "[2/5] Dang chuan bi goi KHC Boot + Mesa3D OpenGL + pdh.dll..." -ForegroundColor Cyan
$stageDir = Join-Path $PhoenixDir "Workbench\KHC-Boot-Stage"
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null

if (-not (Test-Path $ExePath)) {
  throw "Khong tim thay khc-boot.exe tai $ExePath! Hay chay 'cargo build --release' truoc."
}
Copy-Item $ExePath (Join-Path $stageDir "khc-boot.exe") -Force

foreach ($sysDll in @("pdh.dll", "glu32.dll")) {
  $srcDll = Join-Path "C:\Windows\System32" $sysDll
  if (Test-Path $srcDll) { Copy-Item $srcDll (Join-Path $stageDir $sysDll) -Force }
}

if (-not (Test-Path (Join-Path $MesaDir "opengl32.dll"))) {
  New-Item -ItemType Directory -Force -Path $MesaDir | Out-Null
  $mesaArc = Join-Path $MesaDir "mesa3d-26.3.3-release-mingw.7z"
  $sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
  if (-not $sevenZip -and (Test-Path "C:\Program Files\7-Zip\7z.exe")) { $sevenZip = "C:\Program Files\7-Zip\7z.exe" }
  if ($sevenZip) {
    Write-Host "  + Dang tai Mesa3D LLVMpipe software OpenGL..."
    & curl.exe -fsSL -o $mesaArc "https://github.com/pal1000/mesa-dist-win/releases/download/26.3.3/mesa3d-26.3.3-release-mingw.7z"
    & $sevenZip e $mesaArc "x64\opengl32.dll" "x64\libgallium_wgl.dll" -o"$MesaDir" -y | Out-Null
  }
}
foreach ($mDll in @("opengl32.dll", "libgallium_wgl.dll")) {
  $srcM = Join-Path $MesaDir $mDll
  if (Test-Path $srcM) { Copy-Item $srcM (Join-Path $stageDir $mDll) -Force }
}

# 3) Install KHC_Boot.script plugin into PhoenixPE
Write-Host "[3/5] Dang cai dat plugin KHC_Boot.script vao PhoenixPE..." -ForegroundColor Cyan
$pluginSrc = Join-Path $PSScriptRoot "phoenixpe\KHC_Boot.script"
$pluginDst = Join-Path $PhoenixDir "Projects\PhoenixPE\Applications\System Tools\KHC_Boot.script"
Copy-Item $pluginSrc $pluginDst -Force

# 4) Enable full Windows 11 Desktop experience in PhoenixPE scripts
Write-Host "[4/5] Kich hoat Full Windows 11 Desktop (Explorer, Start Menu, Wi-Fi, Audio, MMC, WoW64, KHC Boot)..." -ForegroundColor Cyan
$projRoot = Join-Path $PhoenixDir "Projects\PhoenixPE"
$enableList = @(
  "Shell\001-Explorer.script",
  "Shell\051-StartAllBack.script",
  "Components\310-Networking.script",
  "Components\310-PENetwork.script",
  "Components\320-Audio.script",
  "Components\DirectX.script",
  "Components\MMC.script",
  "Components\TaskMgr.script",
  "Components\MTP.script",
  "Applications\System Tools\KHC_Boot.script",
  "Applications\System Tools\WinNTSetup.script",
  "Media Creation\800-CreateISO.script"
)
foreach ($relScript in $enableList) {
  $fp = Join-Path $projRoot $relScript
  if (Test-Path $fp) {
    $raw = Get-Content $fp -Raw
    $updated = [regex]::Replace($raw, "(?m)^Selected=False\r?$", "Selected=True")
    if ($updated -ne $raw) {
      [System.IO.File]::WriteAllText($fp, $updated, (New-Object System.Text.UTF8Encoding $false))
      Write-Host "  + Enabled: $relScript" -ForegroundColor DarkGreen
    }
  }
}

# 5) Optionally mount Windows 11 ISO & open PhoenixPE Builder
if ($Win11Iso -and (Test-Path $Win11Iso)) {
  Write-Host "[5/5] Dang mount Windows 11 ISO: $Win11Iso ..." -ForegroundColor Cyan
  $img = Mount-DiskImage -ImagePath $Win11Iso -PassThru
  $isoLetter = ($img | Get-Volume).DriveLetter
  if ($isoLetter) {
    $cfgScript = Join-Path $projRoot "100-ConfigSource.script"
    if (Test-Path $cfgScript) {
      $cfgRaw = Get-Content $cfgScript -Raw
      $cfgNew = [regex]::Replace($cfgRaw, "(?m)^fb_SrcPath=[^,]*,", "fb_SrcPath=${isoLetter}:\,")
      [System.IO.File]::WriteAllText($cfgScript, $cfgNew, (New-Object System.Text.UTF8Encoding $false))
    }
    Write-Host "  + Windows 11 ISO da mount & dien san tai o: ${isoLetter}:\" -ForegroundColor Green
    Write-Host "  + Trong PEBakery: bam muc 'Source Config' -> bam nut [Save] (hoac Refresh) -> bam nut [Play (Build)]!" -ForegroundColor Yellow
  }
} else {
  Write-Host "[5/5] Hay mount file Win11_24H2.iso (hoac truyen -Win11Iso) roi chon o ISO trong PEBakery!" -ForegroundColor Yellow
}

Write-Host ""
Write-Host "HOAN TAT CAU HINH PHOENIXPE + KHC_BOOT!" -ForegroundColor Green
Write-Host "  - File ISO dau ra se nam tai: $PhoenixDir\Output\PhoenixPE.iso" -ForegroundColor Cyan
Write-Host "  - Sau khi build xong, mo KHC Boot -> tab Quan ly USB Boot -> Tao USB Boot ngay!" -ForegroundColor Cyan

if ($LaunchBuilder) {
  Start-Process -FilePath $launcher -WorkingDirectory $PhoenixDir -Verb RunAs
}
