# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `3.5.x` (latest on `main`) | Yes |
| `< 3.5.0` | No |

## Security Design Guarantees
- **100% Open-Source (MIT):** Zero third-party closed-source cracks, patches, or telemetry.
- **Fail-Closed Integrity:** Self-updater and USB ISO updater verify `SHA256SUMS.txt` fail-closed before replacing any executable or ISO.
- **Pure-Rust Authenticated Encryption:** `KHC Crypto Vault` (`.khcenc`) uses RFC 8439 ChaCha20-Poly1305 AEAD + PBKDF2-HMAC-SHA256 (100,000 iterations) + OS CSPRNG (`BCryptGenRandom` / `/dev/urandom`).
- **Destructive Action Guards:** Disk formatting, USB flashing, offline registry edits, and OS deployment require explicit confirmation checkboxes and protect active boot/system drives.

## Reporting a Vulnerability
Please report security issues privately via **GitHub Security Advisories** (`Security` tab -> `Report a vulnerability`) rather than opening a public issue. Include reproduction steps and affected OS/version. We aim to acknowledge reports within 48 hours.
