use super::{PhysicalUsbDisk, SharedUsb};
use crate::modules::platform::{lock_mut, run_cmd_with_timeout, silent_cmd};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn run_flash_hybrid_raw_iso(
    disk: &PhysicalUsbDisk,
    iso_path: &Path,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    #[cfg(target_os = "windows")]
    {
        let total_bytes = match fs::metadata(iso_path) {
            Ok(m) if m.len() > 0 => m.len(),
            _ => return "Không đọc được dung lượng tệp ISO!".to_string(),
        };
        let disk_num = disk.disk_number;
        let expected_name = disk.name.replace('\'', "''");
        let min_bytes = ((disk.size_gb * 0.90) * 1073741824.0) as u64;
        let max_bytes = ((disk.size_gb * 1.10) * 1073741824.0).max(1073741824.0) as u64;
        crate::modules::platform::append_app_log(
            "USB_FLASH",
            &format!(
                "Start raw flash ISO={} -> Disk {} ({}, {:.1} GB)",
                iso_path.display(),
                disk_num,
                disk.name,
                disk.size_gb
            ),
        );

        // Step 1 (AUD-02 TOCTOU guard): Re-verify BusType=USB, non-system, FriendlyName & Size right before clean!
        let prep_ps = format!(
            r#"
$ErrorActionPreference = 'Stop'
$d = Get-Disk -Number {disk_num}
if ($d.BusType -ne 'USB' -or $d.IsSystem -or $d.IsBoot) {{
  throw "CHẶN AN TOÀN: Disk {disk_num} không phải USB rời hợp lệ!"
}}
if ('{expected_name}' -ne '' -and $d.FriendlyName -ne '{expected_name}') {{
  throw "CHẶN TOCTOU: Disk {disk_num} đã đổi thiết bị ($($d.FriendlyName) != {expected_name}) — hãy Quét lại USB!"
}}
if ($d.Size -lt {min_bytes} -or $d.Size -gt {max_bytes}) {{
  throw "CHẶN TOCTOU: Dung lượng Disk {disk_num} đã thay đổi — hãy Quét lại USB!"
}}
$dp = Join-Path $env:TEMP "khc_boot_raw_clean_{disk_num}.txt"
@"
select disk {disk_num}
clean
offline disk
attributes disk clear readonly
online disk
exit
"@ | Set-Content -Path $dp -Encoding ASCII
& diskpart.exe /s $dp | Out-Null
if ($LASTEXITCODE -ne 0) {{ throw "diskpart clean thất bại (cần chạy KHC Boot bằng Administrator)!" }}
"#
        );
        let mut prep_cmd = silent_cmd("powershell");
        prep_cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &prep_ps,
        ]);
        match run_cmd_with_timeout(prep_cmd, Duration::from_secs(60)) {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                return format!("Không chuẩn bị được USB Disk {disk_num} để ghi Raw ISO: {err}");
            }
            Err(e) => return format!("Lỗi chạy PowerShell chuẩn bị USB: {e}"),
        }

        // Step 2: Stream ISO raw sectors (1 MiB aligned) directly to \\.\PhysicalDriveN (Rufus DD-mode)
        stream_iso_to_physical_drive(iso_path, disk_num, total_bytes, shared)
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let total_bytes = match fs::metadata(iso_path) {
            Ok(m) if m.len() > 0 => m.len(),
            _ => return "Không đọc được dung lượng tệp ISO!".to_string(),
        };
        let dev_str = disk.letters.trim();
        let valid_dev = if cfg!(target_os = "macos") {
            dev_str.starts_with("/dev/disk")
                && dev_str["/dev/disk".len()..]
                    .chars()
                    .all(|c| c.is_ascii_digit())
                && dev_str != "/dev/disk0"
        } else {
            dev_str.starts_with("/dev/sd")
                && dev_str.len() >= 8
                && dev_str[7..].chars().all(|c| c.is_ascii_lowercase())
        };
        if !valid_dev {
            return format!(
                "CHẶN AN TOÀN: Thiết bị '{dev_str}' không phải ổ USB rời hợp lệ! Hãy bấm Quét lại USB."
            );
        }
        crate::modules::platform::append_app_log(
            "USB_FLASH",
            &format!(
                "Start Unix raw flash ISO={} -> {} ({}, {:.1} GB)",
                iso_path.display(),
                dev_str,
                disk.name,
                disk.size_gb
            ),
        );
        // Unmount mounted partitions cleanly before raw block write
        #[cfg(target_os = "macos")]
        {
            let mut um = silent_cmd("diskutil");
            um.args(["unmountDisk", "force", dev_str]);
            let _ = run_cmd_with_timeout(um, Duration::from_secs(20));
        }
        #[cfg(target_os = "linux")]
        {
            let mut um = silent_cmd("sh");
            um.args(["-c", &format!("umount {dev_str}* 2>/dev/null || true")]);
            let _ = run_cmd_with_timeout(um, Duration::from_secs(20));
        }
        // On macOS, /dev/rdiskN is the unbuffered raw char device (~10x faster than /dev/diskN)
        let write_dev = if cfg!(target_os = "macos") {
            dev_str.replacen("/dev/disk", "/dev/rdisk", 1)
        } else {
            dev_str.to_string()
        };
        let mut src = match fs::File::open(iso_path) {
            Ok(f) => f,
            Err(e) => return format!("Không mở được file ISO: {e}"),
        };
        let mut dst = match fs::OpenOptions::new().write(true).open(&write_dev) {
            Ok(f) => f,
            Err(e) => {
                return format!(
                    "Không mở được {write_dev} để ghi trực tiếp (hãy chạy 'sudo ./khc-boot'): {e}"
                )
            }
        };
        let msg = stream_iso_io(&mut src, &mut dst, disk.disk_number, total_bytes, shared);
        drop(dst);
        drop(src);
        if msg.contains("HOÀN TẤT 100%") {
            if let (Ok(mut s_v), Ok(mut d_v)) =
                (fs::File::open(iso_path), fs::File::open(&write_dev))
            {
                let check_len = (total_bytes as usize).min(4 * 1024 * 1024);
                return match verify_written_head_sha256(&mut s_v, &mut d_v, check_len) {
                    Ok(sha) => format!("{msg} [Read-Back SHA-256 OK: {}..]", &sha[..12]),
                    Err(e) => e,
                };
            }
        }
        msg
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = (disk, iso_path, shared);
        "Nền tảng hiện tại chưa hỗ trợ ghi Raw Hybrid ISO trực tiếp.".to_string()
    }
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn send_disk_ioctl(file: &fs::File, ioctl_code: u32) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            h_device: *mut core::ffi::c_void,
            dw_io_control_code: u32,
            lp_in_buffer: *const core::ffi::c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut core::ffi::c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }
    let mut returned: u32 = 0;
    unsafe {
        let _ = DeviceIoControl(
            file.as_raw_handle(),
            ioctl_code,
            core::ptr::null(),
            0,
            core::ptr::null_mut(),
            0,
            &mut returned,
            core::ptr::null_mut(),
        );
    }
}

