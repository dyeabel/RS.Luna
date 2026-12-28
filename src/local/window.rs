//! Klávesové zkratky, pravé tlačítko, přetažení a čísla u prvků: „ulož to“, „klikni pravým
//! na Koš“, „ukaž čísla“.

use super::{CLICK_SKIP, PRESS, command_words, kept_words, tidy};
use crate::{
    guard,
    matcher::is_negated,
    tools::{Action, Chord, Pressed, Shortcut, Target},
};

/// Celé povely bez diakritiky, viz [`command_words`]. „Ulož to na plochu“ mezi ně nepatří.
const SHORTCUTS: [(Shortcut, &[&str]); 7] = [
    (
        Shortcut::Save,
        &["uloz to", "uloz soubor", "uloz dokument", "uloz zmeni"],
    ),
    (
        Shortcut::Copy,
        &["kopiruj", "kopiruj to", "zkopiruj", "zkopiruj to"],
    ),
    (Shortcut::Paste, &["vloz to", "vloz to sem"]),
    (Shortcut::Cut, &["vijmi to"]),
    (
        Shortcut::SelectAll,
        &["oznac vsechno", "oznac vse", "viber vsechno", "viber vse"],
    ),
    (
        Shortcut::Find,
        &[
            "hledej v okne",
            "hledej na strance",
            "vihledej v okne",
            "vihledej na strance",
        ],
    ),
    (Shortcut::Back, &["vrat to v okne", "vrat zmenu v okne"]),
];

pub fn find(text: &str) -> Option<Action> {
    if guard::split(text).is_some() || guard::is_risky(text) || is_negated(text) {
        return None;
    }
    let said = command_words(text).join(" ");
    match said.as_str() {
        "ukaz cisla" | "zobraz cisla" | "ocisluj to" => return Some(Action::ShowNumbers),
        "schovej cisla" => return Some(Action::HideNumbers),
        _ => {}
    }
    let named = SHORTCUTS.iter().find(|(_, all)| all.contains(&&*said));
    named
        .map(|(shortcut, _)| Action::Shortcut(*shortcut))
        .or_else(|| keys(text))
        .or_else(|| right_click(text))
        .or_else(|| drag(text))
}

/// „Stiskni control shift S“, „zmáčkni ef pět“
fn keys(text: &str) -> Option<Action> {
    // „Ctrl-S“ by jinak bylo jedno slovo.
    let words = command_words(&text.replace('-', " "));
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (["stiskni" | "stisknout" | "zmackni" | "zmacknout"], mut rest) =
        words.split_at_checked(1)?
    else {
        return None;
    };
    let mut chord = Chord {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        key: Pressed::Delete,
    };
    while let [first, more @ ..] = rest {
        match *first {
            "ctrl" | "control" | "kontrol" => chord.ctrl = true,
            "alt" => chord.alt = true,
            "shift" | "sift" => chord.shift = true,
            "vin" | "vindovs" => chord.win = true,
            "klavesu" | "klavesi" | "klavesovou" | "zkratku" => {}
            _ => break,
        }
        rest = more;
    }
    chord.key = match *rest {
        ["delete" | "del"] => Pressed::Delete,
        ["f" | "ef", number] => function_key(number)?,
        [word] => match word.strip_prefix('f').and_then(function_key) {
            Some(key) => key,
            None => match word.as_bytes() {
                [c] if c.is_ascii_alphanumeric() => Pressed::Char(c.to_ascii_uppercase().into()),
                _ => return None,
            },
        },
        _ => return None,
    };
    let is_shortcut = match chord.key {
        // Bez nich by písmeno jen napsalo.
        Pressed::Char(_) => chord.ctrl || chord.alt || chord.win,
        Pressed::F(_) => true,
        // Samotné Delete maže a Ctrl+Alt+Delete Windows programu nedovolí.
        Pressed::Delete => {
            (chord.ctrl || chord.alt || chord.shift || chord.win) && !(chord.ctrl && chord.alt)
        }
    };
    let known = SHORTCUTS.iter().find(|(s, _)| s.chord() == chord);
    is_shortcut.then_some(match known {
        Some((shortcut, _)) => Action::Shortcut(*shortcut),
        None => Action::Keys(chord),
    })
}

