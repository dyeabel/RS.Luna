//! Co uživatel o úkolu řekl: termín, opakování, důležitost, kategorie a projekt z obyčejné věty.
//!
//! „Poslat výkaz každý pátek, důležité, projekt Luna“. Vlastnost se pozná jen tam, kde nemůže být
//! součástí úkolu: za čárkou, nebo termín na začátku a na konci.

use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    matcher::normalize,
    reply::{self, Lang, Text},
    say,
    when::{self, Found},
    wording,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Vysoka,
    #[default]
    Bezna,
    Nizka,
}

impl Priority {
    pub const ALL: [Self; 3] = [Self::Vysoka, Self::Bezna, Self::Nizka];

    pub fn name(self) -> &'static str {
        match self {
            Self::Vysoka => Text("důležité", "important"),
            Self::Bezna => Text("běžné", "normal"),
            Self::Nizka => Text("nespěchá", "not urgent"),
        }
        .now()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Prace,
    #[default]
    Osobni,
    Domacnost,
    Finance,
    Zdravi,
    Nakupy,
}

impl Category {
    pub const ALL: [Self; 6] = [
        Self::Prace,
        Self::Osobni,
        Self::Domacnost,
        Self::Finance,
        Self::Zdravi,
        Self::Nakupy,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Prace => Text("práce", "work"),
            Self::Osobni => Text("osobní", "personal"),
            Self::Domacnost => Text("domácnost", "household"),
            Self::Finance => Text("finance", "finance"),
            Self::Zdravi => Text("zdraví", "health"),
            Self::Nakupy => Text("nákupy", "shopping"),
        }
        .now()
    }

    /// Jak se jí říká, vždy celé slovo.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word {
            "prace" | "praci" | "pracovni" | "pracovnich" => Self::Prace,
            "osobni" | "osobnich" | "soukrome" | "soukromi" | "soukromich" | "rodina"
            | "rodinne" | "rodinni" => Self::Osobni,
            "domacnost" | "domacnosti" | "domaci" | "domacich" | "doma" => Self::Domacnost,
            "finance" | "financi" | "financni" | "financnich" | "penize" => Self::Finance,
            "zdravi" | "zdravotni" | "zdravotnich" => Self::Zdravi,
            "nakup" | "nakupi" | "nakupni" | "nakupu" | "nakupnich" => Self::Nakupy,
            _ => return None,
        })
    }

    /// Začátky slov, která kategorii prozradí.
    fn stems(self) -> &'static [&'static str] {
        match self {
            Self::Prace => &[
                "schuzk",
                "klient",
                "zakaznik",
                "nabidk",
                "vikaz",
                "report",
                "prezentac",
                "porad",
                "koleg",
                "sef",
                "smlouv",
                "nasad",
                "server",
                "deploi",
                "release",
                "tiket",
                "ticket",
                "jira",
                "meeting",
                "dodavatel",
                "skolen",
                "zadan",
                "analiz",
                "dokumentac",
                "databaz",
                "aplikac",
                "commit",
                "github",
                "sprint",
                "teams",
            ],
            Self::Domacnost => &[
                "uklid", "uklidit", "vipra", "pradl", "vinest", "kos", "odpadk", "zahrad",
                "posekat", "umit", "umej", "nadob", "misk", "vismejc", "vitri", "oprav", "zarovk",
                "kvetin", "zalit", "zalej", "vana", "kuchin", "koupeln", "garaz", "strech",
            ],
            Self::Finance => &[
                "zaplat", "faktur", "najem", "ucetn", "dan", "danov", "bank", "splatk", "pojist",
                "uver", "hipotek", "prevest", "vratk", "sporen", "ucet",
            ],
            Self::Zdravi => &[
                "doktor",
                "lekar",
                "zubar",
                "lek",
                "leki",
                "recept",
                "ockov",
                "cvic",
                "posilov",
                "rehabilit",
                "prohlidk",
                "vitamin",
                "ocni",
                "nemocnic",
                "behat",
            ],
            Self::Nakupy => &["koup", "nakoup", "objedn", "dokoup", "sehn"],
            Self::Osobni => &[
                "narozenin",
                "darek",
                "mam",
                "tat",
                "babick",
                "rodic",
                "manzel",
                "det",
                "deti",
                "skolk",
                "kamarad",
                "dovolen",
                "vilet",
                "oslav",
            ],
        }
    }

    /// Podle slov úkolu. `known` jsou dřívější úkoly s kategorií, kterou potvrdil uživatel.
    pub fn guess(text: &str, known: &[(String, Self)]) -> Self {
        let words = normalize(text);
        // Krátký kmen musí sednout celý, „dan“ není „daniel“.
        let fits = |w: &str, stem: &str| {
            w == stem || (stem.len() >= 4 && w.starts_with(stem) && w.len() <= stem.len() + 5)
        };
        let score = |category: Self| {
            let stems = category.stems();
            let said = words
                .iter()
                .filter(|w| stems.iter().any(|s| fits(w, s)))
                .count();
            // Vlastní zařazení uživatele má větší váhu než seznam.
            let learned = known
                .iter()
                .filter(|(_, c)| *c == category)
                .flat_map(|(text, _)| normalize(text))
                .filter(|k| k.len() >= 5 && words.iter().any(|w| w.get(..5) == k.get(..5)))
                .count();
            said + 2 * learned
        };
        // Při shodě rozhoduje pořadí: „koupit dárek mámě“ je nákup, „zaplatit klientovi“ finance.
        let order = [
            Self::Finance,
            Self::Zdravi,
            Self::Nakupy,
            Self::Prace,
            Self::Domacnost,
            Self::Osobni,
        ];
        let best = order.into_iter().rev().max_by_key(|c| score(*c));
        best.filter(|c| score(*c) > 0).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Den,
    Pracovni,
    Tyden,
    Mesic,
    Rok,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Every {
    pub jednotka: Unit,
    /// Po kolika: každé dva týdny = 2.
    pub po: u32,
}

impl Every {
    /// První výskyt po dni `after`, když první byl `first`. Dny se počítají od roku 1970.
    pub fn next(self, first: i64, after: i64) -> i64 {
        let step = i64::from(self.po.max(1));
        let by_days = |step: i64| match after < first {
            true => first,
            false => first + ((after - first) / step + 1) * step,
        };
        match self.jednotka {
            Unit::Den => by_days(step),
            Unit::Tyden => by_days(7 * step),
            Unit::Pracovni => {
                let mut day = first.max(after + 1);
                while when::is_weekend(day * DAY) {
                    day += 1;
                }
                day
            }
            Unit::Mesic | Unit::Rok => {
                let months = step * if self.jednotka == Unit::Rok { 12 } else { 1 };
                let start = Now::from_stamp(first * DAY);
                // Vždy od prvního data, ať 31. ledna přes únor nesklouzne na 28.
                let nth = |n: i64| {
                    let month = i64::from(start.month) - 1 + n * months;
                    let year = i64::from(start.year) + month.div_euclid(12);
                    let month = month.rem_euclid(12) as u32 + 1;
                    let day = u32::from(start.day).min(Now::days_in(year, month));
                    Now::days(year, month, day)
                };
                (0..).map(nth).find(|day| *day > after).unwrap_or(first)
            }
        }
    }

    pub fn name(self) -> String {
        let [one, few, many] = match self.jednotka {
            Unit::Den => [
                Text("každý den", "every day"),
                Text("dny", "days"),
                Text("dní", "days"),
            ],
            Unit::Pracovni => return say!("každý pracovní den", "every weekday"),
            Unit::Tyden => [
                Text("každý týden", "every week"),
                Text("týdny", "weeks"),
                Text("týdnů", "weeks"),
            ],
            Unit::Mesic => [
                Text("každý měsíc", "every month"),
                Text("měsíce", "months"),
                Text("měsíců", "months"),
            ],
            Unit::Rok => [
                Text("každý rok", "every year"),
                Text("roky", "years"),
                Text("let", "years"),
            ],
        };
        match self.po {
            0 | 1 => one.now().into(),
            n @ 2..=4 => {
                let few = few.now();
                say!("každé {n} {few}", "every {n} {few}")
            }
            n => {
                let many = many.now();
                say!("každých {n} {many}", "every {n} {many}")
            }
        }
    }
}

/// Co se dá o úkolu říct.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Said {
    pub text: String,
    pub priority: Option<Priority>,
    pub category: Option<Category>,
    /// Den od roku 1970.
    pub due: Option<i64>,
    pub every: Option<Every>,
    /// Hodina, která zazněla spolu se dnem nebo opakováním. V názvu už není.
    pub hour: Option<(u8, u8)>,
    /// Zazněl konkrétní den, ne jen „každý měsíc“.
    pub dated: bool,
    pub project: Option<String>,
}

