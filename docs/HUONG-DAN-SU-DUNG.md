# Hướng Dẫn Sử Dụng KHC Boot (Nhanh · Dễ Hiểu · 1 Nút Bấm)

> Dành cho cả **người dùng phổ thông không biết gì về máy tính** lẫn **kỹ thuật viên sửa máy**.  
> KHC Boot chạy **100% trong RAM** sau khi khởi động: vào tới giao diện là bạn có thể **rút USB ra cắm sang máy khác** mà máy đầu vẫn hoạt động bình thường!

---

## 0. Bắt Đầu Trong 30 Giây (Không Cần Biết Kỹ Thuật — Chỉ Nhìn Bảng & Bấm Đúng Nút)

| Bạn đang muốn làm gì? | Mở mục nào? | Bấm đúng nút này là xong! |
| :--- | :--- | :--- |
| **Máy lỗi / chậm, muốn sửa hoặc cài lại Windows (KHÔNG cần USB)** | **Cài Win Online** → *Cài Win 1 Nút* | Chọn file Windows `.iso` → bấm **Sửa lỗi (giữ nguyên dữ liệu)** hoặc **Cài mới sạch** |
| **Cài lại Windows mới hoàn toàn bằng USB (vào thẳng Desktop)** | **Cài Win Online** → *Cài Win 1 Nút* | Gõ tên bạn → tick xác nhận → bấm nút xanh **⚡ CÀI WINDOWS TỰ ĐỘNG (1 NÚT BẤM)** |
| **Cài xong Windows muốn tự cài đủ phần mềm mới nhất** | **Tải OS & Cài App** | Bấm **Gói Máy Khách** (hoặc tick app cần dùng) → bấm **⚡ Tự Tải & Cài Im Lặng** |
| **Làm Windows nhẹ, mượt, ít tốn pin (có nút quay lại như cũ)** | **Cài Win Online** → *WinTune & SlimISO* | Chọn **Standard An Toàn** (hoặc **Hoàn tác mặc định**) → bấm **Chạy WinTune Pro** |
| **Ổ C bị đầy đỏ, muốn biết thư mục nào nặng nhất / file trùng** | **WinPE Shell** → mục 5 | Bấm **Quét Dung Lượng** hoặc **Tìm File Trùng (SHA-256)** |
| **Quên mật khẩu đăng nhập Windows** | **Windows Offline** → *Live OS & Offline* | Chọn ổ Windows → bấm **Quét User SAM** → chọn tên → bấm **Xóa Pass SAM** |
| **Lỡ xóa nhầm ảnh / tài liệu Word, Excel, PDF** | **Cứu Dữ Liệu** → *Quét Bad & Cứu File* | Chọn ổ bị mất file → gõ `.jpg,.docx,.pdf` → bấm **Quét & Cứu File** |
| **Khóa mật khẩu bảo vệ tệp riêng tư không ai mở được** | **Cứu Dữ Liệu** → *Linux/macOS/RAID & Vault* | **Kéo-thả file** vào cửa sổ app → đặt mật khẩu → bấm **Mã hóa .khcenc** |
| **Nhờ người thân / kỹ thuật viên điều khiển sửa máy từ xa** | **WinPE Shell** | Bấm **Hỗ trợ từ xa (RustDesk 1 chạm)** → đọc dãy số ID cho người hỗ trợ |
| **Không nhớ nút nằm ở đâu?** | **Bất kỳ màn hình nào** | Nhấn phím **`Ctrl + K`** (trên Mac là **`⌘ + K`**) rồi gõ tiếng Việt việc bạn cần làm! |

> **Mẹo nhỏ cho người mới:** Nếu Windows hiện hộp thoại hỏi *"Do you want to allow this app to make changes?"* (hoặc thấy nút cam **↑ Nâng quyền Admin** ở thanh trên cùng), bạn cứ bấm **Yes** để KHC Boot có đủ quyền sửa máy nhé!

---

## 1. Tạo USB KHC Boot (Chỉ ~2 phút, KHÔNG cần tải Windows ADK 10 GB)

1. Tải **`khc-boot-windows-x64.exe`** tại mục **GitHub Releases** → chuột phải chọn **Run as administrator**.
2. Cắm một chiếc **USB từ 8 GB trở lên** (USB 2–4 GB vẫn chạy được chế độ Compact/Lite).
3. Mở tab **USB Boot**:
   - Bấm **Quét lại USB & Kho ISO** → chọn đúng ổ USB của bạn *(KHC Boot tự động khóa ổ cứng hệ thống để không xóa nhầm)*.
   - Tích ô **Tôi xác nhận XÓA SẠCH ổ USB đã chọn**.
   - Kéo xuống khung **★ Dựng WinPE 1 Chạm (Zero-ADK — Không cần tải Windows ADK 10 GB)** → tích **Nạp thẳng lên USB đã chọn ở trên (UEFI+Legacy)** → bấm **Dựng WinPE Zero-ADK & Tạo USB ngay**.
