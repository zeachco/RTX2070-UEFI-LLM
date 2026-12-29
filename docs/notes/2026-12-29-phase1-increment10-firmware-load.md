# Phase 1 increment 10: load the pinned GSP firmware from the boot volume (2026-12-29)

## What changed

`crates/boot/src/main.rs`:

- `const FIRMWARE_NAME: &str = "gsp-570.144.bin";` — the pin from
  `specs/040-gsp-boot.md`.
- `struct FwBuf` + `static mut FW_BUF` — the same carry-across-the-exit
  pattern as `MMIO_TARGET`: the load runs while the allocator is alive, the
  verification runs after the exit.
- `fn fnv1a64(&[u8]) -> u64` — FNV-1a 64-bit checksum, allocation-free and
  panic-free so the post-exit code can run it over the raw buffer.
- `fn load_firmware(&mut dyn FnMut(&str))` — before the exit: find handles of
  `SimpleFileSystem`, open each volume, open `gsp-570.144.bin` read-only,
  read it in 64 KiB chunks into a `Vec`, leak the Vec (`core::mem::forget`)
  and store `{valid, ptr, len, checksum}` in `FW_BUF`. A missing or
  unreadable file prints a skip line and the rest of the app continues.
- After the exit: read `FW_BUF` through a raw pointer, recompute the checksum
  over `from_raw_parts(ptr, len)`, and print either `fw: buffer intact across
  the exit` or `fw: CHECKSUM MISMATCH`.

`scripts/test-boot.sh` and `scripts/qemu-boot.sh`: generate a deterministic
64 KiB stand-in file `build/efi/gsp-570.144.bin` on the FAT image
(`(i*7+3) & 0xFF` pattern). QEMU already serves `build/efi` as a FAT volume
via `-drive format=raw,file=fat:rw:build/efi`, so the same code path the USB
stick takes is exercised. The real 28 MB blob is not vendored (no licence
line in the linux-firmware WHENCE entry).

`specs/040-gsp-boot.md`: acceptance item 4 added for the load + intact
checksum.

## Sources

- `uefi::boot::find_handles`, `open_protocol_exclusive`,
  `SimpleFileSystem::open_volume`, the `File` trait's `open`,
  `FileHandle::into_regular_file`, `RegularFile::read`: uefi 0.42
  `src/boot.rs`, `src/proto/media/fs.rs`, `src/proto/media/file/{mod,dir,regular}.rs`.
- `uefi::fs` module docs for the volume-opening pattern: uefi 0.42
  `src/fs/mod.rs` (module header example).
- `CString16::try_from(&str)` and its `Deref` to `CStr16`: uefi 0.42
  `src/data_types/owned_strs.rs`.

## Verification

- `cargo clippy -p platform -p boot --target x86_64-unknown-uefi`: 0
  warnings.
- `./scripts/test-boot.sh`: PASS, qemu exit 0. Serial log gains
  `fw: gsp-570.144.bin loaded: 65536 bytes, checksum 0x...`,
  `fw: post-exit buffer at 0x... len=65536`,
  `fw: buffer intact across the exit`, then the usual CR3 restore and clean
  shutdown.

## What this does not prove

- The buffer is a stand-in pattern, not the real firmware; nothing here
  validates the blob's content or layout (still an open `[verify]` item in
  `docs/gsp-boot-sequence.md`).
- The leak keeps the pool allocator's memory alive across the exit, but the
  phase-4 placement code must never free or reallocate it: there is no
  allocator after the exit.
- On the real PC the file must sit at the root of the USB stick
  (`\gsp-570.144.bin`); that copy is a physical action by the user.

## Next

- Phase 4: map the VRAM BAR through window 1 (`MMIO_VA2`) and place the
  booter and GSP-RM image from this buffer, per the WPR2 design in
  `docs/gsp-boot-sequence.md`.
- Re-flash the USB stick when it is plugged in; it still holds the
  increment-7 build.