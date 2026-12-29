# Phase 1 increment 9: a second MMIO window for the VRAM BAR (2026-12-29)

## What changed

`crates/platform/src/paging.rs` gained a second MMIO window:

- `pub const MMIO_VA2: u64 = MMIO_VA + (1 << 30);` — one GiB above window 0.
  Adding 1 GiB changes only the page-directory-pointer index (30..38), not
  the PML4 index (39..47), so window 1 hangs off `PDPT_MMIO[1]` of the same
  `PML4[273]`. Three compile-time asserts pin that: PML4 index 273, PDPT
  index 1, PD index 0.
- A new static page directory `PD_MMIO2` and a new `MAPPED_BYTES1`.
- `map_window1(bar_phys, bar_size)` writes `PDPT_MMIO[1] -> PD_MMIO2` and
  fills PD_MMIO2 with 2 MiB large pages, same flags as window 0 (present,
  writable, PCD, accessed, dirty, PSE). It must run after `init`, which
  installs the PML4 and PDPT chain window 1 hangs off.
- `read_mmio32_w1(offset)` reads through the window 1 mapping.

`crates/boot/src/main.rs`: after the window 0 reads, the post-exit test maps
the same target BAR through window 1 and reads offset 0x110000 through it,
printing `paging: window1 mapped; ...` and `paging: BAR0[0x110000] via w1 =`.

`scripts/test-boot.sh`: two new assertions for those lines.

`specs/020-pcie.md` and `specs/040-gsp-boot.md` record the window and the
firmware pin / placement design (see below).

## Why

Phase 4 (GSP boot) has to place the booter and the GSP-RM image in VRAM.
VRAM lives behind the card's 64-bit prefetchable BAR (256 MiB on this card),
a second physical window next to BAR0. Window 0 stays on BAR0 (registers);
window 1 will take the VRAM BAR. Mapping the same BAR twice in the test
proves the window 1 path in QEMU, where no second aligned BAR exists.

## Sources

- PDPT entry with a different index maps a different 1 GiB region of the
  same PML4 entry; large pages at the PD level: Intel SDM Vol 3A section
  6.2.5 (same section already cited for increments 5 and 8).
- Firmware pin facts (file name, size, WHENCE links and Origin line, missing
  License line, bootloader files, WPR meta fields): NVIDIA/linux-firmware
  `WHENCE` and `src/nvidia/arch/nvalloc/common/inc/gsp/gsp_fw_wpr_meta.h`,
  checked 2026-12-29; recorded in `specs/040-gsp-boot.md` and
  `docs/gsp-boot-sequence.md`.

## Verification

- `cargo clippy -p platform -p boot --target x86_64-unknown-uefi`: clean.
- `./scripts/test-boot.sh`: PASS, qemu exit code 0. Serial log gains
  `paging: window1 mapped; reading BAR0[0x110000] via w1` and
  `paging: BAR0[0x110000] via w1 = 0x0`, then the usual CR3 restore and
  clean shutdown.

## What this does not prove

- Window 1 is proven with the same 16 MiB BAR mapped twice (8 large pages),
  not with a 256 MiB VRAM BAR. The entry loop is identical, but the VRAM
  mapping itself is still untested.
- Nothing about GSP boot: no firmware is loaded yet, and the WPR2 carve
  arithmetic and the blob's internal layout remain open `[verify]` items in
  `docs/gsp-boot-sequence.md`.

## Next

- Phase 4 code: read `gsp-570.144.bin` from the USB stick over UEFI's Simple
  File System before the exit, map the VRAM BAR through window 1, and place
  the booter and image per the WPR2 design.
- Re-flash the USB stick when the physical stick is plugged in; the stick
  still holds the increment-7 build.