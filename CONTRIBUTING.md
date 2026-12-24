# Contributing to TechKit Pro

Thank you for your interest in **TechKit Pro** (MIT License) — an open-source, pure-Rust, cross-platform hardware diagnostics, OS deployment, and rescue suite for **Windows, WinPE, Linux, and macOS**.

## Architecture
- `src/main.rs` — Application shell, sidebar navigation, shortcuts, Drag & Drop, settings persistence.
- `src/ui/` — Apple macOS Sequoia themed UI modules (`theme.rs`, `tabs_core.rs`, `tabs_diag.rs`, `tabs_deploy.rs`).
- `src/modules/` — Self-contained hardware, storage, stress, GPU shader, network, rescue, and platform engines.

## Development Gates
Before opening a Pull Request, please verify locally:
```bash
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
```

## Core Principles
1. **Zero heavy runtime dependencies:** Keep the release binary ~2.0 MB with no WebView2, Electron, or .NET requirement.
2. **True cross-platform parity:** Guard OS-specific calls behind `#[cfg(target_os = "...")]` with clean fallbacks on Windows, Linux, and macOS.
3. **Safety first for destructive operations:** Disk wipe, format, reboot/shutdown, and ISO deletion must always require explicit user confirmation and hard safety locks.
4. **Neutral open-source branding:** No third-party tool names or personal machine paths.
