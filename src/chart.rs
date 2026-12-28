//! Sloupcový, čárový a koláčový graf do obrázku PNG.

use ab_glyph::FontVec;
use anyhow::{Context, Result, bail};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

pub mod data;

use std::sync::Arc;

use crate::diagram::Diagram;
use crate::hud::{draw_text, fit, load_font, rounded, width};
use crate::matcher::{is_negated, normalize};

/// Obrázek z dat, který jde dál upravovat.
#[derive(Debug, Clone)]
pub enum Figure {
    Chart(Chart),
    Diagram(Diagram),
}

/// Poslední ukázaný obrázek z dat.
#[derive(Debug, Clone)]
pub struct Shown {
    pub figure: Figure,
    pub png: Arc<Vec<u8>>,
    /// Věta, kterou se obrázek ohlásil.
    pub said: String,
    /// Čísla jsou z uživatelovy tabulky, do záznamu a ke Claudovi nesmí.
    pub private: bool,
}

/// Odkud vzít čísla.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Spending,
    Habits,
    Time,
    Tasks,
    OpenFile,
    Named(String),
    Clipboard,
    Said,
    Attached,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    pub source: Source,
    pub kind: Option<Kind>,
}

/// Druh grafu podle jednoho slova po [`normalize`].
fn kind_of(word: &str) -> Option<Kind> {
    let starts = |any: &[&str]| any.iter().any(|s| word.starts_with(s));
    if starts(&["kolac"]) {
        Some(Kind::Pie)
    } else if starts(&["sloupc", "sloupec", "sloupk"]) {
        Some(Kind::Bars)
    } else if starts(&["carov", "spojnic"]) || ["cari", "carou", "caru", "cara"].contains(&word) {
        Some(Kind::Lines)
    } else {
        None
    }
}

/// Druh grafu, který věta jmenuje. Ze dvou platí ten po „na“, jinak ten, co se neopouští.
pub fn kind_in(words: &[String]) -> Option<Kind> {
    let named: Vec<(usize, Kind)> = words
        .iter()
        .enumerate()
        .filter_map(|(at, w)| Some((at, kind_of(w)?)))
        .collect();
    // Předložka stojí hned před druhem, nebo ještě před ukazovacím slovem.
    let led = |at: usize, by: &[&str]| {
        let mut before = words[..at].iter().rev().map(String::as_str).peekable();
        before.next_if(|w| ["ten", "toho", "te", "tech", "to", "tu"].contains(w));
        before.next().is_some_and(|w| by.contains(&w))
    };
    let target = named.iter().find(|k| led(k.0, &["na"]));
    let kept = |by: &[&str]| named.iter().find(|k| !led(k.0, by));
    target
        .or_else(|| kept(&["z", "ze", "misto", "ne"]))
        // „Místo koláče udělej z toho sloupce“: odmítnutý je jen ten po „místo“.
        .or_else(|| kept(&["misto", "ne"]))
        .or(named.first())
        .map(|k| k.1)
}

/// Stojí kousek před slovem s některým z těch začátků některá z těch předložek?
/// Ze schránky se čte, do schránky se dává.
pub fn led_by(words: &[String], stems: &[&str], before: &[&str]) -> bool {
    words.iter().enumerate().any(|(at, word)| {
        stems.iter().any(|s| word.starts_with(s))
            && words[at.saturating_sub(2)..at]
                .iter()
                .any(|w| before.contains(&w.as_str()))
    })
}

pub const CLIPBOARD: [&str; 2] = ["schrank", "schranc"];

/// Slovesa povelu ke grafu. Do jména souboru nepatří.
pub(crate) const COMMAND: [&str; 17] = [
    "ukaz", "udelej", "udelat", "vitvor", "vikresli", "nakresli", "namaluj", "sestav", "priprav",
    "zobraz", "dej", "hod", "chci", "chtel", "potrebuj", "muzes", "mohla",
];

/// Co se učí nebo zapisuje na potom, se nekreslí, i když je v tom o kreslení řeč.
pub(crate) fn later(text: &str, words: &[String]) -> bool {
    let has = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    let is = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    has(&[
        "pripomen",
        "pripomink",
        "poznam",
        "kalendar",
        "udalost",
        "pridej",
        "zapis",
        "zaloz",
    ]) || is(&["ukol"])
        || led_by(words, &["ukol"], &["do"])
        // „Upozorni mě“, „vzbuď mě“ a „dej mi vědět“ jsou taky připomínky.
        || has(&["upozorn"])
        || is(&["dej", "dejte"]) && has(&["vedet"])
        || crate::reminders::is_alarm(text)
        || crate::learned::lesson(text).is_some()
}

