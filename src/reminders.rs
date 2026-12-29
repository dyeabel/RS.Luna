//! Připomínky na datum a hodinu. Jsou v databázi, takže přežijí restart počítače.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    db::Db,
    matcher::{normalize, word_similarity},
    reply::{self, Lang, Text},
    say,
    undo::Change,
    when::{self, Found, Part, Repeat, When},
    wording::Entry,
};

const TABLE: &str = "pripominky";
const MAX: usize = 100;
const MAX_LENGTH: usize = 300;
/// Kolik jich Luna přečte najednou.
pub(crate) const SPOKEN: usize = 5;
/// Později už se připomínka ohlásí jako zmeškaná.
const LATE: i64 = 3 * 60;
const PASSED: Text = Text(
    "Ten čas už minul. Na kdy to má být?",
    "That time has already passed. When should it be?",
);
pub(crate) const WHEN: Text = Text("Na kdy to má být?", "When should it be?");
/// Otázka na konci [`UNSUPPORTED`], podle ní se z opakování udělá úkol.
pub(crate) const WHEN_THEN: Text = Text(" Kdy se mám ozvat?", " When should I remind you?");
const UNSUPPORTED: Text = Text(
    "Tohle opakování u připomínek neumím, jen každý den, ve všední dny nebo \
     v určené dny v týdnu. Kdy se mám ozvat?",
    "I cannot repeat a reminder like this, only every day, on weekdays or on chosen \
     days of the week. When should I remind you?",
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    /// „2026-12-24 08:00:00“, místní čas
    kdy: String,
    pub text: String,
    #[serde(default)]
    opakovat: Repeat,
    /// Ohlásí se, až uživatel přijde domů, nejdřív ale v den `kdy`.
    #[serde(default)]
    doma: bool,
    /// Odložený nejbližší výskyt opakované, zápis jako `kdy`. Po ohlášení se vymaže.
    #[serde(default)]
    odlozeno: Option<String>,
    /// Řeč, ve které byla založená, tou se i ohlásí.
    #[serde(default)]
    pub(crate) jazyk: Lang,
}

/// Kam se co odkládá, v sekundách.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Moved {
    At(i64),
    /// Půlnoc nového dne, hodina zůstává.
    Day(i64),
    /// Hodina od půlnoci, den zůstává.
    Clock(i64),
    By(i64),
}

impl Moved {
    fn from(self, at: i64) -> i64 {
        match self {
            Self::At(new) => new,
            Self::Day(day) => day + at.rem_euclid(DAY),
            Self::Clock(clock) => at.div_euclid(DAY) * DAY + clock,
            Self::By(seconds) => at.saturating_add(seconds),
        }
    }
}

fn stamp_of(text: &str) -> i64 {
    Now::parse(text).map_or(0, Now::stamp)
}

fn written(at: i64) -> String {
    Now::from_stamp(at).written()
}

/// Odloží nejbližší výskyt a vrátí jeho nový čas. Jednorázové se přepíše `kdy`. Opakovaná
/// řada přejde na další výskyt a nový čas stojí zvlášť v `later`; když tam už jeden je, mění
/// se jen on. S `day_only` („až přijdu domů“) se posune jen den.
pub(crate) fn move_time(
    kdy: &mut String,
    later: &mut Option<String>,
    repeat: Repeat,
    to: Moved,
    now: Now,
    day_only: bool,
) -> Result<i64> {
    let today = now.stamp().div_euclid(DAY) * DAY;
    let mut base = stamp_of(later.as_deref().unwrap_or(kdy));
    // Domácí, na kterou se dlouho nepřišlo, platí ještě dnes a počítá se odtud.
    if day_only {
        base = base.max(today);
    }
    let mut new = to.from(base);
    let mut floor = now.stamp() + 1;
    if day_only {
        new = new.div_euclid(DAY) * DAY;
        floor = today;
    }
    ensure!(new >= floor, PASSED.now());
    if repeat == Repeat::Jednou {
        *kdy = written(new);
    } else {
        let mut series = stamp_of(kdy);
        if later.is_none() {
            series = when::next(series, repeat);
        }
        // Domácí řada by po příchodu zazněla ještě dnes.
        while day_only && series < today + DAY {
            series = when::next(series, repeat);
        }
        *kdy = written(series);
        *later = Some(written(new));
    }
    Ok(new)
}

/// Časy, které už nastaly: odložený se vymaže a opakovaná řada přejde na příště.
/// Vrátí poslední z nich.
pub(crate) fn pass(
    kdy: &mut String,
    later: &mut Option<String>,
    repeat: Repeat,
    now: Now,
) -> Option<i64> {
    let mut passed = later
        .as_deref()
        .map(stamp_of)
        .filter(|at| *at <= now.stamp());
    if passed.is_some() {
        *later = None;
    }
    let mut at = stamp_of(kdy);
    if at <= now.stamp() {
        passed = passed.max(Some(at));
        if repeat != Repeat::Jednou {
            while at <= now.stamp() {
                at = when::next(at, repeat);
            }
            *kdy = written(at);
        }
    }
    passed
}

/// Jako [`when::describe`], den v příštím týdnu ale bez data: „v úterý v 9:00“.
pub(crate) fn soon(at: i64, now: Now) -> String {
    let said = when::describe(at, Repeat::Jednou, now);
    match at.div_euclid(DAY) - now.stamp().div_euclid(DAY) {
        3..=6 => said.replacen(&format!(" {}", Now::from_stamp(at).day_and_month()), "", 1),
        _ => said,
    }
}

impl Reminder {
    fn at(&self) -> i64 {
        stamp_of(&self.kdy)
    }

    /// Odložený výskyt, pokud nějaký čeká.
    fn later(&self) -> Option<i64> {
        self.odlozeno.as_deref().map(stamp_of)
    }

    /// Bližší z obou časů.
    fn next_at(&self) -> i64 {
        self.later().map_or(self.at(), |later| later.min(self.at()))
    }

    /// Přišel na ni čas podle hodin?
    fn is_due(&self, now: Now) -> bool {
        !self.doma && self.next_at() <= now.stamp()
    }

    /// Kdy zazní odložený výskyt a jak se to řekne.
    pub(crate) fn postponed(&self, now: Now) -> Option<(i64, String)> {
        let at = self.later()?;
        let said = match self.doma {
            true => homecoming(at, Repeat::Jednou, now),
            false => when::describe(at, Repeat::Jednou, now),
        };
        Some((at, said))
    }

    pub(crate) fn when(&self, now: Now) -> String {
        if self.doma {
            homecoming(self.at(), self.opakovat, now)
        } else {
            when::describe(self.at(), self.opakovat, now)
        }
    }
}

/// „až přijdete domů“, „zítra, až přijdete domů“
fn homecoming(from: i64, repeat: Repeat, now: Now) -> String {
    let day = |at: i64| at.div_euclid(DAY);
    if repeat == Repeat::Jednou && day(from) <= day(now.stamp()) {
        return say!("až přijdete domů", "when you get home");
    }
    let day = when::describe(from, repeat, now);
    let clock = Text(" v", " at ").now();
    let day = day.rsplit_once(clock).map_or(day.as_str(), |(day, _)| day);
    say!("{day}, až přijdete domů", "{day}, when you get home")
}

impl Reminder {
    fn what(&self) -> &str {
        match self.text.trim_end_matches(['.', '!']) {
            "" => Text("čas vypršel", "time is up").now(),
            text => text,
        }
    }

    fn announced(&self) -> String {
        reply::within(self.jazyk, || {
            say!("Připomínka: {}.", "Reminder: {}.", self.what())
        })
    }

    pub fn new(at: i64, text: &str, repeat: Repeat, home: bool) -> Self {
        let at = if home { at.div_euclid(DAY) * DAY } else { at };
        Self {
            kdy: Now::from_stamp(at).written(),
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
            opakovat: repeat,
            doma: home,
            odlozeno: None,
            jazyk: reply::current(),
        }
    }

    /// Podle čeho ji akce najde přesně, i když se jich víc jmenuje stejně. Opakovaná a domácí
    /// má navíc řádek, aby nesplynula s jednorázovou. V textu konec řádku být nemůže.
    pub fn id(&self) -> String {
        let id = format!("{} {}", self.kdy, self.text);
        match (self.opakovat, self.doma) {
            (Repeat::Jednou, false) => id,
            (repeat, home) => format!("{id}\n{repeat:?} {home}"),
        }
    }

    /// „zítra v 8:00 zavolat mámě“
    pub(crate) fn label(&self, now: Now) -> String {
        format!("{} {}", self.when(now), self.text)
            .trim_end()
            .into()
    }

    pub(crate) fn is_alarm(&self) -> bool {
        normalize(&self.text) == ["budicek"]
    }

