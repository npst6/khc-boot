use crate::ui::theme::{
    apple_button, apple_button_enabled, apple_page_header, apple_segmented_bar, apple_toggle,
    copyable_log, labeled_input, labeled_input_hint, palette, show_card, small_btn, step_header,
};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    #[inline(never)]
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
            self.lang.tr(
                "Windows Offline · BitLocker · BCD · WIM Backup · Driver",
                "Offline Windows · BitLocker · BCD · WIM Backup · Drivers",
            ),
            self.lang.tr(
                "Mở khóa BitLocker bằng Recovery Key, sao lưu/khôi phục BCD & ảnh hệ thống .WIM, trích xuất kho Driver chính chủ.",
                "Unlock BitLocker via Recovery Key, backup/restore BCD & .WIM system images, export signed driver store.",
            ),
            pill,
        );

        apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut self.offline_subtab,
            &[
                self.lang.tr("BitLocker & Boot/BCD", "BitLocker & Boot/BCD"),
                self.lang.tr("WIM/ESD & Driver", "WIM/ESD & Drivers"),
                self.lang.tr("Live OS & Offline", "Live OS & Offline"),
            ],
        );

        // 1) BitLocker / FileVault / LUKS Inspector & 48-Digit Unlocker
        if self.offline_subtab == 0 {
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    1,
                    p.teal,
                    "Kiểm tra Mã hóa Ổ đĩa (BitLocker / FileVault / LUKS) & Mở khóa 48 số",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    if !self.offline_win.is_busy()
                        && crate::ui::theme::btn(ui, "Kiểm tra trạng thái BitLocker")
                    {
                        self.offline_win.check_bitlocker_status_async();
                    }
                    labeled_input(ui, "Ổ khóa:", &mut self.offline_win.bitlocker_drive, 36.0);
                    crate::ui::theme::lbl(ui, "Recovery Key (48 số):");
                    ui.add_sized(
                        [260.0, 24.0],
                        egui::TextEdit::singleline(&mut self.offline_win.recovery_key)
                            .password(true),
                    );
                    if !self.offline_win.is_busy()
                        && apple_button(ui, "Mở khóa BitLocker", p.blue).clicked()
                    {
                        self.offline_win.unlock_bitlocker_async();
                    }
                    if !self.offline_win.is_busy()
                        && small_btn(
                            ui,
                            self.offline_win.confirm_dangerous_op,
                            "Tắt hẳn BitLocker (-off)",
                        )
                    {
                        self.offline_win.turn_off_bitlocker_async();
                    }
                });
            });

            ui.add_space(8.0);

            // 2) BCD Boot Manager, BootRepair & UEFI Firmware Setup (BootICE / EasyUEFI replacement)
            show_card(ui, self.dark_mode, &mut |ui| {
                ui.strong(
                    "2. Sửa Boot Windows 1 Chạm & Quản Lý UEFI/BCD (Thay BootICE · EasyUEFI)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    if !self.offline_win.is_busy()
                        && crate::ui::theme::btn(ui, "Xem danh sách Boot (BCD/UEFI)")
                    {
                        self.offline_win.list_bcd_entries_async();
                    }
                    labeled_input(
                        ui,
                        "Tệp sao lưu BCD:",
                        &mut self.offline_win.bcd_backup_path,
                        180.0,
                    );
                    if !self.offline_win.is_busy() {
                        if crate::ui::theme::btn(ui, "Sao lưu BCD") {
                            self.offline_win.backup_bcd_async();
                        }
                        if small_btn(ui, self.offline_win.confirm_dangerous_op, "Khôi phục BCD")
                        {
                            self.offline_win.restore_bcd_async();
                        }
                    }
                });
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Ổ Windows:",
                        &mut self.offline_win.boot_repair_win_drive,
                        34.0,
                    );
                    labeled_input(
                        ui,
                        "Ổ EFI/Boot (trống=tự động):",
                        &mut self.offline_win.boot_repair_efi_drive,
                        34.0,
                    );
                    for m in ["ALL", "UEFI", "BIOS"] {
                        ui.radio_value(&mut self.offline_win.boot_repair_mode, m.to_string(), m);
                    }
                    if !self.offline_win.is_busy() {
                        let ok = self.offline_win.confirm_dangerous_op;
                        if apple_button_enabled(ui, ok, "Sửa Boot Windows (1 chạm)", p.blue)
                            .clicked()
                        {
                            self.offline_win.repair_windows_boot_async();
                        }
                        if apple_button_enabled(
                            ui,
                            ok,
                            "Sửa Boot Pro (+ Bơm Driver VMD/NVMe)",
                            p.green,
                        )
                        .clicked()
                        {
                            self.offline_win.repair_boot_pro_with_drivers_async();
                        }
                        labeled_input(
                            ui,
                            "BootNext:",
                            &mut self.offline_win.uefi_bootnext_hex,
                            52.0,
                        );
                        if crate::ui::theme::btn(ui, "Đặt BootNext") {
                            self.offline_win.set_uefi_bootnext_async();
                        }
                        if small_btn(ui, ok, "Vào BIOS/UEFI ngay") {
                            self.offline_win.reboot_to_firmware_async();
                        }
                        if crate::ui::theme::btn(ui, "Quét Mục UEFI Firmware") {
                            self.offline_win.refresh_uefi_entries_async();
                        }
                    }
                });
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    crate::ui::theme::strong(ui, "HDD Boot (Chạy WinPE không cần USB):");
                    labeled_input(ui, "Ổ:", &mut self.offline_win.hdd_boot_drive, 30.0);
                    labeled_input(ui, "WIM:", &mut self.offline_win.hdd_boot_wim, 150.0);
                    labeled_input(ui, "SDI:", &mut self.offline_win.hdd_boot_sdi, 140.0);
                    if !self.offline_win.is_busy() {
                        if crate::ui::theme::btn(ui, "Mô phỏng HDD Boot") {
                            self.offline_win.install_hdd_boot_async(true);
                        }
                        if small_btn(ui, self.offline_win.confirm_dangerous_op, "Cài HDD Boot") {
                            self.offline_win.install_hdd_boot_async(false);
                        }
                    }
                });
                let uefi_list = self.offline_win.uefi_entries_snapshot();
                if !uefi_list.is_empty() {
                    ui.add_space(6.0);
                    for entry in uefi_list.iter().take(12) {
                        crate::ui::theme::hwrap(ui, &mut |ui| {
                            ui.monospace(format!("{} · {}", entry.id, entry.description));
                            if !entry.path.is_empty() {
                                ui.label(egui::RichText::new(&entry.path).small().weak());
                            }
                            if !self.offline_win.is_busy() {
                                let ok = self.offline_win.confirm_dangerous_op;
                                if small_btn(ui, ok, "Boot kế tiếp") {
                                    self.offline_win
                                        .set_uefi_entry_target_async(&entry.id, true);
                                }
                                if small_btn(ui, ok, "Đặt mặc định") {
                                    self.offline_win
                                        .set_uefi_entry_target_async(&entry.id, false);
                                }
                            }
                        });
                    }
                }
            });
        } // end subtab 0

        // 3) WinDeploy (.WIM/.ESD Installer) & DISM System Partition Backup (WinNTSetup / DISM++ replacement)
        if self.offline_subtab == 1 {
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    3,
                    p.blue,
                    "Cài Windows Trực Tiếp (.WIM/.ESD) & Sao Lưu Hệ Thống",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Ổ nguồn:",
                        &mut self.offline_win.wim_capture_drive,
                        34.0,
                    );
                    labeled_input(
                        ui,
                        "Tệp .WIM/.ESD:",
                        &mut self.offline_win.wim_file_path,
                        230.0,
                    );
                    if !self.offline_win.is_busy()
                        && crate::ui::theme::btn(ui, "Đọc bản Win (Index)")
                    {
                        self.offline_win.inspect_wim_editions_async();
                    }
                    if !self.offline_win.is_busy()
                        && crate::ui::theme::btn(ui, "Đọc OEM BIOS & Chọn bản Win")
                    {
                        self.offline_win.detect_oem_edition_async();
                    }
                    labeled_input(
                        ui,
                        "Ổ cài/bung:",
                        &mut self.offline_win.wim_apply_drive,
                        34.0,
                    );
                });
                let editions = self.offline_win.wim_editions();
                if !editions.is_empty() {
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        crate::ui::theme::lbl(ui, "Chọn bản Windows:");
                        for ed in &editions {
                            ui.radio_value(
                                &mut self.offline_win.wim_selected_index,
                                ed.index,
                                format!("[{}] {}", ed.index, ed.name),
                            );
                        }
                    });
                }
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    apple_toggle(
                        ui,
                        &mut self.offline_win.wim_bypass_win11,
                        "Bypass TPM 2.0 / RAM / Secure Boot + Bỏ qua TK Microsoft (Win11)",
                    );
                    apple_toggle(
                        ui,
                        &mut self.offline_win.wim_inject_drivers,
                        "Tự bơm thư mục Driver (mục 4) vào Windows mới",
                    );
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    apple_toggle(
                        ui,
                        &mut self.offline_win.confirm_dangerous_op,
                        "Xác nhận cho phép Cài Win / Sửa Boot / Khôi phục BCD / Xóa pass SAM",
                    );
                    if !self.offline_win.is_busy() {
                        let ok = self.offline_win.confirm_dangerous_op;
                        if apple_button_enabled(ui, ok, "Cài Windows (.WIM/.ESD) + Boot", p.blue)
                            .clicked()
                        {
                            self.offline_win.deploy_windows_wim_async();
                        }
                        if apple_button(ui, "Sao lưu phân vùng -> .WIM", p.green).clicked() {
                            self.offline_win.capture_wim_backup_async();
                        }
                        if apple_button_enabled(ui, ok, "Bung .WIM (Index 1)", p.red).clicked() {
                            self.offline_win.apply_wim_restore_async();
                        }
                    }
                });
            });

            ui.add_space(8.0);

            // 4) Driver Harvester + Local Account Audit
            show_card(ui, self.dark_mode, &mut |ui| {
                ui.strong(
                    "4. Trích Xuất Toàn Bộ Driver Chính Chủ Ra USB & Kiểm Tra Tài Khoản Cục Bộ",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Thư mục xuất Driver:",
                        &mut self.offline_win.driver_export_dir,
                        210.0,
                    );
                    labeled_input(
                        ui,
                        "Ổ Win offline:",
                        &mut self.offline_win.offline_win_drive,
                        36.0,
                    );
                    if !self.offline_win.is_busy() {
                        if crate::ui::theme::btn(ui, "Xuất Driver máy đang chạy") {
                            self.offline_win.export_drivers_async(false);
                        }
                        if crate::ui::theme::btn(ui, "Xuất Driver Windows Offline") {
                            self.offline_win.export_drivers_async(true);
                        }
                        if crate::ui::theme::btn(ui, "Xem tài khoản cục bộ") {
                            self.offline_win.list_local_accounts_async();
                        }
                    }
                });
            });
        } // end subtab 1

        // 5) 1-Click Rescue OS GUI Wrappers (chntpw, dislocker, ddrescue — zero CLI typing!)
        if self.offline_subtab == 2 {
            show_card(ui, self.dark_mode, &mut |ui| {
                step_header(
                    ui,
                    5,
                    p.green,
                    "Cứu Hộ 1 Chạm Trong KHC Boot Live OS (Auto-Mount · Phá Pass Win · BitLocker Linux · ddrescue)",
                );
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    if !self.offline_win.is_busy() {
                        if crate::ui::theme::btn(ui, "Quét phân vùng /dev/...") {
                            self.offline_win.refresh_linux_partitions();
                        }
                        if crate::ui::theme::btn(ui, "Tự dò & Mount ổ Windows → /mnt/win") {
                            self.offline_win.auto_mount_windows_ntfs_async();
                        }
                    }
                });
                if !self.offline_win.detected_linux_parts.is_empty() {
                    let parts = self.offline_win.detected_linux_parts.clone();
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        crate::ui::theme::lbl(ui, "Chọn nhanh:");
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
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Mount Win:",
                        &mut self.offline_win.linux_win_mount,
                        110.0,
                    );
                    labeled_input(ui, "Tài khoản:", &mut self.offline_win.sam_username, 120.0);
                    if !self.offline_win.is_busy()
                        && apple_button_enabled(
                            ui,
                            self.offline_win.confirm_dangerous_op,
                            "Xóa Pass & Mở Khóa SAM (chntpw)",
                            p.orange,
                        )
                        .clicked()
                    {
                        self.offline_win.start_chntpw_unlock_async();
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Ổ BitLocker (/dev/...):",
                        &mut self.offline_win.linux_bl_dev,
                        130.0,
                    );
                    if !self.offline_win.is_busy()
                        && apple_button(ui, "Mở & Mount BitLocker (dislocker)", p.blue).clicked()
                    {
                        self.offline_win.start_dislocker_mount_async();
                    }
                });
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "ddrescue Nguồn:",
                        &mut self.offline_win.ddrescue_src,
                        120.0,
                    );
                    labeled_input(
                        ui,
                        "Đích (.img):",
                        &mut self.offline_win.ddrescue_dst,
                        190.0,
                    );
                    if !self.offline_win.is_busy()
                        && apple_button_enabled(
                            ui,
                            self.offline_win.confirm_dangerous_op,
                            "Cứu Bad Sector (ddrescue)",
                            p.purple,
                        )
                        .clicked()
                    {
                        self.offline_win.start_ddrescue_clone_async();
                    }
                });
            });

            ui.add_space(8.0);
            show_card(ui, self.dark_mode, &mut |ui| {
                crate::ui::theme::strong(
                    ui,
                    "4b. Xóa Pass SAM / Gỡ PIN & Sửa Lỗi BSOD Registry Offline",
                );
                ui.label(
                    egui::RichText::new(
                        "Chọn ổ Windows lỗi để xóa mật khẩu / gỡ PIN Hello, hoặc tự chẩn đoán & tắt driver/service gây màn hình xanh.",
                    )
                    .size(12.0)
                    .weak(),
                );
                ui.add_space(6.0);
                let ok = self.offline_win.confirm_dangerous_op;
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "Ổ Windows:",
                        &mut self.offline_win.offline_win_drive,
                        40.0,
                    );
                    labeled_input(
                        ui,
                        "Tài khoản SAM:",
                        &mut self.offline_win.offline_sam_user,
                        125.0,
                    );
                    if !self.offline_win.is_busy() && crate::ui::theme::btn(ui, "Quét User SAM") {
                        self.offline_win.list_offline_sam_users_async();
                    }
                });
                if !self.offline_win.is_busy() {
                    ui.add_space(6.0);
                    crate::ui::theme::show_danger_zone(
                        ui,
                        self.dark_mode,
                        self.lang.tr(
                            "Ghi trực tiếp tệp SAM / Registry Windows Offline",
                            "Direct write to Offline Windows SAM / Registry",
                        ),
                        &mut |ui| {
                            crate::ui::theme::hwrap(ui, &mut |ui| {
                                if apple_button_enabled(ui, ok, "Xóa Pass SAM", p.red).clicked() {
                                    self.offline_win.blank_offline_sam_password_async();
                                }
                                if apple_button_enabled(ui, ok, "Gỡ khóa PIN / Hello", p.orange)
                                    .clicked()
                                {
                                    self.offline_win.disable_hello_pin_offline_async();
                                }
                                if apple_button_enabled(ui, ok, "Bật Admin Ẩn", p.blue).clicked()
                                {
                                    self.offline_win.enable_builtin_admin_sam_async();
                                }
                            });
                        },
                    );
                }
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input_hint(
                        ui,
                        "Tên Service/Driver:",
                        &mut self.offline_win.offline_reg_service,
                        150.0,
                        "vd: nvlddmkm",
                    );
                    if !self.offline_win.is_busy() {
                        if apple_button(ui, "Tự chẩn đoán lỗi Win", p.blue).clicked() {
                            self.offline_win.auto_diagnose_windows_async();
                        }
                        if apple_button_enabled(ui, ok, "Tắt Service/Driver (Start=4)", p.red)
                            .clicked()
                        {
                            self.offline_win.disable_offline_service_async();
                        }
                    }
                });
                ui.add_space(4.0);
                let adv_id = egui::Id::new("khc_offline_reg_adv");
                let mut adv_open = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(adv_id).unwrap_or(false));
                let adv_lbl = if adv_open {
                    "▾ Ẩn công cụ Registry · RegBack · Server Shell · VHDX nâng cao"
                } else {
                    "▸ Công cụ nâng cao (RegBack · Startup · Mở khóa SAM · Server Shell · Gắn VHDX)"
                };
                if small_btn(ui, true, adv_lbl) {
                    adv_open = !adv_open;
                    ui.ctx().data_mut(|d| d.insert_temp(adv_id, adv_open));
                }
                if adv_open {
                    ui.add_space(4.0);
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        if !self.offline_win.is_busy() {
                            if crate::ui::theme::btn(ui, "Liệt kê Boot Drivers") {
                                self.offline_win.list_offline_boot_drivers_async();
                            }
                            if crate::ui::theme::btn(ui, "Xem Startup Offline") {
                                self.offline_win.list_offline_startup_async();
                            }
                            if crate::ui::theme::btn(ui, "Kiểm tra RegBack") {
                                self.offline_win.inspect_regback_async();
                            }
                            if crate::ui::theme::btn(ui, "Mô phỏng cứu RegBack") {
                                self.offline_win.restore_regback_async(true);
                            }
                            if small_btn(ui, ok, "Khôi phục RegBack") {
                                self.offline_win.restore_regback_async(false);
                            }
                            if small_btn(ui, ok, "Mở khóa User SAM") {
                                self.offline_win.unlock_offline_sam_user_async();
                            }
                            if small_btn(ui, ok, "Hoàn tác SAM & PIN") {
                                self.offline_win.restore_account_pin_backup_async();
                            }
                            if small_btn(ui, ok, "Bật Server/Domain Shell (Win+U)") {
                                self.offline_win.domain_rescue_shell_async(false);
                            }
                            if small_btn(ui, ok, "Hoàn tác Server Shell") {
                                self.offline_win.domain_rescue_shell_async(true);
                            }
                        }
                    });
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        labeled_input_hint(
                            ui,
                            "Xóa Startup Offline:",
                            &mut self.offline_win.offline_startup_name,
                            140.0,
                            "Tên mục Run",
                        );
                        if !self.offline_win.is_busy() && small_btn(ui, ok, "Xóa mục Startup") {
                            self.offline_win.delete_offline_startup_async();
                        }
                    });
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        labeled_input_hint(
                            ui,
                            "Gắn ảnh ảo (.vhd/.vhdx/.iso):",
                            &mut self.offline_win.virtual_image_path,
                            260.0,
                            "vd: D:\\Backup\\WindowsImage.vhdx",
                        );
                        if !self.offline_win.is_busy() {
                            if crate::ui::theme::btn(ui, "Gắn (Mount)") {
                                self.offline_win.mount_virtual_image_async(false);
                            }
                            if crate::ui::theme::btn(ui, "Gỡ (Unmount)") {
                                self.offline_win.mount_virtual_image_async(true);
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input_hint(
                        ui,
                        "Gói Update lỗi (KB):",
                        &mut self.offline_win.offline_update_pkg,
                        220.0,
                        "Package_for_RollupFix~...",
                    );
                    if !self.offline_win.is_busy() {
                        let ok = self.offline_win.confirm_dangerous_op;
                        if crate::ui::theme::btn(ui, "Xem gói Update") {
                            self.offline_win.list_offline_updates_async();
                        }
                        if small_btn(ui, ok, "Gỡ gói Update") {
                            self.offline_win.remove_offline_update_async();
                        }
                        if small_btn(ui, ok, "SFC + DISM Offline") {
                            self.offline_win.run_offline_sfc_dism_async();
                        }
                        if small_btn(ui, ok, "Sửa NTFS (chkdsk)") {
                            self.offline_win.run_offline_chkdsk_async();
                        }
                        if small_btn(ui, ok, "Sửa BSOD 7B (AHCI/VMD)") {
                            self.offline_win.fix_bsod_7b_storage_async();
                        }
                        if small_btn(ui, ok, "Khôi phục Shell/Userinit") {
                            self.offline_win.repair_winlogon_shell_async();
                        }
                        if crate::ui::theme::btn(ui, "Quét Virus Offline (Defender)") {
                            self.offline_win.run_offline_defender_scan_async();
                        }
                        if crate::ui::theme::btn(ui, "Tính rác ổ C (Dry-Run)") {
                            self.offline_win.reclaim_offline_c_space_async(true);
                        }
                        if small_btn(ui, ok, "Giải phóng ổ C Offline") {
                            self.offline_win.reclaim_offline_c_space_async(false);
                        }
                    }
                });
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    labeled_input(
                        ui,
                        "UEFI .efi (cứu GRUB2/Dual-Boot):",
                        &mut self.offline_win.uefi_efi_path,
                        210.0,
                    );
                    if !self.offline_win.is_busy() {
                        if crate::ui::theme::btn(ui, "Xem UEFI Entries") {
                            self.offline_win.list_uefi_firmware_entries_async();
                        }
                        if small_btn(ui, self.offline_win.confirm_dangerous_op, "Đặt Boot .efi")
                        {
                            self.offline_win.set_uefi_boot_path_async();
                        }
                    }
                    crate::ui::theme::lbl(ui, "· Ổ trắng Disk #:");
                    ui.add(
                        egui::DragValue::new(&mut self.offline_win.prep_blank_disk_num)
                            .range(0..=32),
                    );
                    if !self.offline_win.is_busy()
                        && apple_button_enabled(
                            ui,
                            self.offline_win.confirm_dangerous_op,
                            "Chia ổ trắng UEFI (S:+W:)",
                            p.orange,
                        )
                        .clicked()
                    {
                        self.offline_win.prep_uefi_blank_disk_async();
                    }
                });
            });
        } // end subtab 2

        ui.add_space(8.0);
        if self.offline_win.is_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                crate::ui::theme::strong(ui, "Đang thực thi tác vụ hệ thống...");
            });
        }
        copyable_log(ui, "offline_win_log", &self.offline_win.output());
    }
}
