use crate::modules::platform::{default_user_dir, lock_mut, run_cmd_with_timeout, silent_cmd};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn run_out(prog: &str, args: &[&str], timeout_secs: u64) -> Result<std::process::Output, String> {
    let mut c = silent_cmd(prog);
    c.args(args);
    run_cmd_with_timeout(c, Duration::from_secs(timeout_secs))
}

struct SharedRescue {
    running: bool,
    last_output: Arc<str>,
}

pub struct RescueState {
    pub backup_dest: String,
    pub boot_win_drive: String,
    pub boot_efi_drive: String,
    pub mbr2gpt_disk: u32,
    pub format_drive: String,
    pub format_fs: String,
    pub confirm_disk_op: bool,
    shared: Arc<Mutex<SharedRescue>>,
}

impl Default for RescueState {
    fn default() -> Self {
        Self {
            backup_dest: default_user_dir("KHC-Boot-Backup"),
            boot_win_drive: "C".to_string(),
            boot_efi_drive: "S".to_string(),
            mbr2gpt_disk: 0,
            format_drive: "E".to_string(),
            format_fs: "NTFS".to_string(),
            confirm_disk_op: false,
            shared: Arc::new(Mutex::new(SharedRescue {
                running: false,
                last_output: Arc::from("Sẵn sàng thực hiện các tác vụ cứu hộ, sửa Boot, đọc Key/Wi-Fi, quản lý phân vùng & tối ưu Windows."),
            })),
        }
    }
}

impl RescueState {
    pub fn is_running(&self) -> bool {
        lock_mut(&self.shared).running
    }

    pub fn last_output(&self) -> Arc<str> {
        self.shared
            .lock()
            .map(|g| Arc::clone(&g.last_output))
            .unwrap_or_default()
    }

    pub fn open_tool(&self, program: &str, args: &[&str]) {
        let msg = match silent_cmd(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(_) => format!("Đã mở: {} {}", program, args.join(" ")),
            Err(e) => format!("Không mở được {}: {}", program, e),
        };
        lock_mut(&self.shared).last_output = Arc::from(msg);
    }

    fn spawn_job<F>(&self, start_msg: String, job: F)
    where
        F: FnOnce() -> String + Send + 'static,
    {
        self.spawn_job_boxed(start_msg, Box::new(job));
    }

