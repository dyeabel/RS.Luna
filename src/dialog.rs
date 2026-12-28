//! Dialogy, kterými se aplikace při zavírání ptají, a odpovědi uživatele na ně.
//!
//! Luna otázku řekne nahlas a stiskne tlačítko podle odpovědi. Co si aplikace opravdu
//! přeje, pozná z popisků tlačítek, česky i anglicky. Okna obsluhuje [`crate::closing`].

use serde::{Deserialize, Serialize};

use crate::{
    matcher::normalize,
    reply::{self, Lang, Text},
    say,
    screen::{Element, Kind},
};

/// Na co se aplikace ptá.
#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    /// Uložit změny?
    Save,
    /// Jak se má nový soubor jmenovat?
    Name,
    /// Soubor toho jména už existuje, přepsat?
    Overwrite,
    /// Jiný dialog, jen popisky tlačítek.
    Choice(Vec<String>),
    /// Okno zůstalo otevřené a neříká proč.
    Stuck,
    /// Aplikace nereaguje.
    Hung,
    /// Běží jako správce, Windows chtějí povolení.
    Elevated,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dialog {
    pub app: String,
    pub question: Question,
    pub window: isize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Save,
    Discard,
    /// Nechat okno otevřené.
    Cancel,
    /// Ukončit natvrdo, u programu správce požádat Windows o povolení.
    Force,
    Button(String),
    Name(String),
}

// jen česky: popisky tlačítek k rozpoznání
const SAVE: &[&str] = &[
    "Save",
    "Save all",
    "Save changes",
    "Uložit",
    "Uložit vše",
    "Uložit změny",
];
// jen česky: popisky tlačítek k rozpoznání
const DISCARD: &[&str] = &[
    "Don't save",
    "Do not save",
    "Discard",
    "Discard changes",
    "Close without saving",
    "Exit without saving",
    "Neukládat",
    "Neuložit",
    "Neukládat změny",
    "Zahodit",
    "Zahodit změny",
    "Zavřít bez uložení",
];
// jen česky: popisky tlačítek k rozpoznání
const CANCEL: &[&str] = &["Cancel", "Keep editing", "Zrušit", "Storno"];
const YES: &[&str] = &["Yes", "Ano"];
const NO: &[&str] = &["No", "Ne"];
/// Tlačítka v záhlaví okna, která k otázce nepatří.
// jen česky: popisky tlačítek k rozpoznání
const FRAME: &[&str] = &[
    "Minimize",
    "Maximize",
    "Restore",
    "Help",
    "Close",
    "Minimalizovat",
    "Maximalizovat",
    "Obnovit",
    "Nápověda",
    "Zavřít",
];
/// Anglické popisky, jak je Luna řekne česky.
// jen česky: popisky tlačítek k rozpoznání
const CZECH: &[(&str, &str)] = &[
    ("Yes", "Ano"),
    ("No", "Ne"),
    ("OK", "OK"),
    ("Cancel", "Zrušit"),
    ("Close", "Zavřít"),
    ("Retry", "Zkusit znovu"),
    ("Try again", "Zkusit znovu"),
    ("Ignore", "Ignorovat"),
    ("Abort", "Přerušit"),
    ("Continue", "Pokračovat"),
    ("Save", "Uložit"),
    ("Don't save", "Neukládat"),
    ("Leave", "Odejít"),
    ("Stay", "Zůstat"),
    ("Exit", "Ukončit"),
    ("Quit", "Ukončit"),
];

fn is(name: &str, labels: &[&str]) -> bool {
    let name = normalize(name).concat();
    labels.iter().any(|l| normalize(l).concat() == name)
}

/// Popisek česky.
pub fn spoken(label: &str) -> &str {
    let known = CZECH.iter().find(|(english, _)| is(label, &[english]));
    known.map_or(label, |(_, czech)| czech)
}

