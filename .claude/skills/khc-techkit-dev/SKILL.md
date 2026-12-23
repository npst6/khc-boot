---
name: khc-techkit-dev
description: Quy trình phát triển, kiểm tra 0 tên bên thứ 3, build Rust release, cập nhật README tự động và phát hành KHC TechKit.
---

# KHC TechKit Development & Release Skill

## 1. Quy tắc bất di bất dịch
- **0 tên phần mềm bên thứ 3** trong toàn bộ `src/`, `docs/`, `winpe/`, `scripts/`, `README.md`.
- **Release build luôn nhúng `requireAdministrator`**, debug/test build giữ `asInvoker` (`build.rs`) để `cargo test` không vướng UAC (`os error 740`).
- **Đa nền tảng:** Mọi tính năng mới gọi API hệ điều hành phải bọc bằng `#[cfg(target_os = "...")]` kèm nhánh fallback sạch.

## 2. Biến môi trường Rust trên Windows (ổ T5 `D:`)
```powershell
$env:RUSTUP_HOME = 'D:\Dev-Data\SDK\rustup'
$env:CARGO_HOME  = 'D:\Dev-Data\Cache\cargo'
$env:PATH = "D:\Dev-Data\SDK\llvm-mingw\bin;D:\Dev-Data\Cache\cargo\bin;$env:PATH"
```

## 3. Cổng kiểm tra trước khi commit & phát hành
1. Chạy `cargo test` (100% PASS, 0 warning).
2. Chạy `cargo build --release` (0 warning).
3. Chạy `powershell -ExecutionPolicy Bypass -File scripts\update-readme.ps1` (hoặc để `.githooks/pre-commit` tự chạy).
4. Sao chép `target\release\khc-techkit.exe` sang ổ T5 (`D:\05_Portable-Tools\`) và USB (`H:\05_Portable-Tools\`), sau đó phát hành `gh release create vX.Y.Z`.
