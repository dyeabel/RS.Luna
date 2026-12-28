//! „Myslel jste Faktura leden, nebo Faktura únor?“ a odpověď na to.

use super::*;
use crate::{
    reminders,
    similar::Kind as Sort,
    tasks::{Hit, pick},
    tools::{Candidate, Choice},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Answer {
    Pick(usize),
    /// Všechno, co v otázce zaznělo.
    All,
    No,
    /// Odpověď to je, ale neříká, které jméno.
    Again,
    /// Jiná věta.
    Other,
}

const POLITE: [&str; 14] = [
    "luno", "luna", "prosim", "ten", "ta", "to", "toho", "tu", "tim", "ano", "myslim", "myslel",
    "jsem", "spis",
];

/// Odmítá věta celý výběr? `rest` je bez [`POLITE`].
fn refuses(text: &str, rest: &[&str]) -> bool {
    let no = [
        "ne", "nic", "nechci", "zadni", "zadne", "zadnou", "zadna", "ani", "1", "jedno", "jeden",
        "jednu", "nech", "bit", "dekuji",
    ];
    let refuses = rest.iter().any(|w| {
        ["ne", "nic", "nechci", "nech"].contains(w) || w.starts_with("zadn") || *w == "ani"
    });
    guard::is_refusal(text)
        || crate::consent::is_english_refusal(text)
        || refuses && rest.iter().all(|w| no.contains(w))
}

/// Pro zkoušku návodu: rozumí otázka „kterou připomínku?“ téhle odpovědi?
#[cfg(test)]
pub(crate) fn is_reply(text: &str) -> bool {
    let name = |label: &str| Candidate {
        label: label.into(),
        value: label.into(),
        place: String::new(),
    };
    let names = [name("zubař"), name("léky")];
    !matches!(answer_reminder(text, &names, &[]), Answer::Other)
}

/// Co věta odpovídá na výběr z těchto jmen.
pub(super) fn answer(text: &str, names: &[Candidate]) -> Answer {
    let czech = crate::english::choice(text);
    let text = czech.as_deref().unwrap_or(text);
    let words = normalize(text);
    let rest: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !POLITE.contains(w))
        .collect();
    if refuses(text, &rest) {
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
        ["1"] | ["cislo", "1"] => Some(0),
        ["2"] | ["cislo", "2"] => Some(1),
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

/// Odpověď bez zdvořilostí a „zruš“, slova zůstanou, jak zazněla. Druhá hodnota: řekl
/// uživatel i „připomínku“, takže to může být celý nový povel?
fn reminder_words(text: &str) -> (Vec<&str>, bool) {
    let plain = |raw: &str| normalize(raw).concat();
    let mut words: Vec<&str> = text.split_whitespace().collect();
    words.retain(|raw| !["", "mi", "tuhle", "tuto"].contains(&plain(raw).as_str()));
    words.retain(|raw| !POLITE.contains(&plain(raw).as_str()));
    // Anglické „cancel“ jen před dalšími slovy: samotné zůstává odmítnutím.
    let many = words.len() > 1;
    let verb = words.first().map(|w| plain(w)).is_some_and(|w| {
        reminders::CANCEL.contains(&w.as_str())
            || many && ["cancel", "delete", "remove"].contains(&w.as_str())
    });
    words.drain(..usize::from(verb));
    let named = words.first().is_some_and(|w| plain(w) == "pripominku");
    words.drain(..usize::from(named));
    (words, named)
}

/// Co věta odpovídá na výběr z připomínek. `names` jsou ty, které zazněly, a `fits` pořadí
/// těch, na které sedí čas nebo slova odpovědi.
pub(super) fn answer_reminder(text: &str, names: &[Candidate], fits: &[usize]) -> Answer {
    let czech = crate::english::choice(text);
    let text = czech.as_deref().unwrap_or(text);
    let (words, named) = reminder_words(text);
    let query = words.join(" ");
    let plain = normalize(&query);
    let rest: Vec<&str> = plain.iter().map(String::as_str).collect();
    if refuses(text, &rest) {
        return Answer::No;
    }
    // „Zruš“ je tu souhlas, za zápor ho má jen `is_negated`.
    if is_negated(&query) || guard::is_question(text) {
        return Answer::Other;
    }
    if is_consent(text) {
        return Answer::Again;
    }
    let order = match rest[..] {
        ["vsechni" | "vsechno"] => return Answer::All,
        ["obe" | "oba"] => {
            return match names.len() {
                2 => Answer::All,
                _ => Answer::Again,
            };
        }
        [w] | [w, "moznost"] | ["cislo", w] => match w.parse::<usize>() {
            Ok(n @ 1..=5) => Some(n - 1),
            _ => reminders::position(w, names.len()),
        },
        _ => None,
    };
    match (order, fits) {
        (Some(at), _) if at < names.len() => Answer::Pick(at),
        (Some(_), _) => Answer::Again,
        (None, [only]) => Answer::Pick(*only),
        (None, []) if named || !reminders::is_time(&query, Now::local()) => Answer::Other,
        (None, _) => Answer::Again,
    }
}

/// Co věta odpovídá na čekající výběr.
fn answer_to(text: &str, choice: &Choice, tools: &Tools) -> Answer {
    match answer_as_said(text, choice, tools) {
        // „The Gmail one“, „at nine“
        Answer::Other => crate::english::short_answer(text)
            .map_or(Answer::Other, |short| answer_as_said(&short, choice, tools)),
        found => found,
    }
}

fn answer_as_said(text: &str, choice: &Choice, tools: &Tools) -> Answer {
    if !choice.is_of_reminders() {
        return answer(text, &choice.names);
    }
    let czech = crate::english::choice(text);
    let text = czech.as_deref().unwrap_or(text);
    let ids: Vec<String> = choice.names.iter().map(|n| n.value.clone()).collect();
    let query = reminder_words(text).0.join(" ");
    let fits = tools.reminders.narrow(&query, &ids, Now::local());
    answer_reminder(text, choice.offered(), &fits)
}

impl Assistant {
    /// Zeptá se, které jméno uživatel myslel. Zatím se nic neprovede.
    pub(super) fn ask_which(&mut self, choice: Box<Choice>) {
        let question = choice.question();
        let asked = self.asked.clone();
        match choice.kind {
            // Popisky z okna do záznamu nepatří.
            Sort::Tab | Sort::Element => {
                let note = "(zeptala jsem se, co v okně myslíte)"; // jen česky: poznámka do záznamu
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
        let answer = answer_to(text, &choice, &self.tools);
        (answer != Answer::Other).then_some((answer, choice, asked))
    }

    /// `asked`: původní věta. Patří jí i pozdější oprava, ne slovu „druhé“.
    pub(super) fn choose(&mut self, answer: Answer, choice: Box<Choice>, asked: String) {
        self.hud.source(LOCALLY.now());
        self.asked = asked;
        match answer {
            Answer::Pick(at) => {
                let before = choice.guesses.len();
                let (actions, guesses) = choice.pick(at);
                // Dřívější odhady téže věty uživatel nepotvrdil.
                if let Some((_, guess)) = guesses[before..].last() {
                    self.tools.learn_name(guess);
                }
                self.act_on(actions, guesses);
            }
            Answer::All => {
                let (actions, guesses) = choice.pick_all();
                self.act_on(actions, guesses);
            }
            Answer::Again => self.ask_which(choice),
            Answer::No | Answer::Other => {
                self.finish(&say!("Dobře, nechám to být.", "Okay, I will leave it."));
            }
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

    #[test]
    fn choice_is_made_in_english() {
        let name = |label: &str| Candidate {
            label: label.into(),
            value: label.into(),
            place: String::new(),
        };
        let one = [name("Faktura leden")];
        let two = [name("Faktura leden"), name("Faktura únor")];
        for (text, wanted) in [
            ("The second one.", Answer::Pick(1)),
            ("Number two.", Answer::Pick(1)),
            ("Number one.", Answer::Pick(0)),
            ("Neither.", Answer::No),
            ("No.", Answer::No),
            ("Cancel.", Answer::No),
        ] {
            assert_eq!(answer(text, &two), wanted, "{text}");
        }
        assert_eq!(answer("Yes.", &one), Answer::Pick(0));
        for (text, wanted) in [
            ("All of them.", Answer::All),
            ("Both.", Answer::All),
            ("The last one.", Answer::Pick(1)),
            ("The second one.", Answer::Pick(1)),
            ("Number two.", Answer::Pick(1)),
            ("Number one.", Answer::Pick(0)),
            ("Neither.", Answer::No),
            ("Nope.", Answer::No),
        ] {
            assert_eq!(answer_reminder(text, &two, &[0, 1]), wanted, "{text}");
        }
    }

    #[test]
    fn reminder_is_answered_by_order_time_or_all() {
        let names = |count: usize| -> Vec<Candidate> {
            let name = |i| Candidate {
                label: format!("zítra v {i}:00 zubař"),
                value: format!("2026-12-24 1{i}:00:00 zubař"),
                place: String::new(),
            };
            (0..count).map(name).collect()
        };
        let four = names(4);
        for (text, wanted) in [
            ("první", Answer::Pick(0)),
            ("tu druhou", Answer::Pick(1)),
            ("třetí", Answer::Pick(2)),
            ("zruš tu čtvrtou", Answer::Pick(3)),
            ("poslední", Answer::Pick(3)),
            ("pátou", Answer::Again),
            ("všechny", Answer::All),
            ("všechno", Answer::All),
            ("zruš všechny", Answer::All),
            ("obě", Answer::Again),
            ("v jedenáct", Answer::Again),
            ("zítra", Answer::Again),
            ("ano", Answer::Again),
            ("ne", Answer::No),
            ("žádnou", Answer::No),
            ("ne, tu druhou", Answer::Other),
            ("zruš všechny připomínky", Answer::Other),
            ("všechny kromě první", Answer::Other),
            ("zruš připomínku na jedenáct", Answer::Other),
            ("kolik je hodin", Answer::Other),
        ] {
            assert_eq!(answer_reminder(text, &four, &[]), wanted, "{text}");
        }
        assert_eq!(answer_reminder("obě", &names(2), &[]), Answer::All);
        assert_eq!(answer_reminder("zubaře", &four, &[2]), Answer::Pick(2));
        assert_eq!(answer_reminder("zubaře", &four, &[1, 2]), Answer::Again);
        assert_eq!(
            answer_reminder("kolik je hodin", &four, &[2]),
            Answer::Other
        );
    }

    #[test]
    fn short_english_answers_pick_too() {
        let (tools, _) = crate::tools::tests::fake_tools("vyber-anglicky");
        let now = Now::local();
        for (hours, text) in [(1, "dentist"), (3, "milk")] {
            let at = (now.stamp().div_euclid(86_400) + 1) * 86_400 + (8 + hours) * 3600;
            tools
                .reminders
                .add(at, text, crate::when::Repeat::Jednou, false, now)
                .unwrap();
        }
        let choice = |kind, labels: [&str; 2], values: [String; 2]| Choice {
            actions: vec![Action::CancelReminder(String::new())],
            guesses: Vec::new(),
            at: 0,
            slot: 0,
            kind,
            heard: String::new(),
            names: labels
                .into_iter()
                .zip(values)
                .map(|(label, value)| Candidate {
                    label: label.into(),
                    value,
                    place: String::new(),
                })
                .collect(),
        };
        let ids: Vec<String> = tools.reminders.all().iter().map(|r| r.id()).collect();
        let reminders = choice(
            Sort::Reminder,
            ["dentist", "milk"],
            [ids[0].clone(), ids[1].clone()],
        );
        assert!(reminders.is_of_reminders());
        for (text, wanted) in [
            ("Cancel the second one.", Answer::Pick(1)),
            ("Delete all of them.", Answer::All),
            ("Cancel both.", Answer::All),
            ("Yes, the first one.", Answer::Pick(0)),
            ("The dentist one.", Answer::Pick(0)),
            ("The one about milk.", Answer::Pick(1)),
            ("At nine.", Answer::Pick(0)),
            ("The one at eleven.", Answer::Pick(1)),
            ("Eleven o'clock.", Answer::Pick(1)),
            ("Cancel the dentist one.", Answer::Pick(0)),
            ("Cancel the one at nine.", Answer::Pick(0)),
            ("Cancel.", Answer::No),
        ] {
            assert_eq!(answer_to(text, &reminders, &tools), wanted, "{text}");
        }
        let names = ["Gmail", "Calendar"];
        let tabs = choice(Sort::Tab, names, names.map(String::from));
        for (text, wanted) in [
            ("The Gmail one.", Answer::Pick(0)),
            ("The second tab.", Answer::Pick(1)),
            ("Yes, the calendar.", Answer::Pick(1)),
            ("Not the Gmail one.", Answer::Other),
            ("Is it the Gmail one?", Answer::Other),
        ] {
            assert_eq!(answer_to(text, &tabs, &tools), wanted, "{text}");
        }
    }

    /// Výběr z jediného jména podle zvuku nabízí text, ne připomínku.
    #[test]
    fn name_that_is_not_an_id_takes_yes() {
        let (tools, _) = crate::tools::tests::fake_tools("vyber-textu-pripominky");
        let choice = Choice {
            actions: vec![Action::CancelReminder("prochovi".into())],
            guesses: Vec::new(),
            at: 0,
            slot: 0,
            kind: Sort::Reminder,
            heard: "prochovi".into(),
            names: vec![Candidate {
                label: "Zavolat Hrochovi".into(),
                value: "Zavolat Hrochovi".into(),
                place: String::new(),
            }],
        };
        assert_eq!(choice.question(), "Myslel jste Zavolat Hrochovi?");
        assert_eq!(answer_to("ano", &choice, &tools), Answer::Pick(0));
    }
}
