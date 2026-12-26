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
                    if ui
                        .add_enabled(
                            self.forensics.confirm_img_write,
                            egui::Button::new(
                                egui::RichText::new("Cứu Ổ Chết Cơ (2-Pass + Mapfile)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                    {
                        self.forensics.start_bad_disk_multipass_rescue();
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
            ui.separator();
            ui.strong("★ Duyệt & Trích Xuất File Lẻ Trong Ảnh .khcimg (Không cần bung cả ổ đĩa · 0 Driver)");
            ui.horizontal_wrapped(|ui| {
                ui.label("Lọc tên/đuôi:");
                ui.add_sized(
                    [150.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.khc_browse_filter)
                        .hint_text("vd: .docx, .pdf, hopdong"),
                );
                ui.label("Thư mục trích xuất:");
                ui.add_sized(
                    [200.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.khc_extract_dest),
                );
                if !self.forensics.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Duyệt File trong .khcimg")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.teal),
                        )
                        .clicked()
                {
                    self.forensics.start_browse_khc_image();
                }
            });
            let khc_files = self.forensics.khc_browse_snapshot();
            if !khc_files.is_empty() {
                ui.add_space(4.0);
                let mut extract_idx: Option<usize> = None;
                egui::ScrollArea::vertical()
                    .id_salt("khc_img_browse_scroll")
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for (idx, f) in khc_files.iter().take(60).enumerate() {
                            ui.horizontal(|ui| {
                                let state_tag = if f.is_deleted { "[ĐÃ XÓA]" } else { "[SỐNG]" };
                                ui.monospace(format!(
                                    "{state_tag} {} ({:.1} KB)",
                                    f.rel_path,
                                    (f.size_bytes as f64) / 1024.0
                                ));
                                if !self.forensics.is_busy() && ui.small_button("Trích xuất").clicked() {
                                    extract_idx = Some(idx);
                                }
                            });
                        }
                    });
                if let Some(i) = extract_idx {
                    self.forensics.start_extract_khc_file(i);
                }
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
                    if ui.small_button("Soi APFS/ReFS/RAID").clicked() {
                        self.forensics.start_advanced_fs_raid_inspect();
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

        ui.add_space(8.0);
        // 8) Pure-Rust Linux ext4 Reader (works directly in WinPE/Windows!) & RAID-0 Reassembler
        apple_card(self.dark_mode).show(ui, |ui| {
            ui.strong("8. Đọc & Cứu File Linux ext2/ext3/ext4 Ngay Trong WinPE + Ghép Ảo RAID-0 (0 Driver)");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Nguồn ext4:");
                ui.add_sized(
                    [180.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.ext4_source)
                        .hint_text("vd: \\\\.\\PhysicalDrive1 hoặc linux.img"),
                );
                ui.label("Offset (byte):");
                ui.add(egui::DragValue::new(&mut self.forensics.ext4_part_offset).speed(4096));
                ui.label("Lọc:");
                ui.add_sized(
                    [100.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.ext4_filter),
                );
                if !self.forensics.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Duyệt Linux ext4").color(egui::Color32::WHITE),
                            )
                            .fill(p.teal),
                        )
                        .clicked()
                {
                    self.forensics.start_browse_ext4();
                }
            });
            let ext4_list = self.forensics.ext4_files_snapshot();
            if !ext4_list.is_empty() {
                let mut ext_idx: Option<usize> = None;
                egui::ScrollArea::vertical()
                    .id_salt("khc_ext4_scroll")
                    .max_height(120.0)
                    .show(ui, |ui| {
                        for (idx, f) in ext4_list.iter().take(50).enumerate() {
                            ui.horizontal(|ui| {
                                ui.monospace(format!(
                                    "• [ext4 #{}] {} ({:.1} KB)",
                                    f.inode,
                                    f.path,
                                    (f.size_bytes as f64) / 1024.0
                                ));
                                if !self.forensics.is_busy() && ui.small_button("Trích xuất").clicked()
                                {
                                    ext_idx = Some(idx);
                                }
                            });
                        }
                    });
                if let Some(i) = ext_idx {
                    self.forensics.start_extract_ext4_file(i);
                }
            }
            ui.separator();
            ui.strong("★ Đọc & Cứu File macOS APFS / HFS+ Ngay Trong WinPE (0 Driver)");
            ui.horizontal_wrapped(|ui| {
                ui.label("Nguồn macOS:");
                ui.add_sized(
                    [180.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.apple_source)
                        .hint_text("vd: \\\\.\\PhysicalDrive1 hoặc mac.img"),
                );
                ui.label("Offset:");
                ui.add(egui::DragValue::new(&mut self.forensics.apple_part_offset).speed(4096));
                ui.label("Lọc:");
                ui.add_sized(
                    [95.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.apple_filter),
                );
                if !self.forensics.is_busy()
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Duyệt macOS APFS/HFS+")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                {
                    self.forensics.start_browse_apple_fs();
                }
            });
            let apple_list = self.forensics.apple_files_snapshot();
            if !apple_list.is_empty() {
                let mut app_idx: Option<usize> = None;
                egui::ScrollArea::vertical()
                    .id_salt("khc_apple_scroll")
                    .max_height(120.0)
                    .show(ui, |ui| {
                        for (idx, f) in apple_list.iter().take(50).enumerate() {
                            ui.horizontal(|ui| {
                                ui.monospace(format!(
                                    "• [{} #{}] {} ({:.1} KB)",
                                    f.fs_kind,
                                    f.id,
                                    f.path,
                                    (f.size_bytes as f64) / 1024.0
                                ));
                                if !self.forensics.is_busy() && ui.small_button("Trích xuất").clicked()
                                {
                                    app_idx = Some(idx);
                                }
                            });
                        }
                    });
                if let Some(i) = app_idx {
                    self.forensics.start_extract_apple_file(i);
                }
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong("Ghép ảo RAID-0 / RAID-5 (XOR Parity — để trống 1 đĩa nếu chết):");
                ui.add_sized(
                    [115.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.raid_disk0)
                        .hint_text("Đĩa/Ảnh 0"),
                );
                ui.add_sized(
                    [115.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.raid_disk1)
                        .hint_text("Đĩa/Ảnh 1"),
                );
                ui.add_sized(
                    [115.0, 22.0],
                    egui::TextEdit::singleline(&mut self.forensics.raid_disk2)
                        .hint_text("Đĩa 2 (RAID-5)"),
                );
                ui.label("Stripe:");
                ui.add(
                    egui::DragValue::new(&mut self.forensics.raid_stripe_kb)
                        .range(4..=1024)
                        .suffix(" KB"),
                );
                ui.add(
                    egui::DragValue::new(&mut self.forensics.raid_limit_mb)
                        .range(1..=4096)
                        .suffix(" MB"),
                );
                if !self.forensics.is_busy() {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Ghép RAID-0").color(egui::Color32::WHITE),
                            )
                            .fill(p.purple),
                        )
                        .clicked()
                    {
                        self.forensics.start_reassemble_raid0();
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Tái tạo RAID-5 (XOR)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                    {
                        self.forensics.start_reassemble_raid5();
                    }
                }
            });
        });
    }
}
