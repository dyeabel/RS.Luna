//! Slovesa, druhy věcí a výběr ze seznamu. Stejné slovo tak znamená všude totéž.
//!
//! Slova se porovnávají po [`normalize`].

use crate::{
    clock::{DAY, Now},
    guard::is_form_of,
    matcher::{is_harmless, normalize},
    reminders::{covers, day_named, position},
    reply::{self, Lang, Text},
    tasks,
    week::count,
    when::{self, Part, Repeat},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Add,
    List,
    Remove,
}

/// Je to sloveso téhle skupiny? Platí i tvar na -te. Víceslovné začátky pozná [`verb_of`].
pub fn is(verb: Verb, word: &str) -> bool {
    let list: &[&str] = match verb {
        Verb::Add => &[
            "pridej",
            "zapis",
            "vitvor",
            "zaloz",
            "nastav",
            "udelej",
            "poznamenej",
        ],
        Verb::List => &["vipis", "ukaz", "rekni", "precti", "seznam"],
        Verb::Remove => &["smaz", "zrus", "odstran", "odeber", "vimaz"],
    };
    is_form_of(list, word)
}

/// Co chce věta podle svého začátku: „dej mi“, „nový úkol“, „jaké mám“, „co mám za“.
pub fn verb_of(words: &[String]) -> Option<Verb> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let first = words.first()?;
    match words[..] {
        ["dej" | "dejte", "mi" | "do", ..] => return Some(Verb::Add),
        ["novi" | "nova" | "nove" | "novou", kind, ..] if kind_of(kind).is_some() => {
            return Some(Verb::Add);
        }
        ["jake", "mam", ..] | ["jake", "jsou", "moje", ..] | ["co", "mam", "za", ..] => {
            return Some(Verb::List);
        }
        _ => {}
    }
    let all = [Verb::Add, Verb::List, Verb::Remove];
    all.into_iter().find(|verb| is(*verb, first))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Reminder,
    Alarm,
    Task,
    Habit,
    Routine,
    Project,
    Note,
    Event,
    Timer,
    Watch,
}

/// Druh věci a jestli je slovo v množném čísle. Kde se tvary kryjí, platí ten obvyklejší:
/// „připomínky“ jsou množné, „úkolu“ jednotné.
pub fn kind_of(word: &str) -> Option<(Kind, bool)> {
    const STEMS: [(&str, Kind); 16] = [
        ("pripomink", Kind::Reminder),
        ("pripominek", Kind::Reminder),
        ("budik", Kind::Alarm),
        ("ukol", Kind::Task),
        ("navik", Kind::Habit),
        ("rutin", Kind::Routine),
        ("projekt", Kind::Project),
        ("poznam", Kind::Note),
        ("udalost", Kind::Event),
        ("schuzk", Kind::Event),
        ("schuzek", Kind::Event),
        ("casovac", Kind::Timer),
        ("timer", Kind::Timer),
        ("minutk", Kind::Timer),
        ("minutek", Kind::Timer),
        ("hlidan", Kind::Watch),
    ];
    // „Poznamenej“ je sloveso.
    if word.starts_with("poznamen") {
        return None;
    }
    let (_, kind) = STEMS.iter().find(|(stem, _)| word.starts_with(stem))?;
    let ends = ["i", "ek", "am", "um", "ach", "ech", "ich", "ami"];
    let many = match word {
        "hlidani" | "casovaci" => false,
        "rutin" | "casovace" | "casovacu" | "udalostem" => true,
        _ => ends.iter().any(|end| word.ends_with(end)),
    };
    Some((*kind, many))
}

impl Kind {
    /// Čtvrtý pád: jeden, dva až čtyři, pět a víc. Anglicky jeden a víc.
    fn forms(self) -> [Text; 3] {
        let [one, few, many, en_one, en_many] = match self {
            // jen česky: tvary obou řečí, spojí je `Text` níž
            Self::Reminder => [
                "připomínku",
                "připomínky",
                "připomínek",
                "reminder",
                "reminders",
            ],
            // jen česky: tvary obou řečí
            Self::Alarm => ["budík", "budíky", "budíků", "alarm", "alarms"],
            // jen česky: tvary obou řečí
            Self::Task => ["úkol", "úkoly", "úkolů", "task", "tasks"],
            // jen česky: tvary obou řečí
            Self::Habit => ["návyk", "návyky", "návyků", "habit", "habits"],
            // jen česky: tvary obou řečí
            Self::Routine => ["rutinu", "rutiny", "rutin", "routine", "routines"],
            // jen česky: tvary obou řečí
            Self::Project => ["projekt", "projekty", "projektů", "project", "projects"],
            // jen česky: tvary obou řečí
            Self::Note => ["poznámku", "poznámky", "poznámek", "note", "notes"],
            // jen česky: tvary obou řečí
            Self::Event => ["událost", "události", "událostí", "event", "events"],
            // jen česky: tvary obou řečí
            Self::Timer => ["časovač", "časovače", "časovačů", "timer", "timers"],
            // jen česky: tvary obou řečí
            Self::Watch => ["hlídání", "hlídání", "hlídání", "watch", "watches"],
        };
        [Text(one, en_one), Text(few, en_many), Text(many, en_many)]
    }