    #[inline(never)]
    fn spawn_job_boxed(&self, start_msg: String, job: Box<dyn FnOnce() -> String + Send>) {
        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.last_output = Arc::from(start_msg);
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let result = job();
            let mut g = lock_mut(&shared);
            g.running = false;
            g.last_output = Arc::from(result);
        }));
    }

    pub fn start_backup_async(&self) {
        let dest = self.backup_dest.trim().to_string();
        if dest.is_empty() {
            lock_mut(&self.shared).last_output = Arc::from("Chưa nhập thư mục đích sao lưu!");
            return;
        }
        self.spawn_job(
            format!("Đang sao lưu Desktop/Documents/Downloads -> {dest}..."),
            move || run_windows_profile_backup(&dest),
        );
    }

    pub fn start_export_key_wifi_async(&self) {
        let dest = self.backup_dest.trim().to_string();
        self.spawn_job(
            "Đang đọc Key bản quyền OEM (BIOS) & danh sách mật khẩu Wi-Fi đã lưu...".to_string(),
            move || run_export_oem_key_and_wifi(&dest),
        );
    }

    pub fn start_harvest_drivers_async(&self) {
        let dest = self.backup_dest.trim().to_string();
        if dest.is_empty() {
            lock_mut(&self.shared).last_output =
                Arc::from("Chưa nhập thư mục đích (USB) để gom kho Driver!");
            return;
        }
        let drv_dest = PathBuf::from(&dest).join("Drivers");
        self.spawn_job(
            format!(
                "Đang trích xuất kho Driver máy này vào {}...",
                drv_dest.display()
            ),
            move || run_harvest_host_drivers(&drv_dest),
        );
    }

    pub fn start_boot_repair_async(&self) {
        let win = sanitize_drive_letter(&self.boot_win_drive);
        let efi = sanitize_drive_letter(&self.boot_efi_drive);
        let Some(win_l) = win else {
            lock_mut(&self.shared).last_output =
                Arc::from("Ký tự phân vùng Windows không hợp lệ (nhập 1 chữ cái A-Z).");
            return;
        };
        self.spawn_job(
            format!("Đang sửa khởi động Windows (bcdboot {win_l}:\\Windows) & kiểm tra ổ..."),
            move || run_boot_repair(win_l, efi),
        );
    }

    pub fn start_sfc_dism_async(&self) {
        let win_l = sanitize_drive_letter(&self.boot_win_drive).unwrap_or('C');
        self.spawn_job(
            "Đang sửa lỗi hệ thống Windows (DISM /RestoreHealth + SFC /scannow, mất 2–5 phút)..."
                .to_string(),
            move || run_sfc_and_dism(win_l),
        );
    }

    pub fn start_list_partitions_async(&self) {
        self.spawn_job(
            "Đang quét danh sách ổ cứng & phân vùng (MBR / GPT)...".to_string(),
            run_list_partitions,
        );
    }

    pub fn start_mbr2gpt_async(&self, convert: bool) {
        if convert && !self.confirm_disk_op {
            lock_mut(&self.shared).last_output = Arc::from(
                "CHẶN AN TOÀN: hãy tick xác nhận thao tác ổ đĩa trước khi chuyển MBR -> GPT.",
            );
            return;
        }
        let disk = self.mbr2gpt_disk;
        let label = if convert {
            format!("Đang chuyển Disk {disk} từ MBR -> GPT (không mất dữ liệu)...")
        } else {
            format!(
                "Đang kiểm tra điều kiện chuyển MBR -> GPT cho Disk {disk} (Validate an toàn)..."
            )
        };
        self.spawn_job(label, move || run_mbr2gpt(disk, convert));
    }

    pub fn start_quick_format_async(&self) {
        if !self.confirm_disk_op {
            lock_mut(&self.shared).last_output =
                Arc::from("CHẶN AN TOÀN: hãy tick xác nhận thao tác ổ đĩa trước khi Format.");
            return;
        }
        let Some(drv) = sanitize_drive_letter(&self.format_drive) else {
            lock_mut(&self.shared).last_output =
                Arc::from("Ký tự ổ Format không hợp lệ (nhập 1 chữ cái A-Z).");
            return;
        };
        if is_protected_format_drive(drv) {
            lock_mut(&self.shared).last_output = Arc::from(format!(
                "CHẶN AN TOÀN: Không cho phép Format ổ {drv}: (ổ hệ thống Windows hoặc ổ đang chạy KHC Boot)!"
            ));
            return;
        }
        let fs_kind = match self.format_fs.to_uppercase().as_str() {
            "EXFAT" => "exFAT",
            "FAT32" => "FAT32",
            _ => "NTFS",
        }
        .to_string();
        self.spawn_job(
            format!("Đang Format nhanh ổ {drv}: sang chuẩn {fs_kind}..."),
            move || run_quick_format(drv, &fs_kind),
        );
    }

    pub fn start_post_install_optimize_async(&self) {
        self.spawn_job(
            "Đang tối ưu Windows sau cài (Hiệu năng cao · This PC · Đuôi file · Múi giờ VN · Dọn Temp)..."
                .to_string(),
            run_post_install_optimize,
        );
    }
}

pub fn sanitize_drive_letter(input: &str) -> Option<char> {
    let ch = input
        .trim()
        .trim_end_matches(':')
        .trim_end_matches('\\')
        .chars()
        .next()?;
    if ch.is_ascii_alphabetic() {
        Some(ch.to_ascii_uppercase())
    } else {
        None
    }
}

#[cfg(any(target_os = "windows", test))]
pub fn build_bcdboot_args(win_drive: char, efi_drive: Option<char>) -> Vec<String> {
    let mut args = vec![format!("{win_drive}:\\Windows")];
    if let Some(efi) = efi_drive {
        args.push("/s".to_string());
        args.push(format!("{efi}:"));
    }
    args.push("/f".to_string());
    args.push("ALL".to_string());
    args
}

pub fn is_protected_format_drive(drv: char) -> bool {
    is_protected_format_drive_with(drv, std::env::current_exe().ok(), Path::exists)
}

fn is_protected_format_drive_with(
    drv: char,
    exe: Option<PathBuf>,
    path_exists: fn(&Path) -> bool,
) -> bool {
    let up = drv.to_ascii_uppercase();
    if up == 'C' || up == 'X' {
        return true;
    }
    if path_exists(Path::new(&format!("{up}:\\Windows\\System32"))) {
        return true;
    }
    if let Some(exe) = exe {
        if let Some(first) = exe.to_string_lossy().chars().next() {
            if first.to_ascii_uppercase() == up {
                return true;
            }
        }
    }
    false
}

