//! Pictures of keys and dial labels in a ship maker's look.

use crate::engine::{State, StripView, TileView};
use crate::looks::{Frame, Look};
use embedded_graphics::{
    mono_font::{ascii, MonoTextStyle},
    pixelcolor::Rgb888,
    prelude::*,
    primitives::{Circle, Line, Polyline, PrimitiveStyle, Rectangle, RoundedRectangle, Triangle},
    text::{Alignment, Text},
};
use std::collections::HashMap;
use std::convert::Infallible;

/// An RGB picture of any size.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pixels: Vec<[u8; 3]>,
}

impl OriginDimensions for Picture {
    fn size(&self) -> Size {
        Size::new(self.width as u32, self.height as u32)
    }
}

impl DrawTarget for Picture {
    type Color = Rgb888;
    type Error = Infallible;
    fn draw_iter<I: IntoIterator<Item = Pixel<Rgb888>>>(&mut self, pixels: I) -> Result<(), Infallible> {
        for Pixel(p, c) in pixels {
            if p.x >= 0 && p.y >= 0 && (p.x as usize) < self.width && (p.y as usize) < self.height {
                self.pixels[p.y as usize * self.width + p.x as usize] = [c.r(), c.g(), c.b()];
            }
        }
        Ok(())
    }
}

impl Picture {
    pub fn new(width: usize, height: usize, fill: [u8; 3]) -> Picture {
        Picture { width, height, pixels: vec![fill; width * height] }
    }

    pub fn rgb565(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|[r, g, b]| {
                (u16::from(r >> 3) << 11 | u16::from(g >> 2) << 5 | u16::from(b >> 3)).to_le_bytes()
            })
            .collect()
    }

    pub fn paste(&mut self, other: &Picture, x: usize, y: usize) {
        for row in 0..other.height {
            for col in 0..other.width {
                if x + col < self.width && y + row < self.height {
                    self.pixels[(y + row) * self.width + x + col] = other.pixels[row * other.width + col];
                }
            }
        }
    }

    pub fn save_png(&self, path: &str) -> std::io::Result<()> {
        let mut e = png::Encoder::new(std::fs::File::create(path)?, self.width as u32, self.height as u32);
        e.set_color(png::ColorType::Rgb);
        let data: Vec<u8> = self.pixels.iter().flatten().copied().collect();
        e.write_header()?.write_image_data(&data).map_err(std::io::Error::other)
    }

    fn blend(&mut self, x: i32, y: i32, color: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let p = &mut self.pixels[y as usize * self.width + x as usize];
        for i in 0..3 {
            p[i] = (f32::from(p[i]) * (1.0 - alpha) + f32::from(color[i]) * alpha).round() as u8;
        }
    }
}

fn c([r, g, b]: [u8; 3]) -> Rgb888 {
    Rgb888::new(r, g, b)
}

/// `amount` of the way from `a` to `b`.
fn mix(a: [u8; 3], b: [u8; 3], amount: f32) -> [u8; 3] {
    std::array::from_fn(|i| (f32::from(a[i]) * (1.0 - amount) + f32::from(b[i]) * amount).round() as u8)
}

const RED: [u8; 3] = [214, 28, 28];
const WHITE: [u8; 3] = [255, 255, 255];

/// Loads each look's typeface and each key's icon once; a missing font falls
/// back to a built-in one, and a missing icon to the label alone.
#[derive(Default)]
pub struct Fonts {
    fonts: HashMap<&'static str, Option<fontdue::Font>>,
    icons: HashMap<std::path::PathBuf, Option<Icon>>,
}

impl Fonts {
    fn get(&mut self, look: &Look) -> Option<&fontdue::Font> {
        self.fonts.entry(look.name).or_insert_with(|| look.fonts.iter().find_map(|f| load_font(f))).as_ref()
    }

    fn icon(&mut self, path: &std::path::Path) -> Option<Icon> {
        self.icons.entry(path.to_owned()).or_insert_with(|| Icon::load(path)).clone()
    }
}

/// A picture with see-through parts, from a PNG.
#[derive(Clone)]
struct Icon {
    width: usize,
    height: usize,
    rgba: Vec<[u8; 4]>,
}

