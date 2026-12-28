# KHC Boot

**Bộ công cụ Cài Windows, Cài Phần Mềm, Cứu Dữ Liệu & Kiểm Tra Máy Tính miễn phí — chỉ 1 tệp duy nhất siêu nhẹ (< 2.5 MB), đơn giản, trực quan cho mọi người dùng.**

Chạy mượt trên **cả máy đời cũ cấu hình yếu**, dùng được trên **Windows 10/11, USB cứu hộ, Linux và macOS** — không quảng cáo, không báo nhầm virus, tải về mở lên dùng ngay.

<!-- AUTO:META:START -->
**Version:** `v3.9.0` · **Binary:** `~2.0 MB` · **Tests:** `127` unit tests · **Modules:** `24` Rust modules
<!-- AUTO:META:END -->

> 🌐 **Trang giới thiệu & hướng dẫn có hình:** https://npst6.github.io/khc-boot/  
> 📖 **Hướng dẫn từng bước cho người mới:** [docs/HUONG-DAN-SU-DUNG.md](docs/HUONG-DAN-SU-DUNG.md) · ⬇ **Tải miễn phí bản mới nhất:** [GitHub Releases](https://github.com/npst6/khc-boot/releases/latest)

<p align="center">
  <img src="website/assets/khc-boot-ui.png" alt="Giao diện KHC Boot Sáng & Tối rõ nét" width="100%" />
</p>

---

## KHC Boot giúp bạn làm được gì?

| Nhu cầu hàng ngày | KHC Boot giải quyết gọn trong vài cú bấm |
| :--- | :--- |
| **Cài lại & Sửa lỗi Windows** | **Bấm 1 nút là tự cài xong Windows 10/11** vào thẳng màn hình chính (dùng được cả trên máy đời cũ). Có sẵn chế độ **sửa lỗi / cài lại ngay trên máy KHÔNG cần USB**, giữ nguyên dữ liệu nếu muốn. |
| **Cài phần mềm sau khi cài Win** | Tick chọn các phần mềm hay dùng (trình duyệt, giải nén, đọc PDF, xem ảnh, điều khiển từ xa...) → bấm 1 nút là **tự tải bản mới nhất & tự cài im lặng**, không cần bấm Next. |
| **Làm máy nhẹ & mượt hơn** | Tối ưu máy cho làm việc, chơi game hoặc tiết kiệm pin laptop — **có nút quay lại như cũ bất cứ lúc nào**. |
| **Dọn ổ C đầy & Tìm file trùng** | Chỉ ra ngay thư mục nào đang chiếm nhiều dung lượng nhất trong vài giây và tìm các file trùng nhau để xóa bớt cho nhẹ máy. |
| **Cứu ảnh, tài liệu lỡ xóa nhầm** | Khôi phục ảnh, file Word, Excel, PDF, video bị xóa nhầm trên máy tính, USB, thẻ nhớ; sao lưu cả ổ cứng và **lấy lẻ từng file** khi cần. |
| **Quên mật khẩu / Máy không vào được Win** | Hỗ trợ mở khóa khi quên mật khẩu đăng nhập, sửa lỗi khởi động không vào được Windows, mở khóa ổ cứng có mã khôi phục. |
| **Khóa mật khẩu bảo vệ tệp riêng tư** | Kéo-thả bất kỳ tệp nào vào app, đặt mật khẩu để khóa lại an toàn — không ai mở xem được nếu không có mật khẩu. |
| **Kiểm tra máy tính trước khi mua / sửa** | Kiểm tra pin laptop có bị chai không, ổ cứng còn tốt không, màn hình có điểm chết không, phím/chuột/loa/mạng có ổn định không — xuất sẵn **phiếu kiểm tra đẹp để in**. |
| **Dễ dùng cho người mới** | Bấm nút **`? Hướng dẫn` (phím `F1`)** để xem hướng dẫn 30 giây ngay trong app (không cần mạng), hoặc bấm **`Ctrl+K`** gõ tiếng Việt việc bạn cần làm. |

<p align="center">
  <img src="website/assets/win11-25h2-auto-desktop.jpg" alt="Cài Windows 11 tự động vào thẳng màn hình chính" width="85%" />
  <br />
  <sub><em>Kiểm chứng thực tế: KHC Boot tự động cài Windows 11 vào thẳng màn hình chính, không cần thao tác cài đặt rườm rà.</em></sub>
</p>

---

## Cách tải và sử dụng nhanh (3 bước)

1. **Tải về miễn phí** tại [GitHub Releases](https://github.com/npst6/khc-boot/releases/latest):
   - **Windows:** tải `khc-boot-windows-x64.exe` → nháy đúp mở thẳng (không cần cài đặt).
   - **macOS:** tải `khc-boot-macos-arm64` (chip Apple M1/M2/M3/M4) hoặc `khc-boot-macos-x64` (Intel).
   - **Linux:** tải `khc-boot-linux-x64`.
2. **Nếu thấy nút cam `↑ Nâng quyền Admin`** ở thanh trên cùng → bấm vào và chọn **Yes** để app có đủ quyền sửa máy.
3. **Bấm `? Hướng dẫn` (phím `F1`)** hoặc **`Ctrl+K`** để chọn đúng việc bạn muốn làm (cài Win, cài app, cứu file, dọn ổ C, tạo USB cứu hộ...).

> **Mẹo tạo USB cứu hộ (khi máy không mở lên được Windows):** Cắm 1 chiếc USB (từ 8 GB trở lên) → mở tab **Tạo USB Boot** → chọn đúng ổ USB → bấm tạo trong ~2 phút. Sau khi khởi động từ USB vào giao diện KHC Boot, bạn có thể **rút USB ra mang sang máy khác** mà máy đầu vẫn dùng bình thường!

---

## Dành cho lập trình viên & kỹ thuật viên

<!-- AUTO:TREE:START -->
```text
khc-boot/
|-- src/
|   |-- main.rs                  # App shell, sidebar & event loop
|   |-- ui/                      # Modular Dark/Light UI (theme, shell, tabs_*)
|   \-- modules/
|       |-- crypto_vault.rs      # Pure-Rust ChaCha20-Poly1305 AEAD (RFC 8439) + PBKDF2-SHA256 .khcenc File Vault
|       |-- disk_bench.rs        # Unbuffered Direct I/O SSD Bench (Sequential + Multi-Thread 4K QD8)
|       |-- disk_forensics/      # Surface Bad-Block Heatmap, Deleted File Carver (6 formats) & SHA-256 Disk Imaging
|       |-- downloader_catalog.rs # KHC Boot module
|       |-- downloader_pkg.rs    # KHC Boot module
|       |-- downloader.rs        # Official OS & Cross-Platform KHC Boot Downloader
|       |-- ed25519_verify.rs    # KHC Boot module
|       |-- gpu_shader.rs        # GLSL 330 Hardware GPU Stress Engine (Raymarching + Incremental VRAM)
|       |-- launcher.rs          # Cross-Platform Tools/ Folder Scanner (.exe / .app / .sh / exec)
|       |-- net_deploy/          # Online OS Deploy (GPT/DISM/Unattend) + HTTP Range & PXE TFTP RFC 2348
|       |-- offline_win/         # BitLocker 48-Digit Unlock, BCD Backup/Restore, WIM Partition Backup & Driver Harvester
|       |-- partition_pro/       # Visual Disk Utility Map, Non-Destructive NTFS Resize & 1-Click Windows OS Migration
|       |-- peripherals.rs       # Screen 6-color, 104-key, Mouse Hz/Sensor Pad/Double-click, Audio
|       |-- platform_os.rs       # KHC Boot module
|       |-- platform.rs          # Cross-Platform OS Layer (ShellExecuteW, PlaySoundW, silent_cmd, power)
|       |-- pro_diag/            # MAIN/Driver Code 43, SMART, CPU/RAM Bench, Multi-GPU Telemetry, Net
|       |-- report.rs            # Hardware Inspection Report (HTML PDF + JSON) & Auto Pass/Fail
|       |-- rescue.rs            # Customer Data Backup, Locale-Safe Key/Wi-Fi, Offline DISM/SFC, MBR2GPT
|       |-- stress.rs            # Multi-thread CPU Stress + Physical-Locked (VirtualLock/mlock) RAM Test
|       |-- sysinfo_probe.rs     # Cross-Platform Hardware Probe (Windows / Linux / macOS)
|       |-- updater_tests.rs     # KHC Boot module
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
# Tự biên dịch từ mã nguồn (Rust stable, chỉ 2 thư viện gốc: eframe + sysinfo)
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test -- --test-threads=1 && cargo build --release
```

---

## Minh bạch, Bảo mật & Quyền riêng tư

- **100% Mã nguồn mở (MIT) & Không thu thập dữ liệu:** KHC Boot chạy hoàn toàn trên máy bạn, không quảng cáo, không theo dõi người dùng.
- **Ký số chính thức:** Dự án áp dụng quy trình ký số mở miễn phí qua [SignPath.io](https://signpath.io/) (chứng chỉ bởi [SignPath Foundation](https://signpath.org/)). Mọi bản phát hành đều xây dựng tự động từ GitHub Actions kèm mã kiểm tra toàn vẹn `SHA256SUMS.txt` ([docs/SIGNING-GUIDE.md](docs/SIGNING-GUIDE.md)).

Giấy phép: **[MIT License](LICENSE)** · Website: https://npst6.github.io/khc-boot/ · Báo lỗi bảo mật: [SECURITY.md](SECURITY.md)
