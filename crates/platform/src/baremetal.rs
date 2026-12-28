//! Bare-metal primitives for the world *after* `exit_boot_services`.
//! Spec: `specs/010-boot.md` (increment 4).
//!
//! Once boot services are gone there is no firmware, no global allocator and
//! no console protocol — only direct hardware access and the runtime service
//! table. Everything here is a raw x86 port instruction or a CPU instruction:
//! nothing allocates, nothing calls into UEFI, and nothing can panic, so it
//! stays valid in the post-exit world where the allocator panics on use.
//!
//! These complement `serial.rs` (which talks to the UART through the UEFI
//! Serial I/O protocol while boot services are still alive). After the exit,
//! `write_com1` takes that UART's place.

/// Standard PC COM1 base port. QEMU `-serial stdio` maps serial0 here, and
/// it is the conventional address of the first on-board UART.
/// Source: PC hardware convention (COM1 = 0x3F8), as in the Linux 8250
/// serial driver's default I/O port map.
const COM1: u16 = 0x3F8;

/// COM1 Line Status Register, at base + 5.
/// Source: 16450/16550 UART register map (LSR = base+5), as used by the
/// Linux 8250 driver (`drivers/tty/serial/8250/`).
const COM1_LSR: u16 = COM1 + 5;

/// LSR bit 5, "Transmitter Holding Register Empty": the UART may accept the
/// next byte. Source: 16450/16550 LSR definitions (Linux 8250 driver).
const LSR_THRE: u8 = 1 << 5;

/// Read one byte from 16-bit x86 port `port` (`in al, dx`).
///
/// Public so later bare-metal code (PIC programming, device probes) can reuse
/// the same primitive instead of repeating the inline asm.
#[inline]
pub fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: `port` is a valid I/O port address; the instruction only touches
    // the port and the AL register, no memory and no stack. Port I/O does not
    // modify EFLAGS, so `preserves_flags` is accurate (matches pci.rs).
    unsafe {
        core::arch::asm!(
            "in al, dx",
            out("al") value,
            in("dx") port,
            options(nomem, nostack, preserves_flags),
        );
    }
    value
}

/// Write one byte `value` to 16-bit x86 port `port` (`out dx, al`).
///
/// Public for the same reason as [`inb`].
#[inline]
pub fn outb(port: u16, value: u8) {
    // SAFETY: `port` is a valid I/O port address; the instruction only touches
    // the port and the AL register, no memory and no stack.
    unsafe {
        core::arch::asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags),
        );
    }
}

/// Send one byte to COM1, waiting until the transmitter can accept it.
///
/// This assumes the UART is already initialised (baud rate, 8N1, FIFO) — which
/// it is, because the UEFI Serial I/O protocol configured it for the banner
/// before boot services were exited, and that hardware state survives the
/// exit. Only the THR/THRE handshake is needed here.
fn uart_putc(byte: u8) {
    // Poll LSR.THRE until the holding register is empty, but only for a
    // bounded number of iterations. On a machine with no UART at COM1 the
    // status port may never report THRE; without this bound the app would
    // spin here forever and never reach the shutdown. A real 16550 at 115200
    // baud sets THRE again within a few thousand iterations, so the bound is
    // only ever hit on absent or dead hardware, where the write below simply
    // goes nowhere. The asm read is re-executed every iteration (it has an
    // output), so this is a real poll and not optimised away.
    const READY_TIMEOUT: u32 = 1_000_000;
    for _ in 0..READY_TIMEOUT {
        if (inb(COM1_LSR) & LSR_THRE) != 0 {
            break;
        }
        core::hint::spin_loop();
    }
    outb(COM1, byte);
}

/// Write `bytes` straight to COM1, bypassing all firmware.
///
/// Intended for use after `exit_boot_services`, when the UEFI console and
/// Serial I/O protocols are gone. Takes a byte slice (no formatting) because
/// the global allocator panics after the exit.
pub fn write_com1(bytes: &[u8]) {
    for &byte in bytes {
        uart_putc(byte);
    }
}

/// Mask maskable hardware interrupts (x86 `cli`, clear EFLAGS.IF).
///
/// Call this immediately after `exit_boot_services`: the firmware's interrupt
/// handlers may no longer be present, so a stray timer tick must not be allowed
/// to vector into them. Interrupts stay masked until later code builds its own
/// IDT and re-enables them.
///
/// Source: Intel SDM, `CLI — Clear Interrupt Flag`. The UEFI application runs
/// at CPL 0, so the privileged instruction is permitted.
pub fn cli() {
    // SAFETY: CPL 0 permits `cli`. It changes EFLAGS.IF (so no
    // `preserves_flags`) and touches no memory or stack.
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
    }
}

/// Unmask maskable hardware interrupts (x86 `sti`, set EFLAGS.IF).
///
/// Call after the IDT and PIC are installed so timer ticks can be delivered.
/// Source: Intel SDM, `STI — Set Interrupt Flag`. The app runs at CPL 0.
pub fn sti() {
    // SAFETY: CPL 0 permits `sti`. It changes EFLAGS.IF (so no
    // `preserves_flags`) and touches no memory or stack.
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack));
    }
}

/// Read the current code-segment (CS) selector.
///
/// The selector names the kernel code segment in the loaded GDT. The IDT
/// gates built later reuse it, so an interrupt loads a valid code segment
/// without the app installing (and far-jumping to) a GDT of its own.
/// Source: Linux `arch/x86/include/asm/segment.h` (`SAVE_SEGMENT`, which
/// reads a segment register with `mov %cs, %reg`); Intel SDM `MOV r32, Sreg`.
pub fn read_cs() -> u32 {
    let cs: u32;
    // SAFETY: reads the CS selector into a GP register; touches no memory or
    // stack and does not modify EFLAGS.
    unsafe {
        core::arch::asm!(
            "mov {0:e}, cs",
            out(reg) cs,
            options(nomem, nostack, preserves_flags),
        );
    }
    cs
}