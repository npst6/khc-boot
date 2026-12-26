use crate::modules::disk_forensics::BlockGrade;
use crate::ui::theme::{apple_card, apple_page_header, copyable_log, palette, status_pill};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    pub fn ui_forensics(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        let surf = self.forensics.surface_snapshot();
        let pill = if self.forensics.is_busy() {
            Some(("ĐANG QUÉT", p.orange))
        } else if surf.bad > 0 {
            Some(("PHÁT HIỆN BAD BLOCK", p.red))
        } else if surf.blocks_scanned > 0 {
            Some(("BỀ MẶT ỔN ĐỊNH", p.green))
        } else {
            Some(("READ-ONLY AN TOÀN", p.blue))
        };

        apple_page_header(
            ui,
            "⛨",
            p.purple,
            "Cứu Dữ Liệu Tầng Sâu · Bad Sector · Sao Ảnh SHA-256",
            "Quét bề mặt ổ đĩa theo độ trễ block, khôi phục tệp đã xóa/ổ RAW (Carving) & tạo ảnh .img có SHA-256.",
            pill,
        );

        // Live progress & status bar
        if self.forensics.is_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add(
                    egui::ProgressBar::new((self.forensics.progress_pct() / 100.0).clamp(0.0, 1.0))
                        .desired_width(320.0)
                        .show_percentage(),
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Dừng ngay").color(egui::Color32::WHITE),
                        )
                        .fill(p.red),
                    )
                    .clicked()
                {
                    self.forensics.cancel();
                }
            });
        }
        ui.label(egui::RichText::new(self.forensics.status()).color(p.blue));
        ui.add_space(8.0);

        // 1) Surface Bad-Block Scanner + Live Heatmap
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong(
                "1. Quét Bề Mặt Ổ Đĩa & Bản Đồ Bad Sector (Chỉ đọc · An toàn cho HDD/SSD yếu)",
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ / Tệp ảnh:");
                ui.add_sized(
                    [210.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.scan_source),
                );
                let presets: &[&str] = if cfg!(target_os = "windows") {
                    &[
                        "\\\\.\\PhysicalDrive0",
                        "\\\\.\\PhysicalDrive1",
                        "\\\\.\\C:",
                    ]
                } else if cfg!(target_os = "macos") {
                    &["/dev/rdisk0", "/dev/rdisk1"]
                } else {
                    &["/dev/sda", "/dev/nvme0n1"]
                };
                for pre in presets {
                    if ui.small_button(*pre).clicked() {
                        self.forensics.scan_source = (*pre).to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Giới hạn quét (MB):");
                ui.add(
                    egui::DragValue::new(&mut self.forensics.scan_limit_mb)
                        .range(8..=16_384)
                        .speed(32)
                        .suffix(" MB"),
                );
                if !self.forensics.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Bắt đầu Quét Bề Mặt")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                {
                    self.forensics.start_surface_scan();
                }
                if surf.blocks_scanned > 0 {
                    ui.label(format!(
                        "Đã quét: {}/{} MB · Tốc độ: {:.0} MB/s",
                        surf.blocks_scanned, surf.total_blocks, surf.speed_mb_s
                    ));
                }
            });

            // Clinical Latency Legend Pills
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                status_pill(ui, &format!("<5ms: {}", surf.fast), p.green);
                status_pill(ui, &format!("<20ms: {}", surf.good), p.teal);
                status_pill(ui, &format!("<50ms: {}", surf.normal), p.blue);
                status_pill(ui, &format!("<200ms: {}", surf.slow), p.yellow);
                status_pill(ui, &format!("<500ms: {}", surf.degraded), p.orange);
                status_pill(ui, &format!("BAD: {}", surf.bad), p.red);
            });

            // Live Rounded Block Heatmap Grid
            if !surf.blocks.is_empty() {
                ui.add_space(6.0);
                let map_w = ui.available_width().clamp(320.0, 820.0);
                let cell = 10.0_f32;
                let gap = 2.0_f32;
                let cols = ((map_w - 12.0) / (cell + gap)).floor().max(1.0) as usize;
                let rows = surf.blocks.len().div_ceil(cols).clamp(1, 20);
                let map_h = (rows as f32) * (cell + gap) + 12.0;
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(map_w, map_h), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 10.0, p.canvas_bg);
                painter.rect_stroke(rect, 10.0, p.card_stroke);
                for (i, grade) in surf.blocks.iter().take(cols * 20).enumerate() {
                    let r = i / cols;
                    let c = i % cols;
                    let x = rect.left() + 6.0 + (c as f32) * (cell + gap);
                    let y = rect.top() + 6.0 + (r as f32) * (cell + gap);
                    let col = match grade {
                        BlockGrade::Fast => p.green,
                        BlockGrade::Good => p.teal,
                        BlockGrade::Normal => p.blue,
                        BlockGrade::Slow => p.yellow,
                        BlockGrade::Degraded => p.orange,
                        BlockGrade::Bad => p.red,
                    };
                    painter.rect_filled(
                        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(cell, cell)),
                        2.5,
                        col,
                    );
                }
            }
        });

        ui.add_space(10.0);

        // 2) Deleted File Carver (Raw Signature Recovery)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("2. Khôi Phục Tệp Đã Xóa / Format Nhầm / Ổ RAW (Carving: JPG · PNG · PDF · ZIP/Office · GIF · MP4)");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Nguồn ổ/ảnh:");
                ui.add_sized(
                    [190.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.carve_source),
                );
                ui.label("Lưu về:");
                ui.add_sized(
                    [200.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.carve_dest),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Quét tối đa:");
                ui.add(
                    egui::DragValue::new(&mut self.forensics.carve_limit_mb)
                        .range(4..=16_384)
                        .speed(32)
                        .suffix(" MB"),
                );
                ui.label("Số tệp tối đa:");
                ui.add(egui::DragValue::new(&mut self.forensics.carve_max_files).range(1..=5000));
                if !self.forensics.is_busy() {
                    if ui.button("Quét thử chữ ký").clicked() {
                        self.forensics.start_file_carving(false);
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Quét & Khôi phục tệp")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.green),
                        )
                        .clicked()
                    {
                        self.forensics.start_file_carving(true);
                    }
                }
            });
            let carved = self.forensics.carved_files();
            if !carved.is_empty() {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("khc_carved_scroll")
                    .max_height(130.0)
                    .show(ui, |ui| {
                        for (idx, cf) in carved.iter().take(80).enumerate() {
                            let saved_txt = cf
                                .saved_path
                                .as_ref()
                                .map(|sp| format!(" -> {}", sp.display()))
                                .unwrap_or_default();
                            ui.monospace(format!(
                                "#{:03} [{}] offset=0x{:X} · {:.1} KB{saved_txt}",
                                idx + 1,
                                cf.kind.to_uppercase(),
                                cf.offset,
                                (cf.size_bytes as f64) / 1024.0
                            ));
                        }
                    });
            }
        });

        ui.add_space(10.0);

        // 3) Verified Raw / Compressed Disk Imaging (.img / .khcimg + SHA-256)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("3. Sao Ảnh & Khôi Phục Ổ Đĩa (.img Nguyên Khối / .khcimg Nén Bỏ Vùng Trống + SHA-256)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Nguồn:");
                ui.add_sized(
                    [170.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.img_source),
                );
                ui.label("Tệp ảnh:");
                ui.add_sized(
                    [210.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.img_dest),
                );
                ui.add(
                    egui::DragValue::new(&mut self.forensics.img_limit_mb)
                        .range(1..=65_536)
                        .speed(64)
                        .suffix(" MB"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Đích khôi phục (.khcimg):");
                ui.add_sized(
                    [200.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.img_restore_dest),
                );
                ui.label("Ảnh gốc Incremental (tùy chọn):");
                ui.add_sized(
                    [180.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.img_base_raw),
                );
                ui.checkbox(
                    &mut self.forensics.confirm_img_write,
                    "Xác nhận ghi ảnh / khôi phục",
                );
            });
            ui.horizontal_wrapped(|ui| {
                if !self.forensics.is_busy() {
                    if ui
                        .add_enabled(
                            self.forensics.confirm_img_write,
                            egui::Button::new(
                                egui::RichText::new("Sao Ảnh Nén .khcimg")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.purple),
                        )
                        .clicked()
                    {
                        self.forensics.start_compressed_imaging();
                    }
                    if ui
                        .add_enabled(
                            self.forensics.confirm_img_write,
                            egui::Button::new("Sao Ảnh Thô .img"),
                        )
                        .clicked()
                    {
                        self.forensics.start_verified_imaging();
                    }
                    if ui.button("Kiểm Tra SHA-256 .khcimg").clicked() {
                        self.forensics.start_restore_khc_image(true);
                    }
                    if ui
                        .add_enabled(
                            self.forensics.confirm_img_write,
                            egui::Button::new(
                                egui::RichText::new("Khôi Phục .khcimg")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                    {
                        self.forensics.start_restore_khc_image(false);
                    }
                }
            });
            let sha = self.forensics.image_sha256();
            if !sha.is_empty() {
                copyable_log(ui, "img_sha_log", &format!("SHA-256: {sha}"));
            }
        });

        ui.add_space(8.0);
        // 4) Read-Only NTFS $MFT Undelete (preserves original filename, 0 limit)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("4. Khôi Phục Tệp Đã Xóa Giữ Nguyên Tên Gốc (NTFS $MFT Read-Only · Không Giới Hạn Số Tệp)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Phân vùng NTFS:");
                ui.add_sized(
                    [110.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.mft_volume),
                );
                ui.label("Lưu ra:");
                ui.add_sized(
                    [190.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.mft_dest),
                );
                ui.label("Lọc đuôi/tên:");
                ui.add_sized(
                    [140.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.mft_filter)
                        .hint_text("vd: .docx,.pdf,.jpg"),
                );
                ui.add(
                    egui::DragValue::new(&mut self.forensics.mft_max_records)
                        .range(1_000..=500_000)
                        .speed(1_000)
                        .suffix(" MFT"),
                );
                if !self.forensics.is_busy() {
                    if ui.button("Quét thử $MFT").clicked() {
                        self.forensics.start_ntfs_mft_scan(true);
                    }
                    if ui.button("Xuất CSV $MFT").clicked() {
                        self.forensics.export_mft_csv_report();
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Quét & Cứu File")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.green),
                        )
                        .clicked()
                    {
                        self.forensics.start_ntfs_mft_undelete();
                    }
                }
            });
            let mft_list = self.forensics.mft_snapshot();
            if !mft_list.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Đã khôi phục {} tệp từ $MFT (hiển thị 15 tệp đầu):",
                        mft_list.len()
                    ))
                    .small()
                    .color(p.green),
                );
                for (idx, e) in mft_list.iter().take(15).enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "• #{} {} ({:.1} KB)",
                                e.record_id,
                                e.name,
                                e.size_bytes as f64 / 1024.0
                            ))
                            .small(),
                        );
                        if ui.small_button("Xem trước").clicked() {
                            self.forensics.preview_mft_entry(idx);
                        }
                    });
                }
            }
        });

        ui.add_space(8.0);
        // 5) Read-Only FAT32 / exFAT Undelete (USB / SD Card / External Drives)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("5. Khôi Phục Tệp Đã Xóa Trên USB / Thẻ Nhớ (FAT32 & exFAT Read-Only)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ FAT32/exFAT:");
                ui.add_sized(
                    [130.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.fat_volume),
                );
                ui.label("Lưu ra:");
                ui.add_sized(
                    [200.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.fat_dest),
                );
                ui.add(
                    egui::DragValue::new(&mut self.forensics.fat_limit_mb)
                        .range(1..=512)
                        .speed(8)
                        .suffix(" MB"),
                );
                if !self.forensics.is_busy() {
                    if ui.button("Quét thử FAT/exFAT").clicked() {
                        self.forensics.start_fat_exfat_undelete(false);
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Cứu tệp FAT32/exFAT")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.teal),
                        )
                        .clicked()
                    {
                        self.forensics.start_fat_exfat_undelete(true);
                    }
                }
            });
            let fat_list = self.forensics.fat_snapshot();
            if !fat_list.is_empty() {
                ui.add_space(4.0);
                for e in fat_list.iter().take(15) {
                    ui.monospace(format!(
                        "• [{}] {} ({:.1} KB · cluster #{})",
                        e.fs_kind,
                        e.name,
                        e.size_bytes as f64 / 1024.0,
                        e.first_cluster
                    ));
                }
            }
        });

        ui.add_space(8.0);
        // 6) Lost Partition Recovery Scanner (GPT / NTFS / FAT32 / exFAT / ext4)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong(
                "6. Tìm Phân Vùng Bị Xóa / Hỏng Bảng Phân Vùng (GPT · NTFS · FAT32 · exFAT · ext4)",
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ đĩa / Tệp ảnh:");
                ui.add_sized(
                    [200.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.part_scan_source),
                );
                ui.add(
                    egui::DragValue::new(&mut self.forensics.part_scan_limit_mb)
                        .range(1..=512)
                        .speed(8)
                        .suffix(" MB"),
                );
                if !self.forensics.is_busy() {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Quét tìm phân vùng mất")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                    {
                        self.forensics.start_lost_partition_scan();
                    }
                    if ui.button("Kiểm tra GPT (CRC32)").clicked() {
                        self.forensics.start_gpt_inspect();
                    }
                    if ui.button("Mô phỏng cứu GPT").clicked() {
                        self.forensics.start_gpt_recover(true);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.forensics.confirm_gpt_write,
                    "Xác nhận ghi khôi phục GPT chính (LBA 1) / MBR (LBA 0)",
                );
                if !self.forensics.is_busy() {
                    if ui
                        .add_enabled(
                            self.forensics.confirm_gpt_write,
                            egui::Button::new(
                                egui::RichText::new("Khôi phục GPT chính")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.red),
                        )
                        .clicked()
                    {
                        self.forensics.start_gpt_recover(false);
                    }
                    if ui.button("Soi Linux ext4").clicked() {
                        self.forensics.start_ext4_inspect();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Tệp sao lưu MBR:");
                ui.add_sized(
                    [230.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.mbr_backup_path),
                );
                if !self.forensics.is_busy() {
                    if ui.button("Sao lưu MBR").clicked() {
                        self.forensics.start_mbr_backup();
                    }
                    if ui.button("Mô phỏng cứu MBR").clicked() {
                        self.forensics.start_mbr_restore(true);
                    }
                    if ui
                        .add_enabled(
                            self.forensics.confirm_gpt_write,
                            egui::Button::new(
                                egui::RichText::new("Khôi phục MBR").color(egui::Color32::WHITE),
                            )
                            .fill(p.red),
                        )
                        .clicked()
                    {
                        self.forensics.start_mbr_restore(false);
                    }
                }
            });
            let parts = self.forensics.found_partitions_snapshot();
            if !parts.is_empty() {
                ui.add_space(4.0);
                for fp in parts.iter().take(20) {
                    ui.monospace(format!(
                        "• [{}] LBA {} · {:.1} GB — {}",
                        fp.fs_kind, fp.lba_start, fp.size_gb, fp.note
                    ));
                }
            }
        });

        ui.add_space(8.0);
        // 7) Read-Only Raw Sector Hex & Boot Signature Inspector
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("7. Soi Hex Sector & Chữ Ký Boot (LBA 0 MBR · LBA 1 GPT · NTFS/FAT32/exFAT VBR · Chỉ Đọc)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ / Tệp ảnh:");
                ui.add_sized(
                    [200.0, 24.0],
                    egui::TextEdit::singleline(&mut self.forensics.hex_source),
                );
                ui.label("LBA:");
                ui.add(egui::DragValue::new(&mut self.forensics.hex_lba).speed(1));
                ui.label("Số sector:");
                ui.add(egui::DragValue::new(&mut self.forensics.hex_sectors).range(1..=4));
                if !self.forensics.is_busy() {
                    if ui.small_button("MBR (0)").clicked() {
                        self.forensics.hex_lba = 0;
                        self.forensics.start_hex_inspect();
                    }
                    if ui.small_button("GPT (1)").clicked() {
                        self.forensics.hex_lba = 1;
                        self.forensics.start_hex_inspect();
                    }
                    if ui.small_button("Nhận diện ảnh").clicked() {
                        self.forensics.start_identify_image();
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Đọc Hex Sector").color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                    {
                        self.forensics.start_hex_inspect();
                    }
                }
            });
            let hex = self.forensics.hex_dump_snapshot();
            if !hex.is_empty() {
                ui.add_space(4.0);
                copyable_log(ui, "khc_hex_sector_dump", &hex);
            }
        });
    }

    pub fn ui_offline_win(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        let pill = if self.offline_win.is_busy() {
            Some(("ĐANG XỬ LÝ", p.orange))
        } else {
            Some(("100% HỢP PHÁP · SẠCH AV", p.green))
        };

        apple_page_header(
            ui,
            "⚙",
            p.teal,
            "Windows Offline · BitLocker · BCD · WIM Backup · Driver",
            "Mở khóa BitLocker bằng Recovery Key, sao lưu/khôi phục BCD & ảnh hệ thống .WIM, trích xuất kho Driver chính chủ.",
            pill,
        );

        // 1) BitLocker / FileVault / LUKS Inspector & 48-Digit Unlocker
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("1. Kiểm tra Mã hóa Ổ đĩa (BitLocker / FileVault / LUKS) & Mở khóa Recovery Key 48 số");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !self.offline_win.is_busy()
                    && ui.button("Kiểm tra trạng thái BitLocker").clicked()
                {
                    self.offline_win.check_bitlocker_status_async();
                }
                ui.label("Ổ khóa:");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.bitlocker_drive),
                );
                ui.label("Recovery Key (48 số):");
                ui.add_sized(
                    [260.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.recovery_key).password(true),
                );
                if !self.offline_win.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Mở khóa BitLocker")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                {
                    self.offline_win.unlock_bitlocker_async();
                }
                if !self.offline_win.is_busy()
                    && ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Tắt hẳn BitLocker (-off)"),
                        )
                        .clicked()
                {
                    self.offline_win.turn_off_bitlocker_async();
                }
            });
        });

        ui.add_space(8.0);

        // 2) BCD Boot Manager, BootRepair & UEFI Firmware Setup (BootICE / EasyUEFI replacement)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("2. Sửa Boot Windows 1 Chạm & Quản Lý UEFI/BCD (Thay BootICE · EasyUEFI)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !self.offline_win.is_busy()
                    && ui.button("Xem danh sách Boot (BCD/UEFI)").clicked()
                {
                    self.offline_win.list_bcd_entries_async();
                }
                ui.label("Tệp sao lưu BCD:");
                ui.add_sized(
                    [180.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.bcd_backup_path),
                );
                if !self.offline_win.is_busy() {
                    if ui.button("Sao lưu BCD").clicked() {
                        self.offline_win.backup_bcd_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Khôi phục BCD"),
                        )
                        .clicked()
                    {
                        self.offline_win.restore_bcd_async();
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ Windows:");
                ui.add_sized(
                    [34.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.boot_repair_win_drive),
                );
                ui.label("Ổ EFI/Boot (trống=tự động):");
                ui.add_sized(
                    [34.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.boot_repair_efi_drive),
                );
                for m in ["ALL", "UEFI", "BIOS"] {
                    ui.radio_value(&mut self.offline_win.boot_repair_mode, m.to_string(), m);
                }
                if !self.offline_win.is_busy() {
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Sửa Boot Windows (1 chạm)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                    {
                        self.offline_win.repair_windows_boot_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Sửa Boot Pro (+ Bơm Driver VMD/NVMe)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.green),
                        )
                        .clicked()
                    {
                        self.offline_win.repair_boot_pro_with_drivers_async();
                    }
                    ui.label("BootNext:");
                    ui.add_sized(
                        [52.0, 24.0],
                        egui::TextEdit::singleline(&mut self.offline_win.uefi_bootnext_hex),
                    );
                    if ui.button("Đặt BootNext").clicked() {
                        self.offline_win.set_uefi_bootnext_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Vào BIOS/UEFI ngay"),
                        )
                        .clicked()
                    {
                        self.offline_win.reboot_to_firmware_async();
                    }
                    if ui.button("Quét Mục UEFI Firmware").clicked() {
                        self.offline_win.refresh_uefi_entries_async();
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong("HDD Boot (Chạy WinPE không cần USB):");
                ui.label("Ổ:");
                ui.add_sized(
                    [30.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.hdd_boot_drive),
                );
                ui.label("WIM:");
                ui.add_sized(
                    [150.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.hdd_boot_wim),
                );
                ui.label("SDI:");
                ui.add_sized(
                    [140.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.hdd_boot_sdi),
                );
                if !self.offline_win.is_busy() {
                    if ui.button("Mô phỏng HDD Boot").clicked() {
                        self.offline_win.install_hdd_boot_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Cài HDD Boot"),
                        )
                        .clicked()
                    {
                        self.offline_win.install_hdd_boot_async(false);
                    }
                }
            });
            let uefi_list = self.offline_win.uefi_entries_snapshot();
            if !uefi_list.is_empty() {
                ui.add_space(6.0);
                for entry in uefi_list.iter().take(12) {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!("{} · {}", entry.id, entry.description));
                        if !entry.path.is_empty() {
                            ui.label(egui::RichText::new(&entry.path).small().weak());
                        }
                        if !self.offline_win.is_busy() {
                            if ui
                                .add_enabled(
                                    self.offline_win.confirm_dangerous_op,
                                    egui::Button::new("Boot kế tiếp"),
                                )
                                .clicked()
                            {
                                self.offline_win
                                    .set_uefi_entry_target_async(&entry.id, true);
                            }
                            if ui
                                .add_enabled(
                                    self.offline_win.confirm_dangerous_op,
                                    egui::Button::new("Đặt mặc định"),
                                )
                                .clicked()
                            {
                                self.offline_win
                                    .set_uefi_entry_target_async(&entry.id, false);
                            }
                        }
                    });
                }
            }
        });

        ui.add_space(8.0);

        // 3) WinDeploy (.WIM/.ESD Installer) & DISM System Partition Backup (WinNTSetup / DISM++ replacement)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("3. Cài Windows Trực Tiếp (.WIM/.ESD) & Sao Lưu Hệ Thống (Thay WinNTSetup · DISM++)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ nguồn:");
                ui.add_sized(
                    [34.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.wim_capture_drive),
                );
                ui.label("Tệp .WIM/.ESD:");
                ui.add_sized(
                    [230.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.wim_file_path),
                );
                if !self.offline_win.is_busy() && ui.button("Đọc bản Win (Index)").clicked() {
                    self.offline_win.inspect_wim_editions_async();
                }
                if !self.offline_win.is_busy() && ui.button("Đọc OEM BIOS & Chọn bản Win").clicked() {
                    self.offline_win.detect_oem_edition_async();
                }
                ui.label("Ổ cài/bung:");
                ui.add_sized(
                    [34.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.wim_apply_drive),
                );
            });
            let editions = self.offline_win.wim_editions();
            if !editions.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Chọn bản Windows:");
                    for ed in editions {
                        ui.radio_value(
                            &mut self.offline_win.wim_selected_index,
                            ed.index,
                            format!("[{}] {}", ed.index, ed.name),
                        );
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.offline_win.wim_bypass_win11,
                    "Bypass TPM 2.0 / RAM / Secure Boot + Bỏ qua TK Microsoft (Win11)",
                );
                ui.checkbox(
                    &mut self.offline_win.wim_inject_drivers,
                    "Tự bơm thư mục Driver (mục 4) vào Windows mới",
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.offline_win.confirm_dangerous_op,
                    "Xác nhận cho phép Cài Win / Sửa Boot / Khôi phục BCD / Xóa pass SAM",
                );
                if !self.offline_win.is_busy() {
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Cài Windows (.WIM/.ESD) + Boot")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                    {
                        self.offline_win.deploy_windows_wim_async();
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Sao lưu phân vùng -> .WIM")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.green),
                        )
                        .clicked()
                    {
                        self.offline_win.capture_wim_backup_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Bung .WIM (Index 1)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.red),
                        )
                        .clicked()
                    {
                        self.offline_win.apply_wim_restore_async();
                    }
                }
            });
        });

        ui.add_space(8.0);

        // 4) Driver Harvester + Local Account Audit
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("4. Trích Xuất Toàn Bộ Driver Chính Chủ Ra USB & Kiểm Tra Tài Khoản Cục Bộ");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Thư mục xuất Driver:");
                ui.add_sized(
                    [210.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.driver_export_dir),
                );
                ui.label("Ổ Win offline:");
                ui.add_sized(
                    [36.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.offline_win_drive),
                );
                if !self.offline_win.is_busy() {
                    if ui.button("Xuất Driver máy đang chạy").clicked() {
                        self.offline_win.export_drivers_async(false);
                    }
                    if ui.button("Xuất Driver Windows Offline").clicked() {
                        self.offline_win.export_drivers_async(true);
                    }
                    if ui.button("Xem tài khoản cục bộ").clicked() {
                        self.offline_win.list_local_accounts_async();
                    }
                }
            });
        });

        ui.add_space(8.0);

        // 5) 1-Click Rescue OS GUI Wrappers (chntpw, dislocker, ddrescue — zero CLI typing!)
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("5. Cứu Hộ 1 Chạm Trong KHC Boot Live OS (Không Cần Gõ Lệnh: Auto-Mount · Phá Pass Win · BitLocker Linux · ddrescue)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !self.offline_win.is_busy() {
                    if ui.button("Quét phân vùng /dev/...").clicked() {
                        self.offline_win.refresh_linux_partitions();
                    }
                    if ui.button("Tự dò & Mount ổ Windows → /mnt/win").clicked() {
                        self.offline_win.auto_mount_windows_ntfs_async();
                    }
                }
            });
            if !self.offline_win.detected_linux_parts.is_empty() {
                let parts = self.offline_win.detected_linux_parts.clone();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Chọn nhanh:");
                    for line in parts.iter().take(12) {
                        if let Some(dev) = line.split_whitespace().next() {
                            if ui.small_button(line).clicked() {
                                self.offline_win.linux_bl_dev = dev.to_string();
                                self.offline_win.ddrescue_src = dev.to_string();
                            }
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Mount Win:");
                ui.add_sized([110.0, 24.0], egui::TextEdit::singleline(&mut self.offline_win.linux_win_mount));
                ui.label("Tài khoản:");
                ui.add_sized([120.0, 24.0], egui::TextEdit::singleline(&mut self.offline_win.sam_username));
                if !self.offline_win.is_busy()
                    && ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Xóa Pass & Mở Khóa SAM (chntpw)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                {
                    self.offline_win.start_chntpw_unlock_async();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ BitLocker (/dev/...):");
                ui.add_sized([130.0, 24.0], egui::TextEdit::singleline(&mut self.offline_win.linux_bl_dev));
                if !self.offline_win.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Mở & Mount BitLocker (dislocker)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                {
                    self.offline_win.start_dislocker_mount_async();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("ddrescue Nguồn:");
                ui.add_sized([120.0, 24.0], egui::TextEdit::singleline(&mut self.offline_win.ddrescue_src));
                ui.label("Đích (.img):");
                ui.add_sized([190.0, 24.0], egui::TextEdit::singleline(&mut self.offline_win.ddrescue_dst));
                if !self.offline_win.is_busy()
                    && ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Cứu Bad Sector (ddrescue)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.purple),
                        )
                        .clicked()
                {
                    self.offline_win.start_ddrescue_clone_async();
                }
            });
        });

        ui.add_space(8.0);
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("4b. Sửa Registry Offline · Tắt Driver/Service gây BSOD (Không vào được Windows)");
            ui.label(
                egui::RichText::new(
                    "Nạp tệp Windows\\System32\\config\\SYSTEM của ổ Windows bị lỗi để liệt kê & tắt nhanh driver/service gây màn hình xanh (Start=4).",
                )
                .size(12.0)
                .weak(),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label("Ổ Windows:");
                ui.add_sized([40.0, 24.0], egui::TextEdit::singleline(&mut self.offline_win.offline_win_drive));
                ui.label("Tên Service/Driver:");
                ui.add_sized(
                    [150.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.offline_reg_service)
                        .hint_text("vd: nvlddmkm"),
                );
                if !self.offline_win.is_busy() {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Tự chẩn đoán lỗi Win")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                    {
                        self.offline_win.auto_diagnose_windows_async();
                    }
                    if ui.button("Liệt kê Boot Drivers").clicked() {
                        self.offline_win.list_offline_boot_drivers_async();
                    }
                    if ui.button("Xem Startup Offline").clicked() {
                        self.offline_win.list_offline_startup_async();
                    }
                    if ui.button("Kiểm tra RegBack").clicked() {
                        self.offline_win.inspect_regback_async();
                    }
                    if ui.button("Mô phỏng cứu RegBack").clicked() {
                        self.offline_win.restore_regback_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Khôi phục RegBack"),
                        )
                        .clicked()
                    {
                        self.offline_win.restore_regback_async(false);
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Tắt Service/Driver (Start=4)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.red),
                        )
                        .clicked()
                    {
                        self.offline_win.disable_offline_service_async();
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Xóa Startup Offline:");
                ui.add_sized(
                    [140.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.offline_startup_name)
                        .hint_text("Tên mục Run"),
                );
                if !self.offline_win.is_busy()
                    && ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Xóa mục Startup"),
                        )
                        .clicked()
                {
                    self.offline_win.delete_offline_startup_async();
                }
                ui.label("Tài khoản SAM (WinPE):");
                ui.add_sized(
                    [125.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.offline_sam_user),
                );
                if !self.offline_win.is_busy() {
                    if ui.button("Quét User SAM").clicked() {
                        self.offline_win.list_offline_sam_users_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Mở khóa User SAM")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                    {
                        self.offline_win.unlock_offline_sam_user_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Xóa Pass SAM (WinPE)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.red),
                        )
                        .clicked()
                    {
                        self.offline_win.blank_offline_sam_password_async();
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Gắn ảnh ảo (.vhd/.vhdx/.iso):");
                ui.add_sized(
                    [260.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.virtual_image_path)
                        .hint_text("vd: D:\\Backup\\WindowsImage.vhdx"),
                );
                if !self.offline_win.is_busy() {
                    if ui.button("Gắn (Mount)").clicked() {
                        self.offline_win.mount_virtual_image_async(false);
                    }
                    if ui.button("Gỡ (Unmount)").clicked() {
                        self.offline_win.mount_virtual_image_async(true);
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Gói Update lỗi (KB):");
                ui.add_sized(
                    [220.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.offline_update_pkg)
                        .hint_text("Package_for_RollupFix~..."),
                );
                if !self.offline_win.is_busy() {
                    if ui.button("Xem gói Update").clicked() {
                        self.offline_win.list_offline_updates_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Gỡ gói Update"),
                        )
                        .clicked()
                    {
                        self.offline_win.remove_offline_update_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("SFC + DISM Offline"),
                        )
                        .clicked()
                    {
                        self.offline_win.run_offline_sfc_dism_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Sửa NTFS (chkdsk)"),
                        )
                        .clicked()
                    {
                        self.offline_win.run_offline_chkdsk_async();
                    }
                }
            });
        });

        ui.add_space(8.0);
        if self.offline_win.is_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.strong("Đang thực thi tác vụ hệ thống...");
            });
        }
        copyable_log(ui, "offline_win_log", &self.offline_win.output());
    }
}
