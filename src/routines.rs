//! Rutiny: povel, který Luna sama provede v určený čas („každý všední den v osm mi řekni
//! počasí a úkoly“).
//!
//! Ukládá se věta, ne akce. V určený čas se vyřídí, jako by ji uživatel zrovna řekl, takže na
//! všechno, co chce svolení, se Luna zeptá i tehdy. Rutinu zakládá jen uživatel svým hlasem
//! nebo psaním, Claude ani místní model na to nástroj nemají.

use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    guard,
    matcher::{is_negated, normalize, word_similarity},
    reminders::{Moved, move_time, pass, soon},
    reply::{self, Lang, Text},
    say,
    tasks::has_more_days,
    undo::Change,
    when::{self, Found, Repeat, When},
    wording::{self, Kind},
};

const TABLE: &str = "rutiny";
const MAX: usize = 30;
const MAX_LENGTH: usize = 300;
/// Když počítač v určený čas neběžel, provede se nejvýš o tolik později. Ztlumit zvuk
/// o půl dne později už nikdo nechce.
const LATE: i64 = 30 * 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    /// Kdy je na řadě, „2026-12-24 08:00:00“, místní čas
    pub(crate) kdy: String,
    pub(crate) veta: String,
    pub(crate) opakovat: Repeat,
    /// Odložený nejbližší výskyt, viz [`crate::reminders::Reminder`].
    #[serde(default)]
    pub(crate) odlozeno: Option<String>,
    /// Řeč, ve které byla založená. Uložená věta může být česky i u anglicky založené.
    #[serde(default)]
    pub(crate) jazyk: Lang,
}

impl Routine {
    /// Podle čeho se pozná, že je to pořád ona.
    pub(crate) fn id(&self) -> String {
        format!("{} {} {:?}", self.kdy, self.veta, self.opakovat)
    }

    pub(crate) fn at(&self) -> i64 {
        Now::parse(&self.kdy).map_or(0, Now::stamp)
    }

    /// Bližší z řádného a odloženého času.
    fn next_at(&self) -> i64 {
        let later = self.odlozeno.as_deref().and_then(|t| Now::parse(t).ok());
        later.map_or(self.at(), |later| later.stamp().min(self.at()))
    }

    /// „každý den v 8:00: řekni počasí“
    pub(crate) fn said(&self, now: Now) -> String {
        let when = when::describe(self.at(), self.opakovat, now);
        format!("{when}: {}", self.veta)
    }
}

pub struct Routines {
    db: Db,
    list: Mutex<Vec<Routine>>,
}

impl Routines {
    pub fn open(db: Db) -> Result<Self> {
        let list: Vec<Routine> = db.load(TABLE)?;
        for r in &list {
            for at in std::iter::once(&r.kdy).chain(&r.odlozeno) {
                Now::parse(at).with_context(|| format!("rutina „{}“", r.veta))?;
            }
        }
        Ok(Self {
            db,
            list: Mutex::new(list),
        })
    }

    fn save(&self, list: &mut Vec<Routine>, mut next: Vec<Routine>) -> Result<()> {
        next.sort_by_key(Routine::next_at);
        self.db.save(TABLE, &next)?;
        *list = next;
        Ok(())
    }

    pub fn add(&self, plan: Plan, now: Now) -> Result<String> {
        ensure!(
            plan.sentence.chars().count() <= MAX_LENGTH,
            say!(
                "příliš dlouhé, nejvýš {MAX_LENGTH} znaků",
                "too long, at most {MAX_LENGTH} characters"
            )
        );
        let mut list = self.list.lock().unwrap();
        ensure!(
            list.len() < MAX,
            say!(
                "rutin je už příliš mnoho",
                "there are too many routines already"
            )
        );
        let mut next = list.clone();
        next.push(Routine {
            kdy: Now::from_stamp(plan.at).written(),
            veta: plan.sentence.clone(),
            opakovat: plan.repeat,
            odlozeno: None,
            jazyk: reply::current(),
        });
        self.save(&mut list, next)?;
        let when = when::describe(plan.at, plan.repeat, now);
        Ok(say!(
            "Dobře, {when} provedu: {}. Zrušíte to slovy zruš rutinu.",
            "Okay, {when} I will run: {}. To cancel it, say cancel the routine.",
            plan.sentence
        ))
    }

