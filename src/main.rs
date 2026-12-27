#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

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

#[derive(Debug, Clone)]
struct AppSettings {
    dark_mode: bool,
    technician_name: String,
    report_dir: String,
    iso_repo_dir: String,
    auto_update: bool,
    ui_zoom: f32,
}

fn settings_file_path() -> std::path::PathBuf {
    std::path::PathBuf::from(default_user_dir(".khc-boot")).join("settings.json")
}

fn load_settings() -> Option<AppSettings> {
    let text = std::fs::read_to_string(settings_file_path()).ok()?;
    use modules::platform::{json_get_bool, json_get_f32, json_get_str};
    Some(AppSettings {
        dark_mode: json_get_bool(&text, "dark_mode")?,
        technician_name: json_get_str(&text, "technician_name")?,
        report_dir: json_get_str(&text, "report_dir")?,
        iso_repo_dir: json_get_str(&text, "iso_repo_dir")?,
        auto_update: json_get_bool(&text, "auto_update").unwrap_or(true),
        ui_zoom: json_get_f32(&text, "ui_zoom").unwrap_or(1.0),
    })
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn save_settings(s: &AppSettings) {
    let path = settings_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    use modules::platform::json_escape;
    let json = format!(
        "{{\n  \"dark_mode\": {},\n  \"technician_name\": {},\n  \"report_dir\": {},\n  \"iso_repo_dir\": {},\n  \"auto_update\": {},\n  \"ui_zoom\": {:.2}\n}}\n",
        s.dark_mode,
        json_escape(&s.technician_name),
        json_escape(&s.report_dir),
        json_escape(&s.iso_repo_dir),
        s.auto_update,
        s.ui_zoom
    );
    if std::fs::write(&path, json).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

pub struct KhcBootApp {
    pub active_tab: Tab,
    pub dark_mode: bool,
    pub ui_zoom: f32,
    pub is_admin: bool,
    winpe_maximize_pending: bool,
    pub cmd_palette_open: bool,
    pub cmd_palette_query: String,
    cmd_palette_idx: usize,
    toast_msg: Option<(String, Instant)>,
    pub auto_update: bool,
    seen_khc_usbs: Vec<std::path::PathBuf>,
    pub launcher: ToolLauncher,
    pub downloader: DownloaderState,
    pub usb_boot: UsbBootState,
    pub net_deploy: NetDeployState,
    pub pro_diag: ProDiagState,
    pub winpe_shell: WinPeShellState,
    pub updater: SelfUpdater,
    pub gpu_vram_target_mb: usize,
    pub gpu_shader: Option<Arc<Mutex<GpuShaderRenderer>>>,
    gpu_shader_init_attempted: bool,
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
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let saved = load_settings();
        let dark_mode = saved.as_ref().map(|s| s.dark_mode).unwrap_or(true);
        load_vietnamese_fonts(&cc.egui_ctx);
        apply_app_style(&cc.egui_ctx, dark_mode);
        let mut app = Self::init_with_saved(saved, None);
        if app.auto_update {
            let mounted: Vec<std::path::PathBuf> = app
                .probe
                .snapshot
                .disks
                .iter()
                .map(|d| std::path::PathBuf::from(&d.mount_point))
                .collect();
            let khc_usbs = modules::updater::find_khc_boot_usb_roots(&mounted);
            app.seen_khc_usbs = khc_usbs.clone();
            app.updater.auto_sync_all_async(khc_usbs, true);
        }
        app
    }

    fn init_with_saved(
        saved: Option<AppSettings>,
        gpu_shader: Option<Arc<Mutex<GpuShaderRenderer>>>,
    ) -> Self {
        let dark_mode = saved.as_ref().map(|s| s.dark_mode).unwrap_or(true);
        let auto_update = saved.as_ref().map(|s| s.auto_update).unwrap_or(true);
        let ui_zoom = saved
            .as_ref()
            .map(|s| s.ui_zoom.clamp(0.75, 1.75))
            .unwrap_or(1.0);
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

        Self {
            active_tab: Tab::Launcher,
            dark_mode,
            ui_zoom,
            is_admin: is_elevated(),
            winpe_maximize_pending: cfg!(target_os = "windows")
                && std::path::Path::new("X:\\Windows\\System32").exists(),
            cmd_palette_open: false,
            cmd_palette_query: String::new(),
            cmd_palette_idx: 0,
            toast_msg: None,
            auto_update,
            seen_khc_usbs: Vec::new(),
            launcher: ToolLauncher::discover(),
            downloader: DownloaderState::default(),
            usb_boot,
            net_deploy: NetDeployState::default(),
            pro_diag: ProDiagState::default(),
            winpe_shell: WinPeShellState::default(),
            updater: SelfUpdater::default(),
            gpu_vram_target_mb: 256,
            gpu_shader_init_attempted: gpu_shader.is_some(),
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

    #[cfg_attr(coverage_nightly, coverage(off))]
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
                                egui::Rect::from_min_max(
                                    egui::pos2(x0, y0),
                                    egui::pos2(x1 + 1.0, y0 + band_h),
                                ),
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
                        let bar = egui::Rect::from_min_size(
                            egui::pos2(x, y),
                            egui::vec2(88.0, row_h * 0.44),
                        );
                        painter.rect_filled(bar, 8.0, egui::Color32::from_rgb(10, 132, 255));
                        painter.rect_filled(bar.shrink(14.0), 4.0, egui::Color32::WHITE);
                    }
                }
                ui.put(
                    egui::Rect::from_min_size(egui::pos2(24.0, 24.0), egui::vec2(580.0, 36.0)),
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

        let (esc_pressed, next_pressed) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if esc_pressed {
            self.peripherals.screen_test_active = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        } else if next_pressed {
            self.peripherals.next_screen_color();
        }
    }

    pub fn free_gb_for_path(&self, path: &str) -> Option<f64> {
        longest_matching_disk_free_gb(path, &self.probe.snapshot.disks)
    }

    fn handle_shortcuts_and_drops(&mut self, ctx: &egui::Context) {
        // 1) Keyboard shortcuts: Ctrl/Cmd + K opens Command Palette; Ctrl/Cmd + 1..9 switch primary tabs
        let (toggle_palette, esc_palette) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::K),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if toggle_palette {
            self.cmd_palette_open = !self.cmd_palette_open;
            self.cmd_palette_query.clear();
        } else if esc_palette && self.cmd_palette_open {
            self.cmd_palette_open = false;
        }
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
                let fname = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p_str.clone());
                if low == "iso" && self.active_tab == Tab::UsbBoot {
                    self.usb_boot.creator_iso_path = p_str;
                    self.toast_msg =
                        Some((format!("Đã nạp ISO vào USB Boot: {fname}"), Instant::now()));
                } else if matches!(low.as_str(), "iso" | "wim" | "esd") {
                    self.net_deploy.image_source = p_str;
                    self.active_tab = Tab::NetDeploy;
                    self.toast_msg =
                        Some((format!("Đã nạp nguồn cài Windows: {fname}"), Instant::now()));
                } else if low == "khcenc" {
                    self.forensics.vault_src = p_str.clone();
                    self.forensics.vault_dst = p_str.trim_end_matches(".khcenc").to_string();
                    self.active_tab = Tab::Forensics;
                    self.toast_msg = Some((
                        format!("Đã nạp tệp mã hóa .khcenc vào KHC Vault: {fname}"),
                        Instant::now(),
                    ));
                } else if low == "khcimg" {
                    self.forensics.img_dest = p_str;
                    self.active_tab = Tab::Forensics;
                    self.toast_msg = Some((
                        format!("Đã mở ảnh sao lưu .khcimg: {fname}"),
                        Instant::now(),
                    ));
                } else if low == "img" {
                    self.forensics.scan_source = p_str.clone();
                    self.forensics.ext4_source = p_str.clone();
                    self.forensics.apple_source = p_str;
                    self.active_tab = Tab::Forensics;
                    self.toast_msg = Some((
                        format!("Đã nạp ảnh đĩa vào Cứu Dữ Liệu: {fname}"),
                        Instant::now(),
                    ));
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
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        save_settings(&AppSettings {
            dark_mode: self.dark_mode,
            technician_name: self.technician_name.clone(),
            report_dir: self.report_dir.clone(),
            iso_repo_dir: self.usb_boot.iso_repo_dir.clone(),
            auto_update: self.auto_update,
            ui_zoom: self.ui_zoom,
        });
        if let (Some(gl), Some(shader)) = (gl, self.gpu_shader.take()) {
            if let Ok(mut r) = shader.lock() {
                r.destroy(gl);
            }
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.winpe_maximize_pending {
            self.winpe_maximize_pending = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        if ctx.cumulative_pass_nr() <= 2 {
            modules::platform::sync_windows_titlebar_theme(self.dark_mode);
        }
        if ctx.style().visuals.dark_mode != self.dark_mode {
            apply_app_style(ctx, self.dark_mode);
        }
        if (ctx.pixels_per_point() - self.ui_zoom).abs() > 0.01 {
            ctx.set_pixels_per_point(self.ui_zoom);
        }
        // Lazy-init GPU stress shader only when user enters ProDiag or triggers GPU/PSU stress
        if !self.gpu_shader_init_attempted
            && (self.active_tab == Tab::ProDiag
                || self.pro_diag.gpu_stress_active
                || self.pro_diag.psu_combo_active)
        {
            self.gpu_shader_init_attempted = true;
            if let Some(gl) = frame.gl() {
                self.gpu_shader = GpuShaderRenderer::new(gl)
                    .ok()
                    .map(|r| Arc::new(Mutex::new(r)));
            }
        }
        // Immediately free GPU VRAM textures once GPU/PSU stress stops (keeps idle VRAM = 0 MB)
        if !self.pro_diag.gpu_stress_active && !self.pro_diag.psu_combo_active {
            if let (Some(gl), Some(shader)) = (frame.gl(), self.gpu_shader.as_ref()) {
                if let Ok(mut r) = shader.lock() {
                    if r.vram_allocated_mb > 0 {
                        r.release_vram(gl);
                    }
                }
            }
        }
        self.render_app_frame(ctx);
    }
}

impl KhcBootApp {
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn render_app_frame(&mut self, ctx: &egui::Context) {
        if self.peripherals.screen_test_active {
            self.render_screen_overlay(ctx);
            return;
        }
        self.handle_shortcuts_and_drops(ctx);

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

        let live_telemetry_tab = matches!(
            self.active_tab,
            Tab::Launcher | Tab::Hardware | Tab::Stress | Tab::ProDiag
        );
        let refresh_interval = if any_bg_active || live_telemetry_tab {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(5)
        };

        if self.last_refresh.elapsed() >= refresh_interval {
            self.probe.refresh_fast();
            self.stress
                .push_cpu_sample(self.probe.snapshot.cpu_usage_pct);
            self.stress
                .push_freq_sample(self.probe.snapshot.cpu_freq_mhz);
            self.stress.tick_auto_stop();
            self.tick_quick_pass();
            if self.pro_diag.psu_combo_active || self.active_tab == Tab::ProDiag {
                self.pro_diag.poll_thermal_if_due();
            }
            // Auto-detect newly plugged-in KHC Boot USBs and auto-update them in background
            if self.auto_update && !self.updater.is_busy() {
                let mounted: Vec<std::path::PathBuf> = self
                    .probe
                    .snapshot
                    .disks
                    .iter()
                    .map(|d| std::path::PathBuf::from(&d.mount_point))
                    .collect();
                let current_usbs = modules::updater::find_khc_boot_usb_roots(&mounted);
                let newly_plugged: Vec<std::path::PathBuf> = current_usbs
                    .iter()
                    .filter(|u| !self.seen_khc_usbs.contains(u))
                    .cloned()
                    .collect();
                self.seen_khc_usbs = current_usbs;
                if !newly_plugged.is_empty() {
                    self.toast_msg = Some((
                        format!(
                            "Phát hiện USB KHC Boot ({}) → Đang tự kiểm tra & cập nhật...",
                            newly_plugged[0].display()
                        ),
                        Instant::now(),
                    ));
                    self.updater.auto_sync_all_async(newly_plugged, true);
                }
            }
            if let Some(done_msg) = self.updater.take_toast() {
                self.toast_msg = Some((done_msg, Instant::now()));
            }
            self.last_refresh = Instant::now();
        }

        if (self.pro_diag.gpu_stress_active || self.pro_diag.psu_combo_active)
            && self.active_tab == Tab::ProDiag
        {
            ctx.request_repaint();
        } else if any_bg_active {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else if live_telemetry_tab {
            ctx.request_repaint_after(Duration::from_secs(1));
        } else {
            ctx.request_repaint_after(Duration::from_secs(5));
        }

        let p = palette(self.dark_mode);

        egui::SidePanel::left("khc_boot_sidebar")
            .resizable(false)
            .exact_width(232.0)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(p.sidebar_bg)
                    .stroke(p.card_stroke)
                    .inner_margin(egui::Margin::symmetric(12.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("KHC Boot").strong().size(19.0).color(
                        if self.dark_mode {
                            egui::Color32::WHITE
                        } else {
                            egui::Color32::from_rgb(28, 28, 30)
                        },
                    ));
                    let (badge, col) = if self.is_admin {
                        (
                            if cfg!(target_os = "windows") {
                                "ADMIN"
                            } else {
                                "ROOT"
                            },
                            p.green,
                        )
                    } else {
                        ("USER", p.orange)
                    };
                    let badge_resp = egui::Frame::none()
                        .fill(col.linear_multiply(0.18))
                        .rounding(egui::Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(badge).size(10.0).strong().color(col));
                        })
                        .response;
                    if !self.is_admin {
                        badge_resp.on_hover_text(if cfg!(target_os = "windows") {
                            "Đang chạy quyền User thường — chạy lại 'Run as Administrator' để mở khóa tác vụ ổ đĩa / USB / WinPE."
                        } else {
                            "Đang chạy quyền User thường — chạy với 'sudo ./khc-boot' để mở khóa đọc/ghi ổ đĩa vật lý & USB."
                        });
                    }
                    if any_bg_active {
                        ui.spinner();
                    }
                });
                let os_tag = if cfg!(target_os = "windows")
                    && std::path::Path::new("X:\\Windows\\System32").exists()
                {
                    "WinPE RAM"
                } else if cfg!(target_os = "windows") {
                    "Windows"
                } else if cfg!(target_os = "macos") {
                    "macOS"
                } else {
                    "Linux"
                };
                ui.label(
                    egui::RichText::new(format!("v{} · {os_tag}", env!("CARGO_PKG_VERSION")))
                        .size(11.5)
                        .weak(),
                );
                ui.add_space(10.0);

                let search_lbl = if cfg!(target_os = "macos") {
                    "⌕  Tìm nhanh...        ⌘K"
                } else {
                    "⌕  Tìm nhanh...      Ctrl+K"
                };
                if ui
                    .add_sized(
                        [208.0, 28.0],
                        egui::Button::new(egui::RichText::new(search_lbl).size(12.0).weak())
                            .rounding(egui::Rounding::same(8.0)),
                    )
                    .clicked()
                {
                    self.cmd_palette_open = true;
                    self.cmd_palette_query.clear();
                }

                ui.add_space(6.0);
                if self.quick_pass == QuickPassStage::RunningAll {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.strong("Đang chạy Quick Pass...");
                    });
                } else if ui
                    .add_sized(
                        [208.0, 32.0],
                        egui::Button::new(
                            egui::RichText::new("⚡  Kiểm tra 1 chạm")
                                .strong()
                                .size(13.0)
                                .color(egui::Color32::WHITE),
                        )
                        .rounding(egui::Rounding::same(8.0))
                        .stroke(egui::Stroke::NONE)
                        .fill(p.blue),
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

                let footer_h = 206.0_f32;
                let nav_h = (ui.available_height() - footer_h).max(140.0);
                egui::ScrollArea::vertical()
                    .id_salt("sidebar_nav_scroll")
                    .max_height(nav_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            for (g_idx, (group_title, items)) in nav_groups.iter().enumerate() {
                                if g_idx > 0 {
                                    ui.add_space(7.0);
                                }
                                ui.label(
                                    egui::RichText::new(*group_title).size(10.0).strong().weak(),
                                );
                                ui.add_space(1.0);
                                for &(tab, label) in *items {
                                    let selected = self.active_tab == tab;
                                    let btn = egui::Button::new(
                                        egui::RichText::new(label).size(12.5).color(if selected {
                                            egui::Color32::WHITE
                                        } else {
                                            ui.visuals().text_color()
                                        }),
                                    )
                                    .min_size(egui::vec2(196.0, 28.0))
                                    .rounding(egui::Rounding::same(8.0))
                                    .stroke(egui::Stroke::NONE)
                                    .fill(if selected {
                                        p.blue
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    });
                                    if ui.add(btn).clicked() {
                                        self.active_tab = tab;
                                    }
                                }
                            }
                        });
                    });

                ui.separator();
                // Compact pinned sidebar footer (zero overlap with nav ScrollArea)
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
                    .size(11.0)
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
                ui.add_space(4.0);
                // Apple macOS Segmented Control (Sáng | Tối) with unmistakable solid active thumb
                let seg_track = if self.dark_mode {
                    egui::Color32::from_rgb(36, 36, 42)
                } else {
                    egui::Color32::from_rgb(218, 218, 226)
                };
                egui::Frame::none()
                    .fill(seg_track)
                    .rounding(egui::Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(2.0))
                    .show(ui, |ui| {
                        ui.columns(2, |cols| {
                            let light_sel = !self.dark_mode;
                            let dark_sel = self.dark_mode;
                            let (l_bg, l_fg) = if light_sel {
                                (egui::Color32::WHITE, egui::Color32::from_rgb(20, 20, 24))
                            } else {
                                (seg_track, egui::Color32::from_rgb(165, 165, 176))
                            };
                            let (d_bg, d_fg) = if dark_sel {
                                (p.blue, egui::Color32::WHITE)
                            } else {
                                (seg_track, egui::Color32::from_rgb(76, 76, 86))
                            };
                            if cols[0]
                                .add_sized(
                                    [96.0, 23.0],
                                    egui::Button::new(
                                        egui::RichText::new("☀ Sáng")
                                            .size(12.0)
                                            .strong()
                                            .color(l_fg),
                                    )
                                    .rounding(egui::Rounding::same(6.0))
                                    .stroke(egui::Stroke::NONE)
                                    .fill(l_bg),
                                )
                                .clicked()
                                && self.dark_mode
                            {
                                self.dark_mode = false;
                                apply_app_style(ctx, false);
                                modules::platform::sync_windows_titlebar_theme(false);
                            }
                            if cols[1]
                                .add_sized(
                                    [96.0, 23.0],
                                    egui::Button::new(
                                        egui::RichText::new("☾ Tối")
                                            .size(12.0)
                                            .strong()
                                            .color(d_fg),
                                    )
                                    .rounding(egui::Rounding::same(6.0))
                                    .stroke(egui::Stroke::NONE)
                                    .fill(d_bg),
                                )
                                .clicked()
                                && !self.dark_mode
                            {
                                self.dark_mode = true;
                                apply_app_style(ctx, true);
                                modules::platform::sync_windows_titlebar_theme(true);
                            }
                        });
                    });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Zoom:").size(11.0).weak());
                    if ui.small_button("−").clicked() {
                        self.ui_zoom = (self.ui_zoom - 0.125).clamp(0.75, 1.75);
                        ctx.set_pixels_per_point(self.ui_zoom);
                    }
                    if ui
                        .small_button(format!("{}%", (self.ui_zoom * 100.0).round() as u32))
                        .clicked()
                    {
                        self.ui_zoom = 1.0;
                        ctx.set_pixels_per_point(1.0);
                    }
                    if ui.small_button("+").clicked() {
                        self.ui_zoom = (self.ui_zoom + 0.125).clamp(0.75, 1.75);
                        ctx.set_pixels_per_point(self.ui_zoom);
                    }
                });
                ui.checkbox(&mut self.auto_update, "Tự cập nhật App & USB")
                    .on_hover_text("Tự động kiểm tra, tải & cài bản mới (xác minh SHA-256) khi mở app hoặc cắm USB KHC Boot.");
                let upd_status = self.updater.status();
                if !upd_status.is_empty() {
                    ui.label(egui::RichText::new(upd_status).size(10.5).weak());
                }
                if self.updater.is_busy() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Đang kiểm tra...");
                    });
                } else if ui
                    .add_sized(
                        [204.0, 25.0],
                        egui::Button::new(egui::RichText::new("↓  Cập nhật nhanh").size(12.0)),
                    )
                    .clicked()
                {
                    self.updater.check_and_download_async();
                }
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(20.0, 14.0)),
            )
            .show(ctx, |ui| {
                // Apple macOS Sequoia floating toast banner (auto-dismisses after 4s)
                if let Some((ref msg, since)) = self.toast_msg.clone() {
                    if since.elapsed() < Duration::from_secs(4) {
                        ui::theme::status_banner(ui, msg, p.green);
                        ui.add_space(6.0);
                    } else {
                        self.toast_msg = None;
                    }
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::none()
                            .inner_margin(egui::Margin {
                                left: 0.0,
                                right: 12.0,
                                top: 0.0,
                                bottom: 18.0,
                            })
                            .show(ui, |ui| match self.active_tab {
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
            });

        if self.cmd_palette_open {
            self.render_command_palette(ctx);
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    fn render_command_palette(&mut self, ctx: &egui::Context) {
        let p = palette(self.dark_mode);
        let entries: &[(&str, &str, Option<Tab>)] = &[
            (
                "Bảng điều khiển (Dashboard)",
                "trang chu launcher",
                Some(Tab::Launcher),
            ),
            (
                "WinPE Shell · Wi-Fi · Quản lý Tệp",
                "wifi file explorer",
                Some(Tab::WinPeShell),
            ),
            (
                "Xuất Biên bản A4 / PDF / JSON",
                "report bien ban",
                Some(Tab::Report),
            ),
            (
                "Chẩn đoán MAIN · VGA · PSU · SMART · Pin",
                "pro diag smart pin",
                Some(Tab::ProDiag),
            ),
            (
                "Thông số Phần cứng chi tiết",
                "hardware cpu ram",
                Some(Tab::Hardware),
            ),
            (
                "Stress CPU & Quét RAM 3 vòng",
                "stress ram cpu",
                Some(Tab::Stress),
            ),
            (
                "Đo tốc độ SSD thật (Direct I/O 4K QD8)",
                "disk bench ssd",
                Some(Tab::Disk),
            ),
            (
                "Test Màn hình · Phím · Chuột · Loa",
                "peripherals screen",
                Some(Tab::Peripherals),
            ),
            (
                "Phân Vùng · Resize NTFS · MBR2GPT · Clone OS",
                "partition mbr2gpt clone",
                Some(Tab::Partition),
            ),
            (
                "Cứu Dữ Liệu · Bad Sector · .khcimg LZ4 · GPT · Hex",
                "forensics recovery gpt hex lz4",
                Some(Tab::Forensics),
            ),
            (
                "BitLocker · BCD · UEFI Boot · WIM · Driver",
                "offline win bitlocker uefi bcd",
                Some(Tab::OfflineWin),
            ),
            (
                "Cài Win Online · HTTP Range · PXE TFTP",
                "net deploy pxe http",
                Some(Tab::NetDeploy),
            ),
            (
                "Tải Hệ điều hành & RustDesk WinPE",
                "download iso rustdesk",
                Some(Tab::Downloader),
            ),
            (
                "Quản lý & Tạo USB Boot 1 Chạm",
                "usb boot iso",
                Some(Tab::UsbBoot),
            ),
            (
                "Cứu hộ · Sao lưu · Key OEM · DISM/SFC",
                "rescue key dism sfc",
                Some(Tab::Rescue),
            ),
            (
                "⚡ Chạy Kiểm tra 1 chạm (Quick Pass)",
                "quick pass test all",
                None,
            ),
            (
                "◐ Chuyển giao diện Sáng / Tối (Dark / Light)",
                "theme dark light",
                None,
            ),
        ];
        let q = self.cmd_palette_query.trim().to_ascii_lowercase();
        let filtered: Vec<(usize, &str, Option<Tab>)> = entries
            .iter()
            .enumerate()
            .filter(|(_, (title, keys, _))| {
                q.is_empty() || title.to_ascii_lowercase().contains(&q) || keys.contains(&q)
            })
            .map(|(idx, (title, _, tab_opt))| (idx, *title, *tab_opt))
            .collect();
        if self.cmd_palette_idx >= filtered.len() {
            self.cmd_palette_idx = 0;
        }
        let (go_down, go_up, hit_enter) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::Enter),
            )
        });
        if go_down && !filtered.is_empty() {
            self.cmd_palette_idx = (self.cmd_palette_idx + 1) % filtered.len();
        } else if go_up && !filtered.is_empty() {
            self.cmd_palette_idx = (self.cmd_palette_idx + filtered.len() - 1) % filtered.len();
        }
        let mut chosen: Option<(usize, Option<Tab>)> = if hit_enter {
            filtered.get(self.cmd_palette_idx).map(|(i, _, t)| (*i, *t))
        } else {
            None
        };
        let mut close = false;
        let palette_title = if cfg!(target_os = "macos") {
            "⌕  Spotlight · Tìm nhanh lệnh (⌘K)"
        } else {
            "⌕  Spotlight · Tìm nhanh lệnh (Ctrl+K)"
        };
        egui::Window::new(palette_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 56.0])
            .max_width(480.0)
            .show(ctx, |ui| {
                let resp = ui.add_sized(
                    [456.0, 28.0],
                    egui::TextEdit::singleline(&mut self.cmd_palette_query)
                        .hint_text("Gõ tên công cụ: raid, apfs, gpt, lz4, bitlocker, ssd, wifi..."),
                );
                resp.request_focus();
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (pos, &(idx, title, tab_opt)) in filtered.iter().enumerate() {
                            let is_sel = pos == self.cmd_palette_idx;
                            let btn = egui::Button::new(
                                egui::RichText::new(title).size(13.0).color(if is_sel {
                                    egui::Color32::WHITE
                                } else {
                                    ui.visuals().text_color()
                                }),
                            )
                            .rounding(egui::Rounding::same(6.0))
                            .fill(if is_sel {
                                p.blue
                            } else {
                                egui::Color32::TRANSPARENT
                            });
                            if ui.add_sized([448.0, 28.0], btn).clicked() {
                                chosen = Some((idx, tab_opt));
                            }
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("↑↓ Chọn · Enter mở ngay · Esc đóng")
                            .small()
                            .color(p.blue),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Đóng").clicked() {
                            close = true;
                        }
                    });
                });
            });
        if let Some((idx, tab_opt)) = chosen {
            if let Some(t) = tab_opt {
                self.active_tab = t;
            } else if idx == entries.len() - 2 {
                self.start_quick_pass();
            } else {
                self.dark_mode = !self.dark_mode;
                apply_app_style(ctx, self.dark_mode);
                self.toast_msg = Some((
                    if self.dark_mode {
                        "Đã chuyển sang giao diện Tối (Apple Dark)".to_string()
                    } else {
                        "Đã chuyển sang giao diện Sáng (Apple Light)".to_string()
                    },
                    Instant::now(),
                ));
            }
            close = true;
        }
        if close {
            self.cmd_palette_open = false;
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn run_headless_self_test() -> Result<(), String> {
    let t0 = Instant::now();
    // 1) Hardware probe smoke test
    let probe = HardwareProbe::new();
    if probe.snapshot.ram_total_gb <= 0.0 || probe.snapshot.cpu_threads == 0 {
        return Err("HardwareProbe returned invalid CPU/RAM snapshot".to_string());
    }
    // 2) RAM 3-pass verification (4 MB fast automated check)
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let (ram_errs, _) = modules::stress::verify_ram_3pass_cancellable(4, &cancel, |_| {})?;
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
#[cfg_attr(coverage_nightly, coverage(off))]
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

#[cfg_attr(coverage_nightly, coverage(off))]
fn main() -> eframe::Result<()> {
    // AUD-08: Always persist redacted crash info to ~/.khc-boot/khc-boot.log before panic = "abort"
    std::panic::set_hook(Box::new(|info| {
        modules::platform::append_app_log("PANIC", &format!("{info}"));
    }));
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

    let is_winpe_env =
        cfg!(target_os = "windows") && std::path::Path::new("X:\\Windows\\System32").exists();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1160.0, 750.0])
        .with_min_inner_size([920.0, 600.0])
        .with_icon(Arc::new(build_app_window_icon()));
    if is_winpe_env {
        viewport = viewport.with_maximized(true);
    }
    let options = eframe::NativeOptions {
        viewport,
        multisampling: if is_winpe_env { 0 } else { 4 },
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
#[cfg_attr(coverage_nightly, coverage(off))]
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
        let mut app = KhcBootApp::init_with_saved(
            Some(AppSettings {
                dark_mode: true,
                technician_name: "KTV-01".into(),
                report_dir: std::env::temp_dir().to_string_lossy().into_owned(),
                iso_repo_dir: std::env::temp_dir().to_string_lossy().into_owned(),
                auto_update: false,
                ui_zoom: 1.0,
            }),
            None,
        );
        app.usb_boot
            .physical_usbs
            .push(modules::usb_boot::PhysicalUsbDisk {
                disk_number: 2,
                name: "KHC Test USB 32GB".into(),
                size_gb: 32.0,
                style: "MBR".into(),
                letters: "E:".into(),
            });
        app.usb_boot
            .usb_drives
            .push(modules::usb_boot::UsbDriveInfo {
                letter: "E:".into(),
                label: "KHC-BOOT-DATA".into(),
                fs: "NTFS".into(),
                free_gb: 24.5,
                total_gb: 30.0,
                is_boot_usb: true,
            });
        app.usb_boot.usb_isos.push(modules::usb_boot::IsoFileEntry {
            name: "KHC-Boot-Live.iso".into(),
            full_path: PathBuf::from("E:\\ISO\\KHC-Boot-Live.iso"),
            size_gb: 0.74,
        });
        app.usb_boot
            .repo_isos
            .push(modules::usb_boot::IsoFileEntry {
                name: "Win11_24H2.iso".into(),
                full_path: PathBuf::from("Win11_24H2.iso"),
                size_gb: 5.4,
            });
        app.offline_win.detected_linux_parts = vec!["/dev/nvme0n1p3 200G ntfs Windows".into()];
        app.offline_win.seed_test_ui_data();
        app.pro_diag.seed_test_ui_data();
        app.partition_pro.seed_test_ui_data();
        app.forensics.seed_test_ui_data();
        app.winpe_shell.seed_test_ui_data();
        app.customer_name = "Khach Test".into();
        app.device_serial = "SN-TEST-001".into();
        app.report_notes = "Headless UI render test".into();
        app.report_status = "Ready".into();
        app
    }

    #[test]
    fn headless_egui_renders_all_15_tabs_in_dark_and_light_modes_without_panic() {
        let _mock_lock = modules::platform::lock_test_cmd_mock();
        modules::platform::set_test_cmd_mock(|_, _| {
            Ok(modules::platform::make_mock_output(true, "", ""))
        });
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

        // Seed rich UI states so every conditional panel/table renders cleanly
        let _default_app = KhcBootApp::init_with_saved(None, None);
        app.last_report_html = Some("KHC_Report_Test.html".into());
        app.stress.throttling_detected = true;
        app.probe.snapshot.cpu_usage_pct = 92.0;
        app.probe.snapshot.ram_used_gb = 15.0;
        app.probe.snapshot.ram_total_gb = 16.0;
        app.peripherals.record_left_click();
        app.peripherals.record_left_click();
        app.peripherals.record_right_click();
        app.peripherals.record_right_click();
        app.peripherals.scroll_ticks = 3;
        app.winpe_shell.entries = (0..205)
            .map(|i| modules::winpe_shell::FileEntry {
                name: if i == 0 {
                    "Users".into()
                } else {
                    format!("hop_dong_{i}.docx")
                },
                path: std::env::temp_dir().join(format!("f_{i}")),
                is_dir: i == 0,
                size_bytes: if i == 0 { 0 } else { 20480 },
            })
            .collect();
        app.winpe_shell.copy_source = Some(std::env::temp_dir().join("hop_dong_1.docx"));

        for dark in [true, false] {
            app.dark_mode = dark;
            app.is_admin = dark;
            app.probe.snapshot.cpu_usage_pct = if dark { 92.0 } else { 35.0 };
            app.probe.snapshot.ram_total_gb = if dark { 16.0 } else { 0.0 };
            apply_app_style(&ctx, dark);
            app.usb_boot.seed_test_ui_data(
                dark,
                if dark { Some(0.55) } else { None },
                if dark {
                    "HOÀN TẤT 100%"
                } else {
                    "CHẶN AN TOÀN"
                },
            );
            app.forensics.set_test_busy(dark);
            app.winpe_shell.set_test_busy(dark);
            app.net_deploy.lan_clone_status = if dark {
                "Đã tạo deploy-partclone.sh".into()
            } else {
                String::new()
            };
            app.pro_diag.gpu_stress_active = dark;
            app.pro_diag.gpu_extreme_mode = dark;
            app.pro_diag.psu_combo_active = dark;
            app.pro_diag.psu_combo_start = if dark { Some(Instant::now()) } else { None };
            app.usb_boot.pending_delete_idx = if dark { Some(0) } else { None };
            app.winpe_shell.pending_power_action = if dark { Some(true) } else { None };
            app.quick_pass = if dark {
                QuickPassStage::RunningAll
            } else {
                QuickPassStage::Done
            };
            app.peripherals.record_key("A".into());
            app.peripherals.record_trail_point(egui::pos2(10.0, 20.0));
            app.peripherals.record_trail_point(egui::pos2(40.0, 50.0));
            app.stress.push_cpu_sample(45.0);
            app.stress.push_cpu_sample(82.0);
            app.stress.push_freq_sample(3800);
            app.launcher.tools.push(modules::launcher::CustomTool {
                name: "SampleTool".into(),
                path: PathBuf::from("SampleTool.exe"),
            });
            app.last_refresh = Instant::now() - Duration::from_secs(2);
            for tab in all_tabs {
                app.active_tab = tab;
                let _ = ctx.run(raw_input.clone(), |ctx| {
                    app.render_app_frame(ctx);
                });
            }
        }

        // Cycle PartitionPro selected_part_idx across EFI (0), OS (1), Unallocated (2)
        app.active_tab = Tab::Partition;
        for part_idx in [0usize, 1, 2] {
            app.partition_pro.selected_part_idx = part_idx;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                app.render_app_frame(ctx);
            });
        }

        // Simulate Peripherals keyboard + modifier events
        app.active_tab = Tab::Peripherals;
        let mut kb_input = raw_input.clone();
        kb_input.modifiers = egui::Modifiers {
            alt: true,
            ctrl: true,
            shift: true,
            mac_cmd: true,
            command: true,
        };
        kb_input.events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: kb_input.modifiers,
        });
        let _ = ctx.run(kb_input, |ctx| {
            app.render_app_frame(ctx);
        });
        assert!(app.peripherals.pressed_keys.contains("Shift"));
        assert!(app.peripherals.pressed_keys.contains("Ctrl"));

        // Hover & scroll over the mouse sensor pad in Peripherals tab
        for (y, dy) in [
            (420.0_f32, 1.0_f32),
            (480.0, -1.0),
            (540.0, 1.0),
            (600.0, -1.0),
        ] {
            let mut mv = raw_input.clone();
            mv.events
                .push(egui::Event::PointerMoved(egui::pos2(500.0, y)));
            mv.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, dy),
                modifiers: egui::Modifiers::NONE,
            });
            let _ = ctx.run(mv, |ctx| {
                app.render_app_frame(ctx);
            });
        }

        // Exercise Command Palette Ctrl+K open & Esc close
        let mut cmd_k = raw_input.clone();
        cmd_k.modifiers = egui::Modifiers {
            command: true,
            ctrl: true,
            ..Default::default()
        };
        cmd_k.events.push(egui::Event::Key {
            key: egui::Key::K,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: cmd_k.modifiers,
        });
        let _ = ctx.run(cmd_k, |ctx| {
            app.render_app_frame(ctx);
        });
        assert!(app.cmd_palette_open);
        let mut esc_k = raw_input.clone();
        esc_k.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(esc_k, |ctx| {
            app.render_app_frame(ctx);
        });
        assert!(!app.cmd_palette_open);

        // Exercise keyboard shortcuts Ctrl+1..9 and drag-and-drop (.iso + directories on each tab)
        modules::platform::set_test_cmd_mock(|_, _| {
            Ok(modules::platform::make_mock_output(true, "", ""))
        });
        let drop_empty_dir =
            std::env::temp_dir().join(format!("khc_drop_dir_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&drop_empty_dir);
        for key in [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
            egui::Key::Num9,
        ] {
            let mut sc = raw_input.clone();
            sc.modifiers.command = true;
            sc.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: sc.modifiers,
            });
            let _ = ctx.run(sc, |ctx| {
                app.handle_shortcuts_and_drops(ctx);
            });
        }
        for drop_tab in [
            Tab::WinPeShell,
            Tab::Disk,
            Tab::UsbBoot,
            Tab::Report,
            Tab::Rescue,
            Tab::Launcher,
        ] {
            app.active_tab = drop_tab;
            let mut dr = raw_input.clone();
            dr.dropped_files.push(egui::DroppedFile {
                path: Some(drop_empty_dir.clone()),
                ..Default::default()
            });
            let _ = ctx.run(dr, |ctx| {
                app.handle_shortcuts_and_drops(ctx);
            });
        }
        let _ = std::fs::remove_dir_all(&drop_empty_dir);
        let mut iso_drop = raw_input.clone();
        iso_drop.dropped_files.push(egui::DroppedFile {
            path: Some(PathBuf::from("Win11_Test.iso")),
            ..Default::default()
        });
        let _ = ctx.run(iso_drop, |ctx| {
            app.handle_shortcuts_and_drops(ctx);
        });
        assert_eq!(app.active_tab, Tab::NetDeploy);

        // Render full-screen display tester overlay (Solid, 256-step Gradient, 144Hz Ghosting + Space/ESC)
        app.peripherals.screen_test_active = true;
        for mode in [0, 6, 7] {
            app.peripherals.screen_color_idx = mode;
            let mut sp = raw_input.clone();
            sp.events.push(egui::Event::Key {
                key: egui::Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            let _ = ctx.run(sp, |ctx| {
                app.render_app_frame(ctx);
            });
        }
        let mut esc = raw_input.clone();
        esc.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(esc, |ctx| {
            app.render_screen_overlay(ctx);
        });
        assert!(!app.peripherals.screen_test_active);

        // Exercise export_current_report + active CPU stress UI branch
        let rep_dir = std::env::temp_dir().join(format!("khc_rep_ui_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&rep_dir);
        app.report_dir = rep_dir.to_string_lossy().into_owned();
        app.export_current_report();
        assert!(app.last_report_html.is_some());
        let _ = std::fs::remove_dir_all(&rep_dir);

        app.active_tab = Tab::Stress;
        app.stress.ram_test_mb = 4;
        app.stress.start_cpu();
        app.stress.start_ram_test_async();
        let _ = ctx.run(raw_input.clone(), |ctx| {
            app.render_app_frame(ctx);
        });
        app.stress.cancel_ram_test();
        app.stress.stop_cpu();

        // Exercise start_quick_pass (mocked subprocesses + non-existent disk_bench dir) and immediate cancel
        app.disk_bench.target_dir = "Z:\\khc_qp_none".into();
        app.start_quick_pass();
        app.stress.start_cpu();
        app.tick_quick_pass(); // still busy branch
        app.stress.cancel_ram_test();
        app.stress.stop_cpu();
        for _ in 0..40 {
            if !app.stress.is_ram_running() && !app.disk_bench.is_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        // Exercise handle_shortcuts_and_drops with non-ISO file & extensionless file (no-op branches)
        let mut drop_txt = raw_input.clone();
        drop_txt.dropped_files.push(egui::DroppedFile {
            path: Some(std::path::PathBuf::from("C:\\temp\\notes.txt")),
            ..Default::default()
        });
        drop_txt.dropped_files.push(egui::DroppedFile {
            path: Some(std::path::PathBuf::from("C:\\temp\\README")),
            ..Default::default()
        });
        let _ = ctx.run(drop_txt, |ctx| {
            app.handle_shortcuts_and_drops(ctx);
        });

        // Clear synthetic busy flags so tick_quick_pass transitions to Done
        app.usb_boot.seed_test_ui_data(false, None, "Sẵn sàng");
        app.forensics.set_test_busy(false);
        app.winpe_shell.set_test_busy(false);

        // Render empty-state branches on UsbBoot, Launcher, Partition, NetDeploy
        app.usb_boot.physical_usbs.clear();
        app.usb_boot.usb_drives.clear();
        app.usb_boot.repo_isos.clear();
        app.usb_boot.usb_isos.clear();
        app.launcher.tools.clear();
        app.launcher.last_status = "Lỗi demo".into();
        for empty_tab in [Tab::UsbBoot, Tab::Launcher] {
            app.active_tab = empty_tab;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                app.render_app_frame(ctx);
            });
        }

        // Wait for all mocked Quick Pass workers to settle (slower Azure CI runners may take >4s for disk_bench)
        for _ in 0..1500 {
            let still_busy = app.probe.is_wmi_running()
                || app.pro_diag.is_scanning_main()
                || app.pro_diag.is_scanning_smart()
                || app.pro_diag.is_scanning_battery()
                || app.pro_diag.is_scanning_net()
                || app.stress.is_ram_running()
                || app.disk_bench.is_running()
                || app.stress.is_running();
            if !still_busy {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        // Exercise tick_quick_pass transition cleanly
        app.quick_pass = QuickPassStage::RunningAll;
        app.tick_quick_pass();
        assert_eq!(app.quick_pass, QuickPassStage::Done);
        assert_eq!(app.active_tab, Tab::Report);
        modules::platform::clear_test_cmd_mock();

        // Exercise settings round-trip, on_exit(None), free_gb_for_path
        use eframe::App as _;
        app.on_exit(None);
        if let Some(s) = load_settings() {
            save_settings(&s);
        }
        let _ = app.free_gb_for_path("C:\\");
    }

    #[test]
    fn headless_egui_clicks_all_interactive_buttons_across_15_tabs() {
        let _mock_lock = modules::platform::lock_test_cmd_mock();
        modules::platform::set_test_cmd_mock(|_, _| {
            Ok(modules::platform::make_mock_output(true, "OK", ""))
        });
        let mut app = new_headless_app_for_test();
        // Safe non-existent paths so button clicks exercise guards/dispatchers without slow I/O
        app.disk_bench.target_dir = "Z:\\khc_ui_click_none".into();
        app.usb_boot.creator_iso_url = "ftp://mock".into();
        app.usb_boot.creator_iso_path = "Z:\\khc_ui_click_none.iso".into();
        app.forensics.scan_source = "Z:\\khc_ui_click_none.img".into();
        app.forensics.carve_source = "Z:\\khc_ui_click_none.img".into();
        app.forensics.mft_volume = "Z:\\khc_ui_click_none.img".into();
        app.forensics.img_source = "Z:\\khc_ui_click_none.img".into();
        app.net_deploy.http_root = "Z:\\khc_ui_click_none".into();
        app.net_deploy.tftp_root = "Z:\\khc_ui_click_none".into();
        app.winpe_shell.scan_root = "Z:\\khc_ui_click_none".into();
        app.rescue.backup_dest = "Z:\\khc_ui_click_none".into();
        app.stress.ram_test_mb = 4;
        app.last_report_html = Some("KHC_Mock.html".into());
        app.launcher.tools.push(modules::launcher::CustomTool {
            name: "MockTool".into(),
            path: PathBuf::from("Z:\\khc_ui_click_none.exe"),
        });

        fn collect_shape_centers(shape: &egui::Shape, min_x: f32, out: &mut Vec<egui::Pos2>) {
            match shape {
                egui::Shape::Vec(v) => {
                    for s in v {
                        collect_shape_centers(s, min_x, out);
                    }
                }
                egui::Shape::Rect(r) => {
                    let w = r.rect.width();
                    let h = r.rect.height();
                    let c = r.rect.center();
                    if c.x >= min_x
                        && (12.0..=520.0).contains(&w)
                        && (12.0..=52.0).contains(&h)
                        && !out.iter().any(|p| p.distance(c) < 10.0)
                    {
                        out.push(c);
                    }
                }
                egui::Shape::Text(t) => {
                    let c = t.pos + egui::vec2(18.0, 8.0);
                    if c.x >= min_x && !out.iter().any(|p| p.distance(c) < 12.0) {
                        out.push(c);
                    }
                }
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let raw_tall = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 3200.0),
            )),
            ..Default::default()
        };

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

        let mut total_clicked = 0usize;
        for pass in 0..2 {
            app.dark_mode = pass == 0;
            app.pro_diag.gpu_stress_active = pass == 1;
            app.pro_diag.psu_combo_active = pass == 1;
            app.usb_boot.pending_delete_idx = if pass == 1 { Some(0) } else { None };
            app.winpe_shell.pending_power_action = if pass == 1 { Some(true) } else { None };
            app.forensics.set_test_busy(pass == 1);
            for (tab_i, tab) in all_tabs.into_iter().enumerate() {
                app.active_tab = tab;
                app.peripherals.screen_test_active = false;
                let out = ctx.run(raw_tall.clone(), |ctx| {
                    app.render_app_frame(ctx);
                });
                let mut targets: Vec<egui::Pos2> = Vec::new();
                let min_x = if tab_i == 0 { 0.0 } else { 236.0 };
                for clipped in &out.shapes {
                    collect_shape_centers(&clipped.shape, min_x, &mut targets);
                }
                for pos in targets {
                    app.active_tab = tab;
                    app.peripherals.screen_test_active = false;
                    let mut down = raw_tall.clone();
                    down.events.push(egui::Event::PointerMoved(pos));
                    down.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    });
                    let _ = ctx.run(down, |ctx| {
                        app.render_app_frame(ctx);
                    });
                    let mut up = raw_tall.clone();
                    up.events.push(egui::Event::PointerMoved(pos));
                    up.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                    let _ = ctx.run(up, |ctx| {
                        app.render_app_frame(ctx);
                    });
                    app.stress.stop_cpu();
                    app.stress.cancel_ram_test();
                    app.forensics.cancel();
                    app.peripherals.screen_test_active = false;
                    total_clicked += 1;
                }
            }
        }
        // Also click the screen overlay itself to exercise resp.clicked() -> next_screen_color()
        app.peripherals.screen_test_active = true;
        for pressed in [true, false] {
            let mut cl = raw_tall.clone();
            let pos = egui::pos2(300.0, 300.0);
            cl.events.push(egui::Event::PointerMoved(pos));
            cl.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            let _ = ctx.run(cl, |ctx| {
                app.render_screen_overlay(ctx);
            });
        }
        assert!(
            total_clicked >= 40,
            "expected >=40 clickable widgets, got {total_clicked}"
        );
        // Stop all background workers & wait briefly so zero child processes leak stdout handles
        app.stress.stop_cpu();
        app.stress.cancel_ram_test();
        app.forensics.cancel();
        for _ in 0..40 {
            let busy = app.probe.is_wmi_running()
                || app.pro_diag.is_scanning_main()
                || app.pro_diag.is_scanning_smart()
                || app.pro_diag.is_scanning_battery()
                || app.pro_diag.is_scanning_net()
                || app.disk_bench.is_running()
                || app.usb_boot.is_running()
                || app.rescue.is_running()
                || app.offline_win.is_busy()
                || app.partition_pro.is_busy()
                || app.winpe_shell.is_busy()
                || app.updater.is_busy()
                || app.downloader.is_running();
            if !busy {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        modules::platform::clear_test_cmd_mock();
    }
}
