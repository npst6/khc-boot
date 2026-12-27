# Changelog

All notable changes to **KHC Boot** are documented in this file.

## [3.6.0] - 2026-12-27
### Added
- **Universal App Search & 1-Click Silent Install:** Search any app directly via Winget (Windows), Homebrew (macOS), or Apt (Linux) with package source badge (`winget`/`msstore`), `Cài ngay` & `Tải Offline` buttons.
- **Vietnamese, Accounting/Tax & Multi-Profession Catalog (`VN_PRO_CATALOG`):** Accent-insensitive Vietnamese search (`kế toán`, `htkk`, `iTaxViewer`, `MISA`, `EVKey`, `UniKey`, `Zalo`, `Blender`, `FreeCAD`, `KiCad`, `OBS`, `LibreOffice`, `ONLYOFFICE`, `Obsidian`, `Anki`...) + 2 one-click quick filters.
- **Top Open-Source & Rust Apps:** Added TailRemote (0.5 MB browser WebRTC remote), Tailscale, Bitwarden, Alacritty, WezTerm, Helix, `uv`, Ruff, `bottom`, `zoxide` (27 curated post-install apps).
- **Native OS Folder Picker (`pick_folder_dialog`):** Added `Chọn...` folder picker across download, ISO repo, MFT recovery, and `.khcimg` extraction inputs.
- **Website Enhancements:** Floating Back-to-Top (`↑`) button, mobile hamburger navigation menu, click-to-zoom image Lightbox, SVG Favicon, OpenGraph/Twitter meta tags, and CI JS/asset verification in `deploy-pages.yml`.

### Changed & Hardened
- **Deep ISO Size Reduction:** Trimmed `KHC-Boot-Live.iso` (dropped heavy GPU/audio firmware & redundant GTK desktop bloat, `xz -Xbcj x86 -b 1M`), made `WinPE-NetFX` opt-in, added `-UltraLiteMode` & `-StorageNetDriversOnly` driver class filtering in `winpe/build-winpe-usb.ps1`.
- **Windows Manifest & Installers:** Switched Windows release manifest to `asInvoker` + `<longPathAware>true</longPathAware>`; updated Windows/Linux/macOS 1-line installers to direct `releases/latest/download/` (zero GitHub API rate-limit), added Linux `x86_64` arch check, Windows `PATH` registration, and macOS quarantine cleanup.
- **Security & UX:** Volatile `zeroize_string` wiping for Vault & SMB passwords in worker threads, URI scheme guard (`is_safe_open_target`) blocking `javascript:`/`ms-msdt:`/`search-ms:`/`file://`, per-tab independent scroll state (`id_salt`), helper `.exe` noise filtering in `launcher.rs`, Windows `save_settings` fallback, and Linux/macOS linker dead-strip flags.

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
