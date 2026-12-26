#!/usr/bin/env bash
# KHC Boot 1-Line Installer for macOS (Apple Silicon + Intel · SHA-256 Verified)
# Usage: curl -fsSL https://raw.githubusercontent.com/npst6/khc-boot/main/scripts/install-macos.sh | bash
set -euo pipefail

REPO="npst6/khc-boot"
ARCH="$(uname -m)"
if [ "$ARCH" = "arm64" ]; then
  ASSET="khc-boot-macos-arm64.app.tar.gz"
else
  ASSET="khc-boot-macos-x64.app.tar.gz"
fi

echo "=== KHC Boot Installer (macOS $ARCH · SHA-256 Verified) ==="
TMP="$(mktemp -d /tmp/khc-boot-install-XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

TAG="$(curl -fsSL -H 'User-Agent: KHC-Boot-Installer' "https://api.github.com/repos/$REPO/releases/latest" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n1)"
echo "[1/3] Downloading KHC Boot $TAG ($ASSET)..."
curl -fsSL -o "$TMP/$ASSET" "https://github.com/$REPO/releases/download/$TAG/$ASSET"
curl -fsSL -o "$TMP/SHA256SUMS.txt" "https://github.com/$REPO/releases/download/$TAG/SHA256SUMS.txt"

echo "[2/3] Verifying SHA-256 (Fail-Closed)..."
EXPECTED="$(tr -d '\r' < "$TMP/SHA256SUMS.txt" | grep -E " [ *]?$ASSET\$" | awk '{print $1}' | head -n1)"
ACTUAL="$(shasum -a 256 "$TMP/$ASSET" | awk '{print $1}')"
if [ -z "$EXPECTED" ] || [ "$EXPECTED" != "$ACTUAL" ]; then
  echo "ERROR: SHA-256 verification failed (expected='$EXPECTED', actual='$ACTUAL')!" >&2
  exit 1
fi
echo "  [OK] SHA-256 verified: $ACTUAL"

echo "[3/3] Installing to /Applications/KHC-Boot.app..."
tar -xzf "$TMP/$ASSET" -C "$TMP"
DEST="/Applications/KHC-Boot.app"
if [ -w "/Applications" ]; then
  rm -rf "$DEST"
  mv "$TMP/KHC-Boot.app" "$DEST"
else
  DEST="$HOME/Applications/KHC-Boot.app"
  mkdir -p "$HOME/Applications"
  rm -rf "$DEST"
  mv "$TMP/KHC-Boot.app" "$DEST"
fi
echo "DONE! Installed KHC Boot $TAG -> $DEST"
open "$DEST" || true