    /// Věta, která je teď na řadě. Volá se, jen když se dá hned vyřídit.
    #[cfg(test)]
    pub fn due(&self, now: Now) -> Option<String> {
        self.due_in(now).map(|(sentence, _)| sentence)
    }

    /// Jako `due`, a řeč, ve které byla rutina založená.
    pub fn due_in(&self, now: Now) -> Option<(String, Lang)> {
        let mut list = self.list.lock().unwrap();
        let ready = list.iter().position(|r| r.next_at() <= now.stamp())?;
        let mut next = list.clone();
        let routine = &mut next[ready];
        let planned = pass(
            &mut routine.kdy,
            &mut routine.odlozeno,
            routine.opakovat,
            now,
        )?;
        let sentence = (routine.veta.clone(), routine.jazyk);
        // Bez zápisu by se po restartu provedla znovu.
        if let Err(e) = self.save(&mut list, next) {
            crate::problem!("rutiny nejdou uložit: {e:#}"; "the routines cannot be saved: {e:#}");
            return None;
        }
        (now.stamp() - planned <= LATE).then_some(sentence)
    }

    /// Posune jen nejbližší provedení, řada běží dál ve svůj čas.
    pub fn postpone(&self, id: &str, to: Moved, now: Now) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        let mut next = list.clone();
        let r = next.iter_mut().find(|r| r.id() == id);
        let r = r.context(missing())?;
        let new = move_time(&mut r.kdy, &mut r.odlozeno, r.opakovat, to, now, false)?;
        let said = say!(
            "Jen jednou provedu {}: {}. Pak zase {}.",
            "Just this once I will run it {}: {}. Then again {}.",
            soon(new, now),
            r.veta.trim_end_matches(['.', '!']),
            when::describe(r.at(), r.opakovat, now)
        );
        self.save(&mut list, next)?;
        Ok(said)
    }

    pub fn all(&self) -> Vec<Routine> {
        self.list.lock().unwrap().clone()
    }

    /// Pořadí v [`Self::all`] u rutin, které měly být opakovaný úkol nebo návyk. Jednorázový
    /// povel je odklad a víc dní v týdnu úkol neumí, ty se rutinou zakládají schválně.
    pub fn misplaced(&self) -> Vec<usize> {
        let list = self.list.lock().unwrap();
        let repeats = |r: &Routine| !matches!(r.opakovat, Repeat::Jednou | Repeat::Dny(_));
        let creates = |r: &Routine| {
            matches!(
                wording::creates(&r.veta),
                Some((Kind::Task | Kind::Habit, _))
            )
        };
        (0..list.len())
            .filter(|i| repeats(&list[*i]) && creates(&list[*i]))
            .collect()
    }

    /// Vrátí dřívější změnu. Odložení, které mezitím proběhlo nebo jehož původní čas nastal,
    /// se nevrací vůbec a výsledek je `false`.
    pub fn put_back(&self, change: &Change<Routine>, now: Now) -> Result<bool> {
        let mut list = self.list.lock().unwrap();
        let same = |a: &Routine, b: &Routine| a.veta == b.veta && a.opakovat == b.opakovat;
        let lost = change.added().iter().any(|new| {
            change
                .removed()
                .any(|old| same(old, new) && (!list.contains(new) || old.next_at() <= now.stamp()))
        });
        if lost {
            return Ok(false);
        }
        let next = change.undone(&list);
        self.save(&mut list, next)?;
        Ok(true)
    }

    pub fn spoken(&self, now: Now) -> String {
        let list = self.list.lock().unwrap();
        if list.is_empty() {
            return say!("Žádnou rutinu nemám.", "I have no routine.");
        }
        let lines: Vec<String> = list
            .iter()
            .map(|r| format!("{}.", capital(&r.said(now))))
            .collect();
        lines.join("\n")
    }

    /// Jediná rutina, kterou slova myslí. Bez slov ta jediná.
    pub fn only(&self, query: &str, now: Now) -> Result<Routine> {
        ensure!(
            !self.list.lock().unwrap().is_empty(),
            say!("žádnou rutinu nemám", "I have no routine")
        );
        let hits = self.hits(query, now);
        ensure!(!hits.is_empty(), missing());
        ensure!(
            hits.len() == 1,
            Text(
                "takových rutin je víc, řekněte slovo, které je jen v jedné",
                "there are several routines like that, say a word that only one of them has",
            )
            .now()
        );
        Ok(hits[0].clone())
    }

    /// Zruší rutinu podle slov z ní, viz [`Self::only`].
    pub fn cancel(&self, query: &str, now: Now) -> Result<String> {
        let gone = self.only(query, now)?;
        self.remove(&gone.id())?;
        Ok(say!("Zrušeno: {}.", "Cancelled: {}.", gone.veta))
    }

    /// Rutiny, které mají všechna slova dotazu ve větě nebo v čase.
    pub fn hits(&self, query: &str, now: Now) -> Vec<Routine> {
        // „S počasím“: předložka ve větě rutiny není.
        let mut wanted = normalize(query);
        wanted.retain(|w| !crate::wording::is_small(w));
        let mut all = self.all();
        all.retain(|r| {
            let has = normalize(&format!(
                "{} {}",
                r.veta,
                when::describe(r.at(), r.opakovat, now)
            ));
            wanted
                .iter()
                .all(|w| has.iter().any(|h| word_similarity(w, h) >= 0.8))
        });
        all
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        let mut next = list.clone();
        let at = next.iter().position(|r| r.id() == id);
        next.remove(at.context(missing())?);
        self.save(&mut list, next)
    }

    pub fn cancel_all(&self) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        if list.is_empty() {
            return Ok(say!("Žádné rutiny nemáte.", "You have no routines."));
        }
        self.save(&mut list, Vec::new())?;
        Ok(say!(
            "Všechny rutiny jsou zrušené.",
            "All routines are cancelled."
        ))
    }
}