/// Core 4Kn-safe (4096-byte aligned) ISO-to-raw-device streaming engine (testable via mock HAL).
pub(super) fn stream_iso_io(
    src: &mut dyn std::io::Read,
    dst: &mut dyn std::io::Write,
    disk_num: u32,
    total_bytes: u64,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    let mut buf = vec![0u8; 1024 * 1024];
    let mut written: u64 = 0;
    let total_mb = total_bytes as f64 / (1024.0 * 1024.0);
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => return format!("Lỗi đọc ISO khi ghi USB: {e}"),
        };
        // Pad final partial read to 4096-byte boundary (AUD-03: valid for BOTH 512e AND 4Kn!)
        let write_len = (n + 4095) & !4095;
        if write_len > n {
            buf[n..write_len].fill(0);
        }
        if let Err(e) = dst.write_all(&buf[..write_len]) {
            return format!(
                "Lỗi ghi sector USB tại {:.1} MB: {e}",
                written as f64 / 1048576.0
            );
        }
        written += n as u64;
        let pct = (written as f64 / total_bytes.max(1) as f64).clamp(0.0, 1.0);
        {
            let mut g = lock_mut(shared);
            g.progress = Some(pct as f32);
            g.status = format!(
                "Đang ghi Raw Hybrid ISO vào Disk {disk_num}: {:.1} / {total_mb:.1} MB ({:.0}%)",
                written as f64 / (1024.0 * 1024.0),
                pct * 100.0
            );
        }
    }
    let _ = dst.flush();
    format!(
        "HOÀN TẤT 100%! Đã ghi Raw Hybrid ISO ({total_mb:.1} MB) vào USB Disk {disk_num} — sẵn sàng boot UEFI & Legacy BIOS!"
    )
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
fn stream_iso_to_physical_drive(
    iso_path: &Path,
    disk_num: u32,
    total_bytes: u64,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    let dev_path = format!(r"\\.\PhysicalDrive{disk_num}");
    stream_iso_to_device(
        iso_path,
        Path::new(&dev_path),
        disk_num,
        total_bytes,
        true,
        shared,
    )
}