    /// Ozve se v ten den?
    fn falls_on(&self, day: i64) -> bool {
        falls_on(self.at(), self.opakovat, day)
    }

    /// Čím se vybírá ze seznamu.
    pub(crate) fn entry(&self, now: Now) -> Entry {
        // Která čeká na příchod domů od dřívějška, platí ještě dnes.
        let at = match self.doma && self.opakovat == Repeat::Jednou {
            true => self.at().max(now.stamp().div_euclid(DAY) * DAY),
            false => self.at(),
        };
        Entry {
            name: self.text.clone(),
            at: Some(at),
            repeats: Some(self.opakovat),
            clock: !self.doma,
        }
    }

    /// Jsou v ní všechna tahle slova?
    fn has_words(&self, wanted: &[String]) -> bool {
        let text = normalize(&self.text);
        // Kratší začátek stačí, ať projde „zubaře“ i „zubař“.
        wanted.iter().all(|w| {
            text.iter().any(|t| {
                word_similarity(w, t) > 0.0
                    || (w.len() >= 4 && t.len() >= 4 && w.get(..4) == t.get(..4))
            })
        })
    }
}

/// Připadne to na ten den, když to poprvé je v čase `at`?
pub(crate) fn falls_on(mut at: i64, repeat: Repeat, day: i64) -> bool {
    while at.div_euclid(DAY) < day && repeat != Repeat::Jednou {
        at = when::next(at, repeat);
    }
    at.div_euclid(DAY) == day
}

/// „Připomínky: zítra v 8:00 zavolat mámě. A ještě další: 2.“
pub(crate) fn enumerate(title: &str, mut said: Vec<String>) -> String {
    let more = match said.len().saturating_sub(SPOKEN) {
        0 => String::new(),
        n => say!(" A ještě další: {n}.", " And {n} more."),
    };
    said.truncate(SPOKEN);
    format!("{title}: {}.{more}", said.join("; "))
}

/// Slovesa, kterými se připomínka ruší, jak je vrátí [`normalize`].
pub const CANCEL: [&str; 10] = [
    "zrus",
    "zruste",
    "smaz",
    "smazte",
    "vimaz",
    "vimazte",
    "odeber",
    "odeberte",
    "odstran",
    "odstrante",
];

/// Je to [`Reminder::id`], a ne slova uživatele?
pub fn is_id(text: &str) -> bool {
    text.get(..19).is_some_and(|at| Now::parse(at).is_ok())
}

/// Den, který znamená přídavné jméno: „zítřejší“ → „zitra“.
pub fn day_named(word: &str) -> Option<&'static str> {
    const DAYS: [(&str, &str); 12] = [
        ("dnesn", "dnes"),
        ("zitrejs", "zitra"),
        ("zejtrejs", "zitra"),
        ("pozitrejs", "pozitri"),
        ("pozejtrejs", "pozitri"),
        ("pondeln", "pondeli"),
        ("utern", "uteri"),
        ("stredecn", "stredu"),
        ("ctvrtecn", "ctvrtek"),
        ("patecn", "patek"),
        ("sobotn", "sobotu"),
        ("nedeln", "nedeli"),
    ];
    let known = DAYS.iter().find(|(stem, _)| word.starts_with(stem));
    known.map(|(_, day)| *day)
}

/// Kolikátou z `count` věcí slovo znamená: „druhou“ je 1, „poslední“ ta na konci.
pub fn position(word: &str, count: usize) -> Option<usize> {
    if word.starts_with("posledni") {
        return count.checked_sub(1);
    }
    let ends =
        |stem: &str, ends: &[&str]| word.strip_prefix(stem).is_some_and(|e| ends.contains(&e));
    let soft = ["", "ho", "mu", "m"];
    let hard = ["i", "a", "e", "ou", "eho", "em", "im", "ej"];
    [
        ends("prvni", &soft),
        ends("druh", &hard),
        ends("treti", &soft),
        ends("ctvrt", &hard),
        ends("pat", &hard),
    ]
    .iter()
    .position(|is| *is)
}

/// Co dotaz říká o čase připomínky a která slova k času nepatří.
struct Asked {
    day: Option<i64>,
    clock: Option<(u32, u32)>,
    part: Option<Part>,
    repeat: Repeat,
    alarm: bool,
    words: Vec<String>,
}

fn is_alarm_word(word: &str) -> bool {
    word.starts_with("budik") || word.starts_with("budic")
}

/// Slova dotazu, která se hledají v textu připomínky.
fn content<'a>(words: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut words: Vec<String> = words.flat_map(normalize).collect();
    words.retain(|w| !["na", "v", "ve", "o"].contains(&w.as_str()) && !is_alarm_word(w));
    words
}

/// Zbude v dotazu po dni, hodině a části dne něco, co se hledá v textu?
pub(crate) fn names_something(query: &str, now: Now) -> bool {
    let words = Asked::read(query, now).words;
    words.iter().any(|w| !crate::wording::is_small(w))
}

impl Asked {
    fn read(query: &str, now: Now) -> Self {
        // Pravidlo úvodní „na“ vynechává, „8“ je ale čas jen s ním.
        let mut said = vec!["na"];
        let mut alarm = false;
        for raw in query.split_whitespace() {
            let plain = normalize(raw).concat();
            if is_alarm_word(&plain) {
                alarm = true;
                continue;
            }
            match day_named(&plain) {
                Some(day) => {
                    // Den v týdnu se pozná jen za předložkou, „příští páteční“ ji nesmí mít.
                    let next = said
                        .last()
                        .is_some_and(|w| normalize(w).concat().starts_with("prist"));
                    said.extend((!next).then_some("v"));
                    said.push(day);
                }
                None => {
                    // „V 8.10.“ na konci věty je hodina, „na 24.12.“ datum.
                    let bare = raw.trim_end_matches('.');
                    let lead = said.last().map(|w| normalize(w).concat());
                    let hour = alarm || lead.is_some_and(|w| ["v", "ve", "o"].contains(&&*w));
                    said.push(if hour && bare.contains('.') {
                        bare
                    } else {
                        raw
                    });
                }
            }
        }
        let all = when::details(&said.join(" "), now, true);
        Self {
            day: all.day,
            clock: all.clock,
            part: all.part,
            // Hodina, která už dnes minula, hledání nevadí, proto se čas z `found` nebere.
            repeat: match all.found {
                Found::At(when) => when.repeat,
                _ => Repeat::Jednou,
            },
            alarm,
            words: content(all.rest.iter().map(String::as_str)),
        }
    }

    fn is_timed(&self) -> bool {
        self.day.is_some()
            || self.clock.is_some()
            || self.part.is_some()
            || self.repeat != Repeat::Jednou
    }

    fn fits(&self, r: &Reminder) -> bool {
        // Po příchodu domů se ozve kdykoli, hodinu nemá.
        if r.doma && (self.clock.is_some() || self.part.is_some()) {
            return false;
        }
        let minute = (r.at().rem_euclid(DAY) / 60) as u32;
        if let Some((h, m)) = self.clock {
            // „V osm“ může být i večer. U budíku platí hodina přesně, dokud nezazní část dne.
            let both = (1..=12).contains(&h) && (!self.alarm || self.part.is_some());
            let later = (h + 12) % 24;
            if minute != h * 60 + m && !(both && minute == later * 60 + m) {
                return false;
            }
        }
        if self
            .part
            .is_some_and(|p| !covers(p, minute, self.clock.is_some()))
        {
            return false;
        }
        if self.repeat != Repeat::Jednou {
            let weekday = |day: i64| day.rem_euclid(7);
            let same_day = |day| weekday(day) == weekday(r.at().div_euclid(DAY));
            return r.opakovat == self.repeat
                && (self.repeat != Repeat::Tydne || self.day.is_none_or(same_day));
        }
        let night = matches!(self.part, Some(Part::Night | Part::Midnight)) && minute <= 5 * 60;
        self.day
            .is_none_or(|day| r.falls_on(day) || night && r.falls_on(day + 1))
    }
}

/// Patří minuta dne do téhle jeho části? Se slyšenou hodinou je ráno i „v deset ráno“.
pub(crate) fn covers(part: Part, minute: u32, with_clock: bool) -> bool {
    let between = |from: u32, to: u32| (from * 60..=to * 60).contains(&minute);
    match part {
        Part::Morning => minute < if with_clock { 12 } else { 10 } * 60,
        Part::Forenoon => between(8, 12),
        Part::Noon => between(11, 13),
        Part::Afternoon => between(12, 18),
        Part::Evening => minute >= 17 * 60,
        Part::Night | Part::Midnight => minute >= 21 * 60 || minute <= 5 * 60,
    }
}

