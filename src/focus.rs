//! Režim soustředění: „hodinu se soustředím“, „neruš mě do tří“.
//!
//! Do konce Luna ohlašuje jen připomínky a časovače, zbytek si nechá a na konci ho řekne
//! najednou. Vybraným aplikacím vypne zvuk. Windows si vypnutý zvuk pamatují, proto se
//! ukládá, komu ho vrátit, i přes restart Luny a zavření té aplikace.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    device::Device,
    matcher::normalize,
    reply::Text,
    say,
    when::{self, Found},
};

const TABLE: &str = "soustredeni";
const USUALLY: i64 = 60 * 60;
const LONGEST: i64 = 12 * 60 * 60;
/// Jak často se hledá aplikace, která se ozvala až později.
const EVERY: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Do kdy, viz [`Now::stamp`].
    Start(i64),
    End,
    Ask,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    /// Konec v místním čase, dokud soustředění trvá.
    konec: Option<i64>,
    /// Komu Luna vypnula zvuk a dluží jeho zapnutí.
    ztlumene: Vec<String>,
    /// Aplikace, na které už sáhl. Kdo si zvuk zapne zpátky, tomu se nechá.
    #[serde(skip)]
    checked: Vec<String>,
    /// Odložená oznámení a jestli jsou z anonymního režimu.
    #[serde(skip)]
    held: Vec<(String, bool)>,
    #[serde(skip)]
    looked: Option<Instant>,
}

pub struct Focus {
    db: Db,
    state: Mutex<State>,
}

impl Focus {
    pub fn open(db: Db) -> Result<Self> {
        let saved: Option<State> = db.load(TABLE)?.into_iter().next();
        Ok(Self {
            db,
            state: Mutex::new(saved.unwrap_or_default()),
        })
    }

    fn save(&self, state: &State) {
        // V anonymním režimu se nezapíše ani to, že se uživatel soustředí.
        if self.db.is_anonymous() {
            return;
        }
        if let Err(e) = self.db.save(TABLE, &[state]) {
            crate::problem!(
                "soustředění nejde uložit: {e:#}";
                "the focus session cannot be saved: {e:#}"
            );
        }
    }

    pub fn is_on(&self) -> bool {
        self.state.lock().unwrap().konec.is_some()
    }

    pub fn start(&self, until: i64, now: Now, device: &dyn Device) -> Result<String> {
        let length = until - now.stamp();
        ensure!(
            length > 0,
            say!("ten čas už minul", "that time has already passed")
        );
        ensure!(
            length <= LONGEST,
            say!("nejvýš na dvanáct hodin", "twelve hours at most")
        );
        {
            let mut state = self.state.lock().unwrap();
            state.konec = Some(until);
            state.checked = state.ztlumene.clone();
            state.looked = None;
            self.save(&state);
        }
        self.check(device);
        let muted = self.state.lock().unwrap().ztlumene.join(", ");
        let muted = match muted.as_str() {
            "" => String::new(),
            names => say!(" Zvuk jsem vypnula: {names}.", " I muted: {names}."),
        };
        Ok(say!(
            "Dobře, do {} vás nebudu rušit, ozvou se jen připomínky a časovače.{muted}",
            "Okay, I will not disturb you until {}, only reminders and timers will come through.{muted}",
            Now::from_stamp(until).time()
        ))
    }

    /// Skončí a řekne, co se mezitím stalo. Druhá hodnota: nesmí se to nikam zapsat.
    pub fn end(&self, device: &dyn Device) -> Option<(String, bool)> {
        let held = {
            let mut state = self.state.lock().unwrap();
            state.konec.take()?;
            state.looked = None;
            self.save(&state);
            std::mem::take(&mut state.held)
        };
        self.check(device);
        let hidden = held.iter().any(|(_, hidden)| *hidden);
        let news: Vec<&str> = held.iter().map(|(text, _)| text.as_str()).collect();
        let news = match news[..] {
            [] => say!("Nic vám neuteklo.", "You did not miss anything."),
            _ => say!("Mezitím: {}", "Meanwhile: {}", news.join(" ")),
        };
        let said = say!("Soustředění skončilo. {news}", "Focus time is over. {news}");
        Some((said, hidden))
    }

    /// Konec, pokud na něj přišel čas.
    pub fn due(&self, now: Now, device: &dyn Device) -> Option<(String, bool)> {
        let over = self.state.lock().unwrap().konec? <= now.stamp();
        over.then(|| self.end(device))?
    }

