//! The live game state, read from the live.json a local telemetry feed writes
//! about once a second. Nothing here talks to the game itself.
//!
//! The feed leaves out zero and false values, so a missing field while a ship
//! is present means off. Enum numbers follow Cloud Imperium's published
//! telemetry types.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Older than this, a reading says nothing about the ship now.
pub const STALE: Duration = Duration::from_secs(10);
/// The game stamps its frames with real time once you are in the world. At the
/// menu the same field is a small count, which is no date at all.
const REAL_TIME_MS: f64 = 1e12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Gear,
    Vtol,
    Lights,
    /// Navigation master mode, which the Quantum key switches to.
    NavMode,
    Power,
    Engines,
    Shields,
    Weapons,
    DoorsOpen,
    /// The ship's transformation state (for example a tractor arm deployed).
    Transformation,
    MiningMode,
    ScanMode,
    MissileMode,
    /// Guns (combat) operator mode.
    GunMode,
    GimbalsLocked,
    MissileIncoming,
}

/// A 0 to 1 reading drawn as a bar on a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gauge {
    ShieldFront,
    ShieldBack,
    ShieldLeft,
    ShieldRight,
    Shields,
    Hull,
}

/// A number written under a key's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Count {
    Decoys,
    Noise,
}

/// The ship's missile warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missile {
    Locked,
    /// A flashing major warning: taken as one on its way.
    Fired,
}

/// Operator modes that can move the deck to a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Flight,
    Guns,
    Missiles,
    Scanning,
    Mining,
    Quantum,
    Salvage,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ship {
    pub class_name: String,
    pub manufacturer: String,
    fields: Map<String, Value>,
}

/// What the feed says about the player right now.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    /// Missing, stale, half written or at the menu: nothing can be said.
    Nothing,
    /// A fresh feed with no ship: out of the seat.
    OnFoot,
    Seated(Ship),
}

/// Reads the feed.
pub fn look(path: &Path, now: SystemTime) -> Seen {
    let fresh = || -> Option<Map<String, Value>> {
        let fields: Map<String, Value> = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let written = fields.get("t")?.as_f64()?;
        let now = now.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
        let fresh = |at: f64| (-5.0..STALE.as_secs_f64()).contains(&(now - at));
        // A file just written can still hold an old frame, so the game's own
        // clock has the last word.
        let built = fields.get("header.game_time_unix_ms").and_then(Value::as_f64).filter(|ms| *ms > REAL_TIME_MS);
        (fresh(written) && built.is_none_or(|ms| fresh(ms / 1000.0))).then_some(fields)
    };
    let Some(fields) = fresh() else { return Seen::Nothing };
    let text = |k: &str| fields.get(k).and_then(Value::as_str).map(str::to_owned);
    match text("vehicle.state.class_name") {
        Some(class_name) => Seen::Seated(Ship {
            class_name,
            manufacturer: text("vehicle.state.manufacturer").unwrap_or_default(),
            fields,
        }),
        // 1 is walking and 2 is floating. 3 is a seat with no ship to read,
        // such as a passenger's or one still waking up; the menu has none.
        None => match fields.get("actor.state.locomotion").and_then(Value::as_f64) {
            Some(1.0 | 2.0) => Seen::OnFoot,
            _ => Seen::Nothing,
        },
    }
}

/// Reads the feed. None means no fresh ship: missing, stale, half written, or
/// the player is not at a ship's controls.
pub fn read(path: &Path, now: SystemTime) -> Option<Ship> {
    match look(path, now) {
        Seen::Seated(ship) => Some(ship),
        _ => None,
    }
}

impl Ship {
    #[cfg(test)]
    pub(crate) fn from_fields(fields: Map<String, Value>) -> Self {
        let text = |k: &str| fields.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        Self { class_name: text("vehicle.state.class_name"), manufacturer: text("vehicle.state.manufacturer"), fields }
    }

    /// Whole seconds in a feed field, when above zero.
    pub fn seconds(&self, key: &str) -> Option<u32> {
        let s = self.num(key);
        (s >= 1.0).then(|| s.min(f64::from(u32::MAX)) as u32)
    }