/// Zazněl v dotazu čas?
pub fn is_timed(query: &str, now: Now) -> bool {
    Asked::read(query, now).is_timed()
}

/// Zazněl v dotazu čas a nic jiného?
pub fn is_time(query: &str, now: Now) -> bool {
    let asked = Asked::read(query, now);
    asked.is_timed() && asked.words.is_empty()
}

/// Připomínky, které dotaz může myslet, podle času. Platí první způsob, který něco najde.
fn search(list: &[Reminder], query: &str, now: Now) -> Vec<Reminder> {
    let mut all: Vec<Reminder> = Vec::new();
    for r in list {
        if !all.iter().any(|known| known.id() == r.id()) {
            all.push(r.clone());
        }
    }
    if is_id(query) {
        all.retain(|r| r.id() == query);
        return all;
    }
    let only = |fits: &dyn Fn(&Reminder) -> bool| -> Vec<Reminder> {
        all.iter().filter(|r| fits(r)).cloned().collect()
    };
    // Celé znění má přednost před připomínkou, která ho jen obsahuje.
    let wanted = normalize(query);
    let exact = only(&|r| !wanted.is_empty() && normalize(&r.text) == wanted);
    if exact.len() == 1 {
        return exact;
    }
    let asked = Asked::read(query, now);
    let named = |r: &Reminder| !asked.alarm || r.is_alarm();
    if asked.is_timed() {
        let hits = only(&|r| named(r) && asked.fits(r) && r.has_words(&asked.words));
        if !hits.is_empty() {
            return hits;
        }
    }
    let words = content(query.split_whitespace());
    only(&|r| named(r) && r.has_words(&words))
}

/// Jediná připomínka, kterou dotaz myslí.
fn one(list: &[Reminder], query: &str, now: Now) -> Result<Reminder> {
    ensure!(
        !list.is_empty(),
        say!("Žádné připomínky nemáte.", "You have no reminders.")
    );
    let mut hits = search(list, query, now);
    match hits.len() {
        0 => anyhow::bail!(say!(
            "Takovou připomínku nemám. Mám: {}.",
            "I do not have that reminder. I have: {}.",
            listed(list, now)
        )),
        1 => Ok(hits.remove(0)),
        _ => anyhow::bail!(say!(
            "Je jich víc, řekněte kterou: {}.",
            "There are several, say which one: {}.",
            listed(&hits, now)
        )),
    }
}

/// Nejvýš čtyři připomínky i s časem za sebou.
fn listed(all: &[Reminder], now: Now) -> String {
    let labels: Vec<String> = all.iter().take(4).map(|r| r.label(now)).collect();
    labels.join("; ")
}

pub struct Reminders {
    db: Db,
    list: Mutex<Vec<Reminder>>,
    /// Naposledy ohlášená, kvůli „odlož to o deset minut“.
    last: Mutex<Option<String>>,
    /// Příchod domů pozná jen spárovaný telefon.
    pub has_phone: AtomicBool,
}

impl Reminders {
    pub fn open(db: Db) -> Result<Self> {
        let list: Vec<Reminder> = db.load(TABLE)?;
        for r in &list {
            for at in std::iter::once(&r.kdy).chain(&r.odlozeno) {
                Now::parse(at).with_context(|| format!("připomínka „{}“", r.text))?; // jen česky: chyba při startu, jde do logu
            }
        }
        Ok(Self {
            db,
            list: Mutex::new(list),
            last: Mutex::new(None),
            has_phone: AtomicBool::new(false),
        })
    }

    /// S `home` se ohlásí až po příchodu domů, nejdřív ale v den `at`.
    pub fn add(&self, at: i64, text: &str, repeat: Repeat, home: bool, now: Now) -> Result<String> {
        let new = Reminder::new(at, text, repeat, home);
        ensure!(
            home || at > now.stamp(),
            say!("ten čas už minul", "that time has already passed")
        );
        ensure!(
            new.text.chars().count() <= MAX_LENGTH,
            say!(
                "příliš dlouhé, nejvýš {MAX_LENGTH} znaků",
                "too long, at most {MAX_LENGTH} characters"
            )
        );
        let mut list = self.list.lock().unwrap();
        ensure!(
            list.len() < MAX,
            say!(
                "připomínek je už příliš mnoho",
                "there are too many reminders already"
            )
        );
        let mut next = list.clone();
        next.push(new.clone());
        next.sort_by_key(Reminder::next_at);
        self.db.save(TABLE, &next)?;
        *list = next;
        let when = new.when(now);
        let mut said = if new.text.is_empty() {
            say!("Připomenu se {when}.", "I will remind you {when}.")
        } else {
            say!(
                "Připomenu {when}: {}.",
                "I will remind you {when}: {}.",
                new.text
            )
        };
        if home && !self.has_phone.load(Ordering::Relaxed) {
            said += Text(
                " Poznám to ale jen podle telefonu a žádný spárovaný není.",
                " I can only tell that from your phone, though, and none is paired.",
            )
            .now();
        }
        Ok(said)
    }

    pub fn waits_for_home(&self) -> bool {
        self.list.lock().unwrap().iter().any(|r| r.doma)
    }

    /// Uživatel přišel domů. Vrátí, co se mu má připomenout, a ohlásí to i [`Self::due`].
    pub fn came_home(&self, now: Now) -> Result<Vec<String>> {
        let mut list = self.list.lock().unwrap();
        let (mut said, mut next) = (Vec::new(), Vec::new());
        for r in list.iter().cloned() {
            if !r.doma || r.next_at() > now.stamp() {
                next.push(r);
                continue;
            }
            said.push(r.announced());
            if r.opakovat != Repeat::Jednou {
                // Odložený výskyt, který teprve přijde, v řadě zůstane.
                let mut again = r.clone();
                pass(&mut again.kdy, &mut again.odlozeno, r.opakovat, now);
                next.push(again);
            }
            next.push(Reminder {
                kdy: now.written(),
                opakovat: Repeat::Jednou,
                doma: false,
                odlozeno: None,
                ..r
            });
        }
        if !said.is_empty() {
            next.sort_by_key(Reminder::next_at);
            self.db.save(TABLE, &next)?;
            *list = next;
        }
        Ok(said)
    }

    /// Co se má právě teď ohlásit, včetně toho, co propadlo při vypnutém počítači.
    #[cfg(test)]
    pub fn due(&self, now: Now) -> Vec<String> {
        self.due_in(now).into_iter().map(|(said, _)| said).collect()
    }

    /// Jako `due`, a u každého řeč, ve které zazní.
    pub fn due_in(&self, now: Now) -> Vec<(String, Lang)> {
        let mut list = self.list.lock().unwrap();
        if !list.iter().any(|r| r.is_due(now)) {
            return Vec::new();
        }
        let (mut said, mut next) = (Vec::new(), Vec::new());
        for mut r in list.drain(..) {
            if !r.is_due(now) {
                next.push(r);
                continue;
            }
            // Dva časy, které nastaly naráz, zazní jednou.
            let at = pass(&mut r.kdy, &mut r.odlozeno, r.opakovat, now).unwrap_or_default();
            let text = if now.stamp() - at > LATE {
                reply::within(r.jazyk, || {
                    let when = when::describe(at, Repeat::Jednou, now);
                    say!(
                        "Zmeškaná připomínka, {when}: {}.",
                        "Missed reminder, {when}: {}.",
                        r.what()
                    )
                })
            } else {
                r.announced()
            };
            said.push((text, r.jazyk));
            *self.last.lock().unwrap() = Some(r.text.clone());
            if r.opakovat != Repeat::Jednou {
                next.push(r);
            }
        }
        next.sort_by_key(Reminder::next_at);
        *list = next;
        if let Err(e) = self.db.save(TABLE, &list) {
            crate::problem!(
                "připomínky nejdou uložit: {e:#}";
                "the reminders cannot be saved: {e:#}"
            );
        }
        said
    }

    /// Kdy se co ohlásí. Opakované připomínky rozepíše na `days` dní dopředu.
    #[cfg(test)]
    pub fn upcoming(&self, now: Now, days: i64) -> Vec<(i64, String)> {
        let all = self.upcoming_in(now, days).into_iter();
        all.map(|(at, said, _)| (at, said)).collect()
    }

    pub fn upcoming_in(&self, now: Now, days: i64) -> Vec<(i64, String, Lang)> {
        let end = now.stamp() + days * DAY;
        let mut all = Vec::new();
        for r in self.list.lock().unwrap().iter().filter(|r| !r.doma) {
            let mut at = r.at();
            loop {
                // Co se má říct právě teď, to už telefon ví nebo se to řekne samo.
                if at > now.stamp() {
                    all.push((at, r.announced(), r.jazyk));
                }
                at = when::next(at, r.opakovat);
                if r.opakovat == Repeat::Jednou || at > end {
                    break;
                }
            }
            if let Some(at) = r.later().filter(|at| *at > now.stamp()) {
                let later = (at, r.announced(), r.jazyk);
                if !all.contains(&later) {
                    all.push(later);
                }
            }
        }
        all
    }

