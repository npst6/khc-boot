# Tiêu Chuẩn Đối Chiếu & Tối Ưu Liên Tục – KHC Boot

Mọi lần nâng cấp `KHC Boot` đều phải đối chiếu toàn diện với các bộ cứu hộ / WinPE / Multiboot thương mại và cộng đồng hàng đầu (nhóm WinPE đa phiên bản, nhóm Multiboot ẩn phân vùng, nhóm cứu hộ phần cứng/phân vùng/cứu dữ liệu chuyên sâu) theo nguyên tắc: **học toàn bộ ưu điểm để vượt qua · tránh triệt để mọi nhược điểm · tối ưu hiệu năng và độ nhẹ ở mọi commit**.

---

## 1. Ưu điểm cần học hỏi & phát huy liên tục
1. **Khởi động đa chuẩn không kén máy:** UEFI x64 Secure Boot (shim ký chuẩn), UEFI IA32, Legacy BIOS; hỗ trợ NVMe VMD/RST, Wi-Fi 6E/7, Touchpad I2C/HID, LAN 2.5G/10G.
2. **USB Multiboot + Ẩn phân vùng Boot:** 1 chạm tạo USB có phân vùng Boot ẩn chống virus, phân vùng Data NTFS/exFAT lưu nhiều file `.iso` > 4 GB + driver + bộ cài.
3. **Bộ đồ nghề kỹ thuật viên trọn gói:**
   - Cài Windows trực tiếp (`.WIM`/`.ESD`, chọn Index, Bypass TPM/RAM/SecureBoot/OOBE, tự bơm Driver, sửa Boot `bcdboot`/`bootsect`, quản lý UEFI `BootOrder`/`BootNext`).
   - Cứu dữ liệu nhiều tầng: Read-Only NTFS `$MFT` (giữ tên file gốc) + RAW Signature Carver (`.jpg/.png/.pdf/.docx/.xlsx/.pptx/.mp4/.sqlite/.zip`) + cứu ổ bad sector (`ddrescue` + `.mapfile`).
   - Phân vùng & Clone thông minh: `Partclone + zstd + SHA-256`, `GParted`, `Clonezilla`, kiểm tra khóa `hiberfil.sys` trước khi ghi.
   - Chẩn đoán phần cứng chuyên sâu: SMART Pro (% sức khỏe, nhiệt độ, độ mòn, giờ chạy), Pin Laptop (% chai, chu kỳ sạc), Màn hình (8 chế độ gồm Gradient 256 & Ghosting 144–360Hz), Ma trận bàn phím, Mouse Polling/Double-Click, Loa Stereo, Stress CPU/RAM/VGA/PSU.
4. **Trải nghiệm mượt, sạch, trực quan:** Giao diện tối giản kiểu Apple, 1 chạm không cần gõ lệnh CLI, cảnh báo an toàn 2 lớp cho mọi thao tác phá hủy dữ liệu.

---

## 2. Nhược điểm của các bộ boot truyền thống cần tránh tuyệt đối
- **Không crack / không đóng gói phần mềm lậu** → 0 cảnh báo giả từ Windows Defender/AV, 100% minh bạch mã nguồn mở (MIT).
- **Không phình dung lượng (4–25 GB)** → giữ `khc-boot` binary `~2.3 MB` và `KHC-Boot-Live.iso` `< 900 MB` (nén `squashfs zstd -15`, dọn sạch cache apt).
- **Không phụ thuộc riêng Windows** → 1 codebase Rust chạy native trên Windows, WinPE, Linux và macOS.
- **Không phát hành mù** → bắt buộc qua CI tự động (`Guard`, `cargo test`, `clippy -D warnings`, `--self-test`, và **QEMU UEFI + QEMU Legacy BIOS boot smoke test**).

---

## 3. Ngân sách hiệu năng, tài nguyên & độ nhẹ (Bắt buộc kiểm soát)
| Chỉ số | Ngưỡng mục tiêu | Quy tắc tối ưu |
|---|---|---|
| **Dung lượng binary release** | `< 2.75 MB` (MSVC) | `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`, tắt `default-features` của crate, không thêm dependency thừa. |
| **Dung lượng `KHC-Boot-Live.iso`** | `< 900 MB` | Chỉ cài `--no-install-recommends`, xóa `/var/lib/apt/lists/*`, nén `mksquashfs -comp zstd -Xcompression-level 15`. |
| **RAM khi nghỉ (Idle)** | `< 45 MB` | Tránh cấp phát buffer lớn khi chưa chạy test/carver; giải phóng ngay bộ đệm stress/bench sau khi kết thúc. |
| **CPU khi nghỉ (Idle)** | `< 1%` | Event-driven repaint trong `egui`; chỉ `request_repaint` khi đang chạy stress, progress bar, hoặc animation chủ động. |
| **Thời gian khởi động / `--self-test`** | `< 400 ms` | Mọi tác vụ I/O nặng (SMART, WMI, Disk, Network, WIM, USB) chạy trên background thread có timeout và cờ hủy (`AtomicBool`). |
| **Chất lượng mã & bảo mật** | `0 warnings` | `cargo clippy --all-targets -- -D warnings`, không chặn UI thread, kiểm tra đầu vào chống command injection & path traversal. |
