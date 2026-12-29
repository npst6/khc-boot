use crate::modules::partition_pro::PartRole;
use crate::ui::theme::{
    apple_button, apple_button_enabled, apple_page_header, apple_toggle, copyable_log, empty_state,
    labeled_input, palette, show_card, small_btn, status_banner, status_pill, UiIcon,
};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    #[inline(never)]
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
            self.lang.tr(
                "Phân Vùng Trực Quan · Resize 0 Mất Dữ Liệu · Clone OS",
                "Visual Partitions · Lossless Resize · OS Migration",
            ),
            self.lang.tr(
                "Sơ đồ phân vùng trực quan, co giãn NTFS an toàn theo dung lượng cho phép & chuyển Windows sang SSD mới 1 chạm.",
                "Visual partition map, safe lossless NTFS shrink/extend & 1-click Windows migration to a new SSD.",
            ),
            pill,
        );

        ui.horizontal(|ui| {
            if self.partition_pro.is_busy() {
                ui.spinner();
            } else if apple_button(ui, "Quét sơ đồ ổ đĩa & phân vùng", p.blue).clicked()
            {
                self.partition_pro.scan_disks_async();
            }
        });
        ui.add_space(4.0);
        status_banner(ui, &self.partition_pro.status(), p.blue);
        ui.add_space(8.0);

        // Legend pills
        crate::ui::theme::hwrap(ui, &mut |ui| {
            status_pill(ui, "OS / Windows", p.blue);
            status_pill(ui, "Dữ liệu (Data)", p.green);
            status_pill(ui, "EFI System", p.purple);
            status_pill(ui, "Recovery", p.orange);
            status_pill(ui, "Vùng trống (Unallocated)", egui::Color32::GRAY);
        });
        ui.add_space(8.0);

        // 1) Visual Partition Bars (clickable blocks!)
        if disks.is_empty() {
            show_card(ui, self.dark_mode, &mut |ui| {
                empty_state(
                    ui,
                    UiIcon::Disk,
                    "Chưa quét sơ đồ ổ đĩa",
                    "Bấm 'Quét sơ đồ ổ đĩa & phân vùng' để hiển thị thanh Apple Storage Bar trực quan của tất cả ổ NVMe / SATA / USB.",
                );
            });
        } else {
            for (d_idx, disk) in disks.iter().enumerate() {
                show_card(ui, self.dark_mode, &mut |ui| {
                    crate::ui::theme::hwrap(ui, &mut |ui| {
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
                        // Apple Disk Utility Storage Bar top sheen + hover brighten + rich tooltip
                        ui.painter().line_segment(
                            [
                                egui::pos2(seg_rect.left() + 4.0, seg_rect.top() + 1.0),
                                egui::pos2(seg_rect.right() - 4.0, seg_rect.top() + 1.0),
                            ],
                            egui::Stroke::new(
                                1.0_f32,
                                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 70),
                            ),
                        );
                        if resp.hovered() && !is_sel {
                            ui.painter().rect_filled(
                                seg_rect,
                                6.0,
                                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 32),
                            );
                        }
                        if is_sel {
                            ui.painter().rect_stroke(
                                seg_rect,
                                6.0,
                                egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
                            );
                        }
                        let role_lbl = match part.role {
                            PartRole::Os => "Hệ điều hành (OS)",
                            PartRole::Data => "Dữ liệu (Data)",
                            PartRole::Efi => "Phân vùng EFI",
                            PartRole::Recovery => "Phục hồi (Recovery)",
                            PartRole::Unallocated => "Vùng trống (Unallocated)",
                        };
                        let _ = resp.on_hover_text(format!(
                            "{}\nỔ: {}  ·  FS: {}  ·  {:.1} GB",
                            role_lbl,
                            if part.drive_letter.is_empty() {
                                "—"
                            } else {
                                &part.drive_letter
                            },
                            if part.file_system.is_empty() {
                                "—"
                            } else {
                                &part.file_system
                            },
                            part.size_gb
                        ));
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
                    // macOS Disk Utility Color Legend row
                    ui.add_space(4.0);
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        for (lbl, c) in [
                            ("OS", p.blue),
                            ("Data", p.green),
                            ("EFI", p.purple),
                            ("Recovery", p.orange),
                            ("Trống", egui::Color32::from_rgb(108, 108, 112)),
                        ] {
                            let (dr, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dr.center(), 4.0, c);
                            ui.label(egui::RichText::new(lbl).size(11.0).weak());
                            ui.add_space(4.0);
                        }
                    });
                });
                ui.add_space(6.0);
            }
        }

        ui.add_space(6.0);

        // 2) Non-Destructive Resize & Create Partition in Free Space
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                2,
                p.blue,
                "Co Giãn Phân Vùng Không Mất Dữ Liệu (Resize) & Tạo Phân Vùng Từ Vùng Trống",
            );
            ui.add_space(4.0);
            if let Some(disk) = disks.get(self.partition_pro.selected_disk_idx) {
                if let Some(part) = disk.partitions.get(self.partition_pro.selected_part_idx) {
                    ui.label(format!(
                        "Đang chọn: Disk {} · Part {} · [{}] {} ({}) · {:.1} GB (Trống {:.1} GB)",
                        part.disk_number,
                        part.part_number,
                        if part.drive_letter.is_empty() {
                            "-"
                        } else {
                            &part.drive_letter
                        },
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
                                && apple_button_enabled(
                                    ui,
                                    self.partition_pro.confirm_destructive,
                                    "Áp dụng Resize (0 mất dữ liệu)",
                                    p.blue,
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
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "Tạo phân vùng mới từ vùng trống Disk đang chọn — Chữ cái:",
                    &mut self.partition_pro.new_drive_letter,
                    36.0,
                );
                labeled_input(ui, "Chuẩn:", &mut self.partition_pro.new_part_fs, 68.0);
                labeled_input(ui, "Nhãn:", &mut self.partition_pro.new_part_label, 90.0);
                if !self.partition_pro.is_busy()
                    && apple_button_enabled(
                        ui,
                        self.partition_pro.confirm_destructive && !disks.is_empty(),
                        "Tạo phân vùng mới",
                        p.green,
                    )
                    .clicked()
                {
                    self.partition_pro.create_partition_in_free_space_async();
                }
            });
        });

        ui.add_space(8.0);

        // 3) 1-Click OS Migration (Clone Windows -> New SSD + Auto UEFI Boot)
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                3,
                p.blue,
                "Chuyển Windows Sang SSD Mới 1 Chạm (OS Migration · Tự Nạp Boot UEFI · Hỗ Trợ SSD Nhỏ Hơn)",
            );
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "Phân vùng Windows nguồn:",
                    &mut self.partition_pro.migrate_src_drive,
                    36.0,
                );
                crate::ui::theme::lbl(ui, "Ổ SSD đích (Disk #):");
                ui.add(
                    egui::DragValue::new(&mut self.partition_pro.migrate_dst_disk).range(0..=32),
                );
                if !self.partition_pro.is_busy() {
                    if crate::ui::theme::btn(ui, "Chạy thử (Dry-Run an toàn)") {
                        self.partition_pro.start_os_migration_async(true);
                    }
                    if apple_button_enabled(
                        ui,
                        self.partition_pro.confirm_destructive,
                        "Bắt đầu Clone OS -> SSD mới",
                        p.red,
                    )
                    .clicked()
                    {
                        self.partition_pro.start_os_migration_async(false);
                    }
                }
            });
            apple_toggle(
                ui,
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
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                5,
                p.orange,
                "Chuyển Đổi MBR → GPT Không Mất Dữ Liệu (Chuẩn Microsoft mbr2gpt · Hỗ Trợ Lên Windows 11 UEFI)",
            );
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if !self.partition_pro.is_busy() {
                    if crate::ui::theme::btn(ui, "Kiểm tra điều kiện (/validate)") {
                        self.partition_pro.convert_selected_mbr_to_gpt_async(true);
                    }
                    if apple_button_enabled(
                        ui,
                        self.partition_pro.confirm_destructive,
                        "Chuyển MBR → GPT (0 mất dữ liệu)",
                        p.orange,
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
            crate::ui::theme::strong(
                ui,
                "Đổi / Gán / Gỡ Ký Tự Ổ Đĩa (Mount phân vùng EFI S: / Recovery trong WinPE)",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                crate::ui::theme::lbl(ui, "Volume #:");
                ui.add(egui::DragValue::new(&mut self.partition_pro.vol_letter_num).range(0..=64));
                crate::ui::theme::lbl(ui, "Ký tự (A-Z):");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.partition_pro.vol_new_letter),
                );
                if !self.partition_pro.is_busy() {
                    let ok = self.partition_pro.confirm_destructive;
                    if small_btn(ui, ok, "Gán ký tự ổ") {
                        self.partition_pro.change_volume_letter_async(true);
                    }
                    if small_btn(ui, ok, "Gỡ ký tự ổ") {
                        self.partition_pro.change_volume_letter_async(false);
                    }
                    if small_btn(ui, ok, "Ẩn Volume") {
                        self.partition_pro.set_volume_hidden_async(true);
                    }
                    if small_btn(ui, ok, "Hiện Volume") {
                        self.partition_pro.set_volume_hidden_async(false);
                    }
                    if small_btn(ui, ok, "FAT32 → NTFS (0 mất DL)") {
                        self.partition_pro.convert_fat32_to_ntfs_async();
                    }
                    if small_btn(ui, ok, "Mở rộng Volume (Extend)") {
                        self.partition_pro.extend_volume_async();
                    }
                    crate::ui::theme::lbl(ui, "Shrink (MB):");
                    ui.add(
                        egui::DragValue::new(&mut self.partition_pro.shrink_desired_mb)
                            .range(100..=10_000_000)
                            .speed(512.0),
                    );
                    if crate::ui::theme::btn(ui, "Đo Shrink Max") {
                        self.partition_pro.shrink_volume_async(true);
                    }
                    if small_btn(ui, ok, "Thu nhỏ Volume (Shrink)") {
                        self.partition_pro.shrink_volume_async(false);
                    }
                    if small_btn(ui, ok, "Đặt Active (MBR)") {
                        self.partition_pro.set_selected_partition_active_async();
                    }
                    if crate::ui::theme::btn(ui, "Xem Volume #") {
                        self.partition_pro.list_volumes_async();
                    }
                    if crate::ui::theme::btn(ui, "Đổi nhãn ổ") {
                        self.partition_pro.set_volume_label_async();
                    }
                    if crate::ui::theme::btn(ui, "Kiểm tra 4K SSD") {
                        self.partition_pro.audit_selected_disk_4k();
                    }
                }
            });
            if !self.partition_pro.is_busy() {
                ui.add_space(6.0);
                let ok = self.partition_pro.confirm_destructive;
                crate::ui::theme::show_danger_zone(
                    ui,
                    self.dark_mode,
                    self.lang.tr(
                        "Thao tác xóa dữ liệu phân vùng / khởi tạo lại bảng GPT·MBR",
                        "Destructive ops: Format / Delete Partition / Re-init GPT·MBR",
                    ),
                    &mut |ui| {
                        crate::ui::theme::hwrap(ui, &mut |ui| {
                            if small_btn(ui, ok, "Định dạng nhanh (Format)") {
                                self.pending_danger =
                                    Some(crate::PendingDangerAction::FormatVolume);
                            }
                            if small_btn(ui, ok, "Khởi tạo GPT") {
                                self.partition_pro.clean_convert_selected_disk_async(true);
                            }
                            if small_btn(ui, ok, "Khởi tạo MBR") {
                                self.partition_pro.clean_convert_selected_disk_async(false);
                            }
                            if apple_button_enabled(ui, ok, "Xóa phân vùng chọn", p.red).clicked()
                            {
                                self.pending_danger =
                                    Some(crate::PendingDangerAction::DeletePartition);
                            }
                        });
                    },
                );
            }
        });

        ui.add_space(8.0);
        // 4) Smart Block-Aware Partition Backup (Partclone + zstd + SHA-256 on Rescue OS)
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                4,
                p.purple,
                "Sao Lưu Phân Vùng Nén Thông Minh (Partclone + zstd + SHA-256 · Chỉ Chép Block Có Dữ Liệu)",
            );
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "Thiết bị:",
                    &mut self.partition_pro.partclone_src_dev,
                    130.0,
                );
                labeled_input(ui, "FS:", &mut self.partition_pro.partclone_fs, 62.0);
                labeled_input(
                    ui,
                    "Tệp đích:",
                    &mut self.partition_pro.partclone_out_file,
                    210.0,
                );
                if !self.partition_pro.is_busy()
                    && apple_button(ui, "Sao lưu bảng GPT/MBR (17 KB)", p.green).clicked()
                {
                    let d_num = self
                        .partition_pro
                        .disks()
                        .get(self.partition_pro.selected_disk_idx)
                        .map(|d| d.number)
                        .unwrap_or(0);
                    self.partition_pro.start_backup_partition_table_async(d_num);
                }
                if !self.partition_pro.is_busy()
                    && apple_button(ui, "Sao lưu Partclone + zstd", p.blue).clicked()
                {
                    self.partition_pro.start_smart_partclone_backup_async();
                }
                if ui
                    .button("GParted (Move-Left / Merge)")
                    .on_hover_text("Mở GParted trên Linux (nếu đã cài) để di chuyển phân vùng sang trái hoặc gộp không liền kề.")
                    .clicked()
                {
                    #[cfg(target_os = "linux")]
                    {
                        if std::process::Command::new("gparted").spawn().is_err() {
                            self.partition_pro.set_status_msg(
                                "Chưa cài GParted trên máy Linux này (dùng 'sudo apt install gparted' hoặc công cụ parted có sẵn).",
                            );
                        }
                    }
                    #[cfg(not(target_os = "linux"))]
                    self.partition_pro.set_status_msg(
                        "Move phân vùng sang trái / gộp không liền kề cần chạy GParted trên Linux (sudo apt install gparted).",
                    );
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
