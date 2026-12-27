use super::*;
use crate::modules::platform::fmt_cmd_output;
use std::time::Duration;

#[test]
fn rescue_gui_command_builders_validate_inputs_and_block_injection() {
    let c1 = build_chntpw_unlock_cmd("/mnt/win", "Administrator").unwrap();
    assert!(c1.contains("chntpw -u 'Administrator' '/mnt/win/Windows/System32/config/SAM'"));
    assert!(build_chntpw_unlock_cmd("/mnt/win;rm -rf /", "Admin").is_err());

    let k = "123456-234567-345678-456789-567890-678901-789012-890123";
    let c2 = build_dislocker_mount_cmd("/dev/nvme0n1p3", k, "/mnt/khc-bitlocker").unwrap();
    assert!(c2.contains("dislocker -V '/dev/nvme0n1p3'"));
    assert!(c2.contains("mount -o loop,ro"));
    assert!(build_dislocker_mount_cmd("/dev/sda;id", k, "/mnt/x").is_err());

    let c3 = build_ddrescue_cmd("/dev/sda", "/mnt/backup/disk.img").unwrap();
    assert!(c3.contains(
        "ddrescue -f -n '/dev/sda' '/mnt/backup/disk.img' '/mnt/backup/disk.img.mapfile'"
    ));
}

#[test]
fn bitlocker_key_validator_enforces_48_digit_format() {
    assert!(is_valid_bitlocker_key(
        "123456-234567-345678-456789-567890-678901-789012-890123"
    ));
    assert!(!is_valid_bitlocker_key("123456-SHORT"));
    assert!(!is_valid_bitlocker_key(
        "12345A-234567-345678-456789-567890-678901-789012-890123"
    ));
}

#[test]
fn wim_edition_parser_extracts_dism_and_wimlib_indexes() {
    let dism_out = "Index : 1\nName : Windows 11 Home\nIndex : 6\nName : Windows 11 Pro\n";
    let eds = parse_wim_editions(dism_out);
    assert_eq!(
        eds,
        vec![
            WimEdition {
                index: 1,
                name: "Windows 11 Home".to_string()
            },
            WimEdition {
                index: 6,
                name: "Windows 11 Pro".to_string()
            },
        ]
    );
}

