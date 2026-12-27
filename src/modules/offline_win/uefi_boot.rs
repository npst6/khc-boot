use crate::modules::platform::append_app_log;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use crate::modules::platform::{run_cmd_with_timeout, silent_cmd};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UefiBootEntry {
    pub id: String,
    pub description: String,
    pub path: String,
}

/// Validate a UEFI boot entry identifier strictly (Windows `{guid}` / `{bootmgr}` or Linux 4-hex `0001`).
pub fn is_valid_uefi_entry_id(id: &str) -> bool {
    let t = id.trim();
    if t.starts_with('{') && t.ends_with('}') && t.len() >= 4 && t.len() <= 48 {
        let inner = &t[1..t.len() - 1];
        return !inner.is_empty() && inner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    }
    t.len() == 4 && t.chars().all(|c| c.is_ascii_hexdigit())
}

/// Parse `bcdedit /enum firmware` output into structured UEFI boot entries (Windows/WinPE).
#[cfg(any(target_os = "windows", test))]
pub fn parse_bcdedit_firmware(text: &str) -> Vec<UefiBootEntry> {
    let mut entries = Vec::new();
    let mut cur_id = String::new();
    let mut cur_desc = String::new();
    let mut cur_path = String::new();

    let flush = |entries: &mut Vec<UefiBootEntry>,
                 id: &mut String,
                 desc: &mut String,
                 path: &mut String| {
        if !id.is_empty() {
            entries.push(UefiBootEntry {
                id: std::mem::take(id),
                description: if desc.is_empty() {
                    "(Không có mô tả)".to_string()
                } else {
                    std::mem::take(desc)
                },
                path: std::mem::take(path),
            });
        } else {
            desc.clear();
            path.clear();
        }
    };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("---") {
            flush(&mut entries, &mut cur_id, &mut cur_desc, &mut cur_path);
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let key = parts.next().unwrap_or("").to_ascii_lowercase();
        let val = parts.next().unwrap_or("").trim();
        if val.is_empty() {
            continue;
        }
        if key == "identifier"
            || (cur_id.is_empty()
                && val.starts_with('{')
                && val.ends_with('}')
                && is_valid_uefi_entry_id(val))
        {
            if !cur_id.is_empty() {
                flush(&mut entries, &mut cur_id, &mut cur_desc, &mut cur_path);
            }
            if is_valid_uefi_entry_id(val) {
                cur_id = val.to_string();
            }
        } else if key == "description" {
            cur_desc = val.to_string();
        } else if (key == "path" || key == "device") && cur_path.is_empty() {
            cur_path = val.to_string();
        } else if !cur_id.is_empty() {
            // Locale-agnostic fallback for non-English Windows `bcdedit` output
            let val_lower = val.to_ascii_lowercase();
            if cur_path.is_empty()
                && (val_lower.contains(".efi")
                    || val.starts_with('\\')
                    || val_lower.starts_with("partition="))
            {
                cur_path = val.to_string();
            } else if cur_desc.is_empty()
                && !val.starts_with('{')
                && !val_lower.starts_with("partition=")
                && !val.starts_with('\\')
            {
                cur_desc = val.to_string();
            }
        }
    }
    flush(&mut entries, &mut cur_id, &mut cur_desc, &mut cur_path);
    entries
}

/// Parse `efibootmgr` output into structured UEFI boot entries (Linux).
#[cfg(any(target_os = "linux", test))]
pub fn parse_efibootmgr(text: &str) -> Vec<UefiBootEntry> {
    let mut entries = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("Boot") {
            if rest.len() >= 5 && rest[..4].chars().all(|c| c.is_ascii_hexdigit()) {
                let id = rest[..4].to_string();
                let desc_part = rest[4..].trim_start_matches('*').trim();
                let (desc, path) = match desc_part.split_once('\t') {
                    Some((d, p)) => (d.trim().to_string(), p.trim().to_string()),
                    None => (desc_part.to_string(), String::new()),
                };
                entries.push(UefiBootEntry {
                    id,
                    description: if desc.is_empty() {
                        "(UEFI Entry)".to_string()
                    } else {
                        desc
                    },
                    path,
                });
            }
        }
    }
    entries
}

/// Query UEFI Firmware Boot Entries (Windows/WinPE via `bcdedit /enum firmware`, Linux via `efibootmgr`).
pub fn list_uefi_boot_entries() -> Result<Vec<UefiBootEntry>, String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = silent_cmd("bcdedit");
        cmd.args(["/enum", "firmware"]);
        let out = run_cmd_with_timeout(cmd, Duration::from_secs(15))
            .map_err(|e| format!("Lỗi chạy bcdedit /enum firmware (cần quyền Admin): {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "bcdedit /enum firmware thất bại (máy Legacy BIOS hoặc thiếu quyền Admin): {}",
                err.trim()
            ));
        }
        Ok(parse_bcdedit_firmware(&text))
    }
    #[cfg(target_os = "linux")]
    {
        let cmd = silent_cmd("efibootmgr");
        let out = run_cmd_with_timeout(cmd, Duration::from_secs(10))
            .map_err(|e| format!("Lỗi chạy efibootmgr: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            return Err("Không đọc được biến UEFI (efibootmgr thất bại).".to_string());
        }
        Ok(parse_efibootmgr(&text))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("Quản lý mục khởi động UEFI chỉ hỗ trợ trên Windows/WinPE và Linux.".to_string())
    }
}

