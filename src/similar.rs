//! Které jméno uživatel myslel, když ho přepis řeči napsal jinak: „slek“ je Slack.

use serde::{Deserialize, Serialize};

use crate::{
    apps::{skeleton, sound},
    matcher::{is_label, normalize, word_similarity},
};

/// Od jaké podoby zvuku stojí jméno aspoň za otázku.
const WEAK: f64 = 0.65;
/// Delší řeč už není jméno.
const MAX_WORDS: usize = 4;

/// Druh věci, které jméno patří. „Prochovi“ u úkolu nic neříká o aplikaci.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    App,
    Program,
    Tab,
    Element,
    Task,
    Habit,
    Project,
    Reminder,
}

/// Pořadí ve jménech, která se řečenému podobají.
#[derive(Debug, PartialEq, Eq)]
pub enum Near {
    None,
    One(usize),
    /// Je potřeba se zeptat. Nejlepší je první.
    Unsure(Vec<usize>),
}

/// Jistá je jen jediná silná shoda. Víc silných nebo jen slabé znamenají otázku.
pub fn near(kind: Kind, said: &str, names: &[String]) -> Near {
    let said = normalize(said);
    if said.is_empty() || said.len() > MAX_WORDS {
        return Near::None;
    }
    let names: Vec<Vec<String>> = names.iter().map(|n| normalize(n)).collect();
    // „Skříň“ není klávesnice na obrazovce, ale úkol se smí říct jedním slovem.
    let whole = matches!(kind, Kind::App | Kind::Program | Kind::Tab | Kind::Element);
    let hits = |score: fn(&[String], &[String]) -> Option<f64>| -> Vec<usize> {
        let mut hits: Vec<(usize, f64)> = names
            .iter()
            .enumerate()
            .filter(|(_, name)| !whole || said.len() * 2 >= name.len())
            .filter_map(|(i, name)| Some((i, score(&said, name)?)))
            .collect();
        hits.sort_by(|a, b| b.1.total_cmp(&a.1));
        hits.into_iter().map(|(i, _)| i).collect()
    };
    match hits(strong)[..] {
        [only] => Near::One(only),
        [] => match hits(weak) {
            weak if weak.is_empty() => Near::None,
            weak => Near::Unsure(weak),
        },
        ref many => Near::Unsure(many.to_vec()),
    }
}

/// Každé řečené slovo je ve jménu, třeba v jiném pádě nebo napsané podle zvuku.
fn strong(said: &[String], name: &[String]) -> Option<f64> {
    average(said.iter(), name, |a, b| {
        let same = word_similarity(a, b);
        if same > 0.0 {
            return Some(same);
        }
        let bones = skeleton(&sound(a));
        let alike = sound_similarity(a, b);
        (bones.chars().count() >= 3 && bones == skeleton(&sound(b)) && alike >= 0.55)
            .then_some(alike)
    })
}

/// Každé delší řečené slovo zní podobně jako některé ve jménu.
fn weak(said: &[String], name: &[String]) -> Option<f64> {
    let long = said.iter().filter(|w| w.chars().count() > 3);
    average(long, name, |a, b| {
        Some(sound_similarity(a, b)).filter(|s| *s >= WEAK)
    })
}

/// Jiné číslo je jiná věc, i když zní podobně.
fn sound_similarity(a: &str, b: &str) -> f64 {
    if a != b && (is_label(a) || is_label(b)) {
        return 0.0;
    }
    strsim::normalized_levenshtein(&sound(a), &sound(b))
}

/// Průměr nejlepších shod. `None`, když některé slovo shodu nemá nebo žádné není.
fn average<'a>(
    said: impl Iterator<Item = &'a String>,
    name: &[String],
    score: impl Fn(&str, &str) -> Option<f64>,
) -> Option<f64> {
    let best: Vec<f64> = said
        .map(|w| {
            let scores = name.iter().filter_map(|n| score(w, n));
            scores.max_by(f64::total_cmp)
        })
        .collect::<Option<_>>()?;
    (!best.is_empty()).then(|| best.iter().sum::<f64>() / best.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(kind: Kind, said: &str, names: &[&str]) -> Near {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        near(kind, said, &names)
    }

    #[test]
    fn sound_finds_the_right_name() {
        for (kind, said, names, expected) in [
            (Kind::App, "slek", ["Slack", "Discord"], Near::One(0)),
            (Kind::App, "týms", ["Teams", "Steam"], Near::One(0)),
            (
                Kind::App,
                "diskont",
                ["Discord", "Spotify"],
                Near::Unsure(vec![0]),
            ),
            (
                Kind::Task,
                "slek",
                ["Napsat na Slack", "Koupit mléko"],
                Near::One(0),
            ),
            (
                Kind::Task,
                "prochovi",
                ["Zavolat Hrochovi", "Koupit mléko"],
                Near::Unsure(vec![0]),
            ),
        ] {
            assert_eq!(search(kind, said, &names), expected, "{said}");
        }
        let Near::Unsure(mut both) =
            search(Kind::Task, "fakturu", &["Faktura leden", "Faktura únor"])
        else {
            panic!("dvě faktury");
        };
        both.sort();
        assert_eq!(both, [0, 1]);
    }

    #[test]
    fn best_name_is_first() {
        let names = ["Zavolat Prokopovi", "Zavolat Hrochovi"];
        assert_eq!(
            search(Kind::Task, "krochovi", &names),
            Near::Unsure(vec![1, 0])
        );
    }

    #[test]
    fn ordinary_words_match_nothing() {
        for (kind, said, names) in [
            (Kind::App, "word", &["Excel", "Spotify"][..]),
            (Kind::App, "skříň", &["On-Screen Keyboard"]),
            (Kind::App, "video", &["Word", "Excel"]),
            (Kind::App, "lano", &["Luna"]),
            (Kind::Task, "praha", &["Koupit mléko"]),
            (Kind::Task, "rachovinu", &["Zavolat účetní"]),
            // Krátká slova sama nic neznamenají a dlouhá věta není jméno.
            (Kind::Task, "na to", &["Koupit mléko"]),
            (
                Kind::Task,
                "koupit mléko koupit mléko koupit",
                &["Koupit mléko"],
            ),
            // Jiné číslo je jiná věc.
            (Kind::Task, "2024", &["Daně 2025"]),
            (Kind::App, "", &["Luna"]),
            (Kind::App, "?!", &["Luna"]),
            (Kind::App, "word", &[]),
        ] {
            assert_eq!(search(kind, said, names), Near::None, "{said}");
        }
    }

    #[test]
    fn half_of_an_app_name_is_needed() {
        let names = ["Chrome Remote Desktop Host"];
        assert_eq!(search(Kind::App, "chrome", &names), Near::None);
        assert_eq!(search(Kind::Tab, "chrome", &names), Near::None);
        assert_eq!(search(Kind::Task, "chrome", &names), Near::One(0));
    }
}
