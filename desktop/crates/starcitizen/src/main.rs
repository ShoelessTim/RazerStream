use deck::{Command, Deck, TILE_COUNT};
use starcitizen::draw::{self, Fonts, Picture};
use starcitizen::engine::{Engine, State, StripView, TileView};
use starcitizen::layout::Layout;
use starcitizen::looks::{self, MAKERS};
use starcitizen::{feed, output::System};
use std::error::Error;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const USAGE: &str = "\
rstream-starcitizen run [--layout FILE] [--feed FILE]   drive the deck
rstream-starcitizen check [--layout FILE]               load a layout and report mistakes
rstream-starcitizen preview PNG [--page NAME] [--layout FILE]   draw every ship look; no deck needed

Unofficial; not affiliated with or endorsed by Cloud Imperium Games.
Close the Logitech/Loupedeck software first: only one program can hold the deck.";

const FEED_EVERY: Duration = Duration::from_millis(250);

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let layout = match option("--layout") {
        Some(path) => Layout::parse(&std::fs::read_to_string(&path)?)?,
        None => Layout::parse(include_str!("../layouts/tim.json"))?,
    };
    match args.first().map(String::as_str) {
        Some("run") => run(layout, option("--feed").map(PathBuf::from).or_else(default_feed)),
        Some("check") => {
            println!("layout is fine: {} pages", layout.pages.len());
            Ok(())
        }
        Some("preview") => preview(layout, args.get(1).ok_or(USAGE)?, option("--page")),
        _ => Err(USAGE.into()),
    }
}

/// Where Tim's telemetry feed writes on his PC.
fn default_feed() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join("Tools/Watcher/telemetry/live.json"))
}

fn run(layout: Layout, feed: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    match &feed {
        Some(f) => println!("reading ship state from {}", f.display()),
        None => println!("no feed file; keys will count presses"),
    }
    let mut engine = Engine::new(layout);
    loop {
        match Deck::connect() {
            Ok(deck) => {
                println!("deck connected");
                if let Err(e) = drive(deck, &mut engine, feed.as_deref()) {
                    println!("deck lost: {e}");
                }
            }
            Err(e) => println!("{e}; is other deck software still running? trying again"),
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[derive(Default, PartialEq)]
struct Shown {
    tiles: Vec<Option<TileView>>,
    strips: Vec<StripView>,
    lights: Vec<(u8, [u8; 3])>,
}

fn drive<P: std::io::Read + std::io::Write>(
    mut deck: Deck<P>,
    engine: &mut Engine,
    feed: Option<&std::path::Path>,
) -> std::io::Result<()> {
    deck.send(&Command::Brightness(8))?;
    let mut fonts = Fonts::default();
    // Nothing has been drawn on a fresh connection, so draw everything once.
    let mut shown = Shown { tiles: vec![None; TILE_COUNT], ..Default::default() };
    let mut first = true;
    let mut next_read = Instant::now();
    let started = Instant::now();
    loop {
        for event in deck.poll()? {
            engine.handle(&event, &mut System);
        }
        if let (Some(path), true) = (feed, Instant::now() >= next_read) {
            engine.set_ship(feed::read(path, SystemTime::now()), Instant::now());
            next_read = Instant::now() + FEED_EVERY;
        }
        let now = Shown {
            tiles: (0..TILE_COUNT).map(|i| engine.tile(i)).collect(),
            strips: vec![engine.strip(false), engine.strip(true)],
            lights: engine.button_lights(started.elapsed().as_millis() / 400 % 2 == 0),
        };
        for (i, tile) in now.tiles.iter().enumerate() {
            if first || shown.tiles[i] != *tile {
                let pic = tile.as_ref().map_or_else(|| Picture::new(90, 90, [0; 3]), |t| draw::tile(t, &mut fonts));
                deck.send(&Command::TileImage { tile: i, rgb565: pic.rgb565() })?;
            }
        }
        for (side, strip) in now.strips.iter().enumerate() {
            if first || shown.strips.get(side) != Some(strip) {
                let pic = draw::strip(strip, &mut fonts);
                let x = if side == 0 { 0 } else { 420 };
                deck.send(&Command::Image { x, y: 0, width: 60, height: 270, rgb565: pic.rgb565() })?;
            }
        }
        if first || shown.lights != now.lights {
            for &(button, rgb) in &now.lights {
                deck.send(&Command::ButtonLight { button, rgb })?;
            }
        }
        shown = now;
        first = false;
    }
}

/// Every look side by side, on the Flight page with a mix of key states.
fn preview(layout: Layout, png: &str, page: Option<String>) -> Result<(), Box<dyn Error>> {
    let mut engine = Engine::new(layout);
    if let Some(page) = page {
        engine.show_page(&page)?;
    }
    let mut fonts = Fonts::default();
    let all: Vec<_> = MAKERS.iter().map(|(_, _, l)| *l).chain([looks::NEUTRAL]).collect();
    let (columns, gap) = (2, 10);
    let rows = all.len().div_ceil(columns);
    let mut sheet = Picture::new(columns * (480 + gap) + gap, rows * (270 + gap + 16) + gap, [40; 3]);
    for (n, look) in all.iter().enumerate() {
        let mut screen = Picture::new(480, 270, [0; 3]);
        for i in 0..TILE_COUNT {
            let Some(mut view) = engine.tile(i) else { continue };
            view.look = *look;
            // Sample readings, so the preview shows bars and counts.
            view.gauge = view.gauge.or(match view.label.as_str() {
                "Shield Front" => Some(0.9),
                "Shield Back" => Some(0.55),
                "Shield Left" => Some(0.2),
                "Shield Right" => Some(1.0),
                "Shield Reset" => Some(0.66),
                "Hull" => Some(0.8),
                _ => None,
            });
            if view.state == State::Unset {
                view.detail = None;
            }
            if view.label == "Decoy" || view.label == "Noise" {
                view.detail = Some(if view.label == "Decoy" { "12" } else { "6" }.to_owned());
            }
            view.state = match (i, view.state) {
                (_, _) if n == 0 && view.label == "Decoy" => State::Warning,
                (_, State::Off) if i % 3 != 0 => State::On,
                (_, s) => s,
            };
            screen.paste(&draw::tile(&view, &mut fonts), 60 + i % 4 * 90, i / 4 * 90);
        }
        for (side, x) in [(false, 0), (true, 420)] {
            let mut strip = engine.strip(side);
            strip.look = *look;
            screen.paste(&draw::strip(&strip, &mut fonts), x, 0);
        }
        let (x, y) = (gap + n % columns * (480 + gap), gap + 16 + n / columns * (270 + gap + 16));
        sheet.paste(&screen, x, y);
        draw::caption(&mut sheet, look.name, x, y - 14);
    }
    sheet.save_png(png)?;
    println!("wrote {png}");
    Ok(())
}
