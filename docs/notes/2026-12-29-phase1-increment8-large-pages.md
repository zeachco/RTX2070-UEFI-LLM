# Phase 1 increment 8: 2 MiB large pages for the MMIO window (2026-12-29)

## What changed

The MMIO window at `MMIO_VA` is now mapped with 2 MiB large pages instead of
4 KiB pages. `paging::init` writes one page-directory entry per 2 MiB, with
the PSE bit set, present, writable and cache-disabled (PCD). The old design
held eight 4 KiB page-table pages (16 MiB of window); the new design needs one
page directory, which covers 512 large pages = 1 GiB.

`crates/platform/src/paging.rs`:

- removed `MMIO_PT_SLOTS`, the `MMIO_PTS` table array and the 16 MiB cap;
- `MAX_MMIO_BYTES` is now `ENTRIES * 2 MiB` = 1 GiB, with a compile-time
  assert that the window is exactly one page directory;
- new `LARGE_PAGE_BYTES = 2 MiB`;
- new `can_map(bar_phys) -> bool`: a PSE page-directory entry maps a
  2 MiB-aligned window, so an unaligned BAR base would shift every read. GPU
  BARs are aligned to their size (at least 2 MiB), so this holds on the
  target card; the boot app skips the test when it does not;
- `MAPPED_BYTES` is now counted in 2 MiB chunks.

`crates/boot/src/main.rs`: the post-exit test now checks `can_map(tgt_base)`
before calling `init`, and prints
`paging: BAR base not 2 MiB aligned; MMIO test skips` when it fails.

`specs/020-pcie.md`: the interface bullet and acceptance 4 now describe the
large-page window and the 1 GiB cap.

## Why

Phase 4 (GSP boot) needs the 256 MiB VRAM BAR mapped: the WPR2 carve and the
GSP-RM ELF live in VRAM. With 4 KiB pages that window needs 128 page-table
pages and the old 16 MiB cap would have to be raised by hand. With 2 MiB
large pages the whole BAR fits in one page directory (128 of 512 entries), so
the same mapping code serves BAR0 (16 MiB), the VRAM BAR (256 MiB) and any
larger register window up to 1 GiB. It also removes eight static table pages
from the image.

## Sources

- 2 MiB pages = a page-directory entry with PSE set; 1 GiB pages = a
  page-directory-pointer entry with PSE: Intel SDM Vol 3A section 6.2.5.
- PSE bit number (7): Linux `arch/x86/include/asm/pgtable_types.h`
  (`_PAGE_BIT_PSE`), already cited in increment 5.
- The alignment rule (a large page covers its aligned 2 MiB window) follows
  from the same SDM section: the entry's physical base must be aligned or the
  mapping is shifted.

## Verification

- `cargo clippy -p platform -p boot --target x86_64-unknown-uefi`: clean.
- `./scripts/test-boot.sh`: PASS, qemu exit code 0. The serial log keeps the
  same lines as increment 7 (`paging: BAR0[0] = 0x0`,
  `paging: BAR0[0x110000] = 0x0`, `paging: CR3 restored`), so both reads now
  go through the 2 MiB large-page path (8 entries for the 16 MiB QEMU BAR0).

## What this does not prove

- QEMU's only memory BAR here is 16 MiB, so the large-page path is proven at
  8 entries, not at the 128 entries a 256 MiB BAR needs. The entry arithmetic
  is the same loop, but the VRAM BAR mapping itself is still untested.
- The alignment guard never fires in QEMU (its BARs are aligned); it has not
  been exercised on hardware either.
- Nothing about GSP: the window content is still the dummy device's.

## Next

- Map the VRAM BAR (the 64-bit prefetchable BAR) in phase 4/5; the window now
  fits it.
- Re-flash the USB stick with this build for the next real-hardware run; the
  stick was not plugged in when increment 7 was committed, so that step waits
  for a physical action.