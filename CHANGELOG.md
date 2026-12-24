# Changelog

All notable changes to **TechKit Pro** are documented in this file.

## [2.0.0] - 2026-12-24
### Added
- **Pure branchless 8-lane FMA CPU stress** (replaces scalar `sin()` to saturate execution ports toward peak TDP).
- **Live CPU Thermal Throttling detector** (`peak_freq_mhz` vs current MHz during stress).
- **Random pointer-chasing RAM Latency benchmark (ns)** over a 16 MB working set.
- **8-mode Display Test:** adds 256-step RGB/Grayscale Gradient (banding) and smooth moving Ghosting Bar (144Hz–360Hz).
- **HTTP Server Bind IP selector** & root-drive share protection (`/` / `C:\` blocked).
- **macOS `.app.tar.gz` bundle** + `ubuntu-22.04` (`glibc 2.35`) Linux binary in GitHub Releases.
- **Diagnostic log helper** (`~/.techkit-pro/techkit.log`) + `CONTRIBUTING.md`.

### Fixed
- Eliminated duplicate CI builds on `main` + tag pushes via `concurrency:` and tag-only release trigger.
- Fixed Linux/macOS `run_cmd_with_timeout` coverage across `sysinfo_probe.rs` and `pro_diag.rs`.
- Async IPv4 enumeration on startup (zero PowerShell startup stall).
- Streaming 64 KB SHA-256 verification in `updater.rs` (no full-file RAM buffer).
- Windows 11 Modern Standby (S0ix) fallback in post-install optimizer.
- Auto-clear Wi-Fi password from UI memory after dispatching connection.
- Responsive widths for CPU chart, Mouse Sensor Pad, and GPU GLSL canvas + unique `copyable_log` IDs.

## [1.9.0] - 2026-12-24
- Pre-wipe image verification (local file / HTTP HEAD) before `diskpart clean`, automatic Windows `.iso` mount, `dism /Get-WimInfo` Edition Index inspector, hard subprocess timeouts, cancellable RAM 3-pass test, 3-button mouse double-click detection, Drag & Drop `.iso`/`.wim`/`.esd`, `Ctrl/Cmd + 1..9` shortcuts, 2-step power confirmation, dynamic File Manager drives.

## [1.8.0] - 2026-12-24
- Modularized `src/main.rs` into `src/ui/`, unified Apple macOS Sequoia UI, Win32 `ShellExecuteW` + `PlaySoundW` (WinPE Lite audio), `VirtualLock`/`mlock` RAM pinning, RFC 6234 SHA-256 updater verification, RFC 2348 TFTP `blksize`/`tsize`, multi-thread 4K QD8 SSD bench, `PerMonitorV2` DPI awareness.