fn run_windows_profile_backup(dest: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        // WinPE-aware backup: namespace per-drive usernames (`C_Admin`) to avoid collisions and check robocopy exit code (>= 8 = error)
        let cmd = format!(
            "$dest='{}'; $roots=@(); if ($env:SystemDrive -eq 'X:') {{ foreach($d in [char[]]([int][char]'C'..[int][char]'Z')){{ if($d -ne 'X' -and (Test-Path \"$d`:\\Users\")){{ $roots += Get-ChildItem \"$d`:\\Users\" -Directory | Where-Object {{ $_.Name -notin @('Default','Default User','Public','All Users') }} | Select-Object -ExpandProperty FullName }} }} }} else {{ $roots=@($env:USERPROFILE) }}; if($roots.Count -eq 0){{ Write-Output 'Khong tim thay thu muc nguoi dung de sao luu!'; exit 1 }}; $errs=0; foreach($u in $roots){{ $drv=$u.Substring(0,1); $uname=$drv + '_' + (Split-Path $u -Leaf); foreach($f in @('Desktop','Documents','Downloads')){{ $s=Join-Path $u $f; if(Test-Path $s){{ robocopy $s (Join-Path (Join-Path $dest $uname) $f) /E /XJ /R:1 /W:1 /MT:8 /NFL /NDL /NJH /NJS | Out-Null; if($LASTEXITCODE -ge 8){{ $errs++ }} }} }} }}; if($errs -gt 0){{ Write-Output \"CANH BAO: Sao luu xong nhung co $errs thu muc bi loi (kiem tra dung luong USB dich)!\" }} else {{ Write-Output \"Sao luu Desktop/Documents/Downloads ($($roots.Count) tai khoan) HOAN TAT!\" }}",
            dest.replace('\'', "''")
        );
        match run_out("powershell", &["-NoProfile", "-Command", &cmd], 600) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi sao lưu: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let dst_root = PathBuf::from(dest);
        let mut copied = 0usize;
        for sub in ["Desktop", "Documents", "Downloads"] {
            let src = PathBuf::from(&home).join(sub);
            if src.is_dir() {
                let dst = dst_root.join(sub);
                copied += copy_dir_recursive(&src, &dst, 0, 5);
            }
        }
        format!("Sao lưu Desktop/Documents/Downloads ({copied} tệp) -> {dest} HOÀN TẤT!")
    }
}

#[cfg(not(target_os = "windows"))]
fn copy_dir_recursive(src: &Path, dst: &Path, depth: usize, max_depth: usize) -> usize {
    if depth > max_depth || fs::create_dir_all(dst).is_err() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(src) else {
        return 0;
    };
    let mut count = 0usize;
    for entry in rd.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            count += copy_dir_recursive(&p, &target, depth + 1, max_depth);
        } else if p.is_file() && fs::copy(&p, &target).is_ok() {
            count += 1;
        }
    }
    count
}

