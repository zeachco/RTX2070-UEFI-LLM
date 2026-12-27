#![no_std]
#![no_main]

//! The UEFI boot application. Spec: `specs/010-boot.md`.
//!
//! Increment 1: print a banner over the serial port (UEFI text console as
//! fallback), then shut the machine down so QEMU exits cleanly.
//!
//! Increment 2: run an allocation-heavy smoke test through the global
//! allocator before shutting down.
//!
//! Phase 2: walk the PCI bus, print every device found, and size its BARs
//! (specs/020-pcie.md).

extern crate alloc;

use alloc::vec::Vec;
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

/// Phase 1 increment 2 (specs/010-boot.md): prove the global allocator (the
/// UEFI pool allocator set up by `helpers::init`) survives heavy, realistic
/// use. Allocate many 1 MiB blocks, fill each with a pattern, verify every
/// byte, then free everything. The outcome is logged.
fn allocator_smoke_test(say: &mut dyn FnMut(&str)) {
    const BLOCKS: usize = 32;
    const BLOCK: usize = 1024 * 1024; // 1 MiB

    let mut blocks: Vec<Vec<u8>> = Vec::with_capacity(BLOCKS);
    let mut ok = true;

    for i in 0..BLOCKS {
        let seed = (i as u32).wrapping_mul(2654435761);
        let mut block: Vec<u8> = alloc::vec![0u8; BLOCK];
        for (j, byte) in block.iter_mut().enumerate() {
            *byte = seed.wrapping_add(j as u32) as u8;
        }
        for (j, byte) in block.iter().enumerate() {
            if *byte != seed.wrapping_add(j as u32) as u8 {
                ok = false;
                break;
            }
        }
        blocks.push(block);
    }

    // Dropping the Vec frees every block; the pool allocator reclaims them.
    drop(blocks);

    if ok {
        say("allocator smoke test: 32 x 1 MiB alloc/fill/verify OK\n");
    } else {
        say("allocator smoke test: FAILED\n");
    }
}

/// Phase 2 (specs/020-pcie.md): walk the PCI bus over the CF8/CFC config
/// ports, print every device found (flagging NVIDIA GPUs), and size and
/// print each device's BARs.
fn pci_scan(say: &mut dyn FnMut(&str)) {
    let devices = platform::pci::enumerate();
    say(&alloc::format!("pci: found {} device(s)\n", devices.len()));
    for d in &devices {
        let gpu = if d.vendor == platform::pci::VENDOR_NVIDIA {
            "  <- NVIDIA GPU"
        } else {
            ""
        };
        say(&alloc::format!(
            "pci: {:02x}:{:02x}.{} vendor={:04x} device={:04x}{}\n",
            d.bus, d.dev, d.func, d.vendor, d.device, gpu
        ));
        // Increment 2: size and print each BAR of this device.
        for bar in platform::pci::read_bars(d.bus, d.dev, d.func) {
            let kind = if bar.is_io {
                "io"
            } else if bar.is_64bit {
                "mem64"
            } else {
                "mem32"
            };
            let pref = if bar.prefetchable {
                " prefetchable"
            } else {
                ""
            };
            say(&alloc::format!(
                "    bar{}: {} base=0x{:x} size=0x{:x}{}\n",
                bar.index, kind, bar.base, bar.size, pref
            ));
        }
    }
}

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

    // Increment 2: prove the allocator under heavy use before shutdown.
    allocator_smoke_test(&mut say);

    // Phase 2: find the GPU on the PCI bus and size its BARs.
    pci_scan(&mut say);

    // Hold the output readable before shutdown (source: uefi 0.42
    // `src/boot.rs`, `stall`).
    say(HOLD_MESSAGE);
    boot::stall(HOLD);

    // Clean shutdown so QEMU exits (source: uefi 0.42 `src/runtime/mod.rs`,
    // doc example of `reset`).
    runtime::reset(runtime::ResetType::SHUTDOWN, Status::SUCCESS, None);

    Status::SUCCESS
}