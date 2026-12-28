# Khắc phục Windows SmartScreen & Windows Defender chặn phần mềm (Chính thống & Hợp pháp)

## 1. Hiểu đúng 2 lớp chặn của Windows
1. **Windows SmartScreen ("Windows protected your PC"):** kích hoạt khi file `.exe` có nhãn **Mark of the Web (`Zone.Identifier`)** (do tải từ trình duyệt/GitHub) và **chưa có chữ ký số Authenticode** uy tín.
2. **Windows Defender báo nhầm (False Positive):** thường gặp với file `.exe` mới build thiếu Version Info/Manifest, dùng UPX nén binary, hoặc chứa công cụ đọc mật khẩu/crack.

## 2. Những gì `KHC Boot` đã làm sẵn trong mã nguồn
- **Nhúng đầy đủ Windows Version Info + Application Manifest (`build.rs` + `winresource`):** khai báo rõ `ProductName`, `FileDescription`, `asInvoker` (kèm nút nâng quyền Admin/Root theo nhu cầu ngay trên thanh công cụ), `PerMonitorV2` DPI awareness, `supportedOS` Windows 10/11.
- **Không dùng UPX packer, không nhúng tool crack:** 100% mã Rust mã nguồn mở sạch, giảm tối đa nguy cơ báo nhầm AV.
- **Chạy từ USB định dạng `exFAT`:** `exFAT` không lưu `Zone.Identifier` (Mark of the Web). Trên ổ NTFS, chạy `Unblock-File .\khc-boot-windows-x64.exe` cho file chính chủ.

## 3. Giải pháp triệt để 100% trên mọi máy Windows toàn cầu
1. **Ký số chính thức bằng Microsoft Azure Trusted Signing / Code Signing Certificate:**
   - Tích hợp ký số tự động (`signtool` / `azure/trusted-signing-action`) ngay trong GitHub Actions.
   - **Kết quả:** file `khc-boot-windows-x64.exe` mang chữ ký số tin cậy của Microsoft → **xóa sạch 100% màn hình xanh SmartScreen trên mọi máy Windows 10/11**.
2. **Gửi bản build chính chủ lên Microsoft Security Intelligence (miễn phí):**
   - Nếu bản phát hành nào bị Defender nhận nhầm, gửi trực tiếp tại `https://www.microsoft.com/en-us/wdsi/filesubmission` (chọn mục **Software Developer**) → Microsoft duyệt và gỡ cảnh báo toàn cầu trong 24–48 giờ.
3. **Trên máy kỹ thuật nội bộ:**
   - Thêm duy nhất thư mục đồ nghề portable vào **Windows Security → Virus & threat protection → Exclusions** — **tuyệt đối không tắt Windows Defender toàn máy**.
