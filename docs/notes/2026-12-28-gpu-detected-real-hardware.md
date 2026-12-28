# 2026-12-28 — RTX 2070 detected from bare metal on real hardware

## What happened

Re-flashed the USB stick (METALRTX) with the GPU-summary build and booted it on
the target PC (Gigabyte Aorus, Intel, RTX 2070, no serial port) via F12. The app
enumerated the PCI bus, printed the device list (which overflowed the console),
then printed the one-line GPU summary near the bottom of the screen. Oli
reported: "card found at 1.0".

The summary format is
`gpu: NVIDIA card found at {bus:02x}:{dev:02x}.{func} (id {vendor:04x}:{device:04x})`,
so the line read `01:00.0` — bus 1, device 0, function 0. That is the textbook
slot for a primary graphics card: the first device behind the CPU's PCIe root
port (00:01.0). "1.0" was Oli's shorthand for it.

## What this proves

1. **The RTX 2070 is visible from bare metal.** After ExitBootServices the app
   reached the GPU over the legacy CF8/CFC config ports.
2. **CF8/CFC reaches devices behind PCIe root ports on this board.** The earlier
   worry — that legacy config access might only cover bus 0 and that we would
   need ECAM (memory-mapped config) to reach the GPU — does not apply here. The
   card is on bus 1 and was found. No ECAM needed.
3. **Phase 2's core question is answered.** We can find the GPU, so the path to
   GSP boot and GPU memory (specs 040/050) is open.

## What is still open

- **Device ID not recorded.** Oli reported the address, not the `(id 10de:xxxx)`
  part of the line. The exact chip (expected: a TU104 variant for the RTX 2070)
  and its device ID get confirmed the next time we access the GPU and print more
  detail — which is also when we map its BARs.
- **GPU BARs not mapped yet.** BAR *sizing* works (increment 2), but mapping them
  into physical address space needs paging + MMIO (the next bare-metal step).
  Until then we can identify the card but not talk to its registers.
- **Phase 0 trace still missing.** `docs/traces/gpu-info.txt` (the reference
  device ID) needs a Linux boot on the target; deferred.

## Learning

The "print the critical fact as a one-line summary, last" pattern worked. The
full device list overflowed the console, but because the GPU summary is printed
*after* the list it sat near the bottom of the screen and survived the scroll —
Oli could read it during the 5-second pause. When output must survive a console
that scrolls, put the one thing you care about at the end.