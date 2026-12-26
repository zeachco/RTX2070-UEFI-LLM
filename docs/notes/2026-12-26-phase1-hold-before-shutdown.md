# 2026-12-26 — Hold the banner before shutdown

Task: keep the phase 1 banner readable for a few seconds before the app
shuts down, so the same binary is easy to watch on the real PC over the
serial cable.

## What changed

- `crates/boot/src/main.rs`: after the banner, write "shutting down in 5 s"
  to the same output (serial, or the text console when serial is missing),
  then `uefi::boot::stall(5 s)`, then shut down as before.
- The shutdown stays: the QEMU test still exits by itself and checks the
  banner. The hold only adds about 5 s to the test run.

## What was learned

- `uefi::boot::stall` takes a `core::time::Duration` (source: uefi 0.42
  `src/boot.rs`), so no busy loop is needed for the wait.
- `boot::stall` calls the boot service `Stall()` directly; once increment 4
  exits boot services, the wait has to move to a timer or a spin on the TSC.

## Test

- `scripts/test-boot.sh`: PASS (banner, hold message, clean exit, ~6.7 s).
