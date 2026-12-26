# metal-RTX2070-runner

A bare-metal Rust program that boots with no OS, drives an NVIDIA RTX 2070
(Turing, SM75) through its GSP firmware, and runs Qwen3.5-9B (Q4_K_M, text
only) with tool calling. The purpose is learning.

The full plan lives in `specs/`. Every feature has a spec file there before
or together with its code. Read `specs/README.md` first.

## Layout

| Path | What it is | Specs |
| --- | --- | --- |
| `crates/platform` | Bare-metal library: serial log, MMIO, memory map, allocator, interrupts, PCIe, DMA (phases 1-3, workstream A) | `specs/010-boot.md` .. `specs/030-dma.md` |
| `crates/boot` | The UEFI application that boots the platform (phase 1) | `specs/010-boot.md` |
| `crates/gpu` | GSP firmware boot, RPC, VRAM, channels, kernel launch (phases 4-7, workstream B) | `specs/040-gsp-boot.md` .. `specs/070-compute.md` |
| `crates/compute` | Math kernels: matmul, quantised matmul, attention, norms, sampling (phase 8, workstream C) | `specs/080-math-kernels.md` |
| `crates/gguf` | GGUF model file parser (workstream C) | `specs/090-inference.md` |
| `crates/infer` | Tokenizer, KV cache, Qwen3.5 layers (phase 9, workstream C) | `specs/090-inference.md` |
| `crates/agent` | Chat over serial, tool-call parsing, in-memory tools (phase 10) | `specs/100-agent.md` |
| `crates/net` | e1000 NIC driver, smoltcp, tiny web admin (phase 11, workstream E) | `specs/110-network.md` |
| `crates/verify` | Reference traces and review tooling for every hardware write (workstream D) | `specs/000-rules.md` |
| `tools/` | Host scripts (hardware recording) | |
| `scripts/` | Build and QEMU test scripts | |
| `docs/traces/` | Phase 0 reference logs (lspci, nouveau GSP boot) | `specs/001-lab.md` |
| `docs/notes/` | One short note per task: what was learned | |

## Build

Host crates (compute, gguf, infer, agent, verify):

```sh
cargo build
cargo test
```

The UEFI application (phase 1+), built for the bare-metal target:

```sh
cargo build -p boot --release --target x86_64-unknown-uefi
```

Run it in QEMU (serial output on stdout):

```sh
scripts/qemu-boot.sh
```

Write it to a USB stick for the real PC (erases the stick; give the whole
disk, not a partition):

```sh
scripts/make-usb.sh /dev/sdX
```

## Rules

See `specs/000-rules.md`. Short version: no VBIOS/EEPROM/UEFI-variable/voltage/
clock/fan writes, no disk writes, test in QEMU or on Linux first, cite the
source for every register and structure, check licences before copying code,
and end every task with a test and a short note.