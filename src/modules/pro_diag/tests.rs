use super::*;
use std::time::Duration;

#[test]
fn cpu_ram_benchmark_returns_positive_scores_and_bandwidth() {
    let res = run_cpu_ram_benchmark(2);
    assert!(res.single_core_score > 0);
    assert!(res.multi_core_score > 0);
    assert!(res.ram_bandwidth_gb_s > 0.1);
    assert_eq!(res.threads_used, 2);
}

#[test]
fn gpu_stress_toggle_tracks_state_cleanly() {
    let mut st = ProDiagState::default();
    assert!(!st.gpu_stress_active);
    st.toggle_gpu_stress();
    assert!(st.gpu_stress_active);
    st.tick_gpu_frame();
    st.tick_gpu_frame();
    assert!(st.gpu_fps > 0.0);
    st.toggle_gpu_stress();
    assert!(!st.gpu_stress_active);
}

#[test]
fn nvidia_smi_csv_parses_temp_watt_fan_vram() {
    let csv = "NVIDIA GeForce RTX 4070, 68, 99, 198.50, 200.00, 62, 4120, 12288, 2610";
    let g = parse_nvidia_smi_csv(csv).expect("parsed");
    assert!(g.available);
    assert_eq!(g.load_pct, 99);
    assert!((g.temp_c - 68.0).abs() < 0.01);
    assert!((g.power_w - 198.5).abs() < 0.01);
    assert_eq!(g.fan_pct, 62);
    assert_eq!(g.vram_used_mb, 4120);
    assert_eq!(g.clock_mhz, 2610);
}

#[test]
fn smart_card_parser_extracts_health_temp_wear_and_hours() {
    let sample = "Samsung SSD 980 PRO 1TB [932 GB · SSD · NVMe]\n   Suc khoe: Healthy | Nhiet do: 41 C | Do mon: 6% da mon | Gio chay: 1420 gio | Loi: Doc=0 / Ghi=0";
    let cards = parse_smart_cards(sample);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].health_pct, 94);
    assert_eq!(cards[0].temp_c, Some(41));
    assert_eq!(cards[0].wear_pct, Some(6));
    assert_eq!(cards[0].power_on_hours, Some(1420));
}

#[test]
fn battery_health_pct_calculates_and_clamps_safely() {
    assert_eq!(compute_battery_health_pct(50000, 42500), Some(85));
    assert_eq!(compute_battery_health_pct(50000, 52000), Some(100));
    assert_eq!(compute_battery_health_pct(0, 40000), None);
}

#[test]
fn smart_card_parser_handles_warning_unhealthy_and_linux_smartctl() {
    let win_warn = "Old HDD [1000 GB · HDD · SATA]\n   Suc khoe: Warning | Nhiet do: 55 C | Do mon: N/A | Gio chay: 9000 gio | Loi: Doc=12 / Ghi=0\nBad SSD [256 GB · SSD · NVMe]\n   Suc khoe: Unhealthy | Nhiet do: 68 C | Do mon: 95% da mon | Gio chay: 25000 gio | Loi: Doc=50 / Ghi=10";
    let c1 = parse_smart_cards(win_warn);
    assert_eq!(c1.len(), 2);
    assert_eq!(c1[0].health_pct, 55);
    assert_eq!(c1[1].health_pct, 5);

    let linux_out = "=== /dev/nvme0n1 ===\nSMART overall-health self-assessment test result: PASSED\nTemperature: 39 Celsius\nPercentage Used: 4%\n=== /dev/sda ===\nSMART overall-health self-assessment test result: FAILED\n";
    let c2 = parse_smart_cards(linux_out);
    assert_eq!(c2.len(), 2);
    assert_eq!(c2[0].health_pct, 96);
    assert_eq!(c2[0].temp_c, Some(39));
    assert_eq!(c2[1].health_pct, 10);
    assert_eq!(c2[1].status_label, "FAILED");
}

