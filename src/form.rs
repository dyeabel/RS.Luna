//! Jádro krátkého formuláře: pole, vyplnění hlasem a tajné údaje, které do něj nepatří.

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow, bail, ensure};

use crate::{
    agenda::{self, Timing},
    clock::{DAY, Now},
    matcher::normalize,
    router::Router,
    screen::is_card_or_account,
    terminal, when,
};

pub const SECRET: crate::reply::Text = crate::reply::Text(
    "Hesla, čísla karet a klíče do formuláře nepatří. Zadejte je v mém \
                          nastavení nebo přímo v té aplikaci.",
    "Passwords, card numbers and keys do not belong in a form. Enter them in my settings.",
);
const PROMPT: &str = include_str!("../model/formular.txt");
const MOST_FIELDS: usize = 6;
/// Po této době formulář neplatí.
const LASTS: Duration = Duration::from_secs(600);
const BAD_TIME: crate::reply::Text =
    crate::reply::Text("Tomu času nerozumím.", "I do not understand that time.");
const BAD_NUMBER: crate::reply::Text =
    crate::reply::Text("Tomu číslu nerozumím.", "I do not understand that number.");
const BAD_CHOICE: crate::reply::Text = crate::reply::Text(
    "Takovou možnost tu nemám.",
    "I do not have that option here.",
);

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Text,
    Number,
    When,
    Choice(Vec<String>),
    YesNo,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    /// `length` v sekundách, jen když zazněla: „od devíti do jedenácti“, „na dvě hodiny“.
    When {
        at: i64,
        timed: bool,
        length: Option<i64>,
    },
    Choice(usize),
    Yes(bool),
}

#[derive(Clone, PartialEq)]
pub struct Field {
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub required: bool,
    pub value: Option<Value>,
}

/// Bez hodnoty, ať se obsah polí nedostane do logu.
impl fmt::Debug for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Field")
            .field("key", &self.key)
            .field("kind", &self.kind)
            .field("filled", &self.value.is_some())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub id: u64,
    pub title: String,
    pub fields: Vec<Field>,
    created: Instant,
    /// Smí být čas v poli „Kdy“ i v minulosti?
    past: bool,
}

/// Co formulář ve větě slyšel.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// Názvy vyplněných polí.
    Filled(Vec<String>),
    Submit,
    Close,
    Secret,
    Nothing,
}

fn plain(word: &str) -> String {
    normalize(word).concat()
}

/// Ptá se název nebo klíč pole na heslo, číslo karty nebo klíč?
pub fn is_secret_name(name: &str) -> bool {
    // „accessToken“ a „APIKey“ se dělí i podle velikosti písmen.
    let chars: Vec<char> = name.chars().collect();
    let mut split = String::new();
    for (i, c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).map(|i| chars[i]);
        let after_is_small = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
        if c.is_uppercase()
            && before.is_some_and(|b| b.is_lowercase() || b.is_uppercase() && after_is_small)
        {
            split.push(' ');
        }
        split.push(*c);
    }
    let words = normalize(&split);
    // Vzory projdou stejnou úpravou jako název, z „key“ je „kei“.
    let starts = |parts: &[&str]| {
        words
            .iter()
            .any(|w| parts.iter().any(|p| w.starts_with(&plain(p))))
    };
    let whole = |parts: &[&str]| words.iter().any(|w| parts.iter().any(|p| *w == plain(p)));
    starts(&[
        "hesl",
        "passw",
        "passcode",
        "token",
        "secret",
        "credential",
        "cvc",
        "cvv",
        "ccv",
        "otp",
        "iban",
    ]) || whole(&["pin", "csc", "klic", "key"])
        || starts(&["kart", "card"])
            && starts(&[
                "cisl", "number", "plateb", "kredit", "debet", "credit", "platnost",
            ])
        || starts(&["kod", "code"])
            && starts(&["sms", "bezpec", "overov", "pristup", "secur", "verif"])
}

/// Obyčejný „klíč“ je od dveří. Tajný je až s přívlastkem nebo před tím, co jako klíč vypadá.
fn is_door_key(words: &[&str], at: usize) -> bool {
    if !["klic", "key"].map(plain).contains(&plain(words[at])) {
        return false;
    }
    // „API klíč“, „tajný klíč“, „klíč k API“
    let near = &words[at.saturating_sub(1)..words.len().min(at + 3)];
    let qualified = near.iter().map(|w| plain(w)).any(|w| {
        [
            "api", "pristup", "tajn", "soukrom", "privat", "access", "bezpec", "secur", "sifr",
        ]
        .iter()
        .any(|q| w.starts_with(q))
    });
    let looks_like_key = words[at + 1..].iter().any(|w| {
        w.chars().count() >= 6
            && w.chars().any(|c| c.is_ascii_digit())
            && w.chars().any(char::is_alphabetic)
    });
    !qualified && !looks_like_key
}

/// Hodina nebo den za „v“ či „do“: „změnit heslo v 10“ údaj neprozrazuje.
fn is_time(words: &[&str], at: usize) -> bool {
    let short = |w: &str| {
        w.trim_end_matches(['.', '!', '?'])
            .split(['.', ':'])
            .all(|n| (1..=2).contains(&n.len()) && n.chars().all(|c| c.is_ascii_digit()))
    };
    // Před „12.“ v „od 24. 12.“ stojí předložka o slovo dál.
    let preposition = words[..=at].iter().rposition(|w| !short(w));
    short(words[at])
        && preposition.is_some_and(|i| ["v", "ve", "do", "od"].contains(&plain(words[i]).as_str()))
}

