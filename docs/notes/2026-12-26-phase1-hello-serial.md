# 2026-12-26 — Phase 1 increment 1: hello over serial in QEMU

Task: specs/010-boot.md increment 1. A Rust UEFI app that boots in QEMU,
prints a banner on the serial port, and shuts down cleanly.

## What was built

- `crates/boot`: the UEFI binary (`#![no_std] #![no_main]`, uefi-rs
  `#[entry]`).
- `crates/platform::serial`: opens the UEFI Serial IO protocol exclusively,
  sets 115200 8N1, writes strings.
- `scripts/test-boot.sh`: build, run in QEMU headless, check the banner and
  the clean exit. Passes.

## What was learned

- uefi-rs 0.42 changed shape: the `#[entry]` function takes zero parameters
  and returns `Status`; boot services are free functions in `uefi::boot`
  (`find_handles`, `open_protocol_exclusive`), not methods on a system
  table object; runtime reset is `uefi::runtime::reset(ResetType, Status,
  Option<&[u8]>)`.
- Opening the Serial IO protocol exclusively disconnects any console driver
  on the same handle. In QEMU this is safe: OVMF keeps ConOut on the
  framebuffer (GOP), so the serial handle is free and the `logger` feature's
  console output keeps working.
- QEMU's virtual FAT (`-drive format=raw,file=fat:rw:dir`) boots an EFI
  application straight from a directory; no disk image tooling needed.
  OVMF finds `EFI/BOOT/BOOTX64.EFI` as the fallback boot option.
- A UEFI app can shut the machine down through runtime services
  (`ResetType::SHUTDOWN`), so QEMU exits by itself and the test is
  automatable. `-no-reboot` guards against accidental reboots.
- The `x86_64-unknown-uefi` target builds on stable (1.98.1 here). The boot
  binary links only for that target, so the workspace uses
  `default-members` to keep plain `cargo build`/`cargo test` off it.
- `platform` (no_std, uefi dependency) also compiles for the host target,
  so its types stay type-checked by plain `cargo build`.

## Next

- Increment 2: allocator smoke test inside QEMU.
- Increment 3: IDT + PIC, timer ticks on serial.
- Increment 4: exit boot services.