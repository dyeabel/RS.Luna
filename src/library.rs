//! Hledání v dokumentech podle smyslu: „kolik platím za bydlení“ najde nájemní smlouvu.
//!
//! Malý model běží jen v procesoru a z každého kusu textu udělá otisk významu. Ukládají se
//! otisky a cesty k souborům, text ne: ten se při otázce přečte znovu ze souboru. Nic z toho
//! počítač neopustí.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use rusqlite::params;

use crate::{
    attached::Attached,
    db::Db,
    document::{self, Document},
    matcher::normalize,
    router::Router,
    scan,
    settings::Settings,
    sight,
};

const KINDS: &[&str] = &[
    "pdf", "docx", "odt", "pptx", "odp", "xlsx", "xls", "ods", "txt", "md", "csv",
];
const LARGEST: u64 = 20 * 1024 * 1024;
const FILES: usize = 5000;
/// Kus textu, který má jeden otisk.
const PASSAGE: usize = 1200;
/// Z dlouhého dokumentu stačí začátek.
const PASSAGES: usize = 40;
/// Jak dlouho smí jedno kolo na pozadí trvat, zbytek dodělá další.
const ROUND: Duration = Duration::from_secs(120);

pub fn is_on(settings: &Settings) -> bool {
    !settings.hledani_model.is_empty() && !settings.dokumenty_slozka.is_empty()
}

/// „Najdi v dokumentech, kolik platím za nájem“, „v kterém souboru je záruka na pračku“.
/// Vrátí, co se hledá.
pub fn wanted(text: &str) -> Option<String> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let is = |i: usize, any: &[&str]| words.get(i).is_some_and(|w| any.contains(&w.as_str()));
    let many = [
        "dokumentech",
        "papirech",
        "souborech",
        "dokumenti",
        "papiri",
    ];
    let one = [
        "dokumentu",
        "souboru",
        "papiru",
        "dokument",
        "soubor",
        "papir",
    ];
    // „V tom dokumentu“ je ten, o kterém je řeč, a Dokumenty Google jsou aplikace.
    let (from, to) = (0..words.len()).find_map(|i| {
        let within = is(
            i,
            &["v", "ve", "z", "ze", "mezi", "mimi", "projdi", "prohledej"],
        );
        let mine = usize::from(is(i + 1, &["mich", "mimi", "moje", "nasich"]));
        if within && is(i + 1 + mine, &many) && !is(i + 2 + mine, &["google"]) {
            return Some((i, i + 2 + mine));
        }
        let which = is(i, &["kterem", "jakem", "kteri", "jaki"]) && is(i + 1, &one);
        let find = is(i, &["najdi", "vihledej", "hledej"]);
        let me = usize::from(is(i + 1, &["mi"]));
        let about = is(
            i + 2 + me,
            &["o", "s", "se", "kde", "ve", "na", "k", "ohledne"],
        );
        (which && i <= 2 || find && is(i + 1 + me, &one[3..]) && about)
            .then_some((i, i + 2 + if find { me } else { 0 }))
    })?;
    let polite = [
        "luno", "luna", "prosim", "najdi", "vihledej", "hledej", "mi", "v", "ve",
    ];
    let rest: Vec<&str> = (0..raw.len())
        .filter(|i| !(from..to).contains(i))
        .skip_while(|i| is(*i, &polite))
        .map(|i| raw[i])
        .collect();
    let rest = rest.join(" ");
    let rest = rest.trim_matches([',', '.', '?', '!', ' ']);
    (rest.chars().count() > 2).then(|| rest.into())
}

struct Paper {
    path: PathBuf,
    changed: i64,
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}

/// Dokumenty ve složce i podsložkách.
fn papers(folder: &Path) -> Result<Vec<Paper>> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    let mut first = true;
    while let Some(folder) = folders.pop() {
        let inside = match std::fs::read_dir(&folder) {
            Ok(inside) => inside,
            // Nedostupná složka nesmí vypadat jako prázdná, otisky by se zahodily.
            Err(e) if first => {
                return Err(e).context(
                    crate::reply::Text(
                        "složku s dokumenty nejde přečíst",
                        "the folder with documents cannot be read",
                    )
                    .now(),
                );
            }
            Err(_) => continue,
        };
        first = false;
        for entry in inside.flatten() {
            let path = entry.path();
            let title = name(&path);
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // Odkaz by mohl vést ven ze složky nebo dokola.
            if title.starts_with(['.', '~', '$']) || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if !["node_modules", "target"].contains(&title.as_str()) {
                    folders.push(path);
                }
                continue;
            }
            let end = title.rsplit('.').next().unwrap_or_default().to_lowercase();
            let Ok(about) = entry.metadata() else {
                continue;
            };
            if !KINDS.contains(&end.as_str()) || about.len() > LARGEST {
                continue;
            }
            let changed = about.modified().ok();
            let changed = changed.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            found.push(Paper {
                path,
                changed: changed.map_or(0, |t| t.as_millis() as i64),
            });
            if found.len() == FILES {
                crate::note!(
                    "Dokumentů je víc než {FILES}, hledám jen v části.";
                    "There are more than {FILES} documents, I search only some of them."
                );
                return Ok(found);
            }
        }
    }
    Ok(found)
}

