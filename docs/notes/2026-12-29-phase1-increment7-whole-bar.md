# Phase 1 increment 7: whole-BAR mapping (2026-12-29)

## What changed

- `paging::init` now takes the BAR size and maps the whole BAR window, page
  by page, instead of one 4 KiB page.
- The window is capped at 16 MiB (`MAX_MMIO_BYTES`), held in an array of 8
  page tables (`MMIO_PTS`), one table per 2 MiB.
- `init` records the mapped byte count in `MAPPED_BYTES`; `read_mmio32`
  checks the offset against it in debug builds.
- The boot app passes the discovered BAR size from `pci_scan` and reads at
  offset 0x110000 — the GSP block start on the target card — when the BAR is
  large enough.

## Why

The GSP registers live at BAR0 offset 0x110000 and beyond. The increment-6
mapping covered only the first page, so phase 4 code could not reach them.
Mapping the whole BAR0 window makes the GSP door reachable from bare metal.

## Sources

- Page-table layout and PTE bits: same sources as increment 5 (Intel SDM
  Vol 3A section 6.2.5; Linux `arch/x86/include/asm/pgtable_types.h`).
- GSP block offset: `docs/gsp-boot-sequence.md` (NV_PGSP 0x110000, from the
  NVIDIA open-gpu-kernel-modules tu102 headers; re-verify for TU106).

## Verification

- QEMU (q35 + OVMF): the serial log shows
  `paging: test target = 00:01.0 bar base=0x80000000 size=0x1000000`,
  `paging: BAR0[0] = 0x0`, `paging: BAR0[0x110000] = 0x0`, then a clean
  shutdown. The read at 0x110000 is past the first page, so it proves the
  multi-page window works.
- `scripts/test-boot.sh` asserts the new line.
- Clippy clean. Two `manual_div_ceil` warnings were fixed with `div_ceil`.

## What this does not prove

- The value read on QEMU is framebuffer content (0), not a real register.
  The real-hardware read at 0x110000 happens on the next USB stick run.
- The offsets come from tu102 headers; the card is TU106. Re-verify before
  phase 4 register code.

## Next

- Re-flash the USB stick with this build for the next real-hardware run.
- Phase 4: GSP boot sequence, after re-verifying offsets against TU106.
