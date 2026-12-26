#!/usr/bin/env bash
# Builds a 100% open-source, UEFI Secure Boot (Microsoft/Debian signed shim) + Legacy BIOS
# bootable KHC-Boot-Live.iso:
#   - Debian Bookworm + Kernel 6.12 LTS (bookworm-backports) for 2024-2026 Wi-Fi/NVMe/I2C hardware
#   - Full Wi-Fi firmware (Intel, Realtek, Atheros, Broadcom, misc-nonfree)
#   - Full Rescue Desktop: Xorg + Openbox + tint2 Taskbar + nm-applet Wi-Fi GUI + PCManFM + Firefox ESR
#   - Pro Tools: KHC Boot GUI (auto-launched), GParted, Partclone + zstd, TestDisk/PhotoRec,
#     ddrescue, chntpw (Windows password reset), dislocker (BitLocker), smartmontools, nvme-cli
#   - Includes /EFI/BOOT/{BOOTX64.EFI,grubx64.efi,mmx64.efi} on ISO root for Dual-Partition USB boot!
set -euo pipefail

KHC_BOOT_BIN="${1:?Usage: build-rescue-iso.sh <path-to-khc-boot-linux-x64> <output.iso>}"
OUT_ISO="${2:-KHC-Boot-Live.iso}"
WORK="$(mktemp -d /tmp/khc-boot-live-XXXXXX)"
trap 'sudo umount -lf "$WORK/chroot/dev/pts" "$WORK/chroot/dev" "$WORK/chroot/proc" "$WORK/chroot/sys" 2>/dev/null || true; sudo rm -rf "$WORK"' EXIT

echo "=== [1/5] Bootstrapping Debian Bookworm live rootfs ==="
sudo debootstrap --arch=amd64 --variant=minbase bookworm "$WORK/chroot" http://deb.debian.org/debian

sudo mount --bind /dev "$WORK/chroot/dev"
sudo mount --bind /dev/pts "$WORK/chroot/dev/pts"
sudo mount -t proc proc "$WORK/chroot/proc"
sudo mount -t sysfs sys "$WORK/chroot/sys"

echo "=== [2/5] Installing Kernel 6.12 LTS (backports), Secure Boot Shim, Wi-Fi Firmware & Pro Tools ==="
sudo chroot "$WORK/chroot" /bin/bash -eux <<'CHROOT'
export DEBIAN_FRONTEND=noninteractive
cat > /etc/apt/sources.list <<'APT'
deb http://deb.debian.org/debian bookworm main contrib non-free non-free-firmware
deb http://deb.debian.org/debian bookworm-updates main contrib non-free non-free-firmware
deb http://security.debian.org/debian-security bookworm-security main contrib non-free non-free-firmware
deb http://deb.debian.org/debian bookworm-backports main contrib non-free non-free-firmware
APT
apt-get update

# Install modern 6.12 LTS kernel from bookworm-backports without upgrading unrelated base libs
apt-get install -y --no-install-recommends linux-image-amd64/bookworm-backports || \
  apt-get install -y --no-install-recommends linux-image-amd64

apt-get install -y --no-install-recommends \
  live-boot systemd-sysv dbus-x11 polkitd \
  shim-signed grub-efi-amd64-signed \
  firmware-iwlwifi firmware-realtek firmware-atheros firmware-brcm80211 firmware-misc-nonfree \
  wpasupplicant network-manager network-manager-gnome iproute2 iputils-ping curl ca-certificates \
  xserver-xorg-core xserver-xorg-video-fbdev xserver-xorg-video-vesa xserver-xorg-input-all \
  xinit openbox tint2 pcmanfm xfce4-terminal firefox-esr arandr feh librsvg2-bin \
  libgtk-3-0 libgl1-mesa-dri libgl1-mesa-glx fonts-dejavu-core adwaita-icon-theme \
  gparted partclone clonezilla zstd testdisk gddrescue chntpw dislocker sleuthkit wimtools clamav \
  smartmontools nvme-cli hdparm stress-ng memtester parted gdisk ntfs-3g exfatprogs dosfstools e2fsprogs btrfs-progs xfsprogs hfsprogs hfsutils fuse3 cryptsetup mdadm lvm2 \
  usbmuxd ipheth-utils libfsapfs-utils \
  efibootmgr pciutils usbutils htop p7zip-full