    pub fn accusative(self) -> &'static str {
        self.forms()[0].now()
    }

    /// „připomínky“, „úkoly“
    pub fn plural(self) -> &'static str {
        self.forms()[1].now()
    }

    /// „1 připomínku“, „3 úkoly“, „5 událostí“
    pub fn count(self, n: usize) -> String {
        let [one, few, many] = self.forms();
        match reply::current() {
            Lang::Cs => count(n, one.0, few.0, many.0),
            Lang::En => reply::count(n, one.1, many.1),
        }
    }
}

/// „Pravidelný“, „opakovaný“, „opakující se“
pub fn is_repeating(word: &str) -> bool {
    let stems = ["pravideln", "opakovan", "opakujic"];
    stems.iter().any(|stem| word.starts_with(stem))
}

/// Věta, která něco zakládá, po částech. Místa jsou pořadí slov ve větě.
pub(crate) struct Creating {
    pub verb: usize,
    pub kind_at: usize,
    pub kind: Kind,
    /// Víc položek: „úkoly“, ale ne „do úkolů“.
    pub many: bool,
    /// „Dej mi úkoly“ chce nejspíš výpis.
    pub asks: bool,
    /// Zná Luna všechna slova mezi slovesem a druhem? „Přidej mléko do úkolů“ ne.
    pub is_clear: bool,
    /// Čas před slovesem: „každé pondělí přidej úkol…“
    pub lead: Vec<String>,
}

/// Jaký druh věta zakládá a jestli víc položek.
pub fn creates(text: &str) -> Option<(Kind, bool)> {
    creating(text).map(|c| (c.kind, c.many))
}

pub(crate) fn creating(text: &str) -> Option<Creating> {
    // „Termín úkolu“ a „nastav úkolu termín“ úkol nezakládají, „do úkolu“ ano.
    const OTHER_CASE: &[&str] = &[
        "ukolu", "naviku", "projektu", "budiku", "casovacu", "timeru",
    ];
    // „Poznámkový blok“
    const ADJECTIVES: &[&str] = &["poznamkov", "projektov", "ukolov", "rutinn"];
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let is_new = |w: &str| ["novi", "nova", "nove", "novou"].contains(&w);
    let verb = (0..words.len())
        .find(|i| is_new(&words[*i]) || verb_of(&words[*i..]) == Some(Verb::Add))?;
    let before = when::details(&raw[..verb].join(" "), Now::local(), false).rest;
    let polite = |w: &String| {
        let word = normalize(w).concat();
        is_small(&word) || ["luno", "luna", "hej", "hele", "tak", "a"].contains(&word.as_str())
    };
    if !before.iter().all(polite) {
        return None;
    }
    let mut left = before.iter().peekable();
    let mut lead: Vec<String> = Vec::new();
    for word in &raw[..verb] {
        match left.next_if(|w| w == word) {
            Some(_) => {}
            None => lead.push(word.trim_end_matches(',').into()),
        }
    }
    let known = |w: &String| {
        is_small(w)
            || is_new(w)
            || is_repeating(w)
            || tasks::Category::named(w).is_some()
            || [
                "do", "mezi", "mi", "si", "se", "jeste", "dalsi", "jeden", "jednu", "jedna",
            ]
            .contains(&w.as_str())
            || ["dulezit", "urgentn", "nalehav"]
                .iter()
                .any(|s| w.starts_with(s))
    };
    for at in verb + 1..words.len().min(verb + 4) {
        let word = &words[at];
        let inside = ["do", "mezi"].contains(&words[at - 1].as_str());
        let is_clear = words[verb + 1..at].iter().all(known);
        let (kind, many) = match kind_of(word) {
            _ if word.starts_with("kalendar") && inside => (Kind::Event, false),
            Some((kind, many))
                if (inside || !OTHER_CASE.contains(&word.as_str()))
                    && !ADJECTIVES.iter().any(|a| word.starts_with(a)) =>
            {
                (kind, many && !inside)
            }
            _ => continue,
        };
        return (is_clear || inside).then_some(Creating {
            verb,
            kind_at: at,
            kind,
            many,
            asks: many && words[verb].starts_with("dej"),
            is_clear,
            lead,
        });
    }
    None
}

/// Infinitiv podle konce slova. Podstatná jména na -t pozná jen podle seznamu.
pub fn is_infinitive(word: &str) -> bool {
    const NOUNS: &[&str] = &[
        "pet",
        "sest",
        "devet",
        "deset",
        "dvacet",
        "tricet",
        "byt",
        "let",
        "ucet",
        "list",
        "test",
        "most",
        "host",
        "cast",
        "tiket",
        "ticket",
        "internet",
        "kabat",
        "format",
        "salat",
        "automat",
        "certifikat",
        "limit",
        "kredit",
        "audit",
        "svet",
        "kvet",
        "minut",
        "chat",
    ];
    let lower = word.to_lowercase();
    let lower = lower.trim_matches(|c: char| !c.is_alphanumeric());
    let word = normalize(word).concat();
    let ends = |all: &[&str]| all.iter().any(|end| word.ends_with(end));
    // jen česky: slovo k rozpoznání
    if ["být"].contains(&lower) {
        return true;
    }
    ends(&["ct", "rici", "moci", "peci"])
        || word.len() > 2
            && ends(&["at", "et", "it", "ut", "st", "zt"])
            && !NOUNS.contains(&word.as_str())
            // „Radost“, „turist“
            && !lower.ends_with("ost")
}

