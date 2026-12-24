<#
.SYNOPSIS
  Auto-sync version, unit test count, release binary size, and module tree into README.md
  from Cargo.toml and src/modules/*.rs (pure ASCII script for Windows PowerShell 5.1 + pwsh).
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
$exePath = Join-Path $repoRoot 'target\release\techkit-pro.exe'
$sizeStr = if (Test-Path $exePath) {
  "{0:N2} MB" -f ((Get-Item $exePath).Length / 1MB)
} else {
  "~2.0 MB"
}

# 4) Build module tree automatically from src/modules/*.rs
$descriptions = @{
  'gpu_shader.rs'    = 'GLSL 330 Hardware GPU Stress Engine (Raymarching + ALU)'
  'pro_diag.rs'      = 'MAIN/Driver Code 43, SMART, CPU/RAM Bench, GPU Telemetry, Net'
  'stress.rs'        = 'Multi-thread CPU Stress + 3-pass KHC RAM Test'
  'disk_bench.rs'    = 'Unbuffered Direct I/O SSD Bench (Sequential + Random 4K IOPS)'
  'peripherals.rs'   = 'Screen 6-color, 104-key, Mouse Hz/Sensor Pad/Double-click, Audio'
  'report.rs'        = 'KHC Inspection Report (HTML PDF + JSON) & Auto Pass/Fail'
  'net_deploy.rs'    = 'Online OS Deploy (GPT/DISM/Unattend) + HTTP & PXE TFTP Server'
  'downloader.rs'    = 'Official OS & Cross-Platform KHC Downloader'
  'usb_boot.rs'      = 'USB Boot Scanner & Fast ISO Copy'
  'launcher.rs'      = 'Dynamic KHC Tools\ Folder Scanner'
  'rescue.rs'        = 'Quick Customer Data Backup & Rescue Shortcuts'
  'sysinfo_probe.rs' = 'Cross-Platform Hardware Probe (Windows / Linux / macOS)'
  'updater.rs'       = 'Pure Rust Self-Updater (GitHub Releases API, 0 local hardcoded paths)'
  'winpe_shell.rs'   = 'WinPE Desktop Shell, Wi-Fi GUI, File Manager & Safe Customer Recovery'
}

$modFiles = Get-ChildItem (Join-Path $repoRoot 'src\modules') -Filter '*.rs' |
  Where-Object { $_.Name -ne 'mod.rs' } |
  Sort-Object Name

$treeLines = @(
  '```text',
  'khc-techkit/',
  '|-- src/',
  '|   |-- main.rs                  # Control Center UI (egui/eframe), VN fonts 3 OS, 104-key UI',
  '|   \-- modules/'
)
for ($i = 0; $i -lt $modFiles.Count; $i++) {
  $name = $modFiles[$i].Name
  $branch = if ($i -eq $modFiles.Count - 1) { '\--' } else { '|--' }
  $desc = if ($descriptions.ContainsKey($name)) { $descriptions[$name] } else { 'KHC TechKit module' }
  $padded = $name.PadRight(20)
  $treeLines += "|       $branch $padded # $desc"
}
$treeLines += @(
  '|-- scripts/update-readme.ps1    # Auto-sync version, tests & module tree into README.md',
  '|-- scripts/setup-skills.ps1     # Auto-install Git hooks & AI Skills (Windows)',
  '|-- winpe/build-winpe-usb.ps1    # Build KHC-WinPE-Pro / -LiteMode ISO from Microsoft ADK',
  '|-- docs/                        # Official Windows Signing & SmartScreen guide',
  '\-- .github/workflows/           # Multi-OS build & auto-README workflows',
  '```'
)
$treeBlock = $treeLines -join "`n"

$metaBlock = "**Version:** ``v$version`` · **Binary:** ``$sizeStr`` · **Tests:** ``$testCount`` unit tests · **Modules:** ``$($modFiles.Count)`` Rust modules"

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
Write-Host "README.md synced -> v$version ($testCount tests, $($modFiles.Count) modules, $sizeStr)"
