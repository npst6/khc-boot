#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod modules;

use chrono::Local;
use eframe::{egui, egui_glow};
use modules::disk_bench::DiskBenchState;
use modules::downloader::{DownloadKind, DownloaderState};
use modules::gpu_shader::GpuShaderRenderer;
use modules::launcher::ToolLauncher;
use modules::net_deploy::NetDeployState;
use modules::peripherals::{PeripheralTester, SCREEN_COLORS};
use modules::platform::is_elevated;
use modules::pro_diag::ProDiagState;
use modules::report::{export_report, InspectionReport, ProDiagReportSummary};
use modules::rescue::RescueState;
use modules::stress::StressController;
use modules::sysinfo_probe::HardwareProbe;
use modules::updater::SelfUpdater;
use modules::usb_boot::UsbBootState;
use modules::winpe_shell::WinPeShellState;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Launcher,
    WinPeShell,
    ProDiag,
    Hardware,
    Stress,
    Disk,
    Peripherals,
    Report,
    NetDeploy,
    Downloader,
    UsbBoot,
    Rescue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickPassStage {
    Idle,
    RunningAll,
    Done,
}

struct TechKitApp {
    active_tab: Tab,
    dark_mode: bool,
    is_admin: bool,
    launcher: ToolLauncher,
    downloader: DownloaderState,
    usb_boot: UsbBootState,
    net_deploy: NetDeployState,
    pro_diag: ProDiagState,
    winpe_shell: WinPeShellState,
    updater: SelfUpdater,
    gpu_vram_target_mb: usize,
    gpu_shader: Option<Arc<Mutex<GpuShaderRenderer>>>,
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
    let mut fonts = egui::FontDefinitions::empty();
    let prop_candidates = [
        // macOS (Apple San Francisco first)
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        // Windows 11/10 & WinPE (Segoe UI Variable first)
        "C:\\Windows\\Fonts\\SegUIVar.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "X:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\tahoma.ttf",
        "X:\\Windows\\Fonts\\tahoma.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        // Linux
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ];
    let mono_candidates = [
        "C:\\Windows\\Fonts\\consola.ttf",
        "X:\\Windows\\Fonts\\consola.ttf",
        "C:\\Windows\\Fonts\\lucon.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
    ];
    let symbol_candidates = [
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "X:\\Windows\\Fonts\\seguisym.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];

    let mut loaded_prop = false;
    for path in prop_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("khc_prop".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("khc_prop".to_owned());
            loaded_prop = true;
            break;
        }
    }

    let mut loaded_mono = false;
    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("khc_mono".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("khc_mono".to_owned());
            loaded_mono = true;
            break;
        }
    }

    if loaded_prop {
        // Load symbol fallback (seguisym.ttf / Apple Symbols) so icons like ⚡ ✓ ⊞ ← ↑ ↓ → render crisp on Windows & WinPE
        for path in symbol_candidates {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert("khc_sym".to_owned(), egui::FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("khc_sym".to_owned());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push("khc_sym".to_owned());
                break;
            }
        }
        // Fallback: ensure Monospace also renders Vietnamese glyphs cleanly
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("khc_prop".to_owned());
        if !loaded_mono {
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "khc_prop".to_owned());
        }
        ctx.set_fonts(fonts);
    }
}

fn build_app_window_icon() -> egui::IconData {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 - 15.5;
            let fy = y as f32 - 15.5;
            // macOS squircle SDF
            let qx = fx.abs() - 9.5;
            let qy = fy.abs() - 9.5;
            let dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt()
                + qx.max(qy).min(0.0)
                - 5.5;
            if dist <= 0.0 {
                let idx = (y * size + x) * 4;
                // Apple System Blue gradient (#0A84FF -> #0055D4)
                let t = y as f32 / size as f32;
                let mut r = (10.0 * (1.0 - t) + 0.0 * t) as u8;
                let mut g = (132.0 * (1.0 - t) + 85.0 * t) as u8;
                let mut b = (255.0 * (1.0 - t) + 212.0 * t) as u8;
                // Specular top glass rim
                if dist > -1.3 && y < 16 {
                    r = r.saturating_add(55);
                    g = g.saturating_add(55);
                    b = b.saturating_add(25);
                }
                // Pure geometric microchip + core dot (0 letters)
                let in_box = (9..=22).contains(&x) && (9..=22).contains(&y);
                let border = in_box && (x <= 10 || x >= 21 || y <= 10 || y >= 21);
                let pin_h = ((6..=8).contains(&x) || (23..=25).contains(&x))
                    && (y == 12 || y == 16 || y == 19);
                let pin_v = ((6..=8).contains(&y) || (23..=25).contains(&y))
                    && (x == 12 || x == 16 || x == 19);
                let core = (fx * fx + fy * fy) <= 10.5;
                if border || pin_h || pin_v {
                    r = 255;
                    g = 255;
                    b = 255;
                } else if core {
                    r = 100;
                    g = 210;
                    b = 255;
                }
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

fn apply_app_style(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    // Apple HIG continuous corner rounding & clean elevation
    visuals.window_rounding = egui::Rounding::same(14.0);
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(12.0);
    visuals.widgets.inactive.rounding = egui::Rounding::same(9.0);
    visuals.widgets.hovered.rounding = egui::Rounding::same(9.0);
    visuals.widgets.active.rounding = egui::Rounding::same(9.0);
    visuals.widgets.open.rounding = egui::Rounding::same(9.0);

    let apple_blue = if dark {
        egui::Color32::from_rgb(10, 132, 255) // #0A84FF
    } else {
        egui::Color32::from_rgb(0, 122, 255) // #007AFF
    };
    visuals.selection.bg_fill = apple_blue;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);

    if dark {
        visuals.panel_fill = egui::Color32::from_rgb(28, 28, 30); // macOS #1C1C1E
        visuals.window_fill = egui::Color32::from_rgb(28, 28, 30);
        visuals.extreme_bg_color = egui::Color32::from_rgb(20, 20, 22);
        visuals.faint_bg_color = egui::Color32::from_rgb(36, 36, 39);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(38, 38, 41);
        visuals.widgets.noninteractive.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 26));
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(46, 46, 50);
        visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(44, 44, 48);
        visuals.widgets.inactive.bg_stroke =
            egui::Stroke::new(0.8_f32, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22));
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(58, 58, 63);
        visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(58, 58, 63);
        visuals.widgets.hovered.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 48));
        visuals.widgets.active.bg_fill = apple_blue;
    } else {
        visuals.panel_fill = egui::Color32::from_rgb(245, 245, 247); // macOS #F5F5F7
        visuals.window_fill = egui::Color32::from_rgb(245, 245, 247);
        visuals.extreme_bg_color = egui::Color32::WHITE;
        visuals.faint_bg_color = egui::Color32::from_rgb(235, 235, 240);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::WHITE;
        visuals.widgets.noninteractive.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(0, 0, 0, 20));
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(236, 236, 241);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(226, 226, 232);
    }
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 9.0);
    style.spacing.button_padding = egui::vec2(13.0, 7.5);
    style.spacing.window_margin = egui::Margin::same(16.0);
    ctx.set_style(style);
}

