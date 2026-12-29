//! Povely, které mají něco otevřít nebo přehrát v telefonu, ne na počítači.
//!
//! Platí jen pro telefon, ze kterého zazněly. Luna mu pošle, co má udělat, a otevře to
//! aplikace v telefonu sama.

use crate::reply::Text;
use serde_json::{Value, json};

use crate::{
    clock::{DAY, Now},
    guard,
    local::web_page,
    matcher::{is_negated, normalize},
    places::search_url,
    reminders::{self, Request},
    timers::spoken,
    tools::MediaKey,
    when::{self, Found, Repeat},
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
    /// Budík v Hodinách telefonu. Bit 0 je neděle jako v [`Repeat::Dny`], nula znamená jednou.
    Alarm {
        hour: u8,
        minute: u8,
        days: u8,
        label: String,
    },
    Timer {
        seconds: u32,
    },
    /// Seznam budíků.
    Alarms,
}

/// Co věta chce od Hodin v telefonu.
#[derive(Debug, Clone, PartialEq)]
pub enum ClockWish {
    Open(Open),
    /// Hodiny znají jen nejbližší den, vzdálenější připomene Luna. Čas viz [`Now::stamp`].
    Later {
        at: i64,
        label: String,
    },
    AskWhen {
        question: &'static str,
    },
    /// Časovač na víc než den.
    TooLong,
    /// Zrušit časovač cizí aplikaci nejde.
    NoCancel,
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
            Self::Alarm {
                hour,
                minute,
                days,
                label,
            } => {
                // Android čísluje dny od neděle, a to od jedné.
                let days: Vec<u8> = (0..7)
                    .filter(|d| days & 1 << d != 0)
                    .map(|d| d + 1)
                    .collect();
                json!({
                    "typ": "otevri", "co": "budik", "hodina": hour, "minuta": minute,
                    "dny": days, "text": label,
                })
            }
            Self::Timer { seconds } => {
                json!({ "typ": "otevri", "co": "casovac", "sekund": seconds })
            }
            Self::Alarms => json!({ "typ": "otevri", "co": "budiky" }),
        }
    }

    /// Co na to Luna řekne. U budíku, časovače a seznamu až po potvrzení z telefonu.
    pub fn said(&self) -> String {
        match self {
            Self::Link(_) => Text("Otevírám to v telefonu.", "Opening it on the phone.")
                .now()
                .into(),
            Self::App(name) => crate::say!(
                "Otevírám v telefonu {name}.",
                "Opening {name} on the phone."
            ),
            Self::Play { what, .. } if what.is_empty() => {
                Text("Pouštím hudbu v telefonu.", "Playing music on the phone.")
                    .now()
                    .into()
            }
            Self::Play { what, .. } => {
                crate::say!("Pouštím v telefonu {what}.", "Playing {what} on the phone.")
            }
            Self::Key(_) => Text("Dobře.", "All right.").now().into(),
            Self::Alarm {
                hour, minute, days, ..
            } => {
                // 4. ledna 1970 byla neděle. Den rozhoduje jen u jediného dne v týdnu.
                let day = 3 + i64::from(days.trailing_zeros() % 8);
                let at = day * DAY + i64::from(*hour) * 3600 + i64::from(*minute) * 60;
                let at = Now::from_stamp(at);
                match days {
                    0 => crate::say!(
                        "Budík v telefonu je nastavený na {}.",
                        "The phone alarm is set for {}.",
                        at.time()
                    ),
                    _ => {
                        let when = when::describe(at.stamp(), Repeat::on_days(*days), at);
                        crate::say!(
                            "Budík v telefonu je nastavený: {when}.",
                            "The phone alarm is set: {when}."
                        )
                    }
                }
            }
            Self::Timer { seconds } => {
                crate::say!(
                    "Časovač v telefonu běží, zazní za {}.",
                    "The phone timer is running, it will ring in {}.",
                    spoken(*seconds)
                )
            }
            Self::Alarms => Text(
                "Otevřela jsem budíky v telefonu, zrušit se musí tam.",
                "I opened the alarms on the phone, you have to cancel there.",
            )
            .now()
            .into(),
        }
    }

    /// Proč se to v telefonu nestalo, i s tím, co kvůli tomu není nastavené.
    pub fn refused(&self, why: &str) -> String {
        let undone = match self {
            Self::Alarm { .. } => {
                Text(" Budík jsem nenastavila.", " I did not set the alarm.").now()
            }
            Self::Timer { .. } => {
                Text(" Časovač jsem nenastavila.", " I did not set the timer.").now()
            }
            _ => "",
        };
        format!("{}.{undone}", why.trim().trim_end_matches('.'))
    }

    /// Aplikace je v telefonu na pozadí a přání v ní čeká na ťuknutí.
    pub fn waiting(&self) -> &'static str {
        match self {
            Self::Alarm { .. } => Text(
                "V telefonu čeká oznámení, budík se nastaví, až na něj ťuknete.",
                "A notification is waiting on the phone, the alarm is set once you tap it.",
            )
            .now(),
            Self::Timer { .. } => Text(
                "V telefonu čeká oznámení, časovač se spustí, až na něj ťuknete.",
                "A notification is waiting on the phone, the timer starts once you tap it.",
            )
            .now(),
            _ => Text(
                "V telefonu čeká oznámení, otevřete to ťuknutím.",
                "A notification is waiting on the phone, tap it to open.",
            )
            .now(),
        }
    }

    /// Telefon není ve spojení.
    pub fn unreachable(&self) -> String {
        let undone = match self {
            Self::Alarm { .. } => {
                Text(", budík jsem nenastavila", ", I did not set the alarm").now()
            }
            Self::Timer { .. } => {
                Text(", časovač jsem nenastavila", ", I did not set the timer").now()
            }
            _ => "",
        };
        crate::say!(
            "Telefon není připojený{undone}. Otevřete v něm Lunu a řekněte mi to znovu.",
            "The phone is not connected{undone}. Open Luna on it and tell me again."
        )
    }

    /// Telefon včas neodpověděl.
    pub fn unsure(&self) -> String {
        let look = match self {
            Self::Alarm { .. } => Text(
                " Podívejte se do něj, jestli je budík nastavený.",
                " Check on it whether the alarm is set.",
            )
            .now(),
            Self::Timer { .. } => Text(
                " Podívejte se do něj, jestli časovač běží.",
                " Check on it whether the timer is running.",
            )
            .now(),
            _ => "",
        };
        crate::say!(
            "Telefon mi to nepotvrdil.{look}",
            "The phone did not confirm it.{look}"
        )
    }

    /// Proč to nejde vzít zpátky.
    pub fn never(&self) -> Text {
        match self {
            Self::Alarm { .. } => Text(
                "budík v telefonu zrušíte v Hodinách",
                "you cancel the phone alarm in the Clock app",
            ),
            Self::Timer { .. } => Text(
                "časovač v telefonu zrušíte v Hodinách",
                "you cancel the phone timer in the Clock app",
            ),
            _ => OPENED_THERE,
        }
    }
}

