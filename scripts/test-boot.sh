#!/bin/sh
# Build the UEFI app, run it in QEMU headless with the serial port on a
# log file, and check the banner, the allocator smoke test, the PCI scan,
# and the line proving the app kept running after it exited boot services.
# Exits non-zero on failure.
# Specs: specs/010-boot.md (acceptance 2, 4), specs/020-pcie.md (acceptance 1).
set -eu
cd "$(dirname "$0")/.."

cargo build -p boot --release --target x86_64-unknown-uefi

mkdir -p build/efi/EFI/BOOT
cp target/x86_64-unknown-uefi/release/boot.efi build/efi/EFI/BOOT/BOOTX64.EFI
# Increment 10: a deterministic stand-in firmware file on the FAT image so
# the boot app has something to read. The real 28 MB blob is not vendored
# (no licence line in the linux-firmware WHENCE entry).
python3 -c "import sys; sys.stdout.buffer.write(bytes((i*7+3)&0xFF for i in range(65536)))" > build/efi/gsp-570.144.bin
cp -f /usr/share/edk2-ovmf/x64/OVMF_VARS.4m.fd build/OVMF_VARS.fd
# Phase 4 increment 2: the real bootloader image (4 KiB, on the stick in
# production) goes on the FAT image when present, so the boot app has a
# second image to load.
if [ -f build/bootloader-570.144.bin ]; then
	cp -f build/bootloader-570.144.bin build/efi/
fi

set +e
timeout 300 qemu-system-x86_64 \
	-machine q35 -m 1G \
	-drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2-ovmf/x64/OVMF_CODE.4m.fd \
	-drive if=pflash,format=raw,file=build/OVMF_VARS.fd \
	-drive format=raw,file=fat:rw:build/efi \
	-display none -serial stdio -no-reboot \
	>build/serial.log 2>&1
rc=$?
set -e

echo "qemu exit code: $rc (log: build/serial.log)"
[ "$rc" -eq 0 ] || { echo "FAIL: QEMU did not exit cleanly"; exit 1; }
grep -q "phase 1: hello over serial" build/serial.log \
	|| { echo "FAIL: banner not found on serial"; exit 1; }
grep -q "allocator smoke test" build/serial.log \
	|| { echo "FAIL: allocator smoke test line not found"; exit 1; }
grep -q "pci: found" build/serial.log \
	|| { echo "FAIL: pci scan did not run"; exit 1; }
grep -q "vendor=" build/serial.log \
	|| { echo "FAIL: no pci devices listed"; exit 1; }
grep -q "size=0x" build/serial.log \
	|| { echo "FAIL: no BAR sizes reported"; exit 1; }
grep -q "exited boot services" build/serial.log \
	|| { echo "FAIL: boot-services exit line not found"; exit 1; }
grep -q "gpu:" build/serial.log \
	|| { echo "FAIL: gpu summary line not found"; exit 1; }
# Increment 4: the app's own IDT + PIC must have received at least 5 timer
# ticks (it waits for 5 at ~100 Hz, bounded, then reports the count).
ticks=$(grep -o "timer ticks: [0-9]*" build/serial.log | grep -o "[0-9]*" | head -1)
[ "${ticks:-0}" -ge 5 ] \
	|| { echo "FAIL: fewer than 5 timer ticks (got '${ticks:-none}')"; exit 1; }
# Increment 5: own page tables + MMIO mapping. The app must switch CR3 to its
# own tables, read a device BAR through the cache-disabled mapping, and restore
# the firmware CR3 so the runtime shutdown reset still works.
grep -q "paging: test target =" build/serial.log \
	|| { echo "FAIL: MMIO test target not discovered by the PCI scan"; exit 1; }
grep -q "paging: firmware CR4=" build/serial.log \
	|| { echo "FAIL: paging CR4/CR3 line not found"; exit 1; }
grep -q "paging: CR3 switched" build/serial.log \
	|| { echo "FAIL: CR3 switch line not found"; exit 1; }
grep -qF "paging: BAR0[0] =" build/serial.log \
	|| { echo "FAIL: MMIO BAR0 read line not found"; exit 1; }
# Increment 7: the whole BAR window must be mapped, proven by reading at the
# GSP offset (0x110000) inside the 16 MiB BAR.
grep -qF "paging: BAR0[0x110000] =" build/serial.log \
	|| { echo "FAIL: GSP-window BAR0 read line not found"; exit 1; }
# Increment 9: window 1 must map through the second PD chain and read.
grep -qF "paging: window1 mapped" build/serial.log \
	|| { echo "FAIL: window 1 mapping line not found"; exit 1; }
grep -qF "paging: BAR0[0x110000] via w1 =" build/serial.log \
	|| { echo "FAIL: window 1 BAR0 read line not found"; exit 1; }
# Phase 4 increment 1: the firmware image must be copied into the window 1
# mapping and read back. QEMU's dummy BAR stores writes, so the verdict is
# match there; on the target the verdict line goes only to the UART.
grep -qF "vram: copying" build/serial.log \
	|| { echo "FAIL: vram copy line not found"; exit 1; }
grep -qF "vram: readback of first" build/serial.log \
	|| { echo "FAIL: vram readback line not found"; exit 1; }
# Phase 4 increment 2: the carve step must run and, on QEMU (dummy BAR
# reads zero), report the skip instead of a bogus layout.
grep -qF "carve: FB size register" build/serial.log \
	|| { echo "FAIL: carve FB size line not found"; exit 1; }
grep -qF "carve: no usable FB size; skipping" build/serial.log \
	|| { echo "FAIL: carve skip line not found"; exit 1; }
grep -qF "fw: bootloader-570.144.bin loaded" build/serial.log \
	|| { echo "FAIL: bootloader load line not found"; exit 1; }
# Increment 10: the firmware file must load from the FAT image and survive
# the boot-services exit with its checksum intact.
grep -q "fw: gsp-570.144.bin loaded" build/serial.log \
	|| { echo "FAIL: firmware load line not found"; exit 1; }
grep -q "fw: buffer intact across the exit" build/serial.log \
	|| { echo "FAIL: firmware post-exit intact line not found"; exit 1; }
grep -q "paging: CR3 restored" build/serial.log \
	|| { echo "FAIL: CR3 restore line not found"; exit 1; }
echo "PASS: banner + allocator + pci + BARs + gpu summary + bare-metal exit + ${ticks} timer ticks + paging/MMIO on serial, clean shutdown"
