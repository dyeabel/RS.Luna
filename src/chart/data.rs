//! Čísla pro graf: čtení buněk, tabulek a řečených dvojic.

use anyhow::{Result, bail};

use super::{Chart, Kind, Series};
use crate::matcher::normalize;

const NO_NUMBERS: crate::reply::Text = crate::reply::Text(
    "V tabulce nejsou žádná čísla.",
    "There are no numbers in the table.",
);

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(f64),
}

impl Cell {
    pub fn read(text: &str) -> Cell {
        let text = text.trim();
        match number(text) {
            _ if text.is_empty() => Cell::Empty,
            Some(value) => Cell::Number(value),
            None => Cell::Text(text.into()),
        }
    }

    /// Jako popisek v grafu.
    fn label(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Text(text) => text.clone(),
            Cell::Number(value) => super::number(*value),
        }
    }
}

// jen česky: jednotky v datech uživatele
const UNITS: [&str; 8] = ["Kč", "KČ", "kč", "CZK", "EUR", "USD", "€", "$"];

/// „1 234,50 Kč“, „1.234,50“, „12 %“, „−5“ i „(5)“.
fn number(text: &str) -> Option<f64> {
    let mut rest = text.trim();
    let negated = rest.starts_with('(') && rest.ends_with(')');
    if negated {
        rest = rest[1..rest.len() - 1].trim();
    }
    rest = rest.strip_suffix('%').unwrap_or(rest).trim();
    for unit in UNITS {
        rest = rest.strip_suffix(unit).unwrap_or(rest).trim();
        rest = rest.strip_prefix(unit).unwrap_or(rest).trim();
    }
    let (minus, rest) = match rest.strip_prefix(['-', '−', '–']) {
        Some(rest) => (true, rest.trim()),
        None => (false, rest),
    };
    let decimal = match (rest.rfind(','), rest.rfind('.')) {
        (Some(comma), Some(dot)) => Some(comma.max(dot)),
        (comma, dot) => comma.or(dot).filter(|at| {
            let mark = &rest[*at..*at + 1];
            rest.matches(mark).count() == 1
        }),
    };
    let (whole, part) = match decimal {
        Some(at) => (&rest[..at], &rest[at + 1..]),
        None => (rest, ""),
    };
    // Tisíce jdou po třech, jinak je to třeba datum.
    let groups: Vec<&str> = whole
        .split(|c: char| c.is_whitespace() || c == '.' || c == ',')
        .collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let grouped = groups.len() == 1 || groups[0].len() <= 3;
    if !grouped
        || !groups.iter().all(|g| digits(g))
        || groups.iter().skip(1).any(|g| g.len() != 3)
        || !(part.is_empty() || digits(part))
    {
        return None;
    }
    let value: f64 = format!("{}.{part}", groups.concat()).parse().ok()?;
    Some(if minus || negated { -value } else { value })
}

/// „Tisíc“ a „milion“ hned za hodnotou ji násobí.
fn multiplier(word: &str) -> Option<f64> {
    let word = normalize(word).concat();
    if word.starts_with("tisic") || word == "tis" {
        Some(1e3)
    } else {
        word.starts_with("milion").then_some(1e6)
    }
}

