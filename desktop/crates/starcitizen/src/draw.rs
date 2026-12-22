//! Pictures of keys and dial labels in a ship maker's look.

use crate::engine::{State, StripView, TileView};
use crate::icons;
use crate::looks::{Frame, Look};
use embedded_graphics::{
    mono_font::{ascii, MonoTextStyle},
    pixelcolor::Rgb888,
    prelude::*,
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

/// Loads each look's typeface once; a missing one falls back to a built-in font.
#[derive(Default)]
pub struct Fonts(HashMap<&'static str, Option<fontdue::Font>>);

impl Fonts {
    fn get(&mut self, look: &Look) -> Option<&fontdue::Font> {
        self.0.entry(look.name).or_insert_with(|| look.fonts.iter().find_map(|f| load_font(f))).as_ref()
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

/// The key's outline sits this far in from the edge of its 90 pixels.
const A: f32 = 3.5;
const B: f32 = 86.5;
/// Legends are engraved in this on a lit window.
const ENGRAVED: [u8; 3] = [8, 9, 10];
const BLACK: [u8; 3] = [0; 3];
/// Full brightness of a lamp in a TileView.
pub const LAMP_FULL: u8 = 8;

/// How much of a pixel a shape covers, from its distance to the shape's edge.
fn cover(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

fn over(pixel: &mut [f32; 3], color: [u8; 3], alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    for i in 0..3 {
        pixel[i] = pixel[i] * (1.0 - alpha) + f32::from(color[i]) * alpha;
    }
}

fn shaded(color: [u8; 3], amount: f32) -> [u8; 3] {
    color.map(|v| (f32::from(v) * amount).round().clamp(0.0, 255.0) as u8)
}

/// An aircraft push switch in the maker's shape: a bezel, a window with the
/// icon and name, and below it a legend that lights when the system is on.
pub fn tile(view: &TileView, fonts: &mut Fonts) -> Picture {
    let look = view.look;
    let warning = view.state == State::Warning;
    let plain = view.state == State::Plain;
    let lamp = match view.state {
        State::Plain | State::Unset => 0.0,
        _ => f32::from(view.lamp.min(LAMP_FULL)) / f32::from(LAMP_FULL),
    };
    let (mut frame, mut value, mut gauge, mut back) = (look.frame_color, look.value, look.gauge, look.back);
    if warning {
        (frame, value, gauge, back) = ([255, 96, 86], WHITE, WHITE, [150, 12, 14]);
    } else if view.danger {
        gauge = [255, 70, 62];
    }
    let (bezel, ink, window) = if plain {
        (mix(back, frame, 0.6), value, mix(back, frame, 0.2))
    } else if warning {
        (mix(back, frame, lamp), WHITE, mix([92, 14, 14], [225, 36, 34], lamp))
    } else {
        (
            mix(mix(back, frame, 0.3), frame, lamp),
            mix(mix(back, value, 0.52), mix(value, WHITE, 0.25), lamp),
            mix(mix(back, frame, 0.1), mix(back, frame, 0.34), lamp),
        )
    };
    let bezel_width = match look.frame {
        Frame::Hairline => 1.6,
        Frame::Brackets => 2.6,
        _ => 3.0,
    };
    // A strip of hazard stripes takes 9.5 pixels from the top or bottom.
    let (mut top, mut bottom) = (A + bezel_width + 2.0, B - bezel_width - 2.0);
    let stripe = match look.frame {
        Frame::StripeTop => {
            top += 9.5;
            Some(top - 9.5)
        }
        Frame::StripeBottom => {
            bottom -= 9.5;
            Some(bottom + 1.5)
        }
        _ => None,
    };
    let split = view.legend.as_ref().map(|_| bottom - 20.5);
    let lower = split.unwrap_or(bottom);
    let tall = lower - top;
    let push = if view.pressed { 1.5 } else { 0.0 };

    // Where the icon, name and extras go.
    let icon = view.icon.as_deref().and_then(icons::find);
    let beside = view.detail.is_some() && icon.is_some();
    let (mut size, mut icon_y, mut name_y) = if view.gauge.is_some() {
        (28.0, top + 18.0, top + 43.0)
    } else if split.is_some() {
        (tall * 0.58, top + tall * 0.36, lower - tall * 0.17)
    } else {
        (if stripe.is_some() { 31.0 } else { 35.0 }, top + tall * 0.4, lower - tall * 0.17)
    };
    if beside {
        size = 27.0;
    }
    icon_y += push;
    name_y += push;
    let icon_x = if beside { 28.0 } else { 45.0 };
    let line = if size > 30.0 { 2.1 } else { 1.9 };

    let outline = outline(look.frame);
    let mut pic = Picture::new(90, 90, BLACK);
    for y in 0..90 {
        for x in 0..90 {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            let d = icons::polygon(&outline, p);
            let mut px = [0f32; 3];
            // The bezel, lit from above; a pressed key loses the light.
            let down = ((p.1 - A) / (B - A)).clamp(0.0, 1.0);
            let light = if view.pressed { 0.72 + 0.25 * down } else { 1.18 - 0.42 * down };
            let mut ring = (0.5 - d).min(d + bezel_width + 0.5).clamp(0.0, 1.0);
            if look.frame == Frame::Brackets {
                let near = |v: f32| !(A + 21.0..=B - 21.0).contains(&v);
                ring *= if near(p.0) && near(p.1) { 1.0 } else { 0.3 };
            }
            over(&mut px, shaded(bezel, light), ring);
            // The windows sit inside a dark gap.
            let glass = cover(d + bezel_width + 2.0);
            if let Some(from) = stripe {
                if (from..from + 8.0).contains(&p.1) {
                    let across = ((p.0 + p.1) % 12.0 - 6.0).abs();
                    over(&mut px, shaded(bezel, 0.9), glass * (3.4 - across).clamp(0.0, 1.0));
                }
            }
            let upper = glass * cover(top - p.1) * cover(p.1 - lower + if split.is_some() { 1.2 } else { 0.0 });
            let depth = ((p.1 - top) / tall).clamp(0.0, 1.0);
            let dim = if view.pressed { 0.75 } else { 1.0 };
            over(&mut px, shaded(window, (1.0 - 0.45 * depth) * dim), upper);
            let edge = cover((p.1 - top - 0.8).abs() - 0.6);
            over(&mut px, WHITE, upper * edge * if view.pressed { 0.05 } else { 0.22 });
            if let Some(split) = split {
                let legend = glass * cover(split + 1.2 - p.1) * cover(p.1 - bottom);
                let depth = ((p.1 - split) / (bottom - split)).clamp(0.0, 1.0);
                let face = mix(mix(back, frame, 0.07), gauge, lamp);
                over(&mut px, mix(mix(face, WHITE, 0.22 * lamp), mix(face, BLACK, 0.12), depth), legend);
                // Light spills up from a lit legend.
                over(&mut px, gauge, upper * (-(split - p.1).max(0.0) / 6.0).exp() * 0.42 * lamp);
            }
            if let Some(icon) = icon {
                let d = icon.distance(p, (icon_x, icon_y), size, line);
                over(&mut px, gauge, (-d.max(0.0) / 3.0).exp() * 0.45 * lamp * upper);
                over(&mut px, ink, cover(d));
            }
            if let Some(level) = view.gauge {
                let bar = cover(((p.0 - 45.0).abs() - 30.0).max((p.1 - lower + 10.0).abs() - 3.0));
                over(&mut px, bezel, bar * 0.35);
                // A red bar once a shield or the hull is nearly gone.
                let fill = if level < 0.25 && !warning { RED } else { gauge };
                if p.0 < 15.0 + 60.0 * level && (p.0 - 15.0).rem_euclid(6.0) < 4.8 {
                    over(&mut px, fill, bar);
                }
            }
            if look.frame == Frame::Rivets {
                // Slotted screw heads.
                let near = |v: f32| if v < 45.0 { 12.5 } else { 77.5 };
                let (dx, dy) = (p.0 - near(p.0), p.1 - near(p.1));
                let r = dx.hypot(dy);
                over(&mut px, mix(bezel, BLACK, 0.55), cover(r - 3.2));
                over(&mut px, bezel, cover(r - 2.5));
                over(&mut px, mix(back, BLACK, 0.5), cover((dx + dy).abs() / 1.414 - 0.6) * cover(r - 2.3));
            }
            pic.pixels[y * 90 + x] = px.map(|v| v.round() as u8);
        }
    }

    let font = fonts.get(&look);
    let narrow = matches!(look.frame, Frame::Slant | Frame::Rivets);
    let width = if narrow { 66.0 } else { 70.0 };
    if icon.is_none() {
        let middle = (top + lower) as i32 / 2 + push as i32;
        let room = if view.detail.is_some() { 14 } else { 0 };
        label(&mut pic, &view.label, ink, font, 45, middle - 20 - room / 2..middle + 20 - room / 2, 17.0);
        if let Some(detail) = &view.detail {
            one_line(&mut pic, detail, ink, font, (45.0, lower - 12.0), width, 11.0);
        }
    } else {
        one_line(&mut pic, &view.label, ink, font, (45.0, name_y), width, if split.is_some() { 12.5 } else { 14.0 });
        if let Some(detail) = &view.detail {
            one_line(&mut pic, detail, ink, font, (61.0, icon_y), 32.0, 25.0);
        }
    }
    if let (Some(legend), Some(split)) = (&view.legend, split) {
        let color = mix(mix(back, value, 0.38), ENGRAVED, (lamp * 1.6).min(1.0));
        one_line(&mut pic, legend, color, font, (45.0, (split + bottom) / 2.0 + 0.8 + push), 62.0, 15.0);
    }
    pic
}

/// One side's dials, 60 wide and 270 tall: a volume ring or a knob, and a name.
pub fn strip(view: &StripView, fonts: &mut Fonts) -> Picture {
    let look = view.look;
    let knob = icons::find("knob");
    let mut pic = Picture::new(60, 270, BLACK);
    for row in 0..3 {
        let Some(name) = &view.labels[row] else { continue };
        let top = row * 90;
        let centre = (30.0, top as f32 + 36.0);
        for y in top..top + 90 {
            for x in 0..60 {
                let p = (x as f32 + 0.5, y as f32 + 0.5);
                let mut px = [0f32; 3];
                if row > 0 {
                    let line = ((p.0 - 30.0).abs() - 20.0).max((p.1 - top as f32).abs() - 0.5);
                    over(&mut px, mix(look.back, look.frame_color, 0.35), cover(line));
                }
                if view.values[row].is_some() {
                    let (dx, dy) = (p.0 - centre.0, p.1 - centre.1);
                    let ring = cover((dx.hypot(dy) - 23.0).abs() - 2.2);
                    // The ring runs clockwise from lower left to lower right.
                    let turn = (dy.atan2(dx).to_degrees() - 135.0).rem_euclid(360.0);
                    if turn <= 270.0 {
                        over(&mut px, mix(look.back, look.frame_color, 0.3), ring);
                    }
                    if view.levels[row].is_some_and(|level| level > 0.0 && turn <= 270.0 * level) {
                        over(&mut px, look.gauge, ring);
                    }
                } else if let Some(knob) = knob {
                    let ink = mix(look.back, look.frame_color, 0.8);
                    over(&mut px, ink, cover(knob.distance(p, centre, 34.0, 2.0)));
                }
                pic.pixels[y * 60 + x] = px.map(|v| v.round() as u8);
            }
        }
        let font = fonts.get(&look);
        if let Some(value) = &view.values[row] {
            one_line(&mut pic, value, mix(look.value, WHITE, 0.2), font, centre, 34.0, 16.0);
        }
        one_line(&mut pic, name, mix(look.back, look.value, 0.9), font, (30.0, top as f32 + 72.0), 56.0, 13.0);
    }
    pic
}

/// The key's shape for each kind of frame; the last point repeats the first.
fn outline(frame: Frame) -> Vec<(f32, f32)> {
    let mut points = match frame {
        Frame::Chamfer(k) => {
            let k = k as f32;
            vec![(A + k, A), (B, A), (B, B - k), (B - k, B), (A, B), (A, A + k)]
        }
        Frame::ChamferOther(k) => {
            let k = k as f32;
            vec![(A, A), (B - k, A), (B, A + k), (B, B), (A + k, B), (A, B - k)]
        }
        Frame::AllCorners(k) => {
            let k = k as f32;
            vec![(A + k, A), (B - k, A), (B, A + k), (B, B - k), (B - k, B), (A + k, B), (A, B - k), (A, A + k)]
        }
        Frame::Slant => vec![(A + 8.0, A), (B, A), (B - 8.0, B), (A, B)],
        Frame::Notches => vec![
            (A, A),
            (56.0, A),
            (60.0, A + 4.0),
            (76.0, A + 4.0),
            (80.0, A),
            (B, A),
            (B, B),
            (32.0, B),
            (29.5, B - 2.5),
            (14.5, B - 2.5),
            (12.0, B),
            (A, B),
        ],
        Frame::Rounded(r) => {
            let r = r as f32;
            let corners = [(B - r, A + r, 270f32), (B - r, B - r, 0.0), (A + r, B - r, 90.0), (A + r, A + r, 180.0)];
            corners
                .into_iter()
                .flat_map(|(x, y, from)| {
                    (0..=6).map(move |i| {
                        let a = (from + 15.0 * i as f32).to_radians();
                        (x + r * a.cos(), y + r * a.sin())
                    })
                })
                .collect()
        }
        _ => vec![(A, A), (B, A), (B, B), (A, B)],
    };
    points.push(points[0]);
    points
}

/// Text on one line, centred on a point and shrunk to fit `width`.
fn one_line(
    pic: &mut Picture,
    text: &str,
    color: [u8; 3],
    font: Option<&fontdue::Font>,
    centre: (f32, f32),
    width: f32,
    largest: f32,
) {
    let Some(font) = font else {
        let style = MonoTextStyle::new(&ascii::FONT_6X10, c(color));
        let at = Point::new(centre.0 as i32, centre.1 as i32 + 3);
        let Ok(_) = Text::with_alignment(text, at, style, Alignment::Center).draw(pic);
        return;
    };
    let mut px = largest;
    while px > 8.0 && measure(font, text, px) > width {
        px -= 0.5;
    }
    // Capitals are about 0.7 of the size, so half of that centres them.
    write_line(pic, text, color, font, centre.0, centre.1 + px * 0.35, px);
}

fn measure(font: &fontdue::Font, text: &str, px: f32) -> f32 {
    text.chars().map(|ch| font.metrics(ch, px).advance_width).sum()
}

fn write_line(pic: &mut Picture, text: &str, color: [u8; 3], font: &fontdue::Font, centre_x: f32, baseline: f32, px: f32) {
    let mut x = centre_x - measure(font, text, px) / 2.0;
    for ch in text.chars() {
        let (m, bitmap) = font.rasterize(ch, px);
        for row in 0..m.height {
            for col in 0..m.width {
                let alpha = f32::from(bitmap[row * m.width + col]) / 255.0;
                if alpha > 0.0 {
                    let gx = (x + m.xmin as f32).round() as i32 + col as i32;
                    let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32 + row as i32;
                    pic.blend(gx, gy, color, alpha);
                }
            }
        }
        x += m.advance_width;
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
    let mut px = largest;
    while px > 9.0 && lines.iter().any(|l| measure(font, l, px) > width) {
        px -= 0.5;
    }
    let line_height = px * 1.15;
    let top = mid as f32 - line_height * lines.len() as f32 / 2.0;
    for (i, line) in lines.iter().enumerate() {
        write_line(pic, line, color, font, centre_x as f32, top + line_height * (i as f32 + 0.8), px);
    }
}

/// A small grey caption, for preview sheets.
pub fn caption(pic: &mut Picture, text: &str, x: usize, y: usize) {
    let style = MonoTextStyle::new(&ascii::FONT_7X13, Rgb888::new(200, 200, 200));
    let Ok(_) = Text::new(text, Point::new(x as i32, y as i32 + 10), style).draw(pic);
}
