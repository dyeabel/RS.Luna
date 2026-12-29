//! Časovače. Jsou v databázi, takže doběhnou i po restartu.

use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    reply::{self, Lang, Text},
    say,
    undo::Change,
    week::count,
};

const MAX: usize = 20;
const LONGEST: u32 = 24 * 3600;
const NONE: Text = Text("Žádný časovač neběží.", "No timer is running.");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    /// Místní čas v sekundách, viz [`Now::stamp`].
    pub(crate) ends: i64,
    pub(crate) seconds: u32,
    pub(crate) label: String,
    /// Řeč, ve které byl založený, tou se i ohlásí.
    #[serde(default)]
    pub(crate) jazyk: Lang,
    /// Z anonymního režimu, takže jen v paměti.
    #[serde(skip)]
    anonymous: bool,
}

impl Timer {
    /// „vajíčka“, bez názvu „10 minut“
    pub(crate) fn name(&self) -> String {
        match self.label.trim_end_matches(['.', '!', '?']) {
            "" => spoken(self.seconds),
            label => label.into(),
        }
    }

    /// Skládá se z uložených polí, viz [`crate::tools::Item::id`].
    pub(crate) fn id(&self) -> String {
        format!("{} {} {}", self.ends, self.seconds, self.label)
    }

    /// „vajíčka, zbývá 5 minut“
    pub(crate) fn said(&self, now: Now) -> String {
        say!(
            "{}, zbývá {}",
            "{}, {} left",
            self.name(),
            spoken(self.left(now))
        )
    }

    fn left(&self, now: Now) -> u32 {
        (self.ends - now.stamp()).max(0) as u32
    }

    pub(crate) fn announced(&self, late: bool) -> String {
        reply::within(self.jazyk, || {
            let what = match self.label.trim_end_matches(['.', '!', '?']) {
                "" => String::new(),
                label => say!(" Zadání bylo: {label}.", " It was for: {label}."),
            };
            let late = match late {
                true => say!(" už dávno", " a while ago"),
                false => String::new(),
            };
            let (long, before) = (spoken(self.seconds), described(self.seconds));
            // jiné údaje: anglický tvar
            say!(
                "Časovač na {long}{late} skončil.{what}",
                "The {before} timer finished{late}.{what}"
            )
        })
    }
}

const TABLE: &str = "casovace";

pub struct Timers {
    db: Db,
    list: Mutex<Vec<Timer>>,
}

impl Timers {
    pub fn open(db: Db) -> Result<Self> {
        Ok(Self {
            list: Mutex::new(db.load(TABLE)?),
            db,
        })
    }

    /// Nezapsaný časovač pořád běží, jen by nepřežil restart.
    fn store(&self, timers: &[Timer]) {
        let kept: Vec<&Timer> = timers.iter().filter(|t| !t.anonymous).collect();
        if let Err(e) = self.db.save(TABLE, &kept) {
            crate::problem!("časovače nejdou uložit: {e:#}"; "the timers cannot be saved: {e:#}");
        }
    }

    pub fn set(&self, seconds: u32, label: &str) -> Result<String> {
        ensure!(
            (1..=LONGEST).contains(&seconds),
            say!(
                "časovač může být nejvýš na 24 hodin",
                "a timer can be at most 24 hours"
            )
        );
        let mut timers = self.list.lock().unwrap();
        ensure!(
            timers.len() < MAX,
            say!(
                "běží už příliš mnoho časovačů",
                "too many timers are running already"
            )
        );
        timers.push(Timer {
            ends: Now::local().stamp() + i64::from(seconds),
            seconds,
            label: label.trim().to_string(),
            jazyk: reply::current(),
            anonymous: self.db.is_anonymous(),
        });
        self.store(&timers);
        let (long, before) = (spoken(seconds), described(seconds));
        // jiné údaje: anglický tvar
        Ok(say!(
            "Časovač na {long} běží.",
            "The {before} timer is running."
        ))
    }

    /// Vyjme časovače, které právě doběhly, a vrátí, co se má oznámit.
    #[cfg(test)]
    pub fn due(&self) -> Vec<(String, bool)> {
        let done = self.due_in().into_iter();
        done.map(|(said, hidden, _)| (said, hidden)).collect()
    }

    /// Jako `due`, a u každého řeč, ve které zazní.
    pub fn due_in(&self) -> Vec<(String, bool, Lang)> {
        let mut done = Vec::new();
        let now = Now::local().stamp();
        let mut timers = self.list.lock().unwrap();
        timers.retain(|t| {
            let ended = t.ends <= now;
            if ended {
                let text = t.announced(now - t.ends > 60);
                done.push((text, t.anonymous || self.db.is_anonymous(), t.jazyk));
            }
            !ended
        });
        if !done.is_empty() {
            self.store(&timers);
        }
        done
    }

    /// Kdy který časovač skončí a co se pak ohlásí. Bez těch z anonymního režimu.
    #[cfg(test)]
    pub fn upcoming(&self) -> Vec<(i64, String)> {
        let all = self.upcoming_in().into_iter();
        all.map(|(at, said, _)| (at, said)).collect()
    }

