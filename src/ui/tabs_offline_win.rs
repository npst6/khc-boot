use crate::ui::theme::{apple_card, apple_page_header, copyable_log, palette};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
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
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Bật Admin Ẩn (MS Account)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.blue),
                        )
                        .clicked()
                    {
                        self.offline_win.enable_builtin_admin_sam_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Gỡ khóa PIN / Hello (Win 10/11)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                    {
                        self.offline_win.disable_hello_pin_offline_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Hoàn tác SAM & PIN")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.green),
                        )
                        .clicked()
                    {
                        self.offline_win.restore_account_pin_backup_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Bật Server/Domain Shell (Win+U)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.purple),
                        )
                        .clicked()
                    {
                        self.offline_win.domain_rescue_shell_async(false);
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Hoàn tác Server Shell"),
                        )
                        .clicked()
                    {
                        self.offline_win.domain_rescue_shell_async(true);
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
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Sửa BSOD 7B (AHCI/VMD)"),
                        )
                        .clicked()
                    {
                        self.offline_win.fix_bsod_7b_storage_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Khôi phục Shell/Userinit"),
                        )
                        .clicked()
                    {
                        self.offline_win.repair_winlogon_shell_async();
                    }
                    if ui.button("Quét Virus Offline (Defender)").clicked() {
                        self.offline_win.run_offline_defender_scan_async();
                    }
                    if ui.button("Tính rác ổ C (Dry-Run)").clicked() {
                        self.offline_win.reclaim_offline_c_space_async(true);
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Giải phóng ổ C Offline"),
                        )
                        .clicked()
                    {
                        self.offline_win.reclaim_offline_c_space_async(false);
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("UEFI .efi (cứu GRUB2/Dual-Boot):");
                ui.add_sized(
                    [210.0, 24.0],
                    egui::TextEdit::singleline(&mut self.offline_win.uefi_efi_path),
                );
                if !self.offline_win.is_busy() {
                    if ui.button("Xem UEFI Entries").clicked() {
                        self.offline_win.list_uefi_firmware_entries_async();
                    }
                    if ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new("Đặt Boot .efi"),
                        )
                        .clicked()
                    {
                        self.offline_win.set_uefi_boot_path_async();
                    }
                }
                ui.label("· Ổ trắng Disk #:");
                ui.add(
                    egui::DragValue::new(&mut self.offline_win.prep_blank_disk_num).range(0..=32),
                );
                if !self.offline_win.is_busy()
                    && ui
                        .add_enabled(
                            self.offline_win.confirm_dangerous_op,
                            egui::Button::new(
                                egui::RichText::new("Chia ổ trắng UEFI (S:+W:)")
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.orange),
                        )
                        .clicked()
                {
                    self.offline_win.prep_uefi_blank_disk_async();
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
