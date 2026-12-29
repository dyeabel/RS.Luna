//! Počítadlo útraty za Claude po měsících.
//!
//! Spotřebu hlásí API u každé odpovědi, cena se počítá podle ceníku níže.
//! Je to odhad pro hlídání limitu, závazná částka je v Claude Console.

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use serde_json::Value;

use crate::{
    clock::{DAY, Now},
    reply::{self, Lang},
    say,
};

const WEB_SEARCH: f64 = 0.01;

/// Dolary za milion tokenů.
#[derive(Clone, Copy)]
struct Price {
    input: f64,
    output: f64,
    cache_read: f64,
}

/// Ceník z <https://platform.claude.com/docs/en/about-claude/pricing>, prosinec 2026.
fn price(model: &str, prompt_tokens: f64) -> Price {
    let p = |input, output, cache_read| Price {
        input,
        output,
        cache_read,
    };
    match model {
        "claude-opus-5-6" | "claude-opus-5-5" => p(4.0, 20.0, 0.2),
        "claude-sonnet-5-6" | "claude-sonnet-5-5" => p(2.0, 10.0, 0.1),
        "claude-haiku-5-5" if prompt_tokens > 100_000.0 => p(0.5, 2.5, 0.05),
        "claude-haiku-5-5" => p(0.1, 0.5, 0.01),
        "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7" | "claude-opus-4-6" => {
            p(5.0, 25.0, 0.5)
        }
        // Neznámý model raději nadhodnotit, než přetáhnout limit.
        _ => p(10.0, 50.0, 1.0),
    }
}

/// Cena jedné odpovědi podle jejího pole `usage`.
pub fn cost(model: &str, usage: &Value) -> f64 {
    let attempt = |model: &str, u: &Value| {
        let tokens = |key: &str| u[key].as_f64().unwrap_or(0.0);
        let (input, read, written) = (
            tokens("input_tokens"),
            tokens("cache_read_input_tokens"),
            tokens("cache_creation_input_tokens"),
        );
        let p = price(model, input + read + written);
        (input * p.input
            + written * p.input * 1.25
            + read * p.cache_read
            + tokens("output_tokens") * p.output)
            / 1e6
    };
    let searches = usage["server_tool_use"]["web_search_requests"]
        .as_f64()
        .unwrap_or(0.0);
    // Po přepnutí na náhradní model platí souhrn jen pro poslední pokus, účtují se ale všechny.
    let tokens = match usage["iterations"].as_array() {
        Some(all) if !all.is_empty() => all
            .iter()
            .map(|u| attempt(u["model"].as_str().unwrap_or(model), u))
            .sum(),
        _ => attempt(model, usage),
    };
    tokens + searches * WEB_SEARCH
}

struct Inner {
    path: Option<PathBuf>,
    /// „2026-12“ jsou celé měsíce, „2026-12-24“ jednotlivé dny.
    months: BTreeMap<String, f64>,
}

#[derive(Clone)]
pub struct Spending(Arc<Mutex<Inner>>);

impl Spending {
    pub fn in_memory() -> Self {
        Self(Arc::new(Mutex::new(Inner {
            path: None,
            months: BTreeMap::new(),
        })))
    }

