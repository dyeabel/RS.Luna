//! Hledání v záznamu a v paměti podle významu: „co jsme řešili s tím autem“ najde i servis.
//!
//! Otisky vět leží v zašifrované databázi vedle vět samotných a mizí s nimi.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};

use crate::{
    db::{self, Db, Entry},
    guard,
    matcher::normalize,
    router::{Meaning, Router},
    settings::Settings,
};

/// Kolik nejbližších vět se ještě prověří.
const CLOSEST: usize = 12;
/// Pod touto podobností už věta s tématem nesouvisí, i nesouvisející se trochu podobají.
const LOOSE: f32 = 0.08;
/// Od téhle podobnosti stačí i bez kontroly místním modelem.
const SURE: f32 = 0.2;
/// A tahle věta se tématu týká, i kdyby si model myslel opak.
const CERTAIN: f32 = 0.35;
/// Kolik nových vět se stihne připravit, až když se uživatel ptá.
const FRESH: usize = 48;
const ROUND: Duration = Duration::from_secs(120);

/// Běžná témata. Všechny krátké dotazy mají v otisku něco společného a to by jinak
/// přebilo, čím se liší.
// jen česky: témata pro model
const COMMON: &[&str] = &[
    "jídlo",
    "práce",
    "zdraví",
    "počítač",
    "rodina",
    "peníze",
    "cestování",
    "dům",
    "sport",
    "počasí",
    "hudba",
    "škola",
];

/// Čí je otisk.
#[derive(Clone, Copy, PartialEq)]
pub enum Of {
    Talk,
    Fact,
}

impl Of {
    fn id(self) -> &'static str {
        match self {
            Self::Talk => "zaznam",
            Self::Fact => "fakt",
        }
    }
}

pub fn is_on(settings: &Settings) -> bool {
    !settings.hledani_model.is_empty()
}

/// Má věta o čem být? Krátké povely a otázky na minulost by hledání jen zanesly. Delší žádost
/// ale o něčem je: „napiš mi recept na bábovku“.
fn is_worth(text: &str) -> bool {
    let length = normalize(text).len();
    length >= 3 && !db::is_recall(text) && (length > 4 || !guard::is_plain_command(text))
}

/// Připraví otisky nových vět a faktů, nejvýš `most`. Vrátí, jestli je hotovo.
async fn catch_up(db: &Db, model: &mut Meaning, most: usize) -> Result<bool> {
    let start = Instant::now();
    let mut left = most;
    for of in [Of::Fact, Of::Talk] {
        loop {
            // V anonymním režimu nepřibývá nic, ani tohle.
            if db.is_anonymous() || left == 0 || start.elapsed() > ROUND {
                return Ok(false);
            }
            let new = db.without_meaning(of.id(), left.min(16))?;
            if new.is_empty() {
                break;
            }
            left -= new.len();
            let (some, none): (Vec<_>, Vec<_>) = new
                .into_iter()
                .partition(|(_, text)| of == Of::Fact || is_worth(text));
            let asked: Vec<String> = some
                .iter()
                .map(|(_, text)| format!("title: none | text: {text}"))
                .collect();
            let vectors = if asked.is_empty() {
                Vec::new()
            } else {
                model.vectors(&asked).await?
            };
            let done = some.iter().map(|(id, _)| *id).zip(vectors);
            // Prázdný otisk znamená, že se věta hledat nemá.
            let done: Vec<(i64, Vec<u8>)> = done
                .map(|(id, v)| (id, bytes(&v)))
                .chain(none.into_iter().map(|(id, _)| (id, Vec::new())))
                .collect();
            db.set_meanings(of.id(), &done)?;
        }
    }
    Ok(true)
}

/// Práce na pozadí. Vrátí, jestli je hotovo.
pub async fn refresh(db: &Db, router: &Router) -> Result<bool> {
    let waits = |of: Of| anyhow::Ok(!db.without_meaning(of.id(), 1)?.is_empty());
    if db.is_anonymous() || !waits(Of::Talk)? && !waits(Of::Fact)? {
        return Ok(true);
    }
    let mut model = router.meaning().await?;
    catch_up(db, &mut model, usize::MAX).await
}

