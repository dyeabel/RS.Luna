//! Co Luna eviduje, jako jeden seznam pro každý druh. Vypisuje se z něj podle dne a opakování
//! a pamatuje si, co zaznělo naposledy.

use super::*;
use crate::{
    agenda,
    matcher::normalize,
    reminders,
    reply::{self, Lang, Text},
    say,
    tasks::{Filter, Hit, Task, Unit, pick, today},
    when::{self, Repeat},
    wording::{self, Entry, Kind, Order, Selection, Verb},
};

/// Jedna věc, kterou Luna eviduje.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Item {
    pub kind: Kind,
    /// Podle čeho se pozná, že je to pořád ona. Skládá se z uložených polí.
    pub id: String,
    pub entry: Entry,
    /// Jak ji Luna řekne.
    pub said: String,
    /// Kdy nastane, jak to zazní. Prázdné, když to druh neříká.
    #[serde(default)]
    pub when: String,
    /// Z Protonu, Luna ji jen čte.
    #[serde(default)]
    pub foreign: bool,
}

/// Výpis, který zazněl naposledy.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub kind: Kind,
    /// V pořadí, jak zazněly.
    pub ids: Vec<String>,
}

/// Co má výpis ukázat.
#[derive(Debug, PartialEq)]
pub(crate) struct Listing {
    pub kind: Kind,
    /// Den od roku 1970.
    pub day: Option<i64>,
    pub repeating: bool,
}

impl Listing {
    /// „Jaké mám zítra připomínky“. `None`, když věta výpis nechce nebo v ní zbylo něco
    /// neznámého.
    pub fn read(text: &str, now: Now) -> Option<Self> {
        let (day, rest) = wording::day_asked(text, now)?;
        let words: Vec<String> = rest.iter().map(|w| normalize(w).concat()).collect();
        let from = words.iter().position(|w| !wording::is_small(w))?;
        let starts = wording::verb_of(&words[from..]) == Some(Verb::List)
            || wording::is_repeating(&words[from])
            || wording::kind_of(&words[from]).is_some_and(|(_, many)| many);
        let known = |w: &String| {
            wording::is_small(w)
                || wording::is(Verb::List, w)
                || wording::is_all(w)
                || wording::is_repeating(w)
                || ["jake", "jsou", "mam", "co"].contains(&w.as_str())
        };
        let (kinds, others): (Vec<_>, Vec<_>) =
            words.iter().partition(|w| wording::kind_of(w).is_some());
        let [kind] = kinds[..] else { return None };
        // „V poznámkách“ a „k úkolům“ jsou odpověď na něco, ne výpis.
        if ["ch", "m", "ami"].iter().any(|end| kind.ends_with(end)) {
            return None;
        }
        let (kind, many) = wording::kind_of(kind)?;
        // „Seznam úkolů“ zní po odstranění diakritiky jako „úkolu“.
        let many = many || kind == Kind::Watch || words.iter().any(|w| w == "seznam");
        (starts && many && others.into_iter().all(known)).then(|| Self {
            kind,
            day,
            repeating: words.iter().any(|w| wording::is_repeating(w)),
        })
    }
}

/// „Na pátek žádnou připomínku nemáte.“
pub(crate) fn nothing_on(day: i64, what: &str, now: Now) -> String {
    let at = Now::from_stamp(day * DAY);
    let on = Text("", "on ").now();
    let comma = Text("", ",").now();
    let said = match day - today(now) {
        0 => Text("dnes", "today").now().into(),
        1 => Text("zítra", "tomorrow").now().into(),
        2 => Text("pozítří", "the day after tomorrow").now().into(),
        3..=6 => format!("{on}{}", at.weekday_4()),
        _ => format!("{on}{}{comma} {}", at.weekday_4(), at.day_and_month()),
    };
    say!("Na {said} {what} nemáte.", "You have no {what} {said}.")
}

fn named(kind: Kind, name: String) -> Item {
    Item {
        kind,
        id: name.clone(),
        said: name.clone(),
        when: String::new(),
        foreign: false,
        entry: Entry {
            name,
            at: None,
            repeats: None,
            clock: false,
        },
    }
}

fn task(task: &Task, now: Now) -> Item {
    // shortcut: `Repeat` neumí měsíc, rok ani „každé dva týdny“, takové se berou jako týdenní.
    // Až na tom bude záležet, potřebuje `Entry` vlastní opakování.
    let repeats = task.opakovani.map(|every| match every.jednotka {
        Unit::Den if every.po <= 1 => Repeat::Denne,
        Unit::Pracovni => Repeat::Pracovni,
        _ => Repeat::Tydne,
    });
    let mut item = named(Kind::Task, task.title());
    item.id = task.od.to_string();
    item.said = task.spoken(today(now));
    item.entry.at = task.termin.map(|day| day * DAY);
    item.entry.repeats = repeats;
    item
}

fn event(event: &agenda::Item, now: Now) -> Item {
    let mut item = named(Kind::Event, event.title().to_string());
    let when = match event.all_day {
        true => agenda::day_words(event.day(), now),
        false => when::describe(event.start, Repeat::Jednou, now),
    };
    item.id = format!("{} {}", event.uid, event.start);
    item.said = format!("{when} {}", event.title());
    item.when = when;
    item.foreign = event.foreign;
    item.entry.at = Some(event.start);
    item.entry.clock = !event.all_day;
    // shortcut: jak často se událost opakuje, výskyt neříká, viz `task`.
    item.entry.repeats = event.repeats.then_some(Repeat::Tydne);
    item
}