/// Pozná v okně otázku. `modal`: okno je samostatný dialog, takže jeho tlačítka jsou odpovědi.
pub fn read(elements: &[Element], modal: bool) -> Option<Question> {
    let has = |labels| button(elements, labels).is_some();
    let texts: Vec<Vec<String>> = elements
        .iter()
        .filter(|e| e.kind == Kind::Text)
        .map(|e| normalize(&e.name))
        .collect();
    let mentions = |parts: &[&str]| {
        texts.iter().any(|t| {
            let text = t.concat();
            parts.iter().any(|p| text.contains(&normalize(p).concat()))
        })
    };
    if file_name(elements).is_some() && has(SAVE) {
        return Some(Question::Name);
    }
    if has(SAVE) && has(DISCARD) {
        return Some(Question::Save);
    }
    if !modal {
        return None;
    }
    if has(YES) && has(NO) {
        // jen česky: hlášky cizích oken k rozpoznání
        if mentions(&["already exists", "již existuje", "už existuje"]) {
            return Some(Question::Overwrite);
        }
        let saving = texts
            .iter()
            .flatten()
            .any(|w| ["save", "ulozit"].contains(&w.as_str()));
        // „Opravdu skončit bez uložení?“ má „Ano“ naopak.
        // jen česky: hlášky cizích oken k rozpoznání
        let reversed = mentions(&[
            "without saving",
            "will be lost",
            "not be saved",
            "discard",
            "anyway",
            "bez uložení",
            "ztrac",
            "ztrat",
            "přijde",
            "zahod",
            "přesto",
        ]);
        if saving && !reversed {
            return Some(Question::Save);
        }
    }
    let shown = |e: &&Element| e.kind == Kind::Button && e.enabled && !e.name.is_empty();
    let all: Vec<String> = elements
        .iter()
        .filter(shown)
        .map(|e| e.name.clone())
        .collect();
    let mut names: Vec<String> = all.iter().filter(|n| !is(n, FRAME)).cloned().collect();
    if names.is_empty() {
        names.extend(all.into_iter().find(|n| is(n, &["Close", "Zavřít"]))); // jen česky: popisky
    }
    names.dedup();
    (1..=6)
        .contains(&names.len())
        .then_some(Question::Choice(names))
}

/// Tlačítko s některým z popisků. Hledá se od konce, dialog v okně leží nad jeho lištou.
fn button(elements: &[Element], labels: &[&str]) -> Option<usize> {
    elements
        .iter()
        .rposition(|e| e.kind == Kind::Button && e.enabled && is(&e.name, labels))
}

/// Pole na jméno v okně „Uložit jako“.
pub fn file_name(elements: &[Element]) -> Option<usize> {
    elements
        .iter()
        .position(|e| e.kind == Kind::Field && is(&e.name, &["File name", "Název souboru"])) // jen česky: popisky
}

/// Které tlačítko odpovědi odpovídá.
pub fn press(elements: &[Element], question: &Question, reply: &Reply) -> Option<usize> {
    let pick = |lists: &[&[&str]]| lists.iter().find_map(|l| button(elements, l));
    match (question, reply) {
        // „Uložit“ může být i na liště okna, k otázce patří to nejblíž u „Neukládat“.
        (Question::Save, Reply::Save) if button(elements, DISCARD).is_some() => {
            let near = button(elements, DISCARD)?;
            (0..elements.len())
                .filter(|i| {
                    let e = &elements[*i];
                    e.kind == Kind::Button && e.enabled && is(&e.name, SAVE)
                })
                .min_by_key(|i| i.abs_diff(near))
        }
        (Question::Save, Reply::Save) => pick(&[YES]),
        (Question::Save, Reply::Discard) => pick(&[DISCARD, NO]),
        (Question::Name, Reply::Name(_)) => pick(&[SAVE]),
        (_, Reply::Cancel) => pick(&[CANCEL]),
        (Question::Overwrite, Reply::Button(name)) if is(name, YES) => pick(&[YES]),
        (Question::Overwrite, Reply::Button(_)) => pick(&[NO]),
        (Question::Choice(_), Reply::Button(name)) => button(elements, &[name.as_str()]),
        _ => None,
    }
}

