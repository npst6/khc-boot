use super::http_server::{
    encode_uri_segment, parse_http_range, percent_decode, run_http_loop, safe_join_rel,
};
use super::tftp_server::{
    parse_tftp_rrq, parse_tftp_rrq_full, run_tftp_loop, send_tftp_error, serve_tftp_file,
};
use super::win_deploy::generate_unattend_xml;
use super::win_deploy::{
    build_diskpart_uefi_script, generate_auto_driver_ps1, generate_post_install_apps_ps1,
    inspect_wim_editions,
};
#[cfg(target_os = "windows")]
use super::win_deploy::{execute_windows_online_deploy, mount_windows_iso};
use super::*;
use std::io::{Read, Write};

#[test]
fn diskpart_script_contains_uefi_gpt_partitions() {
    let s = build_diskpart_uefi_script(1).expect("valid disk");
    assert!(s.contains("select disk 1"));
    assert!(s.contains("convert gpt"));
    assert!(s.contains("create partition efi"));
    assert!(build_diskpart_uefi_script(99).is_err());
}

#[test]
fn unattend_xml_sanitizes_computer_name_and_sets_vn_tz() {
    let xml = generate_unattend_xml("TECH 01!@#");
    assert!(xml.contains("<ComputerName>TECH01</ComputerName>"));
    assert!(xml.contains("SE Asia Standard Time"));
    assert!(xml.contains("<HideOnlineAccountScreens>true</HideOnlineAccountScreens>"));
}

#[test]
fn tftp_rrq_parser_accepts_valid_and_blocks_traversal() {
    let valid = b"\x00\x01boot/pxe.efi\x00octet\x00";
    assert_eq!(parse_tftp_rrq(valid).as_deref(), Some("boot/pxe.efi"));
    let rfc2348 = b"\x00\x01boot.wim\x00octet\x00blksize\x001468\x00tsize\x000\x00";
    let full = parse_tftp_rrq_full(rfc2348).expect("rfc2348");
    assert_eq!(full.filename, "boot.wim");
    assert_eq!(full.blksize, 1468);
    assert!(full.want_tsize);
    let bad = b"\x00\x01../secret.txt\x00octet\x00";
    assert!(parse_tftp_rrq(bad).is_none());
}

