# Real hardware: the firmware loads from the stick (2026-12-29)

## What was confirmed

The operator ran the increments 8-10 build from the USB stick on the target
PC and reported: the screen showed the firmware load line
(`fw: gsp-570.144.bin loaded: 28542040 bytes, checksum 0x...`), the machine
said `shutting down in 5 s`, and it powered off.

This is the first run in which the boot app read a 28.5 MB file from a FAT32
USB stick over UEFI's Simple File System on real hardware, and the first run
in which the post-exit chain (interrupts, 2 MiB large-page MMIO mapping,
window 1, firmware checksum recomputation) ran to completion on the real
card. The clean 5-second shutdown is the pass criterion: a fault anywhere in
that chain would have frozen the machine instead.

## Sources

- Operator's verbal confirmation after the run, 2026-12-29; transcribed into
  `docs/traces/2026-12-29-real-hw-firmware-load.txt`, which labels every
  observed and unobserved line.
- The load path itself: `crates/boot/src/main.rs`, `load_firmware`
  (increment 10, commit `c134e92`).

## Verification

- Not re-runnable here: it is a real-hardware run. The QEMU equivalent
  (`./scripts/test-boot.sh` with the stand-in file) passes.

## What this does not prove

- The intact-vs-mismatch verdict: post-exit output goes only to the raw
  UART and the target has none, so the verdict is invisible on the target.
  The QEMU test asserts the verdict line; on hardware the clean shutdown
  proves only that the recomputation did not fault.
- Nothing about GSP boot: the firmware was read into RAM, never executed.

## Next

- Increment 11: map the GPU's VRAM BAR (the 64-bit prefetchable BAR) through
  window 1 and read through it, the first step of phase 4 placement.