/// Je v textu číslo karty nebo účtu, klíč, nebo vyslovené heslo?
fn is_secret_value(text: &str) -> bool {
    let text = text.trim();
    if terminal::mask(text) != text.lines().collect::<Vec<_>>().join("\n") {
        return true;
    }
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    // Číslo může stát uprostřed věty a s mezerami.
    // IBAN má nejvýš 34 znaků, delší úsek slov číslem karty ani účtu být nemůže.
    let numbered = (0..words.len()).any(|from| {
        let mut ends = (from..words.len()).take(34);
        ends.any(|to| is_card_or_account(&words[from..=to].join(" ")))
    });
    // „Heslo je…“, „PIN 1234“ i „PIN:1234“ ano, „reset hesla“ ne.
    let pieces: Vec<Vec<&str>> = text
        .split(',')
        .map(|p| p.split_whitespace().collect())
        .collect();
    let told = pieces.iter().enumerate().any(|(i, words)| {
        // „PIN, 1234“: čárka údaj od jeho názvu neoddělí.
        let next = pieces.get(i + 1).into_iter().flatten().take(2);
        let mut said: Vec<&str> = words.iter().chain(next).copied().collect();
        for at in 0..words.len() {
            if is_door_key(&said, at) {
                said[at] = "";
            }
        }
        // Delší začátek nese víc slov, takže bez shody v celku ho není proč hledat.
        is_secret_name(&said[..words.len()].join(" "))
            .then(|| (1..=words.len()).find(|n| is_secret_name(&said[..*n].join(" "))))
            .flatten()
            .is_some_and(|n| {
                said.iter().enumerate().skip(n - 1).any(|(at, w)| {
                    w.chars().any(|c| c.is_ascii_digit()) && !is_time(&said, at)
                        || *w == "="
                        || ["je", "zni", "is"].contains(&plain(w).as_str())
                })
            })
    });
    // „1234 je můj PIN“: údaj vyslovený před svým názvem.
    let before_name = (2..words.len()).any(|at| {
        let name: Vec<&str> = (at..words.len())
            .skip_while(|i| ["muj", "moje", "my"].map(plain).contains(&plain(words[*i])))
            .take(2)
            .map(|i| match is_door_key(&words, i) {
                true => "",
                false => words[i],
            })
            .collect();
        words[at - 2].chars().any(|c| c.is_ascii_digit())
            && !is_time(&words, at - 2)
            && ["je", "zni", "is"].contains(&plain(words[at - 1]).as_str())
            && is_secret_name(&name.join(" "))
    });
    numbered || told || before_name
}

/// Čtení času vidí jen dopředu, uplynulý se proto čte z doby před ním.
fn before(raw: &str, now: Now) -> Now {
    let numbers = raw.split(|c: char| !c.is_ascii_digit());
    let years = numbers.filter_map(|n| n.parse::<i64>().ok());
    Now::from_stamp(match years.filter(|y| (2000..2200).contains(y)).min() {
        Some(year) => (Now::days(year, 1, 1) - 1) * DAY,
        None => now.stamp() - now.stamp().rem_euclid(DAY),
    })
}

/// Čas ze slov a slova, která k němu nepatří. `past`: smí být i v minulosti.
fn moment(raw: &str, now: Now, past: bool) -> Result<(Value, Vec<String>)> {
    let (mut timing, mut rest) = agenda::timing(raw, now);
    if past && timing == Timing::Past {
        (timing, rest) = agenda::timing(raw, before(raw, now));
    }
    let slot = match timing {
        Timing::At(slot) if slot.repeat.is_none() => slot,
        Timing::Past => bail!(crate::say!(
            "Ten čas už minul.",
            "That time has already passed."
        )),
        _ => bail!(BAD_TIME.now()),
    };
    let at = slot.start();
    let timed = slot.clock.is_some();
    let gone = match timed {
        true => at <= now.stamp(),
        false => slot.day < now.stamp().div_euclid(DAY),
    };
    ensure!(
        past || !gone,
        crate::say!("Ten čas už minul.", "That time has already passed.")
    );
    let length = slot.length;
    Ok((Value::When { at, timed, length }, rest))
}

fn number(raw: &str) -> Option<f64> {
    let written: String = raw.split_whitespace().collect();
    if let Ok(n) = written.replace(',', ".").parse::<f64>() {
        return n.is_finite().then_some(n);
    }
    let words = normalize(raw);
    let negative = words.first().is_some_and(|w| w == "minus");
    let words = &words[usize::from(negative)..];
    let (n, used) = when::number(words)?;
    let n = f64::from(n);
    (used == words.len()).then_some(if negative { -n } else { n })
}

/// Možnost podle názvu nebo pořadí: „vysoká“, „druhá možnost“, „poslední“.
fn choice(options: &[String], raw: &str) -> Option<usize> {
    let said = normalize(raw);
    if let Some(at) = options.iter().position(|o| normalize(o) == said) {
        return Some(at);
    }
    let mut left = said
        .iter()
        .filter(|w| !["moznost", "volba", "ta", "tu", "to"].contains(&w.as_str()));
    let (word, None) = (left.next()?, left.next()) else {
        return None;
    };
    let at = match word.as_str() {
        "posledni" => options.len().checked_sub(1)?,
        "prvni" => 0,
        "druha" | "druhou" | "druhi" => 1,
        "treti" => 2,
        "ctvrta" | "ctvrtou" | "ctvrti" => 3,
        "pata" | "patou" | "pati" => 4,
        "sesta" | "sestou" | "sesti" => 5,
        digit => digit.parse::<usize>().ok()?.checked_sub(1)?,
    };
    (at < options.len()).then_some(at)
}