#[test]
fn offline_win_safety_guards_and_mocked_commands_execute_cleanly() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};

    // Safety guards block dangerous ops without confirmation
    let mut st = OfflineWinState {
        confirm_dangerous_op: false,
        ..Default::default()
    };
    st.start_chntpw_unlock_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.start_ddrescue_clone_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.restore_bcd_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.apply_wim_restore_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.repair_windows_boot_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.reboot_to_firmware_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.deploy_windows_wim_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.uefi_bootnext_hex = "ZZ".into();
    st.set_uefi_bootnext_async();
    assert!(st.output().contains("4 ký tự hex"));
    st.recovery_key = "BAD".into();
    st.unlock_bitlocker_async();
    assert!(st.output().contains("48 chữ số"));

    // Exercise ALL OS command wrappers safely via thread-local mock (zero real disk/system impact)
    set_test_cmd_mock(|prog, args| {
        Ok(make_mock_output(
            true,
            &format!("OK:{prog}:{}", args.join(" ")),
            "",
        ))
    });
    assert!(!run_bitlocker_status().is_empty());
    assert!(!run_bitlocker_unlock(
        'C',
        "123456-234567-345678-456789-567890-678901-789012-890123"
    )
    .is_empty());
    assert!(!run_list_boot_entries().is_empty());
    assert!(!run_bcd_export("bcd.bak").is_empty());
    assert!(!run_bcd_import("nonexistent_bcd_999.bak").is_empty());
    assert!(!run_wim_info("nonexistent_999.wim").is_empty());
    assert!(!run_boot_repair('C', Some('S'), "ALL").is_empty());
    assert!(!run_set_uefi_bootnext("0001").is_empty());
    assert!(!run_reboot_to_firmware().is_empty());
    assert!(!run_wim_capture('C', "out.wim").is_empty());
    assert!(!run_wim_apply("nonexistent_999.wim", 'W').is_empty());
    assert!(!run_export_drivers("drivers_out", false, 'C').is_empty());
    assert!(!run_export_drivers("drivers_out", true, 'D').is_empty());
    assert!(!run_list_accounts().is_empty());

    let tmp_wim = std::env::temp_dir().join(format!("khc_mock_{}.wim", std::process::id()));
    let _ = std::fs::write(&tmp_wim, b"MSWIM");
    let wim_s = tmp_wim.to_string_lossy().to_string();
    assert!(!run_wim_info(&wim_s).is_empty());
    assert!(!run_wim_apply(&wim_s, 'W').is_empty());
    assert!(!run_win_deploy(&wim_s, 6, 'W', Some('S'), true, None).is_empty());
    let _ = std::fs::remove_file(&tmp_wim);
    clear_test_cmd_mock();

    // Test hibernation guard in chntpw + rescue shell command wrapper
    let h_dir = std::env::temp_dir().join(format!("khc_hib_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&h_dir);
    let _ = std::fs::write(h_dir.join("hiberfil.sys"), b"HIBR");
    st.confirm_dangerous_op = true;
    st.linux_win_mount = h_dir.to_string_lossy().into_owned();
    st.start_chntpw_unlock_async();
    assert!(st.output().contains("hiberfil.sys"));
    let _ = std::fs::remove_dir_all(&h_dir);

    st.refresh_linux_partitions();
    let sh_out = run_rescue_shell_cmd("TestLabel", "echo ok");
    assert!(!sh_out.is_empty());

    // Exercise ALL async dispatchers safely with process-scoped mock
    set_test_cmd_mock(|prog, _| {
        Ok(make_mock_output(
            true,
            &format!("ASYNC-OK:{prog}\nIndex : 1\nName : Win11 Pro\n"),
            "",
        ))
    });
    let wait_idle = |s: &OfflineWinState| {
        for _ in 0..300 {
            if !s.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let tmp_w = std::env::temp_dir().join(format!("khc_ow_async_{}.wim", std::process::id()));
    let _ = std::fs::write(&tmp_w, b"MSWIM");
    st.wim_file_path = tmp_w.to_string_lossy().into_owned();
    st.bcd_backup_path = tmp_w.to_string_lossy().into_owned();
    st.confirm_dangerous_op = true;
    st.uefi_bootnext_hex = "0001".into();
    st.boot_repair_efi_drive = "S".into();
    st.recovery_key = "123456-234567-345678-456789-567890-678901-789012-890123".into();

    st.check_bitlocker_status_async();
    wait_idle(&st);
    st.unlock_bitlocker_async();
    wait_idle(&st);
    st.list_bcd_entries_async();
    wait_idle(&st);
    st.backup_bcd_async();
    wait_idle(&st);
    st.restore_bcd_async();
    wait_idle(&st);
    st.capture_wim_backup_async();
    wait_idle(&st);
    st.apply_wim_restore_async();
    wait_idle(&st);
    st.export_drivers_async(false);
    wait_idle(&st);
    st.export_drivers_async(true);
    wait_idle(&st);
    st.list_local_accounts_async();
    wait_idle(&st);
    st.inspect_wim_editions_async();
    wait_idle(&st);
    st.repair_windows_boot_async();
    wait_idle(&st);
    st.set_uefi_bootnext_async();
    wait_idle(&st);
    st.reboot_to_firmware_async();
    wait_idle(&st);
    let drv_dir = std::env::temp_dir();
    st.driver_export_dir = drv_dir.to_string_lossy().into_owned();
    st.wim_inject_drivers = true;
    st.deploy_windows_wim_async();
    wait_idle(&st);
    st.auto_mount_windows_ntfs_async();
    wait_idle(&st);
    st.recovery_key = "123456-234567-345678-456789-567890-678901-789012-890123".into();
    st.start_dislocker_mount_async();
    wait_idle(&st);
    st.start_ddrescue_clone_async();
    wait_idle(&st);

    // Exercise invalid input guards across OfflineWinState
    st.confirm_dangerous_op = false;
    st.restore_bcd_async();
    st.apply_wim_restore_async();
    st.deploy_windows_wim_async();
    st.reboot_to_firmware_async();
    st.start_ddrescue_clone_async();
    st.confirm_dangerous_op = true;
    st.bitlocker_drive = "".into();
    st.boot_repair_win_drive = "".into();
    st.check_bitlocker_status_async();
    st.unlock_bitlocker_async();
    st.repair_windows_boot_async();
    st.uefi_bootnext_hex = "ZZZ".into();
    st.set_uefi_bootnext_async();
    st.recovery_key = "bad-key".into();
    st.start_dislocker_mount_async();
    st.ddrescue_src = "bad;path".into();
    st.start_ddrescue_clone_async();
    st.wim_file_path = "Z:\\missing_999.wim".into();
    st.deploy_windows_wim_async();
    wait_idle(&st);

    // Cover remaining parser, validator, format, firmware, and busy re-entrancy branches
    let eds =
        parse_wim_editions("Name: OrphanNoIndex\nIndex: 1\nName:   \nIndex: 2\nName: Win10 Pro\n");
    assert_eq!(eds.len(), 1);
    assert_eq!(eds[0].index, 2);
    assert_eq!(eds[0].name, "Win10 Pro");
    assert!(build_chntpw_unlock_cmd("/mnt/win", "!!!").is_err());
    assert!(fmt_cmd_output(Ok(make_mock_output(true, "", ""))).contains("Hoàn tất"));
    assert!(fmt_cmd_output(Err("boom".into())).contains("Lỗi thực thi"));
    #[cfg(target_os = "windows")]
    assert!(
        run_win_deploy("Z:\\no_such_install_999.wim", 1, 'W', None, false, None)
            .contains("Không tìm thấy")
    );
    #[cfg(not(target_os = "windows"))]
    assert!(!run_win_deploy("/nonexistent/install.wim", 1, 'W', None, false, None).is_empty());
    assert!(!run_wim_capture('W', "Z:\\cap.wim").is_empty());

    let clean_mnt = std::env::temp_dir().join(format!("khc_chntpw_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&clean_mnt);
    st.linux_win_mount = clean_mnt.to_string_lossy().into_owned();
    st.sam_username = "!!!".into();
    st.start_chntpw_unlock_async();
    st.sam_username = "Administrator".into();
    st.start_chntpw_unlock_async();
    wait_idle(&st);
    let _ = std::fs::remove_dir_all(&clean_mnt);

    st.boot_repair_win_drive = "C".into();
    st.boot_repair_efi_drive = "".into();
    st.boot_repair_mode = "UEFI".into();
    st.repair_windows_boot_async();
    wait_idle(&st);
    st.boot_repair_mode = "BIOS".into();
    st.repair_windows_boot_async();
    wait_idle(&st);
    st.wim_file_path = tmp_w.to_string_lossy().into_owned();
    st.wim_inject_drivers = false;
    st.deploy_windows_wim_async();
    wait_idle(&st);

    // Busy re-entrancy guards (with valid non-empty paths!)
    st.wim_file_path = tmp_w.to_string_lossy().into_owned();
    st.wim_apply_drive = "W".into();
    st.confirm_dangerous_op = true;
    lock_mut(&st.shared).busy = true;
    st.inspect_wim_editions_async();
    st.deploy_windows_wim_async();
    st.capture_wim_backup_async();
    st.apply_wim_restore_async();
    lock_mut(&st.shared).busy = false;

    // Empty-path & invalid-drive guards & run_boot_repair / run_win_deploy / run_wim_capture extra branches
    st.wim_apply_drive = "123".into();
    st.wim_capture_drive = "123".into();
    st.capture_wim_backup_async();
    st.apply_wim_restore_async();
    st.deploy_windows_wim_async();
    st.wim_apply_drive = "W".into();
    st.wim_capture_drive = "C".into();
    st.wim_file_path = "".into();
    st.inspect_wim_editions_async();
    st.capture_wim_backup_async();
    st.apply_wim_restore_async();
    st.deploy_windows_wim_async();
    st.bcd_backup_path = "".into();
    st.backup_bcd_async();
    st.restore_bcd_async();
    st.driver_export_dir = "".into();
    st.export_drivers_async(false);
    st.linux_win_mount = "".into();
    st.auto_mount_windows_ntfs_async();
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    let _ = run_win_deploy(
        &tmp_w.to_string_lossy(),
        1,
        'W',
        None,
        false,
        Some("Z:\\drv_999"),
    );
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "fail")));
    let _ = run_boot_repair('C', Some('S'), "ALL");
    let _ = run_boot_repair('C', None, "UEFI");
    assert!(!run_win_deploy(&tmp_w.to_string_lossy(), 1, 'W', None, true, None).is_empty());
    set_test_cmd_mock(|_, _| Err("bootsect err".into()));
    let _ = run_boot_repair('C', None, "ALL");
    let _ = run_win_deploy(
        &tmp_w.to_string_lossy(),
        1,
        'W',
        None,
        false,
        Some("Z:\\drv_999"),
    );
    let _ = run_wim_capture('W', "");
    let _ = scan_linux_block_partitions();

    // Offline Registry BSOD service/driver disabler validation + mocked execution
    assert!(is_valid_service_name("nvlddmkm"));
    assert!(is_valid_service_name("iaStorVD_1.0"));
    assert!(!is_valid_service_name(""));
    assert!(!is_valid_service_name("bad;rm -rf"));
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "HOAN TAT: Da tat 'nvlddmkm'", "")));
    st.confirm_dangerous_op = false;
    st.disable_offline_service_async();
    st.confirm_dangerous_op = true;
    st.offline_win_drive = "123".into();
    st.list_offline_boot_drivers_async();
    st.disable_offline_service_async();
    st.offline_win_drive = "C".into();
    st.offline_reg_service = "bad;svc".into();
    st.disable_offline_service_async();
    st.offline_reg_service = "nvlddmkm".into();
    st.list_offline_boot_drivers_async();
    wait_idle(&st);
    st.disable_offline_service_async();
    wait_idle(&st);
    #[cfg(target_os = "windows")]
    assert!(st.output().contains("nvlddmkm"));
    #[cfg(not(target_os = "windows"))]
    assert!(!st.output().is_empty());

    // OEM Edition Matcher + BIOS OEM Detection + Fix Boot Pro (+ VMD/NVMe driver injection)
    let eds = vec![
        WimEdition {
            index: 1,
            name: "Windows 11 Home".into(),
        },
        WimEdition {
            index: 2,
            name: "Windows 11 Home Single Language".into(),
        },
        WimEdition {
            index: 3,
            name: "Windows 11 Education".into(),
        },
        WimEdition {
            index: 6,
            name: "Windows 11 Pro".into(),
        },
        WimEdition {
            index: 7,
            name: "Windows 11 Enterprise".into(),
        },
    ];
    assert_eq!(
        match_oem_edition_index(&eds, "OEM_DM: CoreSingleLanguage"),
        Some(2)
    );
    assert_eq!(match_oem_edition_index(&eds, "OEM_DM: Core"), Some(1));
    assert_eq!(
        match_oem_edition_index(&eds, "OEM_DM: Professional"),
        Some(6)
    );
    assert_eq!(match_oem_edition_index(&eds, "Education"), Some(3));
    assert_eq!(match_oem_edition_index(&eds, "Enterprise"), Some(7));
    assert_eq!(match_oem_edition_index(&eds, "Unknown"), None);

    st.seed_test_ui_data();
    set_test_cmd_mock(|_, _| {
        Ok(make_mock_output(
            true,
            "BIOS OEM Edition : Professional",
            "",
        ))
    });
    st.detect_oem_edition_async();
    wait_idle(&st);
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "BIOS OEM Edition : Unknown", "")));
    st.detect_oem_edition_async();
    wait_idle(&st);

    st.confirm_dangerous_op = false;
    st.repair_boot_pro_with_drivers_async();
    st.confirm_dangerous_op = true;
    st.boot_repair_win_drive = "123".into();
    st.repair_boot_pro_with_drivers_async();
    st.boot_repair_win_drive = "C".into();
    st.boot_repair_mode = "UEFI".into();
    st.driver_export_dir = std::env::temp_dir().to_string_lossy().into_owned();
    st.repair_boot_pro_with_drivers_async();
    wait_idle(&st);
    st.boot_repair_mode = "BIOS".into();
    st.driver_export_dir = String::new();
    st.repair_boot_pro_with_drivers_async();
    wait_idle(&st);
    st.boot_repair_mode = "ALL".into();
    st.repair_boot_pro_with_drivers_async();
    wait_idle(&st);

    let _ = std::fs::remove_file(&tmp_w);
    clear_test_cmd_mock();
}

