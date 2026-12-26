mod canvas;

use canvas::Canvas;
use deck::{Command, Deck, TILE_COLUMNS, TILE_COUNT, TILE_SIZE};
use games::{elite, Page};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::io::Write;
use std::time::{Duration, Instant};

const USAGE: &str = "\
rstream-desktop monitor [seconds]       print every press, turn and touch; stop after seconds
rstream-desktop elite [folder]          show Elite Dangerous on the deck
rstream-desktop preview <png> [folder]  draw the Elite page to a picture; no deck needed";

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["monitor"] => monitor(None),
        ["monitor", seconds] => monitor(Some(Duration::from_secs(seconds.parse()?))),
        ["elite"] => show_elite(&default_folder()?),
        ["elite", folder] => show_elite(Path::new(folder)),
        ["preview", png] => preview(png, &default_folder()?),
        ["preview", png, folder] => preview(png, Path::new(folder)),
        _ => Err(USAGE.into()),
    }
}

fn default_folder() -> Result<PathBuf, &'static str> {
    elite::default_folder().ok_or("cannot find your home folder; pass the Elite folder instead")
}

/// Every line is flushed at once, so a log survives the program being killed.
fn monitor(time: Option<Duration>) -> Result<(), Box<dyn Error>> {
    let mut deck = Deck::connect()?;
    deck.send(&Command::Version)?;
    let started = Instant::now();
    let mut out = std::io::stdout();
    match time {
        Some(t) => writeln!(out, "connected; stopping after {} s", t.as_secs())?,
        None => writeln!(out, "connected; Ctrl+C to stop")?,
    }
    out.flush()?;
    while time.is_none_or(|t| started.elapsed() < t) {
        for event in deck.poll()? {
            let at = started.elapsed().as_secs_f32();
            match event.tile() {
                Some(tile) => writeln!(out, "{at:6.1}s {event:?} on tile {}", tile + 1)?,
                None => writeln!(out, "{at:6.1}s {event:?}")?,
            }
            out.flush()?;
        }
    }
    writeln!(out, "stopped")?;
    Ok(())
}

/// Runs until stopped, reconnecting whenever the deck is unplugged.
fn show_elite(folder: &Path) -> Result<(), Box<dyn Error>> {
    println!("watching {}", folder.display());
    loop {
        if let Err(e) = Deck::connect().and_then(|deck| drive(deck, folder)) {
            println!("{e}; trying again");
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn drive<P: std::io::Read + std::io::Write>(mut deck: Deck<P>, folder: &Path) -> std::io::Result<()> {
    deck.send(&Command::Brightness(8))?;
    for tile in 0..TILE_COUNT {
        deck.send(&Command::TileImage { tile, rgb565: Canvas::blank().rgb565() })?;
    }
    let mut shown: Option<Page> = None;
    loop {
        deck.poll()?;
        let Some(status) = elite::read(folder) else { continue };
        let page = status.page();
        // Redrawing only what changed keeps the deck's slow link clear.
        for tile in 0..TILE_COUNT {
            let next = page.as_ref().map(|p| &p[tile]);
            if next != shown.as_ref().map(|p| &p[tile]) {
                let image = next.map_or_else(Canvas::blank, Canvas::tile);
                deck.send(&Command::TileImage { tile, rgb565: image.rgb565() })?;
            }
        }
        shown = page;
    }
}

fn preview(png: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let status = elite::read(folder).ok_or("no readable Status.json in that folder")?;
    let page = status.page().ok_or("the pilot is not in a ship, so the deck would be blank")?;
    let tiles = page.each_ref().map(Canvas::tile);
    let (width, height) = (TILE_COLUMNS * TILE_SIZE, TILE_COUNT / TILE_COLUMNS * TILE_SIZE);
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|i| {
            let (x, y) = (i % width, i / width);
            tiles[y / TILE_SIZE * TILE_COLUMNS + x / TILE_SIZE].rgb888(x % TILE_SIZE, y % TILE_SIZE)
        })
        .collect();
    let mut encoder = png::Encoder::new(std::fs::File::create(png)?, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header()?.write_image_data(&pixels)?;
    println!("wrote {png}");
    Ok(())
}
