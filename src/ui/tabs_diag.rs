use crate::ui::theme::{
    apple_button, apple_card, apple_page_header, apple_progress, apple_toggle, copyable_log,
    dir_input_browse, labeled_input, labeled_input_hint, palette, show_card, small_btn,
    status_pill,
};
use crate::KhcBootApp;
use eframe::{egui, egui_glow};
use std::sync::Arc;
use std::time::Instant;

#[cfg_attr(coverage_nightly, coverage(off))]
impl KhcBootApp {
    pub fn ui_winpe_shell(&mut self, ui: &mut egui::Ui) {
        self.winpe_shell.poll_dir_refresh_if_needed();
        let p = palette(self.dark_mode);
        apple_page_header(
            ui,
            "🌐",
            p.teal,
            self.lang.tr("WinPE Shell · Wi-Fi · Quản Lý Tệp", "WinPE Shell · Wi-Fi · File Manager"),
            self.lang.tr(
                "Kết nối Wi-Fi, quản lý tệp trực quan, phân tích dung lượng $MFT & tìm file trùng SHA-256",
                "Connect Wi-Fi, visual file manager, $MFT disk usage analyzer & SHA-256 duplicate finder",
            ),
            None,
        );
        ui.add_space(6.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                1,
                p.blue,
                "Thanh tác vụ nhanh WinPE (Thay thế Start Menu & Taskbar)",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if !self.winpe_shell.is_busy()
                    && apple_button(ui, "Nạp nóng Driver từ USB", p.blue).clicked()
                {
                    self.winpe_shell.hot_load_usb_drivers_async();
                }
                if !self.winpe_shell.is_busy()
                    && crate::ui::theme::btn(ui, "USB Tethering (Mạng ĐT)")
                {
                    self.winpe_shell.enable_usb_tethering_async();
                }
                if !self.winpe_shell.is_busy()
                    && apple_button(ui, "Hỗ trợ từ xa (RustDesk 1 chạm)", p.teal).clicked()
                {
                    self.winpe_shell.launch_or_download_remote_support_async();
                }
                if cfg!(target_os = "windows") {
                    if crate::ui::theme::btn(ui, "CMD Admin") {
                        self.rescue.open_tool("cmd", &["/c", "start", "cmd"]);
                    }
                    if crate::ui::theme::btn(ui, "Notepad") {
                        self.rescue.open_tool("notepad", &[]);
                    }
                    if crate::ui::theme::btn(ui, "Task Manager") {
                        self.rescue.open_tool("taskmgr", &[]);
                    }
                }
                if let Some(is_reboot) = self.winpe_shell.pending_power_action {
                    let confirm_lbl = if is_reboot {
                        "Xác nhận KHỞI ĐỘNG LẠI"
                    } else {
                        "Xác nhận TẮT MÁY"
                    };
                    if apple_button(ui, confirm_lbl, p.red).clicked() {
                        self.winpe_shell.pending_power_action = None;
                        self.winpe_shell.power_action(is_reboot);
                    }
                    if crate::ui::theme::btn(ui, "Hủy") {
                        self.winpe_shell.pending_power_action = None;
                    }
                } else {
                    if crate::ui::theme::btn(ui, "Khởi động lại") {
                        self.winpe_shell.pending_power_action = Some(true);
                    }
                    if crate::ui::theme::btn(ui, "Tắt máy") {
                        self.winpe_shell.pending_power_action = Some(false);
                    }
                }
            });
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                2,
                p.teal,
                "Kết nối Wi-Fi trực quan (Windows · WinPE · Linux · macOS)",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if self.winpe_shell.is_busy() {
                    ui.spinner();
                } else if crate::ui::theme::btn(ui, "Quét Wi-Fi") {
                    self.winpe_shell.scan_wifi_async();
                }
                labeled_input(ui, "SSID:", &mut self.winpe_shell.selected_ssid, 160.0);
                crate::ui::theme::lbl(ui, "Mật khẩu:");
                ui.add_sized(
                    [150.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.wifi_password).password(true),
                );
                if !self.winpe_shell.is_busy() && crate::ui::theme::btn(ui, "Kết nối Wi-Fi") {
                    self.winpe_shell.connect_wifi_async();
                }
            });
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "Gắn ổ mạng NAS (SMB):",
                    &mut self.winpe_shell.smb_drive_letter,
                    28.0,
                );
                ui.add_sized(
                    [165.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.smb_unc_path),
                );
                labeled_input(ui, "User:", &mut self.winpe_shell.smb_user, 80.0);
                crate::ui::theme::lbl(ui, "Pass:");
                ui.add_sized(
                    [80.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.smb_pass).password(true),
                );
                if !self.winpe_shell.is_busy() && crate::ui::theme::btn(ui, "Gắn ổ SMB") {
                    self.winpe_shell.mount_smb_share_async();
                }
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "IP Tĩnh / DHCP · Card:",
                    &mut self.winpe_shell.net_iface_name,
                    85.0,
                );
                labeled_input(ui, "IP:", &mut self.winpe_shell.static_ip, 100.0);
                labeled_input(ui, "Mask:", &mut self.winpe_shell.static_mask, 100.0);
                labeled_input(ui, "GW:", &mut self.winpe_shell.static_gw, 100.0);
                if !self.winpe_shell.is_busy() {
                    if crate::ui::theme::btn(ui, "Đặt IP tĩnh") {
                        self.winpe_shell.configure_ip_async(false);
                    }
                    if crate::ui::theme::btn(ui, "DHCP") {
                        self.winpe_shell.configure_ip_async(true);
                    }
                }
            });
            let wifis = self.winpe_shell.wifi_list();
            if !wifis.is_empty() {
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    for w in &wifis {
                        let lbl = format!("{} ({} · {})", w.ssid, w.signal, w.auth);
                        if ui.button(lbl).clicked() {
                            self.winpe_shell.selected_ssid = w.ssid.clone();
                        }
                    }
                });
            }
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                3,
                p.green,
                "Quét & Cứu nhanh Tài liệu / Ảnh khách hàng (.docx · .xlsx · .pdf · .jpg · .mp4)",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                dir_input_browse(
                    ui,
                    "Quét từ:",
                    &mut self.winpe_shell.scan_root,
                    165.0,
                    "Thư mục nguồn...",
                );
                dir_input_browse(
                    ui,
                    "Chép cứu sang:",
                    &mut self.winpe_shell.recover_dest,
                    165.0,
                    "Thư mục đích...",
                );
                if !self.winpe_shell.is_busy() {
                    if crate::ui::theme::btn(ui, "Quét thử") {
                        self.winpe_shell.scan_customer_data_async(false);
                    }
                    if apple_button(ui, "Quét & Chép cứu", p.green).clicked() {
                        self.winpe_shell.scan_customer_data_async(true);
                    }
                }
            });
            let rec_cnt = self.winpe_shell.recovered_count();
            if rec_cnt > 0 {
                let warn = if self.winpe_shell.is_recovery_truncated() {
                    " (CẢNH BÁO: đã chạm trần 50.000 tệp!)"
                } else {
                    ""
                };
                ui.label(
                    egui::RichText::new(format!("Đã phát hiện {} tệp quan trọng.{warn}", rec_cnt))
                        .color(if self.winpe_shell.is_recovery_truncated() {
                            p.orange
                        } else {
                            p.green
                        }),
                );
            }
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                4,
                p.blue,
                "Trình quản lý Tệp (Thuần Rust – Chép/Dán chạy nền không treo UI)",
            );
            // Apple Finder-style clickable Breadcrumb Path Bar
            let cur_path_str = self.winpe_shell.current_dir.clone();
            let mut nav_target: Option<std::path::PathBuf> = None;
            if !cur_path_str.trim().is_empty() {
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    let sep = if cur_path_str.contains('\\') {
                        '\\'
                    } else {
                        '/'
                    };
                    let mut acc = String::new();
                    let parts: Vec<&str> = cur_path_str
                        .split(['\\', '/'])
                        .filter(|s| !s.is_empty())
                        .collect();
                    if cur_path_str.starts_with('/') {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("/").size(11.5)).frame(false),
                            )
                            .clicked()
                        {
                            nav_target = Some(std::path::PathBuf::from("/"));
                        }
                        acc.push('/');
                    }
                    for (idx, seg) in parts.iter().enumerate() {
                        if idx > 0 || cur_path_str.starts_with('/') {
                            ui.label(egui::RichText::new("›").size(12.0).weak());
                        }
                        if idx == 0 && seg.ends_with(':') {
                            acc.push_str(seg);
                            acc.push('\\');
                        } else {
                            if !acc.is_empty() && !acc.ends_with(['\\', '/']) {
                                acc.push(sep);
                            }
                            acc.push_str(seg);
                        }
                        let target_now = acc.clone();
                        let is_last = idx + 1 == parts.len();
                        let mut rt = egui::RichText::new(*seg).size(11.5);
                        if is_last {
                            rt = rt.strong().color(p.blue);
                        }
                        if ui.add(egui::Button::new(rt).frame(false)).clicked() {
                            nav_target = Some(std::path::PathBuf::from(target_now));
                        }
                    }
                });
            }
            if let Some(p_nav) = nav_target {
                self.winpe_shell.navigate_to(p_nav);
            }
            crate::ui::theme::hwrap(ui, &mut |ui| {
                let quick_roots: Vec<String> = if cfg!(target_os = "windows") {
                    let mut roots: Vec<String> = self
                        .probe
                        .snapshot
                        .disks
                        .iter()
                        .map(|d| d.mount_point.clone())
                        .filter(|m| !m.is_empty())
                        .collect();
                    if std::path::Path::new("X:\\").exists() && !roots.iter().any(|r| r == "X:\\") {
                        roots.push("X:\\".into());
                    }
                    if roots.is_empty() {
                        roots.push("C:\\".into());
                    }
                    roots
                } else if cfg!(target_os = "macos") {
                    let h = std::env::var("HOME").unwrap_or_else(|_| "/Users".into());
                    vec!["/".into(), h, "/Volumes".into()]
                } else {
                    let h = std::env::var("HOME").unwrap_or_else(|_| "/home".into());
                    vec!["/".into(), h, "/media".into(), "/mnt".into()]
                };
                for drv in quick_roots {
                    if std::path::Path::new(&drv).exists() && ui.button(&drv).clicked() {
                        self.winpe_shell.navigate_to(std::path::PathBuf::from(drv));
                    }
                }
                if crate::ui::theme::btn(ui, "Lên 1 cấp") {
                    self.winpe_shell.navigate_up();
                }
                ui.add_sized(
                    [260.0, 24.0],
                    egui::TextEdit::singleline(&mut self.winpe_shell.current_dir),
                );
                if crate::ui::theme::btn(ui, "Mở") {
                    self.winpe_shell.refresh_dir();
                }
                if self.winpe_shell.copy_source.is_some()
                    && !self.winpe_shell.is_busy()
                    && crate::ui::theme::btn(ui, "Dán vào đây")
                {
                    self.winpe_shell.paste_copied_here();
                }
            });
            crate::ui::theme::hwrap(ui, &mut |ui| {
                labeled_input(
                    ui,
                    "Tạo thư mục mới:",
                    &mut self.winpe_shell.new_folder_name,
                    150.0,
                );
                if crate::ui::theme::btn(ui, "Tạo") {
                    self.winpe_shell.create_folder();
                }
                labeled_input(ui, "Lọc tên:", &mut self.winpe_shell.filter_query, 130.0);
                labeled_input_hint(
                    ui,
                    "Tên mới:",
                    &mut self.winpe_shell.rename_target_name,
                    130.0,
                    "ten_moi.bak",
                );
                apple_toggle(ui, &mut self.winpe_shell.confirm_delete, "Cho phép Xóa");
            });
            ui.separator();
            let q = self.winpe_shell.filter_query.trim().to_ascii_lowercase();
            let entries: Vec<_> = self
                .winpe_shell
                .entries
                .iter()
                .filter(|e| q.is_empty() || e.name.to_ascii_lowercase().contains(&q))
                .cloned()
                .collect();
            if entries.len() > 200 {
                ui.label(
                    egui::RichText::new(format!(
                        "Đang hiển thị 200 / {} mục — nhập ô 'Lọc tên' để tìm nhanh.",
                        entries.len()
                    ))
                    .small()
                    .weak(),
                );
            }
            crate::ui::theme::vscroll(ui, "khc_fm_scroll", 210.0, &mut |ui| {
                for ent in entries.iter().take(200) {
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        let tag = if ent.is_dir { "[DIR]" } else { "[FILE]" };
                        let size_str = if ent.is_dir {
                            String::new()
                        } else {
                            format!(" ({:.1} KB)", ent.size_bytes as f64 / 1024.0)
                        };
                        if ui.button(format!("{tag} {}{size_str}", ent.name)).clicked() {
                            self.winpe_shell.open_entry(ent);
                        }
                        if small_btn(ui, true, "Chép") {
                            self.winpe_shell.copy_source = Some(ent.path.clone());
                        }
                        if small_btn(ui, true, "Đổi tên") {
                            self.winpe_shell.rename_entry(&ent.path);
                        }
                        if self.winpe_shell.confirm_delete
                            && ui
                                .small_button(egui::RichText::new("Xóa").color(p.red))
                                .clicked()
                        {
                            self.winpe_shell.delete_entry(&ent.path);
                        }
                    });
                }
            });
        });

        ui.add_space(8.0);
        show_card(ui, self.dark_mode, &mut |ui| {
            use crate::modules::winpe_shell::rust_tools::fmt_bytes_short;
            crate::ui::theme::step_header(
                ui,
                5,
                p.purple,
                "Phân Tích Dung Lượng (NTFS $MFT Siêu tốc) & Tìm File Trùng SHA-256",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if !self.winpe_shell.is_busy() {
                    if apple_button(ui, "Quét Dung Lượng Thư Mục Hiện Tại", p.blue).clicked()
                    {
                        self.winpe_shell.start_disk_usage_scan_async();
                    }
                    if apple_button(ui, "Tìm File Trùng (SHA-256)", p.purple).clicked() {
                        self.winpe_shell.start_duplicate_scan_async();
                    }
                }
            });
            let (total_b, top_items) = self.winpe_shell.disk_usage_snapshot();
            if !top_items.is_empty() {
                ui.add_space(4.0);
                ui.small(format!("Tổng quét được: {}", fmt_bytes_short(total_b)));
                for item in top_items.iter().take(8) {
                    let frac = if total_b > 0 {
                        (item.size_bytes as f32 / total_b as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    ui.horizontal(|ui| {
                        let tag = if item.is_dir { "[DIR]" } else { "[FILE]" };
                        ui.allocate_ui(egui::vec2(190.0, 18.0), |ui| {
                            apple_progress(
                                ui,
                                frac,
                                p.blue,
                                Some(&fmt_bytes_short(item.size_bytes)),
                            );
                        });
                        ui.monospace(format!("{tag} {} ({} file)", item.name, item.file_count));
                    });
                }
            }
            let (reclaim_b, dup_groups) = self.winpe_shell.dup_groups_snapshot();
            if !dup_groups.is_empty() {
                ui.separator();
                ui.small(format!(
                    "File trùng lặp: {} nhóm · Có thể giải phóng {}",
                    dup_groups.len(),
                    fmt_bytes_short(reclaim_b)
                ));
                for grp in dup_groups.iter().take(5) {
                    ui.monospace(format!(
                        "• [{} · #{}] {} bản: {}",
                        fmt_bytes_short(grp.size_bytes),
                        grp.sha256_short,
                        grp.files.len(),
                        grp.files
                            .iter()
                            .take(2)
                            .map(|f| f.display().to_string())
                            .collect::<Vec<_>>()
                            .join("  ==  ")
                    ));
                }
            }
        });

        ui.add_space(6.0);
        crate::ui::theme::status_banner(ui, &self.winpe_shell.status(), p.teal);
    }

    pub fn ui_pro_diag(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = palette(self.dark_mode);
        crate::ui::theme::apple_page_header(
            ui,
            "⚡",
            p.blue,
            self.lang.tr(
                "Phòng Lab Chẩn Đoán Chuyên Sâu",
                "Pro Hardware Diagnostics Lab",
            ),
            self.lang.tr(
                "MAIN · CPU · VGA 3D · RAM · SSD SMART · Nguồn PSU · Nhiệt độ · Mạng gping",
                "MAIN · CPU · 3D GPU · RAM · SSD SMART · PSU Load · Thermals · Network gping",
            ),
            if self.pro_diag.psu_combo_active || self.pro_diag.gpu_stress_active {
                Some((self.lang.tr("ĐANG TẢI", "LOADING"), p.orange))
            } else {
                Some(("OFFLINE LAB", p.green))
            },
        );
        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                1,
                p.orange,
                "Test Nguồn (PSU) & Tản Nhiệt Tổng Lực (CPU 100% + VGA 3D + RAM)",
            );
            let th = self.pro_diag.thermal_snapshot();
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if self.pro_diag.psu_combo_active {
                    let stop_btn = egui::Button::new(
                        egui::RichText::new(format!(
                            "Dừng Test PSU & Tản ({}s)",
                            self.pro_diag.psu_elapsed_secs()
                        ))
                        .strong()
                        .color(egui::Color32::WHITE),
                    )
                    .fill(p.red);
                    if ui.add(stop_btn).clicked() {
                        self.pro_diag.psu_combo_active = false;
                        self.pro_diag.psu_combo_start = None;
                        self.pro_diag.gpu_stress_active = false;
                        self.pro_diag.gpu_start = None;
                        self.stress.stop_cpu();
                    }
                } else {
                    let start_btn = egui::Button::new(
                        egui::RichText::new("Bật Tải Tổng Lực (PSU + Tản nhiệt)")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(p.orange);
                    if ui.add(start_btn).clicked() {
                        self.pro_diag.psu_combo_active = true;
                        self.pro_diag.psu_combo_start = Some(Instant::now());
                        self.pro_diag.gpu_extreme_mode = true;
                        self.pro_diag.gpu_stress_active = true;
                        self.pro_diag.gpu_start = Some(Instant::now());
                        self.stress.duration_limit_secs = 0;
                        self.stress.start_cpu();
                    }
                }
                if let Some(temp_c) = th.current_c {
                    let t_col = if temp_c > 82.0 {
                        p.red
                    } else if temp_c > 65.0 {
                        p.orange
                    } else {
                        p.green
                    };
                    crate::ui::theme::apple_progress_sized(
                        ui,
                        220.0,
                        (temp_c / 100.0).clamp(0.05, 1.0),
                        t_col,
                        Some(&format!("{:.0}°C (Peak {:.0}°C)", temp_c, th.peak_c)),
                    );
                } else {
                    ui.label(format!("Nhiệt độ hệ thống: {}", th.note));
                }
            });
            ui.label(
                egui::RichText::new(
                    "Mẹo thợ: Chạy 5–10 phút để ép PSU kéo dòng tối đa. Nếu máy tự sập nguồn -> lỗi PSU; nếu nhiệt vượt 90°C nhanh -> kiểm tra keo tản / bơm AIO / quạt.",
                )
                .small()
                .weak(),
            );
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            let sw_renderer_note = self.gpu_shader.as_ref().and_then(|s| {
                s.lock().ok().and_then(|g| {
                    if g.is_software_renderer {
                        Some(g.renderer_name.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(ref sw_name) = sw_renderer_note {
                ui.colored_label(
                    p.orange,
                    format!(
                        "CẢNH BÁO: Đang dùng Software OpenGL ({sw_name}) — bài test đang chạy trên CPU, không tải GPU phần cứng!"
                    ),
                );
            }
            let shader_tag = if self.gpu_shader.is_some() {
                "GLSL Hardware Shader (100% GPU Core)"
            } else {
                "Chế độ đồ họa cơ bản (WinPE)"
            };
            ui.strong(format!(
                "2. Test VGA / GPU – {shader_tag} · Nhiệt độ · Công suất Watt · Quạt"
            ));
            let gt = self.pro_diag.gpu_telemetry();
            if gt.available {
                ui.label(
                    egui::RichText::new(format!(
                        "{}  |  Nhiệt: {:.0}°C (Đỉnh {:.0}°C)  ·  Tải GPU: {}%  ·  Công suất: {:.1}W / {:.0}W  ·  Quạt: {}%  ·  VRAM: {}/{} MB  ·  Xung: {} MHz",
                        gt.name,
                        gt.temp_c,
                        gt.peak_temp_c,
                        gt.load_pct,
                        gt.power_w,
                        gt.power_limit_w,
                        gt.fan_pct,
                        gt.vram_used_mb,
                        gt.vram_total_mb,
                        gt.clock_mhz
                    ))
                    .strong()
                    .color(if gt.temp_c >= 85.0 { p.red } else { p.blue }),
                );
            }
            crate::ui::theme::hwrap(ui, &mut |ui| {
                let lbl = if self.pro_diag.gpu_stress_active {
                    format!("Dừng VGA Stress ({}s)", self.pro_diag.gpu_elapsed_secs())
                } else {
                    "Chạy VGA Stress GLSL".to_string()
                };
                if ui.button(lbl).clicked() {
                    self.pro_diag.toggle_gpu_stress();
                }
                ui.checkbox(
                    &mut self.pro_diag.gpu_extreme_mode,
                    "Tải Cực Đại 100% TDP (140-step Raymarching + VRAM)",
                );
                if self.pro_diag.gpu_extreme_mode {
                    crate::ui::theme::lbl(ui, "VRAM:");
                    ui.add(
                        egui::DragValue::new(&mut self.gpu_vram_target_mb)
                            .range(0..=1024)
                            .speed(16)
                            .suffix(" MB"),
                    );
                }
                if self.pro_diag.gpu_stress_active {
                    ui.strong(format!(
                        "FPS: {:.1}  ·  Frame: {:.2} ms",
                        self.pro_diag.gpu_fps, self.pro_diag.gpu_frame_ms
                    ));
                }
            });

            if self.pro_diag.gpu_stress_active {
                self.pro_diag.tick_gpu_frame();
                let gpu_w = ui.available_width().clamp(320.0, 760.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(gpu_w, 230.0), egui::Sense::hover());
                if let Some(shader) = &self.gpu_shader {
                    let shader_arc = Arc::clone(shader);
                    let time_secs = self.pro_diag.gpu_phase;
                    let extreme = self.pro_diag.gpu_extreme_mode;
                    let vram_mb = self.gpu_vram_target_mb;
                    let cb = egui::PaintCallback {
                        rect,
                        callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                            if let Ok(mut r) = shader_arc.lock() {
                                r.paint(painter.gl(), time_secs, extreme, vram_mb);
                            }
                        })),
                    };
                    ui.painter().add(cb);
                } else {
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 10.0, p.canvas_bg);
                    let cx = rect.center().x;
                    let cy = rect.center().y;
                    let t = self.pro_diag.gpu_phase;
                    for r_i in 0..24 {
                        let u = (r_i as f32 / 24.0) * std::f32::consts::TAU + t * 0.4;
                        let stroke = egui::Stroke::new(1.2_f32, p.blue);
                        let mut prev: Option<egui::Pos2> = None;
                        for s_i in 0..=20 {
                            let v = (s_i as f32 / 20.0) * std::f32::consts::TAU + t;
                            let x3 = (60.0 + 26.0 * v.cos()) * u.cos();
                            let y3 = (60.0 + 26.0 * v.cos()) * u.sin();
                            let z3 = 26.0 * v.sin();
                            let rx = x3 * t.cos() - z3 * t.sin();
                            let rz = x3 * t.sin() + z3 * t.cos() + 180.0;
                            let scale = 220.0 / rz.max(40.0);
                            let pt = egui::pos2(cx + rx * scale * 1.4, cy + y3 * scale * 0.85);
                            if let Some(p0) = prev {
                                painter.line_segment([p0, pt], stroke);
                            }
                            prev = Some(pt);
                        }
                    }
                }
            }
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(
                ui,
                "3. Chấm Điểm Hiệu Năng CPU (Đơn nhân / Đa nhân) & Băng thông RAM (GB/s)",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if self.pro_diag.is_benching_cpu_ram() {
                    ui.spinner();
                    crate::ui::theme::lbl(ui, "Đang chấm điểm...");
                } else if crate::ui::theme::btn(ui, "Chấm điểm CPU & RAM (~2 giây)") {
                    self.pro_diag
                        .start_cpu_ram_bench(self.probe.snapshot.cpu_threads);
                }
            });
            crate::ui::theme::status_banner(ui, &self.pro_diag.bench_status(), p.blue);
        });

        ui.add_space(8.0);

        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::step_header(
                ui,
                4,
                p.blue,
                "Kiểm tra MAIN · BIOS · TPM 2.0 · Secure Boot · Lỗi Driver (Code 43/28) · USB · Camera/Mic",
            );
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if self.pro_diag.is_scanning_main() {
                    ui.spinner();
                    crate::ui::theme::lbl(ui, "Đang quét...");
                } else if crate::ui::theme::btn(ui, "Quét MAIN & Lỗi Driver") {
                    self.pro_diag.start_main_driver_scan();
                }
                if self.pro_diag.is_installing_drivers() {
                    ui.spinner();
                    crate::ui::theme::lbl(ui, "Đang tải & cài driver Microsoft...");
                } else if ui
                    .button("Tự cài Driver thiếu (Microsoft Update)")
                    .clicked()
                {
                    self.pro_diag.start_auto_install_drivers();
                }
            });
            crate::ui::theme::status_banner(ui, &self.pro_diag.driver_install_status(), p.teal);
            copyable_log(ui, "main_log", &self.pro_diag.main_report());
        });

        ui.add_space(8.0);

        let dark_mode = self.dark_mode;
        let draw_smart = |ui: &mut egui::Ui, pro_diag: &crate::modules::pro_diag::ProDiagState| {
            apple_card(dark_mode).show(ui, |ui| {
                ui.strong(
                    "5. Sức khỏe SMART SSD/HDD Pro (HD Sentinel Style: % Sức khỏe · Nhiệt · Mòn)",
                );
                if pro_diag.is_scanning_smart() {
                    ui.spinner();
                } else if crate::ui::theme::btn(ui, "Quét SMART SSD/HDD") {
                    pro_diag.start_smart_scan();
                }
                for card in pro_diag.smart_cards() {
                    let h_col = if card.health_pct >= 80 {
                        p.green
                    } else if card.health_pct >= 50 {
                        p.orange
                    } else {
                        p.red
                    };
                    ui.add_space(4.0);
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        ui.strong(&card.name);
                        if let Some(t) = card.temp_c {
                            let t_col = if t >= 60 {
                                p.red
                            } else if t >= 50 {
                                p.orange
                            } else {
                                p.blue
                            };
                            ui.label(egui::RichText::new(format!("{t}°C")).strong().color(t_col));
                        }
                        if let Some(h) = card.power_on_hours {
                            ui.label(egui::RichText::new(format!("· {h} giờ")).small().weak());
                        }
                    });
                    apple_progress(
                        ui,
                        card.health_pct as f32 / 100.0,
                        h_col,
                        Some(&format!("{}%", card.health_pct)),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · Lỗi: {}",
                            card.status_label, card.error_note
                        ))
                        .small()
                        .weak(),
                    );
                }
                copyable_log(ui, "smart_log", &pro_diag.smart_report());
            });
        };
        let draw_net_bat =
            |ui: &mut egui::Ui, pro_diag: &mut crate::modules::pro_diag::ProDiagState| {
                apple_card(dark_mode).show(ui, |ui| {
                    crate::ui::theme::strong(
                        ui,
                        "6. Test Mạng LAN / Wi-Fi & Sức khỏe Pin Laptop (Độ chai · Chu kỳ sạc)",
                    );
                    crate::ui::theme::hwrap(ui, &mut |ui| {
                        if pro_diag.is_scanning_net() {
                            ui.spinner();
                        } else {
                            if crate::ui::theme::btn(ui, "Kiểm tra Mạng LAN/Wi-Fi") {
                                pro_diag.start_network_test();
                            }
                            if crate::ui::theme::btn(ui, "Biểu đồ Ping (gping)") {
                                pro_diag.start_gping_sweep_async();
                            }
                        }
                        labeled_input(ui, "Host:", &mut pro_diag.ping_target, 96.0);
                        if pro_diag.is_scanning_battery() {
                            ui.spinner();
                        } else if crate::ui::theme::btn(ui, "Kiểm tra Pin Laptop") {
                            pro_diag.start_battery_scan();
                        }
                    });
                    let samples = pro_diag.ping_samples();
                    if !samples.is_empty() {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width().max(180.0), 54.0),
                            egui::Sense::hover(),
                        );
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(rect, 8.0, p.canvas_bg);
                        painter.rect_stroke(rect, 8.0, p.card_stroke);
                        let grid_col = egui::Color32::from_rgba_unmultiplied(140, 140, 155, 26);
                        for frac in [0.33_f32, 0.66_f32] {
                            let gy = rect.bottom() - frac * rect.height();
                            painter.line_segment(
                                [
                                    egui::pos2(rect.left() + 4.0, gy),
                                    egui::pos2(rect.right() - 4.0, gy),
                                ],
                                egui::Stroke::new(1.0_f32, grid_col),
                            );
                        }
                        let max_ms = samples.iter().flatten().copied().fold(20.0f32, f32::max);
                        let n = samples.len().max(1) as f32;
                        let bw = (rect.width() - 8.0) / n;
                        let mut last_dot: Option<(egui::Pos2, egui::Color32)> = None;
                        for (i, s) in samples.iter().enumerate() {
                            let x0 = rect.left() + 4.0 + i as f32 * bw;
                            let (h, col) = match s {
                                Some(ms) => {
                                    let frac = (*ms / max_ms).clamp(0.08, 1.0);
                                    let c = if *ms <= 40.0 {
                                        p.green
                                    } else if *ms <= 120.0 {
                                        p.orange
                                    } else {
                                        p.red
                                    };
                                    (frac * (rect.height() - 10.0), c)
                                }
                                None => (rect.height() - 10.0, p.red),
                            };
                            let bar = egui::Rect::from_min_max(
                                egui::pos2(x0, rect.bottom() - 4.0 - h),
                                egui::pos2((x0 + bw - 2.0).max(x0 + 2.0), rect.bottom() - 4.0),
                            );
                            painter.rect_filled(
                                bar,
                                2.5,
                                egui::Color32::from_rgba_unmultiplied(
                                    col.r(),
                                    col.g(),
                                    col.b(),
                                    195,
                                ),
                            );
                            last_dot = Some((egui::pos2(bar.center().x, bar.top()), col));
                        }
                        if let Some((pt, col)) = last_dot {
                            painter.circle_filled(
                                pt,
                                4.5,
                                egui::Color32::from_rgba_unmultiplied(
                                    col.r(),
                                    col.g(),
                                    col.b(),
                                    80,
                                ),
                            );
                            painter.circle_filled(pt, 2.5, col);
                        }
                    }
                    copyable_log(ui, "battery_log", &pro_diag.battery_report());
                    copyable_log(ui, "net_log", &pro_diag.net_report());
                });
            };
        if ui.available_width() >= 740.0 {
            ui.columns(2, |cols| {
                draw_smart(&mut cols[0], &self.pro_diag);
                draw_net_bat(&mut cols[1], &mut self.pro_diag);
            });
        } else {
            draw_smart(ui, &self.pro_diag);
            ui.add_space(8.0);
            draw_net_bat(ui, &mut self.pro_diag);
        }

        ui.add_space(8.0);
        // 7) Repair-Shop Screen Dead-Pixel (RGBW Fullscreen) & Interactive Keyboard Tester
        show_card(ui, self.dark_mode, &mut |ui| {
            crate::ui::theme::strong(
                ui,
                "7. Test Phần Cứng Nhanh Tại Quầy (Điểm Chết Màn Hình RGBW · Liệt Phím)",
            );
            ui.add_space(4.0);
            crate::ui::theme::hwrap(ui, &mut |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Test Điểm Chết Màn Hình (RGBW)")
                                .color(egui::Color32::WHITE),
                        )
                        .fill(p.blue),
                    )
                    .clicked()
                {
                    self.pro_diag.dead_pixel_color_idx = Some(0);
                }
                let kbd_lbl = if self.pro_diag.kbd_test_active {
                    "Đang nghe phím (Bấm để dừng)"
                } else {
                    "Bật Test Bàn Phím"
                };
                if ui.button(kbd_lbl).clicked() {
                    self.pro_diag.kbd_test_active = !self.pro_diag.kbd_test_active;
                }
                if !self.pro_diag.tested_keys.is_empty()
                    && crate::ui::theme::btn(ui, "Xóa phím đã test")
                {
                    self.pro_diag.tested_keys.clear();
                }
                ui.label(
                    egui::RichText::new(format!(
                        "Đã nhận: {} phím",
                        self.pro_diag.tested_keys.len()
                    ))
                    .strong()
                    .color(p.green),
                );
            });

            if self.pro_diag.kbd_test_active {
                ui.input(|i| {
                    for ev in &i.events {
                        if let egui::Event::Key {
                            key, pressed: true, ..
                        } = ev
                        {
                            let name = format!("{key:?}");
                            if !self.pro_diag.tested_keys.contains(&name) {
                                self.pro_diag.tested_keys.push(name);
                            }
                        }
                    }
                });
                ui.add_space(4.0);
                crate::ui::theme::hwrap(ui, &mut |ui| {
                    for k in &self.pro_diag.tested_keys {
                        status_pill(ui, k, p.green);
                    }
                });
            }
        });

        // Fullscreen Dead-Pixel Overlay (click / Space to cycle, Esc / right-click to exit)
        if let Some(idx) = self.pro_diag.dead_pixel_color_idx {
            let colors = [
                (egui::Color32::RED, "ĐỎ (RED)"),
                (egui::Color32::GREEN, "XANH LÁ (GREEN)"),
                (egui::Color32::BLUE, "XANH DƯƠNG (BLUE)"),
                (egui::Color32::WHITE, "TRẮNG (WHITE)"),
                (egui::Color32::BLACK, "ĐEN (BLACK)"),
            ];
            let (bg, name) = colors[idx % colors.len()];
            let screen = ui.ctx().screen_rect();
            egui::Area::new(egui::Id::new("khc_dead_pixel_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(ui.ctx(), |ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(screen.size(), egui::Sense::click());
                    ui.painter().rect_filled(rect, 0.0, bg);
                    let txt_col = if bg == egui::Color32::WHITE {
                        egui::Color32::BLACK
                    } else {
                        egui::Color32::WHITE
                    };
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.top() + 28.0),
                        egui::Align2::CENTER_TOP,
                        format!(
                            "TEST ĐIỂM CHẾT MÀN HÌNH: {name} — Bấm chuột trái / Space để đổi màu · Chuột phải / ESC để thoát"
                        ),
                        egui::FontId::proportional(15.0),
                        txt_col,
                    );
                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    let spc = ui.input(|i| i.key_pressed(egui::Key::Space));
                    if esc || resp.secondary_clicked() {
                        self.pro_diag.dead_pixel_color_idx = None;
                    } else if spc || resp.clicked() {
                        self.pro_diag.dead_pixel_color_idx = Some((idx + 1) % colors.len());
                    }
                });
        }
    }
}