/// Mluví věta o úkolu, kalendáři nebo jiné věci než o grafu a diagramu?
pub(crate) fn is_other_kind(words: &[String]) -> bool {
    const OTHER: [&str; 9] = [
        "ukol",
        "kalendar",
        "udalost",
        "pripomink",
        "poznamk",
        "navik",
        "projekt",
        "soubor",
        "seznam",
    ];
    words.iter().any(|w| OTHER.iter().any(|s| w.starts_with(s)))
}

/// Je věta povelem ke grafu? Vrací druh, který jmenuje; odkud vzít čísla, neřeší.
pub fn ordered(text: &str) -> Option<Option<Kind>> {
    let words = normalize(text);
    let has = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    let is = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let kind = kind_in(&words);
    let asks = is(&GRAPH) || kind.is_some() && is(&["z", "ze"]);
    let leads = words.first().is_some_and(|w| w == "graf");
    if !asks
        || !leads && !has(&COMMAND)
        || later(text, &words)
        || is_negated(text)
        || has(&["funkc"])
    {
        return None;
    }
    Some(kind)
}

const GRAPH: [&str; 5] = ["graf", "grafu", "grafy", "grafem", "grafe"];

/// Chce věta nakreslit graf, a z čeho?
pub fn wanted(text: &str) -> Option<Wish> {
    let kind = ordered(text)?;
    let words = normalize(text);
    let has = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    let is = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let graph = is(&GRAPH);
    let leads = words.first().is_some_and(|w| w == "graf");
    let table = words.iter().position(|w| {
        ["tabul", "soubor", "sesit", "excel"]
            .iter()
            .any(|s| w.starts_with(s))
    });
    let pairs = graph && data::said_values(text).len() > 1;
    // Dvojtečka řečené dvojice uvozuje, v čase („8:00“) ne.
    let colon = text
        .split_once(':')
        .is_some_and(|(_, rest)| !rest.starts_with(|c: char| c.is_ascii_digit()));
    // Bez ní mají přednost tabulka a vlastní data, roky a dny v jejich větě nejsou hodnoty.
    let source = if pairs && colon {
        Source::Said
    } else if led_by(&words, &CLIPBOARD, &["z", "ze", "v", "ve"]) {
        Source::Clipboard
    } else if let Some(at) = table {
        match name_after(&words[at + 1..]) {
            name if name.is_empty() => Source::OpenFile,
            name => Source::Named(name),
        }
    } else if has(&["utrat", "vidaj"]) {
        Source::Spending
    } else if has(&["navik", "zvik"]) {
        Source::Habits
    } else if has(&["mereni"]) || is(&["cas", "casu"]) {
        Source::Time
    } else if has(&["ukol"]) {
        Source::Tasks
    } else if pairs {
        Source::Said
    } else if is(&["toho", "priloh", "prilohi"]) {
        Source::Attached
    } else if graph && (leads || text.chars().any(|c| c.is_ascii_digit())) {
        Source::Said
    } else {
        return None;
    };
    Some(Wish { source, kind })
}

/// Co po slově „tabulka“ zbývá, je jméno souboru.
fn name_after(words: &[String]) -> String {
    const OTHER: &[&str] = &[
        "graf",
        "grafu",
        "v",
        "ve",
        "popredi",
        "co",
        "mam",
        "otevrenou",
        "otevrene",
        "otevreneho",
        "ted",
        "jako",
        "a",
        "mi",
        "prosim",
        "na",
        "visku",
        "sirku",
        "te",
        "kterou",
        "kteri",
        "otevreni",
        "obrazovce",
    ];
    let rest: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !OTHER.contains(w) && !COMMAND.contains(w) && kind_of(w).is_none())
        // „V Excelu“ říká, kde tabulka je, ne jak se jmenuje.
        .filter(|w| !w.starts_with("excel"))
        .collect();
    rest.join(" ")
}

const MAX_VALUES: usize = 50;
const MAX_SERIES: usize = 4;
const MAX_SLICES: usize = 6;
/// Do kolika sloupců je u každého napsaná hodnota.
const MAX_VALUED_BARS: usize = 12;

