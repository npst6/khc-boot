use crate::modules::downloader::DownloadKind;
use crate::modules::usb_boot::UsbFlashMode;
use crate::ui::theme::{apple_card, apple_page_header, copyable_log, palette, status_banner};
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
            "Tải Hệ điều hành & Bộ Công Cụ Chính Chủ",
            "Tải trực tiếp Windows 10/11, Office, Ubuntu, Fedora & bản KHC Boot đa nền tảng",
            Some(("OFFICIAL", p.green)),
        );
        ui.horizontal(|ui| {
            ui.label("Thư mục lưu file tải về:");
            ui.text_edit_singleline(&mut self.downloader.save_dir);
            if self.downloader.is_running() {
                ui.spinner();
            }
        });
        ui.add_space(4.0);
        status_banner(ui, &self.downloader.status(), p.blue);
        ui.add_space(6.0);
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("★ Tải thẳng tệp ISO / ESD / WIM từ URL (Chạy ngay trong WinPE — Không cần trình duyệt, hỗ trợ Resume)");
            ui.horizontal(|ui| {
                ui.label("URL trực tiếp:");
                ui.add_sized(
                    [340.0, 22.0],
                    egui::TextEdit::singleline(&mut self.downloader.custom_url)
                        .hint_text("https://.../Win11.iso hoặc http://192.168.1.x:8090/install.esd"),
                );
                ui.label("Tên file:");
                ui.add_sized(
                    [130.0, 22.0],
                    egui::TextEdit::singleline(&mut self.downloader.custom_filename)
                        .hint_text("tự động từ URL"),
                );
                if ui
                    .add_enabled(
                        !self.downloader.is_running()
                            && !self.downloader.custom_url.trim().is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Tải ngay").color(egui::Color32::WHITE),
                        )
                        .fill(p.green),
                    )
                    .clicked()
                {
                    self.downloader.trigger_custom_url();
                }
            });
        });
        ui.add_space(8.0);

        let mut trigger_idx: Option<usize> = None;
        let avail_w = ui.available_width();
        let cols = if avail_w < 580.0 { 1 } else { 2 };
        let card_w = if cols == 2 {
            ((avail_w - 16.0) / 2.0).max(260.0)
        } else {
            (avail_w - 8.0).max(260.0)
        };
        for cat in [
            "Bộ công cụ Đa nền tảng",
            "Hệ điều hành Windows & Office",
            "Hệ điều hành Linux",
            "Cứu hộ & Driver Chính chủ",
            "Ứng dụng Mã nguồn mở (GitHub Stars)",
        ] {
            ui.label(egui::RichText::new(cat).strong().size(15.0));
            ui.add_space(4.0);
            egui::Grid::new(format!("dl_{cat}"))
                .num_columns(cols)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    let mut col = 0;
                    for (idx, item) in self.downloader.items.iter().enumerate() {
                        if item.category != cat {
                            continue;
                        }
                        apple_card(self.dark_mode).show(ui, |ui| {
                            ui.set_min_size(egui::vec2(card_w - 28.0, 68.0));
                            ui.set_max_width(card_w - 28.0);
                            ui.horizontal(|ui| {
                                ui.strong(item.name);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (btn_lbl, btn_fill) = match item.kind {
                                            DownloadKind::OpenBrowser => {
                                                ("Mở trang chính chủ", p.blue)
                                            }
                                            DownloadKind::MsCatalogEsd => {
                                                ("Tải ESD (WinPE OK)", p.green)
                                            }
                                            DownloadKind::DirectUrl => ("Tải trực tiếp", p.blue),
                                        };
                                        if ui
                                            .add_enabled(
                                                !self.downloader.is_running()
                                                    || item.kind == DownloadKind::OpenBrowser,
                                                egui::Button::new(
                                                    egui::RichText::new(btn_lbl)
                                                        .color(egui::Color32::WHITE),
                                                )
                                                .fill(btn_fill),
                                            )
                                            .clicked()
                                        {
                                            trigger_idx = Some(idx);
                                        }
                                    },
                                );
                            });
                            ui.label(egui::RichText::new(item.desc).small().weak());
                        });
                        col += 1;
                        if cols == 1 || col % 2 == 0 {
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
            if ui.button("Quét lại USB & Kho ISO").clicked() {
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
        status_banner(ui, &st, st_col);
        if let Some(pct) = self.usb_boot.progress() {
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new(pct)
                    .show_percentage()
                    .animate(true)
                    .desired_width(ui.available_width()),
            );
        }
        ui.add_space(8.0);

        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("★ Tạo USB Boot 1 Chạm (UEFI + Legacy BIOS — Chuẩn Dual-Partition / Compact 2 GB)");
            ui.label(
                egui::RichText::new(
                    "USB ≤ 4 GB: tự tạo 1 phân vùng FAT32 Active boot UEFI+Legacy. USB ≥ 8 GB: tự chia 2 phân vùng (Data NTFS chứa ISO >4GB + Boot FAT32 Active 1.5 GB).",
                )
                .small()
                .weak(),
            );
            ui.add_space(4.0);
            if self.usb_boot.physical_usbs.is_empty() {
                ui.label("Chưa thấy ổ USB vật lý nào. Cắm USB rồi bấm 'Quét lại USB & ISO'.");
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
            ui.horizontal(|ui| {
                ui.label("Link tải Rescue/WinPE ISO:");
                ui.add_sized(
                    [360.0, 24.0],
                    egui::TextEdit::singleline(&mut self.usb_boot.creator_iso_url)
                        .hint_text("https://... (mặc định KHC-Boot-Live.iso hoặc link WinPE riêng)"),
                );
                if ui
                    .add_enabled(
                        !self.usb_boot.is_running(),
                        egui::Button::new(
                            egui::RichText::new("Tải ISO (1 chạm)").color(egui::Color32::WHITE),
                        )
                        .fill(p.blue),
                    )
                    .clicked()
                {
                    self.usb_boot.download_rescue_iso_async();
                }
            });
            ui.horizontal(|ui| {
                ui.label("SHA-256 (tùy chọn):");
                ui.add_sized(
                    [360.0, 22.0],
                    egui::TextEdit::singleline(&mut self.usb_boot.creator_expected_sha256)
                        .hint_text("Để trống nếu bỏ qua, hoặc dán SHA-256 để xác thực tệp tải về"),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Tệp ISO sẽ nạp:");
                ui.add_sized(
                    [360.0, 24.0],
                    egui::TextEdit::singleline(&mut self.usb_boot.creator_iso_path)
                        .hint_text("Đường dẫn tới KHC-Boot-Live.iso hoặc WinPE .iso"),
                );
                if ui.button("Chọn file...").clicked() {
                    self.usb_boot.pick_iso_file_async();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Chế độ nạp USB:");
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
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut self.usb_boot.creator_confirm_wipe,
                    "Tôi xác nhận XÓA SẠCH ổ USB đã chọn để tạo USB Boot",
                );
                let can_create = !self.usb_boot.is_running()
                    && !self.usb_boot.physical_usbs.is_empty()
                    && self.usb_boot.creator_confirm_wipe
                    && !self.usb_boot.creator_iso_path.trim().is_empty();
                if ui
                    .add_enabled(
                        can_create,
                        egui::Button::new(
                            egui::RichText::new("Tạo USB Boot ngay").color(egui::Color32::WHITE),
                        )
                        .fill(p.green),
                    )
                    .clicked()
                {
                    self.usb_boot.create_bootable_usb_async();
                }
                let has_phys = !self.usb_boot.is_running() && !self.usb_boot.physical_usbs.is_empty();
                if ui
                    .add_enabled(
                        has_phys,
                        egui::Button::new(
                            egui::RichText::new("Khóa USB Chỉ-Đọc (Chống Virus)")
                                .color(egui::Color32::WHITE),
                        )
                        .fill(p.orange),
                    )
                    .clicked()
                {
                    self.usb_boot.set_selected_usb_readonly_async(true);
                }
                if ui
                    .add_enabled(has_phys, egui::Button::new("Mở Khóa Ghi USB"))
                    .clicked()
                {
                    self.usb_boot.set_selected_usb_readonly_async(false);
                }
            });
        });

        ui.add_space(8.0);
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong(
                "★ Dựng WinPE 1 Chạm (Zero-ADK — Không cần tải Windows ADK 10 GB)",
            );
            ui.label(
                egui::RichText::new(
                    "Tận dụng trực tiếp Winre.wim & Bootloader UEFI/Legacy chính chủ trên máy Windows 10/11 đang chạy, tự nhúng KHC Boot + Font tiếng Việt + Driver máy chủ trong ~2 phút.",
                )
                .small()
                .weak(),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Thư mục xuất Media:");
                ui.add_sized(
                    [340.0, 22.0],
                    egui::TextEdit::singleline(&mut self.usb_boot.zero_adk.out_dir),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Winre.wim nguồn (tùy chọn):");
                ui.add_sized(
                    [300.0, 22.0],
                    egui::TextEdit::singleline(&mut self.usb_boot.zero_adk.source_wim)
                        .hint_text("Để trống = tự tìm Winre.wim qua Windows Recovery"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Thư mục Driver ngoài (tùy chọn):");
                ui.add_sized(
                    [280.0, 22.0],
                    egui::TextEdit::singleline(&mut self.usb_boot.zero_adk.driver_dir)
                        .hint_text("NVMe / VMD / Wi-Fi / Touchpad (.inf)"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.usb_boot.zero_adk.export_host_drivers,
                    "Tự trích xuất & nhúng Driver máy hiện tại",
                );
                ui.checkbox(
                    &mut self.usb_boot.zero_adk.compress_max,
                    "Nén tối đa boot.wim (LZX)",
                );
                ui.checkbox(
                    &mut self.usb_boot.zero_adk.flash_to_selected_usb,
                    "Nạp thẳng lên USB đã chọn ở trên (UEFI+Legacy)",
                );
                if self.usb_boot.zero_adk.flash_to_selected_usb {
                    ui.checkbox(
                        &mut self.usb_boot.zero_adk.hide_boot_partition,
                        "Ẩn phân vùng Boot (USB ≥ 6 GB)",
                    );
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let can_build = !self.usb_boot.is_running()
                    && !self.usb_boot.zero_adk.out_dir.trim().is_empty()
                    && (!self.usb_boot.zero_adk.flash_to_selected_usb
                        || (!self.usb_boot.physical_usbs.is_empty()
                            && self.usb_boot.creator_confirm_wipe));
                let btn_text = if self.usb_boot.zero_adk.flash_to_selected_usb {
                    "Dựng WinPE Zero-ADK & Tạo USB ngay"
                } else {
                    "Dựng WinPE Zero-ADK ngay (0 MB ADK)"
                };
                if ui
                    .add_enabled(
                        can_build,
                        egui::Button::new(
                            egui::RichText::new(btn_text).color(egui::Color32::WHITE),
                        )
                        .fill(p.blue),
                    )
                    .clicked()
                {
                    self.usb_boot.build_zero_adk_winpe_async();
                }
                if self.usb_boot.zero_adk.flash_to_selected_usb
                    && !self.usb_boot.creator_confirm_wipe
                {
                    ui.label(
                        egui::RichText::new("↑ Tích xác nhận XÓA SẠCH USB ở khung trên để bật nút nạp USB")
                            .small()
                            .color(p.orange),
                    );
                }
            });
        });

        ui.add_space(8.0);
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("1. Ổ USB đang cắm trên máy (quản lý file ISO):");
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
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.updater.is_busy(),
                                egui::Button::new(
                                    egui::RichText::new(
                                        "Cập nhật USB 1 chạm (Tải KHC-Boot-Live.iso mới + SHA-256)",
                                    )
                                    .color(egui::Color32::WHITE),
                                )
                                .fill(p.blue),
                            )
                            .clicked()
                        {
                            self.updater.update_usb_live_iso_async(usb_root);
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
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("2. File ISO hiện đang có trên USB:");
            let mut confirm_del_idx: Option<usize> = None;
            let mut ask_del_idx: Option<usize> = None;
            let mut cancel_del = false;
            if self.usb_boot.usb_isos.is_empty() {
                ui.label("Chưa có file .iso/.wim nào trên gốc USB này.");
            } else {
                for (i, iso) in self.usb_boot.usb_isos.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("• {} ({:.2} GB)", iso.name, iso.size_gb));
                        if self.usb_boot.pending_delete_idx == Some(i) {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Xác nhận XÓA")
                                            .color(egui::Color32::WHITE),
                                    )
                                    .fill(p.red),
                                )
                                .clicked()
                            {
                                confirm_del_idx = Some(i);
                            }
                            if ui.button("Hủy").clicked() {
                                cancel_del = true;
                            }
                        } else if ui.button("Xóa khỏi USB").clicked() {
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
        apple_card(self.dark_mode).show(ui, |ui| {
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

        apple_card(self.dark_mode).show(ui, |ui| {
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
                    if ui.button("Gom Driver máy này → USB").clicked() {
                        self.rescue.start_harvest_drivers_async();
                    }
                }
            });
        });

        ui.add_space(8.0);

        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong(
                "2. Sửa lỗi không vào được Win (Boot Repair UEFI/Legacy · DISM · SFC Online/WinPE)",
            );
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

        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("3. Quản lý Phân vùng · Chuyển MBR → GPT (0 mất dữ liệu) · Format nhanh");
            ui.horizontal(|ui| {
                if !self.rescue.is_running() && ui.button("Quét Ổ đĩa & Phân vùng").clicked()
                {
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

        apple_card(self.dark_mode).show(ui, |ui| {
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
                            .fill(p.green),
                        )
                        .clicked()
                {
                    self.rescue.start_post_install_optimize_async();
                }
                if cfg!(target_os = "windows") {
                    if ui.button("Device Manager").clicked() {
                        self.rescue
                            .open_tool("cmd", &["/c", "start", "devmgmt.msc"]);
                    }
                    if ui.button("Disk Management").clicked() {
                        self.rescue
                            .open_tool("cmd", &["/c", "start", "diskmgmt.msc"]);
                    }
                    if ui.button("Event Viewer").clicked() {
                        self.rescue
                            .open_tool("cmd", &["/c", "start", "eventvwr.msc"]);
                    }
                    if ui.button("Task Manager").clicked() {
                        self.rescue.open_tool("taskmgr", &[]);
                    }
                    if ui.button("CMD (Shell)").clicked() {
                        self.rescue.open_tool("cmd", &["/c", "start", "cmd"]);
                    }
                }
            });
        });

        ui.add_space(8.0);
        copyable_log(ui, "rescue_log", &self.rescue.last_output());
    }

    pub fn ui_net_deploy(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        let ips = self.net_deploy.local_ips();
        apple_page_header(
            ui,
            "🌐",
            p.purple,
            "Cài Windows Tự Động 1 Nút Bấm & Máy Chủ Boot LAN",
            &format!(
                "IP LAN: {}  ·  Zero-Touch Auto-Install (Vào thẳng Desktop) · HTTP Range + PXE TFTP",
                ips.join(", ")
            ),
            Some(("1-CLICK WIN", p.green)),
        );

        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("⚡ 0. CÀI WINDOWS TỰ ĐỘNG 1 NÚT BẤM (Dành cho người dùng không cần biết kỹ thuật)");
            ui.label(
                egui::RichText::new(
                    "Tự chọn ổ SSD nội bộ (khóa bảo vệ USB) → Tự tìm & check file ISO/ESD Windows chuẩn (hoặc tự tải từ Microsoft) → Tự gom Driver cũ → Cài Win + Tắt BitLocker 24H2 + Tối ưu + Cài sẵn Chrome/EVKey/7-Zip → Bỏ qua OOBE vào thẳng màn hình Desktop mới!",
                )
                .small()
                .weak(),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Tên tài khoản Windows:");
                ui.add_sized(
                    [110.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.magic_username),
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
            ui.horizontal_wrapped(|ui| {
                if self.net_deploy.is_deploy_running() {
                    ui.spinner();
                    ui.strong("Đang tự động cài đặt & tối ưu Windows...");
                } else {
                    if ui.button("Quét & Kiểm tra sẵn sàng (An toàn)").clicked() {
                        self.net_deploy.start_one_click_magic_install(true);
                    }
                    let magic_btn = egui::Button::new(
                        egui::RichText::new("⚡ CÀI WINDOWS TỰ ĐỘNG (1 NÚT BẤM)")
                            .strong()
                            .size(14.0)
                            .color(egui::Color32::WHITE),
                    )
                    .fill(p.green);
                    if ui
                        .add_enabled(self.net_deploy.magic_confirm, magic_btn)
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

        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("1. Máy chủ LAN (Phát ISO/WinPE cho máy khác tải hoặc boot qua dây mạng)");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Thư mục chia sẻ HTTP:");
                ui.add_sized(
                    [220.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.http_root),
                );
                ui.label("IP nghe:");
                ui.add_sized(
                    [105.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.http_bind_ip),
                );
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
                ui.add_sized(
                    [280.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.tftp_root),
                );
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

            ui.separator();
            ui.strong("Clone hàng loạt qua mạng LAN (Multi-PC Streaming Partclone + zstd — Không tốn ổ tạm):");
            ui.horizontal_wrapped(|ui| {
                ui.label("Tệp ảnh:");
                ui.add_sized(
                    [165.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.lan_clone_image),
                );
                ui.label("FS:");
                for fs in ["ntfs", "ext4", "fat32", "dd"] {
                    ui.radio_value(&mut self.net_deploy.lan_clone_fs, fs.to_string(), fs);
                }
                ui.label("Đích máy trạm:");
                ui.add_sized(
                    [125.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.lan_clone_target_dev),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Tạo Script Clone LAN")
                                .color(egui::Color32::WHITE),
                        )
                        .fill(p.blue),
                    )
                    .clicked()
                {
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

        ui.add_space(10.0);

        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("2. Cài Windows Online trực tiếp lên ổ cứng (Chạy trong WinPE Pro)");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Nguồn ảnh (URL HTTP/HTTPS hoặc kéo-thả .iso/.esd/.wim):");
                ui.add_sized(
                    [360.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.image_source),
                );
                if !self.net_deploy.is_deploy_running()
                    && ui.button("Đọc danh sách bản Win").clicked()
                {
                    self.net_deploy.inspect_editions_async();
                }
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
                ui.label("Thư mục Driver offline (tùy chọn, VD X:\\KHC_Boot\\Drivers):");
                ui.add_sized(
                    [260.0, 24.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.driver_dir),
                );
                ui.label("Gom Driver Win cũ từ ổ:");
                ui.add_sized(
                    [44.0, 24.0],
                    egui::TextEdit::singleline(
                        &mut self.net_deploy.pro_opts.harvest_old_drivers_drive,
                    )
                    .hint_text("VD: C"),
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
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.disable_bitlocker_auto_encrypt,
                    "Tắt BitLocker tự mã hóa (Win 11 24H2+)",
                );
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.bypass_win11_reqs,
                    "Bypass TPM / SecureBoot / RAM / MS Account",
                );
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.skip_oobe_autologon,
                    "Bỏ qua OOBE & AutoLogon vào thẳng Desktop",
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.debloat_remove_bloat_apps,
                    "Gỡ sạch App rác Windows (Teams/Clipchamp/Bing/Xbox)",
                );
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.remove_onedrive,
                    "Gỡ hẳn OneDrive",
                );
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.disable_copilot_recall_widgets,
                    "Tắt Copilot / Recall AI / Widgets",
                );
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.disable_telemetry_ads,
                    "Tắt Telemetry & Quảng cáo Start",
                );
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.enable_high_perf_power,
                    "High Performance",
                );
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.apply_pro_tweaks,
                    "Tinh chỉnh chuẩn thợ (Menu Win10, đuôi file, This PC)",
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.net_deploy.pro_opts.run_post_apps_auto,
                    "Tự cài phần mềm hậu kỳ (winget chính chủ):",
                );
                ui.checkbox(&mut self.net_deploy.pro_opts.app_7zip, "7-Zip");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_vcredist, "VC++");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_chrome, "Chrome");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_firefox, "Firefox");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_evkey_vn, "EVKey");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_notepadpp, "Notepad++");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_libreoffice, "LibreOffice");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_vlc, "VLC");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_localsend, "LocalSend");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_powertoys, "PowerToys");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_sharex, "ShareX");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_bleachbit, "BleachBit");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_unigetui, "UniGetUI");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_sumatrapdf, "SumatraPDF");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_bitwarden, "Bitwarden");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_flow_launcher, "Flow Launcher");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_obs, "OBS Studio");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_qbittorrent, "qBittorrent");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_win_terminal, "Win Terminal");
                ui.checkbox(&mut self.net_deploy.pro_opts.app_vscode, "VS Code");
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong("★ Xuất gói tùy biến ISO gốc Microsoft:");
                ui.label("User:");
                ui.add_sized(
                    [80.0, 22.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.pro_opts.local_username),
                );
                ui.label("Xuất ra (hoặc gốc USB cài Win):");
                ui.add_sized(
                    [200.0, 22.0],
                    egui::TextEdit::singleline(&mut self.net_deploy.unattend_export_dir),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Xuất autounattend.xml + Debloat")
                                .color(egui::Color32::WHITE),
                        )
                        .fill(p.teal),
                    )
                    .clicked()
                {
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
                    .fill(p.red);
                    if ui.add_enabled(self.net_deploy.confirm_wipe, deploy_btn).clicked() {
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
}
