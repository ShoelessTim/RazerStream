//! The live game state, read from the live.json a local telemetry feed writes
//! about once a second. Nothing here talks to the game itself.
//!
//! The feed leaves out zero and false values, so a missing field while a ship
//! is present means off. Enum numbers follow Cloud Imperium's published
//! telemetry types.

use serde::Deserialize;
use serde_json::{Map, Value};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Older than this, the feed has stopped and the deck goes back to counting.
pub const STALE: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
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
    MiningMode,
    ScanMode,
    MissileMode,
    MissileIncoming,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ship {
    pub class_name: String,
    pub manufacturer: String,
    fields: Map<String, Value>,
}

/// Reads the feed. None means no fresh ship: missing, stale, half written, or
/// the player is not at a ship's controls.
pub fn read(path: &Path, now: SystemTime) -> Option<Ship> {
    let fields: Map<String, Value> = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let written = fields.get("t")?.as_f64()?;
    let age = now.duration_since(UNIX_EPOCH).ok()?.as_secs_f64() - written;
    if !(-5.0..STALE.as_secs_f64()).contains(&age) {
        return None;
    }
    let text = |k: &str| fields.get(k).and_then(Value::as_str).map(str::to_owned);
    Some(Ship {
        class_name: text("vehicle.state.class_name")?,
        manufacturer: text("vehicle.state.manufacturer").unwrap_or_default(),
        fields,
    })
}

impl Ship {
    fn num(&self, key: &str) -> f64 {
        match self.fields.get(key) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::Bool(b)) => f64::from(u8::from(*b)),
            _ => 0.0,
        }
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
            Signal::DoorsOpen => self.num("vehicle.state.doors.open_state") as i64 == 1,
            Signal::MissileMode => operator == 5,
            Signal::ScanMode => operator == 6,
            Signal::MiningMode => operator == 7,
            // 3 to 6 are the minor and major warnings.
            Signal::MissileIncoming => self.num("vehicle.state.annunciators.misl") >= 3.0,
        }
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
    fn no_ship_when_stale_on_foot_or_half_written() {
        let (path, now) = write(r#"{"t":999000,"vehicle.state.class_name":"AEGS_Gladius"}"#);
        assert!(read(&path, now).is_none());
        let (path, now) = write(r#"{"t":1000002,"actor.state.operator_mode":1}"#);
        assert!(read(&path, now).is_none());
        let (path, now) = write(r#"{"t":1000002,"vehicle.state.class_na"#);
        assert!(read(&path, now).is_none());
    }
}
