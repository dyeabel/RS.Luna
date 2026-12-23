//! Jarvis: hlasový asistent a povely pro hry.
//!
//! Hry:      text -> [`matcher`] -> [`engine`] (stav, potvrzení) -> [`input`] (klávesy)
//! Asistent: text -> [`local`] (bez modelu), jinak [`brain`] (Claude) -> [`tools`]

pub mod apps;
pub mod assistant;
pub mod brain;
pub mod clock;
pub mod device;
pub mod engine;
pub mod hex;
pub mod hud;
pub mod input;
pub mod keys;
pub mod local;
pub mod matcher;
pub mod memory;
pub mod profile;
pub mod settings;
pub mod speech;
pub mod spending;
pub mod tools;
#[cfg(windows)]
pub mod tray;
