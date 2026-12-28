//! Trvalá paměť: fakta o uživateli v databázi, propojená odkazy.
//!
//! Do rozhovoru se nedává celá. K otázce se vyberou fakta, která s ní sdílejí slova,
//! a k nim fakta propojená. Z „co koupit Petře“ se tak přes „Petra je moje sestra“ dojde
//! i k „sestra má ráda orchideje“.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    clock::Now,
    db::{Db, stems},
    matcher::normalize,
};

const MAX_FACTS: i64 = 5000;
const MAX_LENGTH: usize = 300;
/// Tak malá paměť se dá celá, vybírat z ní by jen něco vynechalo.
const SMALL: usize = 8;
/// Kolik faktů se vybere podle slov a kolik jich k nim přibude přes odkazy.
const MATCHED: usize = 6;
const LINKED: usize = 6;
/// Kolik odkazů dostane nový fakt sám podle společných slov.
const AUTO_LINKS: usize = 4;
/// Kolik přání o svém chování si Luna drží.
const WISHES: usize = 8;
/// Kolik jich ukázat, když se uživatel ptá na celou paměť.
const ALL: usize = 60;

pub struct Memory(Db);

impl Memory {
    pub fn new(db: Db) -> Result<Self> {
        db.lock().execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS facts(
                 id INTEGER PRIMARY KEY, at INTEGER NOT NULL, text TEXT NOT NULL UNIQUE);
             CREATE TABLE IF NOT EXISTS links(
                 a INTEGER NOT NULL REFERENCES facts(id) ON DELETE CASCADE,
                 b INTEGER NOT NULL REFERENCES facts(id) ON DELETE CASCADE,
                 PRIMARY KEY(a, b)) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS links_b ON links(b);
             CREATE VIRTUAL TABLE IF NOT EXISTS fact_words USING fts5(
                 text, content='facts', content_rowid='id',
                 tokenize='unicode61 remove_diacritics 2');
             CREATE TRIGGER IF NOT EXISTS facts_added AFTER INSERT ON facts BEGIN
                 INSERT INTO fact_words(rowid, text) VALUES (new.id, new.text);
             END;
             CREATE TRIGGER IF NOT EXISTS facts_meaning_removed AFTER DELETE ON facts BEGIN
                 DELETE FROM meanings WHERE kind = 'fakt' AND id = old.id;
             END;
             CREATE TRIGGER IF NOT EXISTS facts_removed AFTER DELETE ON facts BEGIN
                 INSERT INTO fact_words(fact_words, rowid, text)
                 VALUES ('delete', old.id, old.text);
             END;
             INSERT INTO fact_words(fact_words, rank) VALUES ('secure-delete', 1);",
        )?;
        {
            // Starší databáze původ faktu neznala.
            let db = db.lock();
            let known = db.prepare("SELECT talk FROM facts LIMIT 0").is_ok();
            if !known {
                db.execute_batch("ALTER TABLE facts ADD COLUMN talk INTEGER NOT NULL DEFAULT 0")?;
            }
        }
        Ok(Self(db))
    }

    /// Převezme paměť z textového souboru starší verze a soubor odloží.
    pub fn import(&self, path: &Path) -> Result<()> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(e)
                    .with_context(|| crate::say!("paměť {}", "memory {}", path.display()));
            }
        };
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            self.remember(line, &[]).with_context(|| {
                crate::say!("převod paměti, „{line}“", "converting memory, “{line}”")
            })?;
        }
        std::fs::rename(path, path.with_extension("prevedeno.txt"))?;
        Ok(())
    }

    /// Všechna fakta, nejstarší první.
    pub fn facts(&self) -> Result<Vec<String>> {
        let db = self.0.lock();
        let mut select = db.prepare_cached("SELECT text FROM facts ORDER BY id")?;
        let rows = select.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Fakta, která si Luna odvodila z rozhovorů sama, nejstarší první.
    pub fn from_talks(&self) -> Result<Vec<String>> {
        let db = self.0.lock();
        let mut select = db.prepare_cached("SELECT text FROM facts WHERE talk > 0 ORDER BY id")?;
        let rows = select.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Uloží fakt z rozhovoru. Co už paměť ví, i jinými slovy, znovu nepřidá.
    pub fn remember_from_talk(&self, fact: &str) -> Result<bool> {
        let own = |text: &str| -> Vec<String> {
            let mut words = stems(text);
            words.retain(|w| !w.contains("uzivat"));
            words
        };
        let words = own(fact);
        let known = self.facts()?.iter().any(|f| {
            let other = own(f);
            let common = words.iter().filter(|w| other.contains(w)).count();
            // Delší fakt může ten nový obsahovat celý.
            common * 3 >= words.len() * 2
        });
        if words.is_empty() || known {
            return Ok(false);
        }
        self.restore_from_talk(fact)?;
        Ok(true)
    }

    /// Uloží fakt mezi ty z rozhovorů bez ohledu na to, co už paměť ví.
    pub fn restore_from_talk(&self, fact: &str) -> Result<()> {
        self.remember(fact, &[])?;
        let fact = fact.split_whitespace().collect::<Vec<_>>().join(" ");
        self.0
            .lock()
            .execute("UPDATE facts SET talk = 1 WHERE text = ?1", [fact])?;
        Ok(())
    }

    /// Uloží přání, jak se má Luna chovat. Novější přání nahradí starší o téže věci.
    pub fn remember_wish(&self, wish: &str) -> Result<bool> {
        let own = |text: &str| -> Vec<String> {
            let mut words: Vec<String> = normalize(text)
                .iter()
                .map(|w| w.chars().take(5).collect())
                .collect();
            words.retain(|w| {
                w.len() > 2
                    && !["uziva", "chce", "abi", "luna", "jarvi", "prist"].contains(&w.as_str())
            });
            words
        };
        let words = own(wish);
        let known = self.wishes()?;
        if words.is_empty() || known.iter().any(|w| own(w) == words) {
            return Ok(false);
        }
        let mut kept = 0;
        for old in known.iter().rev() {
            let replaced = own(old).iter().any(|w| words.contains(w));
            // Zadání modelu nesmí růst donekonečna, nejstarší přání ustoupí.
            if replaced || kept == WISHES - 1 {
                self.forget(old)?;
            } else {
                kept += 1;
            }
        }
        self.remember(wish, &[])?;
        let wish = wish.split_whitespace().collect::<Vec<_>>().join(" ");
        self.0
            .lock()
            .execute("UPDATE facts SET talk = 2 WHERE text = ?1", [wish])?;
        Ok(true)
    }

    /// Jak má Luna mluvit a chovat se, nejstarší první.
    pub fn wishes(&self) -> Result<Vec<String>> {
        let db = self.0.lock();
        let mut select = db.prepare_cached("SELECT text FROM facts WHERE talk = 2 ORDER BY id")?;
        let rows = select.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// „To si nepamatuj“: smaže poslední fakt odvozený z rozhovoru.
    pub fn forget_last_from_talk(&self) -> Result<Option<String>> {
        let Some(last) = self.from_talks()?.pop() else {
            return Ok(None);
        };
        self.forget(&last)?;
        Ok(Some(last))
    }

    /// Zapamatuje si fakt a propojí ho s těmi, se kterými sdílí slova, a s `related`.
    pub fn remember(&self, fact: &str, related: &[String]) -> Result<()> {
        let fact = fact.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(
            !fact.is_empty(),
            crate::say!("není co si pamatovat", "there is nothing to remember")
        );
        ensure!(
            fact.chars().count() <= MAX_LENGTH,
            crate::say!(
                "příliš dlouhé, nejvýš {MAX_LENGTH} znaků",
                "too long, at most {MAX_LENGTH} characters"
            )
        );
        let mut db = self.0.lock();
        let db = db.transaction()?;
        let count: i64 = db.query_row("SELECT count(*) FROM facts", [], |r| r.get(0))?;
        ensure!(
            count < MAX_FACTS,
            crate::say!("paměť je plná", "the memory is full")
        );
        let mut linked = matching(&db, &fact, AUTO_LINKS)?;
        for other in related {
            linked.extend(find(&db, other)?);
        }
        db.execute(
            "INSERT OR IGNORE INTO facts(at, text) VALUES (?1, ?2)",
            params![Now::local().stamp(), fact],
        )?;
        let id =
            find(&db, &fact)?.context(crate::say!("fakt se neuložil", "the fact was not saved"))?;
        for other in linked.into_iter().filter(|other| *other != id) {
            db.execute(
                "INSERT OR IGNORE INTO links(a, b) VALUES (?1, ?2)",
                [id.min(other), id.max(other)],
            )?;
        }
        db.commit()?;
        Ok(())
    }

    /// Smaže fakt podle přesného znění.
    pub fn forget(&self, fact: &str) -> Result<()> {
        let removed = self
            .0
            .lock()
            .execute("DELETE FROM facts WHERE text = ?1", [fact.trim()])?;
        ensure!(
            removed > 0,
            crate::say!(
                "takový fakt v paměti není",
                "there is no such fact in memory"
            )
        );
        Ok(())
    }

    /// Fakta, která s větou souvisejí: napřed podle slov, potom přes odkazy.
    pub fn relevant(&self, text: &str) -> Result<Vec<String>> {
        let mut all = self.facts()?;
        if all.len() <= SMALL {
            return Ok(all);
        }
        if is_about_memory(text) {
            // Nejnovější jsou nejspíš nejdůležitější.
            return Ok(all.split_off(all.len().saturating_sub(ALL)));
        }
        // Přání o chování platí pro každou odpověď.
        let mut found = self.wishes()?;
        // Přání z doby, kdy se asistentka jmenovala jinak.
        for wish in &mut found {
            *wish = wish.replace("Jarvis ", "Luna ");
        }
        for fact in self.search(text)? {
            if !found.contains(&fact) {
                found.push(fact);
            }
        }
        Ok(found)
    }

    pub fn search(&self, text: &str) -> Result<Vec<String>> {
        let db = self.0.lock();
        let mut ids = matching(&db, text, MATCHED)?;
        let direct = ids.len();
        let mut select = db.prepare_cached(
            "SELECT b FROM links WHERE a = ?1 UNION SELECT a FROM links WHERE b = ?1",
        )?;
        'all: for i in 0..direct {
            let linked = select.query_map([ids[i]], |r| r.get(0))?;
            for id in linked.collect::<Result<Vec<i64>, _>>()? {
                if ids.len() >= direct + LINKED {
                    break 'all;
                }
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let mut select = db.prepare_cached("SELECT text FROM facts WHERE id = ?1")?;
        ids.iter()
            .map(|id| Ok(select.query_row([id], |r| r.get(0))?))
            .collect()
    }
}

fn find(db: &Connection, fact: &str) -> Result<Option<i64>> {
    Ok(db
        .query_row("SELECT id FROM facts WHERE text = ?1", [fact.trim()], |r| {
            r.get(0)
        })
        .optional()?)
}

/// Fakta se společnými slovy, nejpodobnější první.
fn matching(db: &Connection, text: &str, limit: usize) -> Result<Vec<i64>> {
    let stems = stems(text);
    if stems.is_empty() {
        return Ok(Vec::new());
    }
    let mut select = db.prepare_cached(
        "SELECT rowid FROM fact_words WHERE fact_words MATCH ?1 ORDER BY rank LIMIT ?2",
    )?;
    let rows = select.query_map(params![stems.join(" OR "), limit as i64], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// „Co si o mně pamatuješ?“
fn is_about_memory(text: &str) -> bool {
    let words = normalize(text);
    let has = |w: &str| words.iter().any(|x| x == w);
    has("pamatujes") || (has("vis") && has("mne"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    fn memory() -> Memory {
        Memory::new(Db::in_memory(Store::in_memory())).unwrap()
    }

    #[test]
    fn newer_wish_replaces_the_older_one() {
        let m = memory();
        for i in 0..12 {
            m.remember(&format!("nesouvisející fakt číslo {i}"), &[])
                .unwrap();
        }
        let short = "Uživatel chce, aby Luna odpovídala stručně.";
        let long = "Uživatel chce, aby Luna odpovídala podrobně.";
        let informal = "Uživatel chce, aby mu Luna tykala.";
        assert!(m.remember_wish(short).unwrap() && m.remember_wish(informal).unwrap());
        assert!(!m.remember_wish(short).unwrap());
        assert!(m.remember_wish(long).unwrap());
        assert_eq!(m.wishes().unwrap(), [informal, long]);
        // Platí i pro větu, která s nimi nemá společné slovo.
        assert_eq!(m.relevant("jaké bude počasí").unwrap(), [informal, long]);
        assert_eq!(m.forget_last_from_talk().unwrap().as_deref(), Some(long));
    }

    #[test]
    fn remembers_once_and_forgets_exactly() {
        let m = memory();
        m.remember("Kávu piju\n bez cukru", &[]).unwrap();
        m.remember("Kávu piju bez cukru", &[]).unwrap();
        m.remember("Pes se jmenuje Rex", &[]).unwrap();
        assert!(m.remember("  ", &[]).is_err());
        let both = ["Kávu piju bez cukru", "Pes se jmenuje Rex"];
        assert_eq!(m.facts().unwrap(), both);
        // Malá paměť se dá celá.
        assert_eq!(m.relevant("kolik je hodin").unwrap(), both);
        m.forget("Pes se jmenuje Rex").unwrap();
        assert!(m.forget("Pes se jmenuje Rex").is_err());
        assert_eq!(m.facts().unwrap().len(), 1);
    }

    #[test]
    fn facts_from_talks_are_marked_and_not_repeated() {
        let m = memory();
        m.remember("Uživatel pracuje v Brně jako účetní.", &[])
            .unwrap();
        assert!(
            !m.remember_from_talk("Uživatel pracuje jako účetní v Brně")
                .unwrap()
        );
        assert!(m.remember_from_talk("Uživatel má psa Rexe.").unwrap());
        assert_eq!(m.from_talks().unwrap(), ["Uživatel má psa Rexe."]);
        let last = m.forget_last_from_talk().unwrap();
        assert_eq!(last.as_deref(), Some("Uživatel má psa Rexe."));
        assert_eq!(m.forget_last_from_talk().unwrap(), None);
        assert_eq!(m.facts().unwrap().len(), 1);
    }

    #[test]
    fn only_related_facts_are_chosen_and_links_are_followed() {
        let m = memory();
        for fact in [
            "Kávu pije bez cukru.",
            "Pracuje jako účetní v Brně.",
            "Auto má v servisu u Nováka.",
            "Petra je jeho sestra.",
            "Sestra má ráda orchideje.",
            "Pes se jmenuje Rex.",
            "Hraje na kytaru.",
            "Nejí houby.",
            "Do práce jezdí vlakem.",
        ] {
            m.remember(fact, &[]).unwrap();
        }
        let about = |q: &str| m.relevant(q).unwrap();
        assert_eq!(
            about("Co mám koupit Petře k narozeninám?"),
            ["Petra je jeho sestra.", "Sestra má ráda orchideje."]
        );
        assert_eq!(about("Chci kávu"), ["Kávu pije bez cukru."]);
        assert!(about("Kolik je hodin?").is_empty());
        assert_eq!(about("Co si o mně pamatuješ?").len(), 9);

        // Odkaz, který ze slov poznat nejde.
        m.remember(
            "V pondělí nemůže řídit.",
            &["Auto má v servisu u Nováka.".into()],
        )
        .unwrap();
        assert!(about("Jak je na tom auto?").contains(&"V pondělí nemůže řídit.".to_string()));
        // Se zapomenutým faktem zmizí i odkazy.
        m.forget("Auto má v servisu u Nováka.").unwrap();
        assert!(about("Jak je na tom auto?").is_empty());
    }

    #[test]
    fn old_text_file_is_taken_over_once() {
        let dir = std::env::temp_dir().join(format!("luna-pamet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pamet.txt");
        std::fs::write(&path, "Pes je Rex\n\nNejí houby\n").unwrap();
        let m = memory();
        m.import(&path).unwrap();
        m.import(&path).unwrap();
        assert_eq!(m.facts().unwrap(), ["Pes je Rex", "Nejí houby"]);
        assert!(!path.exists() && dir.join("pamet.prevedeno.txt").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
