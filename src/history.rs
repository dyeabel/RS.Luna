//! Historie rozhovorů. Skládá se ze záznamu v databázi, takže přežije vypnutí a platí pro ni
//! totéž co pro záznam: anonymní režim v ní není a co se četlo z okna, je tam jen poznámkou.

pub mod labels;

use anyhow::{Context, Result};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    feed::{Entry, Feed, Kind, Picture},
    matcher::normalize,
    reflection::MARK,
    reply::{Lang, within},
};

/// Po takové pauze začíná nový rozhovor.
pub const PAUSE: i64 = 30 * 60;
/// Z kolika posledních vět se seznam skládá.
const LOOKED: usize = 20_000;
/// Druh události s nakresleným obrázkem. Vedle popisu je cesta k souboru.
// jen česky: druh události v záznamu
pub const PICTURE: &str = "obrázek";
/// Kde uživatel začal novou konverzaci nebo navázal na starší, viz [`Db::load`].
pub(crate) const STARTS: &str = "zacatky_rozhovoru";
const NAME: usize = 60;
/// Události, ze kterých se rozhovor skládá. `?1` je [`PICTURE`].
// jen česky: druh události
const USER: &str = "uživatel";
// jen česky: dotaz do záznamu
const SPOKEN: &str = "(kind IN ('uživatel', 'Luna', 'Claude', ?1)
    OR kind = 'akce' AND text NOT LIKE 'Nepovedlo se%')";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Start {
    /// Poslední událost, která ještě patří k předchozímu rozhovoru.
    po: i64,
    /// První událost rozhovoru, na který se navázalo.
    k: Option<i64>,
}

/// Jeden rozhovor v seznamu.
#[derive(Debug, Clone, PartialEq)]
pub struct Talk {
    /// Odkud kam sahá v záznamu. Když na něj uživatel navázal později, má víc částí.
    pub parts: Vec<(i64, i64)>,
    pub at: i64,
    /// Kdy zazněla poslední věta.
    pub until: i64,
    /// Čím ho uživatel začal.
    pub name: String,
    /// Kolik vět v něm uživatel řekl.
    pub said: usize,
    /// Uživatel si ho připnul nahoru.
    pub pinned: bool,
}

/// Místo, kde zaznělo hledané slovo.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub before: String,
    pub word: String,
    pub after: String,
}

impl Talk {
    /// Podle první události se rozhovor pozná, i když mezitím přibyly další.
    pub fn id(&self) -> i64 {
        self.parts[0].0
    }

    /// Patří do něj některá z událostí? Ty jsou seřazené.
    fn holds(&self, events: &[i64]) -> bool {
        self.parts.iter().any(|(from, to)| {
            let next = events.partition_point(|e| e < from);
            events.get(next).is_some_and(|e| e <= to)
        })
    }
}

/// Rozhovory tak, jak je ukazuje seznam: připnuté napřed.
pub fn listed(db: &Db, query: &str) -> Result<Vec<Talk>> {
    let mut all = talks(db, query)?;
    all.sort_by_key(|t| !t.pinned);
    Ok(all)
}

/// Poslední místo v rozhovoru, kde zazněla slova dotazu. `None`, když jsou jen v názvu.
pub fn found(db: &Db, talk: &Talk, query: &str) -> Result<Option<Found>> {
    for part in talk.parts.iter().rev() {
        let Some(text) = db.snippet(query, *part)? else {
            continue;
        };
        let (before, rest) = text.split_once(crate::db::MARKED.0).unwrap_or(("", &text));
        let (word, after) = rest.split_once(crate::db::MARKED.1).unwrap_or((rest, ""));
        let plain = |text: &str| text.replace([crate::db::MARKED.0, crate::db::MARKED.1], "");
        return Ok(Some(Found {
            before: plain(before),
            word: word.into(),
            after: plain(after),
        }));
    }
    Ok(None)
}