    /// Co zazní od dne `from` do dne `to`, seřazené podle času.
    pub fn on(&self, from: i64, to: i64) -> Vec<(i64, String)> {
        let day = DAY;
        let mut all = Vec::new();
        for r in self.list.lock().unwrap().iter().filter(|r| !r.doma) {
            let mut at = r.at();
            while at < (to + 1) * day {
                if at >= from * day {
                    all.push((at, r.what().to_string()));
                }
                if r.opakovat == Repeat::Jednou {
                    break;
                }
                at = when::next(at, r.opakovat);
            }
            let days = from * day..(to + 1) * day;
            if let Some(at) = r.later().filter(|at| days.contains(at)) {
                let later = (at, r.what().to_string());
                if !all.contains(&later) {
                    all.push(later);
                }
            }
        }
        all.sort_by_key(|(at, _)| *at);
        all
    }

    pub fn last(&self) -> Option<String> {
        self.last.lock().unwrap().clone()
    }

    /// Co připadá na dnešek, s hodinou.
    pub fn today(&self, now: Now) -> Vec<String> {
        let day = now.stamp().div_euclid(DAY);
        let list = self.list.lock().unwrap();
        let mut all: Vec<(i64, &str)> = list
            .iter()
            .filter(|r| !r.doma)
            .flat_map(|r| {
                let later = r.later().filter(|at| *at != r.at());
                [Some(r.at()), later].map(|at| at.map(|at| (at, r.text.as_str())))
            })
            .flatten()
            .filter(|(at, _)| at.div_euclid(DAY) == day)
            .collect();
        all.sort_by_key(|(at, _)| *at);
        all.into_iter()
            .map(|(at, text)| say!("v {} {text}", "at {} {text}", Now::from_stamp(at).time()))
            .collect()
    }

    pub fn spoken(&self, now: Now) -> String {
        let list = self.list.lock().unwrap();
        if list.is_empty() {
            return say!("Žádné připomínky nemáte.", "You have no reminders.");
        }
        let title = Text("Připomínky", "Reminders").now();
        enumerate(title, list.iter().map(|r| r.label(now)).collect())
    }

    /// Připomínky, které dotaz může myslet: podle [`Reminder::id`], času i slov z textu.
    /// Bez dotazu všechny.
    pub fn matching(&self, query: &str, now: Now) -> Vec<Reminder> {
        search(&self.list.lock().unwrap(), query, now)
    }

    /// Totéž jen mezi nabídnutými. Vrátí jejich pořadí v `ids`.
    pub fn narrow(&self, text: &str, ids: &[String], now: Now) -> Vec<usize> {
        if normalize(text).is_empty() {
            return Vec::new();
        }
        let mut offered = self.all();
        offered.retain(|r| ids.contains(&r.id()));
        let hits = search(&offered, text, now).into_iter();
        hits.filter_map(|r| ids.iter().position(|id| *id == r.id()))
            .collect()
    }

    /// „zítra v 8:00 zavolat mámě“
    pub fn label(&self, id: &str, now: Now) -> Option<String> {
        let list = self.list.lock().unwrap();
        list.iter().find(|r| r.id() == id).map(|r| r.label(now))
    }

    /// Zruší připomínku, kterou dotaz myslí, viz [`Self::matching`]. Jen když je jediná.
    pub fn cancel(&self, query: &str, now: Now) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        let gone = one(&list, query, now)?;
        let mut next = list.clone();
        next.retain(|r| r.id() != gone.id());
        self.db.save(TABLE, &next)?;
        *list = next;
        Ok(say!(
            "Zrušeno: {}.",
            "Cancelled: {}.",
            gone.label(now).trim_end_matches('.')
        ))
    }

    /// [`Reminder::id`] jediné, kterou dotaz myslí.
    pub fn only(&self, query: &str, now: Now) -> Result<String> {
        one(&self.list.lock().unwrap(), query, now).map(|r| r.id())
    }

    /// Posune původní záznam, u opakované jen nejbližší výskyt.
    pub fn postpone(&self, id: &str, to: Moved, now: Now) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        let mut next = list.clone();
        let r = next.iter_mut().find(|r| r.id() == id);
        let r = r.context(say!(
            "takovou připomínku nemám",
            "I do not have that reminder"
        ))?;
        let new = move_time(&mut r.kdy, &mut r.odlozeno, r.opakovat, to, now, r.doma)?;
        let when = match r.doma {
            true => homecoming(new, Repeat::Jednou, now),
            false => soon(new, now),
        };
        let what = r.what();
        let said = match r.opakovat {
            Repeat::Jednou => say!(
                "Odloženo, připomenu {when}: {what}.",
                "Snoozed, I will remind you {when}: {what}."
            ),
            _ => say!(
                "Jen jednou připomenu {when}: {what}. Pak zase {}.",
                "Just this once I will remind you {when}: {what}. Then again {}.",
                r.when(now)
            ),
        };
        next.sort_by_key(Reminder::next_at);
        self.db.save(TABLE, &next)?;
        *list = next;
        Ok(said)
    }

    pub fn all(&self) -> Vec<Reminder> {
        self.list.lock().unwrap().clone()
    }

    /// Vrátí dřívější změnu. Opakovaná, na kterou mezitím přišel čas, zazní až příště,
    /// jednorázová se už nevrátí. Odložení, které mezitím zaznělo nebo jehož původní čas
    /// nastal, se nevrací vůbec.
    /// `false`, když se nevrátilo nic.
    pub fn put_back(&self, change: &Change<Reminder>, now: Now) -> Result<bool> {
        let past = |r: &Reminder| change.is_removed(r) && r.is_due(now);
        let mut list = self.list.lock().unwrap();
        // Posunutá: stejná věc zmizela i přibyla. Nová podoba už v seznamu není, takže
        // zazněla, nebo by vrácením do minulosti odložené připomenutí zmizelo.
        let same = |a: &Reminder, b: &Reminder| {
            a.text == b.text && a.opakovat == b.opakovat && a.doma == b.doma
        };
        let lost = change.added().iter().any(|new| {
            change
                .removed()
                .any(|old| same(old, new) && (!list.contains(new) || old.is_due(now)))
        });
        if lost {
            return Ok(false);
        }
        let mut next = change.undone(&list);
        next.retain(|r| r.opakovat != Repeat::Jednou || !past(r));
        for r in next.iter_mut().filter(|r| past(r)) {
            pass(&mut r.kdy, &mut r.odlozeno, r.opakovat, now);
        }
        next.sort_by_key(Reminder::next_at);
        let changed = next != *list;
        self.db.save(TABLE, &next)?;
        *list = next;
        Ok(changed)
    }

    pub fn cancel_all(&self) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        if list.is_empty() {
            return Ok(say!("Žádné připomínky nemáte.", "You have no reminders."));
        }
        self.db.save::<Reminder>(TABLE, &[])?;
        list.clear();
        Ok(say!(
            "Všechny připomínky jsou zrušené.",
            "All reminders are cancelled."
        ))
    }
}

#[derive(Debug, PartialEq)]
pub enum Request {
    Set {
        at: i64,
        text: String,
        repeat: Repeat,
        /// Až po příchodu domů, nejdřív ale v den `at`.
        home: bool,
    },
    /// Chybí čas nebo už minul. Odpověď se připojí za `sentence`.
    AskWhen {
        question: &'static str,
        sentence: String,
    },
}

