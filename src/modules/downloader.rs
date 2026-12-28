use crate::modules::platform::{default_user_dir, lock_mut, open_target, silent_cmd};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadKind {
    DirectUrl,
    MsCatalogEsd,
    OpenBrowser,
}

#[derive(Debug, Clone, Copy)]
pub struct DownloadItem {
    pub name: &'static str,
    pub category: &'static str,
    pub desc: &'static str,
    pub kind: DownloadKind,
    pub url: &'static str,
    pub out_filename: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSearchResult {
    pub name: String,
    pub id: String,
    pub version: String,
}

struct SharedDl {
    running: bool,
    status: String,
    search_results: Vec<AppSearchResult>,
}

/// Curated 1-click post-install apps: `(display_label, winget_id, preset_mask)`.
/// Bitmask: `1` = Chuẩn Máy Khách, `2` = Thay App Mặc Định Win, `4` = Dev & Rust.
pub const POST_INSTALL_APPS: &[(&str, &str, u8)] = &[
    ("NanaZip (Thay giải nén Win)", "M2Team.NanaZip", 3),
    ("Everything (Tìm file <0.1s)", "voidtools.Everything", 3),
    ("SumatraPDF (Đọc PDF 0.1s)", "SumatraPDF.SumatraPDF", 3),
    ("qView (Thay Photos nhẹ)", "jurplel.qView", 3),
    ("Google Chrome", "Google.Chrome", 1),
    ("Zalo PC (Nhắn tin · Gửi file VN)", "VNGCorp.Zalo", 1),
    ("LocalSend (AirDrop Wi-Fi)", "LocalSend.LocalSend", 3),
    ("mpv.net (Thay VLC 4K/HDR)", "mpv.net", 2),
    ("ShareX (Chụp & Quay màn hình)", "ShareX.ShareX", 2),
    (
        "System Informer (TaskMgr Pro)",
        "WinsiderSS.SystemInformer",
        2,
    ),
    ("Microsoft PowerToys", "Microsoft.PowerToys", 2),
    ("HWiNFO64 (Cảm biến chính xác)", "REALiX.HWiNFO", 2),
    ("Fan Control (Thay Fan Xpert)", "Rem0o.FanControl", 2),
    ("OpenRGB (Thay AURA/RGB nặng)", "OpenRGB.OpenRGB", 2),
    ("Git for Windows", "Git.Git", 4),
    ("VS Code", "Microsoft.VisualStudioCode", 4),
    ("Zed Editor (Thuần Rust)", "ZedIndustries.Zed", 4),
    (
        "Rust CLI (rg·fd·bat·eza·yazi)",
        "BurntSushi.ripgrep.MSVC",
        4,
    ),
    ("Tailscale (VPN P2P · 22k★)", "Tailscale.Tailscale", 7),
    ("Bitwarden (Mật khẩu Rust · 17k★)", "Bitwarden.Bitwarden", 3),
    ("Alacritty (Terminal Rust · 58k★)", "Alacritty.Alacritty", 4),
    ("WezTerm (Terminal Rust · 20k★)", "wez.wezterm", 4),
    ("Helix Editor (Thuần Rust · 37k★)", "Helix.Helix", 4),
    ("uv (Python siêu tốc Rust · 50k★)", "astral-sh.uv", 4),
    ("Ruff (Linter Python Rust · 38k★)", "astral-sh.ruff", 4),
    ("Bottom / btm (Theo dõi Rust · 11k★)", "Clement.bottom", 6),
    ("Zoxide (Nhảy thư mục Rust · 26k★)", "ajeetdsouza.zoxide", 4),
];

/// Curated Vietnamese, accounting/tax & multi-profession catalog: `(name, winget_id_or_url, keywords)`.
pub const VN_PRO_CATALOG: &[(&str, &str, &str)] = &[
    (
        "Zalo PC (Nhắn tin · Gửi file VN)",
        "VNGCorp.Zalo",
        "vn zalo chat nhan tin van phong ke toan",
    ),
    (
        "EVKey (Gõ tiếng Việt chuẩn · GitHub)",
        "https://github.com/lamquangminh/EVKey/releases/latest",
        "vn evkey unikey go tieng viet van phong ke toan",
    ),
    (
        "UniKey (Bộ gõ tiếng Việt chính chủ)",
        "https://www.unikey.org/download.html",
        "vn unikey evkey go tieng viet van phong ke toan",
    ),
    (
        "Cốc Cốc (Trình duyệt VN)",
        "CocCoc.CocCoc",
        "vn coccoc trinh duyet browser",
    ),
    (
        "Telegram Desktop",
        "Telegram.TelegramDesktop",
        "vn telegram chat nhan tin",
    ),
    (
        "Zoom Workplace (Họp & Dạy học)",
        "Zoom.Zoom",
        "vn zoom hop day hoc van phong",
    ),
    (
        "LibreOffice (Word · Excel · Slide mở)",
        "TheDocumentFoundation.LibreOffice",
        "vn van phong office word excel ke toan nghe",
    ),
    (
        "ONLYOFFICE (Tương thích Office cao)",
        "ONLYOFFICE.DesktopEditors",
        "vn van phong office word excel ke toan nghe",
    ),
    (
        "PDF24 Creator (Ghép · Ký · Nén PDF)",
        "geeksoftwareGmbH.PDF24Creator",
        "vn pdf van phong ke toan ky so nghe",
    ),
    (
        "HTKK (Hỗ trợ kê khai thuế · Tổng cục Thuế)",
        "https://thuedientu.gdt.gov.vn/",
        "vn ke toan thue htkk etax hoa don",
    ),
    (
        "iTaxViewer (Đọc tờ khai thuế XML · TCT)",
        "https://thuedientu.gdt.gov.vn/",
        "vn ke toan thue itax itaxviewer xml",
    ),
    (
        "MISA AMIS / SME (Kế toán doanh nghiệp)",
        "https://www.misa.vn/tai-phan-mem/",
        "vn ke toan misa hoa don thue",
    ),
    (
        "Java Runtime (Temurin 8 · Ký số thuế)",
        "EclipseAdoptium.Temurin.8.JRE",
        "vn ke toan thue java ky so esigner",
    ),
    (
        "Blender (Thiết kế 3D & Render mở)",
        "BlenderFoundation.Blender",
        "thiet ke do hoa 3d kien truc nghe",
    ),
    (
        "GIMP (Chỉnh sửa ảnh mã nguồn mở)",
        "GIMP.GIMP",
        "thiet ke do hoa anh nghe",
    ),
    (
        "Inkscape (Thiết kế Vector & Logo mở)",
        "Inkscape.Inkscape",
        "thiet ke do hoa vector logo nghe",
    ),
    (
        "Krita (Vẽ minh họa & Digital Art)",
        "KDE.Krita",
        "thiet ke do hoa ve tranh nghe",
    ),
    (
        "OBS Studio (Quay màn hình & Livestream)",
        "OBSProject.OBSStudio",
        "video quay man hinh day hoc nghe",
    ),
    (
        "Audacity (Thu & Xử lý âm thanh)",
        "Audacity.Audacity",
        "am thanh audio video nghe",
    ),
    (
        "HandBrake (Chuyển đổi & Nén Video)",
        "HandBrake.HandBrake",
        "video nen video nghe",
    ),
    (
        "FreeCAD (Thiết kế cơ khí CAD 3D mở)",
        "FreeCAD.FreeCAD",
        "ky thuat cad co khi thiet ke nghe",
    ),
    (
        "KiCad (Thiết kế mạch điện tử PCB mở)",
        "KiCad.KiCad",
        "ky thuat dien tu pcb cad nghe",
    ),
    (
        "Obsidian (Ghi chú & Quản lý tri thức)",
        "Obsidian.Obsidian",
        "hoc tap ghi chu van phong nghe",
    ),
    (
        "Anki (Thẻ ghi nhớ học ngoại ngữ)",
        "Anki.Anki",
        "hoc tap ngoai ngu day hoc nghe",
    ),
    (
        "Zotero (Quản lý tài liệu nghiên cứu)",
        "DigitalScholar.Zotero",
        "hoc tap nghien cuu khoa hoc nghe",
    ),
    (
        "Calibre (Quản lý & Đọc sách điện tử)",
        "calibre.calibre",
        "hoc tap sach ebook nghe",
    ),
];

/// Folds Vietnamese accented characters to lowercase ASCII for accent-insensitive search.
pub fn fold_vi_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ' | 'ầ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ' | 'Ặ'
            | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'đ' | 'Đ' => 'd',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' | 'É' | 'È' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ' | 'ờ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ' | 'Ỗ' | 'Ộ'
            | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'Ú' | 'Ù' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            c => c.to_ascii_lowercase(),
        };
        out.push(mapped);
    }
    out
}

/// Searches the built-in Vietnamese, accounting/tax & multi-profession catalog (supports Vietnamese accents).
pub fn search_vn_pro_catalog(query: &str) -> Vec<AppSearchResult> {
    let q_fold = fold_vi_ascii(query.trim());
    let terms: Vec<&str> = q_fold
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &(name, id, kw) in VN_PRO_CATALOG {
        let hay = format!("{} {} {}", fold_vi_ascii(name), id.to_ascii_lowercase(), kw);
        if terms.iter().all(|t| hay.contains(t)) {
            out.push(AppSearchResult {
                name: name.to_string(),
                id: id.to_string(),
                version: if id.starts_with("https://") {
                    "Chính chủ".to_string()
                } else {
                    "Winget".to_string()
                },
            });
        }
    }
    out
}

