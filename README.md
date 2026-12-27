# KHC Boot

**Bộ công cụ Cứu hộ Máy tính, Cài Windows 1 Nút Bấm & Chẩn đoán Phần cứng 100% thuần Rust (MIT License)** — 1 tệp thực thi duy nhất **`< 2.50 MB`**, chỉ **2 dependency trực tiếp** (`eframe` + `sysinfo`), giao diện **Apple Liquid Glass (macOS Tahoe)**, chạy mượt trên **Windows 10/11, WinPE, Linux và macOS (Apple Silicon & Intel)**.

<!-- AUTO:META:START -->
**Version:** `v3.5.1` · **Binary:** `2.72 MB` · **Tests:** `120` unit tests · **Modules:** `19` Rust modules
<!-- AUTO:META:END -->

> 🌐 **Website giới thiệu & hướng dẫn trực quan:** https://npst6.github.io/khc-boot/  
> 📖 **Hướng dẫn sử dụng đầy đủ (Tiếng Việt):** [docs/HUONG-DAN-SU-DUNG.md](docs/HUONG-DAN-SU-DUNG.md) · ⬇ **Tải bản phát hành mới nhất:** [GitHub Releases](https://github.com/npst6/khc-boot/releases/latest)

<p align="center">
  <img src="website/assets/khc-liquid-glass-ui.png" alt="KHC Boot v3.5.1 — Apple Liquid Glass UI" width="100%" />
</p>

---

## Điểm nổi bật của KHC Boot

| Nhóm tính năng | Khả năng thực chiến |
| :--- | :--- |
| **Giao diện Apple Liquid Glass** | Nền Aurora GPU Mesh mượt (Tối OLED & Sáng Apple Light), thẻ kính mờ bán trong suốt viền phản quang `1 px`, Segmented Sub-Tabs đồng bộ mọi tab dài, đồng bộ thanh tiêu đề Windows 11 (DWM), `4x MSAA`, `Ctrl+K` / `⌘K` Spotlight, nút **↑ Nâng quyền Admin/Root 1 chạm** (Win/macOS/Linux), kéo-thả native. |
| **Cài Windows 1 Nút & 0-USB** | **Zero-Touch 1 nút** (tự chọn SSD, check ISO, Bypass TPM/RAM/SB, tắt BitLocker 24H2+, bỏ OOBE vào thẳng Desktop — đã kiểm chứng thật QEMU UEFI Win11 25H2 Pro) + **Direct-ISO 0 cần USB/WinPE** (`setupprep /product server` sửa lỗi giữ dữ liệu hoặc cài sạch). |
| **KHC WinTune Pro & SlimISO** | **WinTune Pro (100% Offline):** 3 preset (Standard / Laptop / Gaming) + **Hoàn tác mặc định Microsoft** (System Restore Point). **SlimISO (0 cần ADK):** cắt bloat trong `install.wim` → nén nhanh **LZX (~5p)** hoặc siêu gọn **LZMS (~35p)**, **giữ nguyên 100% Windows Update**. |
| **KHC-Toolbox (1 Thư Mục) & Cài App 1 Chạm** | Gom gọn vào 1 thư mục `KHC-Toolbox\{Portable, Installers, Drivers, ISO}`: **tick chọn & tự tải mới nhất + cài im lặng** (`winget` / `brew` / `apt`·`dnf`·`pacman`), **tải Offline vào `Installers\`**, cài hàng loạt `.msi`/`.msix`/`.exe` & **cập nhật mọi app 1 chạm**. |
| **Bộ Công Cụ Thuần Rust (0 Dependency)** | **Quét dung lượng NTFS `$MFT` siêu tốc kiểu WizTree** (fallback `dust`), **Tìm file trùng 3 tầng SHA-256 kiểu `czkawka`**, **Biểu đồ Ping thời gian thực kiểu `gping`**, và **KHC Crypto Vault `.khcenc`** chuẩn ChaCha20-Poly1305 AEAD (RFC 8439) + PBKDF2-SHA256. |
| **Cứu Dữ Liệu & Sao Ảnh `.khcimg`** | Quét Bad Sector heatmap, NTFS `$MFT` 2-pass, RAW Carver 26 định dạng, sao ảnh nén LZ4 `.khcimg` (duyệt & trích xuất file lẻ 0 driver + SHA-256), **RAID-5 XOR Parity** (chết 1 đĩa), **cứu ổ chết cơ 2-Pass + `.mapfile`**, đọc **macOS APFS/HFS+** & **Linux ext4** ngay trong WinPE. |
| **WinPE Pro / Zero-ADK & 314+ Driver** | Nạp 100% vào RAM `X:\` (**rút USB vẫn chạy bình thường**), 314+ driver ký số Microsoft WHQL (Dell/HP/Intel VMD Gen 8–15/AMD/Wi-Fi 6E-7), dọn `WinSxS` `/ResetBase` không mất tính năng, tự cập nhật khi mở app hoặc cắm USB, tự dọn rác tạm đa nền tảng. |
| **Chẩn Đoán Phần Cứng & Biên Bản** | Stress CPU đa luồng, Quét RAM 3 vòng khóa trang vật lý, Stress GPU OpenGL 3.3 GLSL 60 FPS, đo SSD Unbuffered thật (Seq + 4K QD8), đọc SMART NVMe/SATA, test Màn/Phím/Chuột/Loa → xuất biên bản bàn giao HTML (in PDF) & JSON. |

<p align="center">
  <img src="website/assets/win11-25h2-auto-desktop.png" alt="Kiểm chứng cài thật Windows 11 25H2 Pro tự động vào thẳng Desktop" width="85%" />
  <br />
  <sub><em>Kiểm chứng thực tế: KHC Boot tự động cài Windows 11 25H2 Pro trên QEMU UEFI không TPM → bỏ qua OOBE, tự đăng nhập thẳng màn hình Desktop (0 lỗi).</em></sub>
</p>

---

## Cài đặt & Chạy nhanh

### Windows 10 / 11 (64-bit) & WinPE
- Tải `khc-boot-windows-x64.exe` tại [Releases](https://github.com/npst6/khc-boot/releases/latest) → nháy đúp chạy thẳng (0 cần cài đặt, 0 cần .NET/WebView2).
- Tạo USB Boot 1 chạm (Zero-ADK) ngay trong tab **Tạo USB Boot**, hoặc tự dựng ISO bằng Microsoft ADK:
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\winpe\build-winpe-usb.ps1 -LiteMode   # Bản gọn cho USB 2 GB
  powershell -ExecutionPolicy Bypass -File .\winpe\build-winpe-usb.ps1             # Bản Pro đầy đủ + /ResetBase
  ```

### Linux (Ubuntu / Fedora / Live USB)
```bash
chmod +x ./khc-boot-linux-x64 && sudo ./khc-boot-linux-x64
```

### macOS (Apple Silicon & Intel)
```bash
chmod +x ./khc-boot-macos-arm64
xattr -d com.apple.quarantine ./khc-boot-macos-arm64
./khc-boot-macos-arm64
```

---

## Cấu trúc dự án & Tự biên dịch

<!-- AUTO:TREE:START -->
```text
khc-boot/
|-- src/
|   |-- main.rs                  # App shell, Apple macOS Sequoia sidebar & event loop
|   |-- ui/                      # Modular Apple UI (theme, tabs_core, tabs_diag, tabs_deploy)
|   \-- modules/
|       |-- crypto_vault.rs      # Pure-Rust ChaCha20-Poly1305 AEAD (RFC 8439) + PBKDF2-SHA256 .khcenc File Vault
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
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test -- --test-threads=1 && cargo build --release
```

---

## Code Signing Policy & Privacy

- **Code Signing:** Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).
- **Build & Approval Process:** Official Windows release binaries are built exclusively from tagged commits (`v*`) on `main` via GitHub Actions ([release-multi-os.yml](.github/workflows/release-multi-os.yml)) with `--locked` dependencies, zero Clippy warnings, and 100% passing test suite. Only the project maintainer (`@npst6`) holds commit and signing approval permissions.
- **Privacy Policy:** **KHC Boot** runs 100% locally with **zero telemetry, zero analytics, and zero background data collection**. Network requests occur only when explicitly triggered by the user.
- **Security & Integrity:** Every release ships with `SHA256SUMS.txt` verified fail-closed by the built-in updater ([docs/SIGNING-GUIDE.md](docs/SIGNING-GUIDE.md)).

Giấy phép: **[MIT License](LICENSE)** · Website: https://npst6.github.io/khc-boot/ · Mã nguồn: https://github.com/npst6/khc-boot