/// Najde „až přijdu domů“ a vrátí větu bez toho. Den, který je uvnitř, v ní zůstane.
///
/// Platí jen příchod uživatele, „až přijde Petr domů“ telefon nepozná.
pub fn without_homecoming(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    let is = |i: usize, all: &[&str]| plain.get(i).is_some_and(|w| all.contains(&w.as_str()));
    let verbs = [
        "prijdu",
        "prijdem",
        "prijdeme",
        "prijedu",
        "prijedem",
        "prijedeme",
        "dorazim",
        "dorazime",
        "vratim",
        "vratime",
        "budu",
        "budem",
        "budeme",
        "dojdu",
        "dojdem",
        "dojdeme",
        "dojedu",
        "dojedeme",
        "dostanu",
        "dostaneme",
    ];
    for start in 0..words.len() {
        let arrival = is(start, &["po"]) && is(start + 1, &["prichodu", "prijezdu", "navratu"]);
        if !arrival && !is(start, &["az", "jakmile", "kdiz"]) {
            continue;
        }
        let Some(home) =
            (start + 1..words.len().min(start + 8)).find(|i| is(*i, &["domu", "doma"]))
        else {
            continue;
        };
        if !arrival && !(start + 1..home).any(|i| is(i, &verbs)) {
            continue;
        }
        let day = (start + 1..home).filter(|i| {
            [
                "dnes", "zitr", "pozitr", "pondel", "uter", "stred", "ctvrt", "patek", "sobot",
                "nedel",
            ]
            .iter()
            .any(|d| plain[*i].starts_with(d))
        });
        // „domů z práce“
        let end = home + if is(home + 1, &["z", "ze"]) { 3 } else { 1 };
        let kept = (0..start)
            .chain(day)
            .chain(end.min(words.len())..words.len());
        return Some(kept.map(|i| words[i]).collect::<Vec<_>>().join(" "));
    }
    None
}

/// Odkdy platí připomínka po příchodu domů. Hodina ve větě nic neznamená.
pub fn home_from(rest: &str, now: Now) -> (i64, Repeat) {
    match when::find(rest, now, false).0 {
        Found::At(When { at, repeat }) => (at, repeat),
        _ => (now.stamp(), Repeat::Jednou),
    }
}

/// Slovo, které v žádosti znamená budík, podstatné jméno i sloveso.
fn wakes(word: &str) -> bool {
    is_alarm_word(word) || word.starts_with("vzbud") || word.starts_with("probud")
}

/// Mluví věta o budíku? „V šest“ je u něj ráno a „na sedm“ hodina.
pub fn is_alarm(text: &str) -> bool {
    normalize(text).iter().any(|w| wakes(w))
}

