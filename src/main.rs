#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod modules;

use chrono::Local;
use eframe::egui;
use modules::disk_bench::DiskBenchState;
use modules::peripherals::{PeripheralTester, SCREEN_COLORS};
use modules::report::{export_report, InspectionReport};
use modules::rescue::RescueState;
use modules::stress::StressController;
use modules::sysinfo_probe::HardwareProbe;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Hardware,
    Stress,
    Disk,
    Peripherals,
    Report,
    Rescue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickPassStage {
    Idle,
    RunningAll,
    Done,
}

struct KhcTechKitApp {
    active_tab: Tab,
    probe: HardwareProbe,
    last_refresh: Instant,
    stress: StressController,
    disk_bench: DiskBenchState,
    peripherals: PeripheralTester,
    rescue: RescueState,
    quick_pass: QuickPassStage,
    customer_name: String,
    technician_name: String,
    device_serial: String,
    report_notes: String,
    report_dir: String,
    report_status: String,
}

fn load_vietnamese_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\tahoma.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("vn_sys".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "vn_sys".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("vn_sys".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

impl KhcTechKitApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        load_vietnamese_fonts(&cc.egui_ctx);
        let probe = HardwareProbe::new();
        let threads = probe.snapshot.cpu_threads.max(1);
        let default_report_dir = std::env::current_dir()
            .map(|p| p.join("KHC-Reports").to_string_lossy().to_string())
            .unwrap_or_else(|_| "KHC-Reports".to_string());

        Self {
            active_tab: Tab::Hardware,
            probe,
            last_refresh: Instant::now(),
            stress: StressController::new(threads),
            disk_bench: DiskBenchState::default(),
            peripherals: PeripheralTester::default(),
            rescue: RescueState::default(),
            quick_pass: QuickPassStage::Idle,
            customer_name: String::new(),
            technician_name: "KHC Tech".to_string(),
            device_serial: String::new(),
            report_notes: String::new(),
            report_dir: default_report_dir,
            report_status: "Điền thông tin rồi bấm Xuất Biên Bản (HTML in PDF + JSON).".to_string(),
        }
    }

    /// 1-click KHC Quick Pass: runs WMI + 3-pass RAM (256MB) + Unbuffered SSD (64MB) + 15s CPU Stress in parallel/background without blocking UI.
    fn start_quick_pass(&mut self) {
        self.quick_pass = QuickPassStage::RunningAll;
        self.probe.start_deep_wmi_async();
        self.stress.ram_test_mb = 256;
        self.stress.start_ram_test_async();
        self.disk_bench.size_mb = 64;
        let free_hint = self.free_gb_for_path(&self.disk_bench.target_dir);
        self.disk_bench.start_async(free_hint);
        self.stress.duration_limit_secs = 15;
        self.stress.start_cpu();
    }

    fn tick_quick_pass(&mut self) {
        if self.quick_pass == QuickPassStage::RunningAll {
            let busy = self.probe.is_wmi_running()
                || self.stress.is_ram_running()
                || self.disk_bench.is_running()
                || self.stress.is_running();
            if !busy {
                self.quick_pass = QuickPassStage::Done;
                self.active_tab = Tab::Report;
                self.report_status =
                    "KHC Quick Pass HOÀN TẤT! Kiểm tra thông tin bên dưới rồi bấm Xuất Biên Bản."
                        .to_string();
            }
        }
    }

    fn render_screen_overlay(&mut self, ctx: &egui::Context) {
        let (label, color) = SCREEN_COLORS[self.peripherals.screen_color_idx];
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(color))
            .show(ctx, |ui| {
                let resp = ui.allocate_response(ui.available_size(), egui::Sense::click());
                if resp.clicked() {
                    self.peripherals.next_screen_color();
                }
                ui.put(
                    egui::Rect::from_min_size(
                        egui::pos2(24.0, 24.0),
                        egui::vec2(520.0, 36.0),
                    ),
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{}  |  Click / Space: đổi màu  |  ESC: thoát",
                            label
                        ))
                        .background_color(egui::Color32::from_black_alpha(165))
                        .color(egui::Color32::WHITE)
                        .size(15.0),
                    ),
                );
            });

        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                self.peripherals.screen_test_active = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            } else if i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::ArrowRight) {
                self.peripherals.next_screen_color();
            }
        });
    }

    fn free_gb_for_path(&self, path: &str) -> Option<f64> {
        let norm = path.to_uppercase();
        self.probe
            .snapshot
            .disks
            .iter()
            .find(|d| {
                let mp = d.mount_point.to_uppercase();
                !mp.is_empty() && norm.starts_with(&mp)
            })
            .map(|d| d.free_gb)
    }
}

