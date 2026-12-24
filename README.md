# TechKit Pro

**Bộ công cụ Kỹ thuật Máy tính Mã nguồn mở (MIT License) viết 100% bằng Rust (`egui / eframe + GLSL`)** — 1 tệp duy nhất (~2.0 MB), 0 phụ thuộc, chạy trên **Windows 10/11, WinPE, Linux và macOS**.

<!-- AUTO:META:START -->
**Version:** `v1.7.0` Â· **Binary:** `2.05 MB` Â· **Tests:** `29` unit tests Â· **Modules:** `15` Rust modules
<!-- AUTO:META:END -->

---

## 1. Yêu cầu ổ cứng / USB & RAM

| Chế độ sử dụng | Ổ cứng / USB tối thiểu | Khuyên dùng | RAM |
|---|---|---|---|
| **Chạy app `khc-techkit` portable** | **20 MB** (1–2 GB nếu đo SSD) | 2 GB trống | 1 GB+ |
| **USB 2 GB cài Win dạo (WinPE Lite + tải Win bằng mạng khách)** | **USB 2 GB** (`-LiteMode`, ISO ~500 MB) | USB 4–8 GB | 2 GB+ |
| **USB cứu hộ `KHC-WinPE-Pro` đầy đủ** | **USB 8 GB** | USB 3.0 16 GB | 2 GB+ |
| **USB kỹ thuật Full (WinPE + ISO Win 10/11 + Linux + Office)** | **USB 32 GB** | **64–128 GB** (USB 3.2) | 4 GB+ |
| **Ổ đích máy khách khi `Cài Win Online`** | **64 GB** (UEFI GPT) | **SSD 128–256 GB+** | 4 GB+ |
| **Máy dựng ISO WinPE (Windows ADK)** | **15 GB trống** (10 GB `C:` + 5 GB tạm) | 20 GB trống | 4 GB+ |

---

## 2. Cài đặt & Sử dụng nhanh

### Windows 10 / 11 (64-bit)
- Tải `khc-techkit-vX.Y.Z-windows-x64.exe` ở mục **Releases** → nháy đúp chạy thẳng (tự xin quyền Admin).
- Nếu SmartScreen chặn lần đầu: `Unblock-File .\khc-techkit.exe` ([chi tiết ký số](docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md)).

