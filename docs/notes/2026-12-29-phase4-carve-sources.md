# Phase 4: the six carve quantities get sources (2026-12-29)

## What changed

`docs/gsp-boot-sequence.md`: the last six open quantities of the WPR2 carve
are resolved and cited. No code changed.

## How they were resolved

The C driver splits each quantity into a KERNEL wrapper and a per-architecture
HAL body, and the HAL dispatch tables are generated at build time, so they are
not in the published tree. Chasing them through the C tree dead-ended twice
(the GA102 FB-size register is Ampere-only; `memmgrReadMmuLock` has no Turing
body). The turn-around came from the Linux in-tree nova-core driver, the Rust
reference the specs already name: `drivers/gpu/nova-core/fb/hal/tu102.rs` is
the exact Turing HAL, and `fb.rs` `FbRanges::new` is the whole carve in one
function. The r570_144 bindings file in the same tree carries the heap-size
constants for firmware branch 570, which is our firmware branch (570.144).

Results, all now in the gate document:

- FB size: BAR0 `0x100CE0`, magnitude and scale fields, ECC haircut.
- VGA workspace: display fuse bit `0x21C04` bit 0 plus
  `NV_PDISP_VGA_WORKSPACE_BASE` `0x625F04`; nova's branch logic decides the
  workspace base. Turing publishes no MMU-lock registers, and nova — which
  boots GSP on Turing — never reads them.
- FRTS size: 1 MiB, hard-coded in both the C TU102 body and nova's HAL.
- WPR end margin: 0 on a clean first boot.
- Non-WPR heap: 1 MiB, PMU reserved: 0, both TU102 constants.
- FW heap: 0 + 8 MiB + 96 MiB + per-GiB overhead, clamped to 64..256 MiB.

## Licence note

nova-core is GPL-2.0. Nothing was copied from it: the gate document cites
register offsets, field layouts and numeric constants, which are facts, not
expression. The C driver bodies read are MIT-licensed (open-gpu-kernel-modules).

## Verification

Documentation only; the QEMU test is unchanged and still passes from the
previous commit.

## What this unblocks

The next phase-4 increment can compute the real placement on the target:
read `0x100CE0` through window 0, derive the carve with the nova chain, write
the 256-byte metadata at `gspFwWprStart`, and place the bootloader and the
firmware ELF at their offsets inside window 1's VRAM mapping.