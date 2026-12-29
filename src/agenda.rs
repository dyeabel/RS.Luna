//! Místní kalendář. Vlastní události spravuje Luna, z Protonu je jen čte, viz [`crate::proton`].
//!
//! Když uživatel kalendář čte, do záznamu a ke Claudovi jde jen poznámka, že se četl.

use std::sync::Mutex;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::{DAY, Now},
    db::Db,
    ics::{Event, Freq, Rule},
    matcher::{normalize, word_similarity},
    reply::{Text, count},
    say,
    undo::Change,
    when::{self, Details, Found, Repeat},
};

const TABLE: &str = "kalendar";
const FOREIGN: &str = "kalendar_proton";
const MOST: usize = 2000;
const LONGEST: usize = 300;
/// Bez konce trvá schůzka hodinu.
const HOUR: i64 = 3600;
/// Kdy se hledá volno.
const WORK: (i64, i64) = (8 * HOUR, 18 * HOUR);

/// Po kolika se volno nabízí.
const HALF: i64 = 1800;

/// O kolik smí mít telefon hodiny pozadu, aby o upozornění nepřišel.
const SLOW_CLOCK: i64 = 120;

/// Co se má udělat s vlastním kalendářem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    Add(Event),
    /// Podle slov z názvu, případně jen jeden den opakované události.
    Remove(String, Option<i64>),
    Move(String, Slot),
    /// „O hodinu“: posune o tolik sekund, délka zůstane. S dnem jen událost z toho dne.
    Shift(String, i64, Option<i64>),
    Export,
}

/// Událost, jak ji uživatel vyplnil v telefonu. Časy jsou v sekundách místního času.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    /// Bez označení je to nová událost.
    #[serde(default)]
    pub uid: Option<String>,
    /// Začátek výskytu, který měl uživatel před sebou.
    #[serde(default)]
    pub bylo: Option<i64>,
    pub nazev: String,
    #[serde(default)]
    pub misto: String,
    pub zacatek: i64,
    pub konec: i64,
    pub cely_den: bool,
    /// Jen u nové, u existující se opakování nemění.
    #[serde(default)]
    pub opakovat: Option<Freq>,
}

/// Čas události, jak ho uživatel řekl.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub day: i64,
    /// Sekundy od půlnoci. Bez hodiny je to celý den.
    pub clock: Option<i64>,
    pub length: Option<i64>,
    pub repeat: Option<Rule>,
}

#[derive(Debug, PartialEq)]
pub enum Timing {
    At(Slot),
    Past,
    /// Opakování, které kalendář neumí.
    Unsupported,
    Missing,
}

impl Slot {
    pub fn start(&self) -> i64 {
        self.day * DAY + self.clock.unwrap_or(0)
    }

    pub fn event(&self, name: &str) -> Event {
        let default = if self.clock.is_some() { HOUR } else { DAY };
        Event {
            nazev: name.into(),
            zacatek: self.start(),
            konec: self.start() + self.length.unwrap_or(default),
            cely_den: self.clock.is_none(),
            opakovat: self.repeat.clone(),
            ..Event::default()
        }
    }
}

/// „od devíti“ → „v 9“, jinak s druhým pádem určování času neumí.
fn hour_word(word: &str) -> &str {
    let plain = normalize(word).concat();
    let found = FORMS.iter().find(|(form, _)| *form == plain);
    found.map_or(word, |(_, digits)| digits)
}

// jen česky: tvary, které čte [`crate::when`]
const FORMS: &[(&str, &str)] = &[
    ("jedne", "13"),
    ("dvou", "2"),
    ("tri", "3"),
    ("ctir", "4"),
    ("peti", "5"),
    ("sesti", "6"),
    ("sedmi", "7"),
    ("osmi", "8"),
    ("deviti", "9"),
    ("desiti", "10"),
    ("deseti", "10"),
    ("jedenacti", "11"),
    ("dvanacti", "12"),
    ("trinacti", "13"),
    ("ctrnacti", "14"),
    ("patnacti", "15"),
    ("sestnacti", "16"),
    ("sedmnacti", "17"),
    ("osmnacti", "18"),
    ("devatenacti", "19"),
    ("dvaceti", "20"),
    ("stredi", "středu"),
    ("ctvrtka", "čtvrtek"),
    ("patku", "pátek"),
    ("soboti", "sobotu"),
    ("zitrka", "zítra"),
];

