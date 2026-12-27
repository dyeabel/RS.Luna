//! Připomínky na datum a hodinu. Jsou v databázi, takže přežijí restart počítače.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    matcher::{normalize, word_similarity},
    undo::Change,
    when::{self, Found, Repeat, When},
};

const TABLE: &str = "pripominky";
const MAX: usize = 100;
const MAX_LENGTH: usize = 300;
/// Později už se připomínka ohlásí jako zmeškaná.
const LATE: i64 = 3 * 60;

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
}

impl Reminder {
    fn at(&self) -> i64 {
        Now::parse(&self.kdy).map_or(0, Now::stamp)
    }

    /// Přišel na ni čas podle hodin?
    fn is_due(&self, now: Now) -> bool {
        !self.doma && self.at() <= now.stamp()
    }

    fn when(&self, now: Now) -> String {
        if self.doma {
            homecoming(self.at(), self.opakovat, now)
        } else {
            when::describe(self.at(), self.opakovat, now)
        }
    }
}

/// „až přijdete domů“, „zítra, až přijdete domů“
fn homecoming(from: i64, repeat: Repeat, now: Now) -> String {
    let day = |at: i64| at.div_euclid(crate::clock::DAY);
    if repeat == Repeat::Jednou && day(from) <= day(now.stamp()) {
        return "až přijdete domů".into();
    }
    let day = when::describe(from, repeat, now);
    let day = day.rsplit_once(" v").map_or(day.as_str(), |(day, _)| day);
    format!("{day}, až přijdete domů")
}