pub const OPENED_THERE: Text = Text(
    "co se otevřelo v telefonu, zavřete tam",
    "close what was opened on the phone there",
);

/// Zdvořilosti, kterými povel smí začínat.
const POLITE: &[&str] = &["luno", "luna", "prosim", "mi", "tedi", "muzes", "tak", "a"];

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
        // „On mobil nemá“ je čeština, anglické místo má mezi „on“ a jménem člen.
        let english = words[at] == "on";
        if !english && !["na", "v", "ve", "do"].contains(&words[at].as_str()) {
            return None;
        }
        let filler: &[&str] = match english {
            // „My“ po [`normalize`] je „mi“.
            true => &["mi", "the", "this", "our"],
            false => &[
                "mem", "mim", "miho", "mojem", "tom", "tomhle", "tomto", "svem",
            ],
        };
        let skipped = words[at + 1..]
            .iter()
            .take_while(|w| filler.contains(&w.as_str()))
            .count();
        let device = at + 1 + skipped;
        let name = words.get(device)?.as_str();
        let (phones, computers): (&[&str], &[&str]) = match english {
            true if skipped == 0 => return None,
            true => (&["phone", "mobile"], &["computer", "pc", "laptop"]),
            false => (
                &["telefonu", "mobilu", "telefon", "mobil"],
                &["pocitaci", "pocitac", "pc", "pecku", "kompu"],
            ),
        };
        let phone = phones.contains(&name);
        let computer = computers.contains(&name);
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