    pub fn upcoming_in(&self) -> Vec<(i64, String, Lang)> {
        let timers = self.list.lock().unwrap();
        let known = timers.iter().filter(|t| !t.anonymous);
        known
            .map(|t| (t.ends, t.announced(false), t.jazyk))
            .collect()
    }

    pub fn all(&self) -> Vec<Timer> {
        self.list.lock().unwrap().clone()
    }

    /// Vrátí dřívější změnu. `false`, když zrušené časovače mezitím doběhly.
    pub fn put_back(&self, change: &Change<Timer>) -> bool {
        let now = Now::local().stamp();
        let mut timers = self.list.lock().unwrap();
        let mut next = change.undone(&timers);
        next.retain(|t| t.ends > now || !change.is_removed(t));
        let changed = next != *timers;
        self.store(&next);
        *timers = next;
        changed
    }

    /// Zruší jeden podle [`Timer::id`].
    pub fn cancel_one(&self, id: &str) -> Result<()> {
        let mut timers = self.list.lock().unwrap();
        let at = timers.iter().position(|t| t.id() == id);
        timers.remove(at.context(say!("takový časovač neběží", "no such timer is running"))?);
        self.store(&timers);
        Ok(())
    }

    pub fn cancel(&self) -> String {
        let mut timers = self.list.lock().unwrap();
        let count = timers.len();
        timers.clear();
        if count > 0 {
            self.store(&timers);
        }
        match count {
            0 => NONE.now(),
            1 => Text("Časovač je zrušený.", "The timer is cancelled.").now(),
            _ => Text(
                "Všechny časovače jsou zrušené.",
                "All timers are cancelled.",
            )
            .now(),
        }
        .into()
    }

    pub fn remaining(&self) -> String {
        let (timers, now) = (self.list.lock().unwrap(), Now::local());
        match &timers[..] {
            [] => NONE.now().into(),
            [one] => say!(
                "Do konce časovače zbývá {}.",
                "{} left on the timer.",
                spoken(one.left(now))
            ),
            all => {
                let all: Vec<_> = all.iter().map(|t| t.said(now)).collect();
                say!("Časovače: {}.", "Timers: {}.", all.join("; "))
            }
        }
    }
}

/// Doba před anglickým „timer“, čísla slovy: „ten minute“, „one hour and five minute“.
fn described(seconds: u32) -> String {
    let parts = [
        (seconds / 3600, "hour"),
        (seconds / 60 % 60, "minute"),
        (seconds % 60, "second"),
    ];
    let parts = parts.iter().filter(|(n, _)| *n > 0);
    let parts: Vec<_> = parts.map(|(n, unit)| format!("{n} {unit}")).collect();
    crate::spoken::in_english_words(&parts.join(" and "))
}

/// Doba ve 4. pádě: „2 hodiny a 5 minut“.
pub(crate) fn spoken(seconds: u32) -> String {
    let part = |n: u32, [one, few, many, english]: [&str; 4]| {
        (n > 0).then(|| match reply::current() {
            Lang::Cs => count(n as usize, one, few, many),
            Lang::En => reply::count(n as usize, english, &format!("{english}s")),
        })
    };
    let parts: Vec<_> = [
        part(seconds / 3600, ["hodinu", "hodiny", "hodin", "hour"]),
        part(seconds / 60 % 60, ["minutu", "minuty", "minut", "minute"]),
        part(seconds % 60, ["sekundu", "sekundy", "sekund", "second"]),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        say!("0 sekund", "0 seconds")
    } else {
        parts.join(Text(" a ", " and ").now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn durations_sound_right() {
        assert_eq!(spoken(3600), "1 hodinu");
        assert_eq!(spoken(7500), "2 hodiny a 5 minut");
        assert_eq!(spoken(90), "1 minutu a 30 sekund");
    }

    #[test]
    fn runs_out_once() {
        let db = Db::in_memory(Store::in_memory());
        let timers = Timers::open(db.clone()).unwrap();
        assert!(timers.set(0, "").is_err());
        assert!(timers.set(LONGEST + 1, "").is_err());
        timers.set(60, "vypnout troubu.").unwrap();
        timers.set(600, "").unwrap();
        let upcoming = timers.upcoming();
        assert_eq!(upcoming.len(), 2);
        assert_eq!(upcoming[1].1, "Časovač na 10 minut skončil.");
        assert!(timers.due().is_empty());
        assert!(timers.remaining().contains("1 minutu") || timers.remaining().contains("59"));
        let timers = Timers::open(db.clone()).unwrap();
        timers.list.lock().unwrap()[0].ends = Now::local().stamp();
        assert_eq!(
            timers.due(),
            [(
                "Časovač na 1 minutu skončil. Zadání bylo: vypnout troubu.".to_string(),
                false
            )]
        );
        assert!(timers.due().is_empty());
        assert_eq!(timers.cancel(), "Časovač je zrušený.");
        assert!(timers.remaining().contains("neběží"));
    }
}