type Rgb = (u8, u8, u8);

const TEXT: Rgb = (0x1F, 0x23, 0x28);
const GRID: Rgb = (0xD9, 0xDE, 0xE4);
const COLORS: [Rgb; 6] = [
    (0x2F, 0x6F, 0xDE),
    (0xE0, 0x7B, 0x39),
    (0x2E, 0x9E, 0x6B),
    (0x8A, 0x5C, 0xD1),
    (0xC2, 0x41, 0x7A),
    (0x6B, 0x77, 0x85),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bars,
    Lines,
    Pie,
}

#[derive(Debug, Clone)]
pub struct Series {
    pub name: String,
    /// Po jedné hodnotě ke každému popisku, `None` je chybějící.
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone)]
pub struct Chart {
    pub kind: Kind,
    pub title: String,
    pub unit: String,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    /// Na výšku, pro telefon.
    pub tall: bool,
}

impl Chart {
    /// Drží meze grafu. Druhá hodnota je věta o tom, co se upravilo.
    pub fn checked(mut self) -> Result<(Chart, Option<String>)> {
        let mut notes = Vec::new();
        let count = self.labels.len();
        if count > MAX_VALUES {
            notes.push(crate::say!(
                "Je toho {count}, ukazuji prvních {MAX_VALUES}.",
                "There are {count}, showing the first {MAX_VALUES}."
            ));
            self.labels.truncate(MAX_VALUES);
        }
        let count = self.series.len();
        if count > MAX_SERIES {
            notes.push(crate::say!(
                "Řad je {count}, ukazuji první {MAX_SERIES}.",
                "There are {count} series, showing the first {MAX_SERIES}."
            ));
            self.series.truncate(MAX_SERIES);
        }
        for series in &mut self.series {
            series.values.resize(self.labels.len(), None);
            for value in &mut series.values {
                // shortcut: obří čísla berou jako chybějící, aby osa nepřetekla; stačí do biliard.
                *value = value.filter(|v| v.abs() <= 1e15);
            }
        }
        let values: Vec<f64> = self.points().map(|p| p.2).collect();
        if values.is_empty() {
            bail!(crate::say!(
                "V datech nejsou žádná čísla.",
                "There are no numbers in the data."
            ));
        }
        if self.kind == Kind::Pie
            && (self.series.len() > 1
                || values.len() > MAX_SLICES
                || values.iter().any(|v| *v < 0.0)
                || values.iter().sum::<f64>() == 0.0)
        {
            self.kind = Kind::Bars;
            notes.push(
                crate::reply::Text(
                    "Na koláč to není, ukazuji sloupce.",
                    "This does not suit a pie, showing bars.",
                )
                .now()
                .into(),
            );
        }
        let note = (!notes.is_empty()).then(|| notes.join(" "));
        Ok((self, note))
    }

    /// Vyplněné hodnoty po řadách: popisek, jméno řady a číslo.
    fn points(&self) -> impl Iterator<Item = (&str, &str, f64)> {
        self.series.iter().flat_map(|s| {
            self.labels
                .iter()
                .zip(&s.values)
                .filter_map(|(label, v)| Some((label.as_str(), s.name.as_str(), (*v)?)))
        })
    }

    fn with_unit(&self, value: f64) -> String {
        format!("{} {}", number(value), self.unit)
            .trim_end()
            .to_string()
    }

    fn place(&self, label: &str, series: &str) -> String {
        if self.series.len() > 1 {
            format!("{label} ({series})")
        } else {
            label.to_string()
        }
    }

    /// Věta k přečtení nahlas: kde je nejvíc a kde nejmíň.
    pub fn spoken(&self) -> String {
        let points: Vec<_> = self.points().collect();
        // Při shodě vyhrává první v pořadí.
        let most = points.iter().min_by(|a, b| b.2.total_cmp(&a.2));
        let least = points.iter().min_by(|a, b| a.2.total_cmp(&b.2));
        let (Some(most), Some(least)) = (most, least) else {
            return crate::reply::Text(
                "V datech nejsou žádná čísla.",
                "There are no numbers in the data.",
            )
            .now()
            .into();
        };
        let say =
            |p: &(&str, &str, f64)| format!("{}, {}", self.place(p.0, p.1), self.with_unit(p.2));
        let words = if points.len() == 1 {
            say(most)
        } else if most.2 == least.2 {
            crate::say!("všude {}", "{} everywhere", self.with_unit(most.2))
        } else {
            crate::say!(
                "nejvíc {}, nejmíň {}",
                "most {}, least {}",
                say(most),
                say(least)
            )
        };
        if self.title.is_empty() {
            format!("{words}.")
        } else {
            format!("{}: {words}.", self.title)
        }
    }

