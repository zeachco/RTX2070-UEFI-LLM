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
//! - maps a whole device BAR at a dedicated virtual address, cache-disabled
//!   (PCD) so register reads are not cached. The BAR is mapped with 2 MiB
//!   large pages (page-directory entries with PSE set), one entry per 2 MiB,
//!   up to [`MAX_MMIO_BYTES`]: on the target card the GSP block starts at
//!   BAR0 offset 0x110000, and the 256 MiB VRAM BAR must fit in the same
//!   window later, so one page-directory of 512 large pages (1 GiB) is the
//!   unit. Large pages need a 2 MiB-aligned base; [`can_map`] checks it.
//!
//! The caller saves the firmware CR3 first, calls [`init`] with the BAR's
//! physical base and size, does its work, and restores the saved CR3 so later
//! firmware runtime calls (like the shutdown reset) run on the firmware's
//! known-good tables.
//!
//! # Sources
//!
//! - PTE flag bits: Linux `arch/x86/include/asm/pgtable_types.h`
//!   (`_PAGE_BIT_PRESENT` = 0, `_PAGE_BIT_RW` = 1, `_PAGE_BIT_PCD` = 4,
//!   `_PAGE_BIT_ACCESSED` = 5, `_PAGE_BIT_DIRTY` = 6, `_PAGE_BIT_PSE` = 7).
//! - Four-level layout, 1 GiB pages (PDPE with PSE) and 2 MiB pages (PD with
//!   PSE): Intel SDM Vol 3A section 6.2.5; Linux
//!   `arch/x86/include/asm/pgtable_64_types.h`.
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

/// Size of one MMIO large page: a page-directory entry with PSE set maps
/// 2 MiB (Intel SDM Vol 3A section 6.2.5).
const LARGE_PAGE_BYTES: u64 = 2 * 1024 * 1024;

/// Most device-register bytes to map at [`MMIO_VA`]: one page directory of
/// 512 large pages = 1 GiB. Covers the target card's 16 MiB BAR0 (GSP block
/// at offset 0x110000) and its 256 MiB VRAM BAR with room to spare. A larger
/// BAR is clamped to this window.
const MAX_MMIO_BYTES: u64 = ENTRIES as u64 * LARGE_PAGE_BYTES;

/// Virtual address at which the mapped BAR window appears. Chosen in the
/// high canonical hole; its PML4 index (273) does not collide with the
/// identity map's `PML4[0]`.
pub const MMIO_VA: u64 = 0xFFFF_8880_0000_0000;

/// Second MMIO window one GiB above the first: a different page-directory
/// pointer entry (index 1) of the same PML4 entry, so both windows share the
/// PML4 index. Phase 4 maps the VRAM BAR here; the increment-9 test maps the
/// same BAR0 a second time to exercise the same path.
pub const MMIO_VA2: u64 = MMIO_VA + (1 << 30);

// Compile-time guards on the MMIO_VA page-table index arithmetic: the PML4
// index must be 273, and must not be 0 (which would collide with the identity
// map's PML4[0]).
const _: () = assert!((MMIO_VA >> 39) & 0x1FF == 273);
const _: () = assert!((MMIO_VA >> 39) & 0x1FF != 0);
// The window must be exactly one page directory of large pages.
const _: () = assert!(MAX_MMIO_BYTES as usize == ENTRIES * 2 * 1024 * 1024);
// Window 1 shares the PML4 entry with window 0 and uses PDPT index 1, PD 0.
const _: () = assert!((MMIO_VA2 >> 39) & 0x1FF == 273);
const _: () = assert!((MMIO_VA2 >> 30) & 0x1FF == 1);
const _: () = assert!((MMIO_VA2 >> 21) & 0x1FF == 0);

/// One 4 KiB page table, 4 KiB aligned so it can back a CR3 or a table entry.
/// The array is the storage; it is written and read through raw pointers
/// (page-table entries), which the dead_code lint cannot see, so silence it.
#[allow(dead_code)]
#[repr(align(4096))]
struct Table([u64; ENTRIES]);

// Table pages. All live in the app image (low RAM); with firmware
// identity-mapping RAM their address is also their physical address.
static mut PML4: Table = Table([0; ENTRIES]);
static mut PDPT_ID: Table = Table([0; ENTRIES]);
static mut PDPT_MMIO: Table = Table([0; ENTRIES]);
static mut PD_MMIO: Table = Table([0; ENTRIES]);
static mut PD_MMIO2: Table = Table([0; ENTRIES]);

/// Bytes actually mapped at [`MMIO_VA`] by the last [`init`] call.
static mut MAPPED_BYTES: u64 = 0;

/// Bytes actually mapped at [`MMIO_VA2`] by the last [`map_window1`] call.
static mut MAPPED_BYTES1: u64 = 0;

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

