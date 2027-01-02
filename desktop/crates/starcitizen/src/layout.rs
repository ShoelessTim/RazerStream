//! A layout file: pages of twelve keys and three left dials, plus the
//! physical buttons and right dials shared by every page.

use crate::feed::{Count, Gauge, Mode, Signal};
use crate::keys::Stroke;
use serde::Deserialize;
use std::collections::BTreeMap;

/// What besides a mode can move the deck: sitting at a ship's controls,
/// leaving them, touching down, lifting off, and coming under fire.
pub const MOMENTS: [&str; 5] = ["seated", "on_foot", "landed", "took_off", "under_fire"];

#[derive(Debug, Clone, Deserialize)]
pub struct Layout {
    pub start: String,
    pub buttons: [Option<Button>; 8],
    pub right_dials: [Option<Dial>; 3],
    pub pages: BTreeMap<String, Page>,
    /// Pages the deck moves to when you switch into a mode in the game, or
    /// when one of MOMENTS happens.
    #[serde(default)]
    pub follow: BTreeMap<String, String>,
    /// The folder the layout was read from, for icons.
    #[serde(skip)]
    pub base: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Page {
    pub keys: [Option<Key>; 12],
    pub dials: [Option<Dial>; 3],
    /// One big picture across a block of empty keys.
    #[serde(default)]
    pub panel: Option<Panel>,
}

/// A block of keys drawn as one, such as a quantum countdown. Touching it
/// does nothing.
#[derive(Debug, Clone, Deserialize)]
pub struct Panel {
    /// Opposite corners of the block, as key numbers 1 to 12.
    pub from: usize,
    pub to: usize,
    pub title: String,
    /// A feed field holding seconds left. While it is above zero the panel
    /// counts it down; otherwise it shows only its title.
    pub seconds: Option<String>,
}

impl Panel {
    /// Column, row, width and height, in keys.
    pub fn rect(&self) -> (usize, usize, usize, usize) {
        let (a, b) = (self.from.saturating_sub(1), self.to.saturating_sub(1));
        let (left, right) = ((a % 4).min(b % 4), (a % 4).max(b % 4));
        let (top, bottom) = ((a / 4).min(b / 4), (a / 4).max(b / 4));
        (left, top, right - left + 1, bottom - top + 1)
    }