impl Tools {
    /// Všechno jednoho druhu v pořadí, v jakém to Luna vyjmenuje.
    pub fn items(&self, kind: Kind, now: Now) -> Vec<Item> {
        match kind {
            Kind::Reminder | Kind::Alarm => {
                let all = self.reminders.all().into_iter();
                all.filter(|r| kind == Kind::Reminder || r.is_alarm())
                    .map(|r| Item {
                        kind,
                        id: r.id(),
                        entry: r.entry(now),
                        when: r.when(now),
                        foreign: false,
                        // Že je to budíček, z výpisu budíků plyne.
                        said: match kind {
                            Kind::Alarm => r.when(now),
                            _ => r.label(now),
                        },
                    })
                    .collect()
            }
            Kind::Task => self.tasks_only(&Filter::default(), now),
            Kind::Habit => {
                let all = self.habits.all().into_iter();
                all.map(|h| {
                    let mut item = named(kind, h.nazev.clone());
                    item.entry.repeats = Some(match h.is_daily() {
                        true => Repeat::Denne,
                        false => Repeat::Tydne,
                    });
                    item
                })
                .collect()
            }
            Kind::Routine => {
                let all = self.routines.all().into_iter();
                all.map(|r| Item {
                    kind,
                    id: r.id(),
                    said: r.said(now),
                    when: when::describe(r.at(), r.opakovat, now),
                    foreign: false,
                    entry: Entry {
                        at: Some(r.at()),
                        repeats: Some(r.opakovat),
                        name: r.veta,
                        clock: true,
                    },
                })
                .collect()
            }
            Kind::Project => {
                let all = self.projects.all().into_iter();
                all.filter(|p| p.hotovo.is_none())
                    .map(|p| named(kind, p.nazev))
                    .collect()
            }
            Kind::Note => {
                let all = self.notes.last(usize::MAX).unwrap_or_else(|e| {
                    crate::problem!(
                        "poznámky nejdou přečíst: {e:#}";
                        "the notes cannot be read: {e:#}"
                    );
                    Vec::new()
                });
                all.into_iter()
                    .map(|line| {
                        let (at, text) = line.split_once('\t').unwrap_or(("", &line));
                        let mut item = named(kind, text.into());
                        item.entry.at = Now::parse(at).ok().map(Now::stamp);
                        Item { id: line, ..item }
                    })
                    .collect()
            }
            Kind::Event => self.nearest_events(now, |_| true),
            Kind::Timer => {
                let all = self.timers.all().into_iter();
                all.map(|t| Item {
                    kind,
                    id: t.id(),
                    said: t.said(now),
                    when: String::new(),
                    foreign: false,
                    entry: Entry {
                        name: t.name(),
                        at: Some(t.ends),
                        repeats: None,
                        clock: true,
                    },
                })
                .collect()
            }
            Kind::Watch => {
                let all = self.watches.named().into_iter();
                all.map(|(key, said)| Item {
                    said,
                    ..named(kind, key)
                })
                .collect()
            }
        }
    }

    pub(super) fn tasks_only(&self, filter: &Filter, now: Now) -> Vec<Item> {
        let list = self.tasks.filtered(filter, now);
        list.iter().map(|t| task(t, now)).collect()
    }

    /// Události dnů `from` až `to`, které ještě neskončily.
    fn coming(&self, from: i64, to: i64, now: Now) -> Vec<agenda::Item> {
        let mut all = self.agenda.on(from, to);
        if from == today(now) {
            all.retain(|e| e.all_day || e.end >= now.stamp());
        }
        all
    }

    pub(crate) fn events(&self, from: i64, to: i64, now: Now) -> Vec<Item> {
        let all = self.coming(from, to, now);
        all.iter().map(|e| event(e, now)).collect()
    }

    /// Z opakované události stačí nejbližší výskyt, který `keep` vezme.
    fn nearest_events(&self, now: Now, keep: impl Fn(i64) -> bool) -> Vec<Item> {
        let mut seen = Vec::new();
        let mut all = self.coming(today(now), today(now) + 365, now);
        all.retain(|e| {
            let fresh = keep(e.start) && !seen.contains(&e.uid);
            if fresh {
                seen.push(e.uid.clone());
            }
            fresh
        });
        all.iter().map(|e| event(e, now)).collect()
    }

    /// Co jde najít jménem: i dokončený projekt, který výpis nemá.
    fn findable(&self, kind: Kind, now: Now) -> Vec<Item> {
        match kind {
            Kind::Project => {
                let all = self.projects.all().into_iter();
                all.map(|p| named(kind, p.nazev)).collect()
            }
            _ => self.items(kind, now),
        }
    }

    /// Položka se hledá podle `id`. Výpis dne má i pozdější výskyty, než drží [`Tools::items`].
    fn by_ids(&self, kind: Kind, now: Now) -> Vec<Item> {
        match kind {
            Kind::Event => self.events(today(now), today(now) + 365, now),
            _ => self.findable(kind, now),
        }
    }

    /// Poslední výpis, s druhem jen když byl jeho.
    pub fn listed(&self, kind: Option<Kind>) -> Option<Listed> {
        let listed = self.listed.lock().unwrap().clone();
        listed.filter(|l| kind.is_none_or(|kind| kind == l.kind))
    }

    /// Zapamatuje si, co právě zaznělo.
    pub fn note_listed(&self, kind: Kind, items: &[Item]) {
        *self.listed.lock().unwrap() = Some(Listed {
            kind,
            ids: items.iter().map(|i| i.id.clone()).collect(),
        });
    }

    pub fn forget_listed(&self) {
        *self.listed.lock().unwrap() = None;
    }

    /// Kolik je kromě připomínek rutin a opakovaných úkolů, aby je jejich výpis nezamlčel.
    pub fn besides(&self, now: Now) -> Option<String> {
        let tasks = self.items(Kind::Task, now).into_iter();
        let tasks = tasks.filter(|t| t.entry.repeats.is_some()).count();
        let routines = self.items(Kind::Routine, now).len();
        let mut parts = Vec::new();
        if tasks > 0 {
            parts.push(match reply::current() {
                Lang::Cs => {
                    // jen česky: anglické tvary jsou v druhé větvi
                    let forms = ["opakovaný úkol", "opakované úkoly", "opakovaných úkolů"];
                    let [one, few, many] = forms;
                    crate::week::count(tasks, one, few, many)
                }
                Lang::En => reply::count(tasks, "repeating task", "repeating tasks"),
            });
        }
        if routines > 0 {
            parts.push(Kind::Routine.count(routines));
        }
        (!parts.is_empty()).then(|| {
            let parts = parts.join(Text(" a ", " and ").now());
            say!("Kromě toho máte {parts}.", "You also have {parts}.")
        })
    }