pub fn today(now: Now) -> i64 {
    now.stamp().div_euclid(DAY)
}

fn priority(segment: &str) -> Option<Priority> {
    let words = normalize(segment);
    let main: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| {
            ![
                "priorita",
                "prioritu",
                "prioritou",
                "s",
                "hodne",
                "velmi",
                "moc",
                "je",
                "to",
                "na",
                "jako",
            ]
            .contains(w)
        })
        .collect();
    let [word] = main[..] else { return None };
    let is = |stems: &[&str]| stems.iter().any(|s| word.starts_with(s));
    if is(&[
        "dulezit", "urgent", "nalehav", "visok", "nejvis", "spech", "cerven",
    ]) {
        Some(Priority::Vysoka)
    } else if is(&["nizk", "nejniz", "nedulezit", "nespech"])
        // Celé slovo, „sedačka“ barva není.
        || ["seda", "sedi", "sede", "sedou"].contains(&word)
    {
        Some(Priority::Nizka)
    } else if is(&["bezn", "normaln", "stredn", "obicejn"]) {
        Some(Priority::Bezna)
    } else {
        None
    }
}

/// Barva nebo „střední“, u které nezaznělo, že jde o prioritu.
fn is_bare_color(segment: &str) -> bool {
    let words = normalize(segment);
    let colored = |w: &String| ["cerven", "sed", "stredn"].iter().any(|c| w.starts_with(c));
    let said = |w: &String| w.starts_with("priorit") || w.starts_with("barv");
    words.iter().any(colored) && !words.iter().any(said)
}

