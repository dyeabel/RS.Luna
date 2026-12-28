//! Návyky: co chce uživatel dělat pravidelně, jak dlouho mu to vydrželo a co za to má.

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    matcher::normalize,
    reply::Text,
    say,
    shelf::{Shelf, new_id},
    tasks::{Hit, pick, today},
    undo::Change,
};

const MAX: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// Název i s tím, jak často.
    New(String),
    /// Dnes splněno.
    Mark(String),
    List,
    Remove(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Habit {
    pub nazev: String,
    pub od: i64,
    /// Kolikrát týdně, 7 = každý den.
    pub tydne: u8,
    /// Splněné dny od roku 1970, vzestupně.
    pub dny: Vec<i64>,
}

/// Odznak za nejdelší řadu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Badge {
    pub name: &'static str,
    pub needed: u32,
    pub earned: bool,
}

fn monday(day: i64) -> i64 {
    day - (day + 3).rem_euclid(7)
}

impl Habit {
    pub fn is_daily(&self) -> bool {
        self.tydne >= 7
    }

    pub fn is_done(&self, day: i64) -> bool {
        self.dny.binary_search(&day).is_ok()
    }

    /// Kolikrát se to povedlo v týdnu, do kterého den patří.
    pub fn in_week(&self, day: i64) -> usize {
        let start = monday(day);
        self.dny
            .iter()
            .filter(|d| (start..start + 7).contains(*d))
            .count()
    }

    fn week_met(&self, start: i64) -> bool {
        self.in_week(start) >= usize::from(self.tydne)
    }

    /// Kolik dnů nebo týdnů v řadě to drží. Dnešek ani tento týden řadu ještě nekazí.
    pub fn streak(&self, today: i64) -> u32 {
        if self.is_daily() {
            let last = if self.is_done(today) {
                today
            } else {
                today - 1
            };
            (0..).take_while(|n| self.is_done(last - n)).count() as u32
        } else {
            let this = monday(today);
            let last = if self.week_met(this) { this } else { this - 7 };
            (0..).take_while(|n| self.week_met(last - 7 * n)).count() as u32
        }
    }

    /// Nejdelší řada, jaká kdy byla.
    pub fn best(&self) -> u32 {
        let mut days: Vec<i64> = match self.is_daily() {
            true => self.dny.clone(),
            false => {
                let weeks = self.dny.iter().map(|d| monday(*d));
                weeks.filter(|w| self.week_met(*w)).map(|w| w / 7).collect()
            }
        };
        days.dedup();
        let (mut best, mut run) = (0, 0);
        for (i, day) in days.iter().enumerate() {
            run = if i > 0 && days[i - 1] + 1 == *day {
                run + 1
            } else {
                1
            };
            best = best.max(run);
        }
        best
    }

    pub fn badges(&self) -> [Badge; 4] {
        let best = self.best();
        let steps = match self.is_daily() {
            true => [
                (Text("Rozjezd", "Getting started"), 3),
                (Text("Týden", "Week"), 7),
                (Text("Měsíc", "Month"), 30),
                (Text("Sto dní", "Hundred days"), 100),
            ],
            false => [
                (Text("Rozjezd", "Getting started"), 2),
                (Text("Měsíc", "Month"), 4),
                (Text("Čtvrtletí", "Quarter"), 13),
                (Text("Rok", "Year"), 52),
            ],
        };
        steps.map(|(name, needed)| Badge {
            name: name.now(),
            needed,
            earned: best >= needed,
        })
    }

    pub fn how_often(&self) -> String {
        match self.tydne {
            7.. => say!("každý den", "every day"),
            1 => say!("jednou týdně", "once a week"),
            n => say!("{n}× týdně", "{n} times a week"),
        }
    }

    pub fn streak_words(&self, today: i64) -> String {
        let n = self.streak(today);
        let (one, few, many) = match self.is_daily() {
            true => (Text("den", "day"), Text("dny", "days"), Text("dní", "days")),
            false => (
                Text("týden", "week"),
                Text("týdny", "weeks"),
                Text("týdnů", "weeks"),
            ),
        };
        let word = match n {
            0 => return say!("zatím bez řady", "no streak yet"),
            1 => one,
            2..=4 => few,
            _ => many,
        }
        .now();
        say!("{n} {word} v řadě", "{n} {word} in a row")
    }
}

