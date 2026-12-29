use super::*;
use modules::sysinfo_probe::DiskSnapshot;
use std::path::PathBuf;
use std::time::Duration;

#[test]
fn longest_matching_disk_prefers_specific_mount_over_root() {
    let disks = vec![
        DiskSnapshot {
            name: "root".into(),
            mount_point: "/".into(),
            file_system: "apfs".into(),
            kind: "SSD".into(),
            total_gb: 500.0,
            free_gb: 100.0,
        },
        DiskSnapshot {
            name: "usb".into(),
            mount_point: "/Volumes/USB".into(),
            file_system: "exfat".into(),
            kind: "Removable".into(),
            total_gb: 64.0,
            free_gb: 12.5,
        },
    ];
    assert_eq!(
        longest_matching_disk_free_gb("/Volumes/USB/test.tmp", &disks),
        Some(12.5)
    );
}

#[test]
fn headless_self_test_passes_cleanly() {
    run_headless_self_test().expect("headless self-test should pass");
}

fn new_headless_app_for_test() -> KhcBootApp {
    let mut app = KhcBootApp::init_with_saved(
        Some(AppSettings {
            dark_mode: true,
            technician_name: "KTV-01".into(),
            report_dir: std::env::temp_dir().to_string_lossy().into_owned(),
            iso_repo_dir: std::env::temp_dir().to_string_lossy().into_owned(),
            auto_update: false,
            ui_zoom: 1.0,
            lang: ui::i18n::Lang::Vi,
            pro_mode: true,
            accent_idx: 0,
            sidebar_collapsed: false,
            http_proxy: String::new(),
        }),
        None,
    );
    app.usb_boot
        .physical_usbs
        .push(modules::usb_boot::PhysicalUsbDisk {
            disk_number: 2,
            name: "KHC Test USB 32GB".into(),
            size_gb: 32.0,
            style: "MBR".into(),
            letters: "E:".into(),
        });
    app.usb_boot
        .usb_drives
        .push(modules::usb_boot::UsbDriveInfo {
            letter: "E:".into(),
            label: "KHC-BOOT-DATA".into(),
            fs: "NTFS".into(),
            free_gb: 24.5,
            total_gb: 30.0,
            is_boot_usb: true,
        });
    app.usb_boot.usb_isos.push(modules::usb_boot::IsoFileEntry {
        name: "KHC-Boot-Live.iso".into(),
        full_path: PathBuf::from("E:\\ISO\\KHC-Boot-Live.iso"),
        size_gb: 0.74,
    });
    app.usb_boot
        .repo_isos
        .push(modules::usb_boot::IsoFileEntry {
            name: "Win11_24H2.iso".into(),
            full_path: PathBuf::from("Win11_24H2.iso"),
            size_gb: 5.4,
        });
    app.offline_win.detected_linux_parts = vec!["/dev/nvme0n1p3 200G ntfs Windows".into()];
    app.offline_win.seed_test_ui_data();
    app.pro_diag.seed_test_ui_data();
    app.partition_pro.seed_test_ui_data();
    app.forensics.seed_test_ui_data();
    app.winpe_shell.seed_test_ui_data();
    app.customer_name = "Khach Test".into();
    app.device_serial = "SN-TEST-001".into();
    app.report_notes = "Headless UI render test".into();
    app.report_status = "Ready".into();
    app
}