/// Den, hodina, délka a opakování události. Vrátí i slova, která k času nepatří.
pub fn timing(text: &str, now: Now) -> (Timing, Vec<String>) {
    let mut words: Vec<String> = text.split_whitespace().map(String::from).collect();
    let mut length = None;
    let mut every = None;
    // „od devíti do jedenácti“, „od pondělí do středy“
    let part = |words: &[String]| -> Details {
        let said: Vec<&str> = words.iter().map(|w| hour_word(w)).collect();
        when::details(&format!("v {}", said.join(" ")), now, false)
    };
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    let bounds = plain.iter().position(|w| w == "od").and_then(|from| {
        let to = (from + 2..plain.len().min(from + 6)).find(|i| plain[*i] == "do")?;
        Some((from, to))
    });
    let mut last_day = None;
    if let Some((from, to)) = bounds {
        let start = part(&words[from + 1..to]);
        // Konec je nejdelší kus za „do“, který je celý časem.
        let end = (1..=3)
            .rev()
            .filter(|n| to + n < words.len())
            .map(|n| (n, part(&words[to + 1..=to + n])))
            .find(|(_, d)| d.rest.is_empty() && (d.timed || d.day.is_some()));
        let whole = start.rest.is_empty();
        match (end, &start.found) {
            (Some((n, end)), Found::At(first)) if whole && start.timed && end.timed => {
                let Found::At(last) = end.found else {
                    return (Timing::Missing, words);
                };
                let hour = |at: i64| at.rem_euclid(DAY);
                let mut gap = (hour(last.at) - hour(first.at)).rem_euclid(DAY);
                // „Od devíti do dvou“ končí odpoledne.
                if gap > DAY / 2 {
                    gap -= DAY / 2;
                }
                length = Some(if gap == 0 { HOUR } else { gap });
                words[from] = "v".into();
                for word in &mut words[from + 1..to] {
                    *word = hour_word(word).to_string();
                }
                words.drain(to..=to + n);
            }
            (Some((n, end)), _) if !end.timed && end.day.is_some() => {
                // „Od 28. do 30. prosince“ má měsíc jen na konci.
                let bare = words[from + 1].trim_end_matches('.').parse::<i64>().ok();
                let same_month = end
                    .day
                    .zip(bare.filter(|_| to == from + 2))
                    .map(|(day, n)| day - i64::from(Now::from_stamp(day * DAY).day) + n);
                let first = start.day.filter(|_| whole).or(same_month);
                if let (Some(first), Some(last)) = (first, end.day) {
                    let last = if last < first { last + 7 } else { last };
                    last_day = Some((first, last));
                    words.drain(from..=to + n);
                }
            }
            _ => {}
        }
    }
    // „na hodinu“, „na dvě hodiny“, „na celý den“
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    for i in (0..plain.len()).filter(|i| plain[*i] == "na") {
        let Some(n) = (1..=4).filter(|n| i + n < plain.len()).find(|n| {
            let unit = &plain[i + n];
            unit.starts_with("hodin") || unit.starts_with("minut") || unit.starts_with("pulhodin")
        }) else {
            continue;
        };
        let said = format!("za {}", words[i + 1..=i + n].join(" "));
        let found = when::details(&said, now, false);
        if let (Found::At(at), true) = (found.found, found.rest.is_empty()) {
            length = Some(at.at - now.stamp());
            words.drain(i..=i + n);
            break;
        }
    }
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    for (i, word) in plain.iter().enumerate() {
        let next = plain.get(i + 1).map_or("", String::as_str);
        let (rule, n) = match (word.as_str(), next) {
            ("kazdi", "mesic") => (Freq::Mesicne, 2),
            ("kazdi", "rok") => (Freq::Rocne, 2),
            ("mesicne", _) => (Freq::Mesicne, 1),
            ("rocne" | "kazdorocne", _) => (Freq::Rocne, 1),
            _ => continue,
        };
        every = Some(Rule::simple(rule));
        words.drain(i..i + n);
        break;
    }
    if let Some((first, last)) = last_day {
        let slot = Slot {
            day: first,
            clock: None,
            length: Some((last - first + 1) * DAY),
            repeat: every,
        };
        return (Timing::At(slot), words);
    }
    let found = when::details(&words.join(" "), now, false);
    let repeat = |repeat: Repeat, at: i64| {
        let weekday = Now::from_stamp(at).weekday as u8;
        Some(match repeat {
            Repeat::Jednou => return every.clone(),
            Repeat::Denne => Rule::simple(Freq::Denne),
            Repeat::Pracovni => Rule {
                dny: (1..=5).map(|d| (0, d)).collect(),
                ..Rule::simple(Freq::Tydne)
            },
            Repeat::Tydne => Rule {
                dny: vec![(0, weekday)],
                ..Rule::simple(Freq::Tydne)
            },
            Repeat::Dny(days) => Rule {
                dny: (0..7)
                    .filter(|d| days & 1 << d != 0)
                    .map(|d| (0, d))
                    .collect(),
                ..Rule::simple(Freq::Tydne)
            },
        })
    };
    let timing = match found.found {
        Found::At(at) => Timing::At(Slot {
            day: at.at.div_euclid(DAY),
            clock: found.timed.then_some(at.at.rem_euclid(DAY)),
            length: length.filter(|_| found.timed),
            repeat: repeat(at.repeat, at.at),
        }),
        // „Dnes“ bez hodiny je celý den.
        Found::Nothing if found.day.is_some() => Timing::At(Slot {
            day: found.day.unwrap(),
            clock: None,
            length: None,
            repeat: every,
        }),
        Found::Nothing => Timing::Missing,
        Found::Past => Timing::Past,
        Found::Unsupported => Timing::Unsupported,
    };
    (timing, found.rest)
}

/// Jeden výskyt události.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub name: String,
    pub place: String,
    /// Z Protonu, takže ji Luna měnit nemůže.
    pub foreign: bool,
    pub uid: String,
    pub repeats: bool,
}

impl Item {
    /// „9:00–10:00“, „celý den“, u delší události „do 30. prosince“
    pub fn hours(&self) -> String {
        let time = |at| Now::from_stamp(at).time();
        match (self.all_day, self.until()) {
            (true, until) => until.unwrap_or_else(|| say!("celý den", "all day")),
            (false, Some(until)) => format!("{}, {until}", time(self.start)),
            (false, None) => format!("{}–{}", time(self.start), time(self.end)),
        }
    }

    /// Poslední den události, která trvá déle než den. Noční směna mezi ně nepatří.
    fn until(&self) -> Option<String> {
        let last = Now::from_stamp(self.end - 1);
        (self.end - self.start > DAY).then(|| {
            let date = last.day_and_month();
            say!("do {date}", "until {date}")
        })
    }

    pub fn day(&self) -> i64 {
        self.start.div_euclid(DAY)
    }

    /// „v 9:00 Porada (Brno)“
    fn spoken(&self) -> String {
        let place = match self.place.trim() {
            "" => String::new(),
            place => format!(" ({})", place.replace('\n', ", ")),
        };
        let (title, until) = (self.title(), self.until());
        let until = until.as_ref().map_or(String::new(), |u| format!(" {u}"));
        match self.all_day {
            true if !until.is_empty() => format!("{title}{place}{until}"),
            true => say!("celý den {title}{place}", "all day {title}{place}"),
            false => format!("{} {title}{place}{until}", hour(self.start)),
        }
    }

    pub fn title(&self) -> &str {
        match self.name.trim() {
            "" => Text("událost bez názvu", "untitled event").now(),
            name => name,
        }
    }
}

/// „v 9:00“, „ve 14:30“
fn hour(at: i64) -> String {
    let t = Now::from_stamp(at);
    let lead = match t.hour {
        2..=4 | 12..=14 | 20..=23 => "ve",
        _ => "v",
    };
    let time = t.time();
    // jiné údaje: česká předložka
    say!("{lead} {time}", "at {time}")
}

/// „zítra“, „v pátek 1. ledna“
pub fn day_words(day: i64, now: Now) -> String {
    date_words(day, Repeat::Jednou, now)
}

/// Den z [`when::describe`] bez půlnoci.
fn date_words(day: i64, repeat: Repeat, now: Now) -> String {
    let said = when::describe(day * DAY, repeat, now);
    let midnight = Text(" v 0:00", " at 0:00").now();
    said.trim_end_matches(midnight).to_string()
}

pub struct Agenda {
    db: Db,
    own: Mutex<Vec<Event>>,
    foreign: Mutex<Vec<Event>>,
    /// Do kdy už se na začátky upozornilo.
    warned: Mutex<Option<i64>>,
    /// Poslední plán z [`Self::upcoming`].
    planned: Mutex<Vec<(i64, String)>>,
}

impl Agenda {
    pub fn open(db: Db) -> Result<Self> {
        Ok(Self {
            own: Mutex::new(db.load(TABLE)?),
            foreign: Mutex::new(db.load(FOREIGN)?),
            warned: Mutex::new(None),
            planned: Mutex::default(),
            db,
        })
    }

    pub fn all(&self) -> Vec<Event> {
        self.own.lock().unwrap().clone()
    }

    pub fn is_empty(&self) -> bool {
        !self.has_foreign() && self.own.lock().unwrap().is_empty()
    }

    pub fn has_foreign(&self) -> bool {
        !self.foreign.lock().unwrap().is_empty()
    }

    /// Nahradí události z Protonu novými.
    pub fn set_foreign(&self, events: Vec<Event>) -> Result<()> {
        let mut foreign = self.foreign.lock().unwrap();
        if *foreign == events {
            return Ok(());
        }
        match events.is_empty() {
            true => self.db.erase(FOREIGN)?,
            false => self.db.save(FOREIGN, &events)?,
        }
        *foreign = events;
        Ok(())
    }

