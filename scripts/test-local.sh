#!/usr/bin/env bash
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

WITH_RELEASE=0
WITH_COV=0
for arg in "$@"; do
  case "$arg" in
    --release) WITH_RELEASE=1 ;;
    --coverage) WITH_COV=1 ;;
  esac
done

echo "=== [1/4] Hygiene Guard ==="
if grep -rnE 'D:\\04_Cai-Dat|D:\\05_Portable-Tools|D:\\Dev-Data' src/; then
  echo "FAIL: Found hardcoded personal path in src/" >&2
  exit 1
fi
echo "  PASS"

echo "=== [2/4] Unit Tests ==="
if command -v cargo-nextest >/dev/null 2>&1; then
  cargo nextest run --locked --no-fail-fast --status-level fail
else
  cargo test --locked --no-fail-fast
fi

echo "=== [3/4] Clippy (-D warnings) ==="
cargo clippy --locked --all-targets -- -D warnings

if [ "$WITH_COV" -eq 1 ]; then
  echo "=== [COV] Full-Project Code Coverage (cargo-llvm-cov) ==="
  cargo llvm-cov --locked --summary-only
fi

echo "=== [4/4] Headless Binary Smoke Test ==="
if [ "$WITH_RELEASE" -eq 1 ]; then
  cargo build --release --locked
  BIN="target/release/khc-boot"
else
  cargo build --locked
  BIN="target/debug/khc-boot"
fi
"$BIN" --version
"$BIN" --self-test
echo "ALL AUTOMATION GATES PASSED!"
