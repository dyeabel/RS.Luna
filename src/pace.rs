//! Jak dlouho uživatel čeká na odpověď a co ho zdržuje. Měří se z běžného provozu a ukládají se
//! jen čísla a důvod předání Claudovi, nikdy věta.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    db::Db,
    reply::{self, Lang, Text},
    say,
    voiceprint::Whose,
};

const LIST: &str = "tempo";
/// Tolik posledních vět se pamatuje, jinak by se s každou přepisoval dlouhý seznam.
const KEPT: usize = 300;
/// Z méně vět by čísla nic neříkala.
const ENOUGH: usize = 5;
const DAYS: i64 = 7;
const WAITING: Text = Text("čekám, jestli jste domluvili", "waiting for you to finish");

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    /// Pevný povel, model nebyl potřeba.
    Pevne,
    Mistni,
    Claude,
}

/// Jedna věta. Časy jsou v milisekundách.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub kdy: i64,
    pub kdo: Who,
    /// Proč ji dostal Claude.
    pub proc: String,
    /// `None` u napsané věty, na tu se nečeká poslechem ani hlasem.
    pub hlas: Option<Voiced>,
    /// Od přepsané věty k první větě odpovědi.
    pub mysleni: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Voiced {
    /// Čekání, jestli uživatel domluvil.
    pub ticho: u32,
    pub prepis: u32,
    /// Od hotové odpovědi k prvnímu zvuku.
    pub reci: u32,
}

impl Turn {
    /// Za jak dlouho po poslední slabice se Luna ozvala.
    fn wait(&self) -> u32 {
        self.mysleni + self.hlas.map_or(0, |h| h.ticho + h.prepis + h.reci)
    }
}

/// Kdy uživatel domluvil a jak dlouho trval přepis.
#[derive(Debug, Clone, Copy)]
pub struct Spoken {
    pub ended: Instant,
    pub written: Duration,
    /// Komu věta patří. `None`, když se hlas nepoznává nebo uživatel držel klávesu.
    pub whose: Option<Whose>,
}

/// Právě vyřizovaná věta.
#[derive(Debug)]
pub struct Running {
    spoken: Option<Spoken>,
    started: Instant,
    pub why: &'static str,
}

fn ms(length: Duration) -> u32 {
    length.as_millis().try_into().unwrap_or(u32::MAX)
}

impl Running {
    pub fn new(spoken: Option<Spoken>, started: Instant) -> Self {
        Self {
            spoken,
            started,
            why: "",
        }
    }

    /// `said`: kdy byla hotová první věta, `sounded`: kdy začala znít.
    pub fn done(self, kdo: Who, said: Instant, sounded: Option<Instant>) -> Turn {
        let hlas = self.spoken.zip(sounded).map(|(spoken, sounded)| {
            let heard = self.started.saturating_duration_since(spoken.ended);
            Voiced {
                ticho: ms(heard.saturating_sub(spoken.written)),
                prepis: ms(spoken.written.min(heard)),
                reci: ms(sounded.saturating_duration_since(said)),
            }
        });
        Turn {
            kdy: Now::local().stamp(),
            kdo,
            proc: self.why.into(),
            hlas,
            mysleni: ms(said.saturating_duration_since(self.started)),
        }
    }
}

#[derive(Clone)]
pub struct Pace {
    db: Db,
    turns: Arc<Mutex<Vec<Turn>>>,
}

/// Co se dá z posledního týdne říct.
#[derive(Debug, PartialEq)]
pub struct Report {
    pub count: usize,
    pub by_claude: usize,
    /// Obvyklé čekání po mluvené větě podle toho, kdo ji vyřídil, v sekundách.
    pub waits: Vec<(Who, f32)>,
    /// Průměrné části čekání u mluvených vět v sekundách, v pořadí, jak jdou za sebou.
    pub parts: Vec<(&'static str, f32)>,
}

impl Pace {
    pub fn open(db: Db) -> Result<Self> {
        let turns = db.load(LIST)?;
        Ok(Self {
            db,
            turns: Arc::new(Mutex::new(turns)),
        })
    }

    pub fn add(&self, turn: Turn) {
        if self.db.is_anonymous() || !self.db.store().get().zaznam {
            return;
        }
        let mut turns = self.turns.lock().unwrap();
        turns.push(turn);
        let old = turns.len().saturating_sub(KEPT);
        turns.drain(..old);
        if let Err(e) = self.db.save(LIST, &turns) {
            crate::problem!("měření rychlosti: {e:#}"; "speed measurement: {e:#}");
        }
    }

    /// Smaže se spolu se záznamem.
    pub fn clear(&self) -> Result<()> {
        self.turns.lock().unwrap().clear();
        self.db.save::<Turn>(LIST, &[])
    }

    pub fn report(&self, now: Now) -> Option<Report> {
        let from = now.stamp() - DAYS * DAY;
        let turns = self.turns.lock().unwrap();
        let turns: Vec<&Turn> = turns.iter().filter(|t| t.kdy >= from).collect();
        if turns.len() < ENOUGH {
            return None;
        }
        let voiced: Vec<(&Turn, Voiced)> =
            turns.iter().filter_map(|t| Some((*t, t.hlas?))).collect();
        let waits = [Who::Pevne, Who::Mistni, Who::Claude].into_iter();
        let waits = waits.filter_map(|who| {
            let mut all: Vec<u32> = voiced
                .iter()
                .filter(|(t, _)| t.kdo == who)
                .map(|(t, _)| t.wait())
                .collect();
            all.sort_unstable();
            Some((who, *all.get(all.len() / 2)? as f32 / 1000.0))
        });
        let mean = |part: fn(&Turn, &Voiced) -> u32| {
            let all: f32 = voiced.iter().map(|(t, v)| part(t, v) as f32).sum();
            all / voiced.len() as f32 / 1000.0
        };
        let parts = if voiced.is_empty() {
            Vec::new()
        } else {
            vec![
                (WAITING.now(), mean(|_, v| v.ticho)),
                (
                    Text("přepis řeči", "transcribing speech").now(),
                    mean(|_, v| v.prepis),
                ),
                (Text("přemýšlení", "thinking").now(), mean(|t, _| t.mysleni)),
                (
                    Text("příprava hlasu", "preparing the voice").now(),
                    mean(|_, v| v.reci),
                ),
            ]
        };
        Some(Report {
            count: turns.len(),
            by_claude: turns.iter().filter(|t| t.kdo == Who::Claude).count(),
            waits: waits.collect(),
            parts,
        })
    }