impl Reminder {
    fn what(&self) -> &str {
        match self.text.trim_end_matches(['.', '!']) {
            "" => "čas vypršel",
            text => text,
        }
    }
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
            Now::parse(&r.kdy).with_context(|| format!("připomínka „{}“", r.text))?;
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
        let at = if home {
            at.div_euclid(crate::clock::DAY) * crate::clock::DAY
        } else {
            at
        };
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(home || at > now.stamp(), "ten čas už minul");
        ensure!(
            text.chars().count() <= MAX_LENGTH,
            "příliš dlouhé, nejvýš {MAX_LENGTH} znaků"
        );
        let mut list = self.list.lock().unwrap();
        ensure!(list.len() < MAX, "připomínek je už příliš mnoho");
        let mut next = list.clone();
        next.push(Reminder {
            kdy: Now::from_stamp(at).written(),
            text: text.clone(),
            opakovat: repeat,
            doma: home,
        });
        next.sort_by_key(Reminder::at);
        self.db.save(TABLE, &next)?;
        *list = next;
        let when = if home {
            homecoming(at, repeat, now)
        } else {
            when::describe(at, repeat, now)
        };
        let mut said = if text.is_empty() {
            format!("Připomenu se {when}.")
        } else {
            format!("Připomenu {when}: {text}.")
        };
        if home && !self.has_phone.load(Ordering::Relaxed) {
            said += " Poznám to ale jen podle telefonu a žádný spárovaný není.";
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
            if !r.doma || r.at() > now.stamp() {
                next.push(r);
                continue;
            }
            said.push(format!("Připomínka: {}.", r.what()));
            if r.opakovat != Repeat::Jednou {
                let mut at = r.at();
                while at <= now.stamp() {
                    at = when::next(at, r.opakovat);
                }
                next.push(Reminder {
                    kdy: Now::from_stamp(at).written(),
                    ..r.clone()
                });
            }
            next.push(Reminder {
                kdy: now.written(),
                opakovat: Repeat::Jednou,
                doma: false,
                ..r
            });
        }
        if !said.is_empty() {
            next.sort_by_key(Reminder::at);
            self.db.save(TABLE, &next)?;
            *list = next;
        }
        Ok(said)
    }

    /// Co se má právě teď ohlásit, včetně toho, co propadlo při vypnutém počítači.
    pub fn due(&self, now: Now) -> Vec<String> {
        let mut list = self.list.lock().unwrap();
        if !list.iter().any(|r| r.is_due(now)) {
            return Vec::new();
        }
        let (mut said, mut next) = (Vec::new(), Vec::new());
        for r in list.drain(..) {
            let at = r.at();
            if !r.is_due(now) {
                next.push(r);
                continue;
            }
            said.push(if now.stamp() - at > LATE {
                let when = when::describe(at, Repeat::Jednou, now);
                format!("Zmeškaná připomínka, {when}: {}.", r.what())
            } else {
                format!("Připomínka: {}.", r.what())
            });
            *self.last.lock().unwrap() = Some(r.text.clone());
            if r.opakovat != Repeat::Jednou {
                let mut at = at;
                while at <= now.stamp() {
                    at = when::next(at, r.opakovat);
                }
                next.push(Reminder {
                    kdy: Now::from_stamp(at).written(),
                    ..r
                });
            }
        }
        next.sort_by_key(Reminder::at);
        *list = next;
        if let Err(e) = self.db.save(TABLE, &list) {
            crate::problem!("připomínky nejdou uložit: {e:#}");
        }
        said
    }

    /// Kdy se co ohlásí. Opakované připomínky rozepíše na `days` dní dopředu.
    pub fn upcoming(&self, now: Now, days: i64) -> Vec<(i64, String)> {
        let end = now.stamp() + days * crate::clock::DAY;
        let mut all = Vec::new();
        for r in self.list.lock().unwrap().iter().filter(|r| !r.doma) {
            let mut at = r.at();
            loop {
                // Co se má říct právě teď, to už telefon ví nebo se to řekne samo.
                if at > now.stamp() {
                    all.push((at, format!("Připomínka: {}.", r.what())));
                }
                at = when::next(at, r.opakovat);
                if r.opakovat == Repeat::Jednou || at > end {
                    break;
                }
            }
        }
        all
    }

    /// Co zazní od dne `from` do dne `to`, seřazené podle času.
    pub fn on(&self, from: i64, to: i64) -> Vec<(i64, String)> {
        let day = crate::clock::DAY;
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
        }
        all.sort_by_key(|(at, _)| *at);
        all
    }

    pub fn last(&self) -> Option<String> {
        self.last.lock().unwrap().clone()
    }

    /// Co připadá na dnešek, s hodinou.
    pub fn today(&self, now: Now) -> Vec<String> {
        let day = now.stamp().div_euclid(crate::clock::DAY);
        let list = self.list.lock().unwrap();
        list.iter()
            .filter(|r| !r.doma && r.at().div_euclid(crate::clock::DAY) == day)
            .map(|r| format!("v {} {}", Now::from_stamp(r.at()).time(), r.text))
            .collect()
    }

    pub fn spoken(&self, now: Now) -> String {
        let list = self.list.lock().unwrap();
        if list.is_empty() {
            return "Žádné připomínky nemáte.".into();
        }
        let items: Vec<_> = list
            .iter()
            .take(5)
            .map(|r| {
                let when = r.when(now);
                if r.text.is_empty() {
                    when
                } else {
                    format!("{when} {}", r.text)
                }
            })
            .collect();
        let more = match list.len().saturating_sub(5) {
            0 => String::new(),
            n => format!(" A ještě další: {n}."),
        };
        format!("Připomínky: {}.{more}", items.join("; "))
    }

    /// Zruší připomínku podle slov z jejího textu. Bez slov jen když je jediná.
    pub fn cancel(&self, query: &str, now: Now) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        ensure!(!list.is_empty(), "Žádné připomínky nemáte.");
        let wanted = normalize(query);
        let mut hits: Vec<usize> = list
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let text = normalize(&r.text);
                // Kratší začátek stačí, ať projde „zubaře“ i „zubař“.
                wanted.iter().all(|w| {
                    text.iter().any(|t| {
                        word_similarity(w, t) > 0.0
                            || (w.len() >= 4 && t.len() >= 4 && w.get(..4) == t.get(..4))
                    })
                })
            })
            .map(|(i, _)| i)
            .collect();
        // Celé znění má přednost před připomínkou, která ho jen obsahuje.
        let is_exact = |i: &usize| normalize(&list[*i].text) == wanted;
        if hits.iter().filter(|i| is_exact(i)).count() == 1 {
            hits.retain(is_exact);
        }
        match hits.as_slice() {
            [] => anyhow::bail!("Připomínku „{query}“ nemám."),
            [one] => {
                let mut next = list.clone();
                let gone = next.remove(*one);
                self.db.save(TABLE, &next)?;
                *list = next;
                let when = gone.when(now);
                Ok(format!("Zrušeno: {when} {}.", gone.text).replace(" .", "."))
            }
            many => {
                let texts: Vec<_> = many
                    .iter()
                    .take(4)
                    .map(|i| list[*i].text.as_str())
                    .collect();
                anyhow::bail!("Je jich víc, řekněte kterou: {}.", texts.join("; "))
            }
        }
    }

    pub fn all(&self) -> Vec<Reminder> {
        self.list.lock().unwrap().clone()
    }

    /// Vrátí dřívější změnu. Opakovaná, na kterou mezitím přišel čas, zazní až příště,
    /// jednorázová se už nevrátí. `false`, když se nevrátilo nic.
    pub fn put_back(&self, change: &Change<Reminder>, now: Now) -> Result<bool> {
        let past = |r: &Reminder| change.is_removed(r) && r.is_due(now);
        let mut list = self.list.lock().unwrap();
        let mut next = change.undone(&list);
        next.retain(|r| r.opakovat != Repeat::Jednou || !past(r));
        for r in next.iter_mut().filter(|r| past(r)) {
            let mut at = r.at();
            while at <= now.stamp() {
                at = when::next(at, r.opakovat);
            }
            r.kdy = Now::from_stamp(at).written();
        }
        next.sort_by_key(Reminder::at);
        let changed = next != *list;
        self.db.save(TABLE, &next)?;
        *list = next;
        Ok(changed)
    }

    pub fn cancel_all(&self) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        self.db.save::<Reminder>(TABLE, &[])?;
        list.clear();
        Ok("Všechny připomínky jsou zrušené.".into())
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

