# Real hardware: the RTX 2070's BAR0 mapped and read from bare metal (2026-12-29)

## What happened

The USB stick built for increment 6 booted on the target PC. The screen showed
the whole pre-exit log, ending with:

```
paging: test target = 01:00.0 bar base=0x54000000
gpu: NVIDIA card found at 01:00.0 (id 10de:1f02)
shutting down in 5 s
```

After the 5 s hold the machine powered itself off. No freeze, no reboot.

## What that proves

Everything after `exit_boot_services` ran on real hardware for the first time:

1. interrupts: our own IDT, PIC and PIT were armed; five timer ticks arrived;
2. paging: the firmware CR3 was saved, our own page tables were built, CR3
   was switched;
3. MMIO: the GPU's BAR0 (`0x54000000`, 16 MiB) was mapped cache-disabled at
   `MMIO_VA` and a 32-bit register read went through that mapping;
4. the firmware CR3 was restored and the runtime shutdown reset ran.

A fault anywhere in that chain would have vectored to `halt_stub` and frozen
the machine. It powered off, so the chain held. This is the first time bare
metal has touched the GPU's register space on the real card.

## Facts recorded

- Device ID: `10de:1f02` at `01:00.0`. The ID we were missing for weeks.
- `pci.ids` on this machine (`/usr/share/hwdata/pci.ids`) maps `1f02` to
  "TU106 [GeForce RTX 2070]". The card's audio and USB functions (`10f9`,
  `1ada`, `1adb`) are labelled TU106 as well. Our earlier note assumed TU104.
  Correction: the card is TU106-based.
- GPU BARs as the firmware programmed them:
  - BAR0 `0x54000000`, 16 MiB — register space, the GSP door
  - BAR1 `0x40000000`, 256 MiB, prefetchable — video memory window
  - BAR3 `0x52000000`, 32 MiB, prefetchable
  - BAR5 I/O `0x3001`, 0x80
- The increment-6 discovery rule picked `01:00.0`'s first memory BAR on real
  hardware, exactly as designed (NVIDIA preference).
- The rest of the machine, as seen: Samsung NVMe `144d:a808`, Intel Wi-Fi 6E
  `8086:2725`, Intel I219-V `8086:15bc`, 300/Z390-series chipset
  (`a305`, `a323`, `a324`, `a348`).

## What this does not prove

The register read happened at BAR0 offset 0, inside the first 4 KiB page.
The GSP registers live at BAR0 offset `0x110000` and beyond, outside the one
page the paging module maps today. Reaching them needs the next increment:
map the whole BAR, not one page.

## Source of the observations

A phone photo of the target screen (tail of the boot log), transcribed into
`docs/traces/2026-12-29-real-hw-pci-tail.txt`. Device-name mapping from
`/usr/share/hwdata/pci.ids`.