# Phase 1 increment 5: own page tables and MMIO mapping (2026-12-28)

## What this increment does

After `exit_boot_services` the app still runs on the firmware's page tables.
The firmware identity-maps physical RAM (virtual address = physical address),
so the app's own code, stack and data keep working. But device registers (MMIO)
live at physical addresses the firmware does not map into the app's address
space. To touch a device BAR we need our own mapping.

This increment builds a small four-level page table, switches CR3 to it, reads
one device register through the new mapping, then puts the firmware's CR3 back
so the runtime shutdown reset still works.

New module: `crates/platform/src/paging.rs`.

## What the page tables do

They have two jobs.

**1. Identity-map RAM.** Map the first 16 GiB of physical RAM with 1 GiB pages
(PML4[0] -> a page-directory-pointer table, then 16 entries with the PSE bit
set). The app was loaded by firmware into low memory, and firmware identity-maps
RAM, so mapping 0..16 GiB identity keeps every byte of the running app
reachable. Without this, the CR3 switch would unmap the code we are executing
from, and the next instruction would fault.

**2. Map one BAR page as MMIO.** Map a single device BAR page at a fixed high
virtual address, `MMIO_VA = 0xFFFF_8880_0000_0000`, with the PCD bit set (page
cache disable). PCD matters: without it the CPU could cache device register
reads, and we would read stale values instead of live hardware. The BAR page's
entry is `present | rw | pcd | accessed | dirty`.

`MMIO_VA` was chosen so its PML4 index (273) does not collide with the identity
map's PML4[0]. A compile-time `assert!` guards this index arithmetic, so a bad
choice fails the build, not the boot.

## The switch, and why it is safe

The sequence in the boot app (after the timer-tick test, before shutdown):

1. `old_cr3 = read_cr3()` — save the firmware's page-table root.
2. `paging::init(bar_phys)` — build the tables, then `mov cr3, <our PML4>`.
3. Read `BAR0[0]` through `read_mmio32(0)`.
4. `write_cr3(old_cr3)` — put the firmware's tables back.
5. `runtime::reset(SHUTDOWN)` — still works, because we are back on firmware
   tables.

Loading CR3 flushes the non-global TLB (Intel SDM Vol 3A section 4.10). Our
pages are not global, so every mapping is re-walked against the new tables. The
switch is safe only because the identity map keeps the running code mapped.

Saving and restoring the firmware CR3 is not optional. `runtime::reset` is a
firmware runtime call; it expects to run on the page tables firmware gave us.
If we left our tables loaded, the reset could fault. So we always restore.

## Sources (verified, not guessed)

- PTE flag bit numbers: Linux `arch/x86/include/asm/pgtable_types.h`
  (`_PAGE_BIT_PRESENT` 0, `_PAGE_BIT_RW` 1, `_PAGE_BIT_PCD` 4,
  `_PAGE_BIT_ACCESSED` 5, `_PAGE_BIT_DIRTY` 6, `_PAGE_BIT_PSE` 7).
- Four-level layout and 1 GiB pages (PDPE with PSE set): Intel SDM Vol 3A
  section 6.2.5; Linux `arch/x86/include/asm/pgtable_64_types.h`.
- CR3 load flushes the non-global TLB: Intel SDM Vol 3A section 4.10.
- Firmware identity-maps RAM: confirmed in practice — the switch worked and the
  app kept running, which is only possible if a static's address doubles as its
  physical address.

Per `specs/000-rules.md`, every value here cites a source. No guessed bits.

## Edition 2024 gotchas (again)

- `unsafe_op_in_unsafe_fn`: inside a `unsafe fn`, the raw-pointer `.add()`,
  `.write_volatile()` and `.read_volatile()` still need their own `unsafe { }`
  block. Fixed with a safe `set_entry` wrapper that owns the one `unsafe`
  block, which keeps `init`'s body clean.
- `clippy::missing_safety_doc`: a `pub unsafe fn` needs a `# Safety` section in
  its doc comment (the caller's contract). This is separate from the in-body
  `// SAFETY:` comments.
- `dead_code` on the `Table([u64; 512])` newtype field: the field is storage
  reached only through raw pointers, which the lint cannot see. Silenced with
  `#[allow(dead_code)]` and a comment saying why.

## Verification

`./scripts/test-boot.sh` (headless QEMU q35 + OVMF) now asserts four new lines.
Serial log:

```
paging: firmware CR4=0x668 CR3=0x3f401000
paging: CR3 switched; reading BAR0[0]
paging: BAR0[0] = 0x0
paging: CR3 restored
```

- CR4 = 0x668 and CR3 = 0x3f401000 are the firmware's paging state, read for
  the record.
- The BAR0 read returned 0x0. The QEMU/Bochs VGA at `00:01.0` (vendor 1234,
  device 1111) has a 16 MiB framebuffer BAR at physical 0x80000000; offset 0 is
  the first pixel, which is 0 (black). The point is the read went through the
  cache-disabled mapping without faulting.
- QEMU exit code 0: clean shutdown, so the CR3 restore worked.

The test passed on the first run once the code was warning-free.

## What is next

- **Real hardware:** map the RTX 2070's BAR0 (at `01:00.0`) through this path
  and read its registers. That is the door to GSP (phase 4): the GSP mailbox
  and falcon registers live in BAR0. This needs Oli at the machine.
- Generalise `init` from "one BAR page" to "map a whole BAR, and later the
  64-bit VRAM BAR" when phase 4 needs more than one page.