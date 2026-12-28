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

    Write-Host ">>> [1/3] Building incremental release binary (target\fast-rel)..." -ForegroundColor Cyan
    $env:CARGO_INCREMENTAL = "1"
    if (-not $SkipClippy) {
        cargo clippy --locked --target-dir target\fast-rel -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }
    }
    cargo build --release --locked --target-dir target\fast-rel
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    $exeSrc = Join-Path $repoRoot "target\fast-rel\release\khc-boot.exe"
    $stageDir = Join-Path $repoRoot "target\fast-rel\dist"
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    $exeDst = Join-Path $stageDir "khc-boot-windows-x64.exe"
    Copy-Item -Force $exeSrc $exeDst

    $sizeMb = [Math]::Round((Get-Item $exeDst).Length / 1MB, 2)
    $sha = (Get-FileHash -Algorithm SHA256 $exeDst).Hash.ToLowerInvariant()
    Write-Host ">>> [2/3] Built khc-boot-windows-x64.exe ($sizeMb MB) SHA256=$sha" -ForegroundColor Green

    $shaFile = Join-Path $stageDir "SHA256SUMS.txt"
    $existingSha = $null
    try {
        $tmpSha = Join-Path $stageDir "old-sha.txt"
        gh release download $Tag -p "SHA256SUMS.txt" -O $tmpSha --clobber 2>$null
        if (Test-Path $tmpSha) {
            $lines = Get-Content $tmpSha | Where-Object { $_ -notmatch "khc-boot-windows-x64\.exe$" }
            $lines += "$sha  khc-boot-windows-x64.exe"
            Set-Content -Path $shaFile -Value $lines -Encoding ASCII
            Remove-Item -Force $tmpSha -ErrorAction SilentlyContinue
            $existingSha = $true
        }
    } catch {}
    if (-not $existingSha) {
        Set-Content -Path $shaFile -Value "$sha  khc-boot-windows-x64.exe" -Encoding ASCII
    }

    Write-Host ">>> [3/3] Uploading to GitHub Release $Tag..." -ForegroundColor Cyan
    $relExists = $true
    gh release view $Tag 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { $relExists = $false }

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
