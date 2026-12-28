//! „Vrať to zpátky“: jak vrátit poslední věc, kterou Luna udělala.
//!
//! Zapisuje se před každou změnou a drží se jen v paměti. Co vrátit nejde, se zapíše také, jinak
//! by se místo toho potichu vrátilo něco staršího.

use std::{
    cell::Cell,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{
    files,
    matcher::normalize,
    reply::Text,
    settings::Settings,
    tools::{Action, FileAsk, Volume},
    windows_settings::Level,
};

/// Kolik posledních povelů jde vrátit a jak dlouho.
const MOST: usize = 10;
const FRESH: Duration = Duration::from_secs(60 * 60);

/// Kde okno bylo, než ho Luna přesunula.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub window: isize,
    /// Zmenšené, zvětšené, nebo obyčejné, jak to zná Windows.
    pub show: u32,
    /// Levý, horní, pravý a dolní okraj.
    pub area: [i32; 4],
    /// Okno, které bylo do té doby vepředu.
    pub front: isize,
}

/// Co se změnilo v jednom ze seznamů.
#[derive(Debug, Clone, PartialEq)]
pub struct Change<T> {
    added: Vec<T>,
    /// I s místem, na kterém bylo.
    removed: Vec<(usize, T)>,
}

impl<T: PartialEq + Clone> Change<T> {
    pub fn between(before: &[T], after: &[T]) -> Option<Self> {
        let missing = |from: &[T], other: &[T]| -> Vec<(usize, T)> {
            let all = from.iter().cloned().enumerate();
            all.filter(|(_, x)| !other.contains(x)).collect()
        };
        let added = missing(after, before).into_iter().map(|(_, x)| x);
        let change = Self {
            added: added.collect(),
            removed: missing(before, after),
        };
        (!change.added.is_empty() || !change.removed.is_empty()).then_some(change)
    }

    /// Seznam, jako by se změna nestala. Co se v něm stalo mezitím, zůstane.
    pub fn undone(&self, now: &[T]) -> Vec<T> {
        let mut list: Vec<T> = now.to_vec();
        list.retain(|x| !self.added.contains(x));
        for (at, old) in &self.removed {
            if !list.contains(old) {
                list.insert((*at).min(list.len()), old.clone());
            }
        }
        list
    }

    pub fn added(&self) -> &[T] {
        &self.added
    }

    pub fn removed(&self) -> impl Iterator<Item = &T> {
        self.removed.iter().map(|(_, old)| old)
    }

    pub fn is_removed(&self, what: &T) -> bool {
        self.removed.iter().any(|(_, old)| old == what)
    }
}

pub enum Step {
    /// Stačí jiná akce. Platí pro ni stejná pravidla, jako kdyby si o ni uživatel řekl.
    Do(Action),
    /// Hlasitost v procentech a jestli byl zvuk vypnutý. S názvem jen u jedné aplikace.
    Sound {
        app: Option<String>,
        percent: u8,
        muted: bool,
    },
    /// Výstup, do kterého zvuk šel.
    Output {
        id: String,
        name: String,
    },
    /// Jas každého monitoru.
    Brightness(Vec<Level>),
    Window(Spot),
    /// Přejmenovaný nebo přesunutý soubor.
    Moved(files::Moved),
    /// Soubor v koši.
    Recycled(files::Recycled),
    Tasks(Change<crate::tasks::Task>),
    Habits(Change<crate::habits::Habit>),
    Agenda(Change<crate::ics::Event>),
    Projects(Change<crate::projects::Project>),
    Time(Change<crate::tracking::Span>),
    Reminders(Change<crate::reminders::Reminder>),
    Timers(Change<crate::timers::Timer>),
    Stopwatch(Change<crate::stopwatch::Run>),
    Routines(Change<crate::routines::Routine>),
    Setting(Box<dyn FnOnce(&mut Settings) + Send>),
    /// Nový fakt v paměti, nebo naopak smazaný.
    Learned(String),
    Forgotten(String),
    /// Smazaný fakt z rozhovoru.
    ForgottenHeard(String),
    /// Smazané přání o chování, to také pochází z rozhovoru.
    ForgottenWish(String),
    Note(String),
    /// Smazané poznámky.
    Notes(Change<String>),
    /// Vlastní povel, který uživatel naučil.
    Command(String),
    /// Vrátit to nejde a proč.
    Never(Text),
}

/// Kroky jednoho povelu, nebo celého úkolu na víc kroků.
struct Command {
    at: Instant,
    plan: Option<u64>,
    steps: Vec<Step>,
}

#[derive(Default)]
pub struct Undo {
    commands: Mutex<Vec<Command>>,
    quiet: AtomicBool,
}

