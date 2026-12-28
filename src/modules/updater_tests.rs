use super::*;

#[test]
fn version_comparison_handles_v_prefix() {
    assert!(is_newer_version("1.3.1", "v1.4.0"));
    assert!(is_newer_version("1.3.1", "v2.0.0"));
    assert!(!is_newer_version("1.4.0", "v1.4.0"));
    assert!(!is_newer_version("1.4.0", "v1.3.9"));
}

#[test]
fn sha256_matches_nist_abc_vector_and_verifies_manifest() {
    let digest = sha256_hex(b"abc");
    assert_eq!(
        digest,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let manifest = format!("{digest}  khc-boot-windows-x64.exe\n");
    assert!(verify_sha256_manifest(&manifest, "khc-boot-windows-x64.exe", &digest).is_ok());
    assert!(verify_sha256_manifest(&manifest, "khc-boot-windows-x64.exe", "0000").is_err());
    assert!(verify_sha256_manifest(&manifest, "missing.bin", &digest).is_err());

    // Exercise select_asset_suffix, multi-block sha256_file_hex, and missing USB dir error
    assert!(!select_asset_suffix().is_empty());
    let tmp = std::env::temp_dir().join(format!("khc_sha_{}.bin", std::process::id()));
    fs::write(&tmp, vec![b'A'; 200]).unwrap();
    let fh = sha256_file_hex(&tmp).unwrap();
    assert_eq!(fh.len(), 64);
    assert_eq!(fh, sha256_hex(&[b'A'; 200]));
    let _ = fs::remove_file(&tmp);

    let err_usb = run_usb_iso_update(Path::new("Z:\\nonexistent_usb_999"));
    assert!(err_usb.contains("Không tìm thấy"));
}

#[test]
fn mocked_self_update_and_usb_update_handle_up_to_date_and_network_errors() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    let cur = env!("CARGO_PKG_VERSION");
    let same_json = format!(r#"{{"tag_name":"v{cur}","assets":[]}}"#);
    set_test_cmd_mock(move |_, _| Ok(make_mock_output(true, &same_json, "")));
    assert!(run_self_update().contains("mới nhất"));

    let tmp_usb = std::env::temp_dir().join(format!("khc_up_usb_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_usb);
    assert!(run_usb_iso_update(&tmp_usb).contains("chưa có tệp KHC-Boot-Live.iso"));

    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "net err")));
    assert!(run_self_update().contains("Không kết nối được GitHub"));
    assert!(run_usb_iso_update(&tmp_usb).contains("Không kết nối được GitHub"));

    set_test_cmd_mock(|_, _| Err("timeout".into()));
    assert!(run_self_update().contains("Lỗi chạy curl"));
    assert!(run_usb_iso_update(&tmp_usb).contains("Lỗi chạy curl"));

    // Full end-to-end mocked newer release v99.0.0 + SHA-256 match AND mismatch!
    let payload = b"KHC-BOOT-UPDATE-PAYLOAD";
    let payload_sha = sha256_hex(payload);
    let asset_name = format!("khc-boot-{}", select_asset_suffix());
    let rel_json = format!(
        r#"{{"tag_name":"v99.0.0","assets":[{{"name":"{asset_name}","browser_download_url":"https://example.com/{asset_name}"}},{{"name":"KHC-Boot-Live.iso","browser_download_url":"https://example.com/KHC-Boot-Live.iso"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://example.com/SHA256SUMS.txt"}}]}}"#
    );
    let sha_manifest = format!("{payload_sha}  {asset_name}\n{payload_sha}  KHC-Boot-Live.iso\n");

    // USB ISO update success with SHA-256 verification
    let rj = rel_json.clone();
    let sm = sha_manifest.clone();
    set_test_cmd_mock(move |_, args| {
        if let Some(pos) = args.iter().position(|a| a == "-o") {
            if let Some(out_file) = args.get(pos + 1) {
                let _ = fs::write(out_file, payload);
            }
            return Ok(make_mock_output(true, "", ""));
        }
        if args.iter().any(|a| a.contains("SHA256SUMS")) {
            return Ok(make_mock_output(true, &sm, ""));
        }
        Ok(make_mock_output(true, &rj, ""))
    });
    let ok_usb = run_usb_iso_update(&tmp_usb);
    assert!(ok_usb.contains("HOÀN TẤT"), "got: {ok_usb}");
    assert!(tmp_usb.join("KHC-Boot-Live.iso").is_file());

    // Self-update success path with SHA-256 verification (clean up generated update binary)
    let ok_self = run_self_update();
    assert!(
        ok_self.contains("Đã tải & xác minh SHA-256"),
        "got: {ok_self}"
    );
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let _ = fs::remove_file(dir.join("khc-boot-v99.0.0.exe"));
            let _ = fs::remove_file(dir.join("khc-boot-v99.0.0"));
        }
    }

    // USB ISO update SHA-256 mismatch -> fail-closed!
    let rj2 = rel_json.clone();
    set_test_cmd_mock(move |_, args| {
        if let Some(pos) = args.iter().position(|a| a == "-o") {
            if let Some(out_file) = args.get(pos + 1) {
                let _ = fs::write(out_file, b"TAMPERED");
            }
            return Ok(make_mock_output(true, "", ""));
        }
        if args.iter().any(|a| a.contains("SHA256SUMS")) {
            return Ok(make_mock_output(true, &sha_manifest, ""));
        }
        Ok(make_mock_output(true, &rj2, ""))
    });
    let bad_usb = run_usb_iso_update(&tmp_usb);
    assert!(bad_usb.contains("SHA-256 KHÔNG KHỚP"));
    let bad_self = run_self_update();
    assert!(bad_self.contains("SHA-256 KHÔNG KHỚP"));

    // Exercise 60-byte SHA-256 (>56 byte second-block padding branch) & busy re-entrancy guards
    let sha60 = sha256_hex(&[b'B'; 60]);
    assert_eq!(sha60.len(), 64);
    assert!(sha256_file_hex(Path::new("Z:\\khc_missing_sha_999.bin")).is_err());

    let up = SelfUpdater::default();
    lock_mut(&up.shared).busy = true;
    up.check_and_download_async();
    up.update_usb_live_iso_async(tmp_usb.clone());
    lock_mut(&up.shared).busy = false;
    up.check_and_download_async();
    for _ in 0..40 {
        if !up.is_busy() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(!up.status().is_empty());
    up.update_usb_live_iso_async(tmp_usb.clone());
    for _ in 0..40 {
        if !up.is_busy() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(!up.status().is_empty());

    // Exercise invalid JSON, missing matching asset, download failure, and missing SHA256SUMS download failure
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "NOT_JSON", "")));
    assert!(!run_self_update().is_empty());
    assert!(!run_usb_iso_update(&tmp_usb).is_empty());

    set_test_cmd_mock(|_, _| {
        Ok(make_mock_output(
            true,
            r#"{"tag_name":"v99.0.0","assets":[]}"#,
            "",
        ))
    });
    assert!(!run_self_update().is_empty());
    assert!(!run_usb_iso_update(&tmp_usb).is_empty());

    let rj3 = rel_json.clone();
    set_test_cmd_mock(move |_, args| {
        if args.iter().any(|a| a == "-o") {
            return Ok(make_mock_output(false, "", "dl fail"));
        }
        Ok(make_mock_output(true, &rj3, ""))
    });
    assert!(run_self_update().contains("thất bại"));
    assert!(run_usb_iso_update(&tmp_usb).contains("thất bại"));

    let rj4 = rel_json.clone();
    set_test_cmd_mock(move |_, args| {
        if let Some(pos) = args.iter().position(|a| a == "-o") {
            if let Some(out_file) = args.get(pos + 1) {
                let _ = fs::write(out_file, payload);
            }
            return Ok(make_mock_output(true, "", ""));
        }
        if args.iter().any(|a| a.contains("SHA256SUMS")) {
            return Ok(make_mock_output(false, "", "sha dl fail"));
        }
        Ok(make_mock_output(true, &rj4, ""))
    });
    assert!(run_self_update().contains("SHA256SUMS.txt"));
    assert!(!run_usb_iso_update(&tmp_usb).is_empty());

    // Cover usb_root/ISO dir & curl Err on download (both self and USB ISO)
    let _ = fs::create_dir_all(tmp_usb.join("ISO"));
    let rj5 = rel_json.clone();
    set_test_cmd_mock(move |_, args| {
        if args.iter().any(|a| a == "-o") {
            return Err("curl spawn err".into());
        }
        Ok(make_mock_output(true, &rj5, ""))
    });
    assert!(run_self_update().contains("Lỗi tải bản mới"));
    assert!(run_usb_iso_update(&tmp_usb).contains("Lỗi chạy curl"));

    // Fail-closed AUD-01 tests: missing SHA256SUMS.txt MUST abort both USB ISO & self-update!
    let upd_asset = format!("test-upd-{}", select_asset_suffix());
    let json_no_sha = format!(
        r#"{{"tag_name":"v99.0.0","assets":[{{"name":"KHC-Boot-Live.iso","browser_download_url":"https://x/iso"}},{{"name":"{upd_asset}","browser_download_url":"https://x/bin"}}]}}"#
    );
    let json_with_sha = format!(
        r#"{{"tag_name":"v99.0.0","assets":[{{"name":"KHC-Boot-Live.iso","browser_download_url":"https://x/iso"}},{{"name":"{upd_asset}","browser_download_url":"https://x/bin"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://x/SHA256SUMS.txt"}}]}}"#
    );
    let j1 = json_no_sha.clone();
    set_test_cmd_mock(move |_, args| {
        if let Some(pos) = args.iter().position(|a| a == "-o") {
            if let Some(out_file) = args.get(pos + 1) {
                let _ = fs::write(out_file, payload);
            }
            return Ok(make_mock_output(true, "", ""));
        }
        Ok(make_mock_output(true, &j1, ""))
    });
    assert!(run_usb_iso_update(&tmp_usb).contains("CHẶN AN TOÀN"));
    assert!(run_self_update().contains("CHẶN AN TOÀN"));

    // SHA256SUMS.txt missing entry or download failure MUST also fail closed!
    let j2 = json_with_sha.clone();
    set_test_cmd_mock(move |_, args| {
        if let Some(pos) = args.iter().position(|a| a == "-o") {
            if let Some(out_file) = args.get(pos + 1) {
                let _ = fs::write(out_file, payload);
            }
            return Ok(make_mock_output(true, "", ""));
        }
        if args.iter().any(|a| a.contains("SHA256SUMS")) {
            return Ok(make_mock_output(true, "0000 other.bin\n", ""));
        }
        Ok(make_mock_output(true, &j2, ""))
    });
    assert!(run_usb_iso_update(&tmp_usb).contains("Không tìm thấy mã băm"));
    assert!(run_self_update().contains("Không tìm thấy mã băm"));

    let j3 = json_with_sha.clone();
    set_test_cmd_mock(move |_, args| {
        if args.iter().any(|a| a == "-o") {
            return Ok(make_mock_output(true, "", ""));
        }
        if args.iter().any(|a| a.contains("SHA256SUMS")) {
            return Err("sha err".into());
        }
        Ok(make_mock_output(true, &j3, ""))
    });
    assert!(run_usb_iso_update(&tmp_usb).contains("SHA256SUMS.txt"));
    assert!(run_self_update().contains("SHA256SUMS.txt"));

    // Cover rename failure on valid matching SHA-256 (finalize_rename_or_cleanup Err branch)
    let valid_hash = sha256_hex(payload);
    let good_manifest = format!("{valid_hash}  KHC-Boot-Live.iso\n{valid_hash}  {upd_asset}\n");
    let _ = fs::create_dir_all(
        tmp_usb
            .join("ISO")
            .join("KHC-Boot-Live.iso")
            .join("nonempty"),
    );
    let j4 = json_with_sha;
    set_test_cmd_mock(move |_, args| {
        if let Some(pos) = args.iter().position(|a| a == "-o") {
            if let Some(out_file) = args.get(pos + 1) {
                let _ = fs::write(out_file, payload);
            }
            return Ok(make_mock_output(true, "", ""));
        }
        if args.iter().any(|a| a.contains("SHA256SUMS")) {
            return Ok(make_mock_output(true, &good_manifest, ""));
        }
        Ok(make_mock_output(true, &j4, ""))
    });
    assert!(run_usb_iso_update(&tmp_usb).contains("Không lưu được"));
    assert!(run_self_update().contains("Đã tải"));
    // Also cover self-update finalize_rename_or_cleanup Err branch (curl succeeds without writing tmp file -> SHA fails? No, make out_path a non-empty dir!)
    let self_dest = resolve_update_dest_dir().join(&upd_asset);
    let _ = fs::remove_file(&self_dest);
    let _ = fs::create_dir_all(self_dest.join("nonempty"));
    assert!(run_self_update().contains("Không thể lưu"));
    let _ = fs::remove_dir_all(&self_dest);

    // Verify 0-rate-limit redirect fallback when GitHub API returns 403/error
    set_test_cmd_mock(|_, args| {
        if args.iter().any(|a| a.contains("api.github.com")) {
            return Ok(make_mock_output(false, "", "403 rate limit"));
        }
        if args.iter().any(|a| a.contains("releases/latest")) {
            return Ok(make_mock_output(
                true,
                "https://github.com/npst6/khc-boot/releases/tag/v99.1.0\n",
                "",
            ));
        }
        Ok(make_mock_output(false, "", "skip"))
    });
    let redir = fetch_latest_release("10", 10).expect("redirect fallback must succeed");
    assert_eq!(redir.tag_name, "v99.1.0");
    assert!(redir.assets.iter().any(|a| a.name == "SHA256SUMS.txt"));

    clear_test_cmd_mock();
    let _ = fs::remove_dir_all(&tmp_usb);
}

#[test]
fn auto_update_usb_detector_and_version_marker_work_safely() {
    let tmp = std::env::temp_dir().join(format!("khc_auto_upd_t_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let usb_dir = tmp.join("USB_E");
    let empty_dir = tmp.join("DATA_F");
    fs::create_dir_all(&usb_dir).unwrap();
    fs::create_dir_all(&empty_dir).unwrap();
    fs::write(usb_dir.join("KHC-Boot-Live.iso"), b"ISO").unwrap();

    let found = find_khc_boot_usb_roots(&[
        PathBuf::from("C:\\"),
        PathBuf::from("/"),
        empty_dir.clone(),
        usb_dir.clone(),
    ]);
    assert_eq!(found, vec![usb_dir.clone()]);
    assert!(!is_usb_up_to_date(&usb_dir, "v3.5.1"));
    mark_usb_updated(&usb_dir, "v3.5.1");
    assert!(is_usb_up_to_date(&usb_dir, "v3.5.1"));
    assert!(!is_usb_up_to_date(&usb_dir, "v3.6.0"));

    let _ = fs::remove_dir_all(&tmp);
}
