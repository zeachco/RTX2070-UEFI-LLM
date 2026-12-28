# Phase 1 increment 4 — bare-metal interrupts (IDT + PIC + timer tick)

**Date:** 2026-12-28
**Spec:** `specs/010-boot.md` (increment 4, acceptance 6)
**Status:** done — verified in QEMU (5 timer ticks on the raw UART, clean shutdown)

## What was built

After `exit_boot_services` the app installs its own interrupt stack from
scratch (`crates/platform/src/interrupts.rs`):

- **IDT**: 256 gates. Vector 0x20 (IRQ0, the timer) points at `irq0_stub`;
  every other vector points at `halt_stub`, which parks the machine on an
  unexpected event instead of corrupting state.
- **Legacy 8259 PIC**: both cascaded chips re-initialised (ICW1..ICW4), only
  IRQ0 unmasked. ICW1 resets the in-service registers, so anything the
  firmware left pending is cleared.
- **8254 PIT**: channel 0 programmed as a ~100 Hz square wave (divisor 11932
  against the 1.193182 MHz base clock), so ticks arrive at a known rate no
  matter what firmware left behind.
- **Stubs** (`global_asm!`, Intel syntax): `irq0_stub` saves every GP
  register, calls the Rust counter, sends the non-specific EOI, restores, and
  `iretq`s. The boot app waits (bounded) for five ticks, then prints the
  count on the raw UART.

## Key insight: reuse the firmware's GDT, do not switch it

The risky part of taking interrupts in a live UEFI app is the code segment:
IDT gates need a valid 64-bit code selector, and replacing the GDT would force
a delicate far jump to reload CS. The way out: **read the current CS selector**
(`mov eax, cs`, the same move Linux's `SAVE_SEGMENT` makes) and reuse it for
every gate. The firmware's GDT stays loaded and untouched — the app allocates
and writes nothing after the exit — so its selectors remain valid for interrupt
entry and `iretq`. No GDT, no far jump, no risk.

## Sources (verified, not guessed)

- IDT gate / IDTR layout, gate type 0xE, 256 vectors: Linux
  `arch/x86/include/asm/desc_defs.h` (`struct gate_struct`, `struct idt_bits`,
  `GATE_INTERRUPT`, `struct desc_ptr`, `IDT_ENTRIES`).
- PIC ports, ICW4 = 0x01, cascade on IRQ2, and the **>= 1 us delay required
  between PIC accesses** (`outb_pic` does `udelay(2)`): Linux
  `arch/x86/include/asm/i8259.h`. The delay is easy to miss; with no timer
  source yet, a bounded `pause` spin stands in for it.
- Reading CS: Linux `arch/x86/include/asm/segment.h` (`SAVE_SEGMENT`).
- PIT command word 0x36 and divisor latch: Intel 8254 datasheet.
- Interrupt frame (interrupt gate clears IF; DPL == CPL means RIP/CS/RFLAGS
  only, no stack switch): Intel SDM Vol 3A ch. 6.

## Gotchas learned

- **Edition 2024 unsafe attributes**: `#[no_mangle]` must be
  `#[unsafe(no_mangle)]`; `static mut` must be reached through `addr_of_mut!`
  (no references); extern symbol blocks must be `unsafe extern "C"`.
- **Intel asm needs no flag here**: this toolchain/target accepts Intel-syntax
  templates (`in al, dx`, `lidt [rax]`) without `options(intel)`.
- **The PIC delay is real**: i8259.h waits `udelay(2)` after every write; some
  chipsets genuinely need it.
- `iretq` (not `iret`) in 64-bit mode, and the CPU pushes only RIP/CS/RFLAGS
  for a same-privilege interrupt (no SS/RSP).

## Verification

`scripts/test-boot.sh`: QEMU q35 + OVMF, serial on stdout. The log now ends
with `interrupts: timer ticks: 5` and QEMU exits 0. Clippy clean.

## What is next

Page tables + MMIO mapping — the step that lets the app map a device's BAR and
read its registers. On real hardware that means mapping the RTX 2070's BAR0 and
reading back the exact device ID (the `gpu:` line only proved the card is on
the bus, through config space).