fn category(segment: &str) -> Option<Category> {
    let words = normalize(segment);
    let mut main = words
        .iter()
        .filter(|w| !["kategorie", "kategorii", "do", "je", "to", "na"].contains(&w.as_str()));
    let found = Category::named(main.next()?)?;
    main.next().is_none().then_some(found)
}

/// „projekt Luna“, „k projektu Luna“
fn project(segment: &str) -> Option<String> {
    let raw: Vec<&str> = segment.split_whitespace().collect();
    let at = raw.iter().position(|w| {
        normalize(w)
            .first()
            .is_some_and(|w| ["projekt", "projektu", "projektem"].contains(&w.as_str()))
    })?;
    let lead = raw[..at]
        .iter()
        .all(|w| ["k", "do", "v", "pro", "u", "na", "z"].contains(&w.to_lowercase().as_str()));
    let name = raw[at + 1..].join(" ");
    let name = name.trim_matches(['„', '“', '"', '.', ' ']);
    (lead && !name.is_empty() && raw.len() - at <= 6).then(|| name.to_string())
}

/// Opakování a den, na který připadne poprvé.
fn every(words: &[String], now: Now) -> Option<(Every, i64)> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let day = today(now);
    let one = |unit| {
        let every = Every {
            jednotka: unit,
            po: 1,
        };
        // Pracovní den může být až pondělí.
        Some((
            every,
            if unit == Unit::Pracovni {
                every.next(day, day - 1)
            } else {
                day
            },
        ))
    };
    match words[..] {
        ["denne"] => return one(Unit::Den),
        ["tidne"] => return one(Unit::Tyden),
        ["mesicne"] => return one(Unit::Mesic),
        ["rocne"] => return one(Unit::Rok),
        ["ob", "den"] => {
            let every = Every {
                jednotka: Unit::Den,
                po: 2,
            };
            return Some((every, day));
        }
        _ => {}
    }
    let (first, rest) = words.split_first()?;
    if !first.starts_with("kazd") {
        return None;
    }
    let unit = |w: &str| {
        Some(match w {
            "den" | "dni" | "dnu" => Unit::Den,
            "tiden" | "tidni" | "tidnu" => Unit::Tyden,
            "mesic" | "mesice" | "mesicu" => Unit::Mesic,
            "rok" | "roki" | "let" => Unit::Rok,
            _ => return None,
        })
    };
    match rest[..] {
        ["pracovni" | "vsedni", "den"] => one(Unit::Pracovni),
        [w] if unit(w).is_some() => one(unit(w)?),
        [n, w] if unit(w).is_some() => {
            let po = match n {
                "druhi" => 2,
                "treti" => 3,
                "ctvrti" => 4,
                _ => n.parse().ok().filter(|n| (1..=60).contains(n))?,
            };
            let jednotka = unit(w)?;
            Some((Every { jednotka, po }, day))
        }
        // „Každý pátek“, „každého patnáctého“
        _ => {
            let named = rest.join(" ");
            let first = date_of(&named, now)?;
            let month = !is_weekday(rest[0]);
            let jednotka = if month { Unit::Mesic } else { Unit::Tyden };
            Some((Every { jednotka, po: 1 }, first))
        }
    }
}

fn is_weekday(word: &str) -> bool {
    [
        "pondeli", "uteri", "stredu", "ctvrtek", "patek", "sobotu", "nedeli",
    ]
    .contains(&word)
}

