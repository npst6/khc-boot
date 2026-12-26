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
        match key.as_str() {
            "identifier" => {
                if !cur_id.is_empty() {
                    flush(&mut entries, &mut cur_id, &mut cur_desc, &mut cur_path);
                }
                if is_valid_uefi_entry_id(val) {
                    cur_id = val.to_string();
                }
            }
            "description" => cur_desc = val.to_string(),
            "path" | "device" if cur_path.is_empty() => {
                cur_path = val.to_string();
            }
            _ => {}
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
            cmd.args(["-o", id]);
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
