<#
.SYNOPSIS
  Read-only physical hardware compatibility auditor for KHC Boot WinPE.
  Inspects UEFI/SecureBoot/TPM, Storage (NVMe/VMD/AHCI) & Network (LAN/Wi-Fi) PCI IDs
  and cross-checks them against the local WHQL driver pool (winpe/offline-drivers).
#>
param(
  [string]$DriverDir = (Join-Path $PSScriptRoot "offline-drivers"),
  [string]$OutReport = (Join-Path $env:TEMP "khc-boot-hardware-compat.txt")
)
$ErrorActionPreference = 'Continue'
$lines = New-Object System.Collections.Generic.List[string]
$lines.Add("=== KHC Boot Real-Hardware Compatibility Report ($(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')) ===")

# 1) System & Firmware summary
$cs = Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue
$bios = Get-CimInstance Win32_BIOS -ErrorAction SilentlyContinue
$fwType = if ($env:firmware_type) { $env:firmware_type } elseif (Test-Path "HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State") { "UEFI" } else { "Legacy/Unknown" }
$secBoot = try { if (Confirm-SecureBootUEFI) { "ENABLED" } else { "DISABLED" } } catch { "N/A" }
$lines.Add(("Model: {0} {1} | BIOS: {2} | Firmware: {3} | SecureBoot: {4}" -f $cs.Manufacturer, $cs.Model, $bios.SMBIOSBIOSVersion, $fwType, $secBoot))

# 2) Collect Storage + Network PCI Hardware IDs
$devs = Get-CimInstance Win32_PnPEntity -ErrorAction SilentlyContinue | Where-Object {
  $_.PNPClass -in @('SCSIAdapter', 'HDC', 'Net') -and $_.DeviceID -match 'PCI\\VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4}'
}

$infText = ""
$infCount = 0
if (Test-Path $DriverDir) {
  $infs = Get-ChildItem -Path $DriverDir -Recurse -File -Filter '*.inf' -ErrorAction SilentlyContinue
  $infCount = $infs.Count
  $sb = New-Object System.Text.StringBuilder
  foreach ($f in $infs) {
    try { [void]$sb.AppendLine([System.IO.File]::ReadAllText($f.FullName)) } catch {}
  }
  $infText = $sb.ToString()
}
$lines.Add("WHQL Driver Pool: $infCount .inf files in $DriverDir")
$lines.Add("")

$matched = 0
$total = 0
foreach ($d in $devs) {
  $total++
  $m = [regex]::Match($d.DeviceID, 'PCI\\VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4}', 'IgnoreCase')
  $hwid = if ($m.Success) { $m.Value } else { $d.DeviceID }
  $covered = ($infCount -gt 0) -and ($infText.IndexOf($hwid, [System.StringComparison]::OrdinalIgnoreCase) -ge 0)
  if ($covered) { $matched++ }
  $tag = if ($covered) { "[COVERED BY WHQL POOL]" } else { "[INBOX WINPE / CHECK]" }
  $lines.Add(("  {0} [{1}] {2} ({3})" -f $tag, $d.PNPClass, $d.Name, $hwid))
}

$lines.Add("")
$lines.Add(("Summary: {0}/{1} PCI storage/network controllers matched in offline WHQL pool (remaining use Windows inbox drivers)." -f $matched, $total))

$utf8NoBom = New-Object System.Text.UTF8Encoding $false
[System.IO.File]::WriteAllLines($OutReport, $lines, $utf8NoBom)
$lines | ForEach-Object { Write-Host $_ }
Write-Host "`nSaved report -> $OutReport" -ForegroundColor Cyan