pub struct DownloaderState {
    pub save_dir: String,
    pub custom_url: String,
    pub custom_filename: String,
    pub app_search_query: String,
    pub items: &'static [DownloadItem],
    pub app_selected: Vec<bool>,
    shared: Arc<Mutex<SharedDl>>,
}

/// Parses `winget search` table output into `(name, id, version)` entries (skips progress spinners).
#[cfg(any(target_os = "windows", test))]
pub fn parse_winget_search_output(raw: &str) -> Vec<AppSearchResult> {
    let mut out = Vec::new();
    let mut after_sep = false;
    for raw_line in raw.lines() {
        let line = raw_line.rsplit('\r').next().unwrap_or(raw_line).trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !after_sep {
            if trimmed.len() >= 10 && trimmed.chars().all(|c| c == '-') {
                after_sep = true;
            }
            continue;
        }
        // Split by >= 2 spaces (winget aligns columns with multiple spaces)
        let cols: Vec<&str> = line
            .split("  ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if cols.len() < 2 {
            continue;
        }
        let name = cols[0].to_string();
        let id = cols[1].to_string();
        let ver = cols.get(2).copied().unwrap_or("");
        let src = cols.last().copied().filter(|&s| s != ver && s != id);
        let version = match src {
            Some(s) if !ver.is_empty() => format!("{ver} · {s}"),
            Some(s) => s.to_string(),
            None => ver.to_string(),
        };
        if id.len() >= 2
            && !id.contains(' ')
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        {
            out.push(AppSearchResult { name, id, version });
            if out.len() >= 25 {
                break;
            }
        }
    }
    out
}

/// Parses macOS `brew search` or Linux `apt-cache search` output into `AppSearchResult` entries.
#[cfg(any(not(target_os = "windows"), test))]
pub fn parse_unix_search_output(raw: &str, is_macos: bool) -> Vec<AppSearchResult> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("==>") {
            continue;
        }
        if is_macos {
            for tok in t.split_whitespace() {
                if tok
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '@' | '.' | '/'))
                {
                    out.push(AppSearchResult {
                        name: tok.to_string(),
                        id: tok.to_string(),
                        version: "brew".to_string(),
                    });
                    if out.len() >= 25 {
                        return out;
                    }
                }
            }
        } else if let Some((pkg, desc)) = t.split_once(" - ") {
            let id = pkg.trim();
            if !id.is_empty() && !id.contains(' ') {
                out.push(AppSearchResult {
                    name: desc.trim().chars().take(48).collect(),
                    id: id.to_string(),
                    version: "apt".to_string(),
                });
                if out.len() >= 25 {
                    break;
                }
            }
        }
    }
    out
}

/// Builds a self-elevating (1-click UAC) PowerShell script that bootstraps `winget` on fresh Windows
/// and silently installs the latest official version of each requested `winget` package ID.
#[cfg(any(target_os = "windows", test))]
pub fn build_silent_winget_script(ids: &[&str]) -> Result<String, String> {
    if ids.is_empty() {
        return Err("Hãy tick chọn ít nhất 1 ứng dụng cần cài.".into());
    }
    let quoted_ids: Vec<String> = ids
        .iter()
        .filter(|id| {
            !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        })
        .map(|id| format!("'{id}'"))
        .collect();
    if quoted_ids.is_empty() {
        return Err("Danh sách mã gói winget không hợp lệ.".into());
    }
    Ok(format!(
        "$ErrorActionPreference='Continue'\r\n\
         $isAdm = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)\r\n\
         if (-not $isAdm) {{\r\n\
           Start-Process powershell -Verb RunAs -Wait -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',\"`\"$PSCommandPath`\"\")\r\n\
           exit $LASTEXITCODE\r\n\
         }}\r\n\
         if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {{\r\n\
           Write-Output '[KHC] Dang cai Microsoft App Installer (winget)...'\r\n\
           $pkg = Join-Path $env:TEMP 'khc_winget.msixbundle'\r\n\
           Invoke-WebRequest -UseBasicParsing -Uri 'https://aka.ms/getwinget' -OutFile $pkg\r\n\
           Add-AppxPackage -Path $pkg -ErrorAction SilentlyContinue\r\n\
           Remove-Item $pkg -Force -ErrorAction SilentlyContinue\r\n\
         }}\r\n\
         $ids = @({})\r\n\
         $ok = 0\r\n\
         foreach ($id in $ids) {{\r\n\
           Write-Output \"[KHC] Dang tai & cai ban moi nhat: $id ...\"\r\n\
           winget install --id $id -e --silent --accept-package-agreements --accept-source-agreements --force | Out-Null\r\n\
           if ($LASTEXITCODE -eq 0 -or $LASTEXITCODE -eq -1978335189) {{ $ok++ }}\r\n\
         }}\r\n\
         Write-Output \"HOAN TAT: $ok/$($ids.Count) app da cai/cap nhat ban moi nhat!\"\r\n",
        quoted_ids.join(",")
    ))
}

/// Builds a PowerShell script to download latest official installers offline into `dest_dir` via `winget download`.
pub fn build_offline_winget_download_script(
    ids: &[&str],
    dest_dir: &str,
) -> Result<String, String> {
    if ids.is_empty() {
        return Err("Hãy tick chọn ít nhất 1 ứng dụng cần tải offline.".into());
    }
    let dir = dest_dir.trim();
    if dir.is_empty() {
        return Err("Thư mục lưu KHC-Toolbox\\Installers không hợp lệ.".into());
    }
    let quoted: Vec<String> = ids
        .iter()
        .filter(|id| {
            !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        })
        .map(|id| format!("'{id}'"))
        .collect();
    let dq = crate::modules::platform::ps_escape_single_quoted(dir);
    Ok(format!(
        "$ErrorActionPreference='Continue'\r\n\
         $dest='{dq}'; New-Item -ItemType Directory -Force -Path $dest | Out-Null\r\n\
         $ids=@({}); $ok=0\r\n\
         foreach($id in $ids){{\r\n\
           winget download --id $id -e -d $dest --accept-package-agreements --accept-source-agreements | Out-Null\r\n\
           if($LASTEXITCODE -eq 0){{ $ok++ }}\r\n\
         }}\r\n\
         Write-Output \"HOAN TAT: Da tai $ok/$($ids.Count) bo cai offline vao $dest\"\r\n",
        quoted.join(",")
    ))
}

/// Builds a self-elevating script that silently installs all `.msi`, `.msix`, `.msixbundle` and `.exe`
/// files inside `installers_dir`.
pub fn build_install_local_folder_script(installers_dir: &str) -> Result<String, String> {
    let dir = installers_dir.trim();
    if dir.is_empty() {
        return Err("Thư mục Installers trống.".into());
    }
    let dq = crate::modules::platform::ps_escape_single_quoted(dir);
    Ok(format!(
        "$ErrorActionPreference='Continue'\r\n\
         $isAdm = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)\r\n\
         if (-not $isAdm) {{\r\n\
           Start-Process powershell -Verb RunAs -Wait -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',\"`\"$PSCommandPath`\"\")\r\n\
           exit $LASTEXITCODE\r\n\
         }}\r\n\
         $dir='{dq}'; $ok=0; $files=Get-ChildItem -Path $dir -File -ErrorAction SilentlyContinue | Where-Object {{ $_.Extension -match '^\\.(msi|msix|msixbundle|exe)$' }}\r\n\
         foreach($f in $files){{\r\n\
           $ext=$f.Extension.ToLower()\r\n\
           if($ext -eq '.msi'){{ Start-Process msiexec.exe -Wait -ArgumentList @('/i',\"`\"$($f.FullName)`\"\",'/qn','/norestart'); $ok++ }}\r\n\
           elseif($ext -eq '.msix' -or $ext -eq '.msixbundle'){{ Add-AppxPackage -Path $f.FullName -ErrorAction SilentlyContinue; $ok++ }}\r\n\
           else{{\r\n\
             $hdr=[System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($f.FullName)[0..([Math]::Min(131071,($f.Length-1)))])\r\n\
             $arg = if($hdr -match 'Inno Setup'){{ '/VERYSILENT /NORESTART' }} elseif($hdr -match 'Nullsoft'){{ '/S' }} elseif($hdr -match 'WiX|Burn'){{ '/quiet /norestart' }} else{{ '/S' }}\r\n\
             Start-Process -FilePath $f.FullName -Wait -ArgumentList $arg; $ok++\r\n\
           }}\r\n\
         }}\r\n\
         Write-Output \"HOAN TAT: Da xu ly $ok bo cai trong $dir\"\r\n"
    ))
}

