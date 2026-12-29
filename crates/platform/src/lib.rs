#![no_std]
//! Bare-metal platform library: everything the boot app uses to own the
//! machine (serial log, console, allocator, interrupts, PCIe, DMA).
//!
//! Each module is defined by a spec in `specs/`; the module doc says which.

extern crate alloc;

pub mod baremetal;
pub mod interrupts;
pub mod paging;
pub mod pci;
pub mod serial;