    pub fn put_back(&self, change: &Change<Event>) -> Result<()> {
        let mut own = self.own.lock().unwrap();
        let next = change.undone(&own);
        self.db.save(TABLE, &next)?;
        *own = next;
        Ok(())
    }

    /// Co je v kalendářích od dne `from` do dne `to` včetně, podle času.
    pub fn on(&self, from: i64, to: i64) -> Vec<Item> {
        self.between(from * DAY, (to + 1) * DAY)
    }

    fn between(&self, from: i64, to: i64) -> Vec<Item> {
        let own = self.own.lock().unwrap();
        let foreign = self.foreign.lock().unwrap();
        // Co uživatel poslal do Protonu souborem, by jinak zaznělo dvakrát.
        let mine: Vec<&str> = own.iter().map(|e| e.uid.as_str()).collect();
        // Přesunutý nebo upravený výskyt chodí zvlášť a bez pravidla, k opakované události
        // ale patří.
        let series: Vec<&str> = foreign
            .iter()
            .filter(|e| e.opakovat.is_some() && !e.uid.is_empty())
            .map(|e| e.uid.as_str())
            .collect();
        let foreign = foreign.iter().filter(|e| !mine.contains(&e.uid.as_str()));
        let all = own
            .iter()
            .map(|e| (e, false))
            .chain(foreign.map(|e| (e, true)));
        let mut out: Vec<Item> = all
            .flat_map(|(e, foreign)| {
                let repeats = e.opakovat.is_some() || series.contains(&e.uid.as_str());
                let times = e.between(from, to).into_iter();
                times.map(move |(start, end)| Item {
                    start,
                    end,
                    all_day: e.cely_den,
                    name: e.nazev.clone(),
                    place: e.misto.clone(),
                    foreign,
                    uid: e.uid.clone(),
                    repeats,
                })
            })
            .collect();
        out.sort_by_key(|i| (i.start, !i.all_day));
        out
    }

    /// „Zítra: v 9:00 Porada; celý den Dovolená.“
    pub fn spoken(&self, from: i64, to: i64, now: Now) -> String {
        let mut all = self.on(from, to);
        if from == now.stamp().div_euclid(DAY) {
            all.retain(|i| i.all_day || i.end >= now.stamp());
        }
        if all.is_empty() {
            return match (from == to, to - from) {
                (true, _) => {
                    let day = day_words(from, now);
                    let first = capital(&day);
                    // jiné údaje: jiný slovosled
                    say!(
                        "{first} v kalendáři nic nemáte.",
                        "You have nothing in the calendar {day}."
                    )
                }
                (_, 6..) => say!(
                    "V nejbližších dnech v kalendáři nic nemáte.",
                    "You have nothing in the calendar in the coming days."
                ),
                _ => say!(
                    "V té době v kalendáři nic nemáte.",
                    "You have nothing in the calendar at that time."
                ),
            };
        }
        let more = all.len().saturating_sub(12);
        all.truncate(12);
        let mut out: Vec<String> = Vec::new();
        let mut day = i64::MIN;
        for item in &all {
            // Událost, která začala dřív, patří k prvnímu dni.
            let own = item.day().max(from);
            if own != day {
                day = own;
                out.push(format!(
                    "{}: {}",
                    capital(&day_words(day, now)),
                    item.spoken()
                ));
            } else if let Some(last) = out.last_mut() {
                *last += &format!("; {}", item.spoken());
            }
        }
        let more = match more {
            0 => String::new(),
            n => say!(" A ještě další: {n}.", " And {n} more."),
        };
        format!("{}.{more}", out.join(". "))
    }

    /// Nejbližší výskyty události, jejíž název obsahuje všechna slova.
    pub fn find(&self, query: &str, now: Now) -> Vec<Item> {
        let wanted = normalize(query);
        if wanted.is_empty() {
            return Vec::new();
        }
        let mut seen: Vec<String> = Vec::new();
        let all = self.between(now.stamp(), now.stamp() + 366 * DAY);
        all.into_iter()
            .filter(|i| matches(&wanted, &i.name))
            .filter(|i| {
                let new = !seen.contains(&i.uid);
                seen.push(i.uid.clone());
                new
            })
            .collect()
    }

    /// Volno v jednom dni, nebo jestli je volno v danou hodinu.
    pub fn free(&self, day: i64, clock: Option<i64>, now: Now) -> String {
        let all = self.on(day, day);
        let words = day_words(day, now);
        let busy: Vec<&Item> = all.iter().filter(|i| !i.all_day).collect();
        let whole: Vec<&str> = all.iter().filter(|i| i.all_day).map(Item::title).collect();
        let note = match whole.is_empty() {
            true => String::new(),
            false => {
                let whole = whole.join(", ");
                say!(
                    " Celý den ale máte zapsáno: {whole}.",
                    " You also have all day: {whole}."
                )
            }
        };
        if let Some(clock) = clock {
            let (from, to) = (day * DAY + clock, day * DAY + clock + HOUR);
            let hit: Vec<String> = busy
                .iter()
                .filter(|i| i.start < to && i.end > from)
                .map(|i| i.spoken())
                .collect();
            return match hit.is_empty() {
                true => {
                    let at = hour(from);
                    say!(
                        "Ano, {words} {at} máte volno.{note}",
                        "Yes, you are free {words} {at}.{note}"
                    )
                }
                false => {
                    let hit = hit.join("; ");
                    say!("Ne, {words} máte {hit}.", "No, {words} you have {hit}.")
                }
            };
        }
        if busy.is_empty() {
            let first = capital(&words);
            // jiné údaje: jiný slovosled
            return say!("{first} máte volno.{note}", "You are free {words}.{note}");
        }
        let (mut from, end) = (day * DAY + WORK.0, day * DAY + WORK.1);
        from = from.max(now.stamp());
        let mut gaps = Vec::new();
        for item in busy {
            if item.start - from >= HOUR / 2 && from < end {
                gaps.push((from, item.start.min(end)));
            }
            from = from.max(item.end);
        }
        if end - from >= HOUR / 2 {
            gaps.push((from, end));
        }
        if gaps.is_empty() {
            let first = capital(&words);
            // jiné údaje: jiný slovosled
            return say!(
                "{first} mezi osmou a šestou volno nemáte.",
                "You have no free time {words} between eight and six."
            );
        }
        let gaps: Vec<String> = gaps
            .iter()
            .map(|(a, b)| {
                let (a, b) = (Now::from_stamp(*a).time(), Now::from_stamp(*b).time());
                say!("od {a} do {b}", "from {a} to {b}")
            })
            .collect();
        let gaps = gaps.join(Text(" a ", " and ").now());
        let first = capital(&words);
        // jiné údaje: jiný slovosled
        say!(
            "{first} máte volno {gaps}.{note}",
            "You are free {words} {gaps}.{note}"
        )
    }