/// Víc položek v jedné větě. Když je v ní víc infinitivů, dělí se jen před nimi: „koupit
/// chleba a mléko a zaplatit nájem“ jsou dvě.
pub fn split_items(text: &str) -> Vec<String> {
    let names = split_names(text);
    let starts = |name: &String| name.split(' ').next().is_some_and(is_infinitive);
    if names.iter().filter(|n| starts(n)).count() < 2 {
        return names;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut items: Vec<Vec<&str>> = vec![Vec::new()];
    for (i, word) in words.iter().enumerate() {
        if i > 0 && is_infinitive(word) && (words[i - 1] == "a" || words[i - 1].ends_with(',')) {
            items.push(Vec::new());
        }
        items.last_mut().unwrap().push(word);
    }
    let last = items.len() - 1;
    let items = items.into_iter().enumerate().map(|(i, mut item)| {
        if i < last && item.last() == Some(&"a") {
            item.pop();
        }
        item.join(" ").trim_end_matches([',', '.', ' ']).to_string()
    });
    items.filter(|item| !item.is_empty()).collect()
}

/// Položka seznamu, ze kterého se vybírá.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub name: String,
    pub at: Option<i64>,
    pub repeats: Option<Repeat>,
    /// `at` nese i hodinu. Termín úkolu, celodenní událost a poznámka ji nemají.
    #[serde(default)]
    pub clock: bool,
}

/// Pořadí od nuly, `Last` se počítá od konce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    At(usize),
    Last(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Day {
    /// Den od roku 1970: „zítřejší“.
    On(i64),
    /// Den v týdnu, 0 = neděle: „páteční“.
    Weekday(u16),
}

/// Co z věty říká, které položky seznamu se myslí.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    /// „Všechny“
    pub all: bool,
    /// Zaznělo množné číslo.
    pub many: bool,
    pub repeating: bool,
    pub order: Vec<Order>,
    /// Názvy, jak zazněly.
    pub names: Vec<String>,
    /// Totéž i s přívlastkem dne a části dne před nimi.
    full: Vec<String>,
    day: Option<Day>,
    part: Option<Part>,
    /// Všechna slova za druhem. „Večerní běh“ může být celý název.
    whole: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// Pořadí vybraných položek v seznamu.
    pub picked: Vec<usize>,
    /// Co v seznamu není.
    pub missing: Vec<String>,
    /// Názvy, na které sedí víc položek.
    pub unclear: Vec<String>,
}

/// Slova před názvem, která nic nevybírají.
pub(crate) fn is_small(word: &str) -> bool {
    const SMALL: &[&str] = &[
        "na", "v", "ve", "s", "se", "o", "za", "k", "z", "ze", "ten", "ta", "to", "tu", "ti",
        "tuhle", "tihle", "moje", "moji", "muj", "me", "jen",
    ];
    is_harmless(word) || SMALL.contains(&word)
}

/// „Všechny“
pub(crate) fn is_all(word: &str) -> bool {
    ["vsechni", "vsechna", "vsechno", "vsech", "vse"].contains(&word)
}

/// Den, na který se věta ptá, i jako „zítřejší“, a slova, která k němu nepatří. `None`, když
/// je v ní hodina, odklad nebo opakování.
pub(crate) fn day_asked(text: &str, now: Now) -> Option<(Option<i64>, Vec<String>)> {
    // Holý „pátek“ by mohl být jméno.
    let named = |w: &str| match day_named(&normalize(w).concat()) {
        Some(day) => format!("v {day}"),
        None => w.to_string(),
    };
    let words: Vec<String> = text.split_whitespace().map(named).collect();
    let joined = words.join(" ");
    let found = when::details(&joined, now, false);
    let is_day = match found.found {
        // „Příští týden“ není den. Kdyby tu prošel, z věty by se ztratil a četlo by se všechno.
        when::Found::Nothing => {
            found.day.is_some() || found.rest.len() == joined.split_whitespace().count()
        }
        when::Found::At(at) => at.repeat == Repeat::Jednou && found.day.is_some(),
        _ => false,
    };
    (is_day && !found.timed).then_some((found.day, found.rest))
}

fn part_named(word: &str) -> Option<Part> {
    const PARTS: [(&str, Part); 6] = [
        ("rann", Part::Morning),
        ("dopoledni", Part::Forenoon),
        ("poledni", Part::Noon),
        ("odpoledni", Part::Afternoon),
        ("vecern", Part::Evening),
        ("nocn", Part::Night),
    ];
    let known = PARTS.iter().find(|(stem, _)| word.starts_with(stem));
    known.map(|(_, part)| *part)
}

