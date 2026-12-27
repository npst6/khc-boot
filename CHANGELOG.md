# Changelog

All notable changes to **KHC Boot** are documented in this file.

## [3.5.1] - 2026-12-27
### Added
- **Modern Translucent Dark/Light UI** with 4x MSAA (Auto 0-MSAA on low-spec/WinPE), static hinted Windows fonts, Win32 DWM titlebar theme sync, Segmented Sub-Tabs across Deploy/Forensics/OfflineWin, and `F1` 100% Offline Help Guide modal with symptom search in `Ctrl+K`.
- **Zero-Touch 1-Click Windows 11 25H2 Pro Auto-Install** (verified E2E on QEMU UEFI without TPM straight to Desktop) + **Direct-ISO 0-USB Repair & Clean Reinstall** (`setupprep.exe /product server`).
- **KHC WinTune Pro (100% Offline, Undoable via System Restore Point)** & **KHC SlimISO** (fast LZX ~5m & ultra-compact LZMS ~35m, preserves Windows Update).
- **KHC-Toolbox (1-Folder Manager)** & Cross-Platform 1-Click Silent App Installer (`winget` / `brew` / `apt`·`dnf`·`pacman`), offline `Installers\` downloader, smart `.msi/.msix/.exe` (Inno/NSIS/WiX) batch installer, `winget upgrade --all`, and 1-click `↑ Elevate Admin/Root` toolbar button.
- **Pure-Rust Tools (Zero Extra Crates):** WizTree-style **NTFS `$MFT` Instant Disk Usage Analyzer** (`dust` fallback), 3-stage **SHA-256 Duplicate File Finder** (`czkawka`-style), **Live Ping Latency Graph** (`gping`-style), **RAID-5 XOR Auto-Detect**, and **KHC Crypto Vault** (RFC 8439 ChaCha20-Poly1305 AEAD `.khcenc`).
- **3-Stage Fail-Fast Core CI Pipeline** (Fast Gate -> Parallel Win/Linux/macOS Lint & Test -> Windows `< 2.50 MB` Release Size Gate) + Nightly 3-OS Coverage.

### Changed
- Dropped `serde` & `serde_json` (only 2 direct dependencies remain: `eframe` + `sysinfo`).
- Split `src/main.rs` (`1,942 -> 674` lines) into `src/ui/shell.rs` + `src/main_tests.rs`, deduplicated `offline_win/commands.rs` & worker spawners (`-58.5 KB`), and added 10-minute age guard to cross-platform temp junk cleanup.