/// Builds a self-elevating 1-click script to silently upgrade all installed Windows apps via `winget upgrade --all`.
#[cfg(any(target_os = "windows", test))]
pub fn build_upgrade_all_apps_script() -> String {
    "$ErrorActionPreference='Continue'\r\n\
     $isAdm = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)\r\n\
     if (-not $isAdm) {\r\n\
       Start-Process powershell -Verb RunAs -Wait -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',\"`\"$PSCommandPath`\"\")\r\n\
       exit $LASTEXITCODE\r\n\
     }\r\n\
     winget upgrade --all --silent --accept-package-agreements --accept-source-agreements | Out-Null\r\n\
     Write-Output 'HOAN TAT: Da cap nhat toan bo ung dung len ban moi nhat!'\r\n"
        .to_string()
}

/// Maps selected `winget` package IDs to native macOS (`brew`) or Linux (`apt`/`pacman`/`dnf`) commands.
#[cfg(any(not(target_os = "windows"), test))]
pub fn build_unix_batch_install_sh(ids: &[&str], is_macos: bool) -> String {
    let mut pkgs: Vec<&str> = Vec::new();
    for &id in ids {
        let mapped = match (is_macos, id) {
            (true, "Google.Chrome") => Some("--cask google-chrome"),
            (true, "RustDesk.RustDesk") => Some("--cask rustdesk"),
            (true, "LocalSend.LocalSend") => Some("--cask localsend"),
            (true, "Microsoft.VisualStudioCode") => Some("--cask visual-studio-code"),
            (true, "ZedIndustries.Zed") => Some("--cask zed"),
            (true, "jurplel.qView") => Some("--cask qview"),
            (true, "mpv.net") => Some("mpv"),
            (_, "Git.Git") => Some("git"),
            (_, "BurntSushi.ripgrep.MSVC") => Some("ripgrep"),
            (_, "sharkdp.fd") => Some("fd"),
            (_, "sharkdp.bat") => Some("bat"),
            (_, "eza-community.eza") => Some("eza"),
            (_, "sxyazi.yazi") => Some("yazi"),
            (_, "Starship.Starship") => Some("starship"),
            (true, "Tailscale.Tailscale") => Some("--cask tailscale"),
            (false, "Tailscale.Tailscale") => Some("tailscale"),
            (true, "Bitwarden.Bitwarden") => Some("--cask bitwarden"),
            (true, "Alacritty.Alacritty") => Some("--cask alacritty"),
            (false, "Alacritty.Alacritty") => Some("alacritty"),
            (true, "wez.wezterm") => Some("--cask wezterm"),
            (_, "Helix.Helix") => Some("helix"),
            (true, "astral-sh.uv") => Some("uv"),
            (true, "astral-sh.ruff") => Some("ruff"),
            (true, "Clement.bottom") => Some("bottom"),
            (_, "ajeetdsouza.zoxide") => Some("zoxide"),
            (false, "mpv.net") => Some("mpv"),
            _ => None,
        };
        if let Some(m) = mapped {
            pkgs.push(m);
        }
    }
    if pkgs.is_empty() {
        return "echo 'Khong co goi tuong duong tren he dieu hanh nay.'".to_string();
    }
    if is_macos {
        format!("brew install {}", pkgs.join(" "))
    } else {
        let joined = pkgs.join(" ");
        format!(
            "if command -v apt-get >/dev/null; then pkexec sh -c 'apt-get update && apt-get install -y {joined}'; \
             elif command -v dnf >/dev/null; then pkexec dnf install -y {joined}; \
             elif command -v pacman >/dev/null; then pkexec pacman -S --noconfirm {joined}; \
             else echo 'Hay cai thu cong: {joined}'; fi"
        )
    }
}

/// Detects whether a destination path points inside the 512 MB WinPE RAM disk (`X:\`).
pub fn is_winpe_ramdisk_path(path: &str) -> bool {
    let t = path.trim();
    t.len() >= 2 && t.as_bytes()[0].eq_ignore_ascii_case(&b'x') && t.as_bytes()[1] == b':'
}

/// Pure-Rust parser for Microsoft's official `products.xml` (inside the MCT `.cab` catalog).
/// Extracts `(esd_url, sha1_or_empty)` matching the requested architecture (e.g. `x64`) and
/// language code (e.g. `en-us`), preferring Consumer/Client Retail editions.
pub fn extract_ms_esd_from_products_xml(
    xml: &str,
    arch: &str,
    lang: &str,
) -> Option<(String, String)> {
    let arch_l = arch.to_ascii_lowercase();
    let lang_l = lang.to_ascii_lowercase();
    let mut fallback: Option<(String, String)> = None;
    let mut rest = xml;
    while let Some(start) = rest.find("<File ") {
        let after = &rest[start..];
        let Some(end) = after.find("</File>") else {
            break;
        };
        let block = &after[..end + 7];
        rest = &after[end + 7..];

        let file_arch = xml_tag_text(block, "Architecture").unwrap_or_default();
        let file_lang = xml_tag_text(block, "LanguageCode").unwrap_or_default();
        let file_path = xml_tag_text(block, "FilePath").unwrap_or_default();
        let sha1 = xml_tag_text(block, "Sha1").unwrap_or_default();

        if !file_arch.eq_ignore_ascii_case(&arch_l)
            || !file_path.to_ascii_lowercase().ends_with(".esd")
            || !(file_path.starts_with("https://") || file_path.starts_with("http://"))
        {
            continue;
        }
        if file_lang.eq_ignore_ascii_case(&lang_l) {
            if block.to_ascii_lowercase().contains("clientconsumer") {
                return Some((file_path, sha1));
            }
            if fallback.is_none() {
                fallback = Some((file_path, sha1));
            }
        }
    }
    fallback
}

fn xml_tag_text(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = block.find(&open)? + open.len();
    let e = block[s..].find(&close)?;
    Some(block[s..s + e].trim().to_string())
}

fn default_safe_download_dir() -> String {
    let candidate = default_user_dir("KHC Boot-ISOs");
    #[cfg(target_os = "windows")]
    if is_winpe_ramdisk_path(&candidate) {
        // In WinPE, X:\ is a 512 MB RAM disk — pick the first real fixed drive (D:\..C:\) instead.
        for drv in ['D', 'E', 'C', 'F', 'G'] {
            let root = format!("{drv}:\\");
            if std::path::Path::new(&root).exists() {
                return format!("{drv}:\\KHC-Boot-ISOs");
            }
        }
    }
    candidate
}

