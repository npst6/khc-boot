use crate::modules::disk_forensics::BlockGrade;
use crate::ui::theme::{
    apple_button, apple_button_enabled, apple_page_header, apple_progress, apple_segmented_bar,
    apple_toggle, copyable_log, dir_input_browse, file_input_browse, labeled_input,
    labeled_input_hint, palette, show_card, small_btn, status_banner, status_pill, step_header,
};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    #[inline(never)]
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
            self.lang.tr(
                "Cứu Dữ Liệu Tầng Sâu · Bad Sector · Sao Ảnh SHA-256",
                "Deep Data Forensics · Bad Sectors · SHA-256 Imaging",
            ),
            self.lang.tr(
                "Quét bề mặt ổ đĩa theo độ trễ block, khôi phục tệp đã xóa/ổ RAW (Carving) & tạo ảnh .img có SHA-256.",
                "Block-latency surface scan, deleted/RAW file carving & verified SHA-256 .img disk imaging.",
            ),
            pill,
        );

        // Live progress & status bar
        if self.forensics.is_busy() {
            let pct = self.forensics.progress_pct();
            crate::ui::theme::hwrap(ui, &mut |ui| {
                ui.spinner();
                if apple_button(ui, "Dừng ngay", p.red).clicked() {
                    self.forensics.cancel();
                }
            });
            ui.add_space(4.0);
            apple_progress(ui, pct / 100.0, p.blue, Some(&format!("{pct:.0}%")));
        }
        status_banner(ui, &self.forensics.status(), p.blue);
        ui.add_space(4.0);
        apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut self.forensics_subtab,
            &[
                self.lang.tr("Quét Bad & Cứu File", "Bad Scan & Recovery"),
                self.lang.tr("Ảnh Đĩa & Soi Hex", "Disk Image & Hex"),
                self.lang
                    .tr("Linux/macOS/RAID & Vault", "Linux/macOS/RAID & Vault"),
            ],
        );

        // 1) Surface Bad-Block Scanner + Live Heatmap
        if self.forensics_subtab == 0 {
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    1,
                    p.purple,
                    self.lang.tr(
                        "Quét Bề Mặt Ổ Đĩa & Bản Đồ Bad Sector (Chỉ đọc · An toàn)",
                        "Surface Bad-Block Scanner & Live Heatmap (Read-Only · Safe)",
                    ),
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(ui, "Ổ / Tệp ảnh:", &mut self.forensics.scan_source, 210.0);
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
                        if small_btn(ui, true, pre) {
                            self.forensics.scan_source = (*pre).to_string();
                        }
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    crate::ui::theme::lbl(ui, "Giới hạn quét (MB):");
                    ui.add(
                        egui::DragValue::new(&mut self.forensics.scan_limit_mb)
                            .range(8..=16_384)
                            .speed(32)
                            .suffix(" MB"),
                    );
                    if !self.forensics.is_busy()
                        && apple_button(ui, "Bắt đầu Quét Bề Mặt", p.blue).clicked()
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
                crate::ui::theme::hwrap(ui, &mut |ui| {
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
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    2,
                    p.green,
                    "Khôi Phục Tệp Đã Xóa / Format Nhầm / Ổ RAW (Carving: JPG · PNG · PDF · ZIP/Office · GIF · MP4)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(ui, "Nguồn ổ/ảnh:", &mut self.forensics.carve_source, 190.0);
                    labeled_input(ui, "Lưu về:", &mut self.forensics.carve_dest, 200.0);
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    crate::ui::theme::lbl(ui, "Quét tối đa:");
                    ui.add(
                        egui::DragValue::new(&mut self.forensics.carve_limit_mb)
                            .range(4..=16_384)
                            .speed(32)
                            .suffix(" MB"),
                    );
                    crate::ui::theme::lbl(ui, "Số tệp tối đa:");
                    ui.add(
                        egui::DragValue::new(&mut self.forensics.carve_max_files).range(1..=5000),
                    );
                    if !self.forensics.is_busy() {
                        if crate::ui::theme::btn(ui, "Quét thử chữ ký") {
                            self.forensics.start_file_carving(false);
                        }
                        if apple_button(ui, "Quét & Khôi phục tệp", p.green).clicked() {
                            self.forensics.start_file_carving(true);
                        }
                    }
                });
                let carved = self.forensics.carved_files();
                if !carved.is_empty() {
                    ui.add_space(4.0);
                    crate::ui::theme::vscroll(ui, "khc_carved_scroll", 130.0, &mut |ui| {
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
        } // end subtab 0 (Cards 1-2)

        // 3) Verified Raw / Compressed Disk Imaging (.img / .khcimg + SHA-256)
        if self.forensics_subtab == 1 {
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    3,
                    p.purple,
                    "Sao Ảnh & Khôi Phục Ổ Đĩa (.img Nguyên Khối / .khcimg Nén Bỏ Vùng Trống + SHA-256)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(ui, "Nguồn:", &mut self.forensics.img_source, 170.0);
                    labeled_input(ui, "Tệp ảnh:", &mut self.forensics.img_dest, 210.0);
                    ui.add(
                        egui::DragValue::new(&mut self.forensics.img_limit_mb)
                            .range(1..=65_536)
                            .speed(64)
                            .suffix(" MB"),
                    );
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Đích khôi phục (.khcimg):",
                        &mut self.forensics.img_restore_dest,
                        200.0,
                    );
                    labeled_input(
                        ui,
                        "Ảnh gốc Incremental (tùy chọn):",
                        &mut self.forensics.img_base_raw,
                        180.0,
                    );
                    apple_toggle(
                        ui,
                        &mut self.forensics.confirm_img_write,
                        "Xác nhận ghi ảnh / khôi phục",
                    );
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    if !self.forensics.is_busy() {
                        let w_ok = self.forensics.confirm_img_write;
                        if apple_button_enabled(ui, w_ok, "Sao Ảnh Nén .khcimg", p.purple).clicked()
                        {
                            self.forensics.start_compressed_imaging();
                        }
                        if small_btn(ui, w_ok, "Sao Ảnh Thô .img") {
                            self.forensics.start_verified_imaging();
                        }
                        if apple_button_enabled(
                            ui,
                            w_ok,
                            "Cứu Ổ Chết Cơ (2-Pass + Mapfile)",
                            p.orange,
                        )
                        .clicked()
                        {
                            self.forensics.start_bad_disk_multipass_rescue();
                        }
                        if crate::ui::theme::btn(ui, "Kiểm Tra SHA-256 .khcimg") {
                            self.forensics.start_restore_khc_image(true);
                        }
                        if apple_button_enabled(ui, w_ok, "Khôi Phục .khcimg", p.blue).clicked()
                        {
                            self.pending_danger = Some(crate::PendingDangerAction::RestoreKhcImage);
                        }
                    }
                });
                let sha = self.forensics.image_sha256();
                if !sha.is_empty() {
                    copyable_log(ui, "img_sha_log", &format!("SHA-256: {sha}"));
                }
                ui.separator();
                crate::ui::theme::strong(ui, "★ Duyệt & Trích Xuất File Lẻ Trong Ảnh .khcimg (Không cần bung cả ổ đĩa · 0 Driver)");
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input_hint(
                        ui,
                        "Lọc tên/đuôi:",
                        &mut self.forensics.khc_browse_filter,
                        150.0,
                        "vd: .docx, .pdf, hopdong",
                    );
                    dir_input_browse(
                        ui,
                        "Thư mục trích xuất:",
                        &mut self.forensics.khc_extract_dest,
                        190.0,
                        "Chọn thư mục...",
                    );
                    if !self.forensics.is_busy()
                        && apple_button(ui, "Duyệt File trong .khcimg", p.teal).clicked()
                    {
                        self.forensics.start_browse_khc_image();
                    }
                });
                let khc_files = self.forensics.khc_browse_snapshot();
                if !khc_files.is_empty() {
                    ui.add_space(4.0);
                    let mut extract_idx: Option<usize> = None;
                    crate::ui::theme::vscroll(ui, "khc_img_browse_scroll", 150.0, &mut |ui| {
                        for (idx, f) in khc_files.iter().take(60).enumerate() {
                            crate::ui::theme::hwrap(ui, &mut |ui| {
                                let state_tag = if f.is_deleted {
                                    "[ĐÃ XÓA]"
                                } else {
                                    "[SỐNG]"
                                };
                                ui.monospace(format!(
                                    "{state_tag} {} ({:.1} KB)",
                                    f.rel_path,
                                    (f.size_bytes as f64) / 1024.0
                                ));
                                if !self.forensics.is_busy()
                                    && ui.small_button("Trích xuất").clicked()
                                {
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
        } // end subtab 1 (Card 3)

        // 4) Read-Only NTFS $MFT Undelete (preserves original filename, 0 limit)
        if self.forensics_subtab == 0 {
            ui.add_space(8.0);
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    4,
                    p.blue,
                    "Khôi Phục Tệp Đã Xóa Giữ Nguyên Tên Gốc (NTFS $MFT Read-Only · Không Giới Hạn Số Tệp)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(ui, "Phân vùng NTFS:", &mut self.forensics.mft_volume, 110.0);
                    dir_input_browse(
                        ui,
                        "Lưu ra:",
                        &mut self.forensics.mft_dest,
                        180.0,
                        "Chọn thư mục...",
                    );
                    labeled_input_hint(
                        ui,
                        "Lọc đuôi/tên:",
                        &mut self.forensics.mft_filter,
                        140.0,
                        "vd: .docx,.pdf,.jpg",
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.forensics.mft_max_records)
                            .range(1_000..=500_000)
                            .speed(1_000)
                            .suffix(" MFT"),
                    );
                    if !self.forensics.is_busy() {
                        if crate::ui::theme::btn(ui, "Quét thử $MFT") {
                            self.forensics.start_ntfs_mft_scan(true);
                        }
                        if crate::ui::theme::btn(ui, "Xuất CSV $MFT") {
                            self.forensics.export_mft_csv_report();
                        }
                        if apple_button(ui, "Quét & Cứu File", p.green).clicked() {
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
                        crate::ui::theme::hwrap(ui, &mut |ui| {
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
            show_card(ui, self.dark_mode, &mut |ui| {
                crate::ui::theme::strong(
                    ui,
                    "5. Khôi Phục Tệp Đã Xóa Trên USB / Thẻ Nhớ (FAT32 & exFAT Read-Only)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(ui, "Ổ FAT32/exFAT:", &mut self.forensics.fat_volume, 130.0);
                    labeled_input(ui, "Lưu ra:", &mut self.forensics.fat_dest, 200.0);
                    ui.add(
                        egui::DragValue::new(&mut self.forensics.fat_limit_mb)
                            .range(1..=512)
                            .speed(8)
                            .suffix(" MB"),
                    );
                    if !self.forensics.is_busy() {
                        if crate::ui::theme::btn(ui, "Quét thử FAT/exFAT") {
                            self.forensics.start_fat_exfat_undelete(false);
                        }
                        if apple_button(ui, "Cứu tệp FAT32/exFAT", p.teal).clicked() {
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
        } // end subtab 0 (Cards 4-5)

        // 6) Lost Partition Recovery Scanner (GPT / NTFS / FAT32 / exFAT / ext4)
        if self.forensics_subtab == 1 {
            ui.add_space(8.0);
            show_card(ui, self.dark_mode, &mut |ui| {
                ui.strong(
                "6. Tìm Phân Vùng Bị Xóa / Hỏng Bảng Phân Vùng (GPT · NTFS · FAT32 · exFAT · ext4)",
            );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Ổ đĩa / Tệp ảnh:",
                        &mut self.forensics.part_scan_source,
                        200.0,
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.forensics.part_scan_limit_mb)
                            .range(1..=512)
                            .speed(8)
                            .suffix(" MB"),
                    );
                    if !self.forensics.is_busy() {
                        if apple_button(ui, "Quét tìm phân vùng mất", p.orange).clicked() {
                            self.forensics.start_lost_partition_scan();
                        }
                        if crate::ui::theme::btn(ui, "Kiểm tra GPT (CRC32)") {
                            self.forensics.start_gpt_inspect();
                        }
                        if crate::ui::theme::btn(ui, "Mô phỏng cứu GPT") {
                            self.forensics.start_gpt_recover(true);
                        }
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    ui.checkbox(
                        &mut self.forensics.confirm_gpt_write,
                        "Xác nhận ghi khôi phục GPT chính (LBA 1) / MBR (LBA 0)",
                    );
                    if !self.forensics.is_busy() {
                        if apple_button_enabled(
                            ui,
                            self.forensics.confirm_gpt_write,
                            "Khôi phục GPT chính",
                            p.red,
                        )
                        .clicked()
                        {
                            self.forensics.start_gpt_recover(false);
                        }
                        if crate::ui::theme::btn(ui, "Soi Linux ext4") {
                            self.forensics.start_ext4_inspect();
                        }
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Tệp sao lưu MBR:",
                        &mut self.forensics.mbr_backup_path,
                        230.0,
                    );
                    if !self.forensics.is_busy() {
                        if crate::ui::theme::btn(ui, "Sao lưu MBR") {
                            self.forensics.start_mbr_backup();
                        }
                        if crate::ui::theme::btn(ui, "Mô phỏng cứu MBR") {
                            self.forensics.start_mbr_restore(true);
                        }
                        if apple_button_enabled(
                            ui,
                            self.forensics.confirm_gpt_write,
                            "Khôi phục MBR",
                            p.red,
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
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    7,
                    p.teal,
                    "Soi Hex Sector & Chữ Ký Boot (LBA 0 MBR · LBA 1 GPT · NTFS/FAT32/exFAT VBR · Chỉ Đọc)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(ui, "Ổ / Tệp ảnh:", &mut self.forensics.hex_source, 200.0);
                    crate::ui::theme::lbl(ui, "LBA:");
                    ui.add(egui::DragValue::new(&mut self.forensics.hex_lba).speed(1));
                    crate::ui::theme::lbl(ui, "Số sector:");
                    ui.add(egui::DragValue::new(&mut self.forensics.hex_sectors).range(1..=4));
                    if !self.forensics.is_busy() {
                        if small_btn(ui, true, "MBR (0)") {
                            self.forensics.hex_lba = 0;
                            self.forensics.start_hex_inspect();
                        }
                        if small_btn(ui, true, "GPT (1)") {
                            self.forensics.hex_lba = 1;
                            self.forensics.start_hex_inspect();
                        }
                        if small_btn(ui, true, "Nhận diện ảnh") {
                            self.forensics.start_identify_image();
                        }
                        if small_btn(ui, true, "Soi APFS/ReFS/RAID") {
                            self.forensics.start_advanced_fs_raid_inspect();
                        }
                        if apple_button(ui, "Đọc Hex Sector", p.blue).clicked() {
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
        } // end subtab 1 (Cards 6-7)

        // 8) Pure-Rust Linux ext4 Reader (works directly in WinPE/Windows!) & RAID-0 Reassembler
        if self.forensics_subtab == 2 {
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    8,
                    p.orange,
                    "Đọc & Cứu File Linux ext2/ext3/ext4 Ngay Trong WinPE + Ghép Ảo RAID-0 (0 Driver)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input_hint(
                        ui,
                        "Nguồn ext4:",
                        &mut self.forensics.ext4_source,
                        180.0,
                        "vd: \\\\.\\PhysicalDrive1 hoặc linux.img",
                    );
                    crate::ui::theme::lbl(ui, "Offset (byte):");
                    ui.add(egui::DragValue::new(&mut self.forensics.ext4_part_offset).speed(4096));
                    labeled_input(ui, "Lọc:", &mut self.forensics.ext4_filter, 100.0);
                    if !self.forensics.is_busy()
                        && apple_button(ui, "Duyệt Linux ext4", p.teal).clicked()
                    {
                        self.forensics.start_browse_ext4();
                    }
                });
                let ext4_list = self.forensics.ext4_files_snapshot();
                if !ext4_list.is_empty() {
                    let mut ext_idx: Option<usize> = None;
                    crate::ui::theme::vscroll(ui, "khc_ext4_scroll", 120.0, &mut |ui| {
                        for (idx, f) in ext4_list.iter().take(50).enumerate() {
                            crate::ui::theme::hwrap(ui, &mut |ui| {
                                ui.monospace(format!(
                                    "• [ext4 #{}] {} ({:.1} KB)",
                                    f.inode,
                                    f.path,
                                    (f.size_bytes as f64) / 1024.0
                                ));
                                if !self.forensics.is_busy()
                                    && ui.small_button("Trích xuất").clicked()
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
                crate::ui::theme::strong(
                    ui,
                    "★ Đọc & Cứu File macOS APFS / HFS+ Ngay Trong WinPE (0 Driver)",
                );
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input_hint(
                        ui,
                        "Nguồn macOS:",
                        &mut self.forensics.apple_source,
                        180.0,
                        "vd: \\\\.\\PhysicalDrive1 hoặc mac.img",
                    );
                    crate::ui::theme::lbl(ui, "Offset:");
                    ui.add(egui::DragValue::new(&mut self.forensics.apple_part_offset).speed(4096));
                    labeled_input(ui, "Lọc:", &mut self.forensics.apple_filter, 95.0);
                    if !self.forensics.is_busy()
                        && apple_button(ui, "Duyệt macOS APFS/HFS+", p.blue).clicked()
                    {
                        self.forensics.start_browse_apple_fs();
                    }
                });
                let apple_list = self.forensics.apple_files_snapshot();
                if !apple_list.is_empty() {
                    let mut app_idx: Option<usize> = None;
                    crate::ui::theme::vscroll(ui, "khc_apple_scroll", 120.0, &mut |ui| {
                        for (idx, f) in apple_list.iter().take(50).enumerate() {
                            crate::ui::theme::hwrap(ui, &mut |ui| {
                                ui.monospace(format!(
                                    "• [{} #{}] {} ({:.1} KB)",
                                    f.fs_kind,
                                    f.id,
                                    f.path,
                                    (f.size_bytes as f64) / 1024.0
                                ));
                                if !self.forensics.is_busy()
                                    && ui.small_button("Trích xuất").clicked()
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
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    crate::ui::theme::strong(
                        ui,
                        "Ghép ảo RAID-0 / RAID-5 (XOR Parity — để trống 1 đĩa nếu chết):",
                    );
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
                    crate::ui::theme::lbl(ui, "Stripe:");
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
                        if crate::ui::theme::btn(ui, "Tự dò RAID-5") {
                            self.forensics.auto_detect_raid5_sync();
                        }
                        if apple_button(ui, "Ghép RAID-0", p.purple).clicked() {
                            self.forensics.start_reassemble_raid0();
                        }
                        if apple_button(ui, "Tái tạo RAID-5 (XOR)", p.orange).clicked() {
                            self.forensics.start_reassemble_raid5();
                        }
                    }
                });
                ui.separator();
                crate::ui::theme::strong(ui, "★ KHC Crypto Vault — Mã Hóa / Giải Mã Tệp & Ảnh .khcenc (ChaCha20-Poly1305 AEAD · PBKDF2-SHA256)");
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    if file_input_browse(
                        ui,
                        "Nguồn:",
                        &mut self.forensics.vault_src,
                        195.0,
                        "Chọn tệp/.khcimg/.khcenc",
                    ) {
                        if self.forensics.vault_src.ends_with(".khcenc") {
                            self.forensics.vault_dst = self
                                .forensics
                                .vault_src
                                .trim_end_matches(".khcenc")
                                .to_string();
                        } else {
                            self.forensics.vault_dst =
                                format!("{}.khcenc", self.forensics.vault_src);
                        }
                    }
                    labeled_input(ui, "Đích:", &mut self.forensics.vault_dst, 195.0);
                    crate::ui::theme::lbl(ui, "Mật khẩu:");
                    ui.add_sized(
                        [130.0, 24.0],
                        egui::TextEdit::singleline(&mut self.forensics.vault_password)
                            .password(!self.forensics.vault_show_pw)
                            .hint_text("≥ 4 ký tự"),
                    );
                    ui.checkbox(&mut self.forensics.vault_show_pw, "Hiện");
                    if !self.forensics.is_busy() {
                        if apple_button(ui, "Mã hóa .khcenc", p.green).clicked() {
                            self.forensics.start_vault_crypto(true);
                        }
                        if apple_button(ui, "Giải mã & Xác thực", p.blue).clicked() {
                            self.forensics.start_vault_crypto(false);
                        }
                    }
                });
            });
        } // end subtab 2
    }
}
