#![no_std]
#![no_main]

//! The UEFI boot application. Spec: `specs/010-boot.md`.
//!
//! Increment 1: print a banner over the serial port (UEFI text console as
//! fallback), then shut the machine down so QEMU exits cleanly.

use core::time::Duration;
use uefi::prelude::*;

/// How long to hold the machine on after the banner, so a reader on the
/// serial cable can see the output before shutdown.
const HOLD: Duration = Duration::from_secs(5);

/// The same hold, for the log line. Keep it in step with `HOLD`.
const HOLD_MESSAGE: &str = "shutting down in 5 s\n";

const BANNER: &str = concat!(
    "metal-RTX2070-runner phase 1: hello over serial\n",
    "app version: ",
    env!("CARGO_PKG_VERSION"),
    "\n",
);

#[entry]
fn main() -> Status {
    // Sets up the global allocator (UEFI pool), the console logger, and the
    // panic handler (source: uefi 0.42 `src/helpers/mod.rs`, `init`).
    let _ = uefi::helpers::init();

    // Serial first, UEFI text console (framebuffer) as fallback
    // (specs/000-rules.md, key decisions).
    let mut port = platform::serial::open();
    let mut say = |s: &str| match port.as_mut() {
        Some(port) => port.write_str(s),
        None => uefi::print!("{s}"),
    };

    say(BANNER);

    // Hold the output readable before shutdown (source: uefi 0.42
    // `src/boot.rs`, `stall`).
    say(HOLD_MESSAGE);
    boot::stall(HOLD);

    // Clean shutdown so QEMU exits (source: uefi 0.42 `src/runtime/mod.rs`,
    // doc example of `reset`).
    runtime::reset(runtime::ResetType::SHUTDOWN, Status::SUCCESS, None);

    Status::SUCCESS
}