const DEFAULT_DOWNLOAD_ITEMS: &[DownloadItem] = &[
            DownloadItem {
                name: "KHC-Boot-Live.iso (Linux Rescue Secure Boot — Tải trực tiếp)",
                category: "Bộ công cụ Đa nền tảng",
                desc: "Tải trực tiếp ISO cứu hộ Linux Kernel 6.12 LTS (<900 MB, chạy được ngay trong WinPE)",
                kind: DownloadKind::DirectUrl,
                url: "https://github.com/npst6/khc-boot/releases/latest/download/KHC-Boot-Live.iso",
                out_filename: "KHC-Boot-Live.iso",
            },
            DownloadItem {
                name: "KHC Boot – Tải bản đa nền tảng (Windows / Linux / macOS)",
                category: "Bộ công cụ Đa nền tảng",
                desc: "Mở trang phát hành chính thức tải bản Windows (.exe), Linux (x64) và macOS",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/npst6/khc-boot/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Windows 11 64-bit ESD Chính chủ Microsoft (Tải trực tiếp trong WinPE!)",
                category: "Hệ điều hành Windows & Office",
                desc: "Tự lấy link Microsoft Products Catalog & tải install.esd x64 (en-US) — KHÔNG cần trình duyệt, có Resume",
                kind: DownloadKind::MsCatalogEsd,
                url: "https://go.microsoft.com/fwlink/?LinkId=2156292",
                out_filename: "Win11_x64_Official.esd",
            },
            DownloadItem {
                name: "Windows 10 64-bit ESD Chính chủ Microsoft (Tải trực tiếp trong WinPE!)",
                category: "Hệ điều hành Windows & Office",
                desc: "Tự lấy link Microsoft Products Catalog & tải install.esd x64 (en-US) — KHÔNG cần trình duyệt, có Resume",
                kind: DownloadKind::MsCatalogEsd,
                url: "https://go.microsoft.com/fwlink/?LinkId=841361",
                out_filename: "Win10_x64_Official.esd",
            },
            DownloadItem {
                name: "Windows 11 Media Creation Tool (Chính chủ Microsoft)",
                category: "Hệ điều hành Windows & Office",
                desc: "Tải trực tiếp công cụ tạo ISO / USB Windows 11 chính chủ",
                kind: DownloadKind::DirectUrl,
                url: "https://go.microsoft.com/fwlink/?linkid=2156295",
                out_filename: "MediaCreationTool_Win11.exe",
            },
            DownloadItem {
                name: "Windows 11 ISO (Trang tải chính chủ Microsoft)",
                category: "Hệ điều hành Windows & Office",
                desc: "Mở trang tải bộ cài Windows 11 64-bit trực tiếp từ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.microsoft.com/software-download/windows11",
                out_filename: "",
            },
            DownloadItem {
                name: "Windows 10 ISO (Trang tải chính chủ Microsoft)",
                category: "Hệ điều hành Windows & Office",
                desc: "Mở trang tải bộ cài Windows 10 trực tiếp từ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.microsoft.com/software-download/windows10",
                out_filename: "",
            },
            DownloadItem {
                name: "Microsoft Office Deployment Tool (Chính chủ MS)",
                category: "Hệ điều hành Windows & Office",
                desc: "Mở trang tải bộ cài Office chính chủ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.microsoft.com/en-us/download/details.aspx?id=49117",
                out_filename: "",
            },
            DownloadItem {
                name: "Ubuntu 24.04 LTS Desktop (Trang tải chính chủ)",
                category: "Hệ điều hành Linux",
                desc:
                    "Mở trang tải bản cài đặt Ubuntu 24.04 LTS 64-bit mới nhất (không bị lỗi 404)",
                kind: DownloadKind::OpenBrowser,
                url: "https://ubuntu.com/download/desktop",
                out_filename: "",
            },
            DownloadItem {
                name: "Fedora Workstation (Trang tải chính chủ)",
                category: "Hệ điều hành Linux",
                desc: "Mở trang tải ISO Fedora Workstation 64-bit chính chủ",
                kind: DownloadKind::OpenBrowser,
                url: "https://fedoraproject.org/workstation/download",
                out_filename: "",
            },
            DownloadItem {
                name: "Microsoft Safety Scanner (MSERT 64-bit — Quét Virus Offline)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Tải trực tiếp công cụ diệt virus chính chủ Microsoft (chạy độc lập, không cần cài đặt)",
                kind: DownloadKind::DirectUrl,
                url: "https://go.microsoft.com/fwlink/?LinkId=212732",
                out_filename: "msert_x64.exe",
            },
            DownloadItem {
                name: "Intel VMD / RST Storage Driver (Chính chủ Intel Gen 11–14+)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang tải driver Intel VMD/RST để bơm vào WinPE / sửa lỗi không nhận ổ NVMe",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.intel.com/content/www/us/en/download/720755/intel-rapid-storage-technology-driver-installation-software-with-intel-optane-memory-11th-up-to-13th-gen-platforms.html",
                out_filename: "",
            },
            DownloadItem {
                name: "VirtIO-Win Stable Drivers ISO (Tải trực tiếp trong WinPE)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Tải trực tiếp bộ driver ổ cứng & mạng VirtIO (.iso) cho máy ảo KVM / Proxmox",
                kind: DownloadKind::DirectUrl,
                url: "https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/stable-virtio/virtio-win.iso",
                out_filename: "virtio-win.iso",
            },
            DownloadItem {
                name: "RustDesk Portable (Điều khiển từ xa Mã Nguồn Mở — 100% Open-Source)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang phát hành chính thức RustDesk (chạy được trong Windows & WinPE, 100% open-source)",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/rustdesk/rustdesk/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "AMD Chipset & NVMe/RAID Storage Drivers (Chính chủ AMD)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang tải driver AMD RAID/NVMe & Chipset chính thức cho dòng Ryzen/AM4/AM5",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.amd.com/en/support/download/drivers.html",
                out_filename: "",
            },
            DownloadItem {
                name: "Realtek PCIe/USB Ethernet & Wi-Fi Drivers (Chính chủ Realtek)",
                category: "Cứu hộ & Driver Chính chủ",
                desc: "Mở trang tải driver mạng LAN 1G/2.5G/5G & Wi-Fi chính chủ Realtek cho WinPE",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.realtek.com/Download/Index?cate_id=194",
                out_filename: "",
            },
            DownloadItem {
                name: "TailRemote (~0.5 MB · C11 WebRTC — Điều khiển từ xa qua Trình duyệt & Tailscale)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Host siêu gọn 0.5 MB (không cần app điều khiển, mở trình duyệt hoặc quét QR qua LAN/Tailscale)",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/LewisOrton/tailremote/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Tailscale (>22k★ · WireGuard Mesh VPN — Mạng LAN ảo P2P 0 cấu hình)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Kết nối bảo mật các máy tính/điện thoại như cùng mạng LAN để dùng TailRemote, SSH, SMB từ xa",
                kind: DownloadKind::OpenBrowser,
                url: "https://tailscale.com/download",
                out_filename: "",
            },
            DownloadItem {
                name: "Zed Editor (>55k★ Rust — Trình soạn thảo code thuần Rust mượt 120 FPS)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "IDE/Editor thế hệ mới viết 100% bằng Rust, mở file và dự án lớn tức thì, tốn rất ít RAM",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/zed-industries/zed/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Alacritty (>58k★ Rust — Terminal tăng tốc GPU siêu nhẹ)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Trình giả lập Terminal thuần Rust tăng tốc GPU, đa nền tảng Windows/macOS/Linux",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/alacritty/alacritty/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "uv (>50k★ Rust — Quản lý Python & gói nhanh gấp 10–100× pip)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Thay thế pip/venv/pyenv bằng 1 file binary Rust duy nhất do Astral phát triển",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/astral-sh/uv/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Helix (>37k★ Rust — Trình soạn thảo Terminal hiện đại không cần plugin)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Tích hợp sẵn Tree-sitter, LSP và chọn đa con trỏ ngay khi cài, chạy siêu mượt trong SSH/WinPE",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/helix-editor/helix/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Microsoft PowerToys (>115k★ GitHub — Bộ tiện ích Windows nâng cao)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "FancyZones, PowerToys Run, Text Extractor OCR, Resize ảnh — 100% mã nguồn mở chính chủ Microsoft",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/microsoft/PowerToys/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "System Informer (~16.8k★ MIT — Soi Tiến trình, Driver, Mở khóa File & Mạng)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Thay Task Manager + TCPView + Unlocker (0 cần Npcap), phát hiện malware/driver ẩn cực mạnh trên Windows",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/winsiderss/systeminformer/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Krokiet / Czkawka (~36k★ Rust + Slint — Dọn File Trùng & Ảnh Giống Nhau)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Bản GUI thuần Rust + Slint gọn nhẹ (0 cần GTK), quét file trùng, ảnh tương tự, thư mục rỗng siêu tốc",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/qarmin/czkawka/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "sendme (Rust QUIC P2P — Gửi Thư mục Lớn Thẳng Máy-tới-Máy)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Truyền file/thư mục hàng chục GB ngang hàng thuần Rust (iroh QUIC), tự xuyên NAT không qua cloud",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/n0-computer/sendme/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Trippy (~5.5k★ Rust — Chẩn đoán Traceroute + Ping Chuyên sâu)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Kết hợp traceroute & ping thuần Rust, soi độ trễ và rớt gói theo từng chặng mạng",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/fujiapple852/trippy/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "LocalSend (>60k★ GitHub — Chia sẻ file kiểu AirDrop đa nền tảng)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Truyền file tốc độ cao qua Wi-Fi/LAN giữa Windows, iPhone, Android, macOS, Linux (0 Internet)",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/localsend/localsend/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Rufus Portable (>30k★ GitHub — Tạo USB Boot chuẩn & Bypass Win11)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Công cụ tạo USB Boot mã nguồn mở phổ biến nhất thế giới",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/pbatard/rufus/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "ShareX (>30k★ GitHub — Chụp & Quay màn hình mã nguồn mở)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Chụp ảnh cuộn, quay màn hình, OCR, ghi chú nhanh siêu nhẹ không quảng cáo",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/ShareX/ShareX/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "UniGetUI (>15k★ GitHub — Quản lý & Cập nhật toàn bộ phần mềm 1 chạm)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Giao diện trực quan cho Winget/Scoop/Chocolatey, cập nhật mọi app trên Windows bằng 1 click",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/marticliment/UniGetUI/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "Bulk Crap Uninstaller (>12k★ GitHub — Gỡ phần mềm tận gốc)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Gỡ sạch phần mềm & khóa Registry rác hàng loạt, hỗ trợ chạy Portable trên USB",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/Klocman/Bulk-Crap-Uninstaller/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "VS Code (>170k★ GitHub — Trình soạn thảo code phổ biến nhất)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Trình soạn thảo mã nguồn đa ngôn ngữ chính chủ Microsoft (Windows/Linux/macOS)",
                kind: DownloadKind::OpenBrowser,
                url: "https://code.visualstudio.com/download",
                out_filename: "",
            },
            DownloadItem {
                name: "Windows Terminal (>97k★ GitHub — Terminal hiện đại chính chủ MS)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Terminal đa tab hỗ trợ PowerShell, CMD, WSL & SSH tăng tốc GPU",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/microsoft/terminal/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "OBS Studio (>60k★ GitHub — Quay màn hình & Livestream chuẩn Pro)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Ghi hình & phát trực tiếp mã nguồn mở miễn phí, không watermark",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/obsproject/obs-studio/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "qBittorrent (>30k★ GitHub — Tải Torrent sạch 0 quảng cáo)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Ứng dụng tải file Torrent mã nguồn mở siêu nhẹ, không quảng cáo/phần mềm rác",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.qbittorrent.org/download",
                out_filename: "",
            },
            DownloadItem {
                name: "Bitwarden (>16k★ GitHub — Quản lý mật khẩu mã nguồn mở)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Lưu trữ & tự động điền mật khẩu mã hóa đầu cuối đa thiết bị miễn phí",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/bitwarden/clients/releases/latest",
                out_filename: "",
            },
            DownloadItem {
                name: "SumatraPDF (>14k★ GitHub — Đọc PDF/EPUB siêu nhẹ 0.1s)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Trình đọc PDF, EPUB, MOBI, CBZ siêu nhanh, có bản Portable chạy được trong WinPE",
                kind: DownloadKind::OpenBrowser,
                url: "https://www.sumatrapdfreader.org/download-free-pdf-viewer",
                out_filename: "",
            },
            DownloadItem {
                name: "Flow Launcher (>10k★ GitHub — Spotlight tìm kiếm nhanh cho Windows)",
                category: "Ứng dụng Mã nguồn mở (GitHub Stars)",
                desc: "Mở app, tìm file, tính toán & chạy lệnh cực nhanh bằng phím tắt Alt+Space",
                kind: DownloadKind::OpenBrowser,
                url: "https://github.com/Flow-Launcher/Flow.Launcher/releases/latest",
                out_filename: "",
            },
        ];

