use crate::ui::theme::{
    apple_button, apple_button_enabled, apple_page_header, apple_segmented_bar, apple_toggle,
    copyable_log, file_input_browse, labeled_input, labeled_input_hint, palette, show_card,
    small_btn, step_header,
};
use crate::KhcBootApp;
use eframe::egui;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    pub fn ui_rescue(&mut self, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        apple_page_header(
            ui,
            "🛡",
            p.blue,
            self.lang.tr("Cứu Hộ Windows & Sửa Lỗi Khởi Động", "Windows Rescue & Boot Repair"),
            self.lang.tr(
                "Sao lưu dữ liệu khách · Lấy Key OEM & Wi-Fi · Boot Repair (bcdboot) · DISM/SFC · MBR→GPT",
                "Customer backup · OEM & Wi-Fi keys · Boot Repair (bcdboot) · DISM/SFC · MBR→GPT",
            ),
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
            self.lang.tr(
                "Cài Windows 1 Nút · WinTune Pro · LAN Boot",
                "1-Click Windows Deploy · WinTune · LAN Boot",
            ),
            &format!(
                "IP LAN: {}  ·  {}",
                ips.join(", "),
                self.lang.tr(
                    "Zero-Touch Auto-Install (Vào thẳng Desktop) · WinTune Offline · SlimISO",
                    "Zero-Touch Auto-Install (Straight to Desktop) · Offline WinTune · SlimISO",
                )
            ),
            Some(("1-CLICK WIN", p.green)),
        );

        apple_segmented_bar(
            ui,
            self.dark_mode,
            &mut self.deploy_subtab,
            &[
                self.lang.tr("Cài Win 1 Nút", "1-Click Windows"),
                self.lang.tr("WinTune & SlimISO", "WinTune & SlimISO"),
                self.lang.tr("Cài Win Tùy Biến", "Custom Win Deploy"),
                self.lang.tr("LAN HTTP & PXE", "LAN HTTP & PXE"),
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
