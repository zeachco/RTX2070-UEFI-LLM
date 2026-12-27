# 2026-12-27 — Phase 1: exit boot services (bare-metal transition)

Task: specs/010-boot.md increment 3 (exit boot services). The app leaves the
firmware behind and keeps running on its own code.

## What was built

- `platform::baremetal`: post-exit primitives — raw x86 port I/O (`inb`,
  `outb`), `write_com1` (writes bytes straight to the COM1 UART), and `cli`
  (masks interrupts). Nothing here allocates and nothing touches UEFI, so it
  stays valid after the exit.
- The boot app, after the PCI scan and hold: closes the serial protocol,
  calls `exit_boot_services`, masks interrupts, writes a confirmation line
  straight to the UART, then shuts down with a runtime service and halts.
- `scripts/test-boot.sh` asserts the post-exit line appears.

## What was learned

- The uefi crate's `boot::exit_boot_services` is the right wrapper: it fetches
  the memory map, passes the current key (retrying once), calls
  `helpers::exit()` to disable the logger and allocator, and resets the
  machine itself if the exit fails. The memory-map-key dance and the
  "allocator panics after exit" trap are handled for us.
- After the exit there is no firmware: every protocol is invalid, the global
  allocator panics on use, the logger is off. Only runtime services and direct
  hardware remain. So post-exit output must be raw — here a byte slice to the
  UART, no `format!`, no `String`.
- The UART hardware stays configured across the exit. The UEFI Serial IO
  protocol's `set_attributes` (115200 8N1) programmed the chip, and that
  hardware state survives `ExitBootServices`. So `write_com1` only needs the
  THR/THRE handshake, no re-init.
- `ScopedProtocol`'s drop checks `are_boot_services_active()` and returns
  early when boot services are gone, so a late drop never calls
  `close_protocol` into dead firmware. The serial is still closed before the
  exit to honour the safety contract (no boot-services references remain).
- `runtime::reset` returns `()`, not `!` — it can return if the firmware did
  not actually reset. A `spin_loop` halt follows it.
- Exit now comes before interrupt setup (the spec originally had interrupts
  first). Firmware interrupt handlers vanish at the exit, and a second IDT
  and PIC built while UEFI is live would fight it. The clean order is: exit
  first (mask interrupts so a stray timer tick cannot vector into dead
  handlers), then own the interrupt hardware post-exit. Timer ticks become
  increment 4.
- `cli` right after the exit leaves a window of a few instructions before
  interrupts are masked; a timer tick (about 10 ms) cannot land in it. The
  app's own code and stack survive because nothing allocates after the exit,
  so nothing overwrites the running code.

## Result

QEMU test passes: banner + allocator + pci + BARs, then
`phase 1: exited boot services, running on own code` on the raw UART, clean
shutdown (QEMU exit 0). Acceptance 5 is met: after the exit the app uses only
runtime services and direct hardware. The bare-metal transition works.

Next: increment 4 (own IDT + legacy PIC, timer tick over the raw UART), then
page tables and MMIO mapping — the step that finally lets the app reach GPU
registers.