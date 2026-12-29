//! „Co se děje na počítači“: otevřené programy, zátěž a co zrovna dělá Luna. Titulky oken
//! sem nepatří, popis obrazovek dělá zvlášť místní model.

use crate::{matcher::normalize, reply::Text, say};

/// Kolik dalších programů zazní nahlas.
const SPOKEN: usize = 5;
const GB: f64 = (1u64 << 30) as f64;

/// Ptá se věta, co se děje na počítači? „Co se tam děje“ myslí počítač jen z telefonu.
pub fn wanted(text: &str, on_phone: bool) -> bool {
    crate::mixed::either(text, |said| asks(said, on_phone).then_some(())).is_some()
}

fn asks(text: &str, on_phone: bool) -> bool {
    let bare = |text: &str| {
        const FILLERS: [&str; 10] = [
            "luno", "luna", "prosim", "te", "mi", "rekni", "hele", "ted", "prave", "zrovna",
        ];
        let words = normalize(text).into_iter();
        let words: Vec<_> = words.filter(|w| !FILLERS.contains(&w.as_str())).collect();
        words.join(" ")
    };
    let said = bare(text);
    let is = |phrase: &str| bare(phrase) == said;
    // jen česky: slova k rozpoznání
    let asked = ["co se děje na počítači", "co dělá počítač", "co tam běží"];
    asked.into_iter().any(is) || on_phone && is("co se tam děje") // jen česky: slova k rozpoznání
}

/// Stav počítače v jednu chvíli.
#[derive(Debug, Default)]
pub struct Now {
    /// Program v popředí.
    pub front: Option<String>,
    pub others: Vec<String>,
    /// Program, který počítač znatelně zatěžuje.
    pub heavy: Option<String>,
    /// Vytížení procesoru v procentech.
    pub cpu: u32,
    /// Obsazená a celková paměť v bajtech. Nuly, když ji nejde zjistit.
    pub memory: (u64, u64),
    /// Celá věta o práci Luny.
    pub luna: Option<String>,
}

impl Now {
    /// Celý seznam do okna.
    pub fn shown(&self) -> String {
        self.said(usize::MAX)
    }

    pub fn spoken(&self) -> String {
        self.said(SPOKEN)
    }

    fn said(&self, most: usize) -> String {
        let mut said = Vec::new();
        if let Some(front) = &self.front {
            said.push(say!(
                "V popředí máte {front}.",
                "In front you have {front}."
            ));
        }
        if !self.others.is_empty() {
            let mut names = self.others.clone();
            if names.len() > most {
                let more = names.len() - most;
                names.truncate(most);
                let next = if more < 5 { "další" } else { "dalších" }; // jen česky: český tvar
                // jiné údaje: český tvar
                names.push(say!("{more} {next}", "{more} more"));
            }
            let run = if self.front.is_some() {
                Text("Dál běží", "Also running:")
            } else {
                Text("Běží", "Running:")
            };
            said.push(format!("{} {}.", run.now(), listed(&names)));
        } else if self.front.is_none() {
            said.push(say!(
                "Žádný program otevřený nemáte.",
                "You have no program open."
            ));
        }
        let (used, total) = self.memory;
        if total > 0 {
            let percent = match self.cpu {
                1 => "procento",
                2..=4 => "procenta",
                _ => "procent",
            };
            let start = match &self.heavy {
                Some(program) => say!(
                    "Nejvíc počítač zatěžuje {program}, procesor",
                    "{program} loads the computer most, processor"
                ),
                None => say!("Procesor", "Processor"),
            };
            // jiné údaje: český tvar
            said.push(say!(
                "{start} {} {percent}, paměť {:.0} z {:.0} gigabajtů.",
                "{start} {} percent, memory {:.0} of {:.0} gigabytes.",
                self.cpu,
                used as f64 / GB,
                total as f64 / GB
            ));
        }
        said.extend(self.luna.clone());
        said.join(" ")
    }
}

