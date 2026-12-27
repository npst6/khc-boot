# KHC Boot

**Bộ công cụ Kỹ thuật Máy tính Mã nguồn mở (MIT License) viết 100% bằng Rust (`egui / eframe + GLSL`)** — 1 tệp duy nhất (~2.0 MB), 0 phụ thuộc, giao diện chuẩn Apple macOS Sequoia, chạy trên **Windows 10/11, WinPE, Linux và macOS (Apple Silicon & Intel)**.

<!-- AUTO:META:START -->
**Version:** `v3.5.1` · **Binary:** `~2.0 MB` · **Tests:** `113` unit tests · **Modules:** `19` Rust modules
<!-- AUTO:META:END -->

> 📖 **[Đọc Hướng Dẫn Sử Dụng Đầy Đủ (Tiếng Việt — Dễ hiểu cho cả người mới)](docs/HUONG-DAN-SU-DUNG.md)**

---

## 1. Yêu cầu ổ cứng / USB & RAM

| Chế độ sử dụng | Ổ cứng / USB tối thiểu | Khuyên dùng | RAM |
|---|---|---|---|
| **Chạy app `khc-boot` portable** | **20 MB** (1–2 GB nếu đo SSD) | 2 GB trống | 1 GB+ |
| **USB 2 GB cài Win dạo (WinPE Lite + tải Win bằng mạng khách)** | **USB 2 GB** (`-LiteMode`, ISO ~500 MB) | USB 4–8 GB | 2 GB+ |
| **USB cứu hộ `WinPE-Pro` đầy đủ** | **USB 8 GB** | USB 3.0 16 GB | 2 GB+ |
| **USB kỹ thuật Full (WinPE + ISO Win 10/11 + Linux + Office)** | **USB 32 GB** | **64–128 GB** (USB 3.2) | 4 GB+ |
| **Ổ đích máy khách khi `Cài Win Online`** | **64 GB** (UEFI GPT) | **SSD 128–256 GB+** | 4 GB+ |
| **Máy dựng ISO WinPE (Windows ADK)** | **15 GB trống** (10 GB `C:` + 5 GB tạm) | 20 GB trống | 4 GB+ |

---

## 2. Cài đặt & Sử dụng nhanh

### Windows 10 / 11 (64-bit)
- Tải `khc-boot-windows-x64.exe` ở mục **Releases** → nháy đúp chạy thẳng (tự xin quyền Admin + hỗ trợ PerMonitorV2 DPI 4K).
- Nếu SmartScreen chặn lần đầu: `Unblock-File .\khc-boot-windows-x64.exe` ([chi tiết ký số](docs/WINDOWS-SIGNING-AND-SMARTSCREEN.md)).

### USB cứu hộ WinPE & Cài Windows Tự Động 1 Nút Bấm (Rút USB vẫn dùng bình thường!)
- **Cách 1 — Zero-ADK 1 chạm ngay trong app (Khuyên dùng, KHÔNG cần tải Windows ADK 10 GB):**
  - Chạy `khc-boot-windows-x64.exe` bằng quyền Admin → tab **USB Boot** → khung **★ Dựng WinPE 1 Chạm (Zero-ADK)** → bấm **Dựng WinPE Zero-ADK & Tạo USB ngay** (~2 phút).