fn missing() -> &'static str {
    Text("takovou rutinu nemám", "I do not have that routine").now()
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub at: i64,
    pub repeat: Repeat,
    pub sentence: String,
}

#[derive(Debug, PartialEq)]
pub enum Request {
    Add(Plan),
    Speak,
    /// Zrušit podle slov, prázdné = tu jedinou.
    Cancel(String),
    CancelAll,
}

/// Pozná rutinu i povely o rutinách.
pub fn request(text: &str, now: Now) -> Option<Request> {
    match wording::creating(text) {
        // „Přidej rutinu každý den v osm řekni počasí“ není výpis rutin.
        Some(new) if new.kind == Kind::Routine => {
            let words: Vec<&str> = text.split_whitespace().skip(new.kind_at + 1).collect();
            let sentence = words.join(" ");
            let sentence = sentence.trim_end_matches(['.', '!', ' ']);
            plan(&format!("{sentence} {}", new.lead.join(" ")), now)
        }
        // „Každé pondělí a středu přidej úkol…“ úkol sám neumí.
        Some(new) if new.kind == Kind::Task && new.is_clear && has_more_days(text, now) => {
            plan(text, now)
        }
        // „Každé pondělí přidej úkol…“ zakládá úkol, ne rutinu. „Dej mi úkoly“ je výpis.
        Some(new) if !new.asks => None,
        _ => manage(text).or_else(|| plan(text, now)),
    }
}

/// „Jaké mám rutiny“, „zruš rutinu s počasím“, „zruš všechny rutiny“
fn manage(text: &str) -> Option<Request> {
    let words = normalize(text);
    let about = words.iter().position(|w| w.starts_with("rutin"))?;
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    if has(&["nezrus", "nesmaz"]) || words.len() > 10 {
        return None;
    }
    const CANCEL: &[&str] = &["zrus", "smaz", "vimaz", "odeber", "odstran", "ukonci"];
    if has(CANCEL) {
        if has(&["vsech"]) || words[about] == "rutini" && about + 1 == words.len() {
            // Výjimka nebo podmínka nesmí skončit smazáním všech.
            let bare = words.iter().all(|w| {
                w.starts_with("rutin")
                    || CANCEL.iter().any(|s| w.starts_with(s))
                    || wording::is_all(w)
                    || crate::matcher::is_courtesy(w)
                    || ["ta", "ten", "tu", "moji"].contains(&w.as_str())
            });
            return bare.then_some(Request::CancelAll);
        }
        let which: Vec<&str> = words[about + 1..]
            .iter()
            .map(String::as_str)
            .filter(|w| !matches!(*w, "s" | "se" | "na" | "o" | "v" | "prosim" | "tu"))
            .collect();
        return Some(Request::Cancel(which.join(" ")));
    }
    has(&["jak", "vipis", "ukaz", "rekni", "precti", "seznam", "mam"]).then_some(Request::Speak)
}

