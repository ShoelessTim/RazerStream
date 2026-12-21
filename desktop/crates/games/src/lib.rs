//! What a game shows on the deck. Each game turns its own state into the same
//! twelve tiles, so drawing and hardware code never know which game is running.
//!
//! Star Citizen is absent on purpose: its developer licence bars use of the SDK
//! in a general purpose product, so it belongs in a separate add-on.

pub mod elite;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Off,
    On,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub label: &'static str,
    pub value: String,
    pub tone: Tone,
}

pub type Page = [Tile; 12];