/// True when `bar_phys` can back a 2 MiB large-page MMIO mapping: a page
/// directory entry with PSE set maps a 2 MiB-aligned window, so an unaligned
/// BAR base would shift every read. GPU BARs are aligned to their size (at
/// least 2 MiB), so this holds on the target card; the caller skips the test
/// otherwise.
pub fn can_map(bar_phys: u64) -> bool {
    bar_phys & (LARGE_PAGE_BYTES - 1) == 0
}

/// Build the page tables, identity-map RAM, map the BAR window at `bar_phys`
/// (2 MiB large pages, `bar_size` bytes clamped to [`MAX_MMIO_BYTES`]) at
/// [`MMIO_VA`], and switch CR3.
///
/// The caller must have saved the current CR3 (via [`read_cr3`]) so it can be
/// restored later. Interrupts may stay enabled; the tick handler lives in RAM
/// and stays mapped. [`can_map`] must be true for `bar_phys`.
///
/// # Safety
///
/// The firmware must identity-map physical RAM, so the static tables' virtual
/// addresses double as their physical addresses and the identity map keeps the
/// running code reachable across the CR3 switch. `bar_phys` must be a valid
/// physical address of a device BAR and `bar_size` its size in bytes, greater
/// than zero. Breaking either can triple-fault.
pub unsafe fn init(bar_phys: u64, bar_size: u64) {
    let pml4 = core::ptr::addr_of_mut!(PML4);
    let pdpt_id = core::ptr::addr_of_mut!(PDPT_ID);
    let pdpt_mmio = core::ptr::addr_of_mut!(PDPT_MMIO);
    let pd_mmio = core::ptr::addr_of_mut!(PD_MMIO);
    let mapped = core::ptr::addr_of_mut!(MAPPED_BYTES);

    // A PSE page-directory entry maps a 2 MiB-aligned window; round the base
    // down so the entry arithmetic is sound even at the edge of a BAR.
    let bar_base = bar_phys & !(LARGE_PAGE_BYTES - 1);
    let pages = bar_size.div_ceil(LARGE_PAGE_BYTES).min(ENTRIES as u64) as usize;
    // SAFETY: MAPPED_BYTES is written here, once per init, before any reader
    // of the mapping can run.
    unsafe {
        *mapped = pages as u64 * LARGE_PAGE_BYTES;
    }

    // Identity map: PML4[0] -> PDPT_ID, then 1 GiB pages for 0..IDENTITY_GIB.
    set_entry(table_ptr(pml4), 0, phys_of(pdpt_id) | PTE_PRESENT | PTE_RW);
    for i in 0..IDENTITY_GIB {
        let entry = (i << 30) | PTE_PRESENT | PTE_RW | PTE_PSE | PTE_ACCESSED | PTE_DIRTY;
        set_entry(table_ptr(pdpt_id), i as usize, entry);
    }

    // MMIO chain for MMIO_VA: PML4[273] -> PDPT_MMIO -> PD_MMIO, and the PD
    // entries are the 2 MiB large pages themselves. MMIO_VA has PDPT/PD index
    // 0, so only the PML4 index is non-zero.
    let i4 = ((MMIO_VA >> 39) & 0x1FF) as usize;
    set_entry(table_ptr(pml4), i4, phys_of(pdpt_mmio) | PTE_PRESENT | PTE_RW);
    set_entry(table_ptr(pdpt_mmio), 0, phys_of(pd_mmio) | PTE_PRESENT | PTE_RW);

    // The BAR window itself: one 2 MiB large-page entry per mapped chunk,
    // present, writable, cache-disabled (PCD) for MMIO.
    for i in 0..pages {
        let entry = (bar_base + i as u64 * LARGE_PAGE_BYTES)
            | PTE_PRESENT
            | PTE_RW
            | PTE_PCD
            | PTE_ACCESSED
            | PTE_DIRTY
            | PTE_PSE;
        set_entry(table_ptr(pd_mmio), i, entry);
    }

    // Switch. Loading CR3 flushes the non-global TLB; our large pages are not
    // global, so every mapping is re-walked against the new tables.
    write_cr3(phys_of(pml4));
}

/// Read a 32-bit value from the mapped BAR window at `offset`.
///
/// Only valid after [`init`]; reads through the cache-disabled mapping.
///
/// # Safety
///
/// [`init`] must have run first (so the window at `MMIO_VA` is mapped), and
/// `offset` must be below the mapped size returned to the caller. The value
/// read comes from the device at the mapped BAR.
pub unsafe fn read_mmio32(offset: u64) -> u32 {
    let mapped = core::ptr::addr_of!(MAPPED_BYTES);
    // SAFETY: MAPPED_BYTES was written by `init` before any reader ran.
    let mapped_bytes = unsafe { *mapped };
    debug_assert!(offset < mapped_bytes);
    // SAFETY: MMIO_VA + offset is inside the cache-disabled BAR mapping
    // installed by `init`; this volatile read is the module's whole purpose.
    unsafe { core::ptr::read_volatile((MMIO_VA + offset) as *const u32) }
}