thread_local! {
    /// Úkol, jehož krok na tomhle vlákně právě běží.
    static PLAN: Cell<Option<u64>> = const { Cell::new(None) };
}

fn prune(all: &mut Vec<Command>) {
    all.retain(|c| !c.steps.is_empty() && c.at.elapsed() < FRESH);
}

/// Nový prázdný povel na konci.
fn open(all: &mut Vec<Command>, plan: Option<u64>) {
    prune(all);
    let old = all.len().saturating_sub(MOST - 1);
    all.drain(..old);
    all.push(Command {
        at: Instant::now(),
        plan,
        steps: Vec::new(),
    });
}

/// Skupinu úkolu dá na konec, nebo ji založí.
fn group(all: &mut Vec<Command>, id: u64) -> &mut Command {
    match all.iter().position(|c| c.plan == Some(id)) {
        Some(at) => {
            let mut group = all.remove(at);
            group.at = Instant::now();
            all.push(group);
        }
        None => open(all, Some(id)),
    }
    let last = all.len() - 1;
    &mut all[last]
}

impl Undo {
    /// Začíná nový povel. Jeho kroky se vrátí naráz.
    pub fn begin(&self) {
        open(&mut self.commands.lock().unwrap(), None);
    }

    /// Skupina úkolu `id` je po něm poslední. Vrací, kolik kroků v ní už je.
    pub fn begin_plan(&self, id: u64) -> usize {
        group(&mut self.commands.lock().unwrap(), id).steps.len()
    }

    /// Krok úkolu, i mimo [`Undo::in_plan`].
    pub fn push_to_plan(&self, id: u64, step: Step) {
        if !self.quiet.load(Ordering::Relaxed) {
            group(&mut self.commands.lock().unwrap(), id)
                .steps
                .push(step);
        }
    }

    /// Co se na tomhle vlákně uvnitř zapíše, patří úkolu `id`.
    pub fn in_plan<T>(&self, id: u64, work: impl FnOnce() -> T) -> T {
        struct Back(Option<u64>);
        impl Drop for Back {
            fn drop(&mut self) {
                PLAN.set(self.0);
            }
        }
        let _back = Back(PLAN.replace(Some(id)));
        work()
    }

    /// Kroky úkolu `id` od pořadí `from`.
    pub fn look<R>(&self, id: u64, from: usize, look: impl FnOnce(&[Step]) -> R) -> R {
        let all = self.commands.lock().unwrap();
        let group = all.iter().find(|c| c.plan == Some(id));
        look(group.and_then(|c| c.steps.get(from..)).unwrap_or_default())
    }

    /// Co se stane uvnitř, se nezapíše.
    pub fn quietly<T>(&self, work: impl FnOnce() -> T) -> T {
        self.quiet.store(true, Ordering::Relaxed);
        let done = work();
        self.quiet.store(false, Ordering::Relaxed);
        done
    }

    pub fn push(&self, step: Step) {
        if let Some(id) = PLAN.get() {
            return self.push_to_plan(id, step);
        }
        if self.quiet.load(Ordering::Relaxed) {
            return;
        }
        let mut all = self.commands.lock().unwrap();
        // Povel, během kterého krok zapsal úkol, do jeho skupiny nepatří.
        if all.last().is_none_or(|c| c.plan.is_some()) {
            open(&mut all, None);
        }
        if let Some(last) = all.last_mut() {
            last.at = Instant::now();
            last.steps.push(step);
        }
    }

    /// Kroky posledního povelu, naposledy provedený první.
    pub fn take(&self) -> Option<Vec<Step>> {
        let mut all = self.commands.lock().unwrap();
        prune(&mut all);
        let mut steps = all.pop()?.steps;
        steps.reverse();
        Some(steps)
    }