    /// Nechá si oznámení na konec. Mimo soustředění ho vrátí, ať se řekne hned.
    pub fn hold(&self, notice: (String, bool)) -> Option<(String, bool)> {
        let mut state = self.state.lock().unwrap();
        if state.konec.is_none() {
            return Some(notice);
        }
        state.held.push(notice);
        None
    }

    /// Konec anonymního režimu, co v něm přišlo, se zahodí.
    pub fn forget_hidden(&self) {
        self.state
            .lock()
            .unwrap()
            .held
            .retain(|(_, hidden)| !hidden);
    }

    pub fn spoken(&self, now: Now) -> String {
        let state = self.state.lock().unwrap();
        let Some(end) = state.konec else {
            return Text(
                "Soustředění teď zapnuté není.",
                "Focus mode is not on right now.",
            )
            .now()
            .into();
        };
        let minutes = ((end - now.stamp()).max(0) + 59) / 60;
        let waiting = match state.held.len() {
            0 => String::new(),
            n => say!(" Odložených oznámení: {n}.", " Notices held back: {n}."),
        };
        say!(
            "Soustředíte se do {}, zbývá {minutes} min.{waiting}",
            "You are focusing until {}, {minutes} min left.{waiting}",
            Now::from_stamp(end).time()
        )
    }

    /// Je čas podívat se po aplikacích?
    pub fn is_due(&self) -> bool {
        let state = self.state.lock().unwrap();
        (state.konec.is_some() || !state.ztlumene.is_empty())
            && state.looked.is_none_or(|at| at.elapsed() > EVERY)
    }

    /// Vypne zvuk vybraným aplikacím, po skončení ho zase zapne.
    pub fn check(&self, device: &dyn Device) {
        let mut state = self.state.lock().unwrap();
        state.looked = Some(Instant::now());
        let before = state.ztlumene.clone();
        let mute = |app: &str, on| {
            let done = device.mute(app, on);
            done.inspect_err(|e| {
                crate::problem!(
                    "zvuk aplikace: {e:#}";
                    "application sound: {e:#}"
                )
            })
            .unwrap_or_default()
        };
        if state.konec.is_none() {
            // Zavřená aplikace počká, až se zase ozve.
            state.ztlumene.retain(|app| mute(app, false).is_none());
        } else {
            let chosen = self.db.store().get().soustredeni_ztlumit;
            for app in chosen.split(',').map(str::trim).filter(|a| !a.is_empty()) {
                if state.checked.iter().any(|c| c == app) {
                    continue;
                }
                if let Some(was_muted) = mute(app, true) {
                    state.checked.push(app.into());
                    // Co měl uživatel ztlumené sám, ztlumené zůstane.
                    if !was_muted {
                        state.ztlumene.push(app.into());
                    }
                }
            }
        }
        if state.ztlumene != before {
            self.save(&state);
        }
    }
}

/// „Hodinu se soustředím“, „neruš mě do tří“, „konec soustředění“
pub fn request(text: &str, now: Now) -> Option<Request> {
    const AROUND: &[&str] = &[
        "luno",
        "tak",
        "ted",
        "hele",
        "prosim",
        "te",
        "se",
        "si",
        "me",
        "mi",
        "ja",
        "uz",
        "chci",
        "chtel",
        "bich",
        "budu",
        "potrebuju",
        "potrebuji",
        "musim",
        "jdu",
        "zapni",
        "spust",
        "zacni",
        "dej",
        "rezim",
        "na",
        "a",
        "nasledujici",
        "pristi",
        "jeste",
        "aspon",
        "od",
        "do",
    ];
    let words = normalize(text);
    let has = |all: &[&str]| words.iter().any(|w| all.contains(&w.as_str()));
    // „Soustřeď se“ patří Luně a „nemůžu se soustředit“ není povel.
    let is_topic =
        |w: &str| w.starts_with("soustredi") || w.starts_with("soustreden") || is_undisturbed(w);
    let topic = words.iter().position(|w| is_topic(w));
    if words.len() > 16 {
        return None;
    }
    let ends = [
        "konec", "vipni", "zrus", "ukonci", "skonci", "prestan", "stop",
    ];
    let short = words.len() <= 6;
    if short
        && (has(&["nesoustredim"]) && has(&["uz"])
            || has(&["zase", "uz"]) && has(&["rusit"]) && has(&["muzes", "smis"])
            || topic.is_some() && has(&ends))
    {
        return Some(Request::End);
    }
    let topic = topic?;
    if words.len() <= 8 && has(&["kolik", "dlouho", "kdi", "zbiva"]) {
        return Some(Request::Ask);
    }
    // „V osm se budu soustředit“ je plán, ne začátek.
    if has(&["v", "ve", "zitra", "az", "kdiz", "jak", "proc"]) {
        return None;
    }
    let (until, rest) = until(&words, now)?;
    // „Soustředím se na prezentaci“: na co, je jedno.
    let what = rest
        .iter()
        .position(|w| w == "na")
        .filter(|at| !is_undisturbed(&words[topic]) && rest[..*at].iter().any(|w| is_topic(w)));
    let rest = &rest[..what.unwrap_or(rest.len())];
    let known = |w: &String| AROUND.contains(&w.as_str()) || is_topic(w);
    rest.iter().all(known).then_some(Request::Start(until))
}

