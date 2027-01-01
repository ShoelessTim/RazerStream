//! Spoken alerts: watches the ship readings for a missile, shield hits and
//! hull damage, and asks VoiceAttack to run a command for each, so a voice
//! pack can say it. It only asks for the commands named in alerts.json.

use crate::feed::{self, Gauge, Seen, Ship, Signal};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// A shield face or the hull has to lose this much to count as a hit, so
/// rounding and slow drain say nothing.
const SHIELD_HIT: f32 = 0.05;
const HULL_HIT: f32 = 0.01;
const DOWN: f32 = 0.02;
/// Back up: this much of the most each face held since the shields came on.
/// With a generator off, the feed's faces never reach 1.
const FULL: f32 = 0.95;
/// How long one alert stays quiet after it was spoken.
const HUSH: Duration = Duration::from_secs(10);
/// The least time between any two alerts. A missile does not wait for it.
const GAP: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Front,
    Back,
    Left,
    Right,
}

const SIDES: [(Side, Gauge); 4] = [
    (Side::Front, Gauge::ShieldFront),
    (Side::Back, Gauge::ShieldBack),
    (Side::Left, Gauge::ShieldLeft),
    (Side::Right, Gauge::ShieldRight),
];

/// Most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Alert {
    /// One is on its way.
    Missile,
    HullHit,
    /// None on a ship with a single bubble shield.
    ShieldDown(Option<Side>),
    ShieldHit(Option<Side>),
    /// Someone has a lock but has not fired.
    MissileLock,
    ShieldsBack,
}

impl Alert {
    /// The names looked up in alerts.json, most exact first.
    fn names(self) -> Vec<String> {
        let sided = |name: &str, side: Option<Side>| {
            let exact = side.map(|s| format!("{name}_{}", format!("{s:?}").to_lowercase()));
            exact.into_iter().chain([name.to_owned()]).collect()
        };
        match self {
            Alert::Missile => vec!["missile".into()],
            Alert::MissileLock => vec!["missile_lock".into()],
            Alert::HullHit => vec!["hull_hit".into()],
            Alert::ShieldDown(side) => sided("shield_down", side),
            Alert::ShieldHit(side) => sided("shield_hit", side),
            Alert::ShieldsBack => vec!["shields_back".into()],
        }
    }
}

/// The readings an alert is judged by.
#[derive(Debug, Clone, PartialEq)]
struct Readings {
    class_name: String,
    shields_on: bool,
    faces: Vec<(Option<Side>, f32)>,
    hull: Option<f32>,
    missile: Option<Alert>,
}

impl Readings {
    fn of(ship: &Ship) -> Self {
        let faces: Vec<_> = SIDES.iter().filter_map(|(s, g)| Some((Some(*s), ship.gauge(*g)?))).collect();
        // A bubble shield gives every side the same single reading.
        let faces = match ship.faces().as_slice() {
            [one] => vec![(None, one.clamp(0.0, 1.0))],
            _ => faces,
        };
        Self {
            class_name: ship.class_name.clone(),
            // Navigation mode drops the shields, and so does a landing pad.
            // Seen in flight: the shield light reads off about half a second
            // before the generators do, while the faces already drain.
            shields_on: ship.shows(Signal::Shields) && !ship.shields_light_off() && !ship.shows(Signal::NavMode) && !ship.landed(),
            faces,
            hull: ship.gauge(Gauge::Hull),
            missile: ship.missile().map(|m| if m == feed::Missile::Fired { Alert::Missile } else { Alert::MissileLock }),
        }
    }
}

/// Turns ship readings into alerts.
#[derive(Default)]
pub struct Watch {
    before: Option<Readings>,
    /// A shield face went down and they have not all filled up since.
    was_down: bool,
    /// The most each face has held since the shields came on.
    most: Vec<f32>,
    spoken: HashMap<Alert, Instant>,
    last: Option<Instant>,
}

impl Watch {
    /// The one alert to speak for this reading, if any. Leaving the seat, a
    /// gap in the feed or another ship starts over in silence.
    pub fn see(&mut self, seen: &Seen, now: Instant) -> Option<Alert> {
        let Seen::Seated(ship) = seen else {
            self.before = None;
            self.forget_shields();
            return None;
        };
        let mut next = Readings::of(ship);
        let Some(before) = self.before.take().filter(|b| b.class_name == next.class_name) else {
            self.forget_shields();
            self.before = Some(next);
            return None;
        };
        // The feed leaves out a reading of zero, so a bubble shield that
        // vanishes while powered is an empty one.
        if next.faces.is_empty() && next.shields_on {
            // Unless the overall level says otherwise: then it was garbled.
            let empty = |v: f32| if ship.shields_hold() { v } else { 0.0 };
            next.faces = before.faces.iter().map(|(s, v)| (*s, empty(*v))).collect();
        }
        let found = self.changes(&before, &mut next);
        self.before = Some(next);
        // Later ones are dropped, not saved up: old news is worse than none.
        let alert = found.into_iter().find(|a| {
            let hushed = self.spoken.get(a).is_some_and(|t| now.duration_since(*t) < HUSH);
            let busy = *a != Alert::Missile && self.last.is_some_and(|t| now.duration_since(t) < GAP);
            !hushed && !busy
        })?;
        self.spoken.insert(alert, now);
        self.last = Some(now);
        Some(alert)
    }

