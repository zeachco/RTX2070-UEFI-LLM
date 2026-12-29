//! Own page tables and MMIO mapping (phase 1 increment 5 / phase 2).
//!
//! After `exit_boot_services` the app still runs on the firmware's page
//! tables. Device registers (MMIO) live behind physical addresses the
//! firmware does not map, so to touch a BAR we need our own mappings.
//!
//! This module builds a four-level page table that
//!
//! - identity-maps a generous slice of physical RAM with 1 GiB pages, so the
//!   app's own code, stack and data stay reachable across the CR3 switch, and
//! - maps one device BAR page at a dedicated virtual address, cache-disabled
//!   (PCD) so register reads are not cached.
//!
//! The caller saves the firmware CR3 first, calls [`init`], does its work, and
//! restores the saved CR3 so later firmware runtime calls (like the shutdown
//! reset) run on the firmware's known-good tables.
//!
//! # Sources
//!
//! - PTE flag bits: Linux `arch/x86/include/asm/pgtable_types.h`
//!   (`_PAGE_BIT_PRESENT` = 0, `_PAGE_BIT_RW` = 1, `_PAGE_BIT_PCD` = 4,
//!   `_PAGE_BIT_ACCESSED` = 5, `_PAGE_BIT_DIRTY` = 6, `_PAGE_BIT_PSE` = 7).
//! - Four-level layout and 1 GiB pages (PDPE with PSE set): Intel SDM Vol 3A
//!   section 6.2.5; Linux `arch/x86/include/asm/pgtable_64_types.h`.
//! - Loading CR3 flushes the non-global TLB: Intel SDM Vol 3A section 4.10.
//! - UEFI identity-maps physical RAM, so a static's address is also its
//!   physical address (verified in QEMU by this very switch).

/// PTE / PDE / PDPE flag bits (Linux `pgtable_types.h` bit numbers).
const PTE_PRESENT: u64 = 1 << 0;
const PTE_RW: u64 = 1 << 1;
const PTE_PCD: u64 = 1 << 4;
const PTE_ACCESSED: u64 = 1 << 5;
const PTE_DIRTY: u64 = 1 << 6;
const PTE_PSE: u64 = 1 << 7;

/// Entries per page table (4 KiB page / 8 bytes per entry).
const ENTRIES: usize = 512;

/// How many GiB of physical RAM to identity-map with 1 GiB pages. Chosen
/// generously so the app (loaded by firmware into low memory) always stays
/// reachable after the CR3 switch.
const IDENTITY_GIB: u64 = 16;

/// Virtual address at which the single mapped BAR page appears. Chosen in the
/// high canonical hole; its PML4 index (273) does not collide with the
/// identity map's `PML4[0]`.
pub const MMIO_VA: u64 = 0xFFFF_8880_0000_0000;

// Compile-time guards on the MMIO_VA page-table index arithmetic: the PML4
// index must be 273, and must not be 0 (which would collide with the identity
// map's PML4[0]).
const _: () = assert!((MMIO_VA >> 39) & 0x1FF == 273);
const _: () = assert!((MMIO_VA >> 39) & 0x1FF != 0);

/// One 4 KiB page table, 4 KiB aligned so it can back a CR3 or a table entry.
/// The array is the storage; it is written and read through raw pointers
/// (page-table entries), which the dead_code lint cannot see, so silence it.
#[allow(dead_code)]
#[repr(align(4096))]
struct Table([u64; ENTRIES]);

// Five table pages. All live in the app image (low RAM); with firmware
// identity-mapping RAM their address is also their physical address.
static mut PML4: Table = Table([0; ENTRIES]);
static mut PDPT_ID: Table = Table([0; ENTRIES]);
static mut PDPT_MMIO: Table = Table([0; ENTRIES]);
static mut PD_MMIO: Table = Table([0; ENTRIES]);
static mut PT_MMIO: Table = Table([0; ENTRIES]);

/// Raw mutable pointer to a table's first entry, as a `*mut u64`.
#[inline]
fn table_ptr(t: *const Table) -> *mut u64 {
    t as *mut u64
}

/// The physical address of a table. Valid because firmware identity-maps RAM,
/// so a static's virtual address equals its physical address.
#[inline]
fn phys_of(t: *const Table) -> u64 {
    t as u64
}

/// Write one entry of a page-table page. A safe wrapper around the pointer
/// arithmetic and the volatile store, so [`init`] stays free of inline
/// `unsafe` (edition 2024 wants unsafe ops inside unsafe fns marked).
#[inline]
fn set_entry(table: *mut u64, idx: usize, val: u64) {
    // SAFETY: `table` points to a live 4 KiB page-table page and `idx` is a
    // valid entry index (< ENTRIES), so `table.add(idx)` stays in bounds.
    unsafe {
        table.add(idx).write_volatile(val);
    }
}

