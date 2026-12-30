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
`NV_PFB_PRI_MMU_WPR2_ADDR_HI/LO`. The carve arithmetic is resolved 2026-12-29
from the full `kgspPopulateWprMeta_TU102` (upstream `main`,
`src/nvidia/src/kernel/gpu/gsp/arch/turing/kernel_gsp_tu102.c`, fetched and
read locally): the layout is computed top-down from `fbSize` (usable FB size,
1M aligned) —

- `vgaWorkspaceOffset` = end-of-FB minus the VGA workspace (or the VBIOS MMU
  lock range, whichever is lower: `vbiosReservedOffset`);
- `gspFwWprEnd` = `align_down(vbiosReservedOffset - wprEndMargin, 128K)`;
- `frtsOffset` = `gspFwWprEnd - frtsSize`;
- `bootBinOffset` = `align_down(frtsOffset - sizeOfBootloader, 4K)`;
- `gspFwOffset` = `align_down(bootBinOffset - sizeOfRadix3Elf, 64K)`;
- `gspFwHeapOffset` = `align_down(gspFwOffset - wprHeapSize, 1M)`;
- `gspFwWprStart` = `gspFwHeapOffset - wprMetaSize` (256-byte meta rounded up
  to 1M); `nonWprHeapOffset` = `gspFwWprStart - nonWprHeapSize`; and
  `gspFwRsvdStart` = `nonWprHeapOffset`.

The metadata struct itself is `GspFwWprMeta`, exactly 256 bytes
(`ct_assert(sizeof(*pWprMeta) == 256)`), with `magic = 0xdc3aae21371a60b3`
and `revision = 1`; `verified` starts 0 and the Booter sets it to
`0xa0a0a0a0a0a0a0a0` after locking the region in WPR2. Source: the header
`src/nvidia/arch/nvalloc/common/inc/gsp/gsp_fw_wpr_meta.h` (layout diagram
and field list) plus the function body above.

The six quantities a bare-metal app cannot compute are resolved 2026-12-29
from the Linux in-tree nova-core driver (`drivers/gpu/nova-core/`, the Rust
reference named in the Sources section) and the C driver bodies:

- `fbSize`: BAR0 register `NV_PFB_PRI_MMU_LOCAL_MEMORY_RANGE` at `0x100CE0`;
  usable = `(lower_mag[9:4] << lower_scale[3:0])` MiB, and `* 15 / 16` when
  bit 30 (ECC mode) is set. Sources: nova-core `fb/regs.rs` and
  `fb/hal/tu102.rs` (`vidmem_size_gp102`); the C driver reads the same
  register in `kern_mem_sys_gp102.c` (the newer GA102 path uses an
  Ampere-only register that Turing does not have).
- VGA workspace and `vbiosReservedOffset`: display fuse bit at BAR0 `0x21C04`
  bit 0 (`NV_FUSE_STATUS_OPT_DISPLAY`, nova `regs.rs`, gm107 module);
  `NV_PDISP_VGA_WORKSPACE_BASE` at `0x625F04` (address = bits 31:8 << 16,
  valid = bit 3). nova-core `FbRanges::new`: base = end-of-FB minus 1 MiB;
  with display enabled and the register valid, the workspace is end-of-FB
  minus 128 KiB when the register address is below base, otherwise the
  register address; without display, base. Turing publishes no MMU-lock
  registers and the C `memmgrReadMmuLock` has no Turing body in the
  published tree, so nova-core — which boots GSP on Turing — does not read
  them either.
- `frtsSize` = 1 MiB. Sources: `kgspGetFrtsSize_TU102` (hard-coded) and
  nova-core `fb/hal/tu102.rs`.
- WPR end margin = 0 on a clean first boot (no registry override, no boot
  retries). Source: `kgspGetWprEndMargin_TU102`.
- `nonWprHeapSize` = 1 MiB and PMU reserved = 0 on TU102. Source: nova-core
  `fb/hal/tu102.rs`.
- `fwHeapSize` = clamp(0 + 8 MiB base RM + 96 MiB one client +
  align-up-1-MiB(96 KiB x ceil(fbSize / 1 GiB)), 64 MiB, 256 MiB). Sources:
  the r570_144 firmware bindings in nova-core (`GSP_FW_HEAP_PARAM_*` and
  `GSP_FW_HEAP_SIZE_OVERRIDE_LIBOS2_MIN/MAX_MB`) and
  `LibosParams::wpr_heap_size`; the C equivalent is `_kgspCalculateFwHeapSize`
  in `kernel_gsp.c`.