#[test]
fn mocked_pro_diag_probes_execute_without_real_hardware_calls() {
    let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
    use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
    set_test_cmd_mock(|prog, _args| {
        Ok(make_mock_output(
            true,
            &format!("SMART Status: Verified (MOCK-DIAG:{prog})\nModel: MOCK-DIAG:{prog}\nSamsung NVMe [500 GB · SSD · NVMe]\n   Suc khoe: Healthy | Nhiet do: 40 C | Do mon: 2% da mon | Gio chay: 500 gio | Loi: 0"),
            "",
        ))
    });
    assert!(query_ssd_smart().contains("MOCK-DIAG"));
    assert!(query_battery_health().contains("MOCK-DIAG"));
    assert!(query_main_and_drivers().contains("MOCK-DIAG"));
    assert!(!run_auto_install_missing_drivers().is_empty());
    assert!(!query_network_diag().is_empty());

    // Mock thermal + nvidia-smi probes
    set_test_cmd_mock(|prog, _| {
        if prog.contains("nvidia-smi") {
            Ok(make_mock_output(
                true,
                "RTX 4080, 62, 95, 250.0, 320.0, 55, 6000, 16384, 2550\n",
                "",
            ))
        } else {
            Ok(make_mock_output(true, "48.5\n", ""))
        }
    });
    let _ = read_system_temp_celsius();
    assert!(query_nvidia_smi().is_some());

    let mut pd = ProDiagState {
        psu_combo_active: true,
        psu_combo_start: Some(Instant::now()),
        ..Default::default()
    };
    assert_eq!(pd.psu_elapsed_secs(), 0);
    pd.toggle_gpu_stress();
    assert_eq!(pd.gpu_elapsed_secs(), 0);
    pd.start_cpu_ram_bench(2);
    for _ in 0..400 {
        if !pd.is_benching_cpu_ram() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(pd.bench_result().is_some());

    // Exercise ALL async scan & driver install dispatchers cleanly with mock
    pd.start_auto_install_drivers();
    pd.start_main_driver_scan();
    pd.start_smart_scan();
    pd.start_battery_scan();
    pd.start_network_test();
    pd.last_thermal_poll = Instant::now();
    pd.poll_thermal_if_due();
    pd.last_thermal_poll = Instant::now() - Duration::from_secs(10);
    pd.poll_thermal_if_due();
    for _ in 0..120 {
        if !pd.is_installing_drivers()
            && !pd.is_scanning_main()
            && !pd.is_scanning_smart()
            && !pd.is_scanning_battery()
            && !pd.is_scanning_net()
            && !pd.thermal_polling.load(Ordering::Relaxed)
        {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(!pd.driver_install_status().is_empty());
    assert!(!pd.main_report().is_empty());
    assert!(!pd.smart_report().is_empty());
    assert!(!pd.battery_report().is_empty());
    assert!(!pd.net_report().is_empty());

    // Exercise warm (>=75C), hot (>=90C), lower-than-peak, missing ACPI temp, and no-GPU
    for (temp_str, gpu_ok) in [("90.0\n", true), ("82.0\n", false), ("\n", false)] {
        set_test_cmd_mock(move |prog, _| {
            if prog.contains("nvidia-smi") {
                if gpu_ok {
                    Ok(make_mock_output(
                        true,
                        "RTX, 72, 99, 200, 250, 60, 4000, 8000, 2100\n",
                        "",
                    ))
                } else {
                    Ok(make_mock_output(false, "", "no gpu"))
                }
            } else {
                Ok(make_mock_output(true, temp_str, ""))
            }
        });
        pd.last_thermal_poll = Instant::now() - Duration::from_secs(10);
        pd.poll_thermal_if_due();
        for _ in 0..40 {
            if !pd.thermal_polling.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
    }
    // Out-of-range ACPI temp & bad nvidia-smi CSV
    set_test_cmd_mock(|prog, _| {
        if prog.contains("nvidia-smi") {
            Ok(make_mock_output(true, "bad_csv\n", ""))
        } else {
            Ok(make_mock_output(true, "999.0\n", ""))
        }
    });
    #[cfg(target_os = "windows")]
    assert!(read_system_temp_celsius().is_none());
    #[cfg(not(target_os = "windows"))]
    let _ = read_system_temp_celsius();
    assert!(query_nvidia_smi().is_none());
    set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "fail")));
    assert!(query_nvidia_smi().is_none());
    // Busy guards
    pd.thermal_polling.store(true, Ordering::SeqCst);
    {
        let mut g = lock_mut(&pd.shared);
        g.installing_drivers = true;
        g.scanning_main = true;
        g.scanning_smart = true;
        g.scanning_battery = true;
        g.scanning_net = true;
        g.benching_cpu_ram = true;
    }
    pd.last_thermal_poll = Instant::now() - Duration::from_secs(10);
    pd.poll_thermal_if_due();
    pd.start_auto_install_drivers();
    pd.start_main_driver_scan();
    pd.start_smart_scan();
    pd.start_battery_scan();
    pd.start_network_test();
    pd.start_cpu_ram_bench(2);
    assert!(parse_nvidia_smi_csv("short,csv").is_none());
    let _ = parse_smart_cards("Random line\nDisk A [500 GB]\n   Suc khoe: Healthy | Nhiet do: N/A | Do mon: N/A | Gio chay: N/A | Extra: 1\n=== /dev/nvme0 ===\nTemperature: bad\nPercentage Used: bad\n");

    // Empty-stdout & Err paths for all probe functions
    set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
    #[cfg(target_os = "windows")]
    assert!(read_system_temp_celsius().is_none());
    #[cfg(not(target_os = "windows"))]
    let _ = read_system_temp_celsius();
    assert!(query_nvidia_smi().is_none());
    assert!(!run_auto_install_missing_drivers().is_empty());
    assert!(!query_battery_health().is_empty());
    set_test_cmd_mock(|_, _| Err("mock probe err".into()));
    #[cfg(target_os = "windows")]
    assert!(read_system_temp_celsius().is_none());
    #[cfg(not(target_os = "windows"))]
    let _ = read_system_temp_celsius();
    assert!(query_nvidia_smi().is_none());
    #[cfg(target_os = "windows")]
    assert!(run_auto_install_missing_drivers().contains("Lỗi"));
    #[cfg(not(target_os = "windows"))]
    assert!(!run_auto_install_missing_drivers().is_empty());
    assert!(query_main_and_drivers().contains("Lỗi"));
    assert!(query_ssd_smart().contains("Lỗi"));
    assert!(query_network_diag().contains("Lỗi"));
    assert!(query_battery_health().contains("Lỗi"));

    // smartctl -a -j JSON parser (NVMe healthy, SATA reallocated warning, SMART fail, invalid JSON)
    assert!(parse_smartctl_json("not json").is_none());
    assert!(parse_smartctl_json("{}").is_none());
    let nvme_ok = r#"{
        "model_name": "Samsung SSD 990 PRO 2TB",
        "smart_status": {"passed": true},
        "temperature": {"current": 42},
        "power_on_time": {"hours": 320},
        "nvme_smart_health_information_log": {"percentage_used": 4, "media_errors": 0}
    }"#;
    let c_nvme = parse_smartctl_json(nvme_ok).unwrap();
    assert_eq!(parse_smart_cards(nvme_ok).len(), 1);
    assert!(parse_smart_cards("{invalid").is_empty());
    assert_eq!(c_nvme.health_pct, 96);
    assert_eq!(c_nvme.temp_c, Some(42));
    assert_eq!(c_nvme.wear_pct, Some(4));
    assert_eq!(c_nvme.power_on_hours, Some(320));
    assert!(c_nvme.status_label.contains("SMART PASS"));

    let sata_warn = r#"{
        "device": {"name": "/dev/sdb"},
        "smart_status": {"passed": true},
        "ata_smart_attributes": {"table": [
            {"id": 5, "raw": {"value": 3}},
            {"id": 9, "raw": {"value": 100}},
            {"id": 197, "raw": {"value": 1}}
        ]}
    }"#;
    let c_sata = parse_smartctl_json(sata_warn).unwrap();
    assert_eq!(c_sata.health_pct, 60);
    assert!(c_sata.error_note.contains("4"));

    let smart_fail = r#"{"model_name": "DeadDisk", "smart_status": {"passed": false}}"#;
    let c_fail = parse_smartctl_json(smart_fail).unwrap();
    assert_eq!(c_fail.health_pct, 15);
    assert!(c_fail.status_label.contains("SMART FAIL"));

    clear_test_cmd_mock();
}