impl Dialog {
    pub fn sentence(&self) -> String {
        let app = &self.app;
        match &self.question {
            Question::Save => say!(
                "{app} má neuložené změny. Mám je uložit, zahodit, nebo nechat okno otevřené?",
                "{app} has unsaved work. Should I save it, discard it, or keep it open?"
            ),
            Question::Name => say!(
                "Jak se má nový soubor jmenovat?",
                "What should the new file be called?"
            ),
            Question::Overwrite => say!(
                "Soubor s tímhle jménem už existuje. Mám ho přepsat, ano, nebo ne?",
                "A file with this name already exists. Should I overwrite it, or not?"
            ),
            Question::Choice(names) => {
                // Anglicky zůstanou popisky tlačítek, jak jsou v okně.
                let names: Vec<&str> = match reply::current() {
                    Lang::Cs => names.iter().map(|n| spoken(n)).collect(),
                    Lang::En => names.iter().map(String::as_str).collect(),
                };
                say!(
                    "{app} se na něco ptá, podívejte se na obrazovku. Mám stisknout: {}?",
                    "{app} is asking something, look at the screen. Should I press: {}?",
                    names.join(Text(", nebo ", ", or ").now())
                )
            }
            Question::Stuck => say!(
                "{app} zůstal otevřený a neříká proč. Mám ho ukončit natvrdo? \
                 Neuložené změny se ztratí. Ano, nebo ne?",
                "{app} stayed open and does not say why. Should I force it to close? \
                 Unsaved changes will be lost."
            ),
            Question::Hung => say!(
                "{app} nereaguje. Mám ho ukončit natvrdo? Neuložené změny se ztratí. \
                 Ano, nebo ne?",
                "{app} is not responding. Should I force it to close? Unsaved changes will be lost."
            ),
            Question::Elevated => say!(
                "{app} běží jako správce. Mám požádat Windows o povolení ho zavřít? \
                 Potvrdíte ho na obrazovce. Ano, nebo ne?",
                "{app} runs as administrator. Should I ask Windows for permission to close it? \
                 You will approve it on the screen."
            ),
        }
    }

    /// Je věta odpovědí na otázku? `fresh`: zazněla hned po ní, takže platí i holé „ano“.
    pub fn reply(&self, text: &str, fresh: bool) -> Option<Reply> {
        let mut words: Vec<String> = normalize(text)
            .into_iter()
            .filter(|w| !["luno", "luna", "prosim", "please", "tak", "dobre"].contains(&w.as_str()))
            .collect();
        let said_words = words.clone();
        if let Some(czech) = czech_reply(&words.join(" ")) {
            words = czech.split(' ').map(String::from).collect();
        }
        let plain = words.join(" ");
        let yes = fresh && YES_WORDS.contains(&plain.as_str());
        let no = fresh && NO_WORDS.contains(&plain.as_str());
        if no && !matches!(self.question, Question::Overwrite | Question::Choice(_)) {
            return Some(Reply::Cancel);
        }
        if only(&words, KEEP, KEEP_MORE) {
            return Some(Reply::Cancel);
        }
        match &self.question {
            Question::Save => {
                let both = [SAVE_WORDS, DISCARD_WORDS]
                    .iter()
                    .all(|l| words.iter().any(|w| l.contains(&w.as_str())));
                let refused = ["bez ulozeni", "nechci ulozit", "nechci to ulozit"];
                if both {
                    None
                } else if only(&words, DISCARD_WORDS, CHANGE_MORE)
                    || refused.contains(&plain.as_str())
                {
                    Some(Reply::Discard)
                } else if yes || only(&words, SAVE_WORDS, CHANGE_MORE) {
                    Some(Reply::Save)
                } else {
                    None
                }
            }
            Question::Stuck | Question::Hung => {
                (yes || only(&words, FORCE_WORDS, FORCE_MORE)).then_some(Reply::Force)
            }
            Question::Elevated => yes.then_some(Reply::Force),
            Question::Overwrite => {
                if yes || only(&words, &["prepis", "prepsat"], &["ho", "to", "ano", "jo"]) {
                    Some(Reply::Button("Yes".into()))
                } else if no || only(&words, &["neprepisuj", "neprepisovat"], &["ho", "to", "ne"]) {
                    Some(Reply::Button("No".into()))
                } else {
                    None
                }
            }
            Question::Choice(names) => {
                // Tlačítko se jmenuje, jak zaznělo, i když je anglické.
                let said = said_words
                    .iter()
                    .filter(|w| {
                        !["stiskni", "klikni", "na", "dej", "zmackni"].contains(&w.as_str())
                    })
                    .map(String::as_str)
                    .collect::<String>();
                let same = |n: &&String| {
                    let (label, czech) = (normalize(n).concat(), normalize(spoken(n)).concat());
                    let single = names.len() == 1 && yes;
                    said == label
                        || said == czech
                        || (fresh && no && czech == "ne")
                        || (yes && czech == "ano")
                        || single
                };
                names.iter().find(same).cloned().map(Reply::Button)
            }
            // Odmítnutí se do políčka se jménem nenapíše.
            Question::Name if fresh && REFUSES_NAME.contains(&plain.as_str()) => {
                Some(Reply::Cancel)
            }
            Question::Name if fresh => file_name_from(text).map(Reply::Name),
            Question::Name => None,
        }
    }
}

