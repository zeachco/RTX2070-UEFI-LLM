# GSP boot sequence — Turing (TU104, RTX 2070)

Status: research draft, registers resolved. This is the gate document for the
GPU work: per the project plan, no phase 4 (GSP boot) code is written before
this document exists. Every step cites a source. Items that still need a
primary source are marked **[verify]** and must be resolved before code.

## Purpose

Describe, with sources, how the GPU System Processor (GSP) inside an NVIDIA
Turing GPU is booted and brought up, so the bare-metal app in this repo can
bring up the GSP on the RTX 2070 and then talk to the firmware that runs on
it.

## Background: what GSP is

- GSP (GPU System Processor) is a RISC-V microcontroller (RV64IMAC) embedded
  in modern NVIDIA GPUs. It runs signed firmware that hosts GSP-RM, NVIDIA's
  Resource Manager: chip init, memory (GMMU), engine scheduling, interrupt
  routing, power and clock management.
- GSP hardware was **introduced with the Turing family** (2018). The RTX 2070
  is TU104, so it has GSP. Volta and older do not.
  - Source: NVIDIA developer forum post by NVIDIA staff `foh` (2022-05-16):
    "the new modular driver architecture depends on GSP hardware introduced
    in the Turing family ... for Volta and older GPU architectures, GSP
    hardware is not available."
  - Source: NVIDIA `open-gpu-kernel-modules` issue #18, comment by `9p4`:
    support "is limited to only GSP-enabled cards, so 20xx and 30xx cards
    (Turing and above)."
- On GPUs that support it, GSP firmware is used **by default**.
  - Source: NVIDIA Linux driver README, "GSP Firmware" chapter (595.80):
    "The GSP firmware is used by default on GPUs which support it."
- GSP-RM firmware images for Turing ship in linux-firmware as `gsp_tu10x.bin`
  (NVIDIA-signed).
  - Source: NVIDIA/linux-firmware commit `415a565` "nvidia: add GSP-RM version
    535.113.01 firmware images ... required to provide GSP offloading support
    on Turing (TU10x) and later GPUs."

## Why this matters here

The bare-metal app must start the GSP and then communicate with GSP-RM over
RPC to control the GPU. This document is the reference for that work. The
host (our app) does not program most GPU registers directly the old way; it
boots GSP and hands control to GSP-RM.

Note on the rules (`specs/000-rules.md`): booting GSP loads signed firmware
into a protected region of VRAM (WPR). It does **not** write to VBIOS, EEPROM,
or UEFI variables, so it stays inside the project rules. The GSP firmware we
load is NVIDIA's signed `gsp_tu10x.bin`, not a self-made image, so the
on-GPU signature check (FWSEC) passes.

## The boot sequence (TU104)

The reference implementation is the NVIDIA open kernel driver, file
`src/nvidia/src/kernel/gpu/gsp/arch/turing/kernel_gsp_tu102.c` (TU102/TU104
family; the RTX 2070 is TU104). The main routine is `kgspBootstrap_TU102`.
The order below is from that routine, cross-checked against a real-silicon
TU104 observation (open-iov, driver 570.144).

Prerequisite (before `kgspBootstrap_TU102`): the boot binary and the GSP-RM
image are already placed, and the WPR2 (Write-Protected Region 2) metadata is
prepared by `kgspPopulateWprMeta_TU102`. That function lays out the
`GspFwWprMetaV1` struct top-down in VRAM: usable FB size, VGA workspace,
VBIOS-reserved range, then (from the top, 128K-aligned, minus an end margin)
the FRTS region (`frtsOffset`), the boot binary (`bootBinOffset`, 4K-aligned,
size = `gspRmBootUcodeSize`), and the GSP-RM firmware ELF (`gspFwOffset`,
64K-aligned), plus the system-memory addresses of both images. The WPR2 window
itself is described to the GPU through the BAR0 registers
`NV_PFB_PRI_MMU_WPR2_ADDR_HI/LO`. **[verify]** the exact carve arithmetic and
the descriptor-write order from the full `kgspPopulateWprMeta_TU102` (the tail
was truncated during extraction).

Then, in order:

1. **Scrubber (if present).** If a scrubber ucode is loaded, run it first:
   `kgspExecuteScrubberIfNeeded_HAL`.
   Source: `kgspBootstrap_TU102`.