    /// Připomínky nebo budíky, které věta chce. Bez dne a opakování všechny.
    pub(super) fn read_reminders(&self, words: &str, now: Now) -> String {
        let asked = Listing::read(words, now).unwrap_or(Listing {
            kind: Kind::Reminder,
            day: None,
            repeating: false,
        });
        let is_alarm = asked.kind == Kind::Alarm;
        let mut all = self.items(asked.kind, now);
        // Odložený výskyt stojí mimo řadu a má vlastní den i hodinu.
        let reminders = self.reminders.all();
        all.retain_mut(|item| {
            let repeat = item.entry.repeats.unwrap_or_default();
            let at = item.entry.at.unwrap_or_default();
            let fits = |day| reminders::falls_on(at, repeat, day);
            let regular = asked.day.is_none_or(fits);
            let later = asked.day.and_then(|day| {
                let moved = reminders.iter().find(|r| r.id() == item.id)?;
                let (at, when) = moved.postponed(now)?;
                (at.div_euclid(DAY) == day).then_some(when)
            });
            let moved = later.is_some();
            if let Some(when) = later {
                let said = match is_alarm {
                    true => when,
                    false => format!("{when} {}", item.entry.name).trim_end().into(),
                };
                item.said = match regular {
                    true => format!("{}; {said}", item.said),
                    false => said,
                };
            }
            (!asked.repeating || repeat != Repeat::Jednou) && (regular || moved)
        });
        let shown = &all[..all.len().min(reminders::SPOKEN)];
        self.mention(shown.iter().map(|i| i.id.clone()).collect());
        self.note_listed(asked.kind, shown);
        let (many, no, regular, one) = match is_alarm {
            true => (
                Text("budíky", "alarms"),
                Text("žádný", ""),
                Text("pravidelný ", "repeating "),
                Text("budík", "alarms"),
            ),
            false => (
                Text("připomínky", "reminders"),
                Text("žádnou", ""),
                Text("pravidelnou ", "repeating "),
                Text("připomínku", "reminders"),
            ),
        };
        let (many, one) = (many.now(), one.now());
        let mut said = match (asked.day, asked.repeating) {
            _ if !all.is_empty() => {
                let said = all.iter().map(|i| i.said.clone()).collect();
                reminders::enumerate(&agenda::capital(many), said)
            }
            (Some(day), repeating) => {
                let regular = if repeating { regular.now() } else { "" };
                let no = no.now();
                // Anglické „no“ je už ve větě, `no` je tam prázdné.
                let what = format!("{no} {regular}{one}");
                nothing_on(day, what.trim_start(), now)
            }
            (None, true) => say!("Pravidelné {many} nemáte.", "You have no repeating {many}."),
            (None, false) => say!("Žádné {many} nemáte.", "You have no {many}."),
        };
        // Počty platí pro všechny dny, k jednomu nepatří.
        if !is_alarm
            && asked.day.is_none()
            && let Some(more) = self.besides(now)
        {
            said += &format!(" {more}");
        }
        said
    }
}

/// Kde se hledá věc, která ve svém druhu není, v tomto pořadí.
const ELSEWHERE: [Kind; 6] = [
    Kind::Task,
    Kind::Habit,
    Kind::Reminder,
    Kind::Routine,
    Kind::Event,
    Kind::Project,
];

/// Jeden druh v obou řečech.
struct Words {
    one: Text,
    /// Sedmý pád po „mezi“, anglicky množné číslo.
    among: Text,
    female: bool,
}

fn words(kind: Kind) -> Words {
    let (one, among, female) = match kind {
        Kind::Reminder => (
            Text("připomínka", "reminder"),
            Text("připomínkami", "reminders"),
            true,
        ),
        Kind::Alarm => (Text("budík", "alarm"), Text("budíky", "alarms"), false),
        Kind::Task => (Text("úkol", "task"), Text("úkoly", "tasks"), false),
        Kind::Habit => (Text("návyk", "habit"), Text("návyky", "habits"), false),
        Kind::Routine => (
            Text("rutina", "routine"),
            Text("rutinami", "routines"),
            true,
        ),
        Kind::Project => (
            Text("projekt", "project"),
            Text("projekty", "projects"),
            false,
        ),
        Kind::Note => (Text("poznámka", "note"), Text("poznámkami", "notes"), true),
        Kind::Event => (Text("událost", "event"), Text("událostmi", "events"), true),
        Kind::Timer => (Text("časovač", "timer"), Text("časovači", "timers"), false),
        Kind::Watch => (
            Text("hlídání", "watch"),
            Text("hlídáními", "watches"),
            false,
        ),
    };
    Words { one, among, female }
}

impl Words {
    fn it(&self) -> &'static str {
        if self.female {
            Text("ji", "it").now()
        } else {
            Text("ho", "it").now()
        }
    }
}

/// „První připomínka je zavolat mámě, zítra v 8:00. Mám ji smazat?“
fn ordinal_question(deed: Deed, order: Order, item: &Item) -> String {
    // Tvar pro mužský a ženský rod, anglický je stejný.
    const ORDINALS: [(Text, Text); 5] = [
        (Text("První", "first"), Text("První", "first")),
        (Text("Druhý", "second"), Text("Druhá", "second")),
        (Text("Třetí", "third"), Text("Třetí", "third")),
        (Text("Čtvrtý", "fourth"), Text("Čtvrtá", "fourth")),
        (Text("Pátý", "fifth"), Text("Pátá", "fifth")),
    ];
    let kind = words(item.kind);
    let number: String = match order {
        Order::Last(_) => Text("Poslední", "last").now().into(),
        Order::At(at) => match ORDINALS.get(at) {
            Some((he, she)) => if kind.female { she } else { he }.now().into(),
            None => {
                let n = at + 1;
                let end = match (n % 10, n % 100) {
                    (_, 11..=13) => "th",
                    (1, _) => "st",
                    (2, _) => "nd",
                    (3, _) => "rd",
                    _ => "th",
                };
                // jiné údaje: anglická koncovka
                say!("{n}.", "{n}{end}")
            }
        },
    };
    let when = match item.when.as_str() {
        "" => String::new(),
        when => format!(", {when}"),
    };
    let verb = match deed {
        Deed::Remove => Text("smazat", "delete"),
        Deed::Done => Text("odškrtnout", "tick off"),
    }
    .now();
    let (one, name, it) = (kind.one.now(), &item.entry.name, kind.it());
    say!(
        "{number} {one} je {name}{when}. Mám {it} {verb}?",
        "The {number} {one} is {name}{when}. Should I {verb} {it}?"
    )
}