/// Map the BAR window at [`MMIO_VA2`] (window 1): PDPT_MMIO[1] -> PD_MMIO2,
/// then 2 MiB large pages into PD_MMIO2. Same rules as [`init`]: [`can_map`]
/// must be true for `bar_phys`. Call after [`init`], which installs the PML4
/// and PDPT chain window 1 hangs off.
///
/// # Safety
///
/// Same contract as [`init`]: the firmware must identity-map physical RAM so
/// the static tables' addresses double as their physical addresses, and
/// `bar_phys`/`bar_size` must be a valid physical BAR address and its size.
/// Breaking either can triple-fault.
pub unsafe fn map_window1(bar_phys: u64, bar_size: u64) {
    let pdpt_mmio = core::ptr::addr_of_mut!(PDPT_MMIO);
    let pd_mmio2 = core::ptr::addr_of_mut!(PD_MMIO2);
    let mapped1 = core::ptr::addr_of_mut!(MAPPED_BYTES1);

    let bar_base = bar_phys & !(LARGE_PAGE_BYTES - 1);
    let pages = bar_size.div_ceil(LARGE_PAGE_BYTES).min(ENTRIES as u64) as usize;
    // SAFETY: MAPPED_BYTES1 is written here, once per call, before any reader
    // of the mapping can run.
    unsafe {
        *mapped1 = pages as u64 * LARGE_PAGE_BYTES;
    }

    set_entry(table_ptr(pdpt_mmio), 1, phys_of(pd_mmio2) | PTE_PRESENT | PTE_RW);
    for i in 0..pages {
        let entry = (bar_base + i as u64 * LARGE_PAGE_BYTES)
            | PTE_PRESENT
            | PTE_RW
            | PTE_PCD
            | PTE_ACCESSED
            | PTE_DIRTY
            | PTE_PSE;
        set_entry(table_ptr(pd_mmio2), i, entry);
    }
}

/// Read a 32-bit value from the window 1 mapping at [`MMIO_VA2`].
///
/// Only valid after [`map_window1`]; reads through the cache-disabled mapping.
///
/// # Safety
///
/// [`map_window1`] must have run first (so the window at `MMIO_VA2` is
/// mapped), and `offset` must be below the mapped size. The value read comes
/// from the device at the mapped BAR.
pub unsafe fn read_mmio32_w1(offset: u64) -> u32 {
    let mapped = core::ptr::addr_of!(MAPPED_BYTES1);
    // SAFETY: MAPPED_BYTES1 was written by `map_window1` before any reader ran.
    let mapped_bytes = unsafe { *mapped };
    debug_assert!(offset < mapped_bytes);
    // SAFETY: MMIO_VA2 + offset is inside the cache-disabled BAR mapping
    // installed by `map_window1`; this volatile read serves the same purpose
    // as window 0's.
    unsafe { core::ptr::read_volatile((MMIO_VA2 + offset) as *const u32) }
}

/// Write a 32-bit value to the window 1 mapping at [`MMIO_VA2`].
///
/// Only valid after [`map_window1`]; writes through the cache-disabled mapping.
///
/// # Safety
///
/// [`map_window1`] must have run first, and `offset + 4` must be below the
/// mapped size. The value goes to the device at the mapped BAR.
pub unsafe fn write_mmio32_w1(offset: u64, v: u32) {
    let mapped = core::ptr::addr_of!(MAPPED_BYTES1);
    // SAFETY: MAPPED_BYTES1 was written by `map_window1` before any writer ran.
    let mapped_bytes = unsafe { *mapped };
    debug_assert!(offset + 4 <= mapped_bytes);
    // SAFETY: MMIO_VA2 + offset is inside the cache-disabled BAR mapping
    // installed by `map_window1`; this volatile write serves the same purpose
    // as window 0's reads.
    unsafe { core::ptr::write_volatile((MMIO_VA2 + offset) as *mut u32, v) }
}

/// Write an 8-bit value to the window 1 mapping at [`MMIO_VA2`].
///
/// Only valid after [`map_window1`]; writes through the cache-disabled mapping.
///
/// # Safety
///
/// [`map_window1`] must have run first, and `offset + 1` must be below the
/// mapped size. The value goes to the device at the mapped BAR.
pub unsafe fn write_mmio8_w1(offset: u64, v: u8) {
    let mapped = core::ptr::addr_of!(MAPPED_BYTES1);
    // SAFETY: MAPPED_BYTES1 was written by `map_window1` before any writer ran.
    let mapped_bytes = unsafe { *mapped };
    debug_assert!(offset < mapped_bytes);
    // SAFETY: MMIO_VA2 + offset is inside the cache-disabled BAR mapping
    // installed by `map_window1`.
    unsafe { core::ptr::write_volatile((MMIO_VA2 + offset) as *mut u8, v) }
}