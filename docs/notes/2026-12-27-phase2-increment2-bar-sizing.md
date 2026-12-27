# 2026-12-27 — Phase 2 increment 2: BAR sizing

Task: specs/020-pcie.md increment 2. Size the BARs of every device.

## What was built

- `platform::pci::read_bars`: reads all six BAR slots of a function and sizes
  each with the standard write-then-read probe (save the BAR, write all ones,
  read back the size mask, restore). Handles 32-bit memory, 64-bit memory
  (both slots), I/O, and prefetchable BARs.
- `Bar` descriptor: index, base, size, is_io, is_64bit, prefetchable.
- The boot app prints each device's BARs.
- `scripts/test-boot.sh` asserts BAR sizes were reported.

## What was learned

- QEMU q35 BAR sizing works. The VGA framebuffer came back as 16 MB
  prefetchable at 0x80000000; the IDE controller's I/O BARs as 32 and 64
  bytes; other memory BARs as powers of two. Base addresses returned as real
  values, not 0xFFFFFFFF, so the save-and-restore worked and the devices kept
  working (QEMU shut down cleanly).
- Size formulas: memory BAR `size = ~(probe & 0xFFFF_FFF0) + 1` (32-bit) or
  `~(64-bit combined probe) + 1`; I/O BAR clears bits 0:1 then `~+1`, masked
  to 16 bits.
- QEMU exposes no 64-bit BAR, so that path is not exercised here. The formula
  is checked by hand and the GPU's VRAM aperture will exercise it on target.
- The probe is safe on live devices because each BAR is restored.

## Result

QEMU test passes: banner + allocator + pci scan + BARs, clean shutdown.
Acceptance 3's sizing probe is verified in QEMU. "The GPU's BARs, including
the large 64-bit VRAM BAR, are mapped" waits for the real card (phase 0 trace
plus target).