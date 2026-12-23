# KHC TechKit (Pure Rust)

Bộ công cụ **Kiểm tra phần cứng, Stress Test, Test thiết bị ngoại vi, Xuất biên bản KHC & Cứu hộ máy tính** viết **thuần Rust (`egui / eframe`)** — biên dịch ra **1 file `.exe` duy nhất (~6–10 MB)**, **0 phụ thuộc** (không cần WebView2, không cần .NET), chạy mượt trên **cả Windows 10/11 LẪN môi trường WinPE cứu hộ**.

## Tính năng v0.1 (MVP)
1. **Tổng quan phần cứng:** CPU (tên, số nhân/luồng, xung nhịp, % tải realtime), RAM (đã dùng / tổng), toàn bộ ổ đĩa (SSD/HDD, dung lượng trống), hệ điều hành, uptime + nút quét sâu WMI (Mainboard, BIOS, GPU, Pin laptop, Sức khỏe ổ đĩa).
2. **Stress Test CPU & Kiểm tra RAM:** Stress đa luồng (tùy chọn số luồng, theo dõi tốc độ tính toán & thời gian chạy) + Quét lỗi bộ nhớ RAM theo mẫu bit `0xAA`/`0x55` (tùy chọn dung lượng MB).
3. **Đo tốc độ ổ đĩa (SSD/HDD):** Đo tốc độ Ghi tuần tự (Sequential Write MB/s) và Đọc tuần tự (Sequential Read MB/s) trên bất kỳ ổ đĩa nào, tự xóa file tạm sau khi đo.
4. **Test Màn hình · Bàn phím · Chuột:**
   - Màn hình toàn màn hình (Đỏ / Xanh lá / Xanh dương / Trắng / Đen / Xám — bấm chuột hoặc `Space` đổi màu, `ESC` thoát) soi điểm chết & hở sáng.
   - Bàn phím: ghi nhận mọi phím bấm, phát hiện liệt phím / kẹt phím.
   - Chuột: đếm Trái / Phải / Giữa / Cuộn + **tự động phát hiện lỗi double-click `< 80ms`**.
5. **Xuất Biên Bản Kiểm Tra Máy KHC:** xuất biên bản HTML chuẩn in A4/K80 (có tiêu đề KHC, thông tin khách, tên kỹ thuật viên, cấu hình phần cứng, kết quả ĐẠT/LỖI từng hạng mục) + xuất JSON lưu trữ.
6. **Cứu hộ & WinPE:** sao lưu nhanh `Desktop / Documents / Downloads` sang USB/ổ ngoài trước khi cài lại Win + lối tắt mở nhanh công cụ quản trị Windows + kịch bản `winpe/build-winpe-usb.ps1` nhúng vào USB Ventoy + WinPE sạch.

## Lộ trình phát triển
- **v0.1 (hiện tại):** 6 phân hệ lõi thuần Rust + GitHub Actions tự build `.exe` Windows x64.
- **v0.2:** Đọc SMART NVMe/SATA trực tiếp qua Windows IOCTL (nhiệt độ, TBW, % sức khỏe không cần gọi PowerShell), test âm thanh Trái/Phải native (Rust `cpal`), đo tần số quét chuột (Hz).
- **v0.3:** Nhúng **`Typst`** xuất Biên bản kiểm tra máy trực tiếp ra **PDF** chất lượng cao + mã QR liên kết bảo hành **QLBH**.
- **v1.0:** Bộ dựng tự động **KHC-WinPE ISO** (từ Windows ADK hợp pháp + driver NVMe/VMD/Wi-Fi + tự khởi chạy `khc-techkit.exe` trên USB Ventoy).

## Build cục bộ (Windows / Linux / macOS)
```bash
cargo test
cargo build --release
```
Hoặc tải trực tiếp file **`khc-techkit-windows-x64.exe`** do GitHub Actions tự build ở tab **Actions / Releases**.