fn function_key(number: &str) -> Option<Pressed> {
    let number = match number {
        "deset" => 10,
        "jedenact" => 11,
        "dvanact" => 12,
        number => number.parse().ok()?,
    };
    (1..=12).contains(&number).then_some(Pressed::F(number))
}

/// Mluví věta o pravém tlačítku myši? Kroky v okně umějí jen levé.
pub fn is_right_button(text: &str) -> bool {
    let mut words = kept_words(text);
    // „Právě“ by se bez háčků a čárek pletlo s „pravé“.
    let raw: Vec<&str> = text.split_whitespace().collect();
    words.retain(|(w, at)| w != "prave" || !raw[*at].to_lowercase().contains("práv")); // jen česky: slovo k rozpoznání
    let words: Vec<String> = words.into_iter().map(|(w, _)| w).collect();
    // „Klikni pravou myší“ ano, „klikni na pravé místo“ ne.
    let button =
        |w: &str| w.starts_with("tlacit") || w.starts_with("klik") || ["mis", "misi"].contains(&w);
    // „Klikni pravou na Koš“ a „klikni na Koš pravou“ ano, „klikni na pravou šipku“ ne.
    let clicks = |w: &str| ["klik", "klep"].iter().any(|v| w.starts_with(v));
    let alone = |at: usize| {
        let before = at.checked_sub(1).map_or("", |i| &words[i]);
        let after = words.get(at + 1).map_or("", |w| w);
        ["pravou", "prave"].contains(&&*words[at])
            && (clicks(before)
                || clicks(after)
                || (["", "na", "sem", "tadi"].contains(&after)
                    && !["na", "tu", "to", "ten"].contains(&before)))
    };
    words.iter().any(|w| w == "pravim")
        || words
            .windows(2)
            .any(|w| w[0].starts_with("prav") && button(&w[1]))
        || (0..words.len()).any(alone)
}

/// „Klikni pravým“, „klikni pravým tlačítkem na Koš“, „klikni na Koš pravým“,
/// „pravým klikněte na Koš“
fn right_click(text: &str) -> Option<Action> {
    let words = kept_words(text);
    let is = |at: usize, all: &[&str]| words.get(at).is_some_and(|(w, _)| all.contains(&&**w));
    // I „klikněte“.
    let presses = |at: usize| {
        let polite = words.get(at).and_then(|(w, _)| w.strip_suffix("ete"));
        is(at, &PRESS) || polite.is_some_and(|w| PRESS.contains(&&*format!("{w}i")))
    };
    let at = words.iter().position(|(w, _)| w == "pravim")?;
    let tool = ["tlacitkem", "misi"];
    let end = words.len();
    let after = (at + 1..end).find(|i| !is(*i, &tool)).unwrap_or(end);
    let (from, to) = match at {
        0 if presses(after) => (after + 1, end),
        1 if presses(0) => (after, end),
        _ if presses(0) && after == end => (1, at),
        _ => return None,
    };
    let from = (from..to).find(|i| !is(*i, &CLICK_SKIP) && !is(*i, &["sem", "tadi"]));
    let name = from.map(|from| said(text, &words[from..to]));
    Some(Action::RightClick(name.map(Target::Named)))
}

/// „Přetáhni Obrázek na Koš“. Dělí se na posledním „na“, může být i ve jménu.
fn drag(text: &str) -> Option<Action> {
    let words = kept_words(text);
    let is = |at: usize, all: &[&str]| all.contains(&&*words[at].0);
    if words.is_empty() || !is(0, &["pretahni", "pretahnout"]) {
        return None;
    }
    let on = words.iter().rposition(|(w, _)| w == "na")?;
    let end = |from: usize, to: usize| {
        let skip = ["ten", "tu", "to", "ho", "ji"];
        let from = (from..to).find(|i| !is(*i, &skip))?;
        // Celé okno se přesouvá jinak.
        let whole = to - from == 1 && is(from, &["okno"]);
        (!whole).then(|| Target::Named(said(text, &words[from..to])))
    };
    Some(Action::Drag {
        from: end(1, on)?,
        to: end(on + 1, words.len())?,
    })
}