/// Celá anglická odpověď a co znamená česky.
fn czech_reply(plain: &str) -> Option<&'static str> {
    Some(match plain {
        // „yes“ a „overwrite“ po `normalize`
        "ies" | "sure" | "go ahead" => "ano",
        "i agree" | "i confirm" => "souhlasim",
        "no" | "no thanks" | "nope" | "never mind" => "ne",
        "save" | "save it" => "uloz",
        "don t save" | "dont save" | "don t save it" | "dont save it" | "discard"
        | "discard it" => "neukladej",
        "overvrite" | "overvrite it" => "prepis",
        "don t overvrite" | "dont overvrite" | "don t overvrite it" | "dont overvrite it" => {
            "neprepisuj"
        }
        "keep it open" | "keep open" | "leave it open" | "cancel" => "nech",
        "force quit" | "force quit it" | "force close" => "ukonci",
        _ => return None,
    })
}

/// Čím se na otázku na jméno souboru neodpoví jménem. „neukladej“ je i „don't save it“.
const REFUSES_NAME: &[&str] = &[
    "cancel that",
    "cancel it",
    "forget it",
    "stop",
    "neukladej",
    "neukladej to",
];

const YES_WORDS: &[&str] = &[
    "ano",
    "jo",
    "jasne",
    "ano ano",
    "jo jo",
    "urcite",
    "muzes",
    "souhlasim",
    "ano souhlasim",
];
const NO_WORDS: &[&str] = &["ne", "ne ne", "ne diki", "radsi ne"];
const KEEP: &[&str] = &[
    "nech",
    "nechat",
    "nechej",
    "nezavirej",
    "nezavirat",
    "storno",
    "zrus",
];
const KEEP_MORE: &[&str] = &[
    "to", "ho", "okno", "otevrene", "otevreni", "bit", "bezet", "ne", "radsi", "ji", "je", "a",
    "nic", "tam",
];
const SAVE_WORDS: &[&str] = &["uloz", "ulozit", "ukladej", "ulozte"];
const DISCARD_WORDS: &[&str] = &[
    "neukladej",
    "neukladat",
    "neuloz",
    "neulozit",
    "zahod",
    "zahodit",
    "smaz",
    "smazat",
    "vimaz",
];
const CHANGE_MORE: &[&str] = &[
    "to", "je", "ho", "ji", "zmeni", "vse", "vsechno", "vsechni", "nic", "ano", "jo", "ne", "a",
    "zavri", "klidne",
];
const FORCE_WORDS: &[&str] = &["ukonci", "ukoncit", "zabij", "natvrdo", "nasilim"];
const FORCE_MORE: &[&str] = &["ho", "ji", "to", "ano", "jo", "klidne"];

