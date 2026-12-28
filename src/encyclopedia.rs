//! Ověřování faktů ve Wikipedii. Místní model si čísla a jména vymýšlí: hroch podle něj váží
//! sto kilo a jí ryby. Na otázku s konkrétní odpovědí proto najde článek a odpoví z něj.
//!
//! Ven jde jen název článku a nejvýš jedno hledané slovo, nikdy celá věta. Otázky na
//! uživatele se nehledají vůbec a v anonymním režimu se nehledá nic.

use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::matcher::normalize;

const API: &str = "https://cs.wikipedia.org/w/api.php";
const TIMEOUT: Duration = Duration::from_secs(6);
/// Kolik znaků článku model dostane. Víc by jen zdržovalo.
const TEXT: usize = 6000;
/// Úvod článku dostane vždycky.
const OPENING: usize = 1200;

/// Kde odpověď hledat.
#[derive(Debug, Clone, PartialEq)]
pub struct Topic {
    pub title: String,
    pub words: Vec<String>,
}

impl Topic {
    /// Tak, jak ho napsal místní model, viz `model/clanek.txt`.
    pub fn read(text: &str) -> Option<Self> {
        let line = |start: &str| text.lines().find_map(|l| l.trim().strip_prefix(start));
        let title = line("článek:")?.trim().trim_matches(['„', '“', '"']); // jen česky: odpověď a zadání modelu
        let sane = (2..=80).contains(&title.chars().count());
        sane.then(|| Self {
            title: title.into(),
            words: line("slova:")
                .unwrap_or_default()
                .split(',')
                .map(|w| w.trim().to_string())
                .filter(|w| !w.is_empty())
                .collect(),
        })
    }
}

/// Část článku, ze které se odpovídá.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub title: String,
    pub text: String,
}

/// Má smysl otázku ověřovat? Zbytek rozhodne místní model.
pub fn is_factual(text: &str) -> bool {
    let words = normalize(text);
    let mine = [
        "ja", "me", "mi", "mne", "muj", "moje", "moji", "mou", "mam", "jsem", "nas", "nase",
        "mame", "jsme", "ti", "tvuj", "tvoje", "umis", "jsi", "mas", "luno",
    ];
    // „Řekni mi, kolik váží hroch“ je otázka na hrocha, ne na uživatele.
    let polite = [
        "luno", "luna", "hele", "a", "prosim", "te", "rekni", "povez", "zjisti", "vis", "nevis",
        "mi",
    ];
    let start = words.iter().position(|w| !polite.contains(&w.as_str()));
    let words = &words[start.unwrap_or(0)..];
    let question = crate::guard::is_question(text) || crate::guard::is_question(&words.join(" "));
    question
        && (2..=20).contains(&words.len())
        && !words.iter().skip(1).any(|w| mine.contains(&w.as_str()))
}

async fn ask(http: &reqwest::Client, query: &[(&str, &str)]) -> Result<Value> {
    let mut all = vec![
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
    ];
    all.extend_from_slice(query);
    let url = reqwest::Url::parse_with_params(API, &all)?;
    let answer =
        http.get(url).send().await.context(
            crate::reply::Text("Wikipedie neodpovídá", "Wikipedia is not responding").now(),
        )?;
    Ok(answer.error_for_status()?.json().await?)
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(TIMEOUT)
        .user_agent("Luna/0.1 (personal voice assistant)")
        .build()?)
}

/// Stránka i s tabulkou údajů.
async fn page(http: &reqwest::Client, title: &str) -> Result<Value> {
    let mut found = ask(
        http,
        &[
            ("titles", title),
            ("redirects", "1"),
            ("prop", "extracts|revisions|pageprops"),
            ("explaintext", "1"),
            ("rvprop", "content"),
            ("rvslots", "main"),
            ("rvsection", "0"),
            ("ppprop", "disambiguation"),
        ],
    )
    .await?;
    Ok(found["query"]["pages"][0].take())
}

/// Najde článek a vybere z něj, co se otázky týká. `None`: takový článek není.
pub async fn find(topic: &Topic) -> Result<Option<Page>> {
    let http = client()?;
    let exact = page(&http, &topic.title).await?;
    // Rozcestník ani chybějící stránka odpověď nemají, najde se nejbližší článek.
    if exact["missing"].as_bool() != Some(true) && exact["pageprops"].is_null() {
        return Ok(read(&exact, topic));
    }
    nearest(&http, &topic.title, topic, None).await
}