/// Druh položky, jak ho Luna řekne po „je to“. Anglicky s členem.
fn noun(item: &Item) -> String {
    let repeats = item.entry.repeats.is_some_and(|r| r != Repeat::Jednou);
    match item.kind {
        Kind::Task if repeats => Text("opakovaný úkol", "a repeating task").now().into(),
        kind => {
            let one = words(kind).one.now();
            let article = if one.starts_with(['a', 'e']) {
                "an"
            } else {
                "a"
            };
            // jiné údaje: anglický člen
            say!("{one}", "{article} {one}")
        }
    }
}

/// „číst a běhat“
fn joined(items: &[Item]) -> String {
    let names: Vec<&str> = items.iter().map(|i| i.entry.name.as_str()).collect();
    names.join(Text(" a ", " and ").now())
}

/// „Splnil jsem návyk“, ale je to úkol: jiný druh se nezamlčí a napřed se zeptá.
fn habit_is_task(items: &[Item]) -> Option<String> {
    let task = items.iter().find(|i| i.kind == Kind::Task)?;
    let ask = match items {
        [_] => say!("Mám ho odškrtnout?", "Should I tick it off?"),
        _ => say!("Mám odškrtnout {}?", "Should I tick off {}?", joined(items)),
    };
    let (name, noun) = (&task.entry.name, noun(task));
    Some(say!(
        "Návyk {name} nemám, je to {noun}. {ask}",
        "I have no habit {name}, it is {noun}. {ask}"
    ))
}

/// Vybrané položky a věty o tom, co vybrat nešlo.
#[derive(Default)]
struct Picked {
    items: Vec<Item>,
    missing: Vec<String>,
    /// Ve svém druhu něco sedí, jinde se tedy nehledá.
    here: bool,
    /// Pořadí se bralo z toho, co zaznělo.
    from_list: bool,
}

/// Jak ještě může znít název, ze kterého je podstatné jméno: „běhání“ je „běhat“.
///
/// shortcut: jen pravidelné tvary, ostatní potřebují slovník.
fn verb_forms(name: &str) -> Vec<String> {
    let words = normalize(name);
    let mut all = vec![name.to_string()];
    let Some((first, rest)) = words.split_first() else {
        return all;
    };
    let stems: Vec<String> = if first == "cteni" {
        vec!["cist".into()]
    } else if let Some(stem) = first.strip_suffix("ani") {
        vec![format!("{stem}at")]
    } else if let Some(stem) = first.strip_suffix("eni") {
        vec![format!("{stem}it"), format!("{stem}et")]
    } else {
        Vec::new()
    };
    all.extend(stems.into_iter().map(|verb| {
        let mut words = vec![verb];
        words.extend_from_slice(rest);
        words.join(" ")
    }));
    all
}

/// „Druhý“ nebo „poslední“ jako místo v seznamu o `count` položkách, i za jeho koncem.
fn position_said(which: &str, count: usize) -> Option<usize> {
    match &normalize(which)[..] {
        [word] => reminders::position(word, count),
        _ => None,
    }
}

fn not_that_many(count: usize) -> String {
    say!(
        "Tolik jich není, mám {count}.",
        "There are not that many, I have {count}."
    )
}

/// „vajíčka, nebo těsto“
fn either(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => {
            let first = first.join(", ");
            say!("{first}, nebo {last}", "{first}, or {last}")
        }
        _ => names.join(", "),
    }
}

/// Slova věty bez druhu, který jmenuje na začátku.
fn without_kind(name: &str) -> &str {
    match name.split_once(' ') {
        Some((first, rest)) if wording::kind_of(&normalize(first).concat()).is_some() => rest,
        _ => name,
    }
}

impl Tools {
    fn named_like(&self, kind: Kind, name: &str, now: Now) -> (Vec<Item>, Hit) {
        let all = self.findable(kind, now);
        let names: Vec<String> = all.iter().map(|i| i.entry.name.clone()).collect();
        let forms = verb_forms(name).into_iter();
        let hit = forms
            .map(|form| pick(&form, &names))
            .find(|hit| !matches!(hit, Hit::None));
        (all, hit.unwrap_or(Hit::None))
    }

    /// Vybere položky druhu podle slov z věty.
    fn picked(&self, kind: Kind, said: &Selection, now: Now) -> Picked {
        let listed = (!said.order.is_empty())
            .then(|| self.listed(Some(kind)))
            .flatten();
        let all = match kind {
            _ if listed.is_some() => self.by_ids(kind, now),
            // „Zítřejší schůzku“: z řady ten výskyt, který je v ten den.
            Kind::Event if said.timed().0 => self.nearest_events(now, |at| said.is_on_day(at)),
            // Pořadí a „všechny“ platí pro rozdělané projekty, jméno i pro dokončené.
            _ if !said.names.is_empty() => self.findable(kind, now),
            _ => self.items(kind, now),
        };
        // Co mezitím zmizelo, drží v seznamu své místo.
        let base: Vec<Option<Item>> = match &listed {
            Some(listed) => listed
                .ids
                .iter()
                .map(|id| all.iter().find(|i| i.id == *id).cloned())
                .collect(),
            None => all.iter().cloned().map(Some).collect(),
        };
        let gone = Entry {
            name: String::new(),
            at: None,
            repeats: None,
            clock: false,
        };
        let entry = |i: &Option<Item>| i.as_ref().map_or(gone.clone(), |i| i.entry.clone());
        let entries: Vec<Entry> = base.iter().map(entry).collect();
        let mut found = said.of(&entries, now);
        // Jak často se událost opakuje, nevíme, tak „páteční“ nedá řadě přednost před jednorázovou.
        // Když v nejbližší takový den nic není, platí dál pravidlo o týdenních.
        if kind == Kind::Event && said.timed().0 && !said.repeating {
            let once: Vec<Entry> = entries
                .iter()
                .map(|e| Entry {
                    repeats: None,
                    ..e.clone()
                })
                .collect();
            let same_day = said.of(&once, now);
            if !same_day.picked.is_empty() {
                found = same_day;
            }
        }
        let mut picked = Picked {
            from_list: listed.is_some(),
            ..Picked::default()
        };
        let mut seen_gone = false;
        for i in found.picked {
            match &base[i] {
                Some(item) => picked.items.push(item.clone()),
                None => seen_gone = true,
            }
        }
        let words = words(kind);
        if seen_gone {
            let that = if words.female {
                Text("Ta", "That one")
            } else {
                Text("Ten", "That one")
            }
            .now();
            picked.missing.push(say!(
                "{that} už mezi nimi není.",
                "{that} is not among them any more."
            ));
        }
        if !said.order.is_empty() && said.names.is_empty() {
            if !found.missing.is_empty() {
                let count = base.len();
                picked.missing.push(not_that_many(count));
            }
        } else {
            for name in found.missing {
                let name = agenda::capital(&name);
                let among = words.among.now();
                picked.missing.push(say!(
                    "{name} jsem mezi {among} nenašla.",
                    "I did not find {name} among the {among}."
                ));
            }
        }
        for name in found.unclear {
            picked.here = true;
            picked.missing.push(say!(
                "Na „{name}“ jich sedí víc, řekněte přesněji.",
                "Several match “{name}”, please be more specific."
            ));
        }
        picked
    }

