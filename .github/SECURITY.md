# Security Policy – KHC Boot

## Security & Privacy Architecture
KHC Boot is built with **privacy-by-default** and **fail-closed verification**:
- **100% Open Source (MIT):** Every release binary and `KHC-Boot-Live.iso` is compiled transparently on GitHub Actions from public source with zero third-party cracked/patched executables.
- **Fail-Closed SHA-256 Verification:** Self-updates, USB Live ISO updates, and all 3 OS installers verify downloaded artifacts against `SHA256SUMS.txt` before replacing any file.
- **Automatic Secret Redaction:** Diagnostic and crash logs automatically redact 48-digit BitLocker recovery keys, 25-character Windows product keys, and inline passwords.
- **2-Layer Destructive Safety Guards:** All disk formatting, MBR→GPT conversion, WIM apply, BCD restore, and USB raw flashing require explicit confirmation and block system/boot drives by default.
- **Automated Security Auditing:** Every push and weekly schedule runs `cargo-audit` against the RustSec Advisory Database.

## Reporting a Vulnerability
Please report security issues privately via GitHub Security Advisories (`Security -> Report a vulnerability` on `npst6/khc-boot`). Do not open public issues for unpatched vulnerabilities.