impl TechKitApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        load_vietnamese_fonts(&cc.egui_ctx);
        apply_app_style(&cc.egui_ctx, true);

        let probe = HardwareProbe::new();
        let threads = probe.snapshot.cpu_threads.max(1);
        let default_report_dir = std::env::current_dir()
            .map(|p| p.join("TechKit-Reports").to_string_lossy().to_string())
            .unwrap_or_else(|_| "TechKit-Reports".to_string());

        let gpu_shader = cc.gl.as_ref().and_then(|gl| {
            GpuShaderRenderer::new(gl)
                .ok()
                .map(|r| Arc::new(Mutex::new(r)))
        });

        Self {
            active_tab: Tab::Launcher,
            dark_mode: true,
            is_admin: is_elevated(),
            launcher: ToolLauncher::discover(),
            downloader: DownloaderState::default(),
            usb_boot: UsbBootState::default(),
            net_deploy: NetDeployState::default(),
            pro_diag: ProDiagState::default(),
            winpe_shell: WinPeShellState::default(),
            updater: SelfUpdater::default(),
            gpu_vram_target_mb: 256,
            gpu_shader,
            probe,
            last_refresh: Instant::now(),
            stress: StressController::new(threads),
            disk_bench: DiskBenchState::default(),
            peripherals: PeripheralTester::default(),
            rescue: RescueState::default(),
            quick_pass: QuickPassStage::Idle,
            customer_name: String::new(),
            technician_name: "Kỹ thuật viên".to_string(),
            device_serial: String::new(),
            report_notes: String::new(),
            report_dir: default_report_dir,
            report_status: "Điền thông tin rồi bấm Xuất Biên Bản (HTML in PDF + JSON).".to_string(),
        }
    }

    fn start_quick_pass(&mut self) {
        self.quick_pass = QuickPassStage::RunningAll;
        self.probe.start_deep_wmi_async();
        self.pro_diag.start_main_driver_scan();
        self.pro_diag.start_smart_scan();
        self.pro_diag.start_network_test();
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
                    "Quick Pass HOÀN TẤT! Kiểm tra thông tin bên dưới rồi bấm Xuất Biên Bản."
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

impl eframe::App for TechKitApp {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(gl), Some(shader)) = (gl, self.gpu_shader.take()) {
            if let Ok(mut r) = shader.lock() {
                r.destroy(gl);
            }
        }
    }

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
            if self.pro_diag.psu_combo_active || self.active_tab == Tab::ProDiag {
                self.pro_diag.poll_thermal_if_due();
            }
            self.last_refresh = Instant::now();
        }
        if self.pro_diag.gpu_stress_active || self.pro_diag.psu_combo_active {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        // Apple macOS Sequoia Source List Sidebar
        let sidebar_fill = if self.dark_mode {
            egui::Color32::from_rgb(22, 22, 24)
        } else {
            egui::Color32::from_rgb(235, 235, 240)
        };
        let apple_blue = if self.dark_mode {
            egui::Color32::from_rgb(10, 132, 255)
        } else {
            egui::Color32::from_rgb(0, 122, 255)
        };
        let apple_green = if self.dark_mode {
            egui::Color32::from_rgb(48, 209, 88)
        } else {
            egui::Color32::from_rgb(40, 205, 65)
        };

        egui::SidePanel::left("techkit_sidebar")
            .resizable(false)
            .exact_width(232.0)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(sidebar_fill)
                    .inner_margin(egui::Margin::symmetric(12.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("TechKit Pro")
                            .strong()
                            .size(19.0)
                            .color(if self.dark_mode {
                                egui::Color32::WHITE
                            } else {
                                egui::Color32::from_rgb(28, 28, 30)
                            }),
                    );
                    let (badge, col) = if self.is_admin {
                        ("ADMIN", apple_green)
                    } else {
                        ("USER", egui::Color32::from_rgb(255, 159, 10))
                    };
                    egui::Frame::none()
                        .fill(col.linear_multiply(0.18))
                        .rounding(egui::Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(badge).size(10.0).strong().color(col));
                        });
                });
                ui.label(
                    egui::RichText::new("v1.7.0 · Win · Linux · macOS")
                        .size(11.5)
                        .weak(),
                );
                ui.add_space(10.0);

                // Apple-style Pill Primary CTA
                if self.quick_pass == QuickPassStage::RunningAll {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.strong("Đang chạy Quick Pass...");
                    });
                } else if ui
                    .add_sized(
                        [208.0, 36.0],
                        egui::Button::new(
                            egui::RichText::new("⚡  Kiểm tra 1 chạm")
                                .strong()
                                .size(13.5)
                                .color(egui::Color32::WHITE),
                        )
                        .rounding(egui::Rounding::same(10.0))
                        .fill(apple_green),
                    )
                    .clicked()
                {
                    self.start_quick_pass();
                }

                ui.add_space(10.0);

                // Grouped macOS Source List Navigation
                let nav_groups: [(&str, &[(Tab, &str)]); 3] = [
                    (
                        "TỔNG QUAN",
                        &[
                            (Tab::Launcher, "⊞  Bảng điều khiển"),
                            (Tab::WinPeShell, "▤  WinPE Shell · Wi-Fi · Tệp"),
                            (Tab::Report, "☰  Xuất Biên bản"),
                        ],
                    ),
                    (
                        "PHẦN CỨNG & HIỆU NĂNG",
                        &[
                            (Tab::ProDiag, "◈  MAIN · VGA · PSU · Tản"),
                            (Tab::Hardware, "◉  Thông số Phần cứng"),
                            (Tab::Stress, "⚡  Stress CPU & RAM 3 vòng"),
                            (Tab::Disk, "▦  Đo tốc độ SSD (Thật)"),
                            (Tab::Peripherals, "⌨  Màn · Phím · Chuột · Loa"),
                        ],
                    ),
                    (
                        "TRIỂN KHAI & CỨU HỘ",
                        &[
                            (Tab::NetDeploy, "☁  Cài Win Online & LAN"),
                            (Tab::Downloader, "↓  Tải Hệ điều hành"),
                            (Tab::UsbBoot, "▣  Quản lý USB Boot"),
                            (Tab::Rescue, "✚  Cứu hộ & Sửa Boot"),
                        ],
                    ),
                ];

                egui::ScrollArea::vertical()
                    .id_salt("sidebar_nav_scroll")
                    .max_height(ui.available_height() - 122.0)
                    .show(ui, |ui| {
                        for (g_idx, (group_title, items)) in nav_groups.iter().enumerate() {
                            if g_idx > 0 {
                                ui.add_space(8.0);
                            }
                            ui.label(
                                egui::RichText::new(*group_title)
                                    .size(10.5)
                                    .strong()
                                    .weak(),
                            );
                            ui.add_space(2.0);
                            for &(tab, label) in *items {
                                let selected = self.active_tab == tab;
                                let btn = egui::Button::new(
                                    egui::RichText::new(label)
                                        .size(13.0)
                                        .color(if selected {
                                            egui::Color32::WHITE
                                        } else {
                                            ui.visuals().text_color()
                                        }),
                                )
                                .rounding(egui::Rounding::same(8.0))
                                .stroke(egui::Stroke::NONE)
                                .fill(if selected {
                                    apple_blue
                                } else {
                                    egui::Color32::TRANSPARENT
                                });
                                if ui.add_sized([204.0, 30.0], btn).clicked() {
                                    self.active_tab = tab;
                                }
                            }
                        }
                    });

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    // Apple Segmented Appearance Toggle (Sáng | Tối)
                    ui.columns(2, |cols| {
                        let light_sel = !self.dark_mode;
                        let dark_sel = self.dark_mode;
                        if cols[0]
                            .add_sized(
                                [98.0, 26.0],
                                egui::Button::new(
                                    egui::RichText::new("Sáng").size(12.0).color(if light_sel {
                                        egui::Color32::WHITE
                                    } else {
                                        cols[0].visuals().text_color()
                                    }),
                                )
                                .fill(if light_sel {
                                    apple_blue
                                } else {
                                    egui::Color32::TRANSPARENT
                                }),
                            )
                            .clicked()
                            && self.dark_mode
                        {
                            self.dark_mode = false;
                            apply_app_style(ctx, false);
                        }
                        if cols[1]
                            .add_sized(
                                [98.0, 26.0],
                                egui::Button::new(
                                    egui::RichText::new("Tối").size(12.0).color(if dark_sel {
                                        egui::Color32::WHITE
                                    } else {
                                        cols[1].visuals().text_color()
                                    }),
                                )
                                .fill(if dark_sel {
                                    apple_blue
                                } else {
                                    egui::Color32::TRANSPARENT
                                }),
                            )
                            .clicked()
                            && !self.dark_mode
                        {
                            self.dark_mode = true;
                            apply_app_style(ctx, true);
                        }
                    });

                    let upd_status = self.updater.status();
                    if !upd_status.is_empty() {
                        ui.label(egui::RichText::new(upd_status).size(11.0).weak());
                    }
                    if self.updater.is_busy() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Đang kiểm tra...");
                        });
                    } else if ui
                        .add_sized(
                            [208.0, 27.0],
                            egui::Button::new(egui::RichText::new("↓  Cập nhật nhanh (~2 MB)").size(12.0)),
                        )
                        .clicked()
                    {
                        self.updater.check_and_download_async();
                    }

                    ui.separator();
                    let s = &self.probe.snapshot;
                    let ram_pct = if s.ram_total_gb > 0.0 {
                        (s.ram_used_gb / s.ram_total_gb) as f32
                    } else {
                        0.0
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "CPU {:.0}%  ·  RAM {:.1}/{:.0} GB",
                            s.cpu_usage_pct, s.ram_used_gb, s.ram_total_gb
                        ))
                        .size(11.5)
                        .weak(),
                    );
                    ui.add(
                        egui::ProgressBar::new((s.cpu_usage_pct / 100.0).clamp(0.0, 1.0))
                            .desired_height(4.0)
                            .fill(if s.cpu_usage_pct > 85.0 {
                                egui::Color32::from_rgb(255, 69, 58)
                            } else {
                                apple_blue
                            }),
                    );
                    ui.add(
                        egui::ProgressBar::new(ram_pct.clamp(0.0, 1.0))
                            .desired_height(4.0)
                            .fill(if ram_pct > 0.85 {
                                egui::Color32::from_rgb(255, 159, 10)
                            } else {
                                apple_green
                            }),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(20.0, 16.0)),
            )
            .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                Tab::Launcher => self.ui_launcher(ui),
                Tab::WinPeShell => self.ui_winpe_shell(ui),
                Tab::ProDiag => self.ui_pro_diag(ctx, ui),
                Tab::Downloader => self.ui_downloader(ui),
                Tab::UsbBoot => self.ui_usb_boot(ui),
                Tab::NetDeploy => self.ui_net_deploy(ui),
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

