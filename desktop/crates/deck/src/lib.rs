//! Razer Stream Controller driver. Port of RazerStreamKit; see PROTOCOL.md at
//! the repo root for how each byte was found.

mod frame;
mod message;

pub use frame::{encode_frame, Reassembler};
pub use message::{Command, Event};

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

pub const VENDOR_ID: u16 = 0x1532;
pub const PRODUCT_ID: u16 = 0x0D06;
pub const TILE_SIZE: usize = 90;
pub const TILE_COLUMNS: usize = 4;
pub const TILE_COUNT: usize = 12;
/// The left knob strip takes x 0..60, so the tile grid starts here.
pub const GRID_X: usize = 60;

// The blank line at the end is mandatory; without it the deck never answers.
const HANDSHAKE: &[u8] =
    b"GET /index.html\nHTTP/1.1\nConnection: Upgrade\nUpgrade: websocket\nSec-WebSocket-Key: 123abc\n\n";
const HANDSHAKE_END: &[u8] = b"\r\n\r\n";
// A deck still upgraded from an earlier session never replies to the handshake.
const HANDSHAKE_WAIT: Duration = Duration::from_millis(1500);
const ANSWER_WAIT: Duration = Duration::from_secs(1);
// A deck just taken from other software can ignore the first session: it
// accepts every picture and shows none. Closing the port and opening it again
// gives it a fresh start.
const CONNECT_TRIES: usize = 3;
const REOPEN_PAUSE: Duration = Duration::from_secs(1);
// Back to back image writes overrun the deck's buffer and nothing renders.
const IMAGE_PACING: Duration = Duration::from_millis(60);

/// A connected Stream Controller.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The same each time this deck is plugged in, as far as the system can
    /// tell: its serial number, else its port.
    pub id: String,
    pub port: String,
}

/// Finds every connected Stream Controller, always in the same order.
pub fn find_all() -> io::Result<Vec<Found>> {
    Ok(identify(serialport::available_ports()?))
}

fn identify(ports: Vec<serialport::SerialPortInfo>) -> Vec<Found> {
    let decks: Vec<(Option<String>, String)> = ports
        .into_iter()
        // macOS lists each device twice; the tty one blocks on open.
        .filter(|p| !p.port_name.starts_with("/dev/tty."))
        .filter_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) if u.vid == VENDOR_ID && u.pid == PRODUCT_ID => {
                // Windows gives a deck with no serial number a made up one
                // character one, which another deck can share.
                Some((u.serial_number.filter(|s| s.len() > 1), p.port_name))
            }
            _ => None,
        })
        .collect();
    let mut found: Vec<Found> = decks
        .iter()
        .map(|(serial, port)| {
            // Two decks that claim one serial number are told apart by port.
            let only = |s: &&String| decks.iter().filter(|(other, _)| other.as_ref() == Some(*s)).count() == 1;
            Found { id: serial.as_ref().filter(only).unwrap_or(port).clone(), port: port.clone() }
        })
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

/// An open session with the deck, over a serial port or a test double.
pub struct Deck<P> {
    port: P,
    frames: Reassembler,
    transaction: u8,
}

impl Deck<Box<dyn serialport::SerialPort>> {
    /// Connects to the first deck found.
    pub fn connect() -> io::Result<Self> {
        let none = || io::Error::new(io::ErrorKind::NotFound, "no Stream Controller found");
        Self::connect_to(&find_all()?.into_iter().next().ok_or_else(none)?.port)
    }

    /// Connects to the deck on a port. A silent one is an error, never a
    /// session that looks fine and draws nothing.
    pub fn connect_to(port_name: &str) -> io::Result<Self> {
        let mut tries = 1;
        loop {
            let mut port = serialport::new(port_name, 9600)
                .timeout(Duration::from_millis(100))
                .open()?;
            port.write_data_terminal_ready(true)?;
            match Self::open(port) {
                Err(e) if e.kind() == io::ErrorKind::TimedOut && tries < CONNECT_TRIES => {
                    tries += 1;
                    std::thread::sleep(REOPEN_PAUSE);
                }
                result => return result,
            }
        }
    }
}

