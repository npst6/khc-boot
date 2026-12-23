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

struct KhcTechKitApp {
    active_tab: Tab,
    probe: HardwareProbe,
    last_refresh: Instant,
    stress: StressController,
    disk_bench: DiskBenchState,
    peripherals: PeripheralTester,
    rescue: RescueState,
    // Report form fields
    customer_name: String,
    technician_name: String,
    device_serial: String,
    report_notes: String,
    report_dir: String,
    report_status: String,
}

impl KhcTechKitApp {
    fn new() -> Self {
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
            customer_name: String::new(),
            technician_name: "KHC Tech".to_string(),
            device_serial: String::new(),
            report_notes: String::new(),
            report_dir: default_report_dir,
            report_status: "Dien thong tin roi bam Xuat Bien Ban (HTML + JSON).".to_string(),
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
                        egui::vec2(460.0, 36.0),
                    ),
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{}  |  Click / Space: doi mau  |  ESC: thoat",
                            label
                        ))
                        .background_color(egui::Color32::from_black_alpha(160))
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
}

impl eframe::App for KhcTechKitApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.peripherals.screen_test_active {
            self.render_screen_overlay(ctx);
            return;
        }

        if self.last_refresh.elapsed() >= Duration::from_secs(1) {
            self.probe.refresh_fast();
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(500));

        egui::TopBottomPanel::top("khc_top_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("KHC TechKit v0.1 (Pure Rust)");
                ui.separator();
                ui.selectable_value(&mut self.active_tab, Tab::Hardware, "1. Phan cung");
                ui.selectable_value(&mut self.active_tab, Tab::Stress, "2. Stress CPU/RAM");
                ui.selectable_value(&mut self.active_tab, Tab::Disk, "3. Test SSD");
                ui.selectable_value(&mut self.active_tab, Tab::Peripherals, "4. Man/Phim/Chuot");
                ui.selectable_value(&mut self.active_tab, Tab::Report, "5. Bien ban KHC");
                ui.selectable_value(&mut self.active_tab, Tab::Rescue, "6. Cuu ho");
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
        ui.heading("Thong so phan cung realtime");
        ui.add_space(6.0);
        egui::Grid::new("hw_grid").striped(true).show(ui, |ui| {
            ui.label("Ten may / HDH:");
            ui.label(format!(
                "{}  |  {} {}  |  Uptime: {:.1} gio",
                s.host_name, s.os_name, s.os_version, s.uptime_hours
            ));
            ui.end_row();

            ui.label("CPU:");
            ui.label(format!(
                "{} ({} luong · {} MHz · Tai: {:.1}%)",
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
        ui.strong("Danh sach o dia:");
        egui::Grid::new("disk_grid").striped(true).show(ui, |ui| {
            ui.strong("O");
            ui.strong("Loai");
            ui.strong("FS");
            ui.strong("Trong / Tong");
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
        if ui
            .button("Quet sau WMI (Mainboard · BIOS · GPU · Khe RAM · SMART · Pin)")
            .clicked()
        {
            self.probe.run_deep_windows_probe();
        }
        if !self.probe.snapshot.deep_wmi_report.is_empty() {
            ui.add_space(6.0);
            ui.code(&self.probe.snapshot.deep_wmi_report);
        }
    }

    fn ui_stress(&mut self, ui: &mut egui::Ui) {
        ui.heading("Stress Test CPU da luong & Kiem tra RAM");
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.strong("1. CPU Stress Test");
            ui.horizontal(|ui| {
                ui.label("So luong CPU:");
                ui.add(egui::Slider::new(
                    &mut self.stress.target_threads,
                    1..=self.probe.snapshot.cpu_threads.max(1),
                ));
            });
            ui.horizontal(|ui| {
                if !self.stress.is_running() {
                    if ui.button("Bat dau Stress CPU").clicked() {
                        self.stress.start_cpu();
                    }
                } else if ui.button("DUNG Stress CPU").clicked() {
                    self.stress.stop_cpu();
                }
                ui.label(format!(
                    "Tai CPU: {:.1}%  |  Thoi gian: {:.1}s  |  Phep tinh: {:.2}M",
                    self.probe.snapshot.cpu_usage_pct,
                    self.stress.elapsed_secs(),
                    (self.stress.total_ops() as f64) / 1_000_000.0
                ));
            });
        });

        ui.add_space(10.0);
        ui.group(|ui| {
            ui.strong("2. Kiem tra bo nho RAM (Mau bit 0xAA / 0x55)");
            ui.horizontal(|ui| {
                ui.label("Dung luong test (MB):");
                ui.add(egui::Slider::new(&mut self.stress.ram_test_mb, 64..=2048));
                if ui.button("Chay quet RAM").clicked() {
                    self.stress.run_ram_pattern_test();
                }
            });
            ui.label(&self.stress.last_ram_result);
        });
    }

    fn ui_disk(&mut self, ui: &mut egui::Ui) {
        ui.heading("Do toc do Doc / Ghi tuan tu SSD / HDD");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Thu muc / o dia:");
            ui.text_edit_singleline(&mut self.disk_bench.target_dir);
        });
        ui.horizontal(|ui| {
            ui.label("Kich thuoc tep thu (MB):");
            ui.add(egui::Slider::new(&mut self.disk_bench.size_mb, 32..=512));
            if ui.button("Chay do toc do").clicked() {
                self.disk_bench.run();
            }
        });
        ui.add_space(6.0);
        ui.strong(&self.disk_bench.status_msg);
    }

    fn ui_peripherals(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.heading("Test Man hinh · Ban phim · Chuot");
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.strong("1. Test Man hinh (Diem chet / Ho sang)");
            if ui.button("Mo Full-Screen Test (Click/Space doi mau, ESC thoat)").clicked() {
                self.peripherals.screen_color_idx = 0;
                self.peripherals.screen_test_active = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("2. Test Ban phim (Bam phim bat ky de ghi nhan)");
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
                    "Phim vua bam: {}  |  Tong phim da test: {}",
                    self.peripherals.last_key,
                    self.peripherals.pressed_keys.len()
                ));
                if ui.button("Xoa lich su phim").clicked() {
                    self.peripherals.reset_keys();
                }
            });
            let list: Vec<String> = self.peripherals.pressed_keys.iter().cloned().collect();
            ui.label(list.join("  "));
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("3. Test Chuot & Phat hien Double-Click loi (<80ms)");
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(520.0, 64.0), egui::Sense::click());
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(59, 130, 246)),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Bam chuot Trai / Phai / Giua hoac Cuon trong khung nay",
                egui::FontId::proportional(14.0),
                egui::Color32::LIGHT_GRAY,
            );
            if resp.clicked() {
                self.peripherals.record_left_click();
            }
            if resp.secondary_clicked() {
                self.peripherals.mouse_right += 1;
            }
            if resp.middle_clicked() {
                self.peripherals.mouse_middle += 1;
            }
            if resp.hovered() {
                ctx.input(|i| {
                    if i.raw_scroll_delta.y > 0.0 {
                        self.peripherals.scroll_ticks += 1;
                    } else if i.raw_scroll_delta.y < 0.0 {
                        self.peripherals.scroll_ticks -= 1;
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(format!(
                    "Trai: {} · Phai: {} · Giua: {} · Cuon: {} · Loi double-click: {}",
                    self.peripherals.mouse_left,
                    self.peripherals.mouse_right,
                    self.peripherals.mouse_middle,
                    self.peripherals.scroll_ticks,
                    self.peripherals.double_click_faults
                ));
                if ui.button("Dat lai").clicked() {
                    self.peripherals.reset_mouse();
                }
            });
        });
    }

    fn ui_report(&mut self, ui: &mut egui::Ui) {
        ui.heading("Xuat Bien Ban Kiem Tra May – KHC");
        ui.add_space(8.0);
        egui::Grid::new("rep_form").show(ui, |ui| {
            ui.label("Khach hang:");
            ui.text_edit_singleline(&mut self.customer_name);
            ui.end_row();
            ui.label("Ky thuat vien:");
            ui.text_edit_singleline(&mut self.technician_name);
            ui.end_row();
            ui.label("Serial / Ma may:");
            ui.text_edit_singleline(&mut self.device_serial);
            ui.end_row();
            ui.label("Ghi chu:");
            ui.text_edit_singleline(&mut self.report_notes);
            ui.end_row();
            ui.label("Thu muc luu:");
            ui.text_edit_singleline(&mut self.report_dir);
            ui.end_row();
        });
        ui.add_space(8.0);
        if ui.button("Xuat Bien Ban (HTML de in PDF + JSON)").clicked() {
            let report = InspectionReport {
                created_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                customer_name: self.customer_name.clone(),
                technician_name: self.technician_name.clone(),
                device_serial: self.device_serial.clone(),
                notes: self.report_notes.clone(),
                hardware: self.probe.snapshot.clone(),
                ram_test_result: self.stress.last_ram_result.clone(),
                disk_bench: self.disk_bench.last_result.clone(),
                peripherals: self.peripherals.summary(),
            };
            match export_report(&self.report_dir, &report) {
                Ok((html, json)) => {
                    self.report_status = format!(
                        "Da xuat thanh cong:\n- {}\n- {}",
                        html.display(),
                        json.display()
                    );
                }
                Err(e) => self.report_status = format!("Loi xuat bien ban: {e}"),
            }
        }
        ui.add_space(6.0);
        ui.label(&self.report_status);
    }

    fn ui_rescue(&mut self, ui: &mut egui::Ui) {
        ui.heading("Cong cu Cuu ho nhanh & Sao luu du lieu khach");
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("1. Sao luu nhanh Desktop / Documents / Downloads truoc khi cai Win");
            ui.horizontal(|ui| {
                ui.label("Thu muc dich (USB/o ngoai):");
                ui.text_edit_singleline(&mut self.rescue.backup_dest);
                if ui.button("Chay sao luu").clicked() {
                    self.rescue.backup_user_profile();
                }
            });
        });
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("2. Mo nhanh cong cu quan tri Windows");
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
                if ui.button("CMD (Admin/Shell)").clicked() {
                    self.rescue.open_tool("cmd", &["/c", "start", "cmd"]);
                }
            });
        });
        ui.add_space(8.0);
        ui.label(&self.rescue.last_output);
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([840.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "KHC TechKit – Hardware Diagnostics & Rescue",
        options,
        Box::new(|_cc| Ok(Box::new(KhcTechKitApp::new()))),
    )
}