    pub fn ask(&self, ask: &Ask, now: Now) -> Result<String> {
        match ask {
            Ask::Add(event) => self.add(event, now),
            Ask::Remove(query, day) => self.remove(query, *day, now),
            Ask::Move(query, slot) => self.shift(query, None, slot, now),
            Ask::Shift(query, by, day) => self.delay(query, *day, *by, now),
            Ask::Export => bail!(say!(
                "soubor ukládá počítač",
                "the file is saved by the computer"
            )),
        }
    }

    fn add(&self, event: &Event, now: Now) -> Result<String> {
        let mut event = event.clone();
        event.nazev = event.nazev.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!event.nazev.is_empty(), NO_NAME.now());
        ensure!(event.nazev.chars().count() <= LONGEST, too_long());
        let mut own = self.own.lock().unwrap();
        ensure!(
            own.len() < MOST,
            say!(
                "událostí je už příliš mnoho",
                "there are too many events already"
            )
        );
        // Stálé označení: když uživatel soubor nahraje do Protonu znovu, událost se přepíše.
        let mut number = now.stamp();
        while own.iter().any(|e| e.uid == format!("{number}@luna")) {
            number += 1;
        }
        event.uid = format!("{number}@luna");
        let mut next = own.clone();
        next.push(event.clone());
        next.sort_by_key(|e| e.zacatek);
        self.db.save(TABLE, &next)?;
        *own = next;
        drop(own);
        let (when, name) = (time_words(&event, now), &event.nazev);
        let mut said = say!(
            "V kalendáři {when}: {name}.",
            "In the calendar {when}: {name}."
        );
        said += &self.clash(&event, now);
        Ok(said)
    }

    /// S čím se událost kryje, a kdy by se ten den vešla. U opakované se hledí dva měsíce dopředu.
    fn clash(&self, event: &Event, now: Now) -> String {
        const AHEAD: i64 = 60 * DAY;
        if event.cely_den {
            return String::new();
        }
        let length = event.konec - event.zacatek;
        let others = |from: i64, to: i64| -> Vec<Item> {
            let mut all = self.between(from, to);
            all.retain(|i| i.uid != event.uid && !i.all_day && i.start < to && i.end > from);
            all
        };
        let times = match event.opakovat {
            Some(_) => event.between(event.zacatek, event.zacatek + AHEAD),
            None => vec![(event.zacatek, event.konec)],
        };
        let hits = times.into_iter().map(|(from, to)| (from, others(from, to)));
        let mut hits = hits.filter(|(_, others)| !others.is_empty());
        let Some((at, found)) = hits.next() else {
            return String::new();
        };
        let mut names: Vec<&str> = found.iter().map(Item::title).collect();
        names.dedup();
        names.truncate(3);
        let names = names.join(Text(" a ", " and ").now());
        let day = at.div_euclid(DAY);
        if event.opakovat.is_some() {
            let more = match hits.count() {
                0 => String::new(),
                n => {
                    let times = count(n, "more time", "more times");
                    // jiné údaje: anglický tvar
                    say!(
                        " Do dvou měsíců se to stane ještě {n}krát.",
                        " Within two months it happens {times}."
                    )
                }
            };
            let words = day_words(day, now);
            let first = capital(&words);
            // jiné údaje: jiný slovosled
            return say!(
                " {first} ale v tu dobu máte {names}.{more}",
                " But {words} you have {names} at that time.{more}"
            );
        }
        // Volno nejblíž chtěné hodině, ne dřív než teď.
        let open = (day * DAY + WORK.0).max(now.stamp())..=(day * DAY + WORK.1 - length);
        let starts = (0..DAY / HALF).map(|n| day * DAY + n * HALF);
        let free = starts
            .filter(|s| open.contains(s) && others(*s, *s + length).is_empty())
            .min_by_key(|s| (s - at).abs());
        let free = free.map_or(String::new(), |s| {
            let at = hour(s);
            say!(" Volno na to máte {at}.", " You are free for it {at}.")
        });
        say!(
            " Ve stejnou dobu ale máte {names}.{free}",
            " But you have {names} at the same time.{free}"
        )
    }

    /// Vlastní událost podle slov z názvu, případně jen mezi událostmi jednoho dne.
    fn own(&self, query: &str, day: Option<i64>, now: Now) -> Result<(usize, Item)> {
        let hits = match day {
            None => self.find(query, now),
            Some(day) => {
                let wanted = normalize(query);
                let mut all = self.between(now.stamp().max(day * DAY), (day + 1) * DAY);
                all.retain(|i| !wanted.is_empty() && matches(&wanted, &i.name));
                all
            }
        };
        let mine: Vec<&Item> = hits.iter().filter(|i| !i.foreign).collect();
        let item = match mine[..] {
            [one] => one.clone(),
            [] if !hits.is_empty() => {
                let title = hits[0].title();
                bail!(say!(
                    "„{title}“ je v kalendáři Protonu, změníte ji prosím tam",
                    "“{title}” is in the Proton calendar, please change it there"
                ))
            }
            [] => bail!(missing(query)),
            _ => {
                let names: Vec<String> = mine
                    .iter()
                    .take(4)
                    .map(|i| format!("{} {}", i.title(), day_words(i.day(), now)))
                    .collect();
                let names = names.join("; ");
                bail!(say!(
                    "je jich víc, řekněte kterou: {names}",
                    "there are more of them, say which one: {names}"
                ))
            }
        };
        let own = self.own.lock().unwrap();
        let at = own.iter().position(|e| e.uid == item.uid);
        at.map(|at| (at, item)).ok_or_else(|| {
            anyhow::anyhow!(say!(
                "událost mezitím zmizela",
                "the event disappeared in the meantime"
            ))
        })
    }

    fn remove(&self, query: &str, day: Option<i64>, now: Now) -> Result<String> {
        let (at, item) = self.own(query, None, now)?;
        let mut own = self.own.lock().unwrap();
        let mut next = own.clone();
        let event = &mut next[at];
        let repeats = event.opakovat.is_some();
        let said = match day {
            Some(day) if repeats => {
                let hit = event.between(day * DAY, (day + 1) * DAY);
                let Some((start, _)) = hit.first() else {
                    let (title, words) = (item.title(), day_words(day, now));
                    bail!(say!(
                        "„{title}“ {words} není",
                        "“{title}” is not on the calendar {words}"
                    ));
                };
                event.krome.push(*start);
                let (words, title) = (day_words(day, now), item.title());
                say!(
                    "Jen {words} je zrušeno: {title}.",
                    "Cancelled only {words}: {title}."
                )
            }
            _ => {
                let gone = next.remove(at);
                match repeats {
                    true => say!(
                        "Z kalendáře jsem smazala celou řadu: {}.",
                        "I deleted the whole series from the calendar: {}.",
                        gone.nazev
                    ),
                    false => say!(
                        "Z kalendáře jsem smazala {}: {}.",
                        "I deleted from the calendar {}: {}.",
                        time_words(&gone, now),
                        gone.nazev
                    ),
                }
            }
        };
        self.db.save(TABLE, &next)?;
        *own = next;
        Ok(said)
    }

    /// Přidá nebo přepíše událost podle formuláře.
    pub fn fill(&self, form: &Form, now: Now) -> Result<String> {
        const YEARS: i64 = 20 * 366 * DAY;
        let name = form.nazev.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!name.is_empty(), NO_NAME.now());
        let long = |s: &str| s.chars().count() > LONGEST;
        ensure!(!long(&name) && !long(&form.misto), too_long());
        ensure!(
            form.konec > form.zacatek,
            say!(
                "konec musí být po začátku",
                "the end must be after the start"
            )
        );
        ensure!(
            (form.zacatek - now.stamp()).abs() < YEARS && form.konec - form.zacatek <= 366 * DAY,
            say!(
                "takové datum do kalendáře nejde",
                "such a date cannot go into the calendar"
            )
        );
        ensure!(
            !form.cely_den || form.zacatek % DAY == 0 && form.konec % DAY == 0,
            say!(
                "celodenní událost nemá mít hodiny",
                "an all-day event has no hours"
            )
        );
        let Some(uid) = &form.uid else {
            let event = Event {
                nazev: name,
                misto: form.misto.trim().into(),
                zacatek: form.zacatek,
                konec: form.konec,
                cely_den: form.cely_den,
                opakovat: form.opakovat.map(Rule::simple),
                ..Event::default()
            };
            return self.add(&event, now);
        };
        let mut own = self.own.lock().unwrap();
        let mut next = own.clone();
        let event = shown(&mut next, uid, form.bylo)?;
        // U řady se posune každý den stejně, den v týdnu ale určuje opakování.
        let moved = form.zacatek - form.bylo.unwrap_or(event.zacatek);
        if event.opakovat.is_some() {
            ensure!(
                form.cely_den == event.cely_den
                    && form.bylo.map(|b| b.div_euclid(DAY)) == Some(form.zacatek.div_euclid(DAY)),
                say!(
                    "u opakované události jde změnit název, místo a hodiny",
                    "a repeating event lets you change the name, place and hours"
                )
            );
            event.krome.iter_mut().for_each(|start| *start += moved);
        }
        event.zacatek += moved;
        event.konec = event.zacatek + (form.konec - form.zacatek);
        event.cely_den = form.cely_den;
        event.nazev = name;
        event.misto = form.misto.trim().into();
        let event = event.clone();
        next.sort_by_key(|e| e.zacatek);
        self.db.save(TABLE, &next)?;
        *own = next;
        drop(own);
        let (when, name) = (time_words(&event, now), &event.nazev);
        let said = say!("Změněno, {when}: {name}.", "Changed, {when}: {name}.");
        Ok(said + &self.clash(&event, now))
    }

    /// Smaže událost, nebo z řady jen výskyt, který začíná `start`.
    pub fn cancel(&self, uid: &str, start: i64, whole: bool) -> Result<String> {
        let mut own = self.own.lock().unwrap();
        let mut next = own.clone();
        let event = shown(&mut next, uid, Some(start))?;
        let name = event.nazev.clone();
        let said = if event.opakovat.is_some() && !whole {
            event.krome.push(start);
            say!(
                "Zrušeno jen v tenhle den: {name}.",
                "Cancelled only on this day: {name}."
            )
        } else {
            next.retain(|e| e.uid != uid);
            say!(
                "Z kalendáře jsem smazala: {name}.",
                "I deleted from the calendar: {name}."
            )
        };
        self.db.save(TABLE, &next)?;
        *own = next;
        Ok(said)
    }

    pub fn remove_id(&self, uid: &str) -> Result<()> {
        let mut own = self.own.lock().unwrap();
        let next: Vec<Event> = own.iter().filter(|e| e.uid != uid).cloned().collect();
        ensure!(
            next.len() < own.len(),
            say!(
                "událost už v kalendáři není",
                "the event is no longer in the calendar"
            )
        );
        self.db.save(TABLE, &next)?;
        *own = next;
        Ok(())
    }

    fn shift(&self, query: &str, day: Option<i64>, slot: &Slot, now: Now) -> Result<String> {
        let (at, item) = self.own(query, day, now)?;
        let mut own = self.own.lock().unwrap();
        let mut next = own.clone();
        let event = &mut next[at];
        ensure!(
            event.opakovat.is_none(),
            say!(
                "„{}“ se opakuje, zrušte ji prosím a zapište znovu",
                "“{}” repeats, please cancel it and add it again",
                item.title()
            )
        );
        let length = event.konec - event.zacatek;
        // „Přesuň to na pátek“ hodinu nemění.
        let clock = match event.cely_den {
            true => slot.clock,
            false => slot.clock.or(Some(event.zacatek.rem_euclid(DAY))),
        };
        event.cely_den = clock.is_none();
        event.zacatek = slot.day * DAY + clock.unwrap_or(0);
        let default = if item.all_day && clock.is_some() {
            HOUR
        } else {
            length
        };
        event.konec = event.zacatek + slot.length.unwrap_or(default);
        let (when, name) = (time_words(event, now), &event.nazev);
        let said = say!("Přesunuto, {when}: {name}.", "Moved, {when}: {name}.");
        let event = event.clone();
        self.db.save(TABLE, &next)?;
        *own = next;
        drop(own);
        Ok(said + &self.clash(&event, now))
    }

    fn delay(&self, query: &str, day: Option<i64>, by: i64, now: Now) -> Result<String> {
        let (at, _) = self.own(query, day, now)?;
        let event = self.own.lock().unwrap()[at].clone();
        ensure!(
            !event.cely_den || by % DAY == 0,
            say!(
                "„{}“ je na celý den, o hodiny ji posunout nejde",
                "“{}” is all day, it cannot be moved by hours",
                event.nazev
            )
        );
        let start = event.zacatek + by;
        let slot = Slot {
            day: start.div_euclid(DAY),
            clock: (!event.cely_den).then(|| start.rem_euclid(DAY)),
            length: None,
            repeat: None,
        };
        self.shift(query, day, &slot, now)
    }

    /// Vlastní události jako soubor pro jiný kalendář.
    pub fn file(&self, utc: i64) -> Option<String> {
        let own = self.own.lock().unwrap();
        (!own.is_empty()).then(|| crate::ics::write(&own, utc))
    }

    /// Události, které začnou do `ahead` sekund a ještě o nich Luna neřekla. `more` k názvu
    /// doplní, co se k události hodí vědět.
    pub fn due(&self, ahead: i64, now: Now, more: impl Fn(&str) -> String) -> Vec<String> {
        let mut warned = self.warned.lock().unwrap();
        // Po spuštění stačí to, co teprve začne.
        let from = warned.map_or(0, |at| at + 1).max(now.stamp());
        let to = now.stamp() + ahead;
        if ahead <= 0 || to < from {
            return Vec::new();
        }
        *warned = Some(to);
        let soon = self.between(from, to + 1).into_iter();
        soon.filter(|i| !i.all_day && i.start >= from)
            .map(|i| warning(&i, (i.start - now.stamp() + 59) / 60) + &more(i.title()))
            .collect()
    }

    /// Upozornění na `days` dní dopředu pro telefon.
    ///
    /// Co už v plánu bylo, v něm po svém čase ještě chvíli zůstane. Telefon s hodinami pozadu
    /// by ho jinak zrušil dřív, než ho ohlásí, a jinou zprávu o události nedostane.
    pub fn upcoming(
        &self,
        ahead: i64,
        now: Now,
        days: i64,
        more: impl Fn(&str) -> String,
    ) -> Vec<(i64, String)> {
        if ahead <= 0 {
            return Vec::new();
        }
        let from = now.stamp() - SLOW_CLOCK;
        let all = self.between(from, now.stamp() + days * DAY).into_iter();
        let mut planned = self.planned.lock().unwrap();
        *planned = all
            .filter(|i| !i.all_day && i.start - ahead > from)
            .filter_map(|i| {
                let (at, text) = (i.start - ahead, warning(&i, ahead / 60));
                if at > now.stamp() {
                    return Some((at, text + &more(i.title())));
                }
                // Úkoly a poznámky se mezitím mohly změnit, v plánu zůstane původní znění.
                let old = planned.iter().find(|w| w.0 == at && w.1.starts_with(&text));
                old.cloned()
            })
            .collect();
        planned.clone()
    }
}

