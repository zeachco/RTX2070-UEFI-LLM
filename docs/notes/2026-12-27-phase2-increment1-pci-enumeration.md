# 2026-12-27 — Phase 2 increment 1: PCIe enumeration

Task: specs/020-pcie.md increment 1. Find the devices on the PCI bus from
bare metal and read their IDs.

## What was built

- `crates/platform::pci`: `config_read`/`config_write` over the legacy CF8/CFC
  ports (x86 `in`/`out` via inline asm), `enumerate()` walking bus 0..=255,
  device 0..=31, function 0..=7, and a `PciDevice` descriptor. A
  multi-function device is walked across all of its functions.
- The boot app (`pci_scan`) prints every device found and flags NVIDIA
  (vendor 0x10DE).
- `scripts/test-boot.sh` now asserts the scan ran and listed devices.

## What was learned

- CF8/CFC works from a UEFI app in QEMU q35: the scan found 6 devices and read
  their IDs (Q35 host bridge 8086:29c0, ICH10 southbridge 8086:2918, and
  others).
- Multi-function walking works: the ICH10 at 00:1f exposed functions 0, 2 and
  3; function 1 was empty and was skipped correctly.
- Inline asm compiles for x86_64-unknown-uefi. On edition 2024 the `unsafe`
  must be scoped to the asm itself; an `unsafe fn` body is safe by default, so
  the port helpers are plain functions with an inner `unsafe { asm! }`.
- QEMU has no NVIDIA device, so the GPU flag does not appear here. On the real
  RTX 2070 the vendor 0x10DE device will show.
- Caveat for the real PC: CF8/CFC may not reach a PCIe device that sits behind
  a PCIe root port; ECAM (memory-mapped config) may be needed there. The spec
  allows ECAM as a fallback. Confirm on target.

## Result

QEMU test passes: banner + allocator + pci scan, clean shutdown. Acceptance 1
(enumeration lists devices and reads their IDs in QEMU) is met.