//! Star Citizen pages for the Stream Controller that take on the look of the
//! ship you are flying. Unofficial; not affiliated with or endorsed by Cloud
//! Imperium Games. It reads a telemetry file on the same PC and sends
//! ordinary key presses, one per deliberate press; it never automates play.
//! Spoken alerts only ask VoiceAttack for the commands you name.

pub mod alerts;
pub mod draw;
pub mod engine;
pub mod feed;
pub mod icons;
pub mod keys;
pub mod layout;
pub mod looks;
pub mod output;
pub mod pages;
pub mod volume;
