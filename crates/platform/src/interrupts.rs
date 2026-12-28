//! Bare-metal interrupts: own IDT, legacy 8259 PIC, 8254 PIT timer ticks.
//! Spec: `specs/010-boot.md` (increment 4, acceptance 6).
//!
//! After `exit_boot_services` the firmware's interrupt handlers are gone,
//! but the firmware's GDT is still loaded and its memory untouched (the app
//! allocates and writes nothing after the exit). So this module installs the
//! app's own IDT with gates that reuse the firmware's code segment — read
//! from CS — and re-initialises the interrupt hardware from a known state:
//!
//! 1. Fill 256 IDT gates: vector 0x20 (IRQ0, the timer) goes to `irq0_stub`;
//!    every other vector goes to `halt_stub`, so an unexpected event parks
//!    the machine loudly instead of corrupting state.
//! 2. `lidt` the new table.
//! 3. Re-initialise both cascaded 8259 PICs (ICW1..ICW4), unmasking only
//!    IRQ0. ICW1 resets the in-service registers, clearing anything the
//!    firmware left pending.
//! 4. Program the 8254 PIT channel 0 as a ~100 Hz square wave, so IRQ0
//!    ticks at a known rate even if firmware left the timer stopped.
//!
//! Interrupts stay masked throughout `init`; the caller enables them with
//! `baremetal::sti` when ready to receive ticks.
//!
//! # Sources
//!
//! - IDT gate layout, gate type, IDTR format, vector count: Linux
//!   `arch/x86/include/asm/desc_defs.h` (`struct gate_struct`,
//!   `struct idt_bits`, `GATE_INTERRUPT`, `struct desc_ptr`, `IDT_ENTRIES`).
//! - PIC ports, ICW4 default, cascade IRQ, and the >= 1 us delay between
//!   accesses: Linux `arch/x86/include/asm/i8259.h` (`PIC_MASTER_CMD`..
//!   `PIC_SLAVE_IMR`, `MASTER_ICW4_DEFAULT`, `PIC_CASCADE_IR`, `outb_pic`).
//! - Reading the CS selector: Linux `arch/x86/include/asm/segment.h`
//!   (`SAVE_SEGMENT`, `mov %cs, %reg`).
//! - PIT command word and divisor latch: Intel 8254 datasheet; command
//!   0x36 = channel 0, low-then-high divisor access, mode 3 (square wave).
//!   Base clock 1193182 Hz; divisor 11932 gives 100.0 Hz.
//! - Interrupt frame: Intel SDM Vol 3A ch. 6 — an interrupt gate (type 0xE)
//!   clears EFLAGS.IF on entry; with gate DPL == CPL the CPU pushes RIP, CS,
//!   RFLAGS only (no stack switch) and `iretq` restores them.

use core::arch::{asm, global_asm};
use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::baremetal::{outb, read_cs};

/// IDT entries: x86 has 256 vector slots.
/// Source: Linux `arch/x86/include/asm/desc_defs.h` (`IDT_ENTRIES`).
const IDT_ENTRIES: usize = 256;

/// Vector the remapped master PIC delivers IRQ0 (the PIT) on.
const IRQ0_VECTOR: usize = 0x20;

/// Gate options word: IST=0, reserved=0, type=0xE (interrupt gate), DPL=0,
/// P=1 — packed into the u16 exactly like Linux's `struct idt_bits`
/// (`ist:3, zero:5, type:5, dpl:2, p:1`), giving 0x8E00.
/// Source: Linux `arch/x86/include/asm/desc_defs.h` (`GATE_INTERRUPT`).
const GATE_INTERRUPT_DPL0: u16 = 0x8E00;

