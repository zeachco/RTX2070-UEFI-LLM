# 2026-12-28 — Real hardware: escape confirmed + GPU summary line

Task: confirm the exit-boot-services build on the target PC, and make GPU
detection visible on screen.

## The hardware test (target: Gigabyte Aorus, Intel, RTX 2070, no serial)

Booted from the USB stick (F12). Result:

- The PCI scan listed many devices — more than the firmware console could
  draw. So the legacy CF8/CFC config access reaches broadly across buses on
  this board. The worry that it might not reach a GPU behind a PCIe root
  port (which would need ECAM) does not apply here.
- The machine powered off cleanly after the 5 s hold.

A clean power-off is the success signal: the app exited boot services, ran
on its own code (the raw-UART line is invisible here — there is no serial
port), and shut down through a runtime service. `exit_boot_services`, the
bare-metal own-code run, and the runtime reset all worked on real firmware.
This confirms specs/010 acceptance 3 (real-hardware boot) and acceptance 5
(runtime-services-only after the exit) on the target.

## What was built

- A one-line GPU summary in `pci_scan`, printed last (after the full device
  list). The list overflows the console's rows, so this single line is the
  durable answer to "was an NVIDIA card seen?":
  `gpu: NVIDIA card found at bb:dd.f (id 10de:xxxx)`, or
  `gpu: no NVIDIA card found on the PCI bus`.
- `scripts/test-boot.sh` now asserts the `gpu:` line.

## Result

QEMU test passes: the summary prints the "no NVIDIA card" branch (QEMU has
no NVIDIA device). On the target the RTX 2070 was almost certainly among the
enumerated devices but was not individually confirmed on screen (the list
overflowed). The next flash states card detection definitively.