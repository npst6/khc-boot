use super::*;
use std::time::Duration;

#[test]
fn smart_partclone_cmd_selects_fs_tool_and_blocks_injection() {
    let cmd =
        build_smart_partclone_cmd("NTFS", "/dev/nvme0n1p3", "/mnt/backup/win.pcl.zst").unwrap();
    assert!(cmd.starts_with("partclone.ntfs -c -s /dev/nvme0n1p3"));
    assert!(cmd.contains("zstd -T0 -3"));
    assert!(cmd.contains("sha256sum"));
    assert!(build_smart_partclone_cmd("ext4", "/dev/sda1;rm -rf /", "/tmp/a").is_err());
    assert!(build_smart_partclone_cmd("ntfs", "C:\\Windows", "/tmp/a").is_err());
}

#[test]
fn hibernation_guard_detects_hiberfil_sys() {
    let tmp = std::env::temp_dir().join("khc_boot_hiber_guard_test");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    assert!(!is_windows_hibernated_dirty(&tmp));
    std::fs::write(tmp.join("hiberfil.sys"), b"hibr").unwrap();
    assert!(is_windows_hibernated_dirty(&tmp));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn classify_partition_role_identifies_all_roles() {
    assert_eq!(classify_partition_role("System", "", "EFI"), PartRole::Efi);
    assert_eq!(
        classify_partition_role("Recovery", "", "WinRE"),
        PartRole::Recovery
    );
    assert_eq!(
        classify_partition_role("Unallocated", "", ""),
        PartRole::Unallocated
    );
    assert_eq!(classify_partition_role("Basic", "C", "OS"), PartRole::Os);
    assert_eq!(
        classify_partition_role("Basic", "D", "Data"),
        PartRole::Data
    );
}

#[test]
fn resize_bounds_validator_blocks_unsafe_sizes() {
    assert!(validate_resize_bounds(80.0, 40.0, 200.0).is_ok());
    assert!(validate_resize_bounds(20.0, 40.0, 200.0).is_err());
    assert!(validate_resize_bounds(250.0, 40.0, 200.0).is_err());
    assert!(validate_resize_bounds(50.0, 0.0, 0.0).is_err());
}

#[test]
fn migration_validator_blocks_boot_usb_and_same_disk() {
    let disks = vec![
        VisualDisk {
            number: 0,
            name: "NVMe Boot".into(),
            style: "GPT".into(),
            bus_type: "NVMe".into(),
            total_gb: 500.0,
            is_boot_or_usb: true,
            partitions: vec![VisualPartition {
                disk_number: 0,
                part_number: 2,
                drive_letter: "C".into(),
                label: "Windows".into(),
                file_system: "NTFS".into(),
                part_type: "Basic".into(),
                size_gb: 490.0,
                free_gb: 200.0,
                min_resize_gb: 150.0,
                max_resize_gb: 490.0,
                role: PartRole::Os,
            }],
        },
        VisualDisk {
            number: 1,
            name: "New SSD 1TB".into(),
            style: "GPT".into(),
            bus_type: "NVMe".into(),
            total_gb: 950.0,
            is_boot_or_usb: false,
            partitions: vec![],
        },
    ];
    assert!(validate_migration_target('C', 0, &disks).is_err());
    assert!(validate_migration_target('C', 1, &disks).is_ok());
    assert!(validate_migration_target('C', 9, &disks).is_err());
    let mut disks2 = disks.clone();
    disks2[0].is_boot_or_usb = false;
    assert!(validate_migration_target('C', 0, &disks2).is_err());
    disks2[1].total_gb = 16.0;
    assert!(validate_migration_target('C', 1, &disks2).is_err());
}

#[test]
fn partition_pro_state_guards_and_partclone_cmd_cover_all_filesystems() {
    let mut st = PartitionProState {
        confirm_destructive: false,
        ..Default::default()
    };
    assert!(!st.is_busy());
    assert!(!st.status().is_empty());
    assert!(st.disks().is_empty());

    st.resize_selected_partition_async();
    assert!(!st.status().is_empty());

    st.confirm_destructive = true;
    st.resize_selected_partition_async();
    assert!(!st.status().is_empty());

    for (fs, bin) in [
        ("ntfs", "partclone.ntfs"),
        ("ext4", "partclone.extfs"),
        ("fat32", "partclone.fat"),
        ("exfat", "partclone.exfat"),
        ("btrfs", "partclone.btrfs"),
        ("xfs", "partclone.xfs"),
        ("unknown", "partclone.dd"),
    ] {
        let b = build_smart_partclone_cmd(fs, "/dev/sda1", "/mnt/b.pcl.zst").unwrap();
        assert!(b.contains(bin));
        assert!(b.contains("zstd"));
    }
    assert!(build_smart_partclone_cmd("ntfs", "/tmp/bad", "/mnt/b.zst").is_err());
}

#[test]
fn mocked_partition_pro_scan_resize_create_and_os_migration_run_safely() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    set_test_cmd_mock(|prog, _| {
        if prog.eq_ignore_ascii_case("powershell") {
            let fake = "DISK|0|NVMe 512GB|GPT|NVMe|500.0|1\nPART|0|1|-|EFI|FAT32|System|0.1|0.05|0.1|0.1\nPART|0|2|C|Windows|NTFS|Basic|499.0|200.0|250.0|499.0\nDISK|1|New SSD 1TB|GPT|NVMe|950.0|0\n";
            Ok(make_mock_output(true, fake, ""))
        } else {
            Ok(make_mock_output(true, &format!("OK:{prog}"), ""))
        }
    });
    let disks = query_visual_disks();
    #[cfg(target_os = "windows")]
    assert_eq!(disks.len(), 2);
    let _ = disks;

    let (m1, _) = run_resize_partition(0, 2, 300 * 1024 * 1024 * 1024);
    assert!(!m1.is_empty());
    let (m2, _) = run_create_partition(1, "DATA", "NTFS", Some('E'));
    assert!(!m2.is_empty());
    let (m3, _) = run_os_migration('C', 1, true);
    assert!(!m3.is_empty());
    let (m4, _) = run_os_migration('C', 1, false);
    assert!(!m4.is_empty());

    // Also test error path
    set_test_cmd_mock(|_, _| Err("mock err".into()));
    let (me1, _) = run_resize_partition(0, 2, 100);
    assert!(!me1.is_empty());
    let (me2, _) = run_create_partition(1, "DATA", "exFAT", Some('E'));
    assert!(!me2.is_empty());
    let (me3, _) = run_os_migration('C', 1, false);
    assert!(!me3.is_empty());

    clear_test_cmd_mock();
}

