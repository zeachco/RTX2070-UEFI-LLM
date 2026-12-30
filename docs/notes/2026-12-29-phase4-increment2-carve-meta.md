# Phase 4 increment 2 — the WPR2 carve and the metadata block (2026-12-29)

## What this increment does

The boot app now computes the framebuffer carve that the GSP firmware will
live in, builds the 256-byte `GspFwWprMeta` metadata block, and writes it
into a sysmem page. It also loads the second firmware file, the bootloader
image (`bootloader-570.144.bin`, 4,196 bytes), and copies both images into
sysmem pages allocated before `exit_boot_services`.

New code:

- `crates/gpu/src/wpr.rs` — pure arithmetic: the alignment chain
  (FRTS 128 KiB-aligned, boot binary 4 KiB-aligned, firmware ELF 64 KiB
  aligned, WPR heap 1 MiB aligned), the heap-size formula, and
  `build_meta`, which lays the 256-byte struct at the offsets in
  `gsp_fw_wpr_meta.h`. Five host unit tests check the alignments, the
  contiguity order and every field offset. The crate is now `#![no_std]` so
  the UEFI boot app can link it.
- `crates/boot/src/main.rs` — `load_image` (generalised from
  `load_firmware`), `alloc_sysmem` (three UEFI page allocations + copies),
  and a post-exit block that reads three BAR0 registers, computes the carve,
  prints every offset, writes the metadata block and reads the magic back.

New console lines (UART-only on the target):

```
fw: bootloader-570.144.bin loaded: 4196 bytes, checksum 0x...
sysmem: meta at 0x..., elf at 0x... (N bytes), bootloader at 0x... (M bytes)
carve: FB size register 0x... -> N
carve: vga=... frts=... boot=... fw=... heap=... heapsize=... wpr2=... nonwpr=... wprend=...
meta: 256 bytes at 0x...; magic ok
```

On QEMU the dummy BAR reads zero, so the run ends at
`carve: no usable FB size; skipping` — the guard works, which is the point
of the test.

## What I learned

1. **The host never places the images.** I expected the boot app to copy the
   firmware ELF into the VRAM carve at `gspFwOffset`. It does not. Linux
   `nova-core` builds the metadata block in coherent sysmem containing the
   *DMA addresses* of the images, and SEC2's Booter Load step reads the
   images from sysmem and places them into the WPR2-protected region itself,
   then verifies and locks the metadata. So increment 2 stops at "compute
   the carve, build the metadata, print everything"; the GPU-side placement
   arrives with Booter Load (increment 3+).
2. **The images nova loads are TLV containers, not the raw bins.**
   `GspFirmware::new` requests `gsp.tlv` and `gsp_bootloader.tlv`; the TLV
   magic is `NVFW` and the tags carry the version, the file name, the
   signature and the bootloader-internal offsets (`CDOF`, `DAOF`, `MFOF`,
   `APPV`). Neither file exists in linux-firmware master under
   `nvidia/tu102/gsp/` (both URLs 404; the directory holds only raw bins).
   The C driver fills the same fields from `RM_RISCV_UCODE_DESC`, but in the
   published open-driver tree those fields are only read, never assigned.
   So the bootloader-internal offsets and the signature have no published
   source yet; increment 2 writes them as zero and the gate doc records the
   open item. This is the one thing that must be resolved before Booter
   Load.
3. **UEFI page allocation gives page-aligned memory that survives the
   exit.** `allocate_pages(AnyPages, LOADER_DATA, n)` returns a page-aligned
   pointer; on this platform the virtual address equals the physical
   address (the increment 10 checksum run on real hardware confirmed
   allocated memory stays reachable at the same address after the exit).
   The post-exit code writes the metadata block through the identity map at
   that address.
4. **The carve arithmetic belongs in a host-testable crate.** Putting the
   alignment chain and the struct layout in `crates/gpu/src/wpr.rs` with
   unit tests meant the boot app only had to feed it three register values
   and two sizes. The QEMU guard (skip when the FB size register reads
   zero) also lives in the boot app, so the test asserts the skip line.

## Sources

- `drivers/gpu/nova-core/fb.rs` (`FbRanges::new`, alignment constants),
  `fb/hal/tu102.rs` (FRTS 1 MiB, non-WPR heap 1 MiB, PMU 0), `gsp/fw.rs`
  (heap formula, `GspFwWprMeta::from_ranges`), `gsp/fw/r570_144/bindings.rs`
  (heap constants), `gsp/fw.rs` `GspFirmware::new` + `gsp/tlv.rs` (the TLV
  request path) — torvalds/linux master, GPL-2.0, facts cited only.
- `gsp_fw_wpr_meta.h` and `kernel_gsp_tu102.c:686-692` — NVIDIA
  open-gpu-kernel-modules, MIT; the struct layout and the read side of the
  ucode descriptor.
- linux-firmware `nvidia/tu102/gsp/` directory listing (kernel.org cgit) —
  the raw bins that exist, and the absence of the `.tlv` files.

## Not proven yet

- The carve and the metadata block on real silicon (the target has no
  serial port; the lines are UART-only). The next hardware run proves only
  that the register reads and the sysmem write did not fault.
- The bootloader-internal offsets, the signature and the app version.
- Anything about GSP execution.