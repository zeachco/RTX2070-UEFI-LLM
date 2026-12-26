# 050 — GPU memory (phase 5)

## Purpose

Allocate VRAM and build GPU page tables so the GPU and the CPU can both
reach the same data. Phases 6 and 7 allocate their buffers through this.

## Scope

In: VRAM allocation through the GSP-RM memory APIs, GPU page table setup,
mapping CPU-visible windows into VRAM. Out: channels and engines (phase 6).

## Interface

- `crates/gpu::mem`:
  - `Vram::alloc(size, alignment) -> VramBuf` — VRAM-backed, with a GPU
    address and an optional CPU mapping.
  - `VramBuf::gpu_addr(&self) -> u64`, `::cpu_ptr(&self) -> Option<*mut u8>`.
  - `Vram::free(buf)` — return a buffer, verified by re-allocation.

## Acceptance

1. A buffer is allocated in VRAM, written by the CPU through the mapping,
   and read back identical.
2. The GPU (via the phase 4 RPC or a minimal copy) can read the same buffer
   — the round-trip is data-verified, not just address-verified.
3. Allocation and free of many buffers leaves no fragmentation failure at
   the sizes phase 6 needs.

## Sources

- open-gpu-kernel-modules GSP-RM client memory APIs; exact RPC names cited
  in `docs/gsp-boot-sequence.md` and in the note written before the code.
- Phase 0 trace for the VRAM size (8 GB on the RTX 2070).