    fn changes(&mut self, before: &Readings, next: &mut Readings) -> Vec<Alert> {
        let mut found = Vec::new();
        if next.missile != before.missile {
            found.extend(next.missile);
        }
        if let (Some(was), Some(is)) = (before.hull, next.hull.as_mut()) {
            keep_small_losses(was, is, HULL_HIT, || found.push(Alert::HullHit));
        }
        // Shields switched off or dropped on purpose also read empty; that is no news.
        if !(before.shields_on && next.shields_on) || before.faces.len() != next.faces.len() {
            self.forget_shields();
            return found;
        }
        self.most.resize(next.faces.len(), 0.0);
        for (most, ((_, was), (_, is))) in self.most.iter_mut().zip(before.faces.iter().zip(&next.faces)) {
            *most = most.max(*was).max(*is);
        }
        let (mut down, mut hit) = (Vec::new(), Vec::new());
        for ((side, is), (_, was)) in next.faces.iter_mut().zip(&before.faces) {
            if *is <= DOWN && *was > DOWN {
                down.push(Alert::ShieldDown(*side));
            } else {
                keep_small_losses(*was, is, SHIELD_HIT, || hit.push(Alert::ShieldHit(*side)));
            }
        }
        self.was_down |= !down.is_empty();
        found.extend(down);
        found.extend(hit);
        if self.was_down && !next.faces.is_empty() && next.faces.iter().zip(&self.most).all(|((_, v), most)| *v >= most * FULL) {
            self.was_down = false;
            found.push(Alert::ShieldsBack);
        }
        // Most urgent first; the order of the list in Alert.
        found.sort_by_key(|a| NAMES.iter().position(|n| a.names().last().is_some_and(|name| name == n)));
        found
    }

    fn forget_shields(&mut self) {
        self.was_down = false;
        self.most.clear();
    }
}

/// Calls `hit` for a big enough loss. A smaller one is carried over to the
/// next reading, so many small hits still add up to one.
fn keep_small_losses(was: f32, is: &mut f32, enough: f32, hit: impl FnOnce()) {
    let loss = was - *is;
    if loss >= enough {
        hit();
    } else if loss > 0.0 {
        *is = was;
    }
}

/// alerts.json: where VoiceAttack is, and the command to run for each alert.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub voiceattack: PathBuf,
    /// One command, or several to pick from so it does not get stale. An
    /// alert that is not named here stays silent.
    pub commands: BTreeMap<String, Lines>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Lines {
    One(String),
    Several(Vec<String>),
}

impl Lines {
    /// Picks one by `roll`, never the one spoken last if there is another.
    pub fn pick(&self, last: Option<&str>, roll: usize) -> Option<&str> {
        let all = match self {
            Lines::One(line) => return Some(line),
            Lines::Several(all) => all,
        };
        let fresh: Vec<_> = all.iter().filter(|l| Some(l.as_str()) != last).collect();
        match fresh.len() {
            0 => all.first().map(String::as_str),
            n => Some(fresh[roll % n]),
        }
    }
}

/// A number to pick a line by. The clock is random enough for that.
pub fn roll() -> usize {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| (t.as_nanos() / 1000) as usize)
}

/// Most urgent first.
const NAMES: [&str; 6] = ["missile", "hull_hit", "shield_down", "shield_hit", "missile_lock", "shields_back"];

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for name in config.commands.keys() {
            let plain = ["_front", "_back", "_left", "_right"].iter().find_map(|s| name.strip_suffix(s));
            let known = NAMES.contains(&name.as_str()) || plain.is_some_and(|p| ["shield_down", "shield_hit"].contains(&p));
            if !known {
                return Err(format!("no alert is called {name}"));
            }
        }
        Ok(config)
    }

    pub fn lines(&self, alert: Alert) -> Option<&Lines> {
        alert.names().iter().find_map(|n| self.commands.get(n))
    }
}