impl<P: Read + Write> Deck<P> {
    /// Starts a session. Times out if the deck shows no sign of life.
    pub fn open(port: P) -> io::Result<Self> {
        let mut deck = Self { port, frames: Reassembler::default(), transaction: 0 };
        deck.port.write_all(HANDSHAKE)?;
        let deadline = Instant::now() + HANDSHAKE_WAIT;
        let mut reply = Vec::new();
        while Instant::now() < deadline {
            reply.extend(read_some(&mut deck.port)?);
            if let Some(at) = reply.windows(4).position(|w| w == HANDSHAKE_END) {
                // Events can arrive in the same read as the end of the reply.
                deck.frames.push(&reply[at + HANDSHAKE_END.len()..]);
                return Ok(deck);
            }
        }
        // Perhaps still upgraded: then it answers a question instead.
        deck.frames.push(&reply);
        deck.send(&Command::Version)?;
        let deadline = Instant::now() + ANSWER_WAIT;
        while Instant::now() < deadline {
            if !deck.poll()?.is_empty() {
                return Ok(deck);
            }
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "the deck did not answer"))
    }

    /// Waits briefly for input and returns whatever the deck reported. An error
    /// means the deck is gone; connect again.
    pub fn poll(&mut self) -> io::Result<Vec<Event>> {
        let bytes = read_some(&mut self.port)?;
        self.frames.push(&bytes);
        Ok(std::iter::from_fn(|| self.frames.next_payload())
            .filter_map(|p| Event::parse(&p))
            .collect())
    }

    pub fn send(&mut self, command: &Command) -> io::Result<()> {
        self.write(command)?;
        if matches!(command, Command::TileImage { .. } | Command::Image { .. }) {
            // Pixels stay in the buffer until a draw follows.
            self.write(&Command::Draw)?;
            std::thread::sleep(IMAGE_PACING);
        }
        Ok(())
    }

    fn write(&mut self, command: &Command) -> io::Result<()> {
        // Transaction 0 is reserved, so the counter runs 1..=255.
        self.transaction = self.transaction % 255 + 1;
        let bytes = encode_frame(&command.encode(self.transaction));
        self.port.write_all(&bytes)
    }
}

fn read_some(port: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut buf = [0u8; 1024];
    match port.read(&mut buf) {
        Ok(0) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "deck disconnected")),
        Ok(n) => Ok(buf[..n].to_vec()),
        Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {
            Ok(Vec::new())
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct FakePort {
        reads: VecDeque<Vec<u8>>,
        written: Vec<u8>,
    }

    impl Read for FakePort {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let Some(chunk) = self.reads.pop_front() else {
                return Err(io::ErrorKind::TimedOut.into());
            };
            buf[..chunk.len()].copy_from_slice(&chunk);
            Ok(chunk.len())
        }
    }

    impl Write for FakePort {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.written.extend(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn finds_every_deck_and_tells_them_apart() {
        use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};
        let port = |name: &str, pid, serial: Option<&str>| SerialPortInfo {
            port_name: name.to_owned(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid: VENDOR_ID,
                pid,
                serial_number: serial.map(str::to_owned),
                manufacturer: None,
                product: None,
                interface: None,
            }),
        };
        let found = identify(vec![
            port("COM9", PRODUCT_ID, Some("LDB")),
            port("COM3", PRODUCT_ID, Some("LDA")),
            port("COM4", 1, Some("mouse")),
            port("/dev/tty.usb1", PRODUCT_ID, Some("LDA")),
            port("COM5", PRODUCT_ID, Some("6")),
            port("COM6", PRODUCT_ID, Some("twin")),
            port("COM7", PRODUCT_ID, Some("twin")),
        ]);
        let found: Vec<_> = found.iter().map(|f| (f.id.as_str(), f.port.as_str())).collect();
        assert_eq!(found, [("COM5", "COM5"), ("COM6", "COM6"), ("COM7", "COM7"), ("LDA", "COM3"), ("LDB", "COM9")]);
    }

    #[test]
    fn split_handshake_then_event_in_the_same_read() {
        let port = FakePort {
            reads: VecDeque::from([
                b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: web".to_vec(),
                b"socket\r\n\r\n\x82\x05\x05\x00\x00\x08\x00".to_vec(),
            ]),
            ..Default::default()
        };
        let mut deck = Deck::open(port).unwrap();
        assert!(deck.port.written.ends_with(b"\n\n"));
        assert_eq!(deck.poll().unwrap(), [Event::Button { id: 8, pressed: true }]);
    }

    #[test]
    fn a_silent_deck_is_not_connected() {
        let result = Deck::open(FakePort::default());
        assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::TimedOut));
    }

    #[test]
    fn a_deck_still_upgraded_answers_with_its_version() {
        let port = FakePort {
            reads: VecDeque::from([b"\x82\x06\x06\x07\x01\x00\x02\x05".to_vec()]),
            ..Default::default()
        };
        assert!(Deck::open(port).is_ok());
    }

    #[test]
    fn image_is_followed_by_draw() {
        let mut deck = Deck {
            port: FakePort::default(),
            frames: Reassembler::default(),
            transaction: 254,
        };
        deck.send(&Command::TileImage { tile: 0, rgb565: vec![0; 4] }).unwrap();
        // Transaction 254 is followed by 255, then wraps to 1.
        let image = encode_frame(&Command::TileImage { tile: 0, rgb565: vec![0; 4] }.encode(255));
        let draw = encode_frame(&Command::Draw.encode(1));
        assert_eq!(deck.port.written, [image, draw].concat());
    }

    #[test]
    fn end_of_file_means_disconnected() {
        let mut deck = Deck {
            port: io::Cursor::new(Vec::new()),
            frames: Reassembler::default(),
            transaction: 0,
        };
        assert_eq!(deck.poll().unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }
}
