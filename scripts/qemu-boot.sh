#!/bin/sh
# Build the UEFI app and run it in QEMU with OVMF.
# Serial output goes to this terminal; ESC enters the QEMU monitor.
# Spec: specs/010-boot.md (acceptance 2).
set -eu
cd "$(dirname "$0")/.."

cargo build -p boot --release --target x86_64-unknown-uefi

mkdir -p build/efi/EFI/BOOT
cp target/x86_64-unknown-uefi/release/boot.efi build/efi/EFI/BOOT/BOOTX64.EFI
# Fresh NVRAM copy each run: OVMF needs a writable VARS image.
cp -f /usr/share/edk2-ovmf/x64/OVMF_VARS.4m.fd build/OVMF_VARS.fd

exec qemu-system-x86_64 \
	-machine q35 -m 1G \
	-drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2-ovmf/x64/OVMF_CODE.4m.fd \
	-drive if=pflash,format=raw,file=build/OVMF_VARS.fd \
	-drive format=raw,file=fat:rw:build/efi \
	-display none -serial mon:stdio -no-reboot