/// Watches the feed on its own thread until the app ends. It reads the file
/// itself, so alerts work with no deck plugged in.
pub fn run(config: &Config, feed: &Path, every: Duration, mut log: impl FnMut(String)) {
    let mut watch = Watch::default();
    let mut last: HashMap<Alert, String> = HashMap::new();
    loop {
        let seen = feed::look(feed, SystemTime::now());
        if let Some(alert) = watch.see(&seen, Instant::now()) {
            let line = config.lines(alert).and_then(|l| l.pick(last.get(&alert).map(String::as_str), roll()));
            if let Some(line) = line {
                last.insert(alert, line.to_owned());
            }
            match line {
                Some(command) => match speak(&config.voiceattack, command) {
                    Ok(true) => log(format!("alert {alert:?}: asked VoiceAttack for \"{command}\"")),
                    Ok(false) => log(format!("alert {alert:?}: VoiceAttack is not running")),
                    Err(e) => log(format!("alert {alert:?}: {e}")),
                },
                None => log(format!("alert {alert:?}: no command set")),
            }
        }
        std::thread::sleep(every);
    }
}

/// Hands a command to the VoiceAttack that is already running. False when it
/// is not: starting it in the middle of a fight would steal the screen.
pub fn speak(voiceattack: &Path, command: &str) -> std::io::Result<bool> {
    if !running(voiceattack)? {
        return Ok(false);
    }
    let mut child = quiet(voiceattack).args(["-nofocus", "-command", command]).spawn()?;
    // Waited for elsewhere, so a slow start never holds up the next alert.
    std::thread::spawn(move || child.wait());
    Ok(true)
}

fn running(program: &Path) -> std::io::Result<bool> {
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    if !cfg!(windows) {
        return Ok(program.exists());
    }
    let list = quiet(Path::new("tasklist")).args(["/NH", "/FI", &format!("IMAGENAME eq {name}")]).output()?;
    Ok(String::from_utf8_lossy(&list.stdout).to_lowercase().contains(&name.to_lowercase()))
}

