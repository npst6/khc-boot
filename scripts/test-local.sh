#!/usr/bin/env bash
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

echo "=== [1/4] Hygiene Guard ==="
if grep -rnE 'D:\\04_Cai-Dat|D:\\05_Portable-Tools|D:\\Dev-Data' src/; then
  echo "FAIL: Found hardcoded personal path in src/" >&2
  exit 1
fi
echo "  PASS"

echo "=== [2/4] Unit Tests ==="
cargo test --locked

echo "=== [3/4] Clippy (-D warnings) ==="
cargo clippy --locked --all-targets -- -D warnings

echo "=== [4/4] Headless Binary Smoke Test ==="
if [ "${1:-}" = "--release" ]; then
  cargo build --release --locked
  BIN="target/release/khc-boot"
else
  cargo build --locked
  BIN="target/debug/khc-boot"
fi
"$BIN" --version
"$BIN" --self-test
echo "ALL 4 AUTOMATION GATES PASSED!"