fn read(kind: &Kind, raw: &str, now: Now, past: bool) -> Result<Value> {
    Ok(match kind {
        Kind::Text => Value::Text(raw.into()),
        Kind::Number => Value::Number(number(raw).ok_or_else(|| anyhow!(BAD_NUMBER.now()))?),
        Kind::When => {
            let whole = |raw: &str| {
                let (value, rest) = moment(raw, now, past)?;
                ensure!(rest.is_empty(), BAD_TIME.now());
                Ok(value)
            };
            whole(raw).or_else(|why| {
                // „Friday at ten“ i bez „on“
                // „Monday's at ten“ je tady den, ne přívlastek.
                let raw = raw.replace("'s ", " ").replace("’s ", " ");
                let words: Vec<&str> = raw.split_whitespace().collect();
                let czech =
                    crate::english::when(&words).or_else(|| crate::english::typed_time(&raw));
                czech.and_then(|raw| whole(&raw).ok()).ok_or(why)
            })?
        }
        Kind::Choice(options) => {
            Value::Choice(choice(options, raw).ok_or_else(|| anyhow!(BAD_CHOICE.now()))?)
        }
        Kind::YesNo => {
            let said = plain(raw);
            // Přes `plain`, `normalize` dělá z „yes“ jiné slovo.
            let english =
                |word| crate::reply::current() == crate::reply::Lang::En && said == plain(word);
            match said.as_str() {
                "ano" | "jo" | "jasne" => Value::Yes(true),
                "ne" => Value::Yes(false),
                _ if english("yes") => Value::Yes(true),
                _ if english("no") => Value::Yes(false),
                _ => bail!(crate::say!(
                    "Odpovězte prosím ano, nebo ne.",
                    "Please answer yes or no."
                )),
            }
        }
    })
}

/// Slovo, které k údaji nepatří.
fn filler(word: &str) -> bool {
    ["a", "luno", "prosim", ""].contains(&plain(word).as_str())
}

/// Spojka, která před dalším názvem pole dělí údaje.
fn joins(word: &str) -> bool {
    ["a", "and"].contains(&plain(word).as_str())
}

