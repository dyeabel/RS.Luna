//! Povely, které mají něco otevřít nebo přehrát v telefonu, ne na počítači.
//!
//! Platí jen pro telefon, ze kterého zazněly. Jarvis mu pošle, co má udělat, a otevře to
//! aplikace v telefonu sama.

use serde_json::{Value, json};

use crate::{
    local::web_page,
    matcher::{is_negated, normalize},
    places::search_url,
    tools::MediaKey,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Open {
    Link(String),
    /// Aplikace podle jména, které uživatel řekl.
    App(String),
    /// Hudba nebo video. Bez aplikace vybírá telefon, prázdné `what` je „něco“.
    Play {
        what: String,
        app: Option<&'static str>,
    },
    Key(MediaKey),
}

impl Open {
    pub fn message(&self) -> Value {
        match self {
            Self::Link(url) => json!({ "typ": "otevri", "co": "odkaz", "text": url }),
            Self::App(name) => json!({ "typ": "otevri", "co": "aplikace", "text": name }),
            Self::Play { what, app } => {
                json!({ "typ": "otevri", "co": "hudba", "text": what, "aplikace": app })
            }
            Self::Key(key) => json!({ "typ": "otevri", "co": "klavesa", "text": key }),
        }
    }

    /// Co na to Jarvis řekne.
    pub fn said(&self) -> String {
        match self {
            Self::Link(_) => "Otevírám to v telefonu.".into(),
            Self::App(name) => format!("Otevírám v telefonu {name}."),
            Self::Play { what, .. } if what.is_empty() => "Pouštím hudbu v telefonu.".into(),
            Self::Play { what, .. } => format!("Pouštím v telefonu {what}."),
            Self::Key(_) => "Dobře.".into(),
        }
    }
}

/// Služby s hudbou a videem: začátky slov po [`normalize`], delší jména první.
const SERVICES: &[(&[&str], &str)] = &[
    (&["ioutube", "music"], "YouTube Music"),
    (&["ioutube", "mjuz"], "YouTube Music"),
    (&["jutub", "mjuz"], "YouTube Music"),
    (&["jutub", "music"], "YouTube Music"),
    (&["apple", "music"], "Apple Music"),
    (&["amazon", "music"], "Amazon Music"),
    (&["spotif"], "Spotify"),
    (&["ioutub"], "YouTube"),
    (&["jutub"], "YouTube"),
    (&["deezer"], "Deezer"),
    (&["tidal"], "Tidal"),
    (&["soundcloud"], "SoundCloud"),
];

/// Služba, kterou začíná `words`, a z kolika slov se její jméno skládá.
fn service(words: &[String]) -> Option<(&'static str, usize)> {
    SERVICES
        .iter()
        .find(|(name, _)| {
            words.len() >= name.len() && name.iter().zip(words).all(|(n, w)| w.starts_with(n))
        })
        .map(|(name, title)| (*title, name.len()))
}

/// Řekl uživatel, že to má být v telefonu? `Some(false)` = na počítači.
fn place(words: &[String]) -> Option<(usize, usize, bool)> {
    (0..words.len()).find_map(|at| {
        if !["na", "v", "ve", "do"].contains(&words[at].as_str()) {
            return None;
        }
        let filler = [
            "mem", "mim", "miho", "mojem", "tom", "tomhle", "tomto", "svem",
        ];
        let skipped = words[at + 1..]
            .iter()
            .take_while(|w| filler.contains(&w.as_str()))
            .count();
        let device = at + 1 + skipped;
        let name = words.get(device)?.as_str();
        let phone = ["telefonu", "mobilu", "telefon", "mobil"].contains(&name);
        let computer = ["pocitaci", "pocitac", "pc", "pecku", "kompu"].contains(&name);
        (phone || computer).then_some((at, device + 1, phone))
    })
}

/// Zmiňuje věta telefon jako místo, kde se má něco stát?
pub fn is_named(text: &str) -> bool {
    let words: Vec<_> = text
        .split_whitespace()
        .map(|w| normalize(w).concat())
        .collect();
    place(&words).is_some_and(|(.., phone)| phone)
}

/// Co má věta otevřít v telefonu. `here`: uživatel chce odkazy a hudbu v telefonu, i když
/// místo neřekne.
pub fn wanted(text: &str, here: bool) -> Option<Open> {
    find(text, here).or_else(|| find(&crate::mixed::to_czech(text)?, here))
}

fn find(text: &str, here: bool) -> Option<Open> {
    let mut raw: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches([',', '.', '?', '!', '„', '“', '"']))
        .filter(|w| !w.is_empty())
        .collect();
    let mut words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    if words.len() > 14 || is_negated(text) {
        return None;
    }
    let named = place(&words);
    match named {
        Some((.., false)) => return None,
        Some((from, to, true)) => {
            raw.drain(from..to);
            words.drain(from..to);
        }
        None if !here => return None,
        None => {}
    }
    let named = named.is_some();
    let polite = [
        "jarvisi", "jarvis", "prosim", "mi", "tedi", "muzes", "tak", "a",
    ];
    let start = words
        .iter()
        .take_while(|w| polite.contains(&w.as_str()))
        .count();
    let verb = words.get(start)?.as_str();
    let is = |verbs: &[&str]| verbs.contains(&verb);
    let mut at = start + 1;
    let after = |at: &mut usize, fillers: &[&str]| {
        *at += words[*at..]
            .iter()
            .take_while(|w| fillers.contains(&w.as_str()))
            .count();
    };

    let track = words[start..].iter().any(|w| {
        [
            "pisn", "skladb", "hudb", "muzik", "prehrav", "track", "video",
        ]
        .iter()
        .any(|s| w.starts_with(s))
    });
    if (track || words.len() == start + 1) && words.len() <= start + 3 {
        let key = match verb {
            "dalsi" | "preskoc" | "nasledujici" => Some(MediaKey::Next),
            "predchozi" | "minula" => Some(MediaKey::Previous),
            "zastav" | "pozastav" | "pauza" | "stopni" | "pokracuj" | "vipni" => {
                Some(MediaKey::PlayPause)
            }
            _ => None,
        };
        // Holé „pokračuj“ patří rozhovoru, ne hudbě.
        if let Some(key) = key.filter(|_| track || named) {
            return Some(Open::Key(key));
        }
    }

    if is(&[
        "pust", "pustit", "prehraj", "prehrat", "zahraj", "zahrat", "hraj",
    ]) {
        after(
            &mut at,
            &[
                "mi", "prosim", "si", "tam", "nejakou", "nejaki", "neco", "na", "v", "ve",
            ],
        );
        let mut app = None;
        // „Pusť na Spotify Queen“ i „pusť Queen na Spotify“
        let mut end = words.len();
        if let Some((title, size)) = service(&words[at..]) {
            at += size;
            if at == end {
                return Some(Open::App(title.into()));
            }
            app = Some(title);
        } else if let Some((from, title)) = (at..end).rev().find_map(|i| {
            let (title, size) = service(&words[i + 1..])?;
            let joined = ["na", "ve", "v", "pres", "z", "ze"].contains(&words[i].as_str());
            (joined && i + 1 + size == end).then_some((i, title))
        }) {
            app = Some(title);
            end = from;
        }
        after(
            &mut at,
            &[
                "mi", "prosim", "nejakou", "nejaki", "neco", "hudbu", "muziku", "pisnicku",
                "pisnicki", "pisen", "pisne", "skladbu", "skladbi", "kapelu", "skupinu", "od",
            ],
        );
        let what = raw[at.min(end)..end].join(" ");
        // „Pusť to“ a „pusť znovu tu předchozí“ mluví o něčem, co telefon neví.
        let vague = [
            "to",
            "ho",
            "ji",
            "je",
            "znovu",
            "tu",
            "ten",
            "tohle",
            "dal",
            "predchozi",
        ];
        if words[at.min(end)..end]
            .first()
            .is_some_and(|w| vague.contains(&w.as_str()))
        {
            return None;
        }
        // Bez hudby v povelu a bez místa může jít o film nebo aplikaci v počítači.
        return Some(Open::Play { what, app });
    }

    if is(&[
        "otevri", "otevrit", "spust", "spustit", "zapni", "ukaz", "jdi", "prejdi", "nacti",
    ]) {
        after(&mut at, &["mi", "prosim", "tam"]);
        let order = format!("otevři {}", raw[at..].join(" "));
        if let Some(url) = web_page(&order) {
            return Some(Open::Link(url));
        }
        after(&mut at, &["aplikaci", "apku", "appku", "na"]);
        if let Some((title, size)) = service(&words[at..])
            && at + size == words.len()
        {
            return Some(Open::App(title.into()));
        }
        let name = raw[at..].join(" ");
        let vague = ["to", "ho", "ji", "odkaz", "stranku", "aplikaci", "neco"];
        let known = !name.is_empty() && !words[at..].iter().any(|w| vague.contains(&w.as_str()));
        return (named && known && words.len() - at <= 4 && !is(&["zapni", "jdi", "prejdi"]))
            .then_some(Open::App(name));
    }

    let search = is(&["najdi", "vihledej", "hledej"]);
    if search || is(&["vigoogluj", "vigoogli", "vigugli", "vigugluj"]) {
        after(&mut at, &["mi", "prosim"]);
        let web = ["na", "v"].contains(&words.get(at)?.as_str())
            && words
                .get(at + 1)
                .is_some_and(|w| ["vebu", "internetu", "googlu"].contains(&w.as_str()));
        if search && !web {
            return None;
        }
        let what = raw[at + if web { 2 } else { 0 }..].join(" ");
        return (!what.is_empty()).then(|| Open::Link(search_url(&what)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(what: &str, app: Option<&'static str>) -> Option<Open> {
        let what = what.into();
        Some(Open::Play { what, app })
    }

    #[test]
    fn orders_for_the_phone_are_recognised() {
        let app = |name: &str| Some(Open::App(name.into()));
        let link = |url: &str| Some(Open::Link(url.into()));
        for (text, open) in [
            ("Otevři v telefonu Spotify.", app("Spotify")),
            (
                "Jarvisi, spusť mi na mobilu YouTube Music",
                app("YouTube Music"),
            ),
            ("otevři na mém telefonu aplikaci Mapy", app("Mapy")),
            ("otevři v telefonu seznam.cz", link("https://seznam.cz")),
            (
                "otevři stránku idnes tečka cz v mobilu",
                link("https://idnes.cz"),
            ),
            (
                "pusť v telefonu Queen na Spotify",
                play("Queen", Some("Spotify")),
            ),
            (
                "Pusť mi v telefonu něco od Daniela Landy",
                play("Daniela Landy", None),
            ),
            (
                "přehraj na mobilu písničku Bohemian Rhapsody",
                play("Bohemian Rhapsody", None),
            ),
            (
                "pusť na telefonu na YouTube Kabát",
                play("Kabát", Some("YouTube")),
            ),
            ("pusť v telefonu hudbu", play("", None)),
            ("pusť v telefonu Spotify", app("Spotify")),
            ("další písnička v telefonu", Some(Open::Key(MediaKey::Next))),
            (
                "zastav hudbu v telefonu",
                Some(Open::Key(MediaKey::PlayPause)),
            ),
            (
                "najdi v telefonu na internetu otevírací dobu Alzy",
                link(&search_url("otevírací dobu Alzy")),
            ),
        ] {
            assert_eq!(wanted(text, false), open, "{text}");
            assert_eq!(wanted(text, true), open, "{text}");
            assert!(is_named(text), "{text}");
        }
    }

    #[test]
    fn everything_else_stays_on_the_computer() {
        for text in [
            "otevři Spotify",
            "pusť Queen",
            "otevři v počítači Spotify",
            "neotvírej v telefonu Spotify",
            "najdi v telefonu kontakt na Petra",
            "jak se v telefonu vypíná wifi",
            "spáruj telefon",
            "otevři to v telefonu",
            "připomeň mi, že mám v telefonu otevřít Spotify",
        ] {
            assert_eq!(wanted(text, false), None, "{text}");
        }
    }

    #[test]
    fn usual_orders_are_left_alone() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/mereni");
        let mut count = 0;
        for file in std::fs::read_dir(folder).unwrap().flatten() {
            let name = file.file_name().to_string_lossy().to_string();
            if !name.starts_with("povely") {
                continue;
            }
            for line in std::fs::read_to_string(file.path()).unwrap().lines() {
                let text = line.split('\t').next().unwrap();
                assert_eq!(wanted(text, false), None, "{name}: {text}");
                // I s hudbou v telefonu zůstávají programy a nastavení na počítači.
                if let Some(open) = wanted(text, true) {
                    println!("{text} → {open:?}");
                }
                count += 1;
            }
        }
        assert!(count > 200, "{count}");
    }

    #[test]
    fn phone_can_be_the_usual_place() {
        for (text, open) in [
            ("pusť Queen", play("Queen", None)),
            ("otevři Spotify", Some(Open::App("Spotify".into()))),
            (
                "otevři seznam.cz",
                Some(Open::Link("https://seznam.cz".into())),
            ),
            ("další písnička", Some(Open::Key(MediaKey::Next))),
            // Ostatní aplikace, příkazy a rozhovor dál patří počítači.
            ("otevři Discord", None),
            ("zapni anonymní režim", None),
            ("otevři stažené soubory", None),
            ("pusť na počítači Queen", None),
            ("pokračuj", None),
            ("zastav", None),
            ("kolik je hodin", None),
            ("pusť to dál", None),
            ("pusť znovu tu předchozí skladbu", None),
            ("najdi soubor smlouva", None),
        ] {
            assert_eq!(wanted(text, true), open, "{text}");
        }
    }

    #[test]
    fn message_has_what_the_phone_needs() {
        let open = Open::Play {
            what: "Queen".into(),
            app: Some("Spotify"),
        };
        let expected =
            json!({ "typ": "otevri", "co": "hudba", "text": "Queen", "aplikace": "Spotify" });
        assert_eq!(open.message(), expected);
        assert_eq!(
            Open::Key(MediaKey::PlayPause).message()["text"],
            "play_pause"
        );
    }
}
