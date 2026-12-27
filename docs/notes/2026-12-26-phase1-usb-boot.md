# 2026-12-26 — Boot the app from a USB stick on the real PC

Task: `scripts/make-usb.sh`, a small tool to write the UEFI app to a USB
stick for acceptance 3 of `specs/010-boot.md`.

## What was built

- `scripts/make-usb.sh /dev/sdX`: builds `boot.efi`, stages it as
  `EFI/BOOT/BOOTX64.EFI`, then makes a GPT disk with one FAT32 EFI System
  Partition, copies the files, and syncs. It refuses a partition path, a
  disk that is not removable/USB, and the disk holding the running system,
  and asks for the device name before erasing. All root steps run in one
  `sh -c` call, so the password is asked once; `SUDO=pkexec` uses pkexec.
- README: the USB line under Build.
- Written to the 29 GB GIGASTONE stick (`/dev/sda`): GPT, one ESP labelled
  METALRTX, `EFI/BOOT/BOOTX64.EFI` verified identical to the built binary.

## What was learned

- No bootloader is needed for a fixed-path UEFI boot: the firmware looks
  for `\EFI\BOOT\BOOTX64.EFI` on any FAT ESP by itself. Our QEMU virtual
  FAT drive already relied on the same fallback rule.
- Secure Boot must be off, or the firmware will not run an unsigned
  `BOOTX64.EFI`.
- The app uses the firmware's Serial IO protocol. If the target PC's
  firmware does not provide that protocol on COM1, `serial::open()` returns
  `None` and the banner goes to the text console (monitor) instead.

## Test

- `shellcheck scripts/make-usb.sh` and `sh -n`: clean.
- Refusal paths checked on the dev box: partition path, NVMe root disk,
  missing device all exit 1 before any write.
- The stick is written and verified; the real-PC boot is not yet run
  (Oli runs acceptance 3).

## Addendum — flashing the Samsung stick (2026-12-26, evening)

Ran `scripts/make-usb.sh /dev/sda` on the Samsung Flash Drive FIT (60 GB)
via pkexec, with the user's toolchain env exported so the script's cargo
step was a no-op (root has no cargo on PATH by default — the first attempt
stopped there, harmlessly, before any wipe). The stick held a NixOS
installer image; it is erased. Verified after flashing: GPT + FAT32 ESP +
`EFI/BOOT/BOOTX64.EFI`, 27136 bytes, the current phase 1 app with the
5-second hold. The spare PC will boot it with the internal drives removed
(plan rule: USB boot, no disks).
