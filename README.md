# KHC TechKit

**Bộ công cụ Kỹ thuật Máy tính Toàn diện (All-in-One) viết 100% bằng Rust (`egui / eframe + OpenGL GLSL`)** — biên dịch ra **1 tệp duy nhất (~3.6 MB)**, **0 phụ thuộc** (không cần WebView2, không cần .NET), tự động xin quyền Administrator ở bản phát hành, chạy mượt trên **Windows 10/11, KHC-WinPE-Pro, Linux và macOS**.

<!-- AUTO:META:START -->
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
<!-- AUTO:TREE:END -->

---

## Yêu cầu dung lượng ổ cứng / USB & cấu hình tối thiểu

| Mục đích sử dụng | Ổ cứng / USB tối thiểu | Khuyên dùng | RAM tối thiểu |
|---|---|---|---|
| **Chỉ chạy `khc-techkit` portable (Test & Biên bản)** | **20 MB trống** (1–2 GB nếu đo tốc độ SSD 512 MB–1 GB) | 2 GB trống | 1 GB (khuyên 4 GB+) |
| **USB cứu hộ `KHC-WinPE-Pro.iso`** | **USB 8 GB** | USB 3.0 từ **16 GB** | 2 GB (máy khách boot WinPE) |
| **USB kỹ thuật Full (WinPE + ISO Win 10/11 + Linux + Office)** | **USB 32 GB** | **64 GB – 128 GB** (USB 3.2 / SSD di động) | 4 GB |
| **Máy chạy script dựng `KHC-WinPE-Pro.iso` (ADK)** | **15 GB trống** (10 GB ổ `C:` cài ADK + 5 GB thư mục tạm) | 20 GB trống | 4 GB |
| **Ổ đích trên máy khách khi `Cài Windows Online`** | **64 GB** (chuẩn UEFI GPT) | **SSD 128 GB – 256 GB+** | 4 GB (Win 11) |
| **Tự biên dịch từ mã nguồn Rust (`cargo build`)** | **4 GB trống** (Rust toolchain + `target/`) | 8 GB trống | 4 GB |

---

## Hướng dẫn Cài đặt & Sử dụng theo từng Hệ điều hành

### 1. Windows 10 / 11 (64-bit) — Chạy trực tiếp, không cần cài đặt
1. Tải tệp `khc-techkit-vX.Y.Z-windows-x64.exe` ở mục **Releases** (hoặc chép thẳng từ USB kỹ thuật).
2. Nháy đúp để mở — bản phát hành sẽ tự yêu cầu quyền **Administrator (UAC)** để đọc đầy đủ Mainboard, Driver lỗi (`Code 43`), SMART SSD và đo tốc độ ổ đĩa thật.
3. Nếu tải từ trình duyệt và Windows hiện cảnh báo SmartScreen lần đầu, mở PowerShell tại thư mục chứa file rồi chạy:
   ```powershell
   Unblock-File .\khc-techkit.exe
   ```
   *(Chi tiết xử lý SmartScreen & ký số doanh nghiệp xem tại [docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md](docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md)).*

### 2. Môi trường cứu hộ `KHC-WinPE-Pro` (Khi máy hỏng Windows / máy mới chưa có OS)
1. **Tạo file ISO cứu hộ** (chạy 1 lần bằng PowerShell **Run as Administrator** trên máy kỹ thuật):
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\winpe\build-winpe-usb.ps1
   ```
   Script sẽ tự cài Windows ADK chính chủ, nhúng sẵn font tiếng Việt + `khc-techkit.exe` và chép file `KHC-WinPE-Pro.iso` vào USB Boot (`H:\`).
2. **Sử dụng trên máy khách:** Cắm USB → bật máy nhấn phím Boot Menu (`F12` / `F11` / `F8` / `Esc`) → chọn boot **`KHC-WinPE-Pro`** → `KHC TechKit` tự mở sẵn toàn màn hình để test phần cứng, sao lưu dữ liệu khách hoặc bấm tab **`Cài Win Online & LAN`** để cài Windows mới qua mạng.

### 3. Linux (Ubuntu / Fedora / Debian / Linux Live USB)
1. Tải bản `khc-techkit-linux-x64` từ **Releases** (hoặc tự build bằng `cargo build --release`).
2. Cấp quyền thực thi và chạy (dùng `sudo` để đọc đầy đủ DMI/nhiệt độ và đo ổ đĩa `O_DIRECT`):
   ```bash
   chmod +x ./khc-techkit-linux-x64
   sudo ./khc-techkit-linux-x64
   ```
   *(Nếu tự build trên Ubuntu/Debian, cài trước thư viện giao diện: `sudo apt install libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev`).*

### 4. macOS (Apple Silicon M1–M4 & Intel)
1. Tải bản `khc-techkit-macos-arm64` từ **Releases** (hoặc tự build bằng `cargo build --release`).
2. Cấp quyền thực thi, gỡ khóa Gatekeeper cho tệp tải về rồi chạy:
   ```bash
   chmod +x ./khc-techkit-macos-arm64
   xattr -d com.apple.quarantine ./khc-techkit-macos-arm64
   ./khc-techkit-macos-arm64
   ```

---

## Quy trình 4 bước cho kỹ thuật viên khi kiểm tra máy khách
1. **Bấm `⚡ Kiểm tra 1 chạm` (cột trái):** Tự động quét phần cứng sâu + Test RAM 3 vòng + Đo tốc độ SSD thật + Stress CPU ngắn hạn.
2. **Mở tab `MAIN · VGA · PSU · Tản`:**
   - Bấm **`Quét MAIN & Lỗi Driver`** để bắt ngay lỗi chấm than vàng (`Code 43 / 28`), kiểm tra TPM, Secure Boot, USB, Camera/Mic.
   - Bấm **`Quét SMART SSD/HDD`** để xem nhiệt độ & % độ mòn SSD, và **`Kiểm tra Mạng LAN/Wi-Fi`**.
   - Bấm **`Chấm điểm CPU & RAM`** (~2 giây) và **`Bật Tải Tổng Lực (PSU + Tản nhiệt)`** 5–10 phút để ép nguồn PSU + VGA GLSL 100% TDP, theo dõi nhiệt độ & công suất Watt.
3. **Mở tab `Màn · Phím · Chuột · Loa`:** Test 6 màu màn hình, bấm qua sơ đồ 104 phím, rê chuột trong khung soi mắt đọc (đo Hz + phát hiện double-click `< 80ms`) và test loa Trái/Phải.
4. **Mở tab `Xuất Biên bản KHC`:** Điền tên khách, kỹ thuật viên, Serial máy → bấm **Xuất Biên Bản (HTML in PDF + JSON)** để in phiếu bàn giao có kết luận **ĐẠT / CẦN XỬ LÝ** tự động.

---

## Tự biên dịch & Kiểm thử (Windows / Linux / macOS)
```bash
cargo test
cargo build --release
```
Tệp thực thi sau biên dịch nằm tại `target/release/khc-techkit.exe` (Windows) hoặc `target/release/khc-techkit` (Linux/macOS).

Xem thêm hướng dẫn xử lý cảnh báo SmartScreen chính thống tại [docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md](docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md).
