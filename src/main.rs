#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod modules;
mod ui;

use eframe::egui;
use modules::disk_bench::DiskBenchState;
use modules::disk_forensics::DiskForensicsState;
use modules::downloader::DownloaderState;
use modules::gpu_shader::GpuShaderRenderer;
use modules::launcher::ToolLauncher;
use modules::net_deploy::NetDeployState;
use modules::offline_win::OfflineWinState;
use modules::partition_pro::PartitionProState;
use modules::peripherals::{PeripheralTester, SCREEN_COLORS};
use modules::platform::{default_user_dir, is_elevated};
use serde::{Deserialize, Serialize};
use modules::pro_diag::ProDiagState;
use modules::rescue::RescueState;
use modules::stress::StressController;
use modules::sysinfo_probe::HardwareProbe;
use modules::updater::SelfUpdater;
use modules::usb_boot::UsbBootState;
use modules::winpe_shell::WinPeShellState;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ui::theme::{apply_app_style, build_app_window_icon, load_vietnamese_fonts, palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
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
    Forensics,
    OfflineWin,
    Partition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickPassStage {
    Idle,
    RunningAll,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppSettings {
    dark_mode: bool,
    technician_name: String,
    report_dir: String,
    iso_repo_dir: String,
}

fn settings_file_path() -> std::path::PathBuf {
    std::path::PathBuf::from(default_user_dir(".khc-boot")).join("settings.json")
}

fn load_settings() -> Option<AppSettings> {
    let text = std::fs::read_to_string(settings_file_path()).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_settings(s: &AppSettings) {
    let path = settings_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(path, json);
    }
}

pub struct KhcBootApp {
    pub active_tab: Tab,
    pub dark_mode: bool,
    pub is_admin: bool,
    pub launcher: ToolLauncher,
    pub downloader: DownloaderState,
    pub usb_boot: UsbBootState,
    pub net_deploy: NetDeployState,
    pub pro_diag: ProDiagState,
    pub winpe_shell: WinPeShellState,
    pub updater: SelfUpdater,
    pub gpu_vram_target_mb: usize,
    pub gpu_shader: Option<Arc<Mutex<GpuShaderRenderer>>>,
    pub probe: HardwareProbe,
    last_refresh: Instant,
    pub stress: StressController,
    pub disk_bench: DiskBenchState,
    pub forensics: DiskForensicsState,
    pub offline_win: OfflineWinState,
    pub partition_pro: PartitionProState,
    pub peripherals: PeripheralTester,
    pub rescue: RescueState,
    quick_pass: QuickPassStage,
    pub customer_name: String,
    pub technician_name: String,
    pub device_serial: String,
    pub report_notes: String,
    pub report_dir: String,
    pub report_status: String,
    pub last_report_html: Option<String>,
}

impl KhcBootApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let saved = load_settings();
        let dark_mode = saved.as_ref().map(|s| s.dark_mode).unwrap_or(true);
        load_vietnamese_fonts(&cc.egui_ctx);
        apply_app_style(&cc.egui_ctx, dark_mode);

        let probe = HardwareProbe::new();
        let threads = probe.snapshot.cpu_threads.max(1);
        let default_report_dir = saved
            .as_ref()
            .map(|s| s.report_dir.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| default_user_dir("KHC Boot-Reports"));
        let technician_name = saved
            .as_ref()
            .map(|s| s.technician_name.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Kỹ thuật viên".to_string());
        let mut usb_boot = UsbBootState::default();
        if let Some(iso_dir) = saved
            .as_ref()
            .map(|s| s.iso_repo_dir.clone())
            .filter(|s| !s.trim().is_empty())
        {
            usb_boot.iso_repo_dir = iso_dir;
        }

        let gpu_shader = cc.gl.as_ref().and_then(|gl| {
            GpuShaderRenderer::new(gl)
                .ok()
                .map(|r| Arc::new(Mutex::new(r)))
        });

        Self {
            active_tab: Tab::Launcher,
            dark_mode,
            is_admin: is_elevated(),
            launcher: ToolLauncher::discover(),
            downloader: DownloaderState::default(),
            usb_boot,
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
            forensics: DiskForensicsState::default(),
            offline_win: OfflineWinState::default(),
            partition_pro: PartitionProState::default(),
            peripherals: PeripheralTester::default(),
            rescue: RescueState::default(),
            quick_pass: QuickPassStage::Idle,
            customer_name: String::new(),
            technician_name,
            device_serial: String::new(),
            report_notes: String::new(),
            report_dir: default_report_dir,
            report_status: "Điền thông tin rồi bấm Xuất Biên Bản (HTML in PDF + JSON).".to_string(),
            last_report_html: None,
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
                || self.pro_diag.is_scanning_main()
                || self.pro_diag.is_scanning_smart()
                || self.pro_diag.is_scanning_net()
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
        let idx = self.peripherals.screen_color_idx;
        let (label, color) = SCREEN_COLORS[idx];
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(color))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let resp = ui.allocate_response(ui.available_size(), egui::Sense::click());
                if resp.clicked() {
                    self.peripherals.next_screen_color();
                }
                // Mode 6: 256-step RGB + Grayscale banding gradient
                if idx == 6 {
                    let painter = ui.painter();
                    let band_h = rect.height() / 4.0;
                    for step in 0..64 {
                        let v = (step * 4) as u8;
                        let x0 = rect.left() + (step as f32 / 64.0) * rect.width();
                        let x1 = rect.left() + ((step + 1) as f32 / 64.0) * rect.width();
                        let rows = [
                            egui::Color32::from_rgb(v, v, v),
                            egui::Color32::from_rgb(v, 0, 0),
                            egui::Color32::from_rgb(0, v, 0),
                            egui::Color32::from_rgb(0, 0, v),
                        ];
                        for (r_i, col) in rows.into_iter().enumerate() {
                            let y0 = rect.top() + r_i as f32 * band_h;
                            painter.rect_filled(
                                egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1 + 1.0, y0 + band_h)),
                                0.0,
                                col,
                            );
                        }
                    }
                }
                // Mode 7: Smooth moving ghosting / refresh-rate bar
                if idx == 7 {
                    ctx.request_repaint();
                    let t = ctx.input(|i| i.time) as f32;
                    let painter = ui.painter();
                    let speeds = [0.45_f32, 0.85_f32, 1.35_f32];
                    let row_h = rect.height() / 3.0;
                    for (r_i, spd) in speeds.into_iter().enumerate() {
                        let frac = (t * spd).fract();
                        let x = rect.left() + frac * (rect.width() - 90.0);
                        let y = rect.top() + r_i as f32 * row_h + row_h * 0.28;
                        let bar = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(88.0, row_h * 0.44));
                        painter.rect_filled(bar, 8.0, egui::Color32::from_rgb(10, 132, 255));
                        painter.rect_filled(bar.shrink(14.0), 4.0, egui::Color32::WHITE);
                    }
                }
                ui.put(
                    egui::Rect::from_min_size(
                        egui::pos2(24.0, 24.0),
                        egui::vec2(580.0, 36.0),
                    ),
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{}  |  Click / Space: đổi chế độ  |  ESC: thoát",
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

    pub fn free_gb_for_path(&self, path: &str) -> Option<f64> {
        longest_matching_disk_free_gb(path, &self.probe.snapshot.disks)
    }

    fn handle_shortcuts_and_drops(&mut self, ctx: &egui::Context) {
        // 1) Keyboard shortcuts: Ctrl/Cmd + 1..9 switch primary tabs quickly
        ctx.input(|i| {
            if i.modifiers.command {
                let map = [
                    (egui::Key::Num1, Tab::Launcher),
                    (egui::Key::Num2, Tab::WinPeShell),
                    (egui::Key::Num3, Tab::ProDiag),
                    (egui::Key::Num4, Tab::Hardware),
                    (egui::Key::Num5, Tab::Stress),
                    (egui::Key::Num6, Tab::Disk),
                    (egui::Key::Num7, Tab::Peripherals),
                    (egui::Key::Num8, Tab::Report),
                    (egui::Key::Num9, Tab::NetDeploy),
                ];
                for (k, tab) in map {
                    if i.key_pressed(k) {
                        self.active_tab = tab;
                    }
                }
            }
        });

        // 2) Drag & Drop .iso/.wim/.esd or folder directly into the window
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for path in dropped {
            let p_str = path.to_string_lossy().into_owned();
            if path.is_dir() {
                match self.active_tab {
                    Tab::WinPeShell => self.winpe_shell.navigate_to(path),
                    Tab::Disk => self.disk_bench.target_dir = p_str,
                    Tab::UsbBoot => {
                        self.usb_boot.iso_repo_dir = p_str;
                        self.usb_boot.refresh_all();
                    }
                    Tab::Report => self.report_dir = p_str,
                    Tab::Rescue => self.rescue.backup_dest = p_str,
                    _ => self.net_deploy.http_root = p_str,
                }
            } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let low = ext.to_ascii_lowercase();
                if matches!(low.as_str(), "iso" | "wim" | "esd") {
                    self.net_deploy.image_source = p_str;
                    self.active_tab = Tab::NetDeploy;
                }
            }
        }
    }
}

