# Phase 4 increment 1: the firmware lands in VRAM (2026-12-29)

## What changed

`crates/platform/src/paging.rs`: two new functions, `write_mmio32_w1` and
`write_mmio8_w1`, the write halves of the window 1 accessors. Same safety
contract as the reads: `map_window1` first, offset inside the mapped size.

`crates/boot/src/main.rs`: after window 1 is mapped, the loaded firmware
buffer is copied into the VRAM mapping at offset 0 (32-bit volatile writes,
byte-wise tail) and the first 1 MiB is read back and compared word by word.
Two serial lines: `vram: copying N bytes to w1 offset 0` and
`vram: readback of first N bytes: match|mismatch`. The readback prefix is
capped at 1 MiB so the unattended machine does not spend tens of seconds on
uncacheable MMIO reads; the copy itself covers the whole buffer.

`scripts/test-boot.sh`: asserts both new lines.

`docs/gsp-boot-sequence.md`: the WPR2 carve arithmetic and the blob's
internal layout are resolved from the driver sources (see below); the six
VBIOS/GPU-state quantities the driver reads instead of computing them are the
new open item.

`specs/040-gsp-boot.md`: acceptance item 5.

## Why offset 0 and not gspFwOffset

The real placement puts the ELF at `gspFwOffset` inside the WPR2 carve, but
that offset depends on six quantities the driver reads from VBIOS or GPU
state (`fbSize`, the VBIOS MMU lock range, `frtsSize`, the WPR end margin,
the two heap sizes). Bare-metal sources for those are not resolved yet.
Offset 0 proves the write path first; the placement arithmetic follows once
the six quantities have sources.

## Sources resolved this increment

- `src/nvidia/src/kernel/gpu/gsp/arch/turing/kernel_gsp_tu102.c` (upstream
  `main`, downloaded and read locally): the full `kgspPopulateWprMeta_TU102`
  body — the top-down carve arithmetic — and `kgspBootstrap_TU102`, whose
  order matches the gate document.
- `src/nvidia/arch/nvalloc/common/inc/gsp/gsp_fw_wpr_meta.h`: `GspFwWprMeta`
  is exactly 256 bytes, magic `0xdc3aae21371a60b3`, revision 1, verified
  `0xa0a0a0a0a0a0a0a0` after the Booter locks the region.
- The blob itself: `gsp-570.144.bin` starts with the ELF magic, class 2,
  `e_machine` `0xF3` (EM_RISCV), `e_type` 1 (ET_REL). So `sizeOfRadix3Elf` is
  the file size and placement means copying the whole blob.

## Verification

- `cargo clippy -p platform -p boot --target x86_64-unknown-uefi`: 0 warnings.
- `./scripts/test-boot.sh`: PASS with both new lines; the QEMU readback
  verdict is `match` (the dummy BAR stores writes).

## What this does not prove

- Nothing about the WPR2 placement or the Booter: offset 0 is not
  `gspFwOffset`, and no metadata struct is written yet.
- On the target the verdict line is UART-only (no serial port), so the next
  hardware run proves only that the copy ran without faulting (the machine
  still powers off).