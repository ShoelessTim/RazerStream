//! Elite Dangerous. The game rewrites Status.json every few seconds; reading it
//! needs no setup and never touches the game itself.

use crate::{Page, Tile, Tone};
use serde::Deserialize;
use std::path::{Path, PathBuf};

const LANDING_GEAR: u32 = 1 << 2;
const SHIELDS_UP: u32 = 1 << 3;
const SUPERCRUISE: u32 = 1 << 4;
const FLIGHT_ASSIST_OFF: u32 = 1 << 5;
const HARDPOINTS: u32 = 1 << 6;
const LIGHTS: u32 = 1 << 8;
const CARGO_SCOOP: u32 = 1 << 9;
const SILENT_RUNNING: u32 = 1 << 10;
const MASS_LOCKED: u32 = 1 << 16;
const FSD_CHARGING: u32 = 1 << 17;
const FSD_COOLDOWN: u32 = 1 << 18;
const LOW_FUEL: u32 = 1 << 19;
const OVERHEATING: u32 = 1 << 20;
const IN_DANGER: u32 = 1 << 22;
const INTERDICTED: u32 = 1 << 23;
const IN_MAIN_SHIP: u32 = 1 << 24;
const FSD_JUMP: u32 = 1 << 30;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Status {
    flags: u32,
    /// Half pips: systems, engines, weapons.
    pips: Option<[u8; 3]>,
    fuel: Option<Fuel>,
    cargo: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Fuel {
    fuel_main: f64,
}

/// Where the game writes by default. Players can move Saved Games, so callers
/// must let them pick another folder.
pub fn default_folder() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(Path::new(&home).join("Saved Games/Frontier Developments/Elite Dangerous"))
}

/// Returns None when the file is missing or caught mid-write; keep the last
/// status and try again.
pub fn read(folder: &Path) -> Option<Status> {
    serde_json::from_slice(&std::fs::read(folder.join("Status.json")).ok()?).ok()
}

impl Status {
    /// The cockpit page, or None in menus, on foot, in a fighter or in an SRV,
    /// where these readings would be meaningless.
    pub fn page(&self) -> Option<Page> {
        if !self.has(IN_MAIN_SHIP) {
            return None;
        }
        let pips = self.pips.unwrap_or_default().map(|half| match half % 2 {
            0 => format!("{}", half / 2),
            _ => format!("{}.5", half / 2),
        });
        let tons = |t: Option<f64>| t.map_or("--".into(), |t| format!("{t:.0}T"));

        Some([
            self.toggle("GEAR", LANDING_GEAR, "DOWN", "UP"),
            self.toggle("LIGHTS", LIGHTS, "ON", "OFF"),
            self.toggle("SCOOP", CARGO_SCOOP, "OPEN", "SHUT"),
            self.toggle("GUNS", HARDPOINTS, "OUT", "IN"),
            if self.has(SHIELDS_UP) {
                tile("SHIELDS", "UP", Tone::On)
            } else {
                tile("SHIELDS", "DOWN", Tone::Danger)
            },
            if self.has(OVERHEATING) {
                tile("HEAT", "HOT", Tone::Danger)
            } else {
                tile("HEAT", "OK", Tone::Off)
            },
            tile("SYS ENG WEP", pips.join(" "), Tone::On),
            self.toggle("SILENT", SILENT_RUNNING, "ON", "OFF"),
            self.frame_shift_drive(),
            tile(
                "FUEL",
                tons(self.fuel.as_ref().map(|f| f.fuel_main)),
                if self.has(LOW_FUEL) { Tone::Danger } else { Tone::On },
            ),
            tile("CARGO", tons(self.cargo), Tone::Off),
            self.alert(),
        ])
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    fn toggle(&self, label: &'static str, flag: u32, on: &str, off: &str) -> Tile {
        if self.has(flag) {
            tile(label, on, Tone::On)
        } else {
            tile(label, off, Tone::Off)
        }
    }

    fn frame_shift_drive(&self) -> Tile {
        let (value, tone) = if self.has(FSD_JUMP) {
            ("JUMP", Tone::On)
        } else if self.has(FSD_CHARGING) {
            ("CHARGE", Tone::Warning)
        } else if self.has(SUPERCRUISE) {
            ("CRUISE", Tone::On)
        } else if self.has(MASS_LOCKED) {
            ("LOCKED", Tone::Warning)
        } else if self.has(FSD_COOLDOWN) {
            ("COOL", Tone::Warning)
        } else {
            ("READY", Tone::Off)
        };
        tile("FSD", value, tone)
    }

    fn alert(&self) -> Tile {
        if self.has(INTERDICTED) {
            tile("ALERT", "PULLED", Tone::Danger)
        } else if self.has(IN_DANGER) {
            tile("ALERT", "DANGER", Tone::Danger)
        } else if self.has(FLIGHT_ASSIST_OFF) {
            tile("ALERT", "FA OFF", Tone::Warning)
        } else {
            tile("ALERT", "CLEAR", Tone::Off)
        }
    }
}

fn tile(label: &'static str, value: impl Into<String>, tone: Tone) -> Tile {
    Tile { label, value: value.into(), tone }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(json: &str) -> Option<Page> {
        serde_json::from_str::<Status>(json).unwrap().page()
    }

    fn value<'a>(page: &'a Page, label: &str) -> (&'a str, Tone) {
        let tile = page.iter().find(|t| t.label == label).unwrap();
        (&tile.value, tile.tone)
    }

    #[test]
    fn landing_with_shields_up() {
        // Gear, shields, lights, mass locked, in main ship.
        let flags = (1 << 2) | (1 << 3) | (1 << 8) | (1 << 16) | (1 << 24);
        let page = page(&format!(
            r#"{{"timestamp":"x","event":"Status","Flags":{flags},"Pips":[2,8,3],
                "FireGroup":0,"GuiFocus":0,"Fuel":{{"FuelMain":15.6,"FuelReservoir":0.4}},"Cargo":12.0}}"#
        ))
        .unwrap();
        assert_eq!(value(&page, "GEAR"), ("DOWN", Tone::On));
        assert_eq!(value(&page, "GUNS"), ("IN", Tone::Off));
        assert_eq!(value(&page, "SHIELDS"), ("UP", Tone::On));
        assert_eq!(value(&page, "SYS ENG WEP"), ("1 4 1.5", Tone::On));
        assert_eq!(value(&page, "FSD"), ("LOCKED", Tone::Warning));
        assert_eq!(value(&page, "FUEL"), ("16T", Tone::On));
    }

    #[test]
    fn interdiction_outranks_other_alerts() {
        let flags = (1 << 5) | (1 << 22) | (1 << 23) | (1 << 24);
        let page = page(&format!(r#"{{"Flags":{flags}}}"#)).unwrap();
        assert_eq!(value(&page, "ALERT"), ("PULLED", Tone::Danger));
        assert_eq!(value(&page, "SHIELDS"), ("DOWN", Tone::Danger));
        assert_eq!(value(&page, "FUEL").0, "--");
    }

    #[test]
    fn no_page_in_menus() {
        assert_eq!(page(r#"{"event":"Status","Flags":0}"#), None);
    }

    #[test]
    fn half_written_file_is_skipped() {
        let folder = std::env::temp_dir().join(format!("elite-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Status.json"), r#"{"Flags":16"#).unwrap();
        assert_eq!(read(&folder), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
