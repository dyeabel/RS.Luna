//! Soubory kalendáře (iCalendar, RFC 5545): čtení událostí, opakování a zápis vlastních.
//!
//! Čte se jen to, co kalendáře opravdu posílají. Čas je všude místní, viz [`Now::stamp`].

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, Now};

/// Víc událostí z jednoho kalendáře se nečte.
const MOST: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub uid: String,
    pub nazev: String,
    pub misto: String,
    pub popis: String,
    pub zacatek: i64,
    pub konec: i64,
    pub cely_den: bool,
    pub opakovat: Option<Rule>,
    /// Začátky, které z opakování vypadly.
    pub krome: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Freq {
    Denne,
    Tydne,
    Mesicne,
    Rocne,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub jak: Freq,
    pub kazdych: u32,
    #[serde(default)]
    pub krat: Option<u32>,
    /// Poslední možný začátek.
    #[serde(default)]
    pub do_kdy: Option<i64>,
    /// Kolikátý v měsíci (0 = každý, −1 = poslední) a den, 0 = neděle.
    #[serde(default)]
    pub dny: Vec<(i8, u8)>,
    #[serde(default)]
    pub dny_mesice: Vec<i8>,
}

impl Rule {
    pub fn simple(jak: Freq) -> Self {
        Self {
            jak,
            kazdych: 1,
            krat: None,
            do_kdy: None,
            dny: Vec::new(),
            dny_mesice: Vec::new(),
        }
    }
}

impl Event {
    /// Začátky a konce, které zasahují do `from..to`.
    pub fn between(&self, from: i64, to: i64) -> Vec<(i64, i64)> {
        let length = (self.konec - self.zacatek).max(0);
        let hits = |start: i64| start < to && (start + length > from || start >= from);
        let mut out = Vec::new();
        let Some(rule) = &self.opakovat else {
            if hits(self.zacatek) {
                out.push((self.zacatek, self.zacatek + length));
            }
            return out;
        };
        let mut left = rule.krat.unwrap_or(u32::MAX);
        let end = rule.do_kdy.unwrap_or(i64::MAX).min(to);
        // Sto let po dnech stačí a nic se nezacyklí.
        'periods: for period in 0..36_600 {
            let Some(starts) = self.starts(rule, period) else {
                break;
            };
            for start in starts {
                if start < self.zacatek {
                    continue;
                }
                if start > end || left == 0 {
                    break 'periods;
                }
                left -= 1;
                if hits(start) && !self.krome.contains(&start) {
                    out.push((start, start + length));
                }
            }
        }
        out
    }

    /// Začátky v jednom období opakování, seřazené.
    fn starts(&self, rule: &Rule, period: i64) -> Option<Vec<i64>> {
        let first = Now::from_stamp(self.zacatek);
        let (day, clock) = (self.zacatek.div_euclid(DAY), self.zacatek.rem_euclid(DAY));
        let step = period * i64::from(rule.kazdych.max(1));
        let mut days: Vec<i64> = match rule.jak {
            Freq::Denne => {
                let at = day + step;
                let weekday = (at + 4).rem_euclid(7) as u8;
                let fits = rule.dny.is_empty() || rule.dny.iter().any(|(_, d)| *d == weekday);
                fits.then_some(at).into_iter().collect()
            }
            Freq::Tydne if rule.dny.is_empty() => vec![day + 7 * step],
            Freq::Tydne => {
                // Týden začíná pondělím.
                let monday = day - (day + 3).rem_euclid(7);
                let from_monday = |d: u8| (i64::from(d) + 6) % 7;
                let days = rule.dny.iter();
                days.map(|(_, d)| monday + 7 * step + from_monday(*d))
                    .collect()
            }
            Freq::Mesicne => {
                let month = i64::from(first.month) - 1 + step;
                let year = i64::from(first.year) + month.div_euclid(12);
                self.in_month(rule, year, month.rem_euclid(12) as u32 + 1)
            }
            Freq::Rocne => self.in_month(rule, i64::from(first.year) + step, first.month.into()),
        };
        if days.iter().any(|d| *d > 100_000) {
            return None;
        }
        days.sort_unstable();
        days.dedup();
        Some(days.into_iter().map(|d| d * DAY + clock).collect())
    }

    fn in_month(&self, rule: &Rule, year: i64, month: u32) -> Vec<i64> {
        let first = Now::days(year, month, 1);
        let count = i64::from(Now::days_in(year, month));
        if !rule.dny.is_empty() {
            let mut out: Vec<i64> = Vec::new();
            for (nth, weekday) in &rule.dny {
                let ahead = (i64::from(*weekday) - (first + 4)).rem_euclid(7);
                let all: Vec<i64> = (0..)
                    .map(|week| ahead + 7 * week)
                    .take_while(|d| *d < count)
                    .collect();
                match nth {
                    0 => out.extend(&all),
                    n if *n > 0 => out.extend(all.get(*n as usize - 1)),
                    n => out.extend(all.iter().rev().nth(n.unsigned_abs() as usize - 1)),
                }
            }
            return out.into_iter().map(|d| first + d).collect();
        }
        let own = [Now::from_stamp(self.zacatek).day as i8];
        let days = match rule.dny_mesice.is_empty() {
            true => &own[..],
            false => &rule.dny_mesice,
        };
        // Měsíc bez 31. dne se přeskočí.
        days.iter()
            .map(|d| {
                if *d < 0 {
                    count + i64::from(*d)
                } else {
                    i64::from(*d) - 1
                }
            })
            .filter(|d| (0..count).contains(d))
            .map(|d| first + d)
            .collect()
    }
}

