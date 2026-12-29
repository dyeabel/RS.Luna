//! Česko-anglický slovník se všemi tvary slov. Místní model vzácnější slova plete: hrocha
//! přeložil jako divočáka a mývala jako ženu, která pere. Slovník mu proto k přání napoví.
//!
//! Data jsou z Wikislovníku (CC BY-SA) a vyrábí je `mereni/slovnik.py`. Rozbalí se jen na
//! dobu hledání, v paměti nezůstávají.

use std::io::Read;

const DATA: &[u8] = include_bytes!("../model/slovnik.gz");
/// Víc významů by zadání jen zamlžilo.
const MEANINGS: usize = 5;

/// Slovo z věty a co znamená.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub said: String,
    /// Základní tvar: „hrocha“ je „hroch“.
    pub base: String,
    pub meanings: Vec<String>,
    pub is_noun: bool,
}

/// Najde ve slovníku všechna slova věty. Slova, která neobsahuje, vynechá.
pub fn look_up(text: &str) -> Vec<Entry> {
    find(text, &unpack())
}

fn unpack() -> String {
    let mut all = String::new();
    if let Err(e) = flate2::read::GzDecoder::new(DATA).read_to_string(&mut all) {
        crate::problem!("slovník: {e}"; "dictionary: {e}");
        return String::new();
    }
    all
}

/// Tvary podstatných jmen, ke kterým slovo patří. První tvar je základní.
pub fn noun_forms(word: &str) -> Vec<Vec<String>> {
    let word = word.to_lowercase();
    if word.is_empty() {
        return Vec::new();
    }
    unpack()
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let is_noun = matches!(parts.next(), Some("n" | "j"));
            parts.next().filter(|_| is_noun)
        })
        .filter(|forms| forms.split(' ').any(|f| f == word))
        .map(|forms| forms.split(' ').map(String::from).collect())
        .collect()
}

