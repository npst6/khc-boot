# KHC TechKit (Pure Rust)

Bộ công cụ **Kiểm tra phần cứng, Stress Test, Test thiết bị ngoại vi, Xuất biên bản KHC & Cứu hộ máy tính** viết **thuần Rust (`egui / eframe`)** — biên dịch ra **1 file `.exe` duy nhất (~6–10 MB)**, **0 phụ thuộc** (không cần WebView2, không cần .NET), chạy mượt trên **cả Windows 10/11 LẪN môi trường WinPE cứu hộ**.

## Tính năng v0.6 (Đa nền tảng · Cài Win Online · LAN Boot)
1. **Đa nền tảng thuần Rust (Windows 10/11 · KHC-WinPE-Pro · Linux · macOS):**
   - 1 file chạy duy nhất (~3.5 MB), 0 phụ thuộc WebView2/.NET, tự nhận font tiếng Việt trên cả 3 hệ điều hành.
   - Quét phần cứng chuyên sâu theo từng hệ điều hành (Windows WMI/CIM, Linux `/sys/class/dmi` + `lspci`/`lsblk`, macOS `system_profiler`) và đo tốc độ ổ đĩa trực tiếp (`FILE_FLAG_NO_BUFFERING` / `O_DIRECT`).
2. **Cài Windows Online & Máy chủ Boot LAN (Thuần Rust):**
   - **KHC LAN HTTP Server (hỗ trợ `Range` tốc độ cao):** chia sẻ kho ISO / `install.esd` / `KHC-WinPE-Pro.iso` qua mạng nội bộ để nhiều máy khách tải cùng lúc.
   - **KHC PXE TFTP Boot Server (UDP 69):** hỗ trợ máy khách boot qua dây mạng LAN không cần cắm USB.
   - **Cài Windows Online từ KHC-WinPE-Pro:** tự quét ổ cứng, chia phân vùng chuẩn UEFI GPT (`EFI + MSR + Windows + Recovery`), tải ảnh từ HTTP/HTTPS hoặc LAN, bung hệ điều hành bằng DISM, nạp `bcdboot` và tự sinh `Unattend.xml` (bỏ qua MS Account, đặt múi giờ Việt Nam), kèm chế độ **Dry-Run an toàn**.
3. **Kiểm tra 1 chạm (KHC Quick Pass) & Bộ test phần cứng đầy đủ:** Stress CPU đa luồng + biểu đồ realtime, RAM 3 vòng KHC, đo SSD Sequential + Random 4K IOPS, Test Màn hình / Phím / Chuột (phát hiện double-click `< 80ms`) / Loa Stereo, Xuất Biên Bản KHC (HTML in PDF + JSON), Cứu hộ & Sao lưu nhanh, và kịch bản `winpe/build-winpe-usb.ps1` dựng `KHC-WinPE-Pro.iso`.

## Lộ trình phát triển
- **v0.1 (hiện tại):** 6 phân hệ lõi thuần Rust + GitHub Actions tự build `.exe` Windows x64.
- **v0.2:** Đọc SMART NVMe/SATA trực tiếp qua Windows IOCTL (nhiệt độ, TBW, % sức khỏe không cần gọi PowerShell), test âm thanh Trái/Phải native (Rust `cpal`), đo tần số quét chuột (Hz).
- **v0.3:** Nhúng **`Typst`** xuất Biên bản kiểm tra máy trực tiếp ra **PDF** chất lượng cao + mã QR liên kết bảo hành **QLBH**.
- **v1.0:** Bộ dựng tự động **KHC-WinPE-Pro ISO** (từ Windows ADK hợp pháp + driver NVMe/VMD/Wi-Fi + tự khởi chạy `khc-techkit.exe`).

## Build cục bộ (Windows / Linux / macOS)
```bash
cargo test
cargo build --release
```
Hoặc tải trực tiếp file **`khc-techkit-windows-x64.exe`** do GitHub Actions tự build ở tab **Actions / Releases**.
