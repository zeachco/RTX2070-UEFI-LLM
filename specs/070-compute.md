# 070 — First compute kernel (phase 7)

## Purpose

Launch one SM75 kernel on the GPU and get correct results, proving the
whole stack: firmware, memory, channels, and an embedded kernel binary.

## Scope

In: building a vector-add kernel for SM75 on the dev machine (nvcc/ptxas),
embedding the binary, launching it through the phase 6 channel, verifying
results. Out: any kernel beyond vector add; Mesa NAK (a later option).

## Interface

- `crates/gpu::kernel`:
  - `include_smbin!("name")` — embed a `.cubin`/`.sm75` binary built for
    compute_75/sm_75 as a byte array, with the build command recorded in a
    comment.
  - `Kernel::launch(&self, args) -> Result<()>` — set up grid, shared
    memory, parameters; submit through the channel; wait on the semaphore.
- Kernel sources live in `kernels/` with a `build.sh` that pins the nvcc
  version and the `-arch` flags. The exact commands are cited in the note.

## Acceptance

1. Vector add of two 1 MiB float arrays gives results equal to the CPU
   computation within float tolerance.
2. The kernel binary in the repository was built by `kernels/build.sh`
   (recorded command and tool versions in the note).
3. Real hardware run; the QEMU side covers the launcher encoders with unit
   tests.

## Sources

- CUDA binary utilities (nvcc, ptxas) for the target arch sm_75; version
  recorded in the note.
- open-gpu-kernel-modules for the launch descriptor structures; exact
  fields cited in the note written before the code.