/// „Běhat třikrát týdně“ na název a počet.
pub(crate) fn often(text: &str) -> (String, u8) {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let ends = |tail: &[&str]| {
        words.len() > tail.len()
            && words.ends_with(&tail.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    };
    let name = |cut: usize| raw[..raw.len() - cut].join(" ");
    if ends(&["kazdi", "den"]) {
        return (name(2), 7);
    }
    if ends(&["denne"]) {
        return (name(1), 7);
    }
    let week = match () {
        () if ends(&["tidne"]) => 1,
        () if ends(&["za", "tiden"]) => 2,
        () => return (raw.join(" "), 7),
    };
    let Some(at) = raw.len().checked_sub(week + 1).filter(|at| *at > 0) else {
        return (raw.join(" "), 7);
    };
    let times = match words[at].as_str() {
        "jednou" => 1,
        "dvakrat" => 2,
        "trikrat" => 3,
        "ctirikrat" => 4,
        "petkrat" => 5,
        "sestkrat" => 6,
        "sedmkrat" => 7,
        w => {
            let digits: String = w.chars().take_while(char::is_ascii_digit).collect();
            // „krát“ může být i samostatné slovo: „3 krát týdně“
            match digits.parse() {
                Ok(n @ 1..=7) => n,
                _ if w == "krat" && at > 1 => {
                    let Ok(n @ 1..=7) = words[at - 1].parse::<u8>() else {
                        return (raw.join(" "), 7);
                    };
                    return (name(week + 2), n);
                }
                _ => return (raw.join(" "), 7),
            }
        }
    };
    (name(week + 1), times)
}

pub struct Habits(Shelf<Habit>);

impl Habits {
    pub fn open(db: Db) -> Result<Self> {
        Shelf::open(db, "navyky").map(Self)
    }

    pub fn all(&self) -> Vec<Habit> {
        self.0.all()
    }

    pub fn put_back(&self, change: &Change<Habit>) -> Result<()> {
        self.0.put_back(change)
    }

    pub fn ask(&self, ask: &Ask, now: Now) -> Result<String> {
        match ask {
            Ask::New(text) => self.add(text, now),
            Ask::Mark(name) => self.with(name, |list, i| mark(&mut list[i], today(now))),
            Ask::List => Ok(self.spoken(now)),
            Ask::Remove(name) => self.with(name, |list, i| {
                let name = list.remove(i).nazev;
                say!("Návyk „{name}“ je smazaný.", "Habit “{name}” is deleted.")
            }),
        }
    }

    fn add(&self, text: &str, now: Now) -> Result<String> {
        let (name, tydne) = often(text.trim_end_matches(['.', '!']));
        ensure!(
            !name.is_empty(),
            say!("návyk nemá název", "the habit has no name")
        );
        ensure!(
            name.chars().count() <= 80,
            say!("název je příliš dlouhý", "the name is too long")
        );
        self.0.change(|list| {
            ensure!(
                list.len() < MAX,
                say!(
                    "návyků je už příliš mnoho",
                    "there are too many habits already"
                )
            );
            if list.iter().any(|h| normalize(&h.nazev) == normalize(&name)) {
                return Ok(say!(
                    "Návyk „{name}“ už máte.",
                    "You already have the habit “{name}”."
                ));
            }
            let habit = Habit {
                nazev: name,
                od: new_id(now.stamp(), list.iter().map(|h| h.od)),
                tydne,
                dny: Vec::new(),
            };
            let (name, often) = (&habit.nazev, habit.how_often());
            let answer = say!(
                "Nový návyk: {name}, {often}.",
                "New habit: {name}, {often}."
            );
            list.push(habit);
            Ok(answer)
        })
    }

    fn with(
        &self,
        name: &str,
        work: impl FnOnce(&mut Vec<Habit>, usize) -> String,
    ) -> Result<String> {
        self.0.change(|list| {
            let names: Vec<String> = list.iter().map(|h| h.nazev.clone()).collect();
            Ok(match pick(name, &names) {
                Hit::One(i) => work(list, i),
                Hit::None => say!("Návyk „{name}“ nemám.", "I don't have the habit “{name}”."),
                Hit::Many(which) => {
                    let names: Vec<_> = which.iter().map(|i| names[*i].as_str()).collect();
                    let names = names.join("; ");
                    say!(
                        "Je jich víc, řekněte který: {names}.",
                        "There are more of them, say which one: {names}."
                    )
                }
            })
        })
    }

    /// Přepne den v okně.
    pub fn toggle(&self, id: i64, day: i64) -> Result<()> {
        self.0.change(|list| {
            let Some(habit) = list.iter_mut().find(|h| h.od == id) else {
                bail!(say!(
                    "návyk už v seznamu není",
                    "the habit is no longer on the list"
                ));
            };
            match habit.dny.binary_search(&day) {
                Ok(at) => {
                    habit.dny.remove(at);
                }
                Err(at) => habit.dny.insert(at, day),
            }
            Ok(())
        })
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        self.0.change(|list| {
            list.retain(|h| h.od != id);
            Ok(())
        })
    }

    /// Co dnes ještě zbývá.
    pub fn waiting(&self, now: Now) -> Vec<String> {
        let day = today(now);
        let waits = |h: &Habit| match h.is_daily() {
            true => !h.is_done(day),
            false => !h.is_done(day) && !h.week_met(monday(day)),
        };
        let all = self.all().into_iter().filter(waits);
        all.map(|h| h.nazev).collect()
    }

    pub fn spoken(&self, now: Now) -> String {
        let all = self.all();
        if all.is_empty() {
            return say!(
                "Žádné návyky nesledujete. Řekněte třeba „přidej návyk cvičit třikrát týdně“.",
                "You are not tracking any habits. Say for example “add habit exercise three times a week”."
            );
        }
        let day = today(now);
        let lines: Vec<String> = all
            .iter()
            .map(|h| format!("{}, {}", h.nazev, h.streak_words(day)))
            .collect();
        let waiting = self.waiting(now);
        let rest = match waiting.is_empty() {
            true => say!(
                " Dnes máte splněno všechno.",
                " You have done everything today."
            ),
            false => {
                let waiting = waiting.join(", ");
                say!(
                    " Dnes ještě zbývá: {waiting}.",
                    " Still to do today: {waiting}."
                )
            }
        };
        let lines = lines.join("; ");
        say!("Návyky: {lines}.{rest}", "Habits: {lines}.{rest}")
    }
}

fn mark(habit: &mut Habit, day: i64) -> String {
    let Err(at) = habit.dny.binary_search(&day) else {
        let name = &habit.nazev;
        return say!(
            "{name} už dnes máte splněno.",
            "You have already done {name} today."
        );
    };
    let had = habit.best();
    habit.dny.insert(at, day);
    let (name, streak) = (&habit.nazev, habit.streak_words(day));
    let mut answer = say!("Splněno: {name}, {streak}.", "Done: {name}, {streak}.");
    // Nový odznak stojí za pochvalu, ale jen jednou.
    if let Some(badge) = habit.badges().iter().rfind(|b| b.earned && had < b.needed) {
        let badge = badge.name;
        answer += &say!(
            " Získáváte odznak {badge}, gratuluji!",
            " You earned the badge {badge}, congratulations!"
        );
    } else if !habit.is_daily() && !habit.week_met(monday(day)) {
        let left = usize::from(habit.tydne) - habit.in_week(day);
        answer += &say!(
            " Tento týden ještě {left}×.",
            " This week {left} more to go."
        );
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::DAY, settings::Store};

    #[test]
    fn how_often_is_read_from_the_name() {
        for (text, name, times) in [
            ("cvičit", "cvičit", 7),
            ("číst každý den", "číst", 7),
            ("běhat třikrát týdně", "běhat", 3),
            ("volat rodičům jednou týdně", "volat rodičům", 1),
            ("plavat 2x týdně", "plavat", 2),
            ("posilovna 4 krát za týden", "posilovna", 4),
        ] {
            assert_eq!(often(text), (name.to_string(), times), "{text}");
        }
    }

    #[test]
    fn streaks_and_badges_are_counted() {
        let habits = Habits::open(Db::in_memory(Store::in_memory())).unwrap();
        let start = Now::parse("2026-12-07 20:00").unwrap();
        let on = |day: i64| Now::from_stamp(start.stamp() + day * DAY);
        habits.ask(&Ask::New("cvičit".into()), start).unwrap();
        let mark = |day| habits.ask(&Ask::Mark("cvičení".into()), on(day)).unwrap();
        assert_eq!(mark(0), "Splněno: cvičit, 1 den v řadě.");
        assert!(mark(0).contains("už dnes"));
        mark(1);
        assert!(mark(2).contains("odznak Rozjezd"));
        // Třetí den ještě neskončil, řada platí; čtvrtý už ne.
        let streak = |day| habits.all()[0].streak(today(on(day)));
        assert_eq!((streak(3), streak(4)), (3, 0));
        assert!(!mark(4).contains("odznak"));
        assert_eq!(habits.all()[0].best(), 3);
        assert_eq!(habits.waiting(on(5)), ["cvičit"]);

        habits
            .ask(&Ask::New("běhat 2x týdně".into()), start)
            .unwrap();
        // Ve stejné vteřině, a přesto se dají rozlišit.
        assert_ne!(habits.all()[0].od, habits.all()[1].od);
        let run = |day| habits.ask(&Ask::Mark("běhat".into()), on(day)).unwrap();
        assert!(run(0).contains("Tento týden ještě 1×"));
        assert!(run(3).contains("1 týden v řadě"));
        run(7);
        assert!(run(8).contains("odznak Rozjezd"));
        assert_eq!(habits.all()[1].streak(today(on(14))), 2);
        assert_eq!(habits.all()[1].streak(today(on(21))), 0);
        assert!(habits.waiting(on(8)) == ["cvičit"]);
    }
}
