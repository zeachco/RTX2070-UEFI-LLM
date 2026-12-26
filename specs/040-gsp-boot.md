# 040 — GSP firmware boot (phase 4)

## Purpose

Bring the GPU's GSP (GPU System Processor) out of reset using NVIDIA's
signed firmware, exactly as the open drivers do, and talk to it over RPC.
This is the hardest phase and the one most likely to take months.

## Scope

In: loading the pinned GSP firmware image into VRAM, the boot message
sequence, RPC queue setup, and the first RPC round-trip. Out: VRAM
management APIs beyond what boot needs, channels (phase 6).

## Prerequisite: the boot sequence write-up

Workstream B's first task is a document, not code: the Turing GSP boot
sequence with a source citation for every step, written from
NVIDIA's open-gpu-kernel-modules and the in-tree nova-core driver. The
document lands in `docs/gsp-boot-sequence.md` and this spec links to it.
No boot code is written before the document exists.

## Firmware pin

- One GSP firmware version from linux-firmware, recorded here once chosen:
  the file name, the commit or tag it came from, and its licence
  (NVIDIA's licence, redistribution rules checked first).
- The interface changes between releases; the pin never moves without a
  new note and a re-read of the RPC headers.

## Interface

- `crates/gpu::gsp`:
  - `Firmware::load(reader) -> Firmware` — parse the pinned image.
  - `Gsp::boot(bar0, fw) -> Gsp` — the documented boot sequence.
  - `Gsp::rpc(&mut self, method, args) -> Result<...>` — one RPC at a time
    over the queues the boot sequence sets up.

## Acceptance

1. The write-up in `docs/gsp-boot-sequence.md` cites a source file for every
   step (reviewed by workstream D).
2. On real hardware, the GSP reports init complete over RPC (the exact
   status RPC and its expected reply are named in the write-up).
3. Every hardware write made during boot is listed in a review note for
   workstream D before the run.

## Fallback

If phase 4 stalls: keep going on Linux with workstream C's own compute code
on the existing driver. Phases 8 and 9 do not depend on this phase.

## Sources

- NVIDIA open-gpu-kernel-modules (GitHub), the GSP-RM sources; exact files
  are cited per step in `docs/gsp-boot-sequence.md`.
- Linux in-tree nova-core driver (`drivers/gpu/nova-core/`), the Rust
  reference for the same sequence.
- linux-firmware repo for the firmware image.