/// Slova v původním znění, s háčky a velkými písmeny.
fn said(text: &str, words: &[(String, usize)]) -> String {
    let raw: Vec<&str> = text.split_whitespace().collect();
    match words {
        [(_, from), .., (_, to)] => tidy(&raw[*from..=*to]),
        [(_, at)] => tidy(&raw[*at..=*at]),
        [] => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        local::{self, Local},
        tools::{PageKey, tests::fake_tools},
    };

    fn named(name: &str) -> Target {
        Target::Named(name.into())
    }

    #[test]
    fn window_commands() {
        let (tools, _) = fake_tools("zkratky-vety");
        let all = |text: &str| match local::find(text, &tools) {
            Some(Local::Do(action)) => Some(action),
            _ => None,
        };
        for (text, wanted) in [
            ("ulož to", Shortcut::Save),
            ("Luno, ulož soubor.", Shortcut::Save),
            ("kopíruj", Shortcut::Copy),
            ("zkopíruj to", Shortcut::Copy),
            ("vlož to", Shortcut::Paste),
            ("vlož to sem", Shortcut::Paste),
            ("vyjmi to", Shortcut::Cut),
            ("označ všechno", Shortcut::SelectAll),
            ("vyber všechno", Shortcut::SelectAll),
            ("hledej v okně", Shortcut::Find),
            ("hledej na stránce", Shortcut::Find),
            ("vrať to v okně", Shortcut::Back),
            ("stiskni ctrl S", Shortcut::Save),
            ("Stiskni Ctrl+S.", Shortcut::Save),
            ("Stiskni Ctrl-Z.", Shortcut::Back),
        ] {
            assert_eq!(all(text), Some(Action::Shortcut(wanted)), "{text}");
        }
        for (text, wanted) in [
            ("stiskni control shift S", "Ctrl+Shift+S"),
            ("zmáčkni F5", "F5"),
            ("stiskni ef pět", "F5"),
            ("stiskni klávesu ef dvanáct", "F12"),
            ("stiskni windows E", "Win+E"),
            ("stiskni alt F4", "Alt+F4"),
            ("stiskni shift delete", "Shift+Delete"),
            ("stiskni ctrl y", "Ctrl+Y"),
        ] {
            let Some(Action::Keys(chord)) = all(text) else {
                panic!("{text}: {:?}", all(text));
            };
            assert_eq!(chord.to_string(), wanted, "{text}");
        }
        for (text, wanted) in [
            ("klikni pravým", None),
            ("klikni pravým tlačítkem myši", None),
            ("klikni pravým na Nový soubor", Some("Nový soubor")),
            ("Klikni pravým tlačítkem na Koš.", Some("Koš")),
            ("klikni na Koš pravým tlačítkem", Some("Koš")),
            // Kliknout místo toho levým by bylo něco jiného.
            ("klikni pravým na první výsledek", Some("první výsledek")),
            ("pravým tlačítkem klikni na Další", Some("Další")),
            ("Pravým klikni na Nový soubor.", Some("Nový soubor")),
            ("pravým tlačítkem myši klikni", None),
            ("klikněte pravým na Další", Some("Další")),
            ("pravým tlačítkem klepněte na Koš", Some("Koš")),
        ] {
            let wanted = Some(Action::RightClick(wanted.map(named)));
            assert_eq!(all(text), wanted, "{text}");
        }
        for (text, from, to) in [
            ("přetáhni Obrázek na Koš", "Obrázek", "Koš"),
            (
                "Přetáhni ten Výlet na Sněžku na Koš.",
                "Výlet na Sněžku",
                "Koš",
            ),
        ] {
            let (from, to) = (named(from), named(to));
            assert_eq!(all(text), Some(Action::Drag { from, to }), "{text}");
        }
    }

    #[test]
    fn numbers_are_shown_and_hidden() {
        let (tools, _) = fake_tools("cisla-vety");
        for (text, wanted) in [
            ("ukaž čísla", Action::ShowNumbers),
            ("Zobraz čísla.", Action::ShowNumbers),
            ("očísluj to", Action::ShowNumbers),
            ("schovej čísla", Action::HideNumbers),
        ] {
            assert_eq!(find(text), Some(wanted.clone()), "{text}");
            assert_eq!(local::find(text, &tools), Some(Local::Do(wanted)), "{text}");
        }
        for text in ["neukazuj čísla", "ukaž čísla a ztlum zvuk"] {
            assert_eq!(find(text), None, "{text}");
        }
    }

    #[test]
    fn right_button_is_told_from_the_right_side() {
        for text in [
            "klikni na Další pravým tlačítkem nahoře",
            "klikni pravou myší na Další",
            "použij pravé tlačítko na Další",
            "udělej pravý klik na Koš",
            "klikni pravou na Koš",
            "Klikni na Koš pravou.",
            "klepněte pravou tady na Koš",
            "pravou klepni na Koš",
            "zmáčkni pravou na Koš",
            "klikni na Práva pravou",
        ] {
            assert!(is_right_button(text), "{text}");
        }
        for text in [
            "klikni na Další",
            "klikni na pravý panel",
            "klikni na pravé místo",
            "klikni vpravo na tlačítko Další",
            "klikni na pravou šipku",
            "zmáčkni pravou šipku",
            "klikni na tu pravou",
            "klikni právě na Další",
            "právě klikni na Další",
            "klikni na to, co je právě na liště",
        ] {
            assert!(!is_right_button(text), "{text}");
        }
    }

    #[test]
    fn other_commands_stay() {
        let (tools, _) = fake_tools("zkratky-jine");
        let all = |text: &str| local::find(text, &tools);
        assert_eq!(all("vrať to zpátky"), Some(Local::Do(Action::Undo)));
        for (text, query) in [
            ("najdi na webu stůl", "stůl"),
            ("hledej na webu lampu", "lampu"),
        ] {
            let wanted = Action::WebSearch(query.into());
            assert_eq!(all(text), Some(Local::Do(wanted)), "{text}");
        }
        let enter = Action::PressKey(PageKey::Enter);
        assert_eq!(all("stiskni enter"), Some(Local::Do(enter)));
        let button = Action::Click(named("Uložit"));
        assert_eq!(all("stiskni Uložit"), Some(Local::Do(button)));
        for text in [
            "ulož to na plochu",
            "kopíruj přílohu",
            "neukládej to",
            "stiskni enter",
            "stiskni Uložit",
            // Samotné písmeno ani Delete zkratka není a Ctrl+Alt+Delete Windows nedovolí.
            "stiskni S",
            "stiskni delete",
            "stiskni ctrl alt delete",
            "stiskni F13",
            "stiskni ctrl",
            "stiskni ctrl a s",
            "klikni na pravý panel",
            "přetáhni to na Koš",
            "přetáhni Obrázek",
            "za hodinu ulož to",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
    }

    #[test]
    fn second_command_is_not_swallowed() {
        for (text, parts) in [
            (
                "přetáhni Obrázek na Koš a ztlum zvuk",
                ["přetáhni Obrázek na Koš", "ztlum zvuk"],
            ),
            (
                "klikni pravým na Koš a ulož to",
                ["klikni pravým na Koš", "ulož to"],
            ),
            (
                "pravým tlačítkem klikni na Koš a ulož to",
                ["pravým tlačítkem klikni na Koš", "ulož to"],
            ),
            (
                "klikněte pravým na Koš a ulož to",
                ["klikněte pravým na Koš", "ulož to"],
            ),
            (
                "označ všechno a zkopíruj to",
                ["označ všechno", "zkopíruj to"],
            ),
        ] {
            assert_eq!(find(text), None, "{text}");
            assert_eq!(guard::split(text).unwrap(), parts, "{text}");
        }
    }
}
