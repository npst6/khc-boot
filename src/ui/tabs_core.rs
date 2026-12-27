use crate::modules::launcher::ToolLauncher;
use crate::modules::platform::{now_timestamp, open_target};
use crate::modules::report::{export_report, InspectionReport, ProDiagReportSummary};
use crate::ui::theme::{
    apple_button, apple_card, apple_page_header, copyable_log, metric_tile, palette, show_card,
};
use crate::{KhcBootApp, Tab};
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    pub fn ui_launcher(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        ui.horizontal(|ui| {
            apple_page_header(
                ui,
                "⊞",
                p.blue,
                "Bảng điều khiển KHC Boot",
                "Chẩn đoán phần cứng · Cứu dữ liệu tầng sâu · Cài OS Online · Cứu hộ đa nền tảng thuần Rust",
                Some((concat!("v", env!("CARGO_PKG_VERSION")), p.green)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Quét lại Tools").clicked() {
                    self.launcher = ToolLauncher::discover();
                }
            });
        });

        // 4 Apple Glass Metric Tiles with top accent bars
        let snap = self.probe.snapshot.clone();
        ui.columns(4, |cols| {
            let cpu_col = if snap.cpu_usage_pct > 85.0 {
                p.red
            } else {
                p.blue
            };
            let ram_col =
                if snap.ram_total_gb > 0.0 && (snap.ram_used_gb / snap.ram_total_gb) > 0.85 {
                    p.orange
                } else {
                    p.green
                };
            metric_tile(
                &mut cols[0],
                self.dark_mode,
                "CPU TẢI",
                &format!("{:.0}%", snap.cpu_usage_pct),
                &format!("{} luồng · {} MHz", snap.cpu_threads, snap.cpu_freq_mhz),
                cpu_col,
            );
            metric_tile(
                &mut cols[1],
                self.dark_mode,
                "BỘ NHỚ RAM",
                &format!("{:.1} GB", snap.ram_used_gb),
                &format!("Tổng {:.0} GB", snap.ram_total_gb),
                ram_col,
            );
            metric_tile(
                &mut cols[2],
                self.dark_mode,
                "Ổ ĐĨA PHÁT HIỆN",
                &format!("{}", snap.disks.len()),
                "SMART · Surface · Carving",
                p.purple,
            );
            metric_tile(
                &mut cols[3],
                self.dark_mode,
                "HỆ ĐIỀU HÀNH",
                &snap.os_name,
                &format!("Uptime {:.1}h", snap.uptime_hours),
                p.teal,
            );
        });
        ui.add_space(12.0);

        // 6-Tile Hero Quick Actions (macOS Control Center style)
        ui.label(
            egui::RichText::new("Tác vụ kỹ thuật 1 chạm")
                .strong()
                .size(15.0),
        );
        ui.add_space(6.0);
        let mut quick_nav: Option<Tab> = None;
        let quick_actions = [
            (
                Tab::UsbBoot,
                "⚡",
                p.green,
                "Tạo USB Boot 1 Chạm",
                "UEFI + Legacy BIOS · Dual-Partition",
            ),
            (
                Tab::Rescue,
                "🛡",
                p.blue,
                "Cứu Boot & Sửa Win",
                "bcdboot · DISM · SFC · Key OEM",
            ),
            (
                Tab::Partition,
                "◔",
                p.purple,
                "Phân Vùng & Clone OS",
                "Resize NTFS 0 mất dữ liệu · Clone SSD",
            ),
            (
                Tab::Forensics,
                "🔍",
                p.orange,
                "Cứu File & Bad Sector",
                "Surface Heatmap · Carver · .img SHA-256",
            ),
            (
                Tab::OfflineWin,
                "🔐",
                p.teal,
                "BitLocker & WIM Backup",
                "Mở khóa 48 số · Trích Driver · BCD",
            ),
            (
                Tab::NetDeploy,
                "🌐",
                p.red,
                "Cài Win Online & LAN",
                "HTTP Range · PXE TFTP · Auto-Driver",
            ),
        ];
        ui.columns(3, |cols| {
            for (idx, (tab, icon, accent, title, sub)) in quick_actions.iter().enumerate() {
                let col = &mut cols[idx % 3];
                apple_card(self.dark_mode).show(col, |ui| {
                    ui.horizontal(|ui| {
                        let bg = egui::Color32::from_rgba_unmultiplied(
                            accent.r(),
                            accent.g(),
                            accent.b(),
                            38,
                        );
                        egui::Frame::none()
                            .fill(bg)
                            .rounding(egui::Rounding::same(8.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(*icon)
                                        .size(16.0)
                                        .strong()
                                        .color(*accent),
                                );
                            });
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.strong(*title);
                            ui.label(egui::RichText::new(*sub).size(11.0).weak());
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (pill_bg, pill_fg) = if self.dark_mode {
                                (
                                    egui::Color32::from_rgb(24, 52, 88),
                                    egui::Color32::from_rgb(104, 188, 255),
                                )
                            } else {
                                (
                                    egui::Color32::from_rgb(230, 242, 255),
                                    egui::Color32::from_rgb(0, 98, 204),
                                )
                            };
                            let btn = egui::Button::new(
                                egui::RichText::new("Mở  ›")
                                    .size(12.0)
                                    .strong()
                                    .color(pill_fg),
                            )
                            .fill(pill_bg)
                            .stroke(egui::Stroke::NONE)
                            .rounding(egui::Rounding::same(99.0))
                            .min_size(egui::vec2(64.0, 24.0));
                            if ui.add(btn).clicked() {
                                quick_nav = Some(*tab);
                            }
                        });
                    });
                });
                col.add_space(8.0);
            }
        });
        if let Some(t) = quick_nav {
            self.active_tab = t;
        }
        ui.add_space(6.0);

        ui.label(
            egui::RichText::new("Tất cả công cụ tích hợp")
                .strong()
                .size(15.0),
        );
        ui.add_space(6.0);

        let builtin_cards = [
            (
                Tab::Hardware,
                "Thông số Phần cứng",
                "Quét CPU, RAM, Ổ đĩa, Mainboard, Serial, Độ chai Pin, BitLocker",
            ),
            (
                Tab::Stress,
                "Stress CPU & Quét RAM",
                "Tải đa luồng hẹn giờ + biểu đồ realtime + quét RAM 3 vòng khóa trang vật lý",
            ),
            (
                Tab::Disk,
                "Đo tốc độ SSD thật",
                "Đo Sequential & Random 4K QD8 (Unbuffered Direct I/O không ảo cache)",
            ),
            (
                Tab::Peripherals,
                "Test Ngoại vi Offline",
                "Màn hình 6 màu, Bàn phím 104, Chuột (Hz & double-click), Loa Trái/Phải",
            ),
            (
                Tab::Downloader,
                "Tải Hệ điều hành",
                "Tải KHC Boot đa nền tảng, Windows 10/11, Office, Ubuntu, Fedora chính chủ",
            ),
            (
                Tab::UsbBoot,
                "Quản lý USB Boot",
                "Nhận diện USB (Win/Linux/macOS), quản lý & chép nhanh file ISO vào USB",
            ),
            (
                Tab::Partition,
                "Phân Vùng & Clone OS",
                "Sơ đồ Disk Utility trực quan, Resize NTFS 0 mất dữ liệu & chuyển Windows sang SSD mới",
            ),
            (
                Tab::Forensics,
                "Cứu Dữ Liệu & Bad Sector",
                "Quét bề mặt ổ đĩa heatmap độ trễ, Carving cứu file đã xóa & sao ảnh .img SHA-256",
            ),
            (
                Tab::OfflineWin,
                "Windows Offline & BitLocker",
                "Mở khóa BitLocker 48 số, sao lưu BCD & phân vùng .WIM, trích xuất Driver chính chủ",
            ),
            (
                Tab::Report,
                "Xuất Biên bản",
                "Tự chấm ĐẠT/LỖI, xuất biên bản HTML in A4/PDF + JSON",
            ),
            (
                Tab::Rescue,
                "Cứu hộ & Sửa Boot",
                "Sao lưu dữ liệu khách, sửa Boot, Key/Wi-Fi, DISM/SFC offline, MBR→GPT",
            ),
        ];

        let mut next_tab: Option<Tab> = None;
        show_card(ui, self.dark_mode, &mut |ui| {
            for (i, (tab, title, desc)) in builtin_cards.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.strong(*title);
                        ui.label(egui::RichText::new(*desc).size(11.5).weak());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (pill_bg, pill_fg) = if self.dark_mode {
                            (
                                egui::Color32::from_rgb(24, 52, 88),
                                egui::Color32::from_rgb(104, 188, 255),
                            )
                        } else {
                            (
                                egui::Color32::from_rgb(230, 242, 255),
                                egui::Color32::from_rgb(0, 98, 204),
                            )
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Mở  ›")
                                        .size(12.0)
                                        .strong()
                                        .color(pill_fg),
                                )
                                .fill(pill_bg)
                                .stroke(egui::Stroke::NONE)
                                .rounding(egui::Rounding::same(99.0))
                                .min_size(egui::vec2(62.0, 24.0)),
                            )
                            .clicked()
                        {
                            next_tab = Some(*tab);
                        }
                    });
                });
            }
        });

        if let Some(t) = next_tab {
            self.active_tab = t;
        }

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(6.0);
        ui.strong("Công cụ mở rộng (tự quét từ thư mục Tools):");
        ui.label(
            egui::RichText::new(&self.launcher.last_status)
                .small()
                .weak(),
        );

        let mut clicked_idx: Option<usize> = None;
        if !self.launcher.tools.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (idx, tool) in self.launcher.tools.iter().enumerate() {
                    if ui.button(&tool.name).clicked() {
                        clicked_idx = Some(idx);
                    }
                }
            });
        }
        if let Some(idx) = clicked_idx {
            self.launcher.launch(idx);
        }
    }

    pub fn ui_hardware(&mut self, ui: &mut egui::Ui) {
        let s = &self.probe.snapshot;
        ui.heading("Thông số phần cứng realtime");
        ui.add_space(6.0);
        egui::Grid::new("hw_grid").striped(true).show(ui, |ui| {
            ui.label("Tên máy / HĐH:");
            ui.label(format!(
                "{}  |  {} {}  |  Uptime: {:.1} giờ",
                s.host_name, s.os_name, s.os_version, s.uptime_hours
            ));
            ui.end_row();

            ui.label("CPU:");
            ui.label(format!(
                "{} ({} luồng · {} MHz · Tải: {:.1}%)",
                s.cpu_brand, s.cpu_threads, s.cpu_freq_mhz, s.cpu_usage_pct
            ));
            ui.end_row();

            ui.label("RAM:");
            let pct = if s.ram_total_gb > 0.0 {
                (s.ram_used_gb / s.ram_total_gb) * 100.0
            } else {
                0.0
            };
            ui.label(format!(
                "{:.2} GB / {:.2} GB ({:.1}%)",
                s.ram_used_gb, s.ram_total_gb, pct
            ));
            ui.end_row();
        });

        ui.add_space(10.0);
        ui.strong("Danh sách ổ đĩa:");
        egui::Grid::new("disk_grid").striped(true).show(ui, |ui| {
            ui.strong("Ổ");
            ui.strong("Loại");
            ui.strong("FS");
            ui.strong("Trống / Tổng");
            ui.end_row();
            for d in &s.disks {
                ui.label(&d.mount_point);
                ui.label(&d.kind);
                ui.label(&d.file_system);
                ui.label(format!("{:.1} GB / {:.1} GB", d.free_gb, d.total_gb));
                ui.end_row();
            }
        });

        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if self.probe.is_wmi_running() {
                ui.spinner();
                ui.label("Đang quét sâu phần cứng trên luồng nền...");
            } else if ui
                .button("Quét sâu phần cứng (Mainboard · Serial · GPU · Khe RAM · Độ chai Pin · BitLocker)")
                .clicked()
            {
                self.probe.start_deep_wmi_async();
            }
        });
        if !self.probe.snapshot.deep_wmi_report.is_empty() {
            ui.add_space(6.0);
            copyable_log(ui, "wmi_log", &self.probe.snapshot.deep_wmi_report);
        }
    }

    pub fn ui_stress(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        ui.heading("Stress Test CPU đa luồng & Kiểm tra RAM 3 vòng (Chạy nền 0 treo UI)");
        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong("1. CPU Stress Test (có hẹn giờ tự dừng an toàn)");
            ui.horizontal_wrapped(|ui| {
                ui.label("Số luồng CPU:");
                ui.add(egui::Slider::new(
                    &mut self.stress.target_threads,
                    1..=self.probe.snapshot.cpu_threads.max(1),
                ));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Hẹn giờ tự dừng:");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 15, "15 giây");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 60, "60 giây");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 300, "5 phút");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 0, "Không giới hạn");
            });
            ui.horizontal_wrapped(|ui| {
                if !self.stress.is_running() {
                    if apple_button(ui, "Bắt đầu Stress CPU", p.blue).clicked() {
                        self.stress.start_cpu();
                    }
                } else if apple_button(ui, "DỪNG Stress CPU", p.red).clicked() {
                    self.stress.stop_cpu();
                }
                ui.label(format!(
                    "Tải CPU: {:.1}%  |  Xung: {} MHz (Đỉnh {} MHz)  |  Thời gian: {:.1}s  |  FMA: {:.2}M",
                    self.probe.snapshot.cpu_usage_pct,
                    self.probe.snapshot.cpu_freq_mhz,
                    self.stress.peak_freq_mhz,
                    self.stress.elapsed_secs(),
                    (self.stress.total_ops() as f64) / 1_000_000.0
                ));
            });
            if self.stress.throttling_detected {
                ui.label(
                    egui::RichText::new(
                        "⚠ CẢNH BÁO BÓP XUNG (THERMAL THROTTLING): Xung CPU tụt >28% so với đỉnh — kiểm tra tản nhiệt / VRM!",
                    )
                    .strong()
                    .color(p.red),
                );
            }

            ui.add_space(6.0);
            let chart_w = ui.available_width().clamp(320.0, 740.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(chart_w, 72.0), egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 8.0, p.canvas_bg);
            painter.rect_stroke(rect, 8.0, p.card_stroke);
            let samples = &self.stress.cpu_history;
            if samples.len() >= 2 {
                let pts: Vec<egui::Pos2> = samples
                    .iter()
                    .enumerate()
                    .map(|(idx, &v)| {
                        let x =
                            rect.left() + (idx as f32 / (samples.len() - 1) as f32) * rect.width();
                        let y = rect.bottom() - (v / 100.0) * rect.height();
                        egui::pos2(x, y)
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, p.green)));
            }
        });

        ui.add_space(10.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong("2. Kiểm tra bộ nhớ RAM 3 vòng (0xAA/0x55 · Address-XOR · Bit-Flip · Khóa RAM thật)");
            ui.horizontal_wrapped(|ui| {
                ui.label("Dung lượng test (MB):");
                ui.add(egui::Slider::new(&mut self.stress.ram_test_mb, 64..=2048));
                if self.stress.is_ram_running() {
                    ui.spinner();
                    ui.label(format!("{:.0}%", self.stress.ram_progress_pct()));
                    if apple_button(ui, "Hủy quét RAM", p.red).clicked() {
                        self.stress.cancel_ram_test();
                    }
                } else if ui.button("Chạy quét RAM 3 vòng").clicked() {
                    self.stress.start_ram_test_async();
                }
            });
            ui.add(
                egui::ProgressBar::new(self.stress.ram_progress_pct() / 100.0).show_percentage(),
            );
            ui.label(self.stress.last_ram_result());
        });
    }

    pub fn ui_disk(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        ui.heading("Đo tốc độ Ổ đĩa thật (Unbuffered Direct I/O + Random 4K QD8)");
        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Thư mục / ổ đĩa:");
                ui.text_edit_singleline(&mut self.disk_bench.target_dir);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Kích thước tệp thử (MB):");
                ui.add(egui::Slider::new(&mut self.disk_bench.size_mb, 32..=512));
                if self.disk_bench.is_running() {
                    ui.spinner();
                    ui.label("Đang đo trên luồng nền...");
                } else if apple_button(ui, "Chạy đo tốc độ (Seq + 4K QD8)", p.blue).clicked()
                {
                    let free_hint = self.free_gb_for_path(&self.disk_bench.target_dir);
                    self.disk_bench.start_async(free_hint);
                }
            });
            ui.add_space(6.0);
            ui.strong(self.disk_bench.status_msg());
        });
    }

    pub fn ui_peripherals(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        ui.heading("Test Màn hình · Bàn phím · Chuột · Loa (100% Offline)");
        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong("1. Test Màn hình (6 màu đơn sắc · Gradient 256 Banding · Thanh Ghosting 144Hz–360Hz)");
            if ui
                .button("Mở Full-Screen Test (Click/Space đổi 8 chế độ, ESC thoát)")
                .clicked()
            {
                self.peripherals.screen_color_idx = 0;
                self.peripherals.screen_test_active = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong("2. Test Bàn phím (Bấm phím bất kỳ để ghi nhận)");
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Key {
                        key, pressed: true, ..
                    } = ev
                    {
                        self.peripherals.record_key(format!("{key:?}"));
                    }
                }
                if i.modifiers.shift {
                    self.peripherals.record_key("Shift".to_string());
                }
                if i.modifiers.ctrl {
                    self.peripherals.record_key("Ctrl".to_string());
                }
                if i.modifiers.alt {
                    self.peripherals.record_key("Alt".to_string());
                }
                if i.modifiers.mac_cmd {
                    self.peripherals.record_key("Cmd".to_string());
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Phím vừa bấm: {}  |  Tổng phím đã test: {}",
                    self.peripherals.last_key,
                    self.peripherals.pressed_keys.len()
                ));
                if ui.button("Xóa lịch sử phím").clicked() {
                    self.peripherals.reset_keys();
                }
            });
            let list: Vec<String> = self.peripherals.pressed_keys.iter().cloned().collect();
            ui.label(list.join("  "));
            ui.add_space(4.0);
            let rows: [&[(&str, &str)]; 6] = [
                &[
                    ("Esc", "Escape"),
                    ("F1", "F1"),
                    ("F2", "F2"),
                    ("F3", "F3"),
                    ("F4", "F4"),
                    ("F5", "F5"),
                    ("F6", "F6"),
                    ("F7", "F7"),
                    ("F8", "F8"),
                    ("F9", "F9"),
                    ("F10", "F10"),
                    ("F11", "F11"),
                    ("F12", "F12"),
                    ("Ins", "Insert"),
                    ("Del", "Delete"),
                ],
                &[
                    ("`", "Backtick"),
                    ("1", "Num1"),
                    ("2", "Num2"),
                    ("3", "Num3"),
                    ("4", "Num4"),
                    ("5", "Num5"),
                    ("6", "Num6"),
                    ("7", "Num7"),
                    ("8", "Num8"),
                    ("9", "Num9"),
                    ("0", "Num0"),
                    ("-", "Minus"),
                    ("=", "Equals"),
                    ("Bksp", "Backspace"),
                    ("Home", "Home"),
                ],
                &[
                    ("Tab", "Tab"),
                    ("Q", "Q"),
                    ("W", "W"),
                    ("E", "E"),
                    ("R", "R"),
                    ("T", "T"),
                    ("Y", "Y"),
                    ("U", "U"),
                    ("I", "I"),
                    ("O", "O"),
                    ("P", "P"),
                    ("[", "OpenBracket"),
                    ("]", "CloseBracket"),
                    ("\\", "Backslash"),
                    ("End", "End"),
                ],
                &[
                    ("A", "A"),
                    ("S", "S"),
                    ("D", "D"),
                    ("F", "F"),
                    ("G", "G"),
                    ("H", "H"),
                    ("J", "J"),
                    ("K", "K"),
                    ("L", "L"),
                    (";", "Semicolon"),
                    ("'", "Quote"),
                    ("Enter", "Enter"),
                    ("PgUp", "PageUp"),
                    ("PgDn", "PageDown"),
                ],
                &[
                    ("Shift", "Shift"),
                    ("Z", "Z"),
                    ("X", "X"),
                    ("C", "C"),
                    ("V", "V"),
                    ("B", "B"),
                    ("N", "N"),
                    ("M", "M"),
                    (",", "Comma"),
                    (".", "Period"),
                    ("/", "Slash"),
                    ("↑", "ArrowUp"),
                ],
                &[
                    ("Ctrl", "Ctrl"),
                    ("Alt", "Alt"),
                    ("Space", "Space"),
                    ("Cmd", "Cmd"),
                    ("+", "Plus"),
                    ("←", "ArrowLeft"),
                    ("↓", "ArrowDown"),
                    ("→", "ArrowRight"),
                    ("F13", "F13"),
                    ("F14", "F14"),
                    ("F15", "F15"),
                ],
            ];
            let idle_text = if self.dark_mode {
                egui::Color32::WHITE
            } else {
                egui::Color32::from_rgb(28, 28, 30)
            };
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for &(label, key_id) in row {
                        let tested = self.peripherals.pressed_keys.contains(key_id);
                        let fill = if tested { p.green } else { p.key_idle };
                        let text_col = if tested {
                            egui::Color32::WHITE
                        } else {
                            idle_text
                        };
                        let w = if label.len() > 2 { 52.0 } else { 32.0 };
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 6.0, fill);
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(11.5),
                            text_col,
                        );
                    }
                });
            }
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong(
                "3. Test Chuột (Double-Click lỗi <80ms · Polling Rate Hz · Mắt đọc Sensor Pad)",
            );
            let pad_w = ui.available_width().clamp(320.0, 740.0);
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(pad_w, 110.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 10.0, p.canvas_bg);
            ui.painter()
                .rect_stroke(rect, 10.0, egui::Stroke::new(1.2_f32, p.blue));
            let trail = &self.peripherals.mouse_trail;
            if trail.len() >= 2 {
                for idx in 1..trail.len() {
                    let a = trail[idx - 1];
                    let b = trail[idx];
                    if rect.contains(a) && rect.contains(b) {
                        ui.painter()
                            .line_segment([a, b], egui::Stroke::new(2.0_f32, p.green));
                    }
                }
            }
            ui.painter().text(
                egui::pos2(rect.center().x, rect.top() + 14.0),
                egui::Align2::CENTER_CENTER,
                "Rê chuột vòng tròn để soi nét mắt đọc & đo Hz · Bấm Trái/Phải/Giữa hoặc Cuộn",
                egui::FontId::proportional(12.5),
                egui::Color32::GRAY,
            );
            if resp.hovered() {
                ctx.request_repaint();
                ctx.input(|i| {
                    let mut counted_raw = false;
                    for ev in &i.events {
                        if let egui::Event::PointerMoved(pos) = ev {
                            self.peripherals.record_mouse_move();
                            self.peripherals.record_trail_point(*pos);
                            counted_raw = true;
                        }
                    }
                    if !counted_raw && i.pointer.delta().length_sq() > 0.0 {
                        self.peripherals.record_mouse_move();
                        if let Some(pos) = i.pointer.hover_pos() {
                            self.peripherals.record_trail_point(pos);
                        }
                    }
                    if i.raw_scroll_delta.y > 0.0 {
                        self.peripherals.scroll_ticks += 1;
                    } else if i.raw_scroll_delta.y < 0.0 {
                        self.peripherals.scroll_ticks -= 1;
                    }
                });
            }
            if resp.clicked() {
                self.peripherals.record_left_click();
            }
            if resp.secondary_clicked() {
                self.peripherals.record_right_click();
            }
            if resp.middle_clicked() {
                self.peripherals.record_middle_click();
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Trái: {} · Phải: {} · Giữa: {} · Cuộn: {} · Polling: {} Hz (Đỉnh: {} Hz) · Lỗi double-click: {}",
                    self.peripherals.mouse_left,
                    self.peripherals.mouse_right,
                    self.peripherals.mouse_middle,
                    self.peripherals.scroll_ticks,
                    self.peripherals.current_polling_hz,
                    self.peripherals.peak_polling_hz,
                    self.peripherals.double_click_faults
                ));
                if ui.button("Đặt lại").clicked() {
                    self.peripherals.reset_mouse();
                }
            });
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong("4. Test Loa (Trái / Phải / Stereo – 100% Offline, chạy cả trên WinPE Lite)");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Loa TRÁI (Left)").clicked() {
                    self.peripherals.play_stereo_tone(-1);
                }
                if ui.button("Loa PHẢI (Right)").clicked() {
                    self.peripherals.play_stereo_tone(1);
                }
                if ui.button("Cả 2 loa (Stereo)").clicked() {
                    self.peripherals.play_stereo_tone(0);
                }
            });
            ui.label(&self.peripherals.audio_status);
            ui.add_space(6.0);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong("Microphone (dB) & Webcam:");
                if ui.button("Kiểm tra Mic & Webcam").clicked() {
                    self.peripherals.probe_mic_and_webcam();
                }
                let db_norm = ((self.peripherals.mic_peak_db + 60.0) / 60.0).clamp(0.0, 1.0);
                ui.add(
                    egui::ProgressBar::new(db_norm)
                        .desired_width(140.0)
                        .text(format!("{:.0} dB", self.peripherals.mic_peak_db)),
                );
            });
            ui.label(&self.peripherals.mic_webcam_status);
            if !self.peripherals.mic_devices.is_empty()
                || !self.peripherals.webcam_devices.is_empty()
            {
                ui.monospace(format!(
                    "Mic: {} | Webcam: {}",
                    self.peripherals.mic_devices.join(", "),
                    self.peripherals.webcam_devices.join(", ")
                ));
            }
        });
    }

    pub fn ui_report(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        ui.heading("Xuất Biên Bản Kiểm Tra Phần Cứng");
        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            egui::Grid::new("rep_form").show(ui, |ui| {
                ui.label("Khách hàng:");
                ui.text_edit_singleline(&mut self.customer_name);
                ui.end_row();
                ui.label("Kỹ thuật viên:");
                ui.text_edit_singleline(&mut self.technician_name);
                ui.end_row();
                ui.label("Serial / Mã máy:");
                ui.text_edit_singleline(&mut self.device_serial);
                ui.end_row();
                ui.label("Ghi chú:");
                ui.text_edit_singleline(&mut self.report_notes);
                ui.end_row();
                ui.label("Thư mục lưu:");
                ui.text_edit_singleline(&mut self.report_dir);
                ui.end_row();
            });
            ui.add_space(8.0);
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("Xuất Biên Bản (HTML in PDF + JSON)")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(p.blue),
                )
                .clicked()
            {
                self.export_current_report();
            }
            if let Some(ref html_path) = self.last_report_html {
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Mở Biên Bản HTML (In / Lưu PDF)")
                                .color(egui::Color32::WHITE),
                        )
                        .fill(p.green),
                    )
                    .clicked()
                {
                    let _ = open_target(html_path);
                }
            }
            ui.add_space(6.0);
            ui.label(&self.report_status);
        });
    }

    pub fn export_current_report(&mut self) {
        let report = InspectionReport {
            created_at: now_timestamp(false),
            customer_name: self.customer_name.clone(),
            technician_name: self.technician_name.clone(),
            device_serial: self.device_serial.clone(),
            notes: self.report_notes.clone(),
            hardware: self.probe.snapshot.clone(),
            ram_test_result: self.stress.last_ram_result(),
            disk_bench: self.disk_bench.last_result(),
            peripherals: self.peripherals.summary(),
            pro_diag: {
                let main_rep = self.pro_diag.main_report();
                let driver_err_cnt = main_rep.matches("[LOI Code").count();
                let bl_on = self.probe.snapshot.deep_wmi_report.contains("CANH BAO");
                ProDiagReportSummary {
                    main_driver_report: main_rep.to_string(),
                    smart_report: self.pro_diag.smart_report().to_string(),
                    battery_report: self.pro_diag.battery_report().to_string(),
                    net_report: self.pro_diag.net_report().to_string(),
                    cpu_ram_bench: self.pro_diag.bench_result(),
                    gpu_fps: self.pro_diag.gpu_fps,
                    gpu_telemetry: self.pro_diag.gpu_telemetry(),
                    peak_cpu_temp_c: self.pro_diag.thermal_snapshot().peak_c,
                    driver_error_count: driver_err_cnt,
                    bitlocker_active: bl_on,
                }
            },
        };
        match export_report(&self.report_dir, &report) {
            Ok((html, json)) => {
                self.last_report_html = Some(html.to_string_lossy().into_owned());
                self.report_status = format!(
                    "Đã xuất thành công:\n- {}\n- {}",
                    html.display(),
                    json.display()
                );
            }
            Err(e) => self.report_status = format!("Lỗi xuất biên bản: {e}"),
        }
    }
}
