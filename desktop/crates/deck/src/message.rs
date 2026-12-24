use crate::{GRID_X, TILE_COLUMNS, TILE_COUNT, TILE_SIZE};

const DISPLAY: [u8; 2] = [0x00, 0x4D];

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// 0 to 10.
    Brightness(u8),
    /// Physical button light, 2 to 8. Button 1 is the deck's own status light.
    ButtonLight { button: u8, rgb: [u8; 3] },
    /// A 90x90 tile, top row first, RGB565 little-endian.
    TileImage { tile: usize, rgb565: Vec<u8> },
    /// Any rectangle of the 480x270 screen, such as a knob strip.
    Image { x: usize, y: usize, width: usize, height: usize, rgb565: Vec<u8> },
    Draw,
    Version,
    /// A buzz from the deck's motor. 0x01 is a short tap, 0x0A medium, 0x0F long.
    Vibrate(u8),
}

impl Command {
    pub(crate) fn encode(&self, transaction: u8) -> Vec<u8> {
        let (code, data) = match self {
            Command::Brightness(level) => (0x09, vec![(*level).min(10)]),
            Command::ButtonLight { button, rgb: [r, g, b] } => {
                assert!((2..=8).contains(button), "button {button} has no settable light");
                (0x02, vec![6 + button, *r, *g, *b])
            }
            Command::TileImage { tile, rgb565 } => {
                assert!(*tile < TILE_COUNT, "tile {tile} is off the grid");
                let x = GRID_X + tile % TILE_COLUMNS * TILE_SIZE;
                let y = tile / TILE_COLUMNS * TILE_SIZE;
                (0x10, framebuffer(x, y, TILE_SIZE, TILE_SIZE, rgb565))
            }
            Command::Image { x, y, width, height, rgb565 } => {
                assert!(x + width <= 480 && y + height <= 270, "image is off the screen");
                (0x10, framebuffer(*x, *y, *width, *height, rgb565))
            }
            Command::Draw => (0x0F, DISPLAY.to_vec()),
            Command::Version => (0x07, Vec::new()),
            Command::Vibrate(pattern) => (0x1B, vec![*pattern]),
        };
        let mut out = vec![(3 + data.len()).min(0xFF) as u8, code, transaction];
        out.extend(data);
        out
    }
}

fn framebuffer(x: usize, y: usize, width: usize, height: usize, rgb565: &[u8]) -> Vec<u8> {
    let mut data = DISPLAY.to_vec();
    for v in [x, y, width, height] {
        data.extend((v as u16).to_be_bytes());
    }
    data.extend(rgb565);
    data
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Ids 1 to 6 are knob presses; 7 to 14 are the physical buttons.
    Button { id: u8, pressed: bool },
    Knob { id: u8, delta: i8 },
    TouchStart { x: u16, y: u16, touch: u8 },
    TouchEnd { x: u16, y: u16, touch: u8 },
    Version(String),
}

impl Event {
    pub(crate) fn parse(message: &[u8]) -> Option<Event> {
        let (&code, data) = (message.get(1)?, message.get(3..)?);
        let touch = || match *data {
            [_, xh, xl, yh, yl, id, ..] => {
                Some((u16::from_be_bytes([xh, xl]), u16::from_be_bytes([yh, yl]), id))
            }
            _ => None,
        };
        Some(match (code, data) {
            (0x00, [id, state, ..]) => Event::Button { id: *id, pressed: *state == 0 },
            (0x01, [id, delta, ..]) => Event::Knob { id: *id, delta: *delta as i8 },
            (0x4D | 0x52, _) => touch().map(|(x, y, touch)| Event::TouchStart { x, y, touch })?,
            (0x6D | 0x72, _) => touch().map(|(x, y, touch)| Event::TouchEnd { x, y, touch })?,
            (0x07, [a, b, c, ..]) => Event::Version(format!("{a}.{b}.{c}")),
            _ => return None,
        })
    }

    /// The tile a touch landed on, if it was on the grid.
    pub fn tile(&self) -> Option<usize> {
        let (Event::TouchStart { x, y, .. } | Event::TouchEnd { x, y, .. }) = self else {
            return None;
        };
        let column = (*x as usize).checked_sub(GRID_X)? / TILE_SIZE;
        let tile = *y as usize / TILE_SIZE * TILE_COLUMNS + column;
        (column < TILE_COLUMNS && tile < TILE_COUNT).then_some(tile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_commands() {
        // One byte only; a leading zero blanks the panel.
        assert_eq!(Command::Brightness(99).encode(1), [4, 0x09, 1, 10]);
        let light = Command::ButtonLight { button: 2, rgb: [255, 128, 0] };
        assert_eq!(light.encode(1), [7, 0x02, 1, 8, 255, 128, 0]);
        assert_eq!(Command::Vibrate(1).encode(3), [4, 0x1B, 3, 1]);
        let image = Command::TileImage { tile: 4, rgb565: vec![1, 2] };
        assert_eq!(image.encode(9), [15, 0x10, 9, 0, 0x4D, 0, 60, 0, 90, 0, 90, 0, 90, 1, 2]);
        let strip = Command::Image { x: 420, y: 0, width: 60, height: 270, rgb565: vec![3] };
        assert_eq!(strip.encode(2), [14, 0x10, 2, 0, 0x4D, 1, 164, 0, 0, 0, 60, 1, 14, 3]);
    }

    #[test]
    fn parses_events() {
        assert_eq!(Event::parse(&[5, 1, 0, 2, 0xFF]), Some(Event::Knob { id: 2, delta: -1 }));
        assert_eq!(Event::parse(&[5, 0, 0, 7, 1]), Some(Event::Button { id: 7, pressed: false }));
        assert_eq!(Event::parse(&[4, 0x4D, 0, 0]), None);
    }

    #[test]
    fn maps_touches_to_tiles() {
        let tile = |x, y| Event::TouchStart { x, y, touch: 1 }.tile();
        assert_eq!(tile(59, 10), None);
        assert_eq!(tile(60, 0), Some(0));
        assert_eq!(tile(419, 269), Some(11));
        assert_eq!(tile(420, 10), None);
    }
}
