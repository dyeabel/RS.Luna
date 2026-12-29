//! České určení času: „zítra v osm“, „v pátek v půl třetí“, „za dva dny“, „každé ráno v sedm“.
//!
//! Datum počítá program, protože malý model v kalendáři chybuje.

use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    matcher::normalize,
    say,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Jednou,
    Denne,
    Pracovni,
    Tydne,
    /// Aspoň dva dny v týdnu, bit `1 << den`, 0 = neděle. Vzniká jen v [`Repeat::on_days`].
    Dny(u8),
}

impl Repeat {
    /// Opakování ve vybraných dnech. Jeden den je týdně, pondělí až pátek pracovní dny.
    pub fn on_days(days: u8) -> Self {
        match days {
            0b111_1111 => Self::Denne,
            0b011_1110 => Self::Pracovni,
            _ if days.count_ones() < 2 => Self::Tydne,
            _ => Self::Dny(days),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct When {
    pub at: i64,
    pub repeat: Repeat,
}

#[derive(Debug, PartialEq)]
pub enum Found {
    At(When),
    /// Čas ve větě je, ale už minul.
    Past,
    /// Opakování, které [`Repeat`] neumí: „každého patnáctého“, „každý druhý den“.
    Unsupported,
    /// Den bez hodiny („dnes“) nebo žádný čas.
    Nothing,
}

const WEEKDAYS: [&[&str]; 7] = [
    &["nedele", "nedeli"],
    &["pondeli", "pondelek"],
    &["uteri", "uterek"],
    &["streda", "stredu"],
    &["ctvrtek"],
    &["patek"],
    &["sobota", "sobotu"],
];
pub(crate) const MONTHS: [&str; 12] = [
    "ledna",
    "unora",
    "brezna",
    "dubna",
    "kvetna",
    "cervna",
    "cervence",
    "srpna",
    "zari",
    "rijna",
    "listopadu",
    "prosince",
];
const ORDINALS: [&str; 19] = [
    "prvni",
    "druh",
    "treti",
    "ctvrt",
    "pat",
    "sest",
    "sedm",
    "osm",
    "devat",
    "desat",
    "jedenact",
    "dvanact",
    "trinact",
    "ctrnact",
    "patnact",
    "sestnact",
    "sedmnact",
    "osmnact",
    "devatenact",
];

struct Scan<'a> {
    tokens: Vec<String>,
    /// Ke kterému slovu věty kousek patří („8:30“ jsou dva).
    word: Vec<usize>,
    words: Vec<&'a str>,
    used: Vec<bool>,
    /// Den, o kterém věta mluví, i bez hodiny.
    day: Option<i64>,
    /// Zazněla hodina nebo část dne?
    timed: bool,
    clock: Option<(u32, u32)>,
    part: Option<Part>,
}

impl Scan<'_> {
    fn at(&self, i: usize) -> &str {
        match self.used.get(i) {
            Some(false) => &self.tokens[i],
            _ => "",
        }
    }

    fn mark(&mut self, from: usize, to: usize) {
        self.used[from..to].fill(true);
    }

    /// Označí i předložku a přívlastek před časem.
    fn mark_with_lead(&mut self, mut from: usize, to: usize) {
        while from > 0
            && [
                "v", "w", "ve", "na", "o", "od", "k", "dne", "pristi", "tento", "tuto", "toto",
                "hned", "brzi", "kolem", "okolo", "uz", "az",
            ]
            .contains(&self.at(from - 1))
        {
            from -= 1;
        }
        self.mark(from, to);
    }

    fn number(&self, i: usize) -> Option<(u32, usize)> {
        read_number(self.at(i), self.at(i + 1))
    }

    /// „osmé“, „osmou“
    fn hour_ordinal(&self, i: usize) -> Option<u32> {
        let t = self.at(i);
        if t == "jedne" {
            return Some(1);
        }
        let n = ORDINALS[..12].iter().position(|stem| {
            t.strip_prefix(stem).is_some_and(|end| {
                end == "e" || end == "ou" || (end.is_empty() && stem.ends_with('i'))
            })
        })?;
        Some(n as u32 + 1)
    }

    /// „patnáctého“, „dvacátého čtvrtého“
    fn day_ordinal(&self, i: usize) -> Option<(u32, usize)> {
        let small = |i: usize| {
            let t = self.at(i);
            ORDINALS
                .iter()
                .position(|stem| matches!(t.strip_prefix(stem), Some("eho" | "ho")))
                .map(|n| n as u32 + 1)
        };
        let tens = match self.at(i) {
            "dvacateho" => 20,
            "tricateho" => 30,
            _ => return small(i).map(|n| (n, 1)),
        };
        Some(match small(i + 1) {
            Some(unit @ 1..=9) => (tens + unit, 2),
            _ => (tens, 1),
        })
    }

    fn weekday(&self, i: usize) -> Option<usize> {
        WEEKDAYS.iter().position(|d| d.contains(&self.at(i)))
    }

    /// Dny vyjmenované od `i` („pondělí, středu a každý pátek“) jako bity a kde výčet končí.
    fn weekdays(&self, i: usize) -> (u8, usize) {
        let (mut days, mut end, mut next) = (0, i, i);
        while let Some(day) = self.weekday(next) {
            days |= 1 << day;
            end = next + 1;
            next = end + usize::from(self.at(end) == "a");
            next += usize::from(matches!(self.at(next), "v" | "w" | "ve"));
            next += usize::from(self.at(next).starts_with("kazd"));
        }
        (days, end)
    }

    /// Kolik slov od `i` zabere opakování, které [`Repeat`] neumí. Nula, když tam není.
    fn unsupported(&self, i: usize) -> usize {
        match self.at(i) {
            "mesicne" | "rocne" | "kazdorocne" | "ctvrtletne" | "obden" => return 1,
            "ob" if self.at(i + 1) == "den" => return 2,
            every if every.starts_with("kazd") => {}
            _ => return 0,
        }
        let is_weekday = |i: usize| self.weekday(i).is_some();
        let mut j = i + 1;
        if is_weekday(j) {
            return 0;
        }
        if let Some((_, n)) = self.day_ordinal(j) {
            return 1 + n;
        }
        // „každý druhý den“, „každých 14 dní“, „každou poslední sobotu“
        let is_nth = |w: &str| {
            let end = |stem: &&str| w.strip_prefix(*stem).is_some_and(|e| e.len() <= 2);
            w == "posledni" || ORDINALS.iter().any(end)
        };
        if let Some((_, n)) = self.number(j) {
            j += n;
            // „každého 15.“
            if self.at(i) == "kazdeho" {
                return j - i;
            }
        } else if is_nth(self.at(j)) {
            j += 1;
        }
        let what = self.at(j);
        let period = unit(what.trim_start_matches("pul").trim_start_matches("ctvrt")).is_some()
            || ["rok", "roki", "let", "vikend"].contains(&what)
            || what.starts_with("pracovn")
            || is_weekday(j);
        if period { j + 1 - i } else { 0 }
    }

    fn raw(&self, i: usize) -> &str {
        self.words[self.word[i]]
    }
}

/// Je slovo „týdně“, a ne „týdne“? Bez diakritiky rozhodne slovo před ním.
pub(crate) fn is_weekly(raw: &str, before: &str) -> bool {
    let raw = raw.to_lowercase();
    if normalize(&raw) != ["tidne"] {
        return false;
    }
    // „Každého týdne“ se opakuje, i když je to „týdne“.
    if raw.contains('ě') || before.starts_with("kazd") {
        return true;
    }
    !raw.contains('ý')
        && ![
            "do", "konce", "konci", "behem", "minuleho", "tohoto", "pristiho", "celeho", "z", "v",
        ]
        .contains(&before)
}

/// Číslo na začátku slov z [`normalize`] a kolik slov zabralo: „40“, „ctiricet“, „dvacet 1“.
pub fn number(words: &[String]) -> Option<(u32, usize)> {
    let word = |i: usize| words.get(i).map_or("", String::as_str);
    read_number(word(0), word(1))
}

fn read_number(t: &str, second: &str) -> Option<(u32, usize)> {
    if let Ok(n) = t.parse() {
        return Some((n, 1));
    }
    let small = match t {
        "jednu" | "jeden" | "jedne" => 1,
        "dvou" => 2,
        "deset" => 10,
        "jedenact" => 11,
        "dvanact" => 12,
        "trinact" => 13,
        "ctrnact" => 14,
        "patnact" => 15,
        "sestnact" => 16,
        "sedmnact" => 17,
        "osmnact" => 18,
        "devatenact" => 19,
        _ => 0,
    };
    if small > 0 {
        return Some((small, 1));
    }
    const TENS: [(&str, u32); 8] = [
        ("dvacet", 20),
        ("tricet", 30),
        ("ctiricet", 40),
        ("padesat", 50),
        ("sedesat", 60),
        ("sedmdesat", 70),
        ("osmdesat", 80),
        ("devadesat", 90),
    ];
    let (name, tens) = TENS.iter().find(|(name, _)| t.ends_with(name))?;
    if t == *name {
        return Some(match second.parse::<u32>() {
            Ok(unit @ 1..=9) if second.len() == 1 => (tens + unit, 2),
            _ => (*tens, 1),
        });
    }
    // „pětadvacet“
    let unit = [
        "jedna", "dva", "tri", "ctiri", "pet", "sest", "sedm", "osm", "devet",
    ]
    .iter()
    .position(|u| t.strip_suffix(name) == Some(&format!("{u}a")))?;
    Some((tens + unit as u32 + 1, 1))
}

enum Unit {
    Seconds(i64),
    Days(i64),
    Month,
}

fn unit(token: &str) -> Option<Unit> {
    let starts = |parts: &[&str]| parts.iter().any(|p| token.starts_with(p));
    Some(if starts(&["sekund", "vterin"]) {
        Unit::Seconds(1)
    } else if starts(&["minut"]) {
        Unit::Seconds(60)
    } else if starts(&["hodin"]) {
        Unit::Seconds(3600)
    } else if matches!(token, "den" | "dni" | "dnu") {
        Unit::Days(1)
    } else if matches!(token, "tiden" | "tidni" | "tidnu") {
        Unit::Days(7)
    } else if starts(&["mesic"]) {
        Unit::Month
    } else {
        return None;
    })
}

/// Najde čas a vrátí i slova, která k němu nepatří.
///
/// `alarm`: budík, takže „v šest“ je ráno a ne odpoledne.
pub fn find(text: &str, now: Now, alarm: bool) -> (Found, Vec<String>) {
    let all = details(text, now, alarm);
    (all.found, all.rest)
}

/// Čas ve větě i s tím, co v něm doopravdy zaznělo.
pub struct Details {
    pub found: Found,
    /// Den od 1. 1. 1970, když ho věta jmenuje.
    pub day: Option<i64>,
    /// Zazněla hodina nebo část dne?
    pub timed: bool,
    /// Hodina a minuta, jak zazněly, ještě bez přepočtu na odpoledne.
    pub clock: Option<(u32, u32)>,
    pub part: Option<Part>,
    /// Slova, která k času nepatří.
    pub rest: Vec<String>,
}

pub fn details(text: &str, now: Now, alarm: bool) -> Details {
    let timed = crate::english::time(text);
    let text = timed.as_ref().map_or(text, |t| &t.text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let (mut tokens, mut word) = (Vec::new(), Vec::new());
    for (i, w) in words.iter().enumerate() {
        for t in normalize(w) {
            tokens.push(t);
            word.push(i);
        }
    }
    let used = vec![false; tokens.len()];
    let mut s = Scan {
        tokens,
        word,
        words,
        used,
        day: None,
        timed: false,
        clock: None,
        part: None,
    };
    let found = search(&mut s, now, alarm);
    let rest = (0..s.words.len())
        .filter(|i| !(0..s.word.len()).any(|t| s.word[t] == *i && s.used[t]))
        .map(|i| s.words[i].to_string())
        .collect();
    Details {
        found,
        day: s.day,
        timed: s.timed,
        clock: s.clock,
        part: s.part,
        rest,
    }
}

fn search(s: &mut Scan, now: Now, alarm: bool) -> Found {
    let count = s.tokens.len();
    let today = now.stamp().div_euclid(DAY);
    let mut day: Option<i64> = None;
    let mut repeat = Repeat::Jednou;
    // „Za týden“ i se dnem v týdnu znamená posun toho dne.
    let mut weeks = 0;
    // Slova od „za týden“ po den v týdnu.
    let mut span = 0..0;

    // „za dvacet minut“, „za hodinu a půl“, „za tři dny“
    for i in 0..count {
        if s.at(i) != "za" {
            continue;
        }
        let mut j = i + 1;
        // Ve čtvrtinách, ať jde „tři čtvrtě hodiny“.
        let quarters = if s.at(j) == "pul" {
            j += 1;
            2
        } else if s.at(j) == "ctvrt" {
            j += 1;
            1
        } else if s.at(j) == "3" && s.at(j + 1).starts_with("ctvrt") {
            j += 2;
            3
        } else if s.at(j).starts_with("trictvrt") {
            j += 1;
            3
        } else if s.at(j).starts_with("pulhodin") {
            2
        } else if let Some((n, len)) = s.number(j) {
            j += len;
            i64::from(n.min(10_000)) * 4
        } else {
            4
        };
        let Some(first) = unit(s.at(j).trim_start_matches("pul")) else {
            continue;
        };
        j += 1;
        match first {
            Unit::Seconds(size) => {
                let mut seconds = quarters * size / 4;
                if s.at(j) == "a" && s.at(j + 1) == "pul" {
                    seconds += size / 2;
                    j += 2;
                } else {
                    let k = j + usize::from(s.at(j) == "a");
                    if let Some((n, len)) = s.number(k)
                        && let Some(Unit::Seconds(smaller)) = unit(s.at(k + len))
                    {
                        seconds += i64::from(n) * smaller;
                        j = k + len + 1;
                    }
                }
                s.mark(i, j);
                s.timed = true;
                return Found::At(When {
                    at: now.stamp() + seconds.max(1),
                    repeat,
                });
            }
            Unit::Days(size) => {
                let ahead = (quarters * size / 4).max(1);
                day = Some(today + ahead);
                weeks = if ahead % 7 == 0 { ahead } else { 0 };
                span = i..j;
            }
            Unit::Month => {
                let month = u32::from(now.month) - 1 + (quarters / 4).max(1) as u32;
                let year = i64::from(now.year) + i64::from(month / 12);
                let last = Now::days_in(year, month % 12 + 1);
                day = Some(Now::days(
                    year,
                    month % 12 + 1,
                    u32::from(now.day).min(last),
                ));
            }
        }
        s.mark(i, j);
        break;
    }

    // „každý den“, „ve všední dny“, „každé pondělí“
    let mut every_night = false;
    let mut listed = 0;
    for i in 0..count {
        let every = s.at(i).starts_with("kazd");
        let j = i + usize::from(every);
        let working = s.at(j).starts_with("vsedn") || s.at(j).starts_with("pracovn");
        if working && matches!(s.at(j + 1), "den" | "dni") {
            repeat = Repeat::Pracovni;
            s.mark_with_lead(i, j + 2);
        } else if s.at(i) == "denne" {
            repeat = Repeat::Denne;
            s.mark(i, i + 1);
        } else if every && s.at(j) == "den" {
            repeat = Repeat::Denne;
            s.mark(i, j + 1);
        } else if every && s.weekday(j).is_some() {
            repeat = Repeat::Tydne;
            let (days, end) = s.weekdays(j);
            // Platí první jmenovaný den nebo výčet.
            if listed == 0 {
                listed = days;
                if days.count_ones() > 1 {
                    s.mark_with_lead(i, end);
                }
            }
        } else if every && s.at(j) == "tiden"
            || s.at(i) == "tidne" && is_weekly(s.raw(i), if i == 0 { "" } else { &s.tokens[i - 1] })
        {
            repeat = Repeat::Tydne;
            s.mark(i, j + usize::from(every));
        } else if every && s.at(j) == "noc" {
            repeat = Repeat::Denne;
            every_night = true;
            s.mark(i, j + 1);
        } else if every && part_of_day(s.at(j)).is_some() {
            repeat = Repeat::Denne;
            s.mark(i, i + 1);
        }
    }
    let several = listed.count_ones() > 1;
    if several {
        repeat = Repeat::on_days(listed);
    }

    for i in 0..count {
        let len = s.unsupported(i);
        if len > 0 {
            s.mark(i, i + len);
            return Found::Unsupported;
        }
    }

    // „příští týden v pátek“ i „v pátek příští týden“
    let mut next_week = false;
    for i in 0..count {
        if s.at(i).starts_with("prist") && s.at(i + 1) == "tiden" {
            next_week = true;
            s.mark_with_lead(i, i + 2);
        }
    }

    // Za kolik dní je den v týdnu
    let ahead = |wanted: usize, next: bool| {
        if next {
            // Týden začíná pondělím, „příští pátek“ je až v tom dalším.
            let from_monday = |d: i64| (d + 6).rem_euclid(7);
            7 - from_monday(i64::from(now.weekday)) + from_monday(wanted as i64)
        } else {
            // Dnešní den v týdnu může být ještě dnes, rozhodne hodina.
            (wanted as i64 - i64::from(now.weekday)).rem_euclid(7)
        }
    };
    let mut shift = 0;
    if several {
        let days = (0..7).filter(|d| listed & 1 << d != 0);
        day = days.map(|d| today + ahead(d, next_week)).min();
    }
    for i in 0..count {
        if several {
            break;
        }
        let Some(wanted) = s.weekday(i) else {
            continue;
        };
        let lead = if i == 0 { "" } else { s.at(i - 1) };
        let next = next_week || lead.starts_with("prist");
        if i > 0
            && !next
            && !matches!(lead, "v" | "w" | "ve" | "na" | "od")
            && !lead.starts_with("kazd")
        {
            continue;
        }
        day = Some(today + ahead(wanted, next));
        if repeat == Repeat::Jednou {
            shift = weeks;
            span = span.start.min(i)..span.end.max(i + 1);
        }
        let from = if lead.starts_with("kazd") { i - 1 } else { i };
        s.mark_with_lead(from, i + 1);
        break;
    }
    let mut weekday = day.is_some() && repeat != Repeat::Denne;

    // „24. prosince“, „24. 12.“, „patnáctého“
    for i in 0..count {
        let (n, mut len, named) = if let Some((n, len)) = s.day_ordinal(i) {
            (n, len, true)
        } else if let Some((n, len)) = s.number(i) {
            (n, len, false)
        } else {
            continue;
        };
        if !(1..=31).contains(&n) || s.raw(i).contains(':') {
            continue;
        }
        let month = MONTHS.iter().position(|m| *m == s.at(i + len));
        let written = || {
            let dots = s.raw(i).matches('.').count();
            let month: u32 = s.at(i + len).parse().ok()?;
            let same = i + len < count && s.word[i] == s.word[i + len];
            // „8.30“ je čas, „24.12.“ datum.
            let looks = if same {
                dots == 2
            } else {
                s.raw(i).ends_with('.') && s.raw(i + len).ends_with('.')
            };
            (looks && (1..=12).contains(&month)).then(|| month as usize - 1)
        };
        let month = month.or_else(written);
        let mut year = i64::from(now.year);
        let date = match month {
            Some(month) => {
                len += 1;
                let given = s
                    .at(i + len)
                    .parse()
                    .ok()
                    .filter(|y| (2000..2200).contains(y));
                if let Some(given) = given {
                    year = given;
                    len += 1;
                }
                let month = month as u32 + 1;
                if n > Now::days_in(year, month) && !(n == 29 && month == 2) {
                    return Found::Nothing;
                }
                let date = Now::days(year, month, n);
                if date < today && given.is_none() {
                    Now::days(year + 1, month, n)
                } else {
                    date
                }
            }
            None if named => {
                let (mut y, mut m) = (year, u32::from(now.month));
                loop {
                    let date = Now::days(y, m, n);
                    if n <= Now::days_in(y, m) && date >= today {
                        break date;
                    }
                    m += 1;
                    if m > 12 {
                        (y, m) = (y + 1, 1);
                    }
                }
            }
            None => continue,
        };
        day = Some(date);
        (weekday, shift) = (false, 0);
        s.mark_with_lead(i, i + len);
        break;
    }

    let mut said_today = false;
    for i in 0..count {
        let ahead = match s.at(i) {
            "dnes" | "dneska" => 0,
            "zitra" | "zejtra" | "zitrek" | "zitrka" => 1,
            "pozitri" | "pozejtri" => 2,
            _ => continue,
        };
        said_today = ahead == 0;
        day = Some(today + ahead);
        shift = 0;
        s.mark_with_lead(i, i + 1);
        break;
    }

    // „Příští týden v osm“: který den?
    if next_week && day.is_none() {
        return Found::Nothing;
    }

    let mut part = every_night.then_some(Part::Night);
    for i in 0..count {
        let Some(p) = part_of_day(s.at(i)) else {
            continue;
        };
        part = Some(p);
        s.mark_with_lead(i, i + 1);
        break;
    }

    let clock = clock(s, alarm);
    // „V pátek poslat výkaz za týden“: týden patří k výkazu, ne ke dni.
    // Drobná slova a sama žádost („za týden mi v pátek připomeň“) nevadí.
    let content = |w: &str| {
        let small = [
            "", "mi", "me", "nam", "nas", "se", "si", "to", "mam", "mame", "bich", "chtel",
            "chtela", "chci", "prosim",
        ];
        let request = ["pripom", "upozorn", "vzbud", "probud"];
        !small.contains(&w) && !request.iter().any(|r| w.starts_with(r))
    };
    if span.into_iter().any(|i| content(s.at(i))) {
        shift = 0;
    }
    (s.day, s.timed) = (day.map(|d| d + shift), clock.is_some() || part.is_some());
    (s.clock, s.part) = (clock, part);
    let explicit = day.filter(|d| *d != today);
    let on = |day: i64, hour: u32, minute: u32| {
        day * DAY + i64::from(hour) * 3600 + i64::from(minute) * 60
    };
    let start = day.unwrap_or(today);
    let is_open = day.is_none() || repeat != Repeat::Jednou;
    // Noc patří ke dni, který jí předchází. Kdo mluví až po půlnoci, myslí tuhle.
    let at_night = |h: u32, m: u32| {
        let ahead = match repeat {
            Repeat::Jednou => start != today || on(start, h, m) <= now.stamp(),
            _ if several => h == 0,
            Repeat::Tydne | Repeat::Dny(_) => h == 0,
            Repeat::Denne | Repeat::Pracovni => false,
        };
        on(start + i64::from(ahead), h, m)
    };
    let at = match (clock, part) {
        (Some((h, m)), _) if h > 12 || h == 0 => on(start, h, m),
        (Some((h, m)), Some(part)) => match part {
            Part::Afternoon | Part::Evening if h < 12 => on(start, h + 12, m),
            // „ve dvanáct v noci“, „v půl jedné v noci“
            Part::Evening | Part::Night | Part::Midnight if h == 12 => at_night(0, m),
            Part::Morning if h == 12 => on(start, 0, m),
            // „dnes v noci ve dvě“ je až po půlnoci.
            Part::Night if h < 7 => at_night(h, m),
            Part::Night if h < 12 => on(start, h + 12, m),
            _ => on(start, h, m),
        },
        (Some((h, m)), None) if alarm => on(start, h, m),
        // „zítra ve dvě“ je odpoledne, „zítra v osm“ ráno.
        (Some((h, m)), None) if explicit.is_some() || repeat != Repeat::Jednou || shift > 0 => {
            on(start, if h < 7 { h + 12 } else { h }, m)
        }
        // Bez dne platí nejbližší taková hodina.
        (Some((h, m)), None) => {
            let later = (h + 12) % 24;
            let mut options = vec![on(today, h, m), on(today, later, m)];
            if day.is_none() {
                options.extend([on(today + 1, h, m), on(today + 1, later, m)]);
            }
            options.sort_unstable();
            match options.into_iter().find(|t| *t > now.stamp()) {
                Some(at) => at,
                // „v pátek ve tři“ v pátek večer
                None if weekday && !said_today => on(today + 7, if h < 7 { h + 12 } else { h }, m),
                None => return Found::Past,
            }
        }
        (None, Some(part)) => {
            let hour = match part {
                Part::Morning => 8,
                Part::Forenoon => 10,
                Part::Noon => 12,
                Part::Afternoon => 15,
                Part::Evening => 19,
                Part::Night => 22,
                Part::Midnight => 24,
            };
            on(start, hour, 0)
        }
        (None, None) if said_today => return Found::Nothing,
        (None, None) if day.is_some() || repeat != Repeat::Jednou => on(start, 9, 0),
        (None, None) => return Found::Nothing,
    };
    // Půlnoc je už další den, takže se posunou všechny dny výčtu.
    if several && at.div_euclid(DAY) > start {
        repeat = Repeat::on_days((listed << 1 | listed >> 6) & 0b111_1111);
    }
    let mut when = When { at, repeat };
    // „Od zítra každé pondělí a středu“ začne až v jeden z těch dnů.
    let day_off = match repeat {
        Repeat::Pracovni => is_weekend(at),
        Repeat::Dny(days) => days & 1 << Now::from_stamp(at).weekday == 0,
        _ => false,
    };
    if day_off {
        when.at = next(at, repeat);
    }
    if when.at <= now.stamp() {
        if repeat != Repeat::Jednou {
            while when.at <= now.stamp() {
                when.at = next(when.at, repeat);
            }
        } else if weekday && day == Some(today) && !said_today {
            // Výchozí devátá nezazněla, posun o týdny sám stačí.
            if shift == 0 || s.timed {
                when.at += 7 * DAY;
            }
        } else if is_open {
            when.at += DAY;
        } else {
            return Found::Past;
        }
    }
    when.at += shift * DAY;
    Found::At(when)
}

/// Jmenuje věta víc dnů nebo časů? Jedna založená položka by ostatní ztratila, ať už v češtině,
/// nebo v angličtině. Rozsah („od pondělí do pátku“), dny opakování („každé pondělí a středu“)
/// a dvojí pojmenování téhož („zítra ve čtvrtek“, „v pátek 1. ledna“) platí za jeden.
pub fn several_moments(text: &str) -> bool {
    two_days(text) || two_clocks(text)
}

/// Čím věta jmenuje den: dnem v týdnu, slovem jako „zítra“, nebo datem.
#[derive(Clone, Copy, PartialEq)]
enum Named {
    Weekday,
    Relative,
    Date,
}

fn two_days(text: &str) -> bool {
    // Druhé pády po „od“ a „do“.
    const TO: &[&str] = &["stredi", "ctvrtka", "patku", "soboti"];
    const RELATIVE: &[&str] = &[
        "zitra", "zejtra", "dnes", "dneska", "pozitri", "pozejtri", "tomorrow", "today", "tonight",
    ];
    const RANGE: &[&str] = &["do", "az", "to", "until", "till", "-"];
    let raw: Vec<&str> = text.split_whitespace().collect();
    let czech: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let english = crate::english::plain(&raw);
    let at = |i: usize| czech.get(i).map_or("", String::as_str);
    let number = |i: usize| {
        english
            .get(i)
            .is_some_and(|w| crate::english::is_day_number(w))
    };
    // Začátek, konec a druh.
    let mut found: Vec<(usize, usize, Named)> = Vec::new();
    for i in 0..raw.len() {
        let lead = if i == 0 { "" } else { at(i - 1) };
        let listed =
            !found.is_empty() && (["a", "i"].contains(&lead) || i > 0 && raw[i - 1].ends_with(','));
        let weekday = WEEKDAYS.iter().any(|d| d.contains(&at(i))) || TO.contains(&at(i));
        let month = MONTHS.contains(&at(i)) && i > 0 && number(i - 1);
        let english_month = crate::english::is_month(&english[i])
            && (i > 0 && number(i - 1) || i > 1 && number(i - 2) || number(i + 1));
        if weekday
            && (["v", "ve", "na", "od", "do"].contains(&lead)
                || lead.starts_with("prist")
                || listed)
            || crate::english::is_weekday(&english[i])
        {
            found.push((i, i + 1, Named::Weekday));
        } else if RELATIVE.contains(&at(i)) || RELATIVE.contains(&english[i].as_str()) {
            found.push((i, i + 1, Named::Relative));
        } else if month {
            found.push((i - 1, i + 1, Named::Date));
        } else if english_month {
            let from = if number(i + 1) {
                i
            } else {
                i - 1 - usize::from(!number(i - 1))
            };
            found.push((from, i + 1 + usize::from(number(i + 1)), Named::Date));
        }
    }
    let repeated = |from: usize| {
        (from.saturating_sub(2)..from)
            // `normalize` dělá z „every“ jiné slovo, angličtina se čte z prostých slov.
            .any(|i| at(i).starts_with("kazd") || ["every", "each"].contains(&english[i].as_str()))
    };
    let mut days = 0;
    let mut repeating = false;
    let mut last: Option<(usize, Named)> = None;
    for (from, to, named) in found {
        let joined = last.is_some_and(|(end, before)| {
            let between: Vec<&str> = (end..from.max(end)).map(at).collect();
            let only = |any: &[&str]| between.iter().all(|w| any.contains(w));
            between.iter().any(|w| RANGE.contains(w))
                || only(&["v", "ve", "the", "on", "of"]) && before != named
                || repeating && only(&["a", "i", "and", "v", "ve", ""])
        });
        if !joined {
            days += 1;
            repeating = repeated(from);
        }
        last = Some((to, named));
    }
    days > 1
}

/// „V osm zubaře a v pět koš“, „at nine and at five“
fn two_clocks(text: &str) -> bool {
    let timed = crate::english::time(text);
    let text = timed.as_ref().map_or(text, |t| &t.text);
    let words: Vec<String> = text.split_whitespace().flat_map(normalize).collect();
    let numbers = Scan {
        used: vec![false; words.len()],
        word: (0..words.len()).collect(),
        words: Vec::new(),
        tokens: words,
        day: None,
        timed: false,
        clock: None,
        part: None,
    };
    let clock = |i: usize| {
        matches!(numbers.at(i), "v" | "ve" | "at")
            && (numbers.number(i + 1).is_some() || numbers.hour_ordinal(i + 1).is_some())
    };
    (0..numbers.tokens.len()).any(|i| {
        clock(i) && (0..i.saturating_sub(1)).any(clock) && {
            matches!(numbers.at(i - 1), "a" | "and")
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Morning,
    Forenoon,
    Noon,
    Afternoon,
    Evening,
    Night,
    Midnight,
}

fn part_of_day(token: &str) -> Option<Part> {
    Some(match token {
        "rano" | "zrana" => Part::Morning,
        "dopoledne" => Part::Forenoon,
        "poledne" => Part::Noon,
        "odpoledne" => Part::Afternoon,
        "vecer" | "navecer" | "podvecer" => Part::Evening,
        "noci" => Part::Night,
        "pulnoci" | "pulnoc" => Part::Midnight,
        _ => return None,
    })
}

/// Hodina a minuta, jak zazněly („v půl osmé“ je 7:30).
fn clock(s: &mut Scan, alarm: bool) -> Option<(u32, u32)> {
    for i in 0..s.tokens.len() {
        let lead = matches!(
            s.at(i),
            "v" | "w" | "ve" | "o" | "na" | "od" | "kolem" | "okolo"
        );
        let j = i + usize::from(lead);
        // Čtvrť a půl patří k následující hodině.
        let before = |h: u32| if h <= 1 { 12 } else { h - 1 };
        let quarter = if s.at(j) == "ctvrt" {
            Some((15, 1))
        } else if s.at(j) == "3" && s.at(j + 1).starts_with("ctvrt") {
            Some((45, 2))
        } else if s.at(j).starts_with("trictvrt") {
            Some((45, 1))
        } else {
            None
        };
        if let Some((minutes, len)) = quarter
            && s.at(j + len) == "na"
            && let Some((h @ 1..=12, n)) = s.number(j + len + 1)
        {
            s.mark(i, j + len + 1 + n);
            return Some((before(h), minutes));
        }
        if s.at(j) == "pul"
            && let Some(h) = s.hour_ordinal(j + 1)
        {
            s.mark(i, j + 2);
            return Some((before(h), 30));
        }
        if lead && let Some(h) = s.hour_ordinal(j) {
            let hours = usize::from(s.at(j + 1).starts_with("hodin"));
            s.mark(i, j + 1 + hours);
            return Some((h, 0));
        }
        let Some((h @ 0..=24, len)) = s.number(j) else {
            continue;
        };
        let mut end = j + len;
        let same_word = end < s.tokens.len() && s.word[end] == s.word[j];
        let colon = same_word && s.raw(j).contains(':');
        let hours = s.at(end).starts_with("hodin");
        // „na 8 osob“ ani „koupit 8 rohlíků“ nejsou čas.
        let is_time = colon || hours || (lead && (s.at(i) != "na" || alarm));
        if !is_time {
            continue;
        }
        end += usize::from(hours);
        let mut minute = 0;
        if let Some((m @ 0..=59, n)) = s.number(end) {
            let named = s.at(end + n).starts_with("minut");
            if same_word || named || m >= 10 {
                minute = m;
                end += n + usize::from(named);
            }
        }
        s.mark(i, end);
        return Some((h % 24, minute));
    }
    None
}

pub fn is_weekend(at: i64) -> bool {
    matches!(Now::from_stamp(at).weekday, 0 | 6)
}

/// Další opakování.
pub fn next(at: i64, repeat: Repeat) -> i64 {
    match repeat {
        Repeat::Tydne => at + 7 * DAY,
        Repeat::Dny(days) => {
            let today = i64::from(Now::from_stamp(at).weekday);
            let ahead = (1..7).find(|n| days & 1 << ((today + n) % 7) != 0);
            at + ahead.unwrap_or(7) * DAY
        }
        Repeat::Pracovni => {
            let mut at = at + DAY;
            while is_weekend(at) {
                at += DAY;
            }
            at
        }
        Repeat::Denne | Repeat::Jednou => at + DAY,
    }
}

// jen česky: anglicky je před všemi dny „every“
const EVERY: [&str; 7] = [
    "každou", "každé", "každé", "každou", "každý", "každý", "každou",
];

/// „zítra v 8:00“, „v pátek 25. prosince v 15:00“, „každý den v 7:00“
pub fn describe(at: i64, repeat: Repeat, now: Now) -> String {
    let t = Now::from_stamp(at);
    let day = match (repeat, at.div_euclid(DAY) - now.stamp().div_euclid(DAY)) {
        (Repeat::Denne, _) => say!("každý den", "every day"),
        (Repeat::Pracovni, _) => say!("každý pracovní den", "every weekday"),
        (Repeat::Tydne | Repeat::Dny(_), _) => {
            let days = match repeat {
                Repeat::Dny(days) => days,
                _ => 1 << t.weekday,
            };
            // Týden začíná pondělím.
            let days: Vec<u16> = [1, 2, 3, 4, 5, 6, 0]
                .into_iter()
                .filter(|d| days & 1 << d != 0)
                .collect();
            let lead = days.first().map_or("", |d| EVERY[usize::from(*d)]);
            let names: Vec<_> = days
                .iter()
                .map(|d| Now { weekday: *d, ..t }.weekday_4())
                .collect();
            let names = names.join(", ");
            // Před posledním dnem je „a“.
            let names = match names.rsplit_once(", ") {
                Some((first, last)) => say!("{first} a {last}", "{first} and {last}"),
                None => names,
            };
            // jiné údaje: český tvar
            say!("{lead} {names}", "every {names}")
        }
        (_, -1) => say!("včera", "yesterday"),
        (_, 0) => say!("dnes", "today"),
        (_, 1) => say!("zítra", "tomorrow"),
        (_, 2) => say!("pozítří", "the day after tomorrow"),
        _ => {
            let lead = if matches!(t.weekday, 3 | 4) {
                "ve"
            } else {
                "v"
            };
            let (weekday, date) = (t.weekday_4(), t.day_and_month());
            // jiné údaje: česká předložka
            say!("{lead} {weekday} {date}", "on {weekday} {date}")
        }
    };
    let lead = match t.hour {
        2..=4 | 12..=14 | 20..=23 => "ve",
        _ => "v",
    };
    let time = t.time();
    // jiné údaje: česká předložka
    say!("{day} {lead} {time}", "{day} at {time}")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Středa 23. prosince 2026, 10:00
    pub fn now() -> Now {
        Now::parse("2026-12-23 10:00").unwrap()
    }

    fn at(text: &str) -> String {
        at_time(text, now())
    }

    fn at_time(text: &str, now: Now) -> String {
        match find(text, now, false).0 {
            Found::At(w) => {
                let repeat = match w.repeat {
                    Repeat::Jednou => "",
                    Repeat::Denne => " denne",
                    Repeat::Pracovni => " pracovni",
                    Repeat::Tydne => " tydne",
                    Repeat::Dny(days) => &format!(" {days:#b}"),
                };
                format!("{}{repeat}", Now::from_stamp(w.at).written())
            }
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn czech_times_are_understood() {
        for (text, expected) in [
            ("zítra v osm", "2026-12-24 08:00:00"),
            ("zítra v 8:30.", "2026-12-24 08:30:00"),
            ("zítra ve dvě", "2026-12-24 14:00:00"),
            ("zítra ve dvě ráno", "2026-12-24 02:00:00"),
            ("zítra večer", "2026-12-24 19:00:00"),
            ("zítra", "2026-12-24 09:00:00"),
            ("pozítří v poledne", "2026-12-25 12:00:00"),
            ("v osm", "2026-12-23 20:00:00"),
            ("v jedenáct", "2026-12-23 11:00:00"),
            ("dnes v 9", "2026-12-23 21:00:00"),
            ("dneska večer v sedm", "2026-12-23 19:00:00"),
            ("dnes v 9 ráno", "Past"),
            ("dnes", "Nothing"),
            ("ve 14:15", "2026-12-23 14:15:00"),
            ("v 9:00 ráno", "2026-12-24 09:00:00"),
            ("v půl osmé", "2026-12-23 19:30:00"),
            ("v půl jedné", "2026-12-23 12:30:00"),
            ("zítra ve čtvrt na devět", "2026-12-24 08:15:00"),
            ("zítra ve tři čtvrtě na devět", "2026-12-24 08:45:00"),
            ("zítra v osm třicet", "2026-12-24 08:30:00"),
            ("zítra ve dvacet dva hodin", "2026-12-24 22:00:00"),
            ("v pátek v půl třetí", "2026-12-25 14:30:00"),
            ("ve středu v osm ráno", "2026-12-30 08:00:00"),
            ("ve středu v osm večer", "2026-12-23 20:00:00"),
            ("příští pátek", "2027-01-01 09:00:00"),
            ("příští pondělí v 10", "2026-12-28 10:00:00"),
            ("24. prosince v 18:00", "2026-12-24 18:00:00"),
            ("24. 12. v 18 hodin", "2026-12-24 18:00:00"),
            ("5. ledna", "2027-01-05 09:00:00"),
            ("prvního března 2027 v deset", "2027-03-01 10:00:00"),
            ("dvacátého osmého", "2026-12-28 09:00:00"),
            ("patnáctého", "2027-01-15 09:00:00"),
            ("za dvacet minut", "2026-12-23 10:20:00"),
            ("za 90 vteřin", "2026-12-23 10:01:30"),
            ("za půl hodiny", "2026-12-23 10:30:00"),
            ("za tři čtvrtě hodiny", "2026-12-23 10:45:00"),
            ("za hodinu a půl", "2026-12-23 11:30:00"),
            ("za hodinu a 20 minut", "2026-12-23 11:20:00"),
            ("za pětadvacet minut", "2026-12-23 10:25:00"),
            ("za tři dny v devět", "2026-12-26 09:00:00"),
            ("za týden", "2026-12-30 09:00:00"),
            ("za měsíc v 8", "2027-01-23 08:00:00"),
            ("každý den v sedm ráno", "2026-12-24 07:00:00 denne"),
            ("každé ráno v půl osmé", "2026-12-24 07:30:00 denne"),
            ("každý pracovní den v 9", "2026-12-24 09:00:00 pracovni"),
            ("ve všední dny v 15:00", "2026-12-23 15:00:00 pracovni"),
            ("každé pondělí v osm", "2026-12-28 08:00:00 tydne"),
            ("každou středu v 9", "2026-12-30 09:00:00 tydne"),
            ("koupit 8 rohlíků", "Nothing"),
            ("zavolat za mámu", "Nothing"),
            ("31. února", "Nothing"),
            ("každý týden v pátek v osm", "2026-12-25 08:00:00 tydne"),
            ("v pátek každý týden v osm", "2026-12-25 08:00:00 tydne"),
            ("týdně ve čtvrtek v 9", "2026-12-24 09:00:00 tydne"),
            ("každou noc ve dvě", "2026-12-24 02:00:00 denne"),
            ("každého patnáctého", "Unsupported"),
            ("každého 15. v osm", "Unsupported"),
            ("každý druhý den v osm", "Unsupported"),
            ("každé první pondělí v osm", "Unsupported"),
            ("každých 14 dní v osm", "Unsupported"),
            ("každé dvě hodiny", "Unsupported"),
            ("každou půlhodinu", "Unsupported"),
            ("každý měsíc", "Unsupported"),
            ("každý víkend v deset", "Unsupported"),
            ("obden v osm", "Unsupported"),
            ("zítra v osm napsat každému z týmu", "2026-12-24 08:00:00"),
            (
                "zítra v osm opravit každý druhý řádek",
                "2026-12-24 08:00:00",
            ),
            ("ve dvanáct v noci", "2026-12-24 00:00:00"),
            ("dnes ve dvanáct večer", "2026-12-24 00:00:00"),
            ("v pátek ve dvanáct v noci", "2026-12-26 00:00:00"),
            ("každý den ve dvanáct v noci", "2026-12-24 00:00:00 denne"),
            ("v půl jedné v noci", "2026-12-24 00:30:00"),
            ("v půl jedné ráno", "2026-12-24 00:30:00"),
            ("zítra v půl jedné ráno", "2026-12-24 00:30:00"),
            ("zítra ve dvanáct", "2026-12-24 12:00:00"),
            ("ve dvanáct v poledne", "2026-12-23 12:00:00"),
            ("příští týden v pátek", "2027-01-01 09:00:00"),
            ("v pátek příští týden ve tři", "2027-01-01 15:00:00"),
            ("příští týden v pondělí v osm", "2026-12-28 08:00:00"),
            ("příští týden v osm", "Nothing"),
            ("příští týden 5. ledna", "2027-01-05 09:00:00"),
            ("", "Nothing"),
        ] {
            assert_eq!(at(text), expected, "„{text}“");
        }
    }

    #[test]
    fn week_after_a_named_day() {
        let friday = "2026-12-25 10:00";
        let saturday = "2026-12-26 10:00";
        for (now, text, expected) in [
            (saturday, "za týden v pátek v osm", "2027-01-08 08:00:00"),
            (saturday, "v pátek za týden v osm", "2027-01-08 08:00:00"),
            (
                saturday,
                "za dva týdny v pátek v osm",
                "2027-01-15 08:00:00",
            ),
            (friday, "za týden v pátek ve 12", "2027-01-01 12:00:00"),
            // Dnešní osmá už byla.
            (friday, "za týden v pátek v osm", "2027-01-08 08:00:00"),
            // Datum a „zítra“ mají přednost, den v týdnu ani týden je neposune.
            (
                saturday,
                "za týden v pátek 8. ledna v osm",
                "2027-01-08 08:00:00",
            ),
            (saturday, "za tři dny v pátek v osm", "2027-01-01 08:00:00"),
            (
                saturday,
                "za týden každý pátek v osm",
                "2027-01-01 08:00:00 tydne",
            ),
        ] {
            assert_eq!(
                at_time(text, Now::parse(now).unwrap()),
                expected,
                "„{text}“ {now}"
            );
        }
        // „Co mám za týden v pátek“ čte jen den.
        let day = details("za týden v pátek", now(), false).day;
        assert_eq!(day, Some(Now::days(2027, 1, 1)));
        assert_eq!(at("za týden"), "2026-12-30 09:00:00");
        assert_eq!(at("příští pátek"), "2027-01-01 09:00:00");
    }

    #[test]
    fn several_weekdays_repeat() {
        for (text, expected) in [
            ("každé pondělí a středu v osm", "2026-12-28 08:00:00 0b1010"),
            (
                "každé pondělí a každou středu v osm",
                "2026-12-28 08:00:00 0b1010",
            ),
            (
                "každé pondělí a ve středu v osm",
                "2026-12-28 08:00:00 0b1010",
            ),
            // Dnešní středa ještě platí.
            (
                "každé pondělí a středu v jedenáct",
                "2026-12-23 11:00:00 0b1010",
            ),
            (
                "každé úterý, čtvrtek a sobotu v osm",
                "2026-12-24 08:00:00 0b1010100",
            ),
            (
                "příští týden každou středu a pátek v osm",
                "2026-12-30 08:00:00 0b101000",
            ),
            (
                "každé pondělí a středu každý týden v osm",
                "2026-12-28 08:00:00 0b1010",
            ),
            // Půlnoc patří k večeru předtím, takže se posunou všechny dny.
            (
                "každé pondělí a středu ve dvanáct v noci",
                "2026-12-24 00:00:00 0b10100",
            ),
            ("každé pondělí v osm", "2026-12-28 08:00:00 tydne"),
            ("každé pondělí a pondělí v osm", "2026-12-28 08:00:00 tydne"),
            (
                "každé pondělí, úterý, středu, čtvrtek a pátek v osm",
                "2026-12-24 08:00:00 pracovni",
            ),
            (
                "každé pondělí, úterý, středu, čtvrtek, pátek, sobotu a neděli v osm",
                "2026-12-24 08:00:00 denne",
            ),
            ("každé druhé pondělí", "Unsupported"),
            ("každé pondělí a každou druhou středu", "Unsupported"),
        ] {
            assert_eq!(at(text), expected, "„{text}“");
        }
        let rest = find("každé pondělí a středu v osm vynést koš", now(), false).1;
        assert_eq!(rest.join(" "), "vynést koš");
        let rest = find("každé pondělí v osm oběd a středu volno", now(), false).1;
        assert_eq!(rest.join(" "), "oběd a středu volno");

        let day = |t: &str| Now::parse(t).unwrap().stamp();
        let (monday, wednesday) = (day("2026-12-28 08:00"), day("2026-12-30 08:00"));
        assert_eq!(next(monday, Repeat::Dny(0b1010)), wednesday);
        assert_eq!(
            next(wednesday, Repeat::Dny(0b1010)),
            day("2027-01-04 08:00")
        );
        for (days, expected) in [
            (0b1010, "každé pondělí a středu v 8:00"),
            (0b1010100, "každé úterý, čtvrtek a sobotu v 8:00"),
            (0b11, "každé pondělí a neděli v 8:00"),
        ] {
            assert_eq!(describe(monday, Repeat::Dny(days), now()), expected);
        }
    }

    #[test]
    fn listed_days_start_on_a_listed_day() {
        for (text, expected) in [
            (
                "od zítra každé pondělí a středu v osm",
                "2026-12-28 08:00:00 0b1010",
            ),
            (
                "každé pondělí a středu od 1. ledna v osm",
                "2027-01-04 08:00:00 0b1010",
            ),
            // Zítřek ve výčtu je, takže platí.
            (
                "od zítra každé pondělí a čtvrtek v osm",
                "2026-12-24 08:00:00 0b10010",
            ),
        ] {
            assert_eq!(at(text), expected, "„{text}“");
        }
    }

    #[test]
    fn default_hour_does_not_add_another_week() {
        let friday = Now::parse("2026-12-25 10:00").unwrap();
        for (text, expected) in [
            ("za týden v pátek", "2027-01-01 09:00:00"),
            ("v pátek za dva týdny", "2027-01-08 09:00:00"),
            // Řečené ráno už dnes bylo.
            ("za týden v pátek ráno", "2027-01-08 08:00:00"),
            ("v pátek", "2027-01-01 09:00:00"),
        ] {
            assert_eq!(at_time(text, friday), expected, "„{text}“");
        }
    }

    #[test]
    fn week_in_the_content_does_not_move_the_day() {
        for (text, expected) in [
            ("v pátek poslat výkaz za týden", "2026-12-25 09:00:00"),
            (
                "v pátek v pět vyplnit hodiny za týden",
                "2026-12-25 17:00:00",
            ),
            ("v pondělí zaplatit obědy za 14 dní", "2026-12-28 09:00:00"),
            // Mezi týdnem a dnem smí být jen další určení času.
            ("v pátek v osm za týden poslat výkaz", "2027-01-01 08:00:00"),
            ("za týden ráno v pátek", "2027-01-01 08:00:00"),
        ] {
            assert_eq!(at(text), expected, "„{text}“");
        }
        let day = details("v pátek poslat výkaz za týden", now(), false).day;
        assert_eq!(day, Some(Now::days(2026, 12, 25)));
    }

    #[test]
    fn small_words_between_week_and_day_keep_the_shift() {
        for text in [
            "za týden mi v pátek v osm připomeň vynést koš",
            "za týden mi připomeň v pátek v osm vynést koš",
            "za týden mě v pátek v osm vzbuď",
            "za týden bych chtěl v pátek v osm zavolat",
            "za týden mám v pátek v osm zubaře, dej to do kalendáře",
            "v pátek mi za týden v osm připomeň vynést koš",
        ] {
            assert_eq!(at(text), "2027-01-01 08:00:00", "„{text}“");
        }
        // Dva různé termíny, ne posun.
        assert_eq!(at("v pátek a za týden zavolat"), "2026-12-25 09:00:00");
    }

    #[test]
    fn midnight_moves_listed_working_days() {
        for (text, expected) in [
            (
                "každé pondělí, úterý, středu, čtvrtek a pátek ve dvanáct v noci",
                "2026-12-24 00:00:00 0b1111100",
            ),
            (
                "každé pondělí, úterý, středu, čtvrtek a pátek o půlnoci",
                "2026-12-24 00:00:00 0b1111100",
            ),
            // Neděle až čtvrtek v noci jsou půlnoci pracovních dnů.
            (
                "každou neděli, pondělí, úterý, středu a čtvrtek ve dvanáct v noci",
                "2026-12-24 00:00:00 pracovni",
            ),
        ] {
            assert_eq!(at(text), expected, "„{text}“");
        }
    }

    #[test]
    fn old_records_load() {
        for (text, repeat) in [
            ("\"jednou\"", Repeat::Jednou),
            ("\"denne\"", Repeat::Denne),
            ("\"pracovni\"", Repeat::Pracovni),
            ("\"tydne\"", Repeat::Tydne),
            ("{\"dny\":10}", Repeat::Dny(10)),
        ] {
            assert_eq!(serde_json::from_str::<Repeat>(text).unwrap(), repeat);
            assert_eq!(serde_json::to_string(&repeat).unwrap(), text);
        }
        // Poškozený záznam bez dnů nesmí zastavit čas.
        assert_eq!(next(0, Repeat::Dny(0)), 7 * DAY);
    }

    #[test]
    fn spoken_numbers() {
        for (words, expected) in [
            (&["40"][..], Some((40, 1))),
            (&["ctiricet"], Some((40, 1))),
            (&["dvacet", "1"], Some((21, 2))),
            (&["dvacet", "okno"], Some((20, 1))),
            (&["okno"], None),
            (&[], None),
        ] {
            let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
            assert_eq!(number(&words), expected, "{words:?}");
        }
    }

    #[test]
    fn alarm_means_morning_and_night_wraps() {
        let late = Now::parse("2026-12-23 23:00").unwrap();
        for (text, alarm, expected) in [
            ("v šest", true, "2026-12-24 06:00:00"),
            ("na sedmou", true, "2026-12-24 07:00:00"),
            ("zítra na 6", true, "2026-12-24 06:00:00"),
            ("v osm", false, "2026-12-24 08:00:00"),
            ("dnes v noci ve dvě", false, "2026-12-24 02:00:00"),
        ] {
            let Found::At(when) = find(text, late, alarm).0 else {
                panic!("{text}")
            };
            assert_eq!(Now::from_stamp(when.at).written(), expected, "{text}");
        }
    }

    #[test]
    fn passed_weekday_moves_and_night_belongs_to_the_evening_before() {
        let friday = Now::parse("2026-12-25 16:00").unwrap();
        let after_midnight = Now::parse("2026-12-23 00:10").unwrap();
        for (now, text, expected) in [
            (friday, "v pátek ve tři", "2027-01-01 15:00:00"),
            (friday, "v pátek v pět", "2026-12-25 17:00:00"),
            (after_midnight, "dnes v noci ve dvě", "2026-12-23 02:00:00"),
            (after_midnight, "v půl jedné v noci", "2026-12-23 00:30:00"),
            (after_midnight, "ve dvanáct v noci", "2026-12-24 00:00:00"),
        ] {
            let Found::At(when) = find(text, now, false).0 else {
                panic!("{text}")
            };
            assert_eq!(Now::from_stamp(when.at).written(), expected, "{text}");
        }
        // Den řečený datem nebo slovem „dnes“ se neposouvá.
        for text in ["v pátek 25. prosince ve tři", "dnes ve tři"] {
            assert_eq!(find(text, friday, false).0, Found::Past, "{text}");
        }
    }

    #[test]
    fn week_is_not_weekly() {
        for (text, weekly) in [
            ("do konce týdne", false),
            ("do konce tydne", false),
            ("během týdne", false),
            ("z minulého týdne", false),
            ("na konci tydne", false),
            ("z tohoto týdne", false),
            ("do tydne", false),
            ("týdne", false),
            ("třikrát týdně", true),
            ("jednou tydne", true),
            ("týdně", true),
            ("každého týdne", true),
        ] {
            let repeats =
                matches!(find(text, now(), false).0, Found::At(w) if w.repeat == Repeat::Tydne);
            assert_eq!(repeats, weekly, "„{text}“");
        }
    }

    #[test]
    fn the_rest_of_the_sentence_survives() {
        for (text, rest) in [
            ("zítra v osm zavolat mámě", "zavolat mámě"),
            ("koupit 8 rohlíků zítra ve 14:30", "koupit 8 rohlíků"),
            ("v pátek stůl na 4 osoby", "stůl na 4 osoby"),
            ("24. 12. v 17 hodin štědrý večer", "štědrý večer"),
        ] {
            let left = find(text, now(), false).1.join(" ");
            // „večer“ se bere jako čas, v textu smí chybět.
            assert!(
                rest.starts_with(&left) && !left.is_empty(),
                "{text}: {left}"
            );
        }
    }

    #[test]
    fn repeats_and_descriptions() {
        let friday = Now::parse("2026-12-25 09:00").unwrap().stamp();
        assert_eq!(
            Now::from_stamp(next(friday, Repeat::Pracovni)).written(),
            "2026-12-28 09:00:00"
        );
        let say = |t: &str, r| describe(Now::parse(t).unwrap().stamp(), r, now());
        assert_eq!(say("2026-12-24 08:00", Repeat::Jednou), "zítra v 8:00");
        assert_eq!(say("2026-12-23 20:00", Repeat::Jednou), "dnes ve 20:00");
        assert_eq!(
            say("2026-12-30 15:05", Repeat::Jednou),
            "ve středu 30. prosince v 15:05"
        );
        assert_eq!(
            say("2026-12-28 08:00", Repeat::Tydne),
            "každé pondělí v 8:00"
        );
    }

    #[test]
    fn times_are_described_in_english() {
        use crate::reply::{Lang, count, within};
        within(Lang::En, || {
            let say = |t: &str, r| describe(Now::parse(t).unwrap().stamp(), r, now());
            assert_eq!(say("2026-12-24 08:00", Repeat::Jednou), "tomorrow at 8:00");
            assert_eq!(
                say("2026-12-28 08:00", Repeat::Tydne),
                "every Monday at 8:00"
            );
            assert_eq!(
                say("2026-12-24 09:00", Repeat::Pracovni),
                "every weekday at 9:00"
            );
            assert_eq!(say("2026-12-24 07:00", Repeat::Denne), "every day at 7:00");
            assert_eq!(say("2026-12-22 07:00", Repeat::Jednou), "yesterday at 7:00");
            assert_eq!(say("2026-12-23 20:00", Repeat::Jednou), "today at 20:00");
            assert_eq!(
                say("2026-12-25 12:00", Repeat::Jednou),
                "the day after tomorrow at 12:00"
            );
            assert_eq!(
                say("2026-12-30 15:05", Repeat::Jednou),
                "on Wednesday 30 December at 15:05"
            );
            assert_eq!(
                say("2026-12-28 08:00", Repeat::Dny(0b10_1010)),
                "every Monday, Wednesday and Friday at 8:00"
            );
            assert_eq!(now().date(), "Wednesday 23 December 2026");
            assert_eq!(crate::timers::spoken(600), "10 minutes");
            assert_eq!(crate::timers::spoken(3600), "1 hour");
            assert_eq!(
                crate::timers::spoken(3661),
                "1 hour and 1 minute and 1 second"
            );
            assert_eq!(crate::timers::spoken(0), "0 seconds");
            assert_eq!(count(1, "reminder", "reminders"), "1 reminder");
            assert_eq!(count(3, "reminder", "reminders"), "3 reminders");
            assert_eq!(crate::week::count(3, "item", "items", "items"), "3 items");
            assert_eq!(crate::week::count(3, "one", "few", "many"), "3 many");
            assert_eq!(crate::spending::decimal(1.25), "1.25");
        });
        assert_eq!(crate::week::count(3, "one", "few", "many"), "3 few");
        assert_eq!(crate::spending::decimal(1.25), "1,25");
    }

    #[test]
    fn details_keep_the_spoken_time() {
        let said = |text: &str| {
            let all = details(text, now(), false);
            (all.clock, all.part)
        };
        assert_eq!(said("v osm"), (Some((8, 0)), None));
        assert_eq!(said("v osm ráno"), (Some((8, 0)), Some(Part::Morning)));
        assert_eq!(said("ráno"), (None, Some(Part::Morning)));
        let late = details("dnes v osm", Now::parse("2026-12-23 21:00").unwrap(), false);
        assert_eq!(late.found, Found::Past);
        assert_eq!(late.day, Some(now().stamp().div_euclid(DAY)));
        assert_eq!(late.clock, Some((8, 0)));
    }
}
