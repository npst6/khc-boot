use crate::modules::platform::fmt_err;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const SECTOR_SIZE: u64 = 512;

#[derive(Debug, Clone)]
pub struct HexSectorDump {
    pub lba: u64,
    pub sector_count: usize,
    pub signature: String,
    pub dump_text: String,
}

/// Detect common disk/filesystem boot signatures in a raw sector buffer.
pub fn identify_sector_signature(data: &[u8]) -> String {
    if data.len() < 512 {
        return format!("Dữ liệu ngắn ({} bytes)", data.len());
    }
    if &data[0..8] == b"EFI PART" {
        return "GPT Header (EFI PART)".to_string();
    }
    if &data[3..11] == b"NTFS    " {
        return "NTFS Volume Boot Record (VBR)".to_string();
    }
    if &data[3..11] == b"EXFAT   " {
        return "exFAT Volume Boot Record (VBR)".to_string();
    }
    if &data[82..90] == b"FAT32   " {
        return "FAT32 Volume Boot Record (VBR)".to_string();
    }
    if data[510] == 0x55 && data[511] == 0xAA {
        if data[450] == 0xEE {
            return "Protective MBR (Ổ đĩa GPT · 0x55AA)".to_string();
        }
        return "Master Boot Record / Boot Sector (0x55AA)".to_string();
    }
    if data.iter().all(|&b| b == 0) {
        return "Sector trống (All-Zero)".to_string();
    }
    "Dữ liệu thô (Không có chữ ký boot chuẩn)".to_string()
}

/// Format raw bytes as classic 16-bytes-per-row Hex + ASCII dump (read-only forensics view).
pub fn format_hex_dump(data: &[u8], base_offset: u64) -> String {
    let mut out = String::with_capacity(data.len() * 4 + 64);
    for (row_idx, chunk) in data.chunks(16).enumerate() {
        let off = base_offset + (row_idx as u64) * 16;
        out.push_str(&format!("{off:08X}  "));
        for i in 0..16 {
            if i == 8 {
                out.push(' ');
            }
            if i < chunk.len() {
                out.push_str(&format!("{:02X} ", chunk[i]));
            } else {
                out.push_str("   ");
            }
        }
        out.push(' ');
        for &b in chunk {
            let ch = if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            };
            out.push(ch);
        }
        out.push('\n');
    }
    out
}

/// Read-only inspection of 1..=4 sectors at a given LBA (512 bytes/sector).
pub fn read_sector_hex(path: &Path, lba: u64, sectors: usize) -> Result<HexSectorDump, String> {
    let count = sectors.clamp(1, 4);
    let mut file = File::open(path).map_err(|e| {
        format!(
            "Không mở được {} (cần quyền Admin với ổ vật lý): {e}",
            path.display()
        )
    })?;
    let base_offset = lba
        .checked_mul(SECTOR_SIZE)
        .ok_or_else(|| "LBA vượt giới hạn địa chỉ 64-bit.".to_string())?;
    file.seek(SeekFrom::Start(base_offset)).map_err(fmt_err)?;
    let mut buf = vec![0u8; count * (SECTOR_SIZE as usize)];
    let n = file.read(&mut buf).map_err(fmt_err)?;
    if n == 0 {
        return Err(format!("LBA {lba} vượt quá cuối ổ đĩa / tệp ảnh."));
    }
    buf.truncate(n);
    let signature = identify_sector_signature(&buf);
    let dump_text = format_hex_dump(&buf, base_offset);
    Ok(HexSectorDump {
        lba,
        sector_count: count,
        signature,
        dump_text,
    })
}
