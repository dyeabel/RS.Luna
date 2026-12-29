//! Řeč odpovědi a věty v obou řečech.
//!
//! Řeč drží rozhovor: kde se odpovídá, běží práce uvnitř [`scope`] nebo [`within`] a věty
//! se píšou přes [`crate::say!`] nebo [`Text`]. Mimo rozhovor je to čeština.

use std::{cell::Cell, future::Future};

use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;

use crate::{
    english,
    matcher::normalize,
    mixed,
    wording::{self, Verb},
};

/// Řeč odpovědi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Cs,
    En,
}

tokio::task_local! {
    static LANG: Cell<Lang>;
}

pub fn current() -> Lang {
    LANG.try_with(Cell::get).unwrap_or_default()
}

/// Jazyk aplikace podle čísla jazyka Windows. Slovákovi je bližší čeština.
pub fn from_windows(id: u16) -> Lang {
    match id & 0x3ff {
        0x05 | 0x1b => Lang::Cs,
        _ => Lang::En,
    }
}

/// Jazyk aplikace podle toho, jak mluví Windows přihlášeného uživatele.
pub fn of_windows() -> Lang {
    #[cfg(windows)]
    // SAFETY: funkce nemá parametry a jen vrátí číslo jazyka.
    return from_windows(unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() });
    #[cfg(not(windows))]
    Lang::default()
}

/// Změní řeč rozhovoru. Mimo [`scope`] a [`within`] nedělá nic.
pub fn set(lang: Lang) {
    let _ = LANG.try_with(|current| current.set(lang));
}

pub fn within<R>(lang: Lang, work: impl FnOnce() -> R) -> R {
    LANG.sync_scope(Cell::new(lang), work)
}

pub async fn scope<F: Future>(lang: Lang, work: F) -> F::Output {
    LANG.scope(Cell::new(lang), work).await
}

/// [`tokio::spawn`], který nese současnou řeč.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    // bez odpovědi: tudy řeč nese sama
    tokio::spawn(scope(current(), future))
}

/// [`tokio::task::spawn_blocking`], který nese současnou řeč.
pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let lang = current();
    // bez odpovědi: tudy řeč nese sama
    tokio::task::spawn_blocking(move || within(lang, work))
}

// jen česky: písmena, podle kterých se čeština pozná
const DIACRITICS: &str = "áčďéěíňóřšťúůýž";

/// Ve které řeči se na větu odpoví.
pub fn language(text: &str) -> Lang {
    // České sloveso nebo druh rozhoduje, i když je zbytek anglicky: „delete připomínku“.
    let czech = normalize(text).iter().any(|word| {
        [Verb::Add, Verb::List, Verb::Remove]
            .into_iter()
            .any(|verb| wording::is(verb, word))
            // „Timer“ zná i angličtina.
            || !matches!(word.as_str(), "timer" | "timers") && wording::kind_of(word).is_some()
    });
    let accented = |word: &str| word.to_lowercase().chars().any(|c| DIACRITICS.contains(c));
    // Za povelem stojí člen, anglický druh nebo jméno, žádné české slovo s diakritikou.
    let ordered = || mixed::word_after_order(text).is_some_and(|word| !accented(word));
    // Česká jména anglickou větu nepřepnou: „when did Karel Čapek die?“. Věta ale anglicky
    // začíná a slovo s diakritikou v ní není český povel.
    let around_names = || {
        let (names, rest): (Vec<&str>, Vec<&str>) =
            text.split_whitespace().partition(|word| accented(word));
        let opens = text
            .split_whitespace()
            .next()
            .is_some_and(|first| first.eq_ignore_ascii_case("i") || english::is_english(first));
        opens
            && !names.iter().any(|word| crate::guard::is_command(word))
            && english::is_english(&rest.join(" "))
    };
    if !czech
        && (english::is_english(text)
            || ordered()
            || around_names()
            || mixed::templates::find(text).is_some())
    {
        Lang::En
    } else {
        Lang::Cs
    }
}

/// Věta v řeči odpovědi: `say!("Smazáno: {x}.", "Deleted: {x}.")`.
#[macro_export]
macro_rules! say {
    ($cs:literal, $en:literal $($rest:tt)*) => {
        match $crate::reply::current() {
            $crate::reply::Lang::Cs => format!($cs $($rest)*),
            $crate::reply::Lang::En => format!($en $($rest)*),
        }
    };
}

/// Stálá věta v obou řečech, česky a anglicky.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Text(pub &'static str, pub &'static str);

impl Text {
    pub fn now(&self) -> &'static str {
        match current() {
            Lang::Cs => self.0,
            Lang::En => self.1,
        }
    }
}

/// Věta v obou řečech z vlákna na pozadí, které žádnou nemá. Řeč se pozná až při čtení.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Later([String; 2]);

impl Later {
    pub fn new(say: impl Fn() -> String) -> Self {
        Self([Lang::Cs, Lang::En].map(|lang| within(lang, &say)))
    }

    pub fn now(&self) -> &str {
        &self.0[usize::from(current() == Lang::En)]
    }
}

impl std::fmt::Display for Later {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.now())
    }
}

