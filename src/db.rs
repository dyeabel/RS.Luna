//! Místní databáze SQLite: záznam, co se dělo, paměť ([`crate::memory`])
//! a seznamy připomínek a časovačů.
//!
//! Záznam drží, co uživatel řekl, co Luna odpověděla, co provedla a co jí uživatel povolil.
//! Hledání nedbá na háčky a koncovky. Věty bez oslovení se sem nedostanou, zahodí je už
//! poslech. Poznámky zůstávají v textu, aby je šlo upravovat ručně.

use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params, types::Value};
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    clock::{DAY, Now},
    history,
    matcher::normalize,
    reflection,
    reply::{self, Lang},
    settings::Store,
    vault::{self, Key},
    when::{self, Repeat},
};

/// Delší text se zkrátí, na připomenutí stačí začátek.
const MAX_LENGTH: usize = 1000;
/// V historii má být odpověď celá.
const MAX_SHOWN: usize = 40_000;
/// Kolik událostí Luna vyjmenuje a kolik znaků z každé přečte.
const LISTED: usize = 5;
const SPOKEN: usize = 120;
/// Druh události: věta, kterou musel dostat Claude, a proč.
// jen česky: druh události v záznamu
pub const HANDOFF: &str = "proč Claude";
/// Které události zazněly v rozhovoru. Vedle nich je v záznamu, co a proč se dělo.
// jen česky: dotaz do záznamu
const SPOKEN_KINDS: &str = "e.kind IN ('uživatel', 'Luna', 'Claude', 'obrázek')";
/// Čím [`Db::snippet`] ohraničí nalezené slovo. V běžném textu tyhle znaky nejsou.
pub(crate) const MARKED: (char, char) = ('\u{1}', '\u{2}');
const NOTHING: crate::reply::Text = crate::reply::Text(
    "V záznamu o tom nic nemám.",
    "I have nothing about that in the records.",
);

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub at: i64,
    pub kind: String,
    pub text: String,
}

impl Entry {
    pub fn line(&self) -> String {
        let at = Now::from_stamp(self.at);
        let text: String = self.text.chars().take(300).collect();
        let date = reply::within(Lang::Cs, || at.date());
        format!("{date} {} | {}: {text}", at.time(), self.kind)
    }
}

#[derive(Clone)]
pub struct Db {
    db: Arc<Mutex<Connection>>,
    store: Store,
    key: Option<Key>,
}