    /// Akce, kterými by se teď vracelo.
    pub fn actions(&self) -> Vec<Action> {
        let all = self.commands.lock().unwrap();
        let last = all.iter().rev().find(|c| !c.steps.is_empty());
        let steps = last.iter().flat_map(|c| c.steps.iter().rev());
        steps
            .filter_map(|s| match s {
                Step::Do(action) => Some(action.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn clear(&self) {
        self.commands.lock().unwrap().clear();
    }
}

/// Proč se po akci nic nevrátí. `None` u těch, které nic nemění nebo si krok zapíší samy.
pub fn never(action: &Action) -> Option<Text> {
    use Action as A;
    match action {
        A::OpenUrl(_)
        | A::WebSearch(_)
        | A::OpenFolder(_)
        | A::OpenFile(_)
        | A::File(FileAsk::Open { .. }) => Some(Text(
            "co jsem otevřela, zavřete prosím sami",
            "please close what I opened yourself",
        )),
        A::Screen(crate::tools::Screen::Lock) => Some(Text(
            "počítač odemknete jen vy",
            "only you can unlock the computer",
        )),
        A::Screen(crate::tools::Screen::Screenshot) => Some(Text(
            "snímek už je uložený v obrázcích",
            "the screenshot is already saved in Pictures",
        )),
        A::Click(_) | A::ClickAt { .. } | A::RightClick(_) => Some(Text(
            "kliknutí vzít zpátky neumím",
            "I cannot take back a click",
        )),
        A::Write { .. } | A::WriteHere { .. } => Some(Text(
            "napsaný text vrátíte v tom okně klávesami Ctrl+Z",
            "you can take back the typed text in that window with Ctrl+Z",
        )),
        A::PressKey(_) | A::KeyForClaude(_) | A::Keys(_) => Some(Text(
            "stisk klávesy vzít zpátky neumím",
            "I cannot take back a key press",
        )),
        A::Shortcut(_) => Some(Text(
            "změnu v okně vrátíte slovy „vrať to v okně“",
            "you can revert the change in the window by saying “undo it in the window”",
        )),
        A::Drag { .. } => Some(Text(
            "přetažení vzít zpátky neumím",
            "I cannot take back a drag",
        )),
        A::Tab(crate::tools::Tabs::List) | A::File(_) => None,
        A::Tab(_) | A::TabForClaude(_) => Some(Text(
            "přepnutou záložku vrátit neumím",
            "I cannot switch the tab back",
        )),
        A::Copy(_) => Some(Text(
            "co bylo ve schránce předtím, nevím",
            "I do not know what was in the clipboard before",
        )),
        A::Command { .. } | A::Terminal { .. } | A::StopTerminal => Some(Text(
            "příkaz už proběhl a jeho následky neznám",
            "the command has already run and I do not know its effects",
        )),
        A::Uninstall(_) => Some(Text(
            "odinstalovaný program se musí nainstalovat znovu",
            "an uninstalled program has to be installed again",
        )),
        A::ClearLog => Some(Text("smazaný záznam je pryč", "the deleted log is gone")),
        A::ForgetLearned => Some(Text(
            "naučené povely jsou smazané",
            "the learned commands are deleted",
        )),
        A::ForgetCommand(_) | A::ForgetSlip(_) | A::Regret => Some(Text(
            "povel mě prosím naučte znovu",
            "please teach me the command again",
        )),
        A::Watch(_) => Some(Text(
            "hlídání zrušíte slovy „zruš hlídání“",
            "you can cancel the watch by saying “stop watching”",
        )),
        A::CancelWatches | A::CancelWatch(_) => Some(Text(
            "o hlídání si prosím řekněte znovu",
            "please ask me to watch again",
        )),
        A::Power(_) => Some(Text(
            "počítač už se vypíná",
            "the computer is already shutting down",
        )),
        A::EndFocus => Some(Text(
            "odložená oznámení už zazněla, řekněte si o soustředění znovu",
            "the postponed notifications have already sounded, ask for focus again",
        )),
        A::BackUp => Some(Text(
            "záloha je hotová a nic nemění",
            "the backup is done and changes nothing",
        )),
        A::OpenApp(_)
        | A::Focus(_)
        | A::CloseApp(_)
        | A::CloseAnd { .. }
        | A::AnswerDialog(_)
        | A::SendScreens { .. }
        | A::Volume(_)
        | A::AppVolume { .. }
        | A::Output(_)
        | A::Brightness(_)
        | A::Bluetooth(_)
        | A::Window { .. }
        | A::Screen(crate::tools::Screen::Desktop)
        | A::Media(_)
        | A::Remember(..)
        | A::Forget(_)
        | A::ForgetHeard
        | A::Timer { .. }
        | A::CancelTimers
        | A::CancelTimer(_)
        | A::CancelRoutines
        | A::ConvertRoutines
        | A::RemoveItems { .. }
        | A::Batch(_)
        | A::CancelRoutine(_)
        | A::Stopwatch(_)
        | A::Note(_)
        | A::AddTask(_)
        | A::TaskDone(_)
        | A::ListTasks(_)
        | A::EditTask { .. }
        | A::Attach { .. }
        | A::Habit(_)
        | A::Calendar(_)
        | A::Project(_)
        | A::Time(_)
        | A::SetCity(_)
        | A::SetMorning(_)
        | A::SetStyle(_)
        | A::SetAddress(_)
        | A::SetAlerts(_)
        | A::Remind { .. }
        | A::CancelReminder(_)
        | A::CancelReminders
        | A::MoveReminder { .. }
        | A::MoveRoutine { .. } => None,
        A::ReadScreen
        | A::ShowNumbers
        | A::HideNumbers
        | A::Look
        | A::LookAtClipboard
        | A::ReadClipboard
        | A::ReadAloud
        | A::SystemStatus
        | A::Computer(_)
        | A::ComputerInfo
        | A::TimerStatus
        | A::SpeakNotes
        | A::ReadNotes
        | A::SpeakTasks
        | A::Weather { .. }
        | A::Today
        | A::Morning
        | A::SpeakWatches
        | A::SpeakReminders
        | A::ListReminders(_)
        | A::ReadTerminal
        | A::SearchLog { .. }
        | A::SearchMemory(_)
        | A::SpeakLearned
        | A::SpeakFacts
        | A::SpeakHandoffs
        | A::SpeakFocus
        | A::Undo => None,
    }
}

/// Zvuk, jaký byl.
pub fn sound(app: Option<&str>, percent: u8, muted: bool) -> [Action; 2] {
    let change = |change| match app {
        Some(app) => Action::AppVolume {
            app: app.into(),
            change,
        },
        None => Action::Volume(change),
    };
    let mute = if muted { Volume::Mute } else { Volume::Unmute };
    [change(Volume::Set(percent)), change(mute)]
}

/// „Vrať to zpátky“, „vrať to, jak to bylo“, „zruš poslední změnu“
pub fn is_wanted(text: &str) -> bool {
    const AROUND: &[&str] = &[
        "luno", "luna", "hele", "ne", "no", "tak", "prosim", "te", "mi", "to", "ted", "hned",
        "zase", "radeji", "jak", "bilo", "bila", "predtim", "puvodne", "vsechno", "vse", "muzes",
        "bis", "zpatki", "zpet", "nazpet", "posledni", "co", "jsi", "udelal", "a",
    ];
    let words = normalize(text);
    let is = |w: &String, all: &[&str]| all.contains(&w.as_str());
    let verb = |w: &String| {
        is(
            w,
            &[
                "vrat", "vratit", "vratte", "vracej", "undo", "undni", "odvolej",
            ],
        )
    };
    let object = |w: &String| is(w, &["krok", "akci", "zmenu", "povel", "prikaz"]);
    let back = words.iter().any(|w| is(w, &["zpatki", "zpet", "nazpet"]));
    let gives = words.iter().any(|w| is(w, &["dej", "vem", "vezmi"])) && back;
    let cancels = words.iter().any(|w| is(w, &["zrus", "zrusit"]))
        && words.iter().any(|w| is(w, &["posledni"]))
        && words.iter().any(object);
    let returns = words.iter().any(verb)
        && (back
            || words
                .iter()
                .any(|w| is(w, &["to", "undo", "undni"]) || object(w)));
    words.len() <= 9
        && (gives || cancels || returns)
        && words.iter().all(|w| {
            is(w, AROUND)
                || verb(w)
                || object(w)
                || is(w, &["dej", "vem", "vezmi", "zrus", "zrusit"])
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wish_to_undo_is_recognized() {
        for text in [
            "Vrať to zpátky.",
            "Luno, vrať to",
            "ne, vrať to zpět",
            "vrať to, jak to bylo",
            "můžeš to vrátit?",
            "dej to zpátky",
            "zruš poslední změnu",
            "vrať poslední krok",
        ] {
            assert!(is_wanted(text), "{text}");
        }
        for text in [
            "vrať se zpátky",
            "vrať se na předchozí stránku",
            "vrať okna",
            "vrať zavřenou záložku",
            "vrať zpátky zvuk",
            "zruš poslední připomínku",
            "zruš to",
            "dej to na zítra",
            "kdy to vrátí obchod",
            "vrátit",
        ] {
            assert!(!is_wanted(text), "{text}");
        }
    }

    #[test]
    fn list_keeps_what_changed_meanwhile() {
        let change = Change::between(&["a", "b"], &["b", "c"]).unwrap();
        assert!(change.is_removed(&"a") && !change.is_removed(&"c"));
        assert_eq!(change.undone(&["b", "c", "d"]), ["a", "b", "d"]);
        assert_eq!(Change::between(&["a"], &["a"]), None);
    }

    #[test]
    fn steps_go_back_by_commands() {
        let undo = Undo::default();
        undo.begin();
        undo.push(Step::Note("1".into()));
        undo.begin();
        undo.push(Step::Note("2".into()));
        undo.push(Step::Do(Action::CancelTimers));
        undo.begin();
        assert_eq!(undo.actions(), [Action::CancelTimers]);
        let notes = |steps: Vec<Step>| steps.len();
        assert_eq!(undo.take().map(notes), Some(2));
        assert_eq!(undo.take().map(notes), Some(1));
        assert!(undo.take().is_none());
        for _ in 0..30 {
            undo.begin();
            undo.push(Step::Never(Text("x", "x")));
        }
        assert_eq!(std::iter::from_fn(|| undo.take()).count(), MOST);
    }
}