pub fn longest_matching_disk_free_gb(
    path: &str,
    disks: &[modules::sysinfo_probe::DiskSnapshot],
) -> Option<f64> {
    let norm = path.to_uppercase();
    disks
        .iter()
        .filter(|d| {
            let mp = d.mount_point.to_uppercase();
            !mp.is_empty() && norm.starts_with(&mp)
        })
        .max_by_key(|d| d.mount_point.len())
        .map(|d| d.free_gb)
}

impl eframe::App for KhcBootApp {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        save_settings(&AppSettings {
            dark_mode: self.dark_mode,
            technician_name: self.technician_name.clone(),
            report_dir: self.report_dir.clone(),
            iso_repo_dir: self.usb_boot.iso_repo_dir.clone(),
        });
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
        self.handle_shortcuts_and_drops(ctx);

        if self.last_refresh.elapsed() >= Duration::from_secs(1) {
            self.probe.refresh_fast();
            self.stress.push_cpu_sample(self.probe.snapshot.cpu_usage_pct);
            self.stress.push_freq_sample(self.probe.snapshot.cpu_freq_mhz);
            self.stress.tick_auto_stop();
            self.tick_quick_pass();
            if self.pro_diag.psu_combo_active || self.active_tab == Tab::ProDiag {
                self.pro_diag.poll_thermal_if_due();
            }
            self.last_refresh = Instant::now();
        }
        let any_bg_active = self.forensics.is_busy()
            || self.usb_boot.is_running()
            || self.offline_win.is_busy()
            || self.partition_pro.is_busy()
            || self.winpe_shell.is_busy()
            || self.downloader.is_running()
            || self.updater.is_busy()
            || self.net_deploy.is_deploy_running()
            || self.disk_bench.is_running()
            || self.stress.is_running()
            || self.stress.is_ram_running()
            || self.quick_pass == QuickPassStage::RunningAll;