    pub fn open(path: PathBuf) -> Result<Self> {
        let months = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("poškozený soubor {}", path.display()))?, // jen česky: do logu
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e).with_context(|| format!("útrata {}", path.display())), // jen česky: do logu
        };
        Ok(Self(Arc::new(Mutex::new(Inner {
            path: Some(path),
            months,
        }))))
    }

    /// Útrata v tomto měsíci v dolarech.
    pub fn this_month(&self) -> f64 {
        self.0
            .lock()
            .unwrap()
            .months
            .get(&month())
            .copied()
            .unwrap_or(0.0)
    }

    /// Útrata za posledních `days` dní. Po dnech se počítá teprve od verze, která to umí.
    pub fn last_days(&self, days: i64, now: Now) -> Recent {
        let inner = self.0.lock().unwrap();
        let from = Now::from_stamp(now.stamp() - (days - 1) * DAY);
        let first = inner.months.keys().find(|k| is_day(k));
        Recent {
            dollars: inner
                .months
                .iter()
                .filter(|(k, _)| is_day(k) && **k >= day(from))
                .map(|(_, dollars)| dollars)
                .sum(),
            is_known: first.is_some() || inner.months.values().all(|dollars| *dollars == 0.0),
            since: first
                .filter(|k| **k > day(from))
                .and_then(|k| Now::parse(&format!("{k} 00:00")).ok())
                .map(|d| format!("{}. {}.", d.day, d.month)),
        }
    }

    /// Útrata po jednotlivých dnech za posledních `days` dní, nejdřív od dne, od kterého
    /// se po dnech počítá.
    pub fn days(&self, days: i64, now: Now) -> Vec<(String, f64)> {
        let inner = self.0.lock().unwrap();
        let Some(first) = inner.months.keys().find(|k| is_day(k)) else {
            return Vec::new();
        };
        (0..days)
            .rev()
            .map(|back| day(Now::from_stamp(now.stamp() - back * DAY)))
            .filter(|key| key >= first)
            .map(|key| {
                let dollars = inner.months.get(&key).copied().unwrap_or(0.0);
                (key, dollars)
            })
            .collect()
    }

    pub fn add(&self, dollars: f64) {
        let mut inner = self.0.lock().unwrap();
        let now = Now::local();
        *inner.months.entry(day(now)).or_default() += dollars;
        let old = day(Now::from_stamp(now.stamp() - KEPT_DAYS * DAY));
        inner.months.retain(|k, _| !is_day(k) || *k >= old);
        *inner.months.entry(month()).or_default() += dollars;
        if let Err(e) = inner.save() {
            crate::problem!("útratu nejde uložit: {e:#}"; "the spending cannot be saved: {e:#}");
        }
    }

    /// Je měsíční limit vyčerpaný? Nula znamená bez limitu.
    pub fn is_over(&self, limit: f64) -> bool {
        limit > 0.0 && self.this_month() >= limit
    }

    /// Věta, která dobře zní i nahlas.
    pub fn sentence(&self, limit: f64) -> String {
        let spent = say!(
            "Claude tento měsíc stál asi {} dolaru",
            "Claude has cost about {} dollars this month",
            decimal(self.this_month())
        );
        if limit > 0.0 {
            say!(
                "{spent}, měsíční limit je {limit}.",
                "{spent}, the monthly limit is {limit}."
            )
        } else {
            say!(
                "{spent}, limit nastavený není.",
                "{spent}, no limit is set."
            )
        }
    }
}

impl Inner {
    fn save(&self) -> Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&self.months)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Útrata za pár posledních dní.
pub struct Recent {
    pub dollars: f64,
    /// Od kterého dne se počítá, když starší dny chybí.
    pub since: Option<String>,
    /// Dřívější verze psaly jen měsíce, jednotlivé dny z nich poznat nejde.
    pub is_known: bool,
}

const KEPT_DAYS: i64 = 60;

fn is_day(key: &str) -> bool {
    key.len() == 10
}

fn day(now: Now) -> String {
    format!("{}-{:02}-{:02}", now.year, now.month, now.day)
}

fn month() -> String {
    let now = Now::local();
    format!("{}-{:02}", now.year, now.month)
}

pub fn decimal(dollars: f64) -> String {
    let number = format!("{dollars:.2}");
    match reply::current() {
        Lang::Cs => number.replace('.', ","),
        Lang::En => number,
    }
}

/// Měří jeden dotaz. Když se dotaz přeruší, započítá při zahození aspoň odhad,
/// protože API účtuje i to, co stihlo vygenerovat.
pub struct Meter {
    spending: Spending,
    model: String,
    usage: Value,
    received_chars: usize,
    open: bool,
}

impl Meter {
    pub fn new(spending: Spending, model: &str, request_chars: usize) -> Self {
        // Než API ohlásí skutečnost, odhad: token má v češtině asi tři znaky.
        let usage = serde_json::json!({ "input_tokens": request_chars / 3, "output_tokens": 0 });
        Self {
            spending,
            model: model.into(),
            usage,
            received_chars: 0,
            open: true,
        }
    }

