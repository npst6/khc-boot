---
name: khc-boot-dev
description: Quy trình phát triển, kiểm tra 0 tên bên thứ 3, lint clippy đa nền tảng, build Rust release, cập nhật README tự động và phát hành KHC Boot.
disable-model-invocation: true
---

# KHC Boot Development & Release Skill

## 1. Quy tắc bất di bất dịch
- **0 tên phần mềm bên thứ 3 & 0 thương hiệu nội bộ** trong toàn bộ `src/`, `docs/`, `winpe/`, `scripts/`, `README.md`.
- **Release build luôn nhúng `requireAdministrator` + `PerMonitorV2` DPI**, debug/test build giữ `asInvoker` (`build.rs`) để `cargo test` không vướng UAC (`os error 740`).
- **1 codebase đa nền tảng (Windows · WinPE · Linux · macOS):** Mọi API hệ điều hành bọc bằng `#[cfg(target_os = "...")]` kèm nhánh fallback sạch.

## 2. Cổng kiểm tra trước khi commit & phát hành
1. `cargo test` (100% PASS, 0 warning).
2. `cargo clippy --all-targets -- -D warnings` (0 cảnh báo).
3. `cargo build --release` (0 warning, giữ binary ~2.0 MB).
4. `powershell -ExecutionPolicy Bypass -File scripts\update-readme.ps1` (hoặc để `.githooks/pre-commit` tự chạy).
5. Đẩy tag `vX.Y.Z` để GitHub Actions tự build & phát hành đủ 4 nền tảng (Windows x64, Linux x64, macOS ARM64, macOS Intel).
