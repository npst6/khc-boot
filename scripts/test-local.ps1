<#
.SYNOPSIS
  KHC Boot Local Automation Test Suite (Windows):
  Runs Hygiene Guard -> Unit Tests -> Clippy (-D warnings) -> Optional Release Smoke Test (--self-test)
  with per-stage timing so regressions are caught locally in seconds before pushing to CI.
#>
param(
  [switch]$WithRelease
)
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

$total = [System.Diagnostics.Stopwatch]::StartNew()

Write-Host "=== [1/4] Hygiene & Branding Guard ===" -ForegroundColor Cyan
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$srcFiles = Get-ChildItem (Join-Path $repoRoot 'src') -Recurse -Filter '*.rs'
$badPaths = @(Select-String -Path $srcFiles.FullName -Pattern 'D:\\04_Cai-Dat|D:\\05_Portable-Tools|D:\\Dev-Data')
if ($badPaths.Count -gt 0) {
  $badPaths | Format-Table Filename, LineNumber, Line
  throw "FAIL: Found hardcoded personal path in src/"
}
Write-Host ("  PASS ({0:N2}s) - 0 hardcoded paths" -f $sw.Elapsed.TotalSeconds) -ForegroundColor Green

Write-Host "=== [2/4] Unit Tests (cargo test --locked) ===" -ForegroundColor Cyan
$sw.Restart()
cargo test --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host ("  PASS ({0:N2}s)" -f $sw.Elapsed.TotalSeconds) -ForegroundColor Green

Write-Host "=== [3/4] Static Lint (cargo clippy -D warnings) ===" -ForegroundColor Cyan
$sw.Restart()
cargo clippy --locked --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host ("  PASS ({0:N2}s)" -f $sw.Elapsed.TotalSeconds) -ForegroundColor Green

Write-Host "=== [4/4] Binary Headless Automation Smoke Test (--version & --self-test) ===" -ForegroundColor Cyan
$sw.Restart()
if ($WithRelease) {
  cargo build --release --locked
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
  $bin = Join-Path $repoRoot 'target\release\khc-boot.exe'
} else {
  cargo build --locked
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
  $bin = Join-Path $repoRoot 'target\debug\khc-boot.exe'
}
& $bin --version
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& $bin --self-test
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host ("  PASS ({0:N2}s)" -f $sw.Elapsed.TotalSeconds) -ForegroundColor Green

Write-Host ("`nALL 4 AUTOMATION GATES PASSED in {0:N2}s!" -f $total.Elapsed.TotalSeconds) -ForegroundColor Green
