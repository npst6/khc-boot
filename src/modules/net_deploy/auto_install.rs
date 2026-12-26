use super::win_deploy::WinDeployProOptions;
#[cfg(target_os = "windows")]
use super::win_deploy::{build_diskpart_uefi_script_with_letters, execute_windows_online_deploy};
use super::PhysicalDiskInfo;
#[cfg(target_os = "windows")]
use crate::modules::platform::{pick_two_free_drive_letters, run_cmd_with_timeout, silent_cmd};
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::time::Duration;

/// Automatically discovered & validated deployment plan for 1-Click Zero-Touch Windows installation.
#[derive(Debug, Clone)]
pub struct AutoInstallPlan {
    pub source_path: String,
    pub source_label: String,
    pub needs_online_esd: bool,
    pub edition_index: u32,
    pub edition_name: String,
    pub target_disk: u32,
    pub target_disk_label: String,
    pub old_win_drive: String,
    pub local_username: String,
}

/// Scores a candidate `.iso` / `.wim` / `.esd` file to identify real Windows 10/11 installers
/// while strictly rejecting WinPE, Rescue ISOs, and Linux ISOs. Returns `0` to reject.
pub fn score_windows_iso_candidate(filename: &str, size_bytes: u64) -> u32 {
    let low = filename.to_ascii_lowercase();
    let is_iso = low.ends_with(".iso");
    let is_wim = low.ends_with(".wim") || low.ends_with(".esd");
    if !is_iso && !is_wim {
        return 0;
    }
    // Reject WinPE / Rescue / Linux / Driver ISOs
    for banned in [
        "winpe",
        "khc-boot",
        "khc_boot",
        "rescue",
        "ubuntu",
        "fedora",
        "debian",
        "arch",
        "kali",
        "virtio",
        "boot.wim",
        "winre.wim",
        "avl",
        "ventoy",
        "memtest",
        "gparted",
    ] {
        if low.contains(banned) {
            return 0;
        }
    }
    // Real Windows 10/11 install images are >= 2.5 GB
    let gb = (size_bytes as f64) / (1024.0 * 1024.0 * 1024.0);
    if gb < 2.5 {
        return 0;
    }
    let mut score = 10u32;
    if low == "install.wim" || low == "install.esd" {
        score += 40;
    }
    if low.contains("win11") || low.contains("windows11") || low.contains("windows_11") {
        score += 50;
    } else if low.contains("win10") || low.contains("windows10") || low.contains("windows_10") {
        score += 35;
    }
    if low.contains("24h2") || low.contains("25h2") || low.contains("26h1") || low.contains("26h2")
    {
        score += 15;
    }
    if low.contains("pro") || low.contains("client") || low.contains("official") {
        score += 10;
    }
    score
}

/// Picks the safest internal physical disk for OS installation:
/// strictly excludes all USB/Boot disks and disks smaller than 40 GB,
/// preferring NVMe/SSD system disks over large secondary HDD data drives.
pub fn pick_best_target_disk(disks: &[PhysicalDiskInfo]) -> Result<&PhysicalDiskInfo, String> {
    let mut candidates: Vec<&PhysicalDiskInfo> = disks
        .iter()
        .filter(|d| !d.is_boot_or_usb && d.size_gb >= 40.0)
        .collect();
    if candidates.is_empty() {
        return Err(
            "CHẶN AN TOÀN: Không tìm thấy ổ cứng nội bộ hợp lệ (≥ 40 GB, không phải USB/Boot) để cài Windows!"
                .to_string(),
        );
    }
    candidates.sort_by(|a, b| {
        let rank = |d: &PhysicalDiskInfo| -> u8 {
            let bus = d.bus_type.to_ascii_uppercase();
            if bus.contains("NVME") {
                0
            } else if bus.contains("SATA") || bus.contains("SSD") || bus.contains("RAID") {
                1
            } else {
                2
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.number.cmp(&b.number))
    });
    Ok(candidates[0])
}

/// Parses `dism /Get-WimInfo` output into `(index, name)` pairs.
pub fn parse_dism_editions(raw: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let mut cur: Option<u32> = None;
    for line in raw.lines() {
        let t = line.trim();
        if let Some(rest) = t
            .strip_prefix("Index :")
            .or_else(|| t.strip_prefix("Index:"))
        {
            cur = rest.trim().parse::<u32>().ok();
        } else if let Some(idx) = cur {
            if let Some(name) = t
                .strip_prefix("Name :")
                .or_else(|| t.strip_prefix("Name:"))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                out.push((idx, name));
                cur = None;
            }
        }
    }
    out
}