/// Pořadí na začátku slov a kolik slov zabralo: „druhou“, „číslo dva“, „první dvě“, „obě“.
fn order(words: &[String]) -> Option<(Vec<Order>, usize)> {
    let number = |i: usize| {
        let n = words.get(i)?.parse::<usize>().ok()?;
        (1..=100).contains(&n).then_some(n)
    };
    let word = words.first()?.as_str();
    let first = |n: usize| (0..n).map(Order::At).collect();
    let counted = 1 + usize::from(number(1).is_some());
    Some(match word {
        "obe" | "oba" | "obou" => (first(2), 1),
        "cislo" => (vec![Order::At(number(1)? - 1)], 2),
        _ if word.starts_with("posledni") => (
            (0..number(1).unwrap_or(1)).map(Order::Last).collect(),
            counted,
        ),
        _ => match position(word, 0) {
            Some(0) => (first(number(1).unwrap_or(1)), counted),
            Some(at) => (vec![Order::At(at)], 1),
            None => (vec![Order::At(number(0)? - 1)], 1),
        },
    })
}

impl Selection {
    /// Přečte slova za slovesem. Můžou být, jak zazněla, `names` si pak nechají diakritiku.
    pub fn read(words: &[String], now: Now) -> Self {
        let mut said = Self::default();
        let mut has_kind = false;
        let mut routine = false;
        for piece in split_names(&words.join(" ")) {
            let raw: Vec<&str> = piece.split(' ').collect();
            let plain: Vec<String> = raw.iter().map(|w| normalize(w).join(" ")).collect();
            let mut found = Vec::new();
            // Kde začalo pořadí. Když za ním stojí název, patří k němu: „první pomoc“.
            let mut order_at = None;
            let mut adjective_at = None;
            let mut i = 0;
            while let Some(word) = plain.get(i) {
                let next = plain.get(i + 1).and_then(|w| kind_of(w));
                if let Some((kind, many)) = kind_of(word).filter(|_| !has_kind) {
                    has_kind = true;
                    routine = kind == Kind::Routine;
                    said.many |= many;
                    said.whole.clear();
                    i += 1;
                    continue;
                }
                if is_all(word) {
                    (said.all, said.many) = (true, true);
                } else if is_repeating(word) {
                    said.repeating = true;
                } else if let Some(day) = day_named(word) {
                    said.day = Some(Day::named(day, now));
                    adjective_at.get_or_insert(i);
                } else if let Some(part) = part_named(word) {
                    said.part = Some(part);
                    adjective_at.get_or_insert(i);
                } else if word.parse::<usize>().is_ok() && next.is_some_and(|(_, many)| many) {
                    // „Dva úkoly“ je počet, ne druhý úkol.
                    said.many = true;
                } else if routine
                    && word.parse::<usize>().is_ok()
                    && i > 0
                    && ["v", "ve", "na"].contains(&plain[i - 1].as_str())
                {
                    // „Rutinu v devět“ je čas, rutina se podle něj hledá.
                    break;
                } else if let Some((order, len)) = order(&plain[i..]) {
                    order_at.get_or_insert(i);
                    said.whole.extend_from_slice(&plain[i..i + len]);
                    found.extend(order);
                    i += len;
                    continue;
                } else if !is_small(word) {
                    break;
                }
                said.whole.push(word.clone());
                i += 1;
            }
            if i == plain.len() {
                said.order.extend(found);
                continue;
            }
            said.whole.extend_from_slice(&plain[i..]);
            let end = plain.iter().rposition(|w| !is_harmless(w));
            let from = order_at.unwrap_or(i);
            let end = end.unwrap_or(i);
            said.names.push(raw[from..=end].join(" "));
            let with = adjective_at.map_or(from, |at| from.min(at));
            said.full.push(raw[with..=end].join(" "));
        }
        said.many |= said.order.len() > 1;
        said
    }

    /// Zazněl přívlastek dne a části dne?
    pub fn timed(&self) -> (bool, bool) {
        (self.day.is_some(), self.part.is_some())
    }

    /// Je `at` v den, který přívlastek jmenuje? Bez přívlastku dne vždy.
    pub fn is_on_day(&self, at: i64) -> bool {
        self.day.is_none_or(|day| match day {
            Day::On(day) => at.div_euclid(DAY) == day,
            Day::Weekday(day) => Now::from_stamp(at).weekday == day,
        })
    }

    /// Neřekla věta, které položky myslí?
    pub fn is_bare(&self) -> bool {
        !self.all
            && !self.repeating
            && self.day.is_none()
            && self.part.is_none()
            && self.order.is_empty()
            && self.names.is_empty()
    }