fn bytes(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    let (parts, _) = bytes.as_chunks::<4>();
    parts.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// Odečte, co mají všechny otisky společné.
fn centred(all: &mut [Vec<f32>]) {
    let Some(size) = all.first().map(Vec::len) else {
        return;
    };
    let mut middle = vec![0.0; size];
    for one in all.iter() {
        for (m, v) in middle.iter_mut().zip(one) {
            *m += v / all.len() as f32;
        }
    }
    for one in all {
        for (v, m) in one.iter_mut().zip(&middle) {
            *v -= m;
        }
    }
}

fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1e-9)
}

/// Čísla vět nejblíž tématu, od nejpodobnější.
fn closest(asked: &[f32], ids: &[i64], mut vectors: Vec<Vec<f32>>) -> Vec<(i64, f32)> {
    // Z pár vět se společný základ poznat nedá.
    if vectors.len() >= 8 {
        centred(&mut vectors);
    }
    let mut all: Vec<(i64, f32)> = ids
        .iter()
        .zip(&vectors)
        .map(|(id, v)| (*id, likeness(asked, v)))
        .filter(|(_, l)| *l >= LOOSE)
        .collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.truncate(CLOSEST);
    all
}

/// Najde věty nebo fakta, které se týkají `topic`, i když ho nejmenují. `range` je doba,
/// o kterou jde.
pub async fn search(
    db: &Db,
    router: &Router,
    of: Of,
    topic: &str,
    range: Option<(i64, i64)>,
) -> Result<Vec<Entry>> {
    let mut model = router.meaning().await?;
    catch_up(db, &mut model, FRESH).await?;
    let asked: Vec<String> = std::iter::once(&topic)
        .chain(COMMON)
        .map(|t| format!("task: search result | query: {t}"))
        .collect();
    let mut asked = model.vectors(&asked).await?;
    // Model otisků už potřeba není a paměť se hodí jinde.
    drop(model);
    centred(&mut asked);
    let asked = asked.first().context(crate::say!(
        "model nevrátil otisk",
        "the model returned no embedding"
    ))?;
    let (ids, vectors): (Vec<i64>, Vec<Vec<f32>>) = db
        .meanings(of.id(), range)?
        .into_iter()
        .map(|(id, v)| (id, floats(&v)))
        .unzip();
    let near = closest(asked, &ids, vectors);
    let mut found = Vec::new();
    for (id, likeness) in near {
        found.extend(db.meant(of.id(), id)?.map(|e| (e, likeness)));
    }
    let lines: Vec<&str> = found.iter().map(|(e, _)| e.text.as_str()).collect();
    let chosen: HashSet<usize> = match router.about(topic, &lines).await {
        Some(chosen) => (0..found.len())
            .filter(|i| found[*i].1 >= CERTAIN)
            .chain(chosen)
            .collect(),
        // Bez kontroly jen to, co je hodně podobné.
        None => (0..found.len()).filter(|i| found[*i].1 >= SURE).collect(),
    };
    let mut found: Vec<Entry> = found
        .into_iter()
        .enumerate()
        .filter(|(i, _)| chosen.contains(i))
        .map(|(_, (e, _))| e)
        .collect();
    found.sort_by_key(|e| std::cmp::Reverse(e.at));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn meanings_disappear_with_their_sentences() {
        let db = Db::in_memory(Store::in_memory());
        let memory = crate::memory::Memory::new(db.clone()).unwrap();
        db.record("uživatel", "objednej mě do servisu na výměnu oleje");
        db.record("Luna", "Dobře.");
        memory.remember("Jezdí octavií", &[]).unwrap();
        let talk = db.without_meaning(Of::Talk.id(), 9).unwrap();
        assert_eq!(talk.len(), 1, "odpovědi Luny se nehledají");
        let fact = db.without_meaning(Of::Fact.id(), 9).unwrap();
        db.set_meanings(Of::Talk.id(), &[(talk[0].0, bytes(&[1.0, 0.0]))])
            .unwrap();
        db.set_meanings(Of::Fact.id(), &[(fact[0].0, bytes(&[0.0, 1.0]))])
            .unwrap();
        assert!(db.without_meaning(Of::Talk.id(), 9).unwrap().is_empty());
        let all = db.meanings(Of::Talk.id(), None).unwrap();
        assert_eq!(floats(&all[0].1), [1.0, 0.0]);
        assert!(db.meanings(Of::Talk.id(), Some((0, 5))).unwrap().is_empty());
        let entry = db.meant(Of::Talk.id(), talk[0].0).unwrap().unwrap();
        assert!(entry.text.contains("servisu"));

        memory.forget("Jezdí octavií").unwrap();
        assert!(db.meanings(Of::Fact.id(), None).unwrap().is_empty());
        db.clear().unwrap();
        assert!(db.meanings(Of::Talk.id(), None).unwrap().is_empty());
    }

    #[test]
    fn only_talk_with_a_topic_is_searched() {
        for (text, worth) in [
            ("kolik stojí nové zimní pneumatiky", true),
            ("co jsme včera řešili s tiskárnou", false),
            ("otevři discord", false),
            ("napiš mi recept na bábovku", true),
            ("ano", false),
        ] {
            assert_eq!(is_worth(text), worth, "{text}");
        }
    }

    #[test]
    fn what_all_have_in_common_does_not_count() {
        // Třetí složka je u všech stejná a přebila by rozdíl.
        let mut all: Vec<Vec<f32>> = (0..10)
            .map(|i| vec![f32::from(i == 3), f32::from(i == 7), 9.0])
            .collect();
        all[0][0] = 0.1;
        let ids: Vec<i64> = (0..10).collect();
        let near = closest(&[1.0, 0.0, 0.0], &ids, all);
        assert_eq!(near[0].0, 3);
        assert!(!near.iter().any(|(id, _)| *id == 7), "{near:?}");
    }

    /// Opravdové modely podle nastavení ve složce LUNA_DATA, jen na vyžádání.
    #[tokio::test]
    #[ignore = "potřebuje místní modely"]
    async fn real_models_recollect() {
        let data = std::path::PathBuf::from(std::env::var("LUNA_DATA").unwrap());
        let store = Store::open(&data.join("nastaveni.toml")).unwrap();
        let router = Router::new(store.clone(), || false);
        let db = Db::in_memory(store);
        let _memory = crate::memory::Memory::new(db.clone()).unwrap();
        let said = include_str!("../mereni/vzpominky.txt");
        let (mut hits, mut wanted, mut wrong) = (0, 0, 0);
        for line in said.lines().filter(|l| !l.contains('\t')) {
            db.record("uživatel", line);
        }
        router.wake();
        while router.phase() != crate::router::Phase::Ready {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        for line in said.lines() {
            let Some((question, right)) = line.split_once('\t') else {
                continue;
            };
            let right: Vec<&str> = right.split('|').filter(|r| !r.is_empty()).collect();
            let start = Instant::now();
            let topic = db.vague_topic(question, crate::clock::Now::local());
            let Some((topic, range)) = topic else {
                println!("{question}: najde se podle slov");
                continue;
            };
            let found = search(&db, &router, Of::Talk, &topic, range).await.unwrap();
            let good = |e: &Entry| right.iter().any(|r| e.text.contains(r));
            let bad: Vec<&str> = found
                .iter()
                .filter(|e| !good(e))
                .map(|e| e.text.as_str())
                .collect();
            let missed: Vec<&&str> = right
                .iter()
                .filter(|r| !found.iter().any(|e| e.text.contains(**r)))
                .collect();
            wanted += right.len();
            hits += right.len() - missed.len();
            wrong += bad.len();
            let took = start.elapsed().as_millis();
            println!("{took} ms „{topic}“ chybí {missed:?} navíc {bad:?}");
        }
        println!("nalezeno {hits}/{wanted}, navíc {wrong}");
        router.stop();
    }
}