/// Den, jen když mu patří všechna slova.
// jen česky: slova, podle kterých se čte
fn date_of(words: &str, now: Now) -> Option<i64> {
    let tokens = normalize(words);
    let tokens: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let day = today(now);
    let until = tokens.first() == Some(&"do");
    let rest = &tokens[usize::from(until)..];
    let year = i64::from(now.year);
    match rest[..] {
        [] => return None,
        ["konce", "tidne"] => return Some(day + (7 - i64::from(now.weekday)) % 7),
        ["tidne"] if until => return Some(day + 7),
        ["konce", "mesice"] => {
            let month = u32::from(now.month);
            return Some(Now::days(year, month, Now::days_in(year, month)));
        }
        ["konce", "roku"] => return Some(Now::days(year, 12, 31)),
        // „Do konce března“: letošního, a když už byl, dalšího.
        ["konce", named] if crate::when::MONTHS.contains(&named) => {
            let month = crate::when::MONTHS.iter().position(|m| *m == named)? as u32 + 1;
            let end = |year| Now::days(year, month, Now::days_in(year, month));
            return Some(
                Some(end(year))
                    .filter(|d| *d >= day)
                    .unwrap_or(end(year + 1)),
            );
        }
        ["vanoc"] => {
            let this = Now::days(year, 12, 24);
            return Some(if this >= day {
                this
            } else {
                Now::days(year + 1, 12, 24)
            });
        }
        _ => {}
    }
    // Část dne ani „v osm“ do termínu nepatří, ta slova v úkolu zůstanou.
    if tokens.iter().any(|t| {
        [
            "rano",
            "zrana",
            "dopoledne",
            "poledne",
            "odpoledne",
            "vecer",
            "navecer",
            "noci",
            "pulnoci",
            "pulnoc",
            "podvecer",
        ]
        .contains(t)
    }) {
        return None;
    }
    let raw: Vec<&str> = words.split_whitespace().skip(usize::from(until)).collect();
    let phrase: Vec<String> = raw
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let weekday = match normalize(w).first().map(String::as_str) {
                Some("pondeli" | "pondelka" | "pondelku" | "pondelek") => "pondělí",
                Some("uteri" | "uterka" | "uterku" | "uterek") => "úterý",
                Some("stredi" | "stredu") => "středu",
                Some("ctvrtka" | "ctvrtku" | "ctvrtek") => "čtvrtek",
                Some("patku" | "patek") => "pátek",
                Some("soboti" | "sobotu") => "sobotu",
                Some("nedele" | "nedeli") => "neděli",
                Some("dneska") if until => return "dnes".into(),
                Some("zitrka" | "zitrejska") => return "zítra".into(),
                _ => return w.to_string(),
            };
            match i {
                0 => format!("v {weekday}"),
                _ => weekday.into(),
            }
        })
        .collect();
    let (found, left) = when::find(&format!("{} ve 23:59", phrase.join(" ")), now, false);
    match found {
        Found::At(w) if left.is_empty() && w.repeat == when::Repeat::Jednou => {
            Some(w.at.div_euclid(DAY))
        }
        _ => None,
    }
}

enum Time {
    Day(i64),
    /// Opakování, první den a jestli ten den zazněl.
    Repeating(Every, i64, bool),
}

/// `before` je slovo před úsekem, podle něj se pozná „konce tydne“ bez diakritiky.
fn time(segment: &str, before: &str, now: Now) -> Option<Time> {
    let words = normalize(segment);
    if words == ["tidne"] && !when::is_weekly(segment, &normalize(before).concat()) {
        return None;
    }
    if let Some((e, first)) = every(&words, now) {
        // „Každý pátek“ den říká, „každý druhý týden“ ne.
        let named = words.len() > 1 && date_of(&words[1..].join(" "), now).is_some();
        return Some(Time::Repeating(e, first, named));
    }
    date_of(segment, now).map(Time::Day)
}

/// Hodina, které patří všechna slova: „v osm“, „ráno v půl osmé“.
fn clock(words: &str, now: Now) -> Option<(u8, u8)> {
    // „Zdražit o 10 %“ je částka.
    let plain = normalize(words);
    let amount = plain.first().is_some_and(|w| w == "o")
        && plain
            .get(1)
            .is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    if amount && !words.contains(':') {
        return None;
    }
    let said = when::details(words, now, false);
    if said.clock.is_none() || !said.rest.is_empty() || said.day.is_some() {
        return None;
    }
    // Se dnem je „ve dvě“ odpoledne, bez něj by rozhodla nejbližší taková hodina.
    let tomorrow = format!("zítra {words}"); // jen česky: čtení času
    match when::find(&tomorrow, now, false).0 {
        Found::At(w) if w.repeat == when::Repeat::Jednou => {
            let at = Now::from_stamp(w.at);
            Some((at.hour as u8, at.minute as u8))
        }
        _ => None,
    }
}

/// Den nebo opakování i s hodinou: „každé pondělí v osm“, „zítra v osm“.
fn time_with_clock(segment: &str, before: &str, now: Now) -> Option<(Time, (u8, u8))> {
    let words: Vec<&str> = segment.split_whitespace().collect();
    // Hodina stojí před dnem, nebo za ním.
    (1..words.len()).find_map(|cut| {
        let (first, second) = (words[..cut].join(" "), words[cut..].join(" "));
        let day_first = || Some((time(&first, before, now)?, clock(&second, now)?));
        let clock_first = || {
            let hour = clock(&first, now)?;
            Some((time(&second, words[cut - 1], now)?, hour))
        };
        day_first().or_else(clock_first)
    })
}

impl Said {
    fn set_time(&mut self, time: Time) {
        match time {
            Time::Day(day) => {
                self.due = Some(day);
                self.dated = true;
            }
            Time::Repeating(e, first, named) => {
                self.every = Some(e);
                self.due.get_or_insert(first);
                self.dated |= named;
            }
        }
    }

    /// Přečte jednu vlastnost. `false`, když to žádná není.
    pub fn property(&mut self, segment: &str, now: Now) -> bool {
        let trimmed = segment.trim().trim_end_matches(['.', '!', '?']);
        let plain = ["termín", "termin", "barva"] // jen česky: slova, podle kterých se čte
            .iter()
            .find_map(|p| trimmed.strip_prefix(p))
            .unwrap_or(trimmed)
            .trim();
        if let Some(p) = priority(plain) {
            self.priority = Some(p);
        } else if let Some(c) = category(plain) {
            self.category = Some(c);
        } else if let Some(name) = project(plain) {
            self.project = Some(name);
        } else if let Some(t) = time(plain, "", now) {
            self.set_time(t);
        } else {
            return false;
        }
        true
    }

