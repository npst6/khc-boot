# AGENTS.md – KHC Boot (Open-Source Pure Rust)
1. **100% trung lập & mã nguồn mở (MIT):** Tuyệt đối không đưa tên phần mềm bên thứ 3 hay tên thương hiệu nội bộ vào UI, mã nguồn, tài liệu hay script.
2. **1 codebase Rust đa nền tảng, 0 phụ thuộc nặng:** Giữ binary ~2.0 MB, chạy không cần WebView2/.NET trên Windows 10/11, WinPE, Linux và macOS.
3. **Cài tự động hooks & skills trên máy mới:** Chạy `.\scripts\setup-skills.ps1` (Windows) hoặc `./scripts/setup-skills.sh` (macOS/Linux).
4. **Cổng trước khi push/release:** `0` tên bên thứ 3 · `cargo test` 100% PASS · `cargo clippy` 0 warning · `cargo build --release` 0 warning · `README.md` tự động đồng bộ qua `.githooks/pre-commit`.
5. **Giao tiếp & Context:** Chỉ nói điều cần thiết, báo cáo dữ kiện giúp ra quyết định kèm giải thích rõ; ưu tiên CLI hơn MCP; giao khảo sát rộng cho subagent; giữ file hướng dẫn dưới 200 dòng.
6. **Liên tục đối chiếu & tự tối ưu (`docs/BENCHMARK-AND-OPTIMIZATION.md`):** Chủ động học hỏi ưu điểm, khắc phục nhược điểm so với các bộ cứu hộ/WinPE/Multiboot hàng đầu; luôn giữ ngân sách tài nguyên chặt: binary MSVC `< 2.75 MB`, RAM nghỉ `< 45 MB`, CPU nghỉ `< 1%`, khởi động `< 400 ms`, ISO `< 900 MB`, 0 tác vụ chặn UI thread.
7. **Nhật ký lỗi & cổng chống tái diễn (`docs/LESSONS-LEARNED.md`):** Đọc trước khi sửa code/script; mỗi khi phát hiện lỗi mới, bắt buộc ghi thêm 1 dòng vào `docs/LESSONS-LEARNED.md` và bổ sung guard tương ứng vào `.github/workflows/ci-guard.yml` hoặc unit test.