    fn num(&self, key: &str) -> f64 {
        match self.fields.get(key) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::Bool(b)) => f64::from(u8::from(*b)),
            _ => 0.0,
        }
    }

    /// Whether the feed can say anything about this signal. The feed leaves out
    /// zero and false values, so a missing switch means off. But zero is not a
    /// state for these: up, down, open and closed all have numbers of their
    /// own, so a missing one means the ship does not say.
    pub fn reports(&self, signal: Signal) -> bool {
        let field = match signal {
            Signal::Gear => "vehicle.state.flight.state.gear",
            Signal::Vtol => "vehicle.state.flight.state.vtol",
            Signal::Transformation => "vehicle.state.flight.state.transformation",
            Signal::DoorsOpen => "vehicle.state.doors.open_state",
            Signal::NavMode => "vehicle.state.master_mode.mode",
            _ => return true,
        };
        self.num(field) > 0.0
    }

    /// The same as `landed`, or None for a vehicle with no flight readings.
    pub fn on_ground(&self) -> Option<bool> {
        let flies = self.fields.keys().any(|k| k.starts_with("vehicle.state.flight."));
        flies.then(|| self.landed())
    }

    /// The ship's own warning panel says a missile or shots are coming.
    pub fn under_fire(&self) -> bool {
        self.shows(Signal::MissileIncoming) || self.num("vehicle.state.annunciators.hit") >= 3.0
    }

    pub fn shows(&self, signal: Signal) -> bool {
        // Deploying counts as down and retracting as up, so the light leads
        // the animation.
        let deployed = |k| matches!(self.num(k) as i64, 2 | 3);
        let operator = self.num("actor.state.operator_mode") as i64;
        match signal {
            Signal::Gear => deployed("vehicle.state.flight.state.gear"),
            Signal::Vtol => deployed("vehicle.state.flight.state.vtol"),
            Signal::Lights => self.num("vehicle.state.lights_enabled") > 0.0,
            Signal::NavMode => self.num("vehicle.state.master_mode.mode") as i64 == 1,
            Signal::Power => self.num("vehicle.state.power.powerplants") > 0.0,
            Signal::Engines => self.num("vehicle.state.power.engines") > 0.0,
            Signal::Shields => self.num("vehicle.state.power.shield_generators") > 0.0,
            Signal::Weapons => self.num("vehicle.state.power.weapons") > 0.0,
            Signal::Transformation => deployed("vehicle.state.flight.state.transformation"),
            Signal::DoorsOpen => self.num("vehicle.state.doors.open_state") as i64 == 1,
            Signal::MissileMode => operator == 5,
            Signal::GunMode => operator == 3,
            Signal::GimbalsLocked => self.num("weapons.settings.gimbals_locked") > 0.0,
            Signal::ScanMode => operator == 6,
            Signal::MiningMode => operator == 7,
            // 3 to 6 are the minor and major warnings.
            Signal::MissileIncoming => self.num("vehicle.state.annunciators.misl") >= 3.0,
        }
    }

    /// The shield light reads "powered off".
    pub(crate) fn shields_light_off(&self) -> bool {
        self.num("vehicle.state.annunciators.shld") as i64 == 2
    }

    pub fn landed(&self) -> bool {
        self.num("vehicle.state.flight.state.is_landed") > 0.0
    }

    pub fn missile(&self) -> Option<Missile> {
        // Cloud Imperium's annunciator states: 3 and 4 are minor, 5 and 6
        // major; 3 and 5 flash.
        match self.num("vehicle.state.annunciators.misl") as i64 {
            5 => Some(Missile::Fired),
            3 | 4 | 6 => Some(Missile::Locked),
            _ => None,
        }
    }

    pub fn mode(&self) -> Option<Mode> {
        Some(match self.num("actor.state.operator_mode") as i64 {
            2 => Mode::Flight,
            3 => Mode::Guns,
            5 => Mode::Missiles,
            6 => Mode::Scanning,
            7 => Mode::Mining,
            8 => Mode::Quantum,
            11 => Mode::Salvage,
            _ => return None,
        })
    }

    /// None when the ship has no such reading.
    pub fn gauge(&self, gauge: Gauge) -> Option<f32> {
        let faces = self.faces();
        // Faces come front, back, left, right; a bubble shield has one and
        // a front/back shield two.
        let face = |i: usize| match faces.len() {
            1 => faces.first().copied(),
            2 if i < 2 => faces.get(i).copied(),
            4 => faces.get(i).copied(),
            _ => None,
        };
        let present = |k: &str| self.fields.contains_key(k);
        match gauge {
            Gauge::ShieldFront => face(0),
            Gauge::ShieldBack => face(1),
            Gauge::ShieldLeft => face(2),
            Gauge::ShieldRight => face(3),
            Gauge::Shields => (present("vehicle.state.shields.level") || !faces.is_empty())
                .then(|| self.num("vehicle.state.shields.level") as f32),
            Gauge::Hull => present("vehicle.state.health").then(|| self.num("vehicle.state.health") as f32),
        }
        .map(|v| v.clamp(0.0, 1.0))
    }

    /// The overall shield level is above zero, so the faces cannot all be empty.
    pub(crate) fn shields_hold(&self) -> bool {
        self.num("vehicle.state.shields.level") > 0.0
    }

    /// Shield faces arrive as one number, a list, or packed floats in hex. The
    /// feed has been seen to garble them, so none at all if any is not a level.
    pub(crate) fn faces(&self) -> Vec<f32> {
        let faces = self.raw_faces();
        if faces.iter().all(|v| (0.0..=1.01).contains(v)) { faces } else { vec![] }
    }

    fn raw_faces(&self) -> Vec<f32> {
        match self.fields.get("vehicle.state.shields.faces") {
            Some(Value::Number(n)) => vec![n.as_f64().unwrap_or(0.0) as f32],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_f64).map(|v| v as f32).collect(),
            Some(Value::String(hex)) if hex.len() % 8 == 0 => (0..hex.len() / 8)
                .map(|i| hex.get(i * 8..i * 8 + 8).and_then(|h| u32::from_str_radix(h, 16).ok()))
                .map(|v| v.map_or(f32::NAN, |v| f32::from_bits(v.swap_bytes())))
                .collect(),
            _ => vec![],
        }
    }

    /// Charges left of one countermeasure kind, when the feed makes it clear.
    pub fn count(&self, count: Count) -> Option<u32> {
        let list = |k: &str| match self.fields.get(k) {
            Some(Value::Array(a)) => a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect(),
            Some(v) => vec![v.as_f64().unwrap_or(0.0)],
            None => vec![],
        };
        let kinds = list("weapons.countermeasures.type");
        let amounts = list("weapons.countermeasures.amount");
        let wanted = match count {
            Count::Decoys => 1.0,
            Count::Noise => 2.0,
        };
        // The feed keeps only the last pod it was told of, so a kind that is
        // not listed may still be aboard.
        if !kinds.contains(&wanted) {
            return None;
        }
        // An empty pod leaves its amount out, so pairs only line up when
        // nothing is missing, or when every pod is empty.
        if amounts.is_empty() {
            return Some(0);
        }
        if amounts.len() != kinds.len() {
            return None;
        }
        Some(kinds.iter().zip(&amounts).filter(|(k, _)| **k == wanted).map(|(_, a)| *a as u32).sum())
    }

    /// Warning signals light red instead of in the ship's colours.
    pub fn is_warning(signal: Signal) -> bool {
        signal == Signal::MissileIncoming
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(body: &str) -> (std::path::PathBuf, SystemTime) {
        let path = std::env::temp_dir().join(format!("sc-feed-{}.json", body.len()));
        std::fs::write(&path, body).unwrap();
        (path, UNIX_EPOCH + Duration::from_secs(1_000_003))
    }

    #[test]
    fn reads_a_ship() {
        let (path, now) = write(
            r#"{"t":1000000.5,"vehicle.state.class_name":"DRAK_Cutter","vehicle.state.manufacturer":"Drake Interplanetary",
               "vehicle.state.flight.state.gear":3,"vehicle.state.lights_enabled":true,"vehicle.state.master_mode.mode":2,
               "vehicle.state.annunciators.misl":5,"actor.state.operator_mode":7}"#,
        );
        let ship = read(&path, now).unwrap();
        assert_eq!(ship.class_name, "DRAK_Cutter");
        assert!(ship.shows(Signal::Gear) && ship.shows(Signal::Lights) && ship.shows(Signal::MiningMode));
        assert!(ship.shows(Signal::MissileIncoming));
        // Missing means zero: VTOL retracted, engines off.
        assert!(!ship.shows(Signal::Vtol) && !ship.shows(Signal::Engines) && !ship.shows(Signal::NavMode));
    }

    #[test]
    fn transformation_follows_the_feed() {
        let (path, now) = write(
            r#"{"t":1000000.5,"vehicle.state.class_name":"DRAK_Vulture","vehicle.state.flight.state.transformation":3,"x":1}"#,
        );
        assert!(read(&path, now).unwrap().shows(Signal::Transformation));
        let (path, now) = write(
            r#"{"t":1000000.5,"vehicle.state.class_name":"DRAK_Vulture","vehicle.state.flight.state.transformation":1,"xyz":1}"#,
        );
        assert!(!read(&path, now).unwrap().shows(Signal::Transformation));
    }

    #[test]
    fn combat_readings() {
        let (path, now) = write(
            r#"{"t":1000000,"vehicle.state.class_name":"AEGS_Gladius","vehicle.state.shields.faces":"0000803f0000003f0000803e00000000",
               "vehicle.state.health":0.75,"weapons.countermeasures.type":[1,2],"weapons.countermeasures.amount":[12,6],
               "weapons.settings.gimbals_locked":true,"actor.state.operator_mode":3}"#,
        );
        let ship = read(&path, now).unwrap();
        assert_eq!(ship.gauge(Gauge::ShieldFront), Some(1.0));
        assert_eq!(ship.gauge(Gauge::ShieldBack), Some(0.5));
        assert_eq!(ship.gauge(Gauge::ShieldLeft), Some(0.25));
        assert_eq!(ship.gauge(Gauge::ShieldRight), Some(0.0));
        assert_eq!(ship.gauge(Gauge::Hull), Some(0.75));
        assert_eq!(ship.count(Count::Decoys), Some(12));
        assert_eq!(ship.count(Count::Noise), Some(6));
        assert!(ship.shows(Signal::GunMode) && ship.shows(Signal::GimbalsLocked));
        assert_eq!(ship.mode(), Some(Mode::Guns));
    }

    #[test]
    fn bubble_shield_and_unclear_counts() {
        let (path, now) = write(
            r#"{"t":1000000,"vehicle.state.class_name":"MISC_Prospector","vehicle.state.shields.faces":[0.4],
               "weapons.countermeasures.type":[1,2],"weapons.countermeasures.amount":5}"#,
        );
        let ship = read(&path, now).unwrap();
        assert_eq!(ship.gauge(Gauge::ShieldLeft), Some(0.4));
        assert_eq!(ship.count(Count::Decoys), None);
        let (path, now) = write(
            r#"{"t":1000000,"vehicle.state.class_name":"RSI_Clipper","weapons.countermeasures.type":2,"weapons.countermeasures.amount":6}"#,
        );
        let last_pod_only = read(&path, now).unwrap();
        assert_eq!((last_pod_only.count(Count::Decoys), last_pod_only.count(Count::Noise)), (None, Some(6)));
        assert_eq!(ship.gauge(Gauge::Hull), None);
    }

    #[test]
    fn an_old_frame_in_a_new_file_is_old() {
        let at = |ms: u64| {
            let body = format!(r#"{{"t":1800000000,"header.game_time_unix_ms":{ms},"vehicle.state.class_name":"ARGO_RAFT"}}"#);
            let path = std::env::temp_dir().join(format!("sc-feed-clock-{ms}.json"));
            std::fs::write(&path, body).unwrap();
            read(&path, UNIX_EPOCH + Duration::from_secs(1_800_000_001)).is_some()
        };
        assert!(at(1_800_000_000_000));
        assert!(!at(1_799_999_500_000)); // 8 minutes behind
    }

    #[test]
    fn no_ship_when_stale_on_foot_or_half_written() {
        let (path, now) = write(r#"{"t":999000,"vehicle.state.class_name":"AEGS_Gladius"}"#);
        assert!(read(&path, now).is_none());
        let (path, now) = write(r#"{"t":1000002,"actor.state.locomotion":1}"#);
        assert!(read(&path, now).is_none());
        assert_eq!(look(&path, now), Seen::OnFoot);
        // The menu, and a passenger's seat.
        for body in [r#"{"t":1000002,"header.game_time_unix_ms":233008}"#, r#"{"t":1000002,"actor.state.locomotion":3}"#] {
            let (path, now) = write(body);
            assert_eq!(look(&path, now), Seen::Nothing);
        }
        let (path, now) = write(r#"{"t":1000002,"vehicle.state.class_na"#);
        assert!(read(&path, now).is_none());
    }
}