#[test]
fn partition_pro_async_dispatchers_run_cleanly_with_mocked_commands() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    set_test_cmd_mock(|prog, _| {
        if prog.eq_ignore_ascii_case("powershell") {
            Ok(make_mock_output(
                true,
                "DISK|0|NVMe|GPT|NVMe|500.0|1\nPART|0|2|C|Windows|NTFS|Basic|300.0|120.0|180.0|300.0\nDISK|1|SSD2|GPT|NVMe|500.0|0\n",
                "",
            ))
        } else {
            Ok(make_mock_output(true, "OK", ""))
        }
    });
    let wait_idle = |s: &PartitionProState| {
        for _ in 0..60 {
            if !s.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let st = PartitionProState {
        confirm_destructive: true,
        resize_target_gb: 220.0,
        migrate_src_drive: "C".into(),
        migrate_dst_disk: 1,
        ..Default::default()
    };
    st.scan_disks_async();
    wait_idle(&st);
    st.seed_test_ui_data();
    st.resize_selected_partition_async();
    wait_idle(&st);
    st.create_partition_in_free_space_async();
    wait_idle(&st);
    st.start_os_migration_async(true);
    wait_idle(&st);
    st.start_smart_partclone_backup_async();
    wait_idle(&st);
    assert!(!st.log().is_empty() || !st.status().is_empty());

    // Exercise unconfirmed destructive guards + invalid drive/disk + real migration mocked
    let mut st_guard = PartitionProState {
        confirm_destructive: false,
        ..Default::default()
    };
    st_guard.resize_selected_partition_async();
    st_guard.create_partition_in_free_space_async();
    st_guard.start_os_migration_async(false);
    st_guard.seed_test_ui_data();
    st_guard.selected_part_idx = 1; // valid resizable OS partition with confirm_destructive=false
    st_guard.resize_target_gb = 220.0;
    st_guard.resize_selected_partition_async();
    st_guard.create_partition_in_free_space_async();
    st_guard.confirm_destructive = true;
    st_guard.new_part_fs = "exFAT".into();
    st_guard.new_part_label = "!!!".into();
    st_guard.create_partition_in_free_space_async();
    wait_idle(&st_guard);
    st_guard.new_part_fs = "FAT32".into();
    st_guard.create_partition_in_free_space_async();
    wait_idle(&st_guard);
    st_guard.partclone_fs = "unknownfs".into();
    st_guard.start_smart_partclone_backup_async();
    st_guard.migrate_src_drive = "123".into();
    st_guard.start_os_migration_async(false);
    st_guard.migrate_src_drive = "C".into();
    st_guard.migrate_dst_disk = 0; // boot disk -> blocked
    st_guard.start_os_migration_async(false);
    st_guard.selected_part_idx = 0; // EFI -> resize guard
    st_guard.resize_selected_partition_async();
    st_guard.migrate_src_drive = "C".into();
    st_guard.migrate_dst_disk = 1;
    st_guard.start_os_migration_async(false);
    wait_idle(&st_guard);

    // Exercise robocopy/bcdboot/diskpart failure branches in run_os_migration
    #[cfg(target_os = "windows")]
    {
        set_test_cmd_mock(|prog, _| {
            Ok(make_mock_output(
                !prog.eq_ignore_ascii_case("diskpart"),
                "",
                "dp fail",
            ))
        });
        assert!(run_os_migration('C', 1, false).0.contains("diskpart"));
        set_test_cmd_mock(|prog, _| {
            Ok(make_mock_output(
                !prog.eq_ignore_ascii_case("bcdboot"),
                "",
                "bcd fail",
            ))
        });
        assert!(run_os_migration('C', 1, false).0.contains("bcdboot"));
        set_test_cmd_mock(|prog, _| {
            if prog.eq_ignore_ascii_case("robocopy") {
                use std::os::windows::process::ExitStatusExt;
                Ok(std::process::Output {
                    status: std::process::ExitStatus::from_raw(16),
                    stdout: Vec::new(),
                    stderr: b"rc fail".to_vec(),
                })
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        assert!(run_os_migration('C', 1, false).0.contains("robocopy"));
        set_test_cmd_mock(|prog, _| {
            if prog.eq_ignore_ascii_case("robocopy") {
                Err("rc spawn err".into())
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        assert!(run_os_migration('C', 1, false).0.contains("Lỗi robocopy"));
        set_test_cmd_mock(|prog, _| {
            if prog.eq_ignore_ascii_case("bcdboot") {
                Err("bcd spawn err".into())
            } else {
                Ok(make_mock_output(true, "OK", ""))
            }
        });
        assert!(run_os_migration('C', 1, false).0.contains("Lỗi bcdboot"));
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "ps fail")));
        assert!(run_resize_partition(0, 2, 100).0.contains("thất bại"));
        assert!(run_create_partition(1, "DATA", "NTFS", None)
            .0
            .contains("thất bại"));
        set_test_cmd_mock(|_, _| Err("ps err".into()));
        assert!(query_visual_disks().is_empty());
        set_test_cmd_mock(|_, _| {
            Ok(make_mock_output(
                true,
                "DISK|0|D|GPT|NVMe|500|0\nDISK|bad\nPART|99|1|X|Y|NTFS|Basic|10|5|5|10\nPART|bad\n",
                "",
            ))
        });
        assert_eq!(query_visual_disks().len(), 1);
    }

    // Cover resize out-of-bounds, migration confirm=false & validate Err & real spawn
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    st_guard.seed_test_ui_data();
    st_guard.selected_part_idx = 99;
    st_guard.resize_selected_partition_async();
    st_guard.selected_part_idx = 1;
    st_guard.confirm_destructive = true;
    st_guard.resize_target_gb = 220.0;
    st_guard.resize_selected_partition_async();
    wait_idle(&st_guard);
    st_guard.partclone_src_dev = "/tmp/invalid".into();
    // Cover 4K alignment + MBR2GPT validator & async dispatcher (mocked)
    assert!(is_4k_aligned(1_048_576));
    assert!(!is_4k_aligned(0));
    assert!(!is_4k_aligned(512));

    let usb_disk = VisualDisk {
        number: 2,
        name: "USB".into(),
        style: "MBR".into(),
        bus_type: "USB".into(),
        total_gb: 32.0,
        is_boot_or_usb: true,
        partitions: vec![],
    };
    assert!(validate_mbr2gpt_eligibility(&usb_disk).is_err());

    let gpt_disk = VisualDisk {
        number: 0,
        name: "NVMe".into(),
        style: "GPT".into(),
        bus_type: "NVMe".into(),
        total_gb: 500.0,
        is_boot_or_usb: false,
        partitions: vec![],
    };
    assert!(validate_mbr2gpt_eligibility(&gpt_disk).is_err());

    let make_p = |n: u32| VisualPartition {
        disk_number: 1,
        part_number: n,
        drive_letter: "".into(),
        label: "P".into(),
        file_system: "NTFS".into(),
        part_type: "Basic".into(),
        size_gb: 50.0,
        free_gb: 10.0,
        min_resize_gb: 0.0,
        max_resize_gb: 0.0,
        role: PartRole::Data,
    };
    let mbr_4p = VisualDisk {
        number: 1,
        name: "MBR4".into(),
        style: "MBR".into(),
        bus_type: "SATA".into(),
        total_gb: 250.0,
        is_boot_or_usb: false,
        partitions: vec![make_p(1), make_p(2), make_p(3), make_p(4)],
    };
    assert!(validate_mbr2gpt_eligibility(&mbr_4p).is_err());

    let mbr_ok = VisualDisk {
        number: 1,
        name: "MBR2".into(),
        style: "MBR".into(),
        bus_type: "SATA".into(),
        total_gb: 250.0,
        is_boot_or_usb: false,
        partitions: vec![make_p(1), make_p(2)],
    };
    assert!(validate_mbr2gpt_eligibility(&mbr_ok).is_ok());

    let mut st_mbr = PartitionProState::default();
    st_mbr.convert_selected_mbr_to_gpt_async(true); // no disk yet
    {
        let mut g = lock_mut(&st_mbr.shared);
        g.disks = vec![gpt_disk, mbr_ok];
    }
    st_mbr.selected_disk_idx = 0;
    st_mbr.convert_selected_mbr_to_gpt_async(true); // GPT -> blocked
    st_mbr.selected_disk_idx = 1;
    st_mbr.confirm_destructive = false;
    st_mbr.convert_selected_mbr_to_gpt_async(false); // unconfirmed -> blocked
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "MBR2GPT: Validation completed", "")));
    st_mbr.convert_selected_mbr_to_gpt_async(true);
    wait_idle(&st_mbr);
    st_mbr.confirm_destructive = true;
    st_mbr.convert_selected_mbr_to_gpt_async(false);
    wait_idle(&st_mbr);
    #[cfg(target_os = "windows")]
    {
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "mbr2gpt fail")));
        assert!(run_mbr2gpt(1, false).0.contains("mbr2gpt.exe"));
        set_test_cmd_mock(|_, _| Err("mbr2gpt spawn err".into()));
        assert!(run_mbr2gpt(1, true).0.contains("Không chạy được"));
    }
    st_guard.start_smart_partclone_backup_async();
    st_guard.confirm_destructive = false;
    st_guard.migrate_src_drive = "Z".into(); // non-hibernated drive passes hiberfil guard
    st_guard.migrate_dst_disk = 1;
    st_guard.start_os_migration_async(false);
    st_guard.confirm_destructive = true;
    st_guard.migrate_dst_disk = 99;
    st_guard.start_os_migration_async(false);
    lock_mut(&st_guard.shared).disks.push(VisualDisk {
        number: 1,
        name: "SSD Target".into(),
        style: "GPT".into(),
        bus_type: "NVMe".into(),
        total_gb: 500.0,
        is_boot_or_usb: false,
        partitions: Vec::new(),
    });
    st_guard.migrate_dst_disk = 1;
    st_guard.start_os_migration_async(false);
    wait_idle(&st_guard);
    lock_mut(&st_guard.shared).busy = true;
    st_guard.scan_disks_async();
    st_guard.resize_selected_partition_async();
    st_guard.create_partition_in_free_space_async();
    lock_mut(&st_guard.shared).busy = false;

    // Drive Letter Changer (assign/remove/validation/mocked diskpart)
    use super::ops::{build_drive_letter_script, run_change_drive_letter};
    assert!(build_drive_letter_script(99, Some('S')).is_err());
    assert!(build_drive_letter_script(1, Some('1')).is_err());
    assert!(build_drive_letter_script(2, Some('s'))
        .unwrap()
        .contains("assign letter=S"));
    assert!(build_drive_letter_script(2, None)
        .unwrap()
        .contains("remove"));

    st_guard.confirm_destructive = false;
    st_guard.change_volume_letter_async(true);
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));

    st_guard.confirm_destructive = true;
    st_guard.vol_new_letter = "9".into();
    st_guard.change_volume_letter_async(true);
    assert!(st_guard.status().contains("không hợp lệ"));

    st_guard.vol_letter_num = 2;
    st_guard.vol_new_letter = "S".into();
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "DiskPart succeeded", "")));
    st_guard.change_volume_letter_async(true);
    wait_idle(&st_guard);
    st_guard.change_volume_letter_async(false);
    wait_idle(&st_guard);

    assert!(run_change_drive_letter(99, Some('S'))
        .0
        .contains("không hợp lệ"));
    #[cfg(target_os = "windows")]
    {
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "dp fail")));
        assert!(run_change_drive_letter(2, Some('S'))
            .0
            .contains("diskpart báo lỗi"));
        set_test_cmd_mock(|_, _| Err("dp spawn err".into()));
        assert!(run_change_drive_letter(2, None)
            .0
            .contains("Lỗi chạy diskpart"));
    }

    // Hide/Unhide Volume & Lossless FAT32 -> NTFS conversion
    use super::ops::{
        build_volume_hidden_script, run_convert_fat32_to_ntfs, run_set_volume_hidden,
    };
    assert!(build_volume_hidden_script(99, true).is_err());
    assert!(build_volume_hidden_script(2, true)
        .unwrap()
        .contains("set hidden"));
    assert!(build_volume_hidden_script(2, false)
        .unwrap()
        .contains("clear hidden"));
    assert!(run_set_volume_hidden(99, true).0.contains("không hợp lệ"));
    assert!(!run_convert_fat32_to_ntfs('D').0.is_empty());

    st_guard.confirm_destructive = false;
    st_guard.set_volume_hidden_async(true);
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));
    st_guard.convert_fat32_to_ntfs_async();
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));

    st_guard.confirm_destructive = true;
    st_guard.vol_new_letter = "9".into();
    st_guard.convert_fat32_to_ntfs_async();
    assert!(st_guard.status().contains("không hợp lệ"));

    st_guard.vol_letter_num = 2;
    st_guard.vol_new_letter = "D".into();
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    st_guard.set_volume_hidden_async(true);
    wait_idle(&st_guard);
    st_guard.set_volume_hidden_async(false);
    wait_idle(&st_guard);
    st_guard.convert_fat32_to_ntfs_async();
    wait_idle(&st_guard);
    #[cfg(target_os = "windows")]
    {
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "fail")));
        assert!(run_set_volume_hidden(2, true)
            .0
            .contains("diskpart báo lỗi"));
        assert!(run_convert_fat32_to_ntfs('D')
            .0
            .contains("convert.exe báo lỗi"));
        set_test_cmd_mock(|_, _| Err("spawn err".into()));
        assert!(run_set_volume_hidden(2, false)
            .0
            .contains("Lỗi chạy diskpart"));
        assert!(run_convert_fat32_to_ntfs('D')
            .0
            .contains("Lỗi chạy convert.exe"));
    }

    // Set Active (MBR) & Extend Volume (lossless)
    use super::ops::{
        build_extend_volume_script, build_set_active_script, run_extend_volume,
        run_set_partition_active,
    };
    assert!(build_set_active_script(99, 1).is_err());
    assert!(build_set_active_script(0, 0).is_err());
    assert!(build_set_active_script(1, 1).unwrap().contains("active"));
    assert!(build_extend_volume_script(99).is_err());
    assert!(build_extend_volume_script(2).unwrap().contains("extend"));
    assert!(run_set_partition_active(99, 1).0.contains("không hợp lệ"));
    assert!(run_extend_volume(99).0.contains("không hợp lệ"));

    st_guard.confirm_destructive = false;
    st_guard.extend_volume_async();
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));
    st_guard.set_selected_partition_active_async();
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));

    st_guard.confirm_destructive = true;
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    st_guard.vol_letter_num = 2;
    st_guard.extend_volume_async();
    wait_idle(&st_guard);

    let st_empty = PartitionProState {
        confirm_destructive: true,
        ..Default::default()
    };
    st_empty.set_selected_partition_active_async();
    assert!(st_empty.status().contains("Chưa có sơ đồ"));

    st_guard.selected_disk_idx = 0;
    st_guard.selected_part_idx = 99;
    st_guard.set_selected_partition_active_async();
    assert!(st_guard.status().contains("Chưa chọn phân vùng"));

    lock_mut(&st_guard.shared).disks[0]
        .partitions
        .push(VisualPartition {
            disk_number: 1,
            part_number: 1,
            drive_letter: "D".into(),
            label: "DATA".into(),
            file_system: "NTFS".into(),
            part_type: "Basic".into(),
            size_gb: 100.0,
            free_gb: 50.0,
            min_resize_gb: 50.0,
            max_resize_gb: 100.0,
            role: PartRole::Data,
        });
    st_guard.selected_part_idx = 0;
    st_guard.set_selected_partition_active_async();
    wait_idle(&st_guard);
    #[cfg(target_os = "windows")]
    {
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "fail")));
        assert!(run_extend_volume(2).0.contains("diskpart báo lỗi"));
        set_test_cmd_mock(|_, _| Err("spawn err".into()));
        assert!(run_set_partition_active(1, 1)
            .0
            .contains("Lỗi chạy diskpart"));
    }

    // Delete Partition, Set Volume Label & 4K SSD Alignment Audit
    use super::{format_4k_align_label, format_disk_4k_audit};
    assert_eq!(format_4k_align_label(4096), "ĐẠT (4096B)");
    assert_eq!(format_4k_align_label(512), "LỆCH 4K");
    use super::ops::{
        build_delete_partition_script, run_delete_partition, run_set_volume_label,
        sanitize_volume_label,
    };
    assert!(build_delete_partition_script(99, 1).is_err());
    assert!(build_delete_partition_script(0, 0).is_err());
    assert!(build_delete_partition_script(1, 2)
        .unwrap()
        .contains("delete partition override"));
    assert!(run_delete_partition(99, 1).0.contains("không hợp lệ"));
    assert!(sanitize_volume_label("!!!").is_err());
    assert_eq!(sanitize_volume_label("KHC_DATA-01").unwrap(), "KHC_DATA-01");
    assert!(run_set_volume_label('D', "!!!").0.contains("không hợp lệ"));
    assert!(!run_set_volume_label('D', "DATA").0.is_empty());

    st_guard.confirm_destructive = false;
    st_guard.delete_selected_partition_async();
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));

    st_guard.confirm_destructive = true;
    st_empty.delete_selected_partition_async();
    assert!(st_empty.status().contains("Chưa có sơ đồ"));
    st_empty.audit_selected_disk_4k();
    assert!(st_empty.status().contains("Chưa có sơ đồ"));

    lock_mut(&st_guard.shared).disks[0].is_boot_or_usb = true;
    st_guard.delete_selected_partition_async();
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));
    lock_mut(&st_guard.shared).disks[0].is_boot_or_usb = false;

    st_guard.selected_part_idx = 99;
    st_guard.delete_selected_partition_async();
    assert!(st_guard.status().contains("Chưa chọn phân vùng"));

    st_guard.selected_part_idx = 0;
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "OK", "")));
    st_guard.delete_selected_partition_async();
    wait_idle(&st_guard);

    st_guard.vol_new_letter = "9".into();
    st_guard.set_volume_label_async();
    assert!(st_guard.status().contains("không hợp lệ"));
    st_guard.vol_new_letter = "D".into();
    st_guard.new_part_label = "KHC_DATA".into();
    st_guard.set_volume_label_async();
    wait_idle(&st_guard);

    st_guard.audit_selected_disk_4k();
    assert!(st_guard.status().contains("4K SSD"));
    let empty_disk = VisualDisk {
        number: 2,
        name: "Empty".into(),
        style: "GPT".into(),
        bus_type: "NVMe".into(),
        total_gb: 500.0,
        is_boot_or_usb: false,
        partitions: Vec::new(),
    };
    assert!(format_disk_4k_audit(&empty_disk)
        .join("\n")
        .contains("chưa có phân vùng"));
    #[cfg(target_os = "windows")]
    {
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "lbl fail")));
        assert!(run_set_volume_label('D', "DATA")
            .0
            .contains("label.exe báo lỗi"));
        set_test_cmd_mock(|_, _| Err("lbl spawn err".into()));
        assert!(run_set_volume_label('D', "DATA")
            .0
            .contains("Lỗi chạy label.exe"));
    }

    // List Volumes & Clean Convert Disk (GPT / MBR)
    use super::ops::{build_clean_convert_disk_script, run_clean_convert_disk, run_list_volumes};
    assert!(build_clean_convert_disk_script(99, true).is_err());
    assert!(build_clean_convert_disk_script(1, true)
        .unwrap()
        .contains("convert gpt"));
    assert!(build_clean_convert_disk_script(1, false)
        .unwrap()
        .contains("convert mbr"));
    assert!(run_clean_convert_disk(99, true).0.contains("không hợp lệ"));
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "Volume 0   C   NTFS", "")));
    assert!(!run_list_volumes().0.is_empty());

    st_guard.list_volumes_async();
    wait_idle(&st_guard);

    st_guard.confirm_destructive = false;
    st_guard.clean_convert_selected_disk_async(true);
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));

    st_guard.confirm_destructive = true;
    st_empty.clean_convert_selected_disk_async(true);
    assert!(st_empty.status().contains("Chưa có sơ đồ"));

    lock_mut(&st_guard.shared).disks[0].is_boot_or_usb = true;
    st_guard.clean_convert_selected_disk_async(true);
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));
    lock_mut(&st_guard.shared).disks[0].is_boot_or_usb = false;

    st_guard.clean_convert_selected_disk_async(true);
    wait_idle(&st_guard);
    st_guard.clean_convert_selected_disk_async(false);
    wait_idle(&st_guard);

    // Shrink Volume & Quick Format Volume builders + guards + async dispatchers
    assert!(ops::build_shrink_volume_script(65, 1024, false).is_err());
    assert!(ops::build_shrink_volume_script(1, 50, false).is_err());
    let sq = ops::build_shrink_volume_script(2, 0, true).unwrap();
    assert!(sq.contains("select volume 2") && sq.contains("shrink querymax"));
    let ss = ops::build_shrink_volume_script(2, 2048, false).unwrap();
    assert!(ss.contains("shrink desired=2048 minimum=2048"));

    assert!(ops::build_format_volume_script(65, "NTFS", "DATA").is_err());
    assert!(ops::build_format_volume_script(1, "BTRFS", "DATA").is_err());
    assert!(ops::build_format_volume_script(1, "NTFS", "!!!").is_err());
    assert!(ops::build_format_volume_script(1, "NTFS", "DATA")
        .unwrap()
        .contains("format fs=ntfs label=\"DATA\" quick"));
    assert!(ops::build_format_volume_script(1, "FAT32", "USB_BOOT")
        .unwrap()
        .contains("format fs=fat32"));
    assert!(ops::build_format_volume_script(1, "exFAT", "BACKUP")
        .unwrap()
        .contains("format fs=exfat"));

    st_guard.confirm_destructive = false;
    st_guard.shrink_volume_async(false);
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));
    st_guard.format_volume_async();
    assert!(st_guard.status().contains("CHẶN AN TOÀN"));
    st_guard.shrink_volume_async(true);
    wait_idle(&st_guard);

    st_guard.confirm_destructive = true;
    st_guard.shrink_desired_mb = 2048;
    st_guard.shrink_volume_async(false);
    wait_idle(&st_guard);
    st_guard.format_volume_async();
    wait_idle(&st_guard);

    clear_test_cmd_mock();
}

#[test]
fn macos_diskutil_visual_disk_parser_populates_efi_apfs_and_sizes() {
    let sample = "\
/dev/disk0 (internal, physical):\n\
   #:                       TYPE NAME                    SIZE       IDENTIFIER\n\
   0:      GUID_partition_scheme                        *500.3 GB   disk0\n\
   1:                        EFI EFI                     314.6 MB   disk0s1\n\
   2:                 Apple_APFS Container disk3         499.9 GB   disk0s2\n";
    let disks = ops::parse_macos_visual_disks(sample);
    assert_eq!(disks.len(), 1);
    assert_eq!(disks[0].style, "GPT");
    assert!((disks[0].total_gb - 500.3).abs() < 0.1);
    assert_eq!(disks[0].partitions.len(), 2);
    assert_eq!(disks[0].partitions[0].role, PartRole::Efi);
    assert_eq!(disks[0].partitions[1].role, PartRole::Os);
    assert!((disks[0].partitions[1].size_gb - 499.9).abs() < 0.1);
}