- **Cách 2 — Dựng ISO bằng Windows ADK (cho kỹ thuật viên):**
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\winpe\build-winpe-usb.ps1 -LiteMode   # ~500 MB cho USB 2 GB
  powershell -ExecutionPolicy Bypass -File .\winpe\build-winpe-usb.ps1             # Bản Pro đầy đủ
  ```
- **Trên máy cần cài / cứu hộ:** Cắm USB → Boot Menu (`F12`/`F11`/`F9`/`F8`/`Esc`) → chọn USB KHC Boot.
  - **Rút USB vẫn chạy 100%:** Toàn bộ WinPE + `khc-boot.exe` nạp thẳng vào RAM `X:\` (Linux Live chọn mục **`toram`**) → có thể rút USB sang cắm máy khác ngay!
  - **Cài Windows 1 Nút Bấm (Zero-Touch):** Vào tab **Cài Win Online** → khung **⚡ 0. CÀI WINDOWS TỰ ĐỘNG 1 NÚT BẤM** → tự chọn SSD nội bộ, tự tìm ISO (hoặc tự tải Windows 11 ESD chính chủ Microsoft), tự gom Driver cũ, tắt BitLocker 24H2+, bỏ qua OOBE → vào thẳng màn hình Desktop mới!

### Linux (Ubuntu / Fedora / Live USB)
```bash
chmod +x ./khc-boot-linux-x64
sudo ./khc-boot-linux-x64
```

### macOS (Apple Silicon & Intel)
```bash
chmod +x ./khc-boot-macos-arm64   # hoặc khc-boot-macos-x64 cho Mac Intel
xattr -d com.apple.quarantine ./khc-boot-macos-arm64
./khc-boot-macos-arm64
```

---

## 3. Quy trình 4 bước cho kỹ thuật viên
1. **`⚡ Kiểm tra 1 chạm`:** Quét phần cứng sâu + MAIN/Driver + SMART + Mạng + RAM 3 vòng + SSD thật + Stress CPU ngắn.
2. **Tab `MAIN · VGA · PSU · Tản`:** Quét lỗi Driver (`Code 43/28`), SMART SSD, Mạng LAN/Wi-Fi, chấm điểm CPU/RAM, bật **Tải Tổng Lực (PSU + VGA GLSL 100% TDP)** 5–10 phút theo dõi nhiệt/Watt.
3. **Tab `Màn · Phím · Chuột · Loa`:** Test 6 màu màn hình, sơ đồ 104 phím, soi mắt đọc chuột (Hz + double-click `< 80ms`), loa Trái/Phải (chạy cả trong WinPE Lite).
4. **Tab `Xuất Biên bản`:** Xuất phiếu bàn giao HTML (in PDF) + JSON tự chấm **ĐẠT / CẦN XỬ LÝ**.

---

## 4. Danh sách tính năng chi tiết
- **MAIN & Driver:** Mainboard, BIOS, Secure Boot, TPM 2.0, bản quyền Windows, USB Hub, Webcam/Audio, Pin laptop, BitLocker, bắt tự động thiết bị chấm than vàng (`Code 43 / 28 / 10`).
- **CPU & RAM:** Stress đa luồng + biểu đồ + hẹn giờ, chấm điểm CPU Đơn/Đa nhân, kiểm tra RAM 3 vòng (`0xAA`/`0x55`/XOR, khóa trang vật lý `VirtualLock`/`mlock`) + đo băng thông RAM (GB/s, chống OOM).
- **VGA / GPU:** OpenGL GLSL 330 Fragment Shader (Raymarching 140 bước + ALU + VRAM texture cấp phát từng phần chống giật UI), đo FPS/Frame-time, đọc telemetry GPU (NVIDIA `nvidia-smi` + Linux AMD/Intel DRM).
- **PSU & Tản nhiệt:** Nút kéo đồng thời CPU 100% + VGA GLSL 100% + RAM + cảnh báo quá nhiệt (`>= 80°C / 90°C`).
- **SSD / HDD:** Đo Direct Unbuffered I/O thật trên Windows/Linux (x64+ARM64)/macOS (`F_NOCACHE`) gồm Sequential + Multi-Thread Random 4K QD8 + đọc SMART.
- **Ngoại vi & Mạng:** Màn hình 6 màu, sơ đồ 104 phím, Sensor Pad chuột + Hz + Double-Click `< 80ms`, loa Stereo 440Hz (Win32 `PlaySoundW` / `afplay` / `paplay`), test LAN/Wi-Fi đa nền tảng.
- **Cài Win Online & LAN Boot:** Máy chủ HTTP `Range` + PXE TFTP (RFC 2348 `blksize`/`tsize`) thuần Rust; cài Win tự động UEFI GPT + `DISM` + `bcdboot` + `Unattend.xml` (khóa bảo vệ ổ Boot/USB theo dữ liệu trực tiếp); tải OS chính chủ; quản lý USB Boot đa nền tảng; cứu hộ & tự cập nhật xác minh SHA-256.

---

## 5. Cấu trúc dự án & Tự biên dịch
<!-- AUTO:TREE:START -->
```text
khc-boot/
|-- src/
|   |-- main.rs                  # App shell, Apple macOS Sequoia sidebar & event loop
|   |-- ui/                      # Modular Apple UI (theme, tabs_core, tabs_diag, tabs_deploy)
|   \-- modules/
|       |-- crypto_vault.rs      # KHC Boot module
|       |-- disk_bench.rs        # Unbuffered Direct I/O SSD Bench (Sequential + Multi-Thread 4K QD8)
|       |-- disk_forensics/      # Surface Bad-Block Heatmap, Deleted File Carver (6 formats) & SHA-256 Disk Imaging
|       |-- downloader.rs        # Official OS & Cross-Platform KHC Boot Downloader
|       |-- gpu_shader.rs        # GLSL 330 Hardware GPU Stress Engine (Raymarching + Incremental VRAM)
|       |-- launcher.rs          # Cross-Platform Tools/ Folder Scanner (.exe / .app / .sh / exec)
|       |-- net_deploy/          # Online OS Deploy (GPT/DISM/Unattend) + HTTP Range & PXE TFTP RFC 2348
|       |-- offline_win/         # BitLocker 48-Digit Unlock, BCD Backup/Restore, WIM Partition Backup & Driver Harvester
|       |-- partition_pro/       # Visual Disk Utility Map, Non-Destructive NTFS Resize & 1-Click Windows OS Migration
|       |-- peripherals.rs       # Screen 6-color, 104-key, Mouse Hz/Sensor Pad/Double-click, Audio
|       |-- platform.rs          # Cross-Platform OS Layer (ShellExecuteW, PlaySoundW, silent_cmd, power)
|       |-- pro_diag/            # MAIN/Driver Code 43, SMART, CPU/RAM Bench, Multi-GPU Telemetry, Net
|       |-- report.rs            # Hardware Inspection Report (HTML PDF + JSON) & Auto Pass/Fail
|       |-- rescue.rs            # Customer Data Backup, Locale-Safe Key/Wi-Fi, Offline DISM/SFC, MBR2GPT
|       |-- stress.rs            # Multi-thread CPU Stress + Physical-Locked (VirtualLock/mlock) RAM Test
|       |-- sysinfo_probe.rs     # Cross-Platform Hardware Probe (Windows / Linux / macOS)
|       |-- updater.rs           # Pure Rust Self-Updater (GitHub Releases API + Pure-Rust SHA-256 Verify)
|       |-- usb_boot/            # Cross-Platform USB Boot Scanner (Win/Linux/macOS) & Fast ISO Copy
|       \-- winpe_shell/         # WinPE Desktop Shell, Multi-OS Wi-Fi GUI, Async File Manager & Recovery
|-- scripts/update-readme.ps1    # Auto-sync version, tests & module tree into README.md
|-- scripts/setup-skills.ps1     # Auto-install Git hooks & AI Skills (Windows)
|-- winpe/build-winpe-usb.ps1    # Build KHC Boot-WinPE-Pro / -LiteMode ISO from Microsoft ADK
|-- docs/                        # Official Windows Signing & SmartScreen guide
\-- .github/workflows/           # Multi-OS build (Win/Linux/macOS ARM+x64) & README sync
```
<!-- AUTO:TREE:END -->

```bash
cargo test && cargo build --release
```
---

## 6. Code Signing Policy & Privacy

- **Code Signing:** Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).
- **Build & Approval Process:** Official Windows release binaries are built exclusively from tagged commits (`v*`) on `main` via GitHub Actions ([release-multi-os.yml](.github/workflows/release-multi-os.yml)) with `--locked` dependencies, zero Clippy warnings, and 100% passing test suite. Only the project maintainer (`@npst6`) holds commit and signing approval permissions.
- **Privacy Policy:** **KHC Boot** runs 100% locally with **zero telemetry, zero analytics, and zero background data collection**. Network requests occur only when explicitly triggered by the technician (e.g., checking GitHub Releases for updates or downloading official OS images).
- **Security & Integrity:** Every release ships with `SHA256SUMS.txt` verified fail-closed by the built-in updater ([docs/SIGNING-GUIDE.md](docs/SIGNING-GUIDE.md)).

Giấy phép: **[MIT License](LICENSE)** · Kho mã nguồn: https://github.com/npst6/khc-boot
