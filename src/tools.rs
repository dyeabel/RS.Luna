//! Co Jarvis umí udělat a co k tomu potřebuje za svolení.
//!
//! O svolení rozhoduje tento kód, ne model. Text z webu by jinak mohl model
//! přemluvit, aby otevřel cizí adresu nebo si zapamatoval podstrčený pokyn.

use std::sync::OnceLock;

use anthropic::types::beta::messages::BetaTool;
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    apps::{self, App},
    device::Device,
    memory::Memory,
    notes::Notes,
    timers::Timers,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Volume {
    Up,
    Down,
    Mute,
    Unmute,
    Set(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    OpenApp(String),
    OpenUrl(String),
    Volume(Volume),
    Media(MediaKey),
    SystemStatus,
    Remember(String),
    Forget(String),
    Timer {
        seconds: u32,
        label: String,
    },
    CancelTimers,
    TimerStatus,
    Note(String),
    /// Přečte poslední poznámky nahlas.
    SpeakNotes,
    /// Vrátí poznámky modelu.
    ReadNotes,
}

#[derive(Deserialize, JsonSchema)]
struct OpenAppInput {
    /// Název aplikace, jak je v nabídce Start, např. „Spotify“
    name: String,
}

#[derive(Deserialize, JsonSchema)]
struct OpenUrlInput {
    /// Celá adresa začínající https://
    url: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum VolumeChange {
    Up,
    Down,
    Mute,
    Unmute,
    Set,
}

#[derive(Deserialize, JsonSchema)]
struct VolumeInput {
    change: VolumeChange,
    /// Procenta 0 až 100, jen pro „set“
    percent: Option<u8>,
}

#[derive(Deserialize, JsonSchema)]
struct MediaInput {
    key: MediaKey,
}

#[derive(Deserialize, JsonSchema)]
struct EmptyInput {}

#[derive(Deserialize, JsonSchema)]
struct FactInput {
    /// Jedna krátká věta
    fact: String,
}

#[derive(Deserialize, JsonSchema)]
struct TimerInput {
    /// Za kolik sekund, nejvýš 86400
    seconds: u32,
    /// Co se má po uplynutí připomenout, může být prázdné
    label: String,
}

#[derive(Deserialize, JsonSchema)]
struct NoteInput {
    text: String,
}

pub fn definitions() -> Vec<BetaTool> {
    vec![
        BetaTool::for_type::<OpenAppInput>("open_app")
            .description("Otevře aplikaci nainstalovanou na počítači uživatele."),
        BetaTool::for_type::<OpenUrlInput>("open_url")
            .description("Otevře webovou stránku v prohlížeči uživatele. Obsah stránky nevrací."),
        BetaTool::for_type::<VolumeInput>("volume")
            .description("Změní hlasitost počítače. Vrací výslednou hodnotu v procentech."),
        BetaTool::for_type::<MediaInput>("media")
            .description("Ovládá přehrávání hudby nebo videa. play_pause mezi stavy přepíná."),
        BetaTool::for_type::<EmptyInput>("system_status")
            .description("Vytížení procesoru, paměť a doba od spuštění počítače."),
        BetaTool::for_type::<FactInput>("remember").description(
            "Natrvalo si zapamatuje fakt o uživateli. Použij, když o to požádá nebo sdělí trvalou preferenci.",
        ),
        BetaTool::for_type::<FactInput>("forget")
            .description("Smaže fakt z trvalé paměti. Zadej přesné znění z paměti."),
        BetaTool::for_type::<TimerInput>("set_timer").description(
            "Po uplynutí doby uživatele upozorní. Žádnou jinou akci odložit neumí.",
        ),
        BetaTool::for_type::<NoteInput>("add_note").description("Přidá poznámku do poznámek uživatele."),
        BetaTool::for_type::<EmptyInput>("read_notes")
            .description("Vrátí posledních 30 poznámek uživatele s datem."),
    ]
    .into_iter()
    .map(|t| t.eager_input_streaming(true))
    .collect()
}

impl Action {
    pub fn from_call(name: &str, input: &Value) -> Result<Self> {
        fn parse<T: DeserializeOwned>(input: &Value) -> Result<T> {
            serde_json::from_value(input.clone()).context("neplatné parametry")
        }
        Ok(match name {
            "open_app" => Self::OpenApp(parse::<OpenAppInput>(input)?.name),
            "open_url" => {
                let url = parse::<OpenUrlInput>(input)?.url;
                check_url(&url)?;
                Self::OpenUrl(url)
            }
            "volume" => {
                let v: VolumeInput = parse(input)?;
                Self::Volume(match (v.change, v.percent) {
                    (VolumeChange::Up, _) => Volume::Up,
                    (VolumeChange::Down, _) => Volume::Down,
                    (VolumeChange::Mute, _) => Volume::Mute,
                    (VolumeChange::Unmute, _) => Volume::Unmute,
                    (VolumeChange::Set, Some(p @ 0..=100)) => Volume::Set(p),
                    (VolumeChange::Set, _) => bail!("percent musí být 0 až 100"),
                })
            }
            "media" => Self::Media(parse::<MediaInput>(input)?.key),
            "system_status" => Self::SystemStatus,
            "remember" => Self::Remember(parse::<FactInput>(input)?.fact),
            "forget" => Self::Forget(parse::<FactInput>(input)?.fact),
            "set_timer" => {
                let t: TimerInput = parse(input)?;
                Self::Timer {
                    seconds: t.seconds,
                    label: t.label,
                }
            }
            "add_note" => Self::Note(parse::<NoteInput>(input)?.text),
            "read_notes" => Self::ReadNotes,
            _ => bail!("neznámý nástroj {name}"),
        })
    }

    /// Otázka pro uživatele, když akce potřebuje jeho svolení.
    ///
    /// `untrusted`: v rozhovoru už je text z webu, který mohl akci podstrčit.
    pub fn question(&self, untrusted: bool) -> Option<String> {
        match self {
            Self::Forget(fact) => Some(format!("Mám zapomenout: {fact}?")),
            Self::OpenUrl(url) if untrusted => Some(format!("Mám otevřít stránku {url}?")),
            Self::Remember(fact) if untrusted => Some(format!("Mám si zapamatovat: {fact}?")),
            Self::Note(text) if untrusted => Some(format!("Mám si poznamenat: {text}?")),
            _ => None,
        }
    }
}

fn check_url(url: &str) -> Result<()> {
    let host = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .context("povolené jsou jen adresy http a https")?
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    ensure!(
        !host.is_empty()
            && !host.contains(['@', '\\', '%'])
            && !url
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '"'),
        "neplatná adresa"
    );
    Ok(())
}

pub struct Tools {
    device: Box<dyn Device>,
    pub memory: Memory,
    pub notes: Notes,
    pub timers: Timers,
    apps: OnceLock<Vec<App>>,
}

impl Tools {
    pub fn new(device: Box<dyn Device>, memory: Memory, notes: Notes) -> Self {
        Self {
            device,
            memory,
            notes,
            timers: Timers::default(),
            apps: OnceLock::new(),
        }
    }

    /// Oznámení časovačů, které právě doběhly. Upozorní i pípnutím.
    pub fn due_timers(&self) -> Vec<String> {
        let due = self.timers.due();
        if !due.is_empty() {
            self.device.beep();
        }
        due
    }

    /// Načtení trvá asi sekundu, proto se volá na pozadí hned po startu.
    pub fn load_apps(&self) {
        if self.apps.get().is_none() {
            let _ = self.apps.set(apps::installed().unwrap_or_default());
        }
    }

    pub fn set_apps(&self, apps: Vec<App>) {
        let _ = self.apps.set(apps);
    }

    pub fn find_app(&self, name: &str) -> Result<&App> {
        self.load_apps();
        apps::find(self.apps.get().map(Vec::as_slice).unwrap_or_default(), name)
    }

    pub fn run(&self, action: &Action) -> Result<String> {
        Ok(match action {
            Action::OpenApp(name) => {
                let app = self.find_app(name)?;
                self.device.open_app(app)?;
                format!("Otevírám {}.", app.name)
            }
            Action::OpenUrl(url) => {
                self.device.open_url(url)?;
                "Stránka se otevírá.".into()
            }
            Action::Volume(change) => {
                let percent = self.device.volume(*change)?;
                match change {
                    Volume::Mute => "Zvuk je vypnutý.".into(),
                    Volume::Unmute => format!("Zvuk je zapnutý, hlasitost {percent} procent."),
                    _ => format!("Hlasitost {percent} procent."),
                }
            }
            Action::Media(key) => {
                self.device.media(*key)?;
                "Hotovo.".into()
            }
            Action::SystemStatus => system_status()?,
            Action::Remember(fact) => {
                self.memory.remember(fact)?;
                "Zapamatováno.".into()
            }
            Action::Forget(fact) => {
                self.memory.forget(fact)?;
                "Zapomenuto.".into()
            }
            Action::Timer { seconds, label } => self.timers.set(*seconds, label)?,
            Action::CancelTimers => self.timers.cancel(),
            Action::TimerStatus => self.timers.remaining(),
            Action::Note(text) => {
                self.notes.add(text)?;
                format!("Poznamenáno: {}.", text.trim_end_matches('.'))
            }
            Action::SpeakNotes => self.notes.spoken()?,
            Action::ReadNotes => match self.notes.last(30)? {
                notes if notes.is_empty() => "Žádné poznámky.".into(),
                notes => notes.join("\n"),
            },
        })
    }
}

fn system_status() -> Result<String> {
    use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
    let what = RefreshKind::nothing()
        .with_cpu(CpuRefreshKind::nothing().with_usage())
        .with_memory(MemoryRefreshKind::nothing().with_ram());
    let mut system = System::new_with_specifics(what)?;
    // Vytížení je rozdíl dvou měření.
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_specifics(what);
    let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
    let uptime = System::uptime()? / 60;
    Ok(format!(
        "Procesor {:.0} procent, paměť {:.0} z {:.0} gigabajtů, počítač běží {} hodin a {} minut.",
        system.global_cpu_usage(),
        gb(system.used_memory()),
        gb(system.total_memory()),
        uptime / 60,
        uptime % 60
    ))
}

#[cfg(test)]
pub mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;

    #[derive(Clone, Default)]
    pub struct Fake(pub Arc<Mutex<Vec<String>>>);

    impl Fake {
        fn log(&self, what: String) -> Result<()> {
            self.0.lock().unwrap().push(what);
            Ok(())
        }
    }

    impl Device for Fake {
        fn open_app(&self, app: &App) -> Result<()> {
            self.log(format!("app {}", app.name))
        }
        fn open_url(&self, url: &str) -> Result<()> {
            self.log(format!("url {url}"))
        }
        fn volume(&self, change: Volume) -> Result<u8> {
            self.log(format!("volume {change:?}"))?;
            Ok(40)
        }
        fn media(&self, key: MediaKey) -> Result<()> {
            self.log(format!("media {key:?}"))
        }
        fn beep(&self) {
            let _ = self.log("beep".into());
        }
    }

    pub fn fake_tools(name: &str) -> (Tools, Fake) {
        let path = std::env::temp_dir()
            .join(format!("jarvis-test-{}-{name}", std::process::id()))
            .join("pamet.txt");
        let _ = std::fs::remove_file(&path);
        let fake = Fake::default();
        let notes = Notes::new(path.with_file_name("poznamky.txt"));
        let tools = Tools::new(Box::new(fake.clone()), Memory::open(path).unwrap(), notes);
        tools.set_apps(
            ["Spotify", "Google Chrome"]
                .map(|n| App {
                    name: n.into(),
                    id: n.into(),
                })
                .to_vec(),
        );
        (tools, fake)
    }

    #[test]
    fn calls_are_validated() {
        let ok = |n, v| Action::from_call(n, &v).unwrap();
        assert_eq!(
            ok("volume", json!({"change": "set", "percent": 30})),
            Action::Volume(Volume::Set(30))
        );
        assert_eq!(
            ok("open_url", json!({"url": "https://seznam.cz/a?b=1"})),
            Action::OpenUrl("https://seznam.cz/a?b=1".into())
        );
        for (name, input) in [
            ("volume", json!({"change": "set"})),
            ("volume", json!({"change": "set", "percent": 101})),
            ("volume", json!({})),
            (
                "open_url",
                json!({"url": "file:///C:/Windows/System32/calc.exe"}),
            ),
            ("open_url", json!({"url": "shell:startup"})),
            (
                "open_url",
                json!({"url": "https://seznam.cz@evil.example/"}),
            ),
            ("open_url", json!({"url": "https://a.cz/ \"--flag"})),
            ("open_url", json!({"url": "https://"})),
            ("format_disk", json!({})),
        ] {
            assert!(Action::from_call(name, &input).is_err(), "{name} {input}");
        }
    }

    #[test]
    fn web_content_requires_consent() {
        let url = Action::OpenUrl("https://a.cz".into());
        assert!(url.question(false).is_none());
        assert!(url.question(true).is_some());
        assert!(Action::Remember("x".into()).question(true).is_some());
        assert!(Action::Forget("x".into()).question(false).is_some());
        assert!(Action::Volume(Volume::Up).question(true).is_none());
    }

    #[test]
    fn every_tool_is_handled() {
        for tool in definitions() {
            let error = Action::from_call(&tool.name, &json!({}));
            assert!(
                !format!("{error:?}").contains("neznámý nástroj"),
                "{}",
                tool.name
            );
        }
    }
}
