use crate::modules;
use crate::ui;
use crate::ui::theme::{apply_app_style, paint_icon, palette, UiIcon};
use crate::{KhcBootApp, QuickPassStage, Tab};
use eframe::egui;
use std::time::{Duration, Instant};

impl KhcBootApp {
    #[cfg_attr(coverage_nightly, coverage(off))]
    pub(crate) fn render_app_frame(&mut self, ctx: &egui::Context) {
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

        let live_telemetry_tab = matches!(self.active_tab, Tab::Stress | Tab::ProDiag);
        let refresh_interval = if any_bg_active || live_telemetry_tab {
            Duration::from_secs(1)
        } else if matches!(self.active_tab, Tab::Launcher | Tab::Hardware) {
            Duration::from_secs(3)
        } else {
            Duration::from_secs(6)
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
            // Only scan USB mount roots every ~5 refresh cycles (~15s) to keep UI thread 0-lag
            self.usb_scan_ticks = self.usb_scan_ticks.wrapping_add(1);
            if self.auto_update && !self.updater.is_busy() && self.usb_scan_ticks.is_multiple_of(5)
            {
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
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if any_bg_active {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else if live_telemetry_tab {
            ctx.request_repaint_after(Duration::from_secs(1));
        } else {
            ctx.request_repaint_after(Duration::from_secs(5));
        }

        let p = palette(self.dark_mode);

        // macOS Unified Top Toolbar (seamless with Windows DWM caption color, zero black top seam)
        egui::TopBottomPanel::top("khc_macos_toolbar")
            .exact_height(46.0)
            .show_separator_line(true)
            .frame(
                egui::Frame::none()
                    .fill(p.sidebar_bg)
                    .inner_margin(egui::Margin::symmetric(14.0, 7.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let (brand_r, _) =
                        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                    ui::theme::paint_squircle_badge(ui.painter(), brand_r, UiIcon::Shield, p.blue);
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new("KHC Boot").strong().size(15.5));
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
                    egui::Frame::none()
                        .fill(col.linear_multiply(0.18))
                        .rounding(egui::Rounding::same(5.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 1.5))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(badge).size(10.0).strong().color(col));
                        });
                    let narrow_tb = ctx.screen_rect().width() < 940.0;
                    let elev_lbl = if narrow_tb {
                        if cfg!(target_os = "windows") {
                            "↑ Admin"
                        } else {
                            "↑ Root"
                        }
                    } else if cfg!(target_os = "windows") {
                        "↑ Nâng quyền Admin"
                    } else {
                        "↑ Nâng quyền Root"
                    };
                    if !self.is_admin
                        && ui
                            .small_button(egui::RichText::new(elev_lbl).size(10.5).color(p.orange))
                            .clicked()
                        && !cfg!(test)
                    {
                        if let Ok(exe) = std::env::current_exe() {
                            let exe_s = exe.to_string_lossy().into_owned();
                            #[cfg(target_os = "windows")]
                            let spawned = {
                                let eq = modules::platform::ps_escape_single_quoted(&exe_s);
                                let mut c = modules::platform::silent_cmd("powershell");
                                c.args([
                                    "-NoProfile",
                                    "-Command",
                                    &format!("Start-Process -FilePath '{eq}' -Verb RunAs"),
                                ]);
                                c.spawn().is_ok()
                            };
                            #[cfg(target_os = "macos")]
                            let spawned = {
                                let eq = exe_s.replace('\\', "\\\\").replace('"', "\\\"");
                                let mut c = modules::platform::silent_cmd("osascript");
                                c.args([
                                    "-e",
                                    &format!(
                                        "do shell script \"\\\"{eq}\\\" >/dev/null 2>&1 &\" with administrator privileges"
                                    ),
                                ]);
                                c.spawn().is_ok()
                            };
                            #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
                            let spawned = {
                                let mut c = modules::platform::silent_cmd("pkexec");
                                c.arg("env");
                                for var in ["DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR"] {
                                    if let Ok(v) = std::env::var(var) {
                                        c.arg(format!("{var}={v}"));
                                    }
                                }
                                c.arg(&exe_s);
                                c.spawn().is_ok()
                            };
                            if spawned {
                                self.toast_msg = Some((
                                    "Đang mở phiên nâng quyền Admin/Root...".to_string(),
                                    Instant::now(),
                                ));
                            } else {
                                self.toast_msg = Some((
                                    "Lỗi: Không thể gọi nâng quyền Admin/Root.".to_string(),
                                    Instant::now(),
                                ));
                            }
                        }
                    }
                    ui.add_space(if narrow_tb { 6.0 } else { 12.0 });
                    let kbd_hint = if cfg!(target_os = "macos") {
                        "⌘K"
                    } else {
                        "Ctrl+K"
                    };
                    let search_w = if narrow_tb { 154.0 } else { 236.0 };
                    let (s_rect, s_resp) =
                        ui.allocate_exact_size(egui::vec2(search_w, 28.0), egui::Sense::click());
                    let s_hov = ui.ctx().animate_bool_with_time(
                        egui::Id::new("khc_tb_search_hov"),
                        s_resp.hovered(),
                        0.10,
                    );
                    ui.painter()
                        .rect_filled(s_rect, egui::Rounding::same(99.0), p.card_bg);
                    if s_hov > 0.01 {
                        ui.painter().rect_filled(
                            s_rect,
                            egui::Rounding::same(99.0),
                            egui::Color32::from_rgba_unmultiplied(
                                p.blue.r(),
                                p.blue.g(),
                                p.blue.b(),
                                (16.0 * s_hov).round() as u8,
                            ),
                        );
                    }
                    let s_stroke = if s_hov > 0.01 {
                        egui::Stroke::new(
                            1.0_f32,
                            egui::Color32::from_rgba_unmultiplied(
                                p.blue.r(),
                                p.blue.g(),
                                p.blue.b(),
                                (135.0 * s_hov).round().max(p.card_stroke.color.a() as f32) as u8,
                            ),
                        )
                    } else {
                        p.card_stroke
                    };
                    ui.painter()
                        .rect_stroke(s_rect, egui::Rounding::same(99.0), s_stroke);
                    paint_icon(
                        ui.painter(),
                        egui::Rect::from_min_size(
                            s_rect.min + egui::vec2(10.0, 7.0),
                            egui::vec2(14.0, 14.0),
                        ),
                        UiIcon::Search,
                        ui.visuals().weak_text_color(),
                    );
                    ui.painter().text(
                        s_rect.min + egui::vec2(30.0, s_rect.height() * 0.5),
                        egui::Align2::LEFT_CENTER,
                        self.lang.tr("Tìm công cụ...", "Search tools..."),
                        egui::FontId::proportional(12.0),
                        ui.visuals().weak_text_color(),
                    );
                    // Spotlight-style keycap badge at right end of search pill
                    let cap_w = if cfg!(target_os = "macos") { 26.0 } else { 42.0 };
                    let cap_r = egui::Rect::from_min_size(
                        egui::pos2(s_rect.right() - cap_w - 6.0, s_rect.center().y - 9.0),
                        egui::vec2(cap_w, 18.0),
                    );
                    ui.painter().rect_filled(
                        cap_r,
                        egui::Rounding::same(5.0),
                        ui.visuals().widgets.inactive.weak_bg_fill,
                    );
                    ui.painter().text(
                        cap_r.center(),
                        egui::Align2::CENTER_CENTER,
                        kbd_hint,
                        egui::FontId::proportional(10.0),
                        ui.visuals().weak_text_color(),
                    );
                    if s_resp.clicked() {
                        self.cmd_palette_open = true;
                        self.cmd_palette_query.clear();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Compact circular Apple toolbar icons (Settings + Help) with smooth 100ms hover ease
                        let (g_rect, g_resp) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                        let g_hov = ui.ctx().animate_bool_with_time(
                            egui::Id::new("khc_tb_gear_hov"),
                            g_resp.hovered() || self.settings_open,
                            0.10,
                        );
                        ui.painter().rect_filled(
                            g_rect,
                            egui::Rounding::same(8.0),
                            ui.visuals().widgets.inactive.weak_bg_fill,
                        );
                        if g_hov > 0.01 {
                            ui.painter().rect_filled(
                                g_rect,
                                egui::Rounding::same(8.0),
                                egui::Color32::from_rgba_unmultiplied(
                                    p.blue.r(),
                                    p.blue.g(),
                                    p.blue.b(),
                                    (42.0 * g_hov).round() as u8,
                                ),
                            );
                        }
                        paint_icon(
                            ui.painter(),
                            g_rect.shrink(6.0),
                            UiIcon::Gear,
                            ui.visuals().text_color(),
                        );
                        if g_resp
                            .on_hover_text("Cài đặt, Cập nhật & Nhật ký")
                            .clicked()
                        {
                            self.settings_open = !self.settings_open;
                            if self.settings_open {
                                self.settings_log_cache =
                                    modules::platform::read_recent_app_log(80);
                            }
                        }

                        let (h_rect, h_resp) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                        let h_hov = ui.ctx().animate_bool_with_time(
                            egui::Id::new("khc_tb_help_hov"),
                            h_resp.hovered() || self.help_guide_open,
                            0.10,
                        );
                        ui.painter().rect_filled(
                            h_rect,
                            egui::Rounding::same(8.0),
                            ui.visuals().widgets.inactive.weak_bg_fill,
                        );
                        if h_hov > 0.01 {
                            ui.painter().rect_filled(
                                h_rect,
                                egui::Rounding::same(8.0),
                                egui::Color32::from_rgba_unmultiplied(
                                    p.blue.r(),
                                    p.blue.g(),
                                    p.blue.b(),
                                    (42.0 * h_hov).round() as u8,
                                ),
                            );
                        }
                        paint_icon(ui.painter(), h_rect.shrink(6.0), UiIcon::Help, p.blue);
                        if h_resp.on_hover_text(self.lang.tr("Hướng dẫn nhanh", "Quick Guide")).clicked() {
                            self.help_guide_open = !self.help_guide_open;
                        }

                        if ui
                            .add_sized(
                                [46.0, 26.0],
                                egui::Button::new(
                                    egui::RichText::new(if self.pro_mode {
                                        "PRO"
                                    } else {
                                        self.lang.tr("Cơ bản", "Basic")
                                    })
                                    .size(11.0)
                                    .strong()
                                    .color(if self.pro_mode {
                                        p.blue
                                    } else {
                                        ui.visuals().text_color()
                                    }),
                                )
                                .rounding(egui::Rounding::same(7.0)),
                            )
                            .on_hover_text(self.lang.tr(
                                "Chuyển chế độ Cơ bản (gọn cho người mới) ↔ Chế độ Pro (đầy đủ cho kỹ thuật viên)",
                                "Toggle Basic Mode (clean) ↔ Pro Mode (all technician tools)",
                            ))
                            .clicked()
                        {
                            self.pro_mode = !self.pro_mode;
                            self.persist_settings();
                            self.toast_msg = Some((
                                if self.pro_mode {
                                    self.lang
                                        .tr(
                                            "Đã bật chế độ Kỹ thuật viên (Pro — đầy đủ công cụ)",
                                            "Switched to Technician Mode (Pro)",
                                        )
                                        .to_string()
                                } else {
                                    self.lang
                                        .tr(
                                            "Đã bật chế độ Cơ bản (giao diện gọn cho người mới)",
                                            "Switched to Basic Mode (simplified UI)",
                                        )
                                        .to_string()
                                },
                                Instant::now(),
                            ));
                        }

                        if ui
                            .add_sized(
                                [30.0, 26.0],
                                egui::Button::new(
                                    egui::RichText::new(self.lang.code().to_ascii_uppercase())
                                        .size(11.0)
                                        .strong(),
                                )
                                .rounding(egui::Rounding::same(7.0)),
                            )
                            .on_hover_text("Đổi ngôn ngữ / Switch Language (VI / EN)")
                            .clicked()
                        {
                            self.lang = self.lang.toggle();
                            self.persist_settings();
                            self.toast_msg = Some((
                                self.lang
                                    .tr(
                                        "Đã chuyển ngôn ngữ: Tiếng Việt",
                                        "Language switched: English (EN)",
                                    )
                                    .to_string(),
                                Instant::now(),
                            ));
                        }

                        // Apple Segmented Control (Sáng | Tối)
                        let seg_track = if self.dark_mode {
                            egui::Color32::from_rgb(36, 36, 42)
                        } else {
                            egui::Color32::from_rgb(218, 218, 226)
                        };
                        egui::Frame::none()
                            .fill(seg_track)
                            .rounding(egui::Rounding::same(99.0))
                            .inner_margin(egui::Margin::same(2.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let (d_bg, d_fg) = if self.dark_mode {
                                        (p.blue, egui::Color32::WHITE)
                                    } else {
                                        (seg_track, egui::Color32::from_rgb(76, 76, 86))
                                    };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("☾ Tối")
                                                    .size(11.5)
                                                    .strong()
                                                    .color(d_fg),
                                            )
                                            .rounding(egui::Rounding::same(99.0))
                                            .stroke(egui::Stroke::NONE)
                                            .fill(d_bg)
                                            .min_size(egui::vec2(54.0, 22.0)),
                                        )
                                        .clicked()
                                        && !self.dark_mode
                                    {
                                        self.dark_mode = true;
                                        self.dwm_sync_frames = 3;
                                        apply_app_style(ctx, true);
                                        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(
                                            egui::SystemTheme::Dark,
                                        ));
                                        modules::platform::sync_windows_titlebar_theme(true);
                                    }
                                    let (l_bg, l_fg) = if !self.dark_mode {
                                        (egui::Color32::WHITE, egui::Color32::from_rgb(20, 20, 24))
                                    } else {
                                        (seg_track, egui::Color32::from_rgb(165, 165, 176))
                                    };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("☀ Sáng")
                                                    .size(11.5)
                                                    .strong()
                                                    .color(l_fg),
                                            )
                                            .rounding(egui::Rounding::same(99.0))
                                            .stroke(egui::Stroke::NONE)
                                            .fill(l_bg)
                                            .min_size(egui::vec2(58.0, 22.0)),
                                        )
                                        .clicked()
                                        && self.dark_mode
                                    {
                                        self.dark_mode = false;
                                        self.dwm_sync_frames = 3;
                                        apply_app_style(ctx, false);
                                        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(
                                            egui::SystemTheme::Light,
                                        ));
                                        modules::platform::sync_windows_titlebar_theme(false);
                                    }
                                });
                            });

                        // 1-Click Quick Pass CTA pill
                        if self.quick_pass == QuickPassStage::RunningAll {
                            ui.spinner();
                        } else if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("⚡ Kiểm tra 1 chạm")
                                        .size(12.0)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                )
                                .fill(p.blue)
                                .stroke(egui::Stroke::NONE)
                                .rounding(egui::Rounding::same(8.0))
                                .min_size(egui::vec2(0.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.start_quick_pass();
                        }
                    });
                });
            });

        let compact_sidebar = self.sidebar_collapsed || ctx.screen_rect().width() < 960.0;
        let sb_w = ctx.animate_value_with_time(
            egui::Id::new("khc_sb_width"),
            if compact_sidebar { 58.0 } else { 226.0 },
            0.18,
        );
        let show_sb_labels = sb_w > 135.0;
        egui::SidePanel::left("khc_boot_sidebar")
            .resizable(false)
            .exact_width(sb_w)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(p.sidebar_bg)
                    .stroke(p.card_stroke)
                    .inner_margin(egui::Margin::symmetric(
                        if show_sb_labels { 10.0 } else { 8.0 },
                        10.0,
                    )),
            )
            .show(ctx, |ui| {
                // Apple macOS 7-destination sidebar (zero scrolling, spacious 34px rows, smooth sliding drawer)
                type SidebarItem<'a> = (Tab, UiIcon, &'a str, &'a [Tab]);
                let l = self.lang;
                ui.horizontal(|ui| {
                    if show_sb_labels {
                        ui.label(
                            egui::RichText::new(l.tr("ĐIỀU HƯỚNG", "NAVIGATION"))
                                .size(10.0)
                                .strong()
                                .weak(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let toggle_lbl = if compact_sidebar { "»" } else { "«" };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(toggle_lbl).size(13.0).strong(),
                                )
                                .frame(false),
                            )
                            .on_hover_text(l.tr(
                                "Thu gọn / Mở rộng Sidebar (Ctrl+B)",
                                "Collapse / Expand Sidebar (Ctrl+B)",
                            ))
                            .clicked()
                        {
                            self.sidebar_collapsed = !self.sidebar_collapsed;
                        }
                    });
                });
                let sidebar_items: [SidebarItem<'_>; 7] = [
                    (
                        Tab::Launcher,
                        UiIcon::Home,
                        l.tr("Trang chủ", "Home"),
                        &[Tab::Launcher],
                    ),
                    (
                        Tab::NetDeploy,
                        UiIcon::Window,
                        l.tr("Cài Windows", "Install Windows"),
                        &[Tab::NetDeploy],
                    ),
                    (
                        Tab::Downloader,
                        UiIcon::Download,
                        l.tr("Phần mềm & ISO", "Apps & ISOs"),
                        &[Tab::Downloader],
                    ),
                    (
                        Tab::UsbBoot,
                        UiIcon::Usb,
                        l.tr("USB & WinPE ISO", "USB & WinPE ISO"),
                        &[Tab::UsbBoot],
                    ),
                    (
                        Tab::Forensics,
                        UiIcon::Disk,
                        l.tr("Ổ đĩa & Dữ liệu", "Disks & Data"),
                        &[Tab::Forensics, Tab::Partition, Tab::Disk],
                    ),
                    (
                        Tab::OfflineWin,
                        UiIcon::Shield,
                        l.tr("Sửa lỗi & Cứu hộ", "Repair & Rescue"),
                        &[Tab::OfflineWin, Tab::Rescue, Tab::WinPeShell],
                    ),
                    (
                        Tab::ProDiag,
                        UiIcon::Pulse,
                        l.tr("Kiểm tra máy", "Diagnostics"),
                        &[
                            Tab::ProDiag,
                            Tab::Hardware,
                            Tab::Stress,
                            Tab::Peripherals,
                            Tab::Report,
                        ],
                    ),
                ];

                ui.add_space(2.0);
                let mut active_row_rect: Option<egui::Rect> = None;
                let pulse_t = ((ctx.input(|i| i.time) * 3.2).sin() * 0.5 + 0.5) as f32;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (idx, &(primary_tab, icon, label, group_tabs)) in
                        sidebar_items.iter().enumerate()
                    {
                        if show_sb_labels {
                            let section_hdr = match idx {
                                0 => Some(l.tr("TỔNG QUAN", "OVERVIEW")),
                                1 => Some(l.tr("CÀI ĐẶT & KHỞI ĐỘNG", "DEPLOY & BOOT")),
                                4 => Some(l.tr("CỨU HỘ & KIỂM TRA", "RESCUE & DIAGNOSTICS")),
                                _ => None,
                            };
                            if let Some(hdr) = section_hdr {
                                if idx > 0 {
                                    ui.add_space(8.0);
                                }
                                ui.label(egui::RichText::new(hdr).size(10.0).strong().weak());
                                ui.add_space(1.0);
                            }
                        } else if idx == 1 || idx == 4 {
                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(2.0);
                        }
                        let selected = group_tabs.contains(&self.active_tab);
                        let is_busy_group = match primary_tab {
                            Tab::NetDeploy => self.net_deploy.is_deploy_running(),
                            Tab::Downloader => self.downloader.is_running(),
                            Tab::UsbBoot => self.usb_boot.is_running(),
                            Tab::Forensics => {
                                self.forensics.is_busy()
                                    || self.partition_pro.is_busy()
                                    || self.disk_bench.is_running()
                            }
                            Tab::OfflineWin => {
                                self.offline_win.is_busy() || self.winpe_shell.is_busy()
                            }
                            Tab::ProDiag => {
                                self.stress.is_running()
                                    || self.stress.is_ram_running()
                                    || self.pro_diag.gpu_stress_active
                                    || self.quick_pass == QuickPassStage::RunningAll
                            }
                            _ => false,
                        };
                        let row_w = (sb_w - if show_sb_labels { 22.0 } else { 18.0 }).max(38.0);
                        let (row_r, resp) =
                            ui.allocate_exact_size(egui::vec2(row_w, 34.0), egui::Sense::click());
                        // Apple System Settings: smooth 120ms hover ease + unified selection pill + sliding left indicator
                        let hover_t = ui.ctx().animate_bool_with_time(
                            resp.id.with("sb_hov"),
                            resp.hovered(),
                            0.12,
                        );
                        if selected {
                            active_row_rect = Some(row_r);
                            let sel_bg = egui::Color32::from_rgba_unmultiplied(
                                p.blue.r(),
                                p.blue.g(),
                                p.blue.b(),
                                if self.dark_mode { 44 } else { 28 },
                            );
                            ui.painter()
                                .rect_filled(row_r, egui::Rounding::same(8.0), sel_bg);
                        } else if hover_t > 0.01 {
                            let h_col = ui.visuals().widgets.hovered.weak_bg_fill;
                            let bg = egui::Color32::from_rgba_unmultiplied(
                                h_col.r(),
                                h_col.g(),
                                h_col.b(),
                                ((h_col.a() as f32) * hover_t).round() as u8,
                            );
                            ui.painter()
                                .rect_filled(row_r, egui::Rounding::same(8.0), bg);
                        }
                        let fg = if selected {
                            if self.dark_mode {
                                egui::Color32::WHITE
                            } else {
                                p.blue
                            }
                        } else {
                            ui.visuals().text_color()
                        };
                        let badge_col = match primary_tab {
                            Tab::Launcher => p.blue,
                            Tab::NetDeploy => egui::Color32::from_rgb(10, 132, 255),
                            Tab::Downloader => p.teal,
                            Tab::UsbBoot => p.orange,
                            Tab::Forensics => p.purple,
                            Tab::OfflineWin => p.red,
                            _ => p.green,
                        };
                        let ic_rect = if !show_sb_labels {
                            egui::Rect::from_center_size(row_r.center(), egui::vec2(22.0, 22.0))
                        } else {
                            egui::Rect::from_min_size(
                                row_r.min + egui::vec2(10.0, 6.0),
                                egui::vec2(22.0, 22.0),
                            )
                        };
                        let ic_rect = if resp.is_pointer_button_down_on() {
                            ic_rect.shrink(1.2)
                        } else {
                            ic_rect
                        };
                        ui::theme::paint_squircle_badge(ui.painter(), ic_rect, icon, badge_col);
                        if show_sb_labels {
                            ui.painter().text(
                                row_r.min + egui::vec2(40.0, row_r.height() * 0.5),
                                egui::Align2::LEFT_CENTER,
                                label,
                                egui::FontId::proportional(13.0),
                                fg,
                            );
                        }
                        if is_busy_group {
                            let dot_c = if compact_sidebar {
                                egui::pos2(row_r.right() - 6.0, row_r.top() + 7.0)
                            } else {
                                egui::pos2(row_r.right() - 12.0, row_r.center().y)
                            };
                            let halo_r = 4.6 + pulse_t * 3.0;
                            let halo_a = (95.0 - pulse_t * 58.0).round() as u8;
                            ui.painter().circle_filled(
                                dot_c,
                                halo_r,
                                egui::Color32::from_rgba_unmultiplied(
                                    p.green.r(),
                                    p.green.g(),
                                    p.green.b(),
                                    halo_a,
                                ),
                            );
                            ui.painter().circle_filled(dot_c, 3.2, p.green);
                            ctx.request_repaint_after(Duration::from_millis(33));
                        }
                        let resp = if compact_sidebar {
                            resp.on_hover_text(label)
                        } else {
                            resp
                        };
                        if resp.clicked() && !selected {
                            self.active_tab = primary_tab;
                        }
                    }
                });
                // Sliding vertical active indicator pill (160ms smooth spring travel between sidebar rows)
                if let Some(ar) = active_row_rect {
                    let ind_top = ctx.animate_value_with_time(
                        egui::Id::new("khc_sb_ind_top"),
                        ar.top() + 8.0,
                        0.16,
                    );
                    let ind_bot = ind_top + (ar.height() - 16.0);
                    let ind = egui::Rect::from_min_max(
                        egui::pos2(ar.left() + 2.0, ind_top),
                        egui::pos2(ar.left() + 4.5, ind_bot),
                    );
                    ui.painter()
                        .rect_filled(ind, egui::Rounding::same(2.0), p.blue);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let s = &self.probe.snapshot;
                    let cpu_frac = (s.cpu_usage_pct / 100.0).clamp(0.0, 1.0);
                    let ram_frac = if s.ram_total_gb > 0.0 {
                        (s.ram_used_gb / s.ram_total_gb).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    let meter_col = |f: f32| {
                        if f > 0.85 {
                            p.red
                        } else if f > 0.65 {
                            p.orange
                        } else {
                            p.green
                        }
                    };
                    if !show_sb_labels {
                        ui.label(
                            egui::RichText::new(format!("R {:.0}%", ram_frac * 100.0))
                                .size(9.5)
                                .strong()
                                .color(meter_col(ram_frac)),
                        );
                        ui.label(
                            egui::RichText::new(format!("C {:.0}%", s.cpu_usage_pct))
                                .size(9.5)
                                .strong()
                                .color(meter_col(cpu_frac)),
                        );
                    } else {
                        ui::theme::apple_progress(
                            ui,
                            ram_frac,
                            meter_col(ram_frac),
                            Some(&format!("{:.0}/{:.0}G", s.ram_used_gb, s.ram_total_gb)),
                        );
                        ui.label(egui::RichText::new("RAM").size(10.5).weak());
                        ui::theme::apple_progress(
                            ui,
                            cpu_frac,
                            meter_col(cpu_frac),
                            Some(&format!("{:.0}%", s.cpu_usage_pct)),
                        );
                        ui.label(egui::RichText::new("CPU").size(10.5).weak());
                    }
                    ui.separator();
                });
            });

        // Compact VS Code / Linear style bottom status bar (24px)
        egui::TopBottomPanel::bottom("khc_status_bar")
            .exact_height(24.0)
            .frame(
                egui::Frame::none()
                    .fill(p.sidebar_bg)
                    .stroke(p.card_stroke)
                    .inner_margin(egui::Margin::symmetric(12.0, 2.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let env_col = if self.is_admin { p.green } else { p.orange };
                    let (dr, _) =
                        ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                    ui.painter().circle_filled(dr.center(), 3.5, env_col);
                    let env_lbl = if self.is_admin {
                        "Admin"
                    } else {
                        self.lang.tr("Quyền thường", "Standard")
                    };
                    ui.label(egui::RichText::new(env_lbl).size(11.0).weak());
                    ui.label(egui::RichText::new("·").size(11.0).weak());
                    let usb_n = self.usb_boot.usb_drives.len();
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(format!("USB: {usb_n}"))
                                    .size(11.0)
                                    .color(if usb_n > 0 {
                                        p.green
                                    } else {
                                        ui.visuals().weak_text_color()
                                    }),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .clicked()
                    {
                        self.active_tab = Tab::UsbBoot;
                    }
                    ui.label(egui::RichText::new("·").size(11.0).weak());
                    ui.label(
                        egui::RichText::new(if self.pro_mode {
                            "PRO"
                        } else {
                            self.lang.tr("Cơ bản", "Basic")
                        })
                        .size(11.0)
                        .color(p.blue),
                    );
                    // Global background task indicator (visible across all tabs)
                    let active_bg: Option<(&str, Tab)> = if self.net_deploy.is_deploy_running() {
                        Some(("Đang cài Windows...", Tab::NetDeploy))
                    } else if self.usb_boot.is_running() {
                        Some(("Đang xử lý USB Boot...", Tab::UsbBoot))
                    } else if self.downloader.is_running() {
                        Some(("Đang tải/cài phần mềm...", Tab::Downloader))
                    } else if self.forensics.is_busy() {
                        Some(("Đang quét/cứu dữ liệu...", Tab::Forensics))
                    } else if self.partition_pro.is_busy() {
                        Some(("Đang xử lý phân vùng...", Tab::Partition))
                    } else if self.disk_bench.is_running() {
                        Some(("Đang đo tốc độ SSD...", Tab::Disk))
                    } else if self.stress.is_running() || self.stress.is_ram_running() {
                        Some(("Đang Stress CPU/RAM...", Tab::Stress))
                    } else if self.offline_win.is_busy() {
                        Some(("Đang sửa lỗi Windows...", Tab::OfflineWin))
                    } else {
                        None
                    };
                    if let Some((task_lbl, task_tab)) = active_bg {
                        ui.label(egui::RichText::new("·").size(11.0).weak());
                        let (dr, _) =
                            ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                        let p_t = ((ctx.input(|i| i.time) * 3.2).sin() * 0.5 + 0.5) as f32;
                        ui.painter().circle_filled(
                            dr.center(),
                            3.8 + p_t * 2.4,
                            egui::Color32::from_rgba_unmultiplied(
                                p.green.r(),
                                p.green.g(),
                                p.green.b(),
                                (90.0 - p_t * 55.0).round() as u8,
                            ),
                        );
                        ui.painter().circle_filled(dr.center(), 2.8, p.green);
                        ctx.request_repaint_after(Duration::from_millis(33));
                        if ui
                            .add(
                                egui::Label::new(
                                    egui::RichText::new(task_lbl)
                                        .size(11.0)
                                        .strong()
                                        .color(p.green),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .clicked()
                        {
                            self.active_tab = task_tab;
                        }
                        if ui
                            .small_button(egui::RichText::new("■ Dừng").size(10.0).color(p.red))
                            .on_hover_text("Dừng các tác vụ nền đang chạy")
                            .clicked()
                        {
                            self.forensics.cancel();
                            self.stress.stop_cpu();
                            self.pro_diag.gpu_stress_active = false;
                            self.pro_diag.psu_combo_active = false;
                            self.quick_pass = QuickPassStage::Idle;
                            self.toast_msg = Some((
                                "Đã gửi lệnh dừng các tác vụ nền.".to_string(),
                                Instant::now(),
                            ));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .weak(),
                        );
                        ui.label(egui::RichText::new("·").size(11.0).weak());
                        ui.label(egui::RichText::new("Ctrl+K · F1").size(11.0).weak());
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style())
                    .fill(p.canvas_bg)
                    .inner_margin(egui::Margin::symmetric(20.0, 14.0)),
            )
            .show(ctx, |ui| {
                // Floating Apple HUD Toast pill (bottom-center, smooth slide/fade, click × to dismiss)
                if let Some((ref msg, since)) = self.toast_msg.clone() {
                    let elapsed = since.elapsed().as_secs_f32();
                    if elapsed < 4.0 {
                        if ui::theme::apple_hud_toast(ctx, self.dark_mode, msg, elapsed) {
                            self.toast_msg = None;
                        }
                    } else {
                        self.toast_msg = None;
                    }
                }
                // Apple top Segmented Control for grouped destinations (Basic mode shows simplified tabs)
                let sub_group: Option<(&[Tab], &[&str])> = match self.active_tab {
                    Tab::Forensics | Tab::Partition | Tab::Disk => {
                        if self.pro_mode {
                            Some((
                                &[Tab::Forensics, Tab::Partition, Tab::Disk],
                                &["Cứu Dữ Liệu", "Phân Vùng & Clone", "Đo tốc độ SSD"],
                            ))
                        } else {
                            Some((
                                &[Tab::Forensics, Tab::Disk],
                                &["Cứu Dữ Liệu", "Đo tốc độ SSD"],
                            ))
                        }
                    }
                    Tab::OfflineWin | Tab::Rescue | Tab::WinPeShell => {
                        if self.pro_mode {
                            Some((
                                &[Tab::OfflineWin, Tab::Rescue, Tab::WinPeShell],
                                &[
                                    "BitLocker · Pass · WIM",
                                    "Cứu Hộ & Sửa Boot",
                                    "WinPE Shell & Tệp",
                                ],
                            ))
                        } else {
                            Some((
                                &[Tab::OfflineWin, Tab::Rescue],
                                &["Mở khóa · Pass", "Cứu Hộ & Sửa Boot"],
                            ))
                        }
                    }
                    Tab::ProDiag | Tab::Hardware | Tab::Stress | Tab::Peripherals | Tab::Report => {
                        if self.pro_mode {
                            Some((
                                &[
                                    Tab::ProDiag,
                                    Tab::Hardware,
                                    Tab::Stress,
                                    Tab::Peripherals,
                                    Tab::Report,
                                ],
                                &[
                                    "Tổng thể",
                                    "Thông số",
                                    "Stress CPU/RAM",
                                    "Màn · Phím · Chuột",
                                    "Biên bản",
                                ],
                            ))
                        } else {
                            Some((
                                &[Tab::ProDiag, Tab::Peripherals, Tab::Report],
                                &["Tổng thể", "Màn · Phím · Chuột", "Biên bản"],
                            ))
                        }
                    }
                    _ => None,
                };
                if let Some((tabs, labels)) = sub_group {
                    let mut idx =
                        tabs.iter().position(|&t| t == self.active_tab).unwrap_or(0) as u8;
                    ui::theme::apple_segmented_bar(ui, self.dark_mode, &mut idx, labels);
                    if let Some(&new_tab) = tabs.get(idx as usize) {
                        self.active_tab = new_tab;
                    }
                }
                // Tab Slide-Up (6px) + Micro-Fade (120ms) transition on tab switch (0% idle CPU)
                let fade_id = egui::Id::new("khc_tab_micro_fade");
                let now_t = ctx.input(|i| i.time);
                let cur_tab_id = self.active_tab as u8;
                let (prev_tab, switched_at): (u8, f64) = ctx
                    .data(|d| d.get_temp::<(u8, f64)>(fade_id))
                    .unwrap_or((cur_tab_id, -1.0));
                let switched_at = if prev_tab != cur_tab_id {
                    ctx.data_mut(|d| d.insert_temp(fade_id, (cur_tab_id, now_t)));
                    now_t
                } else {
                    switched_at
                };
                let fade_elapsed = (now_t - switched_at) as f32;
                let slide_top = if (0.0..0.12).contains(&fade_elapsed) {
                    let t = 1.0 - (fade_elapsed / 0.12).clamp(0.0, 1.0);
                    6.0 * t * t
                } else {
                    0.0
                };
                let content_rect = ui.available_rect_before_wrap();
                egui::ScrollArea::vertical()
                    .id_salt(("khc_tab_scroll", self.active_tab as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let top_rect =
                            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(1.0, 1.0));
                        // Apple System Settings centered reading canvas (max 1120px on wide 2K/4K displays)
                        let avail_w = ui.available_width();
                        let side_pad = ((avail_w - 1120.0) * 0.5).max(0.0);
                        egui::Frame::none()
                            .inner_margin(egui::Margin {
                                left: side_pad,
                                right: side_pad + 12.0,
                                top: slide_top,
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
                        if ui.min_rect().height() > 680.0 {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                if ui::theme::small_btn(ui, true, "↑ Lên đầu trang") {
                                    ui.scroll_to_rect_animation(
                                        top_rect,
                                        Some(egui::Align::TOP),
                                        egui::style::ScrollAnimation::duration(0.22),
                                    );
                                }
                            });
                        }
                    });
                if (0.0..0.12).contains(&fade_elapsed) {
                    let frac = 1.0 - (fade_elapsed / 0.12).clamp(0.0, 1.0);
                    let veil_a = (frac * 115.0).round() as u8;
                    ui.painter().rect_filled(
                        content_rect,
                        egui::Rounding::ZERO,
                        egui::Color32::from_rgba_unmultiplied(
                            p.canvas_bg.r(),
                            p.canvas_bg.g(),
                            p.canvas_bg.b(),
                            veil_a,
                        ),
                    );
                    ctx.request_repaint();
                }
            });

        // Smooth 180ms Theme Cross-Fade veil when toggling Dark <-> Light (0% idle CPU)
        let theme_xf_id = egui::Id::new("khc_theme_xfade");
        let now_xf = ctx.input(|i| i.time);
        let (prev_dark, xf_at): (bool, f64) = ctx
            .data(|d| d.get_temp::<(bool, f64)>(theme_xf_id))
            .unwrap_or((self.dark_mode, -1.0));
        let (xf_from_dark, xf_at) = if prev_dark != self.dark_mode {
            ctx.data_mut(|d| d.insert_temp(theme_xf_id, (self.dark_mode, now_xf)));
            (prev_dark, now_xf)
        } else {
            (!self.dark_mode, xf_at)
        };
        let xf_elapsed = (now_xf - xf_at) as f32;
        if xf_at > 0.0 && (0.0..0.18).contains(&xf_elapsed) {
            let t = 1.0 - (xf_elapsed / 0.18).clamp(0.0, 1.0);
            let old_bg = palette(xf_from_dark).canvas_bg;
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("khc_theme_xfade_veil"),
            ))
            .rect_filled(
                ctx.screen_rect(),
                egui::Rounding::ZERO,
                egui::Color32::from_rgba_unmultiplied(
                    old_bg.r(),
                    old_bg.g(),
                    old_bg.b(),
                    (t * t * 185.0).round() as u8,
                ),
            );
            ctx.request_repaint();
        }

        if self.cmd_palette_open {
            self.render_command_palette(ctx);
        }
        if let Some(action) = self.pending_danger {
            self.render_danger_confirm_modal(ctx, action);
        }
        if self.help_guide_open {
            self.render_help_guide_modal(ctx);
        }
        if self.settings_open {
            self.render_settings_modal(ctx);
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    #[inline(never)]
    fn render_settings_modal(&mut self, ctx: &egui::Context) {
        let ease = ui::theme::paint_modal_backdrop(ctx, self.dark_mode);
        let p = palette(self.dark_mode);
        let mut open = self.settings_open;
        egui::Window::new("⚙ Cài Đặt & Nhật Ký Hệ Thống")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, (1.0 - ease) * -10.0])
            .show(ctx, |ui| {
                // Apple System Settings Grouped Inset List
                ui::theme::show_card(ui, self.dark_mode, &mut |ui| {
                    ui::theme::setting_row(ui, "Tên kỹ thuật viên", true, &mut |ui| {
                        ui.add_sized(
                            [260.0, 28.0],
                            egui::TextEdit::singleline(&mut self.technician_name)
                                .vertical_align(egui::Align::Center),
                        );
                    });
                    ui::theme::setting_row(ui, "Thư mục lưu biên bản", true, &mut |ui| {
                        ui::theme::dir_input_browse(
                            ui,
                            "",
                            &mut self.report_dir,
                            230.0,
                            "Thư mục báo cáo...",
                        );
                    });
                    ui::theme::setting_row(ui, "Kho ISO mặc định", true, &mut |ui| {
                        ui::theme::dir_input_browse(
                            ui,
                            "",
                            &mut self.usb_boot.iso_repo_dir,
                            230.0,
                            "Thư mục ISO...",
                        );
                    });
                    ui::theme::setting_row(
                        ui,
                        "Tự cập nhật âm thầm App & USB",
                        true,
                        &mut |ui| {
                            ui::theme::apple_toggle(ui, &mut self.auto_update, "");
                        },
                    );
                    ui::theme::setting_row(ui, "Giao diện (Appearance)", true, &mut |ui| {
                        if ui::theme::appearance_thumbnail_card(
                            ui,
                            false,
                            !self.dark_mode,
                            "Sáng (Light)",
                            p.blue,
                        ) && self.dark_mode
                        {
                            self.dark_mode = false;
                            apply_app_style(ctx, false);
                            self.persist_settings();
                        }
                        ui.add_space(8.0);
                        if ui::theme::appearance_thumbnail_card(
                            ui,
                            true,
                            self.dark_mode,
                            "Tối (Dark)",
                            p.blue,
                        ) && !self.dark_mode
                        {
                            self.dark_mode = true;
                            apply_app_style(ctx, true);
                            self.persist_settings();
                        }
                    });
                    ui::theme::setting_row(
                        ui,
                        "Màu nhấn giao diện (Accent Color)",
                        true,
                        &mut |ui| {
                            let cur = ui::theme::get_accent_idx();
                            for (idx, (name, col_d, col_l)) in
                                ui::theme::ACCENT_PRESETS.iter().enumerate()
                            {
                                let col = if self.dark_mode { *col_d } else { *col_l };
                                let (r, resp) = ui.allocate_exact_size(
                                    egui::vec2(22.0, 22.0),
                                    egui::Sense::click(),
                                );
                                ui.painter().circle_filled(r.center(), 8.5, col);
                                if cur as usize == idx {
                                    // macOS Sequoia signature white center dot inside active accent swatch
                                    ui.painter().circle_filled(
                                        r.center(),
                                        3.2,
                                        egui::Color32::WHITE,
                                    );
                                }
                                if resp.on_hover_text(*name).clicked() {
                                    self.accent_idx = idx as u8;
                                    ui::theme::set_accent_idx(self.accent_idx);
                                    self.persist_settings();
                                }
                            }
                        },
                    );
                    ui::theme::setting_row(ui, "Cỡ chữ giao diện (HiDPI)", false, &mut |ui| {
                        if ui::theme::small_btn(ui, true, "+") {
                            self.ui_zoom = (self.ui_zoom + 0.1).clamp(0.80, 1.50);
                            ctx.set_zoom_factor(self.ui_zoom);
                        }
                        if ui::theme::small_btn(ui, true, &format!("{:.0}%", self.ui_zoom * 100.0))
                        {
                            self.ui_zoom = 1.0;
                            ctx.set_zoom_factor(1.0);
                        }
                        if ui::theme::small_btn(ui, true, "−") {
                            self.ui_zoom = (self.ui_zoom - 0.1).clamp(0.80, 1.50);
                            ctx.set_zoom_factor(self.ui_zoom);
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui::theme::apple_button(ui, "Lưu cài đặt", p.green).clicked() {
                        self.persist_settings();
                        self.toast_msg = Some(("Đã lưu cấu hình KHC Boot!".into(), Instant::now()));
                    }
                    if self.updater.is_busy() {
                        ui.spinner();
                    } else if ui::theme::small_btn(ui, true, "Kiểm tra cập nhật ngay") {
                        self.updater.check_and_download_async();
                    }
                    let up_st = self.updater.status();
                    if !up_st.is_empty() {
                        ui.label(egui::RichText::new(up_st).small().weak());
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    crate::ui::theme::strong(ui, "Nhật ký hoạt động (~/.khc-boot/khc-boot.log)");
                    if ui::theme::small_btn(ui, true, "Làm mới") {
                        self.settings_log_cache = modules::platform::read_recent_app_log(80);
                    }
                    if ui::theme::small_btn(ui, true, "Sao chép") {
                        ctx.copy_text(self.settings_log_cache.clone());
                    }
                    if ui::theme::small_btn(ui, true, "Xóa log") {
                        modules::platform::clear_app_log();
                        self.settings_log_cache = modules::platform::read_recent_app_log(80);
                    }
                });
                ui::theme::vscroll(ui, "khc_settings_log_scroll", 160.0, &mut |ui| {
                    ui.monospace(&self.settings_log_cache);
                });
            });
        self.settings_open = open;
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    #[inline(never)]
    fn render_danger_confirm_modal(
        &mut self,
        ctx: &egui::Context,
        action: crate::PendingDangerAction,
    ) {
        let ease = ui::theme::paint_modal_backdrop(ctx, self.dark_mode);
        let p = palette(self.dark_mode);
        let mut close = false;
        let mut confirmed = false;
        egui::Window::new(self.lang.tr(
            "CẢNH BÁO XÓA DỮ LIỆU",
            "DESTRUCTIVE OPERATION WARNING",
        ))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, (1.0 - ease) * -10.0))
        .default_width(440.0)
        .max_width(440.0)
        .show(ctx, |ui| {
            let (title, detail) = match action {
                crate::PendingDangerAction::CreateBootableUsb => {
                    let disk_desc = self
                        .usb_boot
                        .physical_usbs
                        .get(self.usb_boot.selected_phys_idx)
                        .map(|d| format!("Disk {} — {} ({:.1} GB)", d.disk_number, d.name, d.size_gb))
                        .unwrap_or_else(|| "(Chưa chọn ổ USB)".to_string());
                    (
                        "XÓA SẠCH ổ USB đã chọn để tạo USB Boot?",
                        format!(
                            "Ổ đích: {disk_desc}\nẢnh ISO: {}\n\nToàn bộ dữ liệu hiện có trên ổ USB này sẽ bị xóa vĩnh viễn!",
                            self.usb_boot.creator_iso_path
                        ),
                    )
                }
                crate::PendingDangerAction::DeletePartition => (
                    "XÓA PHÂN VÙNG đã chọn trên ổ đĩa?",
                    format!(
                        "Ổ đĩa: Disk {} · Phân vùng đang chọn sẽ bị xóa khỏi bảng phân vùng.\n\nHãy đảm bảo đã sao lưu dữ liệu quan trọng trước khi tiếp tục!",
                        self.partition_pro.selected_disk_idx
                    ),
                ),
                crate::PendingDangerAction::FormatVolume => (
                    "ĐỊNH DẠNG NHANH (FORMAT) phân vùng đã chọn?",
                    format!(
                        "Ổ đĩa: Disk {} · Toàn bộ tệp tin trên phân vùng đang chọn sẽ bị xóa sạch sau khi Format!",
                        self.partition_pro.selected_disk_idx
                    ),
                ),
                crate::PendingDangerAction::RestoreKhcImage => (
                    "KHÔI PHỤC ảnh .khcimg (GHI ĐÈ toàn bộ ổ đích)?",
                    format!(
                        "Tệp ảnh: {}\nĐích ghi đè: {}\n\nToàn bộ dữ liệu hiện tại trên thiết bị đích sẽ bị ghi đè hoàn toàn!",
                        self.forensics.img_dest, self.forensics.img_restore_dest
                    ),
                ),
            };
            ui::theme::status_banner(ui, title, p.red);
            ui.add_space(8.0);
            ui.label(detail);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui::theme::apple_button(
                    ui,
                    self.lang.tr("Tôi hiểu — Xóa & Thực thi", "Confirm Wipe & Run"),
                    p.red,
                )
                .clicked()
                {
                    confirmed = true;
                    close = true;
                }
                if ui::theme::small_btn(ui, true, self.lang.tr("Hủy bỏ", "Cancel")) {
                    close = true;
                }
            });
        });
        if confirmed {
            match action {
                crate::PendingDangerAction::CreateBootableUsb => {
                    self.usb_boot.creator_confirm_wipe = true;
                    self.usb_boot.create_bootable_usb_async();
                }
                crate::PendingDangerAction::DeletePartition => {
                    self.partition_pro.delete_selected_partition_async();
                }
                crate::PendingDangerAction::FormatVolume => {
                    self.partition_pro.format_volume_async();
                }
                crate::PendingDangerAction::RestoreKhcImage => {
                    self.forensics.start_restore_khc_image(false);
                }
            }
        }
        if close {
            self.pending_danger = None;
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    fn render_help_guide_modal(&mut self, ctx: &egui::Context) {
        ui::theme::paint_modal_backdrop(ctx, self.dark_mode);
        let p = palette(self.dark_mode);
        let items: &[(&str, &str, Tab, u8)] = &[
            (
                "Cài lại / Sửa Windows KHÔNG cần USB",
                "Chọn file .iso Windows → bấm Sửa lỗi (giữ dữ liệu) hoặc Cài mới sạch.",
                Tab::NetDeploy,
                0,
            ),
            (
                "Cài Windows 1 nút bấm bằng USB vào thẳng Desktop",
                "Nhập tên user → tick xác nhận → bấm nút xanh Cài Windows Tự Động.",
                Tab::NetDeploy,
                0,
            ),
            (
                "Cài xong Win: Tự tải & cài đủ phần mềm mới nhất",
                "Chọn Gói Máy Khách (hoặc tick app) → bấm Tự Tải & Cài Im Lặng.",
                Tab::Downloader,
                0,
            ),
            (
                "Làm Windows nhẹ, mượt, ít tốn pin (có hoàn tác)",
                "Chọn Standard An Toàn (hoặc Hoàn tác mặc định) → bấm Chạy WinTune Pro.",
                Tab::NetDeploy,
                1,
            ),
            (
                "Ổ C đầy đỏ / Tìm thư mục nặng & File trùng lặp",
                "Bấm Quét Dung Lượng (WizTree $MFT) hoặc Tìm File Trùng (SHA-256).",
                Tab::WinPeShell,
                0,
            ),
            (
                "Quên mật khẩu Windows / Kẹt mã PIN",
                "Nhập ổ Windows → Quét User SAM → chọn tài khoản → Xóa Pass SAM.",
                Tab::OfflineWin,
                2,
            ),
            (
                "Lỡ xóa nhầm ảnh, tài liệu Word / Excel / PDF",
                "Chọn ổ mất file → gõ .jpg,.docx,.pdf → bấm Quét & Cứu File (chỉ đọc).",
                Tab::Forensics,
                0,
            ),
            (
                "Khóa mật khẩu bảo vệ file riêng tư (.khcenc)",
                "Kéo-thả file vào app → đặt mật khẩu → bấm Mã hóa .khcenc (AEAD).",
                Tab::Forensics,
                2,
            ),
            (
                "Nhờ người thân / kỹ thuật viên sửa máy từ xa",
                "Bấm Hỗ trợ từ xa (RustDesk 1 chạm) → gửi dãy số ID cho người hỗ trợ.",
                Tab::WinPeShell,
                0,
            ),
            (
                "Tạo USB cứu hộ 1 chạm (không cần tải ADK 10 GB)",
                "Chọn đúng ổ USB → tick xác nhận → bấm Dựng WinPE Zero-ADK & Tạo USB.",
                Tab::UsbBoot,
                0,
            ),
        ];

        let mut close = false;
        let mut jump: Option<(Tab, u8)> = None;
        egui::Window::new("Hướng Dẫn Nhanh 30 Giây (100% Offline · F1)")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(640.0, 470.0))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(
                        "Chọn nhanh việc bạn muốn làm rồi bấm 'Mở ngay →' (hoặc nhấn Ctrl+K để tìm ngay bất kỳ tính năng nào).",
                    )
                    .small()
                    .weak(),
                );
                ui.separator();
                ui::theme::vscroll(ui, "khc_help_scroll", 370.0, &mut |ui| {
                    ui::theme::show_card(ui, self.dark_mode, &mut |ui| {
                        for (i, &(title, steps, tab, sub)) in items.iter().enumerate() {
                            let (ic, acc) = match tab {
                                Tab::NetDeploy => (UiIcon::Window, p.blue),
                                Tab::Downloader => (UiIcon::Download, p.green),
                                Tab::UsbBoot => (UiIcon::Usb, p.purple),
                                Tab::Forensics => (UiIcon::Search, p.orange),
                                Tab::OfflineWin => (UiIcon::Lock, p.teal),
                                _ => (UiIcon::Disk, p.blue),
                            };
                            ui.horizontal(|ui| {
                                ui::theme::vector_icon_badge(ui, ic, acc, 28.0);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    crate::ui::theme::strong(ui, title);
                                    ui.label(egui::RichText::new(steps).size(11.5).weak());
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui::theme::small_btn(ui, true, "Mở ngay ›") {
                                            jump = Some((tab, sub));
                                        }
                                    },
                                );
                            });
                            if i + 1 < items.len() {
                                ui.separator();
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if crate::ui::theme::btn(ui, "Đóng (Esc)") {
                        close = true;
                    }
                });
            });
        if let Some((tab, sub)) = jump {
            self.active_tab = tab;
            match tab {
                Tab::NetDeploy => self.deploy_subtab = sub,
                Tab::Forensics => self.forensics_subtab = sub,
                Tab::OfflineWin => self.offline_subtab = sub,
                _ => {}
            }
            close = true;
        }
        if close {
            self.help_guide_open = false;
        }
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    fn render_command_palette(&mut self, ctx: &egui::Context) {
        let ease = ui::theme::paint_modal_backdrop(ctx, self.dark_mode);
        let p = palette(self.dark_mode);
        let entries: &[(&str, &str, Option<Tab>)] = &[
            (
                "Bảng điều khiển (Dashboard)",
                "trang chu launcher",
                Some(Tab::Launcher),
            ),
            (
                "WinPE Shell · Wi-Fi · Quản lý Tệp · Quét ổ đầy",
                "wifi file explorer o c day dung luong wiztree dust file trung czkawka tu xa rustdesk",
                Some(Tab::WinPeShell),
            ),
            (
                "Xuất Biên bản A4 / PDF / JSON",
                "report bien ban",
                Some(Tab::Report),
            ),
            (
                "Chẩn đoán MAIN · VGA · PSU · SMART · Pin · gping",
                "pro diag smart pin mang lag ping gping driver loi",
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
                "Cứu Dữ Liệu · Bad Sector · .khcimg · Mã hóa Vault",
                "forensics recovery gpt hex lz4 mat anh mat file cuu file khoa file ma hoa vault khcenc",
                Some(Tab::Forensics),
            ),
            (
                "BitLocker · BCD · Xóa Pass · UEFI Boot · WIM",
                "offline win bitlocker uefi bcd quen pass xoa mat khau pin hello khong vao win",
                Some(Tab::OfflineWin),
            ),
            (
                "Cài Win 1 Nút · 0-USB · WinTune · SlimISO · LAN",
                "net deploy pxe http cai win khong can usb sua win nhe may toi uu wintune slimiso",
                Some(Tab::NetDeploy),
            ),
            (
                "Tải OS & Cài App Tự Động (KHC-Toolbox)",
                "download iso rustdesk cai app phan mem toolbox winget brew cap nhat",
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
                "quick pass test all kiem tra nhanh",
                None,
            ),
            (
                "◐ Chuyển giao diện Sáng / Tối (Dark / Light)",
                "theme dark light sang toi giao dien",
                None,
            ),
            (
                "🌐 Đổi ngôn ngữ Tiếng Việt / English (VI / EN)",
                "lang language ngon ngu tieng viet english",
                None,
            ),
            (
                "◧ Thu gọn / Mở rộng Sidebar (Ctrl+B)",
                "sidebar compact collapse thu gon thanh ben",
                None,
            ),
            (
                "★ Bật / Tắt chế độ Chuyên gia (PRO / Cơ bản)",
                "pro mode basic chuyen gia co ban",
                None,
            ),
            (
                "⚙ Mở Cài đặt KHC Boot (Màu nhấn · Zoom · Cập nhật)",
                "settings cai dat mau nhan accent zoom",
                None,
            ),
        ];
        let fold_vn = |s: &str| -> String {
            s.chars()
                .map(|c| match c {
                    'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ'
                    | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ'
                    | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
                    'đ' | 'Đ' => 'd',
                    'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' | 'É' | 'È'
                    | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
                    'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
                    'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ'
                    | 'ờ' | 'ở' | 'ỡ' | 'ợ' | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ'
                    | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
                    'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'Ú' | 'Ù'
                    | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
                    'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => {
                        'y'
                    }
                    other => other.to_ascii_lowercase(),
                })
                .collect()
        };
        let q = fold_vn(self.cmd_palette_query.trim());
        let filtered: Vec<(usize, &str, Option<Tab>)> = entries
            .iter()
            .enumerate()
            .filter(|(_, (title, keys, _))| {
                q.is_empty() || fold_vn(title).contains(&q) || keys.contains(&q)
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
            .anchor(egui::Align2::CENTER_TOP, [0.0, 56.0 - (1.0 - ease) * 12.0])
            .max_width(480.0)
            .show(ctx, |ui| {
                let resp = ui.add_sized(
                    [456.0, 28.0],
                    egui::TextEdit::singleline(&mut self.cmd_palette_query)
                        .hint_text("Gõ tên công cụ: raid, apfs, gpt, lz4, bitlocker, ssd, wifi..."),
                );
                resp.request_focus();
                ui.add_space(6.0);
                ui::theme::vscroll(ui, "khc_cmd_scroll", 320.0, &mut |ui| {
                    // Raycast / macOS Spotlight 110ms vertical sliding selection pill behind rows
                    let sel_slot = ui.painter().add(egui::Shape::Noop);
                    let mut sel_row_r: Option<egui::Rect> = None;
                    for (pos, &(idx, title, tab_opt)) in filtered.iter().enumerate() {
                        let is_sel = pos == self.cmd_palette_idx;
                        let (r, resp) =
                            ui.allocate_exact_size(egui::vec2(448.0, 30.0), egui::Sense::click());
                        if is_sel {
                            sel_row_r = Some(r);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                r,
                                egui::Rounding::same(8.0),
                                ui.visuals().widgets.hovered.weak_bg_fill,
                            );
                        }
                        let ic = match tab_opt {
                            Some(Tab::Launcher) => UiIcon::Home,
                            Some(Tab::NetDeploy) => UiIcon::Window,
                            Some(Tab::Downloader) => UiIcon::Download,
                            Some(Tab::UsbBoot) => UiIcon::Usb,
                            Some(Tab::Forensics | Tab::Partition | Tab::Disk) => UiIcon::Disk,
                            Some(Tab::OfflineWin | Tab::Rescue | Tab::WinPeShell) => UiIcon::Shield,
                            Some(
                                Tab::ProDiag
                                | Tab::Hardware
                                | Tab::Stress
                                | Tab::Peripherals
                                | Tab::Report,
                            ) => UiIcon::Pulse,
                            None => UiIcon::Gear,
                        };
                        let fg = if is_sel {
                            egui::Color32::WHITE
                        } else {
                            ui.visuals().text_color()
                        };
                        let ic_col = if is_sel { egui::Color32::WHITE } else { p.blue };
                        paint_icon(
                            ui.painter(),
                            egui::Rect::from_min_size(
                                r.min + egui::vec2(8.0, 7.0),
                                egui::vec2(16.0, 16.0),
                            ),
                            ic,
                            ic_col,
                        );
                        ui.painter().text(
                            r.min + egui::vec2(32.0, r.height() * 0.5),
                            egui::Align2::LEFT_CENTER,
                            title,
                            egui::FontId::proportional(13.0),
                            fg,
                        );
                        if resp.clicked() {
                            chosen = Some((idx, tab_opt));
                        }
                    }
                    if let Some(sr) = sel_row_r {
                        let sy = ui.ctx().animate_value_with_time(
                            egui::Id::new("khc_cmd_sel_y"),
                            sr.top(),
                            0.11,
                        );
                        let pr = egui::Rect::from_min_size(egui::pos2(sr.left(), sy), sr.size());
                        ui.painter().set(
                            sel_slot,
                            egui::Shape::rect_filled(pr, egui::Rounding::same(8.0), p.blue),
                        );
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
                        if crate::ui::theme::btn(ui, "Đóng") {
                            close = true;
                        }
                    });
                });
            });
        if let Some((idx, tab_opt)) = chosen {
            if let Some(t) = tab_opt {
                self.active_tab = t;
            } else {
                let action_offset = entries.len().saturating_sub(idx);
                match action_offset {
                    6 => self.start_quick_pass(),
                    5 => {
                        self.dark_mode = !self.dark_mode;
                        apply_app_style(ctx, self.dark_mode);
                        self.toast_msg = Some((
                            if self.dark_mode {
                                "Đã chuyển sang giao diện Tối".to_string()
                            } else {
                                "Đã chuyển sang giao diện Sáng".to_string()
                            },
                            Instant::now(),
                        ));
                    }
                    4 => {
                        self.lang = self.lang.toggle();
                        self.persist_settings();
                        self.toast_msg = Some((
                            self.lang
                                .tr(
                                    "Đã chuyển ngôn ngữ: Tiếng Việt",
                                    "Switched language: English",
                                )
                                .to_string(),
                            Instant::now(),
                        ));
                    }
                    3 => {
                        self.sidebar_collapsed = !self.sidebar_collapsed;
                    }
                    2 => {
                        self.pro_mode = !self.pro_mode;
                        self.persist_settings();
                        self.toast_msg = Some((
                            if self.pro_mode {
                                "Đã bật chế độ Chuyên gia (PRO)".to_string()
                            } else {
                                "Đã chuyển sang chế độ Cơ bản".to_string()
                            },
                            Instant::now(),
                        ));
                    }
                    _ => {
                        self.settings_open = true;
                    }
                }
            }
            close = true;
        }
        if close {
            self.cmd_palette_open = false;
        }
    }
}