impl eframe::App for KhcTechKitApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.peripherals.screen_test_active {
            self.render_screen_overlay(ctx);
            return;
        }

        if self.last_refresh.elapsed() >= Duration::from_secs(1) {
            self.probe.refresh_fast();
            self.stress.push_cpu_sample(self.probe.snapshot.cpu_usage_pct);
            self.stress.tick_auto_stop();
            self.tick_quick_pass();
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(200));

        egui::TopBottomPanel::top("khc_top_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("KHC TechKit v0.3 (Pure Rust)");
                ui.separator();
                ui.selectable_value(&mut self.active_tab, Tab::Hardware, "1. Phần cứng");
                ui.selectable_value(&mut self.active_tab, Tab::Stress, "2. Stress CPU/RAM");
                ui.selectable_value(&mut self.active_tab, Tab::Disk, "3. Test SSD (Thật)");
                ui.selectable_value(&mut self.active_tab, Tab::Peripherals, "4. Màn/Phím/Chuột/Loa");
                ui.selectable_value(&mut self.active_tab, Tab::Report, "5. Biên bản KHC");
                ui.selectable_value(&mut self.active_tab, Tab::Rescue, "6. Cứu hộ");
                ui.separator();
                if self.quick_pass == QuickPassStage::RunningAll {
                    ui.spinner();
                    ui.strong("Đang chạy Quick Pass...");
                } else if ui
                    .button(
                        egui::RichText::new("⚡ Kiểm tra tự động 1 chạm")
                            .strong()
                            .color(egui::Color32::from_rgb(34, 197, 94)),
                    )
                    .clicked()
                {
                    self.start_quick_pass();
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                Tab::Hardware => self.ui_hardware(ui),
                Tab::Stress => self.ui_stress(ui),
                Tab::Disk => self.ui_disk(ui),
                Tab::Peripherals => self.ui_peripherals(ctx, ui),
                Tab::Report => self.ui_report(ui),
                Tab::Rescue => self.ui_rescue(ui),
            });
        });
    }
}

impl KhcTechKitApp {
    fn ui_hardware(&mut self, ui: &mut egui::Ui) {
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
        ui.horizontal(|ui| {
            if self.probe.is_wmi_running() {
                ui.spinner();
                ui.label("Đang quét sâu WMI trên luồng nền...");
            } else if ui
                .button("Quét sâu WMI (Mainboard · Serial · GPU · Khe RAM · Độ chai Pin · BitLocker · Mạng)")
                .clicked()
            {
                self.probe.start_deep_wmi_async();
            }
        });
        if !self.probe.snapshot.deep_wmi_report.is_empty() {
            ui.add_space(6.0);
            ui.code(&self.probe.snapshot.deep_wmi_report);
        }
    }

