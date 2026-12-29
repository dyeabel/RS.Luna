//! Povely her uvnitř asistenta: podle okna v popředí vybere profil a stiskne klávesy.
//!
//! Větu, která do profilu nepatří, vrátí asistentovi.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use anyhow::Result;

use crate::{
    engine::{CONFIRM_WINDOW, Engine, Outcome},
    hud::{Hud, State},
    input::{Sent, foreground_process, send_to_game},
    keys::{Key, parse_key},
    matcher::{FILLER, normalize},
    profile::Profile,
    reply::{Lang, Later, Text, within},
    say,
    settings::Store,
};

/// Kdo odpovídá, když větu vyřídila hra.
pub const GAME: Text = Text("hra", "game");

/// Slabší podoba ještě není pokus o herní povel („otevři Spotify“ a „otevři mapu“).
const ASK: f64 = 0.65;

#[derive(Debug, PartialEq)]
pub enum Reply {
    Pressed(String),
    /// Přepínač už v žádaném stavu je.
    AlreadySet(String),
    /// Čeká na „ano“ po dobu [`Reply::CONFIRM_WINDOW`].
    Confirm(String),
    Cancelled,
    Unsure(String),
    Failed(String),
}

impl Reply {
    pub const CONFIRM_WINDOW: Duration = CONFIRM_WINDOW;
}

struct Game {
    path: PathBuf,
    changed: Option<SystemTime>,
    name: String,
    processes: Vec<String>,
    engine: Arc<Mutex<Engine>>,
}

type Front = Box<dyn Fn() -> Option<String> + Send + Sync>;
type Press = Box<dyn Fn(&Profile, &[Key], u64) -> Result<Sent> + Send + Sync>;

struct Inner {
    dir: PathBuf,
    store: Store,
    games: Mutex<Vec<Game>>,
    /// Naposledy rozpoznaná hra. Po otevření okna Luny už v popředí není.
    last: Mutex<Option<String>>,
    front: Front,
    press: Press,
}

#[derive(Clone)]
pub struct Games(Arc<Inner>);

impl Games {
    pub fn new(dir: PathBuf, store: Store) -> Self {
        Self::with(
            dir,
            store,
            Box::new(foreground_process),
            Box::new(send_to_game),
        )
    }

    fn with(dir: PathBuf, store: Store, front: Front, press: Press) -> Self {
        Self(Arc::new(Inner {
            dir,
            store,
            games: Mutex::default(),
            last: Mutex::default(),
            front,
            press,
        }))
    }

