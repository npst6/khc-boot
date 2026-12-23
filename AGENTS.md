# AGENTS.md – KHC TechKit (Pure Rust)
1. **100% thuần thương hiệu KHC:** Tuyệt đối không đưa tên phần mềm bên thứ 3 vào UI, mã nguồn, tài liệu hay script.
2. **Ưu tiên Rust thuần, 0 phụ thuộc nặng:** Giữ binary ~3.5–4 MB, chạy không cần WebView2/.NET trên Windows 10/11, KHC-WinPE-Pro, Linux và macOS.
3. **Đọc skill dự án trước khi sửa:** `.agents/skills/khc-techkit-dev/SKILL.md`.
4. **Cài tự động hooks & skills trên máy mới:** Chạy `.\scripts\setup-skills.ps1` (Windows) hoặc `./scripts/setup-skills.sh` (macOS/Linux).
5. **Cổng trước khi push/release:** `0` tên bên thứ 3 · `cargo test` 100% PASS · `cargo build --release` 0 warning · `README.md` tự động đồng bộ qua `.githooks/pre-commit`.
