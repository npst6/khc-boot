#!/usr/bin/env bash
# KHC Boot 1-Line Installer for Linux x86_64 (SHA-256 Verified)
# Usage: curl -fsSL https://raw.githubusercontent.com/npst6/khc-boot/main/scripts/install-linux.sh | bash
set -euo pipefail

REPO="npst6/khc-boot"
ASSET="khc-boot-linux-x64"
INSTALL_DIR="$HOME/.local/bin"

ARCH="$(uname -m)"
if [ "$ARCH" = "x86_64" ] || [ "$ARCH" = "amd64" ]; then
  ASSET="khc-boot-linux-x64"
elif [ "$ARCH" = "aarch64" ] || [ "$ARCH" = "arm64" ]; then
  ASSET="khc-boot-linux-arm64"
else
  echo "ERROR: Kien truc $ARCH chua co ban dung san. Hay build tu ma nguon: cargo build --release" >&2
  exit 1
fi

echo "=== KHC Boot Installer (Linux $ARCH · SHA-256 Verified · 0 API Rate-Limit) ==="
TMP="$(mktemp -d /tmp/khc-boot-install-XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

BASE_URL="https://github.com/$REPO/releases/latest/download"
echo "[1/3] Downloading latest KHC Boot..."
curl -fsSL -o "$TMP/$ASSET" "$BASE_URL/$ASSET"
curl -fsSL -o "$TMP/SHA256SUMS.txt" "$BASE_URL/SHA256SUMS.txt"

echo "[2/3] Verifying SHA-256 (Fail-Closed)..."
EXPECTED="$(tr -d '\r' < "$TMP/SHA256SUMS.txt" | grep -E " [ *]?$ASSET\$" | awk '{print $1}' | head -n1)"
ACTUAL="$(sha256sum "$TMP/$ASSET" | awk '{print $1}')"
if [ -z "$EXPECTED" ] || [ "$EXPECTED" != "$ACTUAL" ]; then
  echo "ERROR: SHA-256 verification failed (expected='$EXPECTED', actual='$ACTUAL')!" >&2
  exit 1
fi
echo "  [OK] SHA-256 verified: $ACTUAL"

echo "[3/3] Installing to $INSTALL_DIR/khc-boot + Desktop entry..."
mkdir -p "$INSTALL_DIR" "$HOME/.local/share/applications"
install -m 755 "$TMP/$ASSET" "$INSTALL_DIR/khc-boot"
cat > "$HOME/.local/share/applications/khc-boot.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=KHC Boot
Comment=Cross-Platform Hardware Lab, OS Deploy & Rescue Suite
Exec=$INSTALL_DIR/khc-boot
Icon=utilities-system-monitor
Categories=System;Utility;
Terminal=false
EOF
echo "DONE! Run 'khc-boot' or open KHC Boot from your application launcher."