    /// Vezme si termín nebo opakování i s hodinou. Samotnou hodinu jen k tomu, co už zaznělo,
    /// jinak zůstane v názvu: „zavolat v osm“.
    fn take_time(&mut self, segment: &str, before: &str, now: Now) -> bool {
        if let Some(t) = time(segment, before, now) {
            self.set_time(t);
        } else if let Some((t, hour)) = time_with_clock(segment, before, now) {
            self.set_time(t);
            self.hour = Some(hour);
        } else if (self.dated || self.every.is_some())
            && self.hour.is_none()
            // Ani „2 hodiny“ za „o“ nejsou hodina.
            && (normalize(before).concat() != "o" || segment.contains(':'))
            && let Some(hour) = clock(segment, now)
        {
            self.hour = Some(hour);
        } else {
            return false;
        }
        true
    }

    /// Termín, opakování a projekt na začátku nebo na konci věty.
    fn strip_ends(&mut self, now: Now) {
        for _ in 0..4 {
            let raw: Vec<String> = self.text.split_whitespace().map(String::from).collect();
            let most = raw.len().saturating_sub(1).min(8);
            let mut found = None;
            for len in (1..=most).rev() {
                let cut = raw.len() - len;
                let tail = raw[cut..].join(" ");
                // Den bez předložky bývá jméno: „přečíst knihu Pátek“.
                let bare = len == 1 && is_weekday(&normalize(&tail).concat());
                if !bare && self.take_time(&tail, &raw[cut - 1], now) {
                    found = Some(raw[..cut].join(" "));
                    break;
                }
                // „…k projektu Luna“; bez předložky je to spíš předmět úkolu.
                let named = normalize(&raw[cut]).len() == 1
                    && ["k", "do", "v", "pro"].contains(&raw[cut].to_lowercase().as_str())
                    && raw
                        .get(cut + 1)
                        .is_some_and(|w| w.to_lowercase().starts_with("projekt"));
                if named && let Some(name) = project(&tail) {
                    self.project = Some(name);
                    found = Some(raw[..cut].join(" "));
                    break;
                }
                let head = raw[..len].join(" ");
                if self.take_time(&head, "", now) {
                    found = Some(raw[len..].join(" "));
                    break;
                }
            }
            match found {
                Some(text) => self.text = text,
                None => return,
            }
        }
    }
}

pub fn read(text: &str, now: Now) -> Said {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_end_matches(['.', '!', ' ']);
    let mut said = Said::default();
    let mut kept: Vec<&str> = Vec::new();
    for (i, segment) in text.split(", ").enumerate() {
        // „Koupit víno, červené“ o prioritě nemluví.
        let detail = is_bare_color(segment);
        if i == 0 || detail || !(said.property(segment, now) || said.take_time(segment, "", now)) {
            kept.push(segment.trim());
        }
    }
    said.text = kept.join(", ");
    said.strip_ends(now);
    said.text = said.text.trim_matches([',', ' ', ':']).to_string();
    if said.every.is_some() {
        said.text = variables(&said.text);
    }
    said
}

/// „Každé pondělí a středu“: úkol se umí opakovat jen v jeden den v týdnu.
pub fn has_more_days(text: &str, now: Now) -> bool {
    let found = when::find(text, now, false).0;
    matches!(found, Found::At(w) if matches!(w.repeat, when::Repeat::Dny(_)))
}

/// Je úsek jen vlastnost? Samotný „nákup“ ne, tak se může úkol i jmenovat.
pub fn is_property(segment: &str, now: Now) -> bool {
    let mut said = Said::default();
    (said.property(segment, now) || said.take_time(segment, "", now))
        && Category::named(&normalize(segment).concat()).is_none()
}

/// Doplní termín, který ve větě `heard` zazněl a model ho z úkolu vypustil.
pub fn with_date(text: &str, heard: &str, now: Now) -> String {
    let said = read(text, now);
    if said.due.is_some() || said.every.is_some() {
        return text.into();
    }
    let words: Vec<&str> = heard
        .split_whitespace()
        .map(|w| w.trim_matches([',', '.', '!', '?']))
        .collect();
    for len in (1..=words.len().min(5)).rev() {
        for (i, part) in words.windows(len).enumerate() {
            let part = part.join(" ");
            let before = if i == 0 { "" } else { words[i - 1] };
            // Samotný „pátek“ může být jméno.
            let bare = len == 1 && is_weekday(&normalize(&part).concat());
            if !bare && time(&part, before, now).is_some() {
                return format!("{text}, {part}");
            }
        }
    }
    text.into()
}