        if self.pro_diag.gpu_stress_active || self.pro_diag.psu_combo_active {
            ctx.request_repaint();
        } else if any_bg_active {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        let p = palette(self.dark_mode);

        egui::SidePanel::left("khc_boot_sidebar")
            .resizable(false)
            .exact_width(232.0)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(p.sidebar_bg)
                    .inner_margin(egui::Margin::symmetric(12.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("KHC Boot")
                            .strong()
                            .size(19.0)
                            .color(if self.dark_mode {
                                egui::Color32::WHITE
                            } else {
                                egui::Color32::from_rgb(28, 28, 30)
                            }),
                    );
                    let (badge, col) = if self.is_admin {
                        ("ADMIN", p.green)
                    } else {
                        ("USER", p.orange)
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
                    egui::RichText::new(format!(
                        "v{} · Win · Linux · macOS",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(11.5)
                    .weak(),
                );
                ui.add_space(10.0);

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
                        .fill(p.green),
                    )
                    .clicked()
                {
                    self.start_quick_pass();
                }

                ui.add_space(10.0);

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
                            (Tab::Partition, "◫  Phân Vùng & Clone OS"),
                            (Tab::Forensics, "⛨  Cứu Dữ Liệu · Bad Sector"),
                            (Tab::OfflineWin, "⚙  BitLocker · BCD · WIM"),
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
                                    p.blue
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
                                    p.blue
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
                                    p.blue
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
                            egui::Button::new(
                                egui::RichText::new("↓  Cập nhật nhanh (~2 MB)").size(12.0),
                            ),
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
                                p.red
                            } else {
                                p.blue
                            }),
                    );
                    ui.add(
                        egui::ProgressBar::new(ram_pct.clamp(0.0, 1.0))
                            .desired_height(4.0)
                            .fill(if ram_pct > 0.85 { p.orange } else { p.green }),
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
                    Tab::Forensics => self.ui_forensics(ui),
                    Tab::OfflineWin => self.ui_offline_win(ui),
                    Tab::Partition => self.ui_partition(ui),
                });
            });
    }
}

