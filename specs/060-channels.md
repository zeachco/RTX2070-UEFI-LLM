# 060 — Channels and copy engine (phase 6)

## Purpose

Submit real work to the GPU: a GPFIFO channel, the copy engine, and
semaphores, so buffers can be moved between VRAM and system memory under
program control.

## Scope

In: channel creation through GSP-RM, pushbuffer submission, copy engine
operations, semaphore wait/signal. Out: compute kernels (phase 7).

## Interface

- `crates/gpu::channel`:
  - `Channel::new(gsp) -> Channel` — one GPFIFO channel.
  - `Channel::submit(&mut self, pushbuffer) -> Semaphore` — queue work,
    get a semaphore to wait on.
  - `Semaphore::wait(&self, timeout)` — block until signalled.
- `crates/gpu::copy`: copy between two `VramBuf`s or between a `VramBuf`
  and a `DmaBuffer` (phase 3), through the copy engine.

## Acceptance

1. A known pattern is copied VRAM → system memory → VRAM and verified
   byte-for-byte on the CPU.
2. A semaphore round-trip completes within a documented timeout.
3. The copy runs on real hardware only; in QEMU the code paths are covered
   by unit tests on the pushbuffer encoders.

## Sources

- open-gpu-kernel-modules: channel and pushbuffer setup for GSP-RM; exact
  structures cited in the note written before the code.
- Phase 5 spec for the buffer types.