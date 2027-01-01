//! Turns deck input into key presses and decides what each key shows. It is
//! one way: game state only ever changes how keys look, never what is sent.

use crate::draw::LAMP_FULL;
use crate::feed::Signal;
use crate::feed::{Mode, Seen, Ship};
use crate::keys::{Code, Stroke};
use crate::layout::{hex, is_picture, Act, Key, Layout, Pulse};
use crate::looks::{self, Look, MAKERS};
use crate::volume::Mix;
use deck::{Event, TILE_COUNT};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A brief feed dropout keeps the ship's look instead of flickering.
const LOOK_LINGERS: Duration = Duration::from_secs(5);
/// Out of the seat this long before the deck moves to the on-foot page, so a
/// short gap in the feed while flying never moves it.
const ON_FOOT_AFTER: Duration = Duration::from_secs(3);
/// How long a key stays down. Star Citizen reads its input once per frame, so
/// a press shorter than a slow frame can be missed.
const TAP: Duration = Duration::from_millis(120);
/// Between one key of a chord going down and the next, so a modifier is
/// already registered when the key arrives.
const CHORD_GAP: Duration = Duration::from_millis(60);
/// A pressed key shows its expected state at once. If the feed has not
/// answered by then, the feed's state wins again. The game sometimes sends
/// frames six seconds apart, so this is longer than that.
const WAITING: Duration = Duration::from_secs(10);

