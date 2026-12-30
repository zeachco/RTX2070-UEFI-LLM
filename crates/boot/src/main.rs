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
//!
//! Increment 7: map the whole BAR window (not one page) and read the GSP
//! register offset inside it (specs/020-pcie.md).
//!
//! Increment 10: load the pinned GSP firmware file from the boot volume into
//! RAM and keep the buffer across the boot-services exit
//! (specs/040-gsp-boot.md).

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use uefi::prelude::*;

/// How long to hold the machine on after the banner, so a reader on the
/// serial cable can see the output before shutdown. Raised from 5 s to 15 s
/// on 2026-12-29, then to 120 s the same day at the operator's request: the
/// machine has never frozen on this hold, so the extra reading time is free.
/// A key press ends the hold early; this is the unattended cap.
const HOLD: Duration = Duration::from_secs(120);

/// The same hold, for the log line. Keep it in step with `HOLD`.
const HOLD_MESSAGE: &str = "hold: up to 120 s; press any key to shut down early\n";

const BANNER: &str = concat!(
    "metal-RTX2070-runner phase 1: hello over serial\n",
    "app version: ",
    env!("CARGO_PKG_VERSION"),
    "\n",
);

/// The device BAR chosen by `pci_scan` for the post-exit MMIO test.
///
/// A `static mut` because the PCI scan runs while the allocator is alive
/// (before `exit_boot_services`), but the MMIO test runs after it, when there
/// is no allocator to hold a returned value. The scan writes it once; the test
/// only reads it.
struct MmioTarget {
    valid: bool,
    /// Physical base of the chosen memory BAR.
    base: u64,
    /// Size of the chosen BAR in bytes.
    size: u64,
}

static mut MMIO_TARGET: MmioTarget = MmioTarget { valid: false, base: 0, size: 0 };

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
    // Increment 6: pick the MMIO test target — an NVIDIA GPU's first memory
    // BAR if present, else the first memory BAR of any device (QEMU has no
    // GPU, so its first memory BAR stands in).
    let mut gpu_bar: Option<(u8, u8, u8, u64, u64)> = None;
    let mut any_bar: Option<(u8, u8, u8, u64, u64)> = None;
    // Increment 11: the VRAM BAR candidate — the NVIDIA card's first 64-bit
    // prefetchable memory BAR.
    let mut vbar: Option<(u8, u8, u8, u64, u64)> = None;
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
            // Increment 6: remember memory BARs as MMIO test candidates.
            if !bar.is_io {
                let cand = (d.bus, d.dev, d.func, bar.base, bar.size);
                if d.vendor == platform::pci::VENDOR_NVIDIA && gpu_bar.is_none() {
                    gpu_bar = Some(cand);
                }
                if any_bar.is_none() {
                    any_bar = Some(cand);
                }
                // Increment 11: the VRAM BAR is the NVIDIA card's 64-bit
                // prefetchable memory BAR.
                if d.vendor == platform::pci::VENDOR_NVIDIA
                    && bar.is_64bit
                    && bar.prefetchable
                    && vbar.is_none()
                {
                    vbar = Some(cand);
                }
            }
        }
    }

    // Increment 6: choose and record the MMIO test target. Printed before the
    // GPU summary (which stays the last line) so the discovery is durable.
    match gpu_bar.or(any_bar) {
        Some((bus, dev, func, base, size)) => {
            say(&alloc::format!(
                "paging: test target = {:02x}:{:02x}.{} bar base=0x{:x} size=0x{:x}\n",
                bus, dev, func, base, size
            ));
            let t = core::ptr::addr_of_mut!(MMIO_TARGET);
            // SAFETY: MMIO_TARGET is written once here, before the
            // boot-services exit; the post-exit test only reads it.
            unsafe {
                (*t).valid = true;
                (*t).base = base;
                (*t).size = size;
            }
        }
        None => say("paging: no memory BAR found; MMIO test will skip\n"),
    }

    // Increment 11: record the VRAM BAR for window 1. Printed before the GPU
    // summary (which stays the last line).
    if let Some((bus, dev, func, base, size)) = vbar {
            say(&alloc::format!(
                "vram: NVIDIA prefetchable 64-bit BAR at {:02x}:{:02x}.{} base=0x{:x} size=0x{:x}\n",
                bus, dev, func, base, size
            ));
            let t = core::ptr::addr_of_mut!(VBAR_TARGET);
            // SAFETY: VBAR_TARGET is written once here, before the exit; the
            // post-exit code only reads it.
            unsafe {
                (*t).valid = true;
                (*t).base = base;
                (*t).size = size;
            }
    }

    // One-line GPU summary, printed last. The full device list can overflow
    // the firmware console's rows, so this single line is the durable answer
    // to "was an NVIDIA card seen?".
    match devices.iter().find(|d| d.vendor == platform::pci::VENDOR_NVIDIA) {
        Some(gpu) => say(&alloc::format!(
            "gpu: NVIDIA card found at {:02x}:{:02x}.{} (id {:04x}:{:04x})\n",
            gpu.bus, gpu.dev, gpu.func, gpu.vendor, gpu.device
        )),
        None => say("gpu: no NVIDIA card found on the PCI bus\n"),
    }
}