/// Reads back the first `max_bytes` (e.g. 4 MiB covering MBR/GPT + El Torito/EFI boot headers)
/// from both the source ISO and the written USB raw device and compares SHA-256 hashes.
/// Detects fake-capacity or dead-flash USB drives whose write-cache reports Ok but reads back zeros.
pub(super) fn verify_written_head_sha256(
    src: &mut dyn std::io::Read,
    dst: &mut dyn std::io::Read,
    max_bytes: usize,
) -> Result<String, String> {
    use crate::modules::updater::Sha256Hasher;
    let mut s_hash = Sha256Hasher::new();
    let mut d_hash = Sha256Hasher::new();
    let mut s_buf = vec![0u8; 64 * 1024];
    let mut d_buf = vec![0u8; 64 * 1024];
    let mut remain = max_bytes;
    while remain > 0 {
        let want = remain.min(s_buf.len());
        let n = src
            .read(&mut s_buf[..want])
            .map_err(|e| format!("Lỗi đọc lại ISO khi kiểm chứng: {e}"))?;
        if n == 0 {
            break;
        }
        s_hash.update(&s_buf[..n]);
        dst.read_exact(&mut d_buf[..n])
            .map_err(|e| format!("Lỗi đọc ngược USB khi kiểm chứng: {e}"))?;
        d_hash.update(&d_buf[..n]);
        remain -= n;
    }
    let sh = s_hash.finalize_hex();
    let dh = d_hash.finalize_hex();
    if sh != dh {
        return Err(format!(
            "CẢNH BÁO USB GIẢ / LỖI FLASH: Read-Back SHA-256 không khớp (ISO={}.. vs USB={}..)!",
            &sh[..12],
            &dh[..12]
        ));
    }
    Ok(sh)
}

#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
pub(super) fn stream_iso_to_device(
    iso_path: &Path,
    dst_path: &Path,
    disk_num: u32,
    total_bytes: u64,
    write_through: bool,
    shared: &Arc<Mutex<SharedUsb>>,
) -> String {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
    const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
    const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
    const IOCTL_DISK_UPDATE_PROPERTIES: u32 = 0x0007_0140;

    let mut src = match fs::File::open(iso_path) {
        Ok(f) => f,
        Err(e) => return format!("Không mở được file ISO: {e}"),
    };
    let mut opts = fs::OpenOptions::new();
    opts.write(true);
    if write_through {
        opts.custom_flags(FILE_FLAG_WRITE_THROUGH);
    } else {
        opts.create(true).truncate(true);
    }
    let mut dst = match opts.open(dst_path) {
        Ok(f) => f,
        Err(e) => {
            return format!(
                "Không mở được {} để ghi trực tiếp (cần chạy Administrator & đóng Explorer): {e}",
                dst_path.display()
            )
        }
    };
    if write_through {
        send_disk_ioctl(&dst, FSCTL_LOCK_VOLUME);
        send_disk_ioctl(&dst, FSCTL_DISMOUNT_VOLUME);
    }
    let msg = stream_iso_io(&mut src, &mut dst, disk_num, total_bytes, shared);
    if write_through {
        send_disk_ioctl(&dst, IOCTL_DISK_UPDATE_PROPERTIES);
    }
    drop(dst);
    drop(src);
    if msg.contains("HOÀN TẤT 100%") {
        if let (Ok(mut s_v), Ok(mut d_v)) = (fs::File::open(iso_path), fs::File::open(dst_path)) {
            let check_len = (total_bytes as usize).min(4 * 1024 * 1024);
            return match verify_written_head_sha256(&mut s_v, &mut d_v, check_len) {
                Ok(sha) => format!("{msg} [Read-Back SHA-256 OK: {}..]", &sha[..12]),
                Err(e) => e,
            };
        }
    }
    msg
}
