# Hướng dẫn Ký số Authenticode (SignPath OSS) & Dựng Win11PE Cục Bộ

## 1. Ký số Authenticode miễn phí (Loại bỏ cảnh báo Windows SmartScreen)
Workflow [release-multi-os.yml](../.github/workflows/release-multi-os.yml) đã tích hợp sẵn bước ký số tự động qua **SignPath Foundation (miễn phí 100% cho dự án mã nguồn mở)**.

Các bước kích hoạt (chỉ làm 1 lần):
1. Đăng ký tài khoản miễn phí tại https://signpath.org/ cho repo `npst6/khc-boot`.
2. Tạo Project slug `khc-boot`, Signing Policy `release-signing`, Artifact Configuration `windows-exe`.
3. Vào GitHub Repo → **Settings → Secrets and variables → Actions** → thêm 2 secret:
   - `SIGNPATH_API_TOKEN`
   - `SIGNPATH_ORG_ID`
4. Từ lần gắn tag `v*` tiếp theo, file `khc-boot-windows-x64.exe` sẽ tự động được ký số Authenticode trước khi phát hành và tính `SHA256SUMS.txt`.

## 2. Dựng gói Win11PE ISO cục bộ (Yêu cầu quyền Administrator / UAC)
Do `dism.exe /Mount-Image` bắt buộc quyền Administrator của Windows:
1. Chuột phải vào `winpe\RUN-BUILD-WINPE.bat` → chọn **Run as administrator**.
2. Script sẽ tự động:
   - Mount `winpe.wim`, nhúng `WinPE-SecureStartup` (BitLocker), `WinPE-WinReCfg`, `WinPE-SRT`, `WinPE-ArchiveTools`, `WinPE-WMI`, `WinPE-PowerShell`, `WinPE-StorageWMI`.
   - Bơm toàn bộ driver đã ký (37 gói `209.1 MB` trong `D:\Dev-Data\Cache\KHC-Boot-Drivers-WinPE`, bao gồm Intel VMD/NVMe/LAN/Wi-Fi).
   - Nhúng `khc-boot.exe` mới nhất và chạy kiểm chứng `winpe\verify-winpe-iso.ps1`.
