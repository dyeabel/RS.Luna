//! Čísla pro graf: čtení buněk, tabulek a řečených dvojic.

use anyhow::{Result, bail};

use super::{Chart, Kind, Series};
use crate::matcher::normalize;

const NO_NUMBERS: &str = "V tabulce nejsou žádná čísla.";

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

/// „1 234,50 Kč“, „1.234,50“, „12 %“, „−5“ i „(5)“.
fn number(text: &str) -> Option<f64> {
    const UNITS: [&str; 8] = ["Kč", "KČ", "kč", "CZK", "EUR", "USD", "€", "$"];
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

/// Řečené dvojice název a číslo: „leden 5, únor 7“.
pub fn said_values(text: &str) -> Vec<(String, f64)> {
    const LEAD: [&str; 21] = [
        "ukaz", "ukazat", "udelej", "vitvor", "vikresli", "nakresli", "pridej", "dopln", "jeste",
        "tam", "mi", "graf", "z", "ze", "dej", "do", "k", "tomu", "to", "toho", "prosim",
    ];
    let (body, marked) = match text.split_once(':') {
        Some((_, body)) => (body, true),
        None => (text, false),
    };
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let bare = |t: &str| t.trim_end_matches([',', ';', '.', '!', '?']).to_string();
    let lead = |t: &&&str| {
        let word = normalize(t).concat();
        LEAD.contains(&word.as_str()) || super::kind_of(&word).is_some() || word == "grafu"
    };
    let skip = match marked {
        true => 0,
        false => tokens.iter().take_while(lead).count(),
    };
    let mut pairs = Vec::new();
    let mut name: Vec<String> = Vec::new();
    let mut at = skip;
    while at < tokens.len() {
        let mut word = bare(tokens[at]);
        let mut ended = word.len() < tokens[at].len();
        // „5 000“ je jedno číslo.
        while !ended
            && word.bytes().all(|b| b.is_ascii_digit() || b == b' ')
            && !word.is_empty()
            && let Some(next) = tokens.get(at + 1)
            && bare(next).len() == 3
            && bare(next).bytes().all(|b| b.is_ascii_digit())
        {
            word = format!("{word} {}", bare(next));
            ended = bare(next).len() < next.len();
            at += 1;
        }
        at += 1;
        match number(&word) {
            Some(value) if !name.is_empty() => {
                pairs.push((std::mem::take(&mut name).join(" "), value));
            }
            Some(_) => {}
            // Jednotka za číslem a spojka do názvu nepatří.
            None if name.is_empty()
                && ["a", "kč", "korun", "koruny", "procent", "%"]
                    .contains(&word.to_lowercase().as_str()) => {}
            None => name.push(word),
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
            bail!(NO_NUMBERS);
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
        let cell = cells.last_mut().expect("aspoň jedna buňka tu je");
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