    /// Akce pro to, co umí jen [`Tools::settle`]: pořadí, přívlastek, víc jmen.
    pub(super) fn chosen(&self, action: &Action, now: Now) -> Option<Action> {
        match action {
            Action::RemoveItems { kind, which } => Some(self.removal(*kind, which, now)),
            Action::TaskDone(text) => self.ticking(Kind::Task, text, now),
            Action::Habit(crate::habits::Ask::Mark(name)) => self.ticking(Kind::Habit, name, now),
            _ => None,
        }
    }

    fn removal(&self, kind: Kind, which: &str, now: Now) -> Action {
        let said: Vec<String> = which.split_whitespace().map(String::from).collect();
        let said = Selection::read(&said, now);
        let (by_day, by_part) = said.timed();
        let plain = said.order.is_empty() && !said.repeating && !by_day && !by_part;
        let picked = match kind {
            // Rutina se pozná i podle času, tak jako dřív.
            Kind::Routine if plain && !said.all => self.routines_named(&said.names, now),
            _ => self.picked(kind, &said, now),
        };
        let Picked {
            mut items,
            mut missing,
            from_list,
            mut here,
        } = picked;
        items.retain(|item| {
            if item.foreign {
                here = true;
                let name = &item.entry.name;
                missing.push(say!(
                    "„{name}“ je v kalendáři Protonu, změníte ji prosím tam.",
                    "“{name}” is in the Proton calendar, please change it there."
                ));
            }
            !item.foreign
        });
        if items.is_empty()
            && plain
            && !here
            && let [name] = &said.names[..]
            && let Some(other) = self.elsewhere_named(kind, name, now)
        {
            return other;
        }
        if plain
            && !said.all
            && missing.is_empty()
            && let [item] = &items[..]
        {
            let name = item.entry.name.clone();
            match kind {
                Kind::Reminder | Kind::Alarm => return Action::CancelReminder(item.id.clone()),
                Kind::Task => {
                    return Action::EditTask {
                        task: name,
                        change: "smazat".into(),
                    };
                }
                Kind::Habit => return Action::Habit(crate::habits::Ask::Remove(name)),
                Kind::Routine => return Action::CancelRoutine(item.id.clone()),
                Kind::Project => return Action::Project(crate::projects::Ask::Remove(name)),
                Kind::Event => return Action::Calendar(agenda::Ask::Remove(name, None)),
                _ => {}
            }
        }
        if items.is_empty() && missing.is_empty() {
            let such = if words(kind).female {
                Text("Takovou", "")
            } else {
                Text("Takový", "")
            }
            .0;
            let what = kind.accusative();
            // jiné údaje: český tvar
            missing.push(say!("{such} {what} nemám.", "I have no such {what}."));
        }
        let ask = self.batch_question(kind, which, &said, &items, from_list);
        Action::Batch(Batch {
            deed: Deed::Remove,
            items,
            missing,
            ask,
            agreed: false,
        })
    }

    fn routines_named(&self, names: &[String], now: Now) -> Picked {
        let all = self.items(Kind::Routine, now);
        let mut picked = Picked::default();
        if names.is_empty() {
            match &all[..] {
                [_] => picked.items = all,
                [] => picked
                    .missing
                    .push(say!("Žádnou rutinu nemám.", "I have no routine.")),
                _ => picked.missing.push(say!(
                    "Rutin je víc, řekněte kterou.",
                    "There are several routines, tell me which one."
                )),
            }
            return picked;
        }
        // „Počasí a zprávy“ je nejdřív jedna rutina, až pak dvě.
        if names.len() > 1
            && let [one] = &self.routines.hits(&names.join(" a "), now)[..]
        {
            let id = one.id();
            picked.items = all.into_iter().filter(|i| i.id == id).collect();
            return picked;
        }
        for name in names {
            let hits = self.routines.hits(name, now);
            match &hits[..] {
                [one] => {
                    let id = one.id();
                    let fresh = !picked.items.iter().any(|i| i.id == id);
                    let item = all.iter().find(|i| i.id == id && fresh);
                    picked.items.extend(item.cloned());
                }
                [] => picked.missing.push(say!(
                    "{} jsem mezi rutinami nenašla.",
                    "I did not find {} among the routines.",
                    agenda::capital(name)
                )),
                _ => {
                    picked.here = true;
                    let more = say!(
                        "Na „{name}“ jich sedí víc, řekněte přesněji.",
                        "Several match “{name}”, please be more specific."
                    );
                    picked.missing.push(more);
                }
            }
        }
        picked
    }

    fn batch_question(
        &self,
        kind: Kind,
        which: &str,
        said: &Selection,
        items: &[Item],
        from_list: bool,
    ) -> Option<String> {
        let first = items.first()?;
        let schuzky =
            kind == Kind::Event && normalize(which).iter().any(|w| w.starts_with("schuz"));
        let many = if schuzky {
            Text("schůzky", "meetings").now()
        } else {
            kind.plural()
        };
        let regular = if said.repeating {
            Text("pravidelné ", "repeating ").now()
        } else {
            ""
        };
        let count = items.len();
        let all = say!(
            "Smažu {regular}{many}, celkem {count}. Můžu?",
            "I will delete {regular}{many}, {count} in total. May I?"
        );
        if let Some(order) = said.order.first()
            && !from_list
        {
            return Some(match items.len() {
                1 => ordinal_question(Deed::Remove, *order, first),
                _ => all,
            });
        }
        if said.order.is_empty() && said.names.is_empty() && items.len() > 1 {
            return Some(all);
        }
        // S návykem zmizí i historie splněných dnů.
        (kind == Kind::Habit).then(|| {
            say!(
                "Smažu návyky {} i s historií. Můžu?",
                "I will delete the habits {} including their history. May I?",
                joined(items)
            )
        })
    }

