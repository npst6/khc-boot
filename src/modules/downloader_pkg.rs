use super::downloader::AppSearchResult;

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