fn run_headless_self_test() -> Result<(), String> {
    let t0 = Instant::now();
    // 1) Hardware probe smoke test
    let probe = HardwareProbe::new();
    if probe.snapshot.ram_total_gb <= 0.0 || probe.snapshot.cpu_threads == 0 {
        return Err("HardwareProbe returned invalid CPU/RAM snapshot".to_string());
    }
    // 2) RAM 3-pass verification (4 MB fast automated check)
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let (ram_errs, _) =
        modules::stress::verify_ram_3pass_cancellable(4, &cancel, |_| {})?;
    if ram_errs != 0 {
        return Err(format!("RAM 3-pass check failed with {ram_errs} errors"));
    }
    // 3) Unbuffered SSD benchmark (4 MB temp check + RAII cleanup)
    let tmp = std::env::temp_dir().to_string_lossy().into_owned();
    let disk = modules::disk_bench::benchmark_full(&tmp, 4)?;
    if disk.seq_write_mb_s <= 0.0 || disk.seq_read_mb_s <= 0.0 {
        return Err("Disk benchmark returned non-positive throughput".to_string());
    }
    // 4) Safety guards smoke check
    if !modules::net_deploy::is_dangerous_root_share(std::path::Path::new("/")) {
        return Err("Root share safety guard failed".to_string());
    }
    let ms = t0.elapsed().as_millis();
    println!(
        "KHC BOOT SELF-TEST PASS ({ms}ms) | v{} | CPU: {}T | RAM: {:.1} GB | SeqW: {:.0} MB/s | SeqR: {:.0} MB/s",
        env!("CARGO_PKG_VERSION"),
        probe.snapshot.cpu_threads,
        probe.snapshot.ram_total_gb,
        disk.seq_write_mb_s,
        disk.seq_read_mb_s
    );
    Ok(())
}