impl TechKitApp {
    fn ui_launcher(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Bảng điều khiển TechKit Pro").size(22.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Quét lại Tools").clicked() {
                    self.launcher = ToolLauncher::discover();
                }
            });
        });
        ui.label(
            egui::RichText::new("Bộ công cụ chẩn đoán phần cứng, triển khai hệ điều hành & cứu hộ đa nền tảng thuần Rust.")
                .weak(),
        );
        ui.add_space(10.0);

        // Apple Glass Metric Tiles (Live CPU · RAM · Disks · OS)
        let snap = self.probe.snapshot.clone();
        let tile_bg = if self.dark_mode {
            egui::Color32::from_rgb(38, 38, 41)
        } else {
            egui::Color32::WHITE
        };
        let tile_stroke = if self.dark_mode {
            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24))
        } else {
            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(0, 0, 0, 18))
        };
        ui.columns(4, |cols| {
            let tiles = [
                ("CPU TẢI", format!("{:.0}%", snap.cpu_usage_pct), format!("{} luồng", snap.cpu_threads)),
                ("BỘ NHỚ RAM", format!("{:.1} GB", snap.ram_used_gb), format!("Tổng {:.0} GB", snap.ram_total_gb)),
                ("Ổ ĐĨA PHÁT HIỆN", format!("{}", snap.disks.len()), "Sẵn sàng kiểm tra".to_string()),
                ("HỆ ĐIỀU HÀNH", snap.os_name.clone(), format!("Uptime {:.1}h", snap.uptime_hours)),
            ];
            for (idx, (k, v, sub)) in tiles.into_iter().enumerate() {
                egui::Frame::none()
                    .fill(tile_bg)
                    .stroke(tile_stroke)
                    .rounding(egui::Rounding::same(12.0))
                    .inner_margin(egui::Margin::symmetric(14.0, 11.0))
                    .show(&mut cols[idx], |ui| {
                        ui.label(egui::RichText::new(k).size(10.5).strong().weak());
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new(v).size(20.0).strong());
                        ui.label(egui::RichText::new(sub).size(11.5).weak());
                    });
            }
        });
        ui.add_space(12.0);

        ui.label(
            egui::RichText::new("Chức năng tích hợp sẵn (100% thuần Rust)")
                .strong()
                .size(15.0)
                .color(egui::Color32::from_rgb(10, 132, 255)),
        );
        ui.add_space(6.0);

        let builtin_cards = [
            (Tab::Hardware, "Thông số Phần cứng", "Quét CPU, RAM, Ổ đĩa, Mainboard, Serial, Độ chai Pin, BitLocker"),
            (Tab::Stress, "Stress CPU & Quét RAM", "Tải đa luồng hẹn giờ + biểu đồ realtime + quét RAM 3 vòng"),
            (Tab::Disk, "Đo tốc độ SSD thật", "Đo Sequential & Random 4K IOPS (Unbuffered I/O không ảo cache)"),
            (Tab::Peripherals, "Test Ngoại vi Offline", "Màn hình 6 màu, Bàn phím, Chuột (Hz & double-click), Loa Trái/Phải"),
            (Tab::Downloader, "Tải Hệ điều hành", "Tải bộ cài Windows 10/11, Office, Ubuntu, Fedora chính chủ"),
            (Tab::UsbBoot, "Quản lý USB Boot", "Nhận diện USB, quản lý & chép nhanh file ISO vào USB Boot"),
            (Tab::Report, "Xuất Biên bản", "Tự chấm ĐẠT/LỖI, xuất biên bản HTML in A4/PDF + JSON"),
            (Tab::Rescue, "Cứu hộ & Sửa Boot", "Sao lưu dữ liệu khách, sửa Boot, Key/Wi-Fi, MBR→GPT"),
        ];

        let mut next_tab: Option<Tab> = None;
        egui::Grid::new("khc_builtin_grid")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                for (i, (tab, title, desc)) in builtin_cards.iter().enumerate() {
                    let card_bg = if self.dark_mode {
                        egui::Color32::from_rgb(30, 41, 59)
                    } else {
                        egui::Color32::WHITE
                    };
                    egui::Frame::none()
                        .fill(card_bg)
                        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(51, 65, 85)))
                        .rounding(8.0)
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.set_min_size(egui::vec2(410.0, 66.0));
                            ui.set_max_width(410.0);
                            ui.horizontal(|ui| {
                                ui.strong(*title);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("Mở").color(egui::Color32::WHITE),
                                            )
                                            .fill(egui::Color32::from_rgb(9, 88, 217)),
                                        )
                                        .clicked()
                                    {
                                        next_tab = Some(*tab);
                                    }
                                });
                            });
                            ui.label(egui::RichText::new(*desc).small().weak());
                        });
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });

        if let Some(t) = next_tab {
            self.active_tab = t;
        }

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(6.0);
        ui.strong("Công cụ mở rộng (tự quét từ thư mục Tools):");
        ui.label(egui::RichText::new(&self.launcher.last_status).small().weak());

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

    fn ui_downloader(&mut self, ui: &mut egui::Ui) {
        ui.heading("Tải Hệ điều hành chính chủ (Windows / Office / Linux)");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Thư mục lưu file tải về:");
            ui.text_edit_singleline(&mut self.downloader.save_dir);
            if self.downloader.is_running() {
                ui.spinner();
            }
        });
        ui.label(egui::RichText::new(self.downloader.status()).color(egui::Color32::from_rgb(96, 165, 250)));
        ui.add_space(8.0);

        let mut trigger_idx: Option<usize> = None;
        for cat in ["Hệ điều hành Windows & Office", "Hệ điều hành Linux"] {
            ui.label(egui::RichText::new(cat).strong().size(15.0));
            ui.add_space(4.0);
            egui::Grid::new(format!("dl_{cat}"))
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    let mut col = 0;
                    for (idx, item) in self.downloader.items.iter().enumerate() {
                        if item.category != cat {
                            continue;
                        }
                        let card_bg = if self.dark_mode {
                            egui::Color32::from_rgb(30, 41, 59)
                        } else {
                            egui::Color32::WHITE
                        };
                        egui::Frame::none()
                            .fill(card_bg)
                            .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(51, 65, 85)))
                            .rounding(8.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.set_min_size(egui::vec2(410.0, 68.0));
                                ui.set_max_width(410.0);
                                ui.horizontal(|ui| {
                                    ui.strong(item.name);
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let btn_lbl = if item.kind == DownloadKind::OpenBrowser {
                                            "Mở trang chính chủ"
                                        } else {
                                            "Tải về"
                                        };
                                        if ui
                                            .add_enabled(
                                                !self.downloader.is_running() || item.kind == DownloadKind::OpenBrowser,
                                                egui::Button::new(egui::RichText::new(btn_lbl).color(egui::Color32::WHITE))
                                                    .fill(egui::Color32::from_rgb(9, 88, 217)),
                                            )
                                            .clicked()
                                        {
                                            trigger_idx = Some(idx);
                                        }
                                    });
                                });
                                ui.label(egui::RichText::new(item.desc).small().weak());
                            });
                        col += 1;
                        if col % 2 == 0 {
                            ui.end_row();
                        }
                    }
                });
            ui.add_space(8.0);
        }
        if let Some(idx) = trigger_idx {
            self.downloader.trigger_item(idx);
        }
    }

    fn ui_usb_boot(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Quản lý USB Boot & Kho ISO");
            if ui.button("Quét lại USB & Kho ISO").clicked() {
                self.usb_boot.refresh_all();
            }
            if self.usb_boot.is_running() {
                ui.spinner();
            }
        });
        ui.label(egui::RichText::new(self.usb_boot.status()).color(egui::Color32::from_rgb(96, 165, 250)));
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.strong("1. Ổ USB đang cắm trên máy:");
            if self.usb_boot.usb_drives.is_empty() {
                ui.label("Không tìm thấy ổ USB Removable nào. Cắm USB rồi bấm Quét lại.");
            } else {
                let mut changed = false;
                for (idx, u) in self.usb_boot.usb_drives.iter().enumerate() {
                    let tag = if u.is_boot_usb { " [USB Boot]" } else { "" };
                    let lbl = format!(
                        "{} ({}){} — {} — Trống {:.1} GB / {:.1} GB",
                        u.letter, u.label, tag, u.fs, u.free_gb, u.total_gb
                    );
                    if ui.radio_value(&mut self.usb_boot.selected_usb_idx, idx, lbl).changed() {
                        changed = true;
                    }
                }
                if changed {
                    self.usb_boot.refresh_usb_isos();
                }
            }
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("2. File ISO hiện đang có trên USB:");
            let mut del_idx: Option<usize> = None;
            if self.usb_boot.usb_isos.is_empty() {
                ui.label("Chưa có file .iso/.wim nào trên gốc USB này.");
            } else {
                for (i, iso) in self.usb_boot.usb_isos.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("• {} ({:.2} GB)", iso.name, iso.size_gb));
                        if ui.button("Xóa khỏi USB").clicked() {
                            del_idx = Some(i);
                        }
                    });
                }
            }
            if let Some(i) = del_idx {
                self.usb_boot.delete_usb_iso(i);
            }
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.strong("3. Kho ISO trên máy:");
                ui.text_edit_singleline(&mut self.usb_boot.iso_repo_dir);
                if ui.button("Quét kho").clicked() {
                    self.usb_boot.refresh_all();
                }
            });
            let mut copy_idx: Option<usize> = None;
            if self.usb_boot.repo_isos.is_empty() {
                ui.label("Không tìm thấy file .iso nào trong thư mục này.");
            } else {
                for (i, iso) in self.usb_boot.repo_isos.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("• {} ({:.2} GB)", iso.name, iso.size_gb));
                        if ui
                            .add_enabled(
                                !self.usb_boot.is_running() && !self.usb_boot.usb_drives.is_empty(),
                                egui::Button::new("Chép vào USB"),
                            )
                            .clicked()
                        {
                            copy_idx = Some(i);
                        }
                    });
                }
            }
            if let Some(i) = copy_idx {
                self.usb_boot.copy_iso_to_usb_async(i);
            }
        });
    }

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
            ui.add_space(4.0);
            // Visual Full 104-Key Keyboard Matrix (tested keys turn green)
            let rows: [&[(&str, &str)]; 6] = [
                &[
                    ("Esc", "Escape"), ("F1", "F1"), ("F2", "F2"), ("F3", "F3"), ("F4", "F4"),
                    ("F5", "F5"), ("F6", "F6"), ("F7", "F7"), ("F8", "F8"), ("F9", "F9"),
                    ("F10", "F10"), ("F11", "F11"), ("F12", "F12"), ("Ins", "Insert"), ("Del", "Delete"),
                ],
                &[
                    ("`", "Backtick"), ("1", "Num1"), ("2", "Num2"), ("3", "Num3"), ("4", "Num4"),
                    ("5", "Num5"), ("6", "Num6"), ("7", "Num7"), ("8", "Num8"), ("9", "Num9"),
                    ("0", "Num0"), ("-", "Minus"), ("=", "Equals"), ("Bksp", "Backspace"), ("Home", "Home"),
                ],
                &[
                    ("Tab", "Tab"), ("Q", "Q"), ("W", "W"), ("E", "E"), ("R", "R"),
                    ("T", "T"), ("Y", "Y"), ("U", "U"), ("I", "I"), ("O", "O"),
                    ("P", "P"), ("[", "OpenBracket"), ("]", "CloseBracket"), ("Enter", "Enter"), ("End", "End"),
                ],
                &[
                    ("A", "A"), ("S", "S"), ("D", "D"), ("F", "F"), ("G", "G"),
                    ("H", "H"), ("J", "J"), ("K", "K"), ("L", "L"), (";", "Semicolon"),
                    ("'", "Quote"), ("PgUp", "PageUp"), ("PgDn", "PageDown"),
                ],
                &[
                    ("Z", "Z"), ("X", "X"), ("C", "C"), ("V", "V"), ("B", "B"),
                    ("N", "N"), ("M", "M"), (",", "Comma"), (".", "Period"), ("/", "Slash"),
                    ("Space", "Space"), ("←", "ArrowLeft"), ("↑", "ArrowUp"), ("↓", "ArrowDown"), ("→", "ArrowRight"),
                ],
                &[
                    ("Num7", "Num7"), ("Num8", "Num8"), ("Num9", "Num9"), ("Num4", "Num4"),
                    ("Num5", "Num5"), ("Num6", "Num6"), ("Num1", "Num1"), ("Num2", "Num2"),
                    ("Num3", "Num3"), ("Num0", "Num0"), ("+", "Plus"),
                ],
            ];
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for &(label, key_id) in row {
                        let tested = self.peripherals.pressed_keys.contains(key_id);
                        let fill = if tested {
                            egui::Color32::from_rgb(22, 163, 74)
                        } else {
                            egui::Color32::from_rgb(45, 55, 72)
                        };
                        let w = if label.len() > 2 { 52.0 } else { 32.0 };
                        let (r, _) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 4.0, fill);
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(11.5),
                            egui::Color32::WHITE,
                        );
                    }
                });
            }
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.strong("3. Test Chuột (Double-Click lỗi <80ms · Polling Rate Hz · Mắt đọc Sensor Pad)");
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(580.0, 110.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 6.0, egui::Color32::from_rgb(15, 23, 42));
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(59, 130, 246)),
            );
            // Draw sensor tracking trail
            let trail = &self.peripherals.mouse_trail;
            if trail.len() >= 2 {
                for idx in 1..trail.len() {
                    let a = trail[idx - 1];
                    let b = trail[idx];
                    if rect.contains(a) && rect.contains(b) {
                        ui.painter().line_segment(
                            [a, b],
                            egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(34, 197, 94)),
                        );
                    }
                }
            }
            ui.painter().text(
                egui::pos2(rect.center().x, rect.top() + 14.0),
                egui::Align2::CENTER_CENTER,
                "Rê chuột vòng tròn để soi nét mắt đọc & đo Hz · Bấm Trái/Phải/Giữa hoặc Cuộn",
                egui::FontId::proportional(12.5),
                egui::Color32::LIGHT_GRAY,
            );
            if resp.hovered() {
                ctx.input(|i| {
                    if i.pointer.delta().length_sq() > 0.0 {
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
        ui.heading("Xuất Biên Bản Kiểm Tra Phần Cứng");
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
                pro_diag: {
                    let main_rep = self.pro_diag.main_report();
                    let driver_err_cnt = main_rep.matches("[LOI Code").count();
                    let bl_on = self.probe.snapshot.deep_wmi_report.contains("CANH BAO");
                    ProDiagReportSummary {
                        main_driver_report: main_rep,
                        smart_report: self.pro_diag.smart_report(),
                        net_report: self.pro_diag.net_report(),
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
        ui.heading("Cứu hộ · Sửa Boot · Đọc Key/Wi-Fi · Phân vùng MBR→GPT · Tối ưu sau cài Win");
        ui.add_space(8.0);

        // 1) Backup + OEM Key & Wi-Fi Password Exporter
        ui.group(|ui| {
            ui.strong("1. Sao lưu dữ liệu khách & Lấy Key OEM Mainboard + Mật khẩu Wi-Fi đã lưu");
            ui.horizontal(|ui| {
                ui.label("Thư mục đích (USB/ổ ngoài):");
                ui.add_sized(
                    [260.0, 24.0],
                    egui::TextEdit::singleline(&mut self.rescue.backup_dest),
                );
                if self.rescue.is_running() {
                    ui.spinner();
                    ui.label("Đang xử lý...");
                } else {
                    if ui.button("Sao lưu Desktop/Docs/Downloads").clicked() {
                        self.rescue.start_backup_async();
                    }
                    if ui.button("Lấy Key OEM & Pass Wi-Fi").clicked() {
                        self.rescue.start_export_key_wifi_async();
                    }
                }
            });
        });

        ui.add_space(8.0);

        // 2) Boot Repair & System File Repair (DISM + SFC)
        ui.group(|ui| {
            ui.strong("2. Sửa lỗi không vào được Win (Boot Repair UEFI/Legacy · DISM · SFC)");
            ui.horizontal(|ui| {
                ui.label("Ổ Windows:");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.rescue.boot_win_drive),
                );
                ui.label("Ổ EFI (trống nếu tự tìm):");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.rescue.boot_efi_drive),
                );
                if !self.rescue.is_running() {
                    if ui.button("Sửa Boot Windows (bcdboot)").clicked() {
                        self.rescue.start_boot_repair_async();
                    }
                    if ui.button("Sửa lỗi Win (DISM + SFC)").clicked() {
                        self.rescue.start_sfc_dism_async();
                    }
                }
            });
        });

        ui.add_space(8.0);

        // 3) Disk & Partition Manager + MBR2GPT + Quick Format
        ui.group(|ui| {
            ui.strong("3. Quản lý Phân vùng · Chuyển MBR → GPT (0 mất dữ liệu) · Format nhanh");
            ui.horizontal(|ui| {
                if !self.rescue.is_running() && ui.button("Quét Ổ đĩa & Phân vùng").clicked() {
                    self.rescue.start_list_partitions_async();
                }
                ui.label("Disk #:");
                ui.add(egui::DragValue::new(&mut self.rescue.mbr2gpt_disk).range(0..=32));
                if !self.rescue.is_running() {
                    if ui.button("Kiểm tra MBR→GPT").clicked() {
                        self.rescue.start_mbr2gpt_async(false);
                    }
                    if ui
                        .add_enabled(
                            self.rescue.confirm_disk_op,
                            egui::Button::new("Chuyển MBR→GPT"),
                        )
                        .clicked()
                    {
                        self.rescue.start_mbr2gpt_async(true);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Format ổ (trừ C:):");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.rescue.format_drive),
                );
                ui.label("Chuẩn (NTFS/exFAT/FAT32):");
                ui.add_sized(
                    [72.0, 24.0],
                    egui::TextEdit::singleline(&mut self.rescue.format_fs),
                );
                if !self.rescue.is_running()
                    && ui
                        .add_enabled(
                            self.rescue.confirm_disk_op,
                            egui::Button::new("Format nhanh"),
                        )
                        .clicked()
                {
                    self.rescue.start_quick_format_async();
                }
            });
            ui.checkbox(
                &mut self.rescue.confirm_disk_op,
                "Xác nhận cho phép thao tác ghi/Format/Chuyển đổi ổ đĩa",
            );
        });

        ui.add_space(8.0);

        // 4) Post-Install Windows Optimizer + Windows Admin Shortcuts
        ui.group(|ui| {
            ui.strong("4. Tối ưu 1 chạm sau cài Win & Lối tắt quản trị");
            ui.horizontal_wrapped(|ui| {
                if !self.rescue.is_running()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Tối ưu Windows sau cài (1 chạm)")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(egui::Color32::from_rgb(22, 163, 74)),
                        )
                        .clicked()
                {
                    self.rescue.start_post_install_optimize_async();
                }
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
        ui.monospace(self.rescue.last_output());
    }

    fn ui_winpe_shell(&mut self, ui: &mut egui::Ui) {
        ui.heading("WinPE Desktop Shell · Kết nối Wi-Fi · Quản lý Tệp · Cứu dữ liệu khách");
        ui.add_space(6.0);

        // 1) Quick WinPE Taskbar
        ui.group(|ui| {
            ui.strong("1. Thanh tác vụ nhanh WinPE (Thay thế Start Menu & Taskbar)");
            ui.horizontal_wrapped(|ui| {
                if !self.winpe_shell.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Nạp nóng Driver từ USB")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(egui::Color32::from_rgb(9, 88, 217)),
                        )
                        .clicked()
                {
                    self.winpe_shell.hot_load_usb_drivers_async();
                }
                if ui.button("CMD Admin").clicked() {
                    self.rescue.open_tool("cmd", &["/c", "start", "cmd"]);
                }
                if ui.button("Notepad").clicked() {
                    self.rescue.open_tool("notepad", &[]);
                }
                if ui.button("Task Manager").clicked() {
                    self.rescue.open_tool("taskmgr", &[]);
                }
                if ui.button("Khởi động lại").clicked() {
                    self.winpe_shell.power_action(true);
                }
                if ui.button("Tắt máy").clicked() {
                    self.winpe_shell.power_action(false);
                }
            });
        });

        ui.add_space(8.0);

        // 2) Built-in Wi-Fi Connector GUI
        ui.group(|ui| {
            ui.strong("2. Kết nối Wi-Fi trực quan (Hoạt động ngay trong WinPE & Windows)");
            ui.horizontal(|ui| {
                if self.winpe_shell.is_busy() {
                    ui.spinner();
                } else if ui.button("Quét Wi-Fi").clicked() {
                    self.winpe_shell.scan_wifi_async();
                }
                ui.label("SSID:");
                ui.add_sized(
                    [160.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.selected_ssid),
                );
                ui.label("Mật khẩu:");
                ui.add_sized(
                    [150.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.wifi_password).password(true),
                );
                if !self.winpe_shell.is_busy() && ui.button("Kết nối Wi-Fi").clicked() {
                    self.winpe_shell.connect_wifi_async();
                }
            });
            let wifis = self.winpe_shell.wifi_list();
            if !wifis.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for w in wifis {
                        let lbl = format!("{} ({} · {})", w.ssid, w.signal, w.auth);
                        if ui.button(lbl).clicked() {
                            self.winpe_shell.selected_ssid = w.ssid;
                        }
                    }
                });
            }
        });

        ui.add_space(8.0);

        // 3) Customer Document/Photo Quick Recovery Scanner
        ui.group(|ui| {
            ui.strong("3. Quét & Cứu nhanh Tài liệu / Ảnh khách hàng (.docx · .xlsx · .pdf · .jpg · .mp4)");
            ui.horizontal(|ui| {
                ui.label("Quét từ:");
                ui.add_sized(
                    [180.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.scan_root),
                );
                ui.label("Chép cứu sang:");
                ui.add_sized(
                    [180.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.recover_dest),
                );
                if !self.winpe_shell.is_busy() {
                    if ui.button("Quét thử").clicked() {
                        self.winpe_shell.scan_customer_data_async(false);
                    }
                    if ui.button("Quét & Chép cứu sang USB").clicked() {
                        self.winpe_shell.scan_customer_data_async(true);
                    }
                }
            });
            let rec_cnt = self.winpe_shell.recovered_count();
            if rec_cnt > 0 {
                ui.label(format!("Đã phát hiện {} tệp quan trọng.", rec_cnt));
            }
        });

        ui.add_space(8.0);

        // 4) Built-in Rust File Manager (Replaces Explorer in WinPE)
        ui.group(|ui| {
            ui.strong("4. Trình quản lý Tệp (Thuần Rust – Mở/Chép/Dán/Tạo thư mục ngay trong WinPE)");
            ui.horizontal(|ui| {
                let quick_roots: Vec<String> = if cfg!(target_os = "windows") {
                    vec!["C:\\".into(), "D:\\".into(), "H:\\".into(), "X:\\".into()]
                } else if cfg!(target_os = "macos") {
                    let h = std::env::var("HOME").unwrap_or_else(|_| "/Users".into());
                    vec!["/".into(), h, "/Volumes".into()]
                } else {
                    let h = std::env::var("HOME").unwrap_or_else(|_| "/home".into());
                    vec!["/".into(), h, "/media".into(), "/mnt".into()]
                };
                for drv in quick_roots {
                    if std::path::Path::new(&drv).exists() && ui.button(&drv).clicked() {
                        self.winpe_shell.navigate_to(std::path::PathBuf::from(drv));
                    }
                }
                if ui.button("Lên 1 cấp").clicked() {
                    self.winpe_shell.navigate_up();
                }
                ui.add_sized(
                    [260.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.current_dir),
                );
                if ui.button("Mở").clicked() {
                    self.winpe_shell.refresh_dir();
                }
                if self.winpe_shell.copy_source.is_some() && ui.button("Dán vào đây").clicked() {
                    self.winpe_shell.paste_copied_here();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Tạo thư mục mới:");
                ui.add_sized(
                    [180.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.new_folder_name),
                );
                if ui.button("Tạo").clicked() {
                    self.winpe_shell.create_folder();
                }
            });
            ui.separator();
            let entries = self.winpe_shell.entries.clone();
            egui::ScrollArea::vertical()
                .id_salt("khc_fm_scroll")
                .max_height(210.0)
                .show(ui, |ui| {
                    for ent in entries.iter().take(150) {
                        ui.horizontal(|ui| {
                            let tag = if ent.is_dir { "[DIR]" } else { "[FILE]" };
                            let size_str = if ent.is_dir {
                                String::new()
                            } else {
                                format!(" ({:.1} KB)", ent.size_bytes as f64 / 1024.0)
                            };
                            if ui.button(format!("{tag} {}{size_str}", ent.name)).clicked() {
                                self.winpe_shell.open_entry(ent);
                            }
                            if ui.small_button("Chép").clicked() {
                                self.winpe_shell.copy_source = Some(ent.path.clone());
                            }
                        });
                    }
                });
        });

        ui.add_space(6.0);
        ui.label(self.winpe_shell.status());
    }

    fn ui_pro_diag(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.heading("Phòng Lab Chuyên Sâu: MAIN · CPU · VGA · RAM · SSD SMART · PSU · Tản · Mạng");
        ui.add_space(8.0);

        // 1) PSU & Cooler Combined Full-System Stress
        ui.group(|ui| {
            ui.strong("1. Test Nguồn (PSU) & Tản Nhiệt Tổng Lực (CPU 100% + VGA 3D + RAM)");
            let th = self.pro_diag.thermal_snapshot();
            ui.horizontal(|ui| {
                if self.pro_diag.psu_combo_active {
                    let stop_btn = egui::Button::new(
                        egui::RichText::new(format!(
                            "Dừng Test PSU & Tản ({}s)",
                            self.pro_diag.psu_elapsed_secs()
                        ))
                        .strong()
                        .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(220, 38, 38));
                    if ui.add(stop_btn).clicked() {
                        self.pro_diag.psu_combo_active = false;
                        self.pro_diag.psu_combo_start = None;
                        self.pro_diag.gpu_stress_active = false;
                        self.pro_diag.gpu_start = None;
                        self.stress.stop_cpu();
                    }
                } else {
                    let start_btn = egui::Button::new(
                        egui::RichText::new("Bật Tải Tổng Lực (PSU + Tản nhiệt)")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(234, 88, 12));
                    if ui.add(start_btn).clicked() {
                        self.pro_diag.psu_combo_active = true;
                        self.pro_diag.psu_combo_start = Some(Instant::now());
                        self.pro_diag.gpu_extreme_mode = true;
                        self.pro_diag.gpu_stress_active = true;
                        self.pro_diag.gpu_start = Some(Instant::now());
                        self.stress.duration_limit_secs = 0;
                        self.stress.start_cpu();
                    }
                }
                ui.label(format!("Nhiệt độ hệ thống: {}", th.note));
            });
            ui.label(
                egui::RichText::new(
                    "Mẹo thợ: Chạy 5–10 phút để ép PSU kéo dòng tối đa. Nếu máy tự sập nguồn -> lỗi PSU; nếu nhiệt vượt 90°C nhanh -> kiểm tra keo tản / bơm AIO / quạt.",
                )
                .small()
                .weak(),
            );
        });

        ui.add_space(8.0);

        // 2) VGA / GPU Real OpenGL GLSL Shader Stress & Live Telemetry
        ui.group(|ui| {
            let shader_tag = if self.gpu_shader.is_some() {
                "GLSL Hardware Shader (100% GPU Core)"
            } else {
                "Chế độ đồ họa cơ bản (WinPE)"
            };
            ui.strong(format!(
                "2. Test VGA / GPU – {shader_tag} · Nhiệt độ · Công suất Watt · Quạt"
            ));
            let gt = self.pro_diag.gpu_telemetry();
            if gt.available {
                ui.label(
                    egui::RichText::new(format!(
                        "{}  |  Nhiệt: {:.0}°C (Đỉnh {:.0}°C)  ·  Tải GPU: {}%  ·  Công suất: {:.1}W / {:.0}W  ·  Quạt: {}%  ·  VRAM: {}/{} MB  ·  Xung: {} MHz",
                        gt.name,
                        gt.temp_c,
                        gt.peak_temp_c,
                        gt.load_pct,
                        gt.power_w,
                        gt.power_limit_w,
                        gt.fan_pct,
                        gt.vram_used_mb,
                        gt.vram_total_mb,
                        gt.clock_mhz
                    ))
                    .strong()
                    .color(if gt.temp_c >= 85.0 {
                        egui::Color32::from_rgb(239, 68, 68)
                    } else {
                        egui::Color32::from_rgb(56, 189, 248)
                    }),
                );
            }
            ui.horizontal(|ui| {
                let lbl = if self.pro_diag.gpu_stress_active {
                    format!("Dừng VGA Stress ({}s)", self.pro_diag.gpu_elapsed_secs())
                } else {
                    "Chạy VGA Stress GLSL".to_string()
                };
                if ui.button(lbl).clicked() {
                    self.pro_diag.toggle_gpu_stress();
                }
                ui.checkbox(
                    &mut self.pro_diag.gpu_extreme_mode,
                    "Tải Cực Đại 100% TDP (140-step Raymarching + VRAM)",
                );
                if self.pro_diag.gpu_extreme_mode {
                    ui.label("VRAM:");
                    ui.add(
                        egui::DragValue::new(&mut self.gpu_vram_target_mb)
                            .range(0..=1024)
                            .speed(16)
                            .suffix(" MB"),
                    );
                }
                if self.pro_diag.gpu_stress_active {
                    ui.strong(format!(
                        "FPS: {:.1}  ·  Frame: {:.2} ms",
                        self.pro_diag.gpu_fps, self.pro_diag.gpu_frame_ms
                    ));
                }
            });

            if self.pro_diag.gpu_stress_active {
                self.pro_diag.tick_gpu_frame();
                let (rect, _) = ui.allocate_exact_size(egui::vec2(680.0, 230.0), egui::Sense::hover());
                if let Some(shader) = &self.gpu_shader {
                    let shader_arc = Arc::clone(shader);
                    let time_secs = self.pro_diag.gpu_phase;
                    let extreme = self.pro_diag.gpu_extreme_mode;
                    let vram_mb = self.gpu_vram_target_mb;
                    let cb = egui::PaintCallback {
                        rect,
                        callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                            if let Ok(mut r) = shader_arc.lock() {
                                r.paint(painter.gl(), time_secs, extreme, vram_mb);
                            }
                        })),
                    };
                    ui.painter().add(cb);
                } else {
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 6.0, egui::Color32::from_rgb(8, 12, 24));
                    let cx = rect.center().x;
                    let cy = rect.center().y;
                    let t = self.pro_diag.gpu_phase;
                    for r_i in 0..24 {
                        let u = (r_i as f32 / 24.0) * std::f32::consts::TAU + t * 0.4;
                        let stroke = egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(56, 189, 248));
                        let mut prev: Option<egui::Pos2> = None;
                        for s_i in 0..=20 {
                            let v = (s_i as f32 / 20.0) * std::f32::consts::TAU + t;
                            let x3 = (60.0 + 26.0 * v.cos()) * u.cos();
                            let y3 = (60.0 + 26.0 * v.cos()) * u.sin();
                            let z3 = 26.0 * v.sin();
                            let rx = x3 * t.cos() - z3 * t.sin();
                            let rz = x3 * t.sin() + z3 * t.cos() + 180.0;
                            let scale = 220.0 / rz.max(40.0);
                            let p = egui::pos2(cx + rx * scale * 1.4, cy + y3 * scale * 0.85);
                            if let Some(p0) = prev {
                                painter.line_segment([p0, p], stroke);
                            }
                            prev = Some(p);
                        }
                    }
                }
            }
        });

        ui.add_space(8.0);

        // 3) CPU Single/Multi Benchmark + RAM Bandwidth
        ui.group(|ui| {
            ui.strong("3. Chấm Điểm Hiệu Năng CPU (Đơn nhân / Đa nhân) & Băng thông RAM (GB/s)");
            ui.horizontal(|ui| {
                if self.pro_diag.is_benching_cpu_ram() {
                    ui.spinner();
                    ui.label("Đang chấm điểm...");
                } else if ui.button("Chấm điểm CPU & RAM (~2 giây)").clicked() {
                    self.pro_diag.start_cpu_ram_bench(self.probe.snapshot.cpu_threads);
                }
            });
            ui.label(self.pro_diag.bench_status());
        });

        ui.add_space(8.0);

        // 4) MAIN + Driver Error Scanner + 1-Click Auto-Install Missing Drivers
        ui.group(|ui| {
            ui.strong("4. Kiểm tra MAIN · BIOS · TPM 2.0 · Secure Boot · Lỗi Driver (Code 43/28) · USB · Camera/Mic");
            ui.horizontal(|ui| {
                if self.pro_diag.is_scanning_main() {
                    ui.spinner();
                    ui.label("Đang quét...");
                } else if ui.button("Quét MAIN & Lỗi Driver").clicked() {
                    self.pro_diag.start_main_driver_scan();
                }
                if self.pro_diag.is_installing_drivers() {
                    ui.spinner();
                    ui.label("Đang tải & cài driver Microsoft...");
                } else if ui
                    .button("Tự cài Driver thiếu (Microsoft Update)")
                    .clicked()
                {
                    self.pro_diag.start_auto_install_drivers();
                }
            });
            ui.label(self.pro_diag.driver_install_status());
            ui.monospace(self.pro_diag.main_report());
        });

        ui.add_space(8.0);

        // 5) SSD SMART Reliability + 6) Network Diagnostics
        ui.columns(2, |cols| {
            cols[0].group(|ui| {
                ui.strong("5. Sức khỏe SMART SSD/HDD (Nhiệt độ · % Mòn · Lỗi)");
                if self.pro_diag.is_scanning_smart() {
                    ui.spinner();
                } else if ui.button("Quét SMART SSD/HDD").clicked() {
                    self.pro_diag.start_smart_scan();
                }
                ui.monospace(self.pro_diag.smart_report());
            });
            cols[1].group(|ui| {
                ui.strong("6. Test Mạng LAN / Wi-Fi (Link Speed · Ping · Jitter)");
                if self.pro_diag.is_scanning_net() {
                    ui.spinner();
                } else if ui.button("Kiểm tra Mạng LAN/Wi-Fi").clicked() {
                    self.pro_diag.start_network_test();
                }
                ui.monospace(self.pro_diag.net_report());
            });
        });
    }

    fn ui_net_deploy(&mut self, ui: &mut egui::Ui) {
        ui.heading("Cài Windows Online & Máy chủ Boot LAN (Thuần Rust)");
        ui.label(
            egui::RichText::new(format!(
                "IP LAN máy này: {}  ·  Hỗ trợ cài Windows qua mạng từ WinPE hoặc chia sẻ ISO/PXE cho nhiều máy khách cùng lúc.",
                self.net_deploy.local_ips.join(", ")
            ))
            .weak(),
        );
        ui.add_space(10.0);

        // Section 1: LAN HTTP & PXE TFTP Server
        ui.group(|ui| {
            ui.strong("1. Máy chủ LAN (Phát ISO/WinPE cho máy khác tải hoặc boot qua dây mạng)");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Thư mục chia sẻ HTTP:");
                ui.add_sized([280.0, 24.0], egui::TextEdit::singleline(&mut self.net_deploy.http_root));
                ui.label("Cổng:");
                ui.add(egui::DragValue::new(&mut self.net_deploy.http_port).range(1024..=65535));
                let lbl = if self.net_deploy.is_http_running() {
                    "Dừng HTTP Server"
                } else {
                    "Bật HTTP Server"
                };
                if ui.button(lbl).clicked() {
                    self.net_deploy.toggle_http_server();
                }
            });
            ui.label(format!(
                "{}  (Lượt tải: {})",
                self.net_deploy.http_status(),
                self.net_deploy.http_hits()
            ));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Thư mục PXE TFTP:");
                ui.add_sized([280.0, 24.0], egui::TextEdit::singleline(&mut self.net_deploy.tftp_root));
                ui.label("UDP:");
                ui.add(egui::DragValue::new(&mut self.net_deploy.tftp_port).range(69..=65535));
                let lbl = if self.net_deploy.is_tftp_running() {
                    "Dừng PXE TFTP"
                } else {
                    "Bật PXE TFTP"
                };
                if ui.button(lbl).clicked() {
                    self.net_deploy.toggle_tftp_server();
                }
            });
            ui.label(format!(
                "{}  (Lượt boot PXE: {})",
                self.net_deploy.tftp_status(),
                self.net_deploy.tftp_hits()
            ));
        });

        ui.add_space(10.0);

        // Section 2: Online Windows Deploy (WinPE / Technician)
        ui.group(|ui| {
            ui.strong("2. Cài Windows Online trực tiếp lên ổ cứng (Chạy trong WinPE Pro)");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Nguồn ảnh (URL HTTP/HTTPS hoặc đường dẫn .esd/.wim):");
                ui.add_sized(
                    [420.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.image_source),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Ổ đĩa đích (Disk #):");
                ui.add(egui::DragValue::new(&mut self.net_deploy.target_disk).range(0..=32));
                ui.label("Edition Index:");
                ui.add(egui::DragValue::new(&mut self.net_deploy.edition_index).range(1..=12));
                ui.label("Tên máy:");
                ui.add_sized(
                    [120.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.computer_name),
                );
                if ui.button("Quét ổ đĩa").clicked() {
                    self.net_deploy.scan_disks_async();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Thư mục Driver offline (tùy chọn, VD X:\\KHC\\Drivers):");
                ui.add_sized(
                    [340.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.driver_dir),
                );
            });
            ui.checkbox(
                &mut self.net_deploy.enable_unattend,
                "Tự nạp Unattend.xml (bỏ qua đăng nhập Microsoft Account, đặt múi giờ Việt Nam)",
            );
            ui.checkbox(
                &mut self.net_deploy.enable_auto_driver,
                "Tự cài 100% Driver chính chủ (Microsoft Update + pnputil) ngay khi vào Win lần đầu",
            );
            ui.checkbox(
                &mut self.net_deploy.confirm_wipe,
                "Xác nhận xóa sạch ổ đĩa đích để chia lại chuẩn UEFI GPT (Bắt buộc trước khi cài thật)",
            );

            let disks = self.net_deploy.physical_disks();
            if !disks.is_empty() {
                ui.add_space(4.0);
                for d in disks {
                    let warn = if d.is_boot_or_usb {
                        " [USB / Đang Boot - TRÁNH CHỌN]"
                    } else {
                        " [Sẵn sàng cài]"
                    };
                    ui.label(format!(
                        "  Disk {} · {} · {:.1} GB · Bus: {}{}",
                        d.number, d.name, d.size_gb, d.bus_type, warn
                    ));
                }
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if self.net_deploy.is_deploy_running() {
                    ui.spinner();
                    ui.strong("Đang triển khai Windows...");
                } else {
                    if ui.button("Chạy thử kịch bản (Dry-Run an toàn)").clicked() {
                        self.net_deploy.start_online_deploy(true);
                    }
                    let deploy_btn = egui::Button::new(
                        egui::RichText::new("Bắt đầu Cài Windows Online")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(220, 38, 38));
                    if ui.add_enabled(self.net_deploy.confirm_wipe, deploy_btn).clicked() {
                        self.net_deploy.start_online_deploy(false);
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(self.net_deploy.deploy_status());
            let logs = self.net_deploy.deploy_log();
            if !logs.is_empty() {
                ui.separator();
                for line in logs {
                    ui.monospace(line);
                }
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 750.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(Arc::new(build_app_window_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "TechKit Pro v1.7.0 – Apple-Style Cross-Platform Hardware Lab",
        options,
        Box::new(|cc| Ok(Box::new(TechKitApp::new(cc)))),
    )
}
