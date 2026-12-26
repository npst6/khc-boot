# Changelog

All notable changes to **KHC Boot** are documented in this file.

## [3.4.0] - 2026-12-27
### Added
- **Zero-ADK 1-Click WinPE Builder:** Builds a Microsoft-signed UEFI + Legacy BIOS WinPE rescue environment directly from the running Windows 10/11 host (`Winre.wim` + `C:\Windows\Boot\*` + `dism.exe` + `bcdedit.exe`) with zero Windows ADK 10 GB download, optional host driver export, LZX max compression, and direct USB Dual-Partition flashing with hidden Boot partition.
- **WinPE Direct OS Downloader (0 Browser Required):** Downloads official Windows 11 & Windows 10 64-bit ESDs directly from Microsoft Products Catalog (`expand.exe` + pure-Rust XML parser + `curl -C -` resume), custom direct ISO/ESD/WIM URLs, and WinPE RAM-disk (`X:\`) overflow protection.
- **Technician Pro 1-Click Windows Deploy:** Pre-wipe driver harvesting from existing Windows installation → offline injection into new Windows, automatic BitLocker Device Encryption prevention (`PreventDeviceEncryption = 1` for Win 11 24H2+), `LabConfig` + `BypassNRO` offline registry injection (`try/finally reg unload`), clean technician tweaks, and customizable official `winget` post-install app pack.
- **Windows Hello PIN / Passwordless Offline Rescue & 1-Click Clean Restore:** Safely disables forced PIN/Passwordless lock (`DevicePasswordLessBuildVersion = 0`) and archives locked `Ngc` containers (`Ngc.khc_bak`) with automatic `.khc_pin_bak` backups and 1-click full restoration (`SAM`, `SOFTWARE`, `Ngc`).
- **1-Click Remote Support & Mobile Tethering:** Auto-launches or downloads official RustDesk Portable directly inside WinPE/Linux without a browser; adds `usbmuxd` + `ipheth-utils` (iPhone/Android USB Tethering) and `libfsapfs-utils` (macOS APFS read support) to `KHC-Boot-Live.iso`.
- **26-Format Pure-Rust RAW Carver:** Expands deleted-file carving to `jpg, png, gif, bmp, webp, heic, tif, psd, pdf, docx, xlsx, pptx, odt, rtf, pst, sqlite, zip, rar, 7z, dwg, mp4, mov, avi, wav, flac, mp3`.
- **Smart NTFS `$Bitmap` Sector-Only Backup & Single-File `.khcimg` Extractor:** Automatically skips unallocated NTFS clusters during `.khcimg` creation (`TAG_ZERO` collapse) and enables zero-driver random-access browsing and single-file extraction (both active and deleted files with original folder tree) without full image restoration.

## [2.0.0] - 2026-12-24
### Added
- **Pure branchless 8-lane FMA CPU stress** (replaces scalar `sin()` to saturate execution ports toward peak TDP).
- **Live CPU Thermal Throttling detector** (`peak_freq_mhz` vs current MHz during stress).
- **Random pointer-chasing RAM Latency benchmark (ns)** over a 16 MB working set.
- **8-mode Display Test:** adds 256-step RGB/Grayscale Gradient (banding) and smooth moving Ghosting Bar (144Hz–360Hz).
- **HTTP Server Bind IP selector** & root-drive share protection (`/` / `C:\` blocked).
- **macOS `.app.tar.gz` bundle** + `ubuntu-22.04` (`glibc 2.35`) Linux binary in GitHub Releases.
- **Diagnostic log helper** (`~/.khc-boot/khc-boot.log`) + `CONTRIBUTING.md`.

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