/// Where key presses go: the operating system, or a test's notebook.
pub trait Output {
    fn key(&mut self, code: Code, down: bool);
    fn wheel(&mut self, clicks: i32);
    fn app_volume(&mut self, app: &str, step: i32);
    fn pause(&mut self, time: Duration);
    /// The title of the window that has focus, for the press log.
    fn focused(&mut self) -> String {
        String::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// A key with no light, such as a held key.
    Plain,
    On,
    Off,
    Warning,
    /// No key bound yet.
    Unset,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileView {
    pub label: String,
    pub state: State,
    pub look: Look,
    /// 0 to 1, drawn as a bar.
    pub gauge: Option<f32>,
    /// A number beside the icon, or a note.
    pub detail: Option<String>,
    /// A picture from icons.txt.
    pub icon: Option<String>,
    /// A PNG file for the key, drawn in place of `icon`.
    pub picture: Option<std::path::PathBuf>,
    /// The word in the lower window.
    pub legend: Option<String>,
    /// The word only shows while the key is lit.
    pub quiet: bool,
    /// How brightly the key is lit, 0 to draw::LAMP_FULL.
    pub lamp: u8,
    /// A finger is on it.
    pub pressed: bool,
    pub danger: bool,
    /// Glowing in this colour; `glow` is how far into the glow, 0 to 255.
    pub pulse: Option<[u8; 3]>,
    pub glow: u8,
    /// The top of the glow is one frame of full, bright colour.
    pub flash: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StripView {
    pub labels: [Option<String>; 3],
    /// A volume dial's reading, under its label.
    pub values: [Option<String>; 3],
    /// The same from 0 to 1, for the ring.
    pub levels: [Option<f32>; 3],
    /// Pictures from icons.txt.
    pub icons: [Option<String>; 3],
    pub look: Look,
}

/// What is holding a key down, so the matching release lets it go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Holder {
    Touch(u8),
    Control(u8),
}

/// What has been pressed, shared by every deck, so a key shows the same state
/// whichever deck it is on.
#[derive(Debug, Default)]
pub struct Presses {
    /// Keys the feed cannot show, lit by counting presses. Kept by what the
    /// key sends, so the same switch agrees on every page that has it.
    counted: HashMap<String, bool>,
    /// Keys pressed whose state the feed has not yet confirmed, kept the same way.
    waiting: HashMap<String, Waiting>,
}

/// One deck: the page it is on and what its keys show.
pub struct Engine {
    layout: Layout,
    page: String,
    presses: Arc<Mutex<Presses>>,
    /// Whether the game may change this deck's page.
    follows: bool,
    held: HashMap<Holder, Stroke>,
    ship: Option<Ship>,
    look: Look,
    look_seen: Option<Instant>,
    mode: Option<Mode>,
    /// Right dials now doing their second job.
    switched: [bool; 3],
    /// A look picked by hand, by its place in MAKERS; the one past the end is
    /// neutral. None follows the ship.
    trying: Option<usize>,
    mix: Mix,
    /// Each key's brightness now, and the page they belong to.
    lamps: [u8; TILE_COUNT],
    lamps_page: String,
    /// The latest touch and its key. One is enough to show, and a lost
    /// release cannot leave a key stuck for long.
    touched: Option<(u8, usize)>,
    /// None until the feed has said either way.
    seated: Option<bool>,
    on_foot_since: Option<Instant>,
    /// The latest time the feed loop gave us; keys waiting on the feed use it.
    clock: Instant,
}

/// A press whose effect the feed has not shown yet.
#[derive(Debug, Clone)]
struct Waiting {
    page: String,
    index: usize,
    signal: Signal,
    /// What the feed said when the key was pressed.
    before: bool,
    /// What the key shows meanwhile: the opposite of `before`.
    expected: bool,
    since: Instant,
    label: String,
}

impl Engine {
    pub fn new(layout: Layout) -> Engine {
        Engine::sharing(layout, Arc::default(), true)
    }

    /// One deck of several. Only one of them should follow the game, or they
    /// would all turn to the same page.
    pub fn sharing(layout: Layout, presses: Arc<Mutex<Presses>>, follows: bool) -> Engine {
        let page = layout.start.clone();
        Engine {
            layout,
            page,
            presses,
            follows,
            held: HashMap::new(),
            ship: None,
            look: looks::NEUTRAL,
            look_seen: None,
            mode: None,
            switched: [false; 3],
            trying: None,
            mix: Mix::default(),
            lamps: [0; TILE_COUNT],
            lamps_page: String::new(),
            touched: None,
            seated: None,
            on_foot_since: None,
            clock: Instant::now(),
        }
    }

    /// Hold this only for one statement; it is not reentrant.
    fn presses(&self) -> MutexGuard<'_, Presses> {
        lock(&self.presses)
    }

    fn shown_look(&self) -> Look {
        match self.trying {
            Some(i) => MAKERS.get(i).map_or(looks::NEUTRAL, |(_, _, look)| *look),
            None => self.look,
        }
    }

    /// Swaps in an edited layout, staying on the same page when it still exists.
    pub fn set_layout(&mut self, layout: Layout) {
        if !layout.pages.contains_key(&self.page) {
            self.page = layout.start.clone();
        }
        self.layout = layout;
    }

    pub fn page(&self) -> &str {
        &self.page
    }

    pub fn show_page(&mut self, page: &str) -> Result<(), String> {
        if !self.layout.pages.contains_key(page) {
            return Err(format!("no page called {page:?}"));
        }
        self.page = page.to_owned();
        Ok(())
    }

    /// Takes the latest feed reading.
    pub fn set_seen(&mut self, seen: Seen, now: Instant) {
        match seen {
            Seen::Seated(ship) => {
                self.on_foot_since = None;
                self.set_ship(Some(ship), now);
            }
            Seen::OnFoot => {
                self.set_ship(None, now);
                let since = *self.on_foot_since.get_or_insert(now);
                if self.seated != Some(false) && now.duration_since(since) >= ON_FOOT_AFTER {
                    self.seated = Some(false);
                    self.mode = None;
                    self.follow("on_foot");
                }
            }
            Seen::Nothing => self.set_ship(None, now),
        }
    }

    /// Takes a ship reading; None when there is no fresh ship.
    pub fn set_ship(&mut self, ship: Option<Ship>, now: Instant) {
        self.clock = now;
        if let Some(s) = &ship {
            self.look = looks::for_ship(&s.class_name, &s.manufacturer);
            self.look_seen = Some(now);
            // Follow the game once per change, so a page picked by hand
            // afterwards stays put. A gap in the feed changes nothing.
            if self.seated != Some(true) {
                self.seated = Some(true);
                self.follow("seated");
            }
            let mode = s.mode();
            if mode != self.mode {
                if let Some(name) = mode.and_then(|m| serde_json::to_value(m).ok()).and_then(|v| v.as_str().map(str::to_owned)) {
                    self.follow(&name);
                }
                self.mode = mode;
            }
        } else if self.look_seen.is_none_or(|t| now.duration_since(t) > LOOK_LINGERS) {
            self.look = looks::NEUTRAL;
        }
        self.ship = ship;
        self.settle();
    }

    fn follow(&mut self, what: &str) {
        if let (true, Some(page)) = (self.follows, self.layout.follow.get(what)) {
            self.page = page.clone();
        }
    }

    pub fn handle(&mut self, event: &Event, out: &mut impl Output) {
        match *event {
            Event::TouchStart { touch, .. } => {
                if let Some(tile) = event.tile() {
                    self.touched = Some((touch, tile));
                    self.press_key(tile, Holder::Touch(touch), out);
                }
            }
            Event::TouchEnd { touch, .. } => {
                if self.touched.is_some_and(|(t, _)| t == touch) {
                    self.touched = None;
                }
                self.release(Holder::Touch(touch), out);
            }
            Event::Button { id, pressed } => {
                if !pressed {
                    return self.release(Holder::Control(id), out);
                }
                let holder = Holder::Control(id);
                match id {
                    4..=6 if self.has_other(id) => {
                        let on = &mut self.switched[usize::from(id - 4)];
                        *on = !*on;
                    }
                    1..=6 => {
                        if let Some(act) = self.dial(id).and_then(|d| d.press.clone()) {
                            self.run(&act, None, holder, out);
                        }
                    }
                    7..=14 => self.press_button(usize::from(id - 7), holder, out),
                    _ => {}
                }
            }
            Event::Knob { id, delta } => {
                let Some(dial) = self.dial(id) else { return };
                let act = if delta < 0 { dial.left.clone() } else { dial.right.clone() };
                let Some(act) = act else { return };
                // A fast spin is one volume change, not a queue of them.
                if let Act::AppVolume { app, step } = &act {
                    return out.app_volume(app, step * i32::from(delta).abs());
                }
                for _ in 0..delta.unsigned_abs() {
                    self.run(&act, None, Holder::Control(0), out);
                }
            }
            Event::Version(_) => {}
        }
    }

    fn dial(&self, id: u8) -> Option<&crate::layout::Dial> {
        match id {
            1..=3 => self.layout.pages[&self.page].dials[usize::from(id - 1)].as_ref(),
            4..=6 => self.right_dial(usize::from(id - 4)),
            _ => None,
        }
    }

    /// A right dial in the job it is doing now.
    fn right_dial(&self, index: usize) -> Option<&crate::layout::Dial> {
        let dial = self.layout.right_dials[index].as_ref()?;
        match &dial.other {
            Some(other) if self.switched[index] => Some(other),
            _ => Some(dial),
        }
    }

    /// Takes the latest volumes, for the labels beside the dials.
    pub fn set_mix(&mut self, mix: Mix) {
        self.mix = mix;
    }

    /// The volume a dial turns, if it turns one.
    fn reading(&self, dial: &crate::layout::Dial) -> Option<(String, Option<f32>)> {
        let percent = |v: f32| format!("{:.0}%", v * 100.0);
        match dial.right.as_ref()? {
            Act::AppVolume { app, .. } => {
                let found = self.mix.apps.iter().find(|s| s.app.eq_ignore_ascii_case(app));
                // An app has no volume until it makes a sound.
                Some(found.map_or(("--".to_owned(), None), |s| (percent(s.volume), Some(s.volume))))
            }
            Act::Tap { keys } if keys == "VolumeUp" => {
                let (v, muted) = self.mix.master?;
                Some(if muted { ("Muted".to_owned(), None) } else { (percent(v), Some(v)) })
            }
            _ => None,
        }
    }

    fn has_other(&self, id: u8) -> bool {
        self.layout.right_dials[usize::from(id - 4)].as_ref().is_some_and(|d| d.other.is_some())
    }

    fn press_button(&mut self, index: usize, holder: Holder, out: &mut impl Output) {
        let Some(button) = self.layout.buttons[index].clone() else { return };
        if let Some(page) = button.page {
            self.page = page;
        }
        if let Some(act) = button.act {
            self.run(&act, None, holder, out);
        }
    }

    fn press_key(&mut self, tile: usize, holder: Holder, out: &mut impl Output) {
        if let Some(key) = self.layout.pages[&self.page].keys[tile].clone() {
            self.run(&key.act, Some((tile, &key)), holder, out);
        }
    }

    fn run(&mut self, act: &Act, key: Option<(usize, &Key)>, holder: Holder, out: &mut impl Output) {
        if let Some((index, k)) = key {
            let shown = self.lit(k);
            let feed = self.feed_state(k).map(|(_, v)| v);
            eprintln!(
                "press ms={} page={:?} key={} act={:?} focus={:?} shown_before={} feed_before={:?}",
                wall_ms(),
                self.page,
                index + 1,
                act,
                out.focused(),
                shown,
                feed
            );
        }
        match act {
            Act::Tap { keys } => tap(&parse(keys), out),
            Act::Hold { keys } => {
                let stroke = parse(keys);
                let turn = keyboard();
                press(&stroke, out);
                drop(turn);
                // A second finger on the same control releases the first.
                if let Some(old) = self.held.insert(holder, stroke) {
                    release(&old, out);
                }
            }
            Act::Toggle { keys } => {
                let shown = key.is_some_and(|(_, k)| self.lit(k));
                tap(&parse(keys), out);
                self.flip(key);
                self.expect(key, shown);
            }
            Act::Either { off, on } => {
                // Until the feed answers, the last press may not have landed
                // yet, so a second one could send the wrong key: leave it.
                if key.is_some_and(|(_, k)| self.presses().waiting.contains_key(&sends(&k.act))) {
                    eprintln!("ignored: still waiting for the game to answer the last press");
                    return;
                }
                let lit = key.is_some_and(|(_, k)| self.lit(k));
                tap(&parse(if lit { on } else { off }), out);
                self.flip(key);
                self.expect(key, lit);
            }
            Act::Wheel { step } => out.wheel(*step),
            Act::AppVolume { app, step } => out.app_volume(app, *step),
            Act::NextLook => {
                let next = self.trying.map_or(0, |i| i + 1);
                self.trying = (next <= MAKERS.len()).then_some(next);
            }
            Act::SameAsKey { key: n } => self.press_key(n - 1, holder, out),
            Act::Unset | Act::Show => {}
        }
    }

    /// The signal a key follows and what the feed says about it right now.
    /// None when there is no ship, or the feed is silent about this signal.
    fn feed_state(&self, key: &Key) -> Option<(Signal, bool)> {
        let signal = key.shows.filter(|s| !Ship::is_warning(*s))?;
        let ship = self.ship.as_ref().filter(|s| s.reports(signal))?;
        Some((signal, ship.shows(signal)))
    }

    /// After a press on a key that follows the feed: show the state it should
    /// reach straight away, until the feed answers or WAITING runs out.
    fn expect(&mut self, key: Option<(usize, &Key)>, shown_before: bool) {
        let Some((index, key)) = key else { return };
        let Some((signal, actual)) = self.feed_state(key) else { return };
        self.presses().waiting.insert(
            sends(&key.act),
            Waiting {
                page: self.page.clone(),
                index,
                signal,
                before: actual,
                expected: !shown_before,
                since: self.clock,
                label: key.label.clone(),
            },
        );
    }

    /// Ends the wait of every key whose feed state changed, or that has waited
    /// long enough, and logs which it was.
    fn settle(&mut self) {
        let ship = self.ship.as_ref();
        let clock = self.clock;
        self.presses().waiting.retain(|_, w| {
            let (page, index) = (&w.page, w.index);
            let waited = clock.saturating_duration_since(w.since);
            let now = ship.filter(|s| s.reports(w.signal)).map(|s| s.shows(w.signal));
            let changed = now.is_some_and(|n| n != w.before);
            if changed {
                eprintln!(
                    "settled page={page:?} key={} {:?} feed {}->{} after {} ms",
                    index + 1,
                    w.label,
                    w.before,
                    now.unwrap_or(w.before),
                    waited.as_millis()
                );
            } else if waited >= WAITING {
                eprintln!(
                    "no change page={page:?} key={} {:?} feed stayed {:?} for {} ms (press missed or game slow)",
                    index + 1,
                    w.label,
                    now,
                    waited.as_millis()
                );
            }
            !(changed || waited >= WAITING)
        });
    }

    fn release(&mut self, holder: Holder, out: &mut impl Output) {
        if let Some(stroke) = self.held.remove(&holder) {
            release(&stroke, out);
        }
    }

    /// Counts a press for keys the feed cannot show.
    fn flip(&mut self, key: Option<(usize, &Key)>) {
        let Some((_, key)) = key else { return };
        let now_on = !self.counted_on(key);
        if let (true, Some(group)) = (now_on, &key.group) {
            let page = &self.layout.pages[&self.page];
            for other in page.keys.iter().flatten().filter(|o| o.group.as_ref() == Some(group)) {
                self.presses().counted.insert(sends(&other.act), false);
            }
        }
        self.presses().counted.insert(sends(&key.act), now_on);
    }

    fn counted_on(&self, key: &Key) -> bool {
        self.presses().counted.get(&sends(&key.act)).copied().unwrap_or(false)
    }

    fn lit(&self, key: &Key) -> bool {
        let expected = self.presses().waiting.get(&sends(&key.act)).map(|w| w.expected);
        if let Some(expected) = expected {
            return expected;
        }
        match self.feed_state(key) {
            Some((_, on)) => on,
            None => self.counted_on(key),
        }
    }

    /// Moves the lights on: they warm up and fade like lamps, a reminder
    /// breathes, and a warning flashes. `time` only has to keep counting.
    pub fn animate(&mut self, time: Duration) {
        // A page just turned to starts with its lights already settled.
        let settled = self.lamps_page != self.page;
        for i in 0..TILE_COUNT {
            let state = self.tile(i).map(|t| t.state);
            let pulse = self.layout.pages[&self.page].keys[i].as_ref().is_some_and(|k| k.breathes());
            let was = self.lamps[i];
            self.lamps[i] = match state {
                Some(State::Warning) if time.as_millis() / 400 % 2 == 0 => LAMP_FULL,
                Some(State::Warning) => 2,
                Some(State::On) if settled || was >= LAMP_FULL / 2 => {
                    if pulse {
                        breath(time)
                    } else {
                        LAMP_FULL
                    }
                }
                Some(State::On) => was + LAMP_FULL / 2,
                _ if settled => 0,
                _ => was.saturating_sub(LAMP_FULL / 2),
            };
        }
        if settled {
            self.lamps_page = self.page.clone();
        }
    }

    pub fn tile(&self, index: usize) -> Option<TileView> {
        let key = self.layout.pages[&self.page].keys[index].as_ref()?;
        let warning = key.shows.filter(|s| Ship::is_warning(*s));
        let state = match (&key.act, warning, &self.ship) {
            (Act::Unset, _, _) => State::Unset,
            (_, Some(s), Some(ship)) if ship.shows(s) => State::Warning,
            (Act::Toggle { .. } | Act::Either { .. }, _, _) => {
                if self.lit(key) {
                    State::On
                } else {
                    State::Off
                }
            }
            _ => State::Plain,
        };
        let ship = self.ship.as_ref();
        let detail = match (state, key.count.and_then(|c| ship?.count(c))) {
            // A gauge already fills the space; the dim colours say unset.
            (State::Unset, _) if key.gauge.is_some() => None,
            (State::Unset, _) => Some("no key yet".to_owned()),
            (_, Some(n)) => Some(n.to_string()),
            _ => None,
        };
        let gauge = key.gauge.and_then(|g| ship?.gauge(g));
        let lit = matches!(state, State::On | State::Warning);
        let chosen = key.icon_on.as_ref().filter(|_| lit).or(key.icon.as_ref());
        let (icon, picture) = match chosen {
            Some(i) if is_picture(i) => (None, Some(self.layout.base.as_ref().map_or_else(|| i.into(), |b| b.join(i)))),
            other => (other.cloned(), None),
        };
        let legend = match state {
            State::On => key.legend.clone(),
            _ => key.legend_off.clone().or_else(|| key.legend.clone()),
        };
        let quiet = key.legend_off.is_none();
        let lamp = self.lamps[index];
        let pressed = self.touched.is_some_and(|(_, tile)| tile == index);
        let danger = key.danger;
        let pulse = match &key.pulse {
            Some(Pulse::Glow { color, when, .. }) => match (when, ship) {
                (Some(s), Some(ship)) => ship.shows(*s),
                (Some(_), None) => false,
                (None, _) => state == State::On,
            }
            .then(|| hex(color))
            .flatten(),
            _ => None,
        };
        Some(TileView {
            label: key.label.clone(),
            state,
            look: self.shown_look(),
            gauge,
            detail,
            icon,
            picture,
            legend,
            quiet,
            lamp,
            pressed,
            danger,
            pulse,
            glow: 0,
            flash: matches!(key.pulse, Some(Pulse::Glow { flash: true, .. })),
        })
    }

    pub fn strip(&self, right: bool) -> StripView {
        let page = &self.layout.pages[&self.page].dials;
        let look = self.shown_look();
        let dials = [0, 1, 2].map(|i| if right { self.right_dial(i) } else { page[i].as_ref() });
        let mut labels = dials.map(|d| d.map(|d| d.label.clone()));
        let readings = dials.map(|d| d.and_then(|d| self.reading(d)));
        let mut icons = dials.map(|d| d.and_then(|d| d.icon.clone()));
        for (icon, reading) in icons.iter_mut().zip(&readings) {
            if reading.as_ref().is_some_and(|r| r.0 == "Muted") {
                *icon = Some("speaker_off".to_owned());
            }
        }
        let levels = [0, 1, 2].map(|i| readings[i].as_ref().and_then(|r| r.1));
        let values = readings.map(|r| r.map(|r| r.0));
        // The top right label names a look being tried on.
        if right && self.trying.is_some() {
            labels[0] = Some(look.name.to_owned());
        }
        StripView { labels, values, levels, icons, look }
    }

    /// Lights for physical buttons 2 to 8; the first is the deck's own.
    /// While a missile is locked on, they flash red with `blink`.
    pub fn button_lights(&self, blink: bool) -> Vec<(u8, [u8; 3])> {
        let alarm = self.ship.as_ref().is_some_and(|s| s.shows(crate::feed::Signal::MissileIncoming));
        (0..8)
            .map(|i| {
                if alarm {
                    return (i as u8 + 1, if blink { [214, 28, 28] } else { [0; 3] });
                }
                let b = self.layout.buttons[i].as_ref();
                let here = b.and_then(|b| b.page.as_ref()) == Some(&self.page);
                let rgb = match b {
                    _ if here => self.shown_look().frame_color,
                    Some(b) => b.light.as_deref().and_then(hex).unwrap_or([0; 3]),
                    None => [0; 3],
                };
                (i as u8 + 1, rgb)
            })
            .collect()
    }
}

/// One slow breath every second and a half, from full to half brightness.
fn breath(time: Duration) -> u8 {
    let turn = (time.as_millis() % 1500) as f32 / 1500.0 * std::f32::consts::TAU;
    ((0.75 + 0.25 * turn.cos()) * f32::from(LAMP_FULL)).round() as u8
}

/// What a key sends, as one name for the switch it works in the game.
fn sends(act: &Act) -> String {
    act.strokes().join(" ")
}

fn parse(keys: &str) -> Stroke {
    // The layout was checked when it loaded.
    Stroke::parse(keys).expect("layout keys are checked on load")
}

/// Presses the keys of a chord in order, a short gap apart.
fn press(stroke: &Stroke, out: &mut impl Output) {
    for (i, &c) in stroke.0.iter().enumerate() {
        if i > 0 {
            out.pause(CHORD_GAP);
        }
        out.key(c, true);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One deck types at a time, or a chord's modifier would land on a key from
/// another deck. Whoever waits goes next, even while a spun dial sends a
/// stream of taps.
fn keyboard() -> MutexGuard<'static, ()> {
    static NEXT: Mutex<()> = Mutex::new(());
    static NOW: Mutex<()> = Mutex::new(());
    let _next = lock(&NEXT);
    lock(&NOW)
}

fn tap(stroke: &Stroke, out: &mut impl Output) {
    let _turn = keyboard();
    press(stroke, out);
    out.pause(TAP);
    release(stroke, out);
}

fn wall_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn release(stroke: &Stroke, out: &mut impl Output) {
    for &c in stroke.0.iter().rev() {
        out.key(c, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed;
    use std::time::UNIX_EPOCH;

    #[derive(Default)]
    struct Notebook(Vec<String>);

    impl Output for Notebook {
        fn key(&mut self, code: Code, down: bool) {
            let Code::Scan { code, .. } = code else { return self.0.push(format!("{code:?} {down}")) };
            self.0.push(format!("{code:02X}{}", if down { "v" } else { "^" }));
        }
        fn wheel(&mut self, clicks: i32) {
            self.0.push(format!("wheel {clicks}"));
        }
        fn app_volume(&mut self, app: &str, step: i32) {
            self.0.push(format!("{app} {step}"));
        }
        fn pause(&mut self, _: Duration) {}
    }

    fn engine() -> Engine {
        Engine::new(Layout::parse(include_str!("../layouts/tim.json")).unwrap())
    }

    // Tile n's centre, counting from 0.
    fn touch(tile: u16, start: bool) -> Event {
        let (x, y) = (60 + tile % 4 * 90 + 45, tile / 4 * 90 + 45);
        if start {
            Event::TouchStart { x, y, touch: 1 }
        } else {
            Event::TouchEnd { x, y, touch: 1 }
        }
    }

    fn ship(json: &str) -> Option<Ship> {
        // Tests run side by side, so each call gets its own file.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("sc-engine-{}-{n}.json", std::process::id()));
        std::fs::write(&path, json).unwrap();
        feed::read(&path, UNIX_EPOCH + Duration::from_secs(1_000_001))
    }

    #[test]
    fn toggle_taps_and_counts() {
        let (mut e, mut n) = (engine(), Notebook::default());
        assert_eq!(e.tile(0).unwrap().state, State::Off);
        e.handle(&touch(0, true), &mut n);
        e.handle(&touch(0, false), &mut n);
        // Flight Ready: Num1 down and up on the touch, nothing on release.
        assert_eq!(n.0, ["4Fv", "4F^"]);
        assert_eq!(e.tile(0).unwrap().state, State::On);
    }

    #[test]
    fn decks_share_presses_but_not_pages() {
        let presses = Arc::default();
        let layout = || Layout::parse(include_str!("../layouts/tim.json")).unwrap();
        let (mut a, mut b) = (Engine::sharing(layout(), Arc::clone(&presses), true), Engine::sharing(layout(), presses, false));
        let mut n = Notebook::default();
        a.handle(&touch(0, true), &mut n);
        assert_eq!(b.tile(0).unwrap().state, State::On);
        b.handle(&Event::Button { id: 9, pressed: true }, &mut n);
        assert_eq!((a.page(), b.page()), ("Flight", "Cargo"));
        // Flight Ready is the second key on Cargo, and agrees.
        assert_eq!(b.tile(1).unwrap().state, State::On);
    }

    #[test]
    fn only_one_deck_follows_the_game() {
        let mut layout = Layout::parse(include_str!("../layouts/tim.json")).unwrap();
        layout.follow.insert("on_foot".to_owned(), "On Foot".to_owned());
        let presses: Arc<Mutex<Presses>> = Arc::default();
        let now = Instant::now();
        let after = [true, false].map(|follows| {
            let mut e = Engine::sharing(layout.clone(), Arc::clone(&presses), follows);
            e.set_seen(Seen::OnFoot, now);
            e.set_seen(Seen::OnFoot, now + ON_FOOT_AFTER);
            e.page().to_owned()
        });
        assert_eq!(after, ["On Foot", "Flight"]);
    }

    #[test]
    fn chords_from_two_decks_never_mix() {
        #[derive(Clone, Default)]
        struct Slow(Arc<Mutex<Vec<bool>>>);
        impl Output for Slow {
            fn key(&mut self, _: Code, down: bool) {
                lock(&self.0).push(down);
            }
            fn wheel(&mut self, _: i32) {}
            fn app_volume(&mut self, _: &str, _: i32) {}
            fn pause(&mut self, _: Duration) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let log = Slow::default();
        std::thread::scope(|s| {
            for _ in 0..4 {
                let mut out = log.clone();
                s.spawn(move || (0..5).for_each(|_| tap(&parse("LAlt+O"), &mut out)));
            }
        });
        let log = lock(&log.0);
        assert_eq!(log.len(), 80);
        assert!(log.chunks(4).all(|c| c == [true, true, false, false]));
    }

    #[test]
    fn hold_lasts_until_the_finger_lifts() {
        let (mut e, mut n) = (engine(), Notebook::default());
        e.handle(&touch(5, true), &mut n); // Landing request, LAlt+N
        assert_eq!(n.0, ["38v", "31v"]);
        e.handle(&touch(5, false), &mut n);
        assert_eq!(n.0, ["38v", "31v", "31^", "38^"]);
        assert_eq!(e.tile(5).unwrap().state, State::Plain);
    }

    #[test]
    fn buttons_change_page_and_dials_follow() {
        let (mut e, mut n) = (engine(), Notebook::default());
        e.handle(&Event::Button { id: 9, pressed: true }, &mut n);
        assert_eq!(e.page(), "Cargo");
        e.handle(&Event::Knob { id: 1, delta: -2 }, &mut n);
        assert_eq!(n.0, ["4Av", "4A^", "4Av", "4A^"]); // tractor reach in, twice
        e.handle(&Event::Button { id: 14, pressed: true }, &mut n); // screenshot, held
        e.handle(&Event::Button { id: 14, pressed: false }, &mut n);
        assert_eq!(&n.0[4..], ["37v", "37^"]);
        // The seventh button only tries on looks, so it sends nothing.
        e.handle(&Event::Button { id: 13, pressed: true }, &mut n);
        assert_eq!(n.0.len(), 6);
    }

    #[test]
    fn volume_dials_reach_the_apps_and_the_last_one_switches() {
        let (mut e, mut n) = (engine(), Notebook::default());
        e.handle(&Event::Knob { id: 5, delta: 3 }, &mut n);
        e.handle(&Event::Knob { id: 6, delta: -1 }, &mut n);
        assert_eq!(n.0, ["StarCitizen.exe 6", "Discord.exe -2"]);
        assert_eq!(e.strip(true).labels[2].as_deref(), Some("Discord"));
        n.0.clear();
        let press = |e: &mut Engine, n: &mut Notebook| {
            e.handle(&Event::Button { id: 6, pressed: true }, n);
            e.handle(&Event::Button { id: 6, pressed: false }, n);
        };
        press(&mut e, &mut n);
        assert_eq!(e.strip(true).labels[2].as_deref(), Some("Music"));
        // The job stays the same on every page.
        e.handle(&Event::Button { id: 9, pressed: true }, &mut n);
        e.handle(&Event::Knob { id: 6, delta: 1 }, &mut n);
        press(&mut e, &mut n);
        e.handle(&Event::Knob { id: 6, delta: 1 }, &mut n);
        assert_eq!(n.0, ["AMPLibraryAgent.exe 2", "Discord.exe 2"]);
    }

    #[test]
    fn keys_push_in_warm_up_and_breathe() {
        let (mut e, mut n) = (engine(), Notebook::default());
        let ms = Duration::from_millis;
        e.animate(ms(0));
        e.handle(&touch(0, true), &mut n);
        let lamp = |e: &Engine, i: usize| e.tile(i).unwrap().lamp;
        assert!(e.tile(0).unwrap().pressed && !e.tile(1).unwrap().pressed);
        assert_eq!(lamp(&e, 0), 0);
        e.animate(ms(100));
        assert_eq!(lamp(&e, 0), 4);
        e.animate(ms(200));
        assert_eq!(lamp(&e, 0), LAMP_FULL);
        e.handle(&touch(0, false), &mut n);
        assert!(!e.tile(0).unwrap().pressed);
        // A new page shows its lights at once; open doors then breathe.
        e.handle(&Event::Button { id: 9, pressed: true }, &mut n);
        assert_eq!(e.tile(0).unwrap().legend.as_deref(), Some("CLOSED"));
        e.handle(&touch(0, true), &mut n);
        assert_eq!(e.tile(0).unwrap().legend.as_deref(), Some("OPEN"));
        e.animate(ms(0));
        assert_eq!(lamp(&e, 0), LAMP_FULL);
        e.animate(ms(750));
        assert_eq!(lamp(&e, 0), 4);
    }

    #[test]
    fn volume_dials_show_their_percentages() {
        use crate::volume::Session;
        let (mut e, mut n) = (engine(), Notebook::default());
        let session = |app: &str, volume| Session { app: app.to_owned(), volume };
        let apps = vec![session("starcitizen.exe", 0.24), session("AMPLibraryAgent.exe", 0.5)];
        e.set_mix(Mix { master: Some((0.4, false)), apps: apps.clone() });
        let shown = |e: &Engine| e.strip(true).values.map(|v| v.unwrap_or_default());
        assert_eq!(shown(&e), ["40%", "24%", "--"]);
        e.handle(&Event::Button { id: 6, pressed: true }, &mut n);
        e.set_mix(Mix { master: Some((0.4, true)), apps });
        assert_eq!(shown(&e), ["Muted", "24%", "50%"]);
        assert_eq!(e.strip(true).icons.map(|i| i.unwrap_or_default()), ["speaker_off", "game", "music"]);
        assert_eq!(e.strip(false).values, [None, None, None]);
    }

    #[test]
    fn a_button_tries_on_every_look_then_follows_the_ship() {
        let (mut e, mut n) = (engine(), Notebook::default());
        assert_eq!(e.strip(true).labels[0].as_deref(), Some("Volume"));
        let mut seen = vec![];
        for _ in 0..=MAKERS.len() {
            e.handle(&Event::Button { id: 13, pressed: true }, &mut n);
            e.handle(&Event::Button { id: 13, pressed: false }, &mut n);
            // A feed reading must not undo the choice.
            e.set_ship(None, Instant::now());
            let look = e.tile(0).unwrap().look;
            assert_eq!(e.strip(true).labels[0].as_deref(), Some(look.name));
            seen.push(look.name);
        }
        assert_eq!((seen[0], seen[5], seen[12]), ("Aegis", "RSI", "Neutral"));
        e.handle(&Event::Button { id: 13, pressed: true }, &mut n);
        assert_eq!(e.strip(true).labels[0].as_deref(), Some("Volume"));
        assert!(n.0.is_empty(), "trying looks must send nothing");
    }

    #[test]
    fn mining_and_scan_light_one_at_a_time() {
        let (mut e, mut n) = (engine(), Notebook::default());
        e.handle(&Event::Button { id: 8, pressed: true }, &mut n);
        e.handle(&touch(0, true), &mut n);
        e.handle(&touch(1, true), &mut n);
        assert_eq!(e.tile(0).unwrap().state, State::Off);
        assert_eq!(e.tile(1).unwrap().state, State::On);
        // The scan dial press does what the Scan key does.
        n.0.clear();
        e.handle(&Event::Button { id: 2, pressed: true }, &mut n);
        assert_eq!(n.0, ["2Fv", "2F^"]);
    }

    #[test]
    fn feed_sets_lights_and_look_but_presses_nothing() {
        let (mut e, n) = (engine(), Notebook::default());
        let now = Instant::now();
        e.set_ship(
            ship(r#"{"t":1000000,"vehicle.state.class_name":"DRAK_Cutter","vehicle.state.flight.state.gear":3,"vehicle.state.annunciators.misl":6}"#),
            now,
        );
        assert!(n.0.is_empty());
        assert_eq!(e.tile(1).unwrap().state, State::On); // gear down
        assert_eq!(e.tile(2).unwrap().state, State::Off); // lights off
        assert_eq!(e.tile(8).unwrap().state, State::Warning); // decoy
        assert_eq!(e.tile(1).unwrap().look.name, "Drake");
        // A short dropout keeps the look; a long one goes neutral.
        e.set_ship(None, now + Duration::from_secs(3));
        assert_eq!(e.tile(1).unwrap().look.name, "Drake");
        e.set_ship(None, now + Duration::from_secs(6));
        assert_eq!(e.tile(1).unwrap().look.name, "Neutral");
    }

    #[test]
    fn tims_deck_stays_on_its_page() {
        let (mut e, mut n) = (engine(), Notebook::default());
        let now = Instant::now();
        e.handle(&Event::Button { id: 9, pressed: true }, &mut n);
        let page = e.page().to_owned();
        let seat = Seen::Seated(ship(r#"{"t":1000000,"vehicle.state.class_name":"MISC_Prospector","actor.state.operator_mode":7}"#).unwrap());
        e.set_seen(seat, now);
        e.set_seen(Seen::OnFoot, now);
        e.set_seen(Seen::OnFoot, now + Duration::from_secs(10));
        assert_eq!(e.page(), page);
    }

    #[test]
    fn page_follows_the_game_once() {
        // Tim's layout stays put; this checks following for layouts that ask for it.
        let mut layout = Layout::parse(include_str!("../layouts/tim.json")).unwrap();
        for (k, v) in [("seated", "Flight"), ("on_foot", "On Foot"), ("mining", "Mining")] {
            layout.follow.insert(k.to_owned(), v.to_owned());
        }
        let (mut e, mut n) = (Engine::new(layout), Notebook::default());
        let now = Instant::now();
        let seat = |mode: u8| {
            Seen::Seated(ship(&format!(r#"{{"t":1000000,"vehicle.state.class_name":"MISC_Prospector","actor.state.operator_mode":{mode}}}"#)).unwrap())
        };
        let press = |e: &mut Engine, n: &mut Notebook, id| e.handle(&Event::Button { id, pressed: true }, n);
        // Sitting down opens Flight; guns, missiles and NAV leave it alone.
        press(&mut e, &mut n, 9);
        e.set_seen(seat(3), now);
        assert_eq!(e.page(), "Flight");
        e.set_seen(seat(5), now);
        e.set_seen(seat(8), now);
        assert_eq!(e.page(), "Flight");
        // Mining opens Mining once; a page picked by hand then stays.
        e.set_seen(seat(7), now);
        assert_eq!(e.page(), "Mining");
        press(&mut e, &mut n, 9);
        e.set_seen(seat(7), now);
        e.set_seen(seat(2), now);
        assert_eq!(e.page(), "Cargo");
        // A short gap in the feed moves nothing, even on return.
        e.set_seen(Seen::Nothing, now);
        e.set_seen(Seen::OnFoot, now);
        e.set_seen(Seen::OnFoot, now + Duration::from_secs(1));
        e.set_seen(seat(2), now + Duration::from_secs(2));
        assert_eq!(e.page(), "Cargo");
        // Out of the seat for a few seconds opens On Foot; back in, Flight.
        e.set_seen(Seen::OnFoot, now + Duration::from_secs(10));
        assert_eq!(e.page(), "Cargo");
        e.set_seen(Seen::OnFoot, now + Duration::from_secs(13));
        assert_eq!(e.page(), "On Foot");
        e.set_seen(seat(2), now + Duration::from_secs(20));
        assert_eq!(e.page(), "Flight");
        assert!(n.0.is_empty());
    }

    #[test]
    fn targeting_page_shows_live_readings() {
        let mut e = engine();
        e.set_ship(
            ship(r#"{"t":1000000,"vehicle.state.class_name":"AEGS_Gladius","vehicle.state.shields.faces":[0.9,0.5,0.25,1.0],
                    "weapons.countermeasures.type":[1,2],"weapons.countermeasures.amount":[12,6],"vehicle.state.annunciators.misl":5}"#),
            Instant::now(),
        );
        assert_eq!(e.page(), "Flight");
        let mut n = Notebook::default();
        e.handle(&Event::Button { id: 11, pressed: true }, &mut n);
        assert_eq!(e.page(), "Targeting");
        let tiles: Vec<_> = (0..12).map(|i| e.tile(i).unwrap()).collect();
        let by = |l: &str| tiles.iter().find(|t| t.label == l).unwrap().clone();
        assert_eq!(by("Shield Back").gauge, Some(0.5));
        assert_eq!(by("Decoy").detail.as_deref(), Some("12"));
        assert_eq!(by("Noise").state, State::Warning);
        // Missile alarm: buttons flash red.
        assert!(e.button_lights(true).iter().all(|(_, c)| *c == [214, 28, 28]));
        assert!(e.button_lights(false).iter().all(|(_, c)| *c == [0; 3]));
    }

    #[test]
    fn doors_send_open_or_close_from_the_real_state() {
        let (mut e, mut n) = (engine(), Notebook::default());
        e.set_ship(ship(r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT","vehicle.state.doors.open_state":1}"#), Instant::now());
        e.handle(&Event::Button { id: 9, pressed: true }, &mut n);
        e.handle(&touch(0, true), &mut n);
        assert_eq!(n.0, ["38v", "16v", "16^", "38^"]); // open, so LAlt+U
    }

    #[test]
    fn a_pressed_key_shows_its_state_then_the_feed_decides() {
        let (mut e, mut n) = (engine(), Notebook::default());
        let t0 = Instant::now();
        let json = r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT"}"#; // gear up
        e.set_ship(ship(json), t0);
        e.show_page("Flight").unwrap();
        assert_eq!(e.tile(1).unwrap().state, State::Off);
        e.handle(&touch(1, true), &mut n);
        assert_eq!(n.0, ["31v", "31^"]); // N
        // Lit straight away, before the game has answered.
        assert_eq!(e.tile(1).unwrap().state, State::On);
        e.set_ship(ship(json), t0 + Duration::from_secs(6));
        assert_eq!(e.tile(1).unwrap().state, State::On);
        // Nothing changed for a long time: the press did not land.
        e.set_ship(ship(json), t0 + Duration::from_secs(11));
        assert_eq!(e.tile(1).unwrap().state, State::Off);
    }

    #[test]
    fn the_feed_answering_ends_the_wait() {
        let (mut e, mut n) = (engine(), Notebook::default());
        let t0 = Instant::now();
        e.set_ship(ship(r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT"}"#), t0);
        e.show_page("Flight").unwrap();
        e.handle(&touch(1, true), &mut n);
        e.set_ship(
            ship(r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT","vehicle.state.flight.state.gear":3}"#),
            t0 + Duration::from_secs(1),
        );
        assert_eq!(e.tile(1).unwrap().state, State::On);
        // Gear comes back up in the game: the key follows it.
        e.set_ship(ship(r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT"}"#), t0 + Duration::from_secs(2));
        assert_eq!(e.tile(1).unwrap().state, State::Off);
    }

    #[test]
    fn a_second_press_on_an_either_key_waits_for_the_game() {
        let (mut e, mut n) = (engine(), Notebook::default());
        e.set_ship(ship(r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT"}"#), Instant::now());
        e.handle(&Event::Button { id: 9, pressed: true }, &mut n); // Cargo
        e.handle(&touch(0, true), &mut n);
        let first = n.0.len();
        assert!(first > 0);
        e.handle(&touch(0, true), &mut n);
        assert_eq!(n.0.len(), first); // nothing more sent
    }

    #[test]
    fn a_missing_transformation_does_not_claim_a_state() {
        let mut e = engine();
        e.set_ship(ship(r#"{"t":1000000,"vehicle.state.class_name":"DRAK_Vulture"}"#), Instant::now());
        e.show_page("Cargo").unwrap();
        let arm = e.layout.pages["Cargo"].keys.iter().position(|k| k.as_ref().is_some_and(|k| k.label == "Tractor Arm")).unwrap();
        // No transformation field: the remembered press count shows, not "stowed".
        assert_eq!(e.tile(arm).unwrap().state, State::Off);
        let mut n = Notebook::default();
        e.handle(&touch(arm as u16, true), &mut n);
        assert_eq!(e.tile(arm).unwrap().state, State::On);
    }

    #[test]
    fn pulse_follows_the_game_or_the_light() {
        let text = include_str!("../layouts/tim.json").replace(
            r#""icon": "doors", "legend": "OPEN", "legend_off": "CLOSED", "pulse": true,"#,
            r#""icon": "doors.png", "icon_on": "doors-open.png", "legend": "OPEN", "legend_off": "CLOSED", "pulse": { "color": "E8B000", "when": "doors_open" },"#,
        );
        let mut layout = Layout::parse(&text).unwrap();
        layout.base = Some("icons".into());
        let mut e = Engine::new(layout);
        e.show_page("Cargo").unwrap();
        assert_eq!(e.tile(0).unwrap().pulse, None);
        assert_eq!(e.tile(0).unwrap().picture, Some(std::path::Path::new("icons").join("doors.png")));
        e.set_ship(ship(r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT","vehicle.state.doors.open_state":1}"#), Instant::now());
        e.show_page("Cargo").unwrap();
        assert_eq!(e.tile(0).unwrap().pulse, Some([0xE8, 0xB0, 0]));
        assert_eq!(e.tile(0).unwrap().picture, Some(std::path::Path::new("icons").join("doors-open.png")));
    }
}
