//! PCIe config-space access and bus enumeration. Spec: `specs/020-pcie.md`.
//!
//! Increment 1: config reads and writes over the legacy CF8/CFC ports, a bus
//! walk that collects every present function, and the vendor/device ID at
//! config offset 0x00. BAR sizing and mapping (increment 2) are not here yet.
//!
//! Source for the CF8/CFC sequence and the config-space layout: the PCI
//! Express base specification as used by the Linux kernel
//! (`drivers/pci/access.c`, `drivers/pci/probe.c`); see specs/020-pcie.md.

use alloc::vec::Vec;

/// Legacy x86 PCI config-space address port.
/// Source: PCI spec / Linux `drivers/pci/access.c` (CF8).
const CONFIG_ADDRESS: u16 = 0xCF8;
/// Legacy x86 PCI config-space data port (CFC).
const CONFIG_DATA: u16 = 0xCFC;

/// NVIDIA's PCI vendor ID. Source: PCI-SIG vendor list (0x10DE).
pub const VENDOR_NVIDIA: u16 = 0x10DE;

/// Write `value` (32-bit) to 16-bit x86 port `port`.
/// Source: x86 `out` instruction via inline asm.
#[inline]
fn outl(port: u16, value: u32) {
    unsafe {
        core::arch::asm!(
            "out dx, eax",
            in("dx") port,
            in("eax") value,
            options(nomem, nostack, preserves_flags),
        );
    }
}

/// Read a 32-bit value from 16-bit x86 port `port`.
/// Source: x86 `in` instruction via inline asm.
#[inline]
fn inl(port: u16) -> u32 {
    let value: u32;
    unsafe {
        core::arch::asm!(
            "in eax, dx",
            out("eax") value,
            in("dx") port,
            options(nomem, nostack, preserves_flags),
        );
    }
    value
}

/// The CF8 address word for a bus/device/function/register offset.
///
/// Bit 31 turns config access on. Bits 23:16 bus, 15:11 device, 10:8
/// function, 7:2 the register offset (DWORD-aligned). Bits 1:0 are zero.
/// Source: PCI spec config address format (Linux `drivers/pci/access.c`).
fn config_addr(bus: u8, dev: u8, func: u8, offset: u16) -> u32 {
    0x8000_0000
        | ((bus as u32) << 16)
        | ((dev as u32 & 0x1F) << 11)
        | ((func as u32 & 0x07) << 8)
        | (offset as u32 & !0x3)
}

/// Read one 32-bit config-space register.
///
/// This and `config_write` are the only functions here that touch config
/// space, so every caller is reviewable (specs/020-pcie.md interface).
pub fn config_read(bus: u8, dev: u8, func: u8, offset: u16) -> u32 {
    outl(CONFIG_ADDRESS, config_addr(bus, dev, func, offset));
    inl(CONFIG_DATA)
}

/// Write one 32-bit config-space register.
pub fn config_write(bus: u8, dev: u8, func: u8, offset: u16, value: u32) {
    outl(CONFIG_ADDRESS, config_addr(bus, dev, func, offset));
    outl(CONFIG_DATA, value);
}

/// One PCI function found on the bus.
#[derive(Clone, Copy)]
pub struct PciDevice {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    /// Vendor ID (config offset 0x00, low half).
    pub vendor: u16,
    /// Device ID (config offset 0x00, high half).
    pub device: u16,
}

/// A function is present when its vendor ID is not all-ones.
fn present(vendor: u16) -> bool {
    vendor != 0xFFFF
}

/// Walk bus 0..=255, device 0..=31, function 0..=7 and collect every
/// present function.
///
/// A multi-function device (header-type bit 7 at config offset 0x0E) is
/// walked across all of its functions; a single-function device only has
/// function 0. Source: PCI spec header layout; Linux `drivers/pci/probe.c`.
pub fn enumerate() -> Vec<PciDevice> {
    let mut found = Vec::new();
    for bus in 0..=255u8 {
        for dev in 0..=31u8 {
            let id0 = config_read(bus, dev, 0, 0x00);
            if !present(id0 as u16) {
                continue;
            }
            found.push(PciDevice {
                bus,
                dev,
                func: 0,
                vendor: id0 as u16,
                device: (id0 >> 16) as u16,
            });
            // Multi-function devices have more functions; check them too.
            let header = config_read(bus, dev, 0, 0x0C);
            let header_type = ((header >> 16) & 0xFF) as u8; // byte at 0x0E
            if header_type & 0x80 != 0 {
                for func in 1..=7u8 {
                    let id = config_read(bus, dev, func, 0x00);
                    if present(id as u16) {
                        found.push(PciDevice {
                            bus,
                            dev,
                            func,
                            vendor: id as u16,
                            device: (id >> 16) as u16,
                        });
                    }
                }
            }
        }
    }
    found
}