/// U opakovaného úkolu se „minulý měsíc“ pokaždé dopíše podle termínu, „střídavě A a B“ se střídá.
// jen česky: slova, podle kterých se čte
fn variables(text: &str) -> String {
    let mut text = text.to_string();
    if let Some((what, who)) = text.split_once(" střídavě ") {
        let who: Vec<&str> = who
            .split(", ")
            .flat_map(|w| w.split(" a "))
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .collect();
        if who.len() >= 2 {
            text = format!("{what} {{{}}}", who.join("|"));
        }
    }
    for name in ["minulý měsíc", "tento měsíc", "minulý týden", "tento týden"] {
        if !text.contains(&format!("{{{name}}}")) {
            text = text.replace(name, &format!("{{{name}}}"));
        }
    }
    text
}

// jen česky: obsah úkolu, který uživatel zapsal česky
const MONTHS: [&str; 12] = [
    "leden",
    "únor",
    "březen",
    "duben",
    "květen",
    "červen",
    "červenec",
    "srpen",
    "září",
    "říjen",
    "listopad",
    "prosinec",
];

/// Číslo týdne podle ISO: první je ten se 4. lednem.
fn week(day: i64) -> i64 {
    let monday = |day: i64| day - (day + 3).rem_euclid(7);
    let thursday = Now::from_stamp((monday(day) + 3) * DAY);
    (monday(day) - monday(Now::days(thursday.year.into(), 1, 4))) / 7 + 1
}

/// Doplní proměnné: {datum}, {den}, {týden}, {měsíc}, {minulý měsíc}, {rok}, {pořadí}, {A|B}.
// jen česky: obsah úkolu, který uživatel zapsal česky
pub fn expand(text: &str, day: i64, turn: u32) -> String {
    let at = Now::from_stamp(day * DAY);
    let month = |back: usize| MONTHS[(usize::from(at.month) + 11 - back) % 12];
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out += before;
        let Some((name, after)) = after.split_once('}') else {
            out.push('{');
            rest = after;
            continue;
        };
        out += &match name.to_lowercase().as_str() {
            "datum" => reply::within(Lang::Cs, || at.day_and_month()),
            "den" => {
                let date = reply::within(Lang::Cs, || at.date());
                date.split(' ').next().unwrap_or_default().into()
            }
            "týden" | "tento týden" => format!("{}. týden", week(day)),
            "minulý týden" => format!("{}. týden", week(day - 7)),
            "měsíc" | "tento měsíc" => month(0).into(),
            "minulý měsíc" => month(1).into(),
            "rok" => at.year.to_string(),
            "pořadí" => (turn + 1).to_string(),
            _ if name.contains('|') => {
                let all: Vec<&str> = name.split('|').collect();
                all[turn as usize % all.len()].trim().to_string()
            }
            _ => format!("{{{name}}}"),
        };
        rest = after;
    }
    out + rest
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Today,
    Week,
    Late,
    /// Bez termínu.
    Never,
}

/// Které úkoly ukázat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub category: Option<Category>,
    pub priority: Option<Priority>,
    pub due: Option<Due>,
    /// Jen úkoly na tenhle den od roku 1970.
    pub day: Option<i64>,
    pub project: Option<String>,
    pub files: bool,
    pub repeating: bool,
    /// Slova z textu úkolu.
    pub words: String,
}

