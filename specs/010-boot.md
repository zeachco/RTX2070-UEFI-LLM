# 010 — Boot (phase 1)

## Purpose

A Rust UEFI application that boots with no OS, prints over the serial port,
and owns the machine from there on: allocator, interrupts, and finally exit
from boot services. This is the foundation every later phase stands on.

## Scope

In: the UEFI app (`crates/boot`), the no-std platform library
(`crates/platform`), the serial log with framebuffer fallback, the memory
allocator, exit from boot services, and the interrupt setup.
Out: anything PCIe, GPU, or model-related.

## Increments

The phase lands in order; each increment keeps the app bootable.

1. **Hello over serial** (first). The app boots in QEMU, prints a banner on
   the serial port, falls back to the UEFI text console when serial is not
   available, and shuts the machine down cleanly.
2. **Allocator**. A global allocator on top of the UEFI pool allocator, so
   `alloc` crates work inside the app.
3. **Interrupts**. An interrupt descriptor table and the legacy PIC, with a
   timer tick printed over serial.
4. **Exit boot services**. After the allocator and interrupts are installed,
   the app exits boot services and keeps running on its own code. Runtime
   services stay available.

## Interface

- `crates/boot`: the UEFI binary. Entry point per the `uefi` crate's
  `#[entry]` attribute: zero parameters, returns `Status`.
- `crates/platform::serial`: open the UEFI Serial IO protocol, set 115200 8N1,
  write bytes. A `log` adapter so `log::info!` and friends go to serial.
- `crates/platform::console`: the UEFI text console (framebuffer) path used
  as fallback and as the `logger` feature's output.
- `crates/platform::mem`: the global allocator.
- `crates/platform::interrupts`: IDT and PIC setup (increment 3).

## Acceptance

1. `cargo build -p boot --release --target x86_64-unknown-uefi` produces a
   PE32+ EFI binary.
2. `scripts/test-boot.sh` runs the binary in QEMU with OVMF and the serial
   port on stdout; the banner text appears and QEMU exits cleanly.
3. The same binary boots on the real PC (Oli runs this) and prints on the
   serial cable.
4. After increment 2: an allocation-heavy smoke test runs inside QEMU.
5. After increment 3: timer ticks appear on serial.
6. After increment 4: the app confirms boot services are gone by using only
   runtime services afterwards.

## Sources

- `uefi` crate 0.42 source (`~/.cargo/registry/src/*/uefi-0.42.0/src`):
  entry attribute contract (`src/lib.rs` docs), boot services free functions
  (`src/boot.rs`), Serial IO protocol (`src/proto/console/serial.rs`),
  runtime reset (`src/runtime/mod.rs`), pool allocator (`src/allocator.rs`).
- UEFI spec 2.10: Serial IO protocol defaults (115200 baud, 8 data bits,
  no parity, 1 stop bit) as documented by the `uefi` crate.
- QEMU docs: OVMF boot with `-bios`/`-drive` and the virtual FAT
  (`file=fat:rw:`) drive format.