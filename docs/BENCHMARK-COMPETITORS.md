# Phân tích tinh hoa & nhược điểm các phần mềm đối thủ (Định hướng phát triển KHC TechKit)

Tài liệu này đúc kết từ việc rà soát thực tế các công cụ kỹ thuật phổ biến nhất trên thị trường để **học tinh hoa** và **khắc phục triệt để nhược điểm** ngay trong `khc-techkit`.

| Đối thủ | Tinh hoa học hỏi | Nhược điểm thực tế | Cách `khc-techkit` khắc phục |
| --- | --- | --- | --- |
| **Anhdv Boot / Hiren's / Medicat** | Boot đa năng qua Ventoy, chạy không cần cài đặt | Hay chứa app crack dễ bị Windows Defender xóa; giao diện rời rạc; không có biên bản giao khách | **100% mã nguồn sạch thuần Rust** (~3–4 MB, 0 phụ thuộc WebView2/.NET), chạy cả Windows lẫn WinPE, có **Biên bản KHC** |
| **OCCT** | Stress tổng lực CPU/RAM/GPU/PSU + tự dừng an toàn theo hẹn giờ/nhiệt | Nặng **176 MB**, bản free có màn hình chờ/quảng cáo, giao diện nhiều thông số rối | Nhẹ < 4 MB, **0 quảng cáo/chờ**, có hẹn giờ tự dừng (30s/60s/5p) + biểu đồ tải CPU realtime |
| **CrystalDiskInfo + CrystalDiskMark** | Đọc SMART màu trực quan + đo cả **Sequential** lẫn **Random 4K (IOPS)** | Tách thành 2 app riêng; không chặn đo khi ổ gần đầy | Gộp chung 1 màn hình: SMART + **Seq Read/Write** + **Random 4K Read/Write (MB/s & IOPS)** + chốt an toàn dung lượng trống |
| **HWiNFO / CPU-Z / GPU-Z** | Soi chi tiết khe RAM, BIOS, GPU, độ chai pin laptop, Serial mainboard | Quá nhiều thuật ngữ kỹ thuật khó đọc cho khách; không xuất biên bản có chữ ký | Tính sẵn **% độ chai pin thật** (`FullCharge / Design`), **Serial máy**, cảnh báo **BitLocker** trước khi cài Win, chấm **ĐẠT / CẦN LƯU Ý / LỖI** |
| **Các web test màn hình / phím / chuột / loa** | Tiện, trực quan | Phải mở 4–5 trang web khác nhau và **cần mạng Internet** (vô dụng trong WinPE) | Gom 100% **offline** vào 1 tab: Full-screen 6 màu, Keyboard, Mouse (**double-click `<80ms` + Polling Rate Hz**), **Loa Trái / Phải / Stereo** |
| **Nhược điểm chung của egui mặc định** | Siêu nhẹ, 0 WebView2 | Font mặc định không hiển thị được dấu Tiếng Việt | Tự nạp font hệ thống Windows (`segoeui.ttf` / `tahoma.ttf`) lúc khởi động để hiển thị **Tiếng Việt có dấu 100%** |
