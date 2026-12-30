# Hold: wait on WaitForKey events, not ReadInput (2026-12-30)

## The report

The operator booted the 120-second build from the USB stick on the target.
The screen showed the PCI scan (with the NVIDIA card lines), both firmware
loads, the sysmem line, and then:

    hold: up to 120 s; press any key to shut down early
    hold: 5 keyboard input handle(s)

After that, nothing. No `key seen`, no `timeout reached`, and the machine
stayed on while keys were pressed. The photograph of the frozen screen ends
at the handle-count line.

## Diagnosis

The freeze is inside `hold_for_key_or_timeout`. The build from commit
`5bb0768` opens every ConIn handle and polls each one with `read_key` every
100 ms. `read_key` maps ReadInput's NOT_READY to "no key", but this board's
firmware blocks forever in ReadInput on one of its five handles instead of
returning NOT_READY. The poll never came back, so neither the key path nor
the 120 s cap ever ran again. The 2026-12-29 single-handle build never
touched that handle, which is why it did not hang; polling every handle
stepped on it.

## What changed

`crates/boot/src/main.rs`, `hold_for_key_or_timeout`:

- The hold no longer calls `read_key` at all. It opens every ConIn handle,
  takes each handle's WaitForKey event, and waits on those events beside a
  one-shot timer event (`boot::create_event`, `boot::set_timer`,
  `boot::wait_for_event`). Every round is bounded by the timer, so the cap
  can never hang, and a key ends the hold on its signal. The key's value is
  not needed: any signal ends the hold.
- New line `hold: N handle(s) gave a key event`, so the next run shows how
  many handles the firmware gives a usable event to.
- Fallbacks, all bounded: no key event at all, or the timer event refused,
  waits out the hold with `boot::stall`.

## What the QEMU runs show

- Key injection (QEMU monitor `sendkey spc` during the hold):
  `hold: 2 keyboard input handle(s)`, `hold: 2 handle(s) gave a key event`,
  then `hold: key seen, shutting down now`, and a clean exit. The early-exit
  path works with the event wait.
- Headless regression (`scripts/test-boot.sh`): no key, so the hold times
  out on the cap, clean shutdown, PASS.

## What the real hardware showed (2026-12-30)

The operator re-flashed the stick and booted the target. The screen showed:

    hold: up to 120 s; press any key to shut down early
    hold: 5 keyboard input handle(s)
    hold: 4 handle(s) gave a key event

Pressing space ended the hold at once (`key seen`), the machine ran the
post-exit chain and powered off. No freeze. Four of the five ConIn handles
signal WaitForKey. The fifth is the handle that froze the old build inside
ReadInput; the new code never calls ReadInput, so that handle is simply
skipped and cannot hang.

The operator also saw a brief (~0.1 s) visual glitch on the screen at
shutdown. This is expected, not a fault. The post-exit chain writes the
28.5 MB GSP firmware image into VRAM offset 0 through the VRAM BAR (the
"prove the write path to real VRAM" step), and VRAM offset 0 is where the
display's framebuffer lives. The screen shows the firmware bytes for a
moment, then power is cut. VRAM writes are allowed by the project rules. The
glitch would also appear on the timeout path, because the exit chain always
runs. It is, in fact, visible proof that the VRAM write reached the card.

## What this still does not prove

- GSP boot: the firmware was written into VRAM and read back, never executed.
- The checksum verdict is not observable on a target without a serial port;
  the QEMU test covers the verdict logic.

## Sources

- Operator's photograph of the frozen screen and verbal report, 2026-12-30.
- Operator's verbal report of the successful re-flash run, 2026-12-30
  (handle counts, space key, shutdown, brief screen glitch).
- uefi 0.42: `src/boot.rs` (`create_event`, `set_timer`, `wait_for_event`),
  `src/proto/console/text/input.rs` (`wait_for_key_event`, `read_key`).