apt-get clean
rm -rf /var/lib/apt/lists/*
echo "khc-boot-rescue" > /etc/hostname

# Serial boot readiness marker (used by QEMU/OVMF automated CI boot verification)
cat > /etc/systemd/system/khc-boot-boot-marker.service <<'UNIT'
[Unit]
Description=KHC Boot Live OS Boot Readiness Marker
After=multi-user.target

[Service]
Type=oneshot
ExecStart=/bin/sh -c 'echo "KHC_BOOT_OK $(uname -r)" | tee /dev/console /dev/ttyS0 2>/dev/null || true'

[Install]
WantedBy=multi-user.target
UNIT
ln -sf /etc/systemd/system/khc-boot-boot-marker.service /etc/systemd/system/multi-user.target.wants/khc-boot-boot-marker.service

# Auto-login root on tty1 and launch Desktop + KHC Boot GUI automatically
mkdir -p /etc/systemd/system/getty@tty1.service.d
cat > /etc/systemd/system/getty@tty1.service.d/autologin.conf <<'EOF'
[Service]
ExecStart=
ExecStart=-/sbin/agetty --autologin root --noclear %I $TERM
EOF

# Desktop shortcuts for instant 1-click access
mkdir -p /root/Desktop /root/.config/tint2
cat > /root/Desktop/KHC-Boot.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=KHC Boot Hardware Lab
Exec=env LIBGL_ALWAYS_SOFTWARE=1 /usr/local/bin/khc-boot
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
cat > /root/Desktop/TestDisk.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=TestDisk Partition & Data Recovery
Exec=xfce4-terminal -e "testdisk"
Icon=drive-harddisk
Terminal=false
EOF
cat > /root/Desktop/Clonezilla.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Clonezilla Disk Imaging
Exec=xfce4-terminal -e "clonezilla"
Icon=drive-harddisk
Terminal=false
EOF
cat > /root/Desktop/ClamAV-Scan.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=ClamAV Offline Virus Scanner
Exec=xfce4-terminal -e "bash -c 'echo \"=== KHC Boot ClamAV Offline Scanner ===\"; echo \"Vi du: clamscan -r /mnt/windows\"; exec bash'"
Icon=security-high
Terminal=false
EOF
cat > /root/Desktop/Remote-Support.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Remote Support (RustDesk 1-Click)
Exec=xfce4-terminal -e "bash -c 'echo \"=== KHC Boot Remote Support (RustDesk Open-Source) ===\"; URL=$(curl -fsSL https://api.github.com/repos/rustdesk/rustdesk/releases/latest | grep -oE \"https://[^\"]+x86_64\\.AppImage\" | head -n1); [ -n \"$URL\" ] && curl -fSL \"$URL\" -o /tmp/rustdesk.AppImage && chmod +x /tmp/rustdesk.AppImage && /tmp/rustdesk.AppImage --appimage-extract-and-run || echo \"Can ket noi mang LAN/Wi-Fi/USB Tethering truoc!\"; exec bash'"
Icon=preferences-desktop-remote-desktop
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
cat > /root/Desktop/DisplaySettings.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Display Resolution
Exec=arandr
Icon=preferences-desktop-display
Terminal=false
EOF
cat > /root/Desktop/Reboot.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Reboot PC
Exec=systemctl reboot
Icon=system-reboot
Terminal=false
EOF
cat > /root/Desktop/Shutdown.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Shutdown PC
Exec=systemctl poweroff
Icon=system-shutdown
Terminal=false
EOF

# Sleek dark macOS-style tint2 taskbar configuration
cat > /root/.config/tint2/tint2rc <<'TINT'
rounded = 0
border_width = 0
background_color = #16161a 92
border_color = #ffffff 15
panel_items = LTSC
panel_size = 100% 38
panel_margin = 0 0
panel_padding = 8 4 8
panel_background_id = 1
panel_position = bottom center horizontal
panel_layer = top
taskbar_mode = single_desktop
taskbar_padding = 4 2 6
task_text = 1
task_icon = 1
task_centered = 0
task_font = DejaVu Sans 10
task_font_color = #f0f0f5 100
systray_padding = 6 4 6
systray_icon_size = 20
clock_format = %H:%M  %d/%m/%Y
clock_font = DejaVu Sans Bold 10
clock_font_color = #ffffff 100
clock_padding = 10 4
TINT

# Clean dark gradient SVG wallpaper for KHC Boot Rescue OS
mkdir -p /usr/share/backgrounds
cat > /usr/share/backgrounds/khc-boot.svg <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080">
  <defs>
    <linearGradient id="bg" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#0e1426"/>
      <stop offset="100%" stop-color="#18223e"/>
    </linearGradient>
  </defs>
  <rect width="1920" height="1080" fill="url(#bg)"/>
  <circle cx="1480" cy="400" r="320" fill="#0a84ff" fill-opacity="0.14"/>
  <circle cx="460" cy="820" r="280" fill="#30d158" fill-opacity="0.11"/>
  <text x="960" y="510" text-anchor="middle" fill="#ffffff" font-family="DejaVu Sans" font-size="88" font-weight="bold">KHC Boot</text>
  <text x="960" y="575" text-anchor="middle" fill="#c8dcff" font-family="DejaVu Sans" font-size="26">Open-Source Rescue OS · Hardware Diagnostics · Data Recovery</text>
</svg>
SVG
rsvg-convert -w 1920 -h 1080 /usr/share/backgrounds/khc-boot.svg -o /usr/share/backgrounds/khc-boot.png || true

# Optional open-source RustDesk remote rescue client (non-fatal if upstream URL unavailable)
if curl -fsSL -o /tmp/rustdesk.deb "https://github.com/rustdesk/rustdesk/releases/download/1.3.7/rustdesk-1.3.7-x86_64.deb" 2>/dev/null; then
  apt-get update && apt-get install -y --no-install-recommends /tmp/rustdesk.deb || true
  rm -f /tmp/rustdesk.deb
  cat > /root/Desktop/RustDesk.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=RustDesk Remote Rescue
Exec=rustdesk
Icon=rustdesk
Terminal=false
EOF
fi
chmod +x /root/Desktop/*.desktop

cat > /root/.profile <<'EOF'
if [ -z "${DISPLAY:-}" ] && [ "$(tty)" = "/dev/tty1" ]; then
  exec startx
fi
EOF

cat > /root/.xinitrc <<'EOF'
export LIBGL_ALWAYS_SOFTWARE=1
openbox &
if grep -qw "khc_ultralight=1" /proc/cmdline; then
  # 512 MB RAM Ultra-Light GUI Rescue mode: skip desktop/bar/browser, launch KHC Boot GUI directly (~220 MB RAM)
  sleep 1
  exec /usr/local/bin/khc-boot
fi
tint2 &
nm-applet &
feh --bg-fill /usr/share/backgrounds/khc-boot.png 2>/dev/null || true
pcmanfm --desktop &
sleep 2
/usr/local/bin/khc-boot &
wait
EOF
chmod +x /root/.xinitrc
CHROOT

sudo cp "$KHC_BOOT_BIN" "$WORK/chroot/usr/local/bin/khc-boot"
sudo chmod +x "$WORK/chroot/usr/local/bin/khc-boot"

# Extract Microsoft/Debian-signed UEFI Secure Boot binaries BEFORE unmounting/cleaning
mkdir -p "$WORK/iso/EFI/BOOT" "$WORK/iso/live" "$WORK/iso/boot/grub"
sudo cp "$WORK/chroot/usr/lib/shim/shimx64.efi.signed" "$WORK/iso/EFI/BOOT/BOOTX64.EFI"
sudo cp "$WORK/chroot/usr/lib/shim/mmx64.efi" "$WORK/iso/EFI/BOOT/mmx64.efi" || true
if [ -f "$WORK/chroot/usr/lib/grub/x86_64-efi-signed/gcdx64.efi.signed" ]; then
  sudo cp "$WORK/chroot/usr/lib/grub/x86_64-efi-signed/gcdx64.efi.signed" "$WORK/iso/EFI/BOOT/grubx64.efi"
else
  sudo cp "$WORK/chroot/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed" "$WORK/iso/EFI/BOOT/grubx64.efi"
fi
sudo chown -R "$(id -u):$(id -g)" "$WORK/iso/EFI"

sudo umount -lf "$WORK/chroot/dev/pts" "$WORK/chroot/dev" "$WORK/chroot/proc" "$WORK/chroot/sys"

echo "=== [3/5] Packing squashfs (zstd) + kernel/initrd ==="
sudo mksquashfs "$WORK/chroot" "$WORK/iso/live/filesystem.squashfs" -comp zstd -Xcompression-level 15 -e boot

cp "$WORK/chroot"/boot/vmlinuz-* "$WORK/iso/live/vmlinuz"
cp "$WORK/chroot"/boot/initrd.img-* "$WORK/iso/live/initrd"

cat > "$WORK/iso/boot/grub/grub.cfg" <<'GRUB'
serial --unit=0 --speed=115200 --word=8 --parity=no --stop=1
terminal_input console serial
terminal_output console serial
set default=0
set timeout=3

menuentry "KHC Boot Rescue OS (Full Desktop + Wi-Fi 6E/7 + GParted + Partclone + KHC Boot)" {
    search --no-floppy --file --set=root /live/vmlinuz
    linux /live/vmlinuz boot=live quiet console=tty0 console=ttyS0,115200n8
    initrd /live/initrd
}

menuentry "KHC Boot Rescue OS - Run in RAM (toram · Rut USB van dung binh thuong, RAM >= 2GB)" {
    search --no-floppy --file --set=root /live/vmlinuz
    linux /live/vmlinuz boot=live toram quiet console=tty0 console=ttyS0,115200n8
    initrd /live/initrd
}

menuentry "KHC Boot Rescue OS (Safe Graphics - nomodeset)" {
    search --no-floppy --file --set=root /live/vmlinuz
    linux /live/vmlinuz boot=live nomodeset console=tty0 console=ttyS0,115200n8
    initrd /live/initrd
}

menuentry "KHC Boot Ultra-Light GUI Rescue (512 MB RAM Legacy PC · KHC Boot GUI Only)" {
    search --no-floppy --file --set=root /live/vmlinuz
    linux /live/vmlinuz boot=live nomodeset khc_ultralight=1 console=tty0 console=ttyS0,115200n8
    initrd /live/initrd
}

menuentry "KHC Boot Low-RAM Console Rescue (512 MB RAM Legacy PC · CLI Tools)" {
    search --no-floppy --file --set=root /live/vmlinuz
    linux /live/vmlinuz boot=live nomodeset systemd.unit=multi-user.target console=tty0 console=ttyS0,115200n8
    initrd /live/initrd
}

menuentry "Boot Windows / WinPE on USB or Internal Disk (UEFI)" {
    search --no-floppy --file --set=winroot /efi/microsoft/boot/bootmgfw.efi
    chainloader (${winroot})/efi/microsoft/boot/bootmgfw.efi
}

menuentry "UEFI Firmware Settings (BIOS)" {
    fwsetup
}
GRUB

# Fallback grub.cfg stubs for Debian signed grubx64.efi (searches /EFI/debian/grub.cfg) & Dual-Partition USB
mkdir -p "$WORK/iso/EFI/debian"
cat > "$WORK/iso/EFI/debian/grub.cfg" <<'STUB'
search --no-floppy --file --set=root /boot/grub/grub.cfg
set prefix=($root)/boot/grub
configfile $prefix/grub.cfg
STUB
cp "$WORK/iso/EFI/debian/grub.cfg" "$WORK/iso/EFI/BOOT/grub.cfg"

echo "=== [4/5] Building Signed UEFI x64 + UEFI 32-bit (IA32) FAT image + Legacy BIOS GRUB image ==="
# Build 32-bit UEFI (BOOTIA32.EFI) for older Intel Atom / 32-bit UEFI tablets & laptops (boots 64-bit kernel via EFI Mixed Mode)
if [ -d /usr/lib/grub/i386-efi ]; then
  grub-mkstandalone \
    --format=i386-efi \
    --output="$WORK/iso/EFI/BOOT/BOOTIA32.EFI" \
    --locales="" --fonts="" \
    "boot/grub/grub.cfg=$WORK/iso/EFI/BOOT/grub.cfg"
fi

# Create FAT image containing Microsoft/Debian-signed Shim (x64) + GRUB + IA32 UEFI loader
dd if=/dev/zero of="$WORK/efi.img" bs=1M count=12
mkfs.vfat "$WORK/efi.img"
mmd -i "$WORK/efi.img" ::/EFI ::/EFI/BOOT ::/EFI/debian
mcopy -i "$WORK/efi.img" "$WORK/iso/EFI/BOOT/BOOTX64.EFI" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$WORK/efi.img" "$WORK/iso/EFI/BOOT/grubx64.efi" ::/EFI/BOOT/grubx64.efi
if [ -f "$WORK/iso/EFI/BOOT/BOOTIA32.EFI" ]; then
  mcopy -i "$WORK/efi.img" "$WORK/iso/EFI/BOOT/BOOTIA32.EFI" ::/EFI/BOOT/BOOTIA32.EFI
fi
mcopy -i "$WORK/efi.img" "$WORK/iso/EFI/debian/grub.cfg" ::/EFI/debian/grub.cfg
mcopy -i "$WORK/efi.img" "$WORK/iso/EFI/BOOT/grub.cfg" ::/EFI/BOOT/grub.cfg
if [ -f "$WORK/iso/EFI/BOOT/mmx64.efi" ]; then
  mcopy -i "$WORK/efi.img" "$WORK/iso/EFI/BOOT/mmx64.efi" ::/EFI/BOOT/mmx64.efi
fi
cp "$WORK/efi.img" "$WORK/iso/boot/grub/efi.img"

# Create Legacy BIOS El Torito + Hybrid MBR image
grub-mkstandalone \
  --format=i386-pc \
  --output="$WORK/core.img" \
  --install-modules="linux normal iso9660 biosdisk memdisk search tar ls part_msdos part_gpt fat ntfs exfat" \
  --modules="linux normal iso9660 biosdisk search" \
  --locales="" --fonts="" \
  "boot/grub/grub.cfg=$WORK/iso/boot/grub/grub.cfg"
cat /usr/lib/grub/i386-pc/cdboot.img "$WORK/core.img" > "$WORK/iso/boot/grub/bios.img"

echo "=== [5/5] Building hybrid UEFI Secure Boot + Legacy BIOS ISO -> $OUT_ISO ==="
xorriso -as mkisofs \
  -iso-level 3 \
  -full-iso9660-filenames \
  -volid "KHC_BOOT_LIVE" \
  -eltorito-boot boot/grub/bios.img \
    -no-emul-boot -boot-load-size 4 -boot-info-table \
    --eltorito-catalog boot/grub/boot.cat \
    --grub2-boot-info \
    --grub2-mbr /usr/lib/grub/i386-pc/boot_hybrid.img \
  -eltorito-alt-boot \
    -e boot/grub/efi.img \
    -no-emul-boot \
  -append_partition 2 0xef "$WORK/efi.img" \
  -output "$OUT_ISO" \
  "$WORK/iso"

ls -lh "$OUT_ISO"