/// Jeden řádek: název, parametry a hodnota.
struct Line<'a> {
    name: String,
    params: Vec<(String, String)>,
    value: &'a str,
}

impl<'a> Line<'a> {
    fn read(line: &'a str) -> Option<Self> {
        let mut quoted = false;
        let colon = line.char_indices().find_map(|(i, c)| {
            quoted ^= c == '"';
            (c == ':' && !quoted).then_some(i)
        })?;
        let (head, value) = (&line[..colon], &line[colon + 1..]);
        let mut parts = head.split(';');
        Some(Self {
            name: parts.next()?.to_ascii_uppercase(),
            params: parts
                .filter_map(|p| p.split_once('='))
                .map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_string()))
                .collect(),
            value,
        })
    }

    fn param(&self, name: &str) -> Option<&str> {
        let found = self.params.iter().find(|(k, _)| k == name);
        found.map(|(_, v)| v.as_str())
    }
}

/// „20261224T080000“ nebo „20261224“. Druhá hodnota: má i hodinu.
fn stamp(text: &str) -> Option<(i64, bool)> {
    let text = text.trim().trim_end_matches('Z');
    if !text.is_ascii() || text.len() < 8 {
        return None;
    }
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<u32>().ok();
    let (year, month, day) = (number(0, 4)?, number(4, 6)?, number(6, 8)?);
    let valid = (1900..2200).contains(&year)
        && (1..=12).contains(&month)
        && (1..=Now::days_in(year.into(), month)).contains(&day);
    if !valid {
        return None;
    }
    let date = Now::days(year.into(), month, day) * DAY;
    if text.as_bytes().get(8) != Some(&b'T') {
        return Some((date, false));
    }
    let (h, m) = (number(9, 11)?, number(11, 13)?);
    let s = number(13, 15).unwrap_or(0);
    (h < 24 && m < 60 && s < 61).then_some((
        date + i64::from(h) * 3600 + i64::from(m) * 60 + i64::from(s),
        true,
    ))
}

/// Posun pásma: odkdy platí, o kolik sekund, a jak se začátek každý rok opakuje.
struct Shift {
    from: Event,
    offset: i64,
}

fn offset_at(shifts: &[Shift], at: i64) -> Option<i64> {
    let last = shifts.iter().filter_map(|s| {
        let near = s.from.between(at - 400 * DAY, at + 1);
        let start = near.iter().map(|(start, _)| *start).filter(|t| *t <= at);
        let start = start
            .max()
            .or((s.from.zacatek <= at).then_some(s.from.zacatek))?;
        Some((start, s.offset))
    });
    last.max()
        .or_else(|| shifts.first().map(|s| (0, s.offset)))
        .map(|(_, offset)| offset)
}