### USB cứu hộ `KHC-WinPE` & Cài Win Online (cả USB 2 GB)
- Dựng bản **Lite (~500 MB cho USB 2 GB)**:
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\winpe\build-winpe-usb.ps1 -LiteMode
  ```
- Dựng bản **Pro đầy đủ**: bỏ `-LiteMode`.
- Trên máy khách: cắm USB → Boot Menu (`F12`/`F11`/`F8`/`Esc`) → chọn `KHC-WinPE` → dùng **Kiểm tra 1 chạm**, **Cứu hộ** hoặc **Cài Win Online** (tải file `.esd` bằng mạng khách trực tiếp vào ổ SSD máy khách, không tốn dung lượng USB).

### Linux (Ubuntu / Fedora / Live USB)
```bash
chmod +x ./khc-techkit-linux-x64
sudo ./khc-techkit-linux-x64
```

### macOS (Apple Silicon & Intel)
```bash
chmod +x ./khc-techkit-macos-arm64
xattr -d com.apple.quarantine ./khc-techkit-macos-arm64
./khc-techkit-macos-arm64
```

---

## 3. Quy trình 4 bước cho kỹ thuật viên
1. **`⚡ Kiểm tra 1 chạm`:** Quét phần cứng sâu + RAM 3 vòng + SSD thật + Stress CPU ngắn.
2. **Tab `MAIN · VGA · PSU · Tản`:** Quét lỗi Driver (`Code 43/28`), SMART SSD, Mạng LAN/Wi-Fi, chấm điểm CPU/RAM, bật **Tải Tổng Lực (PSU + VGA GLSL 100% TDP)** 5–10 phút theo dõi nhiệt/Watt.
3. **Tab `Màn · Phím · Chuột · Loa`:** Test 6 màu màn hình, sơ đồ 104 phím, soi mắt đọc chuột (Hz + double-click `< 80ms`), loa Trái/Phải.
4. **Tab `Xuất Biên bản KHC`:** Xuất phiếu bàn giao HTML (in PDF) + JSON tự chấm **ĐẠT / CẦN XỬ LÝ**.

---

## 4. Danh sách tính năng chi tiết
- **MAIN & Driver:** Mainboard, BIOS, Secure Boot, TPM 2.0, bản quyền Windows, USB Hub, Webcam/Audio, Pin laptop, BitLocker, bắt tự động thiết bị chấm than vàng (`Code 43 / 28 / 10`).
- **CPU & RAM:** Stress đa luồng + biểu đồ + hẹn giờ, chấm điểm CPU Đơn/Đa nhân, kiểm tra RAM 3 vòng KHC (`0xAA`/`0x55`/XOR) + đo băng thông RAM (GB/s).
- **VGA / GPU:** OpenGL GLSL 330 Fragment Shader (Raymarching 110 bước + ALU) kéo 95–100% TDP thật (tự fallback WinPE), đo FPS/Frame-time, đọc realtime Nhiệt °C / Công suất W / % Quạt / VRAM / Xung nhịp.
- **PSU & Tản nhiệt:** Nút kéo đồng thời CPU 100% + VGA GLSL 100% + RAM + cảnh báo quá nhiệt (`>= 80°C / 90°C`).
- **SSD / HDD:** Đo Direct Unbuffered I/O thật (Sequential + Random 4K IOPS) + đọc SMART (Nhiệt độ, % độ mòn, giờ chạy, lỗi).
- **Ngoại vi & Mạng:** Màn hình 6 màu, sơ đồ full 104 phím, Sensor Pad chuột + Hz + Double-Click `< 80ms`, loa Stereo 440Hz offline, test LAN/Wi-Fi (Link Speed, Ping, Jitter, mất gói).
- **Cài Win Online & LAN Boot:** Máy chủ HTTP `Range` + PXE TFTP (UDP 69) thuần Rust; cài Win tự động UEFI GPT + `DISM` + `bcdboot` + `Unattend.xml` (kèm Dry-Run an toàn); tải OS chính chủ; quản lý USB Boot; sao lưu dữ liệu khách.

---

## 5. Cấu trúc dự án & Tự biên dịch
<!-- AUTO:TREE:START -->
```text
khc-techkit/
|-- src/
|   |-- main.rs                  # Control Center UI (egui/eframe), VN fonts 3 OS, 104-key UI
|   \-- modules/
|       |-- disk_bench.rs        # Unbuffered Direct I/O SSD Bench (Sequential + Random 4K IOPS)
|       |-- downloader.rs        # Official OS & Cross-Platform KHC Downloader
|       |-- gpu_shader.rs        # GLSL 330 Hardware GPU Stress Engine (Raymarching + ALU)
|       |-- launcher.rs          # Dynamic KHC Tools\ Folder Scanner
|       |-- net_deploy.rs        # Online OS Deploy (GPT/DISM/Unattend) + HTTP & PXE TFTP Server
|       |-- peripherals.rs       # Screen 6-color, 104-key, Mouse Hz/Sensor Pad/Double-click, Audio
|       |-- platform.rs          # KHC TechKit module
|       |-- pro_diag.rs          # MAIN/Driver Code 43, SMART, CPU/RAM Bench, GPU Telemetry, Net
|       |-- report.rs            # KHC Inspection Report (HTML PDF + JSON) & Auto Pass/Fail
|       |-- rescue.rs            # Quick Customer Data Backup & Rescue Shortcuts
|       |-- stress.rs            # Multi-thread CPU Stress + 3-pass KHC RAM Test
|       |-- sysinfo_probe.rs     # Cross-Platform Hardware Probe (Windows / Linux / macOS)
|       |-- updater.rs           # Pure Rust Self-Updater (GitHub Releases API, 0 local hardcoded paths)
|       |-- usb_boot.rs          # USB Boot Scanner & Fast ISO Copy
|       \-- winpe_shell.rs       # WinPE Desktop Shell, Wi-Fi GUI, File Manager & Safe Customer Recovery
|-- scripts/update-readme.ps1    # Auto-sync version, tests & module tree into README.md
|-- scripts/setup-skills.ps1     # Auto-install Git hooks & AI Skills (Windows)
|-- winpe/build-winpe-usb.ps1    # Build KHC-WinPE-Pro / -LiteMode ISO from Microsoft ADK
|-- docs/                        # Official Windows Signing & SmartScreen guide
\-- .github/workflows/           # Multi-OS build & auto-README workflows
```
<!-- AUTO:TREE:END -->

```bash
cargo test && cargo build --release
```
Giấy phép: **[MIT License](LICENSE)** · Kho mã nguồn: https://github.com/npst6/techkit-pro
