use crate::modules::disk_bench::DiskBenchResult;
use crate::modules::peripherals::PeripheralSummary;
use crate::modules::platform::{
    escape_xml_html as escape_html, fmt_err, json_escape, now_timestamp,
};
use crate::modules::pro_diag::{CpuRamBenchResult, GpuTelemetry};
use crate::modules::sysinfo_probe::HardwareSnapshot;
use crate::modules::updater::Sha256Hasher;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct ProDiagReportSummary {
    pub main_driver_report: String,
    pub smart_report: String,
    pub battery_report: String,
    pub net_report: String,
    pub cpu_ram_bench: Option<CpuRamBenchResult>,
    pub gpu_fps: f32,
    pub gpu_telemetry: GpuTelemetry,
    pub peak_cpu_temp_c: f32,
    pub driver_error_count: usize,
    pub bitlocker_active: bool,
}

#[derive(Debug, Clone)]
pub struct InspectionReport {
    pub created_at: String,
    pub customer_name: String,
    pub technician_name: String,
    pub device_serial: String,
    pub notes: String,
    pub hardware: HardwareSnapshot,
    pub ram_test_result: String,
    pub disk_bench: Option<DiskBenchResult>,
    pub peripherals: PeripheralSummary,
    pub pro_diag: ProDiagReportSummary,
}

fn is_smart_unhealthy(smart_lower: &str) -> bool {
    smart_lower.contains("unhealthy")
        || smart_lower.contains("failing")
        || (smart_lower.contains("failed")
            && !smart_lower.contains("failed reads: 0")
            && !smart_lower.contains("failed: 0"))
}

fn is_smart_warning(smart_lower: &str) -> bool {
    smart_lower.contains("warning") && !smart_lower.contains("no warning")
}

pub fn compute_verdict(r: &InspectionReport) -> (&'static str, &'static str) {
    let has_driver_err =
        r.pro_diag.driver_error_count > 0 || r.pro_diag.main_driver_report.contains("[LOI Code");
    let overheat =
        r.pro_diag.peak_cpu_temp_c >= 90.0 || r.pro_diag.gpu_telemetry.peak_temp_c >= 90.0;
    let smart_lower = r.pro_diag.smart_report.to_ascii_lowercase();
    let smart_unhealthy = is_smart_unhealthy(&smart_lower);
    let ram_failed = r.ram_test_result.contains("LỖI") || r.ram_test_result.contains("LOI");
    let ram_oom = r.ram_test_result.contains("KHÔNG ĐỦ RAM");
    if ram_failed
        || r.peripherals.double_click_faults > 0
        || has_driver_err
        || overheat
        || smart_unhealthy
    {
        ("CẦN XỬ LÝ / CÓ LỖI", "#dc2626")
    } else if r.pro_diag.bitlocker_active
        || r.hardware.deep_wmi_report.contains("CANH BAO")
        || is_smart_warning(&smart_lower)
        || ram_oom
    {
        ("ĐẠT (CÓ CẢNH BÁO)", "#d97706")
    } else {
        ("ĐẠT TIÊU CHUẨN", "#30d158")
    }
}

/// Computes an overall 0–100 hardware quality score and A/B/C/F grade for customer handoff reports.
pub fn compute_grade_score(r: &InspectionReport) -> (u8, &'static str, &'static str) {
    let mut score: i32 = 100;
    let smart_lower = r.pro_diag.smart_report.to_ascii_lowercase();
    if r.ram_test_result.contains("LỖI") || r.ram_test_result.contains("LOI") {
        score -= 40;
    } else if r.ram_test_result.contains("KHÔNG ĐỦ RAM") {
        score -= 10;
    }
    if is_smart_unhealthy(&smart_lower) {
        score -= 40;
    } else if is_smart_warning(&smart_lower) {
        score -= 15;
    }
    if r.pro_diag.peak_cpu_temp_c >= 90.0 || r.pro_diag.gpu_telemetry.peak_temp_c >= 90.0 {
        score -= 20;
    }
    if r.pro_diag.driver_error_count > 0 || r.pro_diag.main_driver_report.contains("[LOI Code") {
        score -= 15;
    }
    if r.peripherals.double_click_faults > 0 {
        score -= 15;
    }
    if r.pro_diag.bitlocker_active {
        score -= 5;
    }
    let s = score.clamp(0, 100) as u8;
    let (grade, col) = match s {
        90..=100 => ("HẠNG A", "#16a34a"),
        75..=89 => ("HẠNG B", "#2563eb"),
        55..=74 => ("HẠNG C", "#d97706"),
        _ => ("HẠNG F", "#dc2626"),
    };
    (s, grade, col)
}