    /// „Jak rychle odpovídáš?“
    pub fn spoken(&self, now: Now) -> String {
        let Some(report) = self.report(now) else {
            return Text(
                "Na to mám zatím změřeno málo vět.",
                "I haven’t measured enough sentences for that yet.",
            )
            .now()
            .into();
        };
        let share = report.by_claude * 100 / report.count;
        let mut said = say!(
            "Claude za poslední týden dostal {share} procent vět.",
            "Claude got {share} percent of the sentences in the past week."
        );
        let waits: Vec<String> = report
            .waits
            .iter()
            .map(|(who, s)| format!("{} {}", who.spoken(), seconds(*s)))
            .collect();
        if !waits.is_empty() {
            said += &say!(
                " Odpověď obvykle začne: {}.",
                " The answer usually starts: {}.",
                waits.join(", ")
            );
        }
        if let Some((part, s)) = report.slowest() {
            said += &say!(
                " Nejvíc zdržuje {part}, průměrně {}.",
                " The biggest delay is {part}, {} on average.",
                seconds(s)
            );
        }
        said
    }
}

impl Report {
    pub fn slowest(&self) -> Option<(&'static str, f32)> {
        let slowest = self.parts.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        slowest.copied().map(|(part, s)| {
            let part = if part == WAITING.now() {
                Text(
                    "čekání, jestli jste domluvili",
                    "waiting to see if you had finished",
                )
                .now()
            } else {
                part
            };
            (part, s)
        })
    }
}

impl Who {
    pub fn name(self) -> &'static str {
        match self {
            Who::Pevne => Text("pevný povel", "fixed command"),
            Who::Mistni => Text("místní model", "local model"),
            Who::Claude => Text("Claude", "Claude"),
        }
        .now()
    }

    fn spoken(self) -> &'static str {
        match self {
            Who::Pevne => Text("u pevného povelu za", "for a fixed command in"),
            Who::Mistni => Text("s místním modelem za", "with the local model in"),
            Who::Claude => Text("s Claudem za", "with Claude in"),
        }
        .now()
    }
}

/// „1,4 sekundy“
pub fn seconds(s: f32) -> String {
    match reply::current() {
        Lang::Cs => format!("{s:.1} sekundy").replace('.', ","),
        Lang::En => format!("{s:.1} seconds"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn stages_are_measured() {
        let ended = Instant::now();
        let after = |ms| ended + Duration::from_millis(ms);
        let written = Duration::from_millis(300);
        let running = Running::new(
            Some(Spoken {
                ended,
                written,
                whose: None,
            }),
            after(800),
        );
        let turn = running.done(Who::Mistni, after(1200), Some(after(1350)));
        let voiced = Voiced {
            ticho: 500,
            prepis: 300,
            reci: 150,
        };
        assert_eq!((turn.hlas, turn.mysleni), (Some(voiced), 400));
        assert_eq!(turn.wait(), 1350);
        let typed = Running::new(None, ended).done(Who::Pevne, after(20), Some(after(90)));
        assert_eq!((typed.hlas, typed.mysleni), (None, 20));
    }

    #[test]
    fn week_is_summed_up() {
        let store = Store::in_memory();
        let db = Db::in_memory(store.clone());
        let pace = Pace::open(db.clone()).unwrap();
        let now = Now::local();
        let turn = |kdo, mysleni| Turn {
            kdy: now.stamp(),
            kdo,
            proc: if kdo == Who::Claude {
                "plánování"
            } else {
                ""
            }
            .into(),
            hlas: Some(Voiced {
                ticho: 500,
                prepis: 200,
                reci: 100,
            }),
            mysleni,
        };
        assert!(pace.report(now).is_none());
        for n in [0, 0, 400, 3200] {
            let kdo = match n {
                0 => Who::Pevne,
                400 => Who::Mistni,
                _ => Who::Claude,
            };
            pace.add(turn(kdo, n));
        }
        // Stará věta se nepočítá, v anonymním režimu se neměří vůbec.
        pace.add(Turn {
            kdy: now.stamp() - 8 * DAY,
            ..turn(Who::Claude, 9000)
        });
        assert!(pace.report(now).is_none());
        store.set_anonymous(true);
        pace.add(turn(Who::Pevne, 0));
        assert!(pace.report(now).is_none());
        store.set_anonymous(false);
        pace.add(turn(Who::Pevne, 0));

        // Po restartu čísla zůstanou.
        let report = Pace::open(db).unwrap().report(now).unwrap();
        assert_eq!((report.count, report.by_claude), (5, 1));
        assert_eq!(
            report.waits,
            [(Who::Pevne, 0.8), (Who::Mistni, 1.2), (Who::Claude, 4.0)]
        );
        assert_eq!(report.slowest(), Some(("přemýšlení", 0.72)));
        assert!(pace.spoken(now).contains("20 procent"));
        pace.clear().unwrap();
        assert!(pace.report(now).is_none());
    }
}
