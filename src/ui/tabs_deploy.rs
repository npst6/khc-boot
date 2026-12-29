use crate::modules::downloader::DownloadKind;
use crate::modules::usb_boot::UsbFlashMode;
use crate::ui::theme::{
    apple_button, apple_button_enabled, apple_page_header, apple_progress, apple_segmented_bar,
    apple_toggle, dir_input_browse, empty_state, labeled_input_hint, palette, setting_row,
    show_card, show_hover_card, small_btn, status_banner, step_header, vector_icon_badge, UiIcon,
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
            self.lang
                .tr("Tải OS & Cài Phần Mềm", "OS Downloader & App Installer"),
            self.lang.tr(
                "Tìm & cài mọi app im lặng (Winget/Brew/Apt), tải Windows/Linux & Driver chính chủ",
                "Silent search & install (Winget/Brew/Apt), official Windows/Linux ISOs & drivers",
            ),
            None,
        );
        apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut self.dl_subtab,
            &[
                self.lang.tr("Cài App & Tìm kiếm", "Install & Search Apps"),
                self.lang.tr("Hệ điều hành & Driver", "OS Images & Drivers"),
                self.lang.tr("Kho App Nguồn mở", "Open-Source Catalog"),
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
                let avail_w = ui.available_width();
                let cols = if avail_w >= 760.0 {
                    3usize
                } else if avail_w >= 480.0 {
                    2usize
                } else {
                    1usize
                };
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
                self.lang.tr("Tạo USB Boot 1 Chạm & Kho ISO", "1-Click Bootable USB & ISO Vault"),
                self.lang.tr(
                    "Tự động tạo USB UEFI + Legacy BIOS (Compact 2 GB hoặc Dual-Partition NTFS Data + FAT32 Boot)",
                    "Create UEFI + Legacy BIOS USB (Compact 2 GB or Dual-Partition NTFS Data + FAT32 Boot)",
                ),
                Some(("UEFI + LEGACY", p.blue)),
            );
            if small_btn(ui, true, self.lang.tr("Quét lại USB & Kho ISO", "Rescan USB & ISOs")) {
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
            &[
                self.lang
                    .tr("Tạo WinPE ISO (Ventoy)", "Build WinPE ISO (Ventoy)"),
                self.lang
                    .tr("Tạo USB Boot & Kho ISO", "Bootable USB & ISO Vault"),
            ],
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
            crate::ui::theme::show_danger_zone(
                ui,
                self.dark_mode,
                self.lang.tr(
                    "Thao tác định dạng & xóa trắng toàn bộ dữ liệu USB",
                    "Destructive operation: formats & erases entire USB drive",
                ),
                &mut |ui| {
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        apple_toggle(
                            ui,
                            &mut self.usb_boot.creator_confirm_wipe,
                            self.lang.tr(
                                "Xác nhận XÓA SẠCH ổ USB đã chọn",
                                "Confirm WIPE selected USB drive",
                            ),
                        );
                        let can_create = !self.usb_boot.is_running()
                            && !self.usb_boot.physical_usbs.is_empty()
                            && self.usb_boot.creator_confirm_wipe
                            && !self.usb_boot.creator_iso_path.trim().is_empty();
                        if apple_button_enabled(
                            ui,
                            can_create,
                            self.lang.tr("Tạo USB Boot ngay", "Create Bootable USB Now"),
                            p.red,
                        )
                        .clicked()
                        {
                            self.pending_danger =
                                Some(crate::PendingDangerAction::CreateBootableUsb);
                        }
                    });
                },
            );
            ui.add_space(6.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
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
            step_header(
                ui,
                1,
                p.blue,
                self.lang.tr(
                    "Ổ USB đang cắm trên máy (quản lý file ISO)",
                    "Connected USB Drives (ISO Manager)",
                ),
            );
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
            step_header(
                ui,
                2,
                p.blue,
                self.lang.tr(
                    "File ISO hiện đang có trên USB",
                    "ISO Files Currently on USB",
                ),
            );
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
                step_header(
                    ui,
                    3,
                    p.teal,
                    self.lang.tr("Kho ISO trên máy", "Local ISO Library"),
                );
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
}