    /// Najde vybrané položky. Holý výběr nevybere nic, co s ním, rozhodne volající.
    pub fn of(&self, entries: &[Entry], now: Now) -> Found {
        let mut found = Found::default();
        if self.is_bare() {
            return found;
        }
        let whole: Vec<String> = content(&self.whole);
        let named =
            |i: &usize| !whole.is_empty() && content(&normalize(&entries[*i].name)) == whole;
        let exact: Vec<usize> = (0..entries.len()).filter(named).collect();
        if let [only] = exact[..] {
            found.picked.push(only);
            return found;
        }
        // „O páteční poradě“: když i s přívlastkem sedí na právě jeden název, patří k němu.
        let own: Vec<Option<usize>> = (self.full.iter().zip(&self.names))
            .map(|(full, name)| {
                let wanted = content(&normalize(full));
                let covered = |i: &usize| {
                    let name = normalize(&entries[*i].name);
                    // Přívlastek dne se v názvu nepozná po začátku slova: „středeční“ a „střechy“.
                    let kept = |w: &String| {
                        let said = (day_named(w), part_named(w));
                        said == (None, None)
                            || name.iter().any(|n| (day_named(n), part_named(n)) == said)
                    };
                    wanted.iter().all(kept) && tasks::covers(&wanted, &name)
                };
                let mut hits = (0..entries.len()).filter(covered);
                let first = hits.next().filter(|_| full != name);
                first.filter(|_| hits.next().is_none())
            })
            .collect();
        let fit = match own.iter().any(Option::is_some) {
            true => Self {
                day: None,
                part: None,
                ..self.clone()
            }
            .fitting(entries, now),
            false => self.fitting(entries, now),
        };
        if self.order.is_empty() && self.names.is_empty() {
            found.picked = fit;
            return found;
        }
        for order in &self.order {
            let at = match order {
                Order::At(at) => Some(*at),
                Order::Last(back) => fit.len().checked_sub(back + 1),
            };
            match at.and_then(|at| fit.get(at)) {
                Some(i) => found.picked.push(*i),
                None => found.missing.push(match order {
                    Order::At(at) => format!("{}.", at + 1),
                    Order::Last(_) => Text("poslední", "last").now().into(),
                }),
            }
        }
        let mut names = &self.names[..];
        while !names.is_empty() {
            if let Some(only) = own.get(self.names.len() - names.len()).copied().flatten() {
                found.picked.push(only);
                names = &names[1..];
                continue;
            }
            // „Mléko a rohlíky“ je nejdřív jeden název, až pak dva.
            let is_named = |name: &String, i: usize| {
                content(&normalize(&entries[i].name)) == content(&normalize(name))
            };
            let joined = (2..=names.len()).rev().find_map(|n| {
                let joined = names[..n].join(" a ");
                let [only] = matching(&joined, &fit, entries, false)[..] else {
                    return None;
                };
                // Jen část spojeného názvu nevyhraje, když každé jméno sedí samo přesně.
                let each = || {
                    names[..n]
                        .iter()
                        .all(|name| fit.iter().any(|i| is_named(name, *i)))
                };
                (is_named(&joined, only) || !each()).then_some((n, only))
            });
            if let Some((n, only)) = joined {
                found.picked.push(only);
                names = &names[n..];
                continue;
            }
            let hits = matching(&names[0], &fit, entries, self.names.len() > 1);
            match hits[..] {
                [] => found.missing.push(names[0].clone()),
                [_, _, ..] if !self.all => found.unclear.push(names[0].clone()),
                _ => found.picked.extend(hits),
            }
            names = &names[1..];
        }
        let mut seen = Vec::new();
        found.picked.retain(|i| {
            let fresh = !seen.contains(i);
            seen.push(*i);
            fresh
        });
        found
    }

    /// Položky, na které sedí všechny přívlastky.
    fn fitting(&self, entries: &[Entry], now: Now) -> Vec<usize> {
        let fits = |i: &usize| {
            let e = &entries[*i];
            (!self.repeating || e.repeats.is_some_and(|r| r != Repeat::Jednou))
                && self
                    .part
                    .is_none_or(|part| e.clock && e.at.is_some_and(|at| is_in(part, at)))
        };
        let fit: Vec<usize> = (0..entries.len()).filter(fits).collect();
        let Some(day) = self.day else {
            return fit;
        };
        let only = |fits: &dyn Fn(&Entry) -> bool| -> Vec<usize> {
            let all = fit.iter().copied();
            all.filter(|i| fits(&entries[*i])).collect()
        };
        let once = only(&|e| day.is_once(e, now));
        let weekly = only(&|e| day.is_weekly(e));
        // „Pondělní“ je hlavně to, co se opakuje v pondělí, „zítřejší“ to, co je jen zítra.
        let (first, second) = match day {
            Day::Weekday(_) => (weekly, once),
            Day::On(_) => (once, weekly),
        };
        if first.is_empty() { second } else { first }
    }
}

impl Day {
    /// Slovo z [`day_named`].
    fn named(day: &str, now: Now) -> Self {
        let today = now.stamp().div_euclid(DAY);
        match day {
            "dnes" => Self::On(today),
            "zitra" => Self::On(today + 1),
            "pozitri" => Self::On(today + 2),
            _ => {
                let days = [
                    "nedeli", "pondeli", "uteri", "stredu", "ctvrtek", "patek", "sobotu",
                ];
                Self::Weekday(days.iter().position(|d| *d == day).unwrap_or(0) as u16)
            }
        }
    }