2. **FWSEC / FRTS (normal boot only).** If the card has a FRTS region
   (`kgspGetFrtsSize_HAL > 0`): reset the falcon (`kflcnReset_HAL`), then run
   the FWSEC FRTS command (`kvbiosExecuteFwsecFrtsCmd_HAL(frtsOffset)`). FWSEC
   verifies firmware signatures and programs FRTS.
   Source: `kgspBootstrap_TU102`; open-iov step 2 ("FWSEC: verify firmware
   signatures and program FRTS, errorCode = 0").

3. **Reset into the RISC-V core.** `kflcnResetIntoRiscv_HAL` (uses
   `NV_PGSP_FALCON_ENGINE`, offset `0x1103c0`, reset bit 0).
   Source: `kgspBootstrap_TU102`; `turing/tu102/dev_gsp.h`.

4. **Point the core at its init arguments (mailbox write).**
   `kgspProgramLibosBootArgsAddr_TU102` writes the GPU-physical address of the
   init-arguments descriptor into two BAR0 mailbox registers: the low 32 bits
   to `NV_PGSP_FALCON_MAILBOX0` (`0x110040`), the high 32 bits to
   `NV_PGSP_FALCON_MAILBOX1` (`0x110044`).
   Source: `kgspProgramLibosBootArgsAddr_TU102` in `kernel_gsp_tu102.c`;
   offsets from `turing/tu102/dev_gsp.h`.

5. **Booter Load.** `kgspExecuteBooterLoad_HAL(args)`. The boot ROM loads the
   signed RISC-V image into WPR2. For a normal boot the argument is the WPR
   metadata physical address.
   Source: `kgspBootstrap_TU102`; open-iov step 3 ("SEC2 Booter Load: boot ROM
   loads the signed RISC-V image into WPR2 and halts with MAILBOX0 = 0").
   **[verify]** the Booter Load command encoding and the SEC2 interaction.

6. **Start the RISC-V core (FALCON_OS write).**
   `kflcnRegWrite_HAL(NV_PFALCON_FALCON_OS, pRiscvDesc->appVersion)`. Writing
   the OS register with the ucode's app version starts the core.
   Source: `kgspBootstrap_TU102`. Offset: `NV_PFALCON_FALCON_OS = 0x80`
   (falcon-block offset, `turing/tu102/dev_falcon_v4.h`). The GSP falcon block
   base is 0x110000 (derived: PGSP MAILBOX0 0x110040 minus falcon MAILBOX0
   0x40), so the absolute address is `0x110080`. The meaning of `appVersion`
   in `RM_RISCV_UCODE_DESC` is still **[verify]**.

7. **Check the core started.** `kflcnIsRiscvActive_TU102` reads
   `NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS` (offset `0x240`,
   `turing/tu102/dev_riscv_pri.h`) and tests bit 0 (`ACTIVE_STAT`); bit set =
   core active. If active (or the processor is suspended — MAILBOX0 bit
   `0x80000000`), the core is up; otherwise the boot failed ("Failed to boot
   GSP"). open-iov observed the value `0x35` (bit 0 set = active).
   Source: `kflcnIsRiscvActive_TU102` in `kernel_falcon_tu102.c`;
   `turing/tu102/dev_riscv_pri.h`. **[verify]** the PRISCV block base (whether
   `0x240` is absolute or block-relative).

8. **Bring GSP-RM up (normal boot).** Link the RPC status queue
   (`GspStatusQueueInit`), then send the init RPCs (`kgspSendInitRpcs`):
   system info goes in, GSP static info comes out. On the wire the GSP reports
   event `0x1002` (`NV_VGPU_MSG_EVENT_GSP_RUN_CPU_SEQUENCER`) and then
   `GSP_INIT_DONE` (`0x1001`).
   Source: `kgspBootstrap_TU102`; open-iov step 4.
   **[verify]** the RPC message format and event codes from the GSP-RM
   headers.

After step 8 the GSP is running GSP-RM and the host talks to it over the RPC
command/status queues. Bringing up those queues is a separate spec
(`specs/060-channels.md`).

## Key registers (Turing TU102/TU104)

BAR0 offsets resolved from NVIDIA's published Turing headers:
`src/common/inc/swref/published/turing/tu102/dev_gsp.h` (GSP block) and
`.../turing/tu102/dev_falcon_v4.h` (falcon class). The GSP register block
(NV_PGSP) spans BAR0 `0x110000`-`0x113fff`.

| Register | Offset | Purpose | Source |
|---|---|---|---|
| `NV_PGSP_FALCON_MAILBOX0` | `0x110040` | init-args address, low 32 bits | dev_gsp.h |
| `NV_PGSP_FALCON_MAILBOX1` | `0x110044` | init-args address, high 32 bits | dev_gsp.h |
| `NV_PGSP_FALCON_ENGINE` | `0x1103c0` | core reset (bit 0: 1 = in reset) | dev_gsp.h |
| `NV_PFALCON_FALCON_OS` | `0x80` falcon / `0x110080` BAR0 | start the RISC-V core (appVersion) | dev_falcon_v4.h |
| `NV_PGSP_QUEUE_HEAD/TAIL(i)` | `0x110c00 + i*8` / `+4` | RPC queue pointers (channels spec) | dev_gsp.h |
| `NV_PGSP_MSGQ_HEAD/TAIL(i)` | `0x110c80 + i*8` / `+4` | message queue pointers | dev_gsp.h |
| `NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS` | `0x240` (PRISCV block) | core active: bit 0 set = active | dev_riscv_pri.h |

Notes:
- `NV_PFALCON_FALCON_OS = 0x80` is a falcon-block offset. The same header
  gives falcon MAILBOX0 = 0x40, and the PGSP MAILBOX0 is 0x110040, so the GSP
  falcon block base is 0x110040 - 0x40 = 0x110000, and the absolute FALCON_OS
  address is `0x110080`. Derived from two agreeing headers; confirm against
  the HAL's base arithmetic when coding.
- RISC-V "active" status: `NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS` at
  offset `0x240` (`turing/tu102/dev_riscv_pri.h`); bit 0 (`ACTIVE_STAT`) set =
  active. `kflcnIsRiscvActive_TU102` reads it via `kflcnRiscvRegRead_HAL`.
  open-iov observed value `0x35`. **[verify]** the PRISCV block base.
- `NV_PGSP_FALCON_MAILBOX0` bit `0x80000000` = processor suspended flag
  (from the suspend check in `kgspBootstrap_TU102`).

Structures:

- `RM_RISCV_UCODE_DESC` — boot ucode descriptor (`.appVersion`).
- WPR metadata (`GspFwWprMetaV1`: `.frtsOffset`, `.bootBinOffset`,
  `.gspFwOffset`) — protected-region layout.
- Libos init-arguments descriptor — its physical address goes in the mailbox.
- RPC message queue (command + status queues).

## Firmware

- GSP-RM image for Turing: `gsp_tu10x.bin`, NVIDIA-signed, shipped in
  linux-firmware. **[verify]** the exact file and version to use, and how to
  load it into the WPR2 region from a bare-metal app (no OS firmware loader).
- The image must be NVIDIA-signed; FWSEC on the GPU verifies the signature.

## Open questions (resolve before phase 4 code)

1. ~~Exact BAR0 offsets~~ — resolved for MAILBOX0/1, FALCON_ENGINE, the queue
   registers, FALCON_OS (absolute `0x110080`, derived), and the RISC-V status
   register (`NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS`, `0x240`). Remaining
   for this item: confirm the PRISCV and PGSP block bases when coding.
2. WPR2 carve: struct layout is known (see prerequisite). Remaining: exact
   arithmetic and descriptor-write order from the full `kgspPopulateWprMeta_TU102`.
3. How a bare-metal app obtains and places `gsp_tu10x.bin` (the OS driver uses
   a firmware loader; we have none).
4. The RPC message format and the init RPC sequence (`kgspSendInitRpcs`).
5. Whether Turing GSP needs any VBIOS-provided data (the FRTS offset comes
   from VBIOS; reading VBIOS is allowed, writing is not).
6. Maturity caveat: some open-source Turing GSP paths are newer and less
   battle-tested than Ampere. The proprietary driver does use GSP on Turing,
   so the hardware path is real, but expect to debug against real silicon.

## Sources

- NVIDIA `open-gpu-kernel-modules` (MIT/GPL dual-licensed), file
  `src/nvidia/src/kernel/gpu/gsp/arch/turing/kernel_gsp_tu102.c`:
  `kgspBootstrap_TU102`, `kgspProgramLibosBootArgsAddr_TU102`,
  `kgspPrepareForBootstrap_TU102`, `kgspPopulateWprMeta_TU102`. Upstream
  `main`; re-verify against the driver version we pin.
- NVIDIA `open-gpu-kernel-modules`, published Turing register headers:
  `src/common/inc/swref/published/turing/tu102/dev_gsp.h` (GSP block offsets),
  `.../turing/tu102/dev_falcon_v4.h` (falcon class, FALCON_OS), and
  `.../turing/tu102/dev_riscv_pri.h` (RISC-V status). The active check is
  `kflcnIsRiscvActive_TU102` in
  `src/nvidia/src/kernel/gpu/falcon/arch/turing/kernel_falcon_tu102.c`.
- open-iov, `docs/03-architecture/03-gsp-and-gsp-rm.md`: TU104 GSP boot
  handshake observed on driver 570.144 (WPR2, FWSEC, SEC2 Booter, RISC-V
  start, `RISCV_STATUS`, event codes).
- NVIDIA Linux driver README, "GSP Firmware" chapter (GSP used by default on
  supported GPUs).
- NVIDIA/linux-firmware commit `415a565` (GSP-RM firmware images for Turing
  TU10x).
- NVIDIA developer forum, post by `foh` (2022-05-16): GSP hardware introduced
  with Turing; Volta and older have none.
## Update 2026-12-29: target silicon and device ID

The target card was seen from bare metal on 2026-12-29. It reports
`10de:1f02` at `01:00.0`, with BAR0 at `0x54000000` (16 MiB).
`/usr/share/hwdata/pci.ids` maps `1f02` to "TU106 [GeForce RTX 2070]", and
the card's companion functions (`10f9`, `1ada`, `1adb`) are labelled TU106.
Our earlier working assumption was TU104.

**[verify]** per-silicon register offsets. The offsets collected in this
document come from the `turing/tu102/` headers. The target is TU106. Before
phase 4 code, re-check the NV_PGSP base (`0x110000` within BAR0) and the
PRISCV base against TU106 sources.

Also recorded: the GSP registers sit at BAR0 offset `0x110000` and beyond,
outside the first 4 KiB page the paging module maps today. Reaching them
needs whole-BAR mapping; that is the next increment.
