//! Co Jarvis ví od Clauda: otázky na neměnná fakta a jejich odpovědi.
//!
//! Stejnou otázku příště zodpoví program sám, u podobné dostane odpověď místní model
//! jako oporu. Neukládá se nic, co závisí na čase, na uživateli nebo pochází z webu.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use crate::{
    clock::Now,
    db::{Db, stems},
    guard,
    learned::refers_back,
    local::command_words,
    matcher::normalize,
};

const MAX: i64 = 3000;
const MAX_ANSWER: usize = 600;

pub struct Knowledge(Db);

/// Slova bez ohledu na pořadí a koncovky: „kdo napsal Babičku“ = „Babičku napsal kdo“.
fn key(question: &str) -> String {
    let mut words: Vec<String> = command_words(question)
        .iter()
        .filter(|w| !["to", "ten", "ta", "te", "ti"].contains(&w.as_str()))
        .map(|w| w.chars().take(6).collect())
        .collect();
    words.sort();
    words.dedup();
    words.join(" ")
}

/// Bude odpověď platit i za rok a pro kohokoli?
fn is_lasting(question: &str, answer: &str) -> bool {
    let words = normalize(question);
    let starts = |list: &[&str]| words.iter().any(|w| list.iter().any(|p| w.starts_with(p)));
    let is = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let timely = starts(&[
        "dnes",
        "aktual",
        "soucasn",
        "letos",
        "loni",
        "zitra",
        "vcera",
        "pocas",
        "cena",
        "cen",
        "stoji",
        "kurz",
        "novin",
        "zprav",
        "nejnov",
        "posled",
        "vikend",
        "prave",
        "kolikat",
        "otevren",
        "vihral",
        "hraje",
        "prezident",
        "premier",
        "ministr",
        "reditel",
        "verz",
        "doporuc",
        "porad",
        "vtip",
        "basn",
        "pribeh",
        "povidk",
        "bourk",
        "teplot",
    ]) || is(&[
        "ted", "rok", "roku", "let", "tiden", "mesic", "hodin", "stari", "stara",
    ]);
    let personal = is(&[
        "ja", "me", "mi", "mne", "muj", "moje", "moji", "mou", "mam", "jsem", "jsi", "mas", "umis",
        "vis", "tvuj", "tvoje", "nas", "nase", "mame", "jsme", "mel", "mela", "bich",
    ]);
    guard::is_question(question)
        && (3..=14).contains(&words.len())
        && !timely
        && !personal
        && !refers_back(question)
        && !answer.trim_end().ends_with('?')
        && (10..=MAX_ANSWER).contains(&answer.chars().count())
}