fn seconds(offset: &str) -> Option<i64> {
    let (sign, rest) = match offset.trim().split_at_checked(1)? {
        ("-", rest) => (-1, rest),
        ("+", rest) => (1, rest),
        _ => return None,
    };
    let part = |i: usize| rest.get(i..i + 2)?.parse::<i64>().ok();
    Some(sign * (part(0)? * 3600 + part(2)? * 60))
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

fn rule(text: &str, to_local: impl Fn(i64) -> i64) -> Option<Rule> {
    let mut rule = Rule::simple(Freq::Denne);
    let mut known = false;
    let mut position = None;
    for (name, value) in text.split(';').filter_map(|p| p.split_once('=')) {
        match name.to_ascii_uppercase().as_str() {
            "FREQ" => {
                known = true;
                rule.jak = match value {
                    "DAILY" => Freq::Denne,
                    "WEEKLY" => Freq::Tydne,
                    "MONTHLY" => Freq::Mesicne,
                    "YEARLY" => Freq::Rocne,
                    _ => return None,
                };
            }
            "INTERVAL" => rule.kazdych = value.parse().ok().filter(|n| *n > 0)?,
            "COUNT" => rule.krat = Some(value.parse().ok()?),
            "UNTIL" => {
                let (at, timed) = stamp(value)?;
                rule.do_kdy = Some(match (timed, value.ends_with('Z')) {
                    (false, _) => at + DAY - 1,
                    (true, true) => to_local(at),
                    (true, false) => at,
                });
            }
            "BYDAY" => {
                for day in value.split(',') {
                    let (nth, name) = day.split_at_checked(day.len().checked_sub(2)?)?;
                    let day = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
                    let day = day.iter().position(|d| *d == name)?;
                    let nth = if nth.is_empty() { 0 } else { nth.parse().ok()? };
                    rule.dny.push((nth, day as u8));
                }
            }
            "BYMONTHDAY" => {
                let days = value.split(',').map(|d| d.parse().ok());
                rule.dny_mesice = days.collect::<Option<_>>()?;
            }
            "BYSETPOS" => position = Some(value.parse::<i8>().ok()?),
            // Rok se opakuje v měsíci začátku, víc měsíců nikdo neposílá.
            "BYMONTH" | "WKST" => {}
            _ => return None,
        }
    }
    if let Some(position) = position {
        let [(nth @ 0, _)] = &mut rule.dny[..] else {
            return None;
        };
        *nth = position;
    }
    known.then_some(rule)
}

/// Události ze souboru. `to_local` převede světový čas na místní.
pub fn read(text: &str, to_local: impl Fn(i64) -> i64) -> Vec<Event> {
    // Dlouhý řádek pokračuje na dalším, který začíná mezerou.
    let text = text.replace("\r\n", "\n");
    let text = text.replace("\n ", "").replace("\n\t", "");
    let lines: Vec<Line> = text.lines().filter_map(Line::read).collect();
    let zones = zones(&lines);
    let time = |line: &Line| -> Option<(i64, bool)> {
        let (at, timed) = stamp(line.value)?;
        if !timed {
            return Some((at, false));
        }
        if line.value.trim().ends_with('Z') {
            return Some((to_local(at), true));
        }
        let zone = line.param("TZID").and_then(|id| zones.get(id));
        let offset = zone.and_then(|shifts| offset_at(shifts, at));
        Some((offset.map_or(at, |offset| to_local(at - offset)), true))
    };
    let mut out: Vec<Event> = Vec::new();
    // Změněné výskyty: ze série vypadnou a stojí samostatně.
    let mut moved: Vec<(String, i64)> = Vec::new();
    let mut open: Option<Event> = None;
    let (mut nested, mut gone, mut length) = (0, false, None);
    for line in &lines {
        match (line.name.as_str(), line.value.trim()) {
            ("BEGIN", "VEVENT") => {
                (open, nested, gone, length) = (Some(Event::default()), 0, false, None);
                continue;
            }
            ("END", "VEVENT") => {
                let Some(mut event) = open.take() else {
                    continue;
                };
                if event.konec == 0 {
                    let default = if event.cely_den { DAY } else { 0 };
                    event.konec = event.zacatek + length.unwrap_or(default);
                }
                if event.zacatek != 0 && !gone && out.len() < MOST {
                    out.push(event);
                }
                continue;
            }
            // Upozornění uvnitř události má vlastní popis.
            ("BEGIN", _) if open.is_some() => nested += 1,
            ("END", _) if open.is_some() => nested -= 1,
            _ => {}
        }
        let Some(event) = open.as_mut().filter(|_| nested == 0) else {
            continue;
        };
        match line.name.as_str() {
            "UID" => event.uid = line.value.trim().into(),
            "SUMMARY" => event.nazev = unescaped(line.value),
            "LOCATION" => event.misto = unescaped(line.value),
            "DESCRIPTION" => event.popis = unescaped(line.value),
            "STATUS" => gone = line.value.trim() == "CANCELLED",
            "DTSTART" => {
                if let Some((at, timed)) = time(line) {
                    (event.zacatek, event.cely_den) = (at, !timed);
                }
            }
            "DTEND" => event.konec = time(line).map_or(0, |(at, _)| at),
            "DURATION" => length = duration(line.value),
            "RRULE" => event.opakovat = rule(line.value, &to_local),
            "EXDATE" => {
                for value in line.value.split(',') {
                    let one = Line {
                        name: String::new(),
                        params: line.params.clone(),
                        value,
                    };
                    event.krome.extend(time(&one).map(|(at, _)| at));
                }
            }
            "RECURRENCE-ID" => {
                if let Some((at, _)) = time(line) {
                    moved.push((event.uid.clone(), at));
                    // UID může přijít až za tímto řádkem.
                    if event.uid.is_empty() {
                        moved.pop();
                    }
                }
            }
            _ => {}
        }
    }
    for (uid, at) in moved {
        for event in out
            .iter_mut()
            .filter(|e| e.uid == uid && e.opakovat.is_some())
        {
            event.krome.push(at);
        }
    }
    out
}

fn zones(lines: &[Line]) -> HashMap<String, Vec<Shift>> {
    let mut all: HashMap<String, Vec<Shift>> = HashMap::new();
    let mut name = None;
    let mut shift: Option<Shift> = None;
    for line in lines {
        match (line.name.as_str(), line.value.trim()) {
            ("END", "VTIMEZONE") => name = None,
            ("TZID", id) => name = Some(id.to_string()),
            ("BEGIN", "STANDARD" | "DAYLIGHT") => {
                shift = Some(Shift {
                    from: Event::default(),
                    offset: 0,
                });
            }
            ("END", "STANDARD" | "DAYLIGHT") => {
                if let (Some(name), Some(shift)) = (&name, shift.take()) {
                    all.entry(name.clone()).or_default().push(shift);
                }
            }
            (key, value) => {
                let Some(shift) = &mut shift else { continue };
                match key {
                    "DTSTART" => shift.from.zacatek = stamp(value).map_or(0, |(at, _)| at),
                    "TZOFFSETTO" => shift.offset = seconds(value).unwrap_or(0),
                    "RRULE" => shift.from.opakovat = rule(value, |at| at),
                    _ => {}
                }
            }
        }
    }
    all
}

/// „PT1H30M“, „P1D“
fn duration(text: &str) -> Option<i64> {
    let (mut total, mut number) = (0, String::new());
    for c in text.trim().trim_start_matches('+').chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let size = match c {
            'P' | 'T' => continue,
            'W' => 7 * DAY,
            'D' => DAY,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        total += number.parse::<i64>().ok()?.checked_mul(size)?;
        number.clear();
    }
    Some(total)
}

/// Soubor, který načte Proton Calendar i jiné kalendáře. `made` je světový čas vytvoření.
pub fn write(events: &[Event], made: i64) -> String {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Luna//CS\r\n");
    let mut line = |text: String| {
        // Řádek smí mít nejvýš 75 bajtů, pokračování začíná mezerou.
        let mut room = 73;
        for c in text.chars() {
            if room < c.len_utf8() {
                out.push_str("\r\n ");
                room = 72;
            }
            out.push(c);
            room -= c.len_utf8();
        }
        out.push_str("\r\n");
    };
    let compact = |at: i64| {
        let t = Now::from_stamp(at);
        format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        )
    };
    let escaped = |text: &str| {
        text.replace('\\', "\\\\")
            .replace(';', "\\;")
            .replace(',', "\\,")
            .replace("\r\n", "\n")
            .replace('\n', "\\n")
    };
    for e in events {
        let time = |name: &str, at: i64| match e.cely_den {
            true => format!("{name};VALUE=DATE:{}", &compact(at)[..8]),
            // Bez pásma, čas platí tam, kde uživatel je.
            false => format!("{name}:{}", compact(at)),
        };
        line("BEGIN:VEVENT".into());
        line(format!("UID:{}", e.uid));
        line(format!("DTSTAMP:{}Z", compact(made)));
        line(time("DTSTART", e.zacatek));
        line(time("DTEND", e.konec.max(e.zacatek)));
        line(format!("SUMMARY:{}", escaped(&e.nazev)));
        for (name, text) in [("LOCATION", &e.misto), ("DESCRIPTION", &e.popis)] {
            if !text.is_empty() {
                line(format!("{name}:{}", escaped(text)));
            }
        }
        if let Some(rule) = &e.opakovat {
            line(format!("RRULE:{}", rule_text(rule, &compact)));
        }
        for at in &e.krome {
            line(time("EXDATE", *at));
        }
        line("END:VEVENT".into());
    }
    out + "END:VCALENDAR\r\n"
}

