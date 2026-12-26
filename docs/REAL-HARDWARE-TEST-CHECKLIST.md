# KHC Boot — Real-Hardware Shop Verification Checklist

Use this 1-page checklist to validate a physical USB built with `KHC-Boot-WinPE-Pro.iso` / `KHC-Boot-WinPE-Lite.iso` across representative shop hardware profiles.

## Target Machine Profiles (3–5 Machines)

| # | Profile | Firmware | Storage / Network Focus | Boot OK? | Disks Visible? | Wi-Fi / LAN OK? | Touchpad OK? | Notes |
| :-: | :--- | :--- | :--- | :-: | :-: | :-: | :-: | :--- |
| 1 | Intel Core 12th–14th Gen Laptop (VMD enabled) | UEFI x64 + Secure Boot ON | Intel VMD/RST NVMe + Intel AX211/BE200 + I2C Touchpad | [ ] | [ ] | [ ] | [ ] | |
| 2 | AMD Ryzen Desktop / Laptop (AM4/AM5) | UEFI x64 + Secure Boot ON | AMD NVMe/RAID + MediaTek MT7921/7922 or Realtek LAN | [ ] | [ ] | [ ] | [ ] | |
| 3 | Legacy / Older PC (Gen 4–8, 4 GB RAM) | Legacy BIOS (CSM) | SATA AHCI SSD/HDD + Realtek 1G LAN | [ ] | [ ] | [ ] | [ ] | |
| 4 | Low-RAM Laptop (2–4 GB RAM, WinPE Lite) | UEFI x64 | `KHC-Boot-WinPE-Lite.iso` memory footprint | [ ] | [ ] | [ ] | [ ] | |
| 5 | BitLocker-Encrypted Windows 11 Laptop | UEFI x64 | 48-digit Recovery Key unlock + BCD/WIM backup | [ ] | [ ] | [ ] | [ ] | |

## Per-Machine Functional Smoke Checks (5 Minutes)
1. **Boot & UI:** Auto-launches `KHC Boot v3.3.0` in Dark Mode, maximized cleanly, crisp Vietnamese text.
2. **Storage & Forensics:** Dashboard lists physical NVMe/SATA drives; test read-only **Kiểm tra GPT (CRC32)** and **Quét bề mặt** (8 MB) without touching customer data.
3. **Compressed Image (`.khcimg`):** On a spare test partition/file, run **Sao Ảnh Nén .khcimg (LZ4 + SHA-256)** → **Kiểm Tra SHA-256 .khcimg** → confirm PASS.
4. **Network & Remote:** Connect Wi-Fi or LAN in **WinPE Shell**; verify **RustDesk Portable** launches if remote support is needed.
5. **Shop Report:** Run **Kiểm tra 1 chạm** → export A4 HTML/PDF report and verify layout in browser/print preview.
