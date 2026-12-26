//! Názvy a připnutí rozhovorů. Název vymyslí místní model podle obsahu, uživatel ho může změnit.

use std::sync::Mutex;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::{NAME, Talk, exchanges, find, read, talks};
use crate::{db::Db, feed::Entry, router::Router};

/// Seznam v databázi, viz [`Db::load`].
pub const LIST: &str = "popisky_rozhovoru";
/// Kolik otázek stačí k tomu, aby bylo jasné, o čem rozhovor je.
const ENOUGH: usize = 2;
/// Kolik otázek od začátku a od konce model dostane.
const SHOWN: usize = 5;
/// Seznam mění okno, telefon i práce na pozadí.
static CHANGING: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Label {
    /// Viz [`Talk::id`].
    id: i64,
    #[serde(default)]
    nazev: Option<String>,
    /// Název si zvolil uživatel, model ho nemění.
    #[serde(default)]
    vlastni: bool,
    #[serde(default)]
    pripnuto: bool,
    /// Kolik vět rozhovor měl, když ho model naposledy pojmenoval nebo to zkusil.
    #[serde(default)]
    vet: usize,
}

fn change(db: &Db, id: i64, edit: impl FnOnce(&mut Label)) -> Result<()> {
    let _alone = CHANGING.lock().unwrap();
    let mut all: Vec<Label> = db.load(LIST)?;
    let at = all.iter().position(|l| l.id == id).unwrap_or_else(|| {
        all.push(Label {
            id,
            ..Label::default()
        });
        all.len() - 1
    });
    edit(&mut all[at]);
    db.save(LIST, &all)
}

/// Vlastní název. S prázdným se vrátí ten od Luny.
pub fn rename(db: &Db, talk: &Talk, name: &str) -> Result<()> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(NAME).collect();
    change(db, talk.id(), |label| {
        label.vlastni = !name.is_empty();
        label.nazev = label.vlastni.then_some(name);
        label.vet = 0;
    })
}

pub fn pin(db: &Db, talk: &Talk, on: bool) -> Result<()> {
    change(db, talk.id(), |label| label.pripnuto = on)
}

/// Doplní k rozhovorům, co o nich seznam ví.
pub(super) fn apply(db: &Db, talks: &mut [Talk]) -> Result<()> {
    for label in db.load::<Label>(LIST)? {
        let Some(talk) = talks.iter_mut().find(|t| t.id() == label.id) else {
            continue;
        };
        talk.pinned = label.pripnuto;
        if let Some(name) = label.nazev {
            talk.name = name;
        }
    }
    Ok(())
}

/// Popisek smazaného rozhovoru by prozradil, o čem byl.
pub(super) fn keep_only(db: &Db, stays: impl Fn(i64) -> bool) -> Result<()> {
    let _alone = CHANGING.lock().unwrap();
    let mut all: Vec<Label> = db.load(LIST)?;
    let before = all.len();
    all.retain(|l| stays(l.id));
    if all.len() < before {
        db.save(LIST, &all)?;
    }
    Ok(())
}

/// Nejnovější rozhovor, kterému by název pomohl. Dlouhý se po čase pojmenuje znovu.
fn waiting(db: &Db) -> Result<Option<Talk>> {
    let labels: Vec<Label> = db.load(LIST)?;
    let waits = |talk: &Talk| {
        let label = labels.iter().find(|l| l.id == talk.id());
        // Jedna krátká věta je sama nejlepším názvem.
        let vague = talk.said >= ENOUGH || talk.name.ends_with('…');
        vague && label.is_none_or(|l| !l.vlastni && talk.said >= 3 * l.vet)
    };
    Ok(talks(db, "")?.into_iter().find(waits))
}

/// Co z rozhovoru model uvidí: začátek a konec, dlouhé odpovědi jen kouskem.
fn extract(entries: &[Entry]) -> String {
    let all = exchanges(entries, usize::MAX);
    let cut = |text: &str, most: usize| text.chars().take(most).collect::<String>();
    let middle = SHOWN..all.len().saturating_sub(SHOWN);
    all.iter()
        .enumerate()
        .filter(|(i, _)| !middle.contains(i))
        .map(|(_, (asked, said))| format!("- {}\n  {}\n", cut(asked, 200), cut(said, 160)))
        .collect()
}