/// Obsahuje věta některé z `key` a kromě nich jen vatu?
fn only(words: &[String], key: &[&str], more: &[&str]) -> bool {
    let is_key = |w: &String| key.contains(&w.as_str());
    words.iter().any(is_key)
        && words
            .iter()
            .all(|w| is_key(w) || more.contains(&w.as_str()))
}

/// Jméno souboru z odpovědi „jmenuj ho nákupní seznam“, bez znaků, které Windows nedovolí.
fn file_name_from(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let skipped = words
        .iter()
        .take_while(|w| {
            let w = normalize(w).concat();
            [
                "luno", "uloz", "jmenuj", "pojmenuj", "nazvi", "treba", "bude", "at", "se",
                "jmenuje", "ho", "to", "jako", "prosim", "jmenovat", "please",
            ]
            .contains(&w.as_str())
        })
        .count();
    // Anglický úvod se bere jen celý, „Save“ může být i jméno.
    // Počítá se v napsaných slovech: „call.it“ je jedno slovo, ale dvě po `normalize`.
    let lead = (1..=(words.len() - skipped).min(4))
        .rev()
        .find(|&n| {
            let said = normalize(&words[skipped..skipped + n].join(" ")).join(" ");
            ["save it as", "save as", "call it", "name it", "save it"].contains(&said.as_str())
        })
        .unwrap_or(0);
    let name: String = words[skipped + lead..]
        .join(" ")
        .chars()
        .filter(|c| !c.is_control() && !r#"\/:*?"<>|„“"#.contains(*c))
        .collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let question = text.trim_end().ends_with('?');
    (!name.is_empty() && !question && name.chars().count() <= 80 && words.len() <= 10)
        .then(|| name.to_string())
}

/// Oddělí od jména aplikace, co s neuloženou prací: „word a uloz to“, „hru natvrdo“.
///
/// Bere slova bez diakritiky, viz [`normalize`].
pub fn split_reply(name: &str) -> (String, Option<Reply>) {
    let words: Vec<&str> = name.split_whitespace().collect();
    let force = |w: &str| ["natvrdo", "nasilim", "silou"].contains(&w);
    if words.iter().any(|w| force(w)) {
        let rest: Vec<&str> = words.into_iter().filter(|w| !force(w)).collect();
        return (rest.join(" "), Some(Reply::Force));
    }
    for (i, word) in words.iter().enumerate().skip(1) {
        let rest: Vec<String> = words[i + 1..].iter().map(ToString::to_string).collect();
        let reply = match *word {
            "bez" if rest.len() == 1 && rest[0].starts_with("ulozen") => Some(Reply::Discard),
            "s" if rest.len() == 1 && rest[0].starts_with("ulozen") => Some(Reply::Save),
            "a" if only(&rest, DISCARD_WORDS, CHANGE_MORE) => Some(Reply::Discard),
            "a" if only(&rest, SAVE_WORDS, CHANGE_MORE) => Some(Reply::Save),
            _ => None,
        };
        if reply.is_some() {
            return (words[..i].join(" "), reply);
        }
    }
    (name.into(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elements(texts: &[&str], buttons: &[&str]) -> Vec<Element> {
        let make = |kind| {
            move |name: &&str| Element {
                kind,
                name: (*name).into(),
                visible: true,
                enabled: true,
                ..Element::default()
            }
        };
        let texts = texts.iter().map(make(Kind::Text));
        texts
            .chain(buttons.iter().map(make(Kind::Button)))
            .collect()
    }

    #[test]
    fn dialogs_are_recognised() {
        let read = |t: &[&str], b: &[&str], modal| read(&elements(t, b), modal);
        // Dialog uvnitř okna, kde je „Save“ i na liště.
        let notepad = elements(&[], &["Save", "Bold", "Save", "Don't save", "Cancel"]);
        assert_eq!(super::read(&notepad, false), Some(Question::Save));
        let press = |r| press(&notepad, &Question::Save, &r);
        assert_eq!(press(Reply::Save), Some(2));
        assert_eq!(press(Reply::Discard), Some(3));
        assert_eq!(press(Reply::Cancel), Some(4));
        let word = ["Uložit", "Neukládat", "Zrušit"];
        assert_eq!(read(&[], &word, true), Some(Question::Save));
        let ask = ["Yes", "No", "Cancel"];
        let save = "Do you want to save changes?";
        assert_eq!(read(&[save], &ask, true), Some(Question::Save));
        // „Ano“ tady znamená zahodit, takže se nesmí vydávat za uložení.
        for text in [
            "Exit without saving?",
            "Changes you did not save will be lost. Quit?",
            "Opravdu skončit bez uložení?",
        ] {
            let found = read(&[text], &ask, true);
            assert!(matches!(found, Some(Question::Choice(_))), "{text}");
        }
        let exists = "Dopis.txt already exists. Do you want to replace it?";
        assert_eq!(
            read(&[exists], &["Yes", "No"], true),
            Some(Question::Overwrite)
        );
        assert_eq!(read(&[], &["Save", "Open", "Close"], false), None);
        let only = read(&["Hotovo"], &["OK", "Close"], true);
        assert_eq!(only, Some(Question::Choice(vec!["OK".into()])));
    }

    fn dialog(question: Question) -> Dialog {
        Dialog {
            app: "Word".into(),
            question,
            window: 0,
        }
    }

    #[test]
    fn replies_are_understood() {
        let save = dialog(Question::Save);
        for (text, reply) in [
            ("Ulož to.", Some(Reply::Save)),
            ("Ano, ulož změny.", Some(Reply::Save)),
            ("Ano.", Some(Reply::Save)),
            ("Neukládej.", Some(Reply::Discard)),
            ("Ne, neukládej to.", Some(Reply::Discard)),
            ("Smaž to.", Some(Reply::Discard)),
            ("Zahoď změny, prosím.", Some(Reply::Discard)),
            // Holé „ne“ nesmí nic zahodit.
            ("Ne.", Some(Reply::Cancel)),
            ("Nech to otevřené.", Some(Reply::Cancel)),
            ("Zruš to.", Some(Reply::Cancel)),
            ("Nechci to uložit.", Some(Reply::Discard)),
            ("Neukládej, vlastně ulož.", None),
            ("Smaž úkol nákup.", None),
            ("Ulož si, že mám rád čaj.", None),
            ("Kolik je hodin?", None),
        ] {
            assert_eq!(save.reply(text, true), reply, "{text}");
        }
        assert_eq!(save.reply("Ano.", false), None);
        assert_eq!(save.reply("Neukládej to.", false), Some(Reply::Discard));

        let name = dialog(Question::Name);
        let named = |t| name.reply(t, true);
        let list = Some(Reply::Name("Nákupní seznam".into()));
        assert_eq!(named("Nákupní seznam."), list);
        assert_eq!(named("Ulož to jako Nákupní seznam."), list);
        assert_eq!(named(r"..\a/b:c"), Some(Reply::Name("abc".into())));
        assert_eq!(named("Kolik je hodin?"), None);
        assert_eq!(named("Ne."), Some(Reply::Cancel));

        let stuck = dialog(Question::Stuck);
        assert_eq!(stuck.reply("Ano.", true), Some(Reply::Force));
        assert_eq!(stuck.reply("Ukonči ho natvrdo.", false), Some(Reply::Force));
        assert_eq!(stuck.reply("Ukonči Spotify.", true), None);

        let choice = dialog(Question::Choice(vec![
            "Yes".into(),
            "No".into(),
            "Retry".into(),
        ]));
        let button = |n: &str| Some(Reply::Button(n.into()));
        assert_eq!(choice.reply("Ano.", true), button("Yes"));
        assert_eq!(choice.reply("Ne.", true), button("No"));
        assert_eq!(choice.reply("Zkusit znovu.", true), button("Retry"));
        assert_eq!(choice.reply("Zesil.", true), None);
    }

    #[test]
    fn save_question_offers_only_answers_it_understands() {
        let save = dialog(Question::Save);
        for (lang, start) in [(Lang::Cs, "Mám je "), (Lang::En, "Should I ")] {
            let asked = reply::within(lang, || save.sentence());
            let (_, offered) = asked.split_once(start).unwrap();
            let replies: Vec<_> = offered
                .trim_end_matches('?')
                .split(", ")
                .map(|o| o.trim_start_matches("nebo ").trim_start_matches("or "))
                .map(|o| save.reply(o, false))
                .collect();
            let all = [Reply::Save, Reply::Discard, Reply::Cancel].map(Some);
            assert_eq!(replies, all, "{asked}");
        }
    }

    #[test]
    fn dialogs_answer_in_english() {
        let save = dialog(Question::Save);
        for (text, reply) in [
            ("Save it.", Some(Reply::Save)),
            ("Don't save.", Some(Reply::Discard)),
            ("Discard it.", Some(Reply::Discard)),
            ("Yes.", Some(Reply::Save)),
            ("No.", Some(Reply::Cancel)),
            ("Cancel.", Some(Reply::Cancel)),
            ("Keep it open.", Some(Reply::Cancel)),
            ("Save my reminders.", None),
        ] {
            assert_eq!(save.reply(text, true), reply, "{text}");
        }
        let overwrite = dialog(Question::Overwrite);
        let button = |n: &str| Some(Reply::Button(n.into()));
        assert_eq!(overwrite.reply("Overwrite it.", true), button("Yes"));
        assert_eq!(overwrite.reply("Don't overwrite.", true), button("No"));
        assert_eq!(overwrite.reply("Yes, please.", true), button("Yes"));
        let stuck = dialog(Question::Stuck);
        assert_eq!(stuck.reply("Force quit.", false), Some(Reply::Force));
        assert_eq!(stuck.reply("Yes.", true), Some(Reply::Force));
        let choice = dialog(Question::Choice(vec![
            "Yes".into(),
            "No".into(),
            "Save".into(),
        ]));
        assert_eq!(choice.reply("Yes.", true), button("Yes"));
        assert_eq!(choice.reply("No.", true), button("No"));
        assert_eq!(choice.reply("Save.", true), button("Save"));
        let name = dialog(Question::Name);
        for (text, said) in [
            ("Save it as Shopping list.", Some("Shopping list")),
            ("Save as Shopping list.", Some("Shopping list")),
            ("Please call it Shopping list.", Some("Shopping list")),
            ("Name it Shopping list.", Some("Shopping list")),
            ("Save it.", None),
            ("call.it", None),
            ("name-it", None),
            ("call.it shopping list", Some("shopping list")),
        ] {
            let wanted = said.map(|s| Reply::Name(s.into()));
            assert_eq!(name.reply(text, true), wanted, "{text}");
        }
        for text in [
            "Cancel that.",
            "Cancel it.",
            "Forget it.",
            "Stop.",
            "Don't save it.",
            "Discard it.",
            "Neukládej to.",
        ] {
            assert_eq!(name.reply(text, true), Some(Reply::Cancel), "{text}");
        }
    }

    #[test]
    fn wish_is_split_from_the_name() {
        for (said, name, reply) in [
            ("vord a uloz to", "vord", Some(Reply::Save)),
            ("vord a zmeni neukladej", "vord", Some(Reply::Discard)),
            ("vord bez ulozeni", "vord", Some(Reply::Discard)),
            ("vord natvrdo", "vord", Some(Reply::Force)),
            ("natvrdo vord", "vord", Some(Reply::Force)),
            ("vord a ekcel", "vord a ekcel", None),
            ("vord", "vord", None),
        ] {
            assert_eq!(split_reply(said), (name.into(), reply), "{said}");
        }
    }
}
