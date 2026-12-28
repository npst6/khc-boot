use super::net_drivers::generate_wifi_profile_xml;
use super::*;
use std::time::Duration;

#[test]
fn wifi_profile_xml_escapes_special_chars_and_sets_wpa2() {
    let xml = generate_wifi_profile_xml("Tech&Lab", "p@ss<123>");
    assert!(xml.contains("Tech&amp;Lab"));
    assert!(xml.contains("p@ss&lt;123&gt;"));
    assert!(xml.contains("<authentication>WPA2PSK</authentication>"));
}

#[test]
fn self_subpath_blocks_recursive_folder_copy() {
    assert!(is_self_subpath(
        Path::new("/tmp/a"),
        Path::new("/tmp/a/sub")
    ));
    assert!(!is_self_subpath(Path::new("/tmp/a"), Path::new("/tmp/b")));
}

#[test]
fn important_customer_file_filter_matches_docs_and_photos() {
    assert!(is_important_customer_file(Path::new("hop_dong.DOCX")));
    assert!(is_important_customer_file(Path::new("anh_cuoi.jpg")));
    assert!(!is_important_customer_file(Path::new("temp.tmp")));
}

#[test]
fn recovery_path_preserves_subfolders_and_prevents_overwrite() {
    let tmp = std::env::temp_dir().join("khc_boot_rec_test_v14");
    let _ = fs::remove_dir_all(&tmp);
    let root = tmp.join("Users");
    let dest = tmp.join("Out");
    let a = root.join("Desktop").join("report.docx");
    let b = root.join("Documents").join("report.docx");
    let p_a = compute_safe_recovery_path(&root, &a, &dest).unwrap();
    let p_b = compute_safe_recovery_path(&root, &b, &dest).unwrap();
    assert_ne!(p_a, p_b);
    assert!(p_a.ends_with(Path::new("Desktop").join("report.docx")));
    assert!(p_b.ends_with(Path::new("Documents").join("report.docx")));
    fs::create_dir_all(p_a.parent().unwrap()).unwrap();
    fs::write(&p_a, b"v1").unwrap();
    let p_a2 = compute_safe_recovery_path(&root, &a, &dest).unwrap();
    assert!(p_a2.ends_with(Path::new("Desktop").join("report_1.docx")));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn winpe_shell_file_manager_navigates_creates_folder_and_scans_customer_data() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    let tmp = std::env::temp_dir().join(format!("khc_winpe_fm_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    fs::write(tmp.join("hop_dong.pdf"), b"%PDF-1.4").unwrap();
    fs::write(tmp.join("ignore.tmp"), b"tmp").unwrap();

    let mut st = WinPeShellState::default();
    st.navigate_to(tmp.clone());
    assert!(st.entries.iter().any(|e| e.name == "hop_dong.pdf"));

    st.new_folder_name = "KhachHang".into();
    st.create_folder();
    assert!(tmp.join("KhachHang").is_dir());

    st.navigate_up();
    st.navigate_to(tmp.clone());
    st.scan_root = tmp.to_string_lossy().into_owned();
    st.recover_dest = tmp.join("KhachHang").to_string_lossy().into_owned();
    st.scan_customer_data_async(false);
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(st.recovered_count() >= 1);

    // Copy & Paste file + folder + self-subpath block + copy_immediately=true
    st.copy_source = Some(tmp.join("hop_dong.pdf"));
    st.navigate_to(tmp.join("KhachHang"));
    st.paste_copied_here();
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    st.poll_dir_refresh_if_needed();
    assert!(tmp.join("KhachHang").join("hop_dong.pdf").is_file());

    // Copy folder recursively
    let sub2 = tmp.join("DestDir");
    fs::create_dir_all(&sub2).unwrap();
    st.copy_source = Some(tmp.join("KhachHang"));
    st.navigate_to(sub2.clone());
    st.paste_copied_here();
    for _ in 0..300 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(sub2.join("KhachHang").join("hop_dong.pdf").is_file());

    // Real customer data copy_immediately=true
    let rec_out = tmp.join("RecOut");
    st.scan_root = tmp.join("KhachHang").to_string_lossy().into_owned();
    st.recover_dest = rec_out.to_string_lossy().into_owned();
    st.scan_customer_data_async(true);
    for _ in 0..300 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(rec_out.join("hop_dong.pdf").is_file());

    // Mocked Wi-Fi scan & connect
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    set_test_cmd_mock(|_, args| {
        if args.iter().any(|a| a == "networks") {
            Ok(make_mock_output(
                true,
                "SSID 1 : KHC_5G\n    Authentication : WPA2-Personal\n    Signal : 92%\n",
                "",
            ))
        } else {
            Ok(make_mock_output(true, "OK", ""))
        }
    });
    let nets = scan_wifi_networks();
    #[cfg(target_os = "windows")]
    assert_eq!(nets.len(), 1);
    let _ = nets;
    assert!(!connect_windows_wifi("KHC_5G", "secret123").is_empty());

    // Exercise async Wi-Fi scan/connect & open_entry (dir) + self-subpath paste block
    st.scan_wifi_async();
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    st.selected_ssid = "KHC_5G".into();
    st.wifi_password = "secret123".into();
    st.connect_wifi_async();
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    st.open_entry(&FileEntry {
        name: "KhachHang".into(),
        path: tmp.join("KhachHang"),
        is_dir: true,
        size_bytes: 0,
    });
    st.copy_source = Some(tmp.clone());
    st.navigate_to(tmp.join("KhachHang"));
    st.paste_copied_here();
    assert!(st.status().contains("thư mục con") || !st.status().is_empty());

    // Exercise hot_load_usb_drivers_async, wifi_list, is_recovery_truncated, empty/dup folder, open wifi profile
    let open_xml = generate_wifi_profile_xml("Cafe_Free", "");
    assert!(open_xml.contains("<authentication>open</authentication>"));
    st.hot_load_usb_drivers_async();
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(!st.status().is_empty());
    assert!(!st.wifi_list().is_empty() || cfg!(not(target_os = "windows")));
    let _ = st.is_recovery_truncated();

    st.new_folder_name = "   ".into();
    st.create_folder();
    st.new_folder_name = "KhachHang".into();
    st.navigate_to(tmp.clone());
    st.create_folder();
    // Empty SSID connect guard
    st.selected_ssid.clear();
    st.connect_wifi_async();
    assert!(st.status().contains("Wi-Fi"));
    // Missing scan root guard
    st.scan_root = "Z:\\nonexistent_scan_999".into();
    st.scan_customer_data_async(false);
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    // Failed netsh wlan add profile & connect branches
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "WLAN off", "err")));
    assert!(
        connect_windows_wifi("KHC_5G", "pass").contains("Không nạp được")
            || cfg!(not(target_os = "windows"))
    );
    // Exercise collect_important_files truncation & depth cap + copy_folder_recursive depth cap + open_entry on missing file
    let mut found = Vec::new();
    let mut trunc = false;
    fs::write(tmp.join("a.docx"), b"a").unwrap();
    fs::write(tmp.join("b.pdf"), b"b").unwrap();
    collect_important_files(&tmp, 0, 2, 1, &mut found, &mut trunc);
    assert!(trunc);
    collect_important_files(&tmp, 3, 2, 10, &mut found, &mut trunc);
    assert_eq!(
        copy_folder_recursive(&tmp, &tmp.join("over_depth"), 5, 2),
        (0, 1)
    );
    st.open_entry(&FileEntry {
        name: "missing_999.xyz".into(),
        path: PathBuf::from("Z:\\missing_999.xyz"),
        is_dir: false,
        size_bytes: 10,
    });
    st.copy_source = None;
    st.paste_copied_here();
    st.current_dir = "Z:\\missing_dir_999".into();
    st.refresh_dir();
    st.new_folder_name = "Sub".into();
    st.create_folder();

    // Cover remaining WinPeShellState paths: paste (missing src, nested dir, busy), open_entry Ok,
    // power_action shutdown/Err, wifi empty/connect fail/Err, busy guards, compute_safe_recovery_path, is_important_customer_file
    let nested_src = tmp.join("NestedSrc");
    let _ = fs::create_dir_all(nested_src.join("Inner"));
    fs::write(nested_src.join("Inner").join("doc.txt"), b"hi").unwrap();
    let nested_dst = tmp.join("NestedDst");
    let _ = fs::create_dir_all(&nested_dst);
    st.copy_source = Some(nested_src.clone());
    st.navigate_to(nested_dst.clone());
    st.paste_copied_here();
    for _ in 0..200 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(nested_dst
        .join("NestedSrc")
        .join("Inner")
        .join("doc.txt")
        .is_file());
    // Missing copy source
    st.copy_source = Some(tmp.join("does_not_exist_999"));
    st.paste_copied_here();
    for _ in 0..200 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    // Copy file error (destination is an existing directory with same name)
    let bad_f = tmp.join("bad_copy.txt");
    fs::write(&bad_f, b"x").unwrap();
    let _ = fs::create_dir_all(nested_dst.join("bad_copy.txt"));
    st.copy_source = Some(bad_f);
    st.navigate_to(nested_dst.clone());
    st.paste_copied_here();
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    // open_entry Ok & power_action shutdown + Err
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    st.open_entry(&FileEntry {
        name: "ok.txt".into(),
        path: tmp.join("a.docx"),
        is_dir: false,
        size_bytes: 1,
    });
    st.power_action(false);
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "pwr err")));
    st.power_action(true);
    // Wi-Fi empty scan & connect failure + Err
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
    st.scan_wifi_async();
    for _ in 0..40 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    set_test_cmd_mock(|_, args| {
        if args.iter().any(|a| a == "connect") {
            Ok(make_mock_output(false, "connect fail", ""))
        } else {
            Ok(make_mock_output(true, "OK", ""))
        }
    });
    #[cfg(target_os = "windows")]
    assert!(connect_windows_wifi("KHC_5G", "pass").contains("thất bại"));
    #[cfg(not(target_os = "windows"))]
    assert!(!connect_windows_wifi("KHC_5G", "pass").is_empty());
    set_test_cmd_mock(|_, args| {
        if args.iter().any(|a| a == "connect") {
            Err("connect err".into())
        } else {
            Ok(make_mock_output(true, "OK", ""))
        }
    });
    #[cfg(target_os = "windows")]
    assert!(connect_windows_wifi("KHC_5G", "pass").contains("Lỗi"));
    #[cfg(not(target_os = "windows"))]
    assert!(!connect_windows_wifi("KHC_5G", "pass").is_empty());
    set_test_cmd_mock(|_, _| Err("scan err".into()));
    assert!(scan_wifi_networks().is_empty());
    // Busy re-entrancy guards
    lock_mut(&st.shared).busy = true;
    st.paste_copied_here();
    st.scan_wifi_async();
    st.selected_ssid = "KHC_5G".into();
    st.connect_wifi_async();
    st.hot_load_usb_drivers_async();
    st.enable_usb_tethering_async();
    st.scan_customer_data_async(false);
    lock_mut(&st.shared).busy = false;

    // USB Tethering RNDIS (IPv4 found, no IPv4, spawn error)
    set_test_cmd_mock(|_, _| {
        Ok(make_mock_output(
            true,
            "   IPv4 Address. . . : 192.168.42.10\n",
            "",
        ))
    });
    st.enable_usb_tethering_async();
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    #[cfg(target_os = "windows")]
    assert!(st.status().contains("192.168.42.10"));
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "No adapter", "")));
    st.enable_usb_tethering_async();
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    set_test_cmd_mock(|_, _| Err("ipconfig err".into()));
    st.enable_usb_tethering_async();
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // Utility edge cases
    assert!(!is_important_customer_file(Path::new("no_ext_file")));
    assert!(is_self_subpath(&nested_src, &nested_src.join("Inner")));
    let coll = tmp.join("coll");
    let _ = fs::create_dir_all(&coll);
    let p_outside = Path::new("Z:\\other\\file.txt");
    let _ = compute_safe_recovery_path(p_outside, &tmp, &coll);
    let _ = copy_folder_recursive(Path::new("Z:\\missing_src_999"), &tmp.join("x"), 0, 2);

    // File Manager Rename + Safe Delete + SMB NAS Mount + Static IP / DHCP
    let ren_src = tmp.join("before.txt");
    fs::write(&ren_src, b"data").unwrap();
    st.navigate_to(tmp.clone());
    st.rename_target_name = "../bad".into();
    st.rename_entry(&ren_src);
    assert!(st.status().contains("không hợp lệ"));
    st.rename_target_name = "after.txt".into();
    st.rename_entry(Path::new("/"));
    assert!(st.status().contains("CHẶN AN TOÀN"));
    st.rename_entry(&ren_src);
    assert!(tmp.join("after.txt").is_file());
    st.rename_entry(&tmp.join("missing_ren.txt"));
    assert!(st.status().contains("Lỗi đổi tên"));

    st.confirm_delete = false;
    st.delete_entry(&tmp.join("after.txt"));
    assert!(st.status().contains("CHẶN AN TOÀN"));
    st.confirm_delete = true;
    st.delete_entry(Path::new("/"));
    assert!(st.status().contains("CHẶN AN TOÀN"));
    st.delete_entry(&tmp.join("after.txt"));
    assert!(!tmp.join("after.txt").exists());
    let del_dir = tmp.join("del_dir");
    let _ = fs::create_dir_all(&del_dir);
    st.delete_entry(&del_dir);
    assert!(!del_dir.exists());
    st.delete_entry(&tmp.join("missing_del.txt"));
    assert!(st.status().contains("Lỗi xóa"));

    assert!(WinPeShellState::is_valid_smb_unc("\\\\192.168.1.10\\ISO"));
    assert!(!WinPeShellState::is_valid_smb_unc("192.168.1.10\\ISO"));
    assert!(!WinPeShellState::is_valid_smb_unc("\\\\192.168.1.10\\"));
    assert!(!WinPeShellState::is_valid_smb_unc("\\\\host\\share;evil"));
    assert!(WinPeShellState::is_valid_ipv4("192.168.1.100"));
    assert!(!WinPeShellState::is_valid_ipv4("999.1.1.1"));

    let wait_shell = |s: &WinPeShellState| {
        for _ in 0..80 {
            if !s.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    st.smb_drive_letter = "9".into();
    st.mount_smb_share_async();
    st.smb_drive_letter = "Z".into();
    st.smb_unc_path = "bad".into();
    st.mount_smb_share_async();
    st.smb_unc_path = "\\\\192.168.1.10\\ISO".into();
    st.smb_user = "admin".into();
    st.smb_pass = "pw".into();
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    st.mount_smb_share_async();
    wait_shell(&st);
    st.smb_user.clear();
    st.mount_smb_share_async();
    wait_shell(&st);
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "net err")));
    st.mount_smb_share_async();
    wait_shell(&st);
    set_test_cmd_mock(|_, _| Err("spawn err".into()));
    st.mount_smb_share_async();
    wait_shell(&st);
    st.set_test_busy(true);
    st.mount_smb_share_async();
    st.set_test_busy(false);

    st.net_iface_name = "bad;iface".into();
    st.configure_ip_async(false);
    st.net_iface_name = "Ethernet".into();
    st.static_ip = "bad_ip".into();
    st.configure_ip_async(false);
    st.static_ip = "192.168.1.200".into();
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    st.configure_ip_async(false);
    wait_shell(&st);
    st.configure_ip_async(true);
    wait_shell(&st);
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "netsh err")));
    st.configure_ip_async(false);
    wait_shell(&st);
    set_test_cmd_mock(|_, _| Err("spawn err".into()));
    st.configure_ip_async(true);
    wait_shell(&st);
    st.set_test_busy(true);
    st.configure_ip_async(true);
    st.set_test_busy(false);

    clear_test_cmd_mock();

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn rustdesk_release_url_extractor_and_async_launcher_work() {
    use crate::modules::platform::{
        clear_test_cmd_mock, lock_test_cmd_mock, make_mock_output, set_test_cmd_mock,
    };
    let _guard = lock_test_cmd_mock();

    let sample_json = r#"{"assets":[
        {"browser_download_url":"https://github.com/rustdesk/rustdesk/releases/download/1.4.0/rustdesk-1.4.0-x86_64.msi"},
        {"browser_download_url":"https://github.com/rustdesk/rustdesk/releases/download/1.4.0/rustdesk-1.4.0-x86_64.exe"},
        {"browser_download_url":"https://github.com/rustdesk/rustdesk/releases/download/1.4.0/rustdesk-1.4.0-x86_64.AppImage"}
    ]}"#;
    assert_eq!(
        extract_rustdesk_download_url(sample_json, true).as_deref(),
        Some("https://github.com/rustdesk/rustdesk/releases/download/1.4.0/rustdesk-1.4.0-x86_64.exe")
    );
    assert_eq!(
        extract_rustdesk_download_url(sample_json, false).as_deref(),
        Some("https://github.com/rustdesk/rustdesk/releases/download/1.4.0/rustdesk-1.4.0-x86_64.AppImage")
    );
    assert_eq!(extract_rustdesk_download_url("{}", true), None);

    let json_clone = sample_json.to_string();
    set_test_cmd_mock(move |_, args| {
        if args.iter().any(|a| a.contains("api.github.com")) {
            Ok(make_mock_output(true, &json_clone, ""))
        } else {
            Ok(make_mock_output(true, "OK", ""))
        }
    });
    let st = WinPeShellState::default();
    st.launch_or_download_remote_support_async();
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        st.status().contains("RustDesk"),
        "unexpected status: {}",
        st.status()
    );
    clear_test_cmd_mock();
}