/// Řečené dvojice název a číslo: „leden 5, únor 7“.
pub fn said_values(text: &str) -> Vec<(String, f64)> {
    const LEAD: [&str; 16] = [
        "pridej", "dopln", "jeste", "tam", "mi", "z", "ze", "do", "k", "tomu", "to", "toho",
        "prosim", "bich", "bis", "mohl",
    ];
    const MARKS: [char; 7] = [',', ';', '.', '!', '?', ':', '='];
    let lead = |word: &str| {
        let word = normalize(word).concat();
        LEAD.contains(&word.as_str())
            || super::GRAPH.contains(&word.as_str())
            || super::kind_of(&word).is_some()
            // „Hodiny“ nejsou „hoď“: koncovka smí mít nejvýš dvě písmena.
            || super::COMMAND
                .iter()
                .any(|s| word.starts_with(s) && word.len() <= s.len() + 2)
    };
    // Dvojtečka patří do dvojice, jen když před ní stojí název a za ní číslo, jinak uvozuje.
    let (body, marked) = match text.split_once(':') {
        Some((head, rest))
            if !rest
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '−')
                || head.split_whitespace().all(lead) =>
        {
            (rest, true)
        }
        _ => (text, false),
    };
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let bare = |t: &str| {
        t.trim_start_matches([':', '='])
            .trim_end_matches(MARKS)
            .to_string()
    };
    // Další skupina tisíců: tři číslice, za nimi nejvýš desetinná část nebo jednotka.
    let grouped = |next: &str| {
        let next = bare(next);
        let digits = next.bytes().take_while(u8::is_ascii_digit).count();
        let rest = &next[digits..];
        digits == 3
            && (rest.is_empty() || rest.starts_with(',') || rest == "%" || UNITS.contains(&rest))
    };
    let skip = match marked {
        true => 0,
        false => tokens.iter().take_while(|t| lead(t)).count(),
    };
    let mut pairs: Vec<(String, f64)> = Vec::new();
    let mut name: Vec<String> = Vec::new();
    // Stojí slovo hned za hodnotou? Pak je to její násobek nebo jednotka.
    let mut after_value = false;
    let mut at = skip;
    while at < tokens.len() {
        let mut word = bare(tokens[at]);
        let mut last = tokens[at];
        // „5 000“ i „1 234,50“ je jedno číslo.
        while !last.ends_with(MARKS)
            && !word.is_empty()
            && word.bytes().all(|b| b.is_ascii_digit() || b == b' ')
            && let Some(next) = tokens.get(at + 1)
            && grouped(next)
        {
            word = format!("{word} {}", bare(next));
            last = next;
            at += 1;
        }
        at += 1;
        if word.is_empty() {
            continue;
        }
        let comma = last.ends_with([',', ';']);
        match number(&word) {
            Some(value) if !name.is_empty() => {
                pairs.push((std::mem::take(&mut name).join(" "), value));
                after_value = !comma;
            }
            // Číslo před názvem by ostatní hodnoty posunulo, radši žádné.
            Some(_) => return Vec::new(),
            None if after_value && let Some(times) = multiplier(&word) => {
                if let Some((_, value)) = pairs.last_mut() {
                    *value *= times;
                }
                after_value = !comma;
            }
            // Jednotka za číslem a spojka do názvu nepatří.
            None if name.is_empty()
                && ["a", "kč", "korun", "koruny", "procent", "%"] // jen česky: slova v datech uživatele
                    .contains(&word.to_lowercase().as_str()) =>
            {
                after_value &= !comma;
            }
            // Jiné slovo, kterým za hodnotou končí její část, je taky jednotka.
            None if after_value && (comma || at == tokens.len()) => after_value = false,
            None => {
                name.push(word);
                after_value = false;
            }
        }
    }
    pairs
}

/// Které sloupce tabulky jdou do grafu.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartPick {
    pub kind: Kind,
    pub title: String,
    pub unit: String,
    pub labels: usize,
    pub values: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub head: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

impl Table {
    pub fn new(mut rows: Vec<Vec<Cell>>) -> Table {
        rows.retain(|row| row.iter().any(|c| *c != Cell::Empty));
        // shortcut: záhlaví je první řádek bez čísel; sloupce nadepsané jen roky by chtěly
        // porovnat s dalšími řádky.
        let is_head = |row: &Vec<Cell>| !row.iter().any(|c| matches!(c, Cell::Number(_)));
        let head = match rows.first() {
            Some(row) if is_head(row) => rows.remove(0).iter().map(Cell::label).collect(),
            _ => Vec::new(),
        };
        Table { head, rows }
    }

