# 2026-12-27 — GSP boot sequence research (gate document)

Task: workstream B, first task. Write `docs/gsp-boot-sequence.md`, the hard
gate for phase 4 (GSP boot) code. No GPU code before it.

## What was learned

- The RTX 2070 (Turing, TU104) has a GSP. GSP hardware was introduced with
  the Turing family; Volta and older have none. Confirmed from NVIDIA sources
  (developer forum, open-gpu-kernel-modules issue #18). So the plan's GSP
  approach is valid for this card.
- GSP is a RISC-V (RV64IMAC) core running GSP-RM, NVIDIA's Resource Manager.
  The host boots the GSP and then talks to it over RPC; it does not program
  most GPU registers directly the old way.
- The boot sequence, from the NVIDIA open driver's `kgspBootstrap_TU102`
  (`kernel_gsp_tu102.c`), cross-checked against a real-silicon TU104
  observation (open-iov):
  WPR2 setup -> FWSEC/FRTS -> reset into RISC-V -> mailbox init-args write ->
  Booter Load -> FALCON_OS start write -> active check -> GSP-RM init RPCs.
- GSP firmware for Turing is `gsp_tu10x.bin`, NVIDIA-signed, shipped in
  linux-firmware. It is loaded into a protected VRAM region (WPR), which does
  not touch VBIOS/EEPROM, so it stays inside the project rules.

## Open items (marked [verify] in the doc)

- Exact BAR0 offsets for the registers used.
- WPR2 carve-out details.
- How a bare-metal app places `gsp_tu10x.bin` (no OS firmware loader).
- RPC message format and the init RPC sequence.

## Result

First draft of the gate document written, with a source per step. No code
written, per the gate. Next: resolve the [verify] items before phase 4 code.