impl Icon {
    fn load(path: &std::path::Path) -> Option<Icon> {
        let mut decoder = png::Decoder::new(std::fs::File::open(path).ok()?);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        let bytes = &buf[..info.buffer_size()];
        let rgba = match info.color_type {
            png::ColorType::Rgba => bytes.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
            png::ColorType::Rgb => bytes.chunks_exact(3).map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => bytes.chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Grayscale => bytes.iter().map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return None,
        };
        Some(Icon { width: info.width as usize, height: info.height as usize, rgba })
    }

    /// Draws the icon fitted inside a `size` square centred on (cx, top + size / 2),
    /// averaging the source pixels under each target pixel.
    fn draw(&self, pic: &mut Picture, cx: usize, top: usize, size: usize) {
        let scale = (size as f32 / self.width.max(self.height) as f32).min(4.0);
        let (w, h) = ((self.width as f32 * scale).round() as usize, (self.height as f32 * scale).round() as usize);
        let (x0, y0) = (cx.saturating_sub(w / 2), top + (size - h) / 2);
        for ty in 0..h {
            for tx in 0..w {
                let (sx0, sy0) = ((tx as f32 / scale) as usize, (ty as f32 / scale) as usize);
                let (sx1, sy1) = ((((tx + 1) as f32 / scale) as usize).max(sx0 + 1), (((ty + 1) as f32 / scale) as usize).max(sy0 + 1));
                let (mut sum, mut n) = ([0f32; 4], 0f32);
                for sy in sy0..sy1.min(self.height) {
                    for sx in sx0..sx1.min(self.width) {
                        let p = self.rgba[sy * self.width + sx];
                        let a = f32::from(p[3]) / 255.0;
                        for i in 0..3 {
                            sum[i] += f32::from(p[i]) * a;
                        }
                        sum[3] += a;
                        n += 1.0;
                    }
                }
                if n == 0.0 || sum[3] == 0.0 {
                    continue;
                }
                let color = [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3]].map(|v| v.round() as u8);
                pic.blend((x0 + tx) as i32, (y0 + ty) as i32, color, sum[3] / n);
            }
        }
    }
}

fn load_font(file: &str) -> Option<fontdue::Font> {
    let mut dirs = vec![
        "C:\\Windows\\Fonts".to_owned(),
        "/System/Library/Fonts".to_owned(),
        "/System/Library/Fonts/Supplemental".to_owned(),
        "/Library/Fonts".to_owned(),
    ];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(format!("{}\\Microsoft\\Windows\\Fonts", local.to_string_lossy()));
    }
    let bytes = dirs.iter().find_map(|d| std::fs::read(std::path::Path::new(d).join(file)).ok())?;
    fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()
}

pub fn tile(view: &TileView, fonts: &mut Fonts) -> Picture {
    let look = view.look;
    let (back, frame, text) = match view.state {
        State::Warning => (RED, WHITE, WHITE),
        State::On => (mix(look.back, look.frame_color, 0.16), look.frame_color, look.value),
        State::Plain => (look.back, mix(look.back, look.frame_color, 0.75), look.value),
        State::Off => (look.back, mix(look.back, look.frame_color, 0.28), mix(look.back, look.value, 0.5)),
        State::Unset => (look.back, mix(look.back, look.frame_color, 0.18), mix(look.back, look.value, 0.38)),
    };
    // A pulsing key breathes between a faint and a strong wash of its colour.
    let (back, frame) = match view.pulse {
        Some(color) => {
            let g = f32::from(view.glow) / 255.0;
            (mix(look.back, color, 0.12 + 0.5 * g), mix(frame, color, 0.6 + 0.4 * g))
        }
        None => (back, frame),
    };
    let mut pic = Picture::new(90, 90, [0; 3]);
    frame_shape(&mut pic, look.frame, back, frame);
    let extra = view.gauge.is_some() || view.detail.is_some();
    if let Some(icon) = view.icon.as_deref().and_then(|p| fonts.icon(p)) {
        // Shields, hull and counters keep their reading under the picture.
        if extra && view.label.is_empty() {
            icon.draw(&mut pic, 45, 6, 54);
            if let Some(detail) = &view.detail {
                label(&mut pic, detail, text, fonts.get(&look), 45, 60..84, 18.0);
            }
            if let Some(level) = view.gauge {
                gauge(&mut pic, view, level, back, frame, 70);
            }
        } else if view.label.is_empty() {
            icon.draw(&mut pic, 45, 9, 72);
        } else {
            icon.draw(&mut pic, 45, 10, 48);
            label(&mut pic, &view.label, text, fonts.get(&look), 45, 60..84, 13.0);
        }
        return pic;
    }
    let lit_bar = matches!(view.state, State::On) && !matches!(look.frame, Frame::StripeBottom) && !extra;
    if lit_bar {
        let Ok(()) = Rectangle::new(Point::new(30, 70), Size::new(30, 4))
            .into_styled(PrimitiveStyle::with_fill(c(look.gauge)))
            .draw(&mut pic);
    }
    if !extra {
        label(&mut pic, &view.label, text, fonts.get(&look), 45, 4..86, 18.0);
        return pic;
    }
    let top = if view.detail.is_some() { 8..50 } else { 8..64 };
    label(&mut pic, &view.label, text, fonts.get(&look), 45, top, 16.0);
    if let Some(detail) = &view.detail {
        let size = if view.state == State::Unset { 11.0 } else { 20.0 };
        label(&mut pic, detail, text, fonts.get(&look), 45, 48..68, size);
    }
    if let Some(level) = view.gauge {
        gauge(&mut pic, view, level, back, frame, 68);
    }
    pic
}