/// „„Výlet do Itálie autem.““ → „Výlet do Itálie autem“
pub(super) fn tidy(answer: &str) -> Option<String> {
    let name = answer.lines().next()?.trim();
    let name = name.trim_matches(|c: char| c.is_whitespace() || "„“\"'.:*#".contains(c));
    let mut letters = name.chars();
    let first = letters.next().filter(|c| c.is_alphanumeric())?;
    let name: String = first.to_uppercase().chain(letters).collect();
    (3..=NAME).contains(&name.chars().count()).then_some(name)
}

/// Pojmenuje jeden rozhovor. Vrátí, jestli bylo co dělat.
pub async fn name_next(db: &Db, router: &Router) -> Result<bool> {
    if db.is_anonymous() || !db.store().get().zaznam {
        return Ok(false);
    }
    let Some(talk) = waiting(db)? else {
        return Ok(false);
    };
    let Some(answer) = router.name_talk(&extract(&read(db, &talk)?)).await else {
        return Ok(false);
    };
    // Mezitím ho uživatel mohl smazat, přejmenovat nebo zapnout anonymní režim.
    if db.is_anonymous() || find(db, talk.id()).is_err() {
        return Ok(false);
    }
    change(db, talk.id(), |label| {
        if !label.vlastni {
            label.vet = talk.said;
            label.nazev = tidy(&answer).or(label.nazev.take());
        }
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{history::forget, settings::Store};

    fn sample() -> Db {
        let db = Db::in_memory(Store::in_memory());
        for (minute, kind, text) in [
            (0, "uživatel", "kolik je hodin"),
            (0, "Luna", "Je devět."),
            (100, "uživatel", "chci jet v létě k moři"),
            (100, "Luna", "Kam byste chtěl?"),
            (101, "uživatel", "třeba do Itálie, autem"),
            (101, "Luna", "Do Benátek je to osm hodin."),
        ] {
            db.record_at(1_700_000_000 + minute * 60, kind, text);
        }
        db
    }

    #[tokio::test]
    async fn talk_is_named_by_what_it_is_about() {
        let db = sample();
        let store = Store::in_memory();
        let port = crate::router::tests::fake_talker("", "„výlet k moři do Itálie.“");
        let router = Router::connected(store, port);
        assert!(name_next(&db, &router).await.unwrap());
        // Krátkému povelu název nechá a hotový nezkouší znovu.
        assert!(!name_next(&db, &router).await.unwrap());
        let names = |db: &Db| {
            let all = talks(db, "").unwrap();
            all.into_iter().map(|t| t.name).collect::<Vec<_>>()
        };
        assert_eq!(names(&db), ["Výlet k moři do Itálie", "Kolik je hodin"]);

        let talk = talks(&db, "").unwrap().remove(0);
        rename(&db, &talk, "  Dovolená\n 2027 ").unwrap();
        assert_eq!(names(&db)[0], "Dovolená 2027");
        assert!(!name_next(&db, &router).await.unwrap());
        rename(&db, &talk, " ").unwrap();
        assert_eq!(names(&db)[0], "Chci jet v létě k moři");
        assert!(name_next(&db, &router).await.unwrap());

        // S rozhovorem zmizí i to, jak se jmenoval.
        forget(&db, &talk).unwrap();
        assert!(db.load::<Label>(LIST).unwrap().is_empty());
    }

    #[tokio::test]
    async fn anonymous_talk_is_never_named() {
        let db = sample();
        db.store().set_anonymous(true);
        let router = Router::connected(
            Store::in_memory(),
            crate::router::tests::fake_talker("", "Výlet"),
        );
        assert!(!name_next(&db, &router).await.unwrap());
        assert!(db.load::<Label>(LIST).unwrap().is_empty());
    }

    #[test]
    fn only_a_usable_name_is_taken() {
        assert_eq!(
            tidy("\"oprava kotle\"\nDalší").as_deref(),
            Some("Oprava kotle")
        );
        for bad in ["", "…", "ok", &"slovo ".repeat(20)] {
            assert_eq!(tidy(bad), None, "{bad}");
        }
    }
}