impl Default for DownloaderState {
    fn default() -> Self {
        Self {
            save_dir: default_safe_download_dir(),
            custom_url: String::new(),
            custom_filename: String::new(),
            app_search_query: String::new(),
            items: DEFAULT_DOWNLOAD_ITEMS,
            app_selected: POST_INSTALL_APPS
                .iter()
                .enumerate()
                .map(|(i, _)| i < 4)
                .collect(),
            shared: Arc::new(Mutex::new(SharedDl {
                running: false,
                status: "Chọn hệ điều hành chính chủ cần tải về kho ISO / USB (hỗ trợ tải thẳng trong WinPE!).".to_string(),
                search_results: Vec::new(),
            })),
        }
    }
}

impl DownloaderState {
    pub fn is_running(&self) -> bool {
        self.shared.lock().map(|g| g.running).unwrap_or(false)
    }

    /// Signals UI cancellation so users are never stuck waiting on a slow network/installer job.
    pub fn cancel_current(&self) {
        let mut g = lock_mut(&self.shared);
        if g.running {
            g.running = false;
            g.status = "Đã hủy tác vụ hiện tại (bạn có thể bắt đầu tác vụ mới).".to_string();
        }
    }

    pub fn status(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_default()
    }

    pub fn search_results_snapshot(&self) -> Vec<AppSearchResult> {
        self.shared
            .lock()
            .map(|g| g.search_results.clone())
            .unwrap_or_default()
    }

