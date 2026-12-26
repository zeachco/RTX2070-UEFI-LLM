//! Serial log output over the UEFI Serial IO protocol.
//!
//! Spec: `specs/010-boot.md` (increment 1).
//!
//! The UEFI Serial IO protocol defaults for a UART-style device are
//! 115200 baud, 8 data bits, no parity, 1 stop bit
//! (source: uefi 0.42 `src/proto/console/serial.rs`, module docs).

use uefi::boot::{self, ScopedProtocol};
use uefi::proto::console::serial::{IoMode, Parity, Serial, StopBits};

/// A serial port opened exclusively and set to 115200 8N1.
pub struct SerialPort {
    serial: ScopedProtocol<Serial>,
}

/// Find a serial device, open it exclusively, and set 115200 8N1.
///
/// Returns `None` when no handle exposes the Serial IO protocol, or when
/// the protocol is already open in an incompatible way. Opening the
/// protocol exclusively disconnects any console driver on the same handle
/// (source: uefi 0.42 `src/boot.rs`, docs of `open_protocol_exclusive`).
pub fn open() -> Option<SerialPort> {
    let handle = boot::find_handles::<Serial>().ok()?.into_iter().next()?;
    let mut serial = boot::open_protocol_exclusive::<Serial>(handle).ok()?;

    // Keep the device's control mask, timeout, and FIFO depth; set the
    // line parameters the project standardises on (specs/010-boot.md).
    let current = serial.io_mode();
    let mode = IoMode {
        control_mask: current.control_mask,
        timeout: current.timeout,
        baud_rate: 115_200,
        receive_fifo_depth: current.receive_fifo_depth,
        data_bits: 8,
        parity: Parity::NONE,
        stop_bits: StopBits::ONE,
    };
    serial.set_attributes(&mode).ok()?;

    Some(SerialPort { serial })
}

impl SerialPort {
    /// Write a string to the port.
    ///
    /// Write errors are ignored on purpose: the log path must never take
    /// the boot process down. A timeout returns how many bytes went out;
    /// either way there is nothing useful left to do here.
    pub fn write_str(&mut self, s: &str) {
        let _ = self.serial.write_exact(s.as_bytes());
    }
}