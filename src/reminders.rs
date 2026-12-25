//! Připomínky na datum a hodinu. Jsou v databázi, takže přežijí restart počítače.

use std::sync::Mutex;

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
    text: String,
    #[serde(default)]
    opakovat: Repeat,
}

impl Reminder {
    fn at(&self) -> i64 {
        Now::parse(&self.kdy).map_or(0, Now::stamp)
    }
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
        })
    }

    pub fn add(&self, at: i64, text: &str, repeat: Repeat, now: Now) -> Result<String> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(at > now.stamp(), "ten čas už minul");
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
        });
        next.sort_by_key(Reminder::at);
        self.db.save(TABLE, &next)?;
        *list = next;
        let when = when::describe(at, repeat, now);
        Ok(if text.is_empty() {
            format!("Připomenu se {when}.")
        } else {
            format!("Připomenu {when}: {text}.")
        })
    }

    /// Co se má právě teď ohlásit, včetně toho, co propadlo při vypnutém počítači.
    pub fn due(&self, now: Now) -> Vec<String> {
        let mut list = self.list.lock().unwrap();
        if list.iter().all(|r| r.at() > now.stamp()) {
            return Vec::new();
        }
        let (mut said, mut next) = (Vec::new(), Vec::new());
        for r in list.drain(..) {
            let at = r.at();
            if at > now.stamp() {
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
        for r in self.list.lock().unwrap().iter() {
            let mut at = r.at();
            loop {
                all.push((at, format!("Připomínka: {}.", r.what())));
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
        for r in self.list.lock().unwrap().iter() {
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
            .filter(|r| r.at().div_euclid(crate::clock::DAY) == day)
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
                let when = when::describe(r.at(), r.opakovat, now);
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
        let hits: Vec<usize> = list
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
        match hits.as_slice() {
            [] => anyhow::bail!("Připomínku „{query}“ nemám."),
            [one] => {
                let mut next = list.clone();
                let gone = next.remove(*one);
                self.db.save(TABLE, &next)?;
                *list = next;
                let when = when::describe(gone.at(), gone.opakovat, now);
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

    /// Vrátí dřívější změnu. `false`, když na všechny zrušené mezitím přišel čas.
    pub fn put_back(&self, change: &Change<Reminder>, now: Now) -> Result<bool> {
        let past = |r: &Reminder| change.is_removed(r) && r.at() <= now.stamp();
        let mut list = self.list.lock().unwrap();
        let mut next = change.undone(&list);
        next.retain(|r| !past(r));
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
    },
    /// Chybí čas nebo už minul. Odpověď se připojí za `sentence`.
    AskWhen {
        question: &'static str,
        sentence: String,
    },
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
    match found {
        Found::At(When { at, repeat }) => Some(Request::Set {
            at,
            text: what,
            repeat,
        }),
        Found::Nothing if postpone => Some(Request::Set {
            at: now.stamp() + 600,
            text: what,
            repeat: Repeat::Jednou,
        }),
        Found::Past => ask("Ten čas už minul. Na kdy to má být?"),
        // „Připomeň mi, kdo napsal Babičku“ je otázka na znalosti.
        Found::Nothing if crate::guard::is_question(&what) => None,
        Found::Nothing => ask("Na kdy to má být?"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;
    use crate::when::tests::now;

    fn ask(text: &str) -> String {
        match request(text, Some("vypnout troubu".into()), now()) {
            Some(Request::Set { at, text, repeat }) => {
                format!("{} | {text}", when::describe(at, repeat, now()))
            }
            Some(Request::AskWhen { .. }) => "kdy?".into(),
            None => "-".into(),
        }
    }

    #[test]
    fn phone_gets_a_week_of_repeated_reminders() {
        let reminders = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        let start = now().stamp();
        let add = |after: i64, text: &str, repeat| {
            reminders.add(start + after, text, repeat, now()).unwrap();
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
            now(),
        )
        .unwrap();
        r.add(at("2026-12-23 12:00").stamp(), "léky", Repeat::Denne, now())
            .unwrap();
        assert!(r.add(now().stamp(), "x", Repeat::Jednou, now()).is_err());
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
    fn only_the_named_one_is_cancelled() {
        let r = Reminders::open(Db::in_memory(Store::in_memory())).unwrap();
        assert!(r.cancel("", now()).is_err());
        let tomorrow = now().stamp() + 86_400;
        for text in ["objednat zubaře", "zavolat mámě"] {
            r.add(tomorrow, text, Repeat::Jednou, now()).unwrap();
        }
        assert!(r.cancel("", now()).unwrap_err().to_string().contains("víc"));
        assert!(r.cancel("auto", now()).is_err());
        assert_eq!(
            r.cancel("zubař", now()).unwrap(),
            "Zrušeno: zítra v 10:00 objednat zubaře."
        );
        assert!(r.cancel("", now()).unwrap().contains("mámě"));
        assert_eq!(r.spoken(now()), "Žádné připomínky nemáte.");
    }
}
