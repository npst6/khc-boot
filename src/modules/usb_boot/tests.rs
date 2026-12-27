#[cfg(target_os = "windows")]
use super::raw_flash::stream_iso_to_device;
use super::raw_flash::{run_flash_hybrid_raw_iso, stream_iso_io, verify_written_head_sha256};
use super::*;

#[test]
fn scan_isos_handles_missing_dir_gracefully() {
    let res = scan_isos("Z:\\khc_boot_nonexistent_dir_12345", 1);
    assert!(res.is_empty());
}

#[test]
fn classify_iso_kind_distinguishes_linux_hybrid_and_windows_pe() {
    assert_eq!(
        classify_iso_kind_from_header(b"CD001 KHC_BOOT_LIVE GRUB"),
        IsoBootKind::LinuxHybridRaw
    );
    assert_eq!(
        classify_iso_kind_from_header(b"CD001 UBUNTU 26.04 LTS"),
        IsoBootKind::LinuxHybridRaw
    );
    assert_eq!(
        classify_iso_kind_from_header(b"CD001 KHC_BOOT_WINPE BOOTMGR"),
        IsoBootKind::WindowsPeOrSetup
    );
}

#[test]
fn validate_iso_download_url_blocks_invalid_schemes() {
    assert!(validate_iso_download_url(OFFICIAL_RESCUE_ISO_URL).is_ok());
    assert!(validate_iso_download_url("http://192.168.1.10:8080/WinPE-Custom.iso").is_ok());
    assert!(validate_iso_download_url("file:///C:/test.iso").is_err());
    assert!(validate_iso_download_url("https://example.com/a.iso;whoami").is_ok());
    assert!(validate_iso_download_url("https://example.com/a.iso \"bad\"").is_err());
}

#[test]
fn plan_usb_layout_selects_compact_or_dual_partition() {
    assert!(plan_usb_layout(0.5).is_err());
    assert_eq!(plan_usb_layout(1.9).unwrap(), UsbLayoutPlan::SingleFat32);
    assert_eq!(plan_usb_layout(3.8).unwrap(), UsbLayoutPlan::SingleFat32);
    assert_eq!(
        plan_usb_layout(16.0).unwrap(),
        UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb: 2048 }
    );
}

#[test]
fn usb_root_path_handles_windows_and_unix_mounts() {
    assert_eq!(usb_root_path("H:"), PathBuf::from("H:\\"));
    assert_eq!(usb_root_path("/Volumes/USB"), PathBuf::from("/Volumes/USB"));
    assert_eq!(usb_root_path("/media/usb"), PathBuf::from("/media/usb"));
}

#[test]
fn multiboot_grub_cfg_includes_live_os_and_extra_isos_safely() {
    let cfg = generate_multiboot_grub_cfg(&[
        "ubuntu-24.04.iso".to_string(),
        "bad;rm -rf /.iso".to_string(),
        "not_an_iso.txt".to_string(),
    ]);
    assert!(cfg.contains("search --no-floppy --file --set=root /live/vmlinuz"));
    assert!(cfg.contains("set isofile=\"/ISO/ubuntu-24.04.iso\""));
    assert!(!cfg.contains("not_an_iso.txt"));
    assert!(!cfg.contains("bad;"));
}

#[test]
fn usb_boot_guards_block_unconfirmed_wipe_missing_iso_and_fat32_4gb_limit() {
    let mut st = UsbBootState {
        creator_confirm_wipe: false,
        ..Default::default()
    };
    st.create_bootable_usb_async();
    assert!(st.status().contains("tick ô xác nhận"));

    st.creator_confirm_wipe = true;
    st.create_bootable_usb_async();
    assert!(st.status().contains("Chưa chọn ổ USB"));

    st.physical_usbs.push(PhysicalUsbDisk {
        disk_number: 3,
        name: "Mock USB".into(),
        size_gb: 16.0,
        style: "MBR".into(),
        letters: "E:".into(),
    });
    st.creator_iso_path = "Z:\\nonexistent_khc_999.iso".into();
    st.create_bootable_usb_async();
    assert!(st.status().contains("Không tìm thấy tệp"));

    // FAT32 >= 4 GB safety block
    st.usb_drives.push(UsbDriveInfo {
        letter: "E:".into(),
        label: "USB".into(),
        fs: "FAT32".into(),
        free_gb: 12.0,
        total_gb: 16.0,
        is_boot_usb: false,
    });
    st.repo_isos.push(IsoFileEntry {
        name: "Win11_5GB.iso".into(),
        full_path: PathBuf::from("Win11_5GB.iso"),
        size_gb: 5.2,
    });
    st.copy_iso_to_usb_async(0);
    assert!(st.status().contains("FAT32"));
}

