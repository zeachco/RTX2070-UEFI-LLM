# Phase 1 increment 11: window 1 goes to the VRAM BAR (2026-12-29)

## What changed

`crates/boot/src/main.rs`:

- `pci_scan` now also tracks the VRAM BAR candidate: the NVIDIA card's first
  64-bit prefetchable memory BAR. It is printed as a `vram:` line (before the
  GPU summary, which stays last) and stored in a new `static mut VBAR_TARGET`
  with the same carry-across-the-exit pattern as `MMIO_TARGET`.
- After the exit, window 1 (`MMIO_VA2`) maps the VRAM BAR when one was found
  and it is 2 MiB aligned; otherwise it maps the same BAR0 again, the
  increment 9 behaviour. The VRAM read is at offset 0 and read-only, which
  the project rules allow.
- Serial lines: on a machine with the card,
  `paging: window1 mapped to VRAM BAR at 0x... size 0x...; reading [0] via
  w1` and `vram: BAR[0] via w1 = 0x...`; without one, the increment 9 lines
  are unchanged, so `scripts/test-boot.sh` passes untouched.

`specs/020-pcie.md`: interface bullet for the window 1 target choice and
acceptance item 5.

## Sources

- The VRAM BAR identity: the 2026-12-29 real-hardware PCI trace
  (`docs/traces/2026-12-29-real-hw-pci-tail.txt`) lists `bar1: mem64 ...
  prefetchable` at 256 MiB on `01:00.0`.
- 64-bit prefetchable BAR detection reuses the `Bar` descriptor from
  increment 2 (`crates/platform/src/pci.rs`).

## Verification

- `cargo clippy -p boot --target x86_64-unknown-uefi`: 0 warnings.
- `./scripts/test-boot.sh`: PASS. QEMU has no NVIDIA card, so it exercises
  the fallback branch and still prints the increment 9 window 1 lines.

## What this does not prove

- The VRAM branch is unexercised in QEMU (the dummy device has no 64-bit
  prefetchable BAR). It runs for the first time on the next real-hardware
  run: 256 MiB = 128 large-page entries, more than the 8 entries QEMU ever
  maps, so this is also the first test of the >16 MiB path.
- Nothing about GSP boot: reading VRAM offset 0 proves the mapping, not the
  firmware placement that phase 4 will do here.

## Next

- Phase 4: place the booter and the GSP-RM image from the loaded firmware
  buffer into VRAM through window 1, per the WPR2 design in
  `docs/gsp-boot-sequence.md`.