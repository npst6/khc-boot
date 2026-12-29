use crate::modules::launcher::ToolLauncher;
use crate::modules::platform::{now_timestamp, open_target};
use crate::modules::report::{export_report, InspectionReport, ProDiagReportSummary};
use crate::ui::theme::{
    apple_button, apple_page_header, apple_progress, copyable_log, palette, show_card,
    show_hover_card, small_btn, UiIcon,
};
use crate::{KhcBootApp, Tab};
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    pub fn ui_launcher(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        let avail_w = ui.available_width();
        if avail_w >= 720.0 {
            ui.horizontal(|ui| {
                apple_page_header(
                    ui,
                    "⊞",
                    p.blue,
                    self.lang.tr("Bảng điều khiển KHC Boot", "KHC Boot Dashboard"),
                    self.lang.tr(
                        "Chẩn đoán phần cứng · Cứu dữ liệu tầng sâu · Cài OS Online · Cứu hộ đa nền tảng thuần Rust",
                        "Hardware diagnostics · Deep data recovery · Online OS deploy · Pure-Rust cross-platform rescue",
                    ),
                    Some((concat!("v", env!("CARGO_PKG_VERSION")), p.green)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_btn(ui, true, self.lang.tr("Quét lại Tools", "Rescan Tools")) {
                        self.launcher = ToolLauncher::discover();
                    }
                    if !self.usb_boot.usb_drives.is_empty()
                        && apple_button(
                            ui,
                            &format!("{} USB → USB Boot", self.usb_boot.usb_drives.len()),
                            p.green,
                        )
                        .clicked()
                    {
                        self.active_tab = Tab::UsbBoot;
                    }
                });
            });
        } else {
            apple_page_header(
                ui,
                "⊞",
                p.blue,
                self.lang
                    .tr("Bảng điều khiển KHC Boot", "KHC Boot Dashboard"),
                self.lang.tr(
                    "Chẩn đoán phần cứng · Cứu dữ liệu · Cài OS Online",
                    "Hardware diagnostics · Data recovery · Online OS deploy",
                ),
                Some((concat!("v", env!("CARGO_PKG_VERSION")), p.green)),
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if small_btn(ui, true, self.lang.tr("Quét lại Tools", "Rescan Tools")) {
                    self.launcher = ToolLauncher::discover();
                }
                if !self.usb_boot.usb_drives.is_empty()
                    && apple_button(
                        ui,
                        &format!("{} USB → USB Boot", self.usb_boot.usb_drives.len()),
                        p.green,
                    )
                    .clicked()
                {
                    self.active_tab = Tab::UsbBoot;
                }
            });
            ui.add_space(4.0);
        }

        // Unified "About This Mac" Hero Card (Apple System Settings style — 90% neutral, 1 clean surface)
        let snap = self.probe.snapshot.clone();
        let cpu_col = if snap.cpu_usage_pct > 80.0 {
            p.red
        } else if snap.cpu_usage_pct > 55.0 {
            p.orange
        } else {
            p.green
        };
        let ram_pct = if snap.ram_total_gb > 0.0 {
            (snap.ram_used_gb / snap.ram_total_gb) * 100.0
        } else {
            0.0
        };
        let ram_col = if ram_pct > 85.0 {
            p.red
        } else if ram_pct > 65.0 {
            p.orange
        } else {
            p.blue
        };
        show_card(ui, self.dark_mode, &mut |ui| {
            let hero_w = ui.available_width();
            let draw_host = |ui: &mut egui::Ui| {
                ui.horizontal(|ui| {
                    let (icon_r, _) =
                        ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                    crate::ui::theme::paint_squircle_badge(
                        ui.painter(),
                        icon_r,
                        UiIcon::Home,
                        p.blue,
                    );
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&snap.host_name).strong().size(16.0),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "{} {}  ·  Uptime {:.1}h",
                                    snap.os_name, snap.os_version, snap.uptime_hours
                                ))
                                .size(12.0)
                                .weak(),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "{}  ({}T · {} MHz)",
                                    snap.cpu_brand, snap.cpu_threads, snap.cpu_freq_mhz
                                ))
                                .size(11.5)
                                .weak(),
                            )
                            .wrap(),
                        );
                        if self.stress.cpu_history.len() >= 2 {
                            ui.add_space(4.0);
                            let sp_w = ui.available_width().clamp(120.0, 240.0);
                            let (sr, _) = ui
                                .allocate_exact_size(egui::vec2(sp_w, 22.0), egui::Sense::hover());
                            ui.painter().rect_filled(
                                sr,
                                egui::Rounding::same(5.0),
                                if self.dark_mode {
                                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 10)
                                } else {
                                    egui::Color32::from_rgba_unmultiplied(15, 23, 42, 10)
                                },
                            );
                            let hist = &self.stress.cpu_history;
                            let take_n = hist.len().min(28);
                            let start = hist.len() - take_n;
                            let pts: Vec<egui::Pos2> = (0..take_n)
                                .map(|i| {
                                    let x = sr.left()
                                        + 3.0
                                        + (sr.width() - 6.0)
                                            * (i as f32 / (take_n - 1).max(1) as f32);
                                    let v = (hist[start + i] / 100.0).clamp(0.0, 1.0);
                                    let y = sr.bottom() - 2.0 - (sr.height() - 4.0) * v;
                                    egui::pos2(x, y)
                                })
                                .collect();
                            let fill_col = egui::Color32::from_rgba_unmultiplied(
                                cpu_col.r(),
                                cpu_col.g(),
                                cpu_col.b(),
                                if self.dark_mode { 46 } else { 36 },
                            );
                            for w in pts.windows(2) {
                                let quad = vec![
                                    w[0],
                                    w[1],
                                    egui::pos2(w[1].x, sr.bottom() - 1.5),
                                    egui::pos2(w[0].x, sr.bottom() - 1.5),
                                ];
                                ui.painter().add(egui::Shape::convex_polygon(
                                    quad,
                                    fill_col,
                                    egui::Stroke::NONE,
                                ));
                            }
                            ui.painter()
                                .add(egui::Shape::line(pts, egui::Stroke::new(1.5_f32, cpu_col)));
                        }
                    });
                });
            };
            let draw_gauges = |ui: &mut egui::Ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let cpu_roll = ui.ctx().animate_value_with_time(
                        egui::Id::new("khc_dash_cpu_roll"),
                        snap.cpu_usage_pct,
                        0.30,
                    );
                    let ram_roll = ui.ctx().animate_value_with_time(
                        egui::Id::new("khc_dash_ram_roll"),
                        snap.ram_used_gb as f32,
                        0.30,
                    );
                    let ram_pct_roll = if snap.ram_total_gb > 0.0 {
                        (ram_roll as f64 / snap.ram_total_gb) * 100.0
                    } else {
                        0.0
                    };
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        crate::ui::theme::apple_ring_gauge(
                            ui,
                            54.0,
                            (snap.cpu_usage_pct / 100.0).clamp(0.0, 1.0),
                            cpu_col,
                            &format!("{:.0}%", cpu_roll),
                            "CPU",
                            &format!("{} MHz", snap.cpu_freq_mhz),
                        );
                        ui.add_space(12.0);
                        crate::ui::theme::apple_ring_gauge(
                            ui,
                            54.0,
                            (ram_pct as f32 / 100.0).clamp(0.0, 1.0),
                            ram_col,
                            &format!("{:.0}%", ram_pct_roll),
                            "RAM",
                            &format!("{:.1}/{:.0} GB", ram_roll, snap.ram_total_gb),
                        );
                    });
                    if let Some(sys_disk) = snap
                        .disks
                        .iter()
                        .find(|d| {
                            d.mount_point.eq_ignore_ascii_case("C:\\") || d.mount_point == "/"
                        })
                        .or_else(|| snap.disks.first())
                    {
                        let used_gb = (sys_disk.total_gb - sys_disk.free_gb).max(0.0);
                        let d_frac = if sys_disk.total_gb > 0.0 {
                            (used_gb / sys_disk.total_gb) as f32
                        } else {
                            0.0
                        };
                        let d_col = if d_frac > 0.90 {
                            p.red
                        } else if d_frac > 0.78 {
                            p.orange
                        } else {
                            p.teal
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&sys_disk.mount_point)
                                    .size(11.0)
                                    .strong()
                                    .weak(),
                            );
                            apple_progress(
                                ui,
                                d_frac,
                                d_col,
                                Some(&format!(
                                    "{:.0}/{:.0} GB ({:.0} GB trống)",
                                    used_gb, sys_disk.total_gb, sys_disk.free_gb
                                )),
                            );
                        });
                    }
                    ui.horizontal(|ui| {
                        crate::ui::theme::status_pill(
                            ui,
                            &format!("{} ổ đĩa", snap.disks.len()),
                            p.blue,
                        );
                        crate::ui::theme::status_pill(
                            ui,
                            &format!("{} USB", self.usb_boot.usb_drives.len()),
                            if self.usb_boot.usb_drives.is_empty() {
                                p.teal
                            } else {
                                p.green
                            },
                        );
                    });
                });
            };
            if hero_w >= 760.0 {
                ui.columns(2, |cols| {
                    draw_host(&mut cols[0]);
                    draw_gauges(&mut cols[1]);
                });
            } else {
                draw_host(ui);
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                draw_gauges(ui);
            }
        });
        if !self.is_admin {
            ui.add_space(8.0);
            crate::ui::theme::status_banner(
                ui,
                self.lang.tr(
                    "Mẹo: App đang chạy quyền thường. Bấm nút cam '↑ Nâng quyền Admin' trên thanh công cụ khi cần cài Windows, sửa Boot hoặc ghi USB.",
                    "Tip: Running as standard user. Click '↑ Elevate Admin' in the top bar for OS deploy, boot repair, or USB flashing.",
                ),
                p.orange,
            );
        }
        ui.add_space(10.0);

        // 6-Tile Hero Quick Actions (Apple System Settings / SF-Symbols vector cards)
        crate::ui::theme::apple_section_title(ui, self.lang.tr("TÁC VỤ NHANH", "QUICK ACTIONS"));
        let mut quick_nav: Option<Tab> = None;
        let l = self.lang;
        let quick_actions = [
            (
                Tab::NetDeploy,
                UiIcon::Window,
                p.blue,
                l.tr("Cài Windows 1 Nút", "1-Click Install Windows"),
                l.tr(
                    "Tự bỏ OOBE · Tắt BitLocker · Cài 0-USB",
                    "Skip OOBE · Disable BitLocker · 0-USB",
                ),
            ),
            (
                Tab::Downloader,
                UiIcon::Download,
                p.green,
                l.tr("Cài Phần Mềm & ISO", "Apps & Official ISOs"),
                l.tr(
                    "Tìm mọi app · Gói Máy Khách · Kế toán VN",
                    "Search apps · Client presets · Official ISOs",
                ),
            ),
            (
                Tab::UsbBoot,
                UiIcon::Usb,
                p.purple,
                l.tr("Tạo WinPE ISO & USB", "Build WinPE ISO & USB"),
                l.tr(
                    "Xuất ISO cho Ventoy · Tạo USB UEFI/Legacy",
                    "Export Ventoy ISO · UEFI/Legacy USB",
                ),
            ),
            (
                Tab::Forensics,
                UiIcon::Search,
                p.orange,
                l.tr("Cứu Dữ Liệu & Ổ Đĩa", "Data Recovery & Disks"),
                l.tr(
                    "Khôi phục file xóa nhầm · Sao ảnh · Bad Sector",
                    "Undelete files · Disk Imaging · Bad Sectors",
                ),
            ),
            (
                Tab::OfflineWin,
                UiIcon::Lock,
                p.teal,
                l.tr("Sửa Lỗi Win & Pass", "Win Repair & Password"),
                l.tr(
                    "Sửa Boot · Xóa Pass SAM · Mở BitLocker",
                    "Boot Repair · Reset SAM Pass · BitLocker",
                ),
            ),
            (
                Tab::ProDiag,
                UiIcon::Pulse,
                p.red,
                l.tr("Kiểm Tra Phần Cứng", "Hardware Diagnostics"),
                l.tr(
                    "CPU · RAM · VGA · SSD · Màn hình · Pin",
                    "CPU · RAM · GPU · SSD · Display · Battery",
                ),
            ),
        ];
        let qa_cols = if avail_w >= 860.0 {
            3
        } else if avail_w >= 520.0 {
            2
        } else {
            1
        };
        ui.columns(qa_cols, |cols| {
            for (idx, (tab, icon, accent, title, sub)) in quick_actions.iter().enumerate() {
                let col = &mut cols[idx % qa_cols];
                if show_hover_card(col, self.dark_mode, *accent, &mut |ui| {
                    ui.set_min_height(74.0);
                    let card_hov = ui.rect_contains_pointer(ui.max_rect());
                    let chev_shift = ui.ctx().animate_bool_with_time(
                        ui.id().with(("qa_chev", idx)),
                        card_hov,
                        0.12,
                    ) * 3.0;
                    ui.horizontal(|ui| {
                        let (ic_r, _) =
                            ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                        crate::ui::theme::paint_squircle_badge(ui.painter(), ic_r, *icon, *accent);
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(*title).strong().size(13.5),
                                    )
                                    .wrap(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (cr, _) = ui.allocate_exact_size(
                                            egui::vec2(12.0, 14.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().text(
                                            cr.center() + egui::vec2(chev_shift, 0.0),
                                            egui::Align2::CENTER_CENTER,
                                            "›",
                                            egui::FontId::proportional(17.0),
                                            if card_hov {
                                                *accent
                                            } else {
                                                ui.visuals().weak_text_color()
                                            },
                                        );
                                        egui::Frame::none()
                                            .fill(ui.visuals().widgets.inactive.weak_bg_fill)
                                            .rounding(egui::Rounding::same(5.0))
                                            .inner_margin(egui::Margin::symmetric(4.5, 1.0))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    egui::RichText::new(format!("Alt+{}", idx + 1))
                                                        .size(9.5)
                                                        .weak(),
                                                );
                                            });
                                    },
                                );
                            });
                            ui.add(
                                egui::Label::new(egui::RichText::new(*sub).size(11.5).weak())
                                    .wrap(),
                            );
                        });
                    });
                }) {
                    quick_nav = Some(*tab);
                }
                col.add_space(8.0);
            }
        });
        if let Some(t) = quick_nav {
            self.active_tab = t;
        }
        ui.add_space(6.0);

        crate::ui::theme::apple_section_title(
            ui,
            self.lang
                .tr("TẤT CẢ CÔNG CỤ TÍCH HỢP", "ALL BUILT-IN TOOLS"),
        );
        let cat_id = egui::Id::new("khc_dash_tool_cat");
        let mut tool_cat: u8 = ui.ctx().data(|d| d.get_temp(cat_id)).unwrap_or(0);
        crate::ui::theme::apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut tool_cat,
            &[
                self.lang.tr("Tất cả", "All"),
                self.lang.tr("Cài đặt & USB", "Deploy & USB"),
                self.lang.tr("Cứu hộ & Dữ liệu", "Rescue & Data"),
                self.lang.tr("Phần cứng", "Hardware"),
            ],
        );
        ui.ctx().data_mut(|d| d.insert_temp(cat_id, tool_cat));
        ui.add_space(4.0);

        let builtin_cards = [
            (
                Tab::ProDiag,
                UiIcon::Pulse,
                p.green,
                "MAIN · VGA · PSU · Tản nhiệt",
                "Kiểm tra linh kiện chuyên sâu, Stress GPU OpenGL 60 FPS & nhiệt độ thời gian thực",
            ),
            (
                Tab::Hardware,
                UiIcon::Home,
                p.blue,
                "Thông số Phần cứng",
                "Quét CPU, RAM, Ổ đĩa, Mainboard, Serial, Độ chai Pin & trạng thái BitLocker",
            ),
            (
                Tab::Stress,
                UiIcon::Pulse,
                p.orange,
                "Stress CPU & Quét RAM 3 vòng",
                "Tải đa luồng hẹn giờ + biểu đồ realtime + quét RAM khóa trang vật lý",
            ),
            (
                Tab::Disk,
                UiIcon::Disk,
                p.teal,
                "Đo tốc độ SSD thật",
                "Đo Sequential & Random 4K QD8 (Unbuffered Direct I/O không ảo cache)",
            ),
            (
                Tab::Peripherals,
                UiIcon::Window,
                p.purple,
                "Test Ngoại vi Offline",
                "Màn hình 8 chế độ, Bàn phím 104, Chuột (Hz & double-click), Loa Trái/Phải",
            ),
            (
                Tab::Downloader,
                UiIcon::Download,
                p.teal,
                "Tải ISO Chính Chủ",
                "Tải Windows 10/11, Office, Ubuntu, Fedora & bản cập nhật KHC Boot chính chủ",
            ),
            (
                Tab::Report,
                UiIcon::Shield,
                p.blue,
                "Xuất Biên bản bàn giao",
                "Tự chấm điểm hạng A/B/C, xuất biên bản HTML in A4/PDF & JSON",
            ),
        ];

        let mut next_tab: Option<Tab> = None;
        show_card(ui, self.dark_mode, &mut |ui| {
            let pill_bg = egui::Color32::from_rgba_unmultiplied(
                p.blue.r(),
                p.blue.g(),
                p.blue.b(),
                if self.dark_mode { 36 } else { 22 },
            );
            let mut shown = 0usize;
            for (tab, icon, ic_col, title, desc) in &builtin_cards {
                let matches_cat = match tool_cat {
                    1 => matches!(tab, Tab::NetDeploy | Tab::Downloader | Tab::UsbBoot),
                    2 => matches!(
                        tab,
                        Tab::Forensics
                            | Tab::Partition
                            | Tab::OfflineWin
                            | Tab::Rescue
                            | Tab::WinPeShell
                    ),
                    3 => matches!(
                        tab,
                        Tab::ProDiag
                            | Tab::Hardware
                            | Tab::Stress
                            | Tab::Disk
                            | Tab::Peripherals
                            | Tab::Report
                    ),
                    _ => true,
                };
                if !matches_cat {
                    continue;
                }
                if shown > 0 {
                    // Apple iOS/macOS inset separator starting after the 26px squircle icon
                    let (sep_r, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 6.0),
                        egui::Sense::hover(),
                    );
                    ui.painter().line_segment(
                        [
                            egui::pos2(sep_r.left() + 36.0, sep_r.center().y),
                            egui::pos2(sep_r.right(), sep_r.center().y),
                        ],
                        p.card_stroke,
                    );
                }
                shown += 1;
                ui.horizontal(|ui| {
                    let (ic_r, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                    crate::ui::theme::paint_squircle_badge(ui.painter(), ic_r, *icon, *ic_col);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.strong(*title);
                        ui.label(egui::RichText::new(*desc).size(11.5).weak());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(self.lang.tr("Mở  ›", "Open  ›"))
                                        .size(12.0)
                                        .strong()
                                        .color(p.blue),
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
        crate::ui::theme::strong(ui, "Công cụ mở rộng (tự quét từ thư mục Tools):");
        ui.label(
            egui::RichText::new(&self.launcher.last_status)
                .small()
                .weak(),
        );

        let mut clicked_idx: Option<usize> = None;
        if !self.launcher.tools.is_empty() {
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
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
        let p = palette(self.dark_mode);
        let s = &self.probe.snapshot;
        apple_page_header(
            ui,
            "⚡",
            p.blue,
            self.lang
                .tr("Thông số Phần cứng Realtime", "Realtime Hardware Info"),
            self.lang.tr(
                "CPU · RAM · Ổ đĩa · Mainboard · Serial · GPU · Độ chai Pin · BitLocker",
                "CPU · RAM · Storage · Mainboard · Serial · GPU · Battery Health · BitLocker",
            ),
            Some((&s.os_name, p.blue)),
        );
        ui.add_space(6.0);
        egui::Grid::new("hw_grid").striped(true).show(ui, |ui| {
            crate::ui::theme::lbl(ui, "Tên máy / HĐH:");
            ui.label(format!(
                "{}  |  {} {}  |  Uptime: {:.1} giờ",
                s.host_name, s.os_name, s.os_version, s.uptime_hours
            ));
            ui.end_row();

            crate::ui::theme::lbl(ui, "CPU:");
            ui.label(format!(
                "{} ({} luồng · {} MHz · Tải: {:.1}%)",
                s.cpu_brand, s.cpu_threads, s.cpu_freq_mhz, s.cpu_usage_pct
            ));
            ui.end_row();

            crate::ui::theme::lbl(ui, "RAM:");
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
        crate::ui::theme::strong(ui, "Danh sách ổ đĩa:");
        egui::Grid::new("disk_grid")
            .striped(true)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                crate::ui::theme::strong(ui, "Ổ");
                crate::ui::theme::strong(ui, "Loại");
                crate::ui::theme::strong(ui, "FS");
                crate::ui::theme::strong(ui, "Mức sử dụng");
                crate::ui::theme::strong(ui, "Trống / Tổng");
                ui.end_row();
                for d in &s.disks {
                    ui.label(egui::RichText::new(&d.mount_point).strong());
                    crate::ui::theme::status_pill(ui, &d.kind, p.blue);
                    ui.label(&d.file_system);
                    let used_frac = if d.total_gb > 0.0 {
                        ((d.total_gb - d.free_gb) / d.total_gb).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    let bar_col = if used_frac > 0.88 {
                        p.red
                    } else if used_frac > 0.72 {
                        p.orange
                    } else {
                        p.green
                    };
                    crate::ui::theme::apple_progress_sized(
                        ui,
                        140.0,
                        used_frac,
                        bar_col,
                        Some(&format!("{:.0}%", used_frac * 100.0)),
                    );
                    ui.label(format!("{:.1} GB / {:.1} GB", d.free_gb, d.total_gb));
                    ui.end_row();
                }
            });

        ui.add_space(12.0);
        crate::ui::theme::hwrap(ui, &mut |ui| {
            if self.probe.is_wmi_running() {
                ui.spinner();
                crate::ui::theme::lbl(ui, "Đang quét sâu phần cứng trên luồng nền...");
            } else if ui
                .button("Quét sâu phần cứng (Mainboard · Serial · GPU · Khe RAM · Độ chai Pin · BitLocker)")
                .clicked()
            {
                self.probe.start_deep_wmi_async();
            }
        });
        if self.probe.is_wmi_running() {
            ui.add_space(6.0);
            crate::ui::theme::apple_skeleton_shimmer(ui, 3);
        } else if !self.probe.snapshot.deep_wmi_report.is_empty() {
            ui.add_space(6.0);
            copyable_log(ui, "wmi_log", &self.probe.snapshot.deep_wmi_report);
        }
    }

    pub fn ui_stress(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        apple_page_header(
            ui,
            "⚡",
            p.orange,
            self.lang.tr(
                "Stress Test CPU & Kiểm tra RAM",
                "CPU Stress & RAM Diagnostics",
            ),
            self.lang.tr(
                "Tải đa luồng CPU thật + quét lỗi RAM 3 vòng trên luồng nền (0 treo UI)",
                "Multi-threaded CPU burn + 3-pass background RAM verification (zero UI freeze)",
            ),
            if self.stress.is_running() || self.stress.is_ram_running() {
                Some((self.lang.tr("ĐANG CHẠY", "RUNNING"), p.orange))
            } else {
                Some(("SẴN SÀNG", p.green))
            },
        );
        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(ui, "1. CPU Stress Test (có hẹn giờ tự dừng an toàn)");
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::lbl(ui, "Số luồng CPU:");
                ui.add(egui::Slider::new(
                    &mut self.stress.target_threads,
                    1..=self.probe.snapshot.cpu_threads.max(1),
                ));
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::lbl(ui, "Hẹn giờ tự dừng:");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 15, "15 giây");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 60, "60 giây");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 300, "5 phút");
                ui.selectable_value(&mut self.stress.duration_limit_secs, 0, "Không giới hạn");
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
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
            // Subtle horizontal gridlines (25% / 50% / 75%) like macOS Activity Monitor
            let grid_col = egui::Color32::from_rgba_unmultiplied(140, 140, 155, 28);
            for frac in [0.25_f32, 0.5_f32, 0.75_f32] {
                let gy = rect.bottom() - frac * rect.height();
                painter.line_segment(
                    [
                        egui::pos2(rect.left() + 4.0, gy),
                        egui::pos2(rect.right() - 4.0, gy),
                    ],
                    egui::Stroke::new(1.0_f32, grid_col),
                );
            }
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
                // Translucent area fill beneath the curve
                let fill_col = egui::Color32::from_rgba_unmultiplied(
                    p.green.r(),
                    p.green.g(),
                    p.green.b(),
                    36,
                );
                for w in pts.windows(2) {
                    let quad = vec![
                        w[0],
                        w[1],
                        egui::pos2(w[1].x, rect.bottom() - 1.0),
                        egui::pos2(w[0].x, rect.bottom() - 1.0),
                    ];
                    painter.add(egui::Shape::convex_polygon(
                        quad,
                        fill_col,
                        egui::Stroke::NONE,
                    ));
                }
                let last_pt = *pts.last().unwrap_or(&rect.left_bottom());
                painter.add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, p.green)));
                // Live glow dot at newest sample
                painter.circle_filled(
                    last_pt,
                    5.0,
                    egui::Color32::from_rgba_unmultiplied(
                        p.green.r(),
                        p.green.g(),
                        p.green.b(),
                        80,
                    ),
                );
                painter.circle_filled(last_pt, 2.8, p.green);
            }
        });

        ui.add_space(10.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(ui, "2. Kiểm tra bộ nhớ RAM 3 vòng (0xAA/0x55 · Address-XOR · Bit-Flip · Khóa RAM thật)");
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::lbl(ui, "Dung lượng test (MB):");
                ui.add(egui::Slider::new(&mut self.stress.ram_test_mb, 64..=2048));
                if self.stress.is_ram_running() {
                    ui.spinner();
                    ui.label(format!("{:.0}%", self.stress.ram_progress_pct()));
                    if apple_button(ui, "Hủy quét RAM", p.red).clicked() {
                        self.stress.cancel_ram_test();
                    }
                } else if small_btn(ui, true, "Chạy quét RAM 3 vòng") {
                    self.stress.start_ram_test_async();
                }
            });
            ui.add_space(4.0);
            let ram_pct = self.stress.ram_progress_pct();
            apple_progress(ui, ram_pct / 100.0, p.blue, Some(&format!("{ram_pct:.0}%")));
            ui.label(self.stress.last_ram_result());
        });
    }

    pub fn ui_disk(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        apple_page_header(
            ui,
            "💾",
            p.teal,
            self.lang.tr("Đo Tốc Độ Ổ Đĩa Thật (Direct I/O)", "Direct I/O Disk Benchmark"),
            self.lang.tr(
                "Unbuffered Sequential Read/Write · Random 4K QD8 · Kiểm tra USB/SSD giả dung lượng",
                "Unbuffered Sequential Read/Write · Random 4K QD8 · Fake USB/SSD capacity probe",
            ),
            if self.disk_bench.is_running() {
                Some((self.lang.tr("ĐANG ĐO", "TESTING"), p.blue))
            } else {
                None
            },
        );
        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::lbl(ui, "Thư mục / ổ đĩa:");
                ui.text_edit_singleline(&mut self.disk_bench.target_dir);
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::lbl(ui, "Kích thước tệp thử (MB):");
                ui.add(egui::Slider::new(&mut self.disk_bench.size_mb, 32..=512));
                if self.disk_bench.is_running() {
                    ui.spinner();
                    crate::ui::theme::lbl(ui, "Đang đo trên luồng nền...");
                } else {
                    if apple_button(ui, "Chạy đo tốc độ (Seq + 4K QD8)", p.blue).clicked() {
                        let free_hint = self.free_gb_for_path(&self.disk_bench.target_dir);
                        self.disk_bench.start_async(free_hint);
                    }
                    if crate::ui::theme::btn(ui, "Kiểm tra USB/SSD giả dung lượng") {
                        self.disk_bench.start_capacity_verify_async();
                    }
                }
            });
            ui.add_space(6.0);
            crate::ui::theme::status_banner(ui, &self.disk_bench.status_msg(), p.blue);
            if let Some(res) = self.disk_bench.last_result() {
                ui.add_space(10.0);
                let seq_max = res.seq_read_mb_s.max(res.seq_write_mb_s).max(500.0);
                let r4k_max = res.rand4k_read_mb_s.max(res.rand4k_write_mb_s).max(50.0);
                let tier_col = |mb_s: f64, high: f64, mid: f64| {
                    if mb_s >= high {
                        p.green
                    } else if mb_s >= mid {
                        p.blue
                    } else if mb_s >= mid * 0.35 {
                        p.orange
                    } else {
                        p.red
                    }
                };
                let bars = [
                    (
                        "Seq Read (Tuần tự đọc)",
                        res.seq_read_mb_s,
                        seq_max,
                        format!("{:.1} MB/s", res.seq_read_mb_s),
                        tier_col(res.seq_read_mb_s, 1500.0, 400.0),
                    ),
                    (
                        "Seq Write (Tuần tự ghi)",
                        res.seq_write_mb_s,
                        seq_max,
                        format!("{:.1} MB/s", res.seq_write_mb_s),
                        tier_col(res.seq_write_mb_s, 1200.0, 350.0),
                    ),
                    (
                        "4K Random Read (QD8)",
                        res.rand4k_read_mb_s,
                        r4k_max,
                        format!(
                            "{:.1} MB/s  ({:.0} IOPS)",
                            res.rand4k_read_mb_s, res.rand4k_read_iops
                        ),
                        tier_col(res.rand4k_read_mb_s, 150.0, 40.0),
                    ),
                    (
                        "4K Random Write (QD8)",
                        res.rand4k_write_mb_s,
                        r4k_max,
                        format!(
                            "{:.1} MB/s  ({:.0} IOPS)",
                            res.rand4k_write_mb_s, res.rand4k_write_iops
                        ),
                        tier_col(res.rand4k_write_mb_s, 120.0, 30.0),
                    ),
                ];
                egui::Grid::new("disk_bench_bars")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        for (label, val, max_v, txt, col) in bars {
                            ui.label(egui::RichText::new(label).strong());
                            let frac = (val / max_v).clamp(0.02, 1.0) as f32;
                            crate::ui::theme::apple_progress_sized(
                                ui,
                                320.0,
                                frac,
                                col,
                                Some(&txt),
                            );
                            ui.end_row();
                        }
                    });
            }
        });
    }

    pub fn ui_peripherals(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        apple_page_header(
            ui,
            "🖥",
            p.purple,
            self.lang.tr(
                "Test Màn Hình · Bàn Phím · Chuột · Loa · Mic",
                "Display · Keyboard · Mouse · Audio · Mic Test",
            ),
            self.lang.tr(
                "Kiểm tra điểm chết, hở sáng, liệt phím, double-click chuột, âm thanh & webcam 100% Offline",
                "Check dead pixels, backlight bleed, stuck keys, mouse double-click, audio & webcam 100% offline",
            ),
            None,
        );
        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(ui, "1. Test Màn hình (6 màu đơn sắc · Gradient 256 Banding · Thanh Ghosting 144Hz–360Hz)");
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
            crate::ui::theme::strong(ui, "2. Test Bàn phím (Bấm phím bất kỳ để ghi nhận)");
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
            crate::ui::theme::hwrap(ui, &mut |ui| {
                ui.label(format!(
                    "Phím vừa bấm: {}  |  Tổng phím đã test: {}",
                    self.peripherals.last_key,
                    self.peripherals.pressed_keys.len()
                ));
                if crate::ui::theme::btn(ui, "Xóa lịch sử phím") {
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
            crate::ui::theme::hwrap(ui, &mut |ui| {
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
                if crate::ui::theme::btn(ui, "Đặt lại") {
                    self.peripherals.reset_mouse();
                }
            });
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(
                ui,
                "4. Test Loa (Trái / Phải / Stereo – 100% Offline, chạy cả trên WinPE Lite)",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if crate::ui::theme::btn(ui, "Loa TRÁI (Left)") {
                    self.peripherals.play_stereo_tone(-1);
                }
                if crate::ui::theme::btn(ui, "Loa PHẢI (Right)") {
                    self.peripherals.play_stereo_tone(1);
                }
                if crate::ui::theme::btn(ui, "Cả 2 loa (Stereo)") {
                    self.peripherals.play_stereo_tone(0);
                }
            });
            ui.label(&self.peripherals.audio_status);
            ui.add_space(6.0);
            ui.separator();
            self.peripherals.poll_mic_webcam_probe();
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::strong(ui, "Microphone & Webcam (PnP):");
                if crate::ui::theme::btn(ui, "Kiểm tra Mic & Webcam") {
                    self.peripherals.probe_mic_and_webcam_async();
                }
                let detected = !self.peripherals.mic_devices.is_empty()
                    || !self.peripherals.webcam_devices.is_empty();
                let badge = if detected {
                    format!(
                        "Nhận diện: {} Mic · {} Cam",
                        self.peripherals.mic_devices.len(),
                        self.peripherals.webcam_devices.len()
                    )
                } else {
                    "Chưa dò / 0 thiết bị".to_string()
                };
                ui.colored_label(
                    if detected {
                        p.green
                    } else {
                        egui::Color32::GRAY
                    },
                    badge,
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
        apple_page_header(
            ui,
            "📄",
            p.blue,
            self.lang.tr(
                "Xuất Biên Bản Kiểm Tra Phần Cứng",
                "Export Hardware Diagnostic Report",
            ),
            self.lang.tr(
                "Tạo biên bản bàn giao máy chuyên nghiệp định dạng HTML (in PDF A4) + JSON lưu trữ",
                "Generate professional handover reports in HTML (A4 PDF printable) + archived JSON",
            ),
            if self.last_report_html.is_some() {
                Some((self.lang.tr("ĐÃ XUẤT ✓", "EXPORTED ✓"), p.green))
            } else {
                None
            },
        );
        ui.add_space(8.0);
        // Live system summary preview before exporting
        let s = &self.probe.snapshot;
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(ui, "Tóm tắt cấu hình sẽ ghi vào biên bản");
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::status_pill(
                    ui,
                    &format!("CPU: {} ({}T)", s.cpu_brand, s.cpu_threads),
                    p.blue,
                );
                crate::ui::theme::status_pill(
                    ui,
                    &format!("RAM: {:.1} GB", s.ram_total_gb),
                    p.teal,
                );
                crate::ui::theme::status_pill(ui, &format!("Ổ đĩa: {}", s.disks.len()), p.purple);
                crate::ui::theme::status_pill(
                    ui,
                    &format!("HĐH: {} {}", s.os_name, s.os_version),
                    p.green,
                );
            });
        });
        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            egui::Grid::new("rep_form")
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    crate::ui::theme::lbl(ui, "Khách hàng:");
                    ui.add_sized(
                        [280.0, 26.0],
                        egui::TextEdit::singleline(&mut self.customer_name),
                    );
                    ui.end_row();
                    crate::ui::theme::lbl(ui, "Kỹ thuật viên:");
                    ui.add_sized(
                        [280.0, 26.0],
                        egui::TextEdit::singleline(&mut self.technician_name),
                    );
                    ui.end_row();
                    crate::ui::theme::lbl(ui, "Serial / Mã máy:");
                    ui.add_sized(
                        [280.0, 26.0],
                        egui::TextEdit::singleline(&mut self.device_serial),
                    );
                    ui.end_row();
                    crate::ui::theme::lbl(ui, "Ghi chú:");
                    ui.add_sized(
                        [360.0, 26.0],
                        egui::TextEdit::singleline(&mut self.report_notes),
                    );
                    ui.end_row();
                });
            ui.add_space(6.0);
            crate::ui::theme::dir_input_browse(
                ui,
                "Thư mục lưu:",
                &mut self.report_dir,
                320.0,
                "Chọn thư mục lưu biên bản",
            );
            ui.add_space(10.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if apple_button(ui, "Xuất Biên Bản (HTML in PDF + JSON)", p.blue).clicked() {
                    self.export_current_report();
                }
                if let Some(ref html_path) = self.last_report_html {
                    if apple_button(ui, "Mở Biên Bản HTML (In / Lưu PDF)", p.green).clicked()
                    {
                        let _ = open_target(html_path);
                    }
                }
            });
            ui.add_space(8.0);
            let banner_col = if self.report_status.contains("Lỗi")
                || self.report_status.contains("thất bại")
            {
                p.red
            } else if self.last_report_html.is_some() {
                p.green
            } else {
                p.blue
            };
            crate::ui::theme::status_banner(ui, &self.report_status, banner_col);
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