/// The pinned GSP firmware file name (specs/040-gsp-boot.md, "Firmware
/// pin"). Read from the boot volume at runtime; never vendored, because the
/// linux-firmware WHENCE entry carries no licence line.
const FIRMWARE_NAME: &str = "gsp-570.144.bin";

/// The pinned GSP bootloader file name (specs/040-gsp-boot.md). Same
/// runtime-read policy as the firmware: never vendored into the repo.
const BOOTLOADER_NAME: &str = "bootloader-570.144.bin";

/// Where the loaded firmware buffer lives across the boot-services exit.
/// A `static mut` for the same reason as `MMIO_TARGET`: the load runs while
/// the allocator is alive, the verification runs after the exit.
struct FwBuf {
    valid: bool,
    /// Address of the leaked buffer. The firmware identity-maps RAM, so this
    /// address stays valid and reachable after the exit.
    ptr: u64,
    /// Length of the buffer in bytes.
    len: u64,
    /// FNV-1a 64-bit checksum of the buffer at load time.
    checksum: u64,
}

static mut FW_BUF: FwBuf = FwBuf { valid: false, ptr: 0, len: 0, checksum: 0 };

/// The bootloader buffer, same carry-across-the-exit pattern as `FW_BUF`.
static mut FW_BUF2: FwBuf = FwBuf { valid: false, ptr: 0, len: 0, checksum: 0 };

/// Physical addresses of the sysmem copies the WPR metadata block points
/// at. Allocated before the boot-services exit; the post-exit code reads
/// the images through the identity map at these addresses.
#[derive(Clone, Copy)]
struct SysmemImgs {
    ok: bool,
    elf_pa: u64,
    elf_len: u64,
    bl_pa: u64,
    bl_len: u64,
    meta_pa: u64,
}

static mut SYSMEM: SysmemImgs = SysmemImgs { ok: false, elf_pa: 0, elf_len: 0, bl_pa: 0, bl_len: 0, meta_pa: 0 };

/// The GPU's VRAM BAR (the 64-bit prefetchable memory BAR) chosen for window 1
/// by increment 11. Same carry-across-the-exit pattern as `MMIO_TARGET`.
struct VbarTarget {
    valid: bool,
    /// Physical base of the VRAM BAR.
    base: u64,
    /// Size of the VRAM BAR in bytes.
    size: u64,
}

static mut VBAR_TARGET: VbarTarget = VbarTarget { valid: false, base: 0, size: 0 };