/// Další článek o tomtéž, když v `seen` odpověď není. „Gepard“ je jen krátké heslo o rodu,
/// rychlost je až v článku „Gepard štíhlý“.
pub async fn find_other(topic: &Topic, seen: &Page) -> Result<Option<Page>> {
    let word = topic.words.iter().flat_map(|w| w.split_whitespace()).next();
    let word = word.unwrap_or_default();
    let query = format!("{} {word}", topic.title);
    nearest(&client()?, query.trim(), topic, Some(&seen.title)).await
}

async fn nearest(
    http: &reqwest::Client,
    query: &str,
    topic: &Topic,
    seen: Option<&str>,
) -> Result<Option<Page>> {
    let found = ask(
        http,
        &[("list", "search"), ("srsearch", query), ("srlimit", "5")],
    )
    .await?;
    let wanted = stems(&topic.title);
    let titles = found["query"]["search"].as_array().into_iter().flatten();
    // Článek, který s hledaným nemá společné ani slovo, jen něco cituje.
    let near = titles
        .filter_map(|s| s["title"].as_str())
        .filter(|t| Some(*t) != seen)
        .find(|t| stems(t).iter().any(|w| wanted.contains(w)));
    match near {
        Some(title) => Ok(read(&page(http, title).await?, topic)),
        None => Ok(None),
    }
}

fn stems(text: &str) -> Vec<String> {
    normalize(text)
        .iter()
        .filter(|w| w.chars().count() > 2)
        .map(|w| w.chars().take(5).collect())
        .collect()
}

fn read(page: &Value, topic: &Topic) -> Option<Page> {
    let title = page["title"].as_str()?;
    let text = page["extract"].as_str().unwrap_or_default();
    let wiki = page["revisions"][0]["slots"]["main"]["content"].as_str();
    let text = pick(text, &facts(wiki.unwrap_or_default()), topic);
    (text.chars().count() > 80).then(|| Page {
        title: title.into(),
        text,
    })
}

/// Údaje z tabulky vpravo nahoře: „hmotnost = 1500 kg“. V textu článku často chybí.
fn facts(wiki: &str) -> Vec<String> {
    wiki.lines()
        .filter_map(|l| l.trim().strip_prefix('|')?.split_once('='))
        .map(|(name, value)| (name.trim(), plain(value)))
        .filter(|(name, value)| {
            !name.is_empty() && (1..=200).contains(&value.chars().count()) && !name.contains("obr")
        })
        .map(|(name, value)| format!("{name}: {value}"))
        .take(60)
        .collect()
}

