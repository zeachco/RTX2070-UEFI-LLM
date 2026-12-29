# Phase 1 increment 6: the MMIO target comes from the PCI scan (2026-12-29)

## What changed

Increment 5 proved the app can build its own page tables, map one device BAR
cache-disabled, read a register through the mapping, and restore the firmware
CR3. But the BAR address it mapped was hardcoded (`0x80000000`, the QEMU VGA
framebuffer). That only works in QEMU.

This increment removes the hardcode. The PCI scan now picks the MMIO test
target and records it, and the post-exit test maps whatever it found.

## How the target is chosen

While walking the bus, `pci_scan` remembers every memory BAR (not I/O BAR).
After the walk it picks:

1. an NVIDIA GPU's first memory BAR, if an NVIDIA card is present; else
2. the first memory BAR of any device.

On QEMU there is no NVIDIA card, so it picks the first memory BAR: the
`00:01.0` (1234:1111) framebuffer at `0x80000000`. That is the same address as
before, but now discovered instead of hardcoded. On the real PC an RTX 2070 is
present, so it picks the GPU's BAR0, the register space that holds the GSP
mailbox and falcon registers (phase 4).

## Carrying the target across the exit

The scan runs while the allocator is alive. The MMIO test runs after
`exit_boot_services`, when there is no allocator. So the scan stores the chosen
BAR base in a `static mut MmioTarget`, and the test reads it back.

Edition 2024 forbids references to a `static mut`. The test therefore reads the
fields through a raw pointer (`core::ptr::addr_of!` plus an `unsafe` block),
not `&MMIO_TARGET`. The scan writes it once, before the exit; the test only
reads it, after. No aliasing, no race.

## Verification

`scripts/test-boot.sh` now also asserts the discovery line. Serial log:

```
paging: test target = 00:01.0 bar base=0x80000000
gpu: no NVIDIA card found on the PCI bus
paging: firmware CR4=0x668 CR3=0x3f401000
paging: mapping BAR at 0x80000000
paging: CR3 switched; reading BAR0[0]
paging: BAR0[0] = 0x0
paging: CR3 restored
```

QEMU exit code 0, clean shutdown. Clippy clean.

## What is next

On the real PC this build maps the RTX 2070's BAR0 and reads its first
register. That is the next physical step (it needs Oli at the machine), and it
is the proof-of-concept for touching GSP registers in phase 4.