    /// Text oddělený tabulátory, středníky nebo čárkami. `None`, když sloupce nemá.
    pub fn from_text(text: &str) -> Option<Table> {
        let mark = ['\t', ';', ','].into_iter().find(|m| text.contains(*m))?;
        let rows: Vec<Vec<Cell>> = text
            .lines()
            .map(|line| split(line, mark).iter().map(|c| Cell::read(c)).collect())
            .collect();
        rows.iter()
            .any(|row| row.len() > 1)
            .then(|| Table::new(rows))
    }

    pub fn columns(&self) -> usize {
        let widest = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        widest.max(self.head.len())
    }

    pub fn has_numbers(&self, column: usize) -> bool {
        self.rows
            .iter()
            .any(|row| matches!(row.get(column), Some(Cell::Number(_))))
    }

    /// Bez modelu: první textový sloupec, první číselný, sloupce.
    pub fn default_pick(&self) -> Option<ChartPick> {
        let texts = |column: usize| {
            let count = |wanted: fn(&Cell) -> bool| {
                let cells = self.rows.iter().filter_map(|row| row.get(column));
                cells.filter(|c| wanted(c)).count()
            };
            count(|c| matches!(c, Cell::Text(_))) > count(|c| matches!(c, Cell::Number(_)))
        };
        let labels = (0..self.columns()).find(|c| texts(*c)).unwrap_or(0);
        let value = (0..self.columns())
            .find(|c| *c != labels && self.has_numbers(*c))
            .or_else(|| self.has_numbers(labels).then_some(labels))?;
        let name = self.head.get(value).cloned().unwrap_or_default();
        Some(ChartPick {
            kind: Kind::Bars,
            title: name,
            unit: String::new(),
            labels,
            values: vec![value],
        })
    }

    /// Graf z vybraných sloupců. Stejné popisky se sečtou, součtové řádky se vynechají.
    pub fn chart(&self, pick: &ChartPick) -> Result<Chart> {
        let mut labels: Vec<String> = Vec::new();
        let mut series: Vec<Series> = pick
            .values
            .iter()
            .map(|column| Series {
                name: self.head.get(*column).cloned().unwrap_or_default(),
                values: Vec::new(),
            })
            .collect();
        for (number, row) in self.rows.iter().enumerate() {
            let total = row.iter().find_map(|c| match c {
                Cell::Text(text) => normalize(text).into_iter().next(),
                _ => None,
            });
            if total.is_some_and(|w| w.starts_with("celkem") || w.starts_with("soucet")) {
                continue;
            }
            let label = match pick.values.contains(&pick.labels) {
                true => (number + 1).to_string(),
                false => row.get(pick.labels).map(Cell::label).unwrap_or_default(),
            };
            if label.is_empty() {
                continue;
            }
            let at = labels.iter().position(|l| *l == label).unwrap_or_else(|| {
                labels.push(label);
                series.iter_mut().for_each(|s| s.values.push(None));
                labels.len() - 1
            });
            for (series, column) in series.iter_mut().zip(&pick.values) {
                if let Some(Cell::Number(value)) = row.get(*column) {
                    *series.values[at].get_or_insert(0.0) += value;
                }
            }
        }
        if series.iter().all(|s| s.values.iter().all(Option::is_none)) {
            bail!(NO_NUMBERS.now());
        }
        Ok(Chart {
            kind: pick.kind,
            title: pick.title.clone(),
            unit: pick.unit.clone(),
            labels,
            series,
            tall: false,
        })
    }
}