The whole chain (frts, boot binary, firmware image, WPR2 heap, WPR2 region,
non-WPR heap) in one place is nova-core `fb.rs`, `FbRanges::new`, and it
matches the C arithmetic above.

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
   Resolved 2026-12-29/30 from `kernel_gsp_booter_tu102.c`
   (`kgspExecuteBooterLoad_TU102`, MIT): the Booter Load is not a command
   register write. It runs on the **SEC2 falcon**: reset SEC2
   (`kflcnReset_HAL`), load the `booter_load-<ver>.bin` ucode onto SEC2,
   put the physical address of the WPR metadata block in the SEC2 mailboxes
   (`MAILBOX0 = LO32(addr)`, `MAILBOX1 = HI32(addr)`), execute the ucode,
   and require `MAILBOX0 == 0` on return. The same file gives the roles of
   the two booter files: `booter_load-<ver>.bin` builds and locks WPR2 and
   places the images; `booter_unload-<ver>.bin` tears WPR2 down (GC6 /
   suspend path), guarded by `kgspIsWpr2Up_HAL`. The ucode image itself is
   a BINDATA archive: `kernel_gsp_booter.c` reads storages labelled IMAGE,
   HEADER, SIG and PATCH_* and a 9-word header (`osCodeOffset/Size`,
   `osDataOffset/Size`, `numApps`, `appCodeOffset/Size`,
   `appDataOffset/Size`); the on-disk parser for that archive is not
   published, so extracting the image from the raw file is still open.
   The FWSEC FRTS command encoding stays **[verify]**:
   `kvbiosPrepareFwsecCmd_HAL` / `kvbiosExecuteFwsecCmd_HAL` and the
   `FALCON_APPLICATION_INTERFACE_DMEM_MAPPER_V3_CMD_FRTS` constant have no
   published body.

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
   `turing/tu102/dev_riscv_pri.h`. Resolved 2026-12-29: the PRISCV register base is `NV_FALCON2_GSP_BASE =
   0x111000` (same header), assigned to `falconConfig.riscvRegisterBase` in
   `kernel_gsp_tu102.c`; the absolute RISCV_STATUS address is `0x111240`.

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

## Key registers (Turing family: the tu102 headers)

The tu102 headers are the only Turing GSP register set NVIDIA publishes, and
the shipping driver uses them for the whole Turing family including TU106
(see the 2026-12-29 update below). BAR0 offsets resolved from NVIDIA's
published Turing headers:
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
| `NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS` | `0x240` PRISCV / `0x111240` BAR0 | core active: bit 0 set = active | dev_riscv_pri.h |

Notes:
- `NV_PFALCON_FALCON_OS = 0x80` is a falcon-block offset. The same header
  gives falcon MAILBOX0 = 0x40, and the PGSP MAILBOX0 is 0x110040, so the GSP
  falcon block base is 0x110040 - 0x40 = 0x110000, and the absolute FALCON_OS
  address is `0x110080`. Confirmed 2026-12-29: `kernel_gsp_tu102.c` sets
  `falconConfig.registerBase = DRF_BASE(NV_PGSP)`, i.e. the falcon-class
  registers are PGSP-based.
- RISC-V "active" status: `NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS` at
  offset `0x240` (`turing/tu102/dev_riscv_pri.h`); bit 0 (`ACTIVE_STAT`) set =
  active. `kflcnIsRiscvActive_TU102` reads it via `kflcnRiscvRegRead_HAL`.
  open-iov observed value `0x35`. Resolved 2026-12-29: the PRISCV base is
  `NV_FALCON2_GSP_BASE = 0x111000` (same header), assigned to
  `falconConfig.riscvRegisterBase` in `kernel_gsp_tu102.c`; the absolute
  RISCV_STATUS address is `0x111240`. The RISC-V private registers are a
  separate block from the PGSP wrapper registers.
- `NV_PGSP_FALCON_MAILBOX0` bit `0x80000000` = processor suspended flag
  (from the suspend check in `kgspBootstrap_TU102`).

Structures:

- `RM_RISCV_UCODE_DESC` — boot ucode descriptor (`.appVersion`).
- WPR metadata (`GspFwWprMetaV1`: `.frtsOffset`, `.bootBinOffset`,
  `.gspFwOffset`) — protected-region layout.
- Libos init-arguments descriptor — its physical address goes in the mailbox.
- RPC message queue (command + status queues).

## Firmware

Resolved 2026-12-29 against NVIDIA/linux-firmware `WHENCE`:

