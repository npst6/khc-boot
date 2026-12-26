# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `3.5.x` (latest) | ✅ Yes |
| `< 3.5.0` | ❌ Upgrade to latest |

## Security Architecture (Windows · WinPE · Linux · macOS)

- **100% Open-Source Pure Rust (MIT):** Zero obfuscated binaries, zero cracked/repackaged commercial tools, reproducible GitHub Actions CI builds.
- **Fail-Closed Integrity Verification:** Every release artifact and self-update download is verified against `SHA256SUMS.txt` (pure-Rust SHA-256) before execution or flashing.
- **Destructive Action Guards:** Dual-layer confirmation, TOCTOU disk re-verification (BusType, FriendlyName, Size), read-back SHA-256 verification after raw USB flashing, and `hiberfil.sys` fast-startup lock checks.
- **Secret & Log Protection:** Automatic redaction of BitLocker 48-digit recovery keys, Windows product keys, passwords, and API/GitHub tokens before writing to `~/.khc-boot/khc-boot.log`. On Linux/macOS, logs and settings enforce `0600` owner-only permissions.
- **Apple macOS Bundle Signing:** Release `.app` bundles are signed (`codesign`) with hardened metadata for Apple Silicon (`arm64`) and Intel (`x86_64`).

## Reporting a Vulnerability

Please **do not** open a public GitHub Issue for security vulnerabilities.
Instead, use **GitHub Private Vulnerability Reporting** (`Security` → `Advisories` → `Report a vulnerability`) on this repository. We aim to acknowledge reports within 48 hours and publish a patched release with verified `SHA256SUMS.txt` promptly.