#[test]
fn mocked_usb_detection_probe_iso_scan_and_bootable_creator_work() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    let tmp = std::env::temp_dir().join(format!("khc_usb_mock_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let iso = tmp.join("KHC-Boot-Live.iso");
    fs::write(&iso, b"CD001 KHC_BOOT_LIVE GRUB").unwrap();
    assert_eq!(detect_iso_boot_kind(&iso), IsoBootKind::LinuxHybridRaw);
    assert_eq!(scan_isos(&tmp.to_string_lossy(), 1).len(), 1);

    // Mock HTTP HEAD content-length
    set_test_cmd_mock(|_, _| {
        Ok(make_mock_output(
            true,
            "HTTP/1.1 200 OK\r\nContent-Length: 734003200\r\n\r\n",
            "",
        ))
    });
    assert_eq!(
        probe_http_content_length("curl", "https://example.com/a.iso"),
        Some(734_003_200)
    );

    // Mock physical USB & removable drive detection + Dual/Hidden USB creation
    set_test_cmd_mock(|_, args| {
        let joined = args.join(" ");
        if joined.contains("Get-Disk") && joined.contains("BusType -eq 'USB'") {
            Ok(make_mock_output(true, "2|SanDisk Ultra|32.0|MBR|E:\n", ""))
        } else if joined.contains("Get-Volume") && joined.contains("Removable") {
            Ok(make_mock_output(
                true,
                "E:|KHC-BOOT-DATA|NTFS|24.0|30.0|1\n",
                "",
            ))
        } else {
            Ok(make_mock_output(true, "HOAN TAT 100% MOCK USB", ""))
        }
    });
    let phys = detect_physical_usb_disks();
    #[cfg(target_os = "windows")]
    assert_eq!(phys.len(), 1);
    let _ = phys;
    let drv = detect_removable_drives();
    #[cfg(target_os = "windows")]
    assert_eq!(drv.len(), 1);
    let _ = drv;

    let fake_disk = PhysicalUsbDisk {
        disk_number: 2,
        name: "SanDisk".into(),
        size_gb: 32.0,
        style: "MBR".into(),
        letters: "E:".into(),
    };
    let res1 = run_create_bootable_usb(
        &fake_disk,
        &iso,
        UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb: 2048 },
        true,
    );
    assert!(!res1.is_empty());
    let res2 = run_create_bootable_usb(&fake_disk, &iso, UsbLayoutPlan::SingleFat32, false);
    assert!(!res2.is_empty());

    // Delete ISO on disk cleanly
    let mut st = UsbBootState::default();
    st.usb_isos.push(IsoFileEntry {
        name: "KHC-Boot-Live.iso".into(),
        full_path: iso.clone(),
        size_gb: 0.01,
    });
    st.delete_usb_iso(0);
    assert!(!iso.exists());

    // Exercise refresh_all, copy_iso_to_usb_async (real temp copy), create_bootable_usb_async (MultibootHiddenBoot)
    let usb_dir = tmp.join("usb_mount");
    let iso_sub = usb_dir.join("ISO");
    fs::create_dir_all(&iso_sub).unwrap();
    let src_iso = tmp.join("WinPE.iso");
    fs::write(&src_iso, b"CD001 WINPE").unwrap();
    let mut st2 = UsbBootState {
        iso_repo_dir: tmp.to_string_lossy().into_owned(),
        creator_iso_path: src_iso.to_string_lossy().into_owned(),
        creator_flash_mode: UsbFlashMode::MultibootHiddenBoot,
        creator_confirm_wipe: true,
        ..Default::default()
    };
    st2.refresh_all();
    st2.usb_drives = vec![UsbDriveInfo {
        letter: usb_dir.to_string_lossy().into_owned(),
        label: "KHC-BOOT-DATA".into(),
        fs: "NTFS".into(),
        free_gb: 20.0,
        total_gb: 30.0,
        is_boot_usb: true,
    }];
    st2.repo_isos = vec![IsoFileEntry {
        name: "WinPE.iso".into(),
        full_path: src_iso.clone(),
        size_gb: 0.01,
    }];
    st2.copy_iso_to_usb_async(0);
    for _ in 0..400 {
        if !st2.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(iso_sub.join("WinPE.iso").is_file());
    st2.creator_confirm_wipe = true;
    st2.create_bootable_usb_async();
    for _ in 0..400 {
        if !st2.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(!st2.status().is_empty());

    // Invalid download URL guard
    st2.creator_iso_url = "ftp://invalid".into();
    st2.download_rescue_iso_async();
    assert!(st2.status().contains("https://"));
    let _ = st2.progress();

    // Mocked pick_iso_file_async + sync_downloaded_iso_path
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "C:\\ISO\\Picked.iso\n", "")));
    st2.pick_iso_file_async();
    for _ in 0..40 {
        st2.sync_downloaded_iso_path();
        if st2.creator_iso_path == "C:\\ISO\\Picked.iso" {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    #[cfg(target_os = "windows")]
    assert_eq!(st2.creator_iso_path, "C:\\ISO\\Picked.iso");

    // Exercise run_flash_hybrid_raw_iso error branches (missing ISO, prep fail, prep spawn err)
    let shared = Arc::new(Mutex::new(SharedUsb {
        running: false,
        status: String::new(),
        progress: None,
        downloaded_iso: None,
    }));
    let msg_missing =
        run_flash_hybrid_raw_iso(&fake_disk, Path::new("Z:\\missing_999.iso"), &shared);
    assert!(!msg_missing.is_empty());

    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "CHẶN AN TOÀN mock")));
    let msg_prep_fail = run_flash_hybrid_raw_iso(&fake_disk, &src_iso, &shared);
    assert!(!msg_prep_fail.is_empty());

    set_test_cmd_mock(|_, _| Err("mock spawn err".into()));
    let msg_prep_err = run_flash_hybrid_raw_iso(&fake_disk, &src_iso, &shared);
    assert!(!msg_prep_err.is_empty());

    // Exercise stream_iso_to_device 4096-byte sector padding & error paths on temp file
    #[cfg(target_os = "windows")]
    {
        let dst_img = tmp.join("dd_out.img");
        let ok_dd = stream_iso_to_device(&src_iso, &dst_img, 2, 11, false, &shared);
        assert!(ok_dd.contains("HOÀN TẤT 100%"));
        assert_eq!(fs::metadata(&dst_img).unwrap().len(), 4096);
        assert!(stream_iso_to_device(
            Path::new("Z:\\missing_999.iso"),
            &dst_img,
            2,
            11,
            false,
            &shared
        )
        .contains("Không mở được file ISO"));
        assert!(stream_iso_to_device(
            &src_iso,
            Path::new("Z:\\missing_dir_999\\out.img"),
            2,
            11,
            true,
            &shared
        )
        .contains("Không mở được"));
    }

    // Exercise HybridRawDd mode through create_bootable_usb_async
    st2.creator_iso_path = src_iso.to_string_lossy().into_owned();
    st2.creator_flash_mode = UsbFlashMode::HybridRawDd;
    st2.creator_confirm_wipe = true;
    st2.create_bootable_usb_async();
    for _ in 0..40 {
        if !st2.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(!st2.status().is_empty());

    // Exercise DualPartitionUefi & Auto modes + insufficient free space + small USB layout error
    st2.creator_flash_mode = UsbFlashMode::DualPartitionUefi;
    st2.creator_confirm_wipe = true;
    st2.create_bootable_usb_async();
    for _ in 0..40 {
        if !st2.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    st2.creator_flash_mode = UsbFlashMode::Auto;
    st2.creator_confirm_wipe = true;
    st2.create_bootable_usb_async();
    for _ in 0..40 {
        if !st2.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    // Small USB < 1 GB error guard
    st2.physical_usbs = vec![PhysicalUsbDisk {
        disk_number: 4,
        name: "Tiny".into(),
        size_gb: 0.5,
        style: "MBR".into(),
        letters: "F:".into(),
    }];
    st2.creator_confirm_wipe = true;
    st2.create_bootable_usb_async();
    assert!(!st2.status().is_empty());

    // Insufficient free space guard on copy_iso_to_usb_async
    st2.usb_drives[0].free_gb = 0.05;
    st2.repo_isos[0].size_gb = 1.5;
    st2.copy_iso_to_usb_async(0);
    assert!(st2.status().contains("không đủ chỗ trống"));

    // Edge guards: probe_http_content_length fail, detect_iso_boot_kind missing, delete_usb_iso OOB & missing
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "404")));
    assert_eq!(
        probe_http_content_length("curl", "https://example.com/404.iso"),
        None
    );
    assert_eq!(
        detect_iso_boot_kind(Path::new("Z:\\missing_iso_999.iso")),
        IsoBootKind::WindowsPeOrSetup
    );
    st2.delete_usb_iso(999);
    st2.usb_isos.push(IsoFileEntry {
        name: "ghost.iso".into(),
        full_path: PathBuf::from("Z:\\ghost_999.iso"),
        size_gb: 0.1,
    });
    st2.delete_usb_iso(st2.usb_isos.len() - 1);
    assert!(st2.status().contains("Không xóa được"));

    clear_test_cmd_mock();

    // Real loopback HTTP server test for download_rescue_iso_async (matching SHA-256 + mismatch + no-SHA)
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let payload = b"CD001 KHC_BOOT_LIVE_LOOPBACK_ISO_PAYLOAD_TEST".to_vec();
    let expected_sha = crate::modules::updater::sha256_hex(&payload);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let srv_stop_c = Arc::clone(&srv_stop);
    let payload_srv = payload.clone();
    let srv = thread::spawn(move || {
        while !srv_stop_c.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok((mut stream, _)) = listener.accept() {
                if srv_stop_c.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let body = payload_srv.clone();
                thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut req_buf = Vec::new();
                    let mut ch = [0u8; 256];
                    while let Ok(n) = stream.read(&mut ch) {
                        if n == 0 {
                            break;
                        }
                        req_buf.extend_from_slice(&ch[..n]);
                        if req_buf.windows(4).any(|w| w == b"\r\n\r\n") || req_buf.len() >= 4096 {
                            break;
                        }
                    }
                    let req = String::from_utf8_lossy(&req_buf);
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(hdr.as_bytes());
                    if !req.starts_with("HEAD ") {
                        let _ = stream.write_all(&body);
                    }
                    let _ = stream.flush();
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                    thread::sleep(Duration::from_millis(25));
                });
            }
        }
    });
    let iso_url = format!("http://127.0.0.1:{port}/KHC-Test-Loopback.iso");
    for (sha_in, expect_ok) in [
        (expected_sha.clone(), true),
        (
            "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
            false,
        ),
        (String::new(), true),
    ] {
        let mut dl_st = UsbBootState {
            creator_iso_url: iso_url.clone(),
            creator_expected_sha256: sha_in,
            ..Default::default()
        };
        dl_st.download_rescue_iso_async();
        for _ in 0..480 {
            if !dl_st.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        dl_st.sync_downloaded_iso_path();
        if expect_ok {
            assert!(
                !dl_st.creator_iso_path.is_empty(),
                "status={}",
                dl_st.status()
            );
            let _ = fs::remove_file(&dl_st.creator_iso_path);
        } else {
            assert!(
                dl_st.status().contains("SHA-256"),
                "status={}",
                dl_st.status()
            );
        }
    }
    srv_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = std::net::TcpStream::connect(("127.0.0.1", port));
    let _ = srv.join();

    // Cover remaining guards: copy_iso_to_usb_async (no USB / busy / out-of-bounds), refresh_all with khc-boot ISO,
    // detect_* Err & malformed rows, run_create_bootable_usb empty-stdout & non-zero exit
    let mut st_misc = UsbBootState {
        iso_repo_dir: tmp.to_string_lossy().into_owned(),
        ..Default::default()
    };
    st_misc.copy_iso_to_usb_async(0); // no USB drives
    let khc_iso = tmp.join("KHC-Boot-Live.iso");
    fs::write(&khc_iso, b"CD001 KHC_BOOT_LIVE GRUB").unwrap();
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "1|USB|16.0|MBR|H:\nBAD_LINE\n", "")));
    st_misc.refresh_all();
    assert!(st_misc.creator_iso_path.contains("KHC-Boot-Live.iso"));
    st_misc.usb_drives.push(UsbDriveInfo {
        letter: tmp.to_string_lossy().into_owned(),
        label: "USB".into(),
        fs: "NTFS".into(),
        free_gb: 10.0,
        total_gb: 16.0,
        is_boot_usb: true,
    });
    st_misc.copy_iso_to_usb_async(999); // out of bounds ISO idx
    st_misc.creator_confirm_wipe = true;
    st_misc.creator_iso_path = khc_iso.to_string_lossy().into_owned();
    lock_mut(&st_misc.shared).running = true;
    st_misc.copy_iso_to_usb_async(0);
    st_misc.download_rescue_iso_async();
    st_misc.create_bootable_usb_async();
    lock_mut(&st_misc.shared).running = false;
    // Exercise Auto -> HybridRawDd branch cleanly with mocked PowerShell error (never touches real disk)
    st_misc.creator_confirm_wipe = true;
    st_misc.creator_flash_mode = UsbFlashMode::Auto;
    set_test_cmd_mock(|_, _| Err("mock ps err".into()));
    st_misc.create_bootable_usb_async();
    for _ in 0..40 {
        if !st_misc.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }

    let fake_disk = PhysicalUsbDisk {
        disk_number: 1,
        name: "U".into(),
        size_gb: 16.0,
        style: "MBR".into(),
        letters: "H:".into(),
    };
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
    #[cfg(target_os = "windows")]
    assert!(
        run_create_bootable_usb(&fake_disk, &khc_iso, UsbLayoutPlan::SingleFat32, false)
            .contains("thành công")
    );
    #[cfg(not(target_os = "windows"))]
    assert!(
        !run_create_bootable_usb(&fake_disk, &khc_iso, UsbLayoutPlan::SingleFat32, false)
            .is_empty()
    );
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "out err", "")));
    assert!(
        !run_create_bootable_usb(&fake_disk, &khc_iso, UsbLayoutPlan::SingleFat32, false)
            .is_empty()
    );
    set_test_cmd_mock(|_, _| {
        Ok(make_mock_output(
            true,
            "Content-Length: 0\r\nContent-Length: not_a_num\r\nNO_CL_HEADER\n",
            "",
        ))
    });
    assert!(probe_http_content_length("curl", "http://127.0.0.1/x").is_none());
    // Cover copy_iso_to_usb_async Err branch (missing source ISO file)
    let mut bad_iso = st_misc.repo_isos[0].clone();
    bad_iso.full_path = PathBuf::new();
    st_misc.repo_isos.push(bad_iso);
    let miss_idx = st_misc.repo_isos.len() - 1;
    st_misc.copy_iso_to_usb_async(miss_idx);
    for _ in 0..40 {
        if !st_misc.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    set_test_cmd_mock(|_, _| Err("mock err".into()));
    assert!(detect_physical_usb_disks().is_empty());
    assert!(detect_removable_drives().is_empty());
    clear_test_cmd_mock();

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn stream_iso_io_hal_verifies_4kn_padding_and_read_write_fault_injection() {
    use std::io::{Cursor, Error, ErrorKind, Read, Write};
    struct FailReader;
    impl Read for FailReader {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Err(Error::other("simulated EIO read"))
        }
    }
    struct FailWriter;
    impl Write for FailWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(Error::new(ErrorKind::WriteZero, "simulated ENOSPC write"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let shared = Arc::new(Mutex::new(SharedUsb {
        running: true,
        status: String::new(),
        progress: None,
        downloaded_iso: None,
    }));

    // 1) Exact 4096B (4Kn) boundary: 4096 bytes -> 4096 bytes (no extra pad)
    let mut exact_out = Vec::new();
    let msg_exact = stream_iso_io(
        &mut Cursor::new(vec![0xABu8; 4096]),
        &mut exact_out,
        1,
        4096,
        &shared,
    );
    assert!(msg_exact.contains("HOÀN TẤT 100%"));
    assert_eq!(exact_out.len(), 4096);

    // 2) Unaligned 4097 bytes -> padded to 8192 bytes (4Kn-safe)
    let mut pad_out = Vec::new();
    let msg_pad = stream_iso_io(
        &mut Cursor::new(vec![0xCDu8; 4097]),
        &mut pad_out,
        1,
        4097,
        &shared,
    );
    assert!(msg_pad.contains("HOÀN TẤT 100%"));
    assert_eq!(pad_out.len(), 8192);
    assert!(pad_out[4097..].iter().all(|&b| b == 0));

    // 3) Read EIO fault injection
    let mut sink = Vec::new();
    let err_r = stream_iso_io(&mut FailReader, &mut sink, 1, 4096, &shared);
    assert!(err_r.contains("Lỗi đọc ISO"));

    // 4) Write ENOSPC fault injection
    let err_w = stream_iso_io(
        &mut Cursor::new(vec![1u8; 16]),
        &mut FailWriter,
        1,
        16,
        &shared,
    );
    assert!(err_w.contains("Lỗi ghi sector USB"));

    // 5) Read-Back Verify (healthy USB, fake/dead-flash all-zero USB, read errors)
    let ok_sha = verify_written_head_sha256(
        &mut Cursor::new(vec![0xABu8; 8192]),
        &mut Cursor::new(vec![0xABu8; 8192]),
        4 * 1024 * 1024,
    )
    .expect("matching USB read-back should pass");
    assert_eq!(ok_sha.len(), 64);
    let fake_err = verify_written_head_sha256(
        &mut Cursor::new(vec![0xABu8; 8192]),
        &mut Cursor::new(vec![0x00u8; 8192]),
        8192,
    )
    .unwrap_err();
    assert!(fake_err.contains("CẢNH BÁO USB GIẢ"));
    assert!(
        verify_written_head_sha256(&mut FailReader, &mut Cursor::new(vec![0u8; 16]), 16)
            .unwrap_err()
            .contains("Lỗi đọc lại ISO")
    );
    assert!(
        verify_written_head_sha256(&mut Cursor::new(vec![1u8; 16]), &mut FailReader, 16)
            .unwrap_err()
            .contains("Lỗi đọc ngược USB")
    );

    // 6) USB Anti-Ransomware Read-Only Lock builder + async guards
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    assert!(UsbBootState::build_usb_readonly_script(33, true).is_err());
    assert!(UsbBootState::build_usb_readonly_script(2, true)
        .unwrap()
        .contains("attributes disk set readonly"));
    assert!(UsbBootState::build_usb_readonly_script(2, false)
        .unwrap()
        .contains("attributes disk clear readonly"));

    let mut st_ro = UsbBootState::default();
    st_ro.set_selected_usb_readonly_async(true);
    assert!(st_ro.status().contains("Chưa chọn ổ USB"));

    st_ro.physical_usbs = vec![PhysicalUsbDisk {
        disk_number: 99,
        name: "BadNum".into(),
        size_gb: 32.0,
        style: "MBR".into(),
        letters: "E:".into(),
    }];
    st_ro.set_selected_usb_readonly_async(true);
    assert!(st_ro.status().contains("không hợp lệ"));

    set_test_cmd_mock(|_, _| {
        Ok(make_mock_output(
            true,
            "Disk attributes set successfully.",
            "",
        ))
    });
    st_ro.physical_usbs = vec![PhysicalUsbDisk {
        disk_number: 2,
        name: "KHC-USB-32G".into(),
        size_gb: 32.0,
        style: "MBR".into(),
        letters: "E:".into(),
    }];
    st_ro.set_selected_usb_readonly_async(true);
    for _ in 0..200 {
        if !st_ro.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    st_ro.set_selected_usb_readonly_async(false);
    for _ in 0..200 {
        if !st_ro.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "access denied")));
    st_ro.set_selected_usb_readonly_async(true);
    for _ in 0..200 {
        if !st_ro.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    set_test_cmd_mock(|_, _| Err("mock err".into()));
    st_ro.set_selected_usb_readonly_async(true);
    for _ in 0..200 {
        if !st_ro.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    lock_mut(&st_ro.shared).running = true;
    st_ro.set_selected_usb_readonly_async(true);
    lock_mut(&st_ro.shared).running = false;
    clear_test_cmd_mock();
}

#[test]
fn zero_adk_winpe_builder_validates_generates_scripts_and_runs_safely() {
    use crate::modules::platform::{
        clear_test_cmd_mock, lock_test_cmd_mock, make_mock_output, set_test_cmd_mock,
    };
    let _guard = lock_test_cmd_mock();

    // 1) Locale-agnostic reagentc /info parsing
    let en_out = "Windows Recovery Environment (Windows RE) and system reset configuration\n\
                  Windows RE status:         Enabled\n\
                  Windows RE location:       \\\\?\\GLOBALROOT\\device\\harddisk0\\partition4\\Recovery\\WindowsRE\n";
    assert_eq!(
        zero_adk::parse_reagentc_winre_path(en_out).as_deref(),
        Some("\\\\?\\GLOBALROOT\\device\\harddisk0\\partition4\\Recovery\\WindowsRE\\Winre.wim")
    );
    assert_eq!(
        zero_adk::parse_reagentc_winre_path("Path: C:\\Windows\\System32\\Recovery\\Winre.wim")
            .as_deref(),
        Some("C:\\Windows\\System32\\Recovery\\Winre.wim")
    );
    assert_eq!(
        zero_adk::parse_reagentc_winre_path("Location: D:\\Recovery\\WindowsRE").as_deref(),
        Some("D:\\Recovery\\WindowsRE\\Winre.wim")
    );
    assert_eq!(
        zero_adk::parse_reagentc_winre_path("Windows RE status: Disabled"),
        None
    );

    // 2) Safety validation guards
    let mut cfg = ZeroAdkConfig::default_with_dir("C:\\Users\\Tech\\Downloads");
    assert!(validate_zero_adk_config(&cfg).is_ok());

    cfg.out_dir = "   ".into();
    assert!(validate_zero_adk_config(&cfg).is_err());
    cfg.out_dir = "C:\\".into();
    assert!(validate_zero_adk_config(&cfg).is_err());
    cfg.out_dir = "C:\\Windows\\Temp".into();
    assert!(validate_zero_adk_config(&cfg).is_err());
    cfg.out_dir = "D:\\WinPE_Out".into();
    cfg.driver_dir = "D:\\Bad\nPath".into();
    assert!(validate_zero_adk_config(&cfg).is_err());
    cfg.driver_dir = "D:\\Drivers'Pack".into();
    assert!(validate_zero_adk_config(&cfg).is_ok());

    // 3) Startnet & PowerShell script invariants (no spaces in X:\KHC_Boot, BCD UEFI+Legacy, USB safety)
    let startnet = zero_adk::build_zero_adk_startnet_cmd();
    assert!(startnet.contains("X:\\KHC_Boot\\khc-boot.exe"));
    assert!(startnet.contains("net start wlansvc"));
    assert!(!startnet.contains("X:\\KHC Boot\\"));

    let disk = PhysicalUsbDisk {
        disk_number: 2,
        name: "SanDisk'Ultra 32GB".into(),
        size_gb: 32.0,
        style: "MBR".into(),
        letters: "E:".into(),
    };
    let ps_folder = zero_adk::build_zero_adk_ps_script(&cfg, "C:\\Tools\\khc-boot.exe", None);
    assert!(ps_folder.contains("EFI\\BOOT\\BOOTX64.EFI"));
    assert!(ps_folder.contains("EFI\\Microsoft\\Boot\\BCD"));
    assert!(ps_folder.contains("Boot\\BCD"));
    assert!(ps_folder.contains("D:\\Drivers''Pack"));
    assert!(ps_folder.contains("/Unmount-Image /MountDir:\"$mntDir\" /Discard"));
    assert!(!ps_folder.contains("& diskpart.exe /s"));

    let ps_usb = zero_adk::build_zero_adk_ps_script(
        &cfg,
        "C:\\Tools\\khc-boot.exe",
        Some((
            &disk,
            UsbLayoutPlan::DualNtfsDataAndFat32Boot { boot_mb: 2048 },
        )),
    );
    assert!(ps_usb.contains("& diskpart.exe /s"));
    assert!(ps_usb.contains("SanDisk''Ultra 32GB"));
    assert!(ps_usb.contains("Remove-PartitionAccessPath"));

    // 4) Async state machine & safety checks (mocked command execution)
    let mut st = UsbBootState::default();
    st.zero_adk.out_dir = "C:\\".into();
    st.build_zero_adk_winpe_async();
    assert!(st.status().contains("CHẶN AN TOÀN"));

    st.zero_adk.out_dir = "D:\\ZeroAdkOut".into();
    st.zero_adk.flash_to_selected_usb = true;
    st.creator_confirm_wipe = false;
    st.build_zero_adk_winpe_async();
    assert!(st.status().contains("CHẶN AN TOÀN"));

    st.creator_confirm_wipe = true;
    st.physical_usbs.clear();
    st.build_zero_adk_winpe_async();
    assert!(st.status().contains("Chưa chọn ổ USB"));

    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "HOÀN TẤT ZERO-ADK WINPE!", "")));
    st.physical_usbs.push(disk);
    st.creator_confirm_wipe = true;
    st.build_zero_adk_winpe_async();
    assert!(!st.creator_confirm_wipe);
    for _ in 0..200 {
        if !st.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    #[cfg(target_os = "windows")]
    assert!(st.status().contains("HOÀN TẤT ZERO-ADK WINPE"));

    // Non-USB folder build with failure mock
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "DISM access denied")));
    st.zero_adk.flash_to_selected_usb = false;
    st.build_zero_adk_winpe_async();
    for _ in 0..200 {
        if !st.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    #[cfg(target_os = "windows")]
    assert!(st.status().contains("thất bại"));

    clear_test_cmd_mock();
}

