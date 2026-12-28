//! Souhrn posledního týdne: kolik toho Luna zvládla, co se nepovedlo a kolik stál Claude.
//!
//! Čísla počítá program ze záznamu. Témata rozhovorů shrne místní model, Claude je nedostane.

use anyhow::Result;

use crate::{
    clock::{DAY, Now},
    db::{Db, HANDOFF, is_recall},
    guard,
    matcher::normalize,
    reply::{self, Lang, Text},
    say,
    settings::Store,
    spending::{Spending, decimal},
    tasks::today,
    tools::Tools,
    tracking::spoken_length,
};

/// Kolik znaků vět dostane místní model.
const MOST: usize = 4000;
/// Z méně vět témata nevyplynou.
const ENOUGH: usize = 5;
/// Druh záznamu s větou uživatele.
const HEARD: &str = "uživatel"; // jen česky: podle něj se hledá v databázi

pub struct Week {
    pub said: String,
    /// Věty k rozboru témat, nejstarší první. Povely mezi nimi nejsou.
    pub sentences: Vec<String>,
}

pub fn summary(db: &Db, spending: &Spending, store: &Store, now: Now) -> Result<Option<Week>> {
    let all = db.search("", Some((now.stamp() - 7 * DAY, i64::MAX)), 100_000)?;
    let of = |kind: &'static str| all.iter().filter(move |e| e.kind == kind);
    let heard = of(HEARD).count();
    if heard == 0 {
        return Ok(None);
    }
    let alone = heard.saturating_sub(of(HANDOFF).count()) * 100 / heard;
    let got = count(
        heard,
        Text("větu", "sentence").now(),
        Text("věty", "sentences").now(),
        Text("vět", "sentences").now(),
    );
    let mut said = say!(
        "Za poslední týden jsem dostala {got}, bez Clauda jsem jich zvládla {alone} procent.",
        "In the past week I got {got} and handled {alone} percent of them without Claude."
    );
    let spent = spending.last_days(7, now);
    if spent.dollars > 0.0 {
        said += &say!(
            " Claude stál asi {} dolaru",
            " Claude cost about {} dollars",
            decimal(spent.dollars)
        );
        said += &match spent.since {
            Some(day) => say!(", počítám to od {day}.", ", counted since {day}"),
            None => ".".into(),
        };
    } else if !spent.is_known {
        said += Text(
            " Kolik stál Claude, po dnech zatím nevím, začínám to počítat teď.",
            " I do not know yet what Claude cost day by day, I am only starting to count it.",
        )
        .now();
    } else if store.get().limit_mesicne > 0.0 && spent.since.is_none() {
        said += Text(" Claude nestál nic.", " Claude cost nothing.").now();
    }
    let mut problems: Vec<(&str, usize)> = Vec::new();
    for entry in of("chyba") {
        match problems.iter_mut().find(|(t, _)| *t == entry.text) {
            Some((_, n)) => *n += 1,
            None => problems.push((&entry.text, 1)),
        }
    }
    problems.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    if let Some((text, n)) = problems.first() {
        let text: String = text.chars().take(100).collect();
        let total = count(
            of("chyba").count(),
            Text("věc", "thing").now(),
            Text("věci", "things").now(),
            Text("věcí", "things").now(),
        );
        let which = match *n > 1 {
            true => Text("nejčastěji", "most often"),
            false => Text("naposledy", "most recently"),
        }
        .now();
        said += &say!(
            " Nepovedla se mi {total}, {which} „{}“.",
            " I failed at {total}, {which} “{}”.",
            text.trim_end_matches(['.', ' '])
        )
        .replace("Nepovedla se mi 1 ", "Nepovedla se mi jedna ");
        if of("chyba").count() != 1 {
            said = said.replace("Nepovedla se mi", "Nepovedly se mi");
        }
    }
    let lessons = of("učení").count(); // jen česky: druh záznamu v databázi
    if lessons > 0 {
        let times = match lessons {
            1 => say!("jednou", "once"),
            n => say!("{n} krát", "{n} times"),
        };
        said += &say!(" Poučila jsem se {times}.", " I learned something {times}.");
    }

    let mut sentences: Vec<String> = Vec::new();
    let mut length = 0;
    for entry in of(HEARD) {
        let words = normalize(&entry.text);
        let fresh = !sentences.iter().any(|s| normalize(s) == words);
        if words.len() < 4 || guard::is_command(&entry.text) || is_recall(&entry.text) || !fresh {
            continue;
        }
        length += entry.text.chars().count();
        if length > MOST {
            break;
        }
        sentences.push(entry.text.clone());
    }
    if sentences.len() < ENOUGH {
        sentences.clear();
    }
    sentences.reverse();
    Ok(Some(Week { said, sentences }))
}