#[test]
fn uefi_boot_manager_parses_firmware_entries_and_enforces_id_allowlist() {
    use super::uefi_boot::{
        is_valid_uefi_entry_id, list_uefi_boot_entries, parse_bcdedit_firmware, parse_efibootmgr,
        set_uefi_boot_target,
    };
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    let _guard = crate::modules::platform::lock_test_cmd_mock();
    let wait_idle = |s: &OfflineWinState| {
        for _ in 0..300 {
            if !s.is_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };

    // 1) Strict ID allowlist
    assert!(is_valid_uefi_entry_id("{bootmgr}"));
    assert!(is_valid_uefi_entry_id(
        "{12345678-1234-1234-1234-123456789abc}"
    ));
    assert!(is_valid_uefi_entry_id("000A"));
    assert!(!is_valid_uefi_entry_id(""));
    assert!(!is_valid_uefi_entry_id("{bad;cmd}"));
    assert!(!is_valid_uefi_entry_id("ZZZZ"));

    // 2) bcdedit /enum firmware parser (including empty description, consecutive identifiers, header noise)
    let bcd_sample = "\
Firmware Boot Manager
---------------------
identifier              {fwbootmgr}
displayorder            {bootmgr}

Windows Boot Manager
--------------------
identifier              invalid_id
identifier              {bootmgr}
device                  partition=\\Device\\HarddiskVolume1
path                    \\EFI\\Microsoft\\Boot\\bootmgfw.efi
description             Windows Boot Manager
identifier              {11111111-2222-3333-4444-555555555555}
device                  partition=S:
";
    let bcd_entries = parse_bcdedit_firmware(bcd_sample);
    assert_eq!(bcd_entries.len(), 3);
    assert_eq!(bcd_entries[1].id, "{bootmgr}");
    assert_eq!(bcd_entries[1].description, "Windows Boot Manager");
    assert_eq!(bcd_entries[2].description, "(Không có mô tả)");

    // 3) efibootmgr parser
    let efi_sample = "\
Timeout: 2 seconds
BootCurrent: 0001
BootOrder: 0001,0002
Boot0001* Windows Boot Manager\tHD(1,GPT,1234)/File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)
Boot0002* KHC Boot USB
Boot0003* 
";
    let efi_entries = parse_efibootmgr(efi_sample);
    assert_eq!(efi_entries.len(), 3);
    assert_eq!(efi_entries[0].id, "0001");
    assert!(!efi_entries[0].path.is_empty());
    assert_eq!(efi_entries[1].description, "KHC Boot USB");
    assert_eq!(efi_entries[2].description, "(UEFI Entry)");

    // 4) Mocked list & set_uefi_boot_target + OfflineWinState dispatchers
    assert!(set_uefi_boot_target("bad;id", true).is_err());
    set_test_cmd_mock(|_, _| {
        Ok(make_mock_output(
            true,
            "identifier {bootmgr}\ndescription Windows Boot Manager\npath \\EFI\\boot.efi\n",
            "",
        ))
    });
    let listed = list_uefi_boot_entries();
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    assert!(listed.is_ok());
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    assert!(listed.is_err());

    let r1 = set_uefi_boot_target("{bootmgr}", true);
    let r2 = set_uefi_boot_target("{bootmgr}", false);
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    assert!(r1.is_ok() && r2.is_ok());
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    assert!(r1.is_err() && r2.is_err());

    let mut st = OfflineWinState {
        confirm_dangerous_op: false,
        ..Default::default()
    };
    st.set_uefi_entry_target_async("{bootmgr}", true);
    assert!(st.output().contains("CHẶN AN TOÀN"));

    st.confirm_dangerous_op = true;
    st.set_uefi_entry_target_async("", true);
    lock_mut(&st.shared).busy = true;
    st.refresh_uefi_entries_async();
    lock_mut(&st.shared).busy = false;

    st.refresh_uefi_entries_async();
    wait_idle(&st);
    #[cfg(target_os = "windows")]
    assert_eq!(st.uefi_entries_snapshot().len(), 1);

    st.set_uefi_entry_target_async("{bootmgr}", true);
    wait_idle(&st);
    st.set_uefi_entry_target_async("bad;id", false);
    wait_idle(&st);

    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "access denied")));
    st.refresh_uefi_entries_async();
    wait_idle(&st);
    assert!(st.uefi_entries_snapshot().is_empty());
    assert!(set_uefi_boot_target("{bootmgr}", true).is_err());

    set_test_cmd_mock(|_, _| Err("spawn err".into()));
    assert!(list_uefi_boot_entries().is_err());
    assert!(set_uefi_boot_target("{bootmgr}", false).is_err());

    // 5) BitLocker Turn-Off & HDD Boot (dry-run + real + guards)
    st.confirm_dangerous_op = false;
    st.turn_off_bitlocker_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.install_hdd_boot_async(false);
    assert!(st.output().contains("CHẶN AN TOÀN"));

    st.confirm_dangerous_op = true;
    st.bitlocker_drive = "123".into();
    st.turn_off_bitlocker_async();
    st.bitlocker_drive = "C".into();
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "Decryption in progress", "")));
    st.turn_off_bitlocker_async();
    wait_idle(&st);

    st.hdd_boot_drive = "123".into();
    st.install_hdd_boot_async(true);
    st.hdd_boot_drive = "C".into();
    st.hdd_boot_wim.clear();
    st.install_hdd_boot_async(true);

    let tmp_dir = std::env::temp_dir().join(format!("khc_hdd_boot_t_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let wim_p = tmp_dir.join("boot.wim");
    let sdi_p = tmp_dir.join("boot.sdi");
    std::fs::write(&wim_p, b"MSWIM").unwrap();
    std::fs::write(&sdi_p, b"SDI00").unwrap();
    st.hdd_boot_wim = wim_p.to_string_lossy().into_owned();
    st.hdd_boot_sdi = sdi_p.to_string_lossy().into_owned();
    st.install_hdd_boot_async(true);
    wait_idle(&st);
    assert!(st.output().contains("MÔ PHỎNG CÀI HDD BOOT"));

    // Missing source files guard on real install
    st.hdd_boot_wim = tmp_dir.join("missing.wim").to_string_lossy().into_owned();
    st.install_hdd_boot_async(false);
    wait_idle(&st);

    // Virtual image mount/unmount (.iso & .vhdx) + Offline Startup + RegBack Inspector
    assert!(super::commands::validate_mount_image_path("").is_err());
    assert!(super::commands::validate_mount_image_path("D:\\bad;cmd.iso").is_err());
    assert!(super::commands::validate_mount_image_path("D:\\notes.txt").is_err());
    assert!(super::commands::validate_mount_image_path("D:\\win11.iso").is_ok());
    assert!(super::commands::validate_mount_image_path("D:\\backup.vhdx").is_ok());
    assert!(super::commands::run_mount_virtual_image("D:\\bad.txt", false).contains("Chỉ hỗ trợ"));

    let mut st_img = OfflineWinState::default();
    st_img.mount_virtual_image_async(false);
    assert!(st_img.output().contains("Hãy nhập đường dẫn"));
    st_img.virtual_image_path = "D:\\win11.iso".into();
    st_img.mount_virtual_image_async(false);
    wait_idle(&st_img);
    st_img.mount_virtual_image_async(true);
    wait_idle(&st_img);
    st_img.virtual_image_path = "D:\\backup.vhdx".into();
    st_img.mount_virtual_image_async(false);
    wait_idle(&st_img);
    st_img.mount_virtual_image_async(true);
    wait_idle(&st_img);

    st_img.offline_win_drive = "123".into();
    st_img.list_offline_startup_async();
    st_img.inspect_regback_async();
    st_img.offline_win_drive = "C".into();
    st_img.list_offline_startup_async();
    wait_idle(&st_img);
    st_img.inspect_regback_async();
    wait_idle(&st_img);

    let rb_missing = tmp_dir.join("no_regback");
    assert!(super::commands::inspect_regback_dir(&rb_missing).contains("Không tìm thấy"));
    let rb_empty = tmp_dir.join("empty_regback");
    std::fs::create_dir_all(&rb_empty).unwrap();
    std::fs::write(rb_empty.join("SYSTEM"), b"").unwrap();
    assert!(super::commands::inspect_regback_dir(&rb_empty).contains("0 byte"));
    let rb_ok = tmp_dir.join("ok_regback");
    std::fs::create_dir_all(&rb_ok).unwrap();
    std::fs::write(rb_ok.join("SYSTEM"), vec![1u8; 4096]).unwrap();
    std::fs::write(rb_ok.join("SOFTWARE"), vec![2u8; 8192]).unwrap();
    assert!(super::commands::inspect_regback_dir(&rb_ok).contains("2/5"));

    // SAM F-value binary unlock patcher + RegBack restore + Startup delete + WinPE SAM dispatchers
    let mut short_f = vec![0u8; 16];
    assert!(super::commands::patch_sam_f_value_unlock(&mut short_f).is_err());
    let mut f_val = vec![0u8; 80];
    f_val[0x38..0x3A].copy_from_slice(&0x0011u16.to_le_bytes()); // disabled + autolock
    f_val[0x40..0x42].copy_from_slice(&5u16.to_le_bytes()); // 5 failed logins
    assert!(super::commands::patch_sam_f_value_unlock(&mut f_val).unwrap());
    assert_eq!(u16::from_le_bytes([f_val[0x38], f_val[0x39]]), 0);
    assert_eq!(u16::from_le_bytes([f_val[0x40], f_val[0x41]]), 0);
    assert!(!super::commands::patch_sam_f_value_unlock(&mut f_val).unwrap());

    // SAM V-value blank password binary patcher
    let mut short_v = vec![0u8; 64];
    assert!(super::commands::patch_sam_v_value_blank_password(&mut short_v).is_err());
    let mut v_val = vec![0u8; 256];
    v_val[0xA0..0xA4].copy_from_slice(&20u32.to_le_bytes());
    v_val[0xAC..0xB0].copy_from_slice(&40u32.to_le_bytes());
    assert!(super::commands::patch_sam_v_value_blank_password(&mut v_val).unwrap());
    assert_eq!(u32::from_le_bytes(v_val[0xA0..0xA4].try_into().unwrap()), 0);
    assert_eq!(u32::from_le_bytes(v_val[0xAC..0xB0].try_into().unwrap()), 0);
    assert!(!super::commands::patch_sam_v_value_blank_password(&mut v_val).unwrap());

    // RegBack restore (missing, empty, dry-run, real restore with backup)
    let cfg_dir = tmp_dir.join("cfg_restore");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    assert!(super::commands::restore_regback_hives(&cfg_dir, true).is_err());
    let cfg_rb = cfg_dir.join("RegBack");
    std::fs::create_dir_all(&cfg_rb).unwrap();
    std::fs::write(cfg_rb.join("SYSTEM"), b"").unwrap();
    assert!(super::commands::restore_regback_hives(&cfg_dir, true).is_err());
    std::fs::write(cfg_dir.join("SYSTEM"), b"OLD_BROKEN_HIVE").unwrap();
    std::fs::write(cfg_rb.join("SYSTEM"), b"GOOD_BACKUP_HIVE").unwrap();
    std::fs::write(cfg_rb.join("SOFTWARE"), b"GOOD_SW_HIVE").unwrap();
    assert!(super::commands::restore_regback_hives(&cfg_dir, true)
        .unwrap()
        .contains("MÔ PHỎNG"));
    assert!(super::commands::restore_regback_hives(&cfg_dir, false)
        .unwrap()
        .contains("HOÀN TẤT KHÔI PHỤC REGBACK"));
    assert_eq!(
        std::fs::read(cfg_dir.join("SYSTEM")).unwrap(),
        b"GOOD_BACKUP_HIVE"
    );
    assert_eq!(
        std::fs::read(cfg_dir.join("KHC_RegBak_BeforeRestore").join("SYSTEM")).unwrap(),
        b"OLD_BROKEN_HIVE"
    );

    // Async dispatchers guards + execution
    st_img.confirm_dangerous_op = false;
    st_img.delete_offline_startup_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.unlock_offline_sam_user_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.blank_offline_sam_password_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.restore_regback_async(false);
    assert!(st_img.output().contains("CHẶN AN TOÀN"));

    st_img.confirm_dangerous_op = true;
    st_img.offline_win_drive = "123".into();
    st_img.delete_offline_startup_async();
    st_img.list_offline_sam_users_async();
    st_img.unlock_offline_sam_user_async();
    st_img.blank_offline_sam_password_async();
    st_img.restore_regback_async(true);

    st_img.offline_win_drive = "C".into();
    st_img.offline_startup_name = "bad;cmd".into();
    st_img.delete_offline_startup_async();
    assert!(st_img.output().contains("không hợp lệ"));
    st_img.offline_sam_user = "bad;user".into();
    st_img.unlock_offline_sam_user_async();
    assert!(st_img.output().contains("không hợp lệ"));
    st_img.blank_offline_sam_password_async();
    assert!(st_img.output().contains("không hợp lệ"));

    st_img.offline_startup_name = "BadApp".into();
    st_img.delete_offline_startup_async();
    wait_idle(&st_img);
    st_img.list_offline_sam_users_async();
    wait_idle(&st_img);
    st_img.offline_sam_user = "Administrator".into();
    st_img.unlock_offline_sam_user_async();
    wait_idle(&st_img);
    st_img.blank_offline_sam_password_async();
    wait_idle(&st_img);
    st_img.restore_regback_async(true);
    wait_idle(&st_img);
    st_img.restore_regback_async(false);
    wait_idle(&st_img);

    // Offline Windows Update Uninstaller + Offline SFC/DISM + Offline CHKDSK
    assert!(super::commands::is_valid_dism_package_name(
        "Package_for_RollupFix~31bf3856ad364e35~amd64~~22621.1.1.1"
    ));
    assert!(!super::commands::is_valid_dism_package_name(""));
    assert!(!super::commands::is_valid_dism_package_name("bad;pkg"));

    st_img.confirm_dangerous_op = false;
    st_img.remove_offline_update_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.run_offline_sfc_dism_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.run_offline_chkdsk_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));

    st_img.confirm_dangerous_op = true;
    st_img.offline_win_drive = "123".into();
    st_img.list_offline_updates_async();
    st_img.remove_offline_update_async();
    st_img.run_offline_sfc_dism_async();
    st_img.run_offline_chkdsk_async();

    st_img.offline_win_drive = "C".into();
    st_img.offline_update_pkg = "bad;pkg".into();
    st_img.remove_offline_update_async();
    assert!(st_img.output().contains("không hợp lệ"));

    st_img.list_offline_updates_async();
    wait_idle(&st_img);
    st_img.offline_update_pkg = "Package_for_RollupFix~31bf3856ad364e35~amd64~~22621.1".into();
    st_img.remove_offline_update_async();
    wait_idle(&st_img);
    st_img.run_offline_sfc_dism_async();
    wait_idle(&st_img);
    st_img.run_offline_chkdsk_async();
    wait_idle(&st_img);

    // 1-Click Auto-Diagnose Windows Offline (missing, healthy, broken+regback+bsod+hiberfil, broken no regback)
    let diag_missing = tmp_dir.join("no_win");
    assert!(super::commands::diagnose_windows_root(&diag_missing).contains("Không tìm thấy"));

    let diag_ok = tmp_dir.join("win_ok");
    let ok_sys32 = diag_ok.join("Windows").join("System32");
    let ok_cfg = ok_sys32.join("config");
    std::fs::create_dir_all(&ok_cfg).unwrap();
    std::fs::write(ok_sys32.join("winload.efi"), b"PE").unwrap();
    std::fs::write(ok_sys32.join("winload.exe"), b"PE").unwrap();
    std::fs::write(ok_cfg.join("SYSTEM"), b"SYS").unwrap();
    std::fs::write(ok_cfg.join("SOFTWARE"), b"SW").unwrap();
    std::fs::write(ok_cfg.join("SAM"), b"SAM").unwrap();
    assert!(super::commands::diagnose_windows_root(&diag_ok).contains("nguyên vẹn"));

    let diag_bad = tmp_dir.join("win_bad");
    let bad_rb = diag_bad
        .join("Windows")
        .join("System32")
        .join("config")
        .join("RegBack");
    let bad_dmp = diag_bad.join("Windows").join("Minidump");
    std::fs::create_dir_all(&bad_rb).unwrap();
    std::fs::create_dir_all(&bad_dmp).unwrap();
    std::fs::write(diag_bad.join("hiberfil.sys"), b"HIBER").unwrap();
    std::fs::write(bad_dmp.join("crash.dmp"), b"DMP").unwrap();
    std::fs::write(bad_rb.join("SYSTEM"), b"BAK").unwrap();
    let d_bad = super::commands::diagnose_windows_root(&diag_bad);
    assert!(
        d_bad.contains("Khôi phục RegBack")
            && d_bad.contains("Minidump")
            && d_bad.contains("hiberfil.sys")
    );

    let _ = std::fs::remove_file(bad_rb.join("SYSTEM"));
    assert!(super::commands::diagnose_windows_root(&diag_bad).contains("chkdsk"));

    st_img.offline_win_drive = "123".into();
    st_img.auto_diagnose_windows_async();
    st_img.offline_win_drive = "C".into();
    st_img.auto_diagnose_windows_async();
    wait_idle(&st_img);

    // Built-in hidden Administrator (RID 0x01F4) offline SAM enable guard + async execution
    st_img.confirm_dangerous_op = false;
    st_img.enable_builtin_admin_sam_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.confirm_dangerous_op = true;
    st_img.offline_win_drive = "123".into();
    st_img.enable_builtin_admin_sam_async();
    st_img.offline_win_drive = "C".into();
    st_img.enable_builtin_admin_sam_async();
    wait_idle(&st_img);

    // BSOD 7B storage fix, Winlogon Shell/Userinit restore, UEFI .efi path, Blank SSD UEFI prep, Offline Defender scan
    assert!(super::commands::is_valid_efi_boot_path(
        "\\EFI\\ubuntu\\grubx64.efi"
    ));
    assert!(!super::commands::is_valid_efi_boot_path("efi/bad.efi"));
    assert!(!super::commands::is_valid_efi_boot_path(
        "\\EFI\\..\\evil.efi"
    ));
    assert!(!super::commands::is_valid_efi_boot_path("\\EFI\\a.exe"));
    assert!(super::commands::build_prep_uefi_blank_disk_script(33).is_err());
    let prep = super::commands::build_prep_uefi_blank_disk_script(2).unwrap();
    assert!(prep.contains("convert gpt") && prep.contains("assign letter=W"));

    st_img.confirm_dangerous_op = false;
    st_img.fix_bsod_7b_storage_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.repair_winlogon_shell_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.set_uefi_boot_path_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.prep_uefi_blank_disk_async();
    assert!(st_img.output().contains("CHẶN AN TOÀN"));

    st_img.confirm_dangerous_op = true;
    st_img.offline_win_drive = "123".into();
    st_img.fix_bsod_7b_storage_async();
    st_img.repair_winlogon_shell_async();
    st_img.run_offline_defender_scan_async();

    st_img.offline_win_drive = "C".into();
    st_img.fix_bsod_7b_storage_async();
    wait_idle(&st_img);
    st_img.repair_winlogon_shell_async();
    wait_idle(&st_img);
    st_img.list_uefi_firmware_entries_async();
    wait_idle(&st_img);
    st_img.uefi_efi_path = "invalid".into();
    st_img.set_uefi_boot_path_async();
    wait_idle(&st_img);
    assert!(st_img.output().contains("không hợp lệ"));
    st_img.uefi_efi_path = "\\EFI\\ubuntu\\grubx64.efi".into();
    st_img.set_uefi_boot_path_async();
    wait_idle(&st_img);
    st_img.prep_blank_disk_num = 99;
    st_img.prep_uefi_blank_disk_async();
    wait_idle(&st_img);
    assert!(st_img.output().contains("không hợp lệ"));
    st_img.prep_blank_disk_num = 2;
    st_img.prep_uefi_blank_disk_async();
    wait_idle(&st_img);
    st_img.run_offline_defender_scan_async();
    wait_idle(&st_img);

    // 1-Click Offline C: space reclaim (Dry-Run + Clean + guards)
    let c_tmp = tmp_dir.join("c_reclaim");
    let c_win_temp = c_tmp.join("Windows").join("Temp");
    let _ = std::fs::create_dir_all(c_win_temp.join("sub_junk"));
    std::fs::write(c_tmp.join("hiberfil.sys"), vec![0u8; 4096]).unwrap();
    std::fs::write(c_win_temp.join("a.tmp"), b"temp").unwrap();
    let dry_res = super::commands::reclaim_offline_c_space(&c_tmp, true);
    assert!(dry_res.contains("MÔ PHỎNG") && dry_res.contains("hiberfil.sys"));
    assert!(c_tmp.join("hiberfil.sys").is_file());
    let real_res = super::commands::reclaim_offline_c_space(&c_tmp, false);
    assert!(real_res.contains("ĐÃ GIẢI PHÓNG"));
    assert!(!c_tmp.join("hiberfil.sys").exists());
    assert!(!c_win_temp.join("sub_junk").exists());

    st_img.confirm_dangerous_op = false;
    st_img.reclaim_offline_c_space_async(false);
    assert!(st_img.output().contains("CHẶN AN TOÀN"));
    st_img.offline_win_drive = "123".into();
    st_img.reclaim_offline_c_space_async(true);
    st_img.offline_win_drive = "Z".into();
    st_img.reclaim_offline_c_space_async(true);
    wait_idle(&st_img);
    st_img.confirm_dangerous_op = true;
    st_img.reclaim_offline_c_space_async(false);
    wait_idle(&st_img);

    let _ = std::fs::remove_dir_all(&tmp_dir);
    clear_test_cmd_mock();
}

