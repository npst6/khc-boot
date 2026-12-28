use crate::modules::downloader::DownloadKind;
use crate::modules::usb_boot::UsbFlashMode;
use crate::ui::theme::{
    apple_button, apple_button_enabled, apple_page_header, apple_progress, apple_segmented_bar,
    apple_toggle, copyable_log, dir_input_browse, empty_state, file_input_browse, labeled_input,
    labeled_input_hint, palette, setting_row, show_card, show_hover_card, small_btn, status_banner,
    step_header, vector_icon_badge, UiIcon,
};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    pub fn ui_downloader(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        apple_page_header(
            ui,
            "⬇",
            p.blue,
            "Tải OS & Cài Phần Mềm",
            "Tìm & cài mọi app im lặng (Winget/Brew/Apt), tải Windows/Linux & Driver chính chủ",
            None,
        );
        apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut self.dl_subtab,
            &[
                "Cài App & Tìm kiếm",
                "Hệ điều hành & Driver",
                "Kho App Nguồn mở",
            ],
        );
        crate::ui::theme::hwrap(ui, &mut |ui| {
            dir_input_browse(
                ui,
                "Thư mục lưu:",
                &mut self.downloader.save_dir,
                240.0,
                "Chọn thư mục lưu...",
            );
            if self.downloader.is_running() {
                ui.spinner();
                if small_btn(ui, true, "✕ Hủy") {
                    self.downloader.cancel_current();
                }
            }
        });
        ui.add_space(4.0);
        status_banner(ui, &self.downloader.status(), p.blue);
        ui.add_space(6.0);

        if self.dl_subtab == 0 {
            show_card(ui, self.dark_mode, &mut |ui| {
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    let resp = labeled_input_hint(
                        ui,
                        "Tìm mọi app:",
                        &mut self.downloader.app_search_query,
                        250.0,
                        "vd: kế toán, htkk, zalo, unikey, cad, blender...",
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if !self.downloader.is_running() {
                        if enter || apple_button(ui, "Tìm ứng dụng", p.blue).clicked() {
                            self.downloader.search_apps_async();
                        }
                        if small_btn(ui, true, "Kế toán & VN") {
                            self.downloader.app_search_query = "ke toan".to_string();
                            self.downloader.search_apps_async();
                        }
                        if small_btn(ui, true, "Đa ngành · CAD") {
                            self.downloader.app_search_query = "nghe".to_string();
                            self.downloader.search_apps_async();
                        }
                    }
                });
                let found = self.downloader.search_results_snapshot();
                if !found.is_empty() {
                    ui.add_space(6.0);
                    let mut install_req: Option<(String, bool)> = None;
                    crate::ui::theme::vscroll(ui, "khc_app_search_scroll", 185.0, &mut |ui| {
                        for app in &found {
                            ui.horizontal(|ui| {
                                ui.strong(&app.name);
                                if !app.id.starts_with("https://") {
                                    ui.label(egui::RichText::new(&app.id).small().weak());
                                }
                                if !app.version.is_empty() {
                                    ui.label(egui::RichText::new(&app.version).small().weak());
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if !self.downloader.is_running() {
                                            if app.id.starts_with("https://") {
                                                if small_btn(ui, true, "Mở trang ↗") {
                                                    install_req = Some((app.id.clone(), false));
                                                }
                                            } else {
                                                if small_btn(ui, true, "Offline") {
                                                    install_req = Some((app.id.clone(), true));
                                                }
                                                if small_btn(ui, true, "Cài") {
                                                    install_req = Some((app.id.clone(), false));
                                                }
                                            }
                                        }
                                    },
                                );
                            });
                        }
                    });
                    if let Some((pkg_id, offline)) = install_req {
                        self.downloader.install_single_app_async(&pkg_id, offline);
                    }
                }
            });
            ui.add_space(8.0);
            show_card(ui, self.dark_mode, &mut |ui| {
                use crate::modules::downloader::POST_INSTALL_APPS;
                crate::ui::theme::strong(ui, "Gói Cài Nhanh Sau Cài Win (Im lặng · Tự nâng quyền)");
                ui.add_space(6.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    ui.label(egui::RichText::new("Gói mẫu:").size(12.0).weak());
                    if small_btn(ui, true, "Máy Khách") {
                        self.downloader.apply_app_preset(1);
                    }
                    if small_btn(ui, true, "Thay App Win") {
                        self.downloader.apply_app_preset(2);
                    }
                    if small_btn(ui, true, "Dev & Rust") {
                        self.downloader.apply_app_preset(4);
                    }
                    if small_btn(ui, true, "Bỏ chọn") {
                        self.downloader.apply_app_preset(0);
                    }
                });
                ui.add_space(6.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    let picked = self.downloader.app_selected.iter().filter(|&&b| b).count();
                    if !self.downloader.is_running() {
                        if apple_button_enabled(
                            ui,
                            picked > 0,
                            &format!("Cài im lặng ({picked} app)"),
                            p.blue,
                        )
                        .clicked()
                        {
                            self.downloader.start_batch_silent_install_async();
                        }
                        if small_btn(ui, picked > 0, "Tải Offline") {
                            self.downloader.start_offline_download_apps_async();
                        }
                        if small_btn(ui, true, "Cài kho Offline") {
                            self.downloader.start_install_local_folder_async();
                        }
                        if small_btn(ui, true, "Cập nhật mọi App") {
                            self.downloader.start_upgrade_all_apps_async();
                        }
                        if small_btn(ui, true, "Tạo KHC-Toolbox\\") {
                            self.downloader.init_khc_toolbox();
                            self.launcher = crate::modules::launcher::ToolLauncher::discover();
                        }
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                let cols = 3usize;
                let per_col = POST_INSTALL_APPS.len().div_ceil(cols);
                ui.columns(cols, |columns| {
                    for (c, col_ui) in columns.iter_mut().enumerate() {
                        col_ui.spacing_mut().item_spacing.y = 5.0;
                        let start = c * per_col;
                        let end = (start + per_col).min(POST_INSTALL_APPS.len());
                        for (i, &(label, _, _)) in
                            POST_INSTALL_APPS.iter().enumerate().take(end).skip(start)
                        {
                            if let Some(flag) = self.downloader.app_selected.get_mut(i) {
                                col_ui.checkbox(flag, label);
                            }
                        }
                    }
                });
            });
            return;
        }

        if self.dl_subtab == 1 {
            show_card(ui, self.dark_mode, &mut |ui| {
                crate::ui::theme::strong(
                    ui,
                    "Tải thẳng ISO / ESD / WIM từ URL (Hỗ trợ WinPE & Resume)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input_hint(
                        ui,
                        "URL:",
                        &mut self.downloader.custom_url,
                        320.0,
                        "https://.../Win11.iso hoặc link LAN",
                    );
                    labeled_input_hint(
                        ui,
                        "Tên file:",
                        &mut self.downloader.custom_filename,
                        130.0,
                        "tự động",
                    );
                    if apple_button_enabled(
                        ui,
                        !self.downloader.is_running()
                            && !self.downloader.custom_url.trim().is_empty(),
                        "Tải ngay",
                        p.blue,
                    )
                    .clicked()
                    {
                        self.downloader.trigger_custom_url();
                    }
                });
            });
            ui.add_space(8.0);
        }

        let cats: &[&str] = if self.dl_subtab == 1 {
            &[
                "Bộ công cụ Đa nền tảng",
                "Hệ điều hành Windows & Office",
                "Hệ điều hành Linux",
                "Cứu hộ & Driver Chính chủ",
            ]
        } else {
            &["Ứng dụng Mã nguồn mở (GitHub Stars)"]
        };

        if self.dl_subtab == 2 {
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input_hint(
                    ui,
                    "Lọc nhanh:",
                    &mut self.downloader.app_search_query,
                    280.0,
                    "gõ tên app: rustdesk, tailscale, share, pdf, zip...",
                );
                if !self.downloader.app_search_query.is_empty() && small_btn(ui, true, "✕ Xóa lọc")
                {
                    self.downloader.app_search_query.clear();
                }
            });
            ui.add_space(6.0);
        }

        let filter_q = if self.dl_subtab == 2 {
            self.downloader.app_search_query.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
        let mut trigger_idx: Option<usize> = None;
        let cols = if ui.available_width() < 620.0 { 1 } else { 2 };
        for &cat in cats {
            let (cat_icon, cat_accent) = if cat.contains("Windows") {
                (UiIcon::Window, p.blue)
            } else if cat.contains("Linux") {
                (UiIcon::Disk, p.orange)
            } else if cat.contains("Driver") || cat.contains("công cụ") {
                (UiIcon::Gear, p.teal)
            } else {
                (UiIcon::Download, p.purple)
            };
            let cat_items: Vec<usize> = self
                .downloader
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| {
                    it.category == cat
                        && (filter_q.is_empty()
                            || it.name.to_ascii_lowercase().contains(&filter_q)
                            || it.desc.to_ascii_lowercase().contains(&filter_q))
                })
                .map(|(i, _)| i)
                .collect();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(cat).strong().size(14.5));
                ui.label(
                    egui::RichText::new(format!("({})", cat_items.len()))
                        .size(12.5)
                        .weak(),
                );
            });
            ui.add_space(6.0);
            if cat_items.is_empty() {
                empty_state(
                    ui,
                    UiIcon::Search,
                    "Không tìm thấy ứng dụng phù hợp",
                    "Thử từ khóa khác hoặc bấm Xóa lọc để hiện toàn bộ danh sách.",
                );
                continue;
            }
            for row in cat_items.chunks(cols) {
                ui.columns(cols, |columns| {
                    for (c, &idx) in row.iter().enumerate() {
                        let item = &self.downloader.items[idx];
                        let (btn_lbl, btn_fill) = match item.kind {
                            DownloadKind::OpenBrowser => ("Mở trang ↗", p.blue),
                            DownloadKind::MsCatalogEsd => ("Tải ESD", p.green),
                            DownloadKind::DirectUrl => ("Tải trực tiếp", p.blue),
                        };
                        let enabled =
                            !self.downloader.is_running() || item.kind == DownloadKind::OpenBrowser;
                        show_hover_card(&mut columns[c], self.dark_mode, cat_accent, &mut |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_min_height(84.0);
                            ui.horizontal(|ui| {
                                vector_icon_badge(ui, cat_icon, cat_accent, 32.0);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(item.name).strong().size(13.0),
                                        )
                                        .wrap(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(item.desc).size(11.5).weak(),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if apple_button_enabled(ui, enabled, btn_lbl, btn_fill)
                                            .clicked()
                                        {
                                            trigger_idx = Some(idx);
                                        }
                                    },
                                );
                            });
                        });
                    }
                });
                ui.add_space(8.0);
            }
            ui.add_space(4.0);
        }
        if let Some(idx) = trigger_idx {
            self.downloader.trigger_item(idx);
        }
    }

    #[inline(never)]
    pub fn ui_usb_boot(&mut self, ui: &mut egui::Ui) {
        self.usb_boot.sync_downloaded_iso_path();
        let p = palette(self.dark_mode);
        ui.horizontal(|ui| {
            apple_page_header(
                ui,
                "⚡",
                p.green,
                "Tạo USB Boot 1 Chạm & Kho ISO",
                "Tự động tạo USB UEFI + Legacy BIOS (Compact 2 GB hoặc Dual-Partition NTFS Data + FAT32 Boot)",
                Some(("UEFI + LEGACY", p.blue)),
            );
            if small_btn(ui, true, "Quét lại USB & Kho ISO") {
                self.usb_boot.refresh_all();
            }
            if self.usb_boot.is_running() {
                ui.spinner();
            }
        });
        let st = self.usb_boot.status();
        let st_col = if st.contains("HOÀN TẤT") || st.contains("thành công") || st.contains("xong")
        {
            p.green
        } else if st.contains("thất bại") || st.contains("Lỗi") || st.contains("CHẶN") {
            p.red
        } else {
            p.blue
        };
        apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut self.usb_subtab,
            &["Tạo WinPE ISO (Ventoy)", "Tạo USB Boot & Kho ISO"],
        );
        status_banner(ui, &st, st_col);
        if let Some(pct) = self.usb_boot.progress() {
            ui.add_space(6.0);
            apple_progress(ui, pct, p.blue, Some(&format!("{:.0}%", pct * 100.0)));
        }
        ui.add_space(8.0);

        if self.usb_subtab == 0 {
            if cfg!(target_os = "windows") && !self.is_admin {
                status_banner(
                    ui,
                    "Cần quyền Administrator để dựng WinPE ISO — bấm '↑ Nâng quyền Admin' ở góc trên bên trái trước.",
                    p.orange,
                );
                ui.add_space(6.0);
            }
            show_card(ui, self.dark_mode, &mut |ui| {
                crate::ui::theme::strong(
                    ui,
                    "Tạo file WinPE ISO 1 chạm (Zero-ADK · Copy vào Ventoy dùng ngay)",
                );
                ui.label(
                    egui::RichText::new(
                        "Bước 1: Chọn thư mục lưu  →  Bước 2: Bấm 'Tạo file WinPE ISO ngay'  →  Bước 3: Bấm 'Mở thư mục ISO' và copy file KHC-Boot-WinPE-ZeroADK.iso vào USB Ventoy.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(8.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    dir_input_browse(
                        ui,
                        "Thư mục xuất ISO:",
                        &mut self.usb_boot.zero_adk.out_dir,
                        320.0,
                        "Thư mục lưu KHC-Boot-WinPE-ZeroADK.iso",
                    );
                });
                ui.add_space(4.0);
                let adv_lbl = if self.usb_boot.zero_adk.show_advanced {
                    "▾ Ẩn tùy chọn nâng cao (Winre.wim · Driver · Nạp USB)"
                } else {
                    "▸ Tùy chọn nâng cao (Winre.wim · Driver · Nạp USB)"
                };
                if small_btn(ui, true, adv_lbl) {
                    self.usb_boot.zero_adk.show_advanced = !self.usb_boot.zero_adk.show_advanced;
                }
                if self.usb_boot.zero_adk.show_advanced {
                    ui.add_space(6.0);
                    setting_row(ui, "Winre.wim nguồn", true, &mut |ui| {
                        ui.add_sized(
                            [280.0, 28.0],
                            egui::TextEdit::singleline(&mut self.usb_boot.zero_adk.source_wim)
                                .hint_text("Để trống = tự tìm Winre.wim")
                                .vertical_align(egui::Align::Center),
                        );
                    });
                    setting_row(
                        ui,
                        "Thư mục Driver ngoài (NVMe/Wi-Fi)",
                        true,
                        &mut |ui| {
                            dir_input_browse(
                                ui,
                                "",
                                &mut self.usb_boot.zero_adk.driver_dir,
                                230.0,
                                "Thư mục chứa .inf...",
                            );
                        },
                    );
                    setting_row(ui, "Nhúng Driver máy hiện tại", true, &mut |ui| {
                        apple_toggle(ui, &mut self.usb_boot.zero_adk.export_host_drivers, "");
                    });
                    setting_row(ui, "Nén tối đa boot.wim (LZX)", true, &mut |ui| {
                        apple_toggle(ui, &mut self.usb_boot.zero_adk.compress_max, "");
                    });
                    let flash_usb = self.usb_boot.zero_adk.flash_to_selected_usb;
                    setting_row(
                        ui,
                        "Nạp thẳng lên USB đã chọn ở tab USB Boot",
                        flash_usb,
                        &mut |ui| {
                            apple_toggle(ui, &mut self.usb_boot.zero_adk.flash_to_selected_usb, "");
                        },
                    );
                    if self.usb_boot.zero_adk.flash_to_selected_usb {
                        setting_row(
                            ui,
                            "Ẩn phân vùng Boot (USB ≥ 6 GB)",
                            false,
                            &mut |ui| {
                                apple_toggle(
                                    ui,
                                    &mut self.usb_boot.zero_adk.hide_boot_partition,
                                    "",
                                );
                            },
                        );
                    }
                }
                ui.add_space(8.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    let can_build = !self.usb_boot.is_running()
                        && !self.usb_boot.zero_adk.out_dir.trim().is_empty()
                        && (!self.usb_boot.zero_adk.flash_to_selected_usb
                            || (!self.usb_boot.physical_usbs.is_empty()
                                && self.usb_boot.creator_confirm_wipe));
                    let btn_text = if self.usb_boot.zero_adk.flash_to_selected_usb {
                        "Tạo WinPE & Nạp USB ngay"
                    } else {
                        "Tạo file WinPE ISO ngay (Zero-ADK)"
                    };
                    if apple_button_enabled(ui, can_build, btn_text, p.blue).clicked() {
                        self.usb_boot.build_zero_adk_winpe_async();
                    }
                    if small_btn(ui, true, "Mở thư mục ISO") {
                        let dir = self.usb_boot.zero_adk.out_dir.trim();
                        if !dir.is_empty() {
                            let _ = crate::modules::platform::open_target(dir);
                        }
                    }
                    if self.usb_boot.is_running() {
                        ui.spinner();
                    }
                });
            });
            return;
        }

        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong(
                "★ Tạo USB Boot 1 Chạm (UEFI + Legacy BIOS — Chuẩn Dual-Partition / Compact 2 GB)",
            );
            ui.label(
                egui::RichText::new(
                    "USB ≤ 4 GB: tự tạo 1 phân vùng FAT32 Active boot UEFI+Legacy. USB ≥ 8 GB: tự chia 2 phân vùng (Data NTFS chứa ISO >4GB + Boot FAT32 Active 1.5 GB).",
                )
                .small()
                .weak(),
            );
            ui.add_space(4.0);
            if self.usb_boot.physical_usbs.is_empty() {
                empty_state(
                    ui,
                    UiIcon::Usb,
                    "Chưa thấy ổ USB vật lý",
                    "Cắm USB vào máy rồi bấm Quét lại USB & Kho ISO.",
                );
            } else {
                for (idx, d) in self.usb_boot.physical_usbs.iter().enumerate() {
                    let mode_hint = if d.size_gb < 6.0 {
                        "Compact FAT32"
                    } else {
                        "Dual NTFS Data + FAT32 Boot"
                    };
                    let lbl = format!(
                        "Disk {} — {} ({:.1} GB, {}, {}) → [{}]",
                        d.disk_number, d.name, d.size_gb, d.style, d.letters, mode_hint
                    );
                    ui.radio_value(&mut self.usb_boot.selected_phys_idx, idx, lbl);
                }
            }
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input_hint(
                    ui,
                    "Link tải Rescue/WinPE ISO:",
                    &mut self.usb_boot.creator_iso_url,
                    360.0,
                    "https://... (mặc định KHC-Boot-Live.iso hoặc link WinPE riêng)",
                );
                if apple_button_enabled(ui, !self.usb_boot.is_running(), "Tải ISO (1 chạm)", p.blue)
                    .clicked()
                {
                    self.usb_boot.download_rescue_iso_async();
                }
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input_hint(
                    ui,
                    "SHA-256 (tùy chọn):",
                    &mut self.usb_boot.creator_expected_sha256,
                    360.0,
                    "Để trống nếu bỏ qua, hoặc dán SHA-256 để xác thực tệp tải về",
                );
            });
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input_hint(
                    ui,
                    "Tệp ISO sẽ nạp:",
                    &mut self.usb_boot.creator_iso_path,
                    360.0,
                    "Đường dẫn tới KHC-Boot-Live.iso hoặc WinPE .iso",
                );
                if small_btn(ui, true, "Chọn file...") {
                    self.usb_boot.pick_iso_file_async();
                }
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::lbl(ui, "Chế độ nạp USB:");
                ui.radio_value(
                    &mut self.usb_boot.creator_flash_mode,
                    UsbFlashMode::Auto,
                    "Tự động (Linux → Raw DD · WinPE → Ẩn Boot)",
                );
                ui.radio_value(
                    &mut self.usb_boot.creator_flash_mode,
                    UsbFlashMode::MultibootHiddenBoot,
                    "Multiboot + Ẩn phân vùng Boot (Chống virus · thư mục \\ISO\\)",
                );
                ui.radio_value(
                    &mut self.usb_boot.creator_flash_mode,
                    UsbFlashMode::DualPartitionUefi,
                    "Dual NTFS + FAT32 (Hiện cả 2 phân vùng)",
                );
                ui.radio_value(
                    &mut self.usb_boot.creator_flash_mode,
                    UsbFlashMode::HybridRawDd,
                    "Raw DD (UEFI + Legacy BIOS 100%)",
                );
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
                apple_toggle(
                    ui,
                    &mut self.usb_boot.creator_confirm_wipe,
                    "Xác nhận XÓA SẠCH ổ USB đã chọn",
                );
                let can_create = !self.usb_boot.is_running()
                    && !self.usb_boot.physical_usbs.is_empty()
                    && self.usb_boot.creator_confirm_wipe
                    && !self.usb_boot.creator_iso_path.trim().is_empty();
                if apple_button_enabled(ui, can_create, "Tạo USB Boot ngay", p.green).clicked() {
                    self.pending_danger = Some(crate::PendingDangerAction::CreateBootableUsb);
                }
                let has_phys =
                    !self.usb_boot.is_running() && !self.usb_boot.physical_usbs.is_empty();
                let can_upd_boot = has_phys && !self.usb_boot.creator_iso_path.trim().is_empty();
                if apple_button_enabled(ui, can_upd_boot, "Cập nhật Boot ẩn (Giữ Data)", p.blue)
                    .clicked()
                {
                    self.usb_boot.update_hidden_boot_preserve_data_async();
                }
                if apple_button_enabled(ui, has_phys, "Khóa USB Chỉ-Đọc (Chống Virus)", p.orange)
                    .clicked()
                {
                    self.usb_boot.set_selected_usb_readonly_async(true);
                }
                if small_btn(ui, has_phys, "Mở Khóa Ghi USB") {
                    self.usb_boot.set_selected_usb_readonly_async(false);
                }
            });
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            step_header(ui, 1, p.blue, "Ổ USB đang cắm trên máy (quản lý file ISO)");
            if self.usb_boot.usb_drives.is_empty() {
                empty_state(
                    ui,
                    UiIcon::Usb,
                    "Không tìm thấy ổ USB Removable",
                    "Cắm USB rồi bấm Quét lại USB & Kho ISO để quản lý kho file ISO.",
                );
            } else {
                let mut changed = false;
                for (idx, u) in self.usb_boot.usb_drives.iter().enumerate() {
                    let tag = if u.is_boot_usb { " [USB Boot]" } else { "" };
                    let lbl = format!(
                        "{} ({}){} — {} — Trống {:.1} GB / {:.1} GB",
                        u.letter, u.label, tag, u.fs, u.free_gb, u.total_gb
                    );
                    if ui
                        .radio_value(&mut self.usb_boot.selected_usb_idx, idx, lbl)
                        .changed()
                    {
                        changed = true;
                    }
                }
                if changed {
                    self.usb_boot.refresh_usb_isos();
                }
                if let Some(sel_usb) = self.usb_boot.usb_drives.get(self.usb_boot.selected_usb_idx)
                {
                    let usb_root = crate::modules::usb_boot::usb_root_path(&sel_usb.letter);
                    ui.add_space(4.0);
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        if apple_button_enabled(
                            ui,
                            !self.updater.is_busy(),
                            "Cập nhật USB 1 chạm (Tải KHC-Boot-Live.iso mới + SHA-256)",
                            p.blue,
                        )
                        .clicked()
                        {
                            self.updater.update_usb_live_iso_async(usb_root.clone());
                        }
                        if self.updater.is_busy() {
                            ui.spinner();
                        }
                    });
                    let up_st = self.updater.status();
                    if !up_st.is_empty() {
                        ui.label(egui::RichText::new(up_st).small().color(p.blue));
                    }
                }
            }
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            step_header(ui, 2, p.blue, "File ISO hiện đang có trên USB");
            let mut confirm_del_idx: Option<usize> = None;
            let mut ask_del_idx: Option<usize> = None;
            let mut cancel_del = false;
            if self.usb_boot.usb_isos.is_empty() {
                crate::ui::theme::lbl(ui, "Chưa có file .iso/.wim nào trên gốc USB này.");
            } else {
                for (i, iso) in self.usb_boot.usb_isos.iter().enumerate() {
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        ui.label(format!("• {} ({:.2} GB)", iso.name, iso.size_gb));
                        if self.usb_boot.pending_delete_idx == Some(i) {
                            if apple_button(ui, "Xác nhận XÓA", p.red).clicked() {
                                confirm_del_idx = Some(i);
                            }
                            if crate::ui::theme::btn(ui, "Hủy") {
                                cancel_del = true;
                            }
                        } else if crate::ui::theme::btn(ui, "Xóa khỏi USB") {
                            ask_del_idx = Some(i);
                        }
                    });
                }
            }
            if cancel_del {
                self.usb_boot.pending_delete_idx = None;
            }
            if let Some(i) = ask_del_idx {
                self.usb_boot.pending_delete_idx = Some(i);
            }
            if let Some(i) = confirm_del_idx {
                self.usb_boot.delete_usb_iso(i);
            }
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::hwrap(ui, &mut |ui| {
                step_header(ui, 3, p.teal, "Kho ISO trên máy");
                if dir_input_browse(
                    ui,
                    "",
                    &mut self.usb_boot.iso_repo_dir,
                    220.0,
                    "Thư mục ISO...",
                ) || crate::ui::theme::btn(ui, "Quét kho")
                {
                    self.usb_boot.refresh_all();
                }
            });
            let mut copy_idx: Option<usize> = None;
            if self.usb_boot.repo_isos.is_empty() {
                crate::ui::theme::lbl(ui, "Không tìm thấy file .iso nào trong thư mục này.");
            } else {
                for (i, iso) in self.usb_boot.repo_isos.iter().enumerate() {
                    crate::ui::theme::hwrap(ui, &mut |ui| {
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

    pub fn ui_rescue(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        apple_page_header(
            ui,
            "🛡",
            p.blue,
            "Cứu Hộ Windows & Sửa Lỗi Khởi Động",
            "Sao lưu dữ liệu khách · Lấy Key OEM & Wi-Fi · Boot Repair (bcdboot) · DISM/SFC · MBR→GPT",
            Some(("RESCUE", p.green)),
        );

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(
                ui,
                "1. Sao lưu dữ liệu khách & Lấy Key OEM Mainboard + Mật khẩu Wi-Fi đã lưu",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "Thư mục đích (USB/ổ ngoài):",
                    &mut self.rescue.backup_dest,
                    260.0,
                );
                if self.rescue.is_running() {
                    ui.spinner();
                    crate::ui::theme::lbl(ui, "Đang xử lý...");
                } else {
                    if crate::ui::theme::btn(ui, "Sao lưu Desktop/Docs/Downloads") {
                        self.rescue.start_backup_async();
                    }
                    if crate::ui::theme::btn(ui, "Lấy Key OEM & Pass Wi-Fi") {
                        self.rescue.start_export_key_wifi_async();
                    }
                    if crate::ui::theme::btn(ui, "Gom Driver máy này → USB") {
                        self.rescue.start_harvest_drivers_async();
                    }
                }
            });
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            ui.strong(
                "2. Sửa lỗi không vào được Win (Boot Repair UEFI/Legacy · DISM · SFC Online/WinPE)",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(ui, "Ổ Windows:", &mut self.rescue.boot_win_drive, 36.0);
                labeled_input(
                    ui,
                    "Ổ EFI (trống nếu tự tìm):",
                    &mut self.rescue.boot_efi_drive,
                    36.0,
                );
                if !self.rescue.is_running() {
                    if crate::ui::theme::btn(ui, "Sửa Boot Windows (bcdboot)") {
                        self.rescue.start_boot_repair_async();
                    }
                    if crate::ui::theme::btn(ui, "Sửa lỗi Win (DISM + SFC)") {
                        self.rescue.start_sfc_dism_async();
                    }
                }
            });
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(
                ui,
                "3. Quản lý Phân vùng · Chuyển MBR → GPT (0 mất dữ liệu) · Format nhanh",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if !self.rescue.is_running() && crate::ui::theme::btn(ui, "Quét Ổ đĩa & Phân vùng")
                {
                    self.rescue.start_list_partitions_async();
                }
                crate::ui::theme::lbl(ui, "Disk #:");
                ui.add(egui::DragValue::new(&mut self.rescue.mbr2gpt_disk).range(0..=32));
                if !self.rescue.is_running() {
                    if crate::ui::theme::btn(ui, "Kiểm tra MBR→GPT") {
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
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "Format ổ (trừ C:):",
                    &mut self.rescue.format_drive,
                    36.0,
                );
                labeled_input(
                    ui,
                    "Chuẩn (NTFS/exFAT/FAT32):",
                    &mut self.rescue.format_fs,
                    72.0,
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

        show_card(ui, self.dark_mode, &mut |ui| {
            step_header(
                ui,
                4,
                p.purple,
                "Tối ưu 1 chạm sau cài Win & Lối tắt quản trị",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if !self.rescue.is_running()
                    && apple_button(ui, "Tối ưu Windows sau cài (1 chạm)", p.green).clicked()
                {
                    self.rescue.start_post_install_optimize_async();
                }
                if cfg!(target_os = "windows") {
                    if crate::ui::theme::btn(ui, "Device Manager") {
                        self.rescue
                            .open_tool("cmd", &["/c", "start", "devmgmt.msc"]);
                    }
                    if crate::ui::theme::btn(ui, "Disk Management") {
                        self.rescue
                            .open_tool("cmd", &["/c", "start", "diskmgmt.msc"]);
                    }
                    if crate::ui::theme::btn(ui, "Event Viewer") {
                        self.rescue
                            .open_tool("cmd", &["/c", "start", "eventvwr.msc"]);
                    }
                    if crate::ui::theme::btn(ui, "Task Manager") {
                        self.rescue.open_tool("taskmgr", &[]);
                    }
                    if crate::ui::theme::btn(ui, "CMD (Shell)") {
                        self.rescue.open_tool("cmd", &["/c", "start", "cmd"]);
                    }
                } else if cfg!(target_os = "macos") {
                    if crate::ui::theme::btn(ui, "Disk Utility") {
                        self.rescue.open_tool("open", &["-a", "Disk Utility"]);
                    }
                    if crate::ui::theme::btn(ui, "Activity Monitor") {
                        self.rescue.open_tool("open", &["-a", "Activity Monitor"]);
                    }
                    if crate::ui::theme::btn(ui, "Terminal") {
                        self.rescue.open_tool("open", &["-a", "Terminal"]);
                    }
                } else {
                    if crate::ui::theme::btn(ui, "GParted") {
                        self.rescue.open_tool("gparted", &[]);
                    }
                    if crate::ui::theme::btn(ui, "Terminal") {
                        self.rescue.open_tool("x-terminal-emulator", &[]);
                    }
                }
            });
        });

        ui.add_space(8.0);
        copyable_log(ui, "rescue_log", &self.rescue.last_output());
    }

    #[inline(never)]
    pub fn ui_net_deploy(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        let ips = self.net_deploy.local_ips();
        apple_page_header(
            ui,
            "🌐",
            p.purple,
            "Cài Windows 1 Nút · WinTune Pro · LAN Boot",
            &format!(
                "IP LAN: {}  ·  Zero-Touch Auto-Install (Vào thẳng Desktop) · WinTune Offline · SlimISO",
                ips.join(", ")
            ),
            Some(("1-CLICK WIN", p.green)),
        );

        apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut self.deploy_subtab,
            &[
                "Cài Win 1 Nút",
                "WinTune & SlimISO",
                "Cài Win Tùy Biến",
                "LAN HTTP & PXE",
            ],
        );

        if self.deploy_subtab == 0 {
            show_card(ui, self.dark_mode, &mut |ui| {
                ui.strong(
                    "⚡ 0. CÀI WINDOWS TỰ ĐỘNG 1 NÚT BẤM (Nhanh · Gọn · Vào thẳng màn hình chính)",
                );
                ui.label(
                egui::RichText::new(
                    "Tự chọn ổ SSD nội bộ (khóa bảo vệ USB) → Tự tìm & check file ISO/ESD Windows chuẩn (hoặc tự tải từ Microsoft) → Tự gom Driver cũ → Cài Win + Tắt BitLocker 24H2 + Tối ưu + Cài sẵn Chrome/EVKey/7-Zip → Bỏ qua OOBE vào thẳng màn hình Desktop mới!",
                )
                .small()
                .weak(),
            );
                ui.add_space(6.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Tên tài khoản Windows:",
                        &mut self.net_deploy.magic_username,
                        110.0,
                    );
                    ui.checkbox(
                        &mut self.net_deploy.magic_auto_reboot,
                        "Tự khởi động lại vào thẳng Desktop khi xong",
                    );
                    ui.checkbox(
                        &mut self.net_deploy.magic_confirm,
                        "Xác nhận cài mới Windows lên ổ cứng nội bộ",
                    );
                });
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    if self.net_deploy.is_deploy_running() {
                        ui.spinner();
                        crate::ui::theme::strong(ui, "Đang tự động cài đặt & tối ưu Windows...");
                    } else {
                        if crate::ui::theme::btn(ui, "Quét & Kiểm tra sẵn sàng (An toàn)") {
                            self.net_deploy.start_one_click_magic_install(true);
                        }
                        if apple_button_enabled(
                            ui,
                            self.net_deploy.magic_confirm,
                            "⚡ CÀI WINDOWS TỰ ĐỘNG (1 NÚT BẤM)",
                            p.green,
                        )
                        .clicked()
                        {
                            self.net_deploy.start_one_click_magic_install(false);
                        }
                    }
                });
                let st = self.net_deploy.deploy_status();
                if !st.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(st).color(p.blue));
                }
            });

            ui.add_space(10.0);
            show_card(ui, self.dark_mode, &mut |ui| {
                use crate::modules::net_deploy::wintune_slim::DirectIsoInstallMode;
                crate::ui::theme::strong(
                    ui,
                    "★ Cài / Sửa Windows trực tiếp trên máy này (0 cần USB · 0 cần WinPE)",
                );
                ui.label(
                    egui::RichText::new(
                        "Chạy thẳng từ file .iso Windows 10/11 qua setupprep.exe /product server (tự Bypass TPM/RAM/SecureBoot trên Win 11 24H2/25H2).",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    file_input_browse(
                        ui,
                        "File .iso Windows:",
                        &mut self.net_deploy.direct_iso_path,
                        280.0,
                        "Chọn Win11_25H2.iso trên ổ D:/E:/T5",
                    );
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    for (m, lbl) in [
                        (
                            DirectIsoInstallMode::InPlaceRepairKeepApps,
                            "Sửa lỗi / Nâng cấp (Giữ nguyên 100% file & app)",
                        ),
                        (
                            DirectIsoInstallMode::CleanReinstallNoUsb,
                            "Cài mới sạch Windows (Bỏ OOBE · 0 cần USB)",
                        ),
                    ] {
                        if ui
                            .radio(self.net_deploy.direct_iso_mode == m, lbl)
                            .clicked()
                        {
                            self.net_deploy.direct_iso_mode = m;
                        }
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    ui.checkbox(
                        &mut self.net_deploy.direct_iso_confirm,
                        "Xác nhận chạy Windows Setup trực tiếp trên máy này",
                    );
                    if !self.net_deploy.is_deploy_running() {
                        if crate::ui::theme::btn(ui, "Xem lệnh (Dry-Run)") {
                            self.net_deploy.run_direct_iso_reinstall_async(true);
                        }
                        if apple_button_enabled(
                            ui,
                            self.net_deploy.direct_iso_confirm,
                            "Chạy Cài / Sửa Win Ngay",
                            p.blue,
                        )
                        .clicked()
                        {
                            self.net_deploy.run_direct_iso_reinstall_async(false);
                        }
                    }
                });
                let log_text = self.net_deploy.deploy_log_text();
                if !log_text.is_empty() {
                    ui.separator();
                    copyable_log(ui, "direct_iso_log", &log_text);
                }
            });
        }

        if self.deploy_subtab == 3 {
            show_card(ui, self.dark_mode, &mut |ui| {
                ui.strong(
                    "1. Máy chủ LAN (Phát ISO/WinPE cho máy khác tải hoặc boot qua dây mạng)",
                );
                ui.add_space(6.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Thư mục chia sẻ HTTP:",
                        &mut self.net_deploy.http_root,
                        220.0,
                    );
                    labeled_input(ui, "IP nghe:", &mut self.net_deploy.http_bind_ip, 105.0);
                    labeled_input_hint(
                        ui,
                        "PIN (tùy chọn):",
                        &mut self.net_deploy.http_pin,
                        72.0,
                        "trống=mở",
                    );
                    crate::ui::theme::lbl(ui, "Cổng:");
                    ui.add(
                        egui::DragValue::new(&mut self.net_deploy.http_port).range(1024..=65535),
                    );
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
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Thư mục PXE TFTP:",
                        &mut self.net_deploy.tftp_root,
                        280.0,
                    );
                    crate::ui::theme::lbl(ui, "UDP:");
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

                ui.separator();
                crate::ui::theme::strong(ui, "Clone hàng loạt qua mạng LAN (Multi-PC Streaming Partclone + zstd — Không tốn ổ tạm):");
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(ui, "Tệp ảnh:", &mut self.net_deploy.lan_clone_image, 165.0);
                    crate::ui::theme::lbl(ui, "FS:");
                    for fs in ["ntfs", "ext4", "fat32", "dd"] {
                        ui.radio_value(&mut self.net_deploy.lan_clone_fs, fs.to_string(), fs);
                    }
                    labeled_input(
                        ui,
                        "Đích máy trạm:",
                        &mut self.net_deploy.lan_clone_target_dev,
                        125.0,
                    );
                    if apple_button(ui, "Tạo Script Clone LAN", p.blue).clicked() {
                        self.net_deploy.export_lan_clone_scripts();
                    }
                });
                if !self.net_deploy.lan_clone_status.is_empty() {
                    ui.label(
                        egui::RichText::new(&self.net_deploy.lan_clone_status)
                            .small()
                            .color(p.green),
                    );
                }
            });
        }

        if self.deploy_subtab == 2 {
            show_card(ui, self.dark_mode, &mut |ui| {
                crate::ui::theme::strong(
                    ui,
                    "2. Cài Windows Online trực tiếp lên ổ cứng (Chạy trong WinPE Pro)",
                );
                ui.add_space(6.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    file_input_browse(
                        ui,
                        "Nguồn ảnh (URL hoặc .iso/.esd/.wim):",
                        &mut self.net_deploy.image_source,
                        320.0,
                        "Chọn file .iso/.wim/.esd hoặc dán URL",
                    );
                    if !self.net_deploy.is_deploy_running()
                        && crate::ui::theme::btn(ui, "Đọc danh sách bản Win")
                    {
                        self.net_deploy.inspect_editions_async();
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    crate::ui::theme::lbl(ui, "Ổ đĩa đích (Disk #):");
                    ui.add(egui::DragValue::new(&mut self.net_deploy.target_disk).range(0..=32));
                    crate::ui::theme::lbl(ui, "Edition Index:");
                    ui.add(egui::DragValue::new(&mut self.net_deploy.edition_index).range(1..=12));
                    labeled_input(ui, "Tên máy:", &mut self.net_deploy.computer_name, 120.0);
                    if crate::ui::theme::btn(ui, "Quét ổ đĩa") {
                        self.net_deploy.scan_disks_async();
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Thư mục Driver offline (tùy chọn, VD X:\\KHC_Boot\\Drivers):",
                        &mut self.net_deploy.driver_dir,
                        260.0,
                    );
                    labeled_input_hint(
                        ui,
                        "Gom Driver Win cũ từ ổ:",
                        &mut self.net_deploy.pro_opts.harvest_old_drivers_drive,
                        44.0,
                        "VD: C",
                    );
                });
                let adv_id = egui::Id::new("khc_net_deploy_adv_open");
                let mut adv_open = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(adv_id).unwrap_or(false));
                let adv_lbl = if adv_open {
                    "▾ Ẩn tùy chỉnh nâng cao (9 tinh chỉnh + 20 App hậu kỳ + Xuất XML)"
                } else {
                    "▸ Tùy chỉnh nâng cao (9 tinh chỉnh Win11 + 20 App hậu kỳ + Xuất XML)"
                };
                if small_btn(ui, true, adv_lbl) {
                    adv_open = !adv_open;
                    ui.ctx().data_mut(|d| d.insert_temp(adv_id, adv_open));
                }
                if adv_open {
                    ui.add_space(4.0);
                    let opts = &mut self.net_deploy.pro_opts;
                    for (flag, lbl) in [
                        (
                            &mut self.net_deploy.enable_unattend,
                            "Tự nạp Unattend.xml (bỏ qua đăng nhập Microsoft Account, đặt múi giờ Việt Nam)",
                        ),
                        (
                            &mut self.net_deploy.enable_auto_driver,
                            "Tự cài 100% Driver chính chủ (Microsoft Update + pnputil) ngay khi vào Win lần đầu",
                        ),
                    ] {
                        ui.checkbox(flag, lbl);
                    }
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        for (flag, lbl) in [
                            (
                                &mut opts.disable_bitlocker_auto_encrypt,
                                "Tắt BitLocker tự mã hóa (Win 11 24H2+)",
                            ),
                            (
                                &mut opts.bypass_win11_reqs,
                                "Bypass TPM / SecureBoot / RAM / MS Account",
                            ),
                            (
                                &mut opts.skip_oobe_autologon,
                                "Bỏ qua OOBE & AutoLogon vào thẳng Desktop",
                            ),
                            (
                                &mut opts.debloat_remove_bloat_apps,
                                "Gỡ sạch App rác Windows (Teams/Clipchamp/Bing/Xbox)",
                            ),
                            (&mut opts.remove_onedrive, "Gỡ hẳn OneDrive"),
                            (
                                &mut opts.disable_copilot_recall_widgets,
                                "Tắt Copilot / Recall AI / Widgets",
                            ),
                            (
                                &mut opts.disable_telemetry_ads,
                                "Tắt Telemetry & Quảng cáo Start",
                            ),
                            (&mut opts.enable_high_perf_power, "High Performance"),
                            (
                                &mut opts.apply_pro_tweaks,
                                "Tinh chỉnh chuẩn thợ (Menu Win10, đuôi file, This PC)",
                            ),
                        ] {
                            ui.checkbox(flag, lbl);
                        }
                    });
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        for (flag, lbl) in [
                            (
                                &mut opts.run_post_apps_auto,
                                "Tự cài phần mềm hậu kỳ (winget chính chủ):",
                            ),
                            (&mut opts.app_7zip, "7-Zip"),
                            (&mut opts.app_vcredist, "VC++"),
                            (&mut opts.app_chrome, "Chrome"),
                            (&mut opts.app_firefox, "Firefox"),
                            (&mut opts.app_evkey_vn, "EVKey"),
                            (&mut opts.app_notepadpp, "Notepad++"),
                            (&mut opts.app_libreoffice, "LibreOffice"),
                            (&mut opts.app_vlc, "VLC"),
                            (&mut opts.app_localsend, "LocalSend"),
                            (&mut opts.app_powertoys, "PowerToys"),
                            (&mut opts.app_sharex, "ShareX"),
                            (&mut opts.app_bleachbit, "BleachBit"),
                            (&mut opts.app_unigetui, "UniGetUI"),
                            (&mut opts.app_sumatrapdf, "SumatraPDF"),
                            (&mut opts.app_bitwarden, "Bitwarden"),
                            (&mut opts.app_flow_launcher, "Flow Launcher"),
                            (&mut opts.app_obs, "OBS Studio"),
                            (&mut opts.app_qbittorrent, "qBittorrent"),
                            (&mut opts.app_win_terminal, "Win Terminal"),
                            (&mut opts.app_vscode, "VS Code"),
                        ] {
                            ui.checkbox(flag, lbl);
                        }
                    });
                    ui.separator();
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        crate::ui::theme::strong(ui, "★ Xuất gói tùy biến ISO gốc Microsoft:");
                        labeled_input(
                            ui,
                            "User:",
                            &mut self.net_deploy.pro_opts.local_username,
                            80.0,
                        );
                        labeled_input(
                            ui,
                            "Xuất ra (hoặc gốc USB cài Win):",
                            &mut self.net_deploy.unattend_export_dir,
                            200.0,
                        );
                        if apple_button(ui, "Xuất autounattend.xml + Debloat", p.teal).clicked() {
                            self.net_deploy.export_custom_unattend_pack();
                        }
                    });
                    if !self.net_deploy.unattend_export_status.is_empty() {
                        ui.label(
                            egui::RichText::new(&self.net_deploy.unattend_export_status)
                                .small()
                                .color(p.green),
                        );
                    }
                }
                ui.add_space(4.0);
                apple_toggle(
                    ui,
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
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    if self.net_deploy.is_deploy_running() {
                        ui.spinner();
                        crate::ui::theme::strong(ui, "Đang triển khai Windows...");
                    } else {
                        if crate::ui::theme::btn(ui, "Chạy thử kịch bản (Dry-Run an toàn)")
                        {
                            self.net_deploy.start_online_deploy(true);
                        }
                        if apple_button_enabled(
                            ui,
                            self.net_deploy.confirm_wipe,
                            "Bắt đầu Cài Windows Online",
                            p.red,
                        )
                        .clicked()
                        {
                            self.net_deploy.start_online_deploy(false);
                        }
                    }
                });
                ui.add_space(4.0);
                ui.label(self.net_deploy.deploy_status());
                let log_text = self.net_deploy.deploy_log_text();
                if !log_text.is_empty() {
                    ui.separator();
                    copyable_log(ui, "net_deploy_log", &log_text);
                }
            });
        }

        if self.deploy_subtab == 1 {
            show_card(ui, self.dark_mode, &mut |ui| {
                // 4) KHC WinTune Pro (100% Offline, Undoable) & KHC SlimISO / WIM-to-ESD Trimmer
                use crate::modules::net_deploy::wintune_slim::{UpdatePolicy, WinTunePreset};
                crate::ui::theme::strong(
                    ui,
                    "KHC WinTune Pro (Tối ưu Offline · Có Hoàn Tác) & KHC SlimISO Builder",
                );
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    crate::ui::theme::lbl(ui, "Preset:");
                    for (v, lbl) in [
                        (WinTunePreset::Standard, "Standard An Toàn"),
                        (WinTunePreset::LaptopBattery, "Laptop Pin Trâu"),
                        (WinTunePreset::GamingMax, "Gaming Tối Đa"),
                        (WinTunePreset::UndoRestore, "Hoàn tác mặc định"),
                    ] {
                        if ui.radio(self.net_deploy.wintune_preset == v, lbl).clicked() {
                            self.net_deploy.wintune_preset = v;
                        }
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    crate::ui::theme::lbl(ui, "Windows Update:");
                    for (v, lbl) in [
                        (UpdatePolicy::Default, "Mặc định"),
                        (UpdatePolicy::SecurityOnly, "Chỉ Security"),
                        (UpdatePolicy::PauseUpdates, "Tạm dừng"),
                    ] {
                        if ui.radio(self.net_deploy.wintune_update == v, lbl).clicked() {
                            self.net_deploy.wintune_update = v;
                        }
                    }
                    ui.checkbox(&mut self.net_deploy.wintune_dns_cf, "DNS 1.1.1.1");
                    if !self.net_deploy.is_deploy_running() {
                        if crate::ui::theme::btn(ui, "Xem kịch bản") {
                            self.net_deploy.run_wintune_or_slim_async(false, true);
                        }
                        if apple_button(ui, "Chạy WinTune Pro", p.blue).clicked() {
                            self.net_deploy.run_wintune_or_slim_async(false, false);
                        }
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    file_input_browse(
                        ui,
                        "SlimISO/WIM:",
                        &mut self.net_deploy.slim_opts.source_wim_or_iso,
                        180.0,
                        "D:\\Win11.iso",
                    );
                    crate::ui::theme::lbl(ui, "Idx:");
                    ui.add(
                        egui::DragValue::new(&mut self.net_deploy.slim_opts.edition_index)
                            .range(1..=16),
                    );
                    labeled_input(
                        ui,
                        "Đích .esd:",
                        &mut self.net_deploy.slim_opts.output_esd_path,
                        180.0,
                    );
                    ui.checkbox(&mut self.net_deploy.slim_opts.remove_bloat_appx, "Bloat");
                    ui.checkbox(&mut self.net_deploy.slim_opts.remove_onedrive, "OneDrive");
                    ui.checkbox(&mut self.net_deploy.slim_opts.remove_edge, "Edge");
                    ui.checkbox(
                        &mut self.net_deploy.slim_opts.bypass_win11_checks,
                        "Bypass Win11",
                    );
                    ui.checkbox(
                        &mut self.net_deploy.slim_opts.fast_lzx,
                        "Nén nhanh LZX (~5p)",
                    );
                    if !self.net_deploy.is_deploy_running() {
                        if crate::ui::theme::btn(ui, "Dry-Run Slim") {
                            self.net_deploy.run_wintune_or_slim_async(true, true);
                        }
                        if apple_button(ui, "Tạo Slim .esd", p.purple).clicked() {
                            self.net_deploy.run_wintune_or_slim_async(true, false);
                        }
                    }
                });
                let st = self.net_deploy.deploy_status();
                if !st.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(st).color(p.blue));
                }
                let log_text = self.net_deploy.deploy_log_text();
                if !log_text.is_empty() {
                    ui.separator();
                    copyable_log(ui, "net_deploy_wintune_log", &log_text);
                }
            });
        }
    }
}