/// Vlastní událost, pokud pořád začíná tam, kde ji uživatel viděl.
fn shown<'a>(all: &'a mut [Event], uid: &str, start: Option<i64>) -> Result<&'a mut Event> {
    let event = all.iter_mut().find(|e| e.uid == uid);
    let event = event.filter(|e| {
        start.is_none_or(|at| e.between(at, at + 1).iter().any(|(from, _)| *from == at))
    });
    let changed = Text(
        "událost se mezitím změnila",
        "the event changed in the meantime",
    );
    event.context(changed.now())
}

fn warning(item: &Item, minutes: i64) -> String {
    let when = match minutes {
        ..=0 => say!("Teď začíná", "Starting now:"),
        1 => say!("Za minutu začíná", "Starting in a minute:"),
        n @ 2..=4 => say!("Za {n} minuty začíná", "Starting in {n} minutes:"),
        n => say!("Za {n} minut začíná", "Starting in {n} minutes:"),
    };
    let place = match item.place.trim() {
        "" => String::new(),
        place => format!(", {}", place.replace('\n', ", ")),
    };
    format!("{when} {}{place}.", item.title())
}

/// „Schůzku“ dosadil převod anglické věty, anglické odpovědi do uvozovek nepatří.
fn missing(query: &str) -> String {
    let rest = query.strip_prefix("schůzku").map(str::trim_start); // jen česky: slovo z převodu
    // „Schůzku s Petr“ je celá z převodu i se spojkou, ta zůstane, jak je.
    let named = rest.filter(|r| !r.starts_with("s ")).unwrap_or(query);
    if named.is_empty() {
        // jiné údaje: dotaz je celý z převodu
        return say!(
            "událost „{query}“ v kalendáři nevidím",
            "I don't see that meeting in the calendar"
        );
    }
    // jiné údaje: bez slova z převodu
    say!(
        "událost „{query}“ v kalendáři nevidím",
        "I don't see the event “{named}” in the calendar"
    )
}