/// Věta bez místa a jestli je tím místem telefon. `Some(false)` = počítač.
pub(crate) fn without_place(text: &str) -> (String, Option<bool>) {
    let mut raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let named = place(&words);
    if let Some((from, to, _)) = named {
        raw.drain(from..to);
    }
    (raw.join(" "), named.map(|(.., phone)| phone))
}

/// Budík nebo časovač, který má být v Hodinách telefonu. `from_phone`: věta přišla z telefonu,
/// který to umí, takže u budíku „v telefonu“ říkat nemusí.
pub fn clock(text: &str, from_phone: bool, now: Now) -> Option<ClockWish> {
    crate::mixed::either(text, |said| read_clock(said, from_phone, now))
}

fn read_clock(text: &str, from_phone: bool, now: Now) -> Option<ClockWish> {
    let (rest, place) = without_place(text);
    let named = place == Some(true);
    if place == Some(false) || !named && !from_phone || guard::split(text).is_some() {
        return None;
    }
    let words = normalize(&rest);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    let denied = words
        .iter()
        .any(|w| ["ne", "nechci", "nedelej"].contains(&w.as_str()));
    // Připomínku ohlásí Luna, i když se v ní mluví o budíku.
    if denied || has(&["pripom", "upozorn"]) {
        return None;
    }
    let mut order = words
        .iter()
        .map(String::as_str)
        .skip_while(|w| POLITE.contains(w));
    let verb = order.next()?;
    let filler = [
        "mi", "prosim", "si", "ten", "ti", "muj", "moje", "vsechni", "me",
    ];
    let object = order.find(|w| !filler.contains(w)).unwrap_or_default();
    let cancels = reminders::CANCEL.contains(&verb) || ["vipni", "vipnete"].contains(&verb);
    if cancels || ["ukaz", "ukazte", "zobraz", "otevri", "otevrete"].contains(&verb) {
        return match object {
            _ if !named => None,
            o if o.starts_with("budik") => Some(ClockWish::Open(Open::Alarms)),
            o if o.starts_with("casovac") && cancels => Some(ClockWish::NoCancel),
            _ => None,
        };
    }
    if named && has(&["casovac"]) {
        return timer(&words, now);
    }
    if !reminders::is_alarm(&rest) {
        return None;
    }
    let (at, label, repeat) = match reminders::request(&rest, None, now)? {
        Request::Set {
            at,
            text,
            repeat,
            home: false,
        } => (at, text, repeat),
        Request::Set { .. } => return None,
        Request::AskWhen { question, .. } => return Some(ClockWish::AskWhen { question }),
    };
    // Hodiny neznají sekundy. „Za půl minuty“ by zaokrouhlené dolů zaznělo až zítra.
    let minute = (at + 59).div_euclid(60) * 60;
    if repeat == Repeat::Jednou && minute - now.stamp() > DAY {
        return Some(ClockWish::Later { at, label });
    }
    let t = Now::from_stamp(minute);
    let days = match repeat {
        Repeat::Jednou => 0,
        Repeat::Denne => 0b111_1111,
        Repeat::Pracovni => 0b011_1110,
        Repeat::Tydne => 1 << t.weekday,
        Repeat::Dny(days) => days,
    };
    // „Od ledna každý den“ Hodiny neumějí, začaly by hned. To připomene Luna.
    let sooner = (1..=7).any(|n| {
        let earlier = minute - n * DAY;
        earlier > now.stamp() && days & 1 << Now::from_stamp(earlier).weekday != 0
    });
    (!sooner).then_some(ClockWish::Open(Open::Alarm {
        hour: t.hour as u8,
        minute: t.minute as u8,
        days,
        label,
    }))
}

