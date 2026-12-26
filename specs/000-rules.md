# 000 — Rules and workstreams

## Purpose

The ground rules for every agent and every change in this repository, and the
split of work into streams. These rules come from the project plan and are
not negotiable per task.

## Scope

In: conduct rules, hardware safety rules, workstream definitions, phase
order. Out: any technical design (the phase specs own that).

## Hardware safety rules

1. Never write to VBIOS, EEPROM, UEFI variables, or voltage, clock, and fan
   controls.
2. Never write to disks. The target boots from USB with internal drives
   unplugged.
3. Test in QEMU or on Linux first. Only Oli runs code on real hardware.
4. Every register or structure must cite its source file. No guessed values.
5. Check each source's licence before copying code.
6. Every task ends with a test and a short note on what was learned. The note
   goes in `docs/notes/`, dated, one file per task.

## Workstreams

- **A, platform**: phases 1 to 3. UEFI boot, PCIe, DMA. Crates `platform`,
  `boot`.
- **B, GPU driver**: phases 4 to 7. GSP boot, VRAM, channels, kernel launch.
  Crate `gpu`. Starts by reading and documenting the boot sequence while A
  works.
- **C, compute and model**: phases 8 and 9, on Linux. Crates `compute`,
  `gguf`, `infer`.
- **D, verification**: reference traces, tests, and review of every hardware
  write. Crate `verify`, `tools/`, `docs/traces/`.
- **E, network** (added beyond the plan): the Ethernet link and the web
  admin. Crate `net`. Independent of the GPU phases.

## Phase order

Each phase depends on the one before, except where a spec says otherwise.
Phase 8 and 9 work can start on Linux after phase 0 is recorded. Phases 4 to
7 need real hardware because QEMU does not emulate this GPU.

| Phase | Spec | Workstream | Done when |
| --- | --- | --- | --- |
| 0. Lab | `001-lab.md` | D | Reference logs saved |
| 1. Boot | `010-boot.md` | A | Boots in QEMU and on the PC |
| 2. PCIe | `020-pcie.md` | A | Correct chip ID printed |
| 3. DMA | `030-dma.md` | A | DMA buffer tests pass |
| 4. GSP boot | `040-gsp-boot.md` | B | GSP reports init complete |
| 5. GPU memory | `050-gpu-memory.md` | B | Data round-trips through VRAM |
| 6. Channels | `060-channels.md` | B | GPU copy verified |
| 7. Compute | `070-compute.md` | B | Vector add gives correct results |
| 8. Math kernels | `080-math-kernels.md` | C | Matches CPU reference |
| 9. Inference | `090-inference.md` | C | Output matches llama.cpp |
| 10. Agent | `100-agent.md` | — | One tool call works end to end |
| 11. Network | `110-network.md` | E | Web admin reachable from the dev machine |

## Key decisions (from the plan)

- **GSP firmware**: NVIDIA's signed GSP firmware from linux-firmware, driven
  over RPC like the open drivers. Pin one version, since the interface changes
  between releases.
- **No CUDA**: compute kernels are built on the dev machine for SM75 and
  embedded as binaries. Start with nvcc/ptxas; Mesa's NAK is a later option.
- **Debug output**: serial port, with the UEFI framebuffer as backup.
- **Hardware**: confirm the exact PCI device ID first; 2070 variants use
  different chips.

## Sources

- Project plan: "Bare-metal Rust LLM on RTX 2070" (December 2026), the
  document this repository implements.