//! Souhrn posledního týdne: kolik toho Luna zvládla, co se nepovedlo a kolik stál Claude.
//!
//! Čísla počítá program ze záznamu. Témata rozhovorů shrne místní model, Claude je nedostane.

use anyhow::Result;

use crate::{
    clock::{DAY, Now},
    db::{Db, HANDOFF, is_recall},
    guard,
    matcher::normalize,
    settings::Store,
    spending::{Spending, decimal},
};

/// Kolik znaků vět dostane místní model.
const MOST: usize = 4000;
/// Z méně vět témata nevyplynou.
const ENOUGH: usize = 5;

pub struct Week {
    pub said: String,
    /// Věty k rozboru témat, nejstarší první. Povely mezi nimi nejsou.
    pub sentences: Vec<String>,
}

pub fn summary(db: &Db, spending: &Spending, store: &Store, now: Now) -> Result<Option<Week>> {
    let all = db.search("", Some((now.stamp() - 7 * DAY, i64::MAX)), 100_000)?;
    let of = |kind: &'static str| all.iter().filter(move |e| e.kind == kind);
    let heard = of("uživatel").count();
    if heard == 0 {
        return Ok(None);
    }
    let alone = heard.saturating_sub(of(HANDOFF).count()) * 100 / heard;
    let mut said = format!(
        "Za poslední týden jsem dostala {}, bez Clauda jsem jich zvládla {alone} procent.",
        count(heard, "větu", "věty", "vět")
    );
    let spent = spending.last_days(7, now);
    if spent.dollars > 0.0 {
        said += &format!(" Claude stál asi {} dolaru", decimal(spent.dollars));
        said += &match spent.since {
            Some(day) => format!(", počítám to od {day}."),
            None => ".".into(),
        };
    } else if !spent.is_known {
        said += " Kolik stál Claude, po dnech zatím nevím, začínám to počítat teď.";
    } else if store.get().limit_mesicne > 0.0 && spent.since.is_none() {
        said += " Claude nestál nic.";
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
        let total = count(of("chyba").count(), "věc", "věci", "věcí");
        let which = if *n > 1 { "nejčastěji" } else { "naposledy" };
        said += &format!(
            " Nepovedla se mi {total}, {which} „{}“.",
            text.trim_end_matches(['.', ' '])
        )
        .replace("Nepovedla se mi 1 ", "Nepovedla se mi jedna ");
        if of("chyba").count() != 1 {
            said = said.replace("Nepovedla se mi", "Nepovedly se mi");
        }
    }
    let lessons = of("učení").count();
    if lessons > 0 {
        said += &format!(
            " Poučila jsem se {}.",
            count(lessons, "jednou", "krát", "krát").replace("1 jednou", "jednou")
        );
    }

    let mut sentences: Vec<String> = Vec::new();
    let mut length = 0;
    for entry in of("uživatel") {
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

fn count(n: usize, one: &str, few: &str, many: &str) -> String {
    let word = match n {
        1 => one,
        2..=4 => few,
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
