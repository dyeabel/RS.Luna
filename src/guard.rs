//! Pojistky před místním modelem.
//!
//! Malý model snadno přehlédne zápor, druhý úkol nebo odklad. Takové věty proto
//! pozná program a předá je Claudovi. Zbytečné předání stojí haléře, špatně
//! provedený povel vadí víc.

use crate::matcher::normalize;

/// Začátky slovesných tvarů, kterými se dávají povely (bez diakritiky, y → i).
const VERBS: &[&str] = &[
    "otevr", "otevi", "otvir", "spust", "spoust", "zapn", "zapin", "vipn", "vipin", "zavr",
    "zavir", "zesil", "zesl", "ztis", "ztlum", "stis", "uber", "prid", "pust", "poust", "zastav",
    "pozastav", "stopn", "prepn", "prepin", "presk", "nastav", "dej", "dav", "hod", "nahod",
    "napis", "zapis", "poznam", "zaznam", "posli", "posil", "najd", "hled", "rekn", "smaz", "maz",
    "zavol", "vol", "ber", "hraj", "hrej", "men", "zmen", "rus", "zrus", "delej", "udelej", "umlc",
    "restart", "vrat", "vrac", "odpocit", "spocit", "secti", "pridav", "upozorn", "pripom",
    "prehraj", "prehrav",
];

/// Slova, která mohou stát v žádosti o samotný časovač.
const TIMER_VERBS: &[&str] = &[
    "dej", "nastav", "spust", "zapn", "odpocit", "upozorn", "pripom", "rekn", "udelej", "hod",
    "zavol",
];

fn is_verb(token: &str) -> bool {
    // „hodina“, „volná“ a „hraje“ jen začínají stejně jako „hoď“, „volej“ a „hraj“.
    VERBS.iter().any(|v| token.starts_with(v))
        && !["hodin", "voln", "hraje"]
            .iter()
            .any(|w| token.starts_with(w))
}

fn is_negative(token: &str) -> bool {
    matches!(
        token,
        "ne" | "nechci" | "nechte" | "nech" | "nechme" | "nikdi" | "zadni" | "zadnou" | "zadne"
    ) || token.strip_prefix("ne").is_some_and(is_verb)
}

fn is_time_unit(token: &str) -> bool {
    [
        "vterin", "sekund", "minut", "hodin", "chvil", "ctvrt", "pul", "pulhodin", "okamzik",
    ]
    .iter()
    .any(|u| token.starts_with(u))
}

/// Má větu dostat rovnou Claude?
pub fn is_risky(text: &str) -> bool {
    let words = normalize(text);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    // „nechci žádný časovač“, „neotvírej“
    if words.iter().any(|w| is_negative(w)) {
        return true;
    }
    // „zesil a přepni na další“
    let joined = words.iter().enumerate().any(|(i, w)| {
        matches!(*w, "a" | "pak" | "potom" | "nasledne")
            && words[..i].iter().any(|w| is_verb(w))
            && words[i + 1..].iter().any(|w| is_verb(w))
    });
    // „za hodinu ztiš zvuk“, „až to dohraje, vypni zvuk“
    let after_a_while = words
        .iter()
        .enumerate()
        .any(|(i, w)| *w == "za" && words[i + 1..].iter().take(4).any(|w| is_time_unit(w)));
    let delayed = after_a_while
        && words
            .iter()
            .any(|w| is_verb(w) && !TIMER_VERBS.iter().any(|t| w.starts_with(t)));
    let conditional = words
        .iter()
        .any(|w| matches!(*w, "az" | "kdiz" | "jestli" | "pokud"));
    joined || delayed || (conditional && words.iter().any(|w| is_verb(w)))
}

/// Směr hlasitosti, když je z věty jasný. Model si ho občas splete.
/// `Some(true)` znamená zesílit.
pub fn louder(text: &str) -> Option<bool> {
    let words = normalize(text);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    // „je to potichu“ je stížnost a chce opak, „dej to potichu“ je povel.
    let complaint = words
        .iter()
        .any(|w| matches!(w.as_str(), "je" | "moc" | "hraje"));
    let up = has(&["zesil", "prid"]) || (complaint && has(&["potichu", "tich"]));
    let down = has(&["uber", "zesl", "ztis", "stis"])
        || (complaint && has(&["nahlas", "hlasite"]) && !has(&["prid"]));
    (up != down).then_some(up)
}

/// Mluví věta o době („za deset minut“), a ne o hodině na ciferníku („v osm“)?
pub fn is_duration(text: &str) -> bool {
    let words = normalize(text);
    let clock = words.windows(2).any(|w| {
        matches!(w[0].as_str(), "v" | "ve") && w[1].starts_with(|c: char| c.is_ascii_digit())
    });
    !clock && words.iter().any(|w| is_time_unit(w))
}

#[cfg(test)]
mod tests {
    use super::{is_duration, is_risky, louder};

    #[test]
    fn volume_direction_is_checked() {
        for (text, up) in [
            ("je to moc potichu", Some(true)),
            ("je to moc nahlas", Some(false)),
            ("uber trochu na hlasitosti", Some(false)),
            ("přidej na hlasitosti", Some(true)),
            ("je to moc nahlas uber", Some(false)),
            ("je to potichu přidej", Some(true)),
            ("dej to víc nahlas", None),
            ("bolí mě uši", None),
        ] {
            assert_eq!(louder(text), up, "{text}");
        }
    }

    #[test]
    fn clock_time_is_not_a_duration() {
        assert!(is_duration("upozorni mě za čtvrt hodiny"));
        assert!(is_duration("minutku na šest minut"));
        assert!(!is_duration("v osm večer mě vzbuď"));
        assert!(!is_duration("v osm hodin mě vzbuď"));
    }

    #[test]
    fn traps_are_caught() {
        for text in [
            "neotvírej spotify",
            "nezapínej zvuk",
            "nevypínej to",
            "neber mi další písničku nech tuhle",
            "nechci žádný časovač",
            "zesil a přepni na další",
            "otevři word a pak ztlum zvuk",
            "za hodinu ztiš zvuk",
            "za deset minut vypni hudbu",
            "až to dohraje vypni zvuk",
        ] {
            assert!(is_risky(text), "{text}");
        }
    }

    #[test]
    fn ordinary_commands_pass() {
        for text in [
            "skoro nic neslyším přidej",
            "nemusí to tak hulákat",
            "nevíš kolik je hodin",
            "za půl hodiny mi dej vědět",
            "upozorni mě za čtvrt hodiny",
            "připomeň mi za hodinu zavolat mámě",
            "udělej poznámku koupit mléko a chleba",
            "sečti dvě stě padesát a sto třicet sedm",
            "je to potichu a skoro to nehraje zesil",
            "otevři netflix",
            "něco mi pusť",
            "tahle písnička se mi nelíbí dej jinou",
        ] {
            assert!(!is_risky(text), "{text}");
        }
    }
}