/// „Každý všední den v osm mi řekni počasí a úkoly“
fn plan(text: &str, now: Now) -> Option<Request> {
    let (found, rest) = when::find(text, now, false);
    let Found::At(When { at, repeat }) = found else {
        return None;
    };
    if repeat == Repeat::Jednou {
        return None;
    }
    let all: Vec<&str> = text.split_whitespace().collect();
    // Čas stojí před povelem nebo za ním. Uprostřed patří k obsahu věty.
    let words = command(&rest)?;
    let together = all.windows(words.len()).any(|w| w == words);
    let sentence = words.join(" ");
    let sentence = sentence.trim_matches([',', '.', '!', '?', ' ']).to_string();
    if !together || !guard::is_command(&sentence) || is_negated(&sentence) {
        return None;
    }
    // Rutina, která zakládá rutinu nebo připomínku, je nejspíš špatně pochopená věta.
    if normalize(&sentence).iter().any(|w| {
        ["pripom", "budik", "rutin"]
            .iter()
            .any(|s| w.starts_with(s))
    }) {
        return None;
    }
    Some(Request::Add(Plan {
        at,
        repeat,
        sentence,
    }))
}

/// Povel bez zdvořilostí na začátku: „mi, prosím, řekni počasí“ → „řekni počasí“
fn command(rest: &[String]) -> Option<&[String]> {
    let polite = [
        "luno",
        "luna",
        "prosim",
        "mi",
        "me",
        "nam",
        "chci",
        "abi",
        "abis",
        "at",
        "vzdi",
        "a",
        "tak",
        "rano",
        "vecer",
        "dopoledne",
        "odpoledne",
        "kazdi",
        "kazde",
        "kazdou",
        "denne",
        "den",
        "pravidelne",
    ];
    let start = rest
        .iter()
        .position(|w| !polite.contains(&normalize(w).concat().as_str()))?;
    Some(&rest[start..])
}

#[cfg(test)]
mod tests {
    /// „Všechny kromě…“ nesmí smazat všechny, ani hlídání.
    #[test]
    fn exceptions_never_cancel_everything() {
        let tools = crate::tools::tests::probe("vsechny-krome");
        for said in [
            "zruš všechny rutiny kromě počasí",
            "zruš všechny rutiny s počasím",
            "zruš všechny rutiny o víkendu",
            "kromě počasí zruš rutiny",
            "přestaň hlídat všechno kromě stahování",
            "zruš všechno hlídání kromě stahování",
        ] {
            let found = format!("{:?}", crate::local::find(said, &tools));
            for all in ["CancelRoutines", "CancelWatches"] {
                assert!(!found.contains(all), "{said}: {found}");
            }
        }
        use crate::{local::Local, tools::Action};
        for (said, wanted) in [
            ("zruš všechny rutiny", Action::CancelRoutines),
            ("smaž mi prosím všechny moje rutiny", Action::CancelRoutines),
            ("zruš všechny rutiny, díky moc", Action::CancelRoutines),
            ("zruš rutiny", Action::CancelRoutines),
            ("cancel all routines", Action::CancelRoutines),
            ("zruš všechno hlídání", Action::CancelWatches),
            ("už přestaň hlídat všechno", Action::CancelWatches),
        ] {
            assert_eq!(
                crate::local::find(said, &tools),
                Some(Local::Do(wanted)),
                "{said}"
            );
        }
    }

    use super::*;
    use crate::reminders::Moved;
    use crate::when::tests::now;

    fn said(text: &str) -> String {
        match request(text, now()) {
            Some(Request::Add(p)) => {
                format!("{} | {}", when::describe(p.at, p.repeat, now()), p.sentence)
            }
            Some(other) => format!("{other:?}"),
            None => "nic".into(),
        }
    }