    #[inline(never)]
    pub fn search_apps_async(&self) {
        let raw_q = self.app_search_query.trim().to_string();
        let folded = fold_vi_ascii(&raw_q);
        let q: String = folded
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '+'))
            .take(64)
            .collect();
        if q.len() < 2 {
            lock_mut(&self.shared).status =
                "Nhập ít nhất 2 ký tự (vd: kế toán, htkk, zalo, unikey, blender, cad, docker)."
                    .into();
            return;
        }
        let local_hits = search_vn_pro_catalog(&raw_q);
        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.search_results = local_hits.clone();
            g.status =
                format!("Đang tìm '{raw_q}' (danh mục VN/đa ngành + kho ứng dụng chính chủ)...");
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let mut results = local_hits;
            let (remote, err_msg): (Vec<AppSearchResult>, Option<String>) = {
                #[cfg(target_os = "windows")]
                {
                    let mut cmd = silent_cmd("winget");
                    cmd.args([
                        "search",
                        &q,
                        "-n",
                        "25",
                        "--accept-source-agreements",
                        "--disable-interactivity",
                    ]);
                    match crate::modules::platform::run_cmd_with_timeout(
                        cmd,
                        std::time::Duration::from_secs(30),
                    ) {
                        Ok(o) => {
                            let raw = String::from_utf8_lossy(&o.stdout).into_owned();
                            (parse_winget_search_output(&raw), None)
                        }
                        Err(e) => (
                            Vec::new(),
                            Some(format!("Không chạy được winget search: {e}")),
                        ),
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let is_mac = cfg!(target_os = "macos");
                    let cmd = if is_mac {
                        let mut c = silent_cmd("brew");
                        c.args(["search", &q]);
                        c
                    } else {
                        let mut c = silent_cmd("apt-cache");
                        c.args(["search", &q]);
                        c
                    };
                    match crate::modules::platform::run_cmd_with_timeout(
                        cmd,
                        std::time::Duration::from_secs(25),
                    ) {
                        Ok(o) => {
                            let raw = String::from_utf8_lossy(&o.stdout).into_owned();
                            (parse_unix_search_output(&raw, is_mac), None)
                        }
                        Err(e) => (Vec::new(), Some(format!("Lỗi tìm kiếm gói: {e}"))),
                    }
                }
            };
            for r in remote {
                if !results.iter().any(|e| e.id.eq_ignore_ascii_case(&r.id)) {
                    results.push(r);
                }
            }
            let msg = if results.is_empty() {
                err_msg.unwrap_or_else(|| format!("Không tìm thấy ứng dụng nào khớp '{raw_q}'."))
            } else {
                format!(
                    "Tìm thấy {} ứng dụng cho '{raw_q}' — bấm 'Cài ngay' hoặc 'Mở trang tải chính chủ'.",
                    results.len()
                )
            };
            let mut g = lock_mut(&shared);
            g.search_results = results;
            g.running = false;
            g.status = msg;
        }));
    }

    #[inline(never)]
    pub fn install_single_app_async(&self, pkg_id: &str, offline: bool) {
        let id = pkg_id.trim().to_string();
        if id.starts_with("https://") {
            match open_target(&id) {
                Ok(()) => {
                    lock_mut(&self.shared).status = format!("Đã mở trang tải chính chủ: {id}");
                }
                Err(e) => {
                    lock_mut(&self.shared).status = format!("Không mở được trình duyệt: {e}");
                }
            }
            return;
        }
        if id.is_empty()
            || !id.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '@' | '/')
            })
        {
            return;
        }
        #[cfg(target_os = "windows")]
        {
            if offline {
                let dest = PathBuf::from(&self.save_dir)
                    .join("KHC-Toolbox")
                    .join("Installers");
                match build_offline_winget_download_script(&[&id], &dest.to_string_lossy()) {
                    Ok(script) => self.run_ps_job_async(
                        format!("Đang tải offline {id} vào KHC-Toolbox\\Installers\\..."),
                        script,
                        format!("Tải offline {id}:"),
                    ),
                    Err(e) => lock_mut(&self.shared).status = e,
                }
            } else {
                match build_silent_winget_script(&[&id]) {
                    Ok(script) => self.run_ps_job_async(
                        format!("Đang tự tải bản mới nhất & cài im lặng {id}..."),
                        script,
                        format!("Cài {id}:"),
                    ),
                    Err(e) => lock_mut(&self.shared).status = e,
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = offline;
            let sh = if cfg!(target_os = "macos") {
                format!("brew install {id}")
            } else {
                format!("pkexec apt-get install -y {id}")
            };
            {
                let mut g = lock_mut(&self.shared);
                if g.running {
                    return;
                }
                g.running = true;
                g.status = format!("Đang cài đặt {id}...");
            }
            let shared = Arc::clone(&self.shared);
            crate::modules::platform::spawn_bg(Box::new(move || {
                let mut cmd = silent_cmd("sh");
                cmd.args(["-c", &sh]);
                let msg = match crate::modules::platform::run_cmd_with_timeout(
                    cmd,
                    std::time::Duration::from_secs(600),
                ) {
                    Ok(o) if o.status.success() => format!("Đã cài đặt thành công {id}!"),
                    Ok(o) => format!("Cài {id} hoàn tất có cảnh báo ({}).", o.status),
                    Err(e) => format!("Lỗi cài {id}: {e}"),
                };
                let mut g = lock_mut(&shared);
                g.running = false;
                g.status = msg;
            }));
        }
    }

    pub fn apply_app_preset(&mut self, mask: u8) {
        self.app_selected = POST_INSTALL_APPS
            .iter()
            .map(|(_, _, m)| mask != 0 && (*m & mask) != 0)
            .collect();
    }

    fn collect_selected_winget_ids(&self) -> Vec<&'static str> {
        let mut ids: Vec<&'static str> = Vec::new();
        for (i, &sel) in self.app_selected.iter().enumerate() {
            if sel {
                if let Some(&(_, id, _)) = POST_INSTALL_APPS.get(i) {
                    ids.push(id);
                    if id == "BurntSushi.ripgrep.MSVC" {
                        ids.extend_from_slice(&[
                            "sharkdp.fd",
                            "sharkdp.bat",
                            "eza-community.eza",
                            "sxyazi.yazi",
                            "Starship.Starship",
                        ]);
                    }
                }
            }
        }
        ids
    }

    #[inline(never)]
    fn run_ps_job_async(&self, start_msg: String, script: String, ok_label: String) {
        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = start_msg;
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let msg = if cfg!(target_os = "windows") {
                let ps_path =
                    std::env::temp_dir().join(format!("khc_toolbox_{}.ps1", std::process::id()));
                if let Err(e) = std::fs::write(&ps_path, &script) {
                    format!("Không ghi được kịch bản: {e}")
                } else {
                    let mut cmd = silent_cmd("powershell");
                    cmd.args([
                        "-NoProfile",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        &ps_path.to_string_lossy(),
                    ]);
                    let res = crate::modules::platform::run_cmd_with_timeout(
                        cmd,
                        std::time::Duration::from_secs(1800),
                    );
                    let _ = std::fs::remove_file(&ps_path);
                    match res {
                        Ok(o) if o.status.success() => format!(
                            "{ok_label} {}",
                            String::from_utf8_lossy(&o.stdout)
                                .lines()
                                .last()
                                .unwrap_or("")
                                .trim()
                        ),
                        Ok(o) => format!(
                            "Hoàn tất có cảnh báo ({}): {}",
                            o.status,
                            String::from_utf8_lossy(&o.stderr).trim()
                        ),
                        Err(e) => format!("Lỗi thực thi: {e}"),
                    }
                }
            } else {
                format!("{ok_label} (Tác vụ winget/MSI hỗ trợ trên Windows 10/11).")
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg;
        }));
    }

    /// Launches a self-elevating (UAC) PowerShell script that ensures `winget` is installed
    /// and silently downloads + installs the latest official version of every selected app.
    pub fn start_batch_silent_install_async(&self) {
        let ids = self.collect_selected_winget_ids();
        #[cfg(target_os = "windows")]
        match build_silent_winget_script(&ids) {
            Ok(script) => self.run_ps_job_async(
                format!(
                    "Đang tự cấp quyền Admin & cài im lặng {} ứng dụng bản mới nhất...",
                    ids.len()
                ),
                script,
                format!("HOÀN TẤT ({} app):", ids.len()),
            ),
            Err(e) => lock_mut(&self.shared).status = e,
        }
        #[cfg(not(target_os = "windows"))]
        {
            let sh = build_unix_batch_install_sh(&ids, cfg!(target_os = "macos"));
            self.run_unix_sh_job_async(
                format!(
                    "Đang cài {} gói bản mới nhất qua trình quản lý gói OS...",
                    ids.len()
                ),
                sh,
                "HOÀN TẤT CÀI APP:".to_string(),
            );
        }
    }

    pub fn start_offline_download_apps_async(&self) {
        let ids = self.collect_selected_winget_ids();
        let dest = PathBuf::from(self.save_dir.trim())
            .join("KHC-Toolbox")
            .join("Installers");
        match build_offline_winget_download_script(&ids, &dest.to_string_lossy()) {
            Ok(script) => self.run_ps_job_async(
                format!(
                    "Đang tải offline {} bộ cài mới nhất vào {}...",
                    ids.len(),
                    dest.display()
                ),
                script,
                "TẢI OFFLINE XONG:".to_string(),
            ),
            Err(e) => lock_mut(&self.shared).status = e,
        }
    }

    pub fn start_install_local_folder_async(&self) {
        let dir = PathBuf::from(self.save_dir.trim())
            .join("KHC-Toolbox")
            .join("Installers");
        match build_install_local_folder_script(&dir.to_string_lossy()) {
            Ok(script) => self.run_ps_job_async(
                format!(
                    "Đang cài im lặng toàn bộ .msi/.exe trong {}...",
                    dir.display()
                ),
                script,
                "CÀI KHO OFFLINE XONG:".to_string(),
            ),
            Err(e) => lock_mut(&self.shared).status = e,
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[inline(never)]
    fn run_unix_sh_job_async(&self, start_msg: String, sh_cmd: String, ok_label: String) {
        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = start_msg;
        }
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let mut c = silent_cmd("sh");
            c.args(["-c", &sh_cmd]);
            let msg = match crate::modules::platform::run_cmd_with_timeout(
                c,
                std::time::Duration::from_secs(900),
            ) {
                Ok(o) if o.status.success() => format!(
                    "{ok_label} {}",
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .last()
                        .unwrap_or("OK")
                        .trim()
                ),
                Ok(o) => format!(
                    "Hoàn tất có cảnh báo ({}): {}",
                    o.status,
                    String::from_utf8_lossy(&o.stderr).trim()
                ),
                Err(e) => format!("Lỗi thực thi: {e}"),
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg;
        }));
    }

    pub fn start_upgrade_all_apps_async(&self) {
        #[cfg(target_os = "windows")]
        self.run_ps_job_async(
            "Đang nâng quyền & cập nhật toàn bộ ứng dụng trên máy (winget upgrade --all)..."
                .to_string(),
            build_upgrade_all_apps_script(),
            "CẬP NHẬT XONG:".to_string(),
        );
        #[cfg(target_os = "macos")]
        self.run_unix_sh_job_async(
            "Đang cập nhật toàn bộ ứng dụng macOS (brew upgrade)...".to_string(),
            "brew update && brew upgrade".to_string(),
            "CẬP NHẬT MACOS XONG:".to_string(),
        );
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        self.run_unix_sh_job_async(
            "Đang cập nhật toàn bộ gói Linux (apt/dnf/pacman)...".to_string(),
            "if command -v apt-get >/dev/null; then pkexec sh -c 'apt-get update && apt-get upgrade -y'; elif command -v dnf >/dev/null; then pkexec dnf upgrade -y; elif command -v pacman >/dev/null; then pkexec pacman -Syu --noconfirm; fi".to_string(),
            "CẬP NHẬT LINUX XONG:".to_string(),
        );
    }

    pub fn init_khc_toolbox(&self) {
        let base = PathBuf::from(self.save_dir.trim());
        let msg = match crate::modules::launcher::init_khc_toolbox_dirs(&base) {
            Ok(root) => format!(
                "Đã khởi tạo kho 1 thư mục: {} (Portable · Installers · Drivers · ISO)",
                root.display()
            ),
            Err(e) => e,
        };
        lock_mut(&self.shared).status = msg;
    }

    pub fn trigger_item(&self, idx: usize) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };

        if item.kind == DownloadKind::OpenBrowser {
            let msg = match open_target(item.url) {
                Ok(()) => format!("Đã mở trang tải chính chủ: {}", item.url),
                Err(e) => format!("Không mở được trình duyệt: {e}"),
            };
            lock_mut(&self.shared).status = msg;
            return;
        }

        if is_winpe_ramdisk_path(&self.save_dir)
            && matches!(
                item.kind,
                DownloadKind::MsCatalogEsd | DownloadKind::DirectUrl
            )
            && (item.out_filename.ends_with(".iso") || item.out_filename.ends_with(".esd"))
        {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: Đang chọn ổ RAM WinPE (X:\\ chỉ 512 MB). Hãy đổi thư mục lưu sang ổ cứng thật (VD: C:\\KHC-ISOs hoặc D:\\KHC-ISOs) trước khi tải ISO/ESD!"
                    .to_string();
            return;
        }

        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = format!("Đang tải {} về {}...", item.name, self.save_dir);
        }

        let save_dir = self.save_dir.clone();
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let dir = PathBuf::from(&save_dir);
            let msg = if let Err(e) = std::fs::create_dir_all(&dir) {
                format!("Không tạo được thư mục đích {save_dir}: {e}")
            } else if item.kind == DownloadKind::MsCatalogEsd {
                download_ms_catalog_esd(&dir, item.url, item.out_filename, item.name)
            } else {
                download_direct_file(&dir, item.url, item.out_filename, item.name)
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg;
        }));
    }

    /// Downloads any user-provided direct `.iso` / `.esd` / `.wim` URL via `curl -fSL -C -`
    /// (works directly inside WinPE without needing a web browser).
    pub fn trigger_custom_url(&self) {
        let url = self.custom_url.trim().to_string();
        if !(url.starts_with("https://") || url.starts_with("http://"))
            || url
                .chars()
                .any(|c| c.is_whitespace() || "\"'<>|`$".contains(c))
        {
            lock_mut(&self.shared).status =
                "URL tải trực tiếp phải bắt đầu bằng https:// hoặc http:// và không chứa ký tự đặc biệt!"
                    .to_string();
            return;
        }
        if is_winpe_ramdisk_path(&self.save_dir) {
            lock_mut(&self.shared).status =
                "CHẶN AN TOÀN: Không tải file lớn vào ổ RAM WinPE (X:\\)! Hãy chọn ổ cứng thật (C:\\ hoặc D:\\)."
                    .to_string();
            return;
        }
        let raw_name = self.custom_filename.trim();
        let filename = if !raw_name.is_empty() {
            raw_name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c))
                .collect::<String>()
        } else {
            url.split('/')
                .next_back()
                .unwrap_or("download.iso")
                .split('?')
                .next()
                .unwrap_or("download.iso")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c))
                .collect::<String>()
        };
        let filename = if filename.is_empty() {
            "download.iso".to_string()
        } else {
            filename
        };

        {
            let mut g = lock_mut(&self.shared);
            if g.running {
                return;
            }
            g.running = true;
            g.status = format!("Đang tải trực tiếp {filename} về {}...", self.save_dir);
        }
        let save_dir = self.save_dir.clone();
        let shared = Arc::clone(&self.shared);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let dir = PathBuf::from(&save_dir);
            let msg = if let Err(e) = std::fs::create_dir_all(&dir) {
                format!("Không tạo được thư mục đích {save_dir}: {e}")
            } else {
                download_direct_file(&dir, &url, &filename, &filename)
            };
            let mut g = lock_mut(&shared);
            g.running = false;
            g.status = msg;
        }));
    }
}

