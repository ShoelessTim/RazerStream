use deck::TILE_SIZE;
use embedded_graphics::{
    mono_font::{ascii, MonoFont, MonoTextStyle},
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle},
    text::{Alignment, Text},
};
use games::{Tile, Tone};
use std::convert::Infallible;

/// One tile's pixels.
pub struct Canvas(Vec<Rgb565>);

impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(TILE_SIZE as u32, TILE_SIZE as u32)
    }
}

impl DrawTarget for Canvas {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(&mut self, pixels: I) -> Result<(), Infallible> {
        for Pixel(p, color) in pixels {
            if self.bounding_box().contains(p) {
                self.0[p.y as usize * TILE_SIZE + p.x as usize] = color;
            }
        }
        Ok(())
    }
}

impl Canvas {
    pub fn blank() -> Self {
        Canvas(vec![Rgb565::BLACK; TILE_SIZE * TILE_SIZE])
    }

    pub fn tile(tile: &Tile) -> Self {
        let rgb = |r: u8, g: u8, b: u8| Rgb565::new(r >> 3, g >> 2, b >> 3);
        let (back, text) = match tile.tone {
            Tone::Off => (rgb(16, 20, 24), rgb(120, 130, 140)),
            Tone::On => (rgb(16, 20, 24), rgb(120, 220, 230)),
            Tone::Warning => (rgb(60, 40, 0), rgb(255, 190, 60)),
            Tone::Danger => (rgb(150, 20, 20), rgb(255, 255, 255)),
        };
        let mut canvas = Self::blank();
        // A dark margin separates neighbouring tiles.
        let Ok(()) = Rectangle::new(Point::new(3, 3), Size::new(84, 84))
            .into_styled(PrimitiveStyle::with_fill(back))
            .draw(&mut canvas);
        canvas.text(tile.label, 24, &ascii::FONT_7X13, rgb(170, 180, 190));
        canvas.text(&tile.value, 60, &ascii::FONT_10X20, text);
        canvas
    }

    fn text(&mut self, text: &str, baseline: i32, font: &MonoFont, color: Rgb565) {
        let at = Point::new(TILE_SIZE as i32 / 2, baseline);
        let Ok(_) = Text::with_alignment(text, at, MonoTextStyle::new(font, color), Alignment::Center)
            .draw(self);
    }

    /// Bytes as the deck wants them.
    pub fn rgb565(&self) -> Vec<u8> {
        self.0.iter().flat_map(|c| c.into_storage().to_le_bytes()).collect()
    }

    pub fn rgb888(&self, x: usize, y: usize) -> [u8; 3] {
        let c = self.0[y * TILE_SIZE + x];
        [c.r() << 3 | c.r() >> 2, c.g() << 2 | c.g() >> 4, c.b() << 3 | c.b() >> 2]
    }
}