/// Buňky jednoho řádku, v uvozovkách smí být i oddělovač.
fn split(line: &str, mark: char) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let cell = cells.last_mut().expect("aspoň jedna buňka tu je"); // jen česky: nemůže nastat
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => quoted = true,
            c if c == mark && !quoted => cells.push(String::new()),
            c => cell.push(c),
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Kind, Source, wanted};

    fn drawn(text: &str) -> Vec<(String, Option<f64>)> {
        let table = Table::from_text(text).unwrap();
        let chart = table.chart(&table.default_pick().unwrap()).unwrap();
        let values = chart.series[0].values.clone();
        chart.labels.into_iter().zip(values).collect()
    }

    #[test]
    fn messy_table_is_read_or_refused() {
        let numbers = [
            ("1 234,50 Kč", 1234.5),
            ("1.234,50", 1234.5),
            ("12 %", 12.0),
            ("−5", -5.0),
            ("(5)", -5.0),
        ];
        for (text, want) in numbers {
            assert_eq!(Cell::read(text), Cell::Number(want), "{text}");
        }
        assert_eq!(Cell::read("  "), Cell::Empty);
        assert_eq!(Cell::read("24.12.2026"), Cell::Text("24.12.2026".into()));
        let got = drawn("co;kolik\na;1\nb;\nCelkem;1\nSoučet za rok;1\nc;(2)");
        let want = [("a", Some(1.0)), ("b", None), ("c", Some(-2.0))];
        assert_eq!(got, want.map(|(l, v)| (l.to_string(), v)));
        let empty = Table::from_text("měsíc;tržby").unwrap();
        assert!(empty.default_pick().is_none());
        let pick = ChartPick {
            kind: Kind::Bars,
            title: String::new(),
            unit: String::new(),
            labels: 0,
            values: vec![1],
        };
        let refused = empty.chart(&pick).unwrap_err().to_string();
        assert_eq!(refused, "V tabulce nejsou žádná čísla.");
    }

    #[test]
    fn same_labels_are_added_up() {
        let got = drawn("co,kolik\njídlo,100\nnájem,10\njídlo,50");
        let want = [("jídlo", Some(150.0)), ("nájem", Some(10.0))];
        assert_eq!(got, want.map(|(l, v)| (l.to_string(), v)));
    }

    #[test]
    fn said_values_are_read_whole() {
        let cases: [(&str, &[(&str, f64)]); 13] = [
            (
                "graf: leden 1 234,50, únor 2 000",
                &[("leden", 1234.5), ("únor", 2000.0)],
            ),
            (
                "graf: leden 1 000Kč, únor 5",
                &[("leden", 1000.0), ("únor", 5.0)],
            ),
            (
                "graf: leden 12 tisíc, únor 900",
                &[("leden", 12000.0), ("únor", 900.0)],
            ),
            (
                "graf leden 2 miliony únor 900",
                &[("leden", 2e6), ("únor", 900.0)],
            ),
            (
                "graf Praha 12 lidí, Brno 8 lidí",
                &[("Praha", 12.0), ("Brno", 8.0)],
            ),
            (
                "graf leden: 5, únor: 7, březen: 9",
                &[("leden", 5.0), ("únor", 7.0), ("březen", 9.0)],
            ),
            (
                "graf tržeb: leden 5, únor 7",
                &[("leden", 5.0), ("únor", 7.0)],
            ),
            (
                "chci graf leden 5, únor 7",
                &[("leden", 5.0), ("únor", 7.0)],
            ),
            (
                "můžeš mi udělat graf leden 5 únor 7",
                &[("leden", 5.0), ("únor", 7.0)],
            ),
            ("chtěl bych graf leden 5", &[("leden", 5.0)]),
            (
                "graf hodiny 5, minuty 7",
                &[("hodiny", 5.0), ("minuty", 7.0)],
            ),
            // Hodnota před názvem by posunula všechny ostatní.
            ("graf: 10 mužů, 15 žen, 3 děti", &[]),
            ("udělej graf: 5 jablek, 3 hrušky, 2 švestky", &[]),
        ];
        let wrong: Vec<_> = cases
            .iter()
            .filter_map(|(text, want)| {
                let got = said_values(text);
                let same = got
                    .iter()
                    .map(|(l, v)| (l.as_str(), *v))
                    .eq(want.iter().copied());
                (!same).then_some((text, got))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn two_named_kinds_give_the_wanted_one() {
        let cases = [
            ("změň sloupcový graf na čárový", Kind::Lines),
            ("udělej ze sloupcového grafu koláč", Kind::Pie),
            ("místo koláče udělej sloupce", Kind::Bars),
            ("udělej ze sloupců koláč", Kind::Pie),
            ("z toho koláče udělej čáry", Kind::Lines),
            ("udělej z toho koláč", Kind::Pie),
            ("udělej z toho koláč, ne sloupce", Kind::Pie),
            ("místo koláče udělej z toho sloupce", Kind::Bars),
        ];
        let wrong: Vec<_> = cases
            .iter()
            .filter(|(text, want)| crate::chart::kind_in(&normalize(text)) != Some(*want))
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn chart_is_only_drawn_when_asked_for() {
        let source = |text: &str| wanted(text).map(|w| w.source);
        assert_eq!(source("ukaž graf útraty"), Some(Source::Spending));
        assert_eq!(source("udělej z té tabulky koláč"), Some(Source::OpenFile));
        assert_eq!(source("graf: leden 5, únor 7"), Some(Source::Said));
        assert_eq!(
            source("graf ze souboru prodeje"),
            Some(Source::Named("prodeje".into()))
        );
        assert_eq!(
            wanted("udělej z té tabulky koláč").unwrap().kind,
            Some(Kind::Pie)
        );
        for text in [
            "co je to graf",
            "kolik jsem utratil",
            "jaký graf je nejlepší",
            "nakresli graf funkce sinus",
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
        // „Do schránky“ se graf dává, čte se jen „ze schránky“.
        assert_eq!(source("graf ze schránky"), Some(Source::Clipboard));
        assert_eq!(
            source("udělej graf z toho, co mám ve schránce"),
            Some(Source::Clipboard)
        );
        for text in [
            "dej ten graf do schránky",
            "můžeš ten graf dát do mé schránky",
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
        for text in [
            "připomeň mi zítra udělat graf výdajů",
            "přidej úkol udělat graf útraty",
            "udělej mi úkol ukázat graf útraty",
            "dej mi do úkolů udělat graf útraty",
            "udělej si poznámku, že mám udělat graf výdajů",
            "když řeknu přehled, ukaž graf návyků",
            "upozorni mě zítra udělat graf výdajů",
            "vzbuď mě v sedm, chci udělat graf výdajů",
            "dej mi v pátek vědět, ať udělám graf útraty",
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
        assert_eq!(source("ukaž graf splněných úkolů"), Some(Source::Tasks));
        assert_eq!(source("ukaž graf návyků"), Some(Source::Habits));
        for text in [
            "udělej z té tabulky graf na šířku",
            "udělej z té tabulky graf, prosím tě",
            "graf z tabulky, kterou mám otevřenou",
            "graf z tabulky na obrazovce",
            "udělej graf ze sešitu, který mám otevřený",
            "z té tabulky udělej graf",
            "z té tabulky mi můžeš udělat graf",
            "graf z tabulky v Excelu",
        ] {
            assert_eq!(source(text), Some(Source::OpenFile), "{text}");
        }
        // Roky a dny nejsou hodnoty, když věta jmenuje tabulku nebo vlastní data.
        assert!(matches!(
            source("udělej z té tabulky graf za rok 2024 i 2025"),
            Some(Source::Named(_))
        ));
        assert_eq!(
            source("graf měření času od 1. 12. do 24. 12."),
            Some(Source::Time)
        );
        assert_eq!(source("graf: útrata 5, příjmy 7"), Some(Source::Said));
        assert_eq!(source("graf leden 5 únor 7"), Some(Source::Said));
        assert_eq!(
            said_values("graf: leden 5 000, únor 7,5"),
            [("leden".to_string(), 5000.0), ("únor".to_string(), 7.5)]
        );
    }
}