    /// Whether key `index` (0 to 11) lies under the panel.
    pub fn covers(&self, index: usize) -> bool {
        let (x, y, w, h) = self.rect();
        (x..x + w).contains(&(index % 4)) && (y..y + h).contains(&(index / 4))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Key {
    pub label: String,
    #[serde(flatten)]
    pub act: Act,
    /// A game reading that replaces counting presses for the key's light.
    pub shows: Option<Signal>,
    /// Lighting one key in a group turns the others off.
    pub group: Option<String>,
    /// A live bar along the bottom of the key.
    pub gauge: Option<Gauge>,
    /// A live number beside the key's icon.
    pub count: Option<Count>,
    /// A picture: a name from icons.txt, or a PNG file (relative to the
    /// layout file). A PNG with an empty label fills the key.
    pub icon: Option<String>,
    /// A PNG drawn instead of `icon` while the key is lit or warning.
    pub icon_on: Option<String>,
    /// The word in the lower window, lit while the key is on.
    pub legend: Option<String>,
    /// Another word for while it is off, such as CLOSED for OPEN.
    pub legend_off: Option<String>,
    /// `true`: the light breathes while on, as a reminder. Or a colour the
    /// key glows in and out in while it is lit, or while `when` is true in
    /// the game.
    pub pulse: Option<Pulse>,
    /// The legend lights red.
    #[serde(default)]
    pub danger: bool,
}

impl Key {
    /// The light breathes while on.
    pub fn breathes(&self) -> bool {
        matches!(self.pulse, Some(Pulse::Breathe(true)))
    }
}

/// An icon that names a PNG file rather than a picture from icons.txt.
pub fn is_picture(icon: &str) -> bool {
    icon.to_ascii_lowercase().ends_with(".png")
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Pulse {
    Breathe(bool),
    Glow {
        /// Hex RGB.
        color: String,
        when: Option<Signal>,
        /// One frame of full, bright colour at the top of each glow.
        #[serde(default)]
        flash: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct Dial {
    pub label: String,
    /// A picture from icons.txt, shown beside the dial.
    pub icon: Option<String>,
    pub left: Option<Act>,
    pub right: Option<Act>,
    pub press: Option<Act>,
    /// A second job for a right dial; pressing it switches between the two.
    pub other: Option<Box<Dial>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Button {
    pub page: Option<String>,
    #[serde(flatten)]
    pub act: Option<Act>,
    /// Hex RGB for the button's light when its page is not showing.
    pub light: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Act {
    /// Press and release.
    Tap { keys: String },
    /// Held for as long as the finger stays down.
    Hold { keys: String },
    /// A tap whose light flips with each press.
    Toggle { keys: String },
    /// Sends `off` while the light is off and `on` while it is on.
    Either { off: String, on: String },
    /// Mouse wheel clicks; positive is up.
    Wheel { step: i32 },
    /// One app's volume, in percent.
    AppVolume { app: String, step: i32 },
    /// Tries on the next ship maker's look, then goes back to the ship's own.
    NextLook,
    /// Does whatever key `key` (1 to 12) on the same page does.
    SameAsKey { key: usize },
    /// Not bound yet: shows its name, sends nothing.
    Unset,
    /// A reading only, such as hull health; pressing does nothing.
    Show,
}

impl Act {
    pub fn strokes(&self) -> Vec<&str> {
        match self {
            Act::Tap { keys } | Act::Hold { keys } | Act::Toggle { keys } => vec![keys],
            Act::Either { off, on } => vec![off, on],
            _ => vec![],
        }
    }
}

impl Layout {
    pub fn parse(text: &str) -> Result<Layout, String> {
        let layout: Layout = serde_json::from_str(text).map_err(|e| e.to_string())?;
        layout.check()?;
        Ok(layout)
    }

    /// Catches mistakes when the file loads instead of mid-flight.
    fn check(&self) -> Result<(), String> {
        let page = |name: &String| {
            self.pages.contains_key(name).then_some(()).ok_or(format!("no page called {name:?}"))
        };
        page(&self.start)?;
        for (what, p) in &self.follow {
            if !MOMENTS.contains(&what.as_str()) {
                serde_json::from_value::<Mode>(serde_json::Value::String(what.clone()))
                    .map_err(|_| format!("follow: no game mode or moment called {what:?}"))?;
            }
            page(p)?;
        }
        for (name, p) in &self.pages {
            let Some(panel) = &p.panel else { continue };
            if !(1..=12).contains(&panel.from) || !(1..=12).contains(&panel.to) {
                return Err(format!("{name}: a panel's corners must be keys 1 to 12"));
            }
            if (0..12).any(|i| panel.covers(i) && p.keys[i].is_some()) {
                return Err(format!("{name}: the panel covers a key that is in use"));
            }
        }
        for key in self.pages.values().flat_map(|p| p.keys.iter().flatten()) {
            let named = key.icon.as_ref().filter(|i| !is_picture(i));
            if let Some(icon) = named.filter(|i| crate::icons::find(i).is_none()) {
                return Err(format!("{}: no icon called {icon:?}", key.label));
            }
        }
        let mut acts: Vec<&Act> = vec![];
        for b in self.buttons.iter().flatten() {
            if let Some(p) = &b.page {
                page(p)?;
            }
            acts.extend(&b.act);
            if let Some(l) = &b.light {
                hex(l).ok_or(format!("bad light colour {l:?}"))?;
            }
        }
        fn dials(d: &[Option<Dial>; 3]) -> Vec<&Act> {
            d.iter()
                .flatten()
                .flat_map(|d| [Some(d), d.other.as_deref()])
                .flatten()
                .flat_map(|d| [&d.left, &d.right, &d.press])
                .flatten()
                .collect()
        }
        let left = self.pages.values().flat_map(|p| p.dials.iter().flatten());
        for d in self.right_dials.iter().flatten().flat_map(|d| [Some(d), d.other.as_deref()]).flatten().chain(left) {
            if let Some(icon) = d.icon.as_ref().filter(|i| crate::icons::find(i).is_none()) {
                return Err(format!("{}: no icon called {icon:?}", d.label));
            }
        }
        for d in self.right_dials.iter().flatten() {
            let Some(other) = &d.other else { continue };
            if d.press.is_some() || other.press.is_some() || other.other.is_some() {
                return Err(format!("{}: pressing this dial already switches it", d.label));
            }
        }
        for (name, p) in &self.pages {
            if p.dials.iter().flatten().any(|d| d.other.is_some()) {
                return Err(format!("{name}: only a right dial can have a second job"));
            }
        }
        acts.extend(dials(&self.right_dials));
        for (name, p) in &self.pages {
            for a in dials(&p.dials) {
                if let Act::SameAsKey { key } = a {
                    match p.keys.get(key.wrapping_sub(1)) {
                        Some(Some(_)) => {}
                        _ => return Err(format!("{name}: a dial copies key {key}, which is empty")),
                    }
                }
                acts.push(a);
            }
            acts.extend(p.keys.iter().flatten().map(|k| &k.act));
            for k in p.keys.iter().flatten() {
                if let Some(Pulse::Glow { color, .. }) = &k.pulse {
                    hex(color).ok_or(format!("{}: bad pulse colour {color:?}", k.label))?;
                }
            }
        }
        for a in acts {
            for s in a.strokes() {
                Stroke::parse(s)?;
            }
        }
        Ok(())
    }
}

pub fn hex(text: &str) -> Option<[u8; 3]> {
    let v = u32::from_str_radix(text.trim_start_matches('#'), 16).ok()?;
    (text.trim_start_matches('#').len() == 6).then_some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tims_layout_loads() {
        let l = Layout::parse(include_str!("../layouts/tim.json")).unwrap();
        assert_eq!(l.pages.len(), 5);
        let flight = &l.pages["Flight"];
        assert_eq!(flight.keys[1].as_ref().unwrap().label, "Gear");
        assert_eq!(flight.keys.iter().flatten().count(), 12);
        assert_eq!(l.pages["Cargo"].keys.iter().flatten().count(), 11);
    }

    #[test]
    fn rejects_mistakes() {
        let good = include_str!("../layouts/tim.json");
        assert!(Layout::parse(&good.replace("\"keys\": \"N\"", "\"keys\": \"Nope\"")).is_err());
        assert!(Layout::parse(&good.replace("\"page\": \"Cargo\"", "\"page\": \"Cargoo\"")).is_err());
        assert!(Layout::parse(&good.replace("\"icon\": \"gear\"", "\"icon\": \"geer\"")).is_err());
        // A press cannot both switch the dial and do something else.
        let both = good.replace("\"other\":", "\"press\": { \"do\": \"tap\", \"keys\": \"N\" }, \"other\":");
        assert_ne!(both, good);
        assert!(Layout::parse(&both).is_err());
    }

    /// Tim's Travel page: five keys down the left and along the bottom, and a
    /// quantum countdown across the top right three by two.
    pub fn with_travel_page(json: &str) -> String {
        let mut v: serde_json::Value = serde_json::from_str(json).unwrap();
        let key = |keys: &str| serde_json::json!({ "label": keys, "do": "hold", "keys": keys });
        v["pages"]["Travel"] = serde_json::json!({
            "keys": [key("F1"), null, null, null, key("F2"), null, null, null, key("I"), key("Y"), null, null],
            "dials": [null, null, null],
            "panel": { "from": 2, "to": 8, "title": "QUANTUM", "seconds": "vehicle.quantum.seconds_left" }
        });
        v.to_string()
    }

    #[test]
    fn a_panel_covers_its_block() {
        let l = Layout::parse(&with_travel_page(include_str!("../layouts/tim.json"))).unwrap();
        let panel = l.pages["Travel"].panel.as_ref().unwrap();
        assert_eq!(panel.rect(), (1, 0, 3, 2));
        let covered: Vec<usize> = (0..12).filter(|&i| panel.covers(i)).collect();
        assert_eq!(covered, [1, 2, 3, 5, 6, 7]);
    }

    #[test]
    fn a_panel_may_not_hide_a_key() {
        let json = with_travel_page(include_str!("../layouts/tim.json")).replace("\"to\":8", "\"to\":9");
        assert!(Layout::parse(&json).unwrap_err().contains("covers a key"));
    }
}