/// „Nastav časovač na hodinu a půl“
fn timer(words: &[String], now: Now) -> Option<ClockWish> {
    let lead = [
        "nastav", "nastavte", "nastavit", "zapni", "zapnout", "spust", "spustit", "pust", "dej",
        "udelej", "na", "za",
    ];
    let orders = |w: &str| w != "na" && lead.contains(&w);
    let words: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !w.starts_with("casovac"))
        .collect();
    let start = words
        .iter()
        .take_while(|w| lead.contains(w) || POLITE.contains(w))
        .count();
    // „Na deset minut nastav…“ má povel až za dobou. Po „za“ nebo prvním povelu je to jiný povel.
    let ordered = words[..start].iter().any(|w| orders(w));
    let length = format!("za {}", words[start..].join(" "));
    let (Found::At(when), rest) = when::find(&length, now, false) else {
        return None;
    };
    // „Na hodinu a čtvrt“, „na hodinu dvacet“ nebo „za hodinu nastav…“: přečetl se jen kus
    // a časovač v Hodinách už Luna nezruší.
    let partly = rest.iter().any(|w| {
        let number = when::number(std::slice::from_ref(w)).is_some()
            || w.starts_with(|c: char| c.is_ascii_digit())
            || w.ends_with("desat");
        let w = w.as_str();
        number || ["a", "za"].contains(&w) || ordered && orders(w) || guard::is_duration(w)
    });
    if !guard::is_duration(&length) || partly {
        return None;
    }
    match when.at - now.stamp() {
        seconds @ 1..=DAY => Some(ClockWish::Open(Open::Timer {
            seconds: seconds as u32,
        })),
        _ => Some(ClockWish::TooLong),
    }
}

/// Co má věta otevřít v telefonu. `here`: uživatel chce odkazy a hudbu v telefonu, i když
/// místo neřekne.
pub fn wanted(text: &str, here: bool) -> Option<Open> {
    find(text, here).or_else(|| {
        // „On the computer“: po převodu už by místo nešlo poznat.
        if without_place(text).1 == Some(false) {
            return None;
        }
        let open = find(&crate::mixed::to_czech(text)?, here)?;
        // „Play Before You Go“: slova v názvu skladby nejsou odklad ani podmínka.
        (matches!(open, Open::Play { .. }) || !crate::english::is_risky(text)).then_some(open)
    })
}

