# Hold: 120 s cap, every ConIn handle polled (2026-12-29)

## The report

The operator ran the 15-second hold build on the target: the screen showed
"press any key to shut down early", keys were pressed, and the machine still
waited the whole 15 seconds. The early-exit path did not fire.

## What changed

`crates/boot/src/main.rs`:

- `HOLD` raised from 15 s to 120 s at the operator's request ("make it 2
  minutes to be sure"). `HOLD_MESSAGE` follows.
- The hold now opens **every** ConIn handle and polls all of them each
  round, instead of opening only the last handle from the list. A board can
  expose more than one ConIn handle (a legacy shim and the real console),
  and a handle that is not the real keyboard never reports keys. The old
  code polled exactly one.
- The handle count is printed at hold start
  (`hold: N keyboard input handle(s)`), and a `hold: timeout reached,
  shutting down` line marks the cap path, so the next hardware run can tell
  an empty handle list from a dead handle.

`scripts/test-boot.sh`: the QEMU timeout grew from 120 s to 300 s, because a
2-minute hold otherwise kills the test.

## What the QEMU run shows

The headless run prints `hold: 2 keyboard input handle(s)` and times out on
the cap. Two handles exist even in QEMU, which is direct evidence that the
single-handle pick was a coin toss. Whether the target's keyboard sits on
the second handle is not proven until the next hardware run prints the count
and the outcome.

## If keys still fail next run

If the next run shows a non-zero handle count and still waits out the cap,
then this board's firmware never delivers key events to a boot-services app
at all, and the early exit is dead on this hardware. The 120 s cap then is
the only mechanism, which is acceptable: reading the screen takes far less
than two minutes.

Addendum (2026-12-30): the next run did not wait out the cap. It froze in
the poll: the firmware blocks in ReadInput on one of the five handles. The
hold now waits on WaitForKey events instead; see
`2026-12-30-hold-freeze-readinput.md`.

## Sources

- Operator's report and request: 2026-12-29.
- `uefi::proto::console::text::Input`, `read_key`: uefi 0.42
  `src/proto/console/text/input.rs`.