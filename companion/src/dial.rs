//! The serial connection to the Dial.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serialport::{SerialPort, SerialPortType};

use crate::log;

const USB_VID: u16 = 0x303A;
const USB_PID: u16 = 0x1001;
const USB_PRODUCT: &str = "Dial Media Knob";

/// Bytes per write, with a short pause after each, so the Dial's 16 KB
/// receive buffer never overflows while its main loop is busy.
const CHUNK_BYTES: usize = 1024;
const CHUNK_PAUSE: Duration = Duration::from_millis(2);

/// A line from the Dial. `@EVT` lines are events the Dial sends on its own,
/// other `@` lines are replies to frames, and everything else is the
/// firmware's log.
#[derive(Debug, PartialEq)]
pub enum Line {
    Reply(String),
    Event(String),
    Log(String),
}

impl Line {
    fn classify(text: String) -> Self {
        if text.starts_with("@EVT") {
            Line::Event(text)
        } else if text.starts_with('@') {
            Line::Reply(text)
        } else {
            Line::Log(text)
        }
    }
}

pub struct Dial {
    port: Box<dyn SerialPort>,
    pending: Vec<u8>,
    /// Events that arrived while waiting for a reply.
    events: VecDeque<String>,
}

/// Finds the Dial among the USB serial ports. The chip's bootloader shares the
/// same USB IDs, so the product name is what identifies the running firmware.
pub fn find_port() -> Result<String> {
    let ports = serialport::available_ports().context("could not list serial ports")?;
    let mut names: Vec<String> = ports
        .into_iter()
        .filter_map(|port| match port.port_type {
            SerialPortType::UsbPort(usb)
                if usb.vid == USB_VID
                    && usb.pid == USB_PID
                    && usb.product.as_deref().is_some_and(|p| p.contains(USB_PRODUCT)) =>
            {
                Some(port.port_name)
            }
            _ => None,
        })
        .collect();
    // macOS lists each device as /dev/tty.* and /dev/cu.*. Use cu: opening the
    // tty one waits for a carrier signal that never comes.
    names.sort_by_key(|name| !name.contains("/cu."));
    match names.into_iter().next() {
        Some(name) => Ok(name),
        None => bail!(
            "no \"{USB_PRODUCT}\" found. Is the Dial plugged in, and allowed in the macOS \
             accessory prompt? Use --port to name the port yourself."
        ),
    }
}

impl Dial {
    pub fn open(port_name: &str) -> Result<Self> {
        // The baud rate is ignored over USB. It must not be 1200: the firmware
        // treats that as "restart into the bootloader".
        let mut port = serialport::new(port_name, 115_200)
            .timeout(Duration::from_millis(50))
            .open()
            .with_context(|| format!("could not open {port_name}"))?;
        // The firmware only writes to the port while DTR is set.
        port.write_request_to_send(false)?;
        port.write_data_terminal_ready(true)?;
        Ok(Self {
            port,
            pending: Vec::new(),
            events: VecDeque::new(),
        })
    }

    pub fn send(&mut self, frame: &[u8]) -> Result<()> {
        for chunk in frame.chunks(CHUNK_BYTES) {
            self.port.write_all(chunk).context("write to the Dial failed")?;
            sleep(CHUNK_PAUSE);
        }
        self.port.flush()?;
        Ok(())
    }

    /// Returns the next complete line, or None if `deadline` passes first.
    pub fn read_line(&mut self, deadline: Instant) -> Result<Option<Line>> {
        loop {
            if let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = self.pending.drain(..=end).collect();
                let text = String::from_utf8_lossy(&raw).trim_end().to_string();
                if text.is_empty() {
                    continue;
                }
                return Ok(Some(Line::classify(text)));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            let mut buffer = [0u8; 512];
            match self.port.read(&mut buffer) {
                Ok(count) => self.pending.extend_from_slice(&buffer[..count]),
                Err(error) if error.kind() == ErrorKind::TimedOut => {}
                Err(error) => return Err(error).context("read from the Dial failed"),
            }
        }
    }

    /// Waits for a protocol reply. Log lines that arrive first are printed,
    /// and events are kept for `take_event`.
    pub fn wait_reply(&mut self, timeout: Duration) -> Result<String> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.read_line(deadline)? {
                Some(Line::Reply(reply)) => return Ok(reply),
                Some(Line::Event(event)) => self.events.push_back(event),
                Some(Line::Log(text)) => log!("dial | {text}"),
                None => bail!("no reply from the Dial within {timeout:?}"),
            }
        }
    }

    /// An event that arrived during `wait_reply`, oldest first.
    pub fn take_event(&mut self) -> Option<String> {
        self.events.pop_front()
    }
}
