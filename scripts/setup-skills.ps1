<#
.SYNOPSIS
  Tu dong cai dat Git hooks (auto-README) va dong bo AI Skills (.agents/skills -> .claude/skills)
  cho moi cong cu AI (Antigravity, Claude Code, Codex) tren Windows.
#>
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

# 1) Activate repository Git hooks (auto-update README on commit)
git config core.hooksPath .githooks
Write-Host "[1/3] Da bat Git hooks tai .githooks (tu dong cap nhat README khi commit)." -ForegroundColor Green

# 2) Mirror .agents/skills -> .claude/skills so all AI agents auto-discover project skills
$srcSkills = Join-Path $repoRoot '.agents\skills'
$dstSkills = Join-Path $repoRoot '.claude\skills'
if (Test-Path $srcSkills) {
  New-Item -ItemType Directory -Force -Path $dstSkills | Out-Null
  robocopy $srcSkills $dstSkills /MIR /NFL /NDL /NJH /NJS | Out-Null
  $count = (Get-ChildItem $srcSkills -Directory).Count
  Write-Host "[2/3] Da dong bo $count skill tu .agents/skills -> .claude/skills." -ForegroundColor Green
}

# 3) Sync README metadata immediately
$readmeScript = Join-Path $repoRoot 'scripts\update-readme.ps1'
if (Test-Path $readmeScript) {
  & $readmeScript
}
Write-Host "[3/3] Hoan tat cai dat tu dong Skills & Hooks cho KHC TechKit!" -ForegroundColor Cyan
