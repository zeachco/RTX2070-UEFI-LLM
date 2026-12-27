# GSP boot sequence — Turing (TU104, RTX 2070)

Status: first draft, research phase. This is the gate document for the GPU
work: per the project plan, no phase 4 (GSP boot) code is written before this
document exists. Every step cites a source. Items that still need a primary
source are marked **[verify]** and must be resolved before code.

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
prepared, by `kgspPopulateWprMeta_TU102`. **[verify]** the exact WPR2 carve
and BAR0 descriptor writes from `kgspPopulateWprMeta_TU102` and the WPR
management doc.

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

3. **Reset into the RISC-V core.** `kflcnResetIntoRiscv_HAL`.
   Source: `kgspBootstrap_TU102`.

4. **Point the core at its init arguments (mailbox write).**
   `kgspProgramLibosBootArgsAddr_TU102` writes the GPU-physical address of the
   init-arguments descriptor into two BAR0 mailbox registers: the low 32 bits
   to `NV_PGSP_FALCON_MAILBOX0`, the high 32 bits to `NV_PGSP_FALCON_MAILBOX1`.
   Source: `kgspProgramLibosBootArgsAddr_TU102` in `kernel_gsp_tu102.c`.
   **[verify]** the BAR0 offsets of `NV_PGSP_FALCON_MAILBOX0/1` from the RM
   class headers.

5. **Booter Load.** `kgspExecuteBooterLoad_HAL(args)`. The boot ROM loads the
   signed RISC-V image into WPR2. For a normal boot the argument is the WPR
   metadata physical address.
   Source: `kgspBootstrap_TU102`; open-iov step 3 ("SEC2 Booter Load: boot ROM
   loads the signed RISC-V image into WPR2 and halts with MAILBOX0 = 0").
   **[verify]** the Booter Load command encoding and the SEC2 interaction.

6. **Start the RISC-V core (FALCON_OS write).**
   `kflcnRegWrite_HAL(NV_PFALCON_FALCON_OS, pRiscvDesc->appVersion)`. Writing
   the OS register with the ucode's app version starts the core.
   Source: `kgspBootstrap_TU102`.
   **[verify]** the BAR0 offset of `NV_PFALCON_FALCON_OS` and the meaning of
   `appVersion` in `RM_RISCV_UCODE_DESC`.

7. **Check the core started.** If `kflcnIsRiscvActive_HAL` (or the processor
   is suspended — MAILBOX0 bit `0x80000000`), the core is up; otherwise the
   boot failed ("Failed to boot GSP").
   Source: `kgspBootstrap_TU102`; open-iov reports `RISCV_STATUS = 0x35` for
   an active core. **[verify]** the status register and the `0x35` value.

8. **Bring GSP-RM up (normal boot).** Link the RPC status queue
   (`GspStatusQueueInit`), then send the init RPCs (`kgspSendInitRpcs`):
   system info goes in, GSP static info comes out. On the wire the GSP reports
   event `0x1002` (`NV_VGPU_MSG_EVENT_GSP_RUN_CPU_SEQUENCER`) and then
   `GSP_INIT_DONE` (`0x1001`).
   Source: `kgspBootstrap_TU102`; open-iov step 4.
   **[verify]** the RPC message format and event codes from the GSP-RM
   headers (`inc_tu10x.h`, `va_gsp.h` or similar).

After step 8 the GSP is running GSP-RM and the host talks to it over the RPC
command/status queues. Bringing up those queues is a separate spec
(`specs/060-channels.md`).

## Key registers and structures (to pin down before code)

Names below are from `kernel_gsp_tu102.c`. BAR0 offsets must be read from the
RM class headers before any code is written. **[verify]** each offset.

- `NV_PGSP_FALCON_MAILBOX0`, `NV_PGSP_FALCON_MAILBOX1` — init-args address.
- `NV_PFALCON_FALCON_OS` — start the RISC-V core (written with appVersion).
- RISC-V status register — `0x35` = active (open-iov). **[verify]** name/offset.
- `NV_PGSP_FALCON_MAILBOX0` bit `0x80000000` — processor suspended flag.

Structures:

- `RM_RISCV_UCODE_DESC` — boot ucode descriptor (`.appVersion`).
- WPR metadata (`WprMetaV1`, `.frtsOffset`) — protected-region layout.
- Libos init-arguments descriptor — its physical address goes in the mailbox.
- RPC message queue (command + status queues).

## Firmware

- GSP-RM image for Turing: `gsp_tu10x.bin`, NVIDIA-signed, shipped in
  linux-firmware. **[verify]** the exact file and version to use, and how to
  load it into the WPR2 region from a bare-metal app (no OS firmware loader).
- The image must be NVIDIA-signed; FWSEC on the GPU verifies the signature.

## Open questions (resolve before phase 4 code)

1. Exact BAR0 offsets for every register above (from RM class headers).
2. WPR2 carve-out: which VRAM range, which BAR0 descriptor writes
   (`kgspPopulateWprMeta_TU102`).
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
- open-iov, `docs/03-architecture/03-gsp-and-gsp-rm.md`: TU104 GSP boot
  handshake observed on driver 570.144 (WPR2, FWSEC, SEC2 Booter, RISC-V
  start, `RISCV_STATUS`, event codes).
- NVIDIA Linux driver README, "GSP Firmware" chapter (GSP used by default on
  supported GPUs).
- NVIDIA/linux-firmware commit `415a565` (GSP-RM firmware images for Turing
  TU10x).
- NVIDIA developer forum, post by `foh` (2022-05-16): GSP hardware introduced
  with Turing; Volta and older have none.