/// „neruš“, „nerušit“, „nerušte“, „nevyrušuj“
fn is_undisturbed(word: &str) -> bool {
    ["nerus", "nevirus"].iter().any(|p| word.starts_with(p))
}

/// Konec a slova, která k němu nepatří. Bez času za hodinu, s nejasným časem nic.
fn until(words: &[String], now: Now) -> Option<(i64, Vec<String>)> {
    if let Some(at) = words.iter().position(|w| w == "do") {
        // „Do tří“ je stejný čas jako „ve tři“.
        let time = format!("v {}", words[at + 1..].join(" "));
        let (Found::At(when), rest) = when::find(&time, now, false) else {
            return None;
        };
        return Some((when.at, [&words[..at], &rest[..]].concat()));
    }
    for at in 0..words.len() {
        let time = format!("za {}", words[at..].join(" "));
        // Zbylo-li „za“, našlo se něco jiného než doba, třeba „ve dvě hodiny“.
        if let (Found::At(when), rest) = when::find(&time, now, false)
            && !rest.iter().any(|w| w == "za")
        {
            return Some((when.at, [&words[..at], &rest[..]].concat()));
        }
    }
    Some((now.stamp() + USUALLY, words.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wishes_to_focus_are_understood() {
        let now = Now::parse("2026-12-24 10:00:00").unwrap();
        for (text, end) in [
            ("Hodinu se soustředím.", "11:00"),
            ("Luno, teď se budu půl hodiny soustředit", "10:30"),
            ("Zapni režim soustředění na 45 minut", "10:45"),
            ("neruš mě do tří", "15:00"),
            ("Nerušit dvě hodiny.", "12:00"),
            ("Potřebuji se soustředit", "11:00"),
            ("hodinu a půl mě neruš", "11:30"),
            ("Soustředím se na prezentaci.", "11:00"),
            ("Budu se hodinu soustředit na daňové přiznání", "11:00"),
        ] {
            let Some(Request::Start(at)) = request(text, now) else {
                panic!("{text}");
            };
            assert_eq!(Now::from_stamp(at).time(), end, "{text}");
        }
        for text in [
            "Konec soustředění",
            "už se nesoustředím",
            "vypni režim soustředění",
            "už mě můžeš zase rušit",
        ] {
            assert_eq!(request(text, now), Some(Request::End), "{text}");
        }
        for text in [
            "Jak dlouho se ještě soustředím?",
            "kolik zbývá do konce soustředění",
        ] {
            assert!(
                matches!(request(text, now), Some(Request::Ask | Request::End)),
                "{text}"
            );
        }
        for text in [
            "Soustřeď se na otázku",
            "Nemůžu se soustředit",
            "Jak se lépe soustředit?",
            "Zítra se budu hodinu soustředit",
            "Najdi hudbu na soustředění",
            "Soustředěný olej za hodinu",
            "připomeň mi za hodinu zubaře",
            "ruší mě ten hluk",
        ] {
            assert_eq!(request(text, now), None, "{text}");
        }
        // Věty, na kterých se Luna měří, chtějí něco jiného.
        let sets = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/mereni")).unwrap();
        let sets = sets.map(|f| f.unwrap().path());
        // `pravidla.tsv` a `dvojice.tsv` měřicí sady nejsou, mají všechny povely, i vracení.
        let rules = |f: &std::path::Path| f.ends_with("pravidla.tsv") || f.ends_with("dvojice.tsv");
        for file in sets.filter(|f| f.extension().is_some_and(|e| e == "tsv") && !rules(f)) {
            for line in std::fs::read_to_string(&file).unwrap().lines() {
                let text = line.split('\t').next().unwrap();
                assert_eq!(request(text, now), None, "{text}");
                assert!(!crate::undo::is_wanted(text), "{text}");
            }
        }
    }
}