/// Pozná žádost o připomenutí („připomeň mi zítra v osm zavolat mámě“).
///
/// `last` je naposledy ohlášená připomínka pro „odlož to“.
pub fn request(text: &str, last: Option<String>, now: Now) -> Option<Request> {
    let words = normalize(text);
    let starts = |w: &str, parts: &[&str]| parts.iter().any(|p| w.starts_with(p));
    let is_alarm = |w: &str| starts(w, &["budik", "budic", "vzbud", "probud"]);
    let postpone = words.iter().any(|w| starts(w, &["odloz"]));
    let is_trigger = |i: usize| {
        let w = words[i].as_str();
        starts(w, &["pripomen", "pripominku", "upozorn", "odloz"])
            || is_alarm(w)
            || (starts(w, &["vedet"]) && words[..i].iter().any(|w| w == "dej" || w == "dejte"))
    };
    let alarm = words.iter().any(|w| is_alarm(w));
    if !(0..words.len()).any(is_trigger)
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
    let has_trigger = plain[..lead].iter().any(|w| {
        starts(w, &["pripomen", "pripominku", "upozorn", "odloz", "vedet"]) || is_alarm(w)
    });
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
        what = "budíček".into();
    }
    // „Odlož to“ a „připomeň mi to za deset minut“ patří k poslední připomínce.
    let about_last = postpone || plain[..lead].iter().any(|w| w == "to" || w == "ji");
    if what.is_empty() && about_last {
        what = last?;
    }
    let ask = |question| {
        let sentence = if alarm {
            "vzbuď mě".into()
        } else {
            format!("připomeň mi {what}")
        };
        Some(Request::AskWhen { question, sentence })
    };
    if found == Found::Unsupported {
        return ask(
            "Tohle opakování u připomínek neumím, jen každý den, ve všední dny nebo \
             v určené dny v týdnu. Kdy se mám ozvat?",
        );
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
        Found::Past => ask("Ten čas už minul. Na kdy to má být?"),
        // „Připomeň mi, kdo napsal Babičku“ je otázka na znalosti.
        Found::Nothing if crate::guard::is_question(&what) => None,
        Found::Nothing | Found::Unsupported => ask("Na kdy to má být?"),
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
            let at = now.stamp() + days * crate::clock::DAY;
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
        let tomorrow = Now::from_stamp(now.stamp() + crate::clock::DAY);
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
        add(30 * crate::clock::DAY, "", Repeat::Jednou);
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
}
