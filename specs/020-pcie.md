# 020 — PCIe enumeration and BAR mapping (phase 2)

## Purpose

Find the GPU on the PCI bus from bare metal, map its BARs, and read the
device ID register, to confirm which Turing chip the card actually is.

## Scope

In: config-space access (CF8/CFC port method first, ECAM if the firmware
provides it), bus/device enumeration, BAR sizing and mapping into physical
address space, reading the vendor/device ID at config offset 0x00.
Out: any GPU-specific register use beyond identification.

## Interface

- `crates/platform::pci`:
  - `config_read(bus, dev, func, offset) -> u32` and `config_write` (the
    only two functions that touch config space; every caller is reviewable).
  - `Bar` descriptor: index, base, size, 64-bit flag, prefetchable flag.
  - `enumerate() -> Vec<PciDevice>` walking bus 0..=255, dev 0..=31,
    func 0..=7, filtering multi-function devices.
- The boot app prints every GPU found: vendor, device, revision, subsystem,
  BARs.

## Acceptance

1. In QEMU (with a dummy PCI device or virt), enumeration lists devices and
   reads their IDs.
2. On the real PC, the printed device ID matches the value recorded in
   `docs/traces/gpu-info.txt` (phase 0). The chip is then identified as one
   of the known RTX 2070 variants; the exact ID decides the SM and GSP
   firmware file used later.
3. BAR sizes are read by the write-then-read sizing probe, and the GPU's
   BARs (including the large 64-bit BAR for VRAM) are mapped.

## Sources

- PCI Express base specification knowledge as used by the Linux kernel:
  `drivers/pci/probe.c` and `drivers/pci/access.c` in the kernel source,
  for the CF8/CFC sequence and BAR sizing.
- The phase 0 trace `docs/traces/gpu-info.txt` for the expected IDs.
- `linux-firmware` repo for matching the chip to a GSP firmware file.