    /// Popis grafu se všemi hodnotami.
    pub fn described(&self) -> String {
        let kind = match self.kind {
            Kind::Bars => crate::reply::Text("Sloupcový", "Bar").now(),
            Kind::Lines => crate::reply::Text("Čárový", "Line").now(),
            Kind::Pie => crate::reply::Text("Koláčový", "Pie").now(),
        };
        let values: Vec<String> = self
            .points()
            .map(|(label, series, v)| {
                format!("{}: {}", self.place(label, series), self.with_unit(v))
            })
            .collect();
        let head = crate::say!("{kind} graf {}", "{kind} chart {}", self.title);
        format!("{}. {}.", head.trim_end(), values.join("; "))
    }

    /// Nakreslí graf do PNG.
    pub fn draw(&self) -> Result<Vec<u8>> {
        let (w, h) = if self.tall { (900, 1200) } else { (1200, 750) };
        let mut map = Pixmap::new(w, h).context(crate::say!(
            "Obrázek grafu nejde založit.",
            "The chart picture cannot be created."
        ))?;
        map.fill(Color::WHITE);
        let mut sheet = Sheet {
            map,
            font: load_font().context(crate::say!(
                "Chybí písmo pro graf.",
                "The font for the chart is missing."
            ))?,
        };
        let w = w as f32;
        sheet.text(&self.title, w / 2.0, 60.0, 26.0, 0.5, w - 80.0);
        match self.kind {
            Kind::Pie => self.draw_pie(&mut sheet),
            Kind::Bars | Kind::Lines => self.draw_axes(&mut sheet),
        }
        sheet.map.encode_png().context(crate::say!(
            "Graf nejde uložit do PNG.",
            "The chart cannot be saved as PNG."
        ))
    }

    fn draw_axes(&self, sheet: &mut Sheet) {
        let (w, h) = (sheet.map.width() as f32, sheet.map.height() as f32);
        let (left, right, top, bottom) = (130.0, w - 30.0, 160.0, h - 80.0);
        if self.series.len() > 1 {
            let each = (w - 80.0) / self.series.len() as f32;
            for (i, series) in self.series.iter().enumerate() {
                let x = 40.0 + i as f32 * each;
                sheet.fill(&rounded(x, 88.0, 18.0, 18.0, 4.0), COLORS[i % 6]);
                sheet.text(&series.name, x + 26.0, 104.0, 15.0, 0.0, each - 36.0);
            }
        }
        sheet.text(&self.unit, left - 12.0, top - 32.0, 15.0, 1.0, left - 20.0);

        let bars = self.kind == Kind::Bars;
        // Sloupce se měří od nuly, čáře stačí rozsah dat.
        let start = if bars {
            (0.0, 0.0)
        } else {
            (f64::INFINITY, f64::NEG_INFINITY)
        };
        let (mut low, mut high) = self
            .points()
            .fold(start, |(l, h), p| (l.min(p.2), h.max(p.2)));
        if low > high {
            (low, high) = (0.0, 0.0);
        }
        if !bars && low == high && low != 0.0 {
            let pad = (low.abs() * 0.1).max(1.0);
            (low, high) = (low - pad, high + pad);
        }
        let (low, step, steps) = axis(low, high);
        let span = step * f64::from(steps);
        let at = |v: f64| bottom - ((v - low) / span) as f32 * (bottom - top);
        let places = (-step.log10().floor()).max(0.0) as usize;
        for i in 0..=steps {
            let tick = low + step * f64::from(i);
            let y = at(tick);
            sheet.rect(left, y, right - left, 1.0, GRID);
            let label = rounded_number(tick, places);
            sheet.number(&label, left - 12.0, y + 7.0, 15.0, 1.0, left - 20.0);
        }

        let slot = (right - left) / self.labels.len().max(1) as f32;
        // Když by na popisek zbylo málo místa, ukáže se jen každý druhý.
        let crowded = slot < 60.0
            && self
                .labels
                .iter()
                .any(|l| width(&sheet.font, l, 14.0) > slot - 6.0);
        let every = if crowded { 2 } else { 1 };
        for (i, label) in self.labels.iter().enumerate().step_by(every) {
            let x = left + (i as f32 + 0.5) * slot;
            let room = slot * every as f32 - 6.0;
            sheet.text(label, x, h - 32.0, 14.0, 0.5, room);
        }

        let count = self.series.len().max(1);
        let thick = slot * 0.8 / count as f32;
        let valued = self.labels.len() * count <= MAX_VALUED_BARS;
        for (n, series) in self.series.iter().enumerate() {
            let color = COLORS[n % 6];
            let mut path = PathBuilder::new();
            let mut joined = false;
            for i in 0..self.labels.len() {
                let Some(v) = series.values.get(i).copied().flatten() else {
                    joined = false;
                    continue;
                };
                let y = at(v);
                if bars {
                    let x = left + i as f32 * slot + slot * 0.1 + n as f32 * thick;
                    let zero = at(0.0);
                    sheet.rect(x, y.min(zero), thick, (y - zero).abs(), color);
                    if valued {
                        let under = if v < 0.0 { 24.0 } else { -8.0 };
                        sheet.number(&number(v), x + thick / 2.0, y + under, 14.0, 0.5, thick);
                    }
                    continue;
                }
                let x = left + (i as f32 + 0.5) * slot;
                if joined {
                    path.line_to(x, y);
                } else {
                    path.move_to(x, y);
                }
                joined = true;
                if let Some(dot) = PathBuilder::from_circle(x, y, 5.0) {
                    sheet.fill(&dot, color);
                }
            }
            if let Some(path) = path.finish() {
                let stroke = Stroke {
                    width: 4.0,
                    ..Stroke::default()
                };
                sheet
                    .map
                    .stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
            }
        }
    }