impl Knowledge {
    pub fn open(db: Db) -> Result<Self> {
        db.lock().execute_batch(
            "CREATE TABLE IF NOT EXISTS knowledge(
                 id INTEGER PRIMARY KEY, at INTEGER NOT NULL, key TEXT NOT NULL UNIQUE,
                 question TEXT NOT NULL, answer TEXT NOT NULL);
             CREATE VIRTUAL TABLE IF NOT EXISTS knowledge_words USING fts5(
                 question, content='knowledge', content_rowid='id',
                 tokenize='unicode61 remove_diacritics 2');
             CREATE TRIGGER IF NOT EXISTS knowledge_added AFTER INSERT ON knowledge BEGIN
                 INSERT INTO knowledge_words(rowid, question) VALUES (new.id, new.question);
             END;
             CREATE TRIGGER IF NOT EXISTS knowledge_removed AFTER DELETE ON knowledge BEGIN
                 INSERT INTO knowledge_words(knowledge_words, rowid, question)
                 VALUES ('delete', old.id, old.question);
             END;",
        )?;
        Ok(Self(db))
    }

    /// Uloží odpověď, pokud bude platit i příště.
    pub fn learn(&self, question: &str, answer: &str) -> Result<bool> {
        if self.0.is_anonymous() || !is_lasting(question, answer) {
            return Ok(false);
        }
        let db = self.0.lock();
        db.execute("DELETE FROM knowledge WHERE key = ?1", [key(question)])?;
        db.execute(
            "DELETE FROM knowledge WHERE id <= (SELECT max(id) FROM knowledge) - ?1",
            [MAX],
        )?;
        db.execute(
            "INSERT INTO knowledge(at, key, question, answer) VALUES (?1, ?2, ?3, ?4)",
            params![
                Now::local().stamp(),
                key(question),
                question.trim(),
                answer.trim()
            ],
        )?;
        Ok(true)
    }

    pub fn answer(&self, question: &str) -> Result<Option<String>> {
        let found = self
            .0
            .lock()
            .query_row(
                "SELECT answer FROM knowledge WHERE key = ?1",
                [key(question)],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found)
    }

    /// Nejbližší otázky a odpovědi jako opora pro místní model.
    pub fn related(&self, question: &str) -> Result<Vec<(String, String)>> {
        let wanted = stems(question);
        // Jedno společné slovo je málo.
        if wanted.len() < 2 {
            return Ok(Vec::new());
        }
        let db = self.0.lock();
        let mut select = db.prepare_cached(
            "SELECT question, answer FROM knowledge WHERE id IN (
                 SELECT rowid FROM knowledge_words WHERE knowledge_words MATCH ?1
                 ORDER BY rank LIMIT 10)",
        )?;
        let rows = select.query_map([wanted.join(" OR ")], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut found: Vec<(String, String)> = rows.collect::<Result<_, _>>()?;
        found.retain(|(known, _)| {
            let known = stems(known);
            let common = wanted.iter().filter(|w| known.contains(w)).count();
            common >= 2 && common * 3 >= wanted.len() * 2
        });
        found.truncate(2);
        Ok(found)
    }

    pub fn forget(&self, question: &str) -> Result<bool> {
        let removed = self
            .0
            .lock()
            .execute("DELETE FROM knowledge WHERE key = ?1", [key(question)])?;
        Ok(removed > 0)
    }

    pub fn count(&self) -> Result<i64> {
        let db = self.0.lock();
        Ok(db.query_row("SELECT count(*) FROM knowledge", [], |r| r.get(0))?)
    }

    pub fn clear(&self) -> Result<()> {
        self.0.lock().execute("DELETE FROM knowledge", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn lasting_answers_are_kept_and_found() {
        let k = Knowledge::open(Db::in_memory(Store::in_memory())).unwrap();
        let answer = "Rossumovy univerzální roboty napsal Karel Čapek.";
        assert!(k.learn("Kdo napsal drama RUR?", answer).unwrap());
        assert!(k.learn("Kdo napsal drama RUR?", answer).unwrap());
        assert_eq!(k.count().unwrap(), 1);
        let same = k.answer("Jarvisi, kdo napsal to drama RUR");
        assert_eq!(same.unwrap().as_deref(), Some(answer));
        assert_eq!(
            k.answer("drama RUR napsal kdo").unwrap().as_deref(),
            Some(answer)
        );
        assert_eq!(k.answer("Kdy napsal drama RUR?").unwrap(), None);
        assert_eq!(k.related("o čem je drama RUR").unwrap().len(), 1);
        assert!(k.forget("Kdo napsal drama RUR").unwrap());
        assert_eq!(k.count().unwrap(), 0);
    }

    #[test]
    fn passing_and_personal_things_are_not_kept() {
        for question in [
            "Jaké je dnes počasí v Brně?",
            "Kdo je teď prezident Francie?",
            "Co mám uvařit k večeři?",
            "Kdo ho napsal?",
            "Otevři mi Spotify",
            "Kolik stojí nový telefon?",
        ] {
            assert!(
                !is_lasting(question, "Nějaká dlouhá odpověď."),
                "{question}"
            );
        }
        assert!(!is_lasting(
            "Jak vysoký je Everest?",
            "Myslíte nadmořskou výšku?"
        ));
        assert!(is_lasting("Jak vysoký je Everest?", "Měří 8849 metrů."));
    }
}