fn quiet(program: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn ship(faces: Value, extra: Value) -> Seen {
        let mut fields = json!({
            "vehicle.state.class_name": "ANVL_Asgard", "vehicle.state.power.shield_generators": 1,
            "vehicle.state.health": 1.0, "vehicle.state.shields.faces": faces,
        });
        for (k, v) in extra.as_object().unwrap() {
            fields[k] = v.clone();
        }
        Seen::Seated(Ship::from_fields(fields.as_object().unwrap().clone()))
    }

    /// Feeds readings in, `step` seconds apart, and returns what was spoken.
    fn play(step: u64, readings: &[Seen]) -> Vec<Alert> {
        let (mut watch, start) = (Watch::default(), Instant::now());
        let at = |i: usize| start + Duration::from_secs(step * i as u64);
        readings.iter().enumerate().filter_map(|(i, r)| watch.see(r, at(i))).collect()
    }

    #[test]
    fn a_fight_from_first_hit_to_shields_back() {
        let s = |left: f32| ship(json!([1.0, 1.0, left, 1.0]), json!({}));
        let spoken = play(4, &[s(1.0), s(0.6), s(0.01), s(0.5), s(1.0)]);
        assert_eq!(spoken, [Alert::ShieldHit(Some(Side::Left)), Alert::ShieldDown(Some(Side::Left)), Alert::ShieldsBack]);
    }

    #[test]
    fn a_missile_cuts_in_and_speaks_once_while_locked() {
        let quiet = ship(json!([0.5]), json!({}));
        let locked = ship(json!([0.3]), json!({"vehicle.state.annunciators.misl": 5}));
        let hit = ship(json!([0.4]), json!({}));
        assert_eq!(play(1, &[quiet, hit, locked.clone(), locked]), [Alert::ShieldHit(None), Alert::Missile]);
    }

    #[test]
    fn garbled_shields_are_not_lost_shields() {
        let whole = json!({"vehicle.state.shields.level": 1.0});
        let good = ship(json!("0000803f"), whole.clone());
        // Seen from the feed: text, a big whole number, or nothing at all.
        for garbled in [json!("\u{0}?"), json!("zzzz803f"), json!(1_065_353_216), json!(null)] {
            assert_eq!(play(20, &[good.clone(), ship(garbled, whole.clone()), good.clone()]), []);
        }
        // With no overall level either, they really are gone.
        assert_eq!(play(20, &[good, ship(json!(null), json!({}))]), [Alert::ShieldDown(None)]);
    }

    #[test]
    fn a_lock_is_told_from_a_launch() {
        let s = |misl: i32| ship(json!([1.0]), json!({"vehicle.state.annunciators.misl": misl}));
        assert_eq!(play(1, &[s(1), s(6), s(5)]), [Alert::MissileLock, Alert::Missile]);
    }

    #[test]
    fn shields_come_back_to_what_one_generator_gives() {
        let s = |v: f32| ship(json!([v, v]), json!({}));
        let spoken = play(11, &[s(0.5), s(0.0), s(0.3), s(0.5)]);
        assert_eq!(spoken, [Alert::ShieldDown(Some(Side::Front)), Alert::ShieldsBack]);
    }

    #[test]
    fn several_lines_take_turns_without_repeating() {
        let c = Config::parse(r#"{"voiceattack":"v","commands":{"missile":["a","b","c"],"hull_hit":["d"]}}"#).unwrap();
        let missile = c.lines(Alert::Missile).unwrap();
        assert!((0..9).all(|roll| missile.pick(Some("b"), roll) != Some("b")));
        assert_eq!((missile.pick(Some("b"), 0), missile.pick(Some("b"), 1)), (Some("a"), Some("c")));
        assert_eq!(c.lines(Alert::HullHit).unwrap().pick(Some("d"), 5), Some("d"));
    }

    #[test]
    fn a_shutdown_seen_in_flight_is_not_a_hit() {
        let s = |v: f32, light: i32, on: i32| {
            ship(json!([v]), json!({"vehicle.state.annunciators.shld": light, "vehicle.state.power.shield_generators": on}))
        };
        assert_eq!(play(1, &[s(1.0, 1, 1), s(0.9091, 2, 1), s(0.808, 2, 0), s(0.0, 2, 0)]), []);
        // The one hull loss recorded: shields barely moved and then shut down.
        let hurt = |v: f32, light: i32| ship(json!([v]), json!({"vehicle.state.health": 0.7371, "vehicle.state.annunciators.shld": light}));
        assert_eq!(play(1, &[s(1.0, 1, 1), hurt(0.9688, 1), hurt(0.9041, 2)]), [Alert::HullHit]);
    }

    #[test]
    fn navigation_mode_and_landing_drop_shields_in_silence() {
        let up = ship(json!([1.0]), json!({"vehicle.state.master_mode.mode": 2}));
        let nav = ship(json!([0.0]), json!({"vehicle.state.master_mode.mode": 1}));
        let landed = ship(json!([0.0]), json!({"vehicle.state.flight.state.is_landed": true}));
        assert_eq!(play(5, &[up.clone(), nav, up.clone(), landed, up]), []);
    }

    #[test]
    fn repeated_hits_are_hushed_and_small_ones_add_up() {
        let s = |v: f32| ship(json!([v]), json!({}));
        assert_eq!(play(3, &[s(1.0), s(0.9), s(0.8), s(0.7)]), [Alert::ShieldHit(None)]);
        assert_eq!(play(3, &[s(1.0), s(0.98), s(0.96), s(0.94)]), [Alert::ShieldHit(None)]);
    }

    #[test]
    fn hull_damage_and_an_empty_bubble_left_out_of_the_feed() {
        let whole = ship(json!([0.5]), json!({}));
        let hurt = ship(json!([0.5]), json!({"vehicle.state.health": 0.9}));
        assert_eq!(play(5, &[whole.clone(), hurt]), [Alert::HullHit]);
        assert_eq!(play(5, &[whole, ship(Value::Null, json!({}))]), [Alert::ShieldDown(None)]);
    }

    #[test]
    fn switching_shields_off_changing_ship_and_standing_up_say_nothing() {
        let up = ship(json!([1.0]), json!({}));
        let off = ship(json!([0.0]), json!({"vehicle.state.power.shield_generators": 0}));
        let other = ship(json!([0.2]), json!({"vehicle.state.class_name": "DRAK_Vulture", "vehicle.state.health": 0.3}));
        assert_eq!(play(5, &[up.clone(), off.clone(), up.clone(), other.clone()]), []);
        assert_eq!(play(5, &[up, Seen::OnFoot, other, Seen::Nothing, off]), []);
    }

    #[test]
    fn the_config_falls_back_from_a_side_to_the_plain_alert() {
        let c = Config::parse(r#"{"voiceattack":"VoiceAttack.exe","commands":{"shield_hit":"a","shield_hit_left":"b"}}"#).unwrap();
        let line = |alert| c.lines(alert).and_then(|l| l.pick(None, 0));
        assert_eq!(line(Alert::ShieldHit(Some(Side::Left))), Some("b"));
        assert_eq!(line(Alert::ShieldHit(Some(Side::Front))), Some("a"));
        assert_eq!(line(Alert::Missile), None);
        assert!(Config::parse(r#"{"voiceattack":"v","commands":{"misile":"a"}}"#).is_err());
        assert!(Config::parse(r#"{"voiceattack":"v","commands":{"missile_left":"a"}}"#).is_err());
    }
}