/// Automatically selects the best Windows edition index:
/// 1) Matches BIOS OEM edition hint if available (Home Single Language / Home / Pro / Education),
/// 2) Otherwise prefers Windows 11 Pro -> Windows 10 Pro -> any clean Pro (non-N) -> Home -> first entry.
pub fn select_best_windows_edition(
    editions: &[(u32, String)],
    oem_hint: Option<&str>,
) -> (u32, String) {
    if editions.is_empty() {
        return (1, "Windows Default (Index 1)".to_string());
    }
    if let Some(hint) = oem_hint
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
    {
        let needle = if hint.contains("singlelanguage") || hint.contains("single language") {
            Some("single language")
        } else if hint.contains("professional") || hint.contains(" pro") || hint == "pro" {
            Some("pro")
        } else if hint.contains("core") || hint.contains("home") {
            Some("home")
        } else {
            None
        };
        if let Some(n) = needle {
            if let Some(found) = editions.iter().find(|(_, name)| {
                let low = name.to_ascii_lowercase();
                if n == "pro" {
                    low.contains("pro")
                        && !low.contains("pro n")
                        && !low.contains("education")
                        && !low.contains("workstation")
                } else if n == "home" {
                    low.contains("home")
                        && !low.contains("single language")
                        && !low.contains("home n")
                } else {
                    low.contains(n)
                }
            }) {
                return found.clone();
            }
        }
    }
    // Prefer Windows 11 Pro, then Windows 10 Pro, then any clean Pro, then Home
    for matcher in [
        (|l: &str| l == "windows 11 pro") as fn(&str) -> bool,
        |l| {
            l.contains("windows 11 pro")
                && !l.contains("pro n")
                && !l.contains("education")
                && !l.contains("workstation")
        },
        |l| l == "windows 10 pro",
        |l| {
            l.contains("pro")
                && !l.contains("pro n")
                && !l.contains("education")
                && !l.contains("workstation")
        },
        |l| l.contains("home") && !l.contains("home n"),
    ] {
        if let Some(found) = editions
            .iter()
            .find(|(_, name)| matcher(&name.to_ascii_lowercase()))
        {
            return found.clone();
        }
    }
    editions[0].clone()
}

/// Generates a 100% Zero-Touch `Unattend.xml` that skips EVERY OOBE screen (EULA, Region,
/// Keyboard, Network, Microsoft Account, Privacy), creates a local Administrator account,
/// enables AutoLogon, disables Windows 11 24H2 automatic BitLocker encryption, and lands
/// directly on a fresh Windows Desktop with zero user clicks.
pub fn generate_zero_touch_unattend_xml(
    computer_name: &str,
    username: &str,
    disable_bitlocker: bool,
) -> String {
    let clean_pc: String = computer_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(15)
        .collect();
    let final_pc = if clean_pc.is_empty() {
        "KHC-PC".to_string()
    } else {
        clean_pc
    };
    let clean_user: String = username
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(20)
        .collect();
    let final_user = if clean_user.is_empty() {
        "User".to_string()
    } else {
        clean_user
    };
    let bitlocker_block = if disable_bitlocker {
        r#"
    <component name="Microsoft-Windows-SecureStartup-FilterDriver" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <PreventDeviceEncryption>true</PreventDeviceEncryption>
    </component>"#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend">
  <settings pass="specialize">
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <ComputerName>{final_pc}</ComputerName>
      <TimeZone>SE Asia Standard Time</TimeZone>
    </component>{bitlocker_block}
  </settings>
  <settings pass="oobeSystem">
    <component name="Microsoft-Windows-International-Core" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <InputLocale>0409:00000409</InputLocale>
      <SystemLocale>en-US</SystemLocale>
      <UILanguage>en-US</UILanguage>
      <UserLocale>en-US</UserLocale>
    </component>
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <OOBE>
        <HideEULAPage>true</HideEULAPage>
        <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
        <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>
        <HideLocalAccountScreen>true</HideLocalAccountScreen>
        <ProtectYourPC>3</ProtectYourPC>
        <SkipMachineOOBE>true</SkipMachineOOBE>
        <SkipUserOOBE>true</SkipUserOOBE>
      </OOBE>
      <UserAccounts>
        <LocalAccounts>
          <LocalAccount wcm:action="add" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
            <Name>{final_user}</Name>
            <DisplayName>{final_user}</DisplayName>
            <Group>Administrators</Group>
            <Password>
              <Value></Value>
              <PlainText>true</PlainText>
            </Password>
          </LocalAccount>
        </LocalAccounts>
      </UserAccounts>
      <AutoLogon>
        <Enabled>true</Enabled>
        <LogonCount>1</LogonCount>
        <Username>{final_user}</Username>
        <Password>
          <Value></Value>
          <PlainText>true</PlainText>
        </Password>
      </AutoLogon>
    </component>
  </settings>
</unattend>
"#
    )
}

