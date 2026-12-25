//! Turns deck input into key presses and decides what each key shows. It is
//! one way: game state only ever changes how keys look, never what is sent.

use crate::feed::{Mode, Seen, Ship};
use crate::keys::{Code, Stroke};
use crate::layout::{hex, Act, Key, Layout};
use crate::looks::{self, Look};
use deck::Event;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A brief feed dropout keeps the ship's look instead of flickering.
const LOOK_LINGERS: Duration = Duration::from_secs(5);
/// Out of the seat this long before the deck moves to the on-foot page, so a
/// short gap in the feed while flying never moves it.
const ON_FOOT_AFTER: Duration = Duration::from_secs(3);
const TAP: Duration = Duration::from_millis(40);

/// Where key presses go: the operating system, or a test's notebook.
pub trait Output {
    fn key(&mut self, code: Code, down: bool);
    fn wheel(&mut self, clicks: i32);
    fn app_volume(&mut self, app: &str, step: i32);
    fn pause(&mut self, time: Duration);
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
    /// A short line under the name.
    pub detail: Option<String>,
    /// A picture file for the key.
    pub icon: Option<std::path::PathBuf>,
    /// Glowing in this colour; `glow` is how far into the glow, 0 to 255.
    pub pulse: Option<[u8; 3]>,
    pub glow: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StripView {
    pub labels: [Option<String>; 3],
    pub look: Look,
}

/// What is holding a key down, so the matching release lets it go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Holder {
    Touch(u8),
    Control(u8),
}

pub struct Engine {
    layout: Layout,
    page: String,
    counted: HashMap<(String, usize), bool>,
    held: HashMap<Holder, Stroke>,
    ship: Option<Ship>,
    look: Look,
    look_seen: Option<Instant>,
    mode: Option<Mode>,
    /// None until the feed has said either way.
    seated: Option<bool>,
    on_foot_since: Option<Instant>,
}