    fn draw_pie(&self, sheet: &mut Sheet) {
        const RADIUS: f32 = 240.0;
        const OUT: f32 = RADIUS + 24.0;
        const GAP: f32 = 62.0;
        let (w, h) = (sheet.map.width() as f32, sheet.map.height() as f32);
        let (cx, cy) = (w / 2.0, if self.tall { 640.0 } else { 430.0 });
        let total: f64 = self.points().map(|p| p.2).sum();
        // Úhel od dvanácti hodin po směru hodinových ručiček.
        let on = |a: f64, r: f32| (cx + r * a.sin() as f32, cy - r * a.cos() as f32);
        let mut done = 0.0;
        // Popisky vpravo a vlevo: výška, vodorovný odstup, jméno a hodnota.
        let mut sides = [Vec::new(), Vec::new()];
        for (i, (label, _, v)) in self.points().filter(|p| p.2 > 0.0).enumerate() {
            let from = done / total * std::f64::consts::TAU;
            done += v;
            let to = done / total * std::f64::consts::TAU;
            let mut path = PathBuilder::new();
            path.move_to(cx, cy);
            for k in 0..=90 {
                let (x, y) = on(from + (to - from) * f64::from(k) / 90.0, RADIUS);
                path.line_to(x, y);
            }
            path.close();
            if let Some(path) = path.finish() {
                sheet.fill(&path, COLORS[i % 6]);
            }
            let (x, y) = on((from + to) / 2.0, OUT);
            sides[usize::from(x < cx)].push((y, (x - cx).abs(), label, self.with_unit(v)));
        }
        for (side, mut labels) in sides.into_iter().enumerate() {
            // Popisky u drobných dílů se nesmí překrýt ani vypadnout z obrázku.
            labels.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut free = f32::MIN;
            for label in &mut labels {
                label.0 = label.0.max(free);
                free = label.0 + GAP;
            }
            let mut limit = h - 40.0;
            for label in labels.iter_mut().rev() {
                label.0 = label.0.min(limit);
                limit = label.0 - GAP;
            }
            for (y, dx, label, value) in labels {
                let dy = y - cy;
                // Posunutý popisek nesmí zajet do koláče.
                let dx = dx.max((OUT * OUT - dy * dy).max(0.0).sqrt());
                let (x, anchor) = if side == 0 {
                    (cx + dx, 0.0)
                } else {
                    (cx - dx, 1.0)
                };
                let room = w / 2.0 - dx - 12.0;
                sheet.text(label, x, y - 4.0, 15.0, anchor, room);
                sheet.number(&value, x, y + 22.0, 15.0, anchor, room);
            }
        }
    }
}