    /// Odškrtnutí, na které nestačí jeden úkol nebo návyk. `None` nechá akci, jak je.
    fn ticking(&self, own: Kind, text: &str, now: Now) -> Option<Action> {
        let one = |kind: Kind, name: String| match kind {
            Kind::Task => Action::TaskDone(name),
            _ => Action::Habit(crate::habits::Ask::Mark(name)),
        };
        let done = |items, missing, ask| {
            Action::Batch(Batch {
                deed: Deed::Done,
                items,
                missing,
                ask,
                agreed: false,
            })
        };
        let words: Vec<String> = text.split_whitespace().map(String::from).collect();
        let said = Selection::read(&words, now);
        // Slovo z názvu druh neurčuje: návyk „domácí úkoly“.
        let named: Vec<String> = said.names.iter().flat_map(|n| normalize(n)).collect();
        let explicit = words
            .iter()
            .map(|w| normalize(w).concat())
            .filter(|w| !named.contains(w))
            .filter_map(|w| wording::kind_of(&w))
            .map(|(kind, _)| kind)
            .find(|kind| matches!(kind, Kind::Task | Kind::Habit));
        // Celý název má přednost, ať je v něm „a“ nebo pořadí.
        let whole = without_kind(text);
        let target = explicit.unwrap_or(own);
        // Slovo „úkol“ do jména nepatří, i když se jméno teprve dohledá.
        let without = || (text != whole).then(|| one(target, whole.to_string()));
        let (all, hit) = self.named_like(target, whole, now);
        let exact = matches!(hit, Hit::One(i) if normalize(&all[i].entry.name) == normalize(whole));
        if exact && explicit.is_none() && own == Kind::Habit {
            return None;
        }
        let kinds = match (explicit, own) {
            (Some(kind), _) => vec![kind],
            (None, Kind::Habit) => vec![Kind::Habit, Kind::Task],
            _ => vec![Kind::Task, Kind::Habit],
        };
        if !exact && !said.order.is_empty() {
            // Po „návyk“ se pořadí nebere z úkolů, i když zazněly naposledy.
            let listed = self.listed(None).map(|l| l.kind);
            let listed =
                listed.filter(|k| own == Kind::Task && matches!(k, Kind::Task | Kind::Habit));
            let kind = explicit.or(listed).unwrap_or(own);
            let Picked {
                items,
                missing,
                from_list,
                ..
            } = self.picked(kind, &said, now);
            // Co uživatel neslyšel, se bez otázky neodškrtne.
            let ask = match (&items[..], said.order.first()) {
                _ if from_list => None,
                ([item], Some(order)) => Some(ordinal_question(Deed::Done, *order, item)),
                ([], _) => None,
                _ => Some(say!(
                    "Mám odškrtnout {}?",
                    "Should I tick off {}?",
                    joined(&items)
                )),
            };
            return Some(done(items, missing, ask));
        }
        // Kdo řekl „návyk“, o úkolu nemluvil.
        let habit_said = own == Kind::Habit && explicit.is_none();
        if !exact && said.names.len() > 1 {
            // Zásahy všech druhů a jestli sedí celým názvem, ten má přednost před částí.
            let find = |name: &str| {
                let one = |kind: &Kind| match self.named_like(*kind, name, now) {
                    (all, Hit::One(i)) => Some(all[i].clone()),
                    _ => None,
                };
                let mut hits: Vec<Item> = kinds.iter().filter_map(one).collect();
                if habit_said && hits.iter().any(|i| i.kind == Kind::Habit) {
                    hits.retain(|i| i.kind == Kind::Habit);
                }
                let is_exact = |i: &Item| normalize(&i.entry.name) == normalize(name);
                let exact = hits.iter().any(is_exact);
                if exact {
                    hits.retain(is_exact);
                }
                (hits, exact)
            };
            let (mut items, mut missing) = (Vec::<Item>::new(), Vec::new());
            let mut unclear = false;
            let mut names = &said.names[..];
            while !names.is_empty() {
                // „Mléko a chleba“ je nejdřív jeden název, až pak dva, viz `Selection::of`.
                let joined = (2..=names.len()).rev().find_map(|n| {
                    let (hits, exact) = find(&names[..n].join(" a "));
                    let each = || names[..n].iter().all(|one| find(one).1);
                    (!hits.is_empty() && (exact || !each())).then_some((n, hits))
                });
                let (taken, mut found) = joined.unwrap_or_else(|| (1, find(&names[0]).0));
                let name = agenda::capital(&names[..taken].join(" a "));
                match found.pop() {
                    None => {
                        let among = self::words(kinds[0]).among.now();
                        missing.push(say!(
                            "{name} jsem mezi {among} nenašla.",
                            "I did not find {name} among the {among}."
                        ));
                    }
                    Some(_) if !found.is_empty() => {
                        unclear = true;
                        missing.push(say!(
                            "{name} je úkol i návyk.",
                            "{name} is both a task and a habit."
                        ));
                    }
                    // Stejná věc podruhé se neodškrtne, opakovaný úkol by přeskočil termín.
                    Some(item) if items.iter().any(|i| i.kind == item.kind && i.id == item.id) => {}
                    Some(item) => items.push(item),
                }
                names = &names[taken..];
            }
            if items.is_empty() && !unclear {
                return explicit.and_then(|_| without());
            }
            let ask = habit_said.then(|| habit_is_task(&items)).flatten();
            return Some(done(items, missing, ask));
        }
        let name = match &said.names[..] {
            _ if exact => whole,
            [name] => name,
            _ => return explicit.and_then(|_| without()),
        };
        let mut hits = Vec::new();
        for kind in kinds {
            let (all, hit) = self.named_like(kind, name, now);
            match hit {
                Hit::One(i) => hits.push(all[i].clone()),
                // Na kterou z nich, se zeptá jejich druh.
                Hit::Many(_) if kind == target => return explicit.and_then(|_| without()),
                _ => {}
            }
        }
        // Po „návyk“ se na stejně znějící úkol neptá, když nějaký návyk sedí.
        if habit_said && hits.iter().any(|i| i.kind == Kind::Habit) {
            hits.retain(|i| i.kind == Kind::Habit);
        }
        match &hits[..] {
            [item] if habit_said && item.kind == Kind::Task => {
                let items = vec![item.clone()];
                let ask = habit_is_task(&items);
                Some(done(items, Vec::new(), ask))
            }
            [item] => {
                let action = one(item.kind, item.entry.name.clone());
                // Co by akce našla sama, nechá se s jejími slovy.
                let same = item.kind == own && text == name && verb_forms(name).len() == 1;
                (!same).then_some(action)
            }
            [_, _] => {
                let which = say!(
                    "Je to úkol i návyk. Který myslíte?",
                    "It is both a task and a habit. Which one do you mean?"
                );
                Some(done(Vec::new(), vec![which], None))
            }
            _ => without(),
        }
    }