fn matches(wanted: &[String], name: &str) -> bool {
    let name = normalize(name);
    wanted.iter().all(|w| {
        name.iter().any(|t| {
            word_similarity(w, t) > 0.0
                || (w.len() >= 4 && t.len() >= 4 && w.get(..4) == t.get(..4))
                || both_languages(w, t)
        })
    })
}

/// „Schůzka s Petrem“ i „Meeting with Petr“: slova po [`normalize`].
fn both_languages(a: &str, b: &str) -> bool {
    let meeting = |w: &str| {
        ["schuzk", "schuzek", "meeting", "appointment"]
            .iter()
            .any(|stem| w.starts_with(stem))
    };
    let with = |w: &str| ["s", "se", "vith"].contains(&w);
    meeting(a) && meeting(b) || with(a) && with(b)
}

/// „zítra ve 14:00“, „každé pondělí v 9:00“, „od pondělí 28. prosince do středy 30. prosince“
fn time_words(event: &Event, now: Now) -> String {
    let day = event.zacatek.div_euclid(DAY);
    let at = |words: String| match event.cely_den {
        true => words,
        false => format!("{words} {}", hour(event.zacatek)),
    };
    let Some(rule) = &event.opakovat else {
        let last = (event.konec - 1).div_euclid(DAY);
        if event.cely_den && last > day {
            let date = |day: i64| Now::from_stamp(day * DAY).day_and_month();
            return say!("od {} do {}", "from {} to {}", date(day), date(last));
        }
        return at(day_words(day, now));
    };
    let weekly = |repeat| date_words(day, repeat, now);
    let date = Now::from_stamp(event.zacatek);
    at(match rule.jak {
        Freq::Denne => say!("každý den", "every day"),
        Freq::Tydne => weekly(Repeat::on_days(
            rule.dny.iter().fold(0, |days, (_, d)| days | 1 << d),
        )),
        Freq::Mesicne => say!("každý měsíc {}.", "every month on day {}", date.day),
        Freq::Rocne => say!("každý rok {}", "every year on {}", date.day_and_month()),
    })
}

const NO_NAME: Text = Text("chybí název události", "the event has no name");

fn too_long() -> String {
    say!(
        "příliš dlouhé, nejvýš {LONGEST} znaků",
        "too long, at most {LONGEST} characters"
    )
}

pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::Store, when::tests::now};

    fn slot(text: &str) -> String {
        let (timing, rest) = timing(text, now());
        let Timing::At(slot) = timing else {
            return format!("{timing:?}");
        };
        let event = slot.event("");
        let short = |at: i64| Now::from_stamp(at).written()[5..16].to_string();
        let repeat = event
            .opakovat
            .as_ref()
            .map_or(String::new(), |r| format!(" {:?}", r.jak));
        let day = if event.cely_den { " den" } else { "" };
        format!(
            "{} – {}{day}{repeat} | {}",
            short(event.zacatek),
            short(event.konec),
            rest.join(" ")
        )
    }

    /// Dnes je středa 23. prosince 2026, 10:00.
    #[test]
    fn longer_events_say_when_they_end() {
        let item = |days: i64, all_day| Item {
            start: today() * DAY + if all_day { 0 } else { 22 * HOUR },
            end: (today() + days) * DAY + if all_day { 0 } else { 6 * HOUR },
            all_day,
            name: "Akce".into(),
            place: String::new(),
            foreign: false,
            uid: String::new(),
            repeats: false,
        };
        let last = Now::from_stamp((today() + 2) * DAY).day_and_month();
        assert_eq!(item(1, true).hours(), "celý den");
        assert_eq!(item(3, true).hours(), format!("do {last}"));
        assert_eq!(item(3, true).spoken(), format!("Akce do {last}"));
        assert_eq!(item(1, false).hours(), "22:00–6:00");
        assert_eq!(item(2, false).hours(), format!("22:00, do {last}"));
        assert_eq!(item(2, false).spoken(), format!("ve 22:00 Akce do {last}"));
    }

    #[test]
    fn a_missing_event_has_no_czech_word_in_english() {
        for (query, answer) in [
            (
                "schůzku dentist",
                "I don't see the event “dentist” in the calendar",
            ),
            ("schůzku", "I don't see that meeting in the calendar"),
            (
                "schůzku s Petr",
                "I don't see the event “schůzku s Petr” in the calendar",
            ),
        ] {
            let said = crate::reply::within(crate::reply::Lang::En, || missing(query));
            assert_eq!(said, answer, "{query}");
        }
    }

    #[test]
    fn time_of_an_event_is_understood() {
        for (text, expected) in [
            (
                "schůzka s Petrem v úterý ve dvě",
                "12-29 14:00 – 12-29 15:00 | schůzka s Petrem",
            ),
            (
                "porada v pondělí od devíti do jedenácti",
                "12-28 09:00 – 12-28 11:00 | porada",
            ),
            (
                "oběd zítra od dvanácti do jedné",
                "12-24 12:00 – 12-24 13:00 | oběd",
            ),
            (
                "kurz v pátek od 8:30 do 14:00",
                "12-25 08:30 – 12-25 14:00 | kurz",
            ),
            (
                "zubař 5. ledna v 10:15 na půl hodiny",
                "01-05 10:15 – 01-05 10:45 | zubař",
            ),
            (
                "workshop zítra v devět na dvě hodiny",
                "12-24 09:00 – 12-24 11:00 | workshop",
            ),
            (
                "dovolená od 28. do 30. prosince",
                "12-28 00:00 – 12-31 00:00 den | dovolená",
            ),
            (
                "dovolená od pondělí do středy",
                "12-28 00:00 – 12-31 00:00 den | dovolená",
            ),
            (
                "narozeniny mámy 3. února každý rok",
                "02-03 00:00 – 02-04 00:00 den Rocne | narozeniny mámy",
            ),
            (
                "porada každé pondělí v devět",
                "12-28 09:00 – 12-28 10:00 Tydne | porada",
            ),
            ("výlet v sobotu", "12-26 00:00 – 12-27 00:00 den | výlet"),
            ("úklid dnes", "12-23 00:00 – 12-24 00:00 den | úklid"),
            ("schůzka s Petrem", "Missing"),
            ("schůzka dnes v osm ráno", "Past"),
        ] {
            assert_eq!(slot(text), expected, "{text}");
        }
    }

    #[test]
    fn event_repeats_on_several_days() {
        let event = |text: &str| {
            let (Timing::At(slot), rest) = timing(text, now()) else {
                panic!("{text}")
            };
            slot.event(&rest.join(" "))
        };
        let meeting = event("porada každé pondělí a středu v devět");
        assert_eq!(meeting.nazev, "porada");
        assert_eq!(meeting.opakovat.as_ref().unwrap().dny, [(0, 1), (0, 3)]);
        assert_eq!(time_words(&meeting, now()), "každé pondělí a středu v 9:00");

        let work = event("porada každý pracovní den v devět");
        assert_eq!(time_words(&work, now()), "každý pracovní den v 9:00");
        let five = event("směna každé úterý, středu, čtvrtek, pátek a sobotu v devět");
        assert_eq!(
            time_words(&five, now()),
            "každé úterý, středu, čtvrtek, pátek a sobotu v 9:00"
        );
        let all_day = event("úklid každé pondělí a neděli");
        assert_eq!(time_words(&all_day, now()), "každé pondělí a neděli");

        // V kalendáři je opravdu v obou dnech.
        let agenda = agenda(&[("každé pondělí a středu v devět", "Porada")]);
        let days: Vec<i64> = agenda
            .on(today() + 1, today() + 14)
            .iter()
            .map(|i| i.start.div_euclid(DAY) - today())
            .collect();
        assert_eq!(days, [5, 7, 12, 14]);
    }

    fn agenda(name: &[(&str, &str)]) -> Agenda {
        let agenda = Agenda::open(Db::in_memory(Store::in_memory())).unwrap();
        for (time, name) in name {
            let Timing::At(slot) = timing(time, now()).0 else {
                panic!("{time}");
            };
            agenda.ask(&Ask::Add(slot.event(name)), now()).unwrap();
        }
        agenda
    }

    fn today() -> i64 {
        now().stamp().div_euclid(DAY)
    }

    #[test]
    fn calendar_is_kept_and_read_aloud() {
        let agenda = agenda(&[
            ("zítra v devět", "Porada"),
            ("zítra", "Štědrý den"),
            ("každé pondělí v 16:00", "Angličtina"),
        ]);
        assert_eq!(
            agenda.spoken(today() + 1, today() + 1, now()),
            "Zítra: celý den Štědrý den; v 9:00 Porada."
        );
        assert_eq!(
            agenda.spoken(today(), today(), now()),
            "Dnes v kalendáři nic nemáte."
        );
        // Totéž po restartu.
        let again = Agenda::open(agenda.db.clone()).unwrap();
        assert_eq!(again.all(), agenda.all());
        assert_eq!(again.find("angličtinu", now())[0].day(), today() + 5);

        let ask = |ask: Ask| agenda.ask(&ask, now()).unwrap();
        // Zrušit jde jen jeden den i celá řada.
        let said = ask(Ask::Remove("angličtina".into(), Some(today() + 5)));
        assert!(said.starts_with("Jen "), "{said}");
        assert_eq!(agenda.find("angličtina", now())[0].day(), today() + 12);
        assert!(ask(Ask::Remove("angličtinu".into(), None)).contains("celou řadu"));
        assert!(agenda.find("angličtina", now()).is_empty());
        // Přesun bez hodiny ji nechá.
        let Timing::At(friday) = timing("na pátek", now()).0 else {
            panic!()
        };
        let said = ask(Ask::Move("poradu".into(), friday));
        assert_eq!(said, "Přesunuto, pozítří v 9:00: Porada.");
        let clash = timing("pozítří v 9:30", now()).0;
        let Timing::At(clash) = clash else { panic!() };
        let said = ask(Ask::Add(clash.event("Hovor")));
        assert!(said.contains("Ve stejnou dobu ale máte Porada."), "{said}");
        assert!(said.contains("Volno na to máte v "), "{said}");
        // Přesun na obsazenou dobu upozorní taky, sama sobě událost nevadí.
        let Timing::At(later) = timing("pozítří v 9:45", now()).0 else {
            panic!()
        };
        let said = ask(Ask::Move("hovor".into(), later));
        assert!(said.contains("ale máte Porada."), "{said}");
        assert!(!said.contains("Hovor a"), "{said}");
        // Opakovaná řekne, který den to nevyjde.
        let Timing::At(daily) = timing("každý den v 9:15", now()).0 else {
            panic!()
        };
        let said = ask(Ask::Add(daily.event("Rozcvička")));
        assert!(said.contains("Pozítří ale v tu dobu máte"), "{said}");
    }

    #[test]
    fn form_writes_and_changes_events() {
        let agenda = agenda(&[("každý den v 9:00", "Rozcvička")]);
        let day = (today() + 1) * DAY;
        let form = |from: i64, to: i64| Form {
            uid: None,
            bylo: None,
            nazev: "  Oběd   s Janou ".into(),
            misto: "Brno".into(),
            zacatek: day + from * HOUR,
            konec: day + to * HOUR,
            cely_den: false,
            opakovat: None,
        };
        let said = agenda.fill(&form(12, 13), now()).unwrap();
        assert!(said.ends_with("Oběd s Janou."), "{said}");
        assert!(agenda.fill(&form(13, 12), now()).is_err());

        let lunch = agenda.find("oběd", now()).remove(0);
        let change = Form {
            uid: Some(lunch.uid.clone()),
            bylo: Some(lunch.start),
            ..form(9, 11)
        };
        let said = agenda.fill(&change, now()).unwrap();
        assert!(
            said.contains("Ve stejnou dobu ale máte Rozcvička"),
            "{said}"
        );
        // Mezitím se posunula, takže podle starého začátku už nejde.
        assert!(agenda.fill(&change, now()).is_err());

        // U řady se mění hodina všem dnům a zrušený den zůstane zrušený.
        let morning = agenda.find("rozcvička", now()).remove(0);
        let next = morning.start + DAY;
        agenda.cancel(&morning.uid, next, false).unwrap();
        let later = Form {
            uid: Some(morning.uid.clone()),
            bylo: Some(morning.start),
            nazev: "Rozcvička".into(),
            zacatek: morning.start + HOUR,
            konec: morning.start + 2 * HOUR,
            ..form(0, 1)
        };
        agenda.fill(&later, now()).unwrap();
        let on = |at: i64| agenda.on(at.div_euclid(DAY), at.div_euclid(DAY));
        assert!(on(next).iter().all(|i| i.name != "Rozcvička"));
        let after = on(next + DAY);
        assert_eq!(after[0].start, next + DAY + HOUR);
        let other_day = Form {
            bylo: Some(after[0].start),
            zacatek: after[0].start + DAY,
            konec: after[0].start + DAY + HOUR,
            ..later
        };
        assert!(agenda.fill(&other_day, now()).is_err());
        agenda.cancel(&morning.uid, after[0].start, true).unwrap();
        assert!(agenda.find("rozcvička", now()).is_empty());
    }

    #[test]
    fn free_time_is_found() {
        let agenda = agenda(&[
            ("zítra od devíti do jedenácti", "Porada"),
            ("zítra od jedné do pěti", "Dílna"),
        ]);
        let tomorrow = today() + 1;
        assert_eq!(
            agenda.free(tomorrow, None, now()),
            "Zítra máte volno od 8:00 do 9:00 a od 11:00 do 13:00 a od 17:00 do 18:00."
        );
        assert!(
            agenda
                .free(tomorrow, Some(10 * HOUR), now())
                .starts_with("Ne, zítra máte v 9:00 Porada")
        );
        assert!(
            agenda
                .free(tomorrow, Some(11 * HOUR), now())
                .starts_with("Ano")
        );
        assert_eq!(
            agenda.free(tomorrow + 1, None, now()),
            "Pozítří máte volno."
        );
    }

    #[test]
    fn beginning_is_announced_once() {
        let alone = |_: &str| String::new();
        let agenda = agenda(&[("dnes v 10:20", "Hovor"), ("dnes v 12:00", "Oběd")]);
        let at = |minutes: i64| Now::from_stamp(now().stamp() + minutes * 60);
        assert!(agenda.due(15 * 60, at(0), alone).is_empty());
        assert_eq!(
            agenda.due(15 * 60, at(5), alone),
            ["Za 15 minut začíná Hovor."]
        );
        assert!(agenda.due(15 * 60, at(6), alone).is_empty());
        assert!(agenda.due(0, at(105), alone).is_empty());
        assert_eq!(agenda.upcoming(15 * 60, at(6), 7, alone).len(), 1);
        // Spuštění těsně před začátkem upozorní taky.
        let again = Agenda::open(agenda.db.clone()).unwrap();
        assert_eq!(
            again.due(15 * 60, at(18), alone),
            ["Za 2 minuty začíná Hovor."]
        );
    }

    /// Telefon s hodinami pozadu by jinak upozornění zahodil dřív, než ho ohlásí.
    #[test]
    fn warning_stays_in_the_phone_plan_past_its_time() {
        let alone = |_: &str| String::new();
        let agenda = agenda(&[("dnes v 10:20", "Hovor")]);
        let plan = |seconds: i64| {
            let now = Now::from_stamp(now().stamp() + seconds);
            agenda.upcoming(15 * 60, now, 7, alone)
        };
        let warning = [(
            now().stamp() + 5 * 60,
            "Za 15 minut začíná Hovor.".to_string(),
        )];
        assert_eq!(plan(299), warning);
        assert_eq!(plan(300), warning);
        assert_eq!(plan(419), warning);
        // Poznámka zapsaná až po čase upozornění ho z plánu nevyhodí.
        let at = Now::from_stamp(now().stamp() + 360);
        let noted = agenda.upcoming(15 * 60, at, 7, |_| " Máte k tomu poznámku.".into());
        assert_eq!(noted, warning);
        assert!(plan(420).is_empty());
        // Událost zapsaná až po čase upozornění v telefonu hned nezazvoní.
        let late = Agenda::open(agenda.db.clone()).unwrap();
        let at = Now::from_stamp(now().stamp() + 301);
        assert!(late.upcoming(15 * 60, at, 7, alone).is_empty());
        assert!(late.upcoming(15 * 60, at, 7, alone).is_empty());
    }

    #[test]
    fn events_from_proton_are_only_read() {
        let agenda = agenda(&[("zítra v devět", "Porada")]);
        let mut foreign = agenda.all();
        // Vlastní událost, kterou si uživatel nahrál do Protonu, je tam znovu.
        foreign.push(Event {
            uid: "cizi".into(),
            nazev: "Zubař".into(),
            zacatek: (today() + 1) * DAY + 14 * HOUR,
            konec: (today() + 1) * DAY + 15 * HOUR,
            ..Event::default()
        });
        agenda.set_foreign(foreign).unwrap();
        assert_eq!(agenda.on(today() + 1, today() + 1).len(), 2);
        let remove = Ask::Remove("zubaře".into(), None);
        let e = agenda.ask(&remove, now()).unwrap_err();
        assert!(e.to_string().contains("Protonu"), "{e}");
        assert!(!agenda.file(0).unwrap().contains("Zuba"));
        agenda.set_foreign(Vec::new()).unwrap();
        assert!(agenda.find("zubař", now()).is_empty());
    }
}
