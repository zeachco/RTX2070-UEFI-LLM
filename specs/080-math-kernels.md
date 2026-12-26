# 080 — Math kernels (phase 8)

## Purpose

The compute library the model needs: matmul, quantised matmul, attention,
norms, and sampling. Each kernel exists twice — a CPU reference in Rust and
the GPU kernel — and the GPU one is only done when it matches the
reference.

## Scope

In: the kernel set below, CPU references with tests, GPU kernels for SM75,
tolerance rules. This work runs on Linux first (workstream C) and does not
wait for phase 7; it only needs phase 0 recorded. Out: the model itself
(phase 9).

## Kernels

| Kernel | Notes |
| --- | --- |
| matmul | f32 accumulate; tile sizes tuned per SM75 shared memory |
| quantised matmul | Q4_K blocks (the model format is Q4_K_M); dequant in-kernel |
| attention | causal, with the KV cache layout from phase 9 |
| norms | RMSNorm and LayerNorm as the Qwen3.5 layers need |
| sampling | temperature, top-k, top-p; deterministic given a seed |

## Interface

- `crates/compute`: one module per kernel; each exposes
  `cpu::run(...)` and (when the GPU path exists) `gpu::run(...)`.
- Tolerances: every kernel spec (in the note) names the max absolute and
  relative error against the CPU reference, and the test enforces it.

## Acceptance

1. Every kernel has CPU-reference tests with hand-computed or property
   based checks.
2. Every GPU kernel matches its CPU reference within the documented
   tolerance on real hardware.
3. The quantised matmul round-trips a Q4_K block dequantised against a
   known-good decoder (llama.cpp output as reference).

## Sources

- llama.cpp source for the Q4_K layout and reference behaviour (licence:
  MIT — checked before any code is copied; behaviour is re-implemented,
  not copied).
- The Qwen3.5 model card / GGUF metadata for which norms and attention
  shapes the model uses.