/// Rozdělí text na kusy, nejradši na konci odstavce nebo věty.
fn passages(text: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() && all.len() < PASSAGES {
        let end = rest
            .char_indices()
            .nth(PASSAGE)
            .map_or(rest.len(), |(i, _)| i);
        let piece = &rest[..end];
        let cut = if end == rest.len() {
            end
        } else {
            ["\n\n", "\n", ". ", " "]
                .iter()
                .find_map(|s| {
                    piece
                        .rfind(s)
                        .filter(|at| *at > end / 2)
                        .map(|at| at + s.len())
                })
                .unwrap_or(end)
        };
        all.push(rest[..cut].trim().to_string());
        rest = rest[cut..].trim_start();
    }
    all
}

/// Otisk zmenšený na bajty. Na podobnost to stačí a zabere čtvrtinu.
fn small(vector: &[f32]) -> Vec<u8> {
    let top = vector.iter().fold(1e-9_f32, |m, x| m.max(x.abs()));
    vector
        .iter()
        .map(|x| (x / top * 127.0).round() as i8 as u8)
        .collect()
}

fn likeness(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let (mut both, mut left, mut right) = (0_i64, 0_i64, 0_i64);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (i64::from(*a as i8), i64::from(*b as i8));
        both += a * b;
        left += a * a;
        right += b * b;
    }
    both as f32 / ((left as f32).sqrt() * (right as f32).sqrt()).max(1e-9)
}

// jen česky: zadání modelu
const ONLY_FILES: &str =
    "Odpověz jen podle těch souborů a řekni, ve kterém to je. Když to v nich není, řekni to.";