    /// Načítá profily hned po uložení a ohlásí rozpoznanou hru.
    pub fn watch(&self, hud: Hud) {
        let games = self.clone();
        // bez odpovědi: hlídá hry, nic neříká
        std::thread::spawn(move || {
            loop {
                // Sama od sebe mluví jazykem aplikace.
                let lang = games.0.store.get().jazyk;
                for problem in games.reload() {
                    let [cs, en] =
                        [Lang::Cs, Lang::En].map(|lang| within(lang, || problem.now().to_string()));
                    // jiné údaje: táž chyba v každé řeči
                    crate::problem!("{cs}"; "{en}");
                    hud.set(State::Error, &within(lang, || problem.now().to_string()));
                }
                if let Some(name) = games.newly_seen() {
                    crate::note!("Hra v popředí: {name}"; "Game in the foreground: {name}");
                    // Rozdělanou odpověď ukazatel nepřekryje.
                    if hud.state() == State::Idle {
                        hud.source(GAME);
                        hud.set(State::Done, &name);
                    }
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }

    /// Načte nové a změněné profily, vrátí popis chyb. Nezměněné hry si
    /// nechají stav přepínačů.
    pub fn reload(&self) -> Vec<Later> {
        let mut files: Vec<PathBuf> = fs::read_dir(&self.0.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        files.sort();
        let stamps: Vec<_> = files
            .into_iter()
            .map(|p| {
                let changed = fs::metadata(&p).and_then(|m| m.modified()).ok();
                (p, changed)
            })
            .collect();

        let mut games = self.0.games.lock().unwrap();
        let same = games
            .iter()
            .map(|g| (&g.path, g.changed))
            .eq(stamps.iter().map(|(p, c)| (p, *c)));
        if same {
            return Vec::new();
        }
        let mut problems = Vec::new();
        let mut old = std::mem::take(&mut *games);
        for (path, changed) in stamps {
            if let Some(i) = old
                .iter()
                .position(|g| g.path == path && g.changed == changed)
            {
                games.push(old.swap_remove(i));
                continue;
            }
            // Vadný profil zůstane v seznamu bez procesů, aby se chyba hlásila jen jednou.
            let mut game = Game {
                name: String::new(),
                processes: Vec::new(),
                engine: Arc::new(Mutex::new(Engine::new(Profile::empty()))),
                path,
                changed,
            };
            match Profile::load(&game.path) {
                Ok(profile) => {
                    let taken = profile
                        .processes
                        .iter()
                        .find(|p| games.iter().any(|g| g.processes.contains(p)));
                    if let Some(process) = taken {
                        let name = file_name(&game.path);
                        problems.push(Later::new(|| {
                            crate::say!(
                                "{name}: program {process} už má jiný profil",
                                "{name}: the program {process} already has another profile"
                            )
                        }));
                    } else {
                        game.name = profile.name.clone();
                        game.processes = profile.processes.clone();
                        game.engine = Arc::new(Mutex::new(Engine::new(profile)));
                    }
                }
                Err(e) => problems.push(Later::new(|| format!("{e:#}"))),
            }
            games.push(game);
        }
        problems
    }

    fn enabled(&self) -> bool {
        self.0.store.get().herni_povely
    }

    fn current(&self) -> Option<(String, Arc<Mutex<Engine>>)> {
        if !self.enabled() {
            return None;
        }
        let front = (self.0.front)()?;
        let games = self.0.games.lock().unwrap();
        let game = games.iter().find(|g| g.processes.contains(&front))?;
        Some((game.name.clone(), Arc::clone(&game.engine)))
    }

    /// Název hry s profilem, která je právě v popředí.
    pub fn playing(&self) -> Option<String> {
        Some(self.current()?.0)
    }

    fn newly_seen(&self) -> Option<String> {
        let name = self.playing()?;
        let mut last = self.0.last.lock().unwrap();
        let new = last.as_ref() != Some(&name);
        *last = Some(name.clone());
        new.then_some(name)
    }

    /// Řádek do přehledu.
    pub fn status(&self) -> String {
        if let Some(name) = &*self.0.last.lock().unwrap() {
            return crate::say!("  poslední hra: {name}", "  last game: {name}");
        }
        let games = self.0.games.lock().unwrap();
        match games.iter().filter(|g| !g.processes.is_empty()).count() {
            0 => crate::reply::Text("  žádný profil hry", "  no game profile")
                .now()
                .into(),
            n => crate::say!("  počet profilů: {n}", "  number of profiles: {n}"),
        }
    }

    /// Věta patřila jinam, čekající herní povel už neplatí.
    pub fn forget_question(&self) {
        for game in &*self.0.games.lock().unwrap() {
            game.engine.lock().unwrap().cancel();
        }
    }

    /// Provede herní povel. `None` znamená, že věta patří asistentovi.
    /// Blokuje po dobu stisku. `has_other_meaning` je pravda u pevných povelů asistenta.
    pub fn command(&self, text: &str, has_other_meaning: bool) -> Option<Reply> {
        let Some((_, engine)) = self.current() else {
            self.forget_question();
            return None;
        };
        let mut engine = engine.lock().unwrap();
        let now = Instant::now();
        let was_waiting = engine.is_waiting(now);
        let outcome = engine.handle(text, now);
        let label = |i: usize| engine.profile.actions[i].label.clone();
        Some(match outcome {
            Outcome::Press(plan) => {
                let action = &engine.profile.actions[plan.action];
                let name = action.label.clone();
                let talk_key = parse_key(&self.0.store.get().klavesa).ok();
                if action.keys.iter().any(|k| Some(*k) == talk_key) {
                    return Some(Reply::Failed(say!(
                        "{name}: stejnou klávesu držíte při mluvení",
                        "{name}: you hold the same key while speaking"
                    )));
                }
                match (self.0.press)(&engine.profile, &action.keys, action.hold_ms) {
                    Ok(Sent::Yes) => {
                        engine.done(&plan);
                        Reply::Pressed(name)
                    }
                    Ok(Sent::WrongWindow(_)) => Reply::Failed(say!(
                        "{name}: v popředí není hra",
                        "{name}: the game is not in the foreground"
                    )),
                    Err(e) => Reply::Failed(format!("{name}: {e:#}")),
                }
            }
            Outcome::AlreadySet { action, on } => Reply::AlreadySet(say!(
                "{}: už je {}",
                "{}: already {}",
                label(action),
                if on {
                    Text("zapnuto", "on")
                } else {
                    Text("vypnuto", "off")
                }
                .now()
            )),
            Outcome::NeedsConfirmation { action } => Reply::Confirm(label(action)),
            // Bez čekající otázky je „stop“ nebo „ne“ určené asistentovi.
            Outcome::Cancelled if was_waiting => Reply::Cancelled,
            Outcome::Unsure(found)
                if found[0].score >= ASK && !has_other_meaning && !is_question(text) =>
            {
                let options: Vec<_> = found
                    .iter()
                    .filter(|c| c.score >= ASK)
                    .map(|c| c.phrase.as_str())
                    .collect();
                Reply::Unsure(options.join(", nebo "))
            }
            Outcome::Cancelled | Outcome::Unsure(_) | Outcome::Unknown => return None,
        })
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}

/// „Co dělá senzor X“ není nepřesně řečený povel.
fn is_question(text: &str) -> bool {
    normalize(text)
        .iter()
        .find(|w| !FILLER.contains(&w.as_str()))
        .is_some_and(|w| {
            matches!(
                w.as_str(),
                "co" | "kde" | "kdi" | "kdo" | "kam" | "proc" | "kolik" | "cim" | "k" | "na"
            ) || w.starts_with("jak")
                || w.starts_with("kter")
        })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub type Log = Arc<Mutex<Vec<String>>>;

    const PROFILE: &str = r#"
        [hra]
        nazev = "Letadlo"
        procesy = ["Hra.exe"]
        [[akce]]
        id = "senzor"
        popis = "Senzor X"
        klavesy = "LCtrl+S"
        typ = "prepinac"
        zapnout = ["zapni senzor X"]
        vypnout = ["vypni senzor X"]
        [[akce]]
        id = "zvuk"
        popis = "Motor"
        klavesy = "M"
        fraze = ["vypni zvuk"]
        [[akce]]
        id = "mapa"
        popis = "Mapa"
        klavesy = "F5"
        fraze = ["otevři mapu"]
        [[akce]]
        id = "katapult"
        popis = "Katapultáž"
        klavesy = "LShift+Delete"
        potvrdit = true
        fraze = ["katapultuj se"]
        [[akce]]
        id = "ctrl"
        popis = "Brzda"
        klavesy = "RCtrl"
        fraze = ["přibrzdi"]
    "#;

    use crate::reply::{self, Lang};

    /// Hra s profilem, okno v popředí a záznam stisků.
    pub fn fake_games(name: &str, store: Store) -> (Games, Log, Log) {
        let dir = std::env::temp_dir().join(format!("luna-hry-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("letadlo.toml"), PROFILE).unwrap();
        let (front, pressed) = (Log::default(), Log::default());
        front.lock().unwrap().push("hra.exe".into());
        let (f, p) = (Arc::clone(&front), Arc::clone(&pressed));
        let games = Games::with(
            dir,
            store,
            Box::new(move || f.lock().unwrap().last().cloned()),
            Box::new(move |profile, keys, _| {
                let a = profile.actions.iter().find(|a| a.keys == keys).unwrap();
                p.lock().unwrap().push(a.keys_text.clone());
                Ok(Sent::Yes)
            }),
        );
        assert!(games.reload().is_empty());
        (games, front, pressed)
    }

    #[test]
    fn presses_only_when_the_game_is_in_front() {
        let store = Store::in_memory();
        let (games, front, pressed) = fake_games("okno", store.clone());
        assert_eq!(
            games.command("zapni senzor x", false),
            Some(Reply::Pressed("Senzor X".into()))
        );
        assert_eq!(
            games.command("zapni senzor x", false),
            Some(Reply::AlreadySet("Senzor X: už je zapnuto".into()))
        );
        front.lock().unwrap().push("explorer.exe".into());
        assert_eq!(games.playing(), None);
        assert_eq!(games.command("vypni senzor x", false), None);
        front.lock().unwrap().pop();
        store.change(|s| s.herni_povely = false).unwrap();
        assert_eq!(games.command("vypni senzor x", false), None);
        assert_eq!(*pressed.lock().unwrap(), ["LCtrl+S"]);
    }

    #[test]
    fn other_sentences_are_left_to_the_assistant() {
        let (games, _, pressed) = fake_games("ostatni", Store::in_memory());
        for text in [
            "kolik je hodin",
            "stop",
            "ne",
            "ano",
            "otevři spotify",
            "co dělá senzor x",
            "jak se zapíná senzor x",
            "jak porazím tohohle bosse",
            "řekni mi něco o letadlech",
        ] {
            assert_eq!(games.command(text, false), None, "{text}");
        }
        // Nejistý povel se nestiskne, ale zeptá se.
        assert_eq!(
            games.command("senzor x", false),
            Some(Reply::Unsure("zapni senzor X, nebo vypni senzor X".into()))
        );
        assert_eq!(games.command("senzor x", true), None);
        assert!(pressed.lock().unwrap().is_empty());
    }

    #[test]
    fn confirmation_does_not_survive_leaving_the_game() {
        let (games, front, pressed) = fake_games("potvrzeni", Store::in_memory());
        let ask = || games.command("katapultuj se", false);
        assert_eq!(ask(), Some(Reply::Confirm("Katapultáž".into())));
        assert_eq!(games.command("ne", false), Some(Reply::Cancelled));
        ask();
        front.lock().unwrap().push("explorer.exe".into());
        assert_eq!(games.command("ano", false), None);
        front.lock().unwrap().pop();
        assert_eq!(games.command("ano", false), None);
        ask();
        assert!(matches!(
            games.command("ano", false),
            Some(Reply::Pressed(_))
        ));
        assert_eq!(*pressed.lock().unwrap(), ["LShift+Delete"]);
    }

    #[test]
    fn talk_key_is_never_pressed() {
        let (games, _, pressed) = fake_games("klavesa", Store::in_memory());
        assert!(matches!(
            games.command("přibrzdi", false),
            Some(Reply::Failed(_))
        ));
        assert!(pressed.lock().unwrap().is_empty());
    }

    #[test]
    fn taken_program_is_told_in_english() {
        let (games, _, _) = fake_games("zdvojena", Store::in_memory());
        fs::write(games.0.dir.join("zdvojeny.toml"), PROFILE).unwrap();
        let problems = games.reload();
        let english = reply::within(Lang::En, || problems[0].to_string());
        assert_eq!(
            english,
            "zdvojeny.toml: the program hra.exe already has another profile"
        );
        assert_eq!(
            problems[0].to_string(),
            "zdvojeny.toml: program hra.exe už má jiný profil"
        );
        fs::remove_dir_all(&games.0.dir).unwrap();
    }

    #[test]
    fn profiles_reload_and_broken_ones_do_not_hurt_others() {
        let (games, _, _) = fake_games("nacteni", Store::in_memory());
        games.command("zapni senzor x", false);
        let dir = &games.0.dir;
        fs::write(dir.join("vadny.toml"), "[hra").unwrap();
        fs::write(dir.join("zdvojeny.toml"), PROFILE).unwrap();
        let problems = games.reload();
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(games.reload().is_empty(), "chyba se hlásí jednou");
        // Stav přepínače nezměněné hry zůstal.
        assert!(matches!(
            games.command("zapni senzor x", false),
            Some(Reply::AlreadySet(_))
        ));
        assert_eq!(games.status(), "  počet profilů: 1");
        assert_eq!(games.newly_seen().as_deref(), Some("Letadlo"));
        assert_eq!(games.newly_seen(), None);
        assert_eq!(games.status(), "  poslední hra: Letadlo");
        fs::remove_dir_all(dir).unwrap();
        assert!(games.reload().is_empty());
        assert_eq!(games.playing(), None);
    }
}