- The GSP image for this card is `nvidia/tu102/gsp/gsp-570.144.bin`
  (28,542,040 bytes). `WHENCE` links `nvidia/tu106/gsp -> ../tu102/gsp`, so
  TU106 uses the tu102 directory; the entry's `Origin:` line is "gsp_tu10x.bin
  from NVIDIA-Linux-x86_64-570.144.run". A second version,
  `gsp-535.113.01.bin` (23,750,944 bytes, from the 535.113.01 run), also
  exists; pin 570.144 because the open-iov GSP trace was observed on that
  driver.
- The booter is a separate file: `nvidia/tu102/gsp/bootloader-570.144.bin`
  (4,196 bytes), plus `booter_load-570.144.bin` (59,272) and
  `booter_unload-570.144.bin` (39,304) in the same directory.
  `src/nvidia/arch/nvalloc/common/inc/gsp/gsp_fw_wpr_meta.h` carries
  `sysmemAddrOfBootloader`, `sizeOfBootloader` and `bootloaderCodeOffset`
  ("offsets inside the bootloader image needed by Booter"), so the booter
  image lives in sysmem and the WPR metadata points at it.
- License: the WHENCE entries for these blobs carry no `License:` line (the
  repo grants explicit redistributable licenses for other vendors' firmware,
  not for these). Do not copy the blobs into this repo. The boot app reads
  the file from the USB stick before `exit_boot_services` (UEFI's Simple File
  System protocol is available then), keeps the buffer in RAM across the
  exit, and places it from there. The blob's internal layout is resolved
  2026-12-29: `gsp-570.144.bin` is a single 64-bit little-endian RISC-V
  ELF (`0x7F 0x45 0x4C 0x46`, class 2, `e_machine` `0xF3` = 243
  EM_RISCV, `e_type` `1` = ET_REL), so `sizeOfRadix3Elf` is the file size
  and placement means copying the whole blob to `gspFwOffset`.
  Resolved 2026-12-29/30: see the Booter Load step above
  (`kernel_gsp_booter_tu102.c`). The on-disk BINDATA archive parser for the
  raw `booter_load-<ver>.bin` file remains open.
- The image must be NVIDIA-signed; FWSEC on the GPU verifies the signature.
- TLV wrappers: OPEN 2026-12-29. Linux `nova-core` does not read the raw
  bins: it requests `nvidia/<chip>/gsp/gsp.tlv` and
  `nvidia/<chip>/gsp/gsp_bootloader.tlv` (source: `gsp/fw.rs`,
  `GspFirmware::new` -> `request_tlv`). The `.tlv` is a small container
  (magic `NVFW`, then tag/length blocks: `VERS`, `FILE`, `SIZE`, `SIGN` for
  the gsp; `VERS`, `CDOF`, `DAOF`, `MFOF`, `APPV`, `BLOB` for the
  bootloader) and the `FILE` tag names the raw bin. Neither `gsp.tlv` nor
  `gsp_bootloader.tlv` exists in linux-firmware master under
  `nvidia/tu102/gsp/` (the directory holds only the raw `gsp-`,
  `bootloader-`, `booter_load-`, `booter_unload-`, `gen_bootloader-` bins);
  both URLs 404. The C driver fills the same meta fields from
  `RM_RISCV_UCODE_DESC` (`monitorCodeOffset`, `manifestOffset`,
  `dataOffset`, `appVersion`), but in the published
  `open-gpu-kernel-modules` tree those fields are only read, never assigned
  (`kernel_gsp_tu102.c:686-692` reads; no writer in `src/`). So the
  bootloader-internal offsets and the signature blob have no published
  source yet. Phase 4 increment 2 writes those meta fields as zero and
  records this as an open item; the Booter Load step needs them resolved.
  The TLV format itself is now fully documented: the kernel doc
  `docs.kernel.org/gpu/nova/core/tlv.html` (fetched 2026-12-30) specifies
  the `NVFW` magic, the tag/length/value blocks padded to 4 bytes, and
  every tag used here. Careful: `CDOF` and `DAOF` appear in two tag
  families with different meanings — in the *Booter Firmware* tags (the
  `booter_load`/`booter_unload` containers) they are the falcon OS code and
  data offsets (`os_code_offset`, `os_data_offset`), while in the *GSP
  Bootloader* tags (the `gsp_bootloader` container) they are the code and
  data offsets inside the GSP bootloader image, paired with `MFOF`
  (manifest) and `APPV` (application version). The four meta fields this
  project needs as zero come from the GSP Bootloader family. A second
  source confirms the file list: nova-core `gsp/hal.rs`
  `boot_firmware_files` requires `booter_load`/`booter_unload` for Turing
  chipsets in addition to the gsp images. What is still missing is only
  the container files themselves for tu102; with the spec in hand the
  wrappers can be built once the four values and the signature are known.

