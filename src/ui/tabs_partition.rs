use crate::modules::partition_pro::PartRole;
use crate::ui::theme::{apple_card, apple_page_header, copyable_log, palette, status_pill};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    pub fn ui_partition(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        let disks = self.partition_pro.disks();
        let pill = if self.partition_pro.is_busy() {
            Some(("ĐANG XỬ LÝ", p.orange))
        } else if disks.is_empty() {
            Some(("CHƯA QUÉT", p.blue))
        } else {
            Some(("DISK UTILITY PRO", p.green))
        };

        apple_page_header(
            ui,
            "◫",
            p.blue,
            "Phân Vùng Trực Quan · Resize 0 Mất Dữ Liệu · Clone OS",
            "Sơ đồ phân vùng kiểu Apple Disk Utility, co giãn NTFS an toàn theo SupportedSize & chuyển Windows sang SSD mới 1 chạm.",
            pill,
        );

        ui.horizontal(|ui| {
            if self.partition_pro.is_busy() {
                ui.spinner();
            } else if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("Quét sơ đồ ổ đĩa & phân vùng")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(p.blue),
                )
                .clicked()
            {
                self.partition_pro.scan_disks_async();
            }
            ui.label(egui::RichText::new(self.partition_pro.status()).color(p.blue));
        });
        ui.add_space(8.0);

        // Legend pills
        ui.horizontal_wrapped(|ui| {
            status_pill(ui, "OS / Windows", p.blue);
            status_pill(ui, "Dữ liệu (Data)", p.green);
            status_pill(ui, "EFI System", p.purple);
            status_pill(ui, "Recovery", p.orange);
            status_pill(ui, "Vùng trống (Unallocated)", egui::Color32::GRAY);
        });
        ui.add_space(8.0);

        // 1) Visual Partition Bars (clickable blocks!)
        if disks.is_empty() {
            apple_card(self.dark_mode).show(ui, |ui| {
                ui.label("Bấm 'Quét sơ đồ ổ đĩa & phân vùng' để hiển thị thanh đồ họa trực quan của tất cả ổ NVMe / SATA / USB.");
            });
        } else {
            for (d_idx, disk) in disks.iter().enumerate() {
                apple_card(self.dark_mode).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let sel_disk = self.partition_pro.selected_disk_idx == d_idx;
                        if ui
                            .selectable_label(
                                sel_disk,
                                egui::RichText::new(format!(
                                    "Disk {} · {} ({:.1} GB · {} · {})",
                                    disk.number,
                                    disk.name,
                                    disk.total_gb,
                                    disk.style,
                                    disk.bus_type
                                ))
                                .strong(),
                            )
                            .clicked()
                        {
                            self.partition_pro.selected_disk_idx = d_idx;
                            self.partition_pro.selected_part_idx = 0;
                        }
                        if disk.is_boot_or_usb {
                            status_pill(ui, "BOOT / USB (ĐƯỢC BẢO VỆ)", p.orange);
                        } else {
                            status_pill(ui, "SẴN SÀNG", p.green);
                        }
                    });

                    ui.add_space(6.0);
                    let bar_w = ui.available_width().clamp(320.0, 860.0);
                    let bar_h = 38.0_f32;
                    let total = disk.total_gb.max(1.0);
                    let (bar_rect, _) =
                        ui.allocate_exact_size(egui::vec2(bar_w, bar_h), egui::Sense::hover());
                    ui.painter().rect_filled(bar_rect, 8.0, p.canvas_bg);

                    let mut cur_x = bar_rect.left();
                    for (p_idx, part) in disk.partitions.iter().enumerate() {
                        let frac = (part.size_gb / total).clamp(0.05, 1.0) as f32;
                        let remain_w = (bar_rect.right() - cur_x).max(0.0);
                        let seg_w = (bar_w * frac).min(remain_w);
                        if seg_w < 4.0 {
                            continue;
                        }
                        let seg_rect = egui::Rect::from_min_size(
                            egui::pos2(cur_x + 1.5, bar_rect.top() + 2.0),
                            egui::vec2((seg_w - 3.0).max(2.0), bar_h - 4.0),
                        );
                        let col = match part.role {
                            PartRole::Os => p.blue,
                            PartRole::Data => p.green,
                            PartRole::Efi => p.purple,
                            PartRole::Recovery => p.orange,
                            PartRole::Unallocated => egui::Color32::from_rgb(108, 108, 112),
                        };
                        let is_sel = self.partition_pro.selected_disk_idx == d_idx
                            && self.partition_pro.selected_part_idx == p_idx;
                        let resp = ui.interact(
                            seg_rect,
                            ui.id().with(("part_seg", d_idx, p_idx)),
                            egui::Sense::click(),
                        );
                        if resp.clicked() {
                            self.partition_pro.selected_disk_idx = d_idx;
                            self.partition_pro.selected_part_idx = p_idx;
                            if part.max_resize_gb > 0.0 {
                                self.partition_pro.resize_target_gb = part.size_gb;
                            }
                        }
                        ui.painter().rect_filled(seg_rect, 6.0, col);
                        if is_sel {
                            ui.painter().rect_stroke(
                                seg_rect,
                                6.0,
                                egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
                            );
                        }
                        if seg_w >= 54.0 {
                            let tag = if !part.drive_letter.is_empty() {
                                format!("{}: {:.0}G", part.drive_letter, part.size_gb)
                            } else if part.role == PartRole::Unallocated {
                                format!("Trống {:.0}G", part.size_gb)
                            } else {
                                format!("{:.0}G", part.size_gb)
                            };
                            ui.painter().text(
                                seg_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                tag,
                                egui::FontId::proportional(11.5),
                                egui::Color32::WHITE,
                            );
                        }
                        cur_x += seg_w;
                    }
                });
                ui.add_space(6.0);
            }
        }

        ui.add_space(6.0);

        // 2) Non-Destructive Resize & Create Partition in Free Space
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("2. Co Giãn Phân Vùng Không Mất Dữ Liệu (Resize) & Tạo Phân Vùng Từ Vùng Trống");
            ui.add_space(4.0);
            if let Some(disk) = disks.get(self.partition_pro.selected_disk_idx) {
                if let Some(part) = disk.partitions.get(self.partition_pro.selected_part_idx) {
                    ui.label(format!(
                        "Đang chọn: Disk {} · Part {} · [{}] {} ({}) · {:.1} GB (Trống {:.1} GB)",
                        part.disk_number,
                        part.part_number,
                        if part.drive_letter.is_empty() { "-" } else { &part.drive_letter },
                        part.label,
                        part.file_system,
                        part.size_gb,
                        part.free_gb
                    ));
                    if part.max_resize_gb > part.min_resize_gb && part.max_resize_gb > 0.0 {
                        ui.horizontal(|ui| {
                            ui.label(format!(
                                "Kích thước mới ({:.1}..{:.1} GB):",
                                part.min_resize_gb, part.max_resize_gb
                            ));
                            ui.add(
                                egui::Slider::new(
                                    &mut self.partition_pro.resize_target_gb,
                                    part.min_resize_gb..=part.max_resize_gb,
                                )
                                .suffix(" GB"),
                            );
                            if !self.partition_pro.is_busy()
                                && ui
                                    .add_enabled(
                                        self.partition_pro.confirm_destructive,
                                        egui::Button::new(
                                            egui::RichText::new("Áp dụng Resize (0 mất dữ liệu)")
                                                .color(egui::Color32::WHITE),
                                        )
                                        .fill(p.blue),
                                    )
                                    .clicked()
                            {
                                self.partition_pro.resize_selected_partition_async();
                            }
                        });
                    } else {
                        ui.label(
                            egui::RichText::new(
                                "(Phân vùng này là EFI/Recovery/Unallocated hoặc chưa có vùng trống liền kề để Resize)",
                            )
                            .small()
                            .weak(),
                        );
                    }
                }
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label("Tạo phân vùng mới từ vùng trống Disk đang chọn — Chữ cái:");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.new_drive_letter),
                );
                ui.label("Chuẩn:");
                ui.add_sized(
                    [68.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.new_part_fs),
                );
                ui.label("Nhãn:");
                ui.add_sized(
                    [90.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.new_part_label),
                );
                if !self.partition_pro.is_busy()
                    && ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive && !disks.is_empty(),
                            egui::Button::new(
                                egui::RichText::new("Tạo phân vùng mới")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.green),
                        )
                        .clicked()
                {
                    self.partition_pro.create_partition_in_free_space_async();
                }
            });
        });

        ui.add_space(8.0);

        // 3) 1-Click OS Migration (Clone Windows -> New SSD + Auto UEFI Boot)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("3. Chuyển Windows Sang SSD Mới 1 Chạm (OS Migration · Tự Nạp Boot UEFI · Hỗ Trợ SSD Nhỏ Hơn)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Phân vùng Windows nguồn:");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.migrate_src_drive),
                );
                ui.label("Ổ SSD đích (Disk #):");
                ui.add(egui::DragValue::new(&mut self.partition_pro.migrate_dst_disk).range(0..=32));
                if !self.partition_pro.is_busy() {
                    if ui.button("Chạy thử (Dry-Run an toàn)").clicked() {
                        self.partition_pro.start_os_migration_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new(
                                egui::RichText::new("Bắt đầu Clone OS -> SSD mới")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.red),
                        )
                        .clicked()
                    {
                        self.partition_pro.start_os_migration_async(false);
                    }
                }
            });
            ui.checkbox(
                &mut self.partition_pro.confirm_destructive,
                "Xác nhận cho phép thao tác ghi phân vùng (Resize / Tạo mới / Clone OS lên SSD đích)",
            );
            ui.label(
                egui::RichText::new(
                    "Mẹo thợ: Chạy Clone OS trong WinPE để không bị khóa file hệ thống. KHC Boot tự chặn tuyệt đối không xóa nhầm ổ USB hoặc ổ đang Boot.",
                )
                .small()
                .weak(),
            );
        });

        ui.add_space(8.0);
        // 5) Lossless MBR -> GPT Conversion (mbr2gpt)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("5. Chuyển Đổi MBR → GPT Không Mất Dữ Liệu (Chuẩn Microsoft mbr2gpt · Hỗ Trợ Lên Windows 11 UEFI)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !self.partition_pro.is_busy() {
                    if ui.button("Kiểm tra điều kiện (/validate)").clicked() {
                        self.partition_pro.convert_selected_mbr_to_gpt_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new(
                                egui::RichText::new("Chuyển MBR → GPT (0 mất dữ liệu)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                    {
                        self.partition_pro.convert_selected_mbr_to_gpt_async(false);
                    }
                }
            });
            ui.label(
                egui::RichText::new(
                    "Tự chặn ổ USB, ổ đã là GPT hoặc ổ có > 3 phân vùng trước khi chạy mbr2gpt.",
                )
                .small()
                .weak(),
            );
            ui.add_space(6.0);
            ui.separator();
            ui.strong("Đổi / Gán / Gỡ Ký Tự Ổ Đĩa (Mount phân vùng EFI S: / Recovery trong WinPE)");
            ui.horizontal_wrapped(|ui| {
                ui.label("Volume #:");
                ui.add(egui::DragValue::new(&mut self.partition_pro.vol_letter_num).range(0..=64));
                ui.label("Ký tự (A-Z):");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.vol_new_letter),
                );
                if !self.partition_pro.is_busy() {
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Gán ký tự ổ"),
                        )
                        .clicked()
                    {
                        self.partition_pro.change_volume_letter_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Gỡ ký tự ổ"),
                        )
                        .clicked()
                    {
                        self.partition_pro.change_volume_letter_async(false);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Ẩn Volume"),
                        )
                        .clicked()
                    {
                        self.partition_pro.set_volume_hidden_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Hiện Volume"),
                        )
                        .clicked()
                    {
                        self.partition_pro.set_volume_hidden_async(false);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("FAT32 → NTFS (0 mất DL)"),
                        )
                        .clicked()
                    {
                        self.partition_pro.convert_fat32_to_ntfs_async();
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Mở rộng Volume (Extend)"),
                        )
                        .clicked()
                    {
                        self.partition_pro.extend_volume_async();
                    }
                    ui.label("Shrink (MB):");
                    ui.add(
                        egui::DragValue::new(&mut self.partition_pro.shrink_desired_mb)
                            .range(100..=10_000_000)
                            .speed(512.0),
                    );
                    if ui.button("Đo Shrink Max").clicked() {
                        self.partition_pro.shrink_volume_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Thu nhỏ Volume (Shrink)"),
                        )
                        .clicked()
                    {
                        self.partition_pro.shrink_volume_async(false);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Định dạng nhanh (Format)"),
                        )
                        .clicked()
                    {
                        self.partition_pro.format_volume_async();
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Đặt Active (MBR)"),
                        )
                        .clicked()
                    {
                        self.partition_pro.set_selected_partition_active_async();
                    }
                    if ui.button("Xem Volume #").clicked() {
                        self.partition_pro.list_volumes_async();
                    }
                    if ui.button("Đổi nhãn ổ").clicked() {
                        self.partition_pro.set_volume_label_async();
                    }
                    if ui.button("Kiểm tra 4K SSD").clicked() {
                        self.partition_pro.audit_selected_disk_4k();
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Khởi tạo GPT"),
                        )
                        .clicked()
                    {
                        self.partition_pro.clean_convert_selected_disk_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new("Khởi tạo MBR"),
                        )
                        .clicked()
                    {
                        self.partition_pro.clean_convert_selected_disk_async(false);
                    }
                    if ui
                        .add_enabled(
                            self.partition_pro.confirm_destructive,
                            egui::Button::new(
                                egui::RichText::new("Xóa phân vùng chọn")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.red),
                        )
                        .clicked()
                    {
                        self.partition_pro.delete_selected_partition_async();
                    }
                }
            });
        });

        ui.add_space(8.0);
        // 4) Smart Block-Aware Partition Backup (Partclone + zstd + SHA-256 on Rescue OS)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("4. Sao Lưu Phân Vùng Nén Thông Minh (Partclone + zstd + SHA-256 · Chỉ Chép Block Có Dữ Liệu)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Thiết bị:");
                ui.add_sized(
                    [130.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.partclone_src_dev),
                );
                ui.label("FS:");
                ui.add_sized(
                    [62.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.partclone_fs),
                );
                ui.label("Tệp đích:");
                ui.add_sized(
                    [210.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.partclone_out_file),
                );
                if !self.partition_pro.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Sao lưu Partclone + zstd")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                {
                    self.partition_pro.start_smart_partclone_backup_async();
                }
            });
        });

        let log_text = self.partition_pro.log_text();
        if !log_text.is_empty() {
            ui.add_space(8.0);
            copyable_log(ui, "partition_pro_log", &log_text);
        }
    }
}