/// FNV-1a 64-bit checksum. Allocation-free and panic-free so the post-exit
/// code can recompute it over the raw buffer.
fn fnv1a64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Phase 4 prep (specs/040-gsp-boot.md): read the pinned GSP firmware file
/// from the boot volume (the USB stick in production, the FAT image in QEMU)
/// into a buffer that survives the boot-services exit, and print its size and
/// checksum. A missing or unreadable file is reported and skipped: nothing
/// else in this increment depends on it.
fn load_image(name_str: &str, slot: *mut FwBuf, say: &mut dyn FnMut(&str)) {
    use uefi::proto::media::file::{File as _, FileAttribute, FileMode};

    let handles = match boot::find_handles::<uefi::proto::media::fs::SimpleFileSystem>() {
        Ok(h) => h,
        Err(e) => {
            say(&alloc::format!("fw: no simple file system handle ({e:?})\n"));
            return;
        }
    };
    let name = match uefi::CString16::try_from(name_str) {
        Ok(n) => n,
        Err(_) => {
            say("fw: firmware name not encodable as UCS-2\n");
            return;
        }
    };

    let mut data: Option<Vec<u8>> = None;
    for handle in handles {
        let Ok(mut proto) =
            boot::open_protocol_exclusive::<uefi::proto::media::fs::SimpleFileSystem>(handle)
        else {
            continue;
        };
        let Ok(mut volume) = proto.open_volume() else {
            continue;
        };
        let Ok(file) = volume.open(&name, FileMode::Read, FileAttribute::empty()) else {
            continue;
        };
        let Some(mut reader) = file.into_regular_file() else {
            continue;
        };
        let mut out: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&chunk[..n]),
                Err(_) => break,
            }
        }
        data = Some(out);
        break;
    }

    match data {
        Some(mut buf) => {
            let len = buf.len();
            let checksum = fnv1a64(&buf);
            // Leak the buffer: the pool allocator is gone after the exit, but
            // the memory it hands out stays valid and identity-mapped.
            let ptr = buf.as_mut_ptr() as u64;
            core::mem::forget(buf);
            let t = slot;
            // SAFETY: the slot is written once here, before the exit; the
            // post-exit code only reads it.
            unsafe {
                (*t).valid = true;
                (*t).ptr = ptr;
                (*t).len = len as u64;
                (*t).checksum = checksum;
            }
            say(&alloc::format!(
                "fw: {name_str} loaded: {len} bytes, checksum {checksum:#018x}\n"
            ));
        }
        None => say(&alloc::format!(
            "fw: {name_str} not found on any volume; skipping\n"
        )),
    }
}

/// Allocate `count` pages of loader data and return their address, or 0 with
/// a line on the console when the allocation fails.
fn alloc_pages_label(say: &mut dyn FnMut(&str), label: &str, count: usize) -> u64 {
    match uefi::boot::allocate_pages(
        uefi::boot::AllocateType::AnyPages,
        uefi::boot::MemoryType::LOADER_DATA,
        count,
    ) {
        Ok(p) => p.as_ptr() as u64,
        Err(e) => {
            say(&alloc::format!("sysmem: {label} allocation failed ({e:?})\n"));
            0
        }
    }
}

/// Phase 4 increment 2 (specs/040-gsp-boot.md): allocate page-aligned
/// sysmem buffers for the two images and the metadata block, and copy the
/// images in, before the boot-services exit. The metadata block the
/// Booter Load step will read lives at `SYSMEM.meta_pa`; the images live
/// at `SYSMEM.elf_pa` / `SYSMEM.bl_pa`. On this platform the virtual
/// address of UEFI-allocated memory equals its physical address (the
/// post-exit identity map covers RAM; the increment 10 checksum run on
/// real hardware confirmed allocated memory stays reachable at the same
/// address after the exit).
fn alloc_sysmem(say: &mut dyn FnMut(&str)) {
    let t = core::ptr::addr_of!(FW_BUF);
    let (fw_valid, fw_ptr, fw_len) = unsafe { ((*t).valid, (*t).ptr, (*t).len) };
    let t2 = core::ptr::addr_of!(FW_BUF2);
    let (bl_valid, bl_ptr, bl_len) = unsafe { ((*t2).valid, (*t2).ptr, (*t2).len) };
    if !fw_valid || !bl_valid {
        say("sysmem: firmware or bootloader missing; no copies made\n");
        return;
    }
    let one = alloc_pages_label(say, "meta", 1);
    if one == 0 {
        return;
    }
    let elf_pages = fw_len.div_ceil(4096) as usize;
    let elf = alloc_pages_label(say, "elf copy", elf_pages);
    if elf == 0 {
        return;
    }
    let bl_pages = bl_len.div_ceil(4096) as usize;
    let bl = alloc_pages_label(say, "bootloader copy", bl_pages);
    if bl == 0 {
        return;
    }
    // SAFETY: fw_ptr/fw_len and bl_ptr/bl_len describe leaked buffers
    // written once before the exit; the destinations are fresh UEFI
    // allocations of at least the same size.
    unsafe {
        core::ptr::copy_nonoverlapping(fw_ptr as *const u8, elf as *mut u8, fw_len as usize);
        core::ptr::copy_nonoverlapping(bl_ptr as *const u8, bl as *mut u8, bl_len as usize);
    }
    let t3 = core::ptr::addr_of_mut!(SYSMEM);
    // SAFETY: SYSMEM is written once here, before the exit; the
    // post-exit code only reads it.
    unsafe {
        (*t3).ok = true;
        (*t3).elf_pa = elf;
        (*t3).elf_len = fw_len;
        (*t3).bl_pa = bl;
        (*t3).bl_len = bl_len;
        (*t3).meta_pa = one;
    }
    say(&alloc::format!(
        "sysmem: meta at {one:#x}, elf at {elf:#x} ({fw_len} bytes), bootloader at {bl:#x} ({bl_len} bytes)\n"
    ));
}