/// Plátno s písmem. `anchor` říká, kam do textu míří `x`: 0 začátek, 0,5 střed, 1 konec.
struct Sheet {
    map: Pixmap,
    font: FontVec,
}

impl Sheet {
    /// Text, který se při nedostatku místa zkrátí.
    fn text(&mut self, text: &str, x: f32, y: f32, size: f32, anchor: f32, room: f32) {
        let text = fit(&self.font, text, size, room);
        let x = x - width(&self.font, &text, size) * anchor;
        draw_text(&mut self.map, &self.font, &text, x, y, size, 1.0, TEXT, 255);
    }

    /// Číslo se nezkracuje, zkrácené by lhalo; místo toho se zmenší.
    fn number(&mut self, text: &str, x: f32, y: f32, size: f32, anchor: f32, room: f32) {
        let size = size * (room / width(&self.font, text, size)).min(1.0);
        let x = x - width(&self.font, text, size) * anchor;
        draw_text(&mut self.map, &self.font, text, x, y, size, 1.0, TEXT, 255);
    }

    fn fill(&mut self, path: &tiny_skia::Path, color: Rgb) {
        self.map.fill_path(
            path,
            &paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            self.map
                .fill_rect(rect, &paint(color), Transform::identity(), None);
        }
    }
}

fn paint((r, g, b): Rgb) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color_rgba8(r, g, b, 255);
    paint
}

/// Spodek osy, velikost dílku a počet dílků (4 až 6) pro rozsah `low..high`.
fn axis(low: f64, high: f64) -> (f64, f64, u32) {
    let high = if high > low { high } else { low + 1.0 };
    let mut ten = 10f64.powi(((high - low) / 6.0).log10().floor() as i32);
    loop {
        for step in [ten, 2.0 * ten, 5.0 * ten] {
            let mut first = (low / step + 1e-9).floor();
            let last = (high / step - 1e-9).ceil();
            let count = last - first;
            if count <= 6.0 {
                // Chybějící dílky přibudou nahoře, u samých záporných dole.
                if high <= 0.0 {
                    first -= (4.0 - count).max(0.0);
                }
                return (first * step, step, count.max(4.0) as u32);
            }
        }
        ten *= 10.0;
    }
}

/// Číslo česky: desetinná čárka a mezera po tisících.
fn number(value: f64) -> String {
    let size = value.abs();
    let places = if size >= 1.0 || size == 0.0 {
        2
    } else {
        (1.0 - size.log10().floor()).min(12.0) as usize
    };
    rounded_number(value, places)
}