fn download_direct_file(dir: &std::path::Path, url: &str, filename: &str, label: &str) -> String {
    let out_file = dir.join(filename);
    let out_str = out_file.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    let curl_bin = "curl.exe";
    #[cfg(not(target_os = "windows"))]
    let curl_bin = "curl";
    let mut c = silent_cmd(curl_bin);
    c.args([
        "-fsSL",
        "-C",
        "-",
        "--connect-timeout",
        "15",
        "--max-time",
        "10800",
        url,
        "-o",
        &out_str,
    ]);
    match crate::modules::platform::run_cmd_with_timeout(c, std::time::Duration::from_secs(10810)) {
        Ok(o) if o.status.success() => {
            let sig_note = verify_downloaded_authenticode(&out_file);
            format!("Tải thành công: {}{sig_note}", out_file.display())
        }
        Ok(o) => {
            // Keep partial file on disk so `-C -` resumes on next attempt (delete only if empty/tiny error page)
            if std::fs::metadata(&out_file)
                .map(|m| m.len() < 4096)
                .unwrap_or(false)
            {
                let _ = std::fs::remove_file(&out_file);
            }
            format!(
                "Tải thất bại (curl lỗi {}, giữ lại phần đã tải để bấm Tải lại tiếp tục): {}",
                o.status, label
            )
        }
        Err(e) => format!("Lỗi chạy {curl_bin}: {e}"),
    }
}

fn download_ms_catalog_esd(
    dir: &std::path::Path,
    catalog_url: &str,
    out_filename: &str,
    label: &str,
) -> String {
    #[cfg(target_os = "windows")]
    let curl_bin = "curl.exe";
    #[cfg(not(target_os = "windows"))]
    let curl_bin = "curl";

    let cab_path = dir.join("khc_ms_products.cab");
    let xml_path = dir.join("products.xml");
    let _ = std::fs::remove_file(&cab_path);
    let _ = std::fs::remove_file(&xml_path);

    let mut c_cab = silent_cmd(curl_bin);
    c_cab.args([
        "-fsSL",
        "--connect-timeout",
        "15",
        "--max-time",
        "60",
        catalog_url,
        "-o",
        &cab_path.to_string_lossy(),
    ]);
    match crate::modules::platform::run_cmd_with_timeout(c_cab, std::time::Duration::from_secs(65))
    {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            return format!(
                "Không tải được Microsoft Products Catalog ({}) cho {label}.",
                o.status
            );
        }
        Err(e) => return format!("Lỗi chạy {curl_bin} tải Microsoft Catalog: {e}"),
    }

    #[cfg(target_os = "windows")]
    let extract_res = {
        let mut ex = silent_cmd("expand.exe");
        ex.args([
            &cab_path.to_string_lossy(),
            "-F:products.xml",
            &dir.to_string_lossy(),
        ]);
        crate::modules::platform::run_cmd_with_timeout(ex, std::time::Duration::from_secs(30))
    };
    #[cfg(not(target_os = "windows"))]
    let extract_res = {
        let mut ex = silent_cmd("cabextract");
        ex.args([
            "-F",
            "products.xml",
            "-d",
            &dir.to_string_lossy(),
            &cab_path.to_string_lossy(),
        ]);
        crate::modules::platform::run_cmd_with_timeout(ex, std::time::Duration::from_secs(30))
    };
    let _ = std::fs::remove_file(&cab_path);

    match extract_res {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            return format!(
                "Giải nén Microsoft Products Catalog thất bại (mã {}): hãy đảm bảo có expand.exe (Windows/WinPE) hoặc cabextract (Linux).",
                o.status
            );
        }
        Err(e) => return format!("Lỗi giải nén Microsoft Catalog: {e}"),
    }

    let xml = match std::fs::read_to_string(&xml_path) {
        Ok(s) => {
            let _ = std::fs::remove_file(&xml_path);
            s
        }
        Err(e) => return format!("Không đọc được products.xml sau giải nén: {e}"),
    };

    let Some((esd_url, sha1)) = extract_ms_esd_from_products_xml(&xml, "x64", "en-us") else {
        return format!(
            "Không tìm thấy link ESD x64 (en-US) hợp lệ trong Microsoft Catalog cho {label}!"
        );
    };

    let res = download_direct_file(dir, &esd_url, out_filename, label);
    if res.contains("Tải thành công") && !sha1.is_empty() {
        let esd_path = dir.join(out_filename);
        let verify_note = verify_downloaded_sha1(&esd_path, &sha1);
        format!("{res}{verify_note}")
    } else {
        res
    }
}