impl Engine {
    pub fn new(layout: Layout) -> Engine {
        let page = layout.start.clone();
        Engine {
            layout,
            page,
            counted: HashMap::new(),
            held: HashMap::new(),
            ship: None,
            look: looks::NEUTRAL,
            look_seen: None,
            mode: None,
            seated: None,
            on_foot_since: None,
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
    }

    fn follow(&mut self, what: &str) {
        if let Some(page) = self.layout.follow.get(what) {
            self.page = page.clone();
        }
    }

    pub fn handle(&mut self, event: &Event, out: &mut impl Output) {
        match *event {
            Event::TouchStart { touch, .. } => {
                if let Some(tile) = event.tile() {
                    self.press_key(tile, Holder::Touch(touch), out);
                }
            }
            Event::TouchEnd { touch, .. } => self.release(Holder::Touch(touch), out),
            Event::Button { id, pressed } => {
                if !pressed {
                    return self.release(Holder::Control(id), out);
                }
                let holder = Holder::Control(id);
                match id {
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
            4..=6 => self.layout.right_dials[usize::from(id - 4)].as_ref(),
            _ => None,
        }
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
        match act {
            Act::Tap { keys } => tap(&parse(keys), out),
            Act::Hold { keys } => {
                let stroke = parse(keys);
                for &c in &stroke.0 {
                    out.key(c, true);
                }
                // A second finger on the same control releases the first.
                if let Some(old) = self.held.insert(holder, stroke) {
                    release(&old, out);
                }
            }
            Act::Toggle { keys } => {
                tap(&parse(keys), out);
                self.flip(key);
            }
            Act::Either { off, on } => {
                let lit = key.is_some_and(|(i, k)| self.lit(i, k));
                tap(&parse(if lit { on } else { off }), out);
                self.flip(key);
            }
            Act::Wheel { step } => out.wheel(*step),
            Act::AppVolume { app, step } => out.app_volume(app, *step),
            Act::SameAsKey { key: n } => self.press_key(n - 1, holder, out),
            Act::Unset | Act::Show => {}
        }
    }

    fn release(&mut self, holder: Holder, out: &mut impl Output) {
        if let Some(stroke) = self.held.remove(&holder) {
            release(&stroke, out);
        }
    }

    /// Counts a press for keys the feed cannot show.
    fn flip(&mut self, key: Option<(usize, &Key)>) {
        let Some((index, key)) = key else { return };
        let now_on = !self.counted_on(index);
        if let (true, Some(group)) = (now_on, &key.group) {
            let page = &self.layout.pages[&self.page];
            for (i, other) in page.keys.iter().enumerate() {
                if other.as_ref().is_some_and(|o| o.group.as_ref() == Some(group)) {
                    self.counted.insert((self.page.clone(), i), false);
                }
            }
        }
        self.counted.insert((self.page.clone(), index), now_on);
    }

    fn counted_on(&self, index: usize) -> bool {
        self.counted.get(&(self.page.clone(), index)).copied().unwrap_or(false)
    }

    fn lit(&self, index: usize, key: &Key) -> bool {
        match (key.shows, &self.ship) {
            (Some(signal), Some(ship)) if !Ship::is_warning(signal) => ship.shows(signal),
            _ => self.counted_on(index),
        }
    }

    pub fn tile(&self, index: usize) -> Option<TileView> {
        let key = self.layout.pages[&self.page].keys[index].as_ref()?;
        let warning = key.shows.filter(|s| Ship::is_warning(*s));
        let state = match (&key.act, warning, &self.ship) {
            (Act::Unset, _, _) => State::Unset,
            (_, Some(s), Some(ship)) if ship.shows(s) => State::Warning,
            (Act::Toggle { .. } | Act::Either { .. }, _, _) => {
                if self.lit(index, key) {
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
        let icon = key.icon_on.as_ref().filter(|_| lit).or(key.icon.as_ref()).map(|i| match &self.layout.base {
            Some(base) => base.join(i),
            None => i.into(),
        });
        let pulsing = key.pulse.as_ref().filter(|p| match (p.when, ship) {
            (Some(s), Some(ship)) => ship.shows(s),
            (Some(_), None) => false,
            (None, _) => state == State::On,
        });
        let pulse = pulsing.and_then(|p| hex(&p.color));
        Some(TileView { label: key.label.clone(), state, look: self.look, gauge, detail, icon, pulse, glow: 0 })
    }

    pub fn strip(&self, right: bool) -> StripView {
        let dials = if right { &self.layout.right_dials } else { &self.layout.pages[&self.page].dials };
        StripView { labels: dials.clone().map(|d| d.map(|d| d.label)), look: self.look }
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
                    _ if here => self.look.frame_color,
                    Some(b) => b.light.as_deref().and_then(hex).unwrap_or([0; 3]),
                    None => [0; 3],
                };
                (i as u8 + 1, rgb)
            })
            .collect()
    }
}

fn parse(keys: &str) -> Stroke {
    // The layout was checked when it loaded.
    Stroke::parse(keys).expect("layout keys are checked on load")
}

fn tap(stroke: &Stroke, out: &mut impl Output) {
    for &c in &stroke.0 {
        out.key(c, true);
    }
    out.pause(TAP);
    release(stroke, out);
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
        // The seventh button is empty and sends nothing.
        e.handle(&Event::Button { id: 13, pressed: true }, &mut n);
        assert_eq!(n.0.len(), 6);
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
    fn pulse_follows_the_game_or_the_light() {
        let text = include_str!("../layouts/tim.json").replace(
            r#"{ "label": "Doors", "do": "either", "off": "LAlt+O", "on": "LAlt+U", "shows": "doors_open" }"#,
            r#"{ "label": "Doors", "do": "either", "off": "LAlt+O", "on": "LAlt+U", "shows": "doors_open", "icon": "doors.png", "icon_on": "doors-open.png", "pulse": { "color": "E8B000", "when": "doors_open" } }"#,
        );
        let mut layout = Layout::parse(&text).unwrap();
        layout.base = Some("icons".into());
        let mut e = Engine::new(layout);
        e.show_page("Cargo").unwrap();
        assert_eq!(e.tile(0).unwrap().pulse, None);
        assert_eq!(e.tile(0).unwrap().icon, Some(std::path::Path::new("icons").join("doors.png")));
        e.set_ship(ship(r#"{"t":1000000,"vehicle.state.class_name":"ARGO_RAFT","vehicle.state.doors.open_state":1}"#), Instant::now());
        e.show_page("Cargo").unwrap();
        assert_eq!(e.tile(0).unwrap().pulse, Some([0xE8, 0xB0, 0]));
        assert_eq!(e.tile(0).unwrap().icon, Some(std::path::Path::new("icons").join("doors-open.png")));
    }
}