impl Db {
    /// Otevře zašifrovanou databázi. Nešifrovanou ze starší verze nejdřív zašifruje.
    pub fn open(path: &Path, store: Store) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let key_file = path.with_file_name(vault::FILE);
        let key = match Key::load(&key_file)? {
            Some(key) => key,
            None => {
                ensure!(
                    !path.exists() || is_plain(path)?,
                    crate::say!(
                        "Chybí klíč {}. Zadejte záchranný klíč příkazem „luna klic“",
                        "The key {} is missing. Enter the recovery key with the command “luna klic”",
                        key_file.display()
                    )
                );
                let key = Key::random()?;
                key.save(&key_file)?;
                key
            }
        };
        if is_plain(path)? {
            encrypt(path, &key)
                .with_context(|| crate::say!("šifrování {}", "encrypting {}", path.display()))?;
        }
        let db = unlock(path, &key)?;
        db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
        Self::with(db, store, Some(key))
            .with_context(|| crate::say!("záznam {}", "records {}", path.display()))
    }

    pub fn in_memory(store: Store) -> Self {
        let db = Connection::open_in_memory().expect("databáze v paměti"); // jen česky: nemůže nastat
        Self::with(db, store, None).expect("databáze v paměti") // jen česky: nemůže nastat
    }

    /// Klíč, kterým je databáze zašifrovaná.
    pub fn key(&self) -> Option<&Key> {
        self.key.as_ref()
    }

    /// Zapíše celou databázi zašifrovanou do nového souboru a ověří ji.
    pub fn copy_to(&self, path: &Path) -> Result<()> {
        let key = self.key.as_ref().context(crate::say!(
            "databáze není na disku",
            "the database is not on disk"
        ))?;
        export(&self.lock(), path, key)?;
        check(path, key)
    }

    fn with(db: Connection, store: Store, key: Option<Key>) -> Result<Self> {
        db.execute_batch(
            "PRAGMA synchronous=NORMAL;
             PRAGMA secure_delete=ON;
             CREATE TABLE IF NOT EXISTS events(
                 id INTEGER PRIMARY KEY, at INTEGER NOT NULL, kind TEXT NOT NULL, text TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS lists(name TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS papers(path TEXT PRIMARY KEY, changed INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS passages(
                 id INTEGER PRIMARY KEY, path TEXT NOT NULL, at INTEGER NOT NULL,
                 vector BLOB NOT NULL);
             CREATE INDEX IF NOT EXISTS passages_path ON passages(path);
             CREATE INDEX IF NOT EXISTS events_at ON events(at);
             CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(
                 text, content='events', content_rowid='id',
                 tokenize='unicode61 remove_diacritics 2');
             CREATE TRIGGER IF NOT EXISTS events_added AFTER INSERT ON events BEGIN
                 INSERT INTO words(rowid, text) VALUES (new.id, new.text);
             END;
             CREATE TRIGGER IF NOT EXISTS events_removed AFTER DELETE ON events BEGIN
                 INSERT INTO words(words, rowid, text) VALUES ('delete', old.id, old.text);
             END;
             CREATE TABLE IF NOT EXISTS meanings(
                 kind TEXT NOT NULL, id INTEGER NOT NULL, vector BLOB NOT NULL,
                 PRIMARY KEY(kind, id)) WITHOUT ROWID;
             CREATE TRIGGER IF NOT EXISTS events_meaning_removed AFTER DELETE ON events BEGIN
                 DELETE FROM meanings WHERE kind = 'zaznam' AND id = old.id;
             END;
             INSERT INTO words(words, rank) VALUES ('secure-delete', 1);",
        )?;
        // Odpověď i s formátováním nebo cesta k obrázku, pro historii rozhovorů.
        let known = db
            .prepare("SELECT 1 FROM pragma_table_info('events') WHERE name = 'shown'")?
            .exists([])?;
        if !known {
            db.execute_batch("ALTER TABLE events ADD COLUMN shown TEXT")?;
        }
        let db = Self {
            db: Arc::new(Mutex::new(db)),
            store,
            key,
        };
        db.forget_old(Now::local())?;
        Ok(db)
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap()
    }

    fn forget_old(&self, now: Now) -> Result<()> {
        let days = i64::from(self.store.get().zaznam_dni);
        if days > 0 {
            self.db.lock().unwrap().execute(
                "DELETE FROM events WHERE at < ?1",
                [now.stamp() - days * DAY],
            )?;
        }
        Ok(())
    }

    pub fn store(&self) -> Store {
        self.store.clone()
    }

    /// V anonymním režimu se nezapisuje nic z toho, co uživatel říká.
    pub fn is_anonymous(&self) -> bool {
        self.store.is_anonymous()
    }

    /// Zapíše událost. Chyba zápisu nesmí zastavit práci.
    pub fn record(&self, kind: &str, text: &str) {
        self.record_at(Now::local().stamp(), kind, text);
    }

    pub(crate) fn record_at(&self, at: i64, kind: &str, text: &str) {
        self.record_shown(at, kind, text, None);
    }

    /// `shown`: jak událost vypadala v okně, když se to od textu liší.
    pub(crate) fn record_shown(&self, at: i64, kind: &str, text: &str, shown: Option<&str>) {
        let settings = self.store.get();
        if !settings.zaznam || settings.anonymni || text.trim().is_empty() {
            return;
        }
        let long = text.trim().chars().count() > MAX_LENGTH;
        let shown = shown.or(long.then_some(text.trim()));
        let shown: Option<String> = shown.map(|s| s.chars().take(MAX_SHOWN).collect());
        let text: String = text.trim().chars().take(MAX_LENGTH).collect();
        let written = self.db.lock().unwrap().execute(
            "INSERT INTO events(at, kind, text, shown) VALUES (?1, ?2, ?3, ?4)",
            params![at, kind, text, shown],
        );
        if let Err(e) = written {
            crate::problem!("záznam: {e}"; "log: {e}");
        }
    }

    /// Najde události podle slov a doby, nejnovější první. Bez slov vrátí vše z té doby.
    pub fn search(
        &self,
        query: &str,
        range: Option<(i64, i64)>,
        limit: usize,
    ) -> Result<Vec<Entry>> {
        let stems = stems(query);
        let (from, to) = range.unwrap_or((0, i64::MAX));
        // Nejdřív všechna slova, potom aspoň některé.
        for joint in [" AND ", " OR "] {
            let found = self.select(&stems.join(joint), from, to, limit)?;
            if !found.is_empty() || stems.len() < 2 {
                return Ok(found);
            }
        }
        Ok(Vec::new())
    }

    /// Čísla vět z rozhovorů, ve kterých zazněla všechna slova dotazu.
    pub(crate) fn ids_with(&self, query: &str) -> Result<Vec<i64>> {
        let Some(words) = begun(query) else {
            return Ok(Vec::new());
        };
        let db = self.db.lock().unwrap();
        let mut select = db.prepare_cached(&format!(
            "SELECT e.id FROM words JOIN events e ON e.id = words.rowid
             WHERE words MATCH ?1 AND {SPOKEN_KINDS} ORDER BY e.id"
        ))?;
        let rows = select.query_map([words], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Okolí hledaných slov v poslední větě z daného úseku. Slova jsou mezi [`MARKED`].
    pub(crate) fn snippet(&self, query: &str, (from, to): (i64, i64)) -> Result<Option<String>> {
        let Some(words) = begun(query) else {
            return Ok(None);
        };
        let db = self.db.lock().unwrap();
        let mut select = db.prepare_cached(&format!(
            "SELECT snippet(words, 0, ?4, ?5, '…', 10)
             FROM words JOIN events e ON e.id = words.rowid
             WHERE words MATCH ?1 AND words.rowid BETWEEN ?2 AND ?3 AND {SPOKEN_KINDS}
             ORDER BY words.rowid DESC LIMIT 1"
        ))?;
        let asked = params![words, from, to, MARKED.0.to_string(), MARKED.1.to_string()];
        Ok(select.query_row(asked, |r| r.get(0)).optional()?)
    }

    pub(crate) fn last_id(&self) -> Result<i64> {
        let db = self.db.lock().unwrap();
        let mut select = db.prepare_cached("SELECT coalesce(max(id), 0) FROM events")?;
        Ok(select.query_row([], |r| r.get(0))?)
    }

    fn select(&self, matching: &str, from: i64, to: i64, limit: usize) -> Result<Vec<Entry>> {
        let db = self.db.lock().unwrap();
        let filter = if matching.is_empty() {
            ""
        } else {
            "AND id IN (SELECT rowid FROM words WHERE words MATCH ?4)"
        };
        let mut select = db.prepare_cached(&format!(
            "SELECT at, kind, text FROM events WHERE at >= ?1 AND at < ?2 {filter}
             ORDER BY id DESC LIMIT ?3"
        ))?;
        let mut values: Vec<Value> = vec![from.into(), to.into(), (limit as i64).into()];
        if !matching.is_empty() {
            values.push(matching.to_string().into());
        }
        let rows = select.query_map(rusqlite::params_from_iter(values), |row| {
            Ok(Entry {
                at: row.get(0)?,
                kind: row.get(1)?,
                text: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Věty nebo fakta, které ještě nemají otisk významu, nejnovější první.
    pub(crate) fn without_meaning(&self, kind: &str, most: usize) -> Result<Vec<(i64, String)>> {
        let from = match kind {
            "zaznam" => "events WHERE kind = 'uživatel' AND", // jen česky: dotaz do záznamu
            _ => "facts WHERE",
        };
        let db = self.db.lock().unwrap();
        let mut select = db.prepare_cached(&format!(
            "SELECT id, text FROM {from} id NOT IN (SELECT id FROM meanings WHERE kind = ?1)
             ORDER BY id DESC LIMIT ?2"
        ))?;
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let rows = select.query_map(params![kind, most], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn set_meanings(&self, kind: &str, all: &[(i64, Vec<u8>)]) -> Result<()> {
        let source = if kind == "zaznam" { "events" } else { "facts" };
        let mut db = self.db.lock().unwrap();
        let change = db.transaction()?;
        for (id, vector) in all {
            // Větu mohl uživatel mezitím smazat.
            change.execute(
                &format!(
                    "INSERT OR REPLACE INTO meanings(kind, id, vector)
                     SELECT ?1, id, ?3 FROM {source} WHERE id = ?2"
                ),
                params![kind, id, vector],
            )?;
        }
        change.commit()?;
        Ok(())
    }

    /// Otisky vět z dané doby. Prázdné patří větám, které se hledat nemají.
    pub(crate) fn meanings(
        &self,
        kind: &str,
        range: Option<(i64, i64)>,
    ) -> Result<Vec<(i64, Vec<u8>)>> {
        let source = if kind == "zaznam" { "events" } else { "facts" };
        let (from, to) = range.unwrap_or((0, i64::MAX));
        let db = self.db.lock().unwrap();
        let mut select = db.prepare_cached(&format!(
            "SELECT m.id, m.vector FROM meanings m JOIN {source} s ON s.id = m.id
             WHERE m.kind = ?1 AND length(m.vector) > 0 AND s.at >= ?2 AND s.at < ?3"
        ))?;
        let rows = select.query_map(params![kind, from, to], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn meant(&self, kind: &str, id: i64) -> Result<Option<Entry>> {
        let select = match kind {
            "zaznam" => "SELECT at, kind, text FROM events WHERE id = ?1",
            _ => "SELECT at, 'fakt', text FROM facts WHERE id = ?1",
        };
        let row = |row: &rusqlite::Row| {
            Ok(Entry {
                at: row.get(0)?,
                kind: row.get(1)?,
                text: row.get(2)?,
            })
        };
        let db = self.db.lock().unwrap();
        Ok(db.query_row(select, [id], row).optional()?)
    }

    /// Téma otázky na minulost a doba, o které je. `None`, když ho záznam zná doslova nebo když
    /// otázka žádné téma nemá.
    pub fn vague_topic(&self, question: &str, now: Now) -> Option<(String, Option<(i64, i64)>)> {
        let czech = czech_question(question);
        let question = czech.as_deref().unwrap_or(question);
        let topic = topic(question);
        let (stems, range) = (stems(question), range(question, now));
        if topic.is_empty() || stems.is_empty() {
            return None;
        }
        let (from, to) = range.unwrap_or((0, i64::MAX));
        let found = self.select(&stems.join(" AND "), from, to, 50);
        let known = |e: &Entry| e.kind != HANDOFF && !is_recall(&e.text);
        (!found.ok()?.iter().any(known)).then_some((topic, range))
    }

    /// Odpoví na „co jsme včera řešili“ nebo „kdy jsem naposledy otevřel Spotify“.
    ///
    /// Skládá to program, místní model si časy a události domýšlel. `None` znamená, že otázka
    /// chce víc než vyjmenovat události, a má ji dostat Claude.
    pub fn recall(&self, question: &str, now: Now) -> Result<Option<String>> {
        self.recall_with(question, now, Vec::new())
    }

    /// Totéž, když už se ví, které záznamy se otázky týkají podle smyslu.
    pub fn recall_with(
        &self,
        question: &str,
        now: Now,
        meant: Vec<Entry>,
    ) -> Result<Option<String>> {
        let czech = czech_question(question);
        let question = czech.as_deref().unwrap_or(question);
        let words = normalize(question);
        let any = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
        if any(&["proc", "kolik", "kolikrat", "jak", "shrn", "porovnej"]) {
            return Ok(None);
        }
        let range = range(question, now);
        let mut found = if meant.is_empty() {
            self.search(question, range, 200)?
        } else {
            meant
        };
        // „Co jsme řešili v pondělí“ žádnou věc nejmenuje, vyjmenuje se všechno.
        if found.is_empty() && stems(question).is_empty() {
            found = self.search("", range, 200)?;
        }
        // Otázky na minulost jsou v záznamu také a nic neříkají.
        found.retain(|e| {
            e.kind != HANDOFF
                && !is_recall(&e.text)
                && ![NOTHING.0, NOTHING.1].iter().any(|n| e.text.starts_with(n))
        });
        let by_user = |e: &Entry| e.kind == "uživatel"; // jen česky: druh události
        let wanted: Vec<_> = found
            .iter()
            .filter(|e| by_user(e) != any(&["jsi", "jste"]))
            .collect();
        let chosen = if wanted.is_empty() {
            found.iter().collect()
        } else {
            wanted
        };
        let Some(newest) = chosen.first() else {
            return Ok(Some(NOTHING.now().into()));
        };
        let said = |e: &Entry| {
            let mut text: String = e.text.chars().take(SPOKEN).collect();
            if e.text.chars().count() > SPOKEN {
                text.push('…');
            }
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("„{}“", text.trim_end_matches(['.', ' ']))
        };
        let at = |e: &Entry| when::describe(e.at, Repeat::Jednou, now);
        if any(&["kdi", "naposledi"]) {
            return Ok(Some(crate::say!(
                "Naposledy {}: {}.",
                "Last {}: {}.",
                at(newest),
                said(newest)
            )));
        }
        // Od nejstarší, den se řekne jen jednou.
        let mut day = String::new();
        let list: Vec<_> = chosen
            .iter()
            .take(LISTED)
            .rev()
            .map(|e| {
                let full = at(e);
                let (this, time) = full
                    .rsplit_once(crate::reply::Text(" v", " at").now())
                    .unwrap_or(("", &full));
                let when = if this == day {
                    crate::say!("v{time}", "at{time}")
                } else {
                    full.clone()
                };
                day = this.to_string();
                format!("{when} {}", said(e))
            })
            .collect();
        let more = match chosen.len().saturating_sub(LISTED) {
            0 => String::new(),
            n => crate::say!(
                " Předtím je v záznamu ještě {n}.",
                " There are {n} more before that in the records."
            ),
        };
        let mut text = format!("{}.{more}", list.join(", "));
        if let Some(first) = text.chars().next() {
            text.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
        }
        Ok(Some(text))
    }

    /// Číslo poslední události a nejnovější události po `id`, nejstarší první.
    pub fn since(&self, id: i64, limit: usize) -> Result<Option<(i64, Vec<Entry>)>> {
        let db = self.db.lock().unwrap();
        let mut select = db.prepare_cached(
            "SELECT id, at, kind, text FROM events WHERE id > ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = select.query_map(params![id, limit as i64], |r| {
            let entry = Entry {
                at: r.get(1)?,
                kind: r.get(2)?,
                text: r.get(3)?,
            };
            Ok((r.get(0)?, entry))
        })?;
        let mut found: Vec<(i64, Entry)> = rows.collect::<Result<_, _>>()?;
        let Some(&(last, _)) = found.first() else {
            return Ok(None);
        };
        found.reverse();
        Ok(Some((last, found.into_iter().map(|(_, e)| e).collect())))
    }

    /// Které aplikace uživatel přes Lunu otevírá nejčastěji.
    // jen česky: dotaz a česká předpona v záznamu
    pub fn favourite_apps(&self) -> Result<Vec<(String, i64)>> {
        let db = self.db.lock().unwrap();
        // Stejná aplikace otevřená česky i anglicky je jedna, předpony mají 9 a 8 znaků.
        let mut select = db.prepare_cached(
            "SELECT rtrim(substr(text, CASE WHEN text LIKE 'Opening %' THEN 9 ELSE 10 END), '.')
                 AS app, count(*) AS n FROM events
                 WHERE (text LIKE 'Otevírám %' OR text LIKE 'Opening %') AND kind LIKE 'akce%'
                 GROUP BY app ORDER BY n DESC, max(id) DESC LIMIT 5",
        )?;
        let rows = select.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
        let found = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(found)
    }

    pub fn topics(&self) -> Result<Vec<String>> {
        self.topics_at(Now::local())
    }

    /// Na co se v posledních dnech uživatel ptal Clauda, nejnovější první. Jiné otázky
    /// tu být nesmí, seznam se ke Claudovi může dostat. Povely a běžící rozhovor se nepočítají.
    fn topics_at(&self, now: Now) -> Result<Vec<String>> {
        let range = Some((now.stamp() - 4 * DAY, now.stamp() - 60 * 60));
        let mut found: Vec<String> = Vec::new();
        for entry in self.search("", range, 400)? {
            if entry.kind != HANDOFF {
                continue;
            }
            let text = entry.text.split_once(": ").map_or("", |(_, t)| t);
            let words = normalize(text);
            if (4..=25).contains(&words.len())
                && !crate::guard::is_command(text)
                && !is_recall(text)
                && !found.iter().any(|f| normalize(f) == words)
            {
                found.push(text.into());
            }
            if found.len() == 5 {
                break;
            }
        }
        Ok(found)
    }

    /// Kolik vět zvládl bez Clauda tento a minulý týden.
    pub fn progress(&self, now: Now) -> Result<String> {
        let share = |from: i64, to: i64| -> Result<Option<(usize, usize)>> {
            let all = self.search(
                "",
                Some((now.stamp() - from * DAY, now.stamp() - to * DAY)),
                100_000,
            )?;
            let count = |kind: &str| all.iter().filter(|e| e.kind == kind).count();
            let said = count("uživatel"); // jen česky: druh události
            let alone = said.saturating_sub(count(HANDOFF));
            Ok((said > 0).then(|| (alone * 100 / said, said)))
        };
        // Právě vyslovená otázka má čas `now`, do intervalu se nepočítá.
        Ok(match (share(7, 0)?, share(14, 7)?) {
            (None, _) => crate::reply::Text(
                "Za poslední týden nemám co hodnotit.",
                "I have nothing to rate for the last week.",
            )
            .now()
            .into(),
            (Some((new, said)), None) => {
                crate::say!(
                    "Za poslední týden jsem bez Clauda zvládla {new} procent z {said} vět.",
                    "In the last week I handled {new} percent of {said} sentences without Claude."
                )
            }
            (Some((new, said)), Some((old, _))) => {
                let trend = match new.cmp(&old) {
                    std::cmp::Ordering::Greater => {
                        crate::reply::Text("zlepšuji se", "I am getting better").now()
                    }
                    std::cmp::Ordering::Equal => {
                        crate::reply::Text("držím se", "I am holding steady").now()
                    }
                    std::cmp::Ordering::Less => {
                        crate::reply::Text("o něco hůř", "a little worse").now()
                    }
                };
                crate::say!(
                    "Za poslední týden jsem bez Clauda zvládla {new} procent z {said} vět, \
                     týden předtím {old} procent. Takže {trend}.",
                    "In the last week I handled {new} percent of {said} sentences without Claude, {old} percent the week before. So {trend}."
                )
            }
        })
    }

    /// Co uživatel řekl a co z toho dostal Claude, nejnovější první.
    // jen česky: dotaz do záznamu
    pub fn asked_since(&self, from: i64) -> Result<Vec<Entry>> {
        let db = self.db.lock().unwrap();
        let mut select = db.prepare_cached(
            "SELECT at, kind, text FROM events WHERE at >= ?1 AND kind IN ('uživatel', ?2)
             ORDER BY id DESC",
        )?;
        let rows = select.query_map((from, HANDOFF), |row| {
            Ok(Entry {
                at: row.get(0)?,
                kind: row.get(1)?,
                text: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Načte uložený seznam. Co ještě neexistuje, je prázdné.
    pub fn load<T: DeserializeOwned>(&self, name: &str) -> Result<Vec<T>> {
        let json: Option<String> = self
            .db
            .lock()
            .unwrap()
            .query_row("SELECT json FROM lists WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()?;
        json.map_or(Ok(Vec::new()), |json| {
            serde_json::from_str(&json)
                .with_context(|| crate::say!("databáze, {name}", "database, {name}"))
        })
    }

    pub fn save<T: Serialize>(&self, name: &str, list: &[T]) -> Result<()> {
        self.db.lock().unwrap().execute(
            "INSERT OR REPLACE INTO lists(name, json) VALUES (?1, ?2)",
            [name, &serde_json::to_string(list)?],
        )?;
        Ok(())
    }

    /// Smaže seznam tak, aby po něm nezůstalo nic ani v pomocném souboru.
    pub fn erase(&self, name: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM lists WHERE name = ?1", [name])?;
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// Kolik zápisů má záznam.
    pub fn log_count(&self) -> Result<usize> {
        let db = self.db.lock().unwrap();
        let count: i64 = db.query_row("SELECT count(*) FROM events", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    /// Smaže záznam. Připomínky a časovače nechá být.
    pub fn clear(&self) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM events", [])?;
        // Poučení cituje věty ze záznamu. Značka by ukazovala za konec prázdného záznamu.
        db.execute(
            "DELETE FROM lists WHERE name IN (?1, ?2, ?3, ?4)",
            [
                reflection::MARK,
                reflection::REPORTS,
                // Čísla událostí začnou znovu od jedné a patřily by k jiným rozhovorům.
                history::STARTS,
                history::labels::LIST,
            ],
        )?;
        db.execute_batch("INSERT INTO words(words) VALUES ('optimize'); VACUUM;")?;
        // Smazané věty nesmí zůstat ani v pomocném souboru.
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }
}

/// Dotaz na všechna slova. Hledá se už během psaní, poslední slovo nemusí být celé.
fn begun(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect();
    (!words.is_empty()).then(|| words.join(" AND "))
}

/// Databáze ze starší verze začíná čitelnou hlavičkou, zašifrovaná náhodnými bajty.
fn is_plain(path: &Path) -> Result<bool> {
    use std::io::{ErrorKind, Read};
    let mut start = [0; 16];
    match std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut start)) {
        Ok(()) => Ok(&start == b"SQLite format 3\0"),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::UnexpectedEof) => Ok(false),
        Err(e) => Err(e).with_context(|| crate::say!("databáze {}", "database {}", path.display())),
    }
}

/// Otevře databázi klíčem. Špatný klíč se pozná až prvním čtením.
pub fn unlock(path: &Path, key: &Key) -> Result<Connection> {
    let db = Connection::open(path)
        .with_context(|| crate::say!("databáze {}", "database {}", path.display()))?;
    db.execute_batch(&format!("PRAGMA key = {};", key.sql()))?;
    db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .with_context(|| {
            crate::say!(
                "Databázi {} nejde odemknout, je poškozená nebo k ní patří jiný klíč. \
                 Ze zálohy ji vrátí příkaz „luna obnov“", "The database {} cannot be unlocked, it is damaged or belongs to another key. The command “luna obnov” restores it from a backup",
                path.display()
            )
        })?;
    Ok(db)
}

/// Zkopíruje otevřenou databázi do nového zašifrovaného souboru.
fn export(db: &Connection, path: &Path, key: &Key) -> Result<()> {
    let name = path.to_str().context(crate::say!(
        "cesta k databázi není text",
        "the database path is not text"
    ))?;
    db.execute(&format!("ATTACH ?1 AS kopie KEY {}", key.sql()), [name])?;
    let done = db.query_row("SELECT sqlcipher_export('kopie')", [], |_| Ok(()));
    let closed = db.execute_batch("DETACH kopie");
    done?;
    Ok(closed?)
}

/// Jde kopie otevřít a je celá?
pub fn check(path: &Path, key: &Key) -> Result<()> {
    let db = unlock(path, key)?;
    let found: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    ensure!(
        found == "ok",
        crate::say!(
            "kopie databáze je poškozená: {found}",
            "the database copy is damaged: {found}"
        )
    );
    Ok(())
}

/// Nahradí čitelnou databázi zašifrovanou. Původní zmizí, až když je nová celá a ověřená.
fn encrypt(path: &Path, key: &Key) -> Result<()> {
    let new = path.with_extension("sifruje-se");
    if new.exists() {
        std::fs::remove_file(&new)?;
    }
    let old = Connection::open(path)?;
    // Zapíše i věty, které zatím čekají v pomocném souboru, a zruší ho.
    let mode: String = old.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    ensure!(
        mode == "delete",
        crate::say!(
            "databázi má otevřenou jiný program",
            "another program has the database open"
        )
    );
    let count = |db: &Connection| -> Result<Vec<i64>> {
        let mut tables = db.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let names: Vec<String> = tables
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        names
            .iter()
            .map(|n| Ok(db.query_row(&format!("SELECT count(*) FROM \"{n}\""), [], |r| r.get(0))?))
            .collect()
    };
    export(&old, &new, key)?;
    check(&new, key)?;
    let copied = unlock(&new, key)?;
    ensure!(
        count(&old)? == count(&copied)?,
        crate::say!("v kopii něco chybí", "something is missing in the copy")
    );
    drop((old, copied));
    std::fs::rename(&new, path)?;
    Ok(())
}

/// Ptá se věta na to, co se dělo mezi uživatelem a Lunou?
pub fn is_recall(text: &str) -> bool {
    czech_question(text).is_some()
}

/// Otázka na minulost v české podobě, ve které se v ní hledá doba a téma.
fn czech_question(text: &str) -> Option<String> {
    crate::mixed::either(text, |t| is_recall_czech(t).then(|| t.to_string()))
}

fn is_recall_czech(text: &str) -> bool {
    let words = normalize(text);
    let any = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    if any(&["zaznamu", "historii"]) && any(&["najdi", "hledej", "vihledej", "podivej", "mas"]) {
        return true;
    }
    any(&["jsem", "jsme", "jsi", "jste"])
        && crate::guard::is_question(text)
        && any(&[
            "resil",
            "resili",
            "delal",
            "delali",
            "udelal",
            "rikal",
            "rikali",
            "rekl",
            "rekli",
            "bavili",
            "mluvili",
            "povidali",
            "ptal",
            "ptali",
            "chtel",
            "chtela",
            "ptala",
            "rikala",
            "rekla",
            "delala",
            "resila",
            "udelala",
            "otevrel",
            "otevrela",
            "spustil",
            "spustila",
            "odpovedel",
            "odpovedela",
            "poradil",
            "poradila",
            "zadal",
            "zadala",
            "provedl",
            "provedla",
        ])
}

/// O čem otázka na minulost je: „co jsme řešili s tím autem“ → „autem“.
fn topic(question: &str) -> String {
    const SMALL: &[&str] = &["s", "o", "v", "ve", "se", "z", "k", "na", "do", "za", "po"];
    let mut topic: Vec<&str> = Vec::new();
    // Předložka patří ke slovu za ní.
    let mut before = None;
    for word in question.split(|c: char| !c.is_alphanumeric()) {
        if SMALL.contains(&word) {
            before = Some(word);
        } else if !stems(word).is_empty() {
            topic.extend(before.take());
            topic.push(word);
        } else if !word.is_empty() {
            before = before.filter(|_| crate::matcher::normalize(word) != ["cem"]);
        }
    }
    topic.join(" ")
}

/// Slova otázky bez vaty, zkrácená o koncovku: „tiskárnou“ → "tiskárn"*.
pub(crate) fn stems(query: &str) -> Vec<String> {
    const NOISE: &[&str] = &[
        "jsem",
        "jsme",
        "jsi",
        "jste",
        "bilo",
        "bila",
        "bili",
        "bil",
        "kdi",
        "kde",
        "jak",
        "jaki",
        "jake",
        "jaka",
        "kolik",
        "kolikrat",
        "proc",
        "kdo",
        "naposledi",
        "posledni",
        "dnes",
        "dneska",
        "vcera",
        "predevcirem",
        "tento",
        "tiden",
        "minuli",
        "tidnu",
        "rano",
        "vecer",
        "odpoledne",
        "dopoledne",
        "mi",
        "me",
        "si",
        "se",
        "to",
        "ten",
        "tom",
        "tim",
        "cem",
        "ohledne",
        "ptal",
        "ptala",
        "ptali",
        "tu",
        "neco",
        "vsechno",
        "vsechni",
        "delal",
        "delali",
        "delala",
        "delo",
        "resil",
        "resili",
        "rikal",
        "rikali",
        "rekl",
        "rekla",
        "rikala",
        "povidali",
        "mluvili",
        "bavili",
        "prosim",
        "luno",
        "spolu",
        "tady",
        "pro",
        "pri",
        "nad",
        "pod",
        "podle",
        "ktere",
        "ktera",
        "kteri",
        "zaznam",
        "zaznamu",
        "historie",
        "historii",
        "chtel",
        "chtela",
        "jestli",
        "nedavno",
        "pondeli",
        "uteri",
        "stredu",
        "ctvrtek",
        "patek",
        "sobotu",
        "nedeli",
        "co",
        "mam",
        "muj",
        "moje",
        "moji",
        "mel",
        "mela",
        "jeho",
        "jeji",
        "bez",
        "nebo",
        "take",
        "ale",
        "ktery",
        "uzivatel",
        "uzivatele",
        "jmenuje",
        "rad",
        "rada",
        "ma",
        "jako",
        "aby",
        "kdiz",
        "pise",
        "vubec",
        "chci",
        "muzes",
        "rekni",
        "mne",
        "the",
    ];
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .filter(|w| !NOISE.contains(&normalize(w).concat().as_str()))
        .map(|w| {
            let length = w.chars().count();
            let ending = match length {
                0..=5 => 1,
                6..=9 => 2,
                _ => 4,
            };
            let stem: String = w.chars().take((length - ending).max(3)).collect();
            // V záznamu může být i anglická věta se stejným slovesem.
            let english: &[&str] = match normalize(w).concat().as_str() {
                "otevrel" | "otevrela" => &["open"],
                "spustil" | "spustila" => &["start", "launch"],
                _ => &[],
            };
            let any = std::iter::once(stem.as_str()).chain(english.iter().copied());
            let any: Vec<String> = any.map(|s| format!("\"{s}\"*")).collect();
            match any.len() {
                1 => any.concat(),
                _ => format!("({})", any.join(" OR ")),
            }
        })
        .collect()
}

/// Minulá doba, o které věta mluví.
fn range(text: &str, now: Now) -> Option<(i64, i64)> {
    let words = normalize(text);
    let has = |w: &str| words.iter().any(|x| x == w);
    let today = now.stamp().div_euclid(DAY);
    // Pondělí je začátek týdne.
    let monday = today - (i64::from(now.weekday) + 6).rem_euclid(7);
    let (from, to) = if has("dnes") || has("dneska") {
        (today, today + 1)
    } else if has("vcera") {
        (today - 1, today)
    } else if has("predevcirem") {
        (today - 2, today - 1)
    } else if has("tiden") || has("tidnu") {
        if words.iter().any(|w| w.starts_with("minul")) {
            (monday - 7, monday)
        } else {
            (monday, today + 1)
        }
    } else {
        const DAYS: [&str; 7] = [
            "nedeli", "pondeli", "uteri", "stredu", "ctvrtek", "patek", "sobotu",
        ];
        let day = DAYS.iter().position(|d| has(d))? as i64;
        let back = (i64::from(now.weekday) - day).rem_euclid(7);
        let back = if back == 0 { 7 } else { back };
        (today - back, today - back + 1)
    };
    Some((from * DAY, to * DAY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::tests::now;

    #[test]
    fn english_question_recalls_the_same() {
        let db = sample();
        let czech = db.recall("co jsme včera řešili", now()).unwrap();
        let english = "what did we talk about yesterday";
        assert!(is_recall(english));
        assert_eq!(db.recall(english, now()).unwrap(), czech);
    }

    #[test]
    fn english_question_finds_english_records() {
        for (records, asked, found, other) in [
            (
                [
                    ("2026-12-22 09:00", "open the calculator"),
                    ("2026-12-23 09:00", "turn off the lights"),
                ],
                "when did I last open the calculator",
                "open the calculator",
                "lights",
            ),
            (
                [
                    ("2026-12-23 09:00", "open Spotify"),
                    ("2026-12-23 10:00", "close Spotify"),
                ],
                "when did I last open Spotify",
                "open Spotify",
                "close",
            ),
        ] {
            let db = Db::in_memory(Store::in_memory());
            for (time, text) in records {
                db.record_at(Now::parse(time).unwrap().stamp(), "uživatel", text);
            }
            let said = db.recall(asked, now()).unwrap().unwrap();
            assert!(said.contains(found) && !said.contains(other), "{said}");
        }
    }

    #[test]
    fn czech_question_finds_the_english_record_too() {
        let db = sample();
        db.record_at(now().stamp() - 60, "uživatel", "open Discord");
        let said = db.recall("kdy jsem naposledy otevřel Discord", now());
        assert!(said.unwrap().unwrap().contains("open Discord"));
    }

    fn sample() -> Db {
        let db = Db::in_memory(Store::in_memory());
        let at = |t: &str| Now::parse(t).unwrap().stamp();
        for (time, kind, text) in [
            ("2026-12-21 09:00", "uživatel", "Otevři Spotify."),
            ("2026-12-21 09:00", "akce", "Otevírám Spotify."),
            ("2026-12-22 14:00", "uživatel", "Jak připojím tiskárnu?"),
            (
                "2026-12-22 14:01",
                "Claude",
                "Tiskárnu připojte kabelem USB.",
            ),
            ("2026-12-23 08:00", "uživatel", "Kolik je hodin?"),
            ("2026-12-23 09:00", "uživatel", "Odinstaluj Skype."),
        ] {
            db.record_at(at(time), kind, text);
        }
        db
    }

    #[test]
    fn vague_question_has_a_topic() {
        let db = sample();
        let topic = |q: &str| db.vague_topic(q, now()).map(|t| t.0);
        assert_eq!(
            topic("co jsme řešili s tím autem").as_deref(),
            Some("s autem")
        );
        assert_eq!(
            topic("o čem jsme mluvili ohledně dovolené v Itálii").as_deref(),
            Some("dovolené v Itálii")
        );
        assert_eq!(topic("co jsme řešili s tiskárnou"), None, "je tam doslova");
        assert_eq!(topic("co jsme včera řešili"), None);
        let meant = vec![Entry {
            at: now().stamp() - DAY,
            kind: "uživatel".into(),
            text: "objednej mě do servisu".into(),
        }];
        let said = db.recall_with("co jsme řešili s tím autem", now(), meant);
        assert!(said.unwrap().unwrap().contains("do servisu"));
    }

    #[test]
    fn search_ignores_accents_endings_and_syntax() {
        let db = sample();
        let texts = |q: &str| -> Vec<String> {
            let found = db.search(q, None, 10).unwrap();
            found.into_iter().map(|e| e.text).collect()
        };
        assert_eq!(texts("tiskarna").len(), 2);
        assert_eq!(
            texts("s tou tiskárnou")[0],
            "Tiskárnu připojte kabelem USB."
        );
        assert_eq!(texts("spotify").len(), 2);
        // Všechna slova najednou nikde nejsou, stačí některé.
        assert_eq!(texts("spotify kabelem").len(), 3);
        assert!(texts("traktor").is_empty());
        for odd in [
            "\"",
            "a* OR (",
            "NEAR(x",
            "text:x",
            "';DROP TABLE events;--",
        ] {
            db.search(odd, None, 10).unwrap();
        }
        assert_eq!(texts("").len(), 6);
    }

    #[test]
    fn questions_about_the_past_are_answered_exactly() {
        let db = sample();
        let ask = |q: &str| db.recall(q, now()).unwrap();
        for (question, answer) in [
            (
                "Co jsme včera řešili?",
                "Včera ve 14:00 „Jak připojím tiskárnu?“.",
            ),
            (
                "Kdy jsem naposledy otevřel Spotify?",
                "Naposledy v pondělí 21. prosince v 9:00: „Otevři Spotify“.",
            ),
            (
                "Co jsi mi poradil s tiskárnou?",
                "Včera ve 14:01 „Tiskárnu připojte kabelem USB“.",
            ),
            (
                "Co jsme řešili tento týden?",
                "V pondělí 21. prosince v 9:00 „Otevři Spotify“, včera ve 14:00 \
                 „Jak připojím tiskárnu?“, dnes v 8:00 „Kolik je hodin?“, v 9:00 \
                 „Odinstaluj Skype“.",
            ),
            (
                "Co jsem chtěl odinstalovat?",
                "Dnes v 9:00 „Odinstaluj Skype“.",
            ),
            ("Co jsme říkali o autě?", NOTHING.0),
            ("Co jsme dělali minulý týden?", NOTHING.0),
        ] {
            assert_eq!(ask(question).as_deref(), Some(answer), "{question}");
        }
        assert_eq!(ask("Proč jsme včera řešili tiskárnu?"), None);
        for i in 0..9 {
            db.record_at(now().stamp() + i, "uživatel", "Zesil");
        }
        let long = ask("Co jsem dneska říkal?").unwrap();
        assert_eq!(
            long.matches("dnes").count() + long.matches("Dnes").count(),
            1
        );
        assert!(long.ends_with("ještě 6."), "{long}");
    }

    #[test]
    fn past_topics_and_progress_are_known() {
        let db = Db::in_memory(Store::in_memory());
        let now = Now::local();
        let at = |days: i64| now.stamp() - days * DAY - 7200;
        for (days, said, claude) in [
            (0, "zesil to prosím trochu víc", false),
            (1, "jak se nejlíp naučit rust", true),
            (1, "co si myslíš o zimě", false),
            (9, "kdo vyhrál včera tu ligu", true),
        ] {
            db.record_at(at(days), "uživatel", said);
            if claude {
                db.record_at(at(days), HANDOFF, &format!("důvod: {said}"));
            }
        }
        assert_eq!(db.topics_at(now).unwrap(), ["jak se nejlíp naučit rust"]);
        let progress = db.progress(now).unwrap();
        assert!(
            progress.contains("66 procent z 3 vět") && progress.contains("zlepšuji"),
            "{progress}"
        );
    }

    #[test]
    fn recall_is_about_us_not_about_the_world() {
        for text in [
            "Co jsme včera řešili?",
            "Na co jsem se tě ptal v pondělí?",
            "Kdy jsem naposledy otevřel Spotify?",
            "Co jsi dneska dělal?",
            "Podívej se do záznamu na tiskárnu.",
        ] {
            assert!(is_recall(text), "{text}");
        }
        for text in [
            "Kdo naposledy vyhrál mistrovství světa?",
            "Jsem unavený.",
            "Kolik jsem utratil?",
            "Chtěl bych vypnout zvuk.",
            "Co jsi zač?",
        ] {
            assert!(!is_recall(text), "{text}");
        }
    }

    #[test]
    fn survives_restart_forgets_old_and_can_be_cleared() {
        let dir = std::env::temp_dir().join(format!("luna-zaznam-{}", std::process::id()));
        let path = dir.join("jarvis.db");
        let store = Store::in_memory();
        let now = Now::local().stamp();
        let db = Db::open(&path, store.clone()).unwrap();
        db.record_at(now - 400 * DAY, "uživatel", "pradávné tajemství");
        db.record_at(now, "uživatel", "čerstvé tajemství");
        drop(db);
        let db = Db::open(&path, store.clone()).unwrap();
        assert_eq!(db.search("tajemství", None, 9).unwrap().len(), 1);

        store.change(|s| s.zaznam = false).unwrap();
        db.record("uživatel", "tohle se nemá zapsat");
        assert!(db.search("zapsat", None, 9).unwrap().is_empty());

        db.save("seznam", &["a"]).unwrap();
        db.clear().unwrap();
        assert_eq!(db.load::<String>("seznam").unwrap(), ["a"]);
        assert!(db.load::<String>("jiný").unwrap().is_empty());
        assert!(db.search("", None, 9).unwrap().is_empty());
        drop(db);
        for file in std::fs::read_dir(&dir).unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            let secret = "tajemství".as_bytes();
            assert!(!bytes.windows(secret.len()).any(|w| w == secret));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_database_is_encrypted_with_everything_in_it() {
        let dir = std::env::temp_dir().join(format!("luna-sifra-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("jarvis.db");
        let store = Store::in_memory();
        let secret = "tajemství";
        {
            let plain = Connection::open(&path).unwrap();
            plain
                .query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))
                .unwrap();
            let db = Db::with(plain, store.clone(), None).unwrap();
            db.record("uživatel", secret);
            db.save("seznam", &["a"]).unwrap();
        }
        assert!(is_plain(&path).unwrap());
        let db = Db::open(&path, store.clone()).unwrap();
        assert_eq!(db.search(secret, None, 9).unwrap().len(), 1);
        assert_eq!(db.load::<String>("seznam").unwrap(), ["a"]);

        let copy = dir.join("kopie.db");
        db.copy_to(&copy).unwrap();
        let key = db.key().unwrap().clone();
        assert!(check(&copy, &Key::random().unwrap()).is_err());
        assert_eq!(
            unlock(&copy, &key)
                .unwrap()
                .query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        // Čitelná věta nesmí zůstat v žádném souboru, ani dokud Luna běží.
        for file in std::fs::read_dir(&dir).unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
        drop(db);
        std::fs::remove_file(dir.join(vault::FILE)).unwrap();
        let refused = Db::open(&path, store).err().unwrap().to_string();
        assert!(refused.contains("záchranný klíč"), "{refused}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn english_history_counts_the_same() {
        use crate::reply::{Lang, within};

        let db = Db::in_memory(Store::in_memory());
        db.record("akce", "Otevírám Spotify.");
        db.record("akce", "Opening Spotify.");
        assert_eq!(db.favourite_apps().unwrap(), [("Spotify".to_string(), 2)]);

        // Dřívější „o tom nic nemám“ se jako nález nevrátí v žádné řeči.
        let now = Now::local();
        let old = |text: &str| Entry {
            at: now.stamp() - 60,
            kind: "Luna".into(),
            text: text.into(),
        };
        let meant = vec![
            old("V záznamu o tom nic nemám."),
            old("I have nothing about that in the records."),
        ];
        for (lang, nothing) in [
            (Lang::Cs, "V záznamu o tom nic nemám."),
            (Lang::En, "I have nothing about that in the records."),
        ] {
            let found = within(lang, || {
                db.recall_with("co jsme říkali o autě", now, meant.clone())
            });
            assert_eq!(found.unwrap().unwrap(), nothing);
        }
    }
}