    pub fn started(&mut self, model: &str, usage: Value) {
        self.model = model.into();
        self.usage = usage;
    }

    pub fn received(&mut self, text: &str) {
        self.received_chars += text.chars().count();
    }

    pub fn finish(mut self, model: &str, usage: &Value) {
        self.open = false;
        self.spending.add(cost(model, usage));
    }

    /// API dotaz odmítlo, nic se neúčtuje.
    pub fn cancel(mut self) {
        self.open = false;
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        if self.open {
            let reported = self.usage["output_tokens"].as_u64().unwrap_or(0);
            self.usage["output_tokens"] = reported.max(self.received_chars as u64 / 3).into();
            self.spending.add(cost(&self.model, &self.usage));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn price_list_is_applied() {
        let usage = json!({
            "input_tokens": 1_000_000, "output_tokens": 100_000,
            "cache_creation_input_tokens": 100_000, "cache_read_input_tokens": 1_000_000,
            "server_tool_use": { "web_search_requests": 3 }
        });
        close(
            cost("claude-opus-5-6", &usage),
            4.0 + 2.0 + 0.5 + 0.2 + 0.03,
        );
        close(
            cost("claude-sonnet-5-6", &usage),
            2.0 + 1.0 + 0.25 + 0.1 + 0.03,
        );
        assert!(cost("claude-budouci", &usage) > cost("claude-opus-5-6", &usage));
        close(
            cost("claude-haiku-5-5", &json!({"input_tokens": 100_000})),
            0.01,
        );
        close(
            cost("claude-haiku-5-5", &json!({"input_tokens": 200_000})),
            0.1,
        );
    }

    #[test]
    fn days_from_older_version_are_unknown() {
        let spending = Spending::in_memory();
        let now = Now::local();
        assert!(spending.last_days(7, now).is_known);
        // Dřívější verze psala jen měsíc.
        spending.0.lock().unwrap().months.insert(month(), 3.0);
        let before = spending.last_days(7, now);
        assert!(!before.is_known && before.dollars == 0.0);
        spending.add(0.5);
        let after = spending.last_days(7, now);
        assert!(after.is_known && after.since.is_some());
        close(after.dollars, 0.5);
    }

    #[test]
    fn every_attempt_is_counted() {
        let usage = json!({
            "input_tokens": 1000, "output_tokens": 100,
            "iterations": [
                { "type": "message", "model": "claude-opus-5-6", "input_tokens": 1000, "output_tokens": 10 },
                { "type": "fallback_message", "model": "claude-opus-4-8", "input_tokens": 1000, "output_tokens": 100 }
            ]
        });
        close(
            cost("claude-opus-4-8", &usage),
            (4000.0 + 200.0 + 5000.0 + 2500.0) / 1e6,
        );
    }

    #[test]
    fn interrupted_question_is_estimated() {
        let spending = Spending::in_memory();
        drop(Meter::new(spending.clone(), "claude-opus-5-6", 3000));
        close(spending.this_month(), 0.004);
        Meter::new(spending.clone(), "claude-opus-5-6", 3000).cancel();
        close(spending.this_month(), 0.004);
        let mut meter = Meter::new(spending.clone(), "claude-opus-5-6", 3000);
        meter.started(
            "claude-opus-5-6",
            json!({"input_tokens": 0, "output_tokens": 1}),
        );
        meter.received(&"a".repeat(300));
        drop(meter);
        close(spending.this_month(), 0.006);
    }

    #[test]
    fn survives_restart_and_enforces_limit() {
        let dir = std::env::temp_dir().join(format!("luna-utrata-{}", std::process::id()));
        let path = dir.join("utrata.json");
        Spending::open(path.clone()).unwrap().add(1.5);
        let spending = Spending::open(path.clone()).unwrap();
        spending.add(0.75);
        close(Spending::open(path.clone()).unwrap().this_month(), 2.25);
        assert!(spending.is_over(2.0) && !spending.is_over(5.0) && !spending.is_over(0.0));
        assert!(spending.sentence(5.0).contains("2,25"));
        // Poškozený soubor se nesmí tiše vynulovat.
        fs::write(&path, "{").unwrap();
        assert!(Spending::open(path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