/// Hold the screen up while a reader can read it. A key press ends the hold
/// early; without a key the hold ends on its own after `HOLD`, so an
/// unattended machine still powers off.
///
/// The wait is event-based, not a poll of `read_key`. The 2026-12-30
/// real-hardware run froze in the poll: the board exposes five ConIn handles
/// and its firmware blocks forever in ReadInput on one of them instead of
/// returning NOT_READY, so a poll never came back (note
/// `docs/notes/2026-12-30-hold-freeze-readinput.md`). Every ConIn handle
/// also carries a WaitForKey event; waiting on those events beside a one-shot
/// timer event bounds every round, so the cap can never hang and a key still
/// ends the hold early. The key's value is not needed: any signal ends it.
fn hold_for_key_or_timeout(say: &mut dyn FnMut(&str)) {
    let step = core::time::Duration::from_millis(100);
    let mut elapsed = core::time::Duration::ZERO;
    let handles = boot::find_handles::<uefi::proto::console::text::Input>()
        .ok()
        .unwrap_or_default();
    say(&alloc::format!("hold: {} keyboard input handle(s)\n", handles.len()));

    // Open every ConIn handle and take its WaitForKey event. The opened
    // protocol stays open beside the event: the event belongs to the firmware
    // driver behind that handle.
    let mut inputs = Vec::new();
    let mut key_events: Vec<uefi::Event> = Vec::new();
    for handle in handles {
        let Ok(input) =
            boot::open_protocol_exclusive::<uefi::proto::console::text::Input>(handle)
        else {
            continue;
        };
        if let Ok(event) = input.wait_for_key_event() {
            inputs.push(input);
            key_events.push(event);
        }
    }
    say(&alloc::format!("hold: {} handle(s) gave a key event\n", key_events.len()));
    if key_events.is_empty() {
        say("hold: no key event; waiting out the hold\n");
        boot::stall(HOLD);
        return;
    }

    // A timer event bounds every wait: a firmware whose key events never fire
    // would otherwise hold the machine forever and the cap would die.
    // SAFETY: no notify callback is registered, so nothing can run after the
    // boot-services exit; the event object itself is inert memory by then.
    let Ok(timer) = (unsafe {
        boot::create_event(boot::EventType::TIMER, boot::Tpl::CALLBACK, None, None)
    }) else {
        say("hold: timer event refused; waiting out the hold\n");
        boot::stall(HOLD);
        return;
    };

    // The wait list is fixed for the whole hold: key events first, the timer
    // last. Built once by moving the events in, because `Event` is not
    // `Clone`; the timer sits at index `nkeys` for the cancel below.
    let nkeys = key_events.len();
    let mut wait_events: Vec<uefi::Event> = Vec::with_capacity(nkeys + 1);
    wait_events.append(&mut key_events);
    wait_events.push(timer);

    let mut key_seen = false;
    while elapsed < HOLD {
        // SAFETY: the timer was created above and is still open.
        if boot::set_timer(&wait_events[nkeys], boot::TimerTrigger::Relative(step)).is_err() {
            break;
        }
        // A key event index ends the hold; the timer index means the round
        // passed without a key.
        match boot::wait_for_event(&wait_events) {
            Ok(index) if index < nkeys => {
                key_seen = true;
                break;
            }
            // The timer fired, or the firmware refused the wait: one logical
            // round passed without a key.
            Ok(_) | Err(_) => elapsed += step,
        }
    }
    // SAFETY: element `nkeys` is the timer this function created; cancelling a
    // timer that never fired is valid, and the hold ends either way.
    let _ = boot::set_timer(&wait_events[nkeys], boot::TimerTrigger::Cancel);

    if key_seen {
        say("hold: key seen, shutting down now\n");
    } else {
        say("hold: timeout reached, shutting down\n");
    }
}

/// Print a decimal number on the raw UART without allocating (the global
/// allocator is gone after the boot-services exit).
fn write_dec(mut n: u64) {
    if n == 0 {
        platform::baremetal::write_com1(b"0");
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    platform::baremetal::write_com1(&buf[i..]);
}

/// Print a hexadecimal number (with `0x` prefix) on the raw UART, no alloc.
fn write_hex(mut n: u64) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    platform::baremetal::write_com1(b"0x");
    if n == 0 {
        platform::baremetal::write_com1(b"0");
        return;
    }
    let mut buf = [0u8; 16];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = HEX[(n & 0xF) as usize];
        n >>= 4;
    }
    platform::baremetal::write_com1(&buf[i..]);
}