/// Rozhovory od nejnovějšího. S `query` jen ty, ve kterých ta slova zazněla nebo jsou v názvu.
pub fn talks(db: &Db, query: &str) -> Result<Vec<Talk>> {
    let starts: Vec<Start> = db.load(STARTS)?;
    let found = match query.trim() {
        "" => None,
        query => Some(db.ids_with(query)?),
    };
    let lock = db.lock();
    let mut select = lock.prepare_cached(&format!(
        "SELECT id, at, kind, substr(text, 1, 200) FROM events
         WHERE {SPOKEN} ORDER BY id DESC LIMIT ?2"
    ))?;
    let rows = select.query_map(params![PICTURE, LOOKED as i64], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut rows = rows.collect::<Result<Vec<_>, _>>()?;
    rows.reverse();
    let mut all: Vec<Talk> = Vec::new();
    // Rozhovor, do kterého se právě přidává, a poslední událost v něm.
    let (mut current, mut last) = (0, None::<(i64, i64)>);
    let mut starts = starts.into_iter().peekable();
    for (id, at, kind, text) in rows {
        // Provedená akce je odpověď na větu před ní. Sama rozhovor nezačne, třeba kliknutí v plánu.
        if kind == "akce" {
            let new = starts.peek().is_some_and(|s| s.po < id);
            if let Some((_, before)) = last.filter(|l| !new && at - l.1 <= PAUSE) {
                let talk = &mut all[current];
                talk.until = at.max(before);
                if let Some(part) = talk.parts.last_mut() {
                    part.1 = id;
                }
                last = Some((id, at));
            }
            continue;
        }
        let mut start = None;
        while let Some(passed) = starts.next_if(|s| s.po < id) {
            start = Some(passed);
        }
        let joins = start.and_then(|s| all.iter().position(|t| Some(t.id()) == s.k));
        let paused = last.is_none_or(|(_, before)| at - before > PAUSE);
        if let Some(older) = joins {
            current = older;
            all[current].parts.push((id, id));
        } else if start.is_some() || paused {
            current = all.len();
            all.push(Talk {
                parts: vec![(id, id)],
                at,
                until: at,
                name: String::new(),
                said: 0,
                pinned: false,
            });
        }
        last = Some((id, at));
        let talk = &mut all[current];
        talk.until = at;
        if let Some(part) = talk.parts.last_mut() {
            part.1 = id;
        }
        if kind == USER {
            talk.said += 1;
            if talk.name.is_empty() {
                talk.name = name(&text);
            }
        }
    }
    drop(select);
    drop(lock);
    labels::apply(db, &mut all)?;
    let words = normalize(query);
    let named = |talk: &Talk| {
        let name = normalize(&talk.name);
        words.iter().all(|w| name.iter().any(|n| n.starts_with(w)))
    };
    // Samotné připomínky a upozornění rozhovor nejsou.
    all.retain(|t| {
        t.said > 0
            && found
                .as_ref()
                .is_none_or(|ids| t.holds(ids) || !words.is_empty() && named(t))
    });
    all.sort_by_key(|t| std::cmp::Reverse((t.until, t.id())));
    Ok(all)
}

/// Který z rozhovorů právě běží. Po „nová konverzace“ žádný.
pub fn live(db: &Db) -> Result<Option<i64>> {
    let starts: Vec<Start> = db.load(STARTS)?;
    let all = talks(db, "")?;
    let id = match starts.last() {
        Some(s) if s.k.is_some() && db.last_id()? == s.po => s.k,
        start => all
            .first()
            .filter(|t| start.is_none_or(|s| t.parts.last().is_some_and(|p| p.1 > s.po)))
            .map(Talk::id),
    };
    Ok(id)
}

/// „Luno, jaké bude zítra počasí?“ → „Jaké bude zítra počasí?“
fn name(text: &str) -> String {
    let called = crate::wake::addressed(text).filter(|rest| !rest.trim().is_empty());
    let said = called.as_deref().unwrap_or(text).trim();
    let mut letters = said.chars();
    let mut name: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(letters.by_ref().take(NAME - 1))
        .collect();
    if letters.next().is_some() {
        name.truncate(name.trim_end().len());
        name.push('…');
    }
    name
}

/// Celý rozhovor tak, jak ho ukázalo okno.
pub fn read(db: &Db, talk: &Talk) -> Result<Vec<Entry>> {
    let mut all = Vec::new();
    for part in &talk.parts {
        all.extend(read_part(db, *part)?);
    }
    Ok(all)
}

fn read_part(db: &Db, (from, to): (i64, i64)) -> Result<Vec<Entry>> {
    let lock = db.lock();
    let mut select = lock.prepare_cached(&format!(
        "SELECT id, at, kind, text, shown FROM events
         WHERE id BETWEEN ?2 AND ?3 AND {SPOKEN} ORDER BY id"
    ))?;
    let rows = select.query_map(params![PICTURE, from, to], |r| {
        let (id, at): (i64, i64) = (r.get(0)?, r.get(1)?);
        let kind: String = r.get(2)?;
        let (text, shown): (String, Option<String>) = (r.get(3)?, r.get(4)?);
        let mut entry = Entry {
            kind: match kind.as_str() {
                "uživatel" => Kind::User, // jen česky: druh události
                PICTURE => Kind::Picture,
                _ => Kind::Luna,
            },
            time: Now::from_stamp(at).time(),
            by_claude: kind == "Claude",
            formatted: false,
            picture: None,
            english: None,
            text,
        };
        match (entry.kind, shown) {
            (Kind::Picture, path) => {
                let png = path.as_ref().and_then(|p| std::fs::read(p).ok());
                entry.picture = png.map(|png| Picture {
                    // Čísla obrázků z běžícího rozhovoru jdou od nuly nahoru, viz [`event_of`].
                    id: usize::MAX - id as usize,
                    png: png.into(),
                    path,
                    about: String::new(),
                });
            }
            (_, Some(shown)) => (entry.text, entry.formatted) = (shown, true),
            _ => {}
        }
        Ok(entry)
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Rozhovor podle [`Talk::id`].
pub fn find(db: &Db, id: i64) -> Result<Talk> {
    let found = talks(db, "")?.into_iter().find(|t| t.id() == id);
    found.context(crate::say!(
        "ten rozhovor už tu není",
        "that conversation is not here any more"
    ))
}

/// Událost, ze které je obrázek přečtený funkcí [`read`].
pub fn event_of(picture: &Picture) -> i64 {
    (usize::MAX - picture.id) as i64
}

/// Nakreslený obrázek z rozhovoru. `None`, když už soubor není.
pub fn picture(db: &Db, event: i64) -> Option<Vec<u8>> {
    let select = "SELECT shown FROM events WHERE id = ?1 AND kind = ?2";
    let path: Option<String> = db
        .lock()
        .query_row(select, params![event, PICTURE], |r| r.get(0))
        .ok()?;
    std::fs::read(path?).ok()
}

/// Otázky a odpovědi, na které jde navázat, nejstarší první.
pub fn exchanges(entries: &[Entry], most: usize) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for entry in entries {
        match entry.kind {
            Kind::User | Kind::Phone => out.push((entry.text.clone(), String::new())),
            Kind::Luna => {
                if let Some((_, answer)) = out.last_mut() {
                    if !answer.is_empty() {
                        answer.push(' ');
                    }
                    *answer += &entry.text;
                }
            }
            _ => {}
        }
    }
    out.retain(|(_, answer)| !answer.is_empty());
    out.drain(..out.len().saturating_sub(most));
    out
}

/// Po spuštění ukáže poslední rozhovor, ať je vidět, kde uživatel skončil.
pub fn show_last(db: &Db, feed: &Feed) {
    // Staré rozhovory se při spuštění mažou, viz `zaznam_dni`.
    let tidied =
        talks(db, "").and_then(|all| labels::keep_only(db, |id| all.iter().any(|t| t.id() == id)));
    if let Err(e) = tidied {
        crate::problem!("historie: {e:#}"; "history: {e:#}");
    }
    if db.is_anonymous() {
        return;
    }
    let last = talks(db, "").and_then(|all| {
        let Some(last) = all.first() else {
            return Ok(None);
        };
        Ok(Some((last.at, read(db, last)?)))
    });
    match last {
        Ok(Some((at, entries))) => {
            // Co se stihlo stát při spouštění, patří až za něj.
            let now = feed.entries();
            let from = Now::from_stamp(at);
            let note = |text: String, time: String| Entry {
                kind: Kind::Note,
                text,
                time,
                by_claude: false,
                formatted: false,
                picture: None,
                english: None,
            };
            let [date, english] = [Lang::Cs, Lang::En].map(|lang| within(lang, || from.date()));
            let mut all = vec![Entry {
                english: Some(english),
                ..note(date, from.time())
            }];
            all.extend(entries);
            const RESTARTED: crate::reply::Text = crate::reply::Text("Znovu spuštěno", "Restarted");
            all.push(Entry {
                english: Some(RESTARTED.1.into()),
                ..note(RESTARTED.0.into(), Now::local().time())
            });
            all.extend(now);
            feed.restore(all);
        }
        Ok(None) => {}
        Err(e) => crate::problem!("historie: {e:#}"; "history: {e:#}"),
    }
}

/// Další věta už patří do nového rozhovoru, i když přijde hned. S `older` zas do toho staršího.
pub fn begin(db: &Db, older: Option<&Talk>) {
    if !db.store().get().zaznam || db.is_anonymous() {
        return;
    }
    let done = db.last_id().and_then(|po| {
        let mut starts: Vec<Start> = db.load(STARTS)?;
        starts.retain(|s| s.po < po);
        starts.push(Start {
            po,
            k: older.map(Talk::id),
        });
        // Dávné začátky oddělí i pauza.
        starts.drain(..starts.len().saturating_sub(1000));
        db.save(STARTS, &starts)
    });
    if let Err(e) = done {
        crate::problem!("historie: {e:#}"; "history: {e:#}");
    }
}

/// Smaže rozhovor i s tím, co se během něj dělo.
pub fn forget(db: &Db, talk: &Talk) -> Result<()> {
    let lock = db.lock();
    for (from, to) in &talk.parts {
        // Za poslední větou bývá ještě chyba nebo důvod, proč šla ke Claudovi. Opisuje ji.
        lock.execute(
            &format!(
                "DELETE FROM events WHERE id >= ?2
                 AND id < coalesce((SELECT min(id) FROM events WHERE id > ?3 AND {SPOKEN}), ?4)
                 AND (id <= ?3 OR at <= (SELECT at FROM events WHERE id = ?3) + ?5)"
            ),
            params![PICTURE, from, to, i64::MAX, PAUSE],
        )?;
    }
    // Smazané věty nesmí zůstat ani v pomocném souboru.
    lock.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    drop(lock);
    // Čísla událostí smazaných z konce dostanou ty další. Značky by je minuly.
    let last = db.last_id()?;
    if db.load::<i64>(MARK)?.first().is_some_and(|m| *m > last) {
        db.save(MARK, &[last])?;
    }
    let mut starts: Vec<Start> = db.load(STARTS)?;
    starts.iter_mut().for_each(|s| s.po = s.po.min(last));
    db.save(STARTS, &starts)?;
    labels::keep_only(db, |id| id != talk.id())
}

/// Nadpis skupiny v seznamu.
pub fn group(talk: &Talk, now: Now) -> &'static str {
    match talk.pinned {
        true => crate::reply::Text("Připnuté", "Pinned").now(),
        false => age(talk, now),
    }
}

/// Jak je rozhovor starý.
pub fn age(talk: &Talk, now: Now) -> &'static str {
    let day = |at: i64| at.div_euclid(crate::clock::DAY);
    match day(now.stamp()) - day(talk.until) {
        ..=0 => crate::reply::Text("Dnes", "Today").now(),
        1 => crate::reply::Text("Včera", "Yesterday").now(),
        2..=6 => crate::reply::Text("Posledních 7 dní", "Last 7 days").now(),
        7..=29 => crate::reply::Text("Posledních 30 dní", "Last 30 days").now(),
        _ => crate::reply::Text("Starší", "Older").now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    fn sample() -> (Db, i64) {
        let db = Db::in_memory(Store::in_memory());
        let start = Now::parse("2026-12-20 09:00").unwrap().stamp();
        for (minute, kind, text) in [
            (0, "uživatel", "Luno, jaké je hlavní město Norska?"),
            (0, "Luna", "Hlavní město Norska je Oslo."),
            (2, "uživatel", "a kolik má obyvatel"),
            (2, "proč Claude", "potřebuje internet: a kolik má obyvatel"),
            (3, "Claude", "Asi sedm set tisíc."),
            (200, "Luna", "Připomínám: zubař."),
            (500, "uživatel", "nakresli hrocha"),
            (501, "Luna", "Hotovo."),
        ] {
            db.record_at(start + minute * 60, kind, text);
        }
        (db, start)
    }

    #[test]
    fn talks_are_split_by_pauses() {
        let (db, start) = sample();
        let all = talks(&db, "").unwrap();
        let names: Vec<_> = all.iter().map(|t| (t.name.as_str(), t.said)).collect();
        assert_eq!(
            names,
            [("Nakresli hrocha", 1), ("Jaké je hlavní město Norska?", 2)]
        );
        assert_eq!(all[1].at, start);
        let found = talks(&db, "obyvatel").unwrap();
        assert_eq!(found, [all[1].clone()]);
        assert!(talks(&db, "žirafa").unwrap().is_empty());
        let now = Now::from_stamp(start + 26 * 3600);
        assert_eq!(age(&all[0], now), "Včera");
        // Hledání ukáže, kde to zaznělo, a najde i název.
        let place = super::found(&db, &all[1], "obyvatel").unwrap().unwrap();
        assert_eq!(
            (place.before.as_str(), place.word.as_str()),
            ("a kolik má ", "obyvatel")
        );
        labels::rename(&db, &all[1], "Severské země").unwrap();
        labels::pin(&db, &all[1], true).unwrap();
        let named = listed(&db, "sever").unwrap();
        assert_eq!(named.len(), 1);
        assert!(super::found(&db, &named[0], "sever").unwrap().is_none());
        let all = listed(&db, "").unwrap();
        assert_eq!(
            (all[0].name.as_str(), group(&all[0], now)),
            ("Severské země", "Připnuté")
        );
        // Na čem se naposledy skončilo, připnutí nemění.
        assert_eq!(talks(&db, "").unwrap()[0].name, "Nakresli hrocha");
    }

    #[test]
    fn talk_is_shown_continued_and_forgotten() {
        let (db, start) = sample();
        db.record_shown(
            start + 502 * 60,
            "Claude",
            "Kód.",
            Some("**Kód.**\n\n```\nx\n```"),
        );
        db.record_shown(
            start + 503 * 60,
            PICTURE,
            "hroch",
            Some("C:/neni/hroch.png"),
        );
        let all = talks(&db, "").unwrap();
        let shown = read(&db, &all[0]).unwrap();
        assert_eq!(shown.len(), 4);
        assert!(shown[2].formatted && shown[2].by_claude && shown[2].text.contains("```"));
        // Smazaný soubor rozhovor nerozbije.
        assert!(shown[3].kind == Kind::Picture && shown[3].picture.is_none());
        let talked = exchanges(&read(&db, &all[1]).unwrap(), 5);
        assert_eq!(
            talked[1],
            ("a kolik má obyvatel".into(), "Asi sedm set tisíc.".into())
        );
        forget(&db, &all[1]).unwrap();
        assert_eq!(talks(&db, "").unwrap(), all[..1]);
        assert!(db.search("Norska", None, 5).unwrap().is_empty());

        // Nejnovější rozhovor odejde i s tím, co je v záznamu až za poslední větou.
        db.record_at(start + 504 * 60, crate::db::HANDOFF, "nejde: tajný hroch");
        db.record_at(start + 504 * 60, "chyba", "tajný hroch se nepovedl");
        // Tohle už se dělo jindy.
        db.record_at(start + 900 * 60, "chyba", "není síť");
        db.save(MARK, &[db.last_id().unwrap()]).unwrap();
        begin(&db, None);
        forget(&db, &all[0]).unwrap();
        assert!(db.search("hroch", None, 5).unwrap().is_empty());
        let left = "SELECT group_concat(text) FROM events WHERE kind IN ('chyba', 'proč Claude')";
        let left: String = db.lock().query_row(left, [], |r| r.get(0)).unwrap();
        assert_eq!(left, "není síť");
        db.lock().execute("DELETE FROM events", []).unwrap();
        db.record_at(start, "uživatel", "ahoj");
        db.record_at(start, "Luna", "Dobrý den.");
        let only = talks(&db, "").unwrap();
        db.save(MARK, &[2]).unwrap();
        begin(&db, None);
        forget(&db, &only[0]).unwrap();
        // Další věty dostanou stejná čísla a nesmí se přeskočit.
        for text in ["jedna", "dvě", "tři"] {
            db.record_at(start + 60, "uživatel", text);
        }
        let mark = db.load::<i64>(MARK).unwrap()[0];
        assert_eq!(db.since(mark, 9).unwrap().unwrap().1.len(), 3);
        assert_eq!(talks(&db, "").unwrap().len(), 1);
    }

    #[test]
    fn talk_can_be_begun_and_picked_up_again() {
        let (db, start) = sample();
        assert_eq!(live(&db).unwrap(), Some(talks(&db, "").unwrap()[0].id()));
        begin(&db, None);
        assert_eq!(live(&db).unwrap(), None);
        db.record_at(start + 502 * 60, "uživatel", "kolik je hodin");
        let all = talks(&db, "").unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(live(&db).unwrap(), Some(all[0].id()));
        // Navázání na Norsko patří k Norsku, i když mezitím byly jiné rozhovory.
        begin(&db, Some(&all[2]));
        assert_eq!(live(&db).unwrap(), Some(all[2].id()));
        db.record_at(start + 504 * 60, "uživatel", "a jakou má měnu");
        db.record_at(start + 504 * 60, "Luna", "Norskou korunu.");
        let now = talks(&db, "").unwrap();
        assert_eq!((now.len(), now[0].id(), now[0].said), (3, all[2].id(), 3));
        let read = read(&db, &now[0]).unwrap();
        let ends = (&read[0].text, &read[read.len() - 1].text);
        assert_eq!(ends.1, "Norskou korunu.");
        assert!(ends.0.contains("Norska"));
        assert_eq!(talks(&db, "korunu").unwrap(), now[..1]);
    }

    #[test]
    fn finished_action_is_the_answer() {
        let (db, start) = sample();
        begin(&db, None);
        // Kliknutí v plánu rozhovor nezačne a nepovedená akce v něm není.
        db.record_at(start + 600 * 60, "akce", "Úkol je hotový.");
        assert_eq!(talks(&db, "").unwrap().len(), 2);
        db.record_at(start + 601 * 60, "uživatel", "nastav časovač na hodinu");
        db.record_at(start + 601 * 60, "akce", "Nepovedlo se Timer: chyba");
        db.record_at(start + 601 * 60, "akce", "Časovač na 1 hodinu běží.");
        let all = talks(&db, "").unwrap();
        assert_eq!((all.len(), all[0].said), (3, 1));
        let shown = read(&db, &all[0]).unwrap();
        let shown: Vec<_> = shown.iter().map(|e| (e.kind, e.text.as_str())).collect();
        assert_eq!(
            shown,
            [
                (Kind::User, "nastav časovač na hodinu"),
                (Kind::Luna, "Časovač na 1 hodinu běží.")
            ]
        );
        assert_eq!(live(&db).unwrap(), Some(all[0].id()));
    }

    #[test]
    fn last_talk_is_back_after_a_restart() {
        let (db, _) = sample();
        let feed = Feed::default();
        feed.push(Kind::Note, "Claude je připojený.");
        show_last(&db, &feed);
        let texts: Vec<String> = feed.entries().into_iter().map(|e| e.text).collect();
        assert_eq!(texts[1..3], ["nakresli hrocha", "Hotovo."]);
        // Datum rozhovoru a poznámka o spuštění mají i anglickou podobu.
        let all = feed.entries();
        let shown = |lang, at: usize| crate::reply::within(lang, || all[at].shown().to_string());
        let (cs, en) = (crate::reply::Lang::Cs, crate::reply::Lang::En);
        assert!(
            shown(cs, 0).starts_with("neděle 20. prosince"),
            "{}",
            shown(cs, 0)
        );
        assert!(shown(en, 0).starts_with("Sunday"), "{}", shown(en, 0));
        assert_eq!(shown(en, texts.len() - 2), "Restarted");
        assert_eq!(texts.last().unwrap(), "Claude je připojený.");
        // Prázdný záznam okno nechá, jak je.
        let feed = Feed::default();
        show_last(&Db::in_memory(Store::in_memory()), &feed);
        assert!(feed.is_empty());
    }

    /// Seznam se skládá při každé nové větě, okno kvůli němu nesmí škubnout.
    #[test]
    #[ignore = "měření"]
    fn long_history_is_quick() {
        let dir = std::env::temp_dir().join(format!("luna-historie-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir.join("zkouska.db"), Store::in_memory()).unwrap();
        db.lock().execute_batch("BEGIN").unwrap();
        for i in 0..30_000 {
            let kind = ["uživatel", "Luna"][i % 2];
            let text = format!("věta číslo {i} o tom, jaké bude počasí a co je v plánu");
            let pauses = i as i64 / 10 * 7200;
            db.record_at(1_700_000_000 + i as i64 * 20 + pauses, kind, &text);
        }
        db.lock().execute_batch("COMMIT").unwrap();
        for query in ["", "počasí", "29999"] {
            let start = std::time::Instant::now();
            let found = talks(&db, query).unwrap().len();
            println!("{query:?}: {found} rozhovorů za {:?}", start.elapsed());
        }
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