fn compute_report_fingerprint(r: &InspectionReport) -> String {
    let mut h = Sha256Hasher::new();
    h.update(r.created_at.as_bytes());
    h.update(b"|");
    h.update(r.device_serial.as_bytes());
    h.update(b"|");
    h.update(r.hardware.host_name.as_bytes());
    h.update(b"|");
    h.update(r.ram_test_result.as_bytes());
    h.update(b"|");
    h.update(r.pro_diag.smart_report.as_bytes());
    h.finalize_hex()
}

fn render_verification_svg(hex: &str) -> String {
    let bytes = hex.as_bytes();
    let mut rects = String::new();
    for row in 0..9 {
        for col in 0..9 {
            // Finder border corners + deterministic payload bits from SHA-256 hex
            let is_corner = (row < 3 && col < 3) || (row < 3 && col >= 6) || (row >= 6 && col < 3);
            let bit = if is_corner {
                row == 0
                    || row == 2
                    || row == 6
                    || row == 8
                    || col == 0
                    || col == 2
                    || col == 6
                    || col == 8
                    || (row == 1 && col == 1)
                    || (row == 1 && col == 7)
                    || (row == 7 && col == 1)
            } else {
                let idx = (row * 9 + col) % bytes.len().max(1);
                ((bytes[idx] as usize) + row + col).is_multiple_of(2)
            };
            if bit {
                rects.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"6\" height=\"6\" fill=\"#0f172a\"/>",
                    col * 6 + 3,
                    row * 6 + 3
                ));
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"60\" viewBox=\"0 0 60 60\" style=\"border:1px solid #cbd5e1;border-radius:6px;background:#fff\">{rects}</svg>"
    )
}

fn clean_report_block(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("Bấm '") {
        "(Chưa kiểm tra)"
    } else {
        trimmed
    }
}