#[cfg(target_os = "windows")]
fn show_windows_error_box(title: &str, msg: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            utype: u32,
        ) -> i32;
    }
    let mut t: Vec<u16> = title.encode_utf16().collect();
    t.push(0);
    let mut m: Vec<u16> = msg.encode_utf16().collect();
    m.push(0);
    unsafe {
        MessageBoxW(core::ptr::null_mut(), m.as_ptr(), t.as_ptr(), 0x10);
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("KHC Boot v{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-test") {
        match run_headless_self_test() {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("KHC BOOT SELF-TEST FAIL: {e}");
                std::process::exit(1);
            }
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 750.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(Arc::new(build_app_window_icon())),
        ..Default::default()
    };
    let res = eframe::run_native(
        &format!(
            "KHC Boot v{} – Cross-Platform Hardware Lab",
            env!("CARGO_PKG_VERSION")
        ),
        options,
        Box::new(|cc| Ok(Box::new(KhcBootApp::new(cc)))),
    );
    if let Err(ref e) = res {
        let log_path = std::env::temp_dir().join("khc-boot-crash.log");
        let detail = format!(
            "KHC Boot v{} failed to start GUI: {e}\n\nTip (WinPE): Ensure opengl32.dll (Mesa3D LLVMpipe) and pdh.dll are present alongside khc-boot.exe or in X:\\Windows\\System32.",
            env!("CARGO_PKG_VERSION")
        );
        let _ = std::fs::write(&log_path, &detail);
        #[cfg(target_os = "windows")]
        show_windows_error_box("KHC Boot – Lỗi khởi động giao diện", &detail);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use modules::sysinfo_probe::DiskSnapshot;
    use std::path::PathBuf;

    #[test]
    fn longest_matching_disk_prefers_specific_mount_over_root() {
        let disks = vec![
            DiskSnapshot {
                name: "root".into(),
                mount_point: "/".into(),
                file_system: "apfs".into(),
                kind: "SSD".into(),
                total_gb: 500.0,
                free_gb: 100.0,
            },
            DiskSnapshot {
                name: "usb".into(),
                mount_point: "/Volumes/USB".into(),
                file_system: "exfat".into(),
                kind: "Removable".into(),
                total_gb: 64.0,
                free_gb: 12.5,
            },
        ];
        assert_eq!(
            longest_matching_disk_free_gb("/Volumes/USB/test.tmp", &disks),
            Some(12.5)
        );
    }

    #[test]
    fn headless_self_test_passes_cleanly() {
        run_headless_self_test().expect("headless self-test should pass");
    }

    fn new_headless_app_for_test() -> KhcBootApp {
        let probe = HardwareProbe::new();
        let threads = probe.snapshot.cpu_threads.max(1);
        let mut usb_boot = UsbBootState::default();
        usb_boot.physical_usbs.push(modules::usb_boot::PhysicalUsbDisk {
            disk_number: 2,
            name: "KHC Test USB 32GB".into(),
            size_gb: 32.0,
            style: "MBR".into(),
            letters: "E:".into(),
        });
        usb_boot.usb_drives.push(modules::usb_boot::UsbDriveInfo {
            letter: "E:".into(),
            label: "KHC-BOOT-DATA".into(),
            fs: "NTFS".into(),
            free_gb: 24.5,
            total_gb: 30.0,
            is_boot_usb: true,
        });
        usb_boot.usb_isos.push(modules::usb_boot::IsoFileEntry {
            name: "KHC-Boot-Live.iso".into(),
            full_path: PathBuf::from("E:\\ISO\\KHC-Boot-Live.iso"),
            size_gb: 0.74,
        });
        usb_boot.repo_isos.push(modules::usb_boot::IsoFileEntry {
            name: "Win11_24H2.iso".into(),
            full_path: PathBuf::from("Win11_24H2.iso"),
            size_gb: 5.4,
        });
        let mut offline_win = OfflineWinState::default();
        offline_win.detected_linux_parts = vec!["/dev/nvme0n1p3 200G ntfs Windows".into()];

        KhcBootApp {
            active_tab: Tab::Launcher,
            dark_mode: true,
            is_admin: true,
            launcher: ToolLauncher::discover(),
            downloader: DownloaderState::default(),
            usb_boot,
            net_deploy: NetDeployState::default(),
            pro_diag: ProDiagState::default(),
            winpe_shell: WinPeShellState::default(),
            updater: SelfUpdater::default(),
            gpu_vram_target_mb: 256,
            gpu_shader: None,
            probe,
            last_refresh: Instant::now(),
            stress: StressController::new(threads),
            disk_bench: DiskBenchState::default(),
            forensics: DiskForensicsState::default(),
            offline_win,
            partition_pro: PartitionProState::default(),
            peripherals: PeripheralTester::default(),
            rescue: RescueState::default(),
            quick_pass: QuickPassStage::Idle,
            customer_name: "Khach Test".into(),
            technician_name: "KTV-01".into(),
            device_serial: "SN-TEST-001".into(),
            report_notes: "Headless UI render test".into(),
            report_dir: std::env::temp_dir().to_string_lossy().into_owned(),
            report_status: "Ready".into(),
            last_report_html: None,
        }
    }

    #[test]
    fn headless_egui_renders_all_15_tabs_in_dark_and_light_modes_without_panic() {
        let icon = build_app_window_icon();
        assert_eq!(icon.width, 32);
        assert_eq!(icon.height, 32);
        assert_eq!(icon.rgba.len(), 32 * 32 * 4);

        let all_tabs = [
            Tab::Launcher,
            Tab::WinPeShell,
            Tab::Report,
            Tab::ProDiag,
            Tab::Hardware,
            Tab::Stress,
            Tab::Disk,
            Tab::Peripherals,
            Tab::Partition,
            Tab::Forensics,
            Tab::OfflineWin,
            Tab::NetDeploy,
            Tab::Downloader,
            Tab::UsbBoot,
            Tab::Rescue,
        ];

        let mut app = new_headless_app_for_test();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };

        for dark in [true, false] {
            app.dark_mode = dark;
            apply_app_style(&ctx, dark);
            app.pro_diag.gpu_stress_active = dark;
            app.usb_boot.pending_delete_idx = if dark { Some(0) } else { None };
            app.winpe_shell.pending_power_action = if dark { Some(true) } else { None };
            for tab in all_tabs {
                app.active_tab = tab;
                let _ = ctx.run(raw_input.clone(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        match app.active_tab {
                            Tab::Launcher => app.ui_launcher(ui),
                            Tab::WinPeShell => app.ui_winpe_shell(ui),
                            Tab::Report => app.ui_report(ui),
                            Tab::ProDiag => app.ui_pro_diag(ctx, ui),
                            Tab::Hardware => app.ui_hardware(ui),
                            Tab::Stress => app.ui_stress(ui),
                            Tab::Disk => app.ui_disk(ui),
                            Tab::Peripherals => app.ui_peripherals(ctx, ui),
                            Tab::Partition => app.ui_partition(ui),
                            Tab::Forensics => app.ui_forensics(ui),
                            Tab::OfflineWin => app.ui_offline_win(ui),
                            Tab::NetDeploy => app.ui_net_deploy(ui),
                            Tab::Downloader => app.ui_downloader(ui),
                            Tab::UsbBoot => app.ui_usb_boot(ui),
                            Tab::Rescue => app.ui_rescue(ui),
                        }
                    });
                });
            }
        }

        // Also render full-screen display tester overlay (Solid, 256-step Gradient, 144Hz Ghosting)
        app.peripherals.screen_test_active = true;
        for mode in [0, 6, 7] {
            app.peripherals.screen_color_idx = mode;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                app.render_screen_overlay(ctx);
            });
        }
        app.peripherals.screen_test_active = false;

        // Exercise settings round-trip, free_gb_for_path, tick_quick_pass & shortcuts
        if let Some(s) = load_settings() {
            save_settings(&s);
        }
        app.quick_pass = QuickPassStage::RunningAll;
        app.tick_quick_pass();
        assert_eq!(app.quick_pass, QuickPassStage::Done);
        assert_eq!(app.active_tab, Tab::Report);
        let _ = app.free_gb_for_path("C:\\");
        let _ = ctx.run(raw_input.clone(), |ctx| {
            app.handle_shortcuts_and_drops(ctx);
        });
    }
}
