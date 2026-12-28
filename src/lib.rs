//! Luna: hlasová asistentka a povely pro hry.
//!
//! Hry:      text -> [`matcher`] -> [`engine`] (stav, potvrzení) -> [`input`] (klávesy)
//! Asistent: text -> [`local`] (pevné povely) -> [`router`] (místní model) ->
//!           [`brain`] (Claude), akce provádí [`tools`]

pub mod agenda;
pub mod alerts;
pub mod apps;
pub mod assistant;
pub mod attached;
#[cfg(windows)]
pub mod autostart;
pub mod backup;
pub mod brain;
pub mod calc;
pub mod card;
pub mod chart;
pub mod checkup;
pub mod claude_code;
pub mod clipboard;
pub mod clock;
#[cfg(windows)]
pub mod closing;
pub mod consent;
pub mod context;
pub mod day;
pub mod db;
pub mod desktop;
pub mod detail;
pub mod dev;
pub mod device;
pub mod diagram;
pub mod dialog;
pub mod dictionary;
pub mod document;
pub mod doing;
pub mod drawing;
pub mod duck;
pub mod encyclopedia;
pub mod engine;
pub mod english;
pub mod feed;
#[cfg(windows)]
pub mod files;
pub mod focus;
pub mod form;
pub mod games;
pub mod guard;
#[cfg(windows)]
pub mod gui;
pub mod habits;
pub mod handoffs;
pub mod hands;
pub mod hex;
pub mod history;
pub mod hud;
pub mod icons;
pub mod ics;
pub mod input;
#[cfg(windows)]
pub mod job;
pub mod keys;
pub mod knowledge;
pub mod labels;
pub mod learned;
pub mod library;
pub mod local;
pub mod mail;
pub mod markdown;
pub mod matcher;
pub mod mcp;
pub mod memory;
pub mod misheard;
pub mod mixed;
pub mod morning;
pub mod notes;
pub mod numbers;
pub mod on_phone;
pub mod pace;
#[cfg(windows)]
pub mod pc;
pub mod phone;
pub mod places;
pub mod plan;
pub mod policy;
pub mod profile;
pub mod projects;
pub mod proton;
pub mod recollect;
pub mod reflection;
pub mod reminders;
pub mod reply;
pub mod router;
pub mod routines;
pub mod scan;
pub mod screen;

pub mod settings;
#[cfg(windows)]
pub mod setup;
pub mod shelf;
pub mod shell;
pub mod sight;
pub mod similar;
pub mod speech;
pub mod spelling;
pub mod spending;
pub mod spoken;
pub mod steps;
pub mod stopwatch;
pub mod supertonic;
pub mod tasks;
pub mod terminal;
pub mod timers;
pub mod tools;
pub mod tracking;
#[cfg(windows)]
pub mod translating;
pub mod tray;
pub mod tuning;
pub mod tunnel;
#[cfg(windows)]
pub mod uia;
pub mod undo;
pub mod vault;
pub mod voiceprint;
pub mod vpn;
pub mod wake;
pub mod watch;
pub mod watchdog;
pub mod week;
pub mod when;
#[cfg(windows)]
pub mod window;
pub mod windows_settings;
pub mod wording;
