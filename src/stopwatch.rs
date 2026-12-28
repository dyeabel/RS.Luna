//! Stopky. Jsou jedny a v databázi, takže běží dál i po restartu.

use std::sync::Mutex;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{db::Db, reply::Text, say, timers::spoken, undo::Change};

const TABLE: &str = "stopky";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    Start,
    Show,
    Stop,
    Resume,
    Reset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// Odkdy běží, ve světovém čase. Nic, když stojí.
    pub since: Option<i64>,
    /// Sekundy naměřené dřív, než se naposledy rozběhly.
    pub before: i64,
    /// Z anonymního režimu, takže jen v paměti.
    #[serde(skip)]
    pub anonymous: bool,
}

impl Run {
    fn total(&self, now: i64) -> i64 {
        self.before + self.since.map_or(0, |since| (now - since).max(0))
    }
}

pub struct Stopwatch {
    db: Db,
    /// Nejvýš jedny. Seznam je to kvůli [`Change`] a databázi.
    list: Mutex<Vec<Run>>,
}

impl Stopwatch {
    pub fn open(db: Db) -> Result<Self> {
        Ok(Self {
            list: Mutex::new(db.load(TABLE)?),
            db,
        })
    }

    /// V anonymním režimu se nezapíše ani změna stopek, které běžely už před ním.
    fn store(&self, list: &[Run]) -> Result<()> {
        if self.db.is_anonymous() {
            return Ok(());
        }
        let kept: Vec<&Run> = list.iter().filter(|r| !r.anonymous).collect();
        self.db.save(TABLE, &kept)
    }

    /// `now`: světový čas v sekundách, viz [`crate::clock::utc`].
    pub fn ask(&self, ask: Ask, now: i64) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        let time = |run: &Run| spoken(u32::try_from(run.total(now)).unwrap_or(u32::MAX));
        let run = list.first();
        let (next, said) = match (ask, run) {
            (Ask::Start | Ask::Resume, Some(run)) if run.since.is_some() => {
                // „Je na nich“ chce 1. pád, liší se jen u jedničky.
                let time = time(run)
                    .replace("hodinu", "hodina")
                    .replace("minutu", "minuta")
                    .replace("sekundu", "sekunda");
                return Ok(say!(
                    "Stopky už běží, je na nich {time}.",
                    "The stopwatch is already running, it shows {time}."
                ));
            }
            (Ask::Start, _) => {
                let run = Run {
                    since: Some(now),
                    before: 0,
                    anonymous: self.db.is_anonymous(),
                };
                (Some(run), say!("Stopky běží.", "The stopwatch is running."))
            }
            (Ask::Show, Some(run)) => {
                return Ok(say!(
                    "Na stopkách máte {}.",
                    "The stopwatch shows {}.",
                    time(run)
                ));
            }
            (Ask::Stop, Some(run)) if run.since.is_some() => {
                let said = say!(
                    "Zastavila jsem stopky, máte na nich {}.",
                    "I stopped the stopwatch at {}.",
                    time(run)
                );
                let run = Run {
                    since: None,
                    before: run.total(now),
                    anonymous: run.anonymous,
                };
                (Some(run), said)
            }
            (Ask::Resume, Some(run)) => {
                let run = Run {
                    since: Some(now),
                    before: run.before,
                    anonymous: run.anonymous,
                };
                let said = Text("Stopky zase běží.", "The stopwatch is running again.");
                (Some(run), said.now().into())
            }
            (Ask::Reset, Some(_)) => (
                None,
                say!("Stopky jsou vynulované.", "The stopwatch is reset."),
            ),
            (Ask::Show | Ask::Stop | Ask::Resume | Ask::Reset, _) => {
                return Ok(say!("Stopky neběží.", "The stopwatch is not running."));
            }
        };
        let next: Vec<Run> = next.into_iter().collect();
        self.store(&next)?;
        *list = next;
        Ok(said)
    }

    pub fn all(&self) -> Vec<Run> {
        self.list.lock().unwrap().clone()
    }

    /// Vrátí dřívější změnu. `false`, když už vrátit nebylo co.
    pub fn put_back(&self, change: &Change<Run>) -> Result<bool> {
        let mut list = self.list.lock().unwrap();
        let mut next = change.undone(&list);
        next.truncate(1);
        let changed = next != *list;
        self.store(&next)?;
        *list = next;
        Ok(changed)
    }
}

