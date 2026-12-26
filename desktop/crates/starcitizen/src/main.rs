use deck::{Command, Deck, Event, TILE_COUNT};
use starcitizen::draw::{self, Fonts, Picture};
use starcitizen::engine::{Engine, State, StripView, TileView};
use starcitizen::layout::Layout;
use starcitizen::looks::{self, MAKERS};
use starcitizen::{feed, output::System, volume};
use std::error::Error;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const USAGE: &str = "\
rstream-starcitizen run [--for SECONDS] [--events] [--layout FILE] [--feed FILE]
                                                        drive the deck; --events logs every press
rstream-starcitizen check [--layout FILE]               load a layout and report mistakes
rstream-starcitizen preview PNG [--page NAME] [--layout FILE]   draw every ship look; no deck needed
rstream-starcitizen volume [APP STEP]                   list app volumes, or move one by STEP percent

Unofficial; not affiliated with or endorsed by Cloud Imperium Games.
Close the Logitech/Loupedeck software first: only one program can hold the deck.";

const FEED_EVERY: Duration = Duration::from_millis(250);
/// Volumes also change outside the deck, so they are read on a timer too.
const MIX_EVERY: Duration = Duration::from_millis(500);

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    // A layout named on the command line, else the first layout.json found in
    // the usual folders, else the one built in.
    let file = option("--layout").map(PathBuf::from).or_else(|| default_layouts().into_iter().find(|p| p.exists()));
    let layout = match &file {
        Some(path) => load_layout(path)?,
        None => Layout::parse(include_str!("../layouts/tim.json"))?,
    };
    match args.first().map(String::as_str) {
        Some("run") => {
            let stop = option("--for").map(|s| s.parse().map(Duration::from_secs)).transpose()?;
            let options = RunOptions { stop: stop.map(|d| Instant::now() + d), events: args.iter().any(|a| a == "--events") };
            run(layout, file, option("--feed").map(PathBuf::from).or_else(default_feed), options)
        }
        Some("check") => {
            println!("layout is fine: {} pages", layout.pages.len());
            Ok(())
        }
        Some("preview") => preview(layout, args.get(1).ok_or(USAGE)?, option("--page")),
        Some("volume") => {
            if let Some(app) = args.get(1) {
                let step = args.get(2).ok_or(USAGE)?.parse()?;
                volume::change(app, step)?.ok_or(format!("{app} has made no sound yet"))?;
            }
            if let Ok((level, muted)) = volume::master() {
                println!("{:3.0}%  the whole PC{}", level * 100.0, if muted { ", muted" } else { "" });
            }
            for s in volume::sessions()? {
                println!("{:3.0}%  {}", s.volume * 100.0, s.app);
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn load_layout(path: &std::path::Path) -> Result<Layout, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut l = Layout::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    l.base = path.parent().map(PathBuf::from);
    Ok(l)
}

/// Where layout.json is looked for, first match wins: "RazerStream Deck" on
/// the Desktop, which the Mac editor saves into and which syncs between
/// machines, then the app's own folder (%LOCALAPPDATA%\RazerStream on
/// Windows, ~/Library/Application Support/RazerStream on a Mac).
fn default_layouts() -> Vec<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    let own = match std::env::var_os("LOCALAPPDATA") {
        Some(local) => Some(PathBuf::from(local).join("RazerStream")),
        None => home.as_ref().map(|h| h.join("Library/Application Support/RazerStream")),
    };
    [home.map(|h| h.join("Desktop").join("RazerStream Deck")), own].into_iter().flatten().map(|d| d.join("layout.json")).collect()
}

/// Where Tim's telemetry feed writes on his PC.
fn default_feed() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join("Tools/Watcher/telemetry/live.json"))
}

#[derive(Clone, Copy)]
struct RunOptions {
    /// Stop cleanly at this time, for tests.
    stop: Option<Instant>,
    events: bool,
}

/// Prints a line and flushes it, so a log survives the program being killed.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = writeln!(out, $($t)*);
        let _ = out.flush();
    }};
}