/// One 16-byte IDT gate, field-for-field Linux's `struct gate_struct`
/// (offset_low, segment, idt_bits, offset_middle, offset_high, reserved).
/// Source: Linux `arch/x86/include/asm/desc_defs.h`.
#[repr(C)]
struct IdtGate {
    offset_low: u16,
    selector: u16,
    options: u16,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

/// The IDT. `static mut` plus raw-pointer access keeps this valid under
/// edition 2024 (no references to statics) and needs no allocator.
static mut IDT: [IdtGate; IDT_ENTRIES] = [const {
    IdtGate {
        offset_low: 0,
        selector: 0,
        options: 0,
        offset_mid: 0,
        offset_high: 0,
        reserved: 0,
    }
}; IDT_ENTRIES];

/// The IDTR operand: 2-byte limit + 8-byte base, exactly Linux's
/// `struct desc_ptr`. Source: `arch/x86/include/asm/desc_defs.h`.
#[repr(C, packed)]
struct IdtPtr {
    limit: u16,
    base: u64,
}

// The two assembly stubs live in `global_asm` below. Declaring them as
// external symbols lets Rust take their addresses for the IDT without
// reading them (they are code, not data) and without references.
unsafe extern "C" {
    static irq0_stub: u8;
    static halt_stub: u8;
}

/// Ticks received since `init`. Relaxed ordering: the counter is only read
/// by the main loop for reporting; a slightly stale read corrupts nothing.
static TICKS: AtomicUsize = AtomicUsize::new(0);

/// The Rust side of the IRQ0 stub: count one tick. Called from assembly
/// with every general-purpose register saved, so it may use any of them.
/// It is a leaf (one locked add, no stack frame), so the stack alignment
/// at entry does not matter.
#[unsafe(no_mangle)]
extern "C" fn irq0_handler() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

/// Ticks received so far (for the boot app's reporting loop).
pub fn ticks() -> usize {
    TICKS.load(Ordering::Relaxed)
}

/// Build one interrupt gate: the 64-bit handler address split across the
/// offset fields, the firmware's code selector, type 0xE / DPL 0 / P 1.
/// Field order per Linux `struct gate_struct`.
fn make_gate(addr: usize, selector: u16) -> IdtGate {
    IdtGate {
        offset_low: addr as u16,
        selector,
        options: GATE_INTERRUPT_DPL0,
        offset_mid: ((addr >> 16) & 0xFFFF) as u16,
        offset_high: (addr >> 32) as u32,
        reserved: 0,
    }
}

// 8259 PIC ports. Source: Linux `arch/x86/include/asm/i8259.h`
// (PIC_MASTER_CMD/IMR, PIC_SLAVE_CMD/IMR).
const PIC1_CMD: u16 = 0x20;
const PIC1_DATA: u16 = 0x21;
const PIC2_CMD: u16 = 0xA0;
const PIC2_DATA: u16 = 0xA1;

// ICW values. ICW1: edge-triggered, cascaded, ICW4 needed, start init.
// ICW2: vector bases (master IRQ0..7 -> 0x20..0x27, slave -> 0x28..0x2F).
// ICW3: master says the slave hangs off IRQ2; slave says its identity is 2.
// ICW4: 8086 mode — Linux's MASTER_ICW4_DEFAULT (i8259.h).
// Source: 8259 datasheet init flow; Linux i8259.h values.
const ICW1: u8 = 0x11;
const ICW2_MASTER: u8 = 0x20;
const ICW2_SLAVE: u8 = 0x28;
const ICW3_MASTER: u8 = 0x04;
const ICW3_SLAVE: u8 = 0x02;
const ICW4: u8 = 0x01;

/// Busy-wait over 1 us between PIC accesses.
///
/// Linux's `outb_pic` (i8259.h) waits `udelay(2)` after every PIC write
/// because some chipsets need it. After the exit there is no timer source
/// yet, so this is a bounded spin: `spin_loop` compiles to `pause` (>= 10
/// cycles on every x86 of the last ~15 years), so 256 pauses is >= 2560
/// cycles — comfortably over 1 us at any plausible clock.
fn pic_delay() {
    for _ in 0..256 {
        core::hint::spin_loop();
    }
}

fn pic_write(data_port: u16, value: u8) {
    outb(data_port, value);
    pic_delay();
}

/// Re-initialise both PICs and unmask only IRQ0 (the timer).
///
/// Each chip sees its ICWs in order (ICW1, ICW2, ICW3, ICW4); the slave is
/// fully masked — no legacy device is wired to it for this app's lifetime.
fn pic_init() {
    outb(PIC1_CMD, ICW1);
    pic_delay();
    outb(PIC2_CMD, ICW1);
    pic_delay();
    pic_write(PIC1_DATA, ICW2_MASTER);
    pic_write(PIC2_DATA, ICW2_SLAVE);
    pic_write(PIC1_DATA, ICW3_MASTER);
    pic_write(PIC2_DATA, ICW3_SLAVE);
    pic_write(PIC1_DATA, ICW4);
    pic_write(PIC2_DATA, ICW4);
    pic_write(PIC1_DATA, 0b1111_1110); // unmask IRQ0 only
    pic_write(PIC2_DATA, 0xFF); // mask everything on the slave
}

// 8254 PIT ports: counters 0..2 at 0x40..0x42, mode/command at 0x43.
// Source: Intel 8254 datasheet / PC convention.
const PIT_CH0_DATA: u16 = 0x40;
const PIT_CMD: u16 = 0x43;

/// Command word 0x36: channel 0, low-then-high divisor access, mode 3
/// (square wave generator). Source: Intel 8254 datasheet command word.
const PIT_CH0_LOHI_MODE3: u8 = 0x36;

/// Program channel 0 for 100.0 Hz: divisor 11932 = 0x2EA4 against the
/// 1193182 Hz base clock. Firmware may or may not have left the timer
/// running; programming it makes the tick rate known either way.
/// Source: Intel 8254 datasheet (divisor latch, mode 3).
fn pit_init() {
    outb(PIT_CMD, PIT_CH0_LOHI_MODE3);
    outb(PIT_CH0_DATA, 0xA4); // divisor low byte
    outb(PIT_CH0_DATA, 0x2E); // divisor high byte
}

/// Install the app's own IDT, re-initialise the PIC, and start the PIT.
///
/// Call with interrupts masked (`baremetal::cli`); the caller enables them
/// with `baremetal::sti` when ready for ticks. The gates reuse the code
/// segment the firmware loaded (read from CS), so no GDT is installed: the
/// firmware's GDT stays valid — untouched memory — and keeps serving
/// segment translation for interrupt entry and `iretq`.
pub fn init() {
    let selector = (read_cs() & 0xFFFF) as u16;
    let irq0_addr = addr_of!(irq0_stub) as usize;
    let halt_addr = addr_of!(halt_stub) as usize;

    // SAFETY: single-threaded with interrupts masked; this is the only
    // writer of IDT, and `lidt` publishes it only after every gate is set.
    unsafe {
        let idt = addr_of_mut!(IDT) as *mut IdtGate;
        for vector in 0..IDT_ENTRIES {
            let addr = if vector == IRQ0_VECTOR {
                irq0_addr
            } else {
                halt_addr
            };
            core::ptr::write(idt.add(vector), make_gate(addr, selector));
        }
        let ptr = IdtPtr {
            limit: (IDT_ENTRIES as u16) * 16 - 1,
            base: idt as u64,
        };
        // SAFETY: `ptr` is a local that outlives the instruction; `lidt`
        // reads the 10-byte descriptor at that address and changes no flags.
        asm!(
            "lidt [{0}]",
            in(reg) &ptr as *const IdtPtr as u64,
            options(nostack, preserves_flags),
        );
    }

    pic_init();
    pit_init();
}

// The two stubs, in Intel syntax like the rest of the crate.
//
// irq0_stub: the CPU has pushed RIP, CS, RFLAGS (interrupt gate; no SS/RSP
// because gate DPL == CPL, no stack switch). Save every general-purpose
// register because the Rust handler may clobber them, count the tick, send
// the non-specific EOI to the master PIC so the next tick can arrive,
// restore, and `iretq` back into the interrupted code.
//
// halt_stub: every other vector lands here. With only IRQ0 unmasked and no
// software interrupts issued, reaching this stub means a CPU exception or
// an NMI — a bug. `cli` + `hlt` parks the machine so the failure is loud
// (the QEMU test times out) instead of silently corrupting state.
global_asm!(
    ".text",
    ".globl irq0_stub",
    "irq0_stub:",
    "    push rax",
    "    push rcx",
    "    push rdx",
    "    push rbx",
    "    push rbp",
    "    push rsi",
    "    push rdi",
    "    push r8",
    "    push r9",
    "    push r10",
    "    push r11",
    "    push r12",
    "    push r13",
    "    push r14",
    "    push r15",
    "    call irq0_handler",
    "    mov al, 0x20",
    "    out 0x20, al", // non-specific EOI, master PIC
    "    pop r15",
    "    pop r14",
    "    pop r13",
    "    pop r12",
    "    pop r11",
    "    pop r10",
    "    pop r9",
    "    pop r8",
    "    pop rdi",
    "    pop rsi",
    "    pop rbp",
    "    pop rbx",
    "    pop rdx",
    "    pop rcx",
    "    pop rax",
    "    iretq",
    ".globl halt_stub",
    "halt_stub:",
    "    cli",
    "1:  hlt",
    "    jmp 1b",
);