    fn ui_stress(&mut self, ui: &mut egui::Ui) {
        ui.heading("Stress Test CPU đa luồng & Kiểm tra RAM 3 vòng (Chạy nền 0 treo UI)");
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.strong("1. CPU Stress Test (có hẹn giờ tự dừng an toàn)");
            ui.horizontal(|ui| {
                ui.label("Số luồng CPU:");
                ui.add(egui::Slider::new(
                    &mut self.stress.target_threads,
                    1..=self.probe.snapshot.cpu_threads.max(1),
                ));
            });
            ui.horizontal(|ui| {
                ui.label("Hẹn giờ tự dừng:");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 15, "15 giây");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 60, "60 giây");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 300, "5 phút");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 0, "Không giới hạn");
            });
            ui.horizontal(|ui| {
                if !self.stress.is_running() {
                    if ui.button("Bắt đầu Stress CPU").clicked() {
                        self.stress.start_cpu();
                    }
                } else if ui.button("DỪNG Stress CPU").clicked() {
                    self.stress.stop_cpu();
                }
                ui.label(format!(
                    "Tải CPU: {:.1}%  |  Thời gian: {:.1}s  |  Phép tính: {:.2}M",
                    self.probe.snapshot.cpu_usage_pct,
                    self.stress.elapsed_secs(),
                    (self.stress.total_ops() as f64) / 1_000_000.0
                ));
            });

            // Live 60s CPU sparkline chart
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(560.0, 72.0), egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(15, 23, 42));
            painter.rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(51, 65, 85)),
            );
            let samples = &self.stress.cpu_history;
            if samples.len() >= 2 {
                let pts: Vec<egui::Pos2> = samples
                    .iter()
                    .enumerate()
                    .map(|(idx, &v)| {
                        let x = rect.left()
                            + (idx as f32 / (samples.len() - 1) as f32) * rect.width();
                        let y = rect.bottom() - (v / 100.0) * rect.height();
                        egui::pos2(x, y)
                    })
                    .collect();
                painter.add(egui::Shape::line(
                    pts,
                    egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(34, 197, 94)),
                ));
            }
        });

        ui.add_space(10.0);
        ui.group(|ui| {
            ui.strong("2. Kiểm tra bộ nhớ RAM 3 vòng (0xAA/0x55 · Address-XOR · Bit-Flip)");
            ui.horizontal(|ui| {
                ui.label("Dung lượng test (MB):");
                ui.add(egui::Slider::new(&mut self.stress.ram_test_mb, 64..=2048));
                if self.stress.is_ram_running() {
                    ui.spinner();
                    ui.label(format!("{:.0}%", self.stress.ram_progress_pct()));
                } else if ui.button("Chạy quét RAM 3 vòng").clicked() {
                    self.stress.start_ram_test_async();
                }
            });
            ui.add(egui::ProgressBar::new(self.stress.ram_progress_pct() / 100.0).show_percentage());
            ui.label(self.stress.last_ram_result());
        });
    }

    fn ui_disk(&mut self, ui: &mut egui::Ui) {
        ui.heading("Đo tốc độ Ổ đĩa thật (Unbuffered I/O · Không ảo RAM Cache)");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Thư mục / ổ đĩa:");
            ui.text_edit_singleline(&mut self.disk_bench.target_dir);
        });
        ui.horizontal(|ui| {
            ui.label("Kích thước tệp thử (MB):");
            ui.add(egui::Slider::new(&mut self.disk_bench.size_mb, 32..=512));
            if self.disk_bench.is_running() {
                ui.spinner();
                ui.label("Đang đo trên luồng nền...");
            } else if ui.button("Chạy đo tốc độ (Seq + 4K IOPS)").clicked() {
                let free_hint = self.free_gb_for_path(&self.disk_bench.target_dir);
                self.disk_bench.start_async(free_hint);
            }
        });
        ui.add_space(6.0);
        ui.strong(self.disk_bench.status_msg());
    }

    fn ui_peripherals(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.heading("Test Màn hình · Bàn phím · Chuột · Loa (100% Offline)");
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.strong("1. Test Màn hình (Điểm chết / Hở sáng)");
            if ui
                .button("Mở Full-Screen Test (Click/Space đổi màu, ESC thoát)")
                .clicked()
            {
                self.peripherals.screen_color_idx = 0;
                self.peripherals.screen_test_active = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        });

        ui.add_space(8.0);
        ui.group(|ui| {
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
            });
            ui.horizontal(|ui| {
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
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("3. Test Chuột (Double-Click lỗi <80ms & Đo Polling Rate Hz)");
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(560.0, 68.0), egui::Sense::click());
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(59, 130, 246)),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Di chuột vòng tròn để đo Hz · Bấm Trái/Phải/Giữa hoặc Cuộn tại đây",
                egui::FontId::proportional(14.0),
                egui::Color32::LIGHT_GRAY,
            );
            if resp.hovered() {
                ctx.input(|i| {
                    if i.pointer.delta().length_sq() > 0.0 {
                        self.peripherals.record_mouse_move();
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
                self.peripherals.mouse_right += 1;
            }
            if resp.middle_clicked() {
                self.peripherals.mouse_middle += 1;
            }
            ui.horizontal(|ui| {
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
        ui.group(|ui| {
            ui.strong("4. Test Loa (Trái / Phải / Stereo – 100% Offline)");
            ui.horizontal(|ui| {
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
        });
    }

    fn ui_report(&mut self, ui: &mut egui::Ui) {
        ui.heading("Xuất Biên Bản Kiểm Tra Máy – KHC");
        ui.add_space(8.0);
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
        if ui.button("Xuất Biên Bản (HTML in PDF + JSON)").clicked() {
            let report = InspectionReport {
                created_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                customer_name: self.customer_name.clone(),
                technician_name: self.technician_name.clone(),
                device_serial: self.device_serial.clone(),
                notes: self.report_notes.clone(),
                hardware: self.probe.snapshot.clone(),
                ram_test_result: self.stress.last_ram_result(),
                disk_bench: self.disk_bench.last_result(),
                peripherals: self.peripherals.summary(),
            };
            match export_report(&self.report_dir, &report) {
                Ok((html, json)) => {
                    self.report_status = format!(
                        "Đã xuất thành công:\n- {}\n- {}",
                        html.display(),
                        json.display()
                    );
                }
                Err(e) => self.report_status = format!("Lỗi xuất biên bản: {e}"),
            }
        }
        ui.add_space(6.0);
        ui.label(&self.report_status);
    }

    fn ui_rescue(&mut self, ui: &mut egui::Ui) {
        ui.heading("Công cụ Cứu hộ nhanh & Sao lưu dữ liệu khách (Chạy nền 0 treo UI)");
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("1. Sao lưu nhanh Desktop / Documents / Downloads trước khi cài Win");
            ui.horizontal(|ui| {
                ui.label("Thư mục đích (USB/ổ ngoài):");
                ui.text_edit_singleline(&mut self.rescue.backup_dest);
                if self.rescue.is_running() {
                    ui.spinner();
                    ui.label("Đang sao lưu...");
                } else if ui.button("Chạy sao lưu").clicked() {
                    self.rescue.start_backup_async();
                }
            });
        });
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("2. Mở nhanh công cụ quản trị Windows");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Device Manager").clicked() {
                    self.rescue.open_tool("cmd", &["/c", "start", "devmgmt.msc"]);
                }
                if ui.button("Disk Management").clicked() {
                    self.rescue.open_tool("cmd", &["/c", "start", "diskmgmt.msc"]);
                }
                if ui.button("Event Viewer").clicked() {
                    self.rescue.open_tool("cmd", &["/c", "start", "eventvwr.msc"]);
                }
                if ui.button("Task Manager").clicked() {
                    self.rescue.open_tool("taskmgr", &[]);
                }
                if ui.button("CMD (Shell)").clicked() {
                    self.rescue.open_tool("cmd", &["/c", "start", "cmd"]);
                }
            });
        });
        ui.add_space(8.0);
        ui.label(self.rescue.last_output());
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([880.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "KHC TechKit v0.3 – Kiểm tra phần cứng & Cứu hộ",
        options,
        Box::new(|cc| Ok(Box::new(KhcTechKitApp::new(cc)))),
    )
}