/// Co se za týden stihlo z plánu: úkoly, čas a návyky. Prázdné, když uživatel nic neplánuje.
pub fn planned(tools: &Tools, now: Now) -> String {
    let from = now.stamp() - 7 * DAY;
    let mut out = String::new();
    let done = tools.tasks.done_list();
    let done: Vec<_> = done.iter().filter(|d| d.kdy >= from).collect();
    if !done.is_empty() {
        out += &say!(
            " Hotové máte {}",
            " You have finished {}",
            tasks_counted(done.len())
        );
        let mut projects: Vec<(&str, usize)> = Vec::new();
        for name in done.iter().filter_map(|d| d.projekt.as_deref()) {
            match projects.iter_mut().find(|(p, _)| *p == name) {
                Some((_, n)) => *n += 1,
                None => projects.push((name, 1)),
            }
        }
        if let Some((name, _)) = projects.iter().max_by_key(|(_, n)| *n) {
            out += &say!(
                ", nejvíc k projektu {name}",
                ", most of them in project {name}"
            );
        }
        out += ".";
    }
    let late = tools.tasks.all();
    let late = late.iter().filter(|t| t.is_late(today(now))).count();
    if late > 0 {
        let left = match late {
            1 => say!("zbývá jeden úkol", "one task"),
            2..=4 => say!("zbývají {late} úkoly", "{late} tasks"),
            _ => say!("zbývá {late} úkolů", "{late} tasks"),
        };
        out += &say!(" Po termínu {left}.", " Overdue: {left}.");
    }
    let totals = tools.tracking.totals(from, now);
    let sum: i64 = totals.iter().map(|(_, s)| s).sum();
    if sum >= 60 {
        out += &say!(" Naměřeno {}", " Tracked {}", spoken_length(sum));
        if totals.len() > 1 {
            out += &say!(
                ", nejvíc {} ({})",
                ", most on {} ({})",
                totals[0].0,
                spoken_length(totals[0].1)
            );
        }
        out += ".";
    }
    let habits: Vec<String> = tools
        .habits
        .all()
        .iter()
        .map(|h| {
            let days = (0..7).filter(|ago| h.is_done(today(now) - ago)).count();
            format!("{} {days}×", h.nazev)
        })
        .collect();
    if !habits.is_empty() {
        out += &say!(" Návyky: {}.", " Habits: {}.", habits.join(", "));
    }
    out
}

fn tasks_counted(n: usize) -> String {
    count(
        n,
        Text("úkol", "task").now(),
        Text("úkoly", "tasks").now(),
        Text("úkolů", "tasks").now(),
    )
}

/// Počet se slovem. Angličtina tvar pro dva až čtyři nemá, bere `many`.
pub(crate) fn count(n: usize, one: &str, few: &str, many: &str) -> String {
    let word = match n {
        1 => one,
        2..=4 if reply::current() == Lang::Cs => few,
        _ => many,
    };
    format!("{n} {word}")
}

/// „Týdenní souhrn“, „shrň mi poslední týden“
pub fn is_wanted(text: &str) -> bool {
    let words = normalize(text);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    let later = has(&["pristi", "dalsi", "posasi", "pocasi", "pripom", "kazd"]);
    words.len() <= 8
        && !later
        && has(&["tiden", "tidn"])
        && has(&["souhrn", "shrn", "sumar", "prehled", "hodnocen", "bilanc"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{habits::Ask as Habit, tracking::Ask as Track};

    #[test]
    fn plan_is_part_of_the_week() {
        let (tools, _) = crate::tools::tests::fake_tools("tyden-plan");
        let now = Now::parse("2026-12-23 12:00").unwrap();
        assert_eq!(planned(&tools, now), "");
        let tasks = &tools.tasks;
        tasks.add_at("napsat texty, projekt Web", now).unwrap();
        tasks.finish(tasks.all()[0].od, now).unwrap();
        let sunday = Now::parse("2026-12-20 12:00").unwrap();
        tasks.add_at("zaplatit do pondělka", sunday).unwrap();
        for (what, from, hours) in [("Web", 0, 3), ("porady", 4, 1)] {
            let start = now.stamp() - DAY + from * 3600;
            let track = |ask, at| tools.tracking.ask(&ask, Now::from_stamp(at)).unwrap();
            track(Track::Start(what.into()), start);
            track(Track::Stop, start + hours * 3600);
        }
        let habit = |ask| tools.habits.ask(&ask, now).unwrap();
        habit(Habit::New("běhat".into()));
        habit(Habit::Mark("běhat".into()));
        let said = planned(&tools, now);
        assert!(
            said.contains("Hotové máte 1 úkol, nejvíc k projektu Web."),
            "{said}"
        );
        assert!(said.contains("Po termínu zbývá jeden úkol."), "{said}");
        assert!(said.contains("nejvíc Web (3 hodiny)"), "{said}");
        assert!(said.contains("běhat 1×"), "{said}");
    }

    #[test]
    fn it_is_recognised() {
        for text in [
            "Týdenní souhrn.",
            "Shrň mi poslední týden.",
            "Řekni mi souhrn minulého týdne.",
        ] {
            assert!(is_wanted(text), "{text}");
        }
        for text in [
            "Shrň mi tenhle článek.",
            "Přehled počasí na týden.",
            "Co jsme řešili minulý týden?",
            "Každý týden mi řekni přehled.",
        ] {
            assert!(!is_wanted(text), "{text}");
        }
    }

    #[test]
    fn numbers_come_from_the_log() {
        let store = Store::in_memory();
        let db = Db::in_memory(store.clone());
        let spending = Spending::in_memory();
        let now = Now::local();
        let get = || summary(&db, &spending, &store, now).unwrap();
        assert!(get().is_none());
        for i in 0..6 {
            db.record("uživatel", &format!("Proč je {i} nejlepší číslo na světě?"));
        }
        db.record("uživatel", "Otevři Spotify a pusť hudbu prosím.");
        db.record(HANDOFF, "potřebuje internet: něco");
        db.record("chyba", "mikrofon neodpovídá");
        spending.add(0.42);
        let week = get().unwrap();
        for part in ["7 vět", "85 procent", "0,42", "jedna věc", "mikrofon"] {
            assert!(week.said.contains(part), "{part}: {}", week.said);
        }
        assert_eq!(week.sentences.len(), 6);
        assert!(week.sentences[0].contains('0'));
        db.record("chyba", "mikrofon neodpovídá");
        let said = get().unwrap().said;
        assert!(
            said.contains("Nepovedly se mi 2 věci, nejčastěji"),
            "{said}"
        );
    }
}