/// Pozná žádost o připomenutí („připomeň mi zítra v osm zavolat mámě“).
///
/// `last` je naposledy ohlášená připomínka pro „odlož to“.
pub fn request(text: &str, last: Option<String>, now: Now) -> Option<Request> {
    let words = normalize(text);
    let starts = |w: &str, parts: &[&str]| parts.iter().any(|p| w.starts_with(p));
    let postpone = words.iter().any(|w| starts(w, &["odloz"]));
    let is_trigger = |i: usize| {
        let w = words[i].as_str();
        starts(w, &["pripomen", "pripominku", "upozorn", "odloz"])
            || wakes(w)
            || (starts(w, &["vedet"]) && words[..i].iter().any(|w| w == "dej" || w == "dejte"))
    };
    let alarm = words.iter().any(|w| wakes(w));
    // Takové anglické opakování si vezme model, jinak by připomínka zazněla jen jednou.
    if !(0..words.len()).any(is_trigger)
        || crate::english::has_unread_repeat(text)
        || words.iter().any(|w| {
            w == "nechci"
                || (w.starts_with("ne") && starts(&w[2..], &["pripom", "upoz", "bud", "vzbud"]))
        })
    {
        return None;
    }

    // „odlož to o půl hodiny“
    let text = if postpone {
        &text.replace(" o ", " za ")
    } else {
        text
    };
    let at_home = without_homecoming(text);
    let text = at_home.as_deref().unwrap_or(text);
    let (found, rest) = when::find(text, now, alarm);
    // Před žádostí smí být jen čas a zdvořilost, jinak je to jiná věta.
    let plain: Vec<String> = rest.iter().map(|w| normalize(w).concat()).collect();
    let lead = plain
        .iter()
        .take_while(|w| {
            starts(
                w,
                &[
                    "pripomen",
                    "pripominku",
                    "upozorn",
                    "odloz",
                    "nastav",
                    "vitvor",
                    "pridej",
                    "udelej",
                    "nezapomen",
                    "budik",
                    "budic",
                    "vzbud",
                    "probud",
                    "prosim",
                    "luno",
                    "luna",
                ],
            ) || [
                "mi",
                "me",
                "mne",
                "nam",
                "nas",
                "se",
                "si",
                "te",
                "dej",
                "dejte",
                "vedet",
                "at",
                "muzes",
                "muzete",
                "umis",
                "umite",
                "dokazes",
                "udelat",
                "vitvorit",
                "mohl",
                "mohla",
                "bis",
                "chci",
                "potrebuji",
                "tak",
                "hej",
                "a",
                "na",
                "novou",
                "jednu",
                "o",
                "to",
                "ji",
                // „Remind me to…“, „wake me up“
                "that",
                "about",
                "up",
                "please",
                "",
            ]
            .contains(&w.as_str())
        })
        .count();
    let has_trigger = plain[..lead]
        .iter()
        .any(|w| starts(w, &["pripomen", "pripominku", "upozorn", "odloz", "vedet"]) || wakes(w));
    if !has_trigger {
        return None;
    }
    let mut skip = lead;
    let word = |i: usize| plain.get(i).map_or("", String::as_str);
    // „že mám zubaře“ → „zubaře“, „abych koupil“ → „koupil“
    if word(skip) == "ze" {
        skip += 1;
        skip += usize::from(["mam", "musim", "mame", "musime", "je"].contains(&word(skip)));
    } else if ["abich", "abichom"].contains(&word(skip)) {
        skip += 1;
    }
    // „připomínku za pět minut, která mi zazní na telefonu“ popisuje připomínku, ne její text.
    let described = plain[skip..].first().is_some_and(|w| w.starts_with("kter"))
        && plain[skip..]
            .iter()
            .any(|w| starts(w, &["zazni", "zazvon", "ozve", "prijde", "ukaze", "objevi"]));
    if described {
        skip = rest.len();
    }
    let mut what = rest[skip..]
        .join(" ")
        .trim_matches([',', '.', '!', '?', ' '])
        .to_string();
    if what.is_empty() && alarm {
        what = "budíček".into(); // jen česky: ukládá se a pozná se podle něj budík
    }
    // „Odlož to“ a „připomeň mi to za deset minut“ patří k poslední připomínce.
    let about_last = postpone || plain[..lead].iter().any(|w| w == "to" || w == "ji");
    if what.is_empty() && about_last {
        what = last?;
    }
    let ask = |question| {
        let sentence = if alarm {
            "vzbuď mě".into() // jen česky: věta se čte znovu jako povel
        } else {
            format!("připomeň mi {what}") // jen česky: věta se čte znovu jako povel
        };
        Some(Request::AskWhen { question, sentence })
    };
    if found == Found::Unsupported {
        return ask(UNSUPPORTED.now());
    }
    if at_home.is_some() {
        let (at, repeat) = home_from(text, now);
        return Some(Request::Set {
            at,
            text: what,
            repeat,
            home: true,
        });
    }
    match found {
        Found::At(When { at, repeat }) => Some(Request::Set {
            at,
            text: what,
            repeat,
            home: false,
        }),
        Found::Nothing if postpone => Some(Request::Set {
            at: now.stamp() + 600,
            text: what,
            repeat: Repeat::Jednou,
            home: false,
        }),
        Found::Past => ask(PASSED.now()),
        // „Připomeň mi, kdo napsal Babičku“ je otázka na znalosti.
        Found::Nothing if crate::guard::is_question(&what) => None,
        Found::Nothing | Found::Unsupported => ask(WHEN.now()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;
    use crate::when::tests::now;

    fn ask(text: &str) -> String {
        match request(text, Some("vypnout troubu".into()), now()) {
            Some(Request::Set {
                at,
                text,
                repeat,
                home,
            }) => {
                let when = match home {
                    true => homecoming(at, repeat, now()),
                    false => when::describe(at, repeat, now()),
                };
                format!("{when} | {text}")
            }
            Some(Request::AskWhen { .. }) => "kdy?".into(),
            None => "-".into(),
        }
    }

    #[test]
    fn old_records_are_czech() {
        let old = |json: &str| serde_json::from_str::<Reminder>(json).unwrap().jazyk;
        assert_eq!(
            old(r#"{"kdy":"2026-12-24 08:00:00","text":"koš"}"#),
            Lang::Cs
        );
        let routine = r#"{"kdy":"2026-12-24 08:00:00","veta":"zesil","opakovat":"jednou"}"#;
        let routine = serde_json::from_str::<crate::routines::Routine>(routine).unwrap();
        assert_eq!(routine.jazyk, Lang::Cs);
        let timer = r#"{"ends":1,"seconds":60,"label":""}"#;
        let timer = serde_json::from_str::<crate::timers::Timer>(timer).unwrap();
        assert_eq!(timer.jazyk, Lang::Cs);

        let db = Db::in_memory(crate::settings::Store::in_memory());
        let reminders = Reminders::open(db.clone()).unwrap();
        let now = Now::parse("2026-12-23 10:00:00").unwrap();
        reply::within(Lang::En, || {
            reminders.add(now.stamp() + 60, "koš", Repeat::Jednou, false, now)
        })
        .unwrap();
        let again = Reminders::open(db).unwrap();
        assert_eq!(again.all()[0].jazyk, Lang::En);
    }

    #[test]
    fn arrival_home_is_understood() {
        for (said, expected) in [
            (
                "Připomeň mi, až přijdu domů, vyndat prádlo.",
                "až přijdete domů | vyndat prádlo",
            ),
            (
                "Až dorazím domů, připomeň mi zavolat mámě.",
                "až přijdete domů | zavolat mámě",
            ),
            (
                "připomeň mi zalít kytky, až se vrátím z práce domů",
                "až přijdete domů | zalít kytky",
            ),
            (
                "připomeň mi zalít kytky až přijedu domů z práce",
                "až přijdete domů | zalít kytky",
            ),
            (
                "Připomeň mi po příchodu domů, že mám nakrmit kočku",
                "až přijdete domů | nakrmit kočku",
            ),
            (
                "připomeň mi až budu doma nabít kolo",
                "až přijdete domů | nabít kolo",
            ),
            (
                "připomeň mi až zítra přijdu domů vynést koš",
                "zítra, až přijdete domů | vynést koš",
            ),
            (
                "připomeň mi každý den až přijdu domů vitamíny",
                "každý den, až přijdete domů | vitamíny",
            ),
            (
                "odlož to až přijdu domů",
                "až přijdete domů | vypnout troubu",
            ),
            ("připomeň mi, až budu doma", "až přijdete domů | "),
            // Příchod někoho jiného telefon nepozná.
            ("Připomeň mi, až přijde Petr domů, klíče", "kdy?"),
            ("Až přijdu domů, zapni hudbu", "-"),
            (
                "Připomeň mi zítra v osm, že budu doma sám",
                "zítra v 8:00 | budu doma sám",
            ),
        ] {
            assert_eq!(ask(said), expected, "{said}");
        }
    }

    #[test]
    fn home_reminder_waits_for_arrival() {
        let reminders = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        let now = now();
        let add = |days: i64, text: &str, repeat| {
            let at = now.stamp() + days * DAY;
            reminders.add(at, text, repeat, true, now).unwrap()
        };
        assert!(add(0, "koš", Repeat::Jednou).contains("žádný spárovaný není"));
        reminders.has_phone.store(true, Ordering::Relaxed);
        assert_eq!(
            add(1, "kolo", Repeat::Jednou),
            "Připomenu zítra, až přijdete domů: kolo."
        );
        add(0, "vitamíny", Repeat::Denne);
        // Podle hodin se neohlásí nikdy a do plánu telefonu nepatří.
        assert!(reminders.due(now).is_empty() && reminders.upcoming(now, 7).is_empty());
        assert!(reminders.today(now).is_empty() && reminders.waits_for_home());
        let said = reminders.came_home(now).unwrap();
        assert_eq!(said, ["Připomínka: koš.", "Připomínka: vitamíny."]);
        assert_eq!(reminders.due(now), said);
        assert!(reminders.due(now).is_empty() && reminders.came_home(now).unwrap().is_empty());
        let tomorrow = Now::from_stamp(now.stamp() + DAY);
        assert_eq!(reminders.came_home(tomorrow).unwrap().len(), 2);
        assert_eq!(reminders.due(tomorrow).len(), 2);
        assert!(
            reminders
                .cancel("vitamíny", tomorrow)
                .unwrap()
                .contains("každý den, až přijdete")
        );
        assert!(!reminders.waits_for_home());
    }

    #[test]
    fn phone_gets_a_week_of_repeated_reminders() {
        let reminders = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        let start = now().stamp();
        let add = |after: i64, text: &str, repeat| {
            reminders
                .add(start + after, text, repeat, false, now())
                .unwrap();
        };
        add(3600, "léky.", Repeat::Denne);
        add(30 * DAY, "", Repeat::Jednou);
        let upcoming = reminders.upcoming(now(), 7);
        assert_eq!(upcoming.len(), 8);
        assert_eq!(upcoming[0], (start + 3600, "Připomínka: léky.".into()));
        assert_eq!(upcoming[7].1, "Připomínka: čas vypršel.");
    }

    #[test]
    fn requests_are_understood() {
        for (text, expected) in [
            (
                "Připomeň mi zítra v osm zavolat mámě.",
                "zítra v 8:00 | zavolat mámě",
            ),
            (
                "Připomeň mi zavolat mámě zítra v osm.",
                "zítra v 8:00 | zavolat mámě",
            ),
            (
                "Zítra v osm mi připomeň zavolat mámě",
                "zítra v 8:00 | zavolat mámě",
            ),
            (
                "připomeň mi, že mám v pátek v 15:00 zubaře",
                "pozítří v 15:00 | zubaře",
            ),
            (
                "připomeň mi za dvacet minut vypnout troubu",
                "dnes v 10:20 | vypnout troubu",
            ),
            (
                "Připomeň mi každý den v sedm večer léky",
                "každý den v 19:00 | léky",
            ),
            (
                "nastav připomínku na zítra na 9:30 porada",
                "zítra v 9:30 | porada",
            ),
            (
                "dej mi zítra v deset vědět, že volá Petr",
                "zítra v 10:00 | volá Petr",
            ),
            ("vzbuď mě zítra v šest", "zítra v 6:00 | budíček"),
            ("nastav budík na sedm", "zítra v 7:00 | budíček"),
            ("odlož to", "dnes v 10:10 | vypnout troubu"),
            ("odlož to o půl hodiny", "dnes v 10:30 | vypnout troubu"),
            ("připomeň mi to za hodinu", "dnes v 11:00 | vypnout troubu"),
            ("připomeň mi koupit mléko", "kdy?"),
            ("připomeň mi každého patnáctého zaplatit nájem", "kdy?"),
            ("připomeň mi každý druhý den v osm zalít kytky", "kdy?"),
            (
                "připomeň mi každý druhý den, až přijdu domů, zalít kytky",
                "kdy?",
            ),
            (
                "připomeň mi každý týden v pátek v osm vynést koš",
                "každý pátek v 8:00 | vynést koš",
            ),
            ("připomeň mi dnes v 9 ráno snídani", "kdy?"),
            ("připomeň mi, kdo napsal Babičku", "-"),
            ("nepřipomínej mi to", "-"),
            ("ztlum zvuk a připomeň mi zítra v osm mámu", "-"),
            ("jaké mám připomínky", "-"),
            ("zruš připomínku na zítra", "-"),
            ("zítra v osm mám zubaře", "-"),
            ("dej mi vědět", "kdy?"),
        ] {
            assert_eq!(ask(text), expected, "„{text}“");
        }
    }

    #[test]
    fn reminders_survive_restart_and_report_what_was_missed() {
        let db = Db::in_memory(Store::in_memory());
        let at = |t: &str| Now::parse(t).unwrap();
        let r = Reminders::open(db.clone()).unwrap();
        r.add(
            at("2026-12-23 11:00").stamp(),
            "zubař",
            Repeat::Jednou,
            false,
            now(),
        )
        .unwrap();
        r.add(
            at("2026-12-23 12:00").stamp(),
            "léky",
            Repeat::Denne,
            false,
            now(),
        )
        .unwrap();
        assert!(
            r.add(now().stamp(), "x", Repeat::Jednou, false, now())
                .is_err()
        );
        assert!(r.due(now()).is_empty());

        let r = Reminders::open(db.clone()).unwrap();
        assert_eq!(r.due(at("2026-12-23 11:00")), ["Připomínka: zubař."]);
        assert_eq!(r.last().unwrap(), "zubař");
        // Počítač byl dva dny vypnutý: ohlásí se jednou a platí dál.
        assert_eq!(
            r.due(at("2026-12-25 13:00")),
            ["Zmeškaná připomínka, ve středu 23. prosince ve 12:00: léky."]
        );
        assert!(r.due(at("2026-12-25 13:01")).is_empty());
        let r = Reminders::open(db.clone()).unwrap();
        assert_eq!(r.spoken(now()), "Připomínky: každý den ve 12:00 léky.");
    }

    #[test]
    fn reminder_repeats_on_several_days() {
        let db = Db::in_memory(Store::in_memory());
        let r = Reminders::open(db.clone()).unwrap();
        let said = "připomeň mi každé pondělí a středu v osm vynést koš";
        let Some(Request::Set {
            at, text, repeat, ..
        }) = request(said, None, now())
        else {
            panic!()
        };
        let said = r.add(at, &text, repeat, false, now()).unwrap();
        assert!(said.contains("každé pondělí a středu v 8:00"), "{said}");
        let monday = Now::parse("2026-12-28 08:00").unwrap();
        assert_eq!(r.due(monday), ["Připomínka: vynést koš."]);
        // Totéž po restartu.
        let r = Reminders::open(db).unwrap();
        assert_eq!(r.all()[0].kdy, "2026-12-30 08:00:00");
        assert_eq!(
            r.spoken(monday),
            "Připomínky: každé pondělí a středu v 8:00 vynést koš."
        );
    }

    #[test]
    fn only_the_named_one_is_cancelled() {
        let r = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        assert!(r.cancel("", now()).is_err());
        let tomorrow = now().stamp() + 86_400;
        for text in ["objednat zubaře", "zavolat mámě"] {
            r.add(tomorrow, text, Repeat::Jednou, false, now()).unwrap();
        }
        assert!(r.cancel("", now()).unwrap_err().to_string().contains("víc"));
        assert!(r.cancel("auto", now()).is_err());
        assert_eq!(
            r.cancel("zubař", now()).unwrap(),
            "Zrušeno: zítra v 10:00 objednat zubaře."
        );
        // Celé znění není nejasné, i když ho obsahuje i jiná připomínka.
        let longer = "zavolat mámě a tátovi";
        r.add(tomorrow, longer, Repeat::Jednou, false, now())
            .unwrap();
        assert!(r.cancel("mámě", now()).is_err());
        r.cancel("zavolat mámě", now()).unwrap();
        assert!(r.cancel("", now()).unwrap().contains("tátovi"));
        assert_eq!(r.spoken(now()), "Žádné připomínky nemáte.");
    }

    #[test]
    fn returned_reminder_waits_for_its_next_time() {
        let r = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        let at = now().stamp() + 600;
        r.add(at, "léky", Repeat::Denne, false, now()).unwrap();
        r.add(at, "zubař", Repeat::Jednou, false, now()).unwrap();
        let before = r.all();
        r.cancel_all().unwrap();
        let change = Change::between(&before, &[]).unwrap();
        // Mezitím přišel čas obou.
        assert!(r.put_back(&change, Now::from_stamp(at + 300)).unwrap());
        let back: Vec<_> = r.all().iter().map(|r| (r.at(), r.text.clone())).collect();
        assert_eq!(back, [(at + 86_400, "léky".to_string())]);
    }

    fn list(items: &[(&str, &str, Repeat)]) -> Reminders {
        let r = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        let long_ago = Now::parse("2026-12-01 00:00").unwrap();
        for (at, text, repeat) in items {
            let at = Now::parse(at).unwrap().stamp();
            r.add(at, text, *repeat, false, long_ago).unwrap();
        }
        r
    }

    fn once<'a>(items: &[(&'a str, &'a str)]) -> Reminders {
        let items: Vec<_> = items
            .iter()
            .map(|(a, t)| (*a, *t, Repeat::Jednou))
            .collect();
        list(&items)
    }

    /// Časy nalezených připomínek bez roku a vteřin.
    fn hits(r: &Reminders, query: &str, now: Now) -> Vec<String> {
        let found = r.matching(query, now).into_iter();
        found.map(|r| r.kdy[5..16].to_string()).collect()
    }

    #[test]
    fn reminder_is_found_by_its_time() {
        let r = once(&[
            ("2026-12-24 08:00", "zavolat mámě"),
            ("2026-12-24 10:00", "zubař"),
            ("2026-12-25 09:00", "zubař"),
        ]);
        let (mum, dentist, friday) = ("12-24 08:00", "12-24 10:00", "12-25 09:00");
        for (query, expected) in [
            ("zitra", vec![mum, dentist]),
            ("zitra v osm", vec![mum]),
            ("zavolat mame na zitra v osm", vec![mum]),
            ("zitrejsi", vec![mum, dentist]),
            ("zubare v patek", vec![friday]),
            ("patecni", vec![friday]),
            ("zubar", vec![dentist, friday]),
            ("v jedenact", vec![]),
            ("8:00", vec![mum]),
            // Pravidlo úvodní „na“ vynechá.
            ("8", vec![mum]),
            ("", vec![mum, dentist, friday]),
        ] {
            assert_eq!(hits(&r, query, now()), expected, "{query}");
        }
        assert!(r.cancel("zubar", now()).is_err());
        assert_eq!(
            r.cancel("zubare v patek", now()).unwrap(),
            "Zrušeno: pozítří v 9:00 zubař."
        );
        // Číslo v textu není čas.
        let r = once(&[("2026-12-24 10:00", "koupit 8 rohlíků")]);
        assert_eq!(hits(&r, "8 rohliku", now()).len(), 1);
    }

    #[test]
    fn hour_without_part_of_day_fits_both_halves() {
        let r = once(&[("2026-12-24 20:00", "léky")]);
        assert_eq!(hits(&r, "v osm", now()), ["12-24 20:00"]);
        let r = once(&[
            ("2026-12-24 08:00", "léky"),
            ("2026-12-24 12:00", "oběd"),
            ("2026-12-24 20:00", "léky"),
        ]);
        let (morning, noon, evening) = ("12-24 08:00", "12-24 12:00", "12-24 20:00");
        for (query, expected) in [
            ("v osm", vec![morning, evening]),
            ("v osm vecer", vec![evening]),
            ("v osm rano", vec![morning]),
            ("vecer", vec![evening]),
            ("rano", vec![morning]),
            ("v poledne", vec![noon]),
        ] {
            assert_eq!(hits(&r, query, now()), expected, "{query}");
        }
    }

    #[test]
    fn night_belongs_to_the_day_before() {
        let r = once(&[
            ("2026-12-25 02:00", "krmení"),
            ("2026-12-25 14:00", "krmení"),
        ]);
        assert_eq!(hits(&r, "zitra v noci", now()), ["12-25 02:00"]);
        assert_eq!(hits(&r, "zitra", now()).len(), 0);
    }

    #[test]
    fn passed_hour_today_still_finds_the_reminder() {
        for (at, query, time) in [
            ("2026-12-23 20:00", "dnesni v osm", "2026-12-23 10:00"),
            ("2026-12-23 17:00", "dnes odpoledne", "2026-12-23 16:00"),
            ("2026-12-23 21:00", "dnes vecer", "2026-12-23 20:00"),
        ] {
            let r = once(&[(at, "léky")]);
            let time = Now::parse(time).unwrap();
            assert_eq!(hits(&r, query, time).len(), 1, "{query}");
        }
    }

    #[test]
    fn whole_repeated_reminder_is_cancelled() {
        let r = list(&[("2026-12-23 08:00", "vzít léky", Repeat::Denne)]);
        assert_eq!(
            r.cancel("na zitra", now()).unwrap(),
            "Zrušeno: každý den v 8:00 vzít léky."
        );
        assert!(r.all().is_empty());
        // „Každé pondělí“ není jiný den ani jednorázová.
        let r = list(&[
            ("2026-12-28 08:00", "koš", Repeat::Tydne),
            ("2026-12-28 09:00", "porada", Repeat::Jednou),
            ("2026-12-29 08:00", "popelnice", Repeat::Tydne),
        ]);
        assert_eq!(hits(&r, "kazde pondeli", now()), ["12-28 08:00"]);
        assert_eq!(hits(&r, "kazdou stredu", now()).len(), 0);
    }

    #[test]
    fn alarm_is_cancelled_by_name() {
        let r = once(&[
            ("2026-12-24 07:00", "budíček"),
            ("2026-12-24 19:00", "večeře"),
        ]);
        assert_eq!(hits(&r, "budik", now()), ["12-24 07:00"]);
        assert_eq!(hits(&r, "budik na sedm", now()), ["12-24 07:00"]);
        assert_eq!(hits(&r, "budik na osm", now()).len(), 0);
        let r = once(&[("2026-12-24 19:00", "budíček")]);
        assert_eq!(hits(&r, "budik na sedm", now()).len(), 0);
        assert_eq!(hits(&r, "budik na sedm vecer", now()).len(), 1);
    }

    #[test]
    fn missing_reminder_names_the_nearest() {
        let r = once(&[
            ("2026-12-24 08:00", "jedna"),
            ("2026-12-24 09:00", "dva"),
            ("2026-12-24 10:00", "tři"),
            ("2026-12-24 11:00", "čtyři"),
            ("2026-12-24 12:00", "zubař"),
        ]);
        assert_eq!(
            r.cancel("kadernik", now()).unwrap_err().to_string(),
            "Takovou připomínku nemám. Mám: zítra v 8:00 jedna; zítra v 9:00 dva; \
             zítra v 10:00 tři; zítra v 11:00 čtyři."
        );
        assert_eq!(r.all().len(), 5);
        let empty = once(&[]).cancel("kadernik", now()).unwrap_err();
        assert_eq!(empty.to_string(), "Žádné připomínky nemáte.");
    }

    #[test]
    fn known_id_never_falls_back_to_words() {
        let r = once(&[
            ("2026-12-24 08:00", "zubař"),
            ("2026-12-25 08:00", "zubař"),
            ("2026-12-25 08:00", "zubař"),
        ]);
        let ids: Vec<String> = r.all().iter().map(Reminder::id).collect();
        assert_eq!(ids[0], "2026-12-24 08:00:00 zubař");
        assert!(is_id(&ids[0]) && !is_id("zubař") && !is_id("8:05"));
        assert_eq!(r.label(&ids[0], now()).unwrap(), "zítra v 8:00 zubař");
        r.cancel(&ids[0], now()).unwrap();
        assert!(r.cancel(&ids[0], now()).is_err());
        assert_eq!(r.label(&ids[0], now()), None);
        assert_eq!(r.matching(&ids[1], now()).len(), 1);
        r.cancel(&ids[1], now()).unwrap();
        assert!(r.all().is_empty());
    }

    #[test]
    fn same_time_and_text_with_another_repeat_stay_apart() {
        let r = list(&[
            ("2026-12-24 08:00", "léky", Repeat::Denne),
            ("2026-12-24 08:00", "léky", Repeat::Jednou),
        ]);
        let home = Now::parse("2026-12-24 00:00").unwrap().stamp();
        r.add(home, "koš", Repeat::Jednou, true, now()).unwrap();
        r.add(home, "koš", Repeat::Jednou, false, now()).unwrap();
        assert_eq!(hits(&r, "leky na zitra", now()).len(), 2);
        assert_eq!(hits(&r, "kos", now()).len(), 2);
        assert!(r.cancel("leky na zitra", now()).is_err());
        let once = Reminder::new(home + 8 * 3600, "léky", Repeat::Jednou, false).id();
        r.cancel(&once, now()).unwrap();
        assert_eq!(
            r.cancel("leky", now()).unwrap(),
            "Zrušeno: každý den v 8:00 léky."
        );
        let at_home = Reminder::new(home, "koš", Repeat::Jednou, true).id();
        assert!(is_id(&at_home));
        r.cancel(&at_home, now()).unwrap();
        assert!(!r.waits_for_home() && r.all().len() == 1);
    }

    #[test]
    fn only_offered_reminders_are_narrowed() {
        let r = once(&[
            ("2026-12-24 08:00", "zubař"),
            ("2026-12-24 09:00", "léky"),
            ("2026-12-25 08:00", "zubař"),
        ]);
        let all = r.all();
        let ids = [all[0].id(), all[2].id()];
        assert_eq!(r.narrow("v patek", &ids, now()), [1]);
        assert_eq!(r.narrow("zitra", &ids, now()), [0]);
        assert_eq!(r.narrow("zubar", &ids, now()), [0, 1]);
        for text in ["leky", ""] {
            assert!(r.narrow(text, &ids, now()).is_empty(), "{text}");
        }
    }

    fn stamp(text: &str) -> Now {
        Now::parse(text).unwrap()
    }

    /// „vynést koš“ každé pondělí v 8:00, nejbližší odložený na úterý 9:00.
    fn postponed(db: &Db) -> (Reminders, String) {
        let r = Reminders::open(db.clone()).unwrap();
        let monday = stamp("2026-12-28 08:00").stamp();
        r.add(monday, "vynést koš", Repeat::Tydne, false, now())
            .unwrap();
        let id = r.all()[0].id();
        let tuesday = Moved::At(stamp("2026-12-29 09:00").stamp());
        let said = r.postpone(&id, tuesday, now()).unwrap();
        (r, said)
    }

    #[test]
    fn only_the_nearest_occurrence_moves() {
        let db = Db::in_memory(Store::in_memory());
        let (r, said) = postponed(&db);
        assert_eq!(
            said,
            "Jen jednou připomenu v úterý v 9:00: vynést koš. Pak zase každé pondělí v 8:00."
        );
        let times = |from: &str, to: &str| {
            let day = |d| stamp(d).stamp().div_euclid(DAY);
            let all = r.on(day(from), day(to)).into_iter();
            all.map(|(at, _)| Now::from_stamp(at).written())
                .collect::<Vec<_>>()
        };
        let both = ["2026-12-29 09:00:00", "2027-01-04 08:00:00"];
        assert_eq!(times("2026-12-28 00:00", "2027-01-04 00:00"), both);
        let upcoming: Vec<_> = r
            .upcoming(now(), 14)
            .into_iter()
            .map(|(at, _)| at)
            .collect();
        for at in both {
            assert!(upcoming.contains(&stamp(&at[..16]).stamp()), "{at}");
        }
        assert_eq!(r.today(stamp("2026-12-29 07:00")), ["v 9:00 vynést koš"]);

        // Druhé odložení posune jen odložený výskyt.
        let id = r.all()[0].id();
        let monday = Moved::At(stamp("2027-01-04 09:00").stamp());
        r.postpone(&id, monday, now()).unwrap();
        assert_eq!(
            r.today(stamp("2027-01-04 07:00")),
            ["v 8:00 vynést koš", "v 9:00 vynést koš"]
        );
        let back = Moved::At(stamp("2026-12-29 09:00").stamp());
        r.postpone(&id, back, now()).unwrap();

        let rings = |at: &str| r.due(stamp(at)).len();
        assert_eq!(rings("2026-12-28 08:00"), 0);
        assert_eq!(rings("2026-12-29 09:00"), 1);
        assert_eq!(rings("2026-12-29 09:01"), 0);
        assert_eq!(rings("2027-01-04 08:00"), 1);
        assert_eq!(rings("2027-01-04 09:00"), 0);
    }

    #[test]
    fn postponed_once_survives_a_restart() {
        let db = Db::in_memory(Store::in_memory());
        drop(postponed(&db));
        let r = Reminders::open(db).unwrap();
        let rings = |at: &str| r.due(stamp(at)).len();
        assert_eq!(rings("2026-12-28 08:00"), 0);
        assert_eq!(rings("2026-12-29 09:00"), 1);
        assert_eq!(rings("2027-01-04 08:00"), 1);
        let old: Reminder =
            serde_json::from_str(r#"{"kdy":"2026-12-28 08:00:00","text":"koš"}"#).unwrap();
        assert_eq!(old.odlozeno, None);
    }

    #[test]
    fn undo_between_the_old_and_the_new_time_keeps_the_postponement() {
        let r = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        let monday = stamp("2026-12-28 08:00").stamp();
        r.add(monday, "vynést koš", Repeat::Tydne, false, now())
            .unwrap();
        let before = r.all();
        let tuesday = Moved::At(stamp("2026-12-29 09:00").stamp());
        r.postpone(&before[0].id(), tuesday, stamp("2026-12-28 07:30"))
            .unwrap();
        let after = r.all();
        let change = Change::between(&before, &after).unwrap();
        assert!(!r.put_back(&change, stamp("2026-12-28 08:10")).unwrap());
        assert_eq!(r.all(), after);
        assert_eq!(r.due(stamp("2026-12-29 09:00")).len(), 1);
    }

    #[test]
    fn coming_home_keeps_a_postponement_still_ahead() {
        let r = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        // Pondělí a čtvrtek, pondělní výskyt odložený na pátek.
        let monday = stamp("2026-12-28 00:00").stamp();
        let both = Repeat::on_days(0b001_0010);
        r.add(monday, "vynést koš", both, true, now()).unwrap();
        let id = r.all()[0].id();
        let friday = Moved::Day(stamp("2027-01-01 00:00").stamp());
        r.postpone(&id, friday, now()).unwrap();
        assert_eq!(r.came_home(stamp("2026-12-31 18:00")).unwrap().len(), 1);
        assert_eq!(r.came_home(stamp("2027-01-01 18:00")).unwrap().len(), 1);
    }

    #[test]
    fn coming_home_drops_the_postponement() {
        let r = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        r.add(now().stamp(), "vynést koš", Repeat::Tydne, true, now())
            .unwrap();
        let id = r.all()[0].id();
        let tomorrow = Moved::Day(stamp("2026-12-24 00:00").stamp());
        r.postpone(&id, tomorrow, now()).unwrap();
        assert!(r.came_home(now()).unwrap().is_empty(), "dnes už ne");
        assert_eq!(r.came_home(stamp("2026-12-24 18:00")).unwrap().len(), 1);
        assert_eq!(r.all().len(), 2);
        assert!(
            r.all().iter().all(|r| r.odlozeno.is_none()),
            "{:?}",
            r.all()
        );
    }
}
