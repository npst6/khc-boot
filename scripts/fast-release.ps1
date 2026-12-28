<#
.SYNOPSIS
  Fast local Windows hotfix release (~10s warm build + GitHub Release upload).
.EXAMPLE
  .\scripts\fast-release.ps1
  .\scripts\fast-release.ps1 -Tag v3.9.0
#>
param(
    [string]$Tag = "",
    [switch]$SkipClippy
)

$ErrorActionPreference = "Stop"
$sw = [System.Diagnostics.Stopwatch]::StartNew()

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    if (-not $Tag) {
        $verLine = Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
        if (-not $verLine) { throw "Cannot read version from Cargo.toml" }
        $Tag = "v" + $verLine.Matches[0].Groups[1].Value
    }

    Write-Host ">>> [1/3] Building fast-release binary (target\fast-rel, no-LTO incremental)..." -ForegroundColor Cyan
    $env:CARGO_INCREMENTAL = "1"
    if (-not $SkipClippy) {
        cargo clippy --locked --target-dir target\fast-rel -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }
    }
    cargo build --profile fast-release --locked --target-dir target\fast-rel
    if ($LASTEXITCODE -ne 0) { throw "cargo build --profile fast-release failed" }

    $exeSrc = Join-Path $repoRoot "target\fast-rel\fast-release\khc-boot.exe"
    $stageDir = Join-Path $repoRoot "target\fast-rel\dist"
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    $exeDst = Join-Path $stageDir "khc-boot-windows-x64.exe"
    Copy-Item -Force $exeSrc $exeDst

    $sizeMb = [Math]::Round((Get-Item $exeDst).Length / 1MB, 2)
    $shaObj = [System.Security.Cryptography.SHA256]::Create()
    $fs = [System.IO.File]::OpenRead($exeDst)
    try {
        $sha = ([System.BitConverter]::ToString($shaObj.ComputeHash($fs)) -replace '-', '').ToLowerInvariant()
    } finally {
        $fs.Dispose()
        $shaObj.Dispose()
    }
    Write-Host ">>> [2/3] Built khc-boot-windows-x64.exe ($sizeMb MB) SHA256=$sha" -ForegroundColor Green

    $shaFile = Join-Path $stageDir "SHA256SUMS.txt"
    $existingSha = $false
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $tmpSha = Join-Path $stageDir "old-sha.txt"
    gh release download $Tag -p "SHA256SUMS.txt" -O $tmpSha --clobber 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0 -and (Test-Path $tmpSha)) {
        $lines = Get-Content $tmpSha | Where-Object { $_ -notmatch "khc-boot-windows-x64\.exe$" }
        $lines += "$sha  khc-boot-windows-x64.exe"
        Set-Content -Path $shaFile -Value $lines -Encoding ASCII
        Remove-Item -Force $tmpSha -ErrorAction SilentlyContinue
        $existingSha = $true
    }
    if (-not $existingSha) {
        Set-Content -Path $shaFile -Value "$sha  khc-boot-windows-x64.exe" -Encoding ASCII
    }

    Write-Host ">>> [3/3] Uploading to GitHub Release $Tag..." -ForegroundColor Cyan
    gh release view $Tag 2>$null | Out-Null
    $relExists = ($LASTEXITCODE -eq 0)
    $ErrorActionPreference = $prevEap

    if ($relExists) {
        gh release upload $Tag $exeDst $shaFile --clobber
    } else {
        gh release create $Tag $exeDst $shaFile --title "KHC Boot $Tag (Fast Release)" --generate-notes
    }
    if ($LASTEXITCODE -ne 0) { throw "gh release upload/create failed" }

    $sw.Stop()
    Write-Host ("`nDONE! Fast release $Tag published in {0:N1}s ($sizeMb MB)." -f $sw.Elapsed.TotalSeconds) -ForegroundColor Green
} finally {
    Pop-Location
}