    /// Mazaná věc ve svém druhu není: je jiného druhu?
    pub(super) fn elsewhere(&self, action: &Action, now: Now) -> Option<Action> {
        let has = |kind, name: &str| !matches!(self.named_like(kind, name, now).1, Hit::None);
        let (kind, name) = match action {
            Action::CancelReminder(query)
                if !reminders::is_id(query)
                    && !reminders::is_timed(query, now)
                    && !query.starts_with("budik")
                    && self.reminders.matching(query, now).is_empty() =>
            {
                (Kind::Reminder, query)
            }
            Action::EditTask { task, change } if change == "smazat" && !has(Kind::Task, task) => {
                (Kind::Task, task)
            }
            Action::Habit(crate::habits::Ask::Remove(name)) if !has(Kind::Habit, name) => {
                (Kind::Habit, name)
            }
            Action::Project(crate::projects::Ask::Remove(name)) if !has(Kind::Project, name) => {
                (Kind::Project, name)
            }
            Action::Calendar(agenda::Ask::Remove(name, None))
                if self.agenda.find(without_kind(name), now).is_empty() =>
            {
                (Kind::Event, name)
            }
            _ => return None,
        };
        self.elsewhere_named(kind, without_kind(name), now)
    }

    fn elsewhere_named(&self, own: Kind, name: &str, now: Now) -> Option<Action> {
        let others = ELSEWHERE
            .into_iter()
            .filter(|kind| *kind != own && !(own == Kind::Alarm && *kind == Kind::Reminder));
        let item = others
            .filter_map(|kind| {
                let (all, hit) = self.named_like(kind, name, now);
                match hit {
                    Hit::One(i) if !all[i].foreign => Some(all[i].clone()),
                    _ => None,
                }
            })
            .next()?;
        let (name, noun, it) = (&item.entry.name, noun(&item), words(item.kind).it());
        let what = own.accusative();
        let cs_what = agenda::capital(what);
        // jiné údaje: český tvar
        let ask = say!(
            "{cs_what} {name} nemám, je to {noun}. Mám {it} smazat?",
            "I have no {what} {name}, it is {noun}. Should I delete {it}?"
        );
        Some(Action::Batch(Batch {
            deed: Deed::Remove,
            items: vec![item],
            missing: Vec::new(),
            ask: Some(ask),
            agreed: false,
        }))
    }

    /// Pořadí časovačů, na které sedí název.
    pub(crate) fn timers_called(&self, name: &str, now: Now) -> Vec<usize> {
        match self.named_like(Kind::Timer, name, now).1 {
            Hit::None => Vec::new(),
            Hit::One(at) => vec![at],
            Hit::Many(all) => all,
        }
    }

    /// Zruší jeden časovač: podle id, pořadí nebo názvu, bez určení ten jediný.
    pub(super) fn cancel_timer(&self, which: &str, now: Now) -> Result<String> {
        let all = self.items(Kind::Timer, now);
        if all.is_empty() {
            return Ok(say!("Žádný časovač neběží.", "No timer is running."));
        }
        let names: Vec<&str> = all.iter().map(|i| i.entry.name.as_str()).collect();
        let exact = all.iter().position(|i| i.id == which);
        let place = position_said(which, all.len());
        let hits = match exact.or(place.filter(|at| *at < all.len())) {
            Some(at) => vec![at],
            None if which.is_empty() => (0..all.len()).collect(),
            None => self.timers_called(which, now),
        };
        let at = match hits[..] {
            [at] => at,
            [] if place.is_some() => return Ok(not_that_many(all.len())),
            [] => {
                let running = names.join(", ");
                return Ok(say!(
                    "Časovač na {which} neběží. Běží {running}.",
                    "No {which} timer is running. Running: {running}."
                ));
            }
            _ => {
                // Stejně pojmenované rozliší zbývající čas.
                let among: Vec<&str> = hits
                    .iter()
                    .map(|at| {
                        let twins = hits.iter().filter(|o| names[**o] == names[*at]).count();
                        match twins {
                            1 => names[*at],
                            _ => all[*at].said.as_str(),
                        }
                    })
                    .collect();
                let among = either(&among);
                return Ok(say!(
                    "Který časovač mám zrušit, {among}?",
                    "Which timer should I cancel, {among}?"
                ));
            }
        };
        self.timers.cancel_one(&all[at].id)?;
        let name = names[at];
        Ok(say!(
            "Časovač {name} je zrušený.",
            "The {name} timer is cancelled."
        ))
    }

    /// Totéž pro hlídání.
    pub(super) fn cancel_watch(&self, which: &str) -> Result<String> {
        let watches = self.watches.named();
        let all: Vec<&str> = watches.iter().map(|(_, said)| said.as_str()).collect();
        if all.is_empty() {
            return Ok(say!("Nic nehlídám.", "I am not watching anything."));
        }
        let wanted = normalize(which);
        let place = position_said(which, all.len());
        let hits: Vec<usize> = match place.filter(|at| *at < all.len()) {
            Some(at) => vec![at],
            None => (0..all.len())
                .filter(|at| {
                    let (key, said) = &watches[*at];
                    [key, said].iter().any(|name| {
                        let name = normalize(name);
                        wanted
                            .iter()
                            .all(|w| name.iter().any(|n| crate::matcher::same_word(w, n)))
                    })
                })
                .collect(),
        };
        match hits[..] {
            // Stejná hlídání od sebe nerozeznat, tak skončí jedno z nich.
            [at, ref more @ ..] if more.iter().all(|m| all[*m] == all[at]) => {
                self.watches.cancel_one(&watches[at].0)?;
                let name = all[at];
                Ok(say!(
                    "Dobře, {name} už nehlídám.",
                    "Okay, I am no longer watching {name}."
                ))
            }
            [] if place.is_some() => Ok(not_that_many(all.len())),
            [] => Ok(say!(
                "{} nehlídám. Hlídám {}.",
                "I am not watching {}. I am watching {}.",
                agenda::capital(which),
                all.join(", ")
            )),
            _ => {
                let either = either(&all);
                Ok(say!(
                    "Které hlídání mám zrušit, {either}?",
                    "Which watch should I cancel, {either}?"
                ))
            }
        }
    }

