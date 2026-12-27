# 2026-12-26 — First boot on real hardware

The phase 1 app booted on the spare PC (the one with the RTX 2070) from the
Samsung USB stick, with the internal drives removed, as the plan requires.

## What happened

1. The Samsung Flash Drive FIT (60 GB) was flashed with
   `scripts/make-usb.sh`: GPT, one FAT32 ESP, `EFI/BOOT/BOOTX64.EFI`.
   The NixOS installer image it held was erased.
2. The spare PC booted the stick from its boot menu (F12).
3. The app printed its banner on the screen (the UEFI text console
   fallback path — no serial device was involved) and powered the machine
   off after the 5-second hold.

## What it proves

- `specs/010-boot.md` acceptance 3: the same binary that passes in QEMU
  boots on the real PC. No code change between the two.
- The whole chain works on real firmware: UEFI application loading from a
  FAT32 ESP, the uefi-rs runtime, the pool allocator, and the runtime
  shutdown service.
- The "no disks" rule held: the machine had no internal drives and nothing
  was written.

## Notes for later

- The output went to the text console, not a serial cable. When the serial
  cable is connected to the spare PC, the serial path should be re-checked
  there (the app prefers serial when a Serial IO device exists).
- Phase 0 (reference traces) still needs a Linux boot on the spare PC: the
  drives back in, or a Linux live USB.

## Next

- Phase 1 increment 2: allocator smoke test (this session).
- Workstream B first task: the GSP boot sequence write-up (delegated).