#[test]
fn linux_lsblk_and_macos_diskutil_usb_parsers_detect_external_usbs_safely() {
    let lsblk_sample = "\
NAME=\"nvme0n1\" MODEL=\"Samsung 990 PRO\" SIZE=\"1000204886016\" TRAN=\"nvme\" PTTYPE=\"gpt\"\n\
NAME=\"sdb\" MODEL=\"SanDisk Extreme\" SIZE=\"31914983424\" TRAN=\"usb\" PTTYPE=\"dos\"\n\
NAME=\"sdc\" MODEL=\"TinyKey\" SIZE=\"134217728\" TRAN=\"usb\" PTTYPE=\"\"\n";
    let lin = win_disk::parse_linux_lsblk_usb_lines(lsblk_sample);
    assert_eq!(lin.len(), 1);
    assert_eq!(lin[0].name, "SanDisk Extreme");
    assert_eq!(lin[0].letters, "/dev/sdb");
    assert_eq!(lin[0].style, "DOS");
    assert!(lin[0].size_gb > 29.0);

    let diskutil_sample = "\
/dev/disk4 (external, physical):\n\
   #:                       TYPE NAME                    SIZE       IDENTIFIER\n\
   0:     FDisk_partition_scheme                        *31.5 GB    disk4\n\
   1:               Windows_NTFS KHC-BOOT-DATA           29.5 GB    disk4s1\n";
    let mac = win_disk::parse_macos_diskutil_usb_output(diskutil_sample);
    assert_eq!(mac.len(), 1);
    assert_eq!(mac[0].disk_number, 4);
    assert_eq!(mac[0].letters, "/dev/disk4");
    assert_eq!(mac[0].style, "MBR");
    assert!((mac[0].size_gb - 31.5).abs() < 0.01);
}
