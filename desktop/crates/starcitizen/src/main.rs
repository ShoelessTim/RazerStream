use deck::{Command, Deck, Event, TILE_COUNT};
use starcitizen::draw::{self, Fonts, Picture};
use starcitizen::engine::{Engine, PanelView, Presses, State, StripView, TileView};
use starcitizen::layout::Layout;
use starcitizen::looks::{self, MAKERS};
use starcitizen::{alerts, feed, output::System, pages::Pages, volume};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

const USAGE: &str = "\
rstream-starcitizen run [--for SECONDS] [--events] [--layout FILE] [--feed FILE]
                                                        drive every deck plugged in; --events logs every press
rstream-starcitizen check [--layout FILE]               load a layout and report mistakes
rstream-starcitizen preview PNG [--page NAME] [--layout FILE]   draw every ship look; no deck needed
rstream-starcitizen volume [APP STEP]                   list app volumes, or move one by STEP percent
rstream-starcitizen alert NAME                          try one spoken alert from alerts.json, such as missile

Unofficial; not affiliated with or endorsed by Cloud Imperium Games.
Close the Logitech/Loupedeck software first: only one program can hold the deck.";

const FEED_EVERY: Duration = Duration::from_millis(250);
/// How often to look for a deck that was just plugged in.
const LOOK_EVERY: Duration = Duration::from_secs(2);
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
        Some("alert") => {
            let name = args.get(1).ok_or(USAGE)?;
            let config = alerts_config()?.ok_or("there is no alerts.json next to layout.json")?;
            let command = config.commands.get(name).and_then(|l| l.pick(None, alerts::roll())).ok_or(format!("alerts.json has no command for {name}"))?;
            if !alerts::speak(&config.voiceattack, command)? {
                return Err("VoiceAttack is not running".into());
            }
            println!("asked VoiceAttack for \"{command}\"");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// alerts.json from the folders layout.json is looked for in. None: there is
/// no such file, so nothing is spoken.
fn alerts_config() -> Result<Option<alerts::Config>, String> {
    let files = default_layouts().into_iter().map(|p| p.with_file_name("alerts.json"));
    let Some(path) = files.into_iter().find(|p| p.exists()) else { return Ok(None) };
    let wrong = |e: String| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(&path).map_err(|e| wrong(e.to_string()))?;
    alerts::Config::parse(&text).map(Some).map_err(wrong)
}

fn load_layout(path: &Path) -> Result<Layout, String> {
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
    [home.map(|h| h.join("Desktop").join("RazerStream Deck")), own_folder()].into_iter().flatten().map(|d| d.join("layout.json")).collect()
}

fn own_folder() -> Option<PathBuf> {
    match std::env::var_os("LOCALAPPDATA") {
        Some(local) => Some(PathBuf::from(local).join("RazerStream")),
        None => std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/RazerStream")),
    }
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
    match (alerts_config(), &feed) {
        (Ok(Some(config)), Some(feed)) => {
            let feed = feed.clone();
            say!("spoken alerts are on: {}", config.commands.keys().cloned().collect::<Vec<_>>().join(", "));
            std::thread::spawn(move || alerts::run(&config, &feed, FEED_EVERY, |line| say!("{line}")));
        }
        (Err(e), _) => say!("spoken alerts are off: {e}"),
        _ => {}
    }
    let shared = Arc::new(Shared {
        file,
        feed,
        options,
        pages: Mutex::new(Pages::load(own_folder().map(|d| d.join("decks.json")))),
        mix: Mutex::new((None, volume::Mix::default())),
    });
    let presses: Arc<Mutex<Presses>> = Arc::default();
    // One thread for each deck: a slow one never holds up the rest.
    let mut running: Vec<(String, JoinHandle<()>)> = Vec::new();
    // The deck that follows the game: the first one found.
    let mut leader = None;
    let mut trouble = String::new();
    while !options.stop.is_some_and(|t| Instant::now() >= t) {
        running.retain(|(_, thread)| !thread.is_finished());
        let (found, problem) = match deck::find_all() {
            Ok(found) if found.is_empty() => (found, "no Stream Controller found; waiting for one".to_owned()),
            Ok(found) => (found, String::new()),
            Err(e) => (Vec::new(), format!("could not look for decks: {e}")),
        };
        if trouble != problem && !problem.is_empty() {
            say!("{problem}");
        }
        trouble = problem;
        for deck in found {
            if running.iter().any(|(port, _)| *port == deck.port) {
                continue;
            }
            let follows = leader.get_or_insert_with(|| deck.id.clone()) == &deck.id;
            // A layout saved since the start is the one to use.
            let layout = shared.file.as_deref().and_then(|f| load_layout(f).ok()).unwrap_or_else(|| layout.clone());
            let page = locked(&shared.pages).open(&deck.id, &layout);
            let mut engine = Engine::sharing(layout, Arc::clone(&presses), follows);
            engine.show_page(&page)?;
            let (shared, port) = (Arc::clone(&shared), deck.port.clone());
            let thread = std::thread::spawn(move || {
                let id = deck.id;
                match Deck::connect_to(&deck.port) {
                    Ok(open) => {
                        say!("deck {id} connected on {}, page {page}", deck.port);
                        if let Err(e) = drive(open, &id, &mut engine, &shared) {
                            say!("deck {id} lost: {e}");
                        }
                    }
                    Err(e) => say!("deck {id}: {e}; is other deck software still running? trying again"),
                }
            });
            running.push((port, thread));
        }
        let left = options.stop.map_or(LOOK_EVERY, |t| t.saturating_duration_since(Instant::now()));
        std::thread::sleep(LOOK_EVERY.min(left));
    }
    for (_, thread) in running {
        let _ = thread.join();
    }
    say!("stopped");
    Ok(())
}

/// What every deck's thread uses.
struct Shared {
    file: Option<PathBuf>,
    feed: Option<PathBuf>,
    options: RunOptions,
    pages: Mutex<Pages>,
    /// The latest volumes and when they were read.
    mix: Mutex<(Option<Instant>, volume::Mix)>,
}

impl Shared {
    /// The volumes, read once for all the decks. `fresh` reads them again now.
    fn mix(&self, fresh: bool) -> volume::Mix {
        let mut mix = locked(&self.mix);
        if fresh || mix.0.is_none_or(|t| t.elapsed() >= MIX_EVERY) {
            *mix = (Some(Instant::now()), volume::mix());
        }
        mix.1.clone()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default, PartialEq)]
struct Shown {
    tiles: Vec<Option<TileView>>,
    strips: Vec<StripView>,
    lights: Vec<(u8, [u8; 3])>,
    panel: Option<PanelView>,
}

fn drive<P: std::io::Read + std::io::Write>(
    mut deck: Deck<P>,
    id: &str,
    engine: &mut Engine,
    shared: &Shared,
) -> std::io::Result<()> {
    let (file, feed, options) = (shared.file.as_deref(), shared.feed.as_deref(), shared.options);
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
        let mut turned = false;
        for event in deck.poll()? {
            if options.events {
                say!("{:6.1}s deck {id} {event:?} on page {}", started.elapsed().as_secs_f32(), engine.page());
            }
            // A short tap on every touch. Buttons and dials click by themselves.
            if matches!(event, Event::TouchStart { .. }) {
                deck.send(&Command::Vibrate(0x01))?;
            }
            engine.handle(&event, &mut System);
            turned |= matches!(event, Event::Knob { .. } | Event::Button { .. });
        }
        if turned || Instant::now() >= next_mix {
            engine.set_mix(shared.mix(turned));
            next_mix = Instant::now() + MIX_EVERY;
        }
        // A saved layout takes over at once; a broken one is reported and skipped.
        let stamp = file.and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
        if stamp != layout_stamp {
            if layout_stamp.is_some() {
                match file.map(load_layout) {
                    Some(Ok(l)) => {
                        engine.set_layout(l);
                        fonts.forget_pictures();
                        first = true;
                        say!("deck {id}: layout reloaded");
                    }
                    Some(Err(e)) => say!("deck {id}: layout not reloaded: {e}"),
                    None => {}
                }
            }
            layout_stamp = stamp;
        }
        if let (Some(path), true) = (feed, Instant::now() >= next_read) {
            engine.set_seen(feed::look(path, SystemTime::now()), Instant::now());
            next_read = Instant::now() + FEED_EVERY;
        }
        locked(&shared.pages).set(id, engine.page());
        engine.animate(started.elapsed());
        let glow = draw::glow(started.elapsed().as_millis());
        let now = Shown {
            tiles: (0..TILE_COUNT)
                .map(|i| engine.tile(i).map(|t| TileView { glow: if t.pulse.is_some() { glow } else { 0 }, ..t }))
                .collect(),
            strips: vec![engine.strip(false), engine.strip(true)],
            lights: engine.button_lights(started.elapsed().as_millis() / 400 % 2 == 0),
            panel: engine.panel(),
        };
        // A panel that appears, moves or goes redraws every key, so nothing
        // of the old picture is left behind.
        let block = |p: &Option<PanelView>| p.as_ref().map(|p| p.rect);
        let reshaped = block(&shown.panel) != block(&now.panel);
        let under = |i: usize| {
            now.panel.as_ref().is_some_and(|p| {
                let (x, y, w, h) = p.rect;
                (x..x + w).contains(&(i % 4)) && (y..y + h).contains(&(i / 4))
            })
        };
        for (i, tile) in now.tiles.iter().enumerate() {
            if under(i) {
                continue;
            }
            if first || reshaped || shown.tiles[i] != *tile {
                let pic = tile.as_ref().map_or_else(|| Picture::new(90, 90, [0; 3]), |t| draw::tile(t, &mut fonts));
                deck.send(&Command::TileImage { tile: i, rgb565: pic.rgb565() })?;
            }
        }
        if let Some(panel) = now.panel.as_ref().filter(|p| first || reshaped || shown.panel.as_ref() != Some(p)) {
            let pic = draw::panel(panel, &mut fonts);
            let (x, y, _, _) = panel.rect;
            let (width, height) = (pic.width, pic.height);
            deck.send(&Command::Image { x: 60 + x * 90, y: y * 90, width, height, rgb565: pic.rgb565() })?;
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
        if let Some(mut panel) = engine.panel() {
            panel.look = *look;
            panel.seconds = panel.seconds.or(Some(754));
            let (x, y, _, _) = panel.rect;
            screen.paste(&draw::panel(&panel, &mut fonts), 60 + x * 90, y * 90);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Read, Write};

    /// A pretend deck: it answers the handshake, presses one round button and
    /// keeps what it was sent.
    struct Pretend {
        reads: Vec<Vec<u8>>,
        sent: Arc<Mutex<Vec<u8>>>,
    }

    impl Read for Pretend {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let Some(bytes) = self.reads.pop() else {
                std::thread::sleep(Duration::from_millis(20));
                return Err(io::ErrorKind::TimedOut.into());
            };
            buf[..bytes.len()].copy_from_slice(&bytes);
            Ok(bytes.len())
        }
    }

    impl Write for Pretend {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            locked(&self.sent).extend(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn six_decks_run_at_once_each_on_its_own_page() {
        let layout = Layout::parse(include_str!("../layouts/tim.json")).unwrap();
        let shared = Shared {
            file: None,
            feed: None,
            options: RunOptions { stop: Some(Instant::now() + Duration::from_secs(3)), events: false },
            pages: Mutex::new(Pages::load(None)),
            mix: Mutex::new((None, volume::Mix::default())),
        };
        let presses: Arc<Mutex<Presses>> = Arc::default();
        let names = ["a", "b", "c", "d", "e", "f"];
        let pages: Vec<(String, usize)> = std::thread::scope(|s| {
            let opened = names.map(|id| (id, locked(&shared.pages).open(id, &layout)));
            let threads = opened.map(|(id, page)| {
                let mut engine = Engine::sharing(layout.clone(), Arc::clone(&presses), id == "a");
                engine.show_page(&page).unwrap();
                let shared = &shared;
                s.spawn(move || {
                    let sent = Arc::default();
                    // Deck a also presses round button 4, for On Foot.
                    let press = vec![0x82, 5, 5, 0, 0, 10, 0];
                    let mut reads = vec![b"HTTP/1.1 101\r\n\r\n".to_vec()];
                    if id == "a" {
                        reads.insert(0, press);
                    }
                    let deck = Deck::open(Pretend { reads, sent: Arc::clone(&sent) }).unwrap();
                    drive(deck, id, &mut engine, shared).unwrap();
                    let bytes = locked(&sent).len();
                    (engine.page().to_owned(), bytes)
                })
            });
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let shown: Vec<&str> = pages.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(shown, ["On Foot", "Mining", "Cargo", "On Foot", "Targeting", "Flight"]);
        // Every deck got all twelve keys, 16,200 bytes each, in the time one takes.
        assert!(pages.iter().all(|(_, bytes)| *bytes > 12 * 16_200), "{pages:?}");
    }
}