fn find(text: &str, here: bool) -> Option<Open> {
    let mut raw: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches([',', '.', '?', '!', '„', '“', '"']))
        .filter(|w| !w.is_empty())
        .collect();
    let mut words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let about = |start: &str| words.iter().any(|w| w.starts_with(start));
    // Stopky má Luna, ne telefon. Časovač s dobou patří do [`clock`], na YouTube je to video.
    let served = (0..words.len()).any(|i| service(&words[i..]).is_some());
    if words.len() > 14
        || is_negated(text)
        || about("stopk")
        || about("casovac") && !served && guard::is_duration(text)
    {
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
    let start = words
        .iter()
        .take_while(|w| POLITE.contains(&w.as_str()))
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
        let order = format!("otevři {}", raw[at..].join(" ")); // jen česky: věta k rozpoznání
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
    use crate::when::tests::now;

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
                "Luno, spusť mi na mobilu YouTube Music",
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
            (
                "pusť na YouTube v telefonu časovač na deset minut",
                play("časovač na deset minut", Some("YouTube")),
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
                assert_eq!(clock(text, false, now()), None, "{name}: {text}");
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
    fn phone_clock_is_understood() {
        let alarm = |hour, minute, days| {
            let label = "budíček".into();
            Some(ClockWish::Open(Open::Alarm {
                hour,
                minute,
                days,
                label,
            }))
        };
        let timer = |seconds| Some(ClockWish::Open(Open::Timer { seconds }));
        let alarms = || Some(ClockWish::Open(Open::Alarms));
        let ask = |question| Some(ClockWish::AskWhen { question });
        let later = |at: &str| {
            let at = Now::parse(at).unwrap().stamp();
            let label = "budíček".into();
            Some(ClockWish::Later { at, label })
        };
        // Věta, co znamená od počítače a co z telefonu.
        for (text, computer, phone) in [
            (
                "nastav v telefonu budík na sedm",
                alarm(7, 0, 0),
                alarm(7, 0, 0),
            ),
            (
                "Luno, vzbuď mě v telefonu v šest třicet.",
                alarm(6, 30, 0),
                alarm(6, 30, 0),
            ),
            (
                "nastav budík v mobilu na osm večer",
                alarm(20, 0, 0),
                alarm(20, 0, 0),
            ),
            (
                "nastav v telefonu budík na sedm každý pracovní den",
                alarm(7, 0, 0b011_1110),
                alarm(7, 0, 0b011_1110),
            ),
            (
                "nastav v telefonu budík na sedm každé pondělí a středu",
                alarm(7, 0, 0b000_1010),
                alarm(7, 0, 0b000_1010),
            ),
            (
                "nastav v telefonu budík na sedm každou neděli",
                alarm(7, 0, 1),
                alarm(7, 0, 1),
            ),
            (
                "nastav v telefonu budík každý den na sedm",
                alarm(7, 0, 127),
                alarm(7, 0, 127),
            ),
            ("nastav budík na sedm", None, alarm(7, 0, 0)),
            ("vzbuď mě v šest třicet", None, alarm(6, 30, 0)),
            ("nastav budík na počítači na sedm", None, None),
            ("připomeň mi v sedm léky", None, None),
            ("připomeň mi v telefonu v sedm léky", None, None),
            (
                "vzbuď mě v telefonu v pátek v sedm",
                later("2026-12-25 07:00"),
                later("2026-12-25 07:00"),
            ),
            (
                "vzbuď mě v telefonu 25. 12. v sedm",
                later("2026-12-25 07:00"),
                later("2026-12-25 07:00"),
            ),
            (
                "vzbuď mě v telefonu zítra v sedm",
                alarm(7, 0, 0),
                alarm(7, 0, 0),
            ),
            (
                "nastav v telefonu budík",
                ask("Na kdy to má být?"),
                ask("Na kdy to má být?"),
            ),
            (
                "vzbuď mě v telefonu dnes v sedm",
                ask("Ten čas už minul. Na kdy to má být?"),
                ask("Ten čas už minul. Na kdy to má být?"),
            ),
            (
                "nastav v telefonu časovač na deset minut",
                timer(600),
                timer(600),
            ),
            (
                "Spusť mi časovač na hodinu a půl v telefonu",
                timer(5400),
                timer(5400),
            ),
            (
                "nastav v telefonu časovač na 24 hodin",
                timer(86_400),
                timer(86_400),
            ),
            (
                "nastav v telefonu časovač na dvacet pět hodin",
                Some(ClockWish::TooLong),
                Some(ClockWish::TooLong),
            ),
            // Dobu, kterou nepřečte celou, nenastaví. Luna by ji v Hodinách už nezrušila.
            ("nastav v telefonu časovač na hodinu a čtvrt", None, None),
            ("nastav v telefonu časovač na hodinu a dvacet", None, None),
            (
                "nastav v telefonu časovač na hodinu a tři čtvrtě",
                None,
                None,
            ),
            ("nastav v telefonu časovač na hodinu 30", None, None),
            ("nastav v telefonu časovač na hodinu dvacet", None, None),
            ("nastav v telefonu časovač na minutu třicet", None, None),
            ("nastav v telefonu časovač na hodinu devadesát", None, None),
            ("nastav v telefonu časovač na hodinu čtvrt", None, None),
            (
                "nastav v telefonu časovač na hodinu bez pěti minut",
                None,
                None,
            ),
            (
                "pusť na YouTube v telefonu časovač na deset minut",
                None,
                None,
            ),
            (
                "za hodinu nastav v telefonu časovač na deset minut",
                None,
                None,
            ),
            ("za hodinu nastav v telefonu časovač", None, None),
            (
                "nastav v telefonu časovač na deset minut pusť hudbu",
                None,
                None,
            ),
            // Povel může stát i za dobou.
            (
                "na deset minut nastav v telefonu časovač",
                timer(600),
                timer(600),
            ),
            (
                "v telefonu mi na pět minut spusť časovač",
                timer(300),
                timer(300),
            ),
            (
                "časovač na deset minut v telefonu prosím nastav",
                timer(600),
                timer(600),
            ),
            ("na hodinu dvacet nastav v telefonu časovač", None, None),
            (
                "nastav v telefonu časovač na deset minut na vajíčka",
                timer(600),
                timer(600),
            ),
            ("nastav časovač na deset minut", None, None),
            ("kolik zbývá na časovači v telefonu", None, None),
            ("zruš budík v telefonu", alarms(), alarms()),
            ("ukaž mi budíky v telefonu", alarms(), alarms()),
            ("zruš budík", None, None),
            (
                "zruš časovač v telefonu",
                Some(ClockWish::NoCancel),
                Some(ClockWish::NoCancel),
            ),
            ("zruš časovač", None, None),
            ("spusť stopky v telefonu", None, None),
            ("ukaž stopky v telefonu", None, None),
            ("nenastavuj v telefonu budík na sedm", None, None),
            ("ukaž mi v telefonu, jak nastavit budík", None, None),
            ("nastav v telefonu budík na sedm a ztlum zvuk", None, None),
            // Od 4. ledna: Hodiny by začaly hned zítra.
            (
                "nastav v telefonu budík od 4. ledna každý den na sedm",
                None,
                None,
            ),
        ] {
            assert_eq!(clock(text, false, now()), computer, "{text}");
            assert_eq!(clock(text, true, now()), phone, "{text}");
        }
        for text in ["spusť stopky v telefonu", "ukaž stopky v telefonu"] {
            assert_eq!(wanted(text, false), None, "{text}");
        }
        assert_eq!(wanted("pusť stopky", true), None);
        // Časovač s dobou není písnička ani aplikace, i když mu Hodiny nerozumějí.
        for text in [
            "pusť v telefonu časovač na hodinu a čtvrt",
            "spusť v telefonu časovač na hodinu 30",
        ] {
            assert_eq!(wanted(text, false), None, "{text}");
        }
        let app = Some(Open::App("časovač".into()));
        assert_eq!(wanted("otevři v telefonu časovač", false), app);
    }

    #[test]
    fn the_computer_stays_the_computer_in_english() {
        for text in ["play Queen on the computer", "play Queen on my computer"] {
            assert_eq!(wanted(text, true), None, "{text}");
        }
        assert!(wanted("play Queen on my phone", true).is_some());
    }

    /// Hodiny znají jen hodinu a minutu. Zaokrouhlený dolů by zazněl až zítra.
    #[test]
    fn alarm_in_a_while_does_not_slip_to_tomorrow() {
        let at = |text: &str| clock(text, true, Now::parse("2026-12-23 10:00:45").unwrap());
        let alarm = |hour, minute| {
            Some(ClockWish::Open(Open::Alarm {
                hour,
                minute,
                days: 0,
                label: "budíček".into(),
            }))
        };
        assert_eq!(at("vzbuď mě za deset sekund"), alarm(10, 1));
        assert_eq!(at("vzbuď mě za dvacet minut"), alarm(10, 21));
        assert!(matches!(
            at("vzbuď mě za 24 hodin"),
            Some(ClockWish::Later { .. })
        ));
    }

    #[test]
    fn clock_message_counts_days_from_sunday() {
        let alarm = Open::Alarm {
            hour: 6,
            minute: 5,
            days: 0b100_0001,
            label: "vlak".into(),
        };
        assert_eq!(
            alarm.message(),
            json!({ "typ": "otevri", "co": "budik", "hodina": 6, "minuta": 5, "dny": [1, 7], "text": "vlak" })
        );
        assert_eq!(
            alarm.said(),
            "Budík v telefonu je nastavený: každou sobotu a neděli v 6:05."
        );
        assert_eq!(
            Open::Timer { seconds: 600 }.message(),
            json!({ "typ": "otevri", "co": "casovac", "sekund": 600 })
        );
        assert_eq!(
            Open::Alarms.message(),
            json!({ "typ": "otevri", "co": "budiky" })
        );
    }

    #[test]
    fn unconfirmed_wish_is_not_claimed() {
        let alarm = Open::Alarm {
            hour: 7,
            minute: 0,
            days: 0,
            label: String::new(),
        };
        let timer = Open::Timer { seconds: 600 };
        for (open, unsure, away) in [
            (
                &alarm,
                "Telefon mi to nepotvrdil. Podívejte se do něj, jestli je budík nastavený.",
                "Telefon není připojený, budík jsem nenastavila. Otevřete v něm Lunu a řekněte mi to znovu.",
            ),
            (
                &timer,
                "Telefon mi to nepotvrdil. Podívejte se do něj, jestli časovač běží.",
                "Telefon není připojený, časovač jsem nenastavila. Otevřete v něm Lunu a řekněte mi to znovu.",
            ),
            (
                &Open::Alarms,
                "Telefon mi to nepotvrdil.",
                "Telefon není připojený. Otevřete v něm Lunu a řekněte mi to znovu.",
            ),
        ] {
            assert_eq!(open.unsure(), unsure);
            assert_eq!(open.unreachable(), away);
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

    #[test]
    fn words_of_a_title_do_not_put_music_off() {
        for title in [
            "Before You Go",
            "See You Later",
            "Until I Found You",
            "Tomorrow Never Dies",
        ] {
            let play = Open::Play {
                what: title.into(),
                app: None,
            };
            assert_eq!(
                wanted(&format!("play {title}"), true),
                Some(play),
                "{title}"
            );
        }
        for text in [
            "open seznam.cz on my phone at ten",
            "don't play Before You Go on my phone",
        ] {
            assert_eq!(wanted(text, true), None, "{text}");
        }
    }

    #[test]
    fn words_of_an_english_query_do_not_put_the_search_off() {
        for query in [
            "what to do after a tick bite",
            "when does the post office open",
            "what to do before a flight",
        ] {
            assert_eq!(
                wanted(&format!("search the web on my phone for {query}"), true),
                Some(Open::Link(search_url(query))),
                "{query}"
            );
        }
    }

    #[test]
    fn phone_is_named_in_english() {
        for (text, rest, phone) in [
            ("open it on my phone", "open it", true),
            ("show it on the phone", "show it", true),
            ("play Queen on my computer", "play Queen", false),
        ] {
            assert_eq!(
                without_place(text),
                (rest.to_string(), Some(phone)),
                "{text}"
            );
        }
        for text in ["call about my phone", "on mobil nemá"] {
            assert_eq!(without_place(text).1, None, "{text}");
        }
    }
}