fn rule_text(rule: &Rule, compact: &impl Fn(i64) -> String) -> String {
    let mut out = String::from(match rule.jak {
        Freq::Denne => "FREQ=DAILY",
        Freq::Tydne => "FREQ=WEEKLY",
        Freq::Mesicne => "FREQ=MONTHLY",
        Freq::Rocne => "FREQ=YEARLY",
    });
    if rule.kazdych > 1 {
        out += &format!(";INTERVAL={}", rule.kazdych);
    }
    if let Some(n) = rule.krat {
        out += &format!(";COUNT={n}");
    }
    if let Some(at) = rule.do_kdy {
        out += &format!(";UNTIL={}", compact(at));
    }
    if !rule.dny.is_empty() {
        let names = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
        let days = rule.dny.iter().map(|(nth, day)| match nth {
            0 => names[usize::from(*day) % 7].to_string(),
            n => format!("{n}{}", names[usize::from(*day) % 7]),
        });
        out += &format!(";BYDAY={}", days.collect::<Vec<_>>().join(","));
    }
    if !rule.dny_mesice.is_empty() {
        let days: Vec<String> = rule.dny_mesice.iter().map(i8::to_string).collect();
        out += &format!(";BYMONTHDAY={}", days.join(","));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> i64 {
        Now::parse(text).unwrap().stamp()
    }

    fn days(event: &Event, from: &str, to: &str) -> Vec<String> {
        let all = event.between(at(from), at(to));
        let shown = all.iter().map(|(s, _)| Now::from_stamp(*s).written());
        shown.map(|s| s[..16].to_string()).collect()
    }

    /// Praha v zimě: světový čas + hodina.
    fn prague(at: i64) -> i64 {
        at + 3600
    }

    #[test]
    fn events_are_read_as_calendars_send_them() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:America/New_York\r\n\
            BEGIN:DAYLIGHT\r\nDTSTART:20070311T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\n\
            TZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\n\
            DTSTART:20071104T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\n\
            TZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
            BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Porada\\, dlou\r\n há\r\nLOCATION:Brno\r\n\
            DTSTART:20261228T080000Z\r\nDTEND:20261228T090000Z\r\n\
            BEGIN:VALARM\r\nDESCRIPTION:budík\r\nEND:VALARM\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:2\r\nSUMMARY:Hovor\r\nDTSTART;TZID=America/New_York:20261228T100000\r\n\
            DURATION:PT1H30M\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:3\r\nSUMMARY:Dovolená\r\nDTSTART;VALUE=DATE:20261230\r\n\
            DTEND;VALUE=DATE:20270102\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:4\r\nSUMMARY:Zrušeno\r\nSTATUS:CANCELLED\r\nDTSTART:20261228T080000Z\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:5\r\nDTSTART:nesmysl\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = read(text, prague);
        let names: Vec<_> = events.iter().map(|e| e.nazev.as_str()).collect();
        assert_eq!(names, ["Porada, dlouhá", "Hovor", "Dovolená"]);
        assert_eq!(events[0].zacatek, at("2026-12-28 09:00"));
        assert!(events[0].popis.is_empty() && events[0].misto == "Brno");
        // V New Yorku je v zimě o šest hodin méně.
        assert_eq!(events[1].zacatek, at("2026-12-28 16:00"));
        assert_eq!(events[1].konec, at("2026-12-28 17:30"));
        assert!(events[2].cely_den);
        // Druhý den dovolené je pořád dovolená, po posledním už ne.
        assert_eq!(
            events[2]
                .between(at("2027-01-01 00:00"), at("2027-01-02 00:00"))
                .len(),
            1
        );
        assert!(
            events[2]
                .between(at("2027-01-02 00:00"), at("2027-01-03 00:00"))
                .is_empty()
        );
    }

    #[test]
    fn repeating_follows_the_rules() {
        let event = |start: &str, rule: &str| Event {
            zacatek: at(start),
            konec: at(start) + 3600,
            opakovat: super::rule(rule, prague),
            ..Event::default()
        };
        for (start, rule, expected) in [
            // Porada v pondělí a ve středu, od středy.
            (
                "2026-12-23 09:00",
                "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4",
                "23,28,30,4",
            ),
            ("2026-12-23 09:00", "FREQ=WEEKLY;INTERVAL=2", "23,6"),
            (
                "2026-12-23 09:00",
                "FREQ=DAILY;UNTIL=20261225T080000Z",
                "23,24,25",
            ),
            ("2026-12-14 09:00", "FREQ=MONTHLY;BYDAY=2MO", "11"),
            ("2026-12-14 09:00", "FREQ=MONTHLY;BYDAY=MO;BYSETPOS=2", "11"),
            ("2026-11-27 09:00", "FREQ=MONTHLY;BYDAY=-1FR", "25"),
            ("2026-10-31 09:00", "FREQ=MONTHLY", "31"),
            ("2020-12-24 18:00", "FREQ=YEARLY", "24"),
        ] {
            let event = event(start, rule);
            let days = days(&event, "2026-12-20 00:00", "2027-01-12 00:00");
            let days: Vec<_> = days
                .iter()
                .map(|d| d[8..10].trim_start_matches('0').to_string())
                .collect();
            assert_eq!(days.join(","), expected, "{rule}");
        }
        assert!(super::rule("FREQ=HOURLY", prague).is_none());
    }

    #[test]
    fn changed_and_missing_occurrences_are_respected() {
        let text = "BEGIN:VEVENT\nUID:a\nSUMMARY:Kurz\nDTSTART:20261201T100000\nDTEND:20261201T110000\n\
            RRULE:FREQ=WEEKLY\nEXDATE:20261208T100000\nEND:VEVENT\n\
            BEGIN:VEVENT\nUID:a\nSUMMARY:Kurz\nRECURRENCE-ID:20261215T100000\nDTSTART:20261216T140000\n\
            DTEND:20261216T150000\nEND:VEVENT\n";
        let events = read(text, prague);
        let mut all: Vec<_> = events
            .iter()
            .flat_map(|e| days(e, "2026-12-01 00:00", "2026-12-23 00:00"))
            .collect();
        all.sort();
        assert_eq!(
            all,
            ["2026-12-01 10:00", "2026-12-16 14:00", "2026-12-22 10:00"]
        );
    }

    #[test]
    fn written_file_reads_back_the_same() {
        let events = vec![
            Event {
                uid: "1@luna".into(),
                nazev: "Schůzka s Petrem; přinést smlouvu, razítko a dlouhý seznam všeho, co ještě chybí".into(),
                misto: "Kavárna\nBrno".into(),
                zacatek: at("2026-12-28 14:00"),
                konec: at("2026-12-28 15:00"),
                opakovat: super::rule("FREQ=MONTHLY;INTERVAL=2;BYDAY=-1FR;COUNT=5", prague),
                krome: vec![at("2027-02-26 14:00")],
                ..Event::default()
            },
            Event {
                uid: "2@luna".into(),
                nazev: "Dovolená".into(),
                zacatek: at("2026-12-30 00:00"),
                konec: at("2027-01-02 00:00"),
                cely_den: true,
                ..Event::default()
            },
        ];
        let text = write(&events, 0);
        assert!(text.lines().all(|l| l.len() <= 75), "{text}");
        assert_eq!(read(&text, prague), events);
    }
}