pub fn render_html_report(r: &InspectionReport) -> String {
    let (verdict_text, verdict_color) = compute_verdict(r);
    let (score, grade_label, grade_color) = compute_grade_score(r);
    let fp = compute_report_fingerprint(r);
    let stamp_id = format!(
        "KHC-{}-{}-{}",
        fp[0..4].to_ascii_uppercase(),
        fp[4..8].to_ascii_uppercase(),
        fp[8..12].to_ascii_uppercase()
    );
    let stamp_svg = render_verification_svg(&fp);
    let disks_rows: String = r
        .hardware
        .disks
        .iter()
        .map(|d| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{:.1} GB / {:.1} GB</td></tr>",
                escape_html(&d.mount_point),
                escape_html(&d.kind),
                escape_html(&d.file_system),
                d.free_gb,
                d.total_gb
            )
        })
        .collect();

    let bench_line = match &r.disk_bench {
        Some(b) => format!(
            "{} ({} MB): Seq Ghi {:.1} MB/s · Seq Đọc {:.1} MB/s | 4K Ghi {:.1} MB/s ({:.0} IOPS) · 4K Đọc {:.1} MB/s ({:.0} IOPS)",
            escape_html(&b.target_dir),
            b.size_mb,
            b.seq_write_mb_s,
            b.seq_read_mb_s,
            b.rand4k_write_mb_s,
            b.rand4k_write_iops,
            b.rand4k_read_mb_s,
            b.rand4k_read_iops
        ),
        None => "Chưa đo".to_string(),
    };

    let cpu_bench_line = match &r.pro_diag.cpu_ram_bench {
        Some(b) => format!(
            "CPU Đơn nhân: {} · Đa nhân ({} luồng): {} · Băng thông RAM: {:.1} GB/s",
            b.single_core_score, b.threads_used, b.multi_core_score, b.ram_bandwidth_gb_s
        ),
        None => "Chưa chấm điểm".to_string(),
    };
    let cpu_temp_line = if r.pro_diag.peak_cpu_temp_c > 0.0 {
        format!("{:.1}°C", r.pro_diag.peak_cpu_temp_c)
    } else {
        "N/A (không đọc được cảm biến ACPI)".to_string()
    };
    let gpu_line = if r.pro_diag.gpu_telemetry.available {
        let g = &r.pro_diag.gpu_telemetry;
        format!(
            "{} · Nhiệt đỉnh: {:.0}°C · Tải: {}% · Công suất: {:.1}W/{:.0}W · Quạt: {}% · FPS: {:.1}",
            escape_html(&g.name),
            g.peak_temp_c,
            g.load_pct,
            g.power_w,
            g.power_limit_w,
            g.fan_pct,
            r.pro_diag.gpu_fps
        )
    } else if r.pro_diag.gpu_fps > 0.0 {
        format!("VGA Stress FPS: {:.1}", r.pro_diag.gpu_fps)
    } else {
        "Chưa chạy VGA Stress".to_string()
    };

    format!(
        r#"<!doctype html>
<html lang="vi"><head><meta charset="utf-8"><title>Biên bản kiểm tra phần cứng</title>
<style>
body{{font-family:Segoe UI,Arial,sans-serif;max-width:840px;margin:24px auto;color:#111;line-height:1.5}}
h1{{margin:0 0 6px;color:#0958d9}} .meta{{color:#555;font-size:13px;margin-bottom:14px}}
.badge{{display:inline-block;padding:4px 12px;border-radius:6px;color:#fff;font-weight:700;font-size:13px;margin-bottom:12px}}
table{{width:100%;border-collapse:collapse;margin:10px 0 18px;break-inside:avoid}}
th,td{{border:1px solid #ccc;padding:6px 10px;text-align:left;font-size:13px}} th{{background:#f3f4f6;width:220px}}
pre{{white-space:pre-wrap;overflow-wrap:anywhere;word-break:break-word}}
pre{{background:#f8fafc;border:1px solid #e2e8f0;padding:10px;font-size:12px;white-space:pre-wrap}}
.scorebar{{height:8px;width:260px;background:#e2e8f0;border-radius:99px;overflow:hidden;margin:6px 0}}
.scorebar>div{{height:100%;border-radius:99px}}
.sign{{display:flex;justify-content:space-between;margin-top:32px;text-align:center;font-size:13px;break-inside:avoid}}
@page{{size:A4;margin:12mm}}
@media print{{body{{margin:0}}button{{display:none}}}}
</style></head><body>
<h1>BIÊN BẢN KIỂM TRA PHẦN CỨNG</h1>
<div style="display:flex;justify-content:space-between;align-items:center;gap:12px;margin-bottom:10px">
  <div>
    <div class="badge" style="background:{vcolor}">KẾT LUẬN: {vtext}</div>
    <div class="badge" style="background:{gcolor};margin-left:6px">{glabel} · {score}/100 ĐIỂM</div>
    <div class="scorebar"><div style="width:{score}%;background:{gcolor}"></div></div>
    <div style="font-size:11px;color:#64748b">Mã xác thực SHA-256: <code>{stamp_id}</code></div>
  </div>
  <div>{stamp_svg}</div>
</div>
<div class="meta">Ngày lập: {created} · Kỹ thuật viên: <b>{tech}</b> · Khách hàng: <b>{cust}</b> · Serial/Mã máy: <b>{serial}</b></div>
<button onclick="window.print()">In / Lưu PDF</button>
<h3>1. Cấu hình máy</h3>
<table>
<tr><th>Tên máy / Hệ điều hành</th><td>{host} ({os} {osv})</td></tr>
<tr><th>CPU</th><td>{cpu} ({threads} luồng · {freq} MHz)</td></tr>
<tr><th>RAM</th><td>{ram_used:.1} GB / {ram_total:.1} GB</td></tr>
</table>
<h3>2. Ổ đĩa</h3>
<table><tr><th>Ổ</th><th>Loại</th><th>Hệ thống tệp</th><th>Trống / Tổng</th></tr>{disks}</table>
<h3>3. Kết quả kiểm tra</h3>
<table>
<tr><th>Kiểm tra RAM</th><td>{ram_res}</td></tr>
<tr><th>Chấm điểm CPU &amp; RAM</th><td>{cpu_bench}</td></tr>
<tr><th>Nhiệt độ đỉnh CPU</th><td>{cpu_temp}</td></tr>
<tr><th>VGA Stress &amp; Nhiệt / Watt</th><td>{gpu_info}</td></tr>
<tr><th>Tốc độ ổ đĩa (Seq + 4K)</th><td>{bench}</td></tr>
<tr><th>Bàn phím / Chuột</th><td>Đã test {keys} phím · Chuột trái {ml} / phải {mr} · Polling đỉnh: {hz} Hz · Lỗi double-click: {dbl}</td></tr>
<tr><th>Ghi chú kỹ thuật</th><td>{notes}</td></tr>
</table>
<h3>4. Chi tiết phần cứng sâu (Main / Driver Code 43 / SMART / Pin / Mạng / BitLocker)</h3>
<pre>{wmi}</pre>
<pre>{pro_main}</pre>
<pre>{pro_smart}</pre>
<pre>{pro_batt}</pre>
<pre>{pro_net}</pre>
<div class="sign">
  <div><b>Khách hàng xác nhận</b><br><br><br>(Ký, ghi rõ họ tên)</div>
  <div><b>Kỹ thuật viên</b><br><br><br>{tech}</div>
</div>
</body></html>"#,
        vcolor = verdict_color,
        vtext = verdict_text,
        gcolor = grade_color,
        glabel = grade_label,
        score = score,
        stamp_id = stamp_id,
        stamp_svg = stamp_svg,
        created = escape_html(&r.created_at),
        tech = escape_html(&r.technician_name),
        cust = escape_html(&r.customer_name),
        serial = escape_html(&r.device_serial),
        host = escape_html(&r.hardware.host_name),
        os = escape_html(&r.hardware.os_name),
        osv = escape_html(&r.hardware.os_version),
        cpu = escape_html(&r.hardware.cpu_brand),
        threads = r.hardware.cpu_threads,
        freq = r.hardware.cpu_freq_mhz,
        ram_used = r.hardware.ram_used_gb,
        ram_total = r.hardware.ram_total_gb,
        disks = disks_rows,
        ram_res = escape_html(&r.ram_test_result),
        cpu_bench = cpu_bench_line,
        cpu_temp = cpu_temp_line,
        gpu_info = gpu_line,
        bench = bench_line,
        keys = r.peripherals.keys_tested,
        ml = r.peripherals.mouse_left,
        mr = r.peripherals.mouse_right,
        hz = r.peripherals.peak_polling_hz,
        dbl = r.peripherals.double_click_faults,
        notes = escape_html(&r.notes),
        wmi = escape_html(if r.hardware.deep_wmi_report.is_empty() {
            "(Chưa bấm Quét sâu WMI)"
        } else {
            &r.hardware.deep_wmi_report
        }),
        pro_main = escape_html(clean_report_block(&r.pro_diag.main_driver_report)),
        pro_smart = escape_html(clean_report_block(&r.pro_diag.smart_report)),
        pro_batt = escape_html(clean_report_block(&r.pro_diag.battery_report)),
        pro_net = escape_html(clean_report_block(&r.pro_diag.net_report))
    )
}

pub fn render_json_report(r: &InspectionReport) -> String {
    let (verdict, _) = compute_verdict(r);
    let (score, grade, _) = compute_grade_score(r);
    let fp = compute_report_fingerprint(r);
    let stamp_id = format!("KHC-{}", fp[..12].to_ascii_uppercase());
    let bench_seq_r = r
        .disk_bench
        .as_ref()
        .map(|b| b.seq_read_mb_s)
        .unwrap_or(0.0);
    let bench_seq_w = r
        .disk_bench
        .as_ref()
        .map(|b| b.seq_write_mb_s)
        .unwrap_or(0.0);
    format!(
        "{{\n  \"stamp_id\": {},\n  \"created_at\": {},\n  \"customer_name\": {},\n  \"technician_name\": {},\n  \"device_serial\": {},\n  \"notes\": {},\n  \"verdict\": {},\n  \"score\": {score},\n  \"grade\": {},\n  \"host_name\": {},\n  \"os_name\": {},\n  \"cpu_brand\": {},\n  \"cpu_threads\": {},\n  \"ram_total_gb\": {:.2},\n  \"ram_test_result\": {},\n  \"disk_bench_seq_read_mb_s\": {:.1},\n  \"disk_bench_seq_write_mb_s\": {:.1},\n  \"gpu_fps\": {:.1},\n  \"peak_cpu_temp_c\": {:.1},\n  \"driver_error_count\": {},\n  \"bitlocker_active\": {},\n  \"double_click_faults\": {},\n  \"smart_report\": {},\n  \"battery_report\": {}\n}}\n",
        json_escape(&stamp_id),
        json_escape(&r.created_at),
        json_escape(&r.customer_name),
        json_escape(&r.technician_name),
        json_escape(&r.device_serial),
        json_escape(&r.notes),
        json_escape(verdict),
        json_escape(grade),
        json_escape(&r.hardware.host_name),
        json_escape(&r.hardware.os_name),
        json_escape(&r.hardware.cpu_brand),
        r.hardware.cpu_threads,
        r.hardware.ram_total_gb,
        json_escape(&r.ram_test_result),
        bench_seq_r,
        bench_seq_w,
        r.pro_diag.gpu_fps,
        r.pro_diag.peak_cpu_temp_c,
        r.pro_diag.driver_error_count,
        r.pro_diag.bitlocker_active,
        r.peripherals.double_click_faults,
        json_escape(clean_report_block(&r.pro_diag.smart_report)),
        json_escape(clean_report_block(&r.pro_diag.battery_report)),
    )
}

pub fn export_report(
    output_dir: &str,
    report: &InspectionReport,
) -> Result<(PathBuf, PathBuf), String> {
    let dir = PathBuf::from(output_dir);
    fs::create_dir_all(&dir).map_err(fmt_err)?;
    let stamp = now_timestamp(true);
    let html_path = dir.join(format!("BienBan_KiemTra_{stamp}.html"));
    let json_path = dir.join(format!("BienBan_KiemTra_{stamp}.json"));

    fs::write(&html_path, render_html_report(report)).map_err(fmt_err)?;
    fs::write(&json_path, render_json_report(report)).map_err(fmt_err)?;
    Ok((html_path, json_path))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use crate::modules::sysinfo_probe::HardwareProbe;

    #[test]
    fn html_report_escapes_script_tags_and_flags_faults() {
        let probe = HardwareProbe::new();
        let rep = InspectionReport {
            created_at: "2026-12-24 01:40".into(),
            customer_name: "<script>alert(1)</script>".into(),
            technician_name: "Tech01".into(),
            device_serial: "SN123".into(),
            notes: "OK".into(),
            hardware: probe.snapshot,
            ram_test_result: "ĐẠT".into(),
            disk_bench: None,
            peripherals: PeripheralSummary {
                keys_tested: 10,
                mouse_left: 5,
                mouse_right: 2,
                mouse_middle: 1,
                double_click_faults: 2,
                peak_polling_hz: 500,
            },
            pro_diag: ProDiagReportSummary::default(),
        };
        let (verdict, _) = compute_verdict(&rep);
        assert!(verdict.contains("LỖI"));
        let html = render_html_report(&rep);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    }

    #[test]
    fn verdict_catches_unhealthy_smart_and_ram_oom_warning() {
        let probe = HardwareProbe::new();
        let mut rep = InspectionReport {
            created_at: "2026-12-24 10:00".into(),
            customer_name: "Test".into(),
            technician_name: "Tech01".into(),
            device_serial: "SN1".into(),
            notes: "".into(),
            hardware: probe.snapshot,
            ram_test_result: "KHÔNG ĐỦ RAM TRỐNG".into(),
            disk_bench: None,
            peripherals: PeripheralSummary {
                keys_tested: 10,
                mouse_left: 2,
                mouse_right: 1,
                mouse_middle: 0,
                double_click_faults: 0,
                peak_polling_hz: 1000,
            },
            pro_diag: ProDiagReportSummary::default(),
        };
        assert!(compute_verdict(&rep).0.contains("CẢNH BÁO"));
        rep.pro_diag.smart_report = "NVMe0 | HealthStatus: Unhealthy".into();
        assert!(compute_verdict(&rep).0.contains("LỖI"));
        let (score, grade, _) = compute_grade_score(&rep);
        assert!(score <= 55);
        assert_eq!(grade, "HẠNG F");
        let html = render_html_report(&rep);
        assert!(html.contains("Mã xác thực SHA-256:"));
        assert!(html.contains("<svg "));

        // Full populated report + export_report to disk (HTML + JSON)
        rep.disk_bench = Some(DiskBenchResult {
            target_dir: "C:\\".into(),
            size_mb: 64,
            seq_write_mb_s: 2500.0,
            seq_read_mb_s: 3200.0,
            rand4k_write_mb_s: 120.0,
            rand4k_write_iops: 30000.0,
            rand4k_read_mb_s: 80.0,
            rand4k_read_iops: 20000.0,
            unbuffered: true,
        });
        rep.pro_diag.cpu_ram_bench = Some(CpuRamBenchResult {
            single_core_score: 1800,
            multi_core_score: 14500,
            ram_bandwidth_gb_s: 42.5,
            ram_latency_ns: 65.0,
            threads_used: 16,
        });
        rep.pro_diag.peak_cpu_temp_c = 92.0;
        rep.pro_diag.driver_error_count = 1;
        rep.pro_diag.bitlocker_active = true;
        rep.pro_diag.gpu_telemetry = GpuTelemetry {
            available: true,
            name: "RTX 4070".into(),
            temp_c: 70.0,
            peak_temp_c: 75.0,
            load_pct: 99,
            power_w: 190.0,
            power_limit_w: 200.0,
            fan_pct: 60,
            vram_used_mb: 4000,
            vram_total_mb: 12288,
            clock_mhz: 2600,
        };
        let tmp = std::env::temp_dir().join(format!("khc_rep_out_{}", std::process::id()));
        let (h_path, j_path) = export_report(&tmp.to_string_lossy(), &rep).unwrap();
        assert!(h_path.is_file() && j_path.is_file());
        let _ = fs::remove_dir_all(&tmp);

        // Clean Grade A report + Grade C minor-fault report + gpu_fps & deep_wmi_report branches
        let mut clean = rep.clone();
        clean.ram_test_result = "ĐẠT 100%".into();
        clean.pro_diag.smart_report = "NVMe0 | OK".into();
        clean.pro_diag.peak_cpu_temp_c = 65.0;
        clean.pro_diag.driver_error_count = 0;
        clean.pro_diag.bitlocker_active = false;
        clean.pro_diag.gpu_telemetry.available = false;
        clean.pro_diag.gpu_fps = 144.0;
        clean.hardware.deep_wmi_report = "Mainboard: B660M".into();
        assert_eq!(compute_verdict(&clean).0, "ĐẠT TIÊU CHUẨN");
        assert_eq!(compute_grade_score(&clean).1, "HẠNG A");
        let html_clean = render_html_report(&clean);
        assert!(html_clean.contains("VGA Stress FPS: 144.0"));
        assert!(html_clean.contains("Mainboard: B660M"));

        let mut grade_c = clean.clone();
        grade_c.pro_diag.peak_cpu_temp_c = 95.0;
        grade_c.pro_diag.driver_error_count = 1;
        grade_c.ram_test_result = "KHÔNG ĐỦ RAM TRỐNG".into();
        assert_eq!(compute_grade_score(&grade_c).1, "HẠNG C");

        let mut ram_fail = clean.clone();
        ram_fail.ram_test_result = "LỖI RAM: 3 lỗi".into();
        assert!(compute_grade_score(&ram_fail).0 <= 60);

        let mut smart_warn = clean.clone();
        smart_warn.pro_diag.smart_report = "NVMe0 | Warning".into();
        assert_eq!(compute_grade_score(&smart_warn).1, "HẠNG B");
        assert!(!format!("{clean:?}").is_empty());
        let json_str = render_json_report(&clean);
        assert!(json_str.contains(&clean.customer_name));
    }
}