/// Anglický počet: „1 reminder“, „3 reminders“.
pub fn count(n: usize, one: &str, many: &str) -> String {
    let word = if n == 1 { one } else { many };
    format!("{n} {word}")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Zůstalo ve větě po vynechání názvů položek české slovo?
    pub(crate) fn czech_left(said: &str, names: &[&str]) -> bool {
        let rest = names
            .iter()
            .fold(said.to_string(), |rest, name| rest.replace(name, " "));
        english::is_czech(&rest)
    }

    #[test]
    fn time_items_answer_in_english() {
        use crate::{
            clock::Now, day::Weather, focus, reminders::Moved, spending::Spending, stopwatch::Ask,
            tracking, watch::Object, week, when::Repeat,
        };

        let (tools, fake) = crate::tools::tests::fake_tools("casy-anglicky");
        let now = Now::parse("2026-12-23 10:00").unwrap();
        let later = now.stamp() + 3600;
        let english = |said: &str| {
            let names = [
                "koš",
                "léky",
                "úklid",
                "vajíčka",
                "Žaluzie",
                "Říčany",
                "řekni počasí",
            ];
            assert!(!czech_left(said, &names), "{said}");
        };
        let error = |e: anyhow::Error| english(&e.to_string());
        within(Lang::En, || {
            let r = &tools.reminders;
            assert_eq!(r.spoken(now), "You have no reminders.");
            error(r.cancel("koš", now).unwrap_err());
            error(
                r.add(now.stamp() - 60, "koš", Repeat::Jednou, false, now)
                    .unwrap_err(),
            );
            english(&r.add(later, "koš", Repeat::Jednou, false, now).unwrap());
            english(&r.add(later, "", Repeat::Denne, false, now).unwrap());
            english(&r.add(later, "léky", Repeat::Jednou, true, now).unwrap());
            english(&r.spoken(now));
            english(&r.today(now).join(" "));
            error(r.cancel("zubař", now).unwrap_err());
            let id = r.only("koš", now).unwrap();
            english(&r.postpone(&id, Moved::By(600), now).unwrap());
            error(r.postpone(&id, Moved::At(0), now).unwrap_err());
            english(&r.cancel("koš", now).unwrap());
            for (said, _) in r.due_in(Now::from_stamp(now.stamp() + 7200)) {
                english(&said);
            }
            let home = Now::from_stamp(later);
            english(&r.came_home(home).unwrap().join(" "));

            let routines = &tools.routines;
            english(&routines.spoken(now));
            error(routines.only("úklid", now).unwrap_err());
            english(&routines.cancel_all().unwrap());
            let plan = crate::routines::Plan {
                at: later,
                repeat: Repeat::Denne,
                sentence: "řekni počasí".into(),
            };
            english(&routines.add(plan, now).unwrap());
            english(&routines.spoken(now));
            let id = routines.all()[0].id();
            english(&routines.postpone(&id, Moved::By(600), now).unwrap());
            english(&routines.cancel("počasí", now).unwrap());

            let timers = &tools.timers;
            english(&timers.cancel());
            english(&timers.remaining());
            error(timers.set(0, "").unwrap_err());
            english(&timers.set(600, "vajíčka").unwrap());
            english(&timers.remaining());
            english(&timers.cancel());
            timers.set(600, "vajíčka").unwrap();
            timers.set(60, "").unwrap();
            english(&timers.remaining());
            english(&timers.cancel());

            for ask in [
                Ask::Show,
                Ask::Start,
                Ask::Start,
                Ask::Show,
                Ask::Stop,
                Ask::Resume,
                Ask::Reset,
            ] {
                english(&tools.stopwatch.ask(ask, 1000).unwrap());
            }

            let watches = &tools.watches;
            let device = &fake;
            english(&watches.spoken());
            english(&watches.cancel());
            for object in [
                Object::Download,
                Object::Terminal,
                Object::Any,
                Object::Program("Spotify".into()),
                Object::Program("Žaluzie".into()),
            ] {
                english(&watches.start(&object, device, false).unwrap());
            }
            english(&watches.spoken());
            english(&watches.cancel());

            let focus = &tools.focus;
            english(&focus.spoken(now));
            error(focus.start(now.stamp(), now, device).unwrap_err());
            english(&focus.start(later, now, device).unwrap());
            english(&focus.spoken(now));
            english(&focus.end(device).unwrap().0);
            assert!(matches!(
                focus::request("hodinu se soustředím", now),
                Some(focus::Request::Start(_))
            ));

            let track = |ask, at| {
                english(&tools.tracking.ask(&ask, Now::from_stamp(at)).unwrap());
            };
            let report = |co: Option<&str>| tracking::Ask::Report {
                co: co.map(Into::into),
                kdy: tracking::Range::Tyden,
            };
            track(tracking::Ask::Now, later);
            track(tracking::Ask::Stop, later);
            track(report(None), later);
            track(report(Some("úklid")), later);
            track(tracking::Ask::Start("úklid".into()), now.stamp());
            track(tracking::Ask::Start("úklid".into()), now.stamp() + 60);
            track(tracking::Ask::Start("léky".into()), later);
            track(tracking::Ask::Now, later + 120);
            track(tracking::Ask::Stop, later + 50_000);
            track(report(None), later + 50_000);
            track(report(Some("úklid")), later + 50_000);

            let weather = Weather {
                place: "Říčany".into(),
                now: Some(3.0),
                low: -1.0,
                high: 5.0,
                code: 61,
                rain: Some(80.0),
                wind: 50.0,
            };
            english(&weather.spoken(false));
            english(&weather.spoken(true));
            for code in [0, 1, 2, 3, 45, 51, 56, 63, 65, 71, 73, 75, 95, 7] {
                english(
                    &Weather {
                        code,
                        ..weather.clone()
                    }
                    .spoken(true),
                );
            }
            let holiday = Now::parse("2026-12-24 10:00").unwrap();
            english(crate::day::holiday(holiday).unwrap());

            let spending = Spending::in_memory();
            let store = tools.db.store();
            tools
                .db
                .record("uživatel", "Otevři Spotify a pusť hudbu prosím.");
            tools.db.record("chyba", "léky");
            tools.db.record("učení", "koš");
            spending.add(0.42);
            let week = week::summary(&tools.db, &spending, &store, Now::local()).unwrap();
            english(&week.unwrap().said);
            tools.tasks.add_at("koš, projekt úklid", now).unwrap();
            tools.tasks.finish(tools.tasks.all()[0].od, now).unwrap();
            tools
                .habits
                .ask(&crate::habits::Ask::New("léky".into()), now)
                .unwrap();
            let yesterday = Now::from_stamp(now.stamp() - 86_400);
            tools.tasks.add_at("léky do úterka", yesterday).unwrap();
            english(&week::planned(&tools, Now::from_stamp(later + 60_000)));
        });
    }

    #[test]
    fn plans_answer_in_english() {
        use crate::{
            agenda, clock::Now, habits, projects, tasks::Filter, tools::tests::fake_tools,
        };

        let (tools, _) = fake_tools("plany-anglicky");
        let now = Now::parse("2026-12-23 10:00").unwrap();
        let day = crate::tasks::today(now);
        let english = |said: &str| {
            let names = ["koupit", "zahrada", "na fialovo"];
            assert!(!czech_left(said, &names), "{said}");
        };
        let ok = |said: anyhow::Result<String>| english(&said.unwrap());
        let error = |said: anyhow::Result<String>| english(&said.unwrap_err().to_string());
        within(Lang::En, || {
            // Kategorii z věty čte úkol česky, ať se odpovídá jakkoli.
            let said = crate::local::find("přidej pracovní úkol zavolat Petrovi", &tools);
            let Some(crate::local::Local::Do(crate::tools::Action::AddTask(text))) = said else {
                panic!("{said:?}");
            };
            assert_eq!(text, "zavolat Petrovi, kategorie práce");

            let t = &tools.tasks;
            english(&t.spoken_only(&Filter::default(), now));
            assert_eq!(t.add_at("buy milk", now).unwrap(), "Task added: buy milk.");
            ok(t.add_at("buy milk", now));
            ok(t.add_at("pay rent, project zahrada", now));
            for text in ["dentist", "water the plants"] {
                ok(t.add_at(text, now));
            }
            let id = |at: usize| t.all()[at].od;
            for change in [
                "důležité, do pátku, kategorie práce",
                "každou středu",
                "zítra",
            ] {
                ok(t.edit_id(id(2), change, now));
            }
            error(t.edit_id(id(2), "na fialovo", now));
            english(&t.spoken_only(&Filter::default(), now));
            english(&t.brief(now));
            english(&t.spoken_only(&Filter::read("úkoly po termínu").unwrap(), now));
            ok(t.done("nothing"));
            ok(t.finish(id(2), now));
            ok(t.finish(id(0), now));
            ok(t.attach_id(id(0), r"C:\a\plan.pdf"));
            ok(t.attach_id(id(0), r"C:\a\plan.pdf"));
            error(t.attach_id(id(0), r"C:\a\virus.exe"));
            ok(t.edit_id(id(0), "smazat", now));
            for task in t.all() {
                ok(t.finish(task.od, now));
            }

            let h = &tools.habits;
            let habit = |ask| ok(h.ask(&ask, now));
            habit(habits::Ask::List);
            habit(habits::Ask::New("exercise".into()));
            habit(habits::Ask::New("exercise".into()));
            habit(habits::Ask::New("run třikrát týdně".into()));
            habit(habits::Ask::List);
            habit(habits::Ask::Mark("exercise".into()));
            habit(habits::Ask::Mark("exercise".into()));
            habit(habits::Ask::Mark("run".into()));
            habit(habits::Ask::List);
            habit(habits::Ask::Mark("swim".into()));
            habit(habits::Ask::Remove("run".into()));

            let project = |ask| ok(tools.projects.ask(&ask, t, &tools.tracking, now));
            project(projects::Ask::List);
            project(projects::Ask::New("garage do pátku".into()));
            project(projects::Ask::New("garage".into()));
            project(projects::Ask::Status("garage".into()));
            project(projects::Ask::Status("zahrada".into()));
            project(projects::Ask::List);
            project(projects::Ask::Finish("garage".into()));
            project(projects::Ask::Remove("garage".into()));
            project(projects::Ask::Status("cellar".into()));

            let notes = &tools.notes;
            ok(notes.spoken());
            notes.add("buy milk").unwrap();
            ok(notes.spoken());

            let a = &tools.agenda;
            let slot = |day, clock| agenda::Slot {
                day,
                clock,
                length: None,
                repeat: None,
            };
            let calendar = |ask| ok(a.ask(&ask, now));
            english(&a.spoken(day, day, now));
            english(&a.spoken(day, day + 7, now));
            english(&a.free(day + 1, None, now));
            let at = Some(12 * 3600);
            calendar(agenda::Ask::Add(slot(day + 1, at).event("dentist")));
            calendar(agenda::Ask::Add(slot(day + 1, at).event("lunch")));
            calendar(agenda::Ask::Add(slot(day + 1, None).event("holiday")));
            english(&a.spoken(day, day + 7, now));
            english(&a.free(day + 1, None, now));
            english(&a.free(day + 1, at, now));
            english(&a.free(day + 2, at, now));
            calendar(agenda::Ask::Move("lunch".into(), slot(day + 2, at)));
            calendar(agenda::Ask::Shift("lunch".into(), 3600, None));
            calendar(agenda::Ask::Remove("lunch".into(), None));
            error(a.ask(&agenda::Ask::Remove("lunch".into(), None), now));
            let mut weekly = slot(day + 1, at).event("yoga");
            for freq in [
                crate::ics::Freq::Denne,
                crate::ics::Freq::Tydne,
                crate::ics::Freq::Mesicne,
                crate::ics::Freq::Rocne,
            ] {
                weekly.opakovat = Some(crate::ics::Rule::simple(freq));
                calendar(agenda::Ask::Add(weekly.clone()));
                calendar(agenda::Ask::Remove("yoga".into(), Some(day + 1)));
                for event in a.all().iter().filter(|e| e.nazev == "yoga") {
                    a.remove_id(&event.uid).unwrap();
                }
            }

            // Jednotné číslo: jeden úkol v projektu a jedna další kolize.
            project(projects::Ask::New("sauna".into()));
            ok(t.add_at("order wood, projekt sauna", now));
            let said = tools
                .projects
                .ask(
                    &projects::Ask::Status("sauna".into()),
                    t,
                    &tools.tracking,
                    now,
                )
                .unwrap();
            assert!(said.contains(": 0 of 1 task done, 0 percent"), "{said}");
            let at = Some(17 * 3600);
            calendar(agenda::Ask::Add(slot(day + 3, at).event("swim")));
            calendar(agenda::Ask::Add(slot(day + 10, at).event("swim")));
            let mut yoga = slot(day + 3, at).event("yoga");
            yoga.opakovat = Some(crate::ics::Rule::simple(crate::ics::Freq::Tydne));
            let said = a.ask(&agenda::Ask::Add(yoga), now).unwrap();
            assert!(
                said.contains(" Within two months it happens 1 more time."),
                "{said}"
            );
        });
    }

    fn deleted() -> String {
        let x = "koš";
        say!("Smazáno: {x}.", "Deleted: {x}.")
    }

    #[tokio::test]
    async fn czech_is_the_default() {
        const DONE: Text = Text("Hotovo.", "Done.");
        assert_eq!(deleted(), "Smazáno: koš.");
        set(Lang::En);
        assert_eq!(current(), Lang::Cs, "mimo rozhovor se řeč nemění");
        assert_eq!(within(Lang::En, deleted), "Deleted: koš.");
        assert_eq!(within(Lang::En, || DONE.now()), "Done.");
        scope(Lang::En, async {
            assert_eq!(deleted(), "Deleted: koš.");
            assert_eq!(spawn(async { deleted() }).await.unwrap(), "Deleted: koš.");
            assert_eq!(spawn_blocking(deleted).await.unwrap(), "Deleted: koš.");
            // Vedlejší úloha má svou řeč.
            spawn(async { set(Lang::Cs) }).await.unwrap();
            assert_eq!(current(), Lang::En);
            set(Lang::Cs);
            assert_eq!(deleted(), "Smazáno: koš.");
        })
        .await;
        assert_eq!(current(), Lang::Cs);
        assert_eq!(serde_json::to_string(&Lang::En).unwrap(), "\"en\"");
    }

    #[test]
    fn application_language_follows_windows() {
        for (id, lang) in [
            (0x0405, Lang::Cs),
            (0x041b, Lang::Cs),
            (0x0409, Lang::En),
            (0x0809, Lang::En),
            (0x0407, Lang::En),
        ] {
            assert_eq!(from_windows(id), lang, "{id:#06x}");
        }
    }

    #[test]
    fn language_follows_the_sentence() {
        for text in [
            "delete the reminder koš",
            "delete the reminders koš and léky",
            "could you please delete the reminder koš",
            "cancel the meeting with Petr",
            "cancel the timer",
            "what time is it",
            // Jméno s diakritikou anglickou větu nepřepne.
            "when did Karel Čapek die?",
            "did Jiří write to me",
            "is the task účetní done",
            "I finished the task koupit mléko",
        ] {
            assert_eq!(language(text), Lang::En, "{text}");
        }
        for text in [
            "smaž připomínku koš",
            "smaž ten reminder",
            "delete připomínku koš",
            "delete rutinu počasí",
            "zavři Spotify",
            "ok",
            "pusť The Wall",
            "The Wall mi pusť",
            "is this účetní, zavři to",
            "Čtvrtý díl the best of",
        ] {
            assert_eq!(language(text), Lang::Cs, "{text}");
        }
    }

    /// Soubory, které ještě čekají na převod.
    const LEFT: &[&str] = &[];

    /// Soubory, které anglické věty nepotřebují, a proč. `*` na konci bere i podsložku.
    const CZECH_ONLY: &[(&str, &str)] = &[
        ("spoken", "slova pro hlas"),
        ("mixed", "slova k rozpoznání"),
        ("mixed/templates", "slova k rozpoznání"),
        ("english", "slova k rozpoznání"),
        ("spelling", "slova k rozpoznání"),
        ("misheard", "slova k rozpoznání"),
        ("wake", "slova k rozpoznání"),
        ("tuning", "slova k rozpoznání"),
        ("tools/calls", "slova k rozpoznání"),
    ];

    /// Soubory s texty okna. Angličtinu v nich má i text bez diakritiky.
    const WINDOW: &[&str] = &[
        "gui",
        "gui/filling",
        "gui/planning",
        "gui/talk",
        "gui/toolbox",
        "gui/wizard",
        "hud",
        "settings",
        "setup",
        "setup/catalog",
        "setup/download",
        "setup/place",
        "tray",
    ];

    /// Vlastní jména, která jsou v obou řečech stejná.
    const NAMES: &[&str] = &[
        "Luna",
        "Claude",
        "Claude Code",
        "Claude Desktop",
        "Hex",
        "Proton",
        "Windows",
    ];

    fn is_czech_only(name: &str) -> bool {
        CZECH_ONLY
            .iter()
            .any(|(file, _)| match file.strip_suffix('*') {
                Some(stem) => name == stem || name.starts_with(&format!("{stem}/")),
                None => name == *file,
            })
    }

    #[derive(Debug, PartialEq)]
    enum Token {
        Word(String),
        Punct(char),
        Text(String),
        Comment(String),
    }

    /// Zdroj v Rustu po slovech, s čísly řádků.
    fn tokens(source: &str) -> Vec<(usize, Token)> {
        let c: Vec<char> = source.chars().collect();
        let at = |i: usize| c.get(i).copied().unwrap_or('\0');
        let (mut out, mut i, mut line) = (Vec::new(), 0, 1);
        while i < c.len() {
            let (start, from) = (line, i);
            let token = if at(i) == '/' && at(i + 1) == '/' {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                Some(Token::Comment(c[from..i].iter().collect()))
            } else if at(i) == '/' && at(i + 1) == '*' {
                let mut depth = 0;
                while i < c.len() {
                    if at(i) == '/' && at(i + 1) == '*' {
                        (depth, i) = (depth + 1, i + 2);
                    } else if at(i) == '*' && at(i + 1) == '/' {
                        (depth, i) = (depth - 1, i + 2);
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                None
            } else if at(i) == '"' {
                i += 1;
                while i < c.len() && c[i] != '"' {
                    i += 1 + usize::from(c[i] == '\\');
                }
                i += 1;
                Some(Token::Text(c[from + 1..i - 1].iter().collect()))
            } else if at(i) == '\'' {
                // Znak přeskočit, u doby života jen apostrof.
                if at(i + 1) == '\\' {
                    i += 3;
                    while i < c.len() && c[i] != '\'' {
                        i += 1;
                    }
                    i += 1;
                } else {
                    i += if at(i + 2) == '\'' { 3 } else { 1 };
                }
                None
            } else if at(i).is_alphanumeric() || at(i) == '_' {
                while at(i).is_alphanumeric() || at(i) == '_' {
                    i += 1;
                }
                let word: String = c[from..i].iter().collect();
                let hashes = (i..).take_while(|j| at(*j) == '#').count();
                if matches!(word.as_str(), "r" | "br" | "cr") && at(i + hashes) == '"' {
                    i += hashes + 1;
                    let body = i;
                    while i < c.len() && !(c[i] == '"' && (1..=hashes).all(|n| at(i + n) == '#')) {
                        i += 1;
                    }
                    let text = c[body..i.min(c.len())].iter().collect();
                    i += 1 + hashes;
                    Some(Token::Text(text))
                } else {
                    Some(Token::Word(word))
                }
            } else {
                i += 1;
                (!c[from].is_whitespace()).then(|| Token::Punct(c[from]))
            };
            line += c[from..i.min(c.len())]
                .iter()
                .filter(|c| **c == '\n')
                .count();
            out.extend(token.map(|t| (start, t)));
        }
        out
    }

    /// Index za položkou, která začíná na `from`: za její složenou závorkou nebo středníkem.
    fn item_end(tokens: &[(usize, Token)], from: usize) -> usize {
        let mut depth = 0;
        for (i, (_, token)) in tokens.iter().enumerate().skip(from) {
            match token {
                Token::Punct('{' | '(' | '[') => depth += 1,
                Token::Punct(c @ ('}' | ')' | ']')) => {
                    depth -= 1;
                    if depth == 0 && *c == '}' {
                        // `const X: T = T { .. };` končí až středníkem.
                        let semi = tokens.get(i + 1).map(|t| &t.1) == Some(&Token::Punct(';'));
                        return i + 1 + usize::from(semi);
                    }
                }
                Token::Punct(';') if depth == 0 => return i + 1,
                _ => {}
            }
        }
        tokens.len()
    }

    fn needs_english(text: &str) -> bool {
        text.to_lowercase().chars().any(|c| DIACRITICS.contains(c))
            || text.starts_with(char::is_uppercase) && text.ends_with(['.', '?', '!'])
    }

    /// Text, který v okně uvidí uživatel: diakritika, velké písmeno na začátku nebo víc slov.
    fn is_shown(text: &str) -> bool {
        let plain = without_data(text);
        let words = plain
            .split_whitespace()
            .filter(|w| w.contains(char::is_alphabetic));
        !NAMES.contains(&text)
            && (needs_english(text) || text.starts_with(char::is_uppercase) || words.count() > 1)
    }

    /// Údaje vložené do věty, bez formátu za dvojtečkou. Nepojmenované mají pořadí.
    fn data(text: &str) -> std::collections::BTreeSet<String> {
        let text = text.replace("{{", "").replace("}}", "");
        let mut unnamed = 0;
        text.split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}'))
            .map(|(inside, _)| match inside.split(':').next() {
                None | Some("") => {
                    unnamed += 1;
                    unnamed.to_string()
                }
                Some(name) => name.to_string(),
            })
            .collect()
    }

    fn without_data(text: &str) -> String {
        let mut parts = text.split('{');
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |all, rest| {
            all + rest.split_once('}').map_or(rest, |(_, after)| after)
        })
    }

    /// Řádky se značkou, která má důvod.
    fn marked(tokens: &[(usize, Token)], marks: &[&str]) -> Vec<usize> {
        let has_reason = |comment: &str| {
            marks
                .iter()
                .filter_map(|mark| comment.strip_prefix(mark))
                .any(|why| !why.trim().is_empty())
        };
        tokens
            .iter()
            .filter(|(_, t)| matches!(t, Token::Comment(c) if has_reason(c)))
            .map(|(line, _)| *line)
            .collect()
    }

    /// Řádky, na kterých má české a anglické znění jiné údaje a nemá značku.
    fn uneven_pairs(source: &str) -> Vec<usize> {
        let all = tokens(source);
        let marked = marked(&all, &["// jiné údaje:"]);
        let code: Vec<(usize, Token)> = all
            .into_iter()
            .filter(|(_, t)| !matches!(t, Token::Comment(_)))
            .collect();
        let is = |i: usize, name: &str| matches!(&code[i].1, Token::Word(w) if w == name);
        let mut found = Vec::new();
        for i in 0..code.len() {
            let line = code[i].0;
            let (inside, between) = match () {
                () if is(i, "say") => (i + 3, ','),
                () if is(i, "Text") => (i + 2, ','),
                () if is(i, "problem") || is(i, "note") => (i + 3, ';'),
                () => continue,
            };
            if let Some(
                [
                    (_, Token::Punct('(')),
                    (_, Token::Text(cs)),
                    (_, Token::Punct(sep)),
                    (_, Token::Text(en)),
                ],
            ) = code.get(inside - 1..inside + 3)
                && *sep == between
                && data(cs) != data(en)
                && !marked.contains(&line)
                && !marked.contains(&(line - 1))
            {
                found.push(line);
            }
        }
        found
    }

    /// Řádky a znění vět bez angličtiny a moduly, které jsou jen pro zkoušky.
    fn unpaired(source: &str) -> (Vec<(usize, String)>, Vec<String>) {
        scan(
            source,
            &["// jen česky:"],
            &["say", "println"],
            needs_english,
        )
    }

    /// Texty okna bez angličtiny a bez značky.
    fn unpaired_in_window(source: &str) -> Vec<(usize, String)> {
        scan(source, &["// jen česky:", "// stejně:"], &["say"], is_shown).0
    }

    fn scan(
        source: &str,
        marks: &[&str],
        free_macros: &[&str],
        needs_pair: fn(&str) -> bool,
    ) -> (Vec<(usize, String)>, Vec<String>) {
        let all = tokens(source);
        let marked = marked(&all, marks);
        let code: Vec<(usize, Token)> = all
            .into_iter()
            .filter(|(_, t)| !matches!(t, Token::Comment(_)))
            .collect();
        let word = |i: usize| match code.get(i).map(|t| &t.1) {
            Some(Token::Word(w)) => w.as_str(),
            _ => "",
        };
        let punct = |i: usize, c: char| code.get(i).is_some_and(|t| t.1 == Token::Punct(c));
        let (mut found, mut modules) = (Vec::new(), Vec::new());
        // Otevřené závorky a u každé, jestli v ní věty nevadí.
        let mut open: Vec<bool> = Vec::new();
        let mut i = 0;
        while i < code.len() {
            let line = code[i].0;
            // `#[cfg(test)]`
            if punct(i, '#') && word(i + 2) == "cfg" && word(i + 4) == "test" {
                let item = i + 7;
                let end = item_end(&code, item);
                let public = usize::from(word(item) == "pub");
                if word(item + public) == "mod" && punct(item + public + 2, ';') {
                    modules.push(word(item + public + 1).to_string());
                }
                i = end;
                continue;
            }
            // Značka na řádku před položkou ji vyjme celou.
            let first = i == 0 || code[i - 1].0 < line;
            if first && marked.contains(&(line - 1)) {
                let items = ["const", "static", "fn", "match"];
                if (i..code.len())
                    .take_while(|j| code[*j].0 == line)
                    .any(|j| items.contains(&word(j)))
                {
                    i = item_end(&code, i);
                    continue;
                }
            }
            // `problem!` a `note!`: obě znění, nebo jediné bez písmen mimo závorky.
            if matches!(word(i), "problem" | "note") && punct(i + 1, '!') && punct(i + 2, '(') {
                let text = |at: usize| match code.get(at).map(|t| &t.1) {
                    Some(Token::Text(text)) => Some(text),
                    _ => None,
                };
                let paired = text(i + 3).is_some() && punct(i + 4, ';') && text(i + 5).is_some();
                let only = text(i + 3).filter(|t| !without_data(t).contains(char::is_alphabetic));
                if paired {
                    i += 7;
                    continue;
                }
                if only.is_some() && punct(i + 4, ')') {
                    i += 5;
                    continue;
                }
                if !marked.contains(&line) {
                    found.push((line, text(i + 3).cloned().unwrap_or_default()));
                }
                // Vypsané je, uvnitř závorky se znovu nehlásí.
                open.push(true);
                i += 3;
                continue;
            }
            match &code[i].1 {
                Token::Punct('(' | '[' | '{') => {
                    let macro_name = if i >= 2 && punct(i - 1, '!') {
                        word(i - 2)
                    } else {
                        ""
                    };
                    // Značka na řádku před seznamem vyjme celý seznam.
                    let listed = punct(i, '[') && marked.contains(&(line - 1));
                    let free = free_macros.contains(&macro_name)
                        || i >= 1 && word(i - 1) == "Text"
                        || listed;
                    open.push(free || open.last() == Some(&true));
                }
                Token::Punct(')' | ']' | '}') => {
                    open.pop();
                }
                Token::Text(text)
                    if open.last() != Some(&true)
                        && !marked.contains(&line)
                        && needs_pair(text) =>
                {
                    found.push((line, text.clone()));
                }
                _ => {}
            }
            i += 1;
        }
        (found, modules)
    }

    /// Řádky, na kterých startuje úloha nebo vlákno bez řeči a bez značky.
    fn bare_spawns(source: &str) -> Vec<usize> {
        let all = tokens(source);
        let marked: Vec<usize> = all
            .iter()
            .filter(|(_, t)| {
                matches!(t, Token::Comment(c) if c.strip_prefix("// bez odpovědi:")
                    .is_some_and(|why| !why.trim().is_empty()))
            })
            .map(|(line, _)| *line)
            .collect();
        let code: Vec<(usize, Token)> = all
            .into_iter()
            .filter(|(_, t)| !matches!(t, Token::Comment(_)))
            .collect();
        let word = |i: usize| match code.get(i).map(|t| &t.1) {
            Some(Token::Word(w)) => w.as_str(),
            _ => "",
        };
        let punct = |i: usize, c: char| code.get(i).is_some_and(|t| t.1 == Token::Punct(c));
        // Slovo před `::`, které stojí před `i`.
        let path = |i: usize| match i >= 3 && punct(i - 1, ':') && punct(i - 2, ':') {
            true => word(i - 3),
            false => "",
        };
        let mut found = Vec::new();
        let mut i = 0;
        while i < code.len() {
            let line = code[i].0;
            if punct(i, '#') && word(i + 2) == "cfg" && word(i + 4) == "test" {
                i = item_end(&code, i + 7);
                continue;
            }
            let bare = match word(i) {
                "spawn" => matches!(path(i), "tokio" | "thread" | "task"),
                "scope" => path(i) == "thread",
                "spawn_blocking" => path(i) != "reply" && (i == 0 || word(i - 1) != "fn"),
                _ => false,
            };
            if bare && punct(i + 1, '(') && !marked.contains(&line) && !marked.contains(&(line - 1))
            {
                found.push(line);
            }
            i += 1;
        }
        found
    }

    #[test]
    fn scanner_sees_bare_spawns() {
        let source = r##"
            fn a() {
                tokio::spawn(x);
                crate::reply::spawn(x);
                reply::spawn_blocking(x);
                tokio::task::spawn_blocking(x);
                // bez odpovědi: zkouška
                std::thread::spawn(x);
                thread::scope(x);
                // bez odpovědi:
                spawn_blocking(x);
            }
            #[cfg(test)]
            mod tests {
                fn b() {
                    tokio::spawn(x);
                }
            }
        "##;
        assert_eq!(bare_spawns(source), [3, 6, 9, 11]);
    }

    #[test]
    fn replies_keep_their_language_across_tasks() {
        let found: Vec<String> = sources()
            .iter()
            .flat_map(|(name, source)| {
                bare_spawns(source)
                    .into_iter()
                    .map(move |line| format!("src/{name}.rs:{line}"))
            })
            .collect();
        assert!(
            found.is_empty(),
            "bez řeči a bez značky „// bez odpovědi:“:\n{}",
            found.join("\n")
        );
    }

    /// Všechny zdroje v `src` mimo zkoušky: jméno bez přípony a obsah.
    fn sources() -> Vec<(String, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut folders, mut files) = (vec![root.clone()], Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let name = path.strip_prefix(&root).unwrap().with_extension("");
                    let name = name.to_string_lossy().replace('\\', "/");
                    files.push((name, std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        files.sort();
        // Moduly `#[cfg(test)] mod x;` jsou celé zkouška.
        let tests: Vec<String> = files
            .iter()
            .flat_map(|(name, source)| {
                let folder = name.clone();
                unpaired(source)
                    .1
                    .into_iter()
                    .map(move |module| match folder.as_str() {
                        "lib" | "main" => module,
                        folder => format!("{folder}/{module}"),
                    })
            })
            .collect();
        files.retain(|(name, _)| !tests.contains(name));
        files
    }

    #[test]
    fn scanner_sees_what_it_should() {
        let source = r##"
            const A: &str = "Žába";
            const B: Text = Text("Žába", "Frog");
            // jen česky: zkouška
            const C: [&str; 2] = [
                "Žába",
                "čáp",
            ];
            fn e() {
                // jen česky: zkouška
                if any(&[
                    "Žába",
                ]) {
                    say("Želva");
                }
            }
            fn d(c: char) -> &'static str {
                let _ = (c == '"', say!("Ano, {x}.", "Yes, {x}."), crate::note!("Šum"; "Noise"));
                let _ = "Řeč"; // jen česky: zkouška
                let _ = r#"Done."#;
                "bez hacku."
            }
            fn f(e: u8) {
                problem!("{e:#}");
                crate::note!("Bez překladu {e}");
            }
            #[cfg(test)]
            mod tests;
            #[cfg(test)]
            mod more {
                const E: &str = "Žába";
            }
        "##;
        let (found, modules) = unpaired(source);
        let found: Vec<_> = found
            .iter()
            .map(|(line, text)| (*line, text.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (2, "Žába"),
                (14, "Želva"),
                (20, "Done."),
                (25, "Bez překladu {e}")
            ]
        );
        assert_eq!(modules, ["tests"]);
    }

    #[test]
    fn every_reply_has_english() {
        let mut missing = Vec::new();
        let mut done = LEFT.to_vec();
        for (name, source) in sources() {
            if is_czech_only(&name) {
                continue;
            }
            let (found, _) = unpaired(&source);
            if LEFT.contains(&name.as_str()) {
                if !found.is_empty() {
                    done.retain(|left| *left != name);
                }
                continue;
            }
            missing.extend(
                found
                    .iter()
                    .map(|(line, text)| format!("src/{name}.rs:{line}: {text}")),
            );
        }
        assert!(
            missing.is_empty(),
            "bez angličtiny:\n{}",
            missing.join("\n")
        );
        assert!(done.is_empty(), "v LEFT už nemají co dělat: {done:?}");
    }

    #[test]
    fn scanner_sees_window_texts() {
        let source = r##"
            const NAME: &str = "Claude Code";
            fn a(x: &str) {
                entry("Quit");
                entry("save nothing");
                entry(Text("Ukončit", "Quit").now());
                println!("Quit");
                let _ = ("hud", "{x} · {x}", "o {x} minut");
                let _ = "Segoe UI"; // stejně: název písma
                let _ = "Segoe UI"; // stejně:
                crate::note!("Quit");
            }
        "##;
        let lines: Vec<usize> = unpaired_in_window(source).iter().map(|f| f.0).collect();
        assert_eq!(lines, [4, 5, 7, 8, 10, 11]);
    }

    #[test]
    fn window_texts_have_english() {
        let mut missing = Vec::new();
        let mut seen = Vec::new();
        for (name, source) in sources() {
            if WINDOW.contains(&name.as_str()) {
                assert!(!is_czech_only(&name), "{name} je i v CZECH_ONLY");
                let found = unpaired_in_window(&source);
                missing.extend(
                    found
                        .iter()
                        .map(|(line, text)| format!("src/{name}.rs:{line}: {text}")),
                );
                seen.push(name);
            }
        }
        assert_eq!(seen, WINDOW);
        assert!(
            missing.is_empty(),
            "bez angličtiny:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn scanner_sees_uneven_pairs() {
        let source = r##"
            fn a() {
                say!("{x:.1} z {y}", "{y} of {x}");
                say!("{x} z {y}", "{y}");
                crate::say!("{} a {}", "{}", 1, 2);
                Text("{x}", "x");
                // jiné údaje: český tvar
                say!("{lead} {x}", "at {x}");
                // jiné údaje:
                say!("{lead} {x}", "at {x}");
                say!("{{x}}", "x");
                crate::note!("{x}"; "y");
                problem!("{x} z"; "of {x}");
            }
        "##;
        assert_eq!(uneven_pairs(source), [4, 5, 6, 10, 12]);
    }

    #[test]
    fn pairs_carry_the_same_data() {
        let found: Vec<String> = sources()
            .iter()
            .flat_map(|(name, source)| {
                uneven_pairs(source)
                    .into_iter()
                    .map(move |line| format!("src/{name}.rs:{line}"))
            })
            .collect();
        assert!(
            found.is_empty(),
            "jiné údaje a žádná značka „// jiné údaje:“:\n{}",
            found.join("\n")
        );
    }
}