#[test]
fn headless_egui_renders_all_15_tabs_in_dark_and_light_modes_without_panic() {
    let _mock_lock = modules::platform::lock_test_cmd_mock();
    modules::platform::set_test_cmd_mock(|_, _| {
        Ok(modules::platform::make_mock_output(true, "", ""))
    });
    let icon = build_app_window_icon();
    assert_eq!(icon.width, 32);
    assert_eq!(icon.height, 32);
    assert_eq!(icon.rgba.len(), 32 * 32 * 4);

    let all_tabs = [
        Tab::Launcher,
        Tab::WinPeShell,
        Tab::Report,
        Tab::ProDiag,
        Tab::Hardware,
        Tab::Stress,
        Tab::Disk,
        Tab::Peripherals,
        Tab::Partition,
        Tab::Forensics,
        Tab::OfflineWin,
        Tab::NetDeploy,
        Tab::Downloader,
        Tab::UsbBoot,
        Tab::Rescue,
    ];

    let mut app = new_headless_app_for_test();
    let ctx = egui::Context::default();
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        ..Default::default()
    };

    // Seed rich UI states so every conditional panel/table renders cleanly
    let _default_app = KhcBootApp::init_with_saved(None, None);
    app.last_report_html = Some("KHC_Report_Test.html".into());
    app.stress.throttling_detected = true;
    app.probe.snapshot.cpu_usage_pct = 92.0;
    app.probe.snapshot.ram_used_gb = 15.0;
    app.probe.snapshot.ram_total_gb = 16.0;
    app.peripherals.record_left_click();
    app.peripherals.record_left_click();
    app.peripherals.record_right_click();
    app.peripherals.record_right_click();
    app.peripherals.scroll_ticks = 3;
    app.winpe_shell.entries = (0..205)
        .map(|i| modules::winpe_shell::FileEntry {
            name: if i == 0 {
                "Users".into()
            } else {
                format!("hop_dong_{i}.docx")
            },
            path: std::env::temp_dir().join(format!("f_{i}")),
            is_dir: i == 0,
            size_bytes: if i == 0 { 0 } else { 20480 },
        })
        .collect();
    app.winpe_shell.copy_source = Some(std::env::temp_dir().join("hop_dong_1.docx"));

    for dark in [true, false] {
        app.dark_mode = dark;
        app.is_admin = dark;
        app.probe.snapshot.cpu_usage_pct = if dark { 92.0 } else { 35.0 };
        app.probe.snapshot.ram_total_gb = if dark { 16.0 } else { 0.0 };
        apply_app_style(&ctx, dark);
        app.usb_boot.seed_test_ui_data(
            dark,
            if dark { Some(0.55) } else { None },
            if dark {
                "HOÀN TẤT 100%"
            } else {
                "CHẶN AN TOÀN"
            },
        );
        app.forensics.set_test_busy(dark);
        app.winpe_shell.set_test_busy(dark);
        app.net_deploy.lan_clone_status = if dark {
            "Đã tạo deploy-partclone.sh".into()
        } else {
            String::new()
        };
        app.pro_diag.gpu_stress_active = dark;
        app.pro_diag.gpu_extreme_mode = dark;
        app.pro_diag.psu_combo_active = dark;
        app.pro_diag.psu_combo_start = if dark { Some(Instant::now()) } else { None };
        app.usb_boot.pending_delete_idx = if dark { Some(0) } else { None };
        app.winpe_shell.pending_power_action = if dark { Some(true) } else { None };
        app.quick_pass = if dark {
            QuickPassStage::RunningAll
        } else {
            QuickPassStage::Done
        };
        app.peripherals.record_key("A".into());
        app.peripherals.record_trail_point(egui::pos2(10.0, 20.0));
        app.peripherals.record_trail_point(egui::pos2(40.0, 50.0));
        app.stress.push_cpu_sample(45.0);
        app.stress.push_cpu_sample(82.0);
        app.stress.push_freq_sample(3800);
        app.launcher.tools.push(modules::launcher::CustomTool {
            name: "SampleTool".into(),
            path: PathBuf::from("SampleTool.exe"),
        });
        app.last_refresh = Instant::now() - Duration::from_secs(2);
        for tab in all_tabs {
            app.active_tab = tab;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                app.render_app_frame(ctx);
            });
        }
    }

    // Cycle PartitionPro selected_part_idx across EFI (0), OS (1), Unallocated (2)
    app.active_tab = Tab::Partition;
    for part_idx in [0usize, 1, 2] {
        app.partition_pro.selected_part_idx = part_idx;
        let _ = ctx.run(raw_input.clone(), |ctx| {
            app.render_app_frame(ctx);
        });
    }

    // Simulate Peripherals keyboard + modifier events
    app.active_tab = Tab::Peripherals;
    let mut kb_input = raw_input.clone();
    kb_input.modifiers = egui::Modifiers {
        alt: true,
        ctrl: true,
        shift: true,
        mac_cmd: true,
        command: true,
    };
    kb_input.events.push(egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: kb_input.modifiers,
    });
    let _ = ctx.run(kb_input, |ctx| {
        app.render_app_frame(ctx);
    });
    assert!(app.peripherals.pressed_keys.contains("Shift"));
    assert!(app.peripherals.pressed_keys.contains("Ctrl"));

    // Hover & scroll over the mouse sensor pad in Peripherals tab
    for (y, dy) in [
        (420.0_f32, 1.0_f32),
        (480.0, -1.0),
        (540.0, 1.0),
        (600.0, -1.0),
    ] {
        let mut mv = raw_input.clone();
        mv.events
            .push(egui::Event::PointerMoved(egui::pos2(500.0, y)));
        mv.events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, dy),
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(mv, |ctx| {
            app.render_app_frame(ctx);
        });
    }

    // Regression guard (Lesson #40/#41): verify responsive narrow viewport (720x540) across key tabs
    let narrow_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(720.0, 540.0),
        )),
        ..Default::default()
    };
    for tab in [
        Tab::Launcher,
        Tab::NetDeploy,
        Tab::UsbBoot,
        Tab::Forensics,
        Tab::Partition,
        Tab::OfflineWin,
    ] {
        app.active_tab = tab;
        let _ = ctx.run(narrow_input.clone(), |ctx| {
            app.render_app_frame(ctx);
        });
    }

    // Exercise Command Palette Ctrl+K open & Esc close
    let mut cmd_k = raw_input.clone();
    cmd_k.modifiers = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    cmd_k.events.push(egui::Event::Key {
        key: egui::Key::K,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: cmd_k.modifiers,
    });
    let _ = ctx.run(cmd_k, |ctx| {
        app.render_app_frame(ctx);
    });
    assert!(app.cmd_palette_open);
    let mut esc_k = raw_input.clone();
    esc_k.events.push(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = ctx.run(esc_k, |ctx| {
        app.render_app_frame(ctx);
    });
    assert!(!app.cmd_palette_open);

    // Exercise keyboard shortcuts Ctrl+1..9 and drag-and-drop (.iso + directories on each tab)
    modules::platform::set_test_cmd_mock(|_, _| {
        Ok(modules::platform::make_mock_output(true, "", ""))
    });
    let drop_empty_dir = std::env::temp_dir().join(format!("khc_drop_dir_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&drop_empty_dir);
    for key in [
        egui::Key::Num1,
        egui::Key::Num2,
        egui::Key::Num3,
        egui::Key::Num4,
        egui::Key::Num5,
        egui::Key::Num6,
        egui::Key::Num7,
        egui::Key::Num8,
        egui::Key::Num9,
    ] {
        let mut sc = raw_input.clone();
        sc.modifiers.command = true;
        sc.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: sc.modifiers,
        });
        let _ = ctx.run(sc, |ctx| {
            app.handle_shortcuts_and_drops(ctx);
        });
    }
    for drop_tab in [
        Tab::WinPeShell,
        Tab::Disk,
        Tab::UsbBoot,
        Tab::Report,
        Tab::Rescue,
        Tab::Launcher,
    ] {
        app.active_tab = drop_tab;
        let mut dr = raw_input.clone();
        dr.dropped_files.push(egui::DroppedFile {
            path: Some(drop_empty_dir.clone()),
            ..Default::default()
        });
        let _ = ctx.run(dr, |ctx| {
            app.handle_shortcuts_and_drops(ctx);
        });
    }
    let _ = std::fs::remove_dir_all(&drop_empty_dir);
    let mut iso_drop = raw_input.clone();
    iso_drop.dropped_files.push(egui::DroppedFile {
        path: Some(PathBuf::from("Win11_Test.iso")),
        ..Default::default()
    });
    let _ = ctx.run(iso_drop, |ctx| {
        app.handle_shortcuts_and_drops(ctx);
    });
    assert_eq!(app.active_tab, Tab::NetDeploy);

    // Render full-screen display tester overlay (Solid, 256-step Gradient, 144Hz Ghosting + Space/ESC)
    app.peripherals.screen_test_active = true;
    for mode in [0, 6, 7] {
        app.peripherals.screen_color_idx = mode;
        let mut sp = raw_input.clone();
        sp.events.push(egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(sp, |ctx| {
            app.render_app_frame(ctx);
        });
    }
    let mut esc = raw_input.clone();
    esc.events.push(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = ctx.run(esc, |ctx| {
        app.render_screen_overlay(ctx);
    });
    assert!(!app.peripherals.screen_test_active);

    // Exercise export_current_report + active CPU stress UI branch
    let rep_dir = std::env::temp_dir().join(format!("khc_rep_ui_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&rep_dir);
    app.report_dir = rep_dir.to_string_lossy().into_owned();
    app.export_current_report();
    assert!(app.last_report_html.is_some());
    let _ = std::fs::remove_dir_all(&rep_dir);

    app.active_tab = Tab::Stress;
    app.stress.ram_test_mb = 4;
    app.stress.start_cpu();
    app.stress.start_ram_test_async();
    let _ = ctx.run(raw_input.clone(), |ctx| {
        app.render_app_frame(ctx);
    });
    app.stress.cancel_ram_test();
    app.stress.stop_cpu();

    // Exercise start_quick_pass (mocked subprocesses + non-existent disk_bench dir) and immediate cancel
    app.disk_bench.target_dir = "Z:\\khc_qp_none".into();
    app.start_quick_pass();
    app.stress.start_cpu();
    app.tick_quick_pass(); // still busy branch
    app.stress.cancel_ram_test();
    app.stress.stop_cpu();
    for _ in 0..40 {
        if !app.stress.is_ram_running() && !app.disk_bench.is_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    // Exercise handle_shortcuts_and_drops with non-ISO file & extensionless file (no-op branches)
    let mut drop_txt = raw_input.clone();
    drop_txt.dropped_files.push(egui::DroppedFile {
        path: Some(std::path::PathBuf::from("C:\\temp\\notes.txt")),
        ..Default::default()
    });
    drop_txt.dropped_files.push(egui::DroppedFile {
        path: Some(std::path::PathBuf::from("C:\\temp\\README")),
        ..Default::default()
    });
    let _ = ctx.run(drop_txt, |ctx| {
        app.handle_shortcuts_and_drops(ctx);
    });

    // Clear synthetic busy flags so tick_quick_pass transitions to Done
    app.usb_boot.seed_test_ui_data(false, None, "Sẵn sàng");
    app.forensics.set_test_busy(false);
    app.winpe_shell.set_test_busy(false);

    // Render empty-state branches on UsbBoot, Launcher, Partition, NetDeploy
    app.usb_boot.physical_usbs.clear();
    app.usb_boot.usb_drives.clear();
    app.usb_boot.repo_isos.clear();
    app.usb_boot.usb_isos.clear();
    app.launcher.tools.clear();
    app.launcher.last_status = "Lỗi demo".into();
    for empty_tab in [Tab::UsbBoot, Tab::Launcher] {
        app.active_tab = empty_tab;
        let _ = ctx.run(raw_input.clone(), |ctx| {
            app.render_app_frame(ctx);
        });
    }

    // Wait for all mocked Quick Pass workers to settle (slower Azure CI runners may take >4s for disk_bench)
    for _ in 0..1500 {
        let still_busy = app.probe.is_wmi_running()
            || app.pro_diag.is_scanning_main()
            || app.pro_diag.is_scanning_smart()
            || app.pro_diag.is_scanning_battery()
            || app.pro_diag.is_scanning_net()
            || app.stress.is_ram_running()
            || app.disk_bench.is_running()
            || app.stress.is_running();
        if !still_busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    // Exercise tick_quick_pass transition cleanly
    app.quick_pass = QuickPassStage::RunningAll;
    app.tick_quick_pass();
    assert_eq!(app.quick_pass, QuickPassStage::Done);
    assert_eq!(app.active_tab, Tab::Report);
    modules::platform::clear_test_cmd_mock();

    // Exercise settings round-trip, on_exit(None), free_gb_for_path
    use eframe::App as _;
    app.on_exit(None);
    if let Some(s) = load_settings() {
        save_settings(&s);
    }
    let _ = app.free_gb_for_path("C:\\");
}

#[test]
fn headless_egui_clicks_all_interactive_buttons_across_15_tabs() {
    let _mock_lock = modules::platform::lock_test_cmd_mock();
    modules::platform::set_test_cmd_mock(|_, _| {
        Ok(modules::platform::make_mock_output(true, "OK", ""))
    });
    let mut app = new_headless_app_for_test();
    // Safe non-existent paths so button clicks exercise guards/dispatchers without slow I/O
    app.disk_bench.target_dir = "Z:\\khc_ui_click_none".into();
    app.usb_boot.creator_iso_url = "ftp://mock".into();
    app.usb_boot.creator_iso_path = "Z:\\khc_ui_click_none.iso".into();
    app.forensics.scan_source = "Z:\\khc_ui_click_none.img".into();
    app.forensics.carve_source = "Z:\\khc_ui_click_none.img".into();
    app.forensics.mft_volume = "Z:\\khc_ui_click_none.img".into();
    app.forensics.img_source = "Z:\\khc_ui_click_none.img".into();
    app.net_deploy.http_root = "Z:\\khc_ui_click_none".into();
    app.net_deploy.tftp_root = "Z:\\khc_ui_click_none".into();
    app.winpe_shell.scan_root = "Z:\\khc_ui_click_none".into();
    app.rescue.backup_dest = "Z:\\khc_ui_click_none".into();
    app.stress.ram_test_mb = 4;
    app.last_report_html = Some("KHC_Mock.html".into());
    app.launcher.tools.push(modules::launcher::CustomTool {
        name: "MockTool".into(),
        path: PathBuf::from("Z:\\khc_ui_click_none.exe"),
    });

    fn collect_shape_centers(shape: &egui::Shape, min_x: f32, out: &mut Vec<egui::Pos2>) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_shape_centers(s, min_x, out);
                }
            }
            egui::Shape::Rect(r) => {
                let w = r.rect.width();
                let h = r.rect.height();
                let c = r.rect.center();
                if c.x >= min_x
                    && (12.0..=520.0).contains(&w)
                    && (12.0..=52.0).contains(&h)
                    && !out.iter().any(|p| p.distance(c) < 10.0)
                {
                    out.push(c);
                }
            }
            egui::Shape::Text(t) => {
                let c = t.pos + egui::vec2(18.0, 8.0);
                if c.x >= min_x && !out.iter().any(|p| p.distance(c) < 12.0) {
                    out.push(c);
                }
            }
            _ => {}
        }
    }

    let ctx = egui::Context::default();
    let raw_tall = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 3200.0),
        )),
        ..Default::default()
    };

    let all_tabs = [
        Tab::Launcher,
        Tab::WinPeShell,
        Tab::Report,
        Tab::ProDiag,
        Tab::Hardware,
        Tab::Stress,
        Tab::Disk,
        Tab::Peripherals,
        Tab::Partition,
        Tab::Forensics,
        Tab::OfflineWin,
        Tab::NetDeploy,
        Tab::Downloader,
        Tab::UsbBoot,
        Tab::Rescue,
    ];

    let mut total_clicked = 0usize;
    for pass in 0..2 {
        app.dark_mode = pass == 0;
        app.pro_diag.gpu_stress_active = pass == 1;
        app.pro_diag.psu_combo_active = pass == 1;
        app.usb_boot.pending_delete_idx = if pass == 1 { Some(0) } else { None };
        app.winpe_shell.pending_power_action = if pass == 1 { Some(true) } else { None };
        app.forensics.set_test_busy(pass == 1);
        for (tab_i, tab) in all_tabs.into_iter().enumerate() {
            app.active_tab = tab;
            app.peripherals.screen_test_active = false;
            let out = ctx.run(raw_tall.clone(), |ctx| {
                app.render_app_frame(ctx);
            });
            let mut targets: Vec<egui::Pos2> = Vec::new();
            let min_x = if tab_i == 0 { 0.0 } else { 236.0 };
            for clipped in &out.shapes {
                collect_shape_centers(&clipped.shape, min_x, &mut targets);
            }
            for pos in targets {
                app.active_tab = tab;
                app.peripherals.screen_test_active = false;
                let mut down = raw_tall.clone();
                down.events.push(egui::Event::PointerMoved(pos));
                down.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
                let _ = ctx.run(down, |ctx| {
                    app.render_app_frame(ctx);
                });
                let mut up = raw_tall.clone();
                up.events.push(egui::Event::PointerMoved(pos));
                up.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
                let _ = ctx.run(up, |ctx| {
                    app.render_app_frame(ctx);
                });
                app.stress.stop_cpu();
                app.stress.cancel_ram_test();
                app.forensics.cancel();
                app.peripherals.screen_test_active = false;
                total_clicked += 1;
            }
        }
    }
    // Also click the screen overlay itself to exercise resp.clicked() -> next_screen_color()
    app.peripherals.screen_test_active = true;
    for pressed in [true, false] {
        let mut cl = raw_tall.clone();
        let pos = egui::pos2(300.0, 300.0);
        cl.events.push(egui::Event::PointerMoved(pos));
        cl.events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(cl, |ctx| {
            app.render_screen_overlay(ctx);
        });
    }
    assert!(
        total_clicked >= 40,
        "expected >=40 clickable widgets, got {total_clicked}"
    );
    // Stop all background workers & wait briefly so zero child processes leak stdout handles
    app.stress.stop_cpu();
    app.stress.cancel_ram_test();
    app.forensics.cancel();
    for _ in 0..40 {
        let busy = app.probe.is_wmi_running()
            || app.pro_diag.is_scanning_main()
            || app.pro_diag.is_scanning_smart()
            || app.pro_diag.is_scanning_battery()
            || app.pro_diag.is_scanning_net()
            || app.disk_bench.is_running()
            || app.usb_boot.is_running()
            || app.net_deploy.is_deploy_running()
            || app.rescue.is_running()
            || app.offline_win.is_busy()
            || app.partition_pro.is_busy()
            || app.winpe_shell.is_busy()
            || app.updater.is_busy()
            || app.downloader.is_running();
        if !busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    modules::platform::clear_test_cmd_mock();
}
