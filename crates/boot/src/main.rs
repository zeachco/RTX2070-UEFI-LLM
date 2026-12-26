#![no_std]
#![no_main]

//! The UEFI boot application. Spec: `specs/010-boot.md`.
//!
//! Increment 1: print a banner over the serial port (UEFI text console as
//! fallback), then shut the machine down so QEMU exits cleanly.

use uefi::prelude::*;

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
    match platform::serial::open() {
        Some(mut port) => port.write_str(BANNER),
        None => uefi::println!("{BANNER}"),
    }

    // Clean shutdown so QEMU exits (source: uefi 0.42 `src/runtime/mod.rs`,
    // doc example of `reset`).
    runtime::reset(runtime::ResetType::SHUTDOWN, Status::SUCCESS, None);

    Status::SUCCESS
}