/// Úsek bez slov, která k údaji nepatří.
fn trimmed<'a, 'b>(mut words: &'b [&'a str]) -> &'b [&'a str] {
    while words.first().is_some_and(|w| filler(w)) {
        words = &words[1..];
    }
    while words
        .last()
        .is_some_and(|w| ["luno", "prosim"].contains(&plain(w).as_str()))
    {
        words = &words[..words.len() - 1];
    }
    words
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

impl Field {
    /// Ptá se na tajný údaj, nebo už ho nese? Takové pole do formuláře nepatří.
    pub fn is_secret(&self) -> bool {
        let filled = matches!(&self.value, Some(Value::Text(t)) if is_secret_value(t));
        is_secret_name(&self.name) || is_secret_name(&self.key) || filled
    }
}

impl Form {
    pub fn new(title: &str, fields: Vec<Field>) -> Result<Form> {
        static LAST: AtomicU64 = AtomicU64::new(0);
        ensure!(
            (1..=MOST_FIELDS).contains(&fields.len()),
            crate::say!(
                "Formulář má mít jedno až šest polí.",
                "A form should have one to six fields."
            )
        );
        for field in &fields {
            ensure!(!field.is_secret(), SECRET.now());
        }
        Ok(Form {
            id: LAST.fetch_add(1, Ordering::Relaxed) + 1,
            title: title.into(),
            fields,
            created: Instant::now(),
            past: false,
        })
    }

    /// Pro formulář od Clauda nebo cizího programu: výkaz práce se ptá na uplynulý den.
    /// Připomínka, událost a úkol minulost neberou.
    pub fn allow_past(mut self) -> Form {
        self.past = true;
        self
    }

    /// Zapíše hodnotu, jak ji uživatel napsal. Prázdná pole vymaže.
    pub fn set(&mut self, key: &str, raw: &str, now: Now) -> Result<()> {
        let field = self
            .fields
            .iter_mut()
            .find(|f| f.key == key)
            .ok_or_else(|| {
                anyhow!(crate::say!(
                    "Takové pole tu není.",
                    "There is no such field here."
                ))
            })?;
        let raw = raw.trim();
        ensure!(!is_secret_value(raw), SECRET.now());
        field.value = match raw {
            "" => None,
            raw => Some(read(&field.kind, raw, now, self.past)?),
        };
        Ok(())
    }

    /// Hodnota pole k zobrazení; [`Self::set`] ji přečte zpátky.
    pub fn shown(&self, key: &str) -> String {
        let Some(field) = self.fields.iter().find(|f| f.key == key) else {
            return String::new();
        };
        match (&field.value, &field.kind) {
            (Some(Value::Text(text)), _) => text.clone(),
            (Some(Value::Number(n)), _) => n.to_string().replace('.', ","),
            (Some(Value::When { at, timed, length }), _) => {
                let t = Now::from_stamp(*at);
                let date = |t: &Now| format!("{}. {}. {}", t.day, t.month, t.year);
                let day = date(&t);
                // Bez „ráno“ by tři hodiny byly odpoledne.
                let early = if (1..7).contains(&t.hour) {
                    " ráno" // jen česky: čte ji zpátky set
                } else {
                    ""
                };
                match (timed, length) {
                    (true, None) => format!("{day} v {}{early}", t.time()),
                    (true, Some(length)) => {
                        format!("{day} v {}{early} na {} minut", t.time(), length / 60)
                    }
                    (false, Some(length)) if *length > DAY => {
                        format!("od {day} do {}", date(&Now::from_stamp(at + length - DAY)))
                    }
                    (false, _) => day,
                }
            }
            (Some(Value::Choice(at)), Kind::Choice(options)) => {
                options.get(*at).cloned().unwrap_or_default()
            }
            (Some(Value::Yes(yes)), _) => if *yes { "ano" } else { "ne" }.into(),
            _ => String::new(),
        }
    }

    /// Názvy povinných polí, která ještě nemají hodnotu.
    pub fn missing(&self) -> Vec<&str> {
        self.fields
            .iter()
            .filter(|f| f.required && f.value.is_none())
            .map(|f| f.name.as_str())
            .collect()
    }

    pub fn is_over(&self) -> bool {
        self.created.elapsed() >= LASTS
    }

    /// Pole, jehož název stojí na začátku slov, a kolik slov zabral.
    fn named(&self, words: &[&str]) -> Option<(usize, usize)> {
        let said: Vec<String> = words.iter().map(|w| plain(w)).collect();
        self.fields
            .iter()
            .enumerate()
            .filter_map(|(i, field)| {
                let name: Vec<String> = field.name.split_whitespace().map(plain).collect();
                said.starts_with(&name).then_some((i, name.len()))
            })
            .max_by_key(|(_, length)| *length)
    }

    /// Začíná věta názvem pole a za ním rovnou údajem? „Co koupit“ ano, „co je to“ ne
    /// a po „co“ a „kdy“ ani „co víš o Praze“. Anglicky stejně.
    pub fn leads_with_field(&self, text: &str) -> bool {
        let words: Vec<&str> = text.split_whitespace().collect();
        let from = words.iter().position(|w| !filler(w)).unwrap_or(words.len());
        let words = &words[from..];
        self.named(words).is_some_and(|(_, length)| {
            let next = words.get(length).map(|w| plain(w));
            let first = plain(words[0]);
            let asks = ["co", "kdy"].map(plain).contains(&first);
            let asks_in_english = ["what", "when"].map(plain).contains(&first);
            next.is_some_and(|w| {
                !["je", "jsou", "bude", "to", "is", "are"].contains(&w.as_str())
                    && !(asks && ["víš", "si", "mám", "dělá"].map(plain).contains(&w)) // jen česky: slova k rozpoznání
                    && !(asks_in_english && ["do", "does", "did"].contains(&w.as_str()))
            })
        })
    }

    /// Jediné nevyplněné pole „Kdy“; jen to vezme čas bez názvu.
    fn empty_when(&self) -> Option<usize> {
        let mut times = self
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.kind == Kind::When && f.value.is_none());
        match (times.next(), times.next()) {
            (Some((at, _)), None) => Some(at),
            _ => None,
        }
    }

    /// „Název porada. V pátek v deset.“: za tečkou po slově `at` stojí už jen čas.
    fn time_follows(&self, part: &[&str], words: &[&str], at: usize, now: Now) -> bool {
        let digit =
            |w: Option<&&str>| w.is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()));
        let before = at.checked_sub(1).and_then(|i| words.get(i));
        // „24. 12.“ je datum, ne konec věty.
        let date = digit(words.get(at)) && (digit(before) || digit(words.get(at + 1)));
        if date || self.empty_when().is_none() {
            return false;
        }
        // Úsek, který sám nese čas, se nepůlí.
        let from = part.iter().position(|w| !filler(w)).unwrap_or(part.len());
        let timeless = match self.named(&part[from..]) {
            Some((field, _)) => self.fields[field].kind != Kind::When,
            None => moment(&part.join(" "), now, self.past).is_err(),
        };
        let mut rest = Vec::new();
        for i in at + 1..words.len() {
            let and = joins(words[i]) && self.named(&words[i + 1..]).is_some();
            if and || self.named(&words[i..]).is_some() {
                break;
            }
            rest.push(words[i]);
            if words[i].ends_with([',', ';']) {
                break;
            }
        }
        timeless
            && moment(&rest.join(" "), now, self.past)
                .is_ok_and(|(_, left)| left.iter().all(|w| filler(w)))
    }

    /// Úseky věty. Dělí je čárka, před dalším názvem pole konec věty a „a“ nebo „and“, a konec
    /// věty před časem.
    fn parts<'a>(&self, text: &'a str, now: Now) -> Vec<Vec<&'a str>> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut parts = vec![Vec::new()];
        for (i, word) in words.iter().enumerate() {
            if joins(word) && self.named(&words[i + 1..]).is_some() {
                parts.push(Vec::new());
                continue;
            }
            parts.last_mut().unwrap().push(*word);
            // Tečku za pauzou dal přepis; „24. 12.“ zůstane celé.
            if word.ends_with([',', ';'])
                || word.ends_with(['.', '!', '?'])
                    && (self.named(&words[i + 1..]).is_some()
                        || self.time_follows(parts.last().unwrap(), &words, i, now))
            {
                parts.push(Vec::new());
            }
        }
        parts
    }

    /// Pole, jehož názvem úsek začíná, a údaj za ním, jak se má přečíst.
    fn said_for(&self, words: &[&str]) -> Option<(usize, String)> {
        let (at, length) = self.named(words)?;
        let mut said = &words[length..];
        while said
            .first()
            .is_some_and(|w| ["je", "bude", "jsou", "is", "are", ""].contains(&plain(w).as_str()))
        {
            said = &said[1..];
        }
        let said = said.join(" ");
        let kind = &self.fields[at].kind;
        // Datum „24. 12.“ tečku na konci potřebuje.
        let ends: &[char] = match kind {
            Kind::When => &[',', ';', '!', '?'],
            _ => &[',', ';', '!', '?', '.'],
        };
        let said = said.trim_end_matches(ends);
        match kind {
            _ if said.is_empty() => None,
            Kind::Text => Some((at, capitalized(said))),
            _ => Some((at, said.into())),
        }
    }

    /// Proč se údaj za názvem pole na začátku věty nedá přečíst. `looks`: věta zní jako otázka
    /// nebo povel, formuláři pak patří, jen když v ní čas opravdu je: „kdy včera v deset“ ano,
    /// „kdy hraje Sparta“ ne.
    pub fn refusal(&self, text: &str, looks: bool, now: Now) -> Option<String> {
        let part = self.parts(text, now).into_iter().next()?;
        let (at, said) = self.said_for(trimmed(&part))?;
        let kind = &self.fields[at].kind;
        let why = read(kind, &said, now, self.past).err()?;
        let timed = || {
            let (timing, rest) = agenda::timing(&said, now);
            let mut rest = rest.iter().map(|w| plain(w));
            let yesterday = |w: String| ["vcera", "predevcirem"].contains(&w.as_str());
            timing == Timing::Past || timing != Timing::Missing && rest.all(yesterday)
        };
        (!looks || *kind == Kind::When && timed()).then(|| why.to_string())
    }

    /// Vyplní pole z jednoho úseku a vrátí, které.
    fn fill(&mut self, words: &[&str], now: Now) -> Option<usize> {
        let words = trimmed(words);
        let (at, value) = match self.named(words) {
            Some(_) => {
                let (at, said) = self.said_for(words)?;
                (at, read(&self.fields[at].kind, &said, now, self.past).ok()?)
            }
            None => self.unnamed(&words.join(" "), now)?,
        };
        self.fields[at].value = Some(value);
        Some(at)
    }

    /// Bez názvu pole: celý úsek je jedna z možností, nebo je v něm čas.
    fn unnamed(&self, said: &str, now: Now) -> Option<(usize, Value)> {
        let mut choices = self.fields.iter().enumerate().filter_map(|(i, f)| {
            let Kind::Choice(options) = &f.kind else {
                return None;
            };
            Some((i, Value::Choice(choice(options, said)?)))
        });
        // Dvě pole se stejnou možností: nevím které.
        if let Some(only) = choices.next() {
            return choices.next().is_none().then_some(only);
        }
        let at = self.empty_when()?;
        Some((at, moment(said, now, self.past).ok()?.0))
    }

    /// Co věta s formulářem dělá podle pevných pravidel.
    pub fn hear(&mut self, text: &str, now: Now) -> Heard {
        if is_secret_value(text) {
            return Heard::Secret;
        }
        let mut words = normalize(text);
        words.retain(|w| !["luno", "luna", "prosim", "please"].contains(&w.as_str()));
        match words.join(" ").as_str() {
            "hotovo" | "odesli" | "odesli to" | "odesli formular" | "odeslat" | "potvrd"
            | "potvrd to" | "done" | "submit" | "submit it" => return Heard::Submit,
            "zrus" | "zrus to" | "zrus formular" | "zavri" | "zavri to" | "zavri formular"
            | "cancel" | "cancel it" | "close it" => {
                return Heard::Close;
            }
            _ => {}
        }
        let mut filled: Vec<String> = Vec::new();
        for part in self.parts(text, now) {
            if let Some(at) = self.fill(&part, now) {
                let name = &self.fields[at].name;
                if !filled.contains(name) {
                    filled.push(name.clone());
                }
            }
        }
        match filled.is_empty() {
            true => Heard::Nothing,
            false => Heard::Filled(filled),
        }
    }

    /// Jako [`Self::hear`], a když pravidla nic nenajdou, zeptá se místního modelu.
    // jen česky: zadání modelu
    pub async fn hear_with(&mut self, router: &Router, text: &str, now: Now) -> Heard {
        let heard = self.hear(text, now);
        if heard != Heard::Nothing || !router.is_enabled() {
            return heard;
        }
        let mut said = String::from("Pole:\n");
        for field in &self.fields {
            let kind = match &field.kind {
                Kind::Text => "text".into(),
                Kind::Number => "číslo".into(),
                Kind::When => "datum a čas".into(),
                Kind::Choice(options) => format!("jedna z: {}", options.join(", ")),
                Kind::YesNo => "ano nebo ne".into(),
            };
            said += &format!("{}: {} ({kind})\n", field.key, field.name);
        }
        said += &format!("Věta: {text}\n->");
        let answer = match router.pick(PROMPT, &said).await {
            Ok(Some(answer)) => answer,
            Ok(None) => return Heard::Nothing,
            Err(_) => {
                // Chyba může citovat obsah polí.
                crate::problem!(
                    "formulář: místní model neodpověděl";
                    "form: the local model did not answer"
                );
                return Heard::Nothing;
            }
        };
        let sentence = normalize(text);
        let mut filled = Vec::new();
        for (key, value) in answer.lines().filter_map(|l| l.split_once(':')) {
            let (key, value) = (key.trim(), value.trim());
            let needle = normalize(value);
            // Model nesmí nic přidat od sebe.
            if needle.is_empty() || !sentence.windows(needle.len()).any(|w| w == needle) {
                continue;
            }
            let Some(field) = self.fields.iter().find(|f| f.key == key) else {
                continue;
            };
            let name = field.name.clone();
            let value = match field.kind {
                Kind::Text => capitalized(value),
                _ => value.into(),
            };
            if self.set(key, &value, now).is_ok() && !filled.contains(&name) {
                filled.push(name);
            }
        }
        match filled.is_empty() {
            true => Heard::Nothing,
            false => Heard::Filled(filled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{router::Router, router::tests::fake_model_with, settings::Store};

    fn now() -> Now {
        crate::when::tests::now()
    }

    fn field(name: &str, kind: Kind) -> Field {
        Field {
            key: name.to_lowercase(),
            name: name.into(),
            kind,
            required: true,
            value: None,
        }
    }

    fn form() -> Form {
        let choice = Kind::Choice(vec!["Nízká".into(), "Vysoká".into()]);
        Form::new(
            "Schůzka",
            vec![
                field("Název", Kind::Text),
                field("Kdy", Kind::When),
                field("Místo", Kind::Text),
                field("Důležité", Kind::YesNo),
                field("Priorita", choice),
                field("Počet", Kind::Number),
            ],
        )
        .unwrap()
    }

    fn filled(names: &[&str]) -> Heard {
        Heard::Filled(names.iter().map(|n| n.to_string()).collect())
    }

    #[test]
    fn voice_fills_several_fields() {
        let mut f = form();
        let heard = f.hear("název porada, v pátek v deset", now());
        assert_eq!(heard, filled(&["Název", "Kdy"]));
        assert_eq!(f.shown("název"), "Porada");
        assert_eq!(f.shown("kdy"), "25. 12. 2026 v 10:00");
        assert_eq!(f.hear("Místo je zasedačka.", now()), filled(&["Místo"]));
        assert_eq!(f.shown("místo"), "Zasedačka");
        assert_eq!(f.missing(), ["Důležité", "Priorita", "Počet"]);
        assert_eq!(f.hear("důležité ano", now()), filled(&["Důležité"]));
        assert_eq!(f.fields[3].value, Some(Value::Yes(true)));
        assert_eq!(f.hear("druhá možnost", now()), filled(&["Priorita"]));
        assert_eq!(f.fields[4].value, Some(Value::Choice(1)));
        assert_eq!(f.hear("nízká", now()), filled(&["Priorita"]));
        assert_eq!(f.fields[4].value, Some(Value::Choice(0)));
        let heard = f.hear("počet dvacet pět a priorita vysoká", now());
        assert_eq!(heard, filled(&["Počet", "Priorita"]));
        assert_eq!(f.fields[5].value, Some(Value::Number(25.0)));
        assert!(f.missing().is_empty());
        // „a“ uvnitř hodnoty nedělí, slova bez názvu se nikam nepíšou.
        assert_eq!(f.hear("místo Dům a zahrada", now()), filled(&["Místo"]));
        assert_eq!(f.shown("místo"), "Dům a zahrada");
        assert_eq!(f.hear("to je ale počasí", now()), Heard::Nothing);
        // Tečku za pauzou dal přepis, datum s tečkami zůstane celé.
        let mut f = form();
        let heard = f.hear("Název porada. Místo zasedačka.", now());
        assert_eq!(heard, filled(&["Název", "Místo"]));
        assert_eq!(f.shown("název"), "Porada");
        assert_eq!(f.shown("místo"), "Zasedačka");
        let heard = f.hear(
            "Kdy 24. 12. Počet tři! Důležité ano? Priorita vysoká",
            now(),
        );
        assert_eq!(heard, filled(&["Kdy", "Počet", "Důležité", "Priorita"]));
        assert_eq!(f.shown("kdy"), "24. 12. 2026");
        // Za tečkou stojí už jen čas, název pole „Kdy“ nezazní.
        for said in [
            "Název porada. V pátek v deset.",
            "Název porada. 25. 12. v deset",
            "Luno, název porada! V pátek v deset, prosím.",
        ] {
            let mut f = form();
            assert_eq!(f.hear(said, now()), filled(&["Název", "Kdy"]), "{said}");
            assert_eq!(f.shown("název"), "Porada", "{said}");
            assert_eq!(f.shown("kdy"), "25. 12. 2026 v 10:00", "{said}");
        }
        // Tečky data nejsou koncem věty.
        let mut f = form();
        let heard = f.hear("název porada 24. 12. v deset", now());
        assert_eq!(heard, filled(&["Název"]));
        assert_eq!(f.shown("název"), "Porada 24. 12. v deset");
    }

    /// Anglické názvy polí: „is“ a „are“ do údaje nepatří a „and“ před dalším názvem dělí.
    #[test]
    fn english_names_skip_linking_words_and_split_on_and() {
        let form = || {
            Form::new(
                "New event",
                vec![
                    field("Title", Kind::Text),
                    field("When", Kind::When),
                    field("Place", Kind::Text),
                ],
            )
            .unwrap()
        };
        let mut f = form();
        let heard = f.hear("title is buy milk and when is tomorrow at ten", now());
        assert_eq!(heard, filled(&["Title", "When"]));
        assert_eq!(f.shown("title"), "Buy milk");
        assert_eq!(f.shown("when"), "24. 12. 2026 v 10:00");
        assert_eq!(f.hear("Place are the stairs.", now()), filled(&["Place"]));
        assert_eq!(f.shown("place"), "The stairs");
        // Čas za tečkou, za kterým přes „and“ pokračuje další pole.
        let mut f = form();
        let heard = f.hear("title standup. Tomorrow at ten and place office", now());
        assert_eq!(heard, filled(&["Title", "When", "Place"]));
        assert_eq!(f.shown("title"), "Standup");
    }

    #[test]
    fn english_yes_and_no_fill_a_checkbox() {
        use crate::reply::{Lang, within};

        let form = || Form::new("Plan", vec![field("Return", Kind::YesNo)]).unwrap();
        for said in ["yes", "No."] {
            within(Lang::En, || form().set("return", said, now()).unwrap());
            within(Lang::Cs, || {
                assert!(form().set("return", said, now()).is_err())
            });
        }
        let mut f = form();
        within(Lang::En, || f.hear("return yes", now()));
        assert!(!f.shown("return").is_empty());
    }

    /// Anglická otázka, která začíná názvem pole, do něj nepatří, stejně jako česká.
    #[test]
    fn english_words_send_and_close_the_form() {
        let fields = vec![field("Title", Kind::Text)];
        let mut f = Form::new("Event", fields).unwrap();
        assert_eq!(f.hear("Done.", now()), Heard::Submit);
        assert_eq!(f.hear("cancel it", now()), Heard::Close);
        assert_eq!(f.hear("Luna, cancel", now()), Heard::Close);
    }

    /// „Monday's at ten“ je v poli s časem pondělí v deset.
    #[test]
    fn english_possessive_day_is_a_time() {
        use crate::reply::{Lang, within};
        within(Lang::En, || {
            let read = |said: &str| super::read(&Kind::When, said, now(), false).ok();
            for (said, plain) in [
                ("Monday's at ten", "Monday at ten"),
                ("tomorrow's at nine", "tomorrow at nine"),
            ] {
                assert!(read(plain).is_some(), "{plain}");
                assert_eq!(read(said), read(plain), "{said}");
            }
        });
    }

    #[test]
    fn english_question_does_not_lead_with_a_field() {
        let fields = vec![field("What", Kind::Text), field("When", Kind::When)];
        let f = Form::new("New reminder", fields).unwrap();
        for said in [
            "what is the weather",
            "what are you doing",
            "what do you know about Prague",
            "what does it cost",
            "when did the war end",
        ] {
            assert!(!f.leads_with_field(said), "{said}");
        }
        for said in ["what call the bank", "when tomorrow at ten"] {
            assert!(f.leads_with_field(said), "{said}");
        }
        // „Do“ je v české větě předložka, ne anglické tázací sloveso.
        let czech = Form::new("x", vec![field("Co", Kind::Text)]).unwrap();
        assert!(czech.leads_with_field("co do kufru"));
    }

    #[test]
    fn shown_time_can_be_set_again() {
        let mut f = form();
        for said in [
            "zítra ve tři ráno",
            "zítra",
            "zítra v 15:30",
            "zítra od devíti do jedenácti",
            "zítra od 8:00 do 22:00",
            "zítra v deset na dvě hodiny",
            "zítra od 3:00 ráno na 90 minut",
            "od 28. do 30. ledna",
        ] {
            f.set("kdy", said, now()).unwrap();
            let value = f.fields[1].value.clone();
            f.set("kdy", &f.shown("kdy"), now()).unwrap();
            assert_eq!(f.fields[1].value, value, "{said}");
        }
    }

    #[test]
    fn submit_and_close_are_words() {
        let mut f = form();
        for said in ["hotovo", "Odešli to.", "Luno, hotovo"] {
            assert_eq!(f.hear(said, now()), Heard::Submit, "{said}");
        }
        for said in ["zruš to", "zavři formulář"] {
            assert_eq!(f.hear(said, now()), Heard::Close, "{said}");
        }
        assert_eq!(f.hear("název hotovo", now()), filled(&["Název"]));
        assert_eq!(f.shown("název"), "Hotovo");
    }

    #[test]
    fn secrets_are_refused() {
        for name in [
            "Heslo",
            "PIN",
            "Číslo karty",
            "API klíč",
            "api_key",
            "accessToken",
            "APIKey",
            "cardNumber",
            "CVC",
            "SMS kód",
            "Bezpečnostní kód",
        ] {
            assert!(is_secret_name(name), "{name}");
            let error = Form::new("x", vec![field(name, Kind::Text)]).unwrap_err();
            assert_eq!(error.to_string(), SECRET.0, "{name}");
            // Klíč pole prozradí totéž co název.
            let mut hidden = field("Údaj", Kind::Text);
            hidden.key = name.into();
            assert!(Form::new("x", vec![hidden]).is_err(), "{name}");
        }
        let fields = vec![field("Poznámka", Kind::Text), field("Telefon", Kind::Text)];
        let mut f = Form::new("x", fields).unwrap();
        for value in [
            "4111 1111 1111 1111",
            "sk-abcdefghijklmnopqrstuvwx",
            "heslo je Pes123",
            "PIN 1234",
            "PIN, 1234",
            "PIN,1234",
            "PIN:1234",
            "PIN=1234",
            "PIN-1234",
            "Heslo k wifi, je Pes123",
            "1234 je můj PIN",
            "Pes123 je moje heslo",
            "4321 je číslo karty",
        ] {
            for said in [value.to_string(), format!("poznámka {value}.")] {
                assert_eq!(f.hear(&said, now()), Heard::Secret, "{said}");
            }
            let error = f.set("poznámka", value, now()).unwrap_err();
            assert_eq!(error.to_string(), SECRET.0);
            assert_eq!(f.fields[0].value, None);
            let mut prefilled = field("Poznámka", Kind::Text);
            prefilled.value = Some(Value::Text(value.into()));
            assert!(Form::new("x", vec![prefilled]).is_err(), "{value}");
        }
        assert_eq!(f.hear("telefon 777 123 456", now()), filled(&["Telefon"]));
        assert_eq!(f.shown("telefon"), "777 123 456");
        assert!(!format!("{f:?}").contains("777"));
    }

    #[test]
    fn long_text_is_checked_in_reasonable_time() {
        let long = "slovo ".repeat(600);
        let started = Instant::now();
        assert!(!is_secret_value(&long));
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        // Karta po číslicích i s mezerami se pozná pořád.
        assert!(is_secret_value("karta 4 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1"));
        assert!(is_secret_value(&format!("{long}heslo je Pes123")));
    }

    #[test]
    fn door_key_is_not_a_secret() {
        let fields = || vec![field("Název", Kind::Text), field("Místo", Kind::Text)];
        let mut f = Form::new("x", fields()).unwrap();
        for said in [
            "název předat klíč v 10",
            "místo klíč je pod rohožkou",
            "místo v 8 je klíč pod rohožkou",
        ] {
            assert!(matches!(f.hear(said, now()), Heard::Filled(_)), "{said}");
        }
        f.set("název", "Vyzvednout klíč od bytu v 8", now())
            .unwrap();
        let mut prefilled = fields();
        prefilled[0].value = Some(Value::Text("Vyzvednout klíč od bytu v 8".into()));
        assert!(Form::new("x", prefilled).is_ok());
        // S přívlastkem, nebo před tím, co vypadá jako klíč, tajný je.
        for said in [
            "API klíč je abcdef",
            "klíč k API je abcdef",
            "přístupový klíč, je abcdef",
            "tajný klíč 1234",
            "soukromý klíč je abcdef",
            "private key is abcdef",
            "bezpečnostní klíč sítě je kocourek",
            "šifrovací klíč je abcdef",
            "security key is abcdef",
            "klíč k wifi je Pes123",
            "klíč, Pes123abc je to",
        ] {
            assert_eq!(f.hear(said, now()), Heard::Secret, "{said}");
        }
    }

    #[test]
    fn time_is_not_a_secret() {
        let mut f = Form::new("x", vec![field("Název", Kind::Text)]).unwrap();
        for said in [
            "název změnit heslo v 10",
            "název změnit PIN v 10:30.",
            "název v 10 je reset hesla",
        ] {
            assert_eq!(f.hear(said, now()), filled(&["Název"]), "{said}");
        }
        for said in [
            "Změnit heslo do 5. ledna",
            "Změnit heslo od 24. 12.",
            "Změnit heslo do 5.1.",
        ] {
            f.set("název", said, now()).unwrap();
        }
        // Delší číslo hodina ani den není.
        for said in ["PIN v 1234", "heslo do 12 a 345"] {
            assert_eq!(f.hear(said, now()), Heard::Secret, "{said}");
        }
    }

    #[test]
    fn ordinary_names_are_accepted() {
        for name in [
            "Adresa účetní",
            "Kód projektu",
            "Slevový kód",
            "Klíčové slovo",
            "Účet",
            "Pinta",
        ] {
            assert!(
                Form::new("x", vec![field(name, Kind::Text)]).is_ok(),
                "{name}"
            );
        }
    }

    #[test]
    fn form_has_limits() {
        assert!(Form::new("x", vec![]).is_err());
        let many = |n: usize| (0..n).map(|_| field("Název", Kind::Text)).collect();
        assert!(Form::new("x", many(6)).is_ok());
        assert!(Form::new("x", many(7)).is_err());

        let mut f = form();
        assert!(!f.is_over());
        f.created = f.created.checked_sub(LASTS).unwrap();
        assert!(f.is_over());

        f.set("počet", "2,5", now()).unwrap();
        f.set("kdy", "zítra v deset", now()).unwrap();
        for (key, raw, error) in [
            ("počet", "hodně", "Tomu číslu nerozumím."),
            ("počet", "inf", "Tomu číslu nerozumím."),
            ("kdy", "1. 1. 2020", "Ten čas už minul."),
            ("kdy", "někdy", "Tomu času nerozumím."),
            ("důležité", "možná", "Odpovězte prosím ano, nebo ne."),
            ("priorita", "třetí", "Takovou možnost tu nemám."),
            // „No“ znamená v hovorové češtině ano.
            ("důležité", "no", "Odpovězte prosím ano, nebo ne."),
            ("důležité", "yes", "Odpovězte prosím ano, nebo ne."),
            ("chybí", "x", "Takové pole tu není."),
        ] {
            let said = f.set(key, raw, now()).unwrap_err().to_string();
            assert_eq!(said, error, "{key} {raw}");
        }
        assert_eq!(f.shown("počet"), "2,5");
        assert_eq!(f.shown("kdy"), "24. 12. 2026 v 10:00");
        f.set("počet", " ", now()).unwrap();
        assert_eq!(f.fields[5].value, None);
    }

    #[tokio::test]
    async fn model_helps_only_with_what_was_said() {
        let answers = vec!["místo: zasedačka\nnázev: Porada\npočet: 7\nnic: zasedačka"];
        let router = Router::connected(Store::in_memory(), fake_model_with(answers));
        let mut f = form();
        // Pravidla stačí, model se neptá.
        let heard = f.hear_with(&router, "důležité ne", now()).await;
        assert_eq!(heard, filled(&["Důležité"]));
        let heard = f
            .hear_with(&router, "sejdeme se jako vždy, zasedačka", now())
            .await;
        assert_eq!(heard, filled(&["Místo"]));
        assert_eq!(f.shown("místo"), "Zasedačka");
        assert_eq!(f.shown("název"), "");
        assert_eq!(f.shown("počet"), "");
    }
}