#[test]
fn hello_pin_offline_rescue_and_clean_restore_scripts_and_guards_work() {
    use crate::modules::platform::{
        clear_test_cmd_mock, lock_test_cmd_mock, make_mock_output, set_test_cmd_mock,
    };
    let _guard = lock_test_cmd_mock();

    // 1) Verify offline PIN disable script invariants (backup + try/finally reg unload + Ngc archive)
    let pin_ps = super::commands::build_disable_hello_pin_ps('D');
    assert!(pin_ps.contains("D:\\Windows\\System32\\config\\SOFTWARE.khc_pin_bak"));
    assert!(pin_ps.contains("DevicePasswordLessBuildVersion"));
    assert!(pin_ps.contains("finally"));
    assert!(pin_ps.contains("reg unload HKLM\\KHC_OFFLINE_PIN_SW"));
    assert!(pin_ps.contains("Ngc.khc_bak"));

    // 2) Verify 1-click clean restore script restores SAM, SOFTWARE, and Ngc backups
    let rest_ps = super::commands::build_restore_account_pin_backup_ps('D');
    assert!(rest_ps.contains("SAM.khc_bak"));
    assert!(rest_ps.contains("SOFTWARE.khc_pin_bak"));
    assert!(rest_ps.contains("Ngc.khc_bak"));

    // 3) Verify OfflineWinState safety guards & async mocked execution
    let mut st = OfflineWinState {
        offline_win_drive: "C".into(),
        confirm_dangerous_op: false,
        ..Default::default()
    };
    st.disable_hello_pin_offline_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.restore_account_pin_backup_async();
    assert!(st.output().contains("CHẶN AN TOÀN"));

    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "HOAN TAT", "")));
    st.confirm_dangerous_op = true;
    st.disable_hello_pin_offline_async();
    for _ in 0..300 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    #[cfg(target_os = "windows")]
    assert!(st.output().contains("HOAN TAT"));

    st.restore_account_pin_backup_async();
    for _ in 0..300 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    #[cfg(target_os = "windows")]
    assert!(st.output().contains("HOAN TAT"));

    // 4) Windows Server / Domain Rescue Shell (utilman.exe) enable & clean restore
    let dom_en = super::commands::build_domain_rescue_shell_ps('C', false);
    assert!(dom_en.contains("utilman.exe.khc_bak") && dom_en.contains("cmd.exe"));
    let dom_rs = super::commands::build_domain_rescue_shell_ps('C', true);
    assert!(dom_rs.contains("utilman.exe.khc_bak") && dom_rs.contains("Remove-Item"));
    st.confirm_dangerous_op = false;
    st.domain_rescue_shell_async(false);
    assert!(st.output().contains("CHẶN AN TOÀN"));
    st.confirm_dangerous_op = true;
    st.domain_rescue_shell_async(false);
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    st.domain_rescue_shell_async(true);
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    clear_test_cmd_mock();
}