    #[test]
    fn routines_are_recognised() {
        for (text, expected) in [
            (
                "Každý všední den v osm mi řekni počasí a úkoly.",
                "každý pracovní den v 8:00 | řekni počasí a úkoly",
            ),
            (
                "Luno, každý den v sedm večer ztlum zvuk a otevři Spotify",
                "každý den v 19:00 | ztlum zvuk a otevři Spotify",
            ),
            (
                "Otevři Teams každé pondělí v devět",
                "každé pondělí v 9:00 | Otevři Teams",
            ),
            (
                "Každé ráno otevři Outlook",
                "každý den v 8:00 | otevři Outlook",
            ),
            (
                "Každý den otevři Outlook",
                "každý den v 9:00 | otevři Outlook",
            ),
            (
                "Každé ráno otevři Outlook v osm",
                "každý den v 8:00 | otevři Outlook",
            ),
            ("jaké mám rutiny", "Speak"),
            ("zruš rutinu s počasím", "Cancel(\"pocasim\")"),
            ("zruš rutinu", "Cancel(\"\")"),
            ("zruš všechny rutiny", "CancelAll"),
        ] {
            assert_eq!(said(text), expected, "{text}");
        }
        for text in [
            "Každý den v osm chodím do práce, co si o tom myslíš?",
            "každý všední den v osm mi připomeň léky",
            "zítra v osm otevři Outlook",
            "Otevři Outlook",
            "Proč každý den prší?",
            "neotvírej každý den v osm Outlook",
            "co je to rutina",
        ] {
            assert_eq!(said(text), "nic", "{text}");
        }
    }

    #[test]
    fn misplaced_routines_are_found() {
        let routines = Routines::open(Db::in_memory(crate::settings::Store::in_memory())).unwrap();
        let add = |sentence: &str, repeat| {
            let plan = Plan {
                at: now().stamp() + 3600,
                repeat,
                sentence: sentence.into(),
            };
            routines.add(plan, now()).unwrap();
        };
        for sentence in [
            "přidej úkol vynést koš",
            "přidej návyk cvičit",
            "řekni počasí",
            "otevři Teams",
            "řekni úkoly",
        ] {
            add(sentence, Repeat::Tydne);
        }
        // Jednorázový povel je odklad a víc dní v týdnu úkol neumí, obojí je rutina schválně.
        add("přidej úkol jednou", Repeat::Jednou);
        add("přidej úkol dvakrát", Repeat::Dny(0b1010));
        let all = routines.all();
        let found: Vec<&str> = routines
            .misplaced()
            .into_iter()
            .map(|i| all[i].veta.as_str())
            .collect();
        assert_eq!(found, ["přidej úkol vynést koš", "přidej návyk cvičit"]);
    }

    #[test]
    fn routine_repeats_on_several_days() {
        let db = Db::in_memory(crate::settings::Store::in_memory());
        let routines = Routines::open(db.clone()).unwrap();
        let Some(Request::Add(plan)) = request("Každé pondělí a středu v osm otevři Teams", now())
        else {
            panic!()
        };
        assert_eq!(plan.sentence, "otevři Teams");
        let said = routines.add(plan, now()).unwrap();
        assert!(said.contains("každé pondělí a středu v 8:00"), "{said}");
        let monday = Now::parse("2026-12-28 08:00").unwrap();
        assert_eq!(routines.due(monday).as_deref(), Some("otevři Teams"));
        // Totéž po restartu.
        let routines = Routines::open(db).unwrap();
        assert_eq!(routines.all()[0].kdy, "2026-12-30 08:00:00");
    }

    #[test]
    fn routine_runs_once_and_moves_to_the_next_day() {
        let routines = Routines::open(Db::in_memory(crate::settings::Store::in_memory())).unwrap();
        let start = now();
        let at = start.stamp() + 60;
        let plan = |sentence: &str, repeat| Plan {
            at,
            repeat,
            sentence: sentence.into(),
        };
        routines
            .add(plan("řekni počasí", Repeat::Denne), start)
            .unwrap();
        assert_eq!(routines.due(start), None);
        let later = |seconds| Now::from_stamp(at + seconds);
        assert_eq!(routines.due(later(5)).as_deref(), Some("řekni počasí"));
        assert_eq!(routines.due(later(6)), None);
        // Počítač byl druhý den vypnutý až do poledne: vynechá se, třetí den zase platí.
        let day = crate::clock::DAY;
        assert_eq!(routines.due(later(day + LATE + 1)), None);
        assert_eq!(
            routines.due(later(2 * day)).as_deref(),
            Some("řekni počasí")
        );
        routines
            .add(plan("otevři Teams", Repeat::Tydne), start)
            .unwrap();
        assert!(routines.spoken(start).contains("otevři Teams"));
        assert!(routines.cancel("", start).is_err(), "nejasné, která");
        assert!(routines.cancel("pocasim", start).is_ok());
        assert!(!routines.spoken(start).contains("počasí"));
        routines.cancel_all().unwrap();
        assert_eq!(routines.spoken(start), "Žádnou rutinu nemám.");
    }