## Open questions (resolve before phase 4 code)

1. ~~Exact BAR0 offsets~~ — resolved for MAILBOX0/1, FALCON_ENGINE, the queue
   registers, FALCON_OS (absolute `0x110080`, derived), and the RISC-V status
   register (`NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS`, `0x240`). Remaining
   for this item: confirm the PRISCV and PGSP block bases when coding.
2. WPR2 carve: RESOLVED 2026-12-29 — the arithmetic, the 256-byte
   `GspFwWprMeta` layout and all six quantities a bare-metal app must read or
   assume are in the prerequisite section above.
3. ~~How a bare-metal app obtains the firmware~~ — resolved 2026-12-29: read
   `gsp-570.144.bin` from the USB stick over UEFI's Simple File System
   before the exit; the blob is a single RISC-V ELF copied whole to
   `gspFwOffset`. Phase 4 increment 1 (2026-12-29) copies it to VRAM offset 0
   through window 1 and reads a 1 MiB prefix back, proving the write path
   before the real placement lands.
4. The RPC message format and the init RPC sequence (`kgspSendInitRpcs`).
5. Whether Turing GSP needs any VBIOS-provided data (the FRTS offset comes
   from VBIOS; reading VBIOS is allowed, writing is not).
6. The `.tlv` wrappers and the bootloader-internal offsets
   (`bootloaderCodeOffset`, `bootloaderDataOffset`,
   `bootloaderManifestOffset`, `appVersion`, `sysmemAddrOfSignature`):
   OPEN 2026-12-29, see the Firmware section. Zero-filled in the
   increment 2 metadata block; must be resolved before the Booter Load
   step.
7. Maturity caveat: some open-source Turing GSP paths are newer and less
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

Per-silicon register offsets: RESOLVED 2026-12-29. There is no separate
TU106 register set in NVIDIA's open driver. Upstream
`src/common/inc/swref/published/turing/` holds only `tu102/` (the full set:
`dev_gsp.h`, `dev_falcon_v4.h`, `dev_riscv_pri.h`, ...) and `tu104/` (only
`dev_timer.h`; `tu104/dev_gsp.h` does not exist). The Turing GSP architecture
code is tu102-only files (`kernel_gsp_tu102.c`, `kernel_gsp_falcon_tu102.c`,
`kernel_gsp_booter_tu102.c`), and TU106 is grouped with TU102/TU104/TU116/TU117
in the generated HAL family tables (`HAL_IMPL_TU106`). So the offsets the
shipping driver uses on this TU106 card are the tu102 offsets collected here.
All recorded offsets were re-fetched from upstream `main` on 2026-12-29 and
match: NV_PGSP `0x113fff:0x110000`, `FALCON_MAILBOX0 0x110040`,
`MAILBOX1 0x110044`, `FALCON_ENGINE 0x1103c0` (RESET bit 0),
`MAILBOX(i) 0x110804+(i)*4`, `QUEUE_HEAD/TAIL(i) 0x110c00/0x110c04+(i)*8`,
`MSGQ_HEAD/TAIL(i) 0x110c80/0x110c84+(i)*8`, falcon `MAILBOX0 0x40`,
`MAILBOX1 0x44`, `FALCON_OS 0x80`, `IMEMC/IMEMD/IMEMT(i)
0x180/0x184/0x188+(i)*16`, `DMEMC/DMEMD(i) 0x1c0/0x1c4+(i)*8`, PRISCV
`RISCV_STATUS 0x240` with `ACTIVE_STAT` bit 0.

Also resolved 2026-12-29: the register bases. `kernel_gsp_tu102.c` sets
`falconConfig.registerBase = DRF_BASE(NV_PGSP)` (0x110000: PGSP wrapper and
falcon-class registers) and `falconConfig.riscvRegisterBase =
NV_FALCON2_GSP_BASE` (0x111000: RISC-V private registers, so RISCV_STATUS is
at `0x111240`). Turing also sets `bBootFromHs = NV_FALSE` (Ampere sets TRUE).

Whole-BAR mapping: DONE 2026-12-29 (phase 1 increment 7, commit 12c1904):
`paging::init(bar_phys, bar_size)` maps the whole BAR window (capped at
16 MiB) and the boot app reads BAR0 offset `0x110000` — the GSP window —
through it, verified in QEMU.