    /// Jednorázová položka toho dne. Den v týdnu je ten nejbližší.
    fn is_once(self, entry: &Entry, now: Now) -> bool {
        let day = match self {
            Self::On(day) => day,
            Self::Weekday(day) => {
                let ahead = (i64::from(day) - i64::from(now.weekday)).rem_euclid(7);
                now.stamp().div_euclid(DAY) + ahead
            }
        };
        entry.repeats.is_none_or(|r| r == Repeat::Jednou)
            && entry.at.is_some_and(|at| at.div_euclid(DAY) == day)
    }

    /// Týdenní položka s tím dnem. Denní ani pracovní ne.
    fn is_weekly(self, entry: &Entry) -> bool {
        let Some(at) = entry.at else { return false };
        let days = match entry.repeats {
            Some(Repeat::Tydne) => 1 << Now::from_stamp(at).weekday,
            Some(Repeat::Dny(days)) => days,
            _ => return false,
        };
        let day = match self {
            Self::On(day) if day < at.div_euclid(DAY) => return false,
            Self::On(day) => Now::from_stamp(day * DAY).weekday,
            Self::Weekday(day) => day,
        };
        days & 1 << day != 0
    }
}

/// Je to v té části dne? Ráno je od pěti do deseti.
fn is_in(part: Part, at: i64) -> bool {
    let minute = (at.rem_euclid(DAY) / 60) as u32;
    match part {
        Part::Morning => (5 * 60..=10 * 60).contains(&minute),
        _ => covers(part, minute, false),
    }
}

/// Slova, podle kterých se hledá název.
fn content(words: &[String]) -> Vec<String> {
    let mut words = words.to_vec();
    words.retain(|w| !is_small(w));
    words
}

/// Které z položek `fit` název myslí. Celý název má přednost. S `listed` zazněl ve výčtu, takže
/// z „mléko a rohlíky“ nestačí jen mléko, jinak by s ním zmizely i rohlíky.
fn matching(name: &str, fit: &[usize], entries: &[Entry], listed: bool) -> Vec<usize> {
    let wanted = content(&normalize(name));
    if wanted.is_empty() {
        return Vec::new();
    }
    let only = |fits: &dyn Fn(&str) -> bool| -> Vec<usize> {
        let all = fit.iter().copied();
        all.filter(|i| fits(&entries[*i].name)).collect()
    };
    let exact = only(&|name| content(&normalize(name)) == wanted);
    if !exact.is_empty() {
        return exact;
    }
    let is_touched = |part: &String| {
        let part = normalize(part);
        wanted
            .iter()
            .any(|w| tasks::covers(std::slice::from_ref(w), &part))
    };
    only(&|name| {
        tasks::covers(&wanted, &normalize(name))
            && (!listed || split_names(name).iter().all(is_touched))
    })
}

