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

The first two increments keep the app a bootable UEFI application. The
later ones run as bare-metal code with no firmware. Exit comes before
interrupt setup on purpose: the firmware's interrupt handlers disappear
when boot services end, and building a second IDT and PIC while UEFI is
still live would conflict with it. So the app exits first, then owns the
interrupt hardware itself.

1. **Hello over serial** (first). The app boots in QEMU, prints a banner on
   the serial port, falls back to the UEFI text console when serial is not
   available, and shuts the machine down cleanly.
2. **Allocator**. A global allocator on top of the UEFI pool allocator, so
   `alloc` crates work inside the app.
3. **Exit boot services**. After the allocator is installed, the app exits
   boot services and keeps running on its own code: it masks interrupts,
   proves firmware is gone by writing to the raw UART, and shuts down with a
   runtime service. Runtime services stay available.
4. **Interrupts (bare-metal)**. In the post-exit environment, install an
   interrupt descriptor table and the legacy PIC, with the timer tick
   printed over the raw UART.

## Interface

- `crates/boot`: the UEFI binary. Entry point per the `uefi` crate's
  `#[entry]` attribute: zero parameters, returns `Status`.
- `crates/platform::serial`: open the UEFI Serial IO protocol, set 115200 8N1,
  write bytes. A `log` adapter so `log::info!` and friends go to serial.
- `crates/platform::console`: the UEFI text console (framebuffer) path used
  as fallback and as the `logger` feature's output.
- `crates/platform::mem`: the global allocator.
- `crates/platform::baremetal`: post-exit primitives: raw x86 port I/O, the
  COM1 UART writer, and interrupt masking (increments 3 and 4).
- `crates/platform::interrupts`: IDT and PIC setup, in the bare-metal
  post-exit environment (increment 4).

## Acceptance

1. `cargo build -p boot --release --target x86_64-unknown-uefi` produces a
   PE32+ EFI binary.
2. `scripts/test-boot.sh` runs the binary in QEMU with OVMF and the serial
   port on stdout; the banner text appears and QEMU exits cleanly.
3. The same binary boots on the real PC (Oli runs this) and prints on the
   serial cable.
4. After increment 2: an allocation-heavy smoke test runs inside QEMU.
5. After increment 3: the app confirms boot services are gone by using only
   runtime services and direct hardware afterwards.
6. After increment 4: timer ticks appear on the raw serial UART.

## Sources

- `uefi` crate 0.42 source (`~/.cargo/registry/src/*/uefi-0.42.0/src`):
  entry attribute contract (`src/lib.rs` docs), boot services free functions
  including `exit_boot_services` (`src/boot.rs`), Serial IO protocol
  (`src/proto/console/serial.rs`), runtime reset (`src/runtime/mod.rs`),
  pool allocator (`src/allocator.rs`).
- UEFI spec 2.10: Serial IO protocol defaults (115200 baud, 8 data bits,
  no parity, 1 stop bit) as documented by the `uefi` crate.
- 16450/16550 UART register map (Line Status Register at base+5, THRE bit
  5) and the x86 `cli` instruction, for the raw post-exit console and
  interrupt masking (Linux 8250 serial driver; Intel SDM).
- QEMU docs: OVMF boot with `-bios`/`-drive` and the virtual FAT
  (`file=fat:rw:`) drive format.
- Interrupt hardware (increment 4): Linux `arch/x86/include/asm/desc_defs.h`
  (IDT gate and IDTR layout, gate type 0xE, 256 vectors),
  `arch/x86/include/asm/i8259.h` (8259 PIC ports, ICW4 default, cascade IRQ,
  and the >= 1 us delay between accesses), `arch/x86/include/asm/segment.h`
  (reading the CS selector); Intel 8254 PIT datasheet (command word 0x36,
  divisor latch); Intel SDM Vol 3A ch. 6 (interrupt frame, `cli`/`sti`/`iretq`).