fn run(layout: Layout, file: Option<PathBuf>, feed: Option<PathBuf>, options: RunOptions) -> Result<(), Box<dyn Error>> {
    if let Some(f) = &file {
        say!("layout from {}; saving it again reloads it", f.display());
    }
    match &feed {
        Some(f) => say!("reading ship state from {}", f.display()),
        None => say!("no feed file; keys will count presses"),
    }
    let mut engine = Engine::new(layout);
    let done = || options.stop.is_some_and(|t| Instant::now() >= t);
    while !done() {
        match Deck::connect() {
            Ok(deck) => {
                say!("deck connected");
                match drive(deck, &mut engine, file.as_deref(), feed.as_deref(), options) {
                    Ok(()) => break,
                    Err(e) => say!("deck lost: {e}"),
                }
            }
            Err(e) => say!("{e}; is other deck software still running? trying again"),
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    say!("stopped");
    Ok(())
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
    file: Option<&std::path::Path>,
    feed: Option<&std::path::Path>,
    options: RunOptions,
) -> std::io::Result<()> {
    deck.send(&Command::Brightness(8))?;
    let mut fonts = Fonts::default();
    // Nothing has been drawn on a fresh connection, so draw everything once.
    let mut shown = Shown { tiles: vec![None; TILE_COUNT], ..Default::default() };
    let mut first = true;
    let mut next_read = Instant::now();
    let mut next_mix = Instant::now();
    let mut layout_stamp = file.and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
    let started = Instant::now();
    loop {
        if options.stop.is_some_and(|t| Instant::now() >= t) {
            return Ok(());
        }
        for event in deck.poll()? {
            if options.events {
                say!("{:6.1}s {event:?} on page {}", started.elapsed().as_secs_f32(), engine.page());
            }
            // A short tap when a key on the screen is touched; the round buttons
            // and dials click by themselves, so they don't buzz.
            if matches!(event, Event::TouchStart { .. }) {
                deck.send(&Command::Vibrate(0x01))?;
            }
            engine.handle(&event, &mut System);
            next_mix = Instant::now();
        }
        if Instant::now() >= next_mix {
            engine.set_mix(volume::mix());
            next_mix = Instant::now() + MIX_EVERY;
        }
        // A saved layout takes over at once; a broken one is reported and skipped.
        let stamp = file.and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
        if stamp != layout_stamp {
            if layout_stamp.is_some() {
                match file.map(load_layout) {
                    Some(Ok(l)) => {
                        engine.set_layout(l);
                        first = true;
                        say!("layout reloaded");
                    }
                    Some(Err(e)) => say!("layout not reloaded: {e}"),
                    None => {}
                }
            }
            layout_stamp = stamp;
        }
        if let (Some(path), true) = (feed, Instant::now() >= next_read) {
            engine.set_seen(feed::look(path, SystemTime::now()), Instant::now());
            next_read = Instant::now() + FEED_EVERY;
        }
        engine.animate(started.elapsed());
        // Pulsing keys breathe once every 1.2 s, in 8 steps each way.
        let phase = started.elapsed().as_millis() % 1200;
        let step = (if phase < 600 { phase } else { 1200 - phase }) * 8 / 600;
        let glow = (step * 255 / 8) as u8;
        let now = Shown {
            tiles: (0..TILE_COUNT)
                .map(|i| engine.tile(i).map(|t| TileView { glow: if t.pulse.is_some() { glow } else { 0 }, ..t }))
                .collect(),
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
    // Sample volumes, so the preview shows the readings.
    let apps = ["StarCitizen.exe", "Discord.exe"].map(|a| volume::Session { app: a.to_owned(), volume: 0.24 });
    engine.set_mix(volume::Mix { master: Some((1.0, false)), apps: apps.to_vec() });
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
            view.lamp = if matches!(view.state, State::On | State::Warning) { draw::LAMP_FULL } else { 0 };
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