4. Chờ ~2 phút báo **HOÀN TẤT** là xong!
   - **Tùy chọn cho máy không có mạng:** Chép sẵn 1 file `.iso` Windows 10/11 vào thư mục `ISO\` trên phân vùng `KHC-BOOT-DATA` của USB.
   - **Nếu máy có mạng Wi-Fi/LAN:** Không cần chép ISO, KHC Boot sẽ tự tải trực tiếp từ Microsoft.

---

## 2. Khởi động máy tính vào KHC Boot (Rút USB ra vẫn dùng bình thường!)

1. Cắm USB KHC Boot vào máy cần cài/sửa → bấm nút nguồn mở máy.
2. Nhấn liên tục phím **Menu Boot** ngay khi logo hãng hiện lên:
   - **Dell / Lenovo / Gigabyte:** `F12` · **HP:** `F9` · **Asus:** `F8` hoặc `Esc` · **MSI / ASRock:** `F11`
3. Chọn dòng có tên USB của bạn → chờ ~20 giây, giao diện **KHC Boot** sẽ tự động mở toàn màn hình.
4. **Rút USB an toàn:**
   - **Trên WinPE:** Toàn bộ hệ thống & `khc-boot.exe` đã nạp vào RAM (`X:\`) → rút USB ra vẫn dùng mọi tính năng bình thường (trừ trường hợp cài Windows từ file ISO nằm trên chính USB đó).
   - **Trên Linux Live (`KHC-Boot-Live.iso`):** Chọn dòng **Run in RAM (`toram`)** ở menu khởi động (máy RAM ≥ 2 GB) để rút USB ra vẫn dùng đầy đủ Desktop + GParted + Partclone + TestDisk + Firefox.
   - **Trên máy siêu cổ RAM 512 MB:** Chọn dòng **Low-RAM Console Rescue (512 MB RAM)** ở menu khởi động Linux Live.
5. **Kết nối mạng (nếu cần tải Win Online hoặc Hỗ trợ từ xa):**
   - Vào tab **WinPE Shell** → kết nối **Wi-Fi**, cắm dây mạng LAN, hoặc cắm cáp điện thoại (Android/iPhone) rồi bấm **USB Tethering (Mạng ĐT)**.

---

## 3. Cài Windows Tự Động 1 Nút Bấm (Không cần biết kỹ thuật)

1. Mở tab **Cài Win Online**.
2. Ngay khung đầu tiên: **⚡ 0. CÀI WINDOWS TỰ ĐỘNG 1 NÚT BẤM**.
3. Nhập **Tên tài khoản Windows** bạn muốn (mặc định là `User`).
4. *(Khuyên dùng)* Bấm **Quét & Kiểm tra sẵn sàng (An toàn)** để xem trước:
   - KHC Boot tự chọn đúng ổ SSD/NVMe nội bộ (bỏ qua toàn bộ USB).
   - Tự tìm file ISO/ESD Windows chuẩn trên USB/ổ đĩa (hoặc tự lấy link tải Windows 11 64-bit ESD chính chủ Microsoft nếu không có sẵn ISO).
   - Tự đọc đúng phiên bản Windows Pro / OEM BIOS Key và tự gom Driver Windows cũ.
5. Tích ô **Xác nhận cài mới Windows lên ổ cứng nội bộ** → bấm nút xanh **⚡ CÀI WINDOWS TỰ ĐỘNG (1 NÚT BẤM)**.
6. Ngồi chờ máy tự chạy (~5–15 phút). Khi máy báo xong và tự khởi động lại → **rút USB ra** → chờ thêm vài phút, **màn hình Desktop Windows mới tinh** sẽ tự hiện ra (đã bỏ qua toàn bộ màn hình cài đặt OOBE, tắt tự mã hóa BitLocker Win 11 24H2+, Bypass TPM/SecureBoot/MS Account, bơm sẵn Driver, tinh chỉnh chuẩn và cài sẵn Chrome / EVKey / 7-Zip / VC++).

---

## 4. Các tình huống cứu hộ 1 chạm hay dùng nhất

### A. Kiểm tra máy & Xuất biên bản bàn giao (Cửa hàng / Bảo hành)
- Mở tab đầu tiên → bấm **⚡ Kiểm tra 1 chạm** (quét phần cứng, Driver lỗi `Code 43/28`, SMART SSD, Pin, RAM 3 vòng, SSD Direct I/O, CPU/VGA Stress).
- Sang tab **Xuất Biên bản** → xuất phiếu bàn giao **HTML (in PDF A4)** + **JSON** tự chấm **ĐẠT / CẦN XỬ LÝ**.

### B. Quên mật khẩu / Kẹt Windows Hello PIN / Microsoft Account (Win 10/11)
- Vào tab **Windows Offline** → nhập ký tự ổ chứa Windows → tích xác nhận an toàn:
  - **Tài khoản Local:** Bấm **Quét User SAM** → nhập tên tài khoản → bấm **Xóa Pass SAM (WinPE)** hoặc **Mở khóa User SAM**.
  - **Tài khoản Microsoft / Kẹt PIN (`0x80090016`):** Bấm **Bật Admin Ẩn (MS Account)** và/hoặc **Gỡ khóa PIN / Hello (Win 10/11)** để vào máy lấy dữ liệu mà không mất file.
  - **Hoàn tác về nguyên trạng:** Sau khi cứu dữ liệu xong, bấm **Hoàn tác SAM & PIN** để trả lại toàn bộ `SAM`, `SOFTWARE` và kho PIN `Ngc` ban đầu.

### C. Mở khóa BitLocker
- Vào tab **Windows Offline** → mục **1. BitLocker** → nhập ký tự ổ khóa + **Recovery Key 48 số** → bấm **Mở khóa BitLocker** (hoặc **Tắt hẳn BitLocker (`-off`)** để giải mã vĩnh viễn).

### D. Sao lưu ổ đĩa siêu gọn & Lấy lẻ 1 file trong ảnh backup `.khcimg`
- Vào tab **Cứu Dữ Liệu** → mục **3. Sao Ảnh & Khôi Phục**:
  - Bấm **Sao Ảnh Nén `.khcimg`**: tự đọc NTFS `$Bitmap` bỏ qua 100% vùng trống/rác cũ + nén LZ4 + tạo mã kiểm toàn vẹn `.sha256` và chỉ mục `.khcidx` (lần sao lưu sau chạy chế độ tăng dần siêu nhanh).
  - **Lấy lẻ 1 file không cần bung cả ổ:** Nhập tên/đuôi file (VD `.docx`, `.pdf`) → bấm **Duyệt File trong `.khcimg`** → bấm **Trích xuất** trên từng file cần lấy (hỗ trợ cả file đang sống, file đã xóa và tự fallback sang Deep RAW Carver 26 định dạng nếu ổ hỏng bảng phân vùng).

### E. Cứu file xóa nhầm / Format nhầm
- Vào tab **Cứu Dữ Liệu**:
  - **Ổ NTFS (giữ nguyên tên & cây thư mục gốc):** Mục **4. NTFS `$MFT`** → nhập lọc đuôi (`.docx,.pdf,.jpg`) → **Quét thử `$MFT`** → **Quét & Cứu File**.
  - **Ổ USB / Thẻ nhớ (FAT32/exFAT):** Mục **5. FAT32/exFAT Read-Only**.
  - **Ổ RAW / Format đè nặng:** Mục **2. RAW Carver (26 định dạng:** ảnh JPG/PNG/HEIC/RAW/PSD, tài liệu PDF/Word/Excel/PPT/Outlook PST, video MP4/MOV/AVI, AutoCAD DWG, nén ZIP/RAR/7z).

### F. Cài / Sửa Windows trực tiếp không cần USB & không cần WinPE (Direct-ISO)
- Vào tab **Cài Win Online** → sub-tab **Cài Win 1 Nút** → khung **★ Cài / Sửa Windows trực tiếp trên máy này**:
  - Bấm **Chọn...** chọn tệp `.iso` Windows 10/11 trên ổ cứng (`D:`, `E:`, ổ gắn ngoài).
  - Chọn **Sửa lỗi / Nâng cấp (Giữ 100% file & app)** hoặc **Cài mới sạch (Bỏ OOBE · 0 cần USB)** → bấm chạy (tự Bypass TPM/RAM/Secure Boot).

### G. Tối ưu Windows có hoàn tác (`WinTune Pro`) & Rút gọn ISO (`SlimISO`)
- Vào tab **Cài Win Online** → sub-tab **WinTune & SlimISO**:
  - **WinTune Pro (100% Offline):** Chọn preset (*Standard An Toàn* · *Laptop Pin Trâu* · *Gaming Tối Đa* · hoặc **Hoàn tác mặc định**) + chọn chính sách Update (*Chỉ Security*) → bấm **Chạy WinTune Pro** (tự tạo System Restore Point trước khi sửa).
  - **SlimISO (0 cần ADK):** Chọn file `.iso`/`.wim` gốc → chọn **Nén nhanh LZX (~5p)** hoặc bỏ tick để nén siêu gọn **LZMS (~35p)** → bấm **Tạo Slim .esd** (cắt bloat, bypass Win11, **giữ nguyên 100% Windows Update**).

### H. KHC-Toolbox 1 thư mục & Tự tải mới nhất + Cài App im lặng (Win · macOS · Linux)
- Vào tab **Tải OS & Cài App** → khung đầu tiên **⚡ Cài App Tự Động Sau Cài Win**:
  - Chọn nhanh gói (*Gói Máy Khách* · *Thay App Mặc Định Win* · *Gói Dev & Rust*) hoặc tự tick từng app (`NanaZip`, `Everything`, `SumatraPDF`, `qView`, `LocalSend`, `RustDesk`, `System Informer`, `Zed`, `Rust CLI`...).
  - Bấm **⚡ Tự Tải & Cài Im Lặng** (tự nâng quyền Admin, tự cài `winget` nếu Win mới chưa có; chạy bằng `brew` trên macOS và `apt`/`dnf`/`pacman` trên Linux).
  - **Dùng cho nhiều máy không cần tải lại:** Bấm **Khởi tạo KHC-Toolbox\\** → **Tải Offline → Installers\\** để lưu toàn bộ bộ cài vào 1 thư mục `KHC-Toolbox\Installers\` trên USB; sang máy khác chỉ cần bấm **Cài kho Installers\\**.
  - Bấm **Cập nhật mọi App** để nâng toàn bộ ứng dụng trên máy lên bản mới nhất 1 chạm.

### I. Quét dung lượng siêu tốc (WizTree `$MFT`), Tìm file trùng (SHA-256), `gping` & Mã hóa Vault `.khcenc`
- **Quét ổ đầy & Tìm file trùng:** Vào tab **WinPE Shell** → mục **5. Phân Tích Dung Lượng & Tìm File Trùng** → bấm **Quét Dung Lượng** (tự dùng `$MFT` siêu tốc kiểu WizTree trên ổ NTFS, fallback `dust`) hoặc **Tìm File Trùng (SHA-256)**.
- **Đo độ trễ mạng (`gping`):** Vào tab **Kiểm tra chuyên sâu** → mục **6. Test Mạng** → bấm **Biểu đồ Ping (gping)**.
- **Mã hóa tệp / ảnh backup (`.khcenc`):** Vào tab **Cứu Dữ Liệu** → sub-tab **Linux/macOS/RAID & Vault** (hoặc **kéo-thả thẳng file** vào cửa sổ KHC Boot) → nhập mật khẩu → bấm **Mã hóa .khcenc** / **Giải mã & Xác thực** (ChaCha20-Poly1305 AEAD).

### J. Hỗ trợ từ xa & Nâng quyền 1 chạm
- **Hỗ trợ từ xa:** Vào tab **WinPE Shell** → bấm **Hỗ trợ từ xa (RustDesk 1 chạm)** → gửi mã ID cho kỹ thuật viên.
- **Nâng quyền Admin/Root:** Khi chạy trên Windows/macOS/Linux ở quyền `USER`, bấm nút **↑ Nâng quyền Admin / Root** ngay trên thanh tiêu đề khi cần chạy tác vụ hệ thống (khi ở quyền `USER`, kéo-thả file hoạt động bình thường; còn trong WinPE mặc định đã có toàn quyền `SYSTEM`).

---

## 5. Ba lưu ý an toàn quan trọng
1. **Sao lưu dữ liệu trước khi cài lại Windows:** Nếu còn dữ liệu quan trọng ở ổ `C:` (Desktop, Documents, Downloads), vào tab **Cứu hộ** → bấm **Sao lưu Desktop/Docs/Downloads** ra USB/ổ ngoài trước khi cài mới.
2. **Không lưu file ISO/ESD vào ổ `X:\` trong WinPE:** Ổ `X:\` là ổ RAM tạm (512 MB); luôn lưu vào ổ cứng thật (`C:\`, `D:\`) hoặc USB.
3. **Mở rộng 1 thư mục `KHC-Toolbox\`:** Thả app chạy ngay vào `KHC-Toolbox\Portable\`, bộ cài offline vào `KHC-Toolbox\Installers\`, driver `.inf` vào `KHC-Toolbox\Drivers\` và ISO vào `KHC-Toolbox\ISO\` — KHC Boot tự nhận diện toàn bộ & tìm nhanh bằng `Ctrl+K` / `⌘K`.