/// Build a new `BootOrder` string that prepends `id` while preserving all existing entries.
#[cfg(any(target_os = "linux", test))]
pub fn build_prepended_boot_order(efibootmgr_out: &str, id: &str) -> String {
    let target = id.trim().to_ascii_uppercase();
    let mut order: Vec<String> = vec![target.clone()];
    for line in efibootmgr_out.lines() {
        if let Some(rest) = line.trim().strip_prefix("BootOrder:") {
            for item in rest.split(',') {
                let code = item.trim().to_ascii_uppercase();
                if code.len() == 4
                    && code.chars().all(|c| c.is_ascii_hexdigit())
                    && !order.iter().any(|x| x == &code)
                {
                    order.push(code);
                }
            }
            break;
        }
    }
    order.join(",")
}

/// Set one-shot Next Boot (`BootNext` / `bcdedit /set {fwbootmgr} bootsequence`) or Default Boot Order.
pub fn set_uefi_boot_target(entry_id: &str, one_shot: bool) -> Result<String, String> {
    let id = entry_id.trim();
    if !is_valid_uefi_entry_id(id) {
        return Err(format!(
            "CHẶN AN TOÀN: Mã mục UEFI không hợp lệ ('{id}'). Phải là {{guid}} hoặc 4 ký tự hex."
        ));
    }
    append_app_log(
        "UEFI_BOOT",
        &format!("Set UEFI boot target id={id} one_shot={one_shot}"),
    );
    #[cfg(target_os = "windows")]
    {
        let field = if one_shot {
            "bootsequence"
        } else {
            "displayorder"
        };
        let mut cmd = silent_cmd("bcdedit");
        if one_shot {
            cmd.args(["/set", "{fwbootmgr}", field, id]);
        } else {
            cmd.args(["/set", "{fwbootmgr}", field, id, "/addfirst"]);
        }
        let out = run_cmd_with_timeout(cmd, Duration::from_secs(15))
            .map_err(|e| format!("Lỗi chạy bcdedit: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("bcdedit từ chối cập nhật UEFI: {}", err.trim()));
        }
        let mode = if one_shot {
            "khởi động kế tiếp (1 lần · BootNext)"
        } else {
            "ưu tiên mặc định đầu tiên (BootOrder)"
        };
        Ok(format!("ĐÃ ĐẶT MỤC UEFI {id} làm {mode}!"))
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = silent_cmd("efibootmgr");
        if one_shot {
            cmd.args(["-n", id]);
        } else {
            // Preserve existing BootOrder by prepending `id` instead of wiping other entries!
            let cur_out = run_cmd_with_timeout(silent_cmd("efibootmgr"), Duration::from_secs(10))
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            let new_order = build_prepended_boot_order(&cur_out, id);
            cmd.args(["-o", &new_order]);
        }
        let out = run_cmd_with_timeout(cmd, Duration::from_secs(10))
            .map_err(|e| format!("Lỗi chạy efibootmgr: {e}"))?;
        if !out.status.success() {
            return Err("efibootmgr từ chối cập nhật UEFI (cần quyền root).".to_string());
        }
        Ok(format!("Đã cập nhật mục UEFI {id} (one_shot={one_shot})."))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = one_shot;
        Err("Chỉnh UEFI BootOrder chỉ hỗ trợ trên Windows/WinPE và Linux.".to_string())
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn prepended_boot_order_preserves_existing_entries_and_locale_bcdedit_parses() {
        let out = "BootCurrent: 0002\nBootOrder: 0002,0001,0003\nBoot0001* Ubuntu\n";
        assert_eq!(build_prepended_boot_order(out, "0001"), "0001,0002,0003");
        assert_eq!(
            build_prepended_boot_order(out, "0004"),
            "0004,0002,0001,0003"
        );

        // Non-English bcdedit output (e.g. German/localized labels)
        let localized = "\
Firmwareanwendung\n\
-----------------\n\
Bezeichner              {bootmgr}\n\
Gerät                   partition=\\Device\\HarddiskVolume1\n\
Pfad                    \\EFI\\Microsoft\\Boot\\bootmgfw.efi\n\
Beschreibung            Windows Boot Manager\n";
        let entries = parse_bcdedit_firmware(localized);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "{bootmgr}");
        assert_eq!(entries[0].description, "Windows Boot Manager");
        assert!(entries[0].path.contains("HarddiskVolume1"));
    }
}
