//! Prototyp hlasových povelů pro hry.
//!
//! text povelu -> [`matcher`] -> [`engine`] (stav, potvrzení) -> [`input`] (klávesy)

pub mod engine;
pub mod hex;
pub mod input;
pub mod keys;
pub mod matcher;
pub mod profile;