/// Read CR3 (the physical base of the current page-table root).
pub fn read_cr3() -> u64 {
    let v: u64;
    // SAFETY: reading a control register has no memory or flag side effects.
    unsafe {
        core::arch::asm!("mov {0}, cr3", out(reg) v, options(nomem, nostack, preserves_flags));
    }
    v
}

/// Read CR4 (for diagnostics: PAE, paging options).
pub fn read_cr4() -> u64 {
    let v: u64;
    // SAFETY: reading a control register has no memory or flag side effects.
    unsafe {
        core::arch::asm!("mov {0}, cr4", out(reg) v, options(nomem, nostack, preserves_flags));
    }
    v
}

/// Load a new page-table root into CR3. Flushing the non-global TLB is part of
/// the instruction. No `nomem` here on purpose: it keeps the compiler from
/// reordering the page-table stores above across the switch.
pub fn write_cr3(v: u64) {
    // SAFETY: the caller guarantees `v` is a physical, 4 KiB-aligned page-table
    // root that maps at least the code currently executing.
    unsafe {
        core::arch::asm!("mov cr3, {0}", in(reg) v, options(nostack));
    }
}

/// Build the page tables, identity-map RAM, map the BAR page at `bar_phys`
/// (one 4 KiB page) at [`MMIO_VA`], and switch CR3.
///
/// The caller must have saved the current CR3 (via [`read_cr3`]) so it can be
/// restored later. Interrupts may stay enabled; the tick handler lives in RAM
/// and stays mapped.
///
/// # Safety
///
/// The firmware must identity-map physical RAM, so the static tables' virtual
/// addresses double as their physical addresses and the identity map keeps the
/// running code reachable across the CR3 switch. `bar_phys` must be a valid
/// physical address of a device BAR page. Breaking either can triple-fault.
pub unsafe fn init(bar_phys: u64) {
    let pml4 = core::ptr::addr_of_mut!(PML4);
    let pdpt_id = core::ptr::addr_of_mut!(PDPT_ID);
    let pdpt_mmio = core::ptr::addr_of_mut!(PDPT_MMIO);
    let pd_mmio = core::ptr::addr_of_mut!(PD_MMIO);
    let pt_mmio = core::ptr::addr_of_mut!(PT_MMIO);

    // Identity map: PML4[0] -> PDPT_ID, then 1 GiB pages for 0..IDENTITY_GIB.
    set_entry(table_ptr(pml4), 0, phys_of(pdpt_id) | PTE_PRESENT | PTE_RW);
    for i in 0..IDENTITY_GIB {
        let entry = (i << 30) | PTE_PRESENT | PTE_RW | PTE_PSE | PTE_ACCESSED | PTE_DIRTY;
        set_entry(table_ptr(pdpt_id), i as usize, entry);
    }

    // MMIO chain for MMIO_VA: PML4[273] -> PDPT_MMIO -> PD_MMIO -> PT_MMIO.
    // MMIO_VA has PDPT/PD/PT index 0, so only the PML4 index is non-zero.
    let i4 = ((MMIO_VA >> 39) & 0x1FF) as usize;
    set_entry(table_ptr(pml4), i4, phys_of(pdpt_mmio) | PTE_PRESENT | PTE_RW);
    set_entry(table_ptr(pdpt_mmio), 0, phys_of(pd_mmio) | PTE_PRESENT | PTE_RW);
    set_entry(table_ptr(pd_mmio), 0, phys_of(pt_mmio) | PTE_PRESENT | PTE_RW);
    // The BAR page itself: present, writable, cache-disabled (PCD) for MMIO.
    let bar_entry = (bar_phys & !0xFFF) | PTE_PRESENT | PTE_RW | PTE_PCD | PTE_ACCESSED | PTE_DIRTY;
    set_entry(table_ptr(pt_mmio), 0, bar_entry);

    // Switch. Loading CR3 flushes the non-global TLB; our 1 GiB pages are not
    // global, so every mapping is re-walked against the new tables.
    write_cr3(phys_of(pml4));
}

/// Read a 32-bit value from the mapped BAR page at `offset` (0..0xFFF).
///
/// Only valid after [`init`]; reads through the cache-disabled mapping.
///
/// # Safety
///
/// [`init`] must have run first (so `MMIO_VA` is mapped), and `offset` must be
/// below 0x1000. The value read comes from the device at the mapped BAR.
pub unsafe fn read_mmio32(offset: u64) -> u32 {
    debug_assert!(offset < 0x1000);
    // SAFETY: MMIO_VA + offset is the cache-disabled mapping of the BAR page
    // installed by `init`; this volatile read is the module's whole purpose.
    unsafe { core::ptr::read_volatile((MMIO_VA + offset) as *const u32) }
}