/// Projde složku a doplní otisky nových a změněných dokumentů. Vrátí, kolik jich zbývá.
pub async fn refresh(db: &Db, router: &Router) -> Result<usize> {
    let settings = db.store().get();
    ensure!(
        is_on(&settings),
        crate::reply::Text(
            "hledání v dokumentech je vypnuté",
            "searching in documents is off"
        )
        .now()
    );
    let folder = PathBuf::from(&settings.dokumenty_slozka);
    let found = crate::reply::spawn_blocking(move || papers(&folder)).await??;
    let known: HashMap<String, i64> = {
        let db = db.lock();
        let mut rows = db.prepare("SELECT path, changed FROM papers")?;
        let rows = rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let key = |p: &Paper| p.path.to_string_lossy().to_string();
    let here: std::collections::HashSet<String> = found.iter().map(key).collect();
    for gone in known.keys().filter(|k| !here.contains(*k)) {
        forget(db, gone)?;
    }
    let reads_scans = !settings.cteni_model.is_empty();
    let mut fresh: Vec<Paper> = found
        .into_iter()
        .filter(|p| match known.get(&key(p)) {
            Some(at) if *at == p.changed => false,
            // Sken zatím jen podle názvu, přečte se, až bude karta volná.
            Some(at) if *at == -p.changed => reads_scans && router.is_resting(),
            _ => true,
        })
        .collect();
    if fresh.is_empty() {
        return Ok(0);
    }
    // Nejnovější dokumenty se hledají nejčastěji.
    fresh.sort_by_key(|p| std::cmp::Reverse(p.changed));
    let mut model = router.meaning().await?;
    let start = Instant::now();
    let all = fresh.len();
    for (at, paper) in fresh.iter().enumerate() {
        if start.elapsed() > ROUND {
            return Ok(all - at);
        }
        let path = paper.path.clone();
        let read = crate::reply::spawn_blocking(move || read(&path)).await;
        // Poškozený soubor se najde aspoň podle názvu.
        let read = read.ok().and_then(Result::ok).unwrap_or_default();
        let is_scan = read.text.trim().is_empty() && !read.pages.is_empty();
        let (text, changed) = if !is_scan {
            (read.text, paper.changed)
        } else if reads_scans && router.is_resting() {
            (from_scan(router, &read.pages).await, paper.changed)
        } else {
            (String::new(), -paper.changed)
        };
        let title = name(&paper.path);
        let mut parts = passages(&text);
        if parts.is_empty() {
            parts.push(String::new());
        }
        let asked: Vec<String> = parts
            .iter()
            .map(|p| format!("title: {title} | text: {p}"))
            .collect();
        let mut vectors = Vec::new();
        for some in asked.chunks(8) {
            vectors.extend(model.vectors(some).await?);
        }
        let path = key(paper);
        forget(db, &path)?;
        let db = db.lock();
        let change = db.unchecked_transaction()?;
        for (at, vector) in vectors.iter().enumerate() {
            change.execute(
                "INSERT INTO passages(path, at, vector) VALUES (?1, ?2, ?3)",
                params![path, at as i64, small(vector)],
            )?;
        }
        change.execute(
            "INSERT OR REPLACE INTO papers(path, changed) VALUES (?1, ?2)",
            params![path, changed],
        )?;
        change.commit()?;
    }
    Ok(0)
}

fn forget(db: &Db, path: &str) -> Result<()> {
    let db = db.lock();
    db.execute("DELETE FROM passages WHERE path = ?1", [path])?;
    db.execute("DELETE FROM papers WHERE path = ?1", [path])?;
    Ok(())
}

fn read(path: &Path) -> Result<Document> {
    document::read(&name(path), &std::fs::read(path)?)
}

async fn from_scan(router: &Router, pages: &[Vec<u8>]) -> String {
    let pages: Vec<_> = pages
        .iter()
        .map(|p| sight::data_url("image/png", p))
        .collect();
    scan::read(router, &pages).await.unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: String,
    /// Kolikátý kus dokumentu se otázce podobá nejvíc.
    pub at: usize,
    pub likeness: f32,
}

/// Nejpodobnější dokumenty, každý jednou.
pub async fn search(db: &Db, router: &Router, query: &str, most: usize) -> Result<Vec<Found>> {
    let mut model = router.meaning().await?;
    let asked = format!("task: search result | query: {query}");
    let asked = model.vectors(&[asked]).await?;
    let asked = small(asked.first().context(
        crate::reply::Text("model nevrátil otisk", "the model returned no embedding").now(),
    )?);
    let mut best: HashMap<String, Found> = HashMap::new();
    {
        let db = db.lock();
        let mut rows = db.prepare("SELECT path, at, vector FROM passages")?;
        let mut rows = rows.query([])?;
        while let Some(row) = rows.next()? {
            let found = Found {
                path: row.get(0)?,
                at: row.get::<_, i64>(1)? as usize,
                likeness: likeness(&asked, row.get_ref(2)?.as_blob()?),
            };
            let old = best.get(&found.path);
            if old.is_none_or(|o| o.likeness < found.likeness) {
                best.insert(found.path.clone(), found);
            }
        }
    }
    let mut best: Vec<Found> = best.into_values().collect();
    best.sort_by(|a, b| b.likeness.total_cmp(&a.likeness));
    best.truncate(most);
    Ok(best)
}

/// Odpoví na otázku z dokumentů. Druhá hodnota je poznámka do záznamu, bez obsahu.
pub async fn answer(db: &Db, router: &Router, query: &str) -> Result<String> {
    let found = search(db, router, query, 3).await?;
    if found.is_empty() {
        let any = refresh(db, router).await? == 0;
        return Ok(if any {
            crate::reply::Text(
                "Ve složce s dokumenty nic nemám.",
                "I have nothing in the documents folder.",
            )
            .now()
        } else {
            crate::reply::Text(
                "Dokumenty si teprve procházím, zkuste to za chvíli.",
                "I am still going through the documents, try again in a moment.",
            )
            .now()
        }
        .into());
    }
    let mut text = String::new();
    for one in &found {
        let path = PathBuf::from(&one.path);
        let read = crate::reply::spawn_blocking(move || read(&path));
        let Ok(Ok(read)) = read.await else {
            continue;
        };
        let inside = if read.text.trim().is_empty() && !read.pages.is_empty() {
            from_scan(router, &read.pages).await
        } else {
            let parts = passages(&read.text);
            let from = one.at.saturating_sub(1).min(parts.len());
            parts[from..parts.len().min(one.at + 2)].join("\n")
        };
        let title = name(Path::new(&one.path));
        let inside: String = inside.chars().take(3 * PASSAGE).collect();
        text += &format!("Soubor „{title}“:\n{inside}\n\n");
    }
    let names: Vec<String> = found.iter().map(|f| name(Path::new(&f.path))).collect();
    let others = match &names[1..] {
        [] => String::new(),
        more => crate::say!(
            " Podobné jsou ještě {}.",
            " Similar ones are {}.",
            more.join(crate::reply::Text(" a ", " and ").now())
        ),
    };
    router.wake();
    let asked = format!("{query}\n({ONLY_FILES})");
    let attached = Attached {
        text,
        ..Attached::default()
    };
    Ok(match attached.answer(router, &asked).await {
        Ok(said) => said,
        Err(_) => crate::say!(
            "Nejblíž je soubor {}.{others}",
            "The closest one is the file {}.{others}",
            names[0]
        ),
    })
}

/// Práce na pozadí: ať je hotová dřív, než se uživatel zeptá.
pub struct Upkeep {
    next: Instant,
    working: Option<tokio::task::JoinHandle<Result<usize>>>,
}

impl Default for Upkeep {
    fn default() -> Self {
        Self {
            next: Instant::now() + Duration::from_secs(180),
            working: None,
        }
    }
}

impl Upkeep {
    /// `quiet`: Luna nic nedělá a neběží hra.
    pub async fn tick(&mut self, db: &Db, router: &Router, quiet: bool) {
        if let Some(done) = self.working.take_if(|w| w.is_finished()) {
            let wait = match done.await {
                Ok(Ok(0)) => 30 * 60,
                Ok(Ok(_)) => 30,
                Ok(Err(e)) => {
                    crate::problem!("hledání podle významu: {e:#}"; "search by meaning: {e:#}");
                    60 * 60
                }
                Err(_) => 60 * 60,
            };
            self.next = Instant::now() + Duration::from_secs(wait);
        }
        let settings = db.store().get();
        let on = crate::recollect::is_on(&settings);
        if quiet && self.working.is_none() && self.next <= Instant::now() && on {
            let (db, router) = (db.clone(), router.clone());
            self.working = Some(crate::reply::spawn(async move {
                // Nedostupná složka s dokumenty nesmí zastavit záznam rozhovorů.
                let talks = crate::recollect::refresh(&db, &router).await;
                let left = if is_on(&settings) {
                    refresh(&db, &router).await?
                } else {
                    0
                };
                Ok(left.max(usize::from(!talks?)))
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_for_documents_is_recognised() {
        for (text, query) in [
            (
                "Najdi v dokumentech, kolik platím za nájem.",
                "kolik platím za nájem",
            ),
            (
                "Luno, kolik platím za nájem v mých dokumentech?",
                "kolik platím za nájem",
            ),
            (
                "V kterém souboru je záruka na pračku?",
                "je záruka na pračku",
            ),
            ("Najdi mi dokument o pojištění auta", "o pojištění auta"),
        ] {
            assert_eq!(wanted(text).as_deref(), Some(query), "{text}");
        }
        for text in [
            "Co je v tom dokumentu?",
            "Otevři dokumenty",
            "Najdi soubor faktura.pdf",
            "Najdi v dokumentech Google rozpočet",
            "Kolik je hodin?",
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
    }

    #[test]
    fn long_text_is_cut_between_sentences() {
        let text = "Tohle je věta o ničem. ".repeat(200);
        let parts = passages(&text);
        assert!(parts.len() > 3 && parts.iter().all(|p| p.chars().count() <= PASSAGE));
        assert!(parts.iter().all(|p| p.ends_with('.')));
        assert!(passages("  ").is_empty());
    }

    #[test]
    fn small_print_keeps_the_likeness() {
        let (a, b, c) = ([0.1, -0.2, 0.3], [0.2, -0.4, 0.6], [-0.1, 0.2, -0.3]);
        assert!(likeness(&small(&a), &small(&b)) > 0.99);
        assert!(likeness(&small(&a), &small(&c)) < -0.99);
        assert_eq!(likeness(&small(&a), &[1]), 0.0);
    }

    #[test]
    fn only_documents_in_the_folder_are_listed() {
        let folder = std::env::temp_dir().join(format!("luna-papiry-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("dum")).unwrap();
        for file in ["dum/najem.txt", "foto.jpg", "~$rozepsane.docx", "heslo.exe"] {
            std::fs::write(folder.join(file), "x").unwrap();
        }
        let found: Vec<_> = papers(&folder).unwrap();
        let found: Vec<_> = found.iter().map(|p| name(&p.path)).collect();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, ["najem.txt"]);
        assert!(papers(&folder).is_err());
    }
}
