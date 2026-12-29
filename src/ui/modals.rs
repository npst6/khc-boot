use crate::modules;
use crate::ui;
use crate::ui::theme::{apply_app_style, paint_icon, palette, UiIcon};
use crate::{KhcBootApp, Tab};
use eframe::egui;
use std::time::Instant;

impl KhcBootApp {
    #[cfg_attr(coverage_nightly, coverage(off))]
    #[inline(never)]
    pub(crate) fn render_settings_modal(&mut self, ctx: &egui::Context) {
        let ease = ui::theme::paint_modal_backdrop(ctx, self.dark_mode);
        let p = palette(self.dark_mode);
        let mut open = self.settings_open;
        let l = self.lang;
        egui::Window::new(l.tr("⚙ Cài Đặt & Nhật Ký Hệ Thống", "⚙ Settings & System Logs"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, (1.0 - ease) * -10.0])
            .show(ctx, |ui| {
                // Apple System Settings Grouped Inset List
                ui::theme::show_card(ui, self.dark_mode, &mut |ui| {
                    ui::theme::setting_row(
                        ui,
                        l.tr("Tên kỹ thuật viên", "Technician Name"),
                        true,
                        &mut |ui| {
                            ui.add_sized(
                                [260.0, 28.0],
                                egui::TextEdit::singleline(&mut self.technician_name)
                                    .vertical_align(egui::Align::Center),
                            );
                        },
                    );
                    ui::theme::setting_row(
                        ui,
                        l.tr("Thư mục lưu biên bản", "Report Output Folder"),
                        true,
                        &mut |ui| {
                            ui::theme::dir_input_browse(
                                ui,
                                "",
                                &mut self.report_dir,
                                230.0,
                                l.tr("Thư mục báo cáo...", "Report folder..."),
                            );
                        },
                    );
                    ui::theme::setting_row(
                        ui,
                        l.tr("Kho ISO mặc định", "Default ISO Repository"),
                        true,
                        &mut |ui| {
                            ui::theme::dir_input_browse(
                                ui,
                                "",
                                &mut self.usb_boot.iso_repo_dir,
                                230.0,
                                l.tr("Thư mục ISO...", "ISO folder..."),
                            );
                        },
                    );
                    ui::theme::setting_row(
                        ui,
                        l.tr("Proxy mạng (HTTP/HTTPS)", "Network Proxy (HTTP/HTTPS)"),
                        true,
                        &mut |ui| {
                            ui.add_sized(
                                [260.0, 28.0],
                                egui::TextEdit::singleline(&mut self.http_proxy)
                                    .hint_text(l.tr(
                                        "VD: http://10.0.0.1:8080 (để trống = trực tiếp)",
                                        "e.g. http://10.0.0.1:8080 (empty = direct)",
                                    ))
                                    .vertical_align(egui::Align::Center),
                            );
                        },
                    );
                    ui::theme::setting_row(
                        ui,
                        l.tr(
                            "Tự cập nhật âm thầm App & USB",
                            "Silent Auto-Update App & USB",
                        ),
                        true,
                        &mut |ui| {
                            ui::theme::apple_toggle(ui, &mut self.auto_update, "");
                        },
                    );
                    ui::theme::setting_row(
                        ui,
                        l.tr("Giao diện (Appearance)", "Appearance"),
                        true,
                        &mut |ui| {
                            if ui::theme::appearance_thumbnail_card(
                                ui,
                                false,
                                !self.dark_mode,
                                l.tr("Sáng (Light)", "Light"),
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
                                l.tr("Tối (Dark)", "Dark"),
                                p.blue,
                            ) && !self.dark_mode
                            {
                                self.dark_mode = true;
                                apply_app_style(ctx, true);
                                self.persist_settings();
                            }
                        },
                    );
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
    pub(crate) fn render_danger_confirm_modal(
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
    pub(crate) fn render_help_guide_modal(&mut self, ctx: &egui::Context) {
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
    pub(crate) fn render_command_palette(&mut self, ctx: &egui::Context) {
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
            (
                "🔑 Nhảy thẳng: Xóa Pass Windows / SAM / PIN Hello",
                "xoa pass mat khau sam pin hello quen mat khau",
                None,
            ),
            (
                "💿 Nhảy thẳng: Tạo WinPE ISO Zero-ADK (Ventoy)",
                "winpe zero adk tao iso ventoy",
                None,
            ),
            (
                "🚀 Nhảy thẳng: WinTune & SlimISO (Tối ưu Windows)",
                "wintune slimiso toi uu nhe may debloat",
                None,
            ),
            (
                "🌐 Nhảy thẳng: LAN HTTP & PXE ProxyDHCP Boot",
                "pxe lan http boot mang",
                None,
            ),
        ];
        let q = modules::downloader::fold_vi_ascii(self.cmd_palette_query.trim());
        let filtered: Vec<(usize, &str, Option<Tab>)> = entries
            .iter()
            .enumerate()
            .filter(|(_, (title, keys, _))| {
                q.is_empty()
                    || modules::downloader::fold_vi_ascii(title).contains(&q)
                    || keys.contains(&q)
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
                    10 => self.start_quick_pass(),
                    9 => {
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
                    8 => {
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
                    7 => {
                        self.sidebar_collapsed = !self.sidebar_collapsed;
                    }
                    6 => {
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
                    5 => {
                        self.settings_open = true;
                    }
                    4 => {
                        self.active_tab = Tab::OfflineWin;
                        self.offline_subtab = 2;
                    }
                    3 => {
                        self.active_tab = Tab::UsbBoot;
                        self.usb_subtab = 0;
                    }
                    2 => {
                        self.active_tab = Tab::NetDeploy;
                        self.deploy_subtab = 1;
                    }
                    _ => {
                        self.active_tab = Tab::NetDeploy;
                        self.deploy_subtab = 3;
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
