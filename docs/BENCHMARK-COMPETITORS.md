# Phân tích tinh hoa & nhược điểm các phần mềm đối thủ (Định hướng phát triển KHC TechKit)

Tài liệu này đúc kết từ việc rà soát thực tế các công cụ kỹ thuật phổ biến nhất trên thị trường và tự phản biện sâu các phiên bản trước của `khc-techkit`.

## 1. So sánh với đối thủ ngoài thị trường

| Đối thủ | Tinh hoa học hỏi | Nhược điểm thực tế | Cách `khc-techkit` khắc phục |
| --- | --- | --- | --- |
| **Anhdv Boot / Hiren's / Medicat** | Boot đa năng qua Ventoy, chạy không cần cài đặt | Hay chứa app crack dễ bị Windows Defender xóa; giao diện rời rạc; không có biên bản giao khách | **100% mã nguồn sạch thuần Rust** (~3,5 MB, 0 phụ thuộc WebView2/.NET), chạy cả Windows lẫn WinPE, có **Biên bản KHC** |
| **OCCT** | Stress tổng lực CPU/RAM/GPU/PSU + tự dừng an toàn theo hẹn giờ | Nặng **176 MB**, bản free có màn hình chờ/quảng cáo, giao diện nhiều thông số rối | Nhẹ < 4 MB, **0 quảng cáo/chờ**, có hẹn giờ tự dừng + biểu đồ tải CPU 60s realtime |
| **CrystalDiskInfo + CrystalDiskMark** | Đọc SMART + đo **Unbuffered I/O** cả **Sequential** lẫn **Random 4K (IOPS)** | Tách thành 2 app riêng; không chặn đo khi ổ gần đầy | Gộp 1 màn hình: dùng cờ Windows **`FILE_FLAG_NO_BUFFERING \| FILE_FLAG_WRITE_THROUGH`** + buffer căn chỉnh 4096-byte (không bị RAM Cache đánh lừa!) + RAII tự xóa file tạm + chốt an toàn dung lượng trống |
| **TestMem5 / MemTest86** | Quét đa vòng bắt lỗi đường địa chỉ & lật bit | Giao diện dòng lệnh khó dùng cho thợ mới | Quét RAM **3 vòng** (`0xAA/0x55` · `Address-XOR` · `Bit-Flip Complement`) chạy nền có thanh tiến độ % |
| **HWiNFO / CPU-Z / GPU-Z** | Soi khe RAM, BIOS, GPU, độ chai pin laptop, Serial mainboard | Quá nhiều thuật ngữ kỹ thuật khó đọc cho khách; không xuất biên bản có chữ ký | Tính sẵn **% độ chai pin thật** (`FullCharge / Design`), **Serial máy**, cảnh báo **BitLocker**, chấm **ĐẠT / CẦN LƯU Ý / LỖI** |
| **PassMark BurnInTest** | Quy trình kiểm tra tổng hợp 1 chạm | Trả phí đắt, nặng | Nút **⚡ Kiểm tra tự động 1 chạm (KHC Quick Pass)** chạy song song WMI + RAM 3 vòng + SSD Unbuffered + CPU 15s rồi tự mở Biên Bản |

## 2. 5 lỗi kỹ thuật đã tự phản biện & vá triệt để ở v0.3.0
1. **Chống đơ UI ("Not Responding"):** chuyển 100% tác vụ nặng (WMI, RAM 3 vòng, SSD Benchmark, Robocopy Backup) sang luồng nền (`std::thread` + `Arc<Mutex<...>>`) → giao diện luôn mượt 60fps.
2. **Chống tốc độ SSD ảo do Windows RAM Cache:** thay `File::open` thường bằng `FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH` + `AlignedBuf` căn chỉnh 4096 byte.
3. **Chống rò file tạm khi lỗi giữa chừng:** bọc `khc_bench_*.tmp` trong `TempFileGuard` (`Drop` RAII) đảm bảo luôn tự xóa.
4. **Nâng chất lượng quét RAM:** từ 1 vòng stuck-bit đơn giản lên 3 vòng chuẩn MemTest bắt được lỗi đường địa chỉ (`index * golden_ratio ^ seed`) và lật bit bù (`!expected`).
5. **Tiếng Việt có dấu 100%:** tự nạp `segoeui.ttf` / `tahoma.ttf` của Windows để không lỗi font trong `egui`.
