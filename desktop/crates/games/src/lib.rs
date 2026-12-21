//! What a game shows on the deck. Each game turns its own state into the same
//! twelve tiles, so drawing and hardware code never know which game is running.
//!
//! Star Citizen lives in its own crate, `starcitizen`, as a separate add-on.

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