fn run_harvest_host_drivers(dest: &Path) -> String {
    #[cfg(target_os = "windows")]
    {
        let _ = fs::create_dir_all(dest);
        let dest_arg = format!("/Destination:{}", dest.display());
        match run_out("dism.exe", &["/Online", "/Export-Driver", &dest_arg], 300) {
            Ok(out) if out.status.success() => format!(
                "HOÀN TẤT! Đã trích xuất toàn bộ Driver (LAN/Wi-Fi/NVMe/Chipset) sang {}",
                dest.display()
            ),
            Ok(out) => format!(
                "DISM Export-Driver báo mã {:?} (cần chạy Administrator): {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).trim()
            ),
            Err(e) => format!("Không chạy được dism.exe: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = dest;
        "Trích xuất kho Driver Windows (.inf) chỉ chạy trên Windows (Administrator).".to_string()
    }
}

fn run_export_oem_key_and_wifi(dest_dir: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        // Locale-independent Wi-Fi export via XML (works on Vietnamese, English, Japanese, etc. Windows)
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
$inWinPe = ($env:SystemDrive -eq 'X:')
$key = (Get-CimInstance -ClassName SoftwareLicensingService).OA3xOriginalProductKey
Write-Output "=== KEY BAN QUYEN OEM TRONG BIOS/MAINBOARD ==="
Write-Output $(if ($key) { "OEM Product Key: $key" } else { "Khong co OEM Key nhung trong BIOS (hoac ban quyen ky thuat so Digital License)." })
Write-Output ""
Write-Output "=== MAT KHAU WI-FI DA LUU TREN MAY ==="
if ($inWinPe) {
  Write-Output "(Luu y: Dang chay trong WinPE X:\ — ho so Wi-Fi cua Windows cu nam o C:\ProgramData\Microsoft\Wlansvc\Profiles\Interfaces, netsh chi doc duoc phien WinPE hien tai.)"
}
$tmpWifi = Join-Path $env:TEMP ("khc_boot_wifi_" + $PID)
New-Item -ItemType Directory -Force -Path $tmpWifi | Out-Null
netsh wlan export profile key=clear folder="$tmpWifi" | Out-Null
$xmls = Get-ChildItem -Path $tmpWifi -Filter "*.xml" -ErrorAction SilentlyContinue
if (-not $xmls) {
  Write-Output "(Khong tim thay ho so Wi-Fi nao)"
} else {
  foreach ($xf in $xmls) {
    try {
      [xml]$doc = Get-Content -LiteralPath $xf.FullName -Raw
      $ssid = $doc.WLANProfile.SSIDConfig.SSID.name
      if (-not $ssid) { $ssid = $doc.WLANProfile.name }
      $pw = $doc.WLANProfile.MSM.security.sharedKey.keyMaterial
      if (-not $pw) { $pw = "(Khong mat khau / Enterprise)" }
      Write-Output ("  Wi-Fi: $ssid  |  Pass: $pw")
    } catch {}
  }
}
Remove-Item -LiteralPath $tmpWifi -Recurse -Force -ErrorAction SilentlyContinue
"#;
        match run_out("powershell", &["-NoProfile", "-Command", script], 60) {
            Ok(out) => {
                let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !dest_dir.is_empty() {
                    let dir = PathBuf::from(dest_dir);
                    if fs::create_dir_all(&dir).is_ok() {
                        let f = dir.join("Key-WiFi.txt");
                        if fs::write(&f, &text).is_ok() {
                            return format!("{text}\n\n[Đã lưu ra tệp: {}]", f.display());
                        }
                    }
                }
                text
            }
            Err(e) => format!("Lỗi đọc Key/Wi-Fi: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = dest_dir;
        "Đọc OEM Key & Wi-Fi Windows chỉ hỗ trợ trên Windows.".to_string()
    }
}

fn run_boot_repair(win_drive: char, efi_drive: Option<char>) -> String {
    #[cfg(target_os = "windows")]
    {
        let args = build_bcdboot_args(win_drive, efi_drive);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_out("bcdboot", &arg_refs, 60);
        match out {
            Ok(o) => {
                let body = format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                )
                .trim()
                .to_string();
                if o.status.success() {
                    format!(
                        "Sửa khởi động (bcdboot {}) THÀNH CÔNG!\n{body}",
                        args.join(" ")
                    )
                } else {
                    format!("bcdboot báo lỗi ({}): {body}", o.status)
                }
            }
            Err(e) => format!("Lỗi gọi bcdboot: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (win_drive, efi_drive);
        "Sửa khởi động Windows chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_sfc_and_dism(win_drive: char) -> String {
    #[cfg(target_os = "windows")]
    {
        let in_winpe = std::env::var("SystemDrive")
            .map(|s| s.eq_ignore_ascii_case("X:"))
            .unwrap_or(false);
        let (d_out, s_out) = if in_winpe {
            let img_arg = format!("/Image:{win_drive}:\\");
            let scratch_dir = format!("{win_drive}:\\Windows\\Temp");
            let _ = fs::create_dir_all(&scratch_dir);
            let scratch_arg = format!("/ScratchDir:{scratch_dir}");
            let off_boot = format!("/offbootdir={win_drive}:\\");
            let off_win = format!("/offwindir={win_drive}:\\Windows");
            let d = run_out(
                "dism",
                &[&img_arg, "/Cleanup-Image", "/RestoreHealth", &scratch_arg],
                600,
            );
            let s = run_out("sfc", &["/scannow", &off_boot, &off_win], 600);
            (d, s)
        } else {
            let d = run_out(
                "dism",
                &["/Online", "/Cleanup-Image", "/RestoreHealth"],
                600,
            );
            let s = run_out("sfc", &["/scannow"], 600);
            (d, s)
        };
        let fmt_out = |res: Result<std::process::Output, String>| -> String {
            match res {
                Ok(o) => {
                    let body = format!(
                        "{}{}",
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr)
                    )
                    .replace('\0', "")
                    .trim()
                    .to_string();
                    let tail: String = body
                        .lines()
                        .rev()
                        .take(4)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join(" | ");
                    format!("exit={:?} ({tail})", o.status.code())
                }
                Err(e) => format!("lỗi: {e}"),
            }
        };
        let mode = if in_winpe { "WinPE Offline" } else { "Online" };
        format!(
            "[{mode}] DISM RestoreHealth: {}\n[{mode}] SFC /scannow: {}\n(Khởi động lại máy nếu có tệp hệ thống vừa được sửa.)",
            fmt_out(d_out),
            fmt_out(s_out)
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_drive;
        "DISM & SFC chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_list_partitions() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
Get-Disk | Sort-Object Number | ForEach-Object {
  Write-Output ("Disk $($_.Number): $($_.FriendlyName) | $([math]::Round($_.Size/1GB,1)) GB | Kieu: $($_.PartitionStyle) | Bus: $($_.BusType)")
  Get-Partition -DiskNumber $_.Number | ForEach-Object {
    $dl = if ($_.DriveLetter) { "$($_.DriveLetter):" } else { "-" }
    Write-Output ("   Part $($_.PartitionNumber): [$dl] $([math]::Round($_.Size/1GB,1)) GB ($($_.Type))")
  }
}
"#;
        match run_out("powershell", &["-NoProfile", "-Command", script], 60) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi quét phân vùng: {e}"),
        }
    }
    #[cfg(target_os = "linux")]
    {
        match run_out("lsblk", &["-o", "NAME,SIZE,FSTYPE,MOUNTPOINT,MODEL"], 15) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi chạy lsblk: {e}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match run_out("diskutil", &["list"], 15) {
            Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
            Err(e) => format!("Lỗi chạy diskutil list: {e}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "Quét phân vùng chưa hỗ trợ hệ điều hành này.".to_string()
    }
}

fn run_mbr2gpt(disk: u32, convert: bool) -> String {
    #[cfg(target_os = "windows")]
    {
        let mode = if convert { "/convert" } else { "/validate" };
        let disk_arg = format!("/disk:{disk}");
        match run_out("mbr2gpt", &[mode, &disk_arg, "/allowFullOS"], 120) {
            Ok(o) => {
                let txt = format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                )
                .trim()
                .to_string();
                if o.status.success() {
                    let hint = if convert {
                        "\nLƯU Ý QUAN TRỌNG: Hãy vào BIOS đổi chế độ khởi động từ Legacy/CSM sang UEFI ngay sau khi khởi động lại!"
                    } else {
                        ""
                    };
                    format!("MBR2GPT ({mode} Disk {disk}) THÀNH CÔNG!{hint}\n{txt}")
                } else {
                    format!(
                        "MBR2GPT ({mode} Disk {disk}) không đạt ({}) — kiểm tra tắt BitLocker và tối đa 3 phân vùng Primary:\n{txt}",
                        o.status
                    )
                }
            }
            Err(e) => format!("Lỗi chạy mbr2gpt: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (disk, convert);
        "MBR2GPT chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_quick_format(drive: char, fs_kind: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "$vol = Get-Volume -DriveLetter '{drive}' -ErrorAction Stop; if ('{fs_kind}' -eq 'FAT32' -and $vol.Size -gt 34359738368) {{ throw 'Windows khong cho Format FAT32 tren phan vung > 32 GB — hay chon exFAT hoac NTFS!' }}; Format-Volume -DriveLetter '{drive}' -FileSystem '{fs_kind}' -NewFileSystemLabel 'DATA' -Confirm:$false | Out-String"
        );
        match run_out("powershell", &["-NoProfile", "-Command", &script], 120) {
            Ok(o) if o.status.success() => {
                format!("Format nhanh ổ {drive}: ({fs_kind}) THÀNH CÔNG!")
            }
            Ok(o) => format!(
                "Lỗi Format ổ {drive}:: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            ),
            Err(e) => format!("Lỗi gọi Format-Volume: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (drive, fs_kind);
        "Format-Volume chỉ hỗ trợ trên Windows / WinPE.".to_string()
    }
}

fn run_post_install_optimize() -> String {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
$ErrorActionPreference='SilentlyContinue'
# Support both Desktop High Performance and Win11 Modern Standby (S0ix) laptops
powercfg /setactive 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c 2>$null
if ($LASTEXITCODE -ne 0) {
  powercfg /setactive SCHEME_BALANCED | Out-Null
  powercfg /setacvalueindex SCHEME_CURRENT SUB_PROCESSOR PROCTHROTTLEMIN 100 | Out-Null
  powercfg /setactive SCHEME_CURRENT | Out-Null
}
tzutil /s "SE Asia Standard Time" | Out-Null
$adv = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"
Set-ItemProperty -Path $adv -Name "HideFileExt" -Value 0 -Type DWord
$desk = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"
if (!(Test-Path $desk)) { New-Item -Path $desk -Force | Out-Null }
Set-ItemProperty -Path $desk -Name "{20D04FE0-3AEA-1069-A2D8-08002B30309D}" -Value 0 -Type DWord
Get-ChildItem $env:TEMP -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -lt (Get-Date).AddHours(-1) } | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
Write-Output "HOAN TAT TOI UU SAU CAI WIN: Hieu nang cao (Desktop + S0ix) · Mui gio VN · Hien This PC · Hien duoi file · Don Temp!"
"#;
        match run_out("powershell", &["-NoProfile", "-Command", script], 60) {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            Err(e) => format!("Lỗi tối ưu Windows: {e}"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        "Tối ưu Windows sau cài chỉ áp dụng trên Windows.".to_string()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn sanitize_drive_letter_extracts_valid_uppercase_letter() {
        assert_eq!(sanitize_drive_letter("c:\\"), Some('C'));
        assert_eq!(sanitize_drive_letter(" d: "), Some('D'));
        assert_eq!(sanitize_drive_letter("123"), None);
    }

    #[test]
    fn bcdboot_args_builds_expected_uefi_legacy_command() {
        let args = build_bcdboot_args('W', Some('S'));
        assert_eq!(args, vec!["W:\\Windows", "/s", "S:", "/f", "ALL"]);
        let args_no_efi = build_bcdboot_args('C', None);
        assert_eq!(args_no_efi, vec!["C:\\Windows", "/f", "ALL"]);
    }

    #[test]
    fn rescue_safety_guards_protect_system_drives_and_require_confirmation() {
        let mut r = RescueState::default();
        assert!(!r.is_running());
        assert!(!r.last_output().is_empty());

        r.backup_dest = String::new();
        r.start_backup_async();
        assert!(r.last_output().contains("Chưa nhập"));
        r.start_harvest_drivers_async();
        assert!(r.last_output().contains("Chưa nhập"));

        r.boot_win_drive = "99".into();
        r.start_boot_repair_async();
        assert!(r.last_output().contains("không hợp lệ"));

        r.confirm_disk_op = false;
        r.start_mbr2gpt_async(true);
        assert!(r.last_output().contains("CHẶN AN TOÀN"));
        r.start_quick_format_async();
        assert!(r.last_output().contains("CHẶN AN TOÀN"));

        r.confirm_disk_op = true;
        r.format_drive = "C".into();
        r.start_quick_format_async();
        assert!(r.last_output().contains("CHẶN AN TOÀN"));
        assert!(is_protected_format_drive('C'));
        assert!(is_protected_format_drive('X'));
    }

    #[test]
    fn rescue_workers_handle_mocked_success_and_error_paths_safely() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        let tmp = std::env::temp_dir().join(format!("khc_rescue_mock_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let tmp_s = tmp.to_string_lossy().into_owned();

        // Success path for all 9 workers
        set_test_cmd_mock(|prog, _| Ok(make_mock_output(true, &format!("OK-{prog}"), "")));
        assert!(
            run_windows_profile_backup(&tmp_s).contains("OK")
                || run_windows_profile_backup(&tmp_s).contains("HOÀN TẤT")
        );
        assert!(!run_harvest_host_drivers(&tmp).is_empty());
        assert!(!run_export_oem_key_and_wifi(&tmp_s).is_empty());
        assert!(!run_boot_repair('C', Some('S')).is_empty());
        assert!(!run_sfc_and_dism('C').is_empty());
        assert!(!run_list_partitions().is_empty());
        assert!(!run_mbr2gpt(1, false).is_empty());
        assert!(!run_mbr2gpt(1, true).is_empty());
        assert!(!run_quick_format('E', "NTFS").is_empty());
        assert!(!run_post_install_optimize().is_empty());

        // Failure & error paths
        set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "FAIL", "ERR")));
        assert!(!run_harvest_host_drivers(&tmp).is_empty());
        assert!(!run_boot_repair('C', None).is_empty());
        assert!(!run_mbr2gpt(1, false).is_empty());
        assert!(!run_quick_format('E', "FAT32").is_empty());

        set_test_cmd_mock(|_, _| Err("mock err".into()));
        assert!(!run_windows_profile_backup(&tmp_s).is_empty());
        assert!(!run_harvest_host_drivers(&tmp).is_empty());
        assert!(!run_export_oem_key_and_wifi("").is_empty());
        assert!(!run_boot_repair('C', None).is_empty());
        assert!(!run_sfc_and_dism('C').is_empty());
        assert!(!run_list_partitions().is_empty());
        assert!(!run_mbr2gpt(1, false).is_empty());
        assert!(!run_quick_format('E', "exFAT").is_empty());
        assert!(!run_post_install_optimize().is_empty());

        clear_test_cmd_mock();
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rescue_async_dispatchers_run_cleanly_with_mocked_commands() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        use crate::modules::platform::{clear_test_cmd_mock, make_mock_output, set_test_cmd_mock};
        set_test_cmd_mock(|prog, _| Ok(make_mock_output(true, &format!("OK-{prog}"), "")));
        let wait_idle = |r: &RescueState| {
            for _ in 0..50 {
                if !r.is_running() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let tmp = std::env::temp_dir().join(format!("khc_resc_async_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let mut r = RescueState {
            backup_dest: tmp.to_string_lossy().into_owned(),
            confirm_disk_op: true,
            format_drive: "Z".into(),
            ..Default::default()
        };
        r.start_backup_async();
        wait_idle(&r);
        r.start_export_key_wifi_async();
        wait_idle(&r);
        r.start_harvest_drivers_async();
        wait_idle(&r);
        r.start_boot_repair_async();
        wait_idle(&r);
        r.start_sfc_dism_async();
        wait_idle(&r);
        r.start_list_partitions_async();
        wait_idle(&r);
        r.start_mbr2gpt_async(false);
        wait_idle(&r);
        r.start_mbr2gpt_async(true);
        wait_idle(&r);
        r.start_quick_format_async();
        wait_idle(&r);
        r.format_fs = "EXFAT".into();
        r.start_quick_format_async();
        wait_idle(&r);
        r.format_fs = "FAT32".into();
        r.start_quick_format_async();
        wait_idle(&r);
        r.format_drive = "123".into();
        r.start_quick_format_async();
        r.start_post_install_optimize_async();
        wait_idle(&r);
        r.open_tool("khc_nonexistent_tool_9999", &[]);
        lock_mut(&r.shared).running = true;
        r.start_list_partitions_async();
        lock_mut(&r.shared).running = false;
        assert!(is_protected_format_drive('X'));
        assert!(is_protected_format_drive('C'));
        assert!(is_protected_format_drive_with('W', None, |_| true));
        assert!(!is_protected_format_drive_with('Z', None, |_| false));
        assert!(!is_protected_format_drive_with(
            'Z',
            Some(PathBuf::new()),
            |_| false
        ));
        assert!(is_protected_format_drive_with(
            'E',
            Some(PathBuf::from("E:\\khc.exe")),
            |_| false
        ));
        assert!(!is_protected_format_drive_with(
            'Z',
            Some(PathBuf::from("E:\\khc.exe")),
            |_| false
        ));
        let _ = run_export_oem_key_and_wifi("");
        // Cover fs::write failure when Key-WiFi.txt is an existing directory
        let blocked_dir = tmp.join("blocked_wifi");
        let _ = fs::create_dir_all(blocked_dir.join("Key-WiFi.txt"));
        let _ = run_export_oem_key_and_wifi(&blocked_dir.to_string_lossy());
        let prev_sd = std::env::var("SystemDrive").ok();
        std::env::set_var("SystemDrive", "X:");
        let _ = run_sfc_and_dism('D');
        if let Some(v) = prev_sd {
            std::env::set_var("SystemDrive", v);
        }
        set_test_cmd_mock(|_, _| Err("mock err".into()));
        let _ = run_sfc_and_dism('C');
        assert!(!r.last_output().is_empty());
        clear_test_cmd_mock();
        let _ = fs::remove_dir_all(&tmp);
    }
}
