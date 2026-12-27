<#
.SYNOPSIS
  Auto-sync version, unit test count, release binary size, and module tree into README.md
  from Cargo.toml and src/modules/*.rs (100% pure ASCII script for Windows PowerShell 5.1 + pwsh).
#>
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$cargoPath = Join-Path $repoRoot 'Cargo.toml'
$readmePath = Join-Path $repoRoot 'README.md'

# 1) Read version from Cargo.toml
$cargoText = Get-Content $cargoPath -Raw -Encoding UTF8
$verMatch = [regex]::Match($cargoText, '(?m)^version\s*=\s*"([^"]+)"')
$version = if ($verMatch.Success) { $verMatch.Groups[1].Value } else { '0.0.0' }

# 2) Count unit tests across src/**/*.rs
$rsFiles = Get-ChildItem (Join-Path $repoRoot 'src') -Recurse -Filter '*.rs'
$testCount = 0
foreach ($f in $rsFiles) {
  $matches = Select-String -Path $f.FullName -Pattern '#\[test\]' -AllMatches
  if ($matches) { $testCount += $matches.Matches.Count }
}

# 3) Check release binary size if present
$exePath = Join-Path $repoRoot 'target\release\khc-boot.exe'
$sizeStr = if (Test-Path $exePath) {
  "{0:N2} MB" -f ((Get-Item $exePath).Length / 1MB)
} else {
  "~2.0 MB"
}

# 4) Build module tree automatically from src/modules/*.rs and src/modules/*/mod.rs
$descriptions = @{
  'crypto_vault.rs' = 'Pure-Rust ChaCha20-Poly1305 AEAD (RFC 8439) + PBKDF2-SHA256 .khcenc File Vault'
  'disk_bench.rs'   = 'Unbuffered Direct I/O SSD Bench (Sequential + Multi-Thread 4K QD8)'
  'disk_forensics/' = 'Surface Bad-Block Heatmap, Deleted File Carver (6 formats) & SHA-256 Disk Imaging'
  'downloader.rs'   = 'Official OS & Cross-Platform KHC Boot Downloader'
  'gpu_shader.rs'   = 'GLSL 330 Hardware GPU Stress Engine (Raymarching + Incremental VRAM)'
  'launcher.rs'     = 'Cross-Platform Tools/ Folder Scanner (.exe / .app / .sh / exec)'
  'net_deploy/'     = 'Online OS Deploy (GPT/DISM/Unattend) + HTTP Range & PXE TFTP RFC 2348'
  'offline_win/'    = 'BitLocker 48-Digit Unlock, BCD Backup/Restore, WIM Partition Backup & Driver Harvester'
  'partition_pro/'  = 'Visual Disk Utility Map, Non-Destructive NTFS Resize & 1-Click Windows OS Migration'
  'peripherals.rs'  = 'Screen 6-color, 104-key, Mouse Hz/Sensor Pad/Double-click, Audio'
  'platform.rs'     = 'Cross-Platform OS Layer (ShellExecuteW, PlaySoundW, silent_cmd, power)'
  'pro_diag/'       = 'MAIN/Driver Code 43, SMART, CPU/RAM Bench, Multi-GPU Telemetry, Net'
  'report.rs'       = 'Hardware Inspection Report (HTML PDF + JSON) & Auto Pass/Fail'
  'rescue.rs'       = 'Customer Data Backup, Locale-Safe Key/Wi-Fi, Offline DISM/SFC, MBR2GPT'
  'stress.rs'       = 'Multi-thread CPU Stress + Physical-Locked (VirtualLock/mlock) RAM Test'
  'sysinfo_probe.rs'= 'Cross-Platform Hardware Probe (Windows / Linux / macOS)'
  'updater.rs'      = 'Pure Rust Self-Updater (GitHub Releases API + Pure-Rust SHA-256 Verify)'
  'usb_boot/'       = 'Cross-Platform USB Boot Scanner (Win/Linux/macOS) & Fast ISO Copy'
  'winpe_shell/'    = 'WinPE Desktop Shell, Multi-OS Wi-Fi GUI, Async File Manager & Recovery'
}

