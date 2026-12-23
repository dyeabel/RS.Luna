//! Ohlédnutí za rozhovorem: co o sobě uživatel řekl a má smysl si pamatovat.
//!
//! Běží v klidu na místním modelu, nic neopouští počítač. Model jen navrhuje. Program mu
//! dá pouze věty, ve kterých uživatel mluví o sobě, a uloží jen fakta, která z nich
//! opravdu vycházejí. Text z webu ani odpovědi Clauda se sem nedostanou.

use anyhow::Result;

use crate::{db::Db, guard, matcher::normalize, memory::Memory, router::Router};

const MARK: &str = "ohlednuti";
/// Kolik vět najednou, ať se zadání vejde a model se neztratí.
const BATCH: usize = 12;
const MAX_FACT: usize = 140;

/// Mluví uživatel o sobě něco, co by mohlo platit déle?
fn is_about_user(text: &str) -> bool {
    let words = normalize(text);
    let is = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let starts = |list: &[&str]| words.iter().any(|w| list.iter().any(|p| w.starts_with(p)));
    let about = is(&[
        "jsem", "mam", "nemam", "muj", "moje", "moji", "mou", "mne", "me", "mi", "mame", "nas",
        "nase", "nasi", "rad", "rada", "nerad", "nerada",
    ]) || starts(&[
        "bidlim",
        "pracuj",
        "delam",
        "chodim",
        "jezdim",
        "jmenuj",
        "nesnas",
        "miluj",
        "nejim",
        "jim",
        "piju",
        "piji",
        "nepij",
        "hraju",
        "hraji",
        "bavi",
        "zajim",
        "sbiram",
        "studuj",
        "ucim",
        "vstavam",
        "sportuj",
        "programuj",
    ]);
    about && words.len() >= 4 && !guard::is_question(text) && !guard::is_command(text)
}

/// Věci, které si Jarvis sám od sebe neukládá. Na výslovnou žádost ano.
fn is_sensitive(fact: &str) -> bool {
    normalize(fact).iter().any(|w| {
        [
            "hesl", "pin", "kart", "rodneh", "nemoc", "nemocn", "lek", "lecb", "diagn", "depres",
            "politi", "voli", "nabozen", "viriz", "vira", "sexu", "dluh", "plat", "viplat",
        ]
        .iter()
        .any(|p| w.starts_with(p))
    })
}

/// Vychází fakt z toho, co zaznělo? Místní model si občas něco přidá.
fn is_grounded(fact: &str, said: &[String]) -> bool {
    // Začátky delších slov, na koncovce nezáleží.
    let starts = |text: &str| -> Vec<String> {
        let words = normalize(text);
        let long = words.iter().filter(|w| w.chars().count() >= 4);
        long.map(|w| w.chars().take(4).collect()).collect()
    };
    let source = starts(&said.join(" "));
    let mut words = starts(fact);
    words.retain(|w| w != "uziv" && w != "jmen");
    let found = words.iter().filter(|w| source.contains(w)).count();
    found >= 1 && found * 2 >= words.len()
}

/// Fakta, která projdou kontrolou.
pub fn choose(answer: &str, said: &[String]) -> Vec<String> {
    answer
        .lines()
        .filter_map(|l| l.trim().strip_prefix('-'))
        .map(|l| l.trim().to_string())
        .filter(|f| (8..=MAX_FACT).contains(&f.chars().count()))
        .filter(|f| !is_sensitive(f) && is_grounded(f, said))
        .take(4)
        .collect()
}

/// Projde, co uživatel řekl od minula. Vrátí nová fakta, `None` když model není k dispozici.
pub async fn look_back(db: &Db, memory: &Memory, router: &Router) -> Result<Option<Vec<String>>> {
    let mark = db.load::<i64>(MARK)?.first().copied();
    let new = db.said_since(mark.unwrap_or(0), 200)?;
    let Some((last, _)) = new.last().cloned() else {
        return Ok(Some(Vec::new()));
    };
    let mut said: Vec<String> = new.into_iter().map(|(_, text)| text).collect();
    said.retain(|text| is_about_user(text));
    let mut learned = Vec::new();
    for batch in said.chunks(BATCH) {
        let Some(answer) = router.facts(&batch.join("\n")).await? else {
            return Ok(None);
        };
        for fact in choose(&answer, batch) {
            if memory.remember_from_talk(&fact)? {
                learned.push(fact);
            }
        }
    }
    db.save(MARK, &[last])?;
    Ok(Some(learned))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_talk_about_the_user_is_considered() {
        for text in [
            "Moje žena se jmenuje Petra.",
            "Bydlím v Brně na Vinohradech.",
            "Kafe piju vždycky bez cukru.",
        ] {
            assert!(is_about_user(text), "{text}");
        }
        for text in [
            "Otevři mi Spotify.",
            "Jaké mám připomínky?",
            "Mám hlad.",
            "Zesil to ještě.",
        ] {
            assert!(!is_about_user(text), "{text}");
        }
    }

    #[test]
    fn made_up_and_sensitive_facts_are_dropped() {
        let said = [
            "moje žena petra má ráda orchideje".to_string(),
            "heslo do banky mám uložené v sešitu".to_string(),
        ];
        let answer = "- Uživatelova žena se jmenuje Petra.\n- Žena Petra má ráda orchideje.\n\
                      - Uživatel vlastní velkou zahradu s bazénem.\n- Uživatel má heslo v sešitu.\nNIC";
        let kept = choose(answer, &said);
        assert_eq!(kept.len(), 2, "{kept:?}");
        assert!(choose("NIC", &said).is_empty());
    }
}