    /// Provede dávku. Položky hledá znovu, mezi otázkou a souhlasem mohly zmizet.
    pub(super) fn batch(&self, batch: &Batch, now: Now) -> Result<String> {
        let mut done = Vec::new();
        let mut told = batch.missing.clone();
        for item in &batch.items {
            let name = item.entry.name.clone();
            let mut all = self.by_ids(item.kind, now).into_iter();
            let Some(there) = all.find(|i| i.id == item.id) else {
                let among = words(item.kind).among.now();
                told.push(say!(
                    "{} už mezi {among} není.",
                    "{} is not among the {among} any more.",
                    agenda::capital(&name)
                ));
                continue;
            };
            let result = match batch.deed {
                Deed::Remove => self.remove_item(&there, now),
                Deed::Done => self.finish_item(&there, now),
            };
            match result {
                Ok(()) => {
                    // Z řady mizí jen ten výskyt, ať to nezní, že je pryč celá.
                    if there.kind == Kind::Event && there.entry.repeats.is_some() {
                        let series = agenda::capital(&name);
                        told.push(say!(
                            "{series} se opakuje, zrušila jsem jen ten den.",
                            "{series} repeats, I cancelled only that day."
                        ));
                    }
                    done.push(name);
                }
                Err(e) => told.push(say!(
                    "{} nejde: {e:#}.",
                    "{} failed: {e:#}.",
                    agenda::capital(&name)
                )),
            }
        }
        if !done.is_empty() {
            let lead = match batch.deed {
                Deed::Remove => Text("Smazáno", "Deleted"),
                Deed::Done => Text("Hotovo", "Done"),
            }
            .now();
            let names = done.join(", ");
            told.insert(0, format!("{lead}: {}.", names.trim_end_matches('.')));
        }
        Ok(told.join(" "))
    }

    fn remove_item(&self, item: &Item, now: Now) -> Result<()> {
        match item.kind {
            Kind::Reminder | Kind::Alarm => {
                self.reminders.cancel(&item.id, now)?;
            }
            Kind::Task => {
                self.tasks.edit_id(item.id.parse()?, "smazat", now)?;
            }
            Kind::Habit => {
                let ask = crate::habits::Ask::Remove(item.entry.name.clone());
                self.habits.ask(&ask, now)?;
            }
            Kind::Routine => self.routines.remove(&item.id)?,
            Kind::Project => {
                let all = self.projects.all().into_iter();
                for project in all.filter(|p| p.nazev == item.id) {
                    self.projects.remove(project.od)?;
                }
            }
            Kind::Note => self.notes.remove(&item.id)?,
            Kind::Event => {
                let (uid, start) = item
                    .id
                    .rsplit_once(' ')
                    .with_context(|| say!("událost bez času", "an event without a time"))?;
                // Z řady zmizí jen ten jeden výskyt.
                let whole = item.entry.repeats.is_none();
                self.agenda.cancel(uid, start.parse()?, whole)?;
            }
            Kind::Timer | Kind::Watch => bail!(say!(
                "tohle jednotlivě mazat neumím",
                "I cannot delete this one by one"
            )),
        }
        Ok(())
    }

    fn finish_item(&self, item: &Item, now: Now) -> Result<()> {
        match item.kind {
            Kind::Task => {
                self.tasks.finish(item.id.parse()?, now)?;
            }
            Kind::Habit => {
                let ask = crate::habits::Ask::Mark(item.entry.name.clone());
                self.habits.ask(&ask, now)?;
            }
            _ => bail!(say!("tohle odškrtnout nejde", "this cannot be ticked off")),
        }
        Ok(())
    }

    /// Jedna věc, kterou akce smaže, pokud je jasná.
    pub(super) fn about_to_remove(&self, action: &Action, now: Now) -> Option<Item> {
        let by_name = |kind, name: &str| match self.named_like(kind, name, now) {
            (mut all, Hit::One(i)) => Some(all.swap_remove(i)),
            _ => None,
        };
        let by_id = |kind, id: &str| self.items(kind, now).into_iter().find(|i| i.id == id);
        match action {
            Action::CancelReminder(query) => match &self.reminders.matching(query, now)[..] {
                [one] => by_id(Kind::Reminder, &one.id()),
                _ => None,
            },
            Action::EditTask { task, change } if change == "smazat" => by_name(Kind::Task, task),
            Action::Habit(crate::habits::Ask::Remove(name)) => by_name(Kind::Habit, name),
            Action::Project(crate::projects::Ask::Remove(name)) => by_name(Kind::Project, name),
            Action::Calendar(agenda::Ask::Remove(name, None)) => by_name(Kind::Event, name),
            Action::CancelRoutine(id) => by_id(Kind::Routine, id),
            _ => None,
        }
    }

    /// Smazaná věc měla jmenovce jiného druhu: nabídne smazat i jeho.
    pub(super) fn offer_same(&self, gone: &Item, now: Now) {
        if self.items(gone.kind, now).iter().any(|i| i.id == gone.id) {
            return;
        }
        let name = normalize(&gone.entry.name);
        let same = ELSEWHERE
            .into_iter()
            .filter(|kind| *kind != gone.kind)
            .find_map(|kind| {
                let mut all = self.items(kind, now).into_iter();
                all.find(|i| !i.foreign && normalize(&i.entry.name) == name)
            });
        let Some(same) = same else { return };
        let other = words(same.kind);
        let (one, it) = (other.one.now(), other.it());
        let question = say!(
            "Stejně se jmenuje i {one}. Mám {it} smazat taky?",
            "The {one} has the same name. Should I delete {it} too?"
        );
        let yes = Action::Batch(Batch {
            deed: Deed::Remove,
            items: vec![same],
            missing: Vec::new(),
            ask: None,
            agreed: true,
        });
        *self.offer.lock().unwrap() = Some(Offer {
            question,
            yes: vec![yes],
            unfinished: None,
        });
    }
}
