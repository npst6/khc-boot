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
            // 100% off-UI-thread hardware + USB root scan (zero OS/filesystem blocking on UI thread)
            self.usb_scan_ticks = self.usb_scan_ticks.wrapping_add(1);
            let scan_usb = self.auto_update
                && !self.updater.is_busy()
                && self.usb_scan_ticks.is_multiple_of(5);
            let bg_usbs = self.probe.poll_and_schedule_refresh_async(scan_usb);
            self.stress
                .push_cpu_sample(self.probe.snapshot.cpu_usage_pct);
            self.stress
                .push_freq_sample(self.probe.snapshot.cpu_freq_mhz);
            self.stress.tick_auto_stop();
            self.tick_quick_pass();
            if self.pro_diag.psu_combo_active || self.active_tab == Tab::ProDiag {
                self.pro_diag.poll_thermal_if_due();
            }
            if let Some(current_usbs) = bg_usbs {
                let newly_plugged: Vec<std::path::PathBuf> = current_usbs
                    .iter()
                    .filter(|u| !self.seen_khc_usbs.contains(u))
                    .cloned()
                    .collect();
                self.seen_khc_usbs = current_usbs;
                if !newly_plugged.is_empty() && self.auto_update && !self.updater.is_busy() {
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
                    let screen_w = ctx.screen_rect().width();
                    let narrow_tb = screen_w < 960.0;
                    if screen_w >= 1060.0 && self.active_tab != Tab::Launcher {
                        let tab_crumb = match self.active_tab {
                            Tab::NetDeploy => self.lang.tr("Cài Windows", "Install Windows"),
                            Tab::Downloader => self.lang.tr("Kho App & ISO", "Apps & ISOs"),
                            Tab::UsbBoot => self.lang.tr("Tạo USB Boot", "USB Boot"),
                            Tab::Forensics => self.lang.tr("Cứu Dữ Liệu", "Data Recovery"),
                            Tab::Partition => self.lang.tr("Phân Vùng", "Partitions"),
                            Tab::Disk => self.lang.tr("Đo Tốc Độ SSD", "Disk Bench"),
                            Tab::OfflineWin => self.lang.tr("Sửa Lỗi Win", "Win Repair"),
                            Tab::Rescue => self.lang.tr("Cứu Hộ & Key", "Rescue & Key"),
                            Tab::WinPeShell => self.lang.tr("File & Wi-Fi", "Files & Wi-Fi"),
                            Tab::ProDiag => self.lang.tr("Chẩn Đoán Pro", "Pro Diagnostics"),
                            Tab::Hardware => self.lang.tr("Phần Cứng", "Hardware"),
                            Tab::Stress => self.lang.tr("Stress CPU/RAM", "Stress Test"),
                            Tab::Peripherals => self.lang.tr("Ngoại Vi", "Peripherals"),
                            Tab::Report => self.lang.tr("Biên Bản", "Report"),
                            Tab::Launcher => "",
                        };
                        ui.label(egui::RichText::new("›").size(14.0).weak());
                        ui.label(egui::RichText::new(tab_crumb).size(12.5).strong());
                    }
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
                    let search_w = if screen_w < 780.0 {
                        116.0
                    } else if narrow_tb {
                        152.0
                    } else {
                        216.0
                    };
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

                        // 1-click Dark / Light appearance toggle pill
                        let (th_rect, th_resp) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                        let th_hov = ui.ctx().animate_bool_with_time(
                            egui::Id::new("khc_tb_theme_hov"),
                            th_resp.hovered(),
                            0.10,
                        );
                        ui.painter().rect_filled(
                            th_rect,
                            egui::Rounding::same(8.0),
                            ui.visuals().widgets.inactive.weak_bg_fill,
                        );
                        if th_hov > 0.01 {
                            ui.painter().rect_filled(
                                th_rect,
                                egui::Rounding::same(8.0),
                                egui::Color32::from_rgba_unmultiplied(
                                    p.blue.r(),
                                    p.blue.g(),
                                    p.blue.b(),
                                    (42.0 * th_hov).round() as u8,
                                ),
                            );
                        }
                        paint_icon(
                            ui.painter(),
                            th_rect.shrink(6.0),
                            if self.dark_mode {
                                UiIcon::Sun
                            } else {
                                UiIcon::Moon
                            },
                            if self.dark_mode { p.yellow } else { p.blue },
                        );
                        if th_resp
                            .on_hover_text(self.lang.tr(
                                "Đổi giao diện Sáng / Tối",
                                "Toggle Light / Dark mode",
                            ))
                            .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            apply_app_style(ctx, self.dark_mode);
                            self.persist_settings();
                        }

                        // 1-click VI / EN language toggle pill
                        let (ln_rect, ln_resp) =
                            ui.allocate_exact_size(egui::vec2(30.0, 28.0), egui::Sense::click());
                        let ln_hov = ui.ctx().animate_bool_with_time(
                            egui::Id::new("khc_tb_lang_hov"),
                            ln_resp.hovered(),
                            0.10,
                        );
                        ui.painter().rect_filled(
                            ln_rect,
                            egui::Rounding::same(8.0),
                            ui.visuals().widgets.inactive.weak_bg_fill,
                        );
                        if ln_hov > 0.01 {
                            ui.painter().rect_filled(
                                ln_rect,
                                egui::Rounding::same(8.0),
                                egui::Color32::from_rgba_unmultiplied(
                                    p.blue.r(),
                                    p.blue.g(),
                                    p.blue.b(),
                                    (42.0 * ln_hov).round() as u8,
                                ),
                            );
                        }
                        ui.painter().text(
                            ln_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            self.lang.code().to_uppercase(),
                            egui::FontId::proportional(11.0),
                            ui.visuals().text_color(),
                        );
                        if ln_resp
                            .on_hover_text(
                                self.lang
                                    .tr("Đổi ngôn ngữ (VI / EN)", "Switch language (VI / EN)"),
                            )
                            .clicked()
                        {
                            self.lang = self.lang.toggle();
                            self.persist_settings();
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
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(if self.pro_mode {
                                    "PRO"
                                } else {
                                    self.lang.tr("Cơ bản", "Basic")
                                })
                                .size(11.0)
                                .strong()
                                .color(p.blue),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .on_hover_text(self.lang.tr(
                            "Bấm để chuyển chế độ PRO / Cơ bản",
                            "Click to toggle PRO / Basic mode",
                        ))
                        .clicked()
                    {
                        self.pro_mode = !self.pro_mode;
                        self.persist_settings();
                    }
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
                // Apple top Segmented Control for grouped destinations (bilingual VI/EN; Basic mode simplifies tabs)
                let l = self.lang;
                let sub_group: Option<(&[Tab], Vec<&str>)> = match self.active_tab {
                    Tab::Forensics | Tab::Partition | Tab::Disk => {
                        if self.pro_mode {
                            Some((
                                &[Tab::Forensics, Tab::Partition, Tab::Disk],
                                vec![
                                    l.tr("Cứu Dữ Liệu", "Data Recovery"),
                                    l.tr("Phân Vùng & Clone", "Partition & Clone"),
                                    l.tr("Đo tốc độ SSD", "Disk Bench"),
                                ],
                            ))
                        } else {
                            Some((
                                &[Tab::Forensics, Tab::Disk],
                                vec![
                                    l.tr("Cứu Dữ Liệu", "Data Recovery"),
                                    l.tr("Đo tốc độ SSD", "Disk Bench"),
                                ],
                            ))
                        }
                    }
                    Tab::OfflineWin | Tab::Rescue | Tab::WinPeShell => {
                        if self.pro_mode {
                            Some((
                                &[Tab::OfflineWin, Tab::Rescue, Tab::WinPeShell],
                                vec![
                                    l.tr("BitLocker · Pass · WIM", "BitLocker · Pass · WIM"),
                                    l.tr("Cứu Hộ & Sửa Boot", "Boot Repair & Rescue"),
                                    l.tr("WinPE Shell & Tệp", "WinPE Shell & Files"),
                                ],
                            ))
                        } else {
                            Some((
                                &[Tab::OfflineWin, Tab::Rescue],
                                vec![
                                    l.tr("Mở khóa · Pass", "Unlock · Pass"),
                                    l.tr("Cứu Hộ & Sửa Boot", "Boot Repair & Rescue"),
                                ],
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
                                vec![
                                    l.tr("Tổng thể", "Overview"),
                                    l.tr("Thông số", "Hardware"),
                                    l.tr("Stress CPU/RAM", "Stress CPU/RAM"),
                                    l.tr("Màn · Phím · Chuột", "Peripherals"),
                                    l.tr("Biên bản", "Report"),
                                ],
                            ))
                        } else {
                            Some((
                                &[Tab::ProDiag, Tab::Peripherals, Tab::Report],
                                vec![
                                    l.tr("Tổng thể", "Overview"),
                                    l.tr("Màn · Phím · Chuột", "Peripherals"),
                                    l.tr("Biên bản", "Report"),
                                ],
                            ))
                        }
                    }
                    _ => None,
                };
                if let Some((tabs, labels)) = sub_group {
                    let mut idx =
                        tabs.iter().position(|&t| t == self.active_tab).unwrap_or(0) as u8;
                    ui::theme::apple_segmented_bar(ui, self.dark_mode, &mut idx, &labels);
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
}
