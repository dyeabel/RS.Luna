//! „Myslel jste Faktura leden, nebo Faktura únor?“ a odpověď na to.

use super::*;
use crate::{
    similar::Kind as Sort,
    tasks::{Hit, pick},
    tools::{Candidate, Choice},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Answer {
    Pick(usize),
    No,
    /// Odpověď to je, ale neříká, které jméno.
    Again,
    /// Jiná věta.
    Other,
}

/// Co věta odpovídá na výběr z těchto jmen.
pub(super) fn answer(text: &str, names: &[Candidate]) -> Answer {
    let words = normalize(text);
    let polite = [
        "luno", "luna", "prosim", "ten", "ta", "to", "toho", "tu", "tim", "ano", "myslim",
        "myslel", "jsem", "spis",
    ];
    let rest: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !polite.contains(w))
        .collect();
    let no = [
        "ne", "nic", "nechci", "zadni", "zadne", "zadnou", "zadna", "ani", "1", "jedno", "jeden",
        "jednu", "nech", "bit", "dekuji",
    ];
    let refuses = rest.iter().any(|w| {
        ["ne", "nic", "nechci", "nech"].contains(w) || w.starts_with("zadn") || *w == "ani"
    });
    if guard::is_refusal(text) || refuses && rest.iter().all(|w| no.contains(w)) {
        return Answer::No;
    }
    // „Ne, myslel jsem…“ opravuje celou větu.
    if is_negated(text) || guard::is_question(text) {
        return Answer::Other;
    }
    if is_consent(text) {
        return match names.len() {
            1 => Answer::Pick(0),
            _ => Answer::Again,
        };
    }
    let labels: Vec<String> = names.iter().map(|n| n.label.clone()).collect();
    match pick(&rest.join(" "), &labels) {
        Hit::One(at) => return Answer::Pick(at),
        Hit::Many(_) => return Answer::Again,
        Hit::None => {}
    }
    // Slova jsou bez háčků a s „i“ místo „y“.
    let second = [
        "druhi", "druha", "druhe", "druhou", "druheho", "druhem", "druhim", "druhej",
    ];
    let order = match rest[..] {
        ["1"] => Some(0),
        ["2"] => Some(1),
        [w] | [w, "moznost" | "jmeno"] if w.starts_with("prvni") => Some(0),
        [w] | [w, "moznost" | "jmeno"] if second.contains(&w) => Some(1),
        _ => None,
    };
    match order {
        Some(at) if at < names.len() => Answer::Pick(at),
        Some(_) => Answer::Again,
        None => Answer::Other,
    }
}

impl Assistant {
    /// Zeptá se, které jméno uživatel myslel. Zatím se nic neprovede.
    pub(super) fn ask_which(&mut self, choice: Box<Choice>) {
        let question = choice.question();
        let asked = self.asked.clone();
        match choice.kind {
            // Popisky z okna do záznamu nepatří.
            Sort::Tab | Sort::Element => {
                let note = "(zeptala jsem se, co v okně myslíte)";
                self.tools.db.record("Luna", note);
                self.announce_as(&question, note.into());
            }
            _ => self.finish(&question),
        }
        self.choice = Some((choice, Instant::now() + CONFIRM_TIMEOUT, asked));
    }

    /// Čeká Luna, až uživatel vybere jméno?
    pub(super) fn is_choosing(&self) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|(_, until, _)| Instant::now() < *until)
    }

    /// Odpověď na čekající výběr a věta, které se týká. Jiná věta i uplynulý čas ho zruší.
    pub(super) fn chosen(&mut self, text: &str) -> Option<(Answer, Box<Choice>, String)> {
        let valid = self.is_choosing() && self.waiting.is_none();
        let (choice, _, asked) = self.choice.take().filter(|_| valid)?;
        let answer = answer(text, &choice.names);
        (answer != Answer::Other).then_some((answer, choice, asked))
    }

    /// `asked`: původní věta. Patří jí i pozdější oprava, ne slovu „druhé“.
    pub(super) fn choose(&mut self, answer: Answer, choice: Box<Choice>, asked: String) {
        self.hud.source("místně");
        self.asked = asked;
        match answer {
            Answer::Pick(at) => {
                let (actions, guesses) = choice.pick(at);
                if let Some((_, guess)) = guesses.last() {
                    self.tools.learn_name(guess);
                }
                self.act_on(actions, guesses);
            }
            Answer::Again => self.ask_which(choice),
            Answer::No | Answer::Other => self.finish("Dobře, nechám to být."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_understood() {
        let names = |names: &[&str]| -> Vec<Candidate> {
            let named = |n: &&str| Candidate {
                label: n.to_string(),
                value: n.to_string(),
                place: String::new(),
            };
            names.iter().map(named).collect()
        };
        let one = names(&["Zavolat Hrochovi"]);
        for (text, wanted) in [
            ("ano", Answer::Pick(0)),
            ("Ano, prosím.", Answer::Pick(0)),
            ("souhlasím", Answer::Pick(0)),
            ("zavolat Hrochovi", Answer::Pick(0)),
            ("ano, Hrochovi", Answer::Pick(0)),
            ("první", Answer::Pick(0)),
            ("druhé", Answer::Again),
            ("ne", Answer::No),
            ("Ne, děkuji.", Answer::No),
            ("nech to být", Answer::No),
            ("nedělej to", Answer::No),
            ("ne, myslel jsem Slona", Answer::Other),
            ("ano, ale nejdřív ztlum zvuk", Answer::Other),
            ("kolik je hodin", Answer::Other),
            ("zavolat Hrochovi?", Answer::Other),
            ("", Answer::Other),
        ] {
            assert_eq!(answer(text, &one), wanted, "{text}");
        }
        let three = names(&["Faktura leden", "Faktura únor", "Faktura březen"]);
        for (text, wanted) in [
            ("první", Answer::Pick(0)),
            ("tu první", Answer::Pick(0)),
            ("jedna", Answer::Pick(0)),
            ("druhé", Answer::Pick(1)),
            ("Ten druhý.", Answer::Pick(1)),
            ("ta druhá možnost", Answer::Pick(1)),
            ("druhého", Answer::Pick(1)),
            ("toho druhého", Answer::Pick(1)),
            ("toho prvního", Answer::Pick(0)),
            ("Faktura únor", Answer::Pick(1)),
            ("leden", Answer::Pick(0)),
            ("ta březen", Answer::Pick(2)),
            ("ano", Answer::Again),
            ("faktura", Answer::Again),
            ("žádnou", Answer::No),
            ("ani jedno", Answer::No),
            ("kolik je hodin", Answer::Other),
            ("ztlum zvuk", Answer::Other),
            ("druhohory", Answer::Other),
            ("odškrtni leden", Answer::Other),
        ] {
            assert_eq!(answer(text, &three), wanted, "{text}");
        }
    }
}