    fn stamp(text: &str) -> Now {
        Now::parse(text).unwrap()
    }

    /// „řekni počasí“ denně v 9:00, nejbližší odložené na zítra v 10:00.
    fn postponed(db: &Db) -> (Routines, String) {
        let routines = Routines::open(db.clone()).unwrap();
        let plan = Plan {
            at: stamp("2026-12-24 09:00").stamp(),
            repeat: Repeat::Denne,
            sentence: "řekni počasí".into(),
        };
        routines.add(plan, now()).unwrap();
        let id = routines.all()[0].id();
        let ten = Moved::At(stamp("2026-12-24 10:00").stamp());
        let said = routines.postpone(&id, ten, now()).unwrap();
        (routines, said)
    }

    #[test]
    fn postponed_routine_runs_once() {
        let db = Db::in_memory(crate::settings::Store::in_memory());
        let before = {
            let routines = Routines::open(db.clone()).unwrap();
            let plan = Plan {
                at: stamp("2026-12-24 09:00").stamp(),
                repeat: Repeat::Denne,
                sentence: "řekni počasí".into(),
            };
            routines.add(plan, now()).unwrap();
            routines.all()
        };
        let routines = Routines::open(db.clone()).unwrap();
        let id = before[0].id();
        let ten = Moved::At(stamp("2026-12-24 10:00").stamp());
        assert_eq!(
            routines.postpone(&id, ten, now()).unwrap(),
            "Jen jednou provedu zítra v 10:00: řekni počasí. Pak zase každý den v 9:00."
        );
        let change = Change::between(&before, &routines.all()).unwrap();
        assert!(routines.put_back(&change, now()).unwrap());
        assert_eq!(routines.all(), before);

        routines.postpone(&id, ten, now()).unwrap();
        let due = |at: &str| routines.due(stamp(at));
        assert_eq!(due("2026-12-24 09:00"), None);
        assert_eq!(due("2026-12-24 10:00").as_deref(), Some("řekni počasí"));
        assert_eq!(due("2026-12-24 10:01"), None);
        assert_eq!(due("2026-12-25 09:00").as_deref(), Some("řekni počasí"));
    }

    #[test]
    fn undo_between_the_old_and_the_new_time_keeps_the_postponement() {
        let routines = Routines::open(Db::in_memory(crate::settings::Store::in_memory())).unwrap();
        let plan = Plan {
            at: stamp("2026-12-24 09:00").stamp(),
            repeat: Repeat::Denne,
            sentence: "řekni počasí".into(),
        };
        routines.add(plan, now()).unwrap();
        let before = routines.all();
        let ten = Moved::At(stamp("2026-12-24 10:00").stamp());
        routines.postpone(&before[0].id(), ten, now()).unwrap();
        let after = routines.all();
        let change = Change::between(&before, &after).unwrap();
        assert!(
            !routines
                .put_back(&change, stamp("2026-12-24 09:10"))
                .unwrap()
        );
        assert_eq!(routines.all(), after);
        let due = routines.due(stamp("2026-12-24 10:00"));
        assert_eq!(due.as_deref(), Some("řekni počasí"));
    }

    #[test]
    fn postponed_once_survives_a_restart() {
        let db = Db::in_memory(crate::settings::Store::in_memory());
        drop(postponed(&db));
        let routines = Routines::open(db).unwrap();
        let due = |at: &str| routines.due(stamp(at));
        assert_eq!(due("2026-12-24 09:00"), None);
        assert_eq!(due("2026-12-24 10:00").as_deref(), Some("řekni počasí"));
        assert_eq!(due("2026-12-25 09:00").as_deref(), Some("řekni počasí"));
        let old: Routine =
            serde_json::from_str(r#"{"kdy":"2026-12-24 09:00:00","veta":"x","opakovat":"denne"}"#)
                .unwrap();
        assert_eq!(old.odlozeno, None);
    }
}
