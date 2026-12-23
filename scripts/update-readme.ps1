<#
.SYNOPSIS
  Tu dong cap nhat phien ban, so luong unit test, kich thuoc ban build va cay module trong README.md
  tu Cargo.toml va src/modules/*.rs (0 ten phan mem ben thu 3).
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
$exePath = Join-Path $repoRoot 'target\release\khc-techkit.exe'
$sizeStr = if (Test-Path $exePath) {
  "{0:N2} MB" -f ((Get-Item $exePath).Length / 1MB)
} else {
  "~3.6 MB"
}

# 4) Build module tree automatically from src/modules/*.rs
$descriptions = @{
  'gpu_shader.rs'    = 'GLSL 330 Hardware GPU Stress Engine (Raymarching + ALU)'
  'pro_diag.rs'      = 'MAIN/Driver Code 43, SMART, CPU/RAM Bench, GPU Telemetry, Net'
  'stress.rs'        = 'Stress CPU đa luồng + Kiểm tra RAM 3 vòng KHC'
  'disk_bench.rs'    = 'Đo SSD Unbuffered Direct I/O (Sequential + Random 4K IOPS)'
  'peripherals.rs'   = 'Màn hình, Phím, Chuột (Hz + Sensor Pad + Double-click), Loa'
  'report.rs'        = 'Xuất Biên bản KHC (HTML in PDF + JSON) & tự chấm ĐẠT/LỖI'
  'net_deploy.rs'    = 'Cài Win Online (GPT/DISM/Unattend) + HTTP & PXE TFTP Server'
  'downloader.rs'    = 'Tải Hệ điều hành chính chủ & bản đa nền tảng KHC'
  'usb_boot.rs'      = 'Quét USB Boot & chép ISO tốc độ cao'
  'launcher.rs'      = 'Quét tự động thư mục Tools\ mở rộng của KHC'
  'rescue.rs'        = 'Sao lưu dữ liệu khách & lối tắt cứu hộ'
  'sysinfo_probe.rs' = 'Quét phần cứng đa nền tảng (Windows / Linux / macOS)'
}

$modFiles = Get-ChildItem (Join-Path $repoRoot 'src\modules') -Filter '*.rs' |
  Where-Object { $_.Name -ne 'mod.rs' } |
  Sort-Object Name

$treeLines = @(
  '```text',
  'khc-techkit/',
  '├── src/',
  '│   ├── main.rs                    # Giao diện Control Center (egui/eframe), font VN 3 OS, 104-key UI',
  '│   └── modules/'
)
for ($i = 0; $i -lt $modFiles.Count; $i++) {
  $name = $modFiles[$i].Name
  $branch = if ($i -eq $modFiles.Count - 1) { '└──' } else { '├──' }
  $desc = if ($descriptions.ContainsKey($name)) { $descriptions[$name] } else { 'Module kỹ thuật KHC TechKit' }
  $padded = $name.PadRight(20)
  $treeLines += "│       $branch $padded # $desc"
}
$treeLines += @(
  '├── scripts/update-readme.ps1      # Tự động đồng bộ phiên bản, số test & cây module vào README.md',
  '├── winpe/build-winpe-usb.ps1      # Kịch bản dựng KHC-WinPE-Pro.iso từ Microsoft ADK',
  '├── docs/                          # Hướng dẫn ký số & SmartScreen chính thống',
  '└── .github/workflows/             # Quy trình build đa nền tảng & tự cập nhật README',
  '```'
)
$treeBlock = $treeLines -join "`n"

$metaBlock = "**Phiên bản hiện tại:** ``v$version`` · **Kích thước build:** ``$sizeStr`` · **Unit tests:** ``$testCount`` bài test tự động · **Modules:** ``$($modFiles.Count)`` phân hệ Rust"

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
