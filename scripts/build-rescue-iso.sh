#!/usr/bin/env bash
# Builds a 100% open-source, UEFI + Legacy BIOS bootable RigKit-Rescue-Live.iso
# Full Rescue Desktop OS: Debian Bookworm + Full Wi-Fi Firmware + Xorg + Openbox + tint2 Taskbar
# + NetworkManager Wi-Fi GUI + PCManFM + GParted + TestDisk/PhotoRec + chntpw + ddrescue
# + Firefox ESR + Mesa LLVMpipe + RigKit GUI auto-launched!
set -euo pipefail

RIGKIT_BIN="${1:?Usage: build-rescue-iso.sh <path-to-rigkit-linux-x64> <output.iso>}"
OUT_ISO="${2:-RigKit-Rescue-Live.iso}"
WORK="$(mktemp -d /tmp/rigkit-live-XXXXXX)"
trap 'sudo umount -lf "$WORK/chroot/dev/pts" "$WORK/chroot/dev" "$WORK/chroot/proc" "$WORK/chroot/sys" 2>/dev/null || true; sudo rm -rf "$WORK"' EXIT

echo "=== [1/4] Bootstrapping Debian Bookworm live rootfs ==="
sudo debootstrap --arch=amd64 --variant=minbase bookworm "$WORK/chroot" http://deb.debian.org/debian

sudo mount --bind /dev "$WORK/chroot/dev"
sudo mount --bind /dev/pts "$WORK/chroot/dev/pts"
sudo mount -t proc proc "$WORK/chroot/proc"
sudo mount -t sysfs sys "$WORK/chroot/sys"

echo "=== [2/4] Installing Kernel, Wi-Fi Firmware, Full Rescue Desktop & Pro Tools ==="
sudo chroot "$WORK/chroot" /bin/bash -eux <<'CHROOT'
export DEBIAN_FRONTEND=noninteractive
sed -i 's/main$/main contrib non-free non-free-firmware/' /etc/apt/sources.list
apt-get update
apt-get install -y --no-install-recommends \
  linux-image-amd64 live-boot systemd-sysv dbus-x11 \
  firmware-iwlwifi firmware-realtek firmware-atheros firmware-brcm80211 firmware-misc-nonfree \
  wpasupplicant network-manager network-manager-gnome iproute2 iputils-ping curl ca-certificates \
  xserver-xorg-core xserver-xorg-video-fbdev xserver-xorg-video-vesa xserver-xorg-input-all \
  xinit openbox tint2 pcmanfm xfce4-terminal firefox-esr \
  libgtk-3-0 libgl1-mesa-dri libgl1-mesa-glx fonts-dejavu-core adwaita-icon-theme \
  gparted testdisk gddrescue chntpw dislocker \
  smartmontools nvme-cli parted gdisk ntfs-3g exfatprogs dosfstools btrfs-progs mdadm lvm2 \
  pciutils usbutils htop p7zip-full
apt-get clean
rm -rf /var/lib/apt/lists/*
echo "rigkit-rescue" > /etc/hostname

# Auto-login root on tty1 and launch Desktop + RigKit GUI automatically
mkdir -p /etc/systemd/system/getty@tty1.service.d
cat > /etc/systemd/system/getty@tty1.service.d/autologin.conf <<'EOF'
[Service]
ExecStart=
ExecStart=-/sbin/agetty --autologin root --noclear %I $TERM
EOF

# Desktop shortcuts for instant 1-click access
mkdir -p /root/Desktop /root/.config/tint2
cat > /root/Desktop/RigKit.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=RigKit Hardware Lab
Exec=env LIBGL_ALWAYS_SOFTWARE=1 /usr/local/bin/rigkit
Icon=utilities-system-monitor
Terminal=false
EOF
cat > /root/Desktop/GParted.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=GParted Partition Manager
Exec=gparted
Icon=gparted
Terminal=false
EOF
cat > /root/Desktop/Firefox.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Firefox Browser
Exec=firefox-esr
Icon=firefox-esr
Terminal=false
EOF
cat > /root/Desktop/FileManager.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=File Manager
Exec=pcmanfm
Icon=system-file-manager
Terminal=false
EOF
cat > /root/Desktop/Terminal.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Rescue Terminal
Exec=xfce4-terminal
Icon=utilities-terminal
Terminal=false
EOF
chmod +x /root/Desktop/*.desktop

cat > /root/.profile <<'EOF'
if [ -z "${DISPLAY:-}" ] && [ "$(tty)" = "/dev/tty1" ]; then
  exec startx
fi
EOF

cat > /root/.xinitrc <<'EOF'
export LIBGL_ALWAYS_SOFTWARE=1
openbox &
tint2 &
nm-applet &
pcmanfm --desktop &
sleep 2
/usr/local/bin/rigkit &
wait
EOF
chmod +x /root/.xinitrc
CHROOT

sudo cp "$RIGKIT_BIN" "$WORK/chroot/usr/local/bin/rigkit"
sudo chmod +x "$WORK/chroot/usr/local/bin/rigkit"

sudo umount -lf "$WORK/chroot/dev/pts" "$WORK/chroot/dev" "$WORK/chroot/proc" "$WORK/chroot/sys"

echo "=== [3/4] Packing squashfs + GRUB UEFI/Legacy boot tree ==="
mkdir -p "$WORK/iso/live" "$WORK/iso/boot/grub"
sudo mksquashfs "$WORK/chroot" "$WORK/iso/live/filesystem.squashfs" -comp zstd -Xcompression-level 15 -e boot

cp "$WORK/chroot"/boot/vmlinuz-* "$WORK/iso/live/vmlinuz"
cp "$WORK/chroot"/boot/initrd.img-* "$WORK/iso/live/initrd"

cat > "$WORK/iso/boot/grub/grub.cfg" <<'GRUB'
set default=0
set timeout=3

menuentry "RigKit Rescue OS (Full Desktop + Wi-Fi + GParted + RigKit)" {
    linux /live/vmlinuz boot=live quiet splash
    initrd /live/initrd
}

menuentry "RigKit Rescue OS (Safe Graphics - nomodeset)" {
    linux /live/vmlinuz boot=live nomodeset
    initrd /live/initrd
}
GRUB

echo "=== [4/4] Building hybrid UEFI + Legacy BIOS ISO -> $OUT_ISO ==="
grub-mkrescue -o "$OUT_ISO" "$WORK/iso" -- -volid "RIGKIT_LIVE"
ls -lh "$OUT_ISO"
