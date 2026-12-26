#!/usr/bin/env bash
# KHC Boot — Static Pre-Audit Script (Clippy + unsafe/FFI + panic/unwrap + raw disk/EFI/IOCTL)
# Exit codes:
#   0 = Clippy clean & 0 static audit hits
#   1 = Clippy or command failure
#   2 = Clippy clean, static audit hits found (review required)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "=== [1/4] cargo clippy --locked --all-targets -- -D warnings ==="
cargo clippy --locked --all-targets -- -D warnings

# Strip #[cfg(test)] mod tests sections when scanning production Rust code
PY="$(command -v python3 || command -v python)"
scan_prod() {
  local pattern="$1"
  "$PY" - "$pattern" <<'PY'
import pathlib, re, sys
pat = re.compile(sys.argv[1])
root = pathlib.Path("src")
hits = []
for p in sorted(root.rglob("*.rs")):
    if p.name == "tests.rs":
        continue
    lines = p.read_text(encoding="utf-8").splitlines()
    for i, l in enumerate(lines, 1):
        if re.match(r"^\s*#\[cfg\(test\)\]", l):
            if "mod tests" in " ".join(lines[i:i+3]):
                break
        if pat.search(l):
            hits.append(f"{p.as_posix()}:{i}: {l.strip()}")
for h in hits:
    print(h)
print(f"COUNT={len(hits)}")
PY
}

echo "=== [2/4] Production unsafe / extern FFI ==="
OUT_UNSAFE="$(scan_prod '\bunsafe\b|\bextern\s+"')"
echo "$OUT_UNSAFE"
CNT_UNSAFE="$(echo "$OUT_UNSAFE" | awk -F= '/^COUNT=/{print $2}')"

echo "=== [3/4] Production panic / unwrap / expect / todo / unimplemented ==="
OUT_PANIC="$(scan_prod '\.(unwrap|expect)\(|panic!|todo!|unimplemented!')"
echo "$OUT_PANIC"
CNT_PANIC="$(echo "$OUT_PANIC" | awk -F= '/^COUNT=/{print $2}')"

echo "=== [4/4] Production Raw Disk / EFI / IOCTL / Destructive OS calls ==="
OUT_RAW="$(scan_prod 'PhysicalDrive|FSCTL_|IOCTL_|diskpart|Clear-Disk|Format-Volume|bcdboot|reg load|FILE_FLAG_NO_BUFFERING|EFI\\BOOT|bootmgfw')"
echo "$OUT_RAW"
CNT_RAW="$(echo "$OUT_RAW" | awk -F= '/^COUNT=/{print $2}')"

echo "=== SUMMARY: unsafe/FFI=${CNT_UNSAFE} | panic/unwrap=${CNT_PANIC} | raw-disk/EFI=${CNT_RAW} ==="
TOTAL=$((CNT_UNSAFE + CNT_PANIC + CNT_RAW))
if [ "$TOTAL" -gt 0 ]; then
  echo "STATIC AUDIT NOTICE: ${TOTAL} sensitive surface hits detected (exit 2)."
  exit 2
fi
echo "STATIC AUDIT CLEAN (exit 0)."