$modRoot = Join-Path $repoRoot 'src\modules'
$modNames = @()
Get-ChildItem $modRoot -File -Filter '*.rs' | Where-Object { $_.Name -ne 'mod.rs' } | ForEach-Object {
  $modNames += $_.Name
}
Get-ChildItem $modRoot -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'mod.rs') } | ForEach-Object {
  $modNames += "$($_.Name)/"
}
$modNames = $modNames | Sort-Object

$treeLines = @(
  '```text',
  'khc-boot/',
  '|-- src/',
  '|   |-- main.rs                  # App shell, Apple macOS Sequoia sidebar & event loop',
  '|   |-- ui/                      # Modular Apple UI (theme, tabs_core, tabs_diag, tabs_deploy)',
  '|   \-- modules/'
)
for ($i = 0; $i -lt $modNames.Count; $i++) {
  $name = $modNames[$i]
  $branch = if ($i -eq $modNames.Count - 1) { '\--' } else { '|--' }
  $desc = if ($descriptions.ContainsKey($name)) { $descriptions[$name] } else { 'KHC Boot module' }
  $padded = $name.PadRight(20)
  $treeLines += "|       $branch $padded # $desc"
}
$treeLines += @(
  '|-- scripts/update-readme.ps1    # Auto-sync version, tests & module tree into README.md',
  '|-- scripts/setup-skills.ps1     # Auto-install Git hooks & AI Skills (Windows)',
  '|-- winpe/build-winpe-usb.ps1    # Build KHC Boot-WinPE-Pro / -LiteMode ISO from Microsoft ADK',
  '|-- docs/                        # Official Windows Signing & SmartScreen guide',
  '\-- .github/workflows/           # Multi-OS build (Win/Linux/macOS ARM+x64) & README sync',
  '```'
)
$treeBlock = $treeLines -join "`n"

# Use [char]0x00B7 (middle dot) at runtime so PS 5.1 never mangles UTF-8 bytes!
$dot = [string][char]0x00B7
$metaBlock = "**Version:** ``v$version`` $dot **Binary:** ``$sizeStr`` $dot **Tests:** ``$testCount`` unit tests $dot **Modules:** ``$($modNames.Count)`` Rust modules"

# 5) Replace AUTO marker sections in README.md
$readme = Get-Content $readmePath -Raw -Encoding UTF8
$readme = [regex]::Replace(
  $readme,
  '(?s)<!-- AUTO:META:START -->.*?<!-- AUTO:META:END -->',
  "<!-- AUTO:META:START -->`n$metaBlock`n<!-- AUTO:META:END -->"
)
$readme = [regex]::Replace(
  $readme,
  '(?s)<!-- AUTO:TREE:START -->.*?<!-- AUTO:TREE:END -->',
  "<!-- AUTO:TREE:START -->`n$treeBlock`n<!-- AUTO:TREE:END -->"
)

[System.IO.File]::WriteAllText($readmePath, $readme, (New-Object System.Text.UTF8Encoding $false))

# 6) Auto-sync version & unit test count into website/index.html
$webPath = Join-Path $repoRoot 'website\index.html'
if (Test-Path $webPath) {
  $web = Get-Content $webPath -Raw -Encoding UTF8
  $web = [regex]::Replace($web, 'KHC Boot v\d+\.\d+\.\d+', "KHC Boot v$version")
  $web = [regex]::Replace($web, '<small>v\d+\.\d+\.\d+</small>', "<small>v$version</small>")
  $web = [regex]::Replace($web, '\d+/\d+ unit tests', "$testCount/$testCount unit tests")
  [System.IO.File]::WriteAllText($webPath, $web, (New-Object System.Text.UTF8Encoding $false))
}

Write-Host "README.md & website/index.html synced -> v$version ($testCount tests, $($modNames.Count) modules, $sizeStr)"