impl Filter {
    /// „Jaké mám důležité pracovní úkoly na dnes“. `None`, když ve větě zbylo něco neznámého.
    pub fn read(text: &str) -> Option<Self> {
        let raw: Vec<&str> = text.split_whitespace().collect();
        let mut filter = Self::default();
        let mut cut = raw.len();
        if let Some(at) = raw.iter().position(|w| {
            normalize(w)
                .first()
                .is_some_and(|w| w.starts_with("projekt"))
        }) {
            filter.project = Some(project(&raw[at..].join(" "))?);
            cut = at;
            while cut > 0 && ["k", "v", "u", "na", "z", "pro", "do"].contains(&raw[cut - 1]) {
                cut -= 1;
            }
        }
        let mut said = raw[..cut].join(" ");
        let now = Now::local();
        if let Some((Some(day), rest)) = wording::day_asked(&said, now) {
            // Dnešek má vlastní výběr i s tím, co je po termínu, ať zazní jakkoli.
            if day == today(now) {
                filter.due = Some(Due::Today);
            } else if rest.iter().any(|w| w == "do") {
                // „Do pátku“ jsou i dřívější.
                return None;
            } else {
                filter.day = Some(day);
            }
            said = rest.join(" ");
        }
        let joined = normalize(&said);
        let mut words = joined.iter().map(String::as_str).peekable();
        while let Some(w) = words.next() {
            let next = words.peek().copied().unwrap_or_default();
            match w {
                "po" if next.starts_with("termin") => {
                    words.next();
                    filter.due = Some(Due::Late);
                }
                "bez" if next.starts_with("termin") => {
                    words.next();
                    filter.due = Some(Due::Never);
                }
                "prosle" | "zpozdene" | "opozdene" => filter.due = Some(Due::Late),
                "dnes" | "dneska" | "dnesni" | "dnesek" => filter.due = Some(Due::Today),
                "tento" | "tenhle" | "tiden" | "tidnu" | "tohoto" => filter.due = Some(Due::Week),
                "s" if next.starts_with("priloh") => {
                    words.next();
                    filter.files = true;
                }
                _ if wording::is_repeating(w) => filter.repeating = true,
                _ if w.starts_with("priorit") => {}
                _ if priority(w).is_some() && w != "s" => filter.priority = priority(w),
                _ if Category::named(w).is_some() => filter.category = Category::named(w),
                _ if w.starts_with("ukol") => {}
                "jake" | "ktere" | "co" | "mam" | "mi" | "precti" | "ukaz" | "vipis" | "rekni"
                | "seznam" | "na" | "do" | "v" | "z" | "s" | "za" | "vsechni" | "moje" | "luno"
                | "jen" | "jeste" | "me" | "jsou" | "kategorie" | "prosim" | "a" | "si" => {}
                _ => return None,
            }
        }
        Some(filter)
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Středa 23. prosince 2026
    fn now() -> Now {
        Now::parse("2026-12-23 10:00").unwrap()
    }

    fn day(text: &str) -> i64 {
        today(Now::parse(&format!("{text} 00:00")).unwrap())
    }

    #[test]
    fn every_day_of_the_week_can_be_a_deadline() {
        let now = Now::parse("2026-12-20 12:00").unwrap();
        for (said, due) in [
            ("do pondělka", "2026-12-21"),
            ("do pondělí", "2026-12-21"),
            ("do úterka", "2026-12-22"),
            ("do úterý", "2026-12-22"),
            ("do středy", "2026-12-23"),
            ("do čtvrtka", "2026-12-24"),
            ("do pátku", "2026-12-25"),
            ("do soboty", "2026-12-26"),
        ] {
            let read = read(&format!("zaplatit nájem {said}"), now);
            assert_eq!(read.text, "zaplatit nájem", "{said}");
            assert_eq!(read.due, Some(day(due)), "{said}");
        }
    }

    #[test]
    fn properties_are_read_from_plain_words() {
        for (said, text, due) in [
            ("zavolat účetní", "zavolat účetní", None),
            (
                "zavolat účetní do pátku",
                "zavolat účetní",
                Some("2026-12-25"),
            ),
            ("zítra koupit mléko", "koupit mléko", Some("2026-12-24")),
            (
                "odevzdat zprávu do středy",
                "odevzdat zprávu",
                Some("2026-12-23"),
            ),
            (
                "poslat přání do 5. ledna",
                "poslat přání",
                Some("2027-01-05"),
            ),
            ("uklidit do konce týdne", "uklidit", Some("2026-12-27")),
            ("uzávěrka do konce měsíce", "uzávěrka", Some("2026-12-31")),
            ("web do konce března", "web", Some("2027-03-31")),
            ("web do konce prosince", "web", Some("2026-12-31")),
            (
                "vrátit knihy za tři dny",
                "vrátit knihy",
                Some("2026-12-26"),
            ),
            // Tohle termín není.
            ("koupit 8 rohlíků", "koupit 8 rohlíků", None),
            ("uvařit večer polévku", "uvařit večer polévku", None),
            ("zavolat v osm", "zavolat v osm", None),
            ("přečíst knihu Pátek", "přečíst knihu Pátek", None),
            (
                "koupit mléko, chleba a máslo",
                "koupit mléko, chleba a máslo",
                None,
            ),
        ] {
            let read = read(said, now());
            assert_eq!(read.text, text, "{said}");
            assert_eq!(read.due, due.map(day), "{said}");
        }
        let all = read(
            "Poslat nabídku do pondělí k projektu Luna, důležité, kategorie práce.",
            now(),
        );
        assert_eq!(all.text, "Poslat nabídku");
        assert_eq!(all.due, Some(day("2026-12-28")));
        assert_eq!(all.project.as_deref(), Some("Luna"));
        assert_eq!(all.priority, Some(Priority::Vysoka));
        assert_eq!(all.category, Some(Category::Prace));
        let low = read("protřídit fotky, nespěchá, osobní", now());
        assert_eq!(low.priority, Some(Priority::Nizka));
        assert_eq!(low.category, Some(Category::Osobni));
    }

    #[test]
    fn last_week_is_not_weekly() {
        for (text, every) in [
            ("projít poznámky z minulého týdne", false),
            ("projít poznámky z minuleho tydne", false),
            ("uklidit garáž týdně", true),
            ("uklidit garaz tydne", true),
        ] {
            assert_eq!(read(text, now()).every.is_some(), every, "{text}");
            assert_eq!(
                with_date("projít", text, now()) != "projít",
                every,
                "{text}"
            );
        }
    }

    #[test]
    fn repeating_tasks_have_their_days() {
        for (said, name, first, then) in [
            (
                "zalít kytky každý pátek",
                "každý týden",
                "2026-12-25",
                "2027-01-01",
            ),
            ("každý den cvičit", "každý den", "2026-12-23", "2026-12-24"),
            (
                "nájem každého patnáctého",
                "každý měsíc",
                "2027-01-15",
                "2027-02-15",
            ),
            (
                "výkaz každý pracovní den",
                "každý pracovní den",
                "2026-12-23",
                "2026-12-24",
            ),
            (
                "vynést koš každé dva týdny",
                "každé 2 týdny",
                "2026-12-23",
                "2027-01-06",
            ),
            (
                "zaplatit daň ročně",
                "každý rok",
                "2026-12-23",
                "2027-12-23",
            ),
        ] {
            let read = read(said, now());
            let every = read.every.unwrap_or_else(|| panic!("{said}"));
            assert_eq!(every.name(), name, "{said}");
            let due = read.due.unwrap();
            assert_eq!(due, day(first), "{said}");
            assert_eq!(every.next(due, due), day(then), "{said}");
        }
        // Konec měsíce nesklouzne na 28.
        let monthly = Every {
            jednotka: Unit::Mesic,
            po: 1,
        };
        let first = day("2027-01-31");
        assert_eq!(monthly.next(first, first), day("2027-02-28"));
        assert_eq!(monthly.next(first, day("2027-02-28")), day("2027-03-31"));
    }

    #[test]
    fn variables_change_every_time() {
        let task = read("poslat fakturu za minulý měsíc každého prvního", now());
        assert_eq!(task.text, "poslat fakturu za {minulý měsíc}");
        assert_eq!(
            expand(&task.text, task.due.unwrap(), 0),
            "poslat fakturu za prosinec"
        );
        let chores = read("každý týden vynést koš střídavě Petr, Jana a Eva", now());
        let who: Vec<String> = (0..4).map(|n| expand(&chores.text, 0, n)).collect();
        assert_eq!(
            who,
            [
                "vynést koš Petr",
                "vynést koš Jana",
                "vynést koš Eva",
                "vynést koš Petr"
            ]
        );
        assert_eq!(
            expand("{týden}, {pořadí}. {neznámé", day("2027-01-01"), 4),
            "53. týden, 5. {neznámé"
        );
        assert_eq!(
            expand("{den} {datum} {rok}", day("2026-12-25"), 0),
            "pátek 25. prosince 2026"
        );
        // Bez opakování zůstanou slova, jak zazněla.
        assert_eq!(
            read("projít minulý měsíc", now()).text,
            "projít minulý měsíc"
        );
    }

    #[test]
    fn category_is_guessed_and_learned() {
        for (text, category) in [
            ("poslat klientovi nabídku", Category::Prace),
            ("zaplatit nájem", Category::Finance),
            ("koupit mléko", Category::Nakupy),
            ("objednat se k zubaři", Category::Zdravi),
            ("vynést odpadky", Category::Domacnost),
            ("popřát mámě k narozeninám", Category::Osobni),
            ("něco úplně jiného", Category::Osobni),
        ] {
            assert_eq!(Category::guess(text, &[]), category, "{text}");
        }
        let known = [("připravit scénář hry".to_string(), Category::Prace)];
        assert_eq!(Category::guess("dopsat scénář", &known), Category::Prace);
    }

    #[test]
    fn filters_are_read_or_left_to_the_model() {
        let read = |text| Filter::read(text).unwrap();
        let work = read("jaké mám důležité pracovní úkoly na dnes");
        assert_eq!(work.category, Some(Category::Prace));
        assert_eq!(work.priority, Some(Priority::Vysoka));
        assert_eq!(work.due, Some(Due::Today));
        assert_eq!(read("úkoly po termínu").due, Some(Due::Late));
        assert_eq!(
            read("jaké mám úkoly k projektu Nový web")
                .project
                .as_deref(),
            Some("Nový web")
        );
        assert!(read("opakované úkoly s přílohou").files);
        assert!(read("pravidelné úkoly").repeating);
        assert!(read("jaké mám úkoly").is_empty());
        assert_eq!(Filter::read("jaké úkoly mi dal Petr"), None);
    }

    #[test]
    fn lost_deadline_is_put_back() {
        for (text, heard, expected) in [
            (
                "koupit dárek",
                "musím ještě koupit dárek do soboty, dej to do úkolů",
                "koupit dárek, do soboty",
            ),
            (
                "zaplatit nájem",
                "hoď do úkolů každý měsíc zaplatit nájem",
                "zaplatit nájem, každý měsíc",
            ),
            (
                "umýt auto, pátek",
                "do pátku umýt auto, dej to do úkolů",
                "umýt auto, pátek",
            ),
            ("umýt auto", "hoď mi do úkolů umýt auto", "umýt auto"),
            (
                "přečíst knihu Pátek",
                "dej do úkolů přečíst knihu Pátek",
                "přečíst knihu Pátek",
            ),
        ] {
            assert_eq!(with_date(text, heard, now()), expected);
        }
        for day in ["pátek", "středa", "sobota", "neděle", "zítra"] {
            assert!(
                read(&format!("umýt auto, {day}"), now()).due.is_some(),
                "{day}"
            );
        }
    }
}
