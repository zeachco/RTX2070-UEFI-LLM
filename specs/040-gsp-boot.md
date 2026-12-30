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

- Pinned 2026-12-29: `nvidia/tu102/gsp/gsp-570.144.bin` from
  NVIDIA/linux-firmware (28,542,040 bytes). Downloaded copy md5: `7fa7b76167fdd0938f1a2159e2b3ed8e` (verified 2026-12-29). `WHENCE` links
  `nvidia/tu106/gsp -> ../tu102/gsp`, so the TU106 card uses this file; the
  entry's `Origin:` line is "gsp_tu10x.bin from
  NVIDIA-Linux-x86_64-570.144.run". A 535.113.01 version also exists in the
  repo; the pin stays at 570.144 because the open-iov GSP trace was observed
  on that driver.
- Licence: the WHENCE entry carries no `License:` line, so the blob is not
  redistributed with this repo. The boot app reads it from the USB stick
  over UEFI's Simple File System before `exit_boot_services` and keeps the
  buffer in RAM across the exit.
- The booter is a separate file, `nvidia/tu102/gsp/bootloader-570.144.bin`
  (4,196 bytes), placed in sysmem; `gsp_fw_wpr_meta.h` carries
  `sysmemAddrOfBootloader`, `sizeOfBootloader` and `bootloaderCodeOffset`.
- The interface changes between releases; the pin never moves without a
  new note and a re-read of the RPC headers.

## Interface

- `crates/gpu::gsp`:
  - `Firmware::load(reader) -> Firmware` — parse the pinned image.
  - `Gsp::boot(bar0, fw) -> Gsp` — the documented boot sequence.
  - `Gsp::rpc(&mut self, method, args) -> Result<...>` — one RPC at a time
    over the queues the boot sequence sets up.
- Placement uses the second MMIO window (`MMIO_VA2`, see `specs/020-pcie.md`):
  the VRAM BAR is mapped there and the boot binary and GSP-RM image are
  copied in through that window.

## Acceptance

1. The write-up in `docs/gsp-boot-sequence.md` cites a source file for every
   step (reviewed by workstream D).
2. On real hardware, the GSP reports init complete over RPC (the exact
   status RPC and its expected reply are named in the write-up).
3. Every hardware write made during boot is listed in a review note for
   workstream D before the run.
4. The boot app reads the pinned firmware file from the boot volume before
   `exit_boot_services`, leaks the buffer into RAM, and after the exit
   recomputes its checksum over the raw buffer and reports it intact
   (increment 10). A missing or unreadable file is reported and skipped.
   Confirmed on real hardware 2026-12-29: the load line appeared on the
   screen and the machine powered off after the 5-second hold. The intact
   verdict is not observable on a target without a serial port; the QEMU
   test covers the verdict logic.
5. Phase 4 increment 1 (2026-12-29): the loaded firmware ELF is copied into
   the VRAM mapping through window 1 (`vram: copying N bytes to w1 offset 0`)
   and the first 1 MiB is read back and compared (`vram: readback of first N
   bytes: match` or `mismatch`). QEMU's dummy BAR stores writes, so the
   verdict there is match; on the target the verdict is UART-only. This
6. Phase 4 increment 2 (2026-12-29): the boot app reads the FB size
   register (`0x100CE0`), the display fuse (`0x21C04`) and the VGA workspace
   register (`0x625F04`) through window 0, computes the WPR2 carve with the
   host-tested arithmetic in `crates/gpu/src/wpr.rs`, builds the 256-byte
   `GspFwWprMeta` in a sysmem page allocated before the exit, writes it
   there and reads the magic back (`meta: 256 bytes at 0x...; magic ok`).
   Both images are loaded (`fw: gsp-570.144.bin loaded`,
   `fw: bootloader-570.144.bin loaded`) and copied into sysmem pages
   (`sysmem: meta at ..., elf at ..., bootloader at ...`). When the FB size
   register reads zero (QEMU's dummy BAR) the carve is skipped with
   `carve: no usable FB size; skipping`. The bootloader-internal offsets and
   the signature stay zero until the `.tlv` question in
   `docs/gsp-boot-sequence.md` is resolved.
   proves the MMIO write path to VRAM before the real WPR2 placement
   (`gspFwOffset`) is implemented.

## Fallback

If phase 4 stalls: keep going on Linux with workstream C's own compute code
on the existing driver. Phases 8 and 9 do not depend on this phase.

## Sources

- NVIDIA open-gpu-kernel-modules (GitHub), the GSP-RM sources; exact files
  are cited per step in `docs/gsp-boot-sequence.md`.
- Linux in-tree nova-core driver (`drivers/gpu/nova-core/`), the Rust
  reference for the same sequence.
- linux-firmware repo for the firmware image.