/// Scans a list of root directories (up to depth 2) for the highest-scoring Windows 10/11 installer.
pub fn scan_dirs_for_windows_image(roots: &[PathBuf]) -> Option<(PathBuf, u32)> {
    let mut best: Option<(PathBuf, u32)> = None;
    for root in roots {
        scan_dir_rec(root, 0, 2, &mut best);
    }
    best
}

fn scan_dir_rec(dir: &Path, depth: usize, max_depth: usize, best: &mut Option<(PathBuf, u32)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if p.is_file() {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let sz = ent.metadata().map(|m| m.len()).unwrap_or(0);
            let sc = score_windows_iso_candidate(&name, sz);
            if sc > best.as_ref().map(|(_, b)| *b).unwrap_or(0) {
                *best = Some((p, sc));
            }
        } else if p.is_dir() && depth < max_depth {
            let dname = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            // Skip massive system/hidden folders for instant scanning
            if matches!(
                dname.as_str(),
                "windows"
                    | "program files"
                    | "program files (x86)"
                    | "programdata"
                    | "$recycle.bin"
                    | "system volume information"
                    | "recovery"
            ) {
                continue;
            }
            scan_dir_rec(&p, depth + 1, max_depth, best);
        }
    }
}

/// Detects an existing Windows installation drive (`C:\Windows`, etc.) to harvest drivers from before wiping.
#[cfg(target_os = "windows")]
fn detect_existing_windows_drive() -> String {
    for drv in 'C'..='W' {
        let win = PathBuf::from(format!("{drv}:\\Windows\\System32\\DriverStore"));
        if win.is_dir() {
            return drv.to_string();
        }
    }
    String::new()
}

/// Inspects available disks, searches all drives for a valid Windows 10/11 ISO/WIM/ESD
/// (falling back to official Microsoft Online ESD if none found locally), and builds a complete
/// Zero-Touch Auto-Install plan.
pub fn build_auto_install_plan(
    disks: &[PhysicalDiskInfo],
    local_username: &str,
) -> Result<AutoInstallPlan, String> {
    let target = pick_best_target_disk(disks)?;
    let target_disk_label = format!(
        "Disk {} — {} ({:.1} GB, Bus: {})",
        target.number, target.name, target.size_gb, target.bus_type
    );

    #[cfg(target_os = "windows")]
    let (found_img, old_win_drive) = {
        let mut roots = Vec::new();
        for drv in 'C'..='Z' {
            if drv == 'X' {
                continue;
            }
            let r = PathBuf::from(format!("{drv}:\\"));
            if r.exists() {
                roots.push(r);
            }
        }
        (
            scan_dirs_for_windows_image(&roots),
            detect_existing_windows_drive(),
        )
    };
    #[cfg(not(target_os = "windows"))]
    let (found_img, old_win_drive): (Option<(PathBuf, u32)>, String) = (None, String::new());

    if let Some((img_path, _)) = found_img {
        let src_str = img_path.to_string_lossy().into_owned();
        let raw_info = super::win_deploy::inspect_wim_editions(&src_str);
        let editions = parse_dism_editions(&raw_info);
        let (ed_idx, ed_name) = select_best_windows_edition(&editions, None);
        Ok(AutoInstallPlan {
            source_label: format!("Ảnh Windows cục bộ: {}", img_path.display()),
            source_path: src_str,
            needs_online_esd: false,
            edition_index: ed_idx,
            edition_name: ed_name,
            target_disk: target.number,
            target_disk_label,
            old_win_drive,
            local_username: local_username.trim().to_string(),
        })
    } else {
        Ok(AutoInstallPlan {
            source_path: "https://go.microsoft.com/fwlink/?LinkId=2156292".to_string(),
            source_label:
                "Không thấy ISO cục bộ → Tự tải Windows 11 64-bit ESD chính chủ Microsoft (Online)"
                    .to_string(),
            needs_online_esd: true,
            edition_index: 6,
            edition_name: "Windows 11 Pro (Auto-Detect)".to_string(),
            target_disk: target.number,
            target_disk_label,
            old_win_drive,
            local_username: local_username.trim().to_string(),
        })
    }
}

