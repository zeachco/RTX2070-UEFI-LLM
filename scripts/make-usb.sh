#!/bin/sh
# Write the UEFI app to a USB stick as a bootable FAT32 ESP.
# Usage: scripts/make-usb.sh /dev/sdX   (whole disk; all data is erased)
#        SUDO=pkexec scripts/make-usb.sh /dev/sdX   uses pkexec instead.
# Spec: specs/010-boot.md (acceptance 3), specs/001-lab.md (setup checklist).
set -eu
cd "$(dirname "$0")/.."
SUDO=${SUDO:-sudo}

dev=${1:?usage: scripts/make-usb.sh /dev/sdX}
[ -b "$dev" ] || { echo "not a block device: $dev" >&2; exit 1; }
name=$(basename "$dev")
[ -d "/sys/block/$name" ] || {
	echo "give the whole disk, not a partition: $dev" >&2
	exit 1
}

# Only a USB stick: refuse anything that is not removable or USB attached
# (specs/001-lab.md: internal drives stay unplugged on the target).
rm_flag=$(cat "/sys/block/$name/removable")
tran=$(lsblk -ndo TRAN "$dev" 2>/dev/null | tr -d ' ')
[ "$rm_flag" = 1 ] || [ "$tran" = usb ] || {
	echo "refusing $dev: not a removable/USB disk (removable=$rm_flag transport=$tran)" >&2
	exit 1
}

# Never the disk that holds the running system.
root_src=$(findmnt -no SOURCE /)
root_disk=$(lsblk -ndo PKNAME "$root_src" 2>/dev/null | tr -d ' ') || root_disk=
[ "$name" != "$root_disk" ] || {
	echo "refusing $dev: it holds the running system" >&2
	exit 1
}

cargo build -p boot --release --target x86_64-unknown-uefi
mkdir -p build/efi/EFI/BOOT
cp target/x86_64-unknown-uefi/release/boot.efi build/efi/EFI/BOOT/BOOTX64.EFI

info=$(lsblk -ndo SIZE,MODEL "$dev" | tr -s ' ')
echo "This erases ALL data on $dev ($info)."
# Print the source image's md5 before the erase, and the stick's md5 after
# the copy below, so a flash can be verified against the build on disk.
srcmd5=$(md5sum "$PWD/build/efi/EFI/BOOT/BOOTX64.EFI" | cut -d' ' -f1)
echo "source BOOTX64.EFI md5: $srcmd5"
printf "Type the device name (%s) to continue: " "$name"
read -r answer
[ "$answer" = "$name" ] || { echo "aborted"; exit 1; }

part=$dev
case "$dev" in
*[0-9]) part="${dev}p1" ;;
*) part="${dev}1" ;;
esac

# Unmount, partition, format, copy and sync in one root call, so sudo or
# pkexec asks for the password once. GPT with one FAT32 EFI System
# Partition covering the stick: the firmware finds \EFI\BOOT\BOOTX64.EFI
# by itself, so no boot entry is needed.
mnt=$(mktemp -d)
# shellcheck disable=SC2016 # the single-quoted block expands inside sh, not here
$SUDO sh -c '
set -eu
dev=$1; part=$2; mnt=$3; src=$4; fwsrc=$5; blsrc=$6; want=$7
for p in "$dev"?*; do
	if [ -b "$p" ]; then umount "$p" 2>/dev/null || true; fi
done
wipefs -a "$dev"
parted -s "$dev" mklabel gpt mkpart ESP fat32 1MiB 100% set 1 esp on
mkfs.vfat -F32 -n METALRTX "$part"
mount "$part" "$mnt"
cp -r "$src" "$mnt/"
# The pinned GSP firmware file lives next to the image, not in the repo: copy
# it to the stick root when present, so a re-flash never loses it. The path
# arrives as an argument: pkexec changes the working directory, so $PWD
# inside this block is not the repo.
if [ -n "$fwsrc" ] && [ -f "$fwsrc" ]; then cp "$fwsrc" "$mnt/"; fi
# Same policy for the pinned GSP bootloader image: on the stick, never
# in the repo.
if [ -n "$blsrc" ] && [ -f "$blsrc" ]; then cp "$blsrc" "$mnt/"; fi
sync
# Verify before unmounting: the app on the stick must be the app that was
# built. A mismatch means the wrong binary got flashed, or a bad copy.
got=$(md5sum "$mnt/EFI/BOOT/BOOTX64.EFI" | cut -d" " -f1)
echo "stick  BOOTX64.EFI md5: $got"
[ "$got" = "$want" ] || {
	umount "$mnt"
	echo "VERIFICATION FAILED: the stick does not carry the new build" >&2
	exit 1
}
echo "verification OK: the stick carries the new build"
umount "$mnt"
' sh "$dev" "$part" "$mnt" "$PWD/build/efi/EFI" "$PWD/build/gsp-570.144.bin" "$PWD/build/bootloader-570.144.bin" "$srcmd5"
rmdir "$mnt"

echo "done: $dev is bootable (EFI/BOOT/BOOTX64.EFI on a FAT32 ESP)"