fn verify_downloaded_sha1(path: &std::path::Path, expected_sha1: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let escaped = crate::modules::platform::ps_escape_single_quoted(&path.to_string_lossy());
        let script = format!(
            "$h = [System.Security.Cryptography.SHA1]::Create(); $fs = [System.IO.File]::OpenRead('{escaped}'); try {{ ([System.BitConverter]::ToString($h.ComputeHash($fs)) -replace '-','').ToLowerInvariant() }} finally {{ $fs.Dispose(); $h.Dispose() }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &script]);
        match crate::modules::platform::run_cmd_with_timeout(
            cmd,
            std::time::Duration::from_secs(120),
        ) {
            Ok(o) if o.status.success() => {
                let got = String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .to_ascii_lowercase();
                if got == expected_sha1.trim().to_ascii_lowercase() {
                    format!(" · SHA-1 Microsoft KHỚP ({})", &got[..12.min(got.len())])
                } else {
                    let _ = std::fs::remove_file(path);
                    format!(
                        " · LỖI SHA-1 KHÔNG KHỚP (đã xóa tệp lỗi: got {got} != expected {expected_sha1})!"
                    )
                }
            }
            _ => format!(" · Microsoft Catalog SHA-1: {expected_sha1} (chưa đối chiếu được)"),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        format!(" · Microsoft Catalog SHA-1: {expected_sha1}")
    }
}

fn verify_downloaded_authenticode(path: &std::path::Path) -> String {
    #[cfg(target_os = "windows")]
    {
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
        {
            return String::new();
        }
        let escaped = crate::modules::platform::ps_escape_single_quoted(&path.to_string_lossy());
        // Use .NET X509Certificate2 directly (avoids Microsoft.PowerShell.Security module failure under -NoProfile)
        let script = format!(
            "try {{ $c = [System.Security.Cryptography.X509Certificates.X509Certificate2]::CreateFromSignedFile('{escaped}'); $ch = New-Object System.Security.Cryptography.X509Certificates.X509Chain; $ch.ChainPolicy.RevocationMode = 'NoCheck'; $ok = $ch.Build($c); if($ok){{ Write-Output \"Valid|$($c.Subject)\" }} else {{ Write-Output \"Untrusted|$($c.Subject)\" }} }} catch {{ Write-Output 'Unsigned|None' }}"
        );
        let mut cmd = silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", &script]);
        match crate::modules::platform::run_cmd_with_timeout(
            cmd,
            std::time::Duration::from_secs(15),
        ) {
            Ok(o) if o.status.success() => {
                let raw = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if raw.starts_with("Valid|") {
                    format!(" · Chữ ký số hợp lệ ({raw})")
                } else {
                    // Fail-closed quarantine: rename unsigned/untrusted .exe so user cannot accidentally double-click it
                    let quarantined = path.with_extension("exe.unsigned.quarantine");
                    if std::fs::rename(path, &quarantined).is_ok() {
                        format!(
                            " · CHẶN AN TOÀN: tệp chưa có chữ ký số hợp lệ ({raw}) — đã cách ly thành {}",
                            quarantined.display()
                        )
                    } else {
                        format!(
                            " · CẢNH BÁO tệp chưa có chữ ký số hợp lệ ({raw}) — kiểm tra kỹ trước khi chạy!"
                        )
                    }
                }
            }
            _ => " · Chưa xác minh được chữ ký số Authenticode".to_string(),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        String::new()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn downloader_has_official_os_items() {
        use crate::modules::platform::{
            clear_test_cmd_mock, lock_test_cmd_mock, make_mock_output, set_test_cmd_mock,
        };
        let _mock_lock = lock_test_cmd_mock();
        let tmp = std::env::temp_dir().join(format!("khc_dl_test_{}", std::process::id()));
        let d = DownloaderState {
            save_dir: tmp.to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert!(d.items.len() >= 5);
        // Find a DirectCurl item and exercise success + fail + error via mock
        if let Some(idx) = d
            .items
            .iter()
            .position(|i| i.kind == DownloadKind::DirectUrl)
        {
            set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
            d.trigger_item(idx);
            for _ in 0..50 {
                if !d.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d.status().contains("Tải thành công"));

            set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "404")));
            d.trigger_item(idx);
            for _ in 0..50 {
                if !d.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d.status().contains("thất bại"));

            set_test_cmd_mock(|_, _| Err("mock err".into()));
            d.trigger_item(idx);
            for _ in 0..50 {
                if !d.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d.status().contains("Lỗi chạy"));

            // Exercise re-entrancy guard (running=true) & create_dir_all Err (file-as-dir)
            lock_mut(&d.shared).running = true;
            d.trigger_item(idx);
            lock_mut(&d.shared).running = false;

            let blocker = tmp.join("file_not_dir");
            std::fs::write(&blocker, b"x").unwrap();
            let d_bad = DownloaderState {
                save_dir: blocker.to_string_lossy().into_owned(),
                ..Default::default()
            };
            d_bad.trigger_item(idx);
            for _ in 0..50 {
                if !d_bad.is_running() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(d_bad.status().contains("Không tạo được"));
            clear_test_cmd_mock();
        }
        // Exercise out-of-bounds index + OpenBrowser item (both Ok and Err via mock)
        d.trigger_item(999);
        if let Some(b_idx) = d
            .items
            .iter()
            .position(|i| i.kind == DownloadKind::OpenBrowser)
        {
            set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
            d.trigger_item(b_idx);
            assert!(d.status().contains("Đã mở trang tải"));
            set_test_cmd_mock(|_, _| Ok(make_mock_output(false, "", "no browser")));
            d.trigger_item(b_idx);
            assert!(d.status().contains("Không mở được"));
            clear_test_cmd_mock();
        }
        // Verify Authenticode helper branches (non-exe, Valid, NotSigned, Err)
        assert!(verify_downloaded_authenticode(std::path::Path::new("x.iso")).is_empty());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "Valid|CN=Microsoft Corporation", "")));
        let v_ok = verify_downloaded_authenticode(std::path::Path::new("msert_x64.exe"));
        #[cfg(target_os = "windows")]
        assert!(v_ok.contains("Chữ ký số hợp lệ"));
        #[cfg(not(target_os = "windows"))]
        assert!(v_ok.is_empty());
        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "NotSigned|", "")));
        let v_warn = verify_downloaded_authenticode(std::path::Path::new("msert_x64.exe"));
        #[cfg(target_os = "windows")]
        assert!(v_warn.contains("CẢNH BÁO"));
        #[cfg(not(target_os = "windows"))]
        assert!(v_warn.is_empty());
        set_test_cmd_mock(|_, _| Err("pwsh err".into()));
        let v_err = verify_downloaded_authenticode(std::path::Path::new("msert_x64.exe"));
        #[cfg(target_os = "windows")]
        assert!(v_err.contains("Chưa xác minh"));
        #[cfg(not(target_os = "windows"))]
        assert!(v_err.is_empty());
        clear_test_cmd_mock();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn winpe_esd_catalog_parser_ramdisk_guard_and_custom_url_work() {
        use crate::modules::platform::{
            clear_test_cmd_mock, lock_test_cmd_mock, make_mock_output, set_test_cmd_mock,
        };
        let _mock_lock = lock_test_cmd_mock();

        // 1) WinPE X:\ RAM disk detection
        assert!(is_winpe_ramdisk_path("X:\\KHC-ISOs"));
        assert!(is_winpe_ramdisk_path("  x:\\temp  "));
        assert!(!is_winpe_ramdisk_path("D:\\KHC-ISOs"));
        assert!(!is_winpe_ramdisk_path("/tmp/isos"));

        // 2) Pure-Rust Microsoft products.xml ESD extractor (prefers ClientConsumer x64 en-us)
        let sample_xml = r#"
<MCT><Catalogs><Catalog><PublishedMedia><Files>
  <File id="1">
    <Architecture>x86</Architecture>
    <LanguageCode>en-us</LanguageCode>
    <FilePath>http://dl.delivery.mp.microsoft.com/filestreamingservice/files/win11_x86.esd</FilePath>
    <Sha1>1111</Sha1>
  </File>
  <File id="2">
    <Architecture>x64</Architecture>
    <LanguageCode>en-us</LanguageCode>
    <Edition>ClientBusiness</Edition>
    <FilePath>https://dl.delivery.mp.microsoft.com/filestreamingservice/files/win11_business_x64.esd</FilePath>
    <Sha1>2222</Sha1>
  </File>
  <File id="3">
    <Architecture>x64</Architecture>
    <LanguageCode>en-us</LanguageCode>
    <Edition>ClientConsumer</Edition>
    <FilePath>https://dl.delivery.mp.microsoft.com/filestreamingservice/files/win11_consumer_x64.esd</FilePath>
    <Sha1>AABBCCDD</Sha1>
  </File>
</Files></PublishedMedia></Catalog></Catalogs></MCT>"#;
        let (url, sha1) =
            extract_ms_esd_from_products_xml(sample_xml, "x64", "en-us").expect("esd match");
        assert!(url.ends_with("win11_consumer_x64.esd"));
        assert_eq!(sha1, "AABBCCDD");
        assert!(extract_ms_esd_from_products_xml(sample_xml, "arm64", "en-us").is_none());

        // 3) RAM disk safety block for large ISO/ESD downloads
        let mut d_ram = DownloaderState {
            save_dir: "X:\\KHC-ISOs".into(),
            ..Default::default()
        };
        let esd_idx = d_ram
            .items
            .iter()
            .position(|i| i.kind == DownloadKind::MsCatalogEsd)
            .expect("ms catalog esd item");
        d_ram.trigger_item(esd_idx);
        assert!(d_ram.status().contains("CHẶN AN TOÀN"));

        d_ram.custom_url = "https://example.com/win11.iso".into();
        d_ram.trigger_custom_url();
        assert!(d_ram.status().contains("CHẶN AN TOÀN"));

        // 4) Custom URL validation & mocked success
        let tmp = std::env::temp_dir().join(format!("khc_dl_custom_{}", std::process::id()));
        let mut d_ok = DownloaderState {
            save_dir: tmp.to_string_lossy().into_owned(),
            ..Default::default()
        };
        d_ok.custom_url = "ftp://bad.example/file.iso".into();
        d_ok.trigger_custom_url();
        assert!(d_ok.status().contains("https://"));

        set_test_cmd_mock(|_, _| Ok(make_mock_output(true, "", "")));
        d_ok.custom_url = "https://example.com/os/Ubuntu.iso?v=1".into();
        d_ok.trigger_custom_url();
        for _ in 0..50 {
            if !d_ok.is_running() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(d_ok.status().contains("Tải thành công"));

        // 5) MsCatalogEsd end-to-end with mocked catalog download + XML extraction
        let xml_clone = sample_xml.to_string();
        let tmp_clone = tmp.clone();
        set_test_cmd_mock(move |prog, _| {
            if prog.contains("expand") || prog.contains("cabextract") {
                let _ = std::fs::write(tmp_clone.join("products.xml"), &xml_clone);
            }
            Ok(make_mock_output(true, "", ""))
        });
        d_ok.trigger_item(esd_idx);
        for _ in 0..80 {
            if !d_ok.is_running() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            d_ok.status().contains("Tải thành công") && d_ok.status().contains("AABBCCDD"),
            "unexpected status: {}",
            d_ok.status()
        );

        clear_test_cmd_mock();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn silent_winget_batch_script_elevates_bootstraps_and_installs() {
        assert!(build_silent_winget_script(&[]).is_err());
        let ps = build_silent_winget_script(&["M2Team.NanaZip", "voidtools.Everything"]).unwrap();
        assert!(ps.contains("-Verb RunAs"));
        assert!(ps.contains("https://aka.ms/getwinget"));
        assert!(ps.contains("M2Team.NanaZip") && ps.contains("voidtools.Everything"));
        assert!(ps.contains("--silent --accept-package-agreements"));
        let dl =
            build_offline_winget_download_script(&["M2Team.NanaZip"], "D:\\KHC-Toolbox").unwrap();
        assert!(dl.contains("winget download --id"));
        let loc = build_install_local_folder_script("D:\\KHC-Toolbox\\Installers").unwrap();
        assert!(loc.contains("msiexec.exe") && loc.contains("Add-AppxPackage"));
        assert!(build_upgrade_all_apps_script().contains("winget upgrade --all --silent"));
        assert!(
            build_unix_batch_install_sh(&["ZedIndustries.Zed", "Git.Git"], true)
                .contains("brew install --cask zed git")
        );
        assert!(
            build_unix_batch_install_sh(&["Git.Git", "sharkdp.fd"], false)
                .contains("apt-get install -y git fd")
        );
    }

    #[test]
    fn parse_winget_search_and_unix_parsers_extract_valid_apps() {
        let raw_winget =
            "   - \r   \\ \rName              Id                     Version   Source\r\n\
                          -----------------------------------------------------------\r\n\
                          Tailscale         Tailscale.Tailscale    1.80.0    winget\r\n\
                          Alacritty         Alacritty.Alacritty    0.15.1    winget\r\n";
        let w = parse_winget_search_output(raw_winget);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].id, "Tailscale.Tailscale");
        assert_eq!(w[1].id, "Alacritty.Alacritty");

        let m = parse_unix_search_output("==> Formulae\nhelix  alacritty\n", true);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].id, "helix");

        let l = parse_unix_search_output("ripgrep - line-oriented search tool\n", false);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].id, "ripgrep");

        let vn = search_vn_pro_catalog("kế toán thuế");
        assert!(vn.iter().any(|r| r.name.contains("HTKK")));
        assert!(vn.iter().any(|r| r.name.contains("iTaxViewer")));
        assert!(search_vn_pro_catalog("gõ tiếng việt")
            .iter()
            .any(|r| r.name.contains("EVKey")));
        assert!(search_vn_pro_catalog("thiết kế")
            .iter()
            .any(|r| r.id == "BlenderFoundation.Blender"));
    }
}
