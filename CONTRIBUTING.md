# Contributing to KHC Boot

Thank you for your interest in contributing to **KHC Boot** (MIT License, pure Rust)!

## Rules & Quality Gates
1. **100% Neutral Open-Source:** Do not introduce proprietary brand names, cracked software, or personal file paths.
2. **Minimal Dependencies & Strict Binary Budget:** Keep direct dependencies minimal (`eframe` + `sysinfo`) and keep the Windows MSVC release binary strictly **`< 2.50 MB`**.
3. **Zero Warnings & Passing Tests:** Before opening a PR, run:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --locked --all-targets -- -D warnings
   cargo test --locked
   cargo build --release --locked
   ```
4. **Lessons Learned:** If you fix a real bug or CI regression, add a concise row to `docs/LESSONS-LEARNED.md` along with a unit test or guard in `.github/workflows/ci-guard.yml`.
