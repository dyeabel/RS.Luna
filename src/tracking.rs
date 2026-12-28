//! Měření času: na čem uživatel pracuje a kolik mu to zabralo.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    db::Db,
    matcher::normalize,
    reply::{self, Lang, Text},
    say,
    shelf::{Shelf, new_id},
    tasks::covers,
    undo::Change,
    week,
};

const MAX: usize = 5000;
/// Po takové době se už spíš zapomnělo vypnout.
const FORGOTTEN: i64 = 12 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Range {
    Dnes,
    Tyden,
    Mesic,
}

impl Range {
    pub fn start(self, now: Now) -> i64 {
        let day = now.stamp().div_euclid(DAY);
        DAY * match self {
            Self::Dnes => day,
            Self::Tyden => day - (day + 3).rem_euclid(7),
            Self::Mesic => day - i64::from(now.day) + 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dnes => Text("Dnes", "Today"),
            Self::Tyden => Text("Tento týden", "This week"),
            Self::Mesic => Text("Tento měsíc", "This month"),
        }
        .now()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    Start(String),
    Stop,
    /// Co se měří teď.
    Now,
    Report {
        co: Option<String>,
        kdy: Range,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub co: String,
    pub od: i64,
    /// Prázdné, dokud se měří.
    #[serde(rename = "do")]
    pub konec: Option<i64>,
}

impl Span {
    /// Kolik vteřin z úseku připadá na dobu od `from`.
    fn within(&self, from: i64, now: i64) -> i64 {
        (self.konec.unwrap_or(now) - self.od.max(from)).max(0)
    }
}

/// „2 hodiny 5 minut“
pub fn spoken_length(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    let (h, m) = (minutes / 60, minutes % 60);
    let word = |n: i64, [one, few, many, english]: [&str; 4]| match reply::current() {
        Lang::Cs => week::count(n as usize, one, few, many),
        Lang::En => reply::count(n as usize, english, &format!("{english}s")),
    };
    let hours = word(h, ["hodina", "hodiny", "hodin", "hour"]);
    let rest = word(m, ["minuta", "minuty", "minut", "minute"]);
    match (h, m) {
        (0, 0) => say!("ani ne minuta", "less than a minute"),
        (0, _) => rest,
        (_, 0) => hours,
        _ => format!("{hours} {rest}"),
    }
}

/// „2:05“
pub fn short_length(seconds: i64) -> String {
    format!("{}:{:02}", seconds / 3600, seconds % 3600 / 60)
}

fn idle() -> String {
    say!("Teď se nic neměří.", "Nothing is being tracked right now.")
}

pub struct Tracking(Shelf<Span>);

impl Tracking {
    pub fn open(db: Db) -> Result<Self> {
        Shelf::open(db, "cas").map(Self)
    }

    pub fn all(&self) -> Vec<Span> {
        self.0.all()
    }

    pub fn put_back(&self, change: &Change<Span>) -> Result<()> {
        self.0.put_back(change)?;
        self.0.change(|list| {
            list.sort_by_key(|s| s.od);
            Ok(())
        })
    }

    pub fn running(&self) -> Option<Span> {
        self.all().into_iter().find(|s| s.konec.is_none())
    }

    pub fn ask(&self, ask: &Ask, now: Now) -> Result<String> {
        match ask {
            Ask::Start(what) => self.start(what, now),
            Ask::Stop => self.stop(now),
            Ask::Now => Ok(match self.running() {
                None => idle(),
                Some(s) => say!(
                    "Měří se {}, zatím {}.",
                    "Tracking {}, {} so far.",
                    s.co,
                    spoken_length(s.within(0, now.stamp()))
                ),
            }),
            Ask::Report { co, kdy } => Ok(self.report(co.as_deref(), *kdy, now)),
        }
    }

    fn start(&self, what: &str, now: Now) -> Result<String> {
        let what = what.trim().trim_end_matches(['.', '!']);
        let what: String = match what {
            "" => "práce".into(), // jen česky: ukládá se do databáze
            what => what.chars().take(80).collect(),
        };
        self.0.change(|list| {
            // Stejná činnost jinak napsaná patří k sobě.
            let same = |s: &&Span| normalize(&s.co) == normalize(&what);
            let what = list
                .iter()
                .rev()
                .find(same)
                .map_or(what.clone(), |s| s.co.clone());
            let mut before = String::new();
            if let Some(old) = list.iter_mut().find(|s| s.konec.is_none()) {
                if old.co == what {
                    return Ok(say!(
                        "Čas na {what} už měřím.",
                        "I am already tracking time on {what}."
                    ));
                }
                old.konec = Some(now.stamp().max(old.od));
                before = format!(
                    " {}: {}.",
                    old.co,
                    spoken_length(old.within(0, now.stamp()))
                );
            }
            list.push(Span {
                co: what.clone(),
                od: new_id(now.stamp(), list.iter().map(|s| s.od)),
                konec: None,
            });
            let old = list.len().saturating_sub(MAX);
            list.drain(..old);
            Ok(say!(
                "Měřím čas: {what}.{before}",
                "Tracking time: {what}.{before}"
            ))
        })
    }

    fn stop(&self, now: Now) -> Result<String> {
        self.0.change(|list| {
            let Some(span) = list.iter_mut().find(|s| s.konec.is_none()) else {
                return Ok(idle());
            };
            span.konec = Some(now.stamp().max(span.od));
            let length = span.within(0, now.stamp());
            let what = span.co.clone();
            let mut answer = say!(
                "Konec měření: {what}, {}.",
                "Tracking finished: {what}, {}.",
                spoken_length(length)
            );
            if length > FORGOTTEN {
                answer += Text(
                    " To je hodně, záznam jde smazat v okně Plán.",
                    " That is a lot, you can delete the entry in the Plan window.",
                )
                .now();
            }
            Ok(answer)
        })
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        self.0.change(|list| {
            list.retain(|s| s.od != id);
            Ok(())
        })
    }

    /// Činnosti a vteřiny od `from`, nejdelší první.
    pub fn totals(&self, from: i64, now: Now) -> Vec<(String, i64)> {
        let mut totals: Vec<(String, i64)> = Vec::new();
        for span in self.all() {
            let length = span.within(from, now.stamp());
            if length == 0 {
                continue;
            }
            match totals.iter_mut().find(|(co, _)| *co == span.co) {
                Some((_, sum)) => *sum += length,
                None => totals.push((span.co, length)),
            }
        }
        totals.sort_by_key(|(_, sum)| -sum);
        totals
    }

    /// Čas na jedné činnosti, i když se jmenuje trochu jinak.
    pub fn spent_on(&self, what: &str, from: i64, now: Now) -> i64 {
        let wanted = normalize(what);
        let totals = self.totals(from, now).into_iter();
        totals
            .filter(|(co, _)| covers(&wanted, &normalize(co)))
            .map(|(_, sum)| sum)
            .sum()
    }

    fn report(&self, what: Option<&str>, range: Range, now: Now) -> String {
        let from = range.start(now);
        if let Some(what) = what {
            return match self.spent_on(what, from, now) {
                0 => say!(
                    "{} jste čas na {what} neměřili.",
                    "{}: you have not tracked any time on {what}.",
                    range.name()
                ),
                sum => format!("{}, {what}: {}.", range.name(), spoken_length(sum)),
            };
        }
        let totals = self.totals(from, now);
        if totals.is_empty() {
            return say!(
                "{} se žádný čas neměřil.",
                "{}: no time was tracked.",
                range.name()
            );
        }
        let sum: i64 = totals.iter().map(|(_, s)| s).sum();
        let lines: Vec<String> = totals
            .iter()
            .take(5)
            .map(|(co, s)| format!("{co} {}", spoken_length(*s)))
            .collect();
        say!(
            "{} celkem {}: {}.",
            "{}, {} in total: {}.",
            range.name(),
            spoken_length(sum),
            lines.join("; ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn time_is_measured_one_thing_at_a_time() {
        let db = Db::in_memory(Store::in_memory());
        let time = Tracking::open(db.clone()).unwrap();
        // Středa
        let at = |clock: &str| Now::parse(&format!("2026-12-23 {clock}")).unwrap();
        let ask = |ask, clock: &str| time.ask(&ask, at(clock)).unwrap();
        assert_eq!(ask(Ask::Stop, "8:00"), "Teď se nic neměří.");
        ask(Ask::Start("Luna".into()), "8:00");
        assert_eq!(
            ask(Ask::Start("faktury".into()), "10:05"),
            "Měřím čas: faktury. Luna: 2 hodiny 5 minut."
        );
        // Restart měření nepřeruší.
        assert_eq!(Tracking::open(db).unwrap().running().unwrap().co, "faktury");
        assert_eq!(ask(Ask::Now, "10:06"), "Měří se faktury, zatím 1 minuta.");
        assert_eq!(ask(Ask::Stop, "10:30"), "Konec měření: faktury, 25 minut.");
        ask(Ask::Start("luna".into()), "11:00");
        ask(Ask::Stop, "12:00");
        let report = |co: Option<&str>, kdy| Ask::Report {
            co: co.map(String::from),
            kdy,
        };
        assert_eq!(
            ask(report(None, Range::Tyden), "13:00"),
            "Tento týden celkem 3 hodiny 30 minut: Luna 3 hodiny 5 minut; faktury 25 minut."
        );
        assert_eq!(
            ask(report(Some("faktury"), Range::Dnes), "13:00"),
            "Dnes, faktury: 25 minut."
        );
        let monday = Now::parse("2026-12-28 9:00").unwrap();
        assert_eq!(
            time.ask(&report(None, Range::Tyden), monday).unwrap(),
            "Tento týden se žádný čas neměřil."
        );
    }
}
