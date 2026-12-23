# Khắc phục Windows SmartScreen & Windows Defender chặn phần mềm (Chính thống & Hợp pháp)

## 1. Hiểu đúng 2 lớp chặn của Windows
1. **Windows SmartScreen ("Windows protected your PC"):** kích hoạt khi file `.exe` có nhãn **Mark of the Web (`Zone.Identifier`)** (do tải từ trình duyệt/GitHub) và **chưa có chữ ký số Authenticode** uy tín.
2. **Windows Defender báo nhầm (False Positive):** thường gặp với file `.exe` mới build thiếu Version Info/Manifest, dùng UPX nén binary, hoặc chứa công cụ đọc mật khẩu/crack (như nhiều bộ boot tổng hợp).

## 2. Những gì `khc-techkit` đã làm sẵn trong mã nguồn (v0.3.1+)
- **Nhúng đầy đủ Windows Version Info + Application Manifest (`build.rs` + `winresource`):** khai báo rõ `CompanyName`, `ProductName`, `FileDescription`, `requireAdministrator` (bản phát hành), `supportedOS` Windows 10/11.
- **Không dùng UPX packer, không nhúng tool crack/hack mật khẩu:** 100% mã Rust sạch, giảm tối đa nguy cơ báo nhầm AV.
- **Chạy từ USB định dạng `exFAT` (như USB Boot `H:`):** `exFAT` không lưu `Zone.Identifier` (Mark of the Web). Trên ổ NTFS (`D:`), chạy `Unblock-File` cho file chính chủ.

## 3. Giải pháp triệt để 100% trên mọi máy khách toàn cầu
1. **Ký số chính thức bằng Microsoft Azure Trusted Signing (~$9.99/tháng cho Công ty TNHH KHC):**
   - Xác minh pháp nhân doanh nghiệp KHC một lần trên Azure → tích hợp ký số tự động (`signtool` / `azure/trusted-signing-action`) ngay trong GitHub Actions.
   - **Kết quả:** file `khc-techkit.exe` mang chữ ký số tin cậy ngay lập tức của Microsoft → **xóa sạch 100% màn hình xanh SmartScreen trên mọi máy Windows 10/11**.
2. **Gửi bản build chính chủ lên Microsoft Security Intelligence (miễn phí):**
   - Nếu bản phát hành nào bị Defender nhận nhầm, gửi trực tiếp tại `https://www.microsoft.com/en-us/wdsi/filesubmission` (chọn mục **Software Developer**) → Microsoft duyệt và gỡ cảnh báo toàn cầu trong 24–48 giờ.
3. **Trên máy kỹ thuật nội bộ của cửa hàng KHC:**
   - Thêm duy nhất thư mục đồ nghề (VD: `D:\05_Portable-Tools`) vào **Windows Security → Virus & threat protection → Exclusions** — **tuyệt đối không tắt Windows Defender toàn máy**.