fn rounded_number(value: f64, places: usize) -> String {
    // Přičtení nuly srovná „-0“.
    let text = format!("{:.places$}", value + 0.0);
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let (sign, digits) = whole.split_at(usize::from(whole.starts_with('-')));
    let mut out = sign.to_string();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push(',');
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

    use super::*;

    fn chart(kind: Kind, values: &[f64]) -> Chart {
        Chart {
            kind,
            title: "Útrata".into(),
            unit: "Kč".into(),
            labels: (1..=values.len()).map(|i| format!("den {i}")).collect(),
            series: vec![series(values)],
            tall: false,
        }
    }

    fn series(values: &[f64]) -> Series {
        Series {
            name: "řada".into(),
            values: values.iter().map(|v| Some(*v)).collect(),
        }
    }

    #[test]
    fn limits_are_kept() {
        let no_pie = Some("Na koláč to není, ukazuji sloupce.");
        for values in [&[1.0; 7][..], &[5.0, -1.0], &[0.0, 0.0]] {
            let (c, note) = chart(Kind::Pie, values).checked().unwrap();
            assert_eq!(
                (c.kind, note.as_deref()),
                (Kind::Bars, no_pie),
                "{values:?}"
            );
        }
        let (c, note) = chart(Kind::Pie, &[1.0; 6]).checked().unwrap();
        assert_eq!((c.kind, note), (Kind::Pie, None));

        let mut two = chart(Kind::Pie, &[1.0, 2.0]);
        two.series.push(series(&[3.0, 4.0]));
        assert_eq!(two.checked().unwrap().0.kind, Kind::Bars);

        let (c, note) = chart(Kind::Lines, &[1.0; 51]).checked().unwrap();
        assert_eq!((c.labels.len(), c.series[0].values.len()), (50, 50));
        assert_eq!(c.labels[49], "den 50");
        assert_eq!(note.as_deref(), Some("Je toho 51, ukazuji prvních 50."));

        let mut five = chart(Kind::Bars, &[1.0]);
        five.series = (0..5).map(|_| series(&[1.0])).collect();
        let (c, note) = five.checked().unwrap();
        assert_eq!(c.series.len(), 4);
        assert_eq!(note.as_deref(), Some("Řad je 5, ukazuji první 4."));

        for values in [&[][..], &[f64::NAN, f64::INFINITY]] {
            let error = chart(Kind::Bars, values).checked().unwrap_err();
            assert_eq!(error.to_string(), "V datech nejsou žádná čísla.");
        }
        let (c, _) = chart(Kind::Bars, &[f64::NAN, 2.0, f64::NEG_INFINITY])
            .checked()
            .unwrap();
        assert_eq!(c.series[0].values, [None, Some(2.0), None]);
    }

    const FIRST: [u8; 3] = [0x2F, 0x6F, 0xDE];

    fn painted(c: &Chart) -> Pixmap {
        Pixmap::decode_png(&c.draw().unwrap()).unwrap()
    }

    /// Řádky ve sloupcích `xs`, kde je barva první řady.
    fn rows(map: &Pixmap, xs: std::ops::Range<u32>) -> Vec<u32> {
        let mut found = Vec::new();
        for y in 0..map.height() {
            let has = xs.clone().any(|x| {
                let p = map.pixel(x, y).unwrap();
                [p.red(), p.green(), p.blue()] == FIRST
            });
            if has {
                found.push(y);
            }
        }
        found
    }

    #[test]
    fn every_kind_is_painted() {
        for kind in [Kind::Bars, Kind::Lines, Kind::Pie] {
            for (tall, size) in [(false, (1200, 750)), (true, (900, 1200))] {
                let mut c = chart(kind, &[100.0, 300.0, 200.0]);
                c.tall = tall;
                let map = painted(&c);
                assert_eq!((map.width(), map.height()), size, "{kind:?}");
                let corner = map.pixel(0, 0).unwrap();
                assert_eq!(
                    [corner.red(), corner.green(), corner.blue()],
                    [255, 255, 255]
                );
                assert!(!rows(&map, 0..size.0).is_empty(), "{kind:?} {tall}");
            }
        }

        // Záporný sloupec začíná tam, kde kladný končí, a vede dolů.
        let map = painted(&chart(Kind::Bars, &[10.0, -10.0]));
        let (up, down) = (rows(&map, 0..600), rows(&map, 600..1200));
        assert!(up.last().unwrap() <= &(down[0] + 1), "{up:?} {down:?}");
        assert!(down.last().unwrap() > &(up.last().unwrap() + 100));

        // Prostřední hodnota chybí, takže uprostřed obrázku čára není.
        let mut c = chart(Kind::Lines, &[5.0; 5]);
        c.series[0].values[2] = None;
        let map = painted(&c);
        assert!(!rows(&map, 300..301).is_empty());
        assert!(rows(&map, 600..601).is_empty());
        assert!(!rows(&map, 900..901).is_empty());
    }

    #[test]
    fn words_match_the_numbers() {
        let mut c = chart(Kind::Bars, &[100.0, 300.0, 200.0]);
        c.labels = ["leden", "únor", "březen"].map(String::from).to_vec();
        assert_eq!(
            c.spoken(),
            "Útrata: nejvíc únor, 300 Kč, nejmíň leden, 100 Kč."
        );
        let described = c.described();
        for pair in ["leden: 100 Kč", "únor: 300 Kč", "březen: 200 Kč"] {
            assert!(described.contains(pair), "{described}");
        }
        assert_eq!(number(-1234567.5), "-1 234 567,5");
        assert_eq!(number(0.004), "0,004");
    }

    #[test]
    fn axis_has_round_steps() {
        for (low, high, want) in [
            (0.0, 300.0, (0.0, 50.0, 6)),
            (0.0, 6.5, (0.0, 2.0, 4)),
            (0.0, 12.5, (0.0, 5.0, 4)),
            (-10.0, 10.0, (-10.0, 5.0, 4)),
            (-12.5, 0.0, (-20.0, 5.0, 4)),
            (0.0, 0.0, (0.0, 0.2, 5)),
        ] {
            assert_eq!(axis(low, high), want, "{low} {high}");
        }
    }
}