/// A level bar across the key; red once a shield or the hull is nearly gone.
fn gauge(pic: &mut Picture, view: &TileView, level: f32, back: [u8; 3], frame: [u8; 3], y: i32) {
    let fill = match view.state {
        State::Warning => WHITE,
        _ if level < 0.25 => RED,
        _ => view.look.gauge,
    };
    let (x, w) = (16, 58);
    let Ok(()) = Rectangle::new(Point::new(x, y), Size::new(w, 7))
        .into_styled(PrimitiveStyle::with_fill(c(mix(back, frame, 0.3))))
        .draw(pic);
    let filled = (level * w as f32).round() as u32;
    if filled > 0 {
        let Ok(()) = Rectangle::new(Point::new(x, y), Size::new(filled, 7))
            .into_styled(PrimitiveStyle::with_fill(c(fill)))
            .draw(pic);
    }
}

/// One side's dial labels, 60 wide and 270 tall.
pub fn strip(view: &StripView, fonts: &mut Fonts) -> Picture {
    let look = view.look;
    let mut pic = Picture::new(60, 270, [0; 3]);
    for (row, text) in view.labels.iter().enumerate() {
        let y = row as i32 * 90;
        let Some(text) = text else { continue };
        let Ok(()) = Rectangle::new(Point::new(3, y + 3), Size::new(54, 84))
            .into_styled(PrimitiveStyle::with_stroke(c(mix(look.back, look.frame_color, 0.6)), 1))
            .draw(&mut pic);
        let Ok(()) = Rectangle::new(Point::new(4, y + 4), Size::new(52, 82))
            .into_styled(PrimitiveStyle::with_fill(c(look.back)))
            .draw(&mut pic);
        label(&mut pic, text, look.value, fonts.get(&look), 30, (y + 4)..(y + 86), 14.0);
    }
    pic
}