/// Výčet na názvy: „koš, léky a mléko“
pub fn split_names(text: &str) -> Vec<String> {
    let mut names = vec![Vec::new()];
    for word in text.split_whitespace() {
        let bare = word.trim_matches([',', '„', '“', '"', '!', '?']);
        if bare != "a" && !bare.is_empty() {
            names.last_mut().unwrap().push(bare);
        }
        if bare == "a" || word.ends_with(',') {
            names.push(Vec::new());
        }
    }
    names
        .iter()
        .map(|name| name.join(" ").trim_end_matches('.').to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Neděle 27. prosince 2026, stejně jako `tools::tests::probe`.
    fn now() -> Now {
        Now::parse("2026-12-27 12:00").unwrap()
    }

    fn read(text: &str) -> Selection {
        let words: Vec<String> = text.split_whitespace().map(String::from).collect();
        Selection::read(&words, now())
    }

    fn entry(name: &str, at: &str, repeat: Repeat) -> Entry {
        Entry {
            name: name.into(),
            at: Some(Now::parse(at).unwrap().stamp()),
            repeats: Some(repeat),
            clock: true,
        }
    }

    fn named(names: &[&str]) -> Vec<Entry> {
        let entry = |name: &&str| Entry {
            name: name.to_string(),
            at: None,
            repeats: None,
            clock: false,
        };
        names.iter().map(entry).collect()
    }

    /// Připomínky z `tools::tests::probe`.
    fn reminders() -> Vec<Entry> {
        vec![
            entry("vzít léky", "2026-12-27 20:00", Repeat::Denne),
            entry("zavolat mámě", "2026-12-28 08:00", Repeat::Jednou),
            entry("vynést koš", "2026-12-28 08:00", Repeat::Tydne),
            entry("zubař", "2026-12-28 10:00", Repeat::Jednou),
        ]
    }

    /// Vybrané, nenalezené a nejasné názvy, oddělené svislítkem.
    #[track_caller]
    fn check(entries: &[Entry], cases: &[(&str, &str)]) {
        for (text, expected) in cases {
            let found = read(text).of(entries, now());
            let picked: Vec<&str> = found.picked.iter().map(|i| &*entries[*i].name).collect();
            let shown = [
                picked.join(", "),
                found.missing.join(", "),
                found.unclear.join(", "),
            ];
            assert_eq!(shown.join(" | "), *expected, "„{text}“");
        }
    }

    #[test]
    fn verbs_and_kinds_have_one_meaning() {
        let words = |text: &str| normalize(text);
        for (text, verb) in [
            ("přidej úkol", Some(Verb::Add)),
            ("zapište poznámku", Some(Verb::Add)),
            ("poznamenej si", Some(Verb::Add)),
            ("dej mi budík", Some(Verb::Add)),
            ("dej do úkolů mléko", Some(Verb::Add)),
            ("dej ho doleva", None),
            ("nový úkol koupit mléko", Some(Verb::Add)),
            ("nová poznámka", Some(Verb::Add)),
            ("nový Jičín", None),
            ("vypište úkoly", Some(Verb::List)),
            ("řekněte úkoly", Some(Verb::List)),
            ("jaké mám úkoly", Some(Verb::List)),
            ("jaké jsou moje úkoly", Some(Verb::List)),
            ("co mám za úkoly", Some(Verb::List)),
            ("co mám dělat", None),
            ("jaké je počasí", None),
            ("odstraňte úkol", Some(Verb::Remove)),
            ("vymaž úkol", Some(Verb::Remove)),
            ("odeber úkol", Some(Verb::Remove)),
            ("", None),
        ] {
            assert_eq!(verb_of(&words(text)), verb, "{text}");
        }
        assert!(is(Verb::Remove, "zruste") && !is(Verb::Remove, "nezrus"));
        for (word, kind) in [
            ("připomínku", Some((Kind::Reminder, false))),
            ("připomínky", Some((Kind::Reminder, true))),
            ("připomínek", Some((Kind::Reminder, true))),
            ("budík", Some((Kind::Alarm, false))),
            ("úkolem", Some((Kind::Task, false))),
            ("úkolech", Some((Kind::Task, true))),
            ("návyky", Some((Kind::Habit, true))),
            ("rutin", Some((Kind::Routine, true))),
            ("rutinu", Some((Kind::Routine, false))),
            ("projekty", Some((Kind::Project, true))),
            ("poznámek", Some((Kind::Note, true))),
            ("poznamenej", None),
            ("schůzek", Some((Kind::Event, true))),
            ("událost", Some((Kind::Event, false))),
            ("časovače", Some((Kind::Timer, true))),
            ("minutku", Some((Kind::Timer, false))),
            ("hlídání", Some((Kind::Watch, false))),
            ("pravidelné", None),
        ] {
            assert_eq!(kind_of(&words(word)[0]), kind, "{word}");
        }
        assert_eq!(Kind::Reminder.accusative(), "připomínku");
        assert_eq!(Kind::Reminder.count(1), "1 připomínku");
        assert_eq!(Kind::Task.count(3), "3 úkoly");
        assert_eq!(Kind::Event.count(5), "5 událostí");
        for (word, is) in [
            ("pravidelné", true),
            ("opakovaný", true),
            ("opakující", true),
            ("páteční", false),
        ] {
            assert_eq!(is_repeating(&words(word)[0]), is, "{word}");
        }
    }

    #[test]
    fn selection_is_read_the_same_everywhere() {
        use Order::{At, Last};
        for (text, order) in [
            ("první", vec![At(0)]),
            ("tu druhou", vec![At(1)]),
            ("číslo dva", vec![At(1)]),
            ("1", vec![At(0)]),
            ("poslední", vec![Last(0)]),
            ("první dvě", vec![At(0), At(1)]),
            ("poslední dvě", vec![Last(0), Last(1)]),
            ("obě", vec![At(0), At(1)]),
            ("první a třetí", vec![At(0), At(2)]),
            ("druhý úkol", vec![At(1)]),
        ] {
            let said = read(text);
            assert_eq!(said.order, order, "{text}");
            assert_eq!(said.many, order.len() > 1, "{text}");
            assert!(said.names.is_empty() && !said.is_bare(), "{text}");
        }
        let said = read("všechny pravidelné");
        assert!(said.all && said.many && said.repeating && said.names.is_empty());
        let said = read("páteční");
        assert_eq!(said.day, Some(Day::Weekday(5)));
        assert!(said.names.is_empty() && !said.is_bare());
        assert_eq!(read("koš a léky").names, ["koš", "léky"]);
        assert_eq!(
            read("koš, léky a mléko prosím").names,
            ["koš", "léky", "mléko"]
        );
        // Číslo a druh uvnitř názvu k výběru nepatří.
        assert_eq!(read("úkol první pomoc").names, ["první pomoc"]);
        assert_eq!(read("připomínku na schůzku").names, ["schůzku"]);
        assert_eq!(read("koupit 8 rohlíků").names, ["koupit 8 rohlíků"]);
        // „Dva úkoly“ je počet, ne druhý úkol.
        for (text, many) in [
            ("připomínku", false),
            ("připomínky", true),
            ("dva úkoly", true),
        ] {
            let said = read(text);
            assert!(said.is_bare(), "{text}");
            assert_eq!(said.many, many, "{text}");
            assert_eq!(said.of(&reminders(), now()), Found::default(), "{text}");
        }
    }

    #[test]
    fn adjective_must_fit() {
        check(
            &reminders(),
            &[
                ("páteční", " |  | "),
                ("pondělní", "vynést koš |  | "),
                ("zítřejší", "zavolat mámě, zubař |  | "),
                ("ranní", "zavolat mámě, vynést koš, zubař |  | "),
                ("večerní", "vzít léky |  | "),
                ("pravidelné", "vzít léky, vynést koš |  | "),
                ("druhou zítřejší", "zubař |  | "),
                ("zítřejší léky", " | léky | "),
                (
                    "všechny",
                    "vzít léky, zavolat mámě, vynést koš, zubař |  | ",
                ),
            ],
        );
        let edges = [
            entry("a", "2026-12-28 04:59", Repeat::Jednou),
            entry("b", "2026-12-28 05:00", Repeat::Jednou),
            entry("c", "2026-12-28 10:00", Repeat::Jednou),
            entry("d", "2026-12-28 10:01", Repeat::Jednou),
        ];
        assert_eq!(read("ranní").of(&edges, now()).picked, [1, 2]);
        let routine = [entry("řekni počasí", "2026-12-28 09:00", Repeat::Denne)];
        check(
            &routine,
            &[("večerní", " |  | "), ("ranní", "řekni počasí |  | ")],
        );
        // Den sedí na jednorázovou i týdenní, na denní a pracovní ne.
        let friday = [
            entry("účetní", "2027-01-01 09:00", Repeat::Jednou),
            entry("za týden", "2027-01-08 09:00", Repeat::Jednou),
            entry("denně", "2027-01-01 09:00", Repeat::Denne),
            entry("pracovní", "2027-01-01 09:00", Repeat::Pracovni),
        ];
        check(&friday, &[("páteční", "účetní |  | ")]);
        let days = [entry("běh", "2026-12-28 09:00", Repeat::Dny(0b10_0010))];
        check(
            &days,
            &[
                ("páteční", "běh |  | "),
                ("zítřejší", "běh |  | "),
                ("úterní", " |  | "),
            ],
        );
    }

    #[test]
    fn whole_name_first_then_pieces() {
        let shopping = named(&["mléko a rohlíky", "chleba"]);
        check(
            &shopping,
            &[
                ("mléko a rohlíky", "mléko a rohlíky |  | "),
                ("mléko a chleba", "chleba | mléko | "),
                ("chleba, mléko a rohlíky", "chleba, mléko a rohlíky |  | "),
                ("mléko", "mléko a rohlíky |  | "),
                ("třetí", " | 3. | "),
            ],
        );
        let doctors = named(&["zubař Novák", "zubař Dvořák", "večerní běh"]);
        check(
            &doctors,
            &[
                ("zubaře", " |  | zubaře"),
                ("zubaře Nováka", "zubař Novák |  | "),
                ("všechny zubaře", "zubař Novák, zubař Dvořák |  | "),
                // Celý název má přednost před významem slov.
                ("úkol večerní běh", "večerní běh |  | "),
                ("poslední a zubaře Nováka", "večerní běh, zubař Novák |  | "),
            ],
        );
        check(&named(&["koš", "koš"]), &[("koš", " |  | koš")]);
        check(
            &named(&["mléko", "chleba", "chleba s mlékem"]),
            &[("mléko a chleba", "mléko, chleba |  | ")],
        );
    }

    #[test]
    fn adjective_of_a_name_is_not_a_filter() {
        let habits = named(&["ranní rozcvička", "meditace"]);
        check(
            &habits,
            &[(
                "návyky ranní rozcvička a meditace",
                "ranní rozcvička, meditace |  | ",
            )],
        );
        let meetings = named(&["páteční porada v zasedačce", "nákup"]);
        check(
            &meetings,
            &[(
                "poznámku o páteční poradě",
                "páteční porada v zasedačce |  | ",
            )],
        );
        let notes = vec![
            entry("domluvit noční směnu", "2026-12-26 12:00", Repeat::Jednou),
            entry("směna autem", "2026-12-26 23:00", Repeat::Jednou),
        ];
        check(
            &notes,
            &[("poznámku o noční směně", "domluvit noční směnu |  | ")],
        );
        // Stejný začátek slova nestačí, „středeční“ není „střechy“.
        for (other, said) in [
            ("úklid střechy", "úkol středeční úklid"),
            ("úklid čtvrtletní", "úkol čtvrteční úklid"),
            ("úklid po večeři", "úkol večerní úklid"),
        ] {
            let at = match said {
                "úkol středeční úklid" => "2026-12-30 12:00",
                "úkol čtvrteční úklid" => "2026-12-31 12:00",
                _ => "2026-12-26 19:00",
            };
            let tasks = vec![
                entry("úklid", at, Repeat::Jednou),
                entry(other, "2027-01-10 12:00", Repeat::Jednou),
            ];
            check(&tasks, &[(said, "úklid |  | ")]);
        }
    }

    #[test]
    fn names_are_split_by_commas_and_and() {
        assert_eq!(split_names("koš, léky a mléko."), ["koš", "léky", "mléko"]);
        assert_eq!(
            split_names("koupit 1,5 litru mléka"),
            ["koupit 1,5 litru mléka"]
        );
        assert!(split_names(" , a ").is_empty());
    }
}
