//! Pictures of keys and dial labels in a ship maker's look.

use crate::engine::{PanelView, State, StripView, TileView};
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

    /// Drains the colour and half the light.
    fn grey(&mut self) {
        for p in &mut self.pixels {
            let [r, g, b] = p.map(f32::from);
            *p = [((0.3 * r + 0.59 * g + 0.11 * b) * 0.55) as u8; 3];
        }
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

    /// Forgets key pictures, so edited files are read again.
    pub fn forget_pictures(&mut self) {
        self.icons.clear();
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
/// Only lit keys are bright; the rest stay quiet, as in a dark cockpit. One
/// that cannot know its state has no colour at all.
pub fn tile(view: &TileView, fonts: &mut Fonts) -> Picture {
    let mut pic = painted(view, fonts);
    if view.state == State::Unknown {
        pic.grey();
    }
    pic
}

fn painted(view: &TileView, fonts: &mut Fonts) -> Picture {
    let look = view.look;
    let warning = view.state == State::Warning;
    let plain = view.state == State::Plain;
    let lamp = match view.state {
        State::Plain | State::Unset | State::Unknown => 0.0,
        _ => f32::from(view.lamp.min(LAMP_FULL)) / f32::from(LAMP_FULL),
    };
    let (mut frame, mut value, mut gauge, mut back) = (look.frame_color, look.value, look.gauge, look.back);
    if warning {
        (frame, value, gauge, back) = ([255, 96, 86], WHITE, WHITE, [150, 12, 14]);
    } else if view.danger {
        gauge = [255, 70, 62];
    }
    // A pulsing key breathes between a faint and a strong wash of its colour,
    // and its legend lights in that colour.
    if let Some(color) = view.pulse {
        let g = f32::from(view.glow) / 255.0;
        back = mix(back, color, 0.12 + 0.5 * g);
        frame = mix(frame, color, 0.6 + 0.4 * g);
        gauge = color;
    }
    let (bezel, ink, window) = if plain {
        (mix(back, frame, 0.34), value, mix(back, frame, 0.08))
    } else if warning {
        (mix(back, frame, lamp), WHITE, mix([92, 14, 14], [225, 36, 34], lamp))
    } else {
        (
            mix(mix(back, frame, 0.24), frame, lamp),
            mix(mix(back, value, 0.52), mix(value, WHITE, 0.25), lamp),
            mix(mix(back, frame, 0.05), mix(back, frame, 0.2), lamp),
        )
    };
    let picture = view.picture.as_deref().and_then(|p| fonts.icon(p));
    if let (Some(p), true, None) = (&picture, view.label.is_empty(), &view.legend) {
        return picture_tile(view, p, lamp, value, gauge, fonts);
    }
    let bezel_width = match look.frame {
        Frame::Hairline => 1.2,
        Frame::Brackets => 2.2,
        _ => 2.0,
    };
    let word = view.legend.as_ref().filter(|_| lamp > 0.0 || !view.quiet);
    // Hazard stripes take 6.5 pixels from the top or bottom of a lit key.
    let (mut top, mut bottom) = (A + bezel_width + 2.0, B - bezel_width - 2.0);
    let stripe = match look.frame {
        Frame::StripeTop if lamp > 0.0 && word.is_some() => {
            top += 6.5;
            Some(top - 6.5)
        }
        Frame::StripeBottom if lamp > 0.0 && word.is_some() => {
            bottom -= 6.5;
            Some(bottom + 1.5)
        }
        _ => None,
    };
    let split = word.map(|_| bottom - 20.5);
    let lower = split.unwrap_or(bottom);
    let tall = lower - top;
    let push = if view.pressed { 1.5 } else { 0.0 };

    // Where the icon, name and extras go.
    let icon = view.icon.as_deref().and_then(icons::find);
    let has_icon = icon.is_some() || picture.is_some();
    let beside = view.detail.is_some() && has_icon;
    let (mut size, mut icon_y, mut name_y) = if view.gauge.is_some() {
        (28.0, top + 18.0, top + 43.0)
    } else if split.is_some() {
        (tall * 0.58, top + tall * 0.36, lower - tall * 0.17)
    } else {
        (35.0, top + tall * 0.4, lower - tall * 0.17)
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
            let light = if view.pressed { 0.72 + 0.25 * down } else { 1.06 - 0.14 * down };
            let mut ring = (0.5 - d).min(d + bezel_width + 0.5).clamp(0.0, 1.0);
            if look.frame == Frame::Brackets {
                let near = |v: f32| !(A + 21.0..=B - 21.0).contains(&v);
                ring *= if near(p.0) && near(p.1) { 1.0 } else { 0.0 };
            }
            over(&mut px, shaded(bezel, light), ring);
            // The windows sit inside a dark gap.
            let glass = cover(d + bezel_width + 2.0);
            if let Some(from) = stripe {
                if (from..from + 5.0).contains(&p.1) {
                    let across = ((p.0 + p.1) % 12.0 - 6.0).abs();
                    over(&mut px, shaded(bezel, 0.9), glass * (3.4 - across).clamp(0.0, 1.0));
                }
            }
            let upper = glass * cover(top - p.1) * cover(p.1 - lower + if split.is_some() { 1.2 } else { 0.0 });
            let depth = ((p.1 - top) / tall).clamp(0.0, 1.0);
            let dim = if view.pressed { 0.75 } else { 1.0 };
            over(&mut px, shaded(window, (1.0 - 0.18 * depth) * dim), upper);
            if let Some(split) = split {
                let legend = glass * cover(split + 1.2 - p.1) * cover(p.1 - bottom);
                let depth = ((p.1 - split) / (bottom - split)).clamp(0.0, 1.0);
                let face = mix(mix(back, frame, 0.07), gauge, lamp);
                over(&mut px, mix(mix(face, WHITE, 0.06 * lamp), mix(face, BLACK, 0.04), depth), legend);
                // Light spills up from a lit legend.
                over(&mut px, gauge, upper * (-(split - p.1).max(0.0) / 6.0).exp() * 0.16 * lamp);
            }
            if let Some(icon) = icon {
                let d = icon.distance(p, (icon_x, icon_y), size, line);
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
                let near = |v: f32| if v < 45.0 { 10.5 } else { 79.5 };
                over(&mut px, bezel, cover((p.0 - near(p.0)).hypot(p.1 - near(p.1)) - 1.6));
            }
            pic.pixels[y * 90 + x] = px.map(|v| v.round() as u8);
        }
    }

    // A PNG sits where a drawn icon would.
    if let Some(p) = &picture {
        let top = (icon_y - size / 2.0).max(0.0).round() as usize;
        p.draw(&mut pic, icon_x.round() as usize, top, size.round() as usize);
    }

    let font = fonts.get(&look);
    let narrow = matches!(look.frame, Frame::Slant | Frame::Rivets);
    let width = if narrow { 66.0 } else { 70.0 };
    if !has_icon {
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
    if let (Some(legend), Some(split)) = (word, split) {
        let color = mix(mix(back, value, 0.38), ENGRAVED, (lamp * 1.6).min(1.0));
        one_line(&mut pic, legend, color, font, (45.0, (split + bottom) / 2.0 + 0.8 + push), 62.0, 15.0);
    }
    pic
}

/// The same hue as strong and bright as the screen can show it.
fn vivid(color: [u8; 3]) -> [u8; 3] {
    let (low, high) = (color.into_iter().min().unwrap_or(0), color.into_iter().max().unwrap_or(0));
    if low == high {
        return WHITE;
    }
    color.map(|v| (f32::from(v - low) * 255.0 / f32::from(high - low)).round() as u8)
}

/// How far a pulse is into its glow. It breathes once every 1.2 s in steps,
/// and holds the very top for 150 ms: the deck is read in 100 ms steps, so a
/// shorter flash could be missed.
pub fn glow(millis: u128) -> u8 {
    match millis % 1200 {
        525..675 => u8::MAX,
        t => ((if t < 600 { t } else { 1200 - t }) * 8 / 600 * 255 / 8) as u8,
    }
}

/// A key that is all picture. The picture is the whole design, so nothing is
/// drawn around it; a warning or a pulse washes over it instead.
fn picture_tile(view: &TileView, icon: &Icon, lamp: f32, ink: [u8; 3], bar: [u8; 3], fonts: &mut Fonts) -> Picture {
    let mut pic = Picture::new(90, 90, BLACK);
    let reading = view.gauge.is_some() || view.detail.is_some();
    // The pop: the picture on solid, bright colour, for one frame.
    if let (Some(color), true, u8::MAX) = (view.pulse, view.flash, view.glow) {
        let shape = outline(Frame::Rounded(8));
        for y in 0..90 {
            for x in 0..90 {
                let d = icons::polygon(&shape, (x as f32 + 0.5, y as f32 + 0.5));
                pic.blend(x, y, vivid(color), cover(d));
            }
        }
        icon.draw(&mut pic, 45, 3, 84);
        return pic;
    }
    if reading {
        icon.draw(&mut pic, 45, 5, 58);
    } else {
        icon.draw(&mut pic, 45, 3, 84);
    }
    let wash = match view.pulse {
        _ if view.state == State::Warning => Some((RED, 0.15 + 0.45 * lamp)),
        Some(color) => Some((color, 0.12 + 0.38 * f32::from(view.glow) / 255.0)),
        None if view.pressed => Some((WHITE, 0.14)),
        None => None,
    };
    if let Some((color, alpha)) = wash {
        let shape = outline(Frame::Rounded(8));
        for y in 0..90 {
            for x in 0..90 {
                let d = icons::polygon(&shape, (x as f32 + 0.5, y as f32 + 0.5));
                pic.blend(x, y, color, alpha * cover(d));
            }
        }
    }
    if let Some(detail) = &view.detail {
        one_line(&mut pic, detail, ink, fonts.get(&view.look), (45.0, 74.0), 70.0, 19.0);
    }
    if let Some(level) = view.gauge {
        // A red bar once a shield or the hull is nearly gone.
        let fill = if level < 0.25 && view.state != State::Warning { RED } else { bar };
        for y in 70..77 {
            for x in 16..74 {
                let on = ((x - 16) as f32) < 58.0 * level;
                pic.blend(x, y, if on { fill } else { mix(BLACK, bar, 0.22) }, 1.0);
            }
        }
    }
    pic
}

/// One side's dials, 60 wide and 270 tall, with no boxes round them. A volume
/// is a ring with its icon inside and the reading below; any other dial is
/// its icon and name.
pub fn strip(view: &StripView, fonts: &mut Fonts) -> Picture {
    let look = view.look;
    let mut pic = Picture::new(60, 270, BLACK);
    for row in 0..3 {
        let Some(name) = &view.labels[row] else { continue };
        let top = row * 90;
        let y = |v: f32| top as f32 + v;
        let icon = view.icons[row].as_deref().and_then(icons::find);
        let quiet = mix(look.back, look.value, 0.6);
        let Some(value) = &view.values[row] else {
            let Some(icon) = icon else {
                let middle = top as i32 + 45;
                label(&mut pic, name, quiet, fonts.get(&look), 30, middle - 20..middle + 20, 13.0);
                continue;
            };
            paint_icon(&mut pic, icon, mix(look.back, look.value, 0.85), (30.0, y(33.0)), 28.0, top);
            label(&mut pic, name, quiet, fonts.get(&look), 30, top as i32 + 52..top as i32 + 82, 12.0);
            continue;
        };
        let centre = (30.0, y(30.0));
        let level = view.levels[row];
        let at = |turn: f32| {
            let a = (135.0 + turn).to_radians();
            (centre.0 + RING * a.cos(), centre.1 + RING * a.sin())
        };
        for py in top..top + 90 {
            for px in 0..60 {
                let p = (px as f32 + 0.5, py as f32 + 0.5);
                let (dx, dy) = (p.0 - centre.0, p.1 - centre.1);
                // The ring runs clockwise from lower left to lower right.
                let turn = (dy.atan2(dx).to_degrees() - 135.0).rem_euclid(360.0);
                let arc = |end: f32, half: f32| {
                    let tip = |t: f32| (p.0 - at(t).0).hypot(p.1 - at(t).1);
                    let body = if turn <= end { (dx.hypot(dy) - RING).abs() } else { f32::MAX };
                    cover(body.min(tip(0.0)).min(tip(end)) - half)
                };
                let (px, py) = (px as i32, py as i32);
                pic.blend(px, py, mix(look.back, look.frame_color, 0.22), arc(270.0, 1.2));
                if let Some(level) = level.filter(|l| *l > 0.0) {
                    pic.blend(px, py, look.gauge, arc(270.0 * level.min(1.0), 2.2));
                }
            }
        }
        let ink = if level.is_some() { mix(look.value, WHITE, 0.2) } else { mix(look.back, look.value, 0.45) };
        if let Some(icon) = icon {
            paint_icon(&mut pic, icon, ink, centre, 21.0, top);
        }
        let font = fonts.get(&look);
        one_line(&mut pic, value, ink, font, (30.0, y(63.0)), 56.0, 16.0);
        one_line(&mut pic, name, quiet, font, (30.0, y(79.0)), 56.0, 10.5);
    }
    pic
}

/// Radius of a volume ring.
const RING: f32 = 22.0;

/// Draws a line icon into the 90 rows from `top` of a dial strip.
fn paint_icon(pic: &mut Picture, icon: &icons::Icon, ink: [u8; 3], centre: (f32, f32), size: f32, top: usize) {
    for y in top..top + 90 {
        for x in 0..60 {
            let d = icon.distance((x as f32 + 0.5, y as f32 + 0.5), centre, size, 1.7);
            pic.blend(x as i32, y as i32, ink, cover(d));
        }
    }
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

/// A block of keys as one picture: its title, and a big countdown while
/// there is one.
pub fn panel(view: &PanelView, fonts: &mut Fonts) -> Picture {
    let look = view.look;
    let (_, _, w, h) = view.rect;
    let (width, height) = (w * 90, h * 90);
    let mut pic = Picture::new(width, height, [0; 3]);
    let live = view.seconds.is_some();
    let edge = mix(look.back, look.frame_color, if live { 1.0 } else { 0.28 });
    for y in 3..height - 3 {
        for x in 3..width - 3 {
            let border = x < 5 || y < 5 || x >= width - 5 || y >= height - 5;
            pic.pixels[y * width + x] = if border { edge } else { look.back };
        }
    }
    let centre = (width / 2) as i32;
    let title = if live { look.value } else { mix(look.back, look.value, 0.5) };
    label(&mut pic, &view.title, title, fonts.get(&look), centre, 10..40, 20.0);
    if let Some(s) = view.seconds {
        let time = if s >= 3600 {
            format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        } else {
            format!("{}:{:02}", s / 60, s % 60)
        };
        label(&mut pic, &time, look.value, fonts.get(&look), centre, 44..height as i32 - 12, 96.0);
    }
    pic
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
        Some((a, b)) if text.len() > 7 => vec![a.to_owned(), b.to_owned()],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::NEUTRAL;

    fn view(label: &str, picture: Option<std::path::PathBuf>, pulse: Option<[u8; 3]>, glow: u8) -> TileView {
        TileView {
            label: label.into(),
            state: State::Plain,
            look: NEUTRAL,
            gauge: None,
            detail: None,
            icon: None,
            picture,
            legend: None,
            quiet: true,
            lamp: 0,
            pressed: false,
            danger: false,
            pulse,
            glow,
            flash: false,
        }
    }

    #[test]
    fn a_flash_is_one_bright_frame() {
        let path = std::env::temp_dir().join("sc-draw-icon-flash.png");
        Picture::new(4, 4, [0; 3]).save_png(path.to_str().unwrap()).unwrap();
        let mut v = view("", Some(path), Some([214, 28, 28]), glow(600));
        v.flash = true;
        // Inside the key but outside the test picture, which is only 16 wide.
        let at = |v: &TileView| tile(v, &mut Fonts::default()).pixels[45 * 90 + 84];
        assert_eq!(at(&v), [255, 0, 0]);
        v.glow = glow(500);
        assert!(at(&v)[0] < 160);
        // The top lasts 150 ms of every 1.2 s, and nothing else reaches it.
        assert_eq!((0..1200).filter(|t| glow(*t) == u8::MAX).count(), 150);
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
    fn picture_keys_have_no_frame() {
        let path = std::env::temp_dir().join("sc-draw-icon-frame.png");
        Picture::new(4, 4, [10, 200, 30]).save_png(path.to_str().unwrap()).unwrap();
        let mut v = view("", Some(path), None, 0);
        let edges = [(4, 45), (45, 4), (85, 45), (45, 85)];
        let drawn = tile(&v, &mut Fonts::default());
        assert!(edges.iter().all(|(x, y)| drawn.pixels[y * 90 + x] == BLACK));
        // A missile warning still turns the whole key red.
        v.state = State::Warning;
        v.lamp = LAMP_FULL;
        let drawn = tile(&v, &mut Fonts::default());
        assert!(drawn.pixels[45 * 90 + 6][0] > 100);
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
