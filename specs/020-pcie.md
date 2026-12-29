# 020 — PCIe enumeration and BAR mapping (phase 2)

## Purpose

Find the GPU on the PCI bus from bare metal, map its BARs, and read the
device ID register, to confirm which Turing chip the card actually is.

## Scope

In: config-space access (CF8/CFC port method first, ECAM if the firmware
provides it), bus/device enumeration, BAR sizing, and mapping a BAR into the
app's address space as cache-disabled MMIO through the app's own page tables
(after boot-services exit). Also reading the vendor/device ID at config
offset 0x00.
Out: any GPU-specific register use beyond identification.

## Interface

- `crates/platform::pci`:
  - `config_read(bus, dev, func, offset) -> u32` and `config_write` (the
    only two functions that touch config space; every caller is reviewable).
  - `Bar` descriptor: index, base, size, 64-bit flag, prefetchable flag.
  - `enumerate() -> Vec<PciDevice>` walking bus 0..=255, dev 0..=31,
    func 0..=7, filtering multi-function devices.
- `crates/platform::paging` (own page tables, phase 1 increment 5; whole-BAR
  window from increment 7):
  - `init(bar_phys, bar_size)` builds a four-level page table that
    identity-maps 16 GiB of RAM with 1 GiB pages and maps the whole BAR
    window cache-disabled at `MMIO_VA` with 2 MiB large pages
    (page-directory entries with PSE set; clamped to 1 GiB), then loads CR3.
  - `can_map(bar_phys) -> bool` reports whether the BAR base is 2 MiB
    aligned, the large-page requirement; the boot app skips the test when
    it is not.
  - `MMIO_VA2`, `map_window1(bar_phys, bar_size)` and `read_mmio32_w1(offset)`:
    a second window one GiB above the first (PDPT index 1 of the same PML4
    entry, own page directory), for the VRAM BAR in phases 4 and 5. The window 1 target is chosen by the scan (increment 11): the NVIDIA card's
    64-bit prefetchable BAR when present, else the same BAR0 as window 0.
  - `read_mmio32(offset) -> u32` reads a 32-bit register from the mapped
    window; `offset` must be below the mapped size.
  - `read_cr3()` / `write_cr3(v)` save and restore the firmware page-table
    root around the switch.
- The boot app prints every GPU found: vendor, device, revision, subsystem,
  BARs, and selects the MMIO test target (an NVIDIA GPU's first memory BAR,
  else the first memory BAR of any device) for the post-exit paging test.

## Acceptance

1. In QEMU (with a dummy PCI device or virt), enumeration lists devices and
   reads their IDs.
2. On the real PC, the printed device ID matches the value recorded in
   `docs/traces/gpu-info.txt` (phase 0). The chip is then identified as one
   of the known RTX 2070 variants; the exact ID decides the SM and GSP
   firmware file used later.
3. BAR sizes are read by the write-then-read sizing probe, and the GPU's
   BARs (including the large 64-bit BAR for VRAM) are mapped.
4. The app's own page tables work end-to-end: after `exit_boot_services` the
   app saves the firmware CR3, switches to its own tables (identity-mapped
   RAM plus the whole BAR window mapped cache-disabled at `MMIO_VA`), reads a
   32-bit value from the mapped BAR through that mapping — including at the
   GSP register offset 0x110000, beyond the first page — and restores the
   firmware CR3 so the runtime shutdown reset still works. QEMU proves this
   against the dummy device at `00:01.0`, reading at both offset 0 and
   0x110000. The second window (increment 9) is proven by mapping the same
   BAR a second time at `MMIO_VA2` and reading 0x110000 through it. The same build (increments 8-10) ran on the real PC on 2026-12-29: the
   firmware loaded from the stick and the machine powered off after the
   5-second hold, which proves the post-exit chain ran without faulting. On
   2026-12-29 the same path ran on the real PC: it mapped the
   RTX 2070's BAR0 at `0x54000000`, read a register through the mapping, and
   shut down cleanly. Since increment 8 the window is mapped with 2 MiB
   large pages (one page directory = 1 GiB), so the 256 MiB VRAM BAR fits
   the same window. The BAR to map is
   discovered by the PCI scan, which prefers an NVIDIA GPU's first memory BAR
   and otherwise takes the first memory BAR of any device. It is not a
   hardcoded address.
5. Increment 11 points window 1 at the VRAM BAR: the NVIDIA card's 64-bit
   prefetchable memory BAR (256 MiB on the RTX 2070), mapped with the same
   2 MiB large pages and read at offset 0, read-only. The QEMU fallback keeps
   window 1 on BAR0, because the dummy device has no 64-bit prefetchable BAR.

## Sources

- PCI Express base specification knowledge as used by the Linux kernel:
  `drivers/pci/probe.c` and `drivers/pci/access.c` in the kernel source,
  for the CF8/CFC sequence and BAR sizing.
- Paging structure and control registers: Intel SDM Vol 3A section 4.10
  (paging operation, the CR3 load and the TLB flush it implies) and section
  6.2.5 (1 GiB pages via a PDPE with PSE set); Linux
  `arch/x86/include/asm/pgtable_types.h` (PTE bit numbers) and
  `arch/x86/include/asm/pgtable_64_types.h` (four-level layout).
- The phase 0 trace `docs/traces/gpu-info.txt` for the expected IDs.
- `linux-firmware` repo for matching the chip to a GSP firmware file.