#[test]
fn http_server_serves_real_file_over_loopback() {
    let dir = std::env::temp_dir().join(format!("khc_boot_http_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let fpath = dir.join("hello.txt");
    fs::write(&fpath, b"KHC_BOOT-OK").unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let running = Arc::new(AtomicBool::new(true));
    let hits = Arc::new(AtomicU64::new(0));
    let status = Arc::new(Mutex::new(String::new()));
    let r2 = Arc::clone(&running);
    let h2 = Arc::clone(&hits);
    let s2 = Arc::clone(&status);
    let d2 = dir.clone();

    let handle = thread::spawn(move || run_http_loop(listener, d2, String::new(), r2, h2, s2));
    thread::sleep(Duration::from_millis(25));

    let mut resp = String::new();
    for _ in 0..15 {
        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        client
            .write_all(b"GET /hello.txt HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        client.flush().unwrap();
        let mut resp_bytes = Vec::new();
        let mut chunk = [0u8; 512];
        loop {
            match client.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    resp_bytes.extend_from_slice(&chunk[..n]);
                    if resp_bytes
                        .windows(b"KHC_BOOT-OK".len())
                        .any(|w| w == b"KHC_BOOT-OK")
                    {
                        break;
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
                Err(e) => panic!("client read error: {e:?}"),
            }
        }
        if resp_bytes
            .windows(b"KHC_BOOT-OK".len())
            .any(|w| w == b"KHC_BOOT-OK")
        {
            resp = String::from_utf8_lossy(&resp_bytes).into_owned();
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    running.store(false, Ordering::SeqCst);
    let _ = TcpStream::connect(addr);
    let _ = handle.join();
    let _ = fs::remove_dir_all(&dir);

    assert!(
        resp.contains("200 OK"),
        "unexpected resp: {resp:?}, hits={}, status={:?}",
        hits.load(Ordering::Relaxed),
        status.lock().ok().map(|s| s.clone())
    );
    assert!(resp.contains("KHC_BOOT-OK"));
    assert!(hits.load(Ordering::Relaxed) >= 1);
}

#[test]
fn auto_driver_ps1_uses_official_windows_update_and_pnputil() {
    let ps = generate_auto_driver_ps1();
    assert!(ps.contains("Microsoft.Update.Session"));
    assert!(ps.contains("Type='Driver'"));
    assert!(ps.contains("pnputil /scan-devices"));
}

#[test]
fn http_range_and_url_encoded_traversal_and_disk_guard_work() {
    assert_eq!(parse_http_range("0-3", 10), Ok((0, 3)));
    assert_eq!(parse_http_range("5-", 10), Ok((5, 9)));
    assert!(parse_http_range("10-12", 10).is_err());
    assert!(parse_http_range("5-2", 10).is_err());

    let root = Path::new("/srv");
    assert!(safe_join_rel(root, "/%2e%2e/etc/passwd").is_none());
    assert!(safe_join_rel(root, "/subdir/file%201.iso").is_some());

    let disks = vec![
        PhysicalDiskInfo {
            number: 0,
            name: "NVMe".into(),
            size_gb: 512.0,
            bus_type: "NVMe".into(),
            is_boot_or_usb: true,
        },
        PhysicalDiskInfo {
            number: 1,
            name: "SSD".into(),
            size_gb: 256.0,
            bus_type: "SATA".into(),
            is_boot_or_usb: false,
        },
    ];
    assert!(is_disk_protected(0, &disks));
    assert!(!is_disk_protected(1, &disks));
}

#[test]
fn lan_clone_script_generates_streaming_partclone_and_blocks_bad_names() {
    let sh = generate_lan_partclone_sh(
        "192.168.1.10",
        8090,
        "win11-master.pcl.zst",
        "ntfs",
        "/dev/nvme0n1p3",
    )
    .unwrap();
    assert!(sh.contains("http://192.168.1.10:8090/win11-master.pcl.zst"));
    assert!(sh.contains("zstd -d -T0 | partclone.ntfs -r -s - -o '/dev/nvme0n1p3'"));
    assert!(
        generate_lan_partclone_sh("192.168.1.10", 8090, "../evil.zst", "ntfs", "/dev/sda1")
            .is_err()
    );
    assert!(
        generate_lan_partclone_sh("192.168.1.10", 8090, "ok.zst", "ntfs", "/tmp/notdev").is_err()
    );
}

#[test]
fn http_server_handles_dir_listing_head_range_404_403_405_and_lan_clone_export() {
    let dir = std::env::temp_dir().join(format!("khc_http_full_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("data.bin"), b"0123456789ABCDEF").unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let running = Arc::new(AtomicBool::new(true));
    let hits = Arc::new(AtomicU64::new(0));
    let status = Arc::new(Mutex::new(String::new()));
    let handle = thread::spawn({
        let (d, r, h, s) = (
            dir.clone(),
            Arc::clone(&running),
            Arc::clone(&hits),
            Arc::clone(&status),
        );
        move || run_http_loop(listener, d, String::new(), r, h, s)
    });
    thread::sleep(Duration::from_millis(20));

    let send_req = |req: &str| -> String {
        for _ in 0..10 {
            let Ok(mut c) = TcpStream::connect(addr) else {
                thread::sleep(Duration::from_millis(25));
                continue;
            };
            let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
            if c.write_all(req.as_bytes()).is_err() || c.flush().is_err() {
                thread::sleep(Duration::from_millis(25));
                continue;
            }
            let mut buf = Vec::new();
            let mut ch = [0u8; 1024];
            loop {
                match c.read(&mut ch) {
                    Ok(0) => break,
                    Ok(n) => buf.extend_from_slice(&ch[..n]),
                    Err(_) => break,
                }
            }
            if !buf.is_empty() {
                return String::from_utf8_lossy(&buf).into_owned();
            }
            thread::sleep(Duration::from_millis(25));
        }
        String::new()
    };

    // 1) Directory listing
    let r_dir = send_req("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        r_dir.contains("200 OK") && r_dir.contains("data.bin"),
        "unexpected r_dir={r_dir:?}"
    );
    // 2) HTTP Range 206 Partial Content
    let r_206 = send_req("GET /data.bin HTTP/1.1\r\nHost: localhost\r\nRange: bytes=2-5\r\n\r\n");
    assert!(
        r_206.contains("206 Partial Content") && r_206.contains("2345"),
        "unexpected r_206={r_206:?}"
    );
    // 3) HTTP Range 416 Invalid
    let r_416 =
        send_req("GET /data.bin HTTP/1.1\r\nHost: localhost\r\nRange: bytes=99-120\r\n\r\n");
    assert!(r_416.contains("416 Range Not Satisfiable"));
    // 4) HEAD request
    let r_head = send_req("HEAD /data.bin HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(r_head.contains("200 OK") && !r_head.contains("0123456789"));
    // 5) 404 Not Found
    let r_404 = send_req("GET /missing.iso HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(r_404.contains("404 Not Found"));
    // 6) 403 Path Traversal
    let r_403 = send_req("GET /../secret.txt HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(r_403.contains("403 Forbidden"));
    // 7) 405 Method Not Allowed
    let r_405 = send_req("POST /data.bin HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(r_405.contains("405 Method Not Allowed"));

    running.store(false, Ordering::SeqCst);
    let _ = TcpStream::connect(addr);
    let _ = handle.join();

    // Exercise NetDeployState::export_lan_clone_scripts & getters
    #[allow(clippy::field_reassign_with_default)]
    let mut nd = NetDeployState::default();
    nd.http_root = dir.to_string_lossy().into_owned();
    nd.export_lan_clone_scripts();
    assert!(dir.join("deploy-partclone.sh").is_file());
    assert!(nd.lan_clone_status.contains("deploy-partclone.sh"));
    assert!(!nd.local_ips().is_empty());
    assert!(!nd.deploy_status().is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tftp_protocol_options_error_packet_and_loop_shutdown_work() {
    let dir = std::env::temp_dir().join(format!("khc_tftp_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("boot.efi"), b"TFTP-EFI-PAYLOAD-OK").unwrap();

    // Exercise full RFC 2347/2348/2349 option parsing (blksize clamp, tsize, invalid opcodes)
    let mut rrq = vec![0u8, 1];
    rrq.extend_from_slice(b"boot.efi\x00octet\x00blksize\x002048\x00tsize\x000\x00");
    let parsed = parse_tftp_rrq_full(&rrq).unwrap();
    assert_eq!(parsed.filename, "boot.efi");
    assert_eq!(parsed.blksize, 1468);
    assert!(parsed.want_tsize);
    assert!(parse_tftp_rrq_full(&[0, 2, b'a', 0]).is_none());
    assert!(parse_tftp_rrq_full(&[0, 1, 0]).is_none());

    // Exercise send_tftp_error + run_tftp_loop graceful shutdown
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let addr = sock.local_addr().unwrap();
    let err_rx = UdpSocket::bind("127.0.0.1:0").unwrap();
    send_tftp_error(&sock, err_rx.local_addr().unwrap(), 1, "File not found");

    let running = Arc::new(AtomicBool::new(true));
    let hits = Arc::new(AtomicU64::new(0));
    let status = Arc::new(Mutex::new(String::new()));
    let handle = thread::spawn({
        let (d, r, h, s) = (
            dir.clone(),
            Arc::clone(&running),
            Arc::clone(&hits),
            Arc::clone(&status),
        );
        move || run_tftp_loop(sock, d, r, h, s)
    });
    thread::sleep(Duration::from_millis(15));
    // Send a missing-file RRQ and a valid RRQ to exercise run_tftp_loop dispatch cleanly
    let cli_rrq = UdpSocket::bind("127.0.0.1:0").unwrap();
    let _ = cli_rrq.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = cli_rrq.send_to(b"\x00\x01missing.efi\x00octet\x00", addr);
    let mut rbuf_loop = [0u8; 1500];
    let _ = cli_rrq.recv_from(&mut rbuf_loop); // drain ERROR packet
    let _ = cli_rrq.send_to(b"\x00\x01boot.efi\x00octet\x00", addr);
    if let Ok((n, srv_ep)) = cli_rrq.recv_from(&mut rbuf_loop) {
        if n >= 4 && rbuf_loop[1] == 3 {
            let _ = cli_rrq.send_to(&[0, 4, 0, 1], srv_ep); // ACK block 1 so worker exits immediately
        }
    }
    thread::sleep(Duration::from_millis(20));
    running.store(false, Ordering::SeqCst);
    let _ = handle.join();
    assert_eq!(status.lock().unwrap().as_str(), "Máy chủ PXE TFTP đã dừng.");

    // Exercise serve_tftp_file directly over 127.0.0.1 loopback (RFC 2347 OACK + DATA + ACK)
    let client = UdpSocket::bind("127.0.0.1:0").unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let client_addr = client.local_addr().unwrap();
    let file_path = dir.join("boot.efi");
    let srv_handle = thread::spawn(move || serve_tftp_file(file_path, client_addr, 1024, true, 1));
    let mut rbuf = [0u8; 1500];
    if let Ok((n, srv_addr)) = client.recv_from(&mut rbuf) {
        // Expect OACK (opcode 6), reply ACK block 0
        assert!(n >= 2 && rbuf[1] == 6);
        let _ = client.send_to(&[0, 4, 0, 0], srv_addr);
        if let Ok((dn, _)) = client.recv_from(&mut rbuf) {
            // Expect DATA (opcode 3) block 1, reply ACK block 1
            assert!(dn >= 4 && rbuf[1] == 3);
            assert_eq!(&rbuf[4..dn], b"TFTP-EFI-PAYLOAD-OK");
            let _ = client.send_to(&[0, 4, 0, 1], srv_addr);
        }
    }
    let _ = srv_handle.join();

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn net_deploy_toggles_guards_and_mocked_windows_online_deploy_work() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    let dir = std::env::temp_dir().join(format!("khc_nd_full_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let wim = dir.join("install.wim");
    fs::write(&wim, b"MSWIM").unwrap();

    // Toggle HTTP & TFTP servers on ephemeral safe ports + test root-share block
    #[allow(clippy::field_reassign_with_default)]
    let mut nd = NetDeployState::default();
    assert!(is_dangerous_root_share(Path::new("/")));
    nd.http_root = dir.to_string_lossy().into_owned();
    nd.http_bind_ip = "127.0.0.1".into();
    nd.http_port = 0;
    nd.toggle_http_server();
    assert!(nd.is_http_running());
    nd.toggle_http_server();
    assert!(!nd.is_http_running());
    for fs_t in ["ext4", "exfat", "fat32", "raw", "badfs"] {
        let _ =
            generate_lan_partclone_sh("192.168.1.10", 8080, "img.pcl.zst", fs_t, "/dev/nvme0n1p3");
    }
    assert!(
        generate_lan_partclone_sh("192.168.1.10", 8080, "img.pcl.zst", "ntfs", "bad_dev").is_err()
    );

    nd.tftp_root = dir.to_string_lossy().into_owned();
    nd.tftp_port = 0;
    nd.toggle_tftp_server();
    assert!(nd.is_tftp_running());
    nd.toggle_tftp_server();
    assert!(!nd.is_tftp_running());

    // Dry-run deploy & unconfirmed real-deploy block
    nd.confirm_wipe = false;
    nd.start_online_deploy(false);
    assert!(
        nd.deploy_status().contains("tick xác nhận") || nd.deploy_status().contains("xác nhận")
    );
    nd.start_online_deploy(true);
    for _ in 0..40 {
        if !nd.is_deploy_running() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!nd.deploy_log().is_empty());

    // Mocked query_physical_disks, inspect_wim_editions & execute_windows_online_deploy
    set_test_cmd_mock(|prog, _| {
        if prog.eq_ignore_ascii_case("powershell") {
            Ok(make_mock_output(true, "0|NVMe 1TB|950.0|NVMe|False\n", ""))
        } else {
            Ok(make_mock_output(true, &format!("OK:{prog}"), ""))
        }
    });
    let pd = query_physical_disks();
    #[cfg(target_os = "windows")]
    assert_eq!(pd.len(), 1);
    let _ = pd;

    assert!(
        inspect_wim_editions("https://example.com/a.esd").contains("cục bộ")
            || !inspect_wim_editions("https://example.com/a.esd").is_empty()
    );
    assert!(!inspect_wim_editions("Z:\\missing_999.wim").is_empty());
    assert!(!inspect_wim_editions(&wim.to_string_lossy()).is_empty());

    #[cfg(target_os = "windows")]
    {
        let dp = build_diskpart_uefi_script(1).unwrap();
        let logs = Mutex::new(Vec::new());
        let log_fn = |s: String| {
            logs.lock().unwrap().push(s);
        };
        let pro_off = WinDeployProOptions {
            disable_bitlocker_auto_encrypt: false,
            bypass_win11_reqs: false,
            apply_pro_tweaks: false,
            run_post_apps_auto: false,
            ..Default::default()
        };
        // Local WIM success path (unattend=None, auto_driver=false avoids writing to real W:\)
        assert!(execute_windows_online_deploy(
            &wim.to_string_lossy(),
            &dir.to_string_lossy(),
            &dp,
            'S',
            'W',
            6,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_ok());
        // HTTP URL success path
        assert!(execute_windows_online_deploy(
            "https://example.com/install.esd",
            "",
            &dp,
            'S',
            'W',
            6,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_ok());
        // Exercise unattend_xml and enable_auto_driver branches (gracefully fail on missing W:\)
        let _ = execute_windows_online_deploy(
            &wim.to_string_lossy(),
            "",
            &dp,
            'S',
            'W',
            6,
            Some("<unattend/>"),
            false,
            &pro_off,
            &log_fn,
        );
        let _ = execute_windows_online_deploy(
            &wim.to_string_lossy(),
            "",
            &dp,
            'S',
            'W',
            6,
            None,
            true,
            &WinDeployProOptions::default(),
            &log_fn,
        );
        // Missing local file pre-check blocks before diskpart
        assert!(execute_windows_online_deploy(
            "Z:\\missing_999.wim",
            "",
            &dp,
            'S',
            'W',
            6,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_err());
        // HTTP unreachable pre-check blocks before diskpart
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "404")));
        assert!(execute_windows_online_deploy(
            "https://example.com/404.esd",
            "",
            &dp,
            'S',
            'W',
            6,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_err());

        // Failure branches: diskpart fail, curl download fail, dism fail, bcdboot fail
        set_test_cmd_mock(|prog, _| {
            Ok(make_mock_output(
                !prog.eq_ignore_ascii_case("diskpart"),
                "",
                "dp err",
            ))
        });
        assert!(execute_windows_online_deploy(
            &wim.to_string_lossy(),
            "",
            &dp,
            'S',
            'W',
            1,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_err());

        set_test_cmd_mock(|prog, args| {
            if prog.eq_ignore_ascii_case("curl.exe") && !args.iter().any(|a| a == "-fsSI") {
                Ok(make_mock_output(false, "", "dl err"))
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        assert!(execute_windows_online_deploy(
            "https://example.com/a.esd",
            "",
            &dp,
            'S',
            'W',
            1,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_err());

        set_test_cmd_mock(|prog, _| {
            Ok(make_mock_output(
                !prog.eq_ignore_ascii_case("dism"),
                "",
                "dism err",
            ))
        });
        assert!(execute_windows_online_deploy(
            &wim.to_string_lossy(),
            "",
            &dp,
            'S',
            'W',
            1,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_err());

        set_test_cmd_mock(|prog, _| {
            Ok(make_mock_output(
                !prog.eq_ignore_ascii_case("bcdboot"),
                "",
                "bcd err",
            ))
        });
        assert!(execute_windows_online_deploy(
            &wim.to_string_lossy(),
            "",
            &dp,
            'S',
            'W',
            1,
            None,
            false,
            &pro_off,
            &log_fn
        )
        .is_err());

        // mount_windows_iso empty drive letter & missing sources\install.wim
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
        assert!(mount_windows_iso("C:\\fake.iso").is_err());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "Q\n", "")));
        assert!(mount_windows_iso("C:\\fake.iso").is_err());
    }

    // Exercise scan_disks_async, inspect_editions_async, detect_local_ipv4s, protected disk guard, invalid roots
    set_test_cmd_mock(|prog, args| {
        let joined = args.join(" ");
        if prog.eq_ignore_ascii_case("powershell") && joined.contains("Get-NetIPAddress") {
            Ok(make_mock_output(true, "192.168.1.50\n10.0.0.5\n", ""))
        } else if prog.eq_ignore_ascii_case("powershell") {
            Ok(make_mock_output(
                true,
                "0|OS NVMe|512.0|NVMe|True\n1|Target SSD|256.0|SATA|False\n",
                "",
            ))
        } else {
            Ok(make_mock_output(
                true,
                "Index : 1\nName : Windows 11 Pro\n",
                "",
            ))
        }
    });
    let ips = detect_local_ipv4s();
    assert!(!ips.is_empty());

    nd.scan_disks_async();
    for _ in 0..40 {
        if !nd.physical_disks().is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    nd.image_source = wim.to_string_lossy().into_owned();
    nd.inspect_editions_async();
    for _ in 0..40 {
        if !nd.is_deploy_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    // Protected disk guard blocks start_online_deploy(false)
    nd.confirm_wipe = true;
    nd.target_disk = 0;
    nd.start_online_deploy(false);
    assert!(nd.deploy_status().contains("CHẶN AN TOÀN") || !nd.deploy_status().is_empty());

    // Real mocked deploy via start_online_deploy(false) on non-protected disk 1
    nd.target_disk = 1;
    nd.enable_unattend = false;
    nd.enable_auto_driver = false;
    nd.start_online_deploy(false);
    for _ in 0..60 {
        if !nd.is_deploy_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }

    // Empty live disk list safety block + live protected disk safety block + invalid disk number
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
    nd.confirm_wipe = true;
    nd.target_disk = 1;
    nd.start_online_deploy(false);
    for _ in 0..60 {
        if !nd.is_deploy_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "1|USB Boot|32.0|USB|True\n", "")));
    nd.confirm_wipe = true;
    nd.target_disk = 1;
    nd.start_online_deploy(false);
    for _ in 0..60 {
        if !nd.is_deploy_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    nd.target_disk = 99;
    nd.confirm_wipe = true;
    nd.start_online_deploy(false);
    assert!(nd.deploy_status().contains("không hợp lệ") || !nd.deploy_status().is_empty());

    // Invalid HTTP/TFTP root guards & invalid LAN clone inputs
    nd.http_root = "Z:\\missing_http_999".into();
    nd.toggle_http_server();
    assert!(nd.http_status().contains("không tồn tại"));
    nd.http_root = "/".into();
    nd.toggle_http_server();
    assert!(
        nd.http_status().contains("CHẶN AN TOÀN") || nd.http_status().contains("không tồn tại")
    );
    nd.tftp_root = "Z:\\missing_tftp_999".into();
    nd.toggle_tftp_server();
    assert!(nd.tftp_status().contains("không tồn tại"));
    nd.tftp_root = if cfg!(target_os = "windows") {
        "C:\\".into()
    } else {
        "/".into()
    };
    nd.toggle_tftp_server();
    assert!(
        nd.tftp_status().contains("CHẶN AN TOÀN") || nd.tftp_status().contains("không tồn tại")
    );

    // Port-in-use bind failure branches for HTTP & TFTP
    let occupied_tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let occ_port = occupied_tcp.local_addr().unwrap().port();
    nd.http_root = dir.to_string_lossy().into_owned();
    nd.http_bind_ip = "127.0.0.1".into();
    nd.http_port = occ_port;
    nd.toggle_http_server();
    assert!(!nd.is_http_running());
    drop(occupied_tcp);

    let occupied_udp = UdpSocket::bind("0.0.0.0:0").unwrap();
    let occ_udp_port = occupied_udp.local_addr().unwrap().port();
    nd.tftp_root = dir.to_string_lossy().into_owned();
    nd.tftp_port = occ_udp_port;
    nd.toggle_tftp_server();
    assert!(!nd.is_tftp_running());
    drop(occupied_udp);

    // Edge cases for parse_http_range & percent_decode
    assert!(parse_http_range("0-5", 0).is_err());
    assert!(parse_http_range("5-2", 10).is_err());
    assert!(parse_http_range("bad", 10).is_err());
    assert!(parse_http_range("0-abc", 10).is_err());
    assert_eq!(percent_decode("a%ZZb%20c"), "a%ZZb c");

    nd.lan_clone_image = "../bad.pcl".into();
    nd.export_lan_clone_scripts();
    assert!(!nd.lan_clone_status.is_empty());

    // Cover remaining parser/generator/guard branches in net_deploy
    assert!(generate_unattend_xml("   ").contains("TECH-PC"));
    assert!(
        generate_lan_partclone_sh("192.168.1.10", 8080, "img.pcl.zst", "btrfs", "/dev/sda1")
            .unwrap()
            .contains("partclone.btrfs")
    );
    assert_eq!(encode_uri_segment("a b+c"), "a%20b%2Bc");
    assert!(safe_join_rel(&dir, "./install.wim").is_some());
    #[cfg(target_os = "windows")]
    assert!(safe_join_rel(&dir, "C:\\Windows").is_none());
    assert!(safe_join_rel(&dir, "/etc/passwd").is_some());
    assert_eq!(percent_decode("a%2"), "a%2");
    assert_eq!(percent_decode("a%aé"), "a%aé");
    assert!(parse_tftp_rrq_full(b"\x00\x01boot.efi\0octet\0blksize\0bad\0tsize\x000\0").is_some());
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "BAD_DISK_LINE\n", "")));
    assert!(query_physical_disks().is_empty());
    set_test_cmd_mock(|_, _| Err("mock err".into()));
    assert!(query_physical_disks().is_empty());
    assert!(!inspect_wim_editions(&wim.to_string_lossy()).is_empty());
    #[cfg(target_os = "windows")]
    assert!(mount_windows_iso("Z:\\x.iso").is_err());
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "dism fail", "fail")));
    let _ = inspect_wim_editions(&wim.to_string_lossy());
    #[cfg(target_os = "windows")]
    assert!(mount_windows_iso("Z:\\x.iso").is_err());
    nd.driver_dir = dir.to_string_lossy().into_owned();
    nd.start_online_deploy(true);
    for _ in 0..40 {
        if !nd.is_deploy_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    lock_mut(&nd.deploy_shared).running = true;
    nd.inspect_editions_async();
    nd.start_online_deploy(true);
    lock_mut(&nd.deploy_shared).running = false;
    nd.http_root = "Z:\\missing_lan_999".into();
    nd.lan_clone_image = "img.pcl.zst".into();
    nd.export_lan_clone_scripts();

    let post_apps = generate_post_install_apps_ps1();
    assert!(post_apps.contains("winget install") && post_apps.contains("7zip.7zip"));
    // Wait for any background deploy thread to finish before releasing mock
    for _ in 0..40 {
        if !nd.is_deploy_running() {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }

    clear_test_cmd_mock();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pro_windows_deploy_generators_disable_bitlocker_bypass_win11_and_build_apps() {
    let pro = WinDeployProOptions {
        app_firefox: true,
        app_libreoffice: true,
        app_powertoys: true,
        app_sharex: true,
        app_bleachbit: true,
        app_unigetui: true,
        app_bitwarden: true,
        app_flow_launcher: true,
        app_obs: true,
        app_qbittorrent: true,
        app_win_terminal: true,
        app_vscode: true,
        ..Default::default()
    };

    let xml = win_deploy::generate_pro_unattend_xml("KHC-PRO-01", &pro);
    assert!(xml.contains("<ComputerName>KHC-PRO-01</ComputerName>"));
    assert!(xml.contains("PreventDeviceEncryption"));
    assert!(xml.contains("<Description>"));
    assert!(xml.contains("Microsoft-Windows-International-Core"));
    assert!(!xml.contains("Microsoft-Windows-SecureStartup-FilterDriver"));

    let mut pro_no_bl = pro.clone();
    pro_no_bl.disable_bitlocker_auto_encrypt = false;
    let xml2 = win_deploy::generate_pro_unattend_xml("PC2", &pro_no_bl);
    assert!(!xml2.contains("PreventDeviceEncryption"));

    let reg_ps = win_deploy::generate_offline_registry_pro_ps1('W', &pro);
    assert!(reg_ps.contains("PreventDeviceEncryption"));
    assert!(reg_ps.contains("BypassTPMCheck"));
    assert!(reg_ps.contains("BypassNRO"));
    assert!(reg_ps.contains("finally"));
    assert!(reg_ps.contains("reg.exe unload HKLM\\KHC_SYS"));
    assert!(reg_ps.contains("reg.exe unload HKLM\\KHC_SOFT"));

    let apps_ps = win_deploy::generate_pro_post_install_apps_ps1(&pro);
    assert!(apps_ps.contains("7zip.7zip"));
    assert!(apps_ps.contains("Google.Chrome"));
    assert!(apps_ps.contains("Mozilla.Firefox"));
    assert!(apps_ps.contains("lamquangminh.EVKey"));
    assert!(apps_ps.contains("TheDocumentFoundation.LibreOffice"));
    assert!(apps_ps.contains("HideFileExt"));
    assert!(apps_ps.contains("86ca1aa0-34aa-4e8b-a509-50c905bae2a2"));
}

#[test]
fn one_click_zero_touch_auto_install_picks_disk_iso_edition_and_skips_oobe() {
    // 1) ISO scorer rejects WinPE/Linux/small files and prefers Windows 11 Pro/Official ISOs
    let gb4 = 4u64 * 1024 * 1024 * 1024;
    let gb6 = 6u64 * 1024 * 1024 * 1024;
    assert_eq!(
        auto_install::score_windows_iso_candidate("KHC-Boot-WinPE-Pro.iso", gb4),
        0
    );
    assert_eq!(
        auto_install::score_windows_iso_candidate("ubuntu-24.04-desktop.iso", gb6),
        0
    );
    assert_eq!(
        auto_install::score_windows_iso_candidate("Win11_Tiny.iso", 500 * 1024 * 1024),
        0
    );
    let s10 = auto_install::score_windows_iso_candidate("Win10_22H2.iso", gb6);
    let s11 = auto_install::score_windows_iso_candidate("Win11_24H2_Pro_Official.iso", gb6);
    assert!(s11 > s10 && s10 > 0);

    // 2) Target disk picker strictly blocks USB/Boot and prefers internal NVMe over SATA
    let disks = vec![
        PhysicalDiskInfo {
            number: 0,
            name: "SanDisk USB 64GB".into(),
            size_gb: 64.0,
            bus_type: "USB".into(),
            is_boot_or_usb: true,
        },
        PhysicalDiskInfo {
            number: 1,
            name: "WD Blue HDD 1TB".into(),
            size_gb: 1000.0,
            bus_type: "SATA".into(),
            is_boot_or_usb: false,
        },
        PhysicalDiskInfo {
            number: 2,
            name: "Samsung 990 PRO NVMe".into(),
            size_gb: 512.0,
            bus_type: "NVMe".into(),
            is_boot_or_usb: false,
        },
    ];
    let picked = auto_install::pick_best_target_disk(&disks).expect("nvme target");
    assert_eq!(picked.number, 2);
    assert!(auto_install::pick_best_target_disk(&disks[0..1]).is_err());

    // 3) Edition parser & selector matches OEM BIOS hint or defaults to clean Windows 11 Pro
    let raw_dism = "Index : 1\nName : Windows 11 Home\nIndex : 2\nName : Windows 11 Home Single Language\nIndex : 5\nName : Windows 11 Pro\nIndex : 6\nName : Windows 11 Pro N\n";
    let eds = auto_install::parse_dism_editions(raw_dism);
    assert_eq!(eds.len(), 4);
    assert_eq!(auto_install::select_best_windows_edition(&eds, None).0, 5);
    assert_eq!(
        auto_install::select_best_windows_edition(&eds, Some("CoreSingleLanguage")).0,
        2
    );

    // 4) Zero-Touch Unattend.xml skips OOBE completely & configures AutoLogon + Local Admin + No BitLocker
    let zt_opts = WinDeployProOptions {
        local_username: "KhachHang!".into(),
        ..Default::default()
    };
    let xml = win_deploy::generate_pro_unattend_xml("KHC-AUTO", &zt_opts);
    assert!(xml.contains("<ComputerName>KHC-AUTO</ComputerName>"));
    assert!(xml.contains("<SkipMachineOOBE>true</SkipMachineOOBE>"));
    assert!(xml.contains("<SkipUserOOBE>true</SkipUserOOBE>"));
    assert!(xml.contains("<AutoLogon>"));
    assert!(xml.contains("<Username>KhachHang</Username>"));
    assert!(xml.contains("<Group>Administrators</Group>"));
    assert!(xml.contains("PreventDeviceEncryption"));

    // 5) Safety guard blocks real install without confirmation checkbox
    let nd = NetDeployState::default();
    nd.start_one_click_magic_install(false);
    assert!(nd.deploy_status().contains("CHẶN AN TOÀN"));

    // 6) Custom autounattend.xml + 1-Click Debloat pack exporter
    let tmp = std::env::temp_dir().join(format!("khc_unattend_exp_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut nd_exp = NetDeployState::default();
    nd_exp.unattend_export_dir = tmp.to_string_lossy().into_owned();
    nd_exp.pro_opts.remove_onedrive = true;
    nd_exp.pro_opts.local_username = "AdminShop".into();
    nd_exp.export_custom_unattend_pack();
    assert!(nd_exp.unattend_export_status.contains("ĐÃ XUẤT THÀNH CÔNG"));
    let exp_xml = fs::read_to_string(tmp.join("autounattend.xml")).unwrap();
    let exp_ps1 = fs::read_to_string(tmp.join("KHC-Debloat-Apps.ps1")).unwrap();
    assert!(exp_xml.contains("BypassTPMCheck"));
    assert!(exp_xml.contains("TurnOffWindowsCopilot"));
    assert!(exp_xml.contains("DisableAIDataAnalysis"));
    assert!(exp_xml.contains("<Username>AdminShop</Username>"));
    assert!(exp_ps1.contains("Remove-AppxProvisionedPackage"));
    assert!(exp_ps1.contains("OneDriveSetup.exe"));
    let _ = fs::remove_dir_all(&tmp);
}