/// „Outlook, Teams a Spotify“
pub fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => say!("{} a {last}", "{} and {last}", first.join(", ")),
    }
}

/// První věta popisu od modelu. „27. prosince“ větu nekončí.
pub fn first_sentence(text: &str) -> &str {
    let text = text.trim();
    let text = text.lines().next().unwrap_or_default();
    let end = text.char_indices().find(|&(at, c)| {
        let rest = &text[at + c.len_utf8()..];
        matches!(c, '.' | '!' | '?')
            && rest.starts_with(' ')
            && rest.trim_start().starts_with(char::is_uppercase)
    });
    end.map_or(text, |(at, _)| &text[..=at])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::{Load, heaviest};

    #[test]
    fn questions_about_the_computer() {
        for text in [
            "co se děje na počítači",
            "Luno, co se teď děje na počítači?",
            "co dělá počítač",
            "co tam běží",
        ] {
            assert!(wanted(text, false) && wanted(text, true), "{text}");
        }
        let english = crate::mixed::to_czech("what's happening on my computer");
        assert!(wanted(&english.expect("anglicky"), false));
        assert!(wanted("co se tam děje", true));
        assert!(!wanted("co se tam děje", false));
        for text in [
            "co se děje na obrazovce",
            "jak je vytížený procesor",
            "co mám otevřené",
        ] {
            assert!(!wanted(text, false) && !wanted(text, true), "{text}");
        }
    }

    fn now(others: &[&str]) -> Now {
        Now {
            front: Some("Edge".into()),
            others: others.iter().map(|n| n.to_string()).collect(),
            heavy: Some("Teams".into()),
            cpu: 23,
            memory: (18 << 30, 32 << 30),
            luna: None,
        }
    }

    #[test]
    fn answer_has_its_order() {
        let usual = now(&["Outlook", "Teams", "Spotify"]);
        let said = "V popředí máte Edge. Dál běží Outlook, Teams a Spotify. Nejvíc počítač \
                    zatěžuje Teams, procesor 23 procent, paměť 18 z 32 gigabajtů.";
        assert_eq!(usual.spoken(), said);
        assert_eq!(usual.shown(), said);

        let many = now(&["A", "B", "C", "D", "E", "F", "G", "H"]);
        assert!(many.spoken().contains("Dál běží A, B, C, D, E a 3 další."));
        assert!(many.shown().contains("Dál běží A, B, C, D, E, F, G a H."));

        let busy = Now {
            luna: Some("Já právě kreslím obrázek.".into()),
            ..now(&[])
        };
        assert!(
            busy.spoken()
                .ends_with("gigabajtů. Já právě kreslím obrázek.")
        );

        let bare = Now {
            front: None,
            heavy: None,
            ..now(&[])
        };
        assert_eq!(
            bare.spoken(),
            "Žádný program otevřený nemáte. Procesor 23 procent, paměť 18 z 32 gigabajtů."
        );
    }

    #[test]
    fn programs_are_summed() {
        let load = |parts: &[(&str, f32, u64)]| Load {
            cpu: 0.0,
            used: 0,
            total: 100,
            by_program: parts
                .iter()
                .map(|&(n, c, m)| (n.to_string(), c, m))
                .collect(),
        };
        let three = load(&[("Teams", 10.0, 1); 3]);
        assert_eq!(heaviest(&three).as_deref(), Some("Teams"));
        assert_eq!(heaviest(&load(&[("Teams", 24.0, 24)])), None);
        let memory = load(&[("Edge", 1.0, 13), ("Edge", 1.0, 13), ("Teams", 2.0, 1)]);
        assert_eq!(heaviest(&memory).as_deref(), Some("Edge"));
    }

    #[test]
    fn description_is_one_sentence() {
        let text = "Máte otevřený kalendář na 27. prosince. Vlevo je seznam.";
        assert_eq!(
            first_sentence(text),
            "Máte otevřený kalendář na 27. prosince."
        );
        assert_eq!(first_sentence("Editor s kódem"), "Editor s kódem");
    }
}
