//! Co Luna eviduje, jako jeden seznam pro každý druh. Vypisuje se z něj podle dne a opakování
//! a pamatuje si, co zaznělo naposledy.

use super::*;
use crate::{
    agenda,
    matcher::normalize,
    reminders,
    tasks::{Filter, Task, Unit, today},
    when::{self, Repeat},
    wording::{self, Entry, Kind, Verb},
};

/// Jedna věc, kterou Luna eviduje.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    /// Podle čeho se pozná, že je to pořád ona. Skládá se z uložených polí.
    pub id: String,
    pub entry: Entry,
    /// Jak ji Luna řekne.
    pub said: String,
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
    let said = match day - today(now) {
        0 => "dnes".into(),
        1 => "zítra".into(),
        2 => "pozítří".into(),
        3..=6 => at.weekday_4().to_string(),
        _ => format!("{} {}", at.weekday_4(), at.day_and_month()),
    };
    format!("Na {said} {what} nemáte.")
}

fn named(kind: Kind, name: String) -> Item {
    Item {
        kind,
        id: name.clone(),
        said: name.clone(),
        entry: Entry {
            name,
            at: None,
            repeats: None,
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
    item.said = format!("{when} {}", event.title());
    item.entry.at = Some(event.start);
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
                    id: format!("{} {} {:?}", r.kdy, r.veta, r.opakovat),
                    said: r.said(now),
                    entry: Entry {
                        at: Some(r.at()),
                        repeats: Some(r.opakovat),
                        name: r.veta,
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
                    crate::problem!("poznámky nejdou přečíst: {e:#}");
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
            Kind::Event => {
                let mut seen = Vec::new();
                let mut all = self.coming(today(now), today(now) + 365, now);
                // Z opakované události stačí nejbližší výskyt.
                all.retain(|e| {
                    let fresh = !seen.contains(&e.uid);
                    seen.push(e.uid.clone());
                    fresh
                });
                all.iter().map(|e| event(e, now)).collect()
            }
            Kind::Timer => {
                let all = self.timers.all().into_iter();
                all.map(|t| Item {
                    kind,
                    id: format!("{} {} {}", t.ends, t.seconds, t.label),
                    said: t.said(now),
                    entry: Entry {
                        name: t.name(),
                        at: Some(t.ends),
                        repeats: None,
                    },
                })
                .collect()
            }
            Kind::Watch => {
                let all = self.watches.names().into_iter();
                all.map(|name| named(kind, name)).collect()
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
            let forms = ["opakovaný úkol", "opakované úkoly", "opakovaných úkolů"];
            let [one, few, many] = forms;
            parts.push(crate::week::count(tasks, one, few, many));
        }
        if routines > 0 {
            parts.push(Kind::Routine.count(routines));
        }
        (!parts.is_empty()).then(|| format!("Kromě toho máte {}.", parts.join(" a ")))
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
        all.retain(|item| {
            let repeat = item.entry.repeats.unwrap_or_default();
            let at = item.entry.at.unwrap_or_default();
            let fits = |day| reminders::falls_on(at, repeat, day);
            (!asked.repeating || repeat != Repeat::Jednou) && asked.day.is_none_or(fits)
        });
        let shown = &all[..all.len().min(reminders::SPOKEN)];
        self.mention(shown.iter().map(|i| i.id.clone()).collect());
        self.note_listed(asked.kind, shown);
        let (many, no, regular, one) = match is_alarm {
            true => ("budíky", "žádný", "pravidelný ", "budík"),
            false => ("připomínky", "žádnou", "pravidelnou ", "připomínku"),
        };
        let mut said = match (asked.day, asked.repeating) {
            _ if !all.is_empty() => {
                let said = all.iter().map(|i| i.said.clone()).collect();
                reminders::enumerate(&agenda::capital(many), said)
            }
            (Some(day), repeating) => {
                let regular = if repeating { regular } else { "" };
                nothing_on(day, &format!("{no} {regular}{one}"), now)
            }
            (None, true) => format!("Pravidelné {many} nemáte."),
            (None, false) => format!("Žádné {many} nemáte."),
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
