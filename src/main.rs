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
use std::time::Instant;
use ui::theme::{apply_app_style, build_app_window_icon, load_vietnamese_fonts};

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
pub(crate) enum QuickPassStage {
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
    lang: ui::i18n::Lang,
    pro_mode: bool,
    accent_idx: u8,
    sidebar_collapsed: bool,
    http_proxy: String,
}

fn settings_file_path() -> std::path::PathBuf {
    std::path::PathBuf::from(default_user_dir(".khc-boot")).join("settings.json")
}

fn load_settings() -> Option<AppSettings> {
    let text = std::fs::read_to_string(settings_file_path()).ok()?;
    use modules::platform::{json_get_bool, json_get_f32, json_get_str};
    if !text.trim_start().starts_with('{') {
        return None;
    }
    Some(AppSettings {
        dark_mode: json_get_bool(&text, "dark_mode").unwrap_or(true),
        technician_name: json_get_str(&text, "technician_name")
            .unwrap_or_else(|| "Kỹ thuật viên".to_string()),
        report_dir: json_get_str(&text, "report_dir")
            .unwrap_or_else(|| default_user_dir("KHC-Boot-Reports")),
        iso_repo_dir: json_get_str(&text, "iso_repo_dir").unwrap_or_default(),
        auto_update: json_get_bool(&text, "auto_update").unwrap_or(true),
        ui_zoom: json_get_f32(&text, "ui_zoom").unwrap_or(1.0),
        lang: json_get_str(&text, "lang")
            .map(|s| ui::i18n::Lang::from_code(&s))
            .unwrap_or_default(),
        pro_mode: json_get_bool(&text, "pro_mode").unwrap_or(true),
        accent_idx: modules::platform::json_get_u64(&text, "accent_idx").unwrap_or(0) as u8,
        sidebar_collapsed: json_get_bool(&text, "sidebar_collapsed").unwrap_or(false),
        http_proxy: json_get_str(&text, "http_proxy").unwrap_or_default(),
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
        "{{\n  \"dark_mode\": {},\n  \"technician_name\": {},\n  \"report_dir\": {},\n  \"iso_repo_dir\": {},\n  \"auto_update\": {},\n  \"ui_zoom\": {:.2},\n  \"lang\": {},\n  \"pro_mode\": {},\n  \"accent_idx\": {},\n  \"sidebar_collapsed\": {},\n  \"http_proxy\": {}\n}}\n",
        s.dark_mode,
        json_escape(&s.technician_name),
        json_escape(&s.report_dir),
        json_escape(&s.iso_repo_dir),
        s.auto_update,
        s.ui_zoom,
        json_escape(s.lang.code()),
        s.pro_mode,
        s.accent_idx,
        s.sidebar_collapsed,
        json_escape(&s.http_proxy)
    );
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, &json).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::write(&path, &json);
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingDangerAction {
    CreateBootableUsb,
    DeletePartition,
    FormatVolume,
    RestoreKhcImage,
}

pub struct KhcBootApp {
    pub active_tab: Tab,
    pub sidebar_collapsed: bool,
    pub http_proxy: String,
    pub deploy_subtab: u8,
    pub forensics_subtab: u8,
    pub offline_subtab: u8,
    pub dl_subtab: u8,
    pub usb_subtab: u8,
    pub(crate) usb_scan_ticks: u8,
    pub(crate) dwm_sync_frames: u8,
    pub dark_mode: bool,
    pub lang: ui::i18n::Lang,
    pub pro_mode: bool,
    pub accent_idx: u8,
    pub low_spec_mode: bool,
    pub ui_zoom: f32,
    pub is_admin: bool,
    winpe_maximize_pending: bool,
    pub cmd_palette_open: bool,
    pub help_guide_open: bool,
    pub settings_open: bool,
    pub pending_danger: Option<PendingDangerAction>,
    pub settings_log_cache: String,
    pub cmd_palette_query: String,
    pub(crate) cmd_palette_idx: usize,
    pub(crate) toast_msg: Option<(String, Instant)>,
    pub auto_update: bool,
    pub(crate) seen_khc_usbs: Vec<std::path::PathBuf>,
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
    pub(crate) last_refresh: Instant,
    pub stress: StressController,
    pub disk_bench: DiskBenchState,
    pub forensics: DiskForensicsState,
    pub offline_win: OfflineWinState,
    pub partition_pro: PartitionProState,
    pub peripherals: PeripheralTester,
    pub rescue: RescueState,
    pub(crate) quick_pass: QuickPassStage,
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
        modules::platform::cleanup_khc_temp_junk();
        modules::updater::cleanup_old_update_binary();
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
        let lang = saved.as_ref().map(|s| s.lang).unwrap_or_default();
        let pro_mode = saved.as_ref().map(|s| s.pro_mode).unwrap_or(true);
        let accent_idx = saved.as_ref().map(|s| s.accent_idx).unwrap_or(0);
        let sidebar_collapsed = saved.as_ref().map(|s| s.sidebar_collapsed).unwrap_or(false);
        let http_proxy = saved
            .as_ref()
            .map(|s| s.http_proxy.clone())
            .unwrap_or_default();
        if !http_proxy.is_empty() {
            modules::platform::apply_proxy_env(&http_proxy);
        }
        ui::theme::set_accent_idx(accent_idx);
        let auto_update = saved.as_ref().map(|s| s.auto_update).unwrap_or(true);
        let ui_zoom = saved
            .as_ref()
            .map(|s| s.ui_zoom.clamp(0.75, 1.75))
            .unwrap_or(1.0);
        let probe = HardwareProbe::new();
        let low_spec_mode = probe.snapshot.ram_total_gb <= 4.5
            || probe.snapshot.cpu_threads <= 2
            || (cfg!(target_os = "windows")
                && std::path::Path::new("X:\\Windows\\System32").exists());
        let threads = probe.snapshot.cpu_threads.max(1);
        let default_report_dir = saved
            .as_ref()
            .map(|s| s.report_dir.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| default_user_dir("KHC-Boot-Reports"));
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
            sidebar_collapsed,
            http_proxy,
            deploy_subtab: 0,
            forensics_subtab: 0,
            offline_subtab: 0,
            dl_subtab: 0,
            usb_subtab: 0,
            usb_scan_ticks: 0,
            dwm_sync_frames: 3,
            dark_mode,
            lang,
            pro_mode,
            accent_idx,
            low_spec_mode,
            ui_zoom,
            is_admin: is_elevated(),
            winpe_maximize_pending: cfg!(target_os = "windows")
                && std::path::Path::new("X:\\Windows\\System32").exists(),
            cmd_palette_open: false,
            help_guide_open: false,
            settings_open: false,
            pending_danger: None,
            settings_log_cache: String::new(),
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

    pub(crate) fn start_quick_pass(&mut self) {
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

    pub(crate) fn tick_quick_pass(&mut self) {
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
    pub(crate) fn render_screen_overlay(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn handle_shortcuts_and_drops(&mut self, ctx: &egui::Context) {
        // 1) Keyboard shortcuts: Ctrl/Cmd + K opens Command Palette; Ctrl/Cmd + B toggles compact sidebar; F1 opens Offline Guide; Ctrl/Cmd + 1..9 switch tabs
        let (toggle_palette, toggle_sidebar, toggle_help, esc_key) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::K),
                i.modifiers.command && i.key_pressed(egui::Key::B),
                i.key_pressed(egui::Key::F1),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if toggle_palette {
            self.cmd_palette_open = !self.cmd_palette_open;
            self.cmd_palette_query.clear();
        } else if toggle_sidebar {
            self.sidebar_collapsed = !self.sidebar_collapsed;
        } else if toggle_help {
            self.help_guide_open = !self.help_guide_open;
        } else if esc_key {
            self.cmd_palette_open = false;
            self.help_guide_open = false;
            self.settings_open = false;
            self.pending_danger = None;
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
            } else if i.modifiers.alt {
                let qa_map = [
                    (egui::Key::Num1, Tab::NetDeploy),
                    (egui::Key::Num2, Tab::Downloader),
                    (egui::Key::Num3, Tab::UsbBoot),
                    (egui::Key::Num4, Tab::Forensics),
                    (egui::Key::Num5, Tab::OfflineWin),
                    (egui::Key::Num6, Tab::ProDiag),
                ];
                for (k, tab) in qa_map {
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

impl KhcBootApp {
    #[cfg_attr(coverage_nightly, coverage(off))]
    pub(crate) fn persist_settings(&self) {
        save_settings(&AppSettings {
            dark_mode: self.dark_mode,
            technician_name: self.technician_name.clone(),
            report_dir: self.report_dir.clone(),
            iso_repo_dir: self.usb_boot.iso_repo_dir.clone(),
            auto_update: self.auto_update,
            ui_zoom: self.ui_zoom,
            lang: self.lang,
            pro_mode: self.pro_mode,
            accent_idx: self.accent_idx,
            sidebar_collapsed: self.sidebar_collapsed,
            http_proxy: self.http_proxy.clone(),
        });
        modules::platform::apply_proxy_env(&self.http_proxy);
    }
}

impl eframe::App for KhcBootApp {
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.forensics.cancel();
        self.stress.stop_cpu();
        modules::platform::cleanup_khc_temp_junk();
        self.persist_settings();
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
        if self.dwm_sync_frames > 0 {
            self.dwm_sync_frames -= 1;
            modules::platform::sync_windows_titlebar_theme(self.dark_mode);
        }
        if ctx.style().visuals.dark_mode != self.dark_mode {
            apply_app_style(ctx, self.dark_mode);
        }
        if (ctx.zoom_factor() - self.ui_zoom).abs() > 0.01 {
            ctx.set_zoom_factor(self.ui_zoom);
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
    // 3) Unbuffered SSD benchmark (4 MB temp check in isolated PID dir + RAII cleanup)
    let st_dir = std::env::temp_dir().join(format!("khc_selftest_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&st_dir);
    let disk_res = modules::disk_bench::benchmark_full(&st_dir.to_string_lossy(), 4);
    let _ = std::fs::remove_dir_all(&st_dir);
    let disk = disk_res?;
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

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn attach_parent_console_for_cli() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn main() -> eframe::Result<()> {
    // AUD-08: Always persist redacted crash info to ~/.khc-boot/khc-boot.log before panic = "abort"
    // (capture full Backtrace only in debug builds so release binary stays < 2.50 MB without symbolizer bloat)
    std::panic::set_hook(Box::new(|info| {
        #[cfg(debug_assertions)]
        let extra = format!("\n{}", std::backtrace::Backtrace::force_capture());
        #[cfg(not(debug_assertions))]
        let extra = "";
        modules::platform::append_app_log(
            "PANIC",
            &format!(
                "v{} ({}/{}) | {info}{extra}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        );
    }));
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--version" | "-V" | "--self-test" | "--diag-report"
        )
    }) {
        #[cfg(target_os = "windows")]
        attach_parent_console_for_cli();
    }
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
    if let Some(pos) = args.iter().position(|a| a == "--diag-report") {
        let out_dir = args
            .get(pos + 1)
            .cloned()
            .unwrap_or_else(|| modules::platform::default_user_dir("KHC-Boot-Reports"));
        let probe = HardwareProbe::new();
        let pro_diag = ProDiagState::default();
        pro_diag.start_smart_scan();
        pro_diag.start_main_driver_scan();
        pro_diag.start_battery_scan();
        for _ in 0..80 {
            if !pro_diag.is_scanning_smart()
                && !pro_diag.is_scanning_main()
                && !pro_diag.is_scanning_battery()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let main_rep = pro_diag.main_report().to_string();
        let driver_error_count = main_rep.matches("[LOI Code").count();
        let rep = modules::report::InspectionReport {
            created_at: modules::platform::now_timestamp(false),
            customer_name: "CLI Auto".to_string(),
            technician_name: "KHC Boot CLI".to_string(),
            device_serial: "-".to_string(),
            notes:
                "Automated headless diagnostic report (Hardware + SMART + Main/Driver + Battery)"
                    .to_string(),
            hardware: probe.snapshot.clone(),
            ram_test_result: "Chưa chạy (CLI nhanh)".to_string(),
            disk_bench: None,
            peripherals: modules::peripherals::PeripheralSummary {
                keys_tested: 0,
                mouse_left: 0,
                mouse_right: 0,
                mouse_middle: 0,
                double_click_faults: 0,
                peak_polling_hz: 0,
            },
            pro_diag: modules::report::ProDiagReportSummary {
                main_driver_report: main_rep,
                smart_report: pro_diag.smart_report().to_string(),
                battery_report: pro_diag.battery_report().to_string(),
                driver_error_count,
                ..Default::default()
            },
        };
        match modules::report::export_report(&out_dir, &rep) {
            Ok((html, json)) => {
                println!(
                    "KHC BOOT DIAG REPORT OK | HTML: {} | JSON: {}",
                    html.display(),
                    json.display()
                );
                return Ok(());
            }
            Err(e) => {
                eprintln!("KHC BOOT DIAG REPORT FAIL: {e}");
                std::process::exit(1);
            }
        }
    }

    let is_winpe_env =
        cfg!(target_os = "windows") && std::path::Path::new("X:\\Windows\\System32").exists();
    let is_low_spec = is_winpe_env
        || std::thread::available_parallelism()
            .map(|n| n.get() <= 2)
            .unwrap_or(false);
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(if is_low_spec {
            [960.0, 640.0]
        } else {
            [1160.0, 750.0]
        })
        .with_min_inner_size([780.0, 540.0])
        .with_icon(Arc::new(build_app_window_icon()));
    if is_winpe_env {
        viewport = viewport.with_maximized(true);
    }
    let options = eframe::NativeOptions {
        viewport,
        multisampling: if is_low_spec { 0 } else { 4 },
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
#[path = "main_tests.rs"]
mod tests;