/// „Spusť stopky“, „kolik je na stopkách“, „vynuluj stopky v telefonu“. Stopky má Luna, ať se
/// o ně řekne kdekoli.
pub fn request(text: &str) -> Option<Ask> {
    let (text, _) = crate::on_phone::without_place(text);
    let words = crate::local::command_words(&text);
    let mut words: Vec<&str> = words.iter().map(String::as_str).collect();
    // „Zastavte“ → „zastav“
    let verb = words.first_mut()?;
    *verb = verb.strip_suffix("te").unwrap_or(verb);
    let at = words.iter().position(|w| w.starts_with("stopk"))?;
    match (&words[..at], &words[at + 1..]) {
        (["pust"], ["dal"]) | (["pokracuj"] | ["pokracuj", "v" | "ve" | "s" | "se"], []) => {
            Some(Ask::Resume)
        }
        (["spust" | "zapni" | "pust"], []) => Some(Ask::Start),
        (["ukaz" | "zobraz"] | ["kolik", "je" | "mam", "na"], [])
        | (["kolik", "na"], ["je" | "mam"]) => Some(Ask::Show),
        (["zastav" | "pozastav" | "stopni" | "vipni"], []) => Some(Ask::Stop),
        (["vinuluj" | "zrus"], []) => Some(Ask::Reset),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn requests_are_understood() {
        for (text, ask) in [
            ("spusť stopky", Some(Ask::Start)),
            ("Luno, zapni prosím stopky.", Some(Ask::Start)),
            ("spusť stopky v telefonu", Some(Ask::Start)),
            ("kolik je na stopkách?", Some(Ask::Show)),
            ("ukaž stopky", Some(Ask::Show)),
            ("ukaž mi v telefonu stopky", Some(Ask::Show)),
            ("zastav stopky", Some(Ask::Stop)),
            ("stopni stopky, prosím", Some(Ask::Stop)),
            ("zastavte stopky", Some(Ask::Stop)),
            ("pokračuj ve stopkách", Some(Ask::Resume)),
            ("pusť stopky dál", Some(Ask::Resume)),
            ("vynuluj stopky", Some(Ask::Reset)),
            ("vynuluj stopky v telefonu", Some(Ask::Reset)),
            ("koupit stopky", None),
            ("nezastavuj stopky", None),
            ("zastav hudbu", None),
            ("zastav časovač", None),
            ("spusť stopky a ztlum zvuk", None),
        ] {
            assert_eq!(request(text), ask, "{text}");
        }
    }

    fn stopwatch(db: &Db) -> Stopwatch {
        Stopwatch::open(db.clone()).unwrap()
    }

    #[test]
    fn time_is_added_up() {
        let s = stopwatch(&Db::in_memory(Store::in_memory()));
        let ask = |ask, now| s.ask(ask, now).unwrap();
        assert_eq!(ask(Ask::Show, 0), "Stopky neběží.");
        assert_eq!(ask(Ask::Stop, 0), "Stopky neběží.");
        assert_eq!(ask(Ask::Resume, 0), "Stopky neběží.");
        assert_eq!(ask(Ask::Start, 1000), "Stopky běží.");
        assert_eq!(
            ask(Ask::Start, 1060),
            "Stopky už běží, je na nich 1 minuta."
        );
        assert_eq!(
            ask(Ask::Stop, 1090),
            "Zastavila jsem stopky, máte na nich 1 minutu a 30 sekund."
        );
        assert_eq!(ask(Ask::Resume, 1150), "Stopky zase běží.");
        assert_eq!(ask(Ask::Show, 1180), "Na stopkách máte 2 minuty.");
        assert_eq!(
            ask(Ask::Stop, 1180),
            "Zastavila jsem stopky, máte na nich 2 minuty."
        );
        // Nový start po zastavení začíná od nuly.
        assert_eq!(ask(Ask::Start, 2000), "Stopky běží.");
        assert_eq!(ask(Ask::Show, 2005), "Na stopkách máte 5 sekund.");
        assert_eq!(ask(Ask::Reset, 2010), "Stopky jsou vynulované.");
        assert_eq!(ask(Ask::Show, 2020), "Stopky neběží.");
        assert!(s.all().is_empty());
    }

    #[test]
    fn stopwatch_survives_restart() {
        let db = Db::in_memory(Store::in_memory());
        stopwatch(&db).ask(Ask::Start, 100).unwrap();
        let s = stopwatch(&db);
        assert_eq!(s.ask(Ask::Show, 160).unwrap(), "Na stopkách máte 1 minutu.");
        s.ask(Ask::Reset, 170).unwrap();
        assert!(stopwatch(&db).all().is_empty());
    }

    #[test]
    fn nothing_is_kept_in_anonymous_mode() {
        let store = Store::in_memory();
        let db = Db::in_memory(store.clone());
        store.set_anonymous(true);
        let s = stopwatch(&db);
        s.ask(Ask::Start, 100).unwrap();
        assert!(stopwatch(&db).all().is_empty());
        store.set_anonymous(false);
        // Běží dál, ale ani zastavením se do databáze nedostanou.
        assert!(s.ask(Ask::Stop, 160).unwrap().contains("1 minutu"));
        assert!(stopwatch(&db).all().is_empty());
        s.ask(Ask::Start, 200).unwrap();
        assert_eq!(stopwatch(&db).all().len(), 1);
        // Ani změna běžících stopek se v anonymním režimu nezapíše.
        store.set_anonymous(true);
        s.ask(Ask::Stop, 260).unwrap();
        assert!(stopwatch(&db).all()[0].since.is_some());
    }

    #[test]
    fn change_in_anonymous_mode_does_not_lose_a_normal_run() {
        // Zastavené v anonymním režimu a puštěné po něm, potom naopak.
        for (inside, after, total) in [
            (Ask::Stop, Ask::Resume, "1 minutu"),
            (Ask::Resume, Ask::Stop, "3 minuty"),
        ] {
            let store = Store::in_memory();
            let db = Db::in_memory(store.clone());
            let s = stopwatch(&db);
            s.ask(Ask::Start, 100).unwrap();
            if inside == Ask::Resume {
                s.ask(Ask::Stop, 160).unwrap();
            }
            store.set_anonymous(true);
            s.ask(inside, 160).unwrap();
            store.set_anonymous(false);
            s.ask(after, 280).unwrap();
            assert_eq!(
                stopwatch(&db).ask(Ask::Show, 280).unwrap(),
                format!("Na stopkách máte {total}."),
                "{inside:?}"
            );
        }
    }
}