fn frame_shape(pic: &mut Picture, shape: Frame, back: [u8; 3], frame: [u8; 3]) {
    let fill = PrimitiveStyle::with_fill(c(back));
    let line = PrimitiveStyle::with_stroke(c(frame), 2);
    let (a, b) = (4, 85); // inside the 4 px margin
    let poly = |pic: &mut Picture, points: &[Point]| {
        // Fill as triangles from the first point, then outline.
        for w in points[1..].windows(2) {
            let Ok(()) = Triangle::new(points[0], w[0], w[1]).into_styled(fill).draw(pic);
        }
        let mut closed = points.to_vec();
        closed.push(points[0]);
        let Ok(()) = Polyline::new(&closed).into_styled(line).draw(pic);
    };
    let p = Point::new;
    match shape {
        Frame::Chamfer(k) => poly(pic, &[p(a + k, a), p(b, a), p(b, b - k), p(b - k, b), p(a, b), p(a, a + k)]),
        Frame::ChamferOther(k) => poly(pic, &[p(a, a), p(b - k, a), p(b, a + k), p(b, b), p(a + k, b), p(a, b - k)]),
        Frame::AllCorners(k) => poly(
            pic,
            &[p(a + k, a), p(b - k, a), p(b, a + k), p(b, b - k), p(b - k, b), p(a + k, b), p(a, b - k), p(a, a + k)],
        ),
        Frame::Slant => poly(pic, &[p(a + 10, a), p(b, a), p(b - 10, b), p(a, b)]),
        Frame::Rounded(r) => {
            let rect = RoundedRectangle::with_equal_corners(
                Rectangle::new(p(a, a), Size::new(82, 82)),
                Size::new(r, r),
            );
            let Ok(()) = rect.into_styled(fill).draw(pic);
            let Ok(()) = rect.into_styled(line).draw(pic);
        }
        _ => {
            let rect = Rectangle::new(p(a, a), Size::new(82, 82));
            let Ok(()) = rect.into_styled(fill).draw(pic);
            let edge = match shape {
                Frame::Hairline => PrimitiveStyle::with_stroke(c(frame), 1),
                Frame::Brackets => PrimitiveStyle::with_stroke(c(back), 1),
                _ => line,
            };
            let Ok(()) = rect.into_styled(edge).draw(pic);
            extras(pic, shape, frame, back);
        }
    }
}

fn extras(pic: &mut Picture, shape: Frame, frame: [u8; 3], back: [u8; 3]) {
    let p = Point::new;
    let solid = PrimitiveStyle::with_fill(c(frame));
    let thick = PrimitiveStyle::with_stroke(c(frame), 3);
    match shape {
        Frame::Rivets => {
            for (x, y) in [(10, 10), (79, 10), (10, 79), (79, 79)] {
                let Ok(()) = Circle::with_center(p(x, y), 5).into_styled(solid).draw(pic);
            }
        }
        Frame::StripeBottom | Frame::StripeTop => {
            let y0 = if shape == Frame::StripeTop { 6 } else { 76 };
            for x in (0..90).step_by(10) {
                let Ok(()) = Line::new(p(x, y0 + 8), p(x + 8, y0)).into_styled(PrimitiveStyle::with_stroke(c(frame), 3)).draw(pic);
            }
            // Keep the stripe inside the frame.
            for (x0, x1) in [(0, 5), (85, 90)] {
                let Ok(()) = Rectangle::new(p(x0, y0 - 1), Size::new((x1 - x0) as u32, 11))
                    .into_styled(PrimitiveStyle::with_fill(Rgb888::BLACK))
                    .draw(pic);
            }
        }
        Frame::Brackets => {
            for (x, y, dx, dy) in [(5, 5, 1, 1), (84, 5, -1, 1), (5, 84, 1, -1), (84, 84, -1, -1)] {
                let Ok(()) = Line::new(p(x, y), p(x + 14 * dx, y)).into_styled(thick).draw(pic);
                let Ok(()) = Line::new(p(x, y), p(x, y + 14 * dy)).into_styled(thick).draw(pic);
            }
        }
        Frame::Notches => {
            let gap = PrimitiveStyle::with_fill(Rgb888::BLACK);
            let Ok(()) = Rectangle::new(p(62, 3), Size::new(16, 5)).into_styled(gap).draw(pic);
            let Ok(()) = Rectangle::new(p(12, 82), Size::new(16, 5)).into_styled(gap).draw(pic);
            let _ = back;
        }
        _ => {}
    }
}

