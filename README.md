# KHC TechKit

**Bộ công cụ Kỹ thuật Máy tính Toàn diện (All-in-One) viết 100% bằng Rust (`egui / eframe + OpenGL GLSL`)** — biên dịch ra **1 tệp duy nhất (~3.6 MB)**, **0 phụ thuộc** (không cần WebView2, không cần .NET), tự động xin quyền Administrator ở bản phát hành, chạy mượt trên **Windows 10/11, KHC-WinPE-Pro, Linux và macOS**.

<!-- AUTO:META:START -->
**Phiên bản hiện tại:** `v0.8.0` · **Kích thước build:** `3.66 MB` · **Unit tests:** `20` bài test tự động · **Modules:** `12` phân hệ Rust
<!-- AUTO:META:END -->

---

## Tính năng nổi bật (`v0.8.0`)

### 1. Phòng Lab Phần Cứng Chuyên Sâu (MAIN · CPU · VGA · RAM · SSD · PSU · Tản · Mạng)
- **Test Nguồn (PSU) & Tản nhiệt Tổng Lực:** 1 nút kéo đồng thời **CPU 100% + VGA GLSL 100% TDP + RAM** để ép nguồn PSU ăn dòng tối đa và kiểm tra khả năng giải nhiệt, theo dõi nhiệt độ hiện tại / đỉnh °C và cảnh báo nóng (`>= 80°C / 90°C`).
- **Test VGA / GPU bằng GLSL Hardware Shader:** chạy trực tiếp OpenGL GLSL 330 Fragment Shader (Raymarching Mandelbulb 110 bước + ALU) trên nhân GPU để đẩy tải VGA rời lên **95–100% TDP thật**, đo **FPS / Frame-time (ms)**, đọc realtime **Nhiệt độ GPU, Công suất (W / TDP), % Quạt, VRAM, Xung nhịp** và tự động chuyển chế độ đồ họa cơ bản khi chạy trên WinPE tối giản.
- **CPU & RAM:** Stress CPU đa luồng realtime + biểu đồ tải + hẹn giờ tự dừng; **Chấm điểm CPU Đơn nhân / Đa nhân**; **Kiểm tra RAM 3 vòng KHC** (`0xAA` / `0x55` / XOR) + **đo băng thông RAM (GB/s)**.
- **SSD / HDD:** Đo tốc độ thật bằng **Direct Unbuffered I/O** (`FILE_FLAG_NO_BUFFERING` / `O_DIRECT`, không ảo RAM Cache) gồm **Sequential Read/Write (MB/s)** và **Random 4K Read/Write (IOPS)** + **Quét SMART chuyên sâu** (Nhiệt độ °C, % độ mòn, giờ chạy, lỗi đọc/ghi).
- **MAIN · Driver · Kết nối:** Quét Mainboard, BIOS, Secure Boot, TPM 2.0, trạng thái bản quyền Windows, số cổng USB Hub, Webcam/Audio, Pin laptop (% chai), cảnh báo BitLocker và **tự động phát hiện mọi thiết bị lỗi Driver chấm than vàng (`Code 43 / 28 / 10`)**.
- **Test Mạng LAN / Wi-Fi:** Đọc tốc độ kết nối card mạng (`Link Speed`), đo **Ping, Jitter và tỷ lệ mất gói**.

### 2. Kiểm tra Ngoại vi (Màn hình · Phím 104 · Chuột · Loa)
- **Màn hình:** Test toàn màn hình 6 màu (Đỏ / Xanh lá / Xanh dương / Trắng / Đen / Xám) soi điểm chết, ám màu và hở sáng.
- **Bàn phím full 104 phím:** Sơ đồ bàn phím trực quan (`Esc`, `F1–F12`, khối chính, điều hướng, `Numpad`) tự tô xanh từng phím đã bấm.
- **Chuột:** Khung vẽ soi đứt nét mắt đọc (**Sensor Pad**), đo **Polling Rate (Hz)** realtime & đỉnh, đếm Trái/Phải/Giữa/Cuộn và **tự bắt lỗi Double-Click `< 80ms`**.
- **Loa:** Phát âm chuẩn 440Hz tách kênh **Trái / Phải / Stereo** 100% offline.

### 3. Kiểm tra 1 Chạm (KHC Quick Pass) & Xuất Biên Bản KHC
- **1 bấm tự động chạy liên hoàn:** Quét phần cứng sâu + Test RAM 3 vòng + Đo tốc độ SSD + Stress CPU ngắn hạn, tự mở thẳng tab **Xuất Biên bản KHC**.
- **Biên bản bàn giao khách (HTML in A4/PDF + JSON):** Đồng bộ đầy đủ cấu hình, điểm CPU/RAM, VGA FPS/Nhiệt/Watt, SSD SMART, tốc độ ổ đĩa, Phím/Chuột, Mạng và **tự động kết luận `ĐẠT TIÊU CHUẨN KHC` hoặc `CẦN XỬ LÝ / CÓ LỖI`** nếu phát hiện lỗi RAM, Double-Click, lỗi Driver (`Code 43/28`) hay quá nhiệt (`>= 90°C`).