#[entry]
fn main() -> Status {
    // Sets up the global allocator (UEFI pool), the console logger, and the
    // panic handler (source: uefi 0.42 `src/helpers/mod.rs`, `init`).
    let _ = uefi::helpers::init();

    // Serial first, UEFI text console (framebuffer) as fallback
    // (specs/000-rules.md, key decisions).
    let mut port = platform::serial::open();

    // All firmware-dependent work happens inside this block. When the block
    // ends the `say` closure (which borrows `port` mutably) is dropped,
    // releasing the borrow so `port` can be closed before the exit below.
    {
        let mut say = |s: &str| match port.as_mut() {
            Some(port) => port.write_str(s),
            None => uefi::print!("{s}"),
        };

        say(BANNER);

        // Increment 2: prove the allocator under heavy use.
        allocator_smoke_test(&mut say);

        // Phase 2: find the GPU on the PCI bus and size its BARs.
        pci_scan(&mut say);

        // Phase 4 prep: load the pinned GSP firmware file from the boot
        // volume into a buffer that survives the exit below.
        load_image(FIRMWARE_NAME, core::ptr::addr_of_mut!(FW_BUF), &mut say);
        load_image(BOOTLOADER_NAME, core::ptr::addr_of_mut!(FW_BUF2), &mut say);
        alloc_sysmem(&mut say);

        // Hold the output readable before the hand-over (source: uefi 0.42
        // `src/boot.rs`, `stall`).
        say(HOLD_MESSAGE);
        hold_for_key_or_timeout(&mut say);
    }

    // Phase 1 increment 4 (specs/010-boot.md): leave the firmware behind.
    // Close the serial protocol first so no boot-services reference remains
    // (the exit_boot_services safety contract). Closing before the exit is
    // the clean path; the crate also makes a late drop a no-op.
    drop(port);

    // Exit boot services. The crate retrieves the memory map, passes the
    // current key (retrying once on failure), and disables the logger and
    // allocator via `helpers::exit` (source: uefi 0.42 `src/boot.rs`,
    // `exit_boot_services`). If it fails, the crate resets the machine itself.
    let _memory_map = unsafe { boot::exit_boot_services(None) };

    // Mask interrupts at once. Firmware interrupt handlers may no longer be
    // present after the exit, so a stray timer tick must not vector into them.
    // Interrupts stay masked until later code builds its own IDT.
    platform::baremetal::cli();

    // From here there is no firmware, no allocator, no console protocol — only
    // hardware and runtime services. Prove the app runs its own code by
    // writing straight to the UART (source: specs/010-boot.md acceptance 4).
    platform::baremetal::write_com1(b"phase 1: exited boot services, running on own code\n");

    // Increment 4 (specs/010-boot.md): arm the app's own IDT, PIC, and PIT.
    // Interrupts stay masked until the `sti` below, so nothing can vector
    // into the firmware's dead handlers while the IDT is being installed.
    platform::interrupts::init();
    platform::baremetal::write_com1(b"interrupts: IDT+PIC armed, PIT at ~100 Hz\n");
    platform::baremetal::sti();

    // Wait — bounded, so a machine without a ticking timer still reaches
    // shutdown — for five ticks, then report the count on the raw UART.
    // This is the acceptance-6 proof that timer ticks arrive.
    const TICK_TARGET: usize = 5;
    const WAIT_LIMIT: u64 = 1_000_000_000;
    let mut spins: u64 = 0;
    while platform::interrupts::ticks() < TICK_TARGET && spins < WAIT_LIMIT {
        spins += 1;
        core::hint::spin_loop();
    }
    let got = platform::interrupts::ticks();
    platform::baremetal::write_com1(b"interrupts: timer ticks: ");
    write_dec(got as u64);
    platform::baremetal::write_com1(b"\n");

    // Phase 1 increment 6 (specs/020-pcie.md): the MMIO target comes from the
    // PCI scan above (stored in MMIO_TARGET), not a hardcoded address. On
    // QEMU that is the first memory BAR (the 1234:1111 framebuffer); on the
    // real PC it is the RTX 2070's BAR0, the door to the GSP registers.
    //
    // Read the target out of the static. The allocator is gone after the
    // exit, so the scan stored it here; raw-pointer field reads are the
    // edition-2024 way to touch a `static mut` (no references allowed).
    let (tgt_valid, tgt_base, tgt_size) = {
        let t = core::ptr::addr_of!(MMIO_TARGET);
        // SAFETY: MMIO_TARGET was written once by pci_scan before the exit and
        // is not written again; reading its fields is safe.
        unsafe { ((*t).valid, (*t).base, (*t).size) }
    };
    let (vbar_valid, vbar_base, vbar_size) = {
        let t = core::ptr::addr_of!(VBAR_TARGET);
        // SAFETY: VBAR_TARGET was written once by pci_scan before the exit and
        // is not written again; reading its fields is safe.
        unsafe { ((*t).valid, (*t).base, (*t).size) }
    };

    let old_cr3 = platform::paging::read_cr3();
    platform::baremetal::write_com1(b"paging: firmware CR4=");
    write_hex(platform::paging::read_cr4());
    platform::baremetal::write_com1(b" CR3=");
    write_hex(old_cr3);
    platform::baremetal::write_com1(b"\n");

    if tgt_valid && !platform::paging::can_map(tgt_base) {
        // Increment 8: the MMIO window uses 2 MiB large pages, which need a
        // 2 MiB-aligned BAR base. GPU BARs are aligned to their size, so this
        // only fires on a device whose BAR layout breaks that rule.
        platform::baremetal::write_com1(b"paging: BAR base not 2 MiB aligned; MMIO test skips\n");
    } else if tgt_valid {
        platform::baremetal::write_com1(b"paging: mapping BAR at ");
        write_hex(tgt_base);
        platform::baremetal::write_com1(b" size=");
        write_hex(tgt_size);
        platform::baremetal::write_com1(b"\n");

        // SAFETY: init identity-maps RAM so this code stays reachable, maps
        // the whole BAR window at MMIO_VA, and switches CR3. old_cr3 is saved
        // above for the restore below.
        unsafe {
            platform::paging::init(tgt_base, tgt_size);
        }
        platform::baremetal::write_com1(b"paging: CR3 switched; reading BAR0[0]\n");
        let bar_val = unsafe { platform::paging::read_mmio32(0) };
        platform::baremetal::write_com1(b"paging: BAR0[0] = ");
        write_hex(bar_val as u64);
        platform::baremetal::write_com1(b"\n");

        // Increment 7: on the target card the GSP block starts at BAR0 offset
        // 0x110000. Read there too when the BAR is large enough: it proves the
        // whole BAR (not just the first page) is mapped.
        if tgt_size > 0x11_0000 {
            platform::baremetal::write_com1(b"paging: BAR0[0x110000] = ");
            let gsp_val = unsafe { platform::paging::read_mmio32(0x11_0000) };
            write_hex(gsp_val as u64);
            platform::baremetal::write_com1(b"\n");
        }

        // Increment 11: window 1 goes to the VRAM BAR when the scan found one
        // (the GPU's 64-bit prefetchable BAR); otherwise it maps the same
        // BAR0 again, the increment 9 behaviour. Reading VRAM offset 0 is
        // read-only, which the project rules allow.
        let vram = vbar_valid && platform::paging::can_map(vbar_base);
        // SAFETY: same contract as the init call above: the firmware
        // identity-maps RAM, and the base/size come from the PCI scan.
        unsafe {
            if vram {
                platform::paging::map_window1(vbar_base, vbar_size);
            } else {
                platform::paging::map_window1(tgt_base, tgt_size);
            }
        }
        if vram {
            platform::baremetal::write_com1(b"paging: window1 mapped to VRAM BAR at ");
            write_hex(vbar_base);
            platform::baremetal::write_com1(b" size=");
            write_hex(vbar_size);
            platform::baremetal::write_com1(b"; reading [0] via w1\n");
            let v = unsafe { platform::paging::read_mmio32_w1(0) };
            platform::baremetal::write_com1(b"vram: BAR[0] via w1 = ");
            write_hex(v as u64);
            platform::baremetal::write_com1(b"\n");
        } else {
            platform::baremetal::write_com1(b"paging: window1 mapped; reading BAR0[0x110000] via w1\n");
            let w1_val = unsafe { platform::paging::read_mmio32_w1(0x11_0000) };
            platform::baremetal::write_com1(b"paging: BAR0[0x110000] via w1 = ");
            write_hex(w1_val as u64);
            platform::baremetal::write_com1(b"\n");
        }

        // Phase 4 increment 1: place the firmware image into VRAM through
        // window 1 and read a prefix back. kgspPopulateWprMeta_TU102 places
        // this RISC-V ELF at gspFwOffset inside the WPR2 carve; offset 0 is
        // the first step that proves the write path to real VRAM. VRAM writes
        // are allowed by the rules (they forbid VBIOS, EEPROM and UEFI
        // variables, not VRAM). The readback prefix is capped so the
        // unattended machine does not spend tens of seconds on MMIO reads.
        let w1_size = if vram { vbar_size } else { tgt_size };
        let t = core::ptr::addr_of!(FW_BUF);
        // SAFETY: FW_BUF was written once before the exit and never again.
        let (fw_valid, fw_ptr, fw_len) = unsafe { ((*t).valid, (*t).ptr, (*t).len) };
        if fw_valid && fw_len > 0 && fw_len <= w1_size {
            platform::baremetal::write_com1(b"vram: copying ");
            write_dec(fw_len);
            platform::baremetal::write_com1(b" bytes to w1 offset 0\n");
            let nwords = (fw_len / 4) as usize;
            // SAFETY: the buffer was leaked before the exit and never freed;
            // ptr and len describe exactly what it covers.
            let src = unsafe { core::slice::from_raw_parts(fw_ptr as *const u32, nwords) };
            for (i, w) in src.iter().enumerate() {
                unsafe { platform::paging::write_mmio32_w1(i as u64 * 4, *w) };
            }
            let tail = fw_len % 4;
            if tail > 0 {
                // SAFETY: same buffer; the tail bytes sit at its end.
                for k in 0..tail {
                    let addr = fw_ptr.wrapping_add(nwords as u64 * 4 + k);
                    let byte = unsafe { *(addr as *const u8) };
                    unsafe { platform::paging::write_mmio8_w1(nwords as u64 * 4 + k, byte) };
                }
            }
            let verify = core::cmp::min(fw_len, 1 << 20);
            let vn = (verify / 4) as usize;
            let mut mismatch = false;
            for (i, w) in src.iter().enumerate().take(vn) {
                let r = unsafe { platform::paging::read_mmio32_w1(i as u64 * 4) };
                if r != *w {
                    mismatch = true;
                }
            }
            platform::baremetal::write_com1(b"vram: readback of first ");
            write_dec(verify);
            platform::baremetal::write_com1(b" bytes: ");
            if mismatch {
                platform::baremetal::write_com1(b"mismatch\n");
            } else {
                platform::baremetal::write_com1(b"match\n");
            }
        }

        // Phase 4 increment 2: the WPR2 carve and the metadata block. The FB
        // size register, the display fuse and the VGA workspace register are
        // read through window 0 (BAR0); the arithmetic lives in the gpu crate
        // so it is unit-tested on the host (crates/gpu/src/wpr.rs). The
        // metadata block is written to the sysmem page allocated before the
        // exit; the Booter Load step (a later increment) reads it from there.
        // QEMU's dummy BAR reads zero, so on QEMU the carve is skipped.
        {
            let fb_reg = unsafe { platform::paging::read_mmio32(0x100CE0) };
            let fuse = unsafe { platform::paging::read_mmio32(0x21C04) };
            let ws = unsafe { platform::paging::read_mmio32(0x625F04) };
            let fb_size = gpu::wpr::fb_size_from_reg(fb_reg);
            platform::baremetal::write_com1(b"carve: FB size register ");
            write_hex(fb_reg as u64);
            platform::baremetal::write_com1(b" -> ");
            write_dec(fb_size);
            platform::baremetal::write_com1(b"\n");
            if fb_size == 0 || fb_size >= 64 << 30 {
                platform::baremetal::write_com1(
                    b"carve: no usable FB size; skipping\n",
                );
            } else {
                // VGA workspace base, nova-core FbRanges::new branch logic:
                // base = end of FB minus 1 MiB; with the display fuse set and
                // the workspace register valid, the workspace is end-of-FB
                // minus 128 KiB when the register address is below base,
                // else the register address itself.
                let vga = gpu::wpr::vga_workspace_base(fb_size, fuse, ws);
                let t = core::ptr::addr_of!(FW_BUF);
                let (fw_valid, fw_len) = unsafe { ((*t).valid, (*t).len) };
                let t2 = core::ptr::addr_of!(FW_BUF2);
                let (bl_valid, bl_len) = unsafe { ((*t2).valid, (*t2).len) };
                let c = gpu::wpr::compute_carve(fb_size, vga, fw_len, bl_len);
                let line = |label: &[u8], v: u64| {
                    platform::baremetal::write_com1(label);
                    write_hex(v);
                    platform::baremetal::write_com1(b" ");
                };
                platform::baremetal::write_com1(b"carve: vga=");
                line(b"", c.vga_workspace_offset);
                line(b"frts=", c.frts_offset);
                line(b"boot=", c.boot_bin_offset);
                line(b"fw=", c.gsp_fw_offset);
                line(b"heap=", c.gsp_fw_heap_offset);
                line(b"heapsize=", c.gsp_fw_heap_size);
                line(b"wpr2=", c.gsp_fw_wpr_start);
                line(b"nonwpr=", c.non_wpr_heap_offset);
                line(b"wprend=", c.gsp_fw_wpr_end);
                platform::baremetal::write_com1(b"\n");
                if fw_valid && bl_valid {
                    let t3 = core::ptr::addr_of!(SYSMEM);
                    let sm = unsafe { *t3 };
                    if sm.ok {
                        let meta = gpu::wpr::build_meta(
                            &c,
                            gpu::wpr::MetaImages {
                                elf_pa: sm.elf_pa,
                                elf_len: fw_len,
                                bootloader_pa: sm.bl_pa,
                                bootloader_len: bl_len,
                            },
                        );
                        // SAFETY: meta_pa is a fresh UEFI allocation of one
                        // page, identity-mapped after the exit; the block is
                        // 256 bytes, far below the page size.
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                meta.as_ptr(),
                                sm.meta_pa as *mut u8,
                                meta.len(),
                            );
                        }
                        // SAFETY: the same page; the magic sits at offset 0.
                        let back = unsafe { (sm.meta_pa as *const u64).read_unaligned() };
                        platform::baremetal::write_com1(b"meta: 256 bytes at ");
                        write_hex(sm.meta_pa);
                        platform::baremetal::write_com1(b"; magic ");
                        if back == gpu::wpr::META_MAGIC {
                            platform::baremetal::write_com1(b"ok\n");
                        } else {
                            platform::baremetal::write_com1(b"BAD\n");
                        }
                    } else {
                        platform::baremetal::write_com1(
                            b"meta: no sysmem page; skipping\n",
                        );
                    }
                } else {
                    platform::baremetal::write_com1(
                        b"meta: firmware or bootloader missing; skipping\n",
                    );
                }
            }
        }

        // Restore the firmware page tables before the runtime shutdown below.
        platform::paging::write_cr3(old_cr3);
        platform::baremetal::write_com1(b"paging: CR3 restored\n");
    } else {
        platform::baremetal::write_com1(b"paging: no memory BAR found; skipping\n");
    }

    // Phase 4 prep (specs/040-gsp-boot.md): prove the firmware buffer loaded
    // before the exit is still intact after it. Recompute the checksum over
    // the raw buffer: allocation-free and panic-free.
    {
        let t = core::ptr::addr_of!(FW_BUF);
        // SAFETY: FW_BUF was written once before the exit and never again.
        let (valid, ptr, len, checksum) =
            unsafe { ((*t).valid, (*t).ptr, (*t).len, (*t).checksum) };
        if valid {
            platform::baremetal::write_com1(b"fw: post-exit buffer at ");
            write_hex(ptr);
            platform::baremetal::write_com1(b" len=");
            write_dec(len);
            platform::baremetal::write_com1(b"\n");
            // SAFETY: the buffer was leaked before the exit and never freed;
            // ptr and len describe exactly what it covers.
            let again = fnv1a64(unsafe { core::slice::from_raw_parts(ptr as *const u8, len as usize) });
            if again == checksum {
                platform::baremetal::write_com1(b"fw: buffer intact across the exit\n");
            } else {
                platform::baremetal::write_com1(b"fw: CHECKSUM MISMATCH\n");
            }
        } else {
            platform::baremetal::write_com1(b"fw: no firmware buffer; skipping\n");
        }
    }

    // Runtime services survive the exit. Shut down so QEMU exits (source: uefi
    // 0.42 `src/runtime/mod.rs`, `reset`). `reset` returns `()`, so if the
    // firmware did not actually reset, halt here instead of falling through.
    runtime::reset(runtime::ResetType::SHUTDOWN, Status::SUCCESS, None);
    loop {
        core::hint::spin_loop();
    }
}