/// Executes the full 1-Click Zero-Touch Windows installation end-to-end on Windows / WinPE.
#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn execute_one_click_auto_install(
    plan: &AutoInstallPlan,
    auto_reboot: bool,
    log: &dyn Fn(String),
) -> Result<(), String> {
    let mut effective_source = plan.source_path.clone();
    let mut edition_idx = plan.edition_index;

    if plan.needs_online_esd {
        log("[0/6] Không có sẵn ISO trên USB → Đang tự lấy link Windows 11 64-bit ESD chính chủ Microsoft...".to_string());
        let cab_dir = std::env::temp_dir().join("khc_magic_esd");
        let _ = std::fs::create_dir_all(&cab_dir);
        let cab_file = cab_dir.join("products.cab");
        let xml_file = cab_dir.join("products.xml");
        let _ = std::fs::remove_file(&cab_file);
        let _ = std::fs::remove_file(&xml_file);

        let mut c = silent_cmd("curl.exe");
        c.args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "--max-time",
            "60",
            &plan.source_path,
            "-o",
            &cab_file.to_string_lossy(),
        ]);
        let st = run_cmd_with_timeout(c, Duration::from_secs(65))
            .map_err(|e| format!("Lỗi chạy curl.exe tải Microsoft Catalog: {e}"))?
            .status;
        if !st.success() {
            return Err("Không tải được Microsoft Catalog (hãy kết nối Wi-Fi / LAN / USB Tethering trước!).".to_string());
        }
        let mut ex = silent_cmd("expand.exe");
        ex.args([
            &cab_file.to_string_lossy(),
            "-F:products.xml",
            &cab_dir.to_string_lossy(),
        ]);
        let ex_st = run_cmd_with_timeout(ex, Duration::from_secs(30))
            .map_err(|e| format!("Lỗi giải nén products.cab: {e}"))?
            .status;
        if !ex_st.success() {
            return Err("Giải nén Microsoft Products Catalog thất bại!".to_string());
        }
        let xml = std::fs::read_to_string(&xml_file)
            .map_err(|e| format!("Không đọc được products.xml: {e}"))?;
        let (esd_url, _) =
            crate::modules::downloader::extract_ms_esd_from_products_xml(&xml, "x64", "en-us")
                .ok_or_else(|| {
                    "Không tìm thấy link Windows 11 x64 ESD trong Microsoft Catalog!".to_string()
                })?;
        log(format!(
            "  + Đã tìm thấy link ESD chính chủ Microsoft: {esd_url}"
        ));
        effective_source = esd_url;
        edition_idx = 6; // Standard Pro index in Microsoft Consumer ESD
    } else {
        log(format!(
            "[0/6] Đã xác minh ảnh Windows chuẩn: {} · Bản: {} (Index {})",
            plan.source_path, plan.edition_name, edition_idx
        ));
    }

    let (efi_drv, win_drv) = pick_two_free_drive_letters();
    let dp_script = build_diskpart_uefi_script_with_letters(plan.target_disk, efi_drv, win_drv)?;
    let unattend = generate_zero_touch_unattend_xml("KHC-PC", &plan.local_username, true);
    let pro_opts = WinDeployProOptions {
        disable_bitlocker_auto_encrypt: true,
        bypass_win11_reqs: true,
        harvest_old_drivers_drive: plan.old_win_drive.clone(),
        apply_pro_tweaks: true,
        run_post_apps_auto: true,
        app_7zip: true,
        app_vcredist: true,
        app_chrome: true,
        app_firefox: false,
        app_evkey_vn: true,
        app_notepadpp: true,
        app_libreoffice: false,
    };

    let drv_dir = if Path::new("X:\\KHC_Boot\\Drivers").is_dir() {
        "X:\\KHC_Boot\\Drivers"
    } else {
        ""
    };

    execute_windows_online_deploy(
        &effective_source,
        drv_dir,
        &dp_script,
        efi_drv,
        win_drv,
        edition_idx,
        Some(&unattend),
        true,
        &pro_opts,
        log,
    )?;

    if auto_reboot {
        log("[HOÀN TẤT 100%] Windows mới đã sẵn sàng! Máy sẽ tự khởi động lại sau 5 giây để vào thẳng màn hình Desktop mới (hãy rút USB)...".to_string());
        std::thread::sleep(Duration::from_secs(5));
        let mut rb = silent_cmd("wpeutil");
        rb.arg("reboot");
        if run_cmd_with_timeout(rb, Duration::from_secs(10)).is_err() {
            let mut sh = silent_cmd("shutdown");
            sh.args(["/r", "/t", "3"]);
            let _ = run_cmd_with_timeout(sh, Duration::from_secs(10));
        }
    } else {
        log("[HOÀN TẤT 100%] Windows mới đã cài & tối ưu xong! Khởi động lại máy và rút USB để vào thẳng màn hình Desktop mới.".to_string());
    }
    Ok(())
}