### 4. Cài Windows Online · Máy chủ Boot LAN · USB Boot & KHC-WinPE-Pro
- **Máy chủ KHC LAN HTTP (hỗ trợ `Range`):** 1 nút bật để phát kho ISO / `install.esd` / `KHC-WinPE-Pro.iso` qua mạng nội bộ cho nhiều máy khách tải tốc độ cao.
- **Máy chủ KHC PXE TFTP (UDP 69):** Hỗ trợ máy khách boot qua dây mạng LAN không cần cắm USB.
- **Cài Windows Online (chạy trong `KHC-WinPE-Pro`):** Quét ổ đĩa vật lý, chia phân vùng chuẩn **UEFI GPT** (`EFI + MSR + Windows + Recovery`), tải ảnh từ HTTP/HTTPS hoặc LAN, bung hệ điều hành bằng `DISM`, nạp `bcdboot`, tự tạo `Unattend.xml` (bỏ qua đăng nhập Microsoft Account, đặt múi giờ Việt Nam), có sẵn **Dry-Run an toàn** và khóa xác nhận xóa ổ.
- **Tải Hệ điều hành chính chủ & Quản lý USB Boot:** Tải trực tiếp Windows 10/11, Office ODT, Ubuntu, Fedora và kiểm tra/chép ISO vào USB Boot.
- **Dựng `KHC-WinPE-Pro.iso` sạch từ Microsoft Windows ADK:**
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\winpe\build-winpe-usb.ps1
  ```
- **Cứu hộ & Sao lưu nhanh:** Sao lưu `Desktop / Documents / Downloads` sang USB/ổ ngoài trước khi cài lại máy + lối tắt mở nhanh công cụ quản trị Windows.

---

## Cấu trúc dự án
<!-- AUTO:TREE:START -->
```text
khc-techkit/
├── src/
│   ├── main.rs                    # Giao diện Control Center (egui/eframe), font VN 3 OS, 104-key UI
│   └── modules/
│       ├── disk_bench.rs        # Đo SSD Unbuffered Direct I/O (Sequential + Random 4K IOPS)
│       ├── downloader.rs        # Tải Hệ điều hành chính chủ & bản đa nền tảng KHC
│       ├── gpu_shader.rs        # GLSL 330 Hardware GPU Stress Engine (Raymarching + ALU)
│       ├── launcher.rs          # Quét tự động thư mục Tools\ mở rộng của KHC
│       ├── net_deploy.rs        # Cài Win Online (GPT/DISM/Unattend) + HTTP & PXE TFTP Server
│       ├── peripherals.rs       # Màn hình, Phím, Chuột (Hz + Sensor Pad + Double-click), Loa
│       ├── pro_diag.rs          # MAIN/Driver Code 43, SMART, CPU/RAM Bench, GPU Telemetry, Net
│       ├── report.rs            # Xuất Biên bản KHC (HTML in PDF + JSON) & tự chấm ĐẠT/LỖI
│       ├── rescue.rs            # Sao lưu dữ liệu khách & lối tắt cứu hộ
│       ├── stress.rs            # Stress CPU đa luồng + Kiểm tra RAM 3 vòng KHC
│       ├── sysinfo_probe.rs     # Quét phần cứng đa nền tảng (Windows / Linux / macOS)
│       └── usb_boot.rs          # Quét USB Boot & chép ISO tốc độ cao
├── scripts/update-readme.ps1      # Tự động đồng bộ phiên bản, số test & cây module vào README.md
├── winpe/build-winpe-usb.ps1      # Kịch bản dựng KHC-WinPE-Pro.iso từ Microsoft ADK
├── docs/                          # Hướng dẫn ký số & SmartScreen chính thống
└── .github/workflows/             # Quy trình build đa nền tảng & tự cập nhật README
```
<!-- AUTO:TREE:END -->

---

## Tự biên dịch & Kiểm thử (Windows / Linux / macOS)
```bash
cargo test
cargo build --release
```
Tệp thực thi sau biên dịch nằm tại `target/release/khc-techkit.exe` (Windows) hoặc `target/release/khc-techkit` (Linux/macOS).

Xem thêm hướng dẫn xử lý cảnh báo SmartScreen chính thống tại [docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md](docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md).