fn find(text: &str, all: &str) -> Vec<Entry> {
    struct Word {
        said: String,
        lower: String,
        /// Druh slova a jeho významy.
        found: Vec<(char, String, Vec<String>)>,
    }
    let mut words: Vec<Word> = Vec::new();
    let lower = text.to_lowercase();
    let spoken: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    let mut phrases: Vec<(usize, usize, String, Vec<String>)> = Vec::new();
    for said in text.split(|c: char| !c.is_alphabetic()) {
        let lower = said.to_lowercase();
        if lower.chars().count() >= 3 && !words.iter().any(|w| w.lower == lower) {
            words.push(Word {
                said: said.into(),
                lower,
                found: Vec::new(),
            });
        }
    }
    for line in all.lines() {
        let mut parts = line.split('\t');
        let (Some(kind), Some(forms), Some(meanings)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if kind == "s" {
            if let Some(at) = together(forms, &spoken) {
                let long = forms.split(' ').count();
                let list = meanings.split("; ").map(String::from).collect();
                phrases.push((at, long, forms.into(), list));
            }
            continue;
        }
        // Hledání podřetězce je mnohem rychlejší než dělení všech tvarů.
        for word in &mut words {
            if forms.contains(&word.lower) && forms.split(' ').any(|f| f == word.lower) {
                let kind = kind.chars().next().unwrap_or('n');
                let list = meanings.split("; ").map(String::from).collect();
                let base = forms.split(' ').next().unwrap_or(&word.lower);
                word.found.push((kind, base.into(), list));
            }
        }
    }
    let whole = phrases.iter().map(|(at, long, base, meanings)| Entry {
        said: spoken[*at..at + long].join(" "),
        base: base.clone(),
        meanings: meanings.iter().take(MEANINGS).cloned().collect(),
        is_noun: true,
    });
    // Slova, ze kterých se spojení skládá, by jen mátla.
    let inside: Vec<&str> = phrases
        .iter()
        .flat_map(|(at, long, ..)| spoken[*at..at + long].iter().copied())
        .collect();
    let alone = words
        .into_iter()
        .filter(|w| !inside.contains(&w.lower.as_str()))
        .filter_map(|word| {
            let mut found = word.found;
            // „Řeky“ s malým písmenem nejsou lidé z Řecka.
            let is_name = word.said.chars().next().is_some_and(char::is_uppercase);
            if found.iter().any(|(kind, ..)| *kind != 'j') && !is_name {
                found.retain(|(kind, ..)| *kind != 'j');
            }
            found.sort_by_key(|(kind, ..)| "njavp".find(*kind));
            let is_noun = found.first().is_some_and(|(kind, ..)| "nj".contains(*kind));
            // Od každého slova stejného tvaru aspoň něco.
            let mut meanings: Vec<String> = Vec::new();
            for at in 0..MEANINGS {
                for (.., list) in &found {
                    if let Some(m) = list.get(at).filter(|m| !meanings.contains(m)) {
                        meanings.push(m.clone());
                    }
                }
            }
            meanings.truncate(MEANINGS);
            let base = found.first().map(|(_, base, _)| base.clone());
            (!meanings.is_empty()).then_some(Entry {
                base: base.unwrap_or_default(),
                said: word.said,
                meanings,
                is_noun,
            })
        });
    whole.chain(alone).collect()
}

/// Kde ve větě zaznělo slovní spojení, i skloňované: „větrného mlýna“.
fn together(phrase: &str, spoken: &[&str]) -> Option<usize> {
    let parts: Vec<&str> = phrase.split(' ').collect();
    let same = |part: &str, word: &str| {
        let letters = part.chars().count();
        let start = letters.saturating_sub(2).max(letters.min(3));
        let long = word.chars().count();
        long <= letters + 3 && part.chars().take(start).eq(word.chars().take(start))
    };
    spoken
        .windows(parts.len())
        .position(|w| parts.iter().zip(w).all(|(part, word)| same(part, word)))
}

/// Řádky, které dostane model k přání.
pub fn lines(entries: &[Entry]) -> String {
    entries
        .iter()
        .map(|e| format!("Slovník: {} = {}\n", e.base, e.meanings.join(" / "))) // jen česky: zadání modelu
        .collect()
}

/// Anglicky to hlavní, o čem věta je, tedy první podstatné jméno, bez vysvětlivek.
pub fn main(entries: &[Entry]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for meaning in entries
        .iter()
        .find(|e| e.is_noun)
        .iter()
        .flat_map(|e| &e.meanings)
    {
        let name = meaning.split(" (").next().unwrap_or(meaning).trim();
        if !name.is_empty() && !out.iter().any(|m| m == name) {
            out.push(name.into());
        }
    }
    out
}

/// Podstatná jména, která anglická věta neobsahuje v žádném významu.
pub fn missing<'a>(entries: &'a [Entry], english: &str) -> Vec<&'a Entry> {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphabetic())
            .filter(|w| w.len() > 2)
            .map(str::to_lowercase)
            .collect()
    };
    let there = words(english);
    let same = |a: &str, b: &str| {
        let start = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
        start >= a.len().min(b.len()).min(5)
    };
    entries
        .iter()
        .filter(|e| e.is_noun)
        .filter(|e| {
            !e.meanings.iter().any(|m| {
                let name = m.split(" (").next().unwrap_or(m);
                // „chimney sweep“ není komín, rozhoduje poslední slovo.
                name.split(',').any(|name| {
                    let last = words(name).pop();
                    last.is_some_and(|w| there.iter().any(|t| same(&w, t)))
                })
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(word: &str) -> String {
        let found = look_up(word);
        found
            .first()
            .map(|e| e.meanings[0].clone())
            .unwrap_or_default()
    }

    #[test]
    fn inflected_words_are_found() {
        for (said, meaning) in [
            ("hrocha", "hippopotamus"),
            ("mývala", "raccoon"),
            ("mrože", "walrus"),
            ("plcha", "dormouse"),
            ("trakař", "wheelbarrow"),
            ("kudlanku", "mantis (insect)"),
            ("sýkorku", "small tit (bird)"),
        ] {
            assert_eq!(first(said), meaning, "{said}");
        }
        assert_eq!(look_up("Nakresli xyzqw"), look_up("Nakresli"));
    }

    #[test]
    fn noun_forms_start_with_the_base() {
        let contract = noun_forms("Smlouvou");
        assert_eq!(contract.len(), 1, "{contract:?}");
        assert_eq!(contract[0][0], "smlouva");
        assert!(contract[0].iter().any(|f| f == "smlouvu"));
        // Slovo může patřit k víc jménům, sloveso k žádnému.
        let bases: Vec<_> = noun_forms("čtvrtek").iter().map(|f| f[0].clone()).collect();
        assert_eq!(bases, ["čtvrtek", "čtvrtka"]);
        assert!(noun_forms("přijdu").is_empty());
        assert!(noun_forms("").is_empty());
        for day in [
            "pondělím",
            "úterým",
            "středou",
            "pátkem",
            "sobotou",
            "nedělí",
        ] {
            assert!(!noun_forms(day).is_empty(), "{day}");
        }
    }

    #[test]
    fn phrase_beats_its_words() {
        let mill = look_up("starého větrného mlýna");
        assert_eq!(mill[0].said, "větrného mlýna");
        assert_eq!(mill[0].meanings, ["windmill"]);
        assert_eq!(mill.len(), 2, "{mill:?}");
    }

    #[test]
    fn small_letters_are_not_names() {
        let river = look_up("čáp u řeky");
        assert!(
            river.iter().any(|e| e.meanings[0].contains("river")),
            "{river:?}"
        );
        assert!(first("Prahou").starts_with("Prague"));
    }

    #[test]
    fn wrong_translation_is_noticed() {
        let words = look_up("hrocha v čepici");
        let missed = |english: &str| -> Vec<String> {
            missing(&words, english)
                .iter()
                .map(|e| e.said.clone())
                .collect()
        };
        assert_eq!(missed("A wild boar wearing a cap."), ["hrocha"]);
        assert!(missed("A hippo wearing a red cap.").is_empty());
    }
}