/// Centred text that wraps to two lines and shrinks to fit.
fn label(
    pic: &mut Picture,
    text: &str,
    color: [u8; 3],
    font: Option<&fontdue::Font>,
    centre_x: i32,
    rows: std::ops::Range<i32>,
    largest: f32,
) {
    let width = (centre_x * 2 - 12) as f32;
    let lines: Vec<String> = match text.split_once(' ') {
        Some((a, b)) if text.len() > 9 => vec![a.to_owned(), b.to_owned()],
        _ => vec![text.to_owned()],
    };
    let mid = (rows.start + rows.end) / 2;
    let Some(font) = font else {
        let style = MonoTextStyle::new(&ascii::FONT_7X13_BOLD, c(color));
        for (i, line) in lines.iter().enumerate() {
            let y = mid + 4 + (i as i32 * 2 - lines.len() as i32 + 1) * 8;
            let Ok(_) = Text::with_alignment(line, Point::new(centre_x, y), style, Alignment::Center).draw(pic);
        }
        return;
    };
    let measure = |s: &str, px: f32| s.chars().map(|ch| font.metrics(ch, px).advance_width).sum::<f32>();
    let mut px = largest;
    while px > 9.0 && lines.iter().any(|l| measure(l, px) > width) {
        px -= 0.5;
    }
    let line_height = px * 1.15;
    let top = mid as f32 - line_height * lines.len() as f32 / 2.0;
    for (i, line) in lines.iter().enumerate() {
        let baseline = top + line_height * (i as f32 + 0.8);
        let mut x = centre_x as f32 - measure(line, px) / 2.0;
        for ch in line.chars() {
            let (m, bitmap) = font.rasterize(ch, px);
            for row in 0..m.height {
                for col in 0..m.width {
                    let alpha = f32::from(bitmap[row * m.width + col]) / 255.0;
                    if alpha > 0.0 {
                        let gx = (x + m.xmin as f32) as i32 + col as i32;
                        let gy = (baseline - m.height as f32 - m.ymin as f32) as i32 + row as i32;
                        pic.blend(gx, gy, color, alpha);
                    }
                }
            }
            x += m.advance_width;
        }
    }
}

/// A small grey caption, for preview sheets.
pub fn caption(pic: &mut Picture, text: &str, x: usize, y: usize) {
    let style = MonoTextStyle::new(&ascii::FONT_7X13, Rgb888::new(200, 200, 200));
    let Ok(_) = Text::new(text, Point::new(x as i32, y as i32 + 10), style).draw(pic);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::NEUTRAL;

    fn view(label: &str, icon: Option<std::path::PathBuf>, pulse: Option<[u8; 3]>, glow: u8) -> TileView {
        TileView { label: label.into(), state: State::Plain, look: NEUTRAL, gauge: None, detail: None, icon, pulse, glow }
    }

    #[test]
    fn icons_fill_a_key_without_a_label() {
        let path = std::env::temp_dir().join("sc-draw-icon.png");
        let mut pic = Picture::new(4, 4, [10, 200, 30]);
        pic.blend(0, 0, [10, 200, 30], 1.0);
        pic.save_png(path.to_str().unwrap()).unwrap();
        let drawn = tile(&view("", Some(path.clone()), None, 0), &mut Fonts::default());
        assert_eq!(drawn.pixels[45 * 90 + 45], [10, 200, 30]);
        // With a label the icon sits higher and smaller, so the middle bottom is free.
        let drawn = tile(&view("Discord", Some(path), None, 0), &mut Fonts::default());
        assert_eq!(drawn.pixels[30 * 90 + 45], [10, 200, 30]);
        // A missing file falls back to the plain label.
        let missing = tile(&view("", Some("nope.png".into()), None, 0), &mut Fonts::default());
        assert_ne!(missing.pixels[45 * 90 + 45], [10, 200, 30]);
    }

    #[test]
    fn icon_keys_keep_their_shield_bar() {
        let path = std::env::temp_dir().join("sc-draw-icon-gauge.png");
        Picture::new(4, 4, [10, 200, 30]).save_png(path.to_str().unwrap()).unwrap();
        let mut v = view("", Some(path), None, 0);
        v.gauge = Some(0.1);
        let drawn = tile(&v, &mut Fonts::default());
        assert_eq!(drawn.pixels[73 * 90 + 18], RED);
    }

    #[test]
    fn pulsing_keys_get_redder_as_they_glow() {
        let red = [214, 28, 28];
        let dim = tile(&view("Helmet", None, Some(red), 0), &mut Fonts::default());
        let bright = tile(&view("Helmet", None, Some(red), 255), &mut Fonts::default());
        let plain = tile(&view("Helmet", None, None, 0), &mut Fonts::default());
        let at = |p: &Picture| p.pixels[12 * 90 + 12][0];
        assert!(at(&plain) < at(&dim) && at(&dim) < at(&bright));
    }
}