/// Text bez odkazů, poznámek a šablon.
fn plain(wiki: &str) -> String {
    let mut text = wiki.to_string();
    for (start, end) in [("<ref", "</ref>"), ("<!--", "-->")] {
        while let Some(from) = text.find(start) {
            let own = text[from..].find("/>").filter(|_| start == "<ref");
            let to = text[from..].find(end).map(|t| t + end.len());
            let to = match (own.map(|o| o + 2), to) {
                (Some(o), Some(t)) => o.min(t),
                (Some(o), None) => o,
                (None, Some(t)) => t,
                (None, None) => text.len() - from,
            };
            text.replace_range(from..from + to, " ");
        }
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(from) = rest.find("[[") {
        out += &rest[..from];
        let Some(to) = rest[from..].find("]]") else {
            break;
        };
        let link = &rest[from + 2..from + to];
        out += link.rsplit('|').next().unwrap_or(link);
        rest = &rest[from + to + 2..];
    }
    out += rest;
    let out = out
        .replace("&nbsp;", " ")
        .replace("<br />", ", ")
        .replace("<br>", ", ")
        .replace("'''", "")
        .replace("{{", "")
        .replace("}}", "")
        .replace('|', " ");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Úvod, údaje z tabulky a odstavce, ve kterých jsou hledaná slova.
fn pick(text: &str, facts: &[String], topic: &Topic) -> String {
    let wanted: Vec<String> = topic.words.iter().flat_map(|w| stems(w)).collect();
    let score = |line: &str| {
        let line = stems(line);
        let hits = wanted.iter().filter(|w| line.contains(w)).count();
        // Číslo je k hledanému slovu spíš odpověď.
        hits * 2 + usize::from(hits > 0 && line.iter().any(|w| w.chars().all(char::is_numeric)))
    };
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut taken = vec![false; lines.len()];
    let mut long = 0;
    for (i, line) in lines.iter().enumerate() {
        if long >= OPENING || line.starts_with("==") {
            break;
        }
        taken[i] = true;
        long += line.chars().count();
    }
    let facts = facts.join("\n");
    long += facts.chars().count();
    let mut best: Vec<(usize, usize)> = lines
        .iter()
        .enumerate()
        .filter(|(i, l)| !taken[*i] && !l.starts_with("=="))
        .map(|(i, l)| (score(l), i))
        .filter(|(score, _)| *score > 0)
        .collect();
    best.sort_by_key(|(score, i)| (std::cmp::Reverse(*score), *i));
    for (_, i) in best {
        let size = lines[i].chars().count();
        if long + size <= TEXT {
            taken[i] = true;
            long += size;
        }
    }
    let chosen = lines.iter().zip(&taken).filter(|(_, t)| **t);
    let chosen: Vec<&str> = chosen.map(|(l, _)| *l).collect();
    let all = format!("{}\n\nÚdaje:\n{facts}", chosen.join("\n")); // jen česky: odpověď a zadání modelu
    all.chars().take(TEXT + 1500).collect()
}

/// Co místní model v článku našel.
#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    Answer(String),
    /// Článek o tom nic neříká, může to být v příbuzném.
    Silent,
    /// Něco podobného v něm je, ale odpověď to není. Příbuzný článek by to jen zhoršil:
    /// po Karlově mostě přijde na řadu Karlův most v Norimberku.
    Doubtful,
}

/// Je každé číslo z odpovědi v článku nebo v otázce? Jinak si ho model vymyslel.
pub fn is_backed(answer: &str, page: &Page, question: &str) -> bool {
    let numbers = |text: &str| -> Vec<String> {
        let mut out = vec![String::new()];
        let letters: Vec<char> = text.chars().collect();
        for (i, c) in letters.iter().enumerate() {
            // „1 500“ a „1500“ je totéž číslo.
            let inside = matches!(c, ' ' | '\u{a0}' | '\u{202f}')
                && i > 0
                && letters[i - 1].is_ascii_digit()
                && letters[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_digit())
                    .count()
                    == 3;
            if c.is_ascii_digit() {
                out.last_mut().unwrap().push(*c);
            } else if !inside && !out.last().unwrap().is_empty() {
                out.push(String::new());
            }
        }
        out.retain(|n| !n.is_empty());
        out
    };
    let known = numbers(&format!("{} {} {question}", page.title, page.text));
    numbers(answer).iter().all(|n| known.contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_is_read() {
        let topic = Topic::read("článek: Slon africký\nslova: hmotnost, tun").unwrap();
        assert_eq!(topic.title, "Slon africký");
        assert_eq!(topic.words, ["hmotnost", "tun"]);
        assert_eq!(Topic::read("-"), None);
    }

    #[test]
    fn personal_questions_stay_home() {
        for text in [
            "kolik váží hroch",
            "Kdo postavil Karlův most?",
            "Luno, řekni mi prosím, kolik váží hroch",
            "Víš, kdo postavil Karlův most?",
        ] {
            assert!(is_factual(text), "{text}");
        }
        for text in [
            "kdy mám schůzku",
            "Jak se jmenuje moje sestra?",
            "co umíš",
            "Řekni mi vtip",
            "řekni mi, kdy mám schůzku",
            "otevři Discord",
        ] {
            assert!(!is_factual(text), "{text}");
        }
    }

    #[test]
    fn article_is_shortened_to_what_matters() {
        let topic = Topic {
            title: "Hroch".into(),
            words: vec!["hmotnost".into(), "váží".into()],
        };
        let filler = "Tohle je dlouhý odstavec o něčem jiném. ".repeat(300);
        let text = format!("Hroch je savec.\n== Popis ==\n{filler}\nSamec váží 1500 kg.");
        let table = facts(
            "{{Infobox\n| název = Hroch\n| hmotnost = [[tuna|1500 až 3000 kg]]<ref>x</ref>\n}}",
        );
        assert_eq!(table, ["název: Hroch", "hmotnost: 1500 až 3000 kg"]);
        let short = pick(&text, &table, &topic);
        assert!(short.starts_with("Hroch je savec."), "{short}");
        assert!(short.contains("Samec váží") && short.contains("1500 až 3000"));
        assert!(!short.contains("něčem jiném"));
    }

    #[test]
    fn invented_number_is_noticed() {
        let page = Page {
            title: "Hroch".into(),
            text: "Samec váží 1 500 až 3 200 kg.".into(),
        };
        assert!(is_backed("Hroch váží 1500 až 3200 kilogramů.", &page, ""));
        assert!(is_backed("Je to savec.", &page, ""));
        assert!(!is_backed("Hroch váží 200 kilogramů.", &page, ""));
    }
}
