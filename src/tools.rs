//! Co Luna umí udělat. Co k tomu potřebuje za svolení, určuje [`policy`].

mod calls;
mod filing;
mod items;
pub use items::{Item, Listed};
pub(crate) use items::{Listing, nothing_on};
mod look;
pub use look::{After, NUMBERS_FOR};
mod perform;
#[cfg(test)]
pub mod tests;
mod undoing;
mod which;
pub use which::{Candidate, Choice, Guess, Resolved};

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anthropic::types::beta::messages::BetaTool;
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    agenda::Agenda,
    apps::{self, App},
    backup::Backup,
    clipboard::Selected,
    clock::{DAY, Now},
    closing::Closed,
    consent::{Grants, Scope},
    day,
    db::Db,
    device::Device,
    dialog::{Dialog, Question, Reply},
    focus::Focus,
    habits::Habits,
    knowledge::Knowledge,
    learned::Learned,
    memory::Memory,
    morning::Morning,
    notes::Notes,
    numbers::Tag,
    pace::Pace,
    pc, places,
    policy::{self, Rule},
    projects::Projects,
    reminders::Reminders,
    reply::{self, Lang, Text},
    routines::Routines,
    say,
    screen::{self, Found, Kind, View},
    settings::Style,
    shell,
    sight::{Frame, Inside, LONGEST, Monitor, Picture, Shot, Source},
    stopwatch::Stopwatch,
    tasks::Tasks,
    terminal,
    timers::Timers,
    tracking::Tracking,
    undo::{Step, Undo},
    watch::{Object, Watches},
    when::Repeat,
};

use calls::check_typed;
pub use calls::{
    ASK_USER, DRAW_DIAGRAM, FileCall, PLAN_TASK, ask_tool, asked_question, definitions,
    diagram_tool, file_definitions, fill_input, missing_form, plan_missing, plan_steps, plan_tool,
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Volume {
    Up,
    Down,
    Mute,
    Unmute,
    Set(u8),
}

/// Jas všech monitorů.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Brightness {
    /// V procentech.
    Set(u8),
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    Shutdown,
    Restart,
}

/// Chyba, jejíž text je hotová věta pro uživatele.
#[derive(Debug)]
pub struct Told(pub String);

impl std::fmt::Display for Told {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Told {}

/// Nástroj, kterým Claude končí. Není to akce, zpracuje ho [`crate::brain`].
pub const FINISH: &str = "finish";
/// Jak dlouho „ho“ znamená aplikaci, o které byla řeč.
const TOPIC: Duration = Duration::from_secs(5 * 60);
/// Do kdy po otázce zavírané aplikace stačí holé „ano“ nebo jméno souboru.
const ANSWER_IN: Duration = Duration::from_secs(60);
/// Nejvíc dokumentů, u kterých jedno „ulož to“ odpoví samo.
const MOST_DOCUMENTS: usize = 20;
/// Kolik textu okna dostane místní model ke snímku.
const PAGE_FOR_SIGHT: usize = 4500;
const TERMINAL_FOR_CLAUDE: usize = 6000;
/// Čas na rozmyšlenou před vypnutím.
const POWER_DELAY: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Přepnout na okno
    Front,
    Minimized,
    Maximized,
    /// Levá polovina obrazovky
    Left,
    /// Pravá polovina obrazovky
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    /// Schovat nebo vrátit všechna okna
    Desktop,
    Lock,
    Screenshot,
}

/// Prvek na obrazovce: jak mu řekl uživatel, nebo číslo z výpisu pro Clauda.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Target {
    Named(String),
    /// Z posledního výpisu, který dostal Claude.
    Number(usize),
    /// Z posledního výpisu, který dostal místní model.
    Mine(usize),
    /// Číslo na štítku, viz [`Action::ShowNumbers`].
    Shown(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PageKey {
    /// Posunout dolů
    Down,
    /// Posunout nahoru
    Up,
    Top,
    Bottom,
    Enter,
    Escape,
    Tab,
    /// Předchozí stránka
    Back,
    Reload,
}

/// Zkratka, na kterou se Luna neptá. Co v okně změní, jde vzít zpátky.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Shortcut {
    Save,
    Copy,
    Paste,
    Cut,
    SelectAll,
    Find,
    /// Zpět v okně, ne [`Action::Undo`].
    Back,
}

impl Shortcut {
    pub fn chord(self) -> Chord {
        let key = match self {
            Self::Save => 'S',
            Self::Copy => 'C',
            Self::Paste => 'V',
            Self::Cut => 'X',
            Self::SelectAll => 'A',
            Self::Find => 'F',
            Self::Back => 'Z',
        };
        Chord {
            ctrl: true,
            alt: false,
            shift: false,
            win: false,
            key: Pressed::Char(key),
        }
    }
}

/// Klávesa i s těmi, které se při ní drží.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: Pressed,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Pressed {
    /// Velké písmeno bez háčku nebo číslice.
    Char(char),
    /// F1 až F12.
    F(u8),
    Delete,
}

impl std::fmt::Display for Chord {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (held, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
            (self.win, "Win+"),
        ] {
            if held {
                f.write_str(name)?;
            }
        }
        match self.key {
            Pressed::Char(key) => write!(f, "{key}"),
            Pressed::F(number) => write!(f, "F{number}"),
            Pressed::Delete => f.write_str("Delete"),
        }
    }
}

/// Soubor: jak mu řekl uživatel, nebo ten, který [`Tools::resolve`] našla v jeho složkách.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Wanted {
    Said(String),
    Found {
        path: String,
        /// Kde leží, k přečtení.
        place: String,
    },
}

/// Co se souborem uživatele.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FileAsk {
    /// Vzniká jen z [`Action::OpenFile`], když se název podobá jinému.
    Open {
        file: Wanted,
    },
    Rename {
        file: Wanted,
        name: String,
    },
    /// Do složky podle toho, jak jí řekl uživatel.
    Move {
        file: Wanted,
        to: String,
    },
    Recycle {
        file: Wanted,
    },
}

/// Změna souboru, na kterou se Luna zeptala.
struct FilePlan {
    from: PathBuf,
    /// Celá nová cesta, u koše žádná.
    to: Option<PathBuf>,
}

/// Co se záložkami prohlížeče.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Tabs {
    Go(Which),
    /// Bez určení tu otevřenou.
    Close(Option<Which>),
    New,
    /// Vrátit naposledy zavřenou.
    Reopen,
    List,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Which {
    Next,
    Previous,
    Last,
    /// Pořadí zleva od nuly.
    At(usize),
    Named(String),
}

/// Na co se uživatel ptá ohledně počítače.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Topic {
    Hardware,
    Disks,
    Windows,
    /// Nejčastěji otevírané aplikace.
    Habits,
}

/// Co udělat s vybranými položkami.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Deed {
    Remove,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub deed: Deed,
    pub items: Vec<Item>,
    /// Hotové věty o tom, co se vybrat nepovedlo.
    pub missing: Vec<String>,
    /// Na co se zeptat, než se to provede.
    pub ask: Option<String>,
    /// Uživatel už souhlasil.
    pub agreed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Action {
    OpenApp(String),
    CloseApp(String),
    /// Zavřít a rovnou i rozhodnout, co s neuloženou prací.
    CloseAnd {
        app: String,
        reply: Reply,
    },
    /// Odpověď uživatele na otázku, na kterou zavírání narazilo.
    AnswerDialog(Reply),
    /// Snímky obrazovek do telefonu, který si o ně řekl. Provádí je rozhovor a neukládá se.
    #[serde(skip)]
    SendScreens {
        which: crate::sight::Which,
        halves: bool,
    },
    OpenUrl(String),
    Volume(Volume),
    AppVolume {
        app: String,
        change: Volume,
    },
    /// Přepnout zvuk na výstup podle druhu nebo slov ve jménu.
    Output(String),
    Brightness(Brightness),
    Bluetooth(bool),
    /// Okno aplikace, nebo to v popředí.
    Window {
        app: Option<String>,
        place: Place,
    },
    Screen(Screen),
    /// Přečíst Claudovi okno vepředu.
    ReadScreen,
    /// Snímek okna vepředu pro Clauda.
    Look,
    /// Obrázek ze schránky pro Clauda.
    LookAtClipboard,
    /// Kliknutí od Clauda podle posledního snímku, v bodech obrázku.
    ClickAt {
        x: u32,
        y: u32,
        /// Na co, slovy.
        what: String,
        double: bool,
    },
    /// Psaní od Clauda tam, kde je kurzor.
    WriteHere {
        text: String,
        submit: bool,
    },
    /// Text ze schránky pro Clauda.
    ReadClipboard,
    Copy(String),
    /// Přečíst uživateli text z okna vepředu.
    ReadAloud,
    Click(Target),
    Write {
        /// Bez pole se píše tam, kde je kurzor.
        field: Option<Target>,
        text: String,
        submit: bool,
    },
    PressKey(PageKey),
    Shortcut(Shortcut),
    /// Jiná klávesová zkratka, na tu se Luna vždycky zeptá.
    Keys(Chord),
    /// Pravé tlačítko, bez cíle tam, kde je myš.
    RightClick(Option<Target>),
    /// Přetažení myší v jednom okně.
    Drag {
        from: Target,
        to: Target,
    },
    /// Ukázat čísla u prvků okna vepředu.
    ShowNumbers,
    HideNumbers,
    /// Klávesa od Clauda. Smí jen do okna, které mu uživatel ukázal, a vrátí mu nový výpis.
    KeyForClaude(PageKey),
    /// Záložky prohlížeče.
    Tab(Tabs),
    /// Totéž od Clauda, jen v prohlížeči, který mu uživatel ukázal.
    TabForClaude(Tabs),
    OpenFolder(String),
    /// Dokument podle slov v názvu.
    OpenFile(String),
    File(FileAsk),
    WebSearch(String),
    Media(MediaKey),
    SystemStatus,
    Computer(Topic),
    /// Všechno o počítači najednou, pro Clauda.
    ComputerInfo,
    /// Fakt a znění jiných faktů, se kterými souvisí.
    Remember(String, Vec<String>),
    Forget(String),
    /// „To si nepamatuj“: poslední fakt z rozhovoru.
    ForgetHeard,
    /// Naučený povel podle věty.
    ForgetCommand(String),
    /// Přeslech, přeslechnuté jméno nebo přezdívka podle slova.
    ForgetSlip(String),
    /// „To jsem nechtěl“: naposledy použitá naučená věta.
    Regret,
    Timer {
        seconds: u32,
        label: String,
    },
    CancelTimers,
    /// Jeden časovač: slova, kterými ho uživatel myslel, nebo [`Item::id`]. Prázdné = ten jediný.
    CancelTimer(String),
    TimerStatus,
    Stopwatch(crate::stopwatch::Ask),
    Note(String),
    /// Přečte poslední poznámky nahlas.
    SpeakNotes,
    /// Vrátí poznámky modelu.
    ReadNotes,
    AddTask(String),
    TaskDone(String),
    SpeakTasks,
    /// Úkoly vybrané slovy, viz [`crate::tasks::Filter`].
    ListTasks(String),
    /// Změna popsaná slovy, viz [`crate::tasks::Tasks::edit`].
    EditTask {
        task: String,
        change: String,
    },
    /// Dokument podle slov v názvu k úkolu.
    Attach {
        task: String,
        file: String,
    },
    Habit(crate::habits::Ask),
    /// Vlastní kalendář.
    Calendar(crate::agenda::Ask),
    Project(crate::projects::Ask),
    Time(crate::tracking::Ask),
    /// Bez města platí to z nastavení.
    Weather {
        city: Option<String>,
        tomorrow: bool,
    },
    /// Město pro předpověď.
    SetCity(String),
    /// Ranní přehled.
    Today,
    /// Přehled, který Luna řekne ráno sama.
    Morning,
    /// Zapnout nebo vypnout [`Action::Morning`].
    SetMorning(bool),
    /// Ozvat se, až něco doběhne.
    Watch(Object),
    SpeakWatches,
    CancelWatches,
    /// Jedno hlídání podle slov, prázdné = to jediné.
    CancelWatch(String),
    SetStyle(Style),
    /// Prázdné = bez oslovení.
    SetAddress(String),
    /// Vlastní upozornění zapnout nebo vypnout.
    SetAlerts(bool),
    Remind {
        /// Místní čas, viz [`Now::stamp`].
        at: i64,
        text: String,
        repeat: Repeat,
        /// Až uživatel přijde domů, nejdřív ale v den `at`.
        home: bool,
    },
    SpeakReminders,
    /// Připomínky nebo budíky podle věty s dnem nebo opakováním: „připomínky na zítra“.
    ListReminders(String),
    CancelReminder(String),
    CancelReminders,
    CancelRoutines,
    /// Rutiny, které měly být opakovaný úkol nebo návyk, na ně převede.
    ConvertRoutines,
    /// Odloží připomínku nebo budík, kterou slova myslí.
    MoveReminder {
        which: String,
        to: crate::reminders::Moved,
    },
    /// Odloží nejbližší provedení rutiny.
    MoveRoutine {
        which: String,
        to: crate::reminders::Moved,
    },
    /// Mazání, jak ho řekl uživatel. Co to je, rozhodne [`Tools::settle`].
    RemoveItems {
        kind: crate::wording::Kind,
        which: String,
    },
    /// Víc věcí najednou, nebo věc jiného druhu.
    Batch(Batch),
    /// Podle [`Item::id`].
    CancelRoutine(String),
    Power(Power),
    Uninstall(String),
    /// Příkaz PowerShellu a k čemu je.
    Command {
        command: String,
        purpose: String,
    },
    /// Příkaz ve viditelném terminálu. Důvod má jen ten od Clauda, který uvidí i výsledek.
    Terminal {
        command: String,
        purpose: Option<String>,
    },
    /// Ctrl+C v terminálu.
    StopTerminal,
    /// Text v terminálu pro Clauda.
    ReadTerminal,
    /// Hledání v záznamu, co se dělo. Dny jako začátek a konec, viz [`Now::stamp`].
    SearchLog {
        query: String,
        range: Option<(i64, i64)>,
    },
    ClearLog,
    /// Záloha paměti hned teď.
    BackUp,
    SearchMemory(String),
    ForgetLearned,
    /// Co se naučil o povelech, světě a uživateli.
    SpeakLearned,
    /// Co ví o uživateli.
    SpeakFacts,
    /// S čím musel pomoct Claude.
    SpeakHandoffs,
    /// Vrátit poslední změnu, viz [`crate::undo`].
    Undo,
    /// Nerušit do daného času, viz [`crate::focus`].
    Focus(i64),
    EndFocus,
    SpeakFocus,
}

impl Action {
    /// Je výsledek hotová věta pro uživatele? Ostatní výsledky potřebuje zpracovat Claude.
    /// Čte nebo ovládá okno vepředu?
    pub fn is_on_screen(&self) -> bool {
        matches!(
            self,
            Self::ReadScreen
                | Self::ReadAloud
                | Self::Click(_)
                | Self::Write { .. }
                | Self::PressKey(_)
                | Self::Shortcut(_)
                | Self::Keys(_)
                | Self::RightClick(_)
                | Self::Drag { .. }
                | Self::ShowNumbers
                | Self::HideNumbers
                | Self::KeyForClaude(_)
                | Self::Look
                | Self::ClickAt { .. }
                | Self::WriteHere { .. }
                | Self::Tab(_)
                | Self::TabForClaude(_)
        )
    }

    /// Jen čte a nic nemění, do ověření kroku se nepočítá.
    pub fn is_reading(&self) -> bool {
        matches!(
            self,
            Self::ReadScreen
                | Self::ReadAloud
                | Self::Look
                | Self::LookAtClipboard
                | Self::ReadClipboard
                | Self::ReadTerminal
                | Self::ShowNumbers
                | Self::HideNumbers
                | Self::SearchLog { .. }
                | Self::SearchMemory(_)
                | Self::ReadNotes
                | Self::SpeakNotes
                | Self::SpeakTasks
                | Self::ListTasks(_)
                | Self::SpeakReminders
                | Self::ListReminders(_)
                | Self::SpeakWatches
                | Self::SpeakFacts
                | Self::SpeakLearned
                | Self::SpeakHandoffs
                | Self::SpeakFocus
                | Self::Tab(Tabs::List)
                | Self::TabForClaude(Tabs::List)
                | Self::Habit(crate::habits::Ask::List)
                | Self::Project(crate::projects::Ask::List | crate::projects::Ask::Status(_))
                | Self::Time(crate::tracking::Ask::Now | crate::tracking::Ask::Report { .. })
                | Self::TimerStatus
                | Self::SystemStatus
                | Self::Computer(_)
                | Self::ComputerInfo
                | Self::Weather { .. }
                | Self::Today
                | Self::Morning
        )
    }

    /// Sahá v okně na myš nebo klávesnici? Samotné čtení uživateli nevadí.
    pub fn takes_control(&self) -> bool {
        matches!(self, Self::OpenUrl(_))
            || self.is_on_screen()
                && !matches!(
                    self,
                    Self::ReadScreen
                        | Self::ReadAloud
                        | Self::Look
                        | Self::ShowNumbers
                        | Self::HideNumbers
                )
    }

    /// Míří na prvek číslem ze štítku?
    pub fn is_by_number(&self) -> bool {
        let shown = |target: &Target| matches!(target, Target::Shown(_));
        match self {
            Self::Click(target) | Self::RightClick(Some(target)) => shown(target),
            Self::Drag { from, to } => shown(from) || shown(to),
            _ => false,
        }
    }

    /// Smí se tím Claude poprvé podívat do okna?
    pub fn is_first_look(&self) -> bool {
        matches!(self, Self::ReadScreen | Self::Look)
    }

    /// Přesné znění příkazu, který se má spustit.
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Command { command, .. } | Self::Terminal { command, .. } => Some(command),
            _ => None,
        }
    }

    /// Jak se otázka na svolení zapíše. Popisky a text z okna do záznamu nepatří.
    // jen česky: záznam
    pub fn consent_note(&self, question: &str) -> String {
        if self.is_on_screen() {
            "práce v okně".into()
        } else {
            question.into()
        }
    }

    /// Je výsledek věta pro uživatele? Výpisy jsou jen pro Clauda.
    pub fn is_spoken(&self) -> bool {
        !matches!(
            self,
            Self::Command { .. }
                | Self::Terminal {
                    purpose: Some(_),
                    ..
                }
                | Self::ReadTerminal
                | Self::SearchLog { .. }
                | Self::SearchMemory(_)
                | Self::ReadNotes
                | Self::ReadClipboard
                | Self::ComputerInfo
                | Self::ReadScreen
                | Self::KeyForClaude(_)
                | Self::TabForClaude(_)
                | Self::Look
                | Self::LookAtClipboard
                | Self::ClickAt { .. }
                | Self::WriteHere { .. }
                | Self::Click(Target::Number(_))
                | Self::Write {
                    field: Some(Target::Number(_)),
                    ..
                }
        )
    }

    /// Zavření aplikace, případně i s tím, co s neuloženou prací.
    pub fn close(app: String, reply: Option<Reply>) -> Self {
        match reply {
            None => Self::CloseApp(app),
            Some(reply) => Self::CloseAnd { app, reply },
        }
    }

    /// Znamená akce totéž, kdykoli se zopakuje?
    pub fn is_repeatable(&self) -> bool {
        matches!(
            self,
            Self::OpenApp(_)
                | Self::CloseApp(_)
                | Self::CloseAnd { .. }
                | Self::OpenUrl(_)
                | Self::Volume(_)
                | Self::AppVolume { .. }
                | Self::Window { .. }
                | Self::Screen(_)
                | Self::OpenFolder(_)
                | Self::OpenFile(_)
                | Self::WebSearch(_)
                | Self::Media(_)
                | Self::SystemStatus
                | Self::Computer(_)
                | Self::SpeakNotes
                | Self::SpeakReminders
                | Self::ListReminders(_)
                | Self::SpeakTasks
                | Self::ListTasks(_)
                | Self::Habit(crate::habits::Ask::List)
                | Self::Project(crate::projects::Ask::List)
                | Self::Time(_)
                | Self::Weather { .. }
                | Self::Today
                | Self::TimerStatus
                | Self::CancelTimers
                | Self::CancelTimer(_)
                | Self::Stopwatch(crate::stopwatch::Ask::Show)
                | Self::Power(_)
        )
    }
}

/// Odpověď na „zapamatuj si“ v anonymním režimu.
pub const NOT_SAVED: Text = Text(
    "V anonymním režimu si nic neukládám. Nejdřív řekněte konec anonymního režimu.",
    "In anonymous mode I save nothing. First say “end anonymous mode”.",
);

/// Snímky obrazovek dostane jen telefon, který si o ně řekl.
pub const SCREENS_FROM_PHONE: Text = Text(
    "Snímky posílám jen na přání z telefonu.",
    "I send screenshots only when the phone asks for them.",
);

/// Delší text by Claudovi jen prodražil dotaz.
const CLIPBOARD_MAX: usize = 40_000;
const NO_CITY: Text = Text(
    "Nevím, pro které město. Řekněte třeba „moje město je Brno“. \
     Název pak posílám jen předpovědi počasí Open-Meteo.",
    "I do not know which city. Say for example “my city is Brno”. \
     I then send the name only to the Open-Meteo weather forecast.",
);

/// Otázka, kterou Luna položí po provedeném povelu, a co udělá po „ano“.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub question: String,
    pub yes: Vec<Action>,
    /// Věta, kterou místo „ano“ dokončí odpověď s časem.
    pub unfinished: Option<String>,
}

/// Připomínky, které právě zazněly, kvůli „zruš ji“ a „zruš tu druhou“.
pub struct Mentioned {
    /// V pořadí, jak zazněly.
    pub ids: Vec<String>,
    pub at: Instant,
    /// Přišla už další věta? Pro tu platí, pro žádnou po ní.
    pub heard: bool,
}

impl Mentioned {
    const FRESH: Duration = Duration::from_secs(2 * 60);
}

/// Okno s čísly u prvků.
struct Numbered {
    /// Zůstane i po schování štítků, vybrané číslo se provádí až po něm.
    view: View,
    tags: Vec<Tag>,
    /// Zhasne i samo, když se okno přepne.
    open: Arc<AtomicBool>,
    until: Instant,
}

/// Provedeno bez dalších slov. Kroky v okně to od sdělení poznají přes [`Tools::run_step`].
pub(crate) const DONE: Text = Text("Hotovo.", "Done.");
/// Totéž po psaní tam, kde je kurzor.
pub(crate) const WRITTEN: Text = Text("Napsáno.", "Written.");

pub struct Tools {
    device: Box<dyn Device>,
    pub memory: Memory,
    pub notes: Notes,
    pub timers: Timers,
    pub stopwatch: Stopwatch,
    pub reminders: Reminders,
    pub routines: Routines,
    pub tasks: Tasks,
    pub habits: Habits,
    pub agenda: Agenda,
    pub proton: crate::proton::Proton,
    /// Cizí programy a jejich nástroje.
    pub foreign: Arc<crate::mcp::Foreign>,
    pub projects: Projects,
    pub tracking: Tracking,
    pub morning: Morning,
    pub watches: Watches,
    pub learned: Learned,
    pub knowledge: Knowledge,
    pub backup: Backup,
    /// Jak dlouho uživatel čeká na odpověď.
    pub pace: Pace,
    pub undo: Undo,
    /// Nabídnutý nebo běžící úkol. Nový rozhovor mu nesmí zapomenout čísla souborů.
    pub plan_open: AtomicBool,
    /// Claude teď není k dispozici, práci po krocích si místní část nechá.
    pub no_claude: AtomicBool,
    /// Co uživatel povolil i napříště.
    pub grants: Grants,
    pub focus: Focus,
    pub claude_code: crate::claude_code::ClaudeCode,
    /// Místní modely na hledání v záznamu a paměti podle významu.
    pub meaning: std::sync::OnceLock<crate::router::Router>,
    pub drawn: Mutex<Option<crate::drawing::Drawn>>,
    /// Poslední graf nebo diagram, ruší se navzájem s [`Tools::drawn`].
    pub figure: Mutex<Option<crate::chart::Shown>>,
    /// Útrata, kterou počítá Claude, pro graf.
    pub spending: OnceLock<crate::spending::Spending>,
    pub db: Db,
    apps: OnceLock<Vec<App>>,
    /// Nainstalované programy, jak je viděla pravidla při otázce.
    programs: Mutex<Vec<App>>,
    /// Potvrzené vypnutí, které ještě jde zrušit.
    power: Mutex<Option<(Instant, Power)>>,
    last_app: Mutex<Option<(String, Instant)>>,
    pub mentioned: Mutex<Option<Mentioned>>,
    /// Poslední výpis, kvůli „smaž druhý“.
    listed: Mutex<Option<Listed>>,
    /// Nabídka k akci, kterou právě provedl místní povel. Vyzvedne ji `Assistant::report`.
    pub offer: Mutex<Option<Offer>>,
    /// Aplikace, které v poslední větě našel jen zvuk nebo model: plný název a jak zazněl.
    guesses: Mutex<HashMap<String, String>>,
    /// Mění se, kdykoli Luna sama sáhne do okna.
    touches: AtomicU64,
    /// Pohled na okno, podle kterého se posoudil a provede povel uživatele.
    view: Mutex<Option<View>>,
    /// Poslední výpis, který dostal Claude. Jeho čísla platí jen pro něj.
    shown: Mutex<Option<View>>,
    /// Program, jehož okno smí Claude v tomto rozhovoru vidět.
    allowed: Mutex<Option<String>>,
    /// Snímek, podle kterého Claude kliká.
    shot: Mutex<Option<Shot>>,
    /// Obrázek, který dostane Claude s výsledkem nástroje.
    picture: Mutex<Option<Picture>>,
    /// Terminál z poslední otázky na svolení. Do jiného příkaz nejde.
    terminal: Mutex<Option<terminal::Place>>,
    /// Okno z poslední otázky na zkratku nebo přetažení. Do jiného nejdou.
    asked: Mutex<Option<(isize, String)>>,
    /// Soubor z poslední otázky, nebo věta, kterou ho Luna odmítla. Nic jiného se nezmění.
    file_plan: Mutex<Option<(FileAsk, Result<FilePlan, String>)>>,
    /// Soubory, které Claude zná pod číslem.
    numbered_files: Mutex<filing::NumberedFiles>,
    numbered: Mutex<Option<Numbered>>,
    /// Smí Claude v povoleném okně klikat i na místa, u kterých program neví, co jsou?
    blind: Mutex<bool>,
    /// Otázka zavírané aplikace, kdy zazněla a jestli od té doby nepřišla jiná věta.
    dialog: Mutex<Option<(Dialog, Instant, bool)>>,
}

impl Tools {
    /// Zamčený počítač nic k vyfocení nemá.
    pub fn is_locked(&self) -> bool {
        self.device.locked()
    }

    /// Běží v popředí něco přes celou obrazovku?
    pub fn fullscreen(&self) -> bool {
        self.device.fullscreen()
    }

    /// Celý monitor v plném rozlišení, pro telefon.
    pub fn monitor_shot(&self, area: crate::sight::Area) -> Result<crate::sight::Shot> {
        let frame = crate::sight::Frame::Monitor {
            area,
            sharp: true,
            everything: true,
        };
        self.device.shot(frame)
    }

    pub fn new(device: Box<dyn Device>, notes: Notes, db: Db) -> Result<Self> {
        Ok(Self {
            device,
            memory: Memory::new(db.clone())?,
            notes,
            timers: Timers::open(db.clone())?,
            stopwatch: Stopwatch::open(db.clone())?,
            reminders: Reminders::open(db.clone())?,
            routines: Routines::open(db.clone())?,
            tasks: Tasks::open(db.clone())?,
            habits: Habits::open(db.clone())?,
            agenda: Agenda::open(db.clone())?,
            proton: crate::proton::Proton::open(db.clone())?,
            foreign: Arc::new(crate::mcp::Foreign::open(db.clone())?),
            projects: Projects::open(db.clone())?,
            tracking: Tracking::open(db.clone())?,
            morning: Morning::open(db.clone())?,
            watches: Watches::default(),
            learned: Learned::open(db.clone())?,
            knowledge: Knowledge::open(db.clone())?,
            backup: Backup::new(db.clone()),
            pace: Pace::open(db.clone())?,
            undo: Undo::default(),
            plan_open: AtomicBool::default(),
            no_claude: AtomicBool::default(),
            grants: Grants::default(),
            focus: Focus::open(db.clone())?,
            claude_code: Default::default(),
            meaning: Default::default(),
            drawn: Mutex::default(),
            figure: Mutex::default(),
            spending: OnceLock::new(),
            db,
            apps: OnceLock::new(),
            programs: Mutex::default(),
            power: Mutex::default(),
            last_app: Mutex::default(),
            mentioned: Mutex::default(),
            listed: Mutex::default(),
            offer: Mutex::default(),
            guesses: Mutex::default(),
            touches: AtomicU64::default(),
            view: Mutex::default(),
            shown: Mutex::default(),
            allowed: Mutex::default(),
            dialog: Mutex::default(),
            shot: Mutex::default(),
            picture: Mutex::default(),
            terminal: Mutex::default(),
            asked: Mutex::default(),
            file_plan: Mutex::default(),
            numbered_files: Mutex::default(),
            numbered: Mutex::default(),
            blind: Mutex::default(),
        })
    }

    /// Oznámení časovačů a připomínek, na které přišel čas. Upozorní i pípnutím.
    ///
    /// Druhá hodnota: vzniklo to v anonymním režimu, takže se to nesmí nikam zapsat.
    pub fn due(&self) -> Vec<(String, bool, Lang)> {
        let mut due = self.timers.due_in();
        let hidden = self.db.is_anonymous();
        let reminders = self.reminders.due_in(Now::local()).into_iter();
        due.extend(reminders.map(|(text, lang)| (text, hidden, lang)));
        // Názvy událostí do záznamu nepatří.
        let events = self
            .agenda
            .due(self.ahead(), Now::local(), |n| self.related(n));
        // Co nemá vlastní řeč, řekne Luna tou, ve které se volá.
        let own = reply::current();
        due.extend(events.into_iter().map(|text| (text, true, own)));
        // Při soustředění počkají, co nemá svůj čas od uživatele.
        let done = self.watches.take_done_in().into_iter();
        due.extend(done.filter_map(|(said, hidden, lang)| {
            let (said, hidden) = self.focus.hold((said, hidden))?;
            Some((said, hidden, lang))
        }));
        let focus = self.focus.due(Now::local(), self.device.as_ref());
        due.extend(focus.map(|(said, hidden)| (said, hidden, own)));
        if !due.is_empty() {
            self.device.beep();
        }
        due
    }

    /// Úkoly a poznámky, které se události týkají: ke schůzce s Petrem všechno o Petrovi.
    fn related(&self, event: &str) -> String {
        const COMMON: &[&str] = &[
            "schuzk",
            "porad",
            "meeting",
            "mitink",
            "hovor",
            "jednan",
            "navstev",
            "setkan",
            "konzultac",
            "rozhovor",
            "termin",
            "online",
            "teams",
            "zoom",
            "call",
            "oslav",
            "obed",
            "vecer",
            "snidan",
            "kava",
            "kafe",
            "pani",
            "udalost",
            "bez",
        ];
        let words: Vec<String> = crate::matcher::normalize(event)
            .into_iter()
            .filter(|w| w.len() >= 3 && !COMMON.iter().any(|c| w.starts_with(c)))
            .collect();
        let is_about = |text: &str| {
            let said = crate::matcher::normalize(text);
            words
                .iter()
                .any(|w| said.iter().any(|s| crate::matcher::same_word(w, s)))
        };
        let short = |text: &str| match text.char_indices().nth(120) {
            Some((end, _)) => format!("{}…", &text[..end]),
            None => text.trim_end_matches('.').to_string(),
        };
        let tasks = self.tasks.all().into_iter().map(|t| t.title());
        let tasks: Vec<String> = tasks.filter(|t| is_about(t)).take(3).collect();
        let notes = self.notes.last(200).unwrap_or_default().into_iter().rev();
        let notes: Vec<String> = notes
            .map(|n| n.split_once('\t').map_or(n.clone(), |(_, t)| t.into()))
            .filter(|n| is_about(n))
            .take(2)
            .map(|n| short(&n))
            .collect();
        let mut said = String::new();
        if !tasks.is_empty() {
            said += &say!(
                " K tomu máte v úkolech: {}.",
                " In your tasks about this: {}.",
                tasks.join("; ")
            );
        }
        if !notes.is_empty() {
            said += &say!(
                " V poznámkách: {}.",
                " In your notes: {}.",
                notes.join("; ")
            );
        }
        said
    }

    /// Kolik sekund před začátkem události se Luna ozve.
    fn ahead(&self) -> i64 {
        i64::from(self.db.store().get().kalendar_predem) * 60
    }

    /// Přehled dne s událostmi z kalendáře patří jen uživateli.
    pub fn is_private(&self, action: &Action) -> bool {
        action.is_on_screen()
            || matches!(action, Action::Today | Action::Morning) && !self.agenda.is_empty()
    }

    /// Co a kdy se bude ohlašovat, aby to telefon zvládl i bez spojení. V anonymním režimu
    /// zůstane, co už telefon ví.
    pub fn upcoming(&self) -> Option<Vec<(i64, String, Lang)>> {
        if self.db.is_anonymous() {
            return None;
        }
        let mut all = self.timers.upcoming_in();
        all.extend(self.reminders.upcoming_in(Now::local(), 7));
        let events = self
            .agenda
            .upcoming(self.ahead(), Now::local(), 7, |n| self.related(n));
        let own = reply::current();
        all.extend(events.into_iter().map(|(at, text)| (at, text, own)));
        all.sort();
        all.truncate(100);
        Some(all)
    }

    /// Provede potvrzené vypnutí, když uplynul čas na rozmyšlenou.
    pub fn power_off_if_due(&self) -> Result<()> {
        let due = self
            .power
            .lock()
            .unwrap()
            .take_if(|(at, _)| at.elapsed() >= POWER_DELAY);
        due.map_or(Ok(()), |(_, power)| {
            self.db.record("akce", &format!("Provádím: {power:?}.")); // jen česky: záznam
            self.device.power(power)
        })
    }

    /// Zruší vypnutí, které se odpočítává. Vrátí, jestli nějaké běželo.
    pub fn cancel_power(&self) -> bool {
        self.power.lock().unwrap().take().is_some()
    }

    pub fn is_powering_off(&self) -> bool {
        self.power.lock().unwrap().is_some()
    }

    /// Aplikace, o které byla naposledy řeč, kvůli „zavři ho“.
    pub fn last_app(&self) -> Option<String> {
        let last = self.last_app.lock().unwrap();
        last.as_ref()
            .filter(|(_, at)| at.elapsed() < TOPIC)
            .map(|(name, _)| name.clone())
    }

    /// Začíná další věta uživatele. Co zaznělo před tou minulou, už neplatí.
    pub fn next_sentence(&self) {
        self.forget_offer();
        let mut mentioned = self.mentioned.lock().unwrap();
        *mentioned = mentioned.take().filter(|m| !m.heard);
        if let Some(mentioned) = mentioned.as_mut() {
            mentioned.heard = true;
        }
    }

    pub fn forget_offer(&self) {
        *self.offer.lock().unwrap() = None;
    }

    fn mention(&self, ids: Vec<String>) {
        *self.mentioned.lock().unwrap() = Some(Mentioned {
            ids,
            at: Instant::now(),
            heard: false,
        });
    }

    /// Založená připomínka. Přidá se k těm, které zazněly v téže větě.
    fn mention_new(&self, id: String) {
        let mentioned = self.mentioned.lock().unwrap().take();
        let same = mentioned.filter(|m| !m.heard && m.at.elapsed() < Mentioned::FRESH);
        let mut ids = same.map_or_else(Vec::new, |m| m.ids);
        ids.push(id);
        self.mention(ids);
    }

    fn move_reminder(&self, which: &str, to: crate::reminders::Moved, now: Now) -> Result<String> {
        let id = self.reminders.only(which, now)?;
        let before = self.reminders.all();
        let said = self.reminders.postpone(&id, to, now)?;
        let mut after = self.reminders.all().into_iter();
        if let Some(moved) = after.find(|r| !before.contains(r)) {
            self.moved_id(&id, &moved.id());
        }
        Ok(said)
    }

    fn move_routine(&self, which: &str, to: crate::reminders::Moved, now: Now) -> Result<String> {
        let id = self.routines.only(which, now)?.id();
        let before = self.routines.all();
        let said = self.routines.postpone(&id, to, now)?;
        let mut after = self.routines.all().into_iter();
        if let Some(moved) = after.find(|r| !before.contains(r)) {
            self.moved_id(&id, &moved.id());
        }
        Ok(said)
    }

    /// Posunutá věc má nové id, „smaž druhou“ po výpisu ji musí najít dál.
    fn moved_id(&self, old: &str, new: &str) {
        let mut listed = self.listed.lock().unwrap();
        let mut mentioned = self.mentioned.lock().unwrap();
        let listed = listed.iter_mut().flat_map(|l| &mut l.ids);
        let mentioned = mentioned.iter_mut().flat_map(|m| &mut m.ids);
        for id in listed.chain(mentioned).filter(|id| *id == old) {
            new.clone_into(id);
        }
    }

    /// Připomínky, o kterých byla právě řeč.
    pub fn mentioned_reminders(&self) -> Vec<String> {
        let mentioned = self.mentioned.lock().unwrap();
        let fresh = mentioned
            .as_ref()
            .filter(|m| m.at.elapsed() < Mentioned::FRESH);
        fresh.map(|m| m.ids.clone()).unwrap_or_default()
    }

    pub fn forget_mentioned(&self) {
        *self.mentioned.lock().unwrap() = None;
    }

    pub fn forget_last_app(&self) {
        *self.last_app.lock().unwrap() = None;
        self.undo.clear();
    }

    fn set_last_app(&self, name: &str) {
        *self.last_app.lock().unwrap() = Some((name.into(), Instant::now()));
    }

    /// Všimne si aplikace zmíněné ve větě: „co je nového na Discordu“.
    pub fn notice_app(&self, text: &str) {
        let Some(apps) = self.apps.get() else { return };
        let found = text
            .split_whitespace()
            .filter(|w| w.chars().count() >= 5)
            .find_map(|w| apps::find(apps, w).ok());
        if let Some(app) = found {
            self.set_last_app(&app.name);
        }
    }

    /// Název z nabídky Start, případně jméno běžícího programu, který v ní není.
    pub fn closable(&self, name: &str) -> Option<String> {
        match self.find_app(name) {
            Ok(app) => Some(app.name.clone()),
            // Program bez položky v nabídce Start, třeba jen spuštěný ze složky.
            Err(_) => [Some(name), apps::english(name)]
                .into_iter()
                .flatten()
                .find(|name| self.device.is_running(name))
                .map(Into::into),
        }
    }

    /// Názvy aplikací z nabídky Start.
    pub fn app_names(&self) -> Vec<&str> {
        self.load_apps();
        let apps = self.apps.get().map(Vec::as_slice).unwrap_or_default();
        apps.iter().map(|a| a.name.as_str()).collect()
    }

    fn is_installed(&self, name: &str) -> bool {
        self.find_app(name).is_ok()
    }

    fn find_program(&self, name: &str) -> Result<App> {
        apps::find(&self.programs.lock().unwrap(), name)
            .cloned()
            .map_err(|_| {
                anyhow::Error::msg(say!(
                    "program „{name}“ mezi nainstalovanými nevidím, nebo jich je víc",
                    "I do not see the program “{name}” among the installed ones, or there are several"
                ))
            })
    }

    /// Načtení trvá asi sekundu, proto se volá na pozadí hned po startu.
    pub fn load_apps(&self) {
        if self.apps.get().is_none() {
            let _ = self.apps.set(apps::installed().unwrap_or_default());
        }
    }

    #[cfg(test)]
    pub fn with_apps(self, apps: Vec<App>) -> Self {
        Self {
            apps: apps.into(),
            ..self
        }
    }

    pub fn set_apps(&self, apps: Vec<App>) {
        let _ = self.apps.set(apps);
    }

    pub fn find_app(&self, name: &str) -> Result<&App> {
        self.load_apps();
        let real = self.learned.real_name(name);
        let name = real.as_deref().unwrap_or(name);
        let apps = self.apps.get().map(Vec::as_slice).unwrap_or_default();
        apps::find(apps, name).or_else(|e| {
            let browser = apps::is_browser_word(name)
                .then(|| self.device.default_browser())
                .flatten();
            browser.and_then(|b| apps::find(apps, b).ok()).ok_or(e)
        })
    }

    /// Co na akci říkají pravidla v [`policy`]. Posuzuje se aplikace, která se opravdu otevře.
    /// Na dřívější souhlas se nedívá.
    ///
    /// `untrusted`: v rozhovoru už je text z webu, který mohl akci podstrčit.
    pub fn rule(&self, action: &Action, untrusted: bool) -> Rule {
        self.weigh(action, untrusted).0
    }

    /// Totéž, ale co už uživatel povolil, na to se znovu neptá. Vrátí i to, co může souhlas
    /// povolit napříště.
    pub fn permitted(&self, action: &Action, untrusted: bool) -> (Rule, Scope) {
        let (mut rule, scope) = self.weigh(action, untrusted);
        // Hromadné mazání se ptá s počtem, a když není co mazat, neptá se vůbec.
        match self.counted(action) {
            Some(question) => rule = Rule::Ask(question),
            // Záznam se maže, i když je prázdný, zbýt mohl ve starších zálohách.
            None if matches!(
                action,
                Action::CancelReminders
                    | Action::CancelRoutines
                    | Action::ForgetLearned
                    | Action::CancelTimers
                    | Action::CancelWatches
            ) =>
            {
                rule = Rule::Allow
            }
            None => {}
        }
        self.pass(rule, scope)
    }

    /// Otázka s počtem u hromadného mazání. `None` u jiné akce a když není co mazat.
    pub fn counted(&self, action: &Action) -> Option<String> {
        let (count, question) = match action {
            // Budíky patří mezi připomínky, ale uživatel je bere zvlášť.
            Action::CancelReminders => {
                let all = self.reminders.all();
                let alarms = all.iter().filter(|r| r.is_alarm()).count();
                let what = match (all.len() - alarms, alarms) {
                    (0, 0) => return None,
                    (n, 0) => say!("připomínky, celkem {n}", "reminders, {n} in total"),
                    (0, m) => say!("budíky, celkem {m}", "alarms, {m} in total"),
                    (n, m) => say!(
                        "připomínky, celkem {n}, a budíky, celkem {m}",
                        "reminders, {n} in total, and alarms, {m} in total"
                    ),
                };
                return Some(say!(
                    "Pozor, smažu všechny {what}. Opravdu?",
                    "Careful, I will delete all {what}. Really?"
                ));
            }
            Action::CancelRoutines => {
                let count = self.routines.all().len();
                let question = say!(
                    "Pozor, zruším všechny rutiny, celkem {count}. Opravdu?",
                    "Careful, I will delete all routines, {count} in total. Really?"
                );
                (count, question)
            }
            Action::ForgetLearned => {
                // Nespočítané vědomosti nesmí zmizet bez otázky.
                let known = self.knowledge.count().map_or(1, |n| n.max(0) as usize);
                let count = self.learned.count() + known;
                let question = say!(
                    "Pozor, zapomenu všechno, co jsem se naučila, povelů celkem {count}. Opravdu?",
                    "Careful, I will forget everything I have learned, {count} commands in total. Really?"
                );
                (count, question)
            }
            Action::ClearLog => {
                let count = self.db.log_count().unwrap_or(0);
                let question = say!(
                    "Pozor, smažu celý záznam, zápisů celkem {count}. Opravdu?",
                    "Careful, I will delete the whole record, {count} entries in total. Really?"
                );
                (count, question)
            }
            Action::CancelTimers => {
                let count = self.timers.all().len();
                let question = say!(
                    "Zruším všechny časovače, celkem {count}. Můžu?",
                    "I will cancel all timers, {count} in total. May I?"
                );
                (count, question)
            }
            Action::CancelWatches => {
                let count = self.watches.names().len();
                let question = say!(
                    "Přestanu hlídat všechno, celkem {count}. Můžu?",
                    "I will stop watching everything, {count} in total. May I?"
                );
                (count, question)
            }
            _ => return None,
        };
        (count > 0).then_some(question)
    }

    /// Otázku, na kterou uživatel odpověděl už dřív, vynechá.
    pub fn pass(&self, rule: Rule, scope: Scope) -> (Rule, Scope) {
        if rule != Rule::Allow && self.is_granted(&scope) {
            return (Rule::Allow, scope);
        }
        (rule, scope)
    }

    /// Povolil už tohle uživatel dřív? Když ano, zapíše, že se Luna neptala.
    pub fn is_granted(&self, scope: &Scope) -> bool {
        let known = self.grants.covering(scope);
        if let Some(what) = &known {
            self.db
                .record("souhlas", &format!("podle povolení: {what}")); // jen česky: záznam
        }
        known.is_some()
    }

    fn weigh(&self, action: &Action, untrusted: bool) -> (Rule, Scope) {
        if action.is_on_screen() {
            let rule = self.screen_rule(action);
            let scope = match (&rule, action) {
                (Rule::Ask(_), Action::Tab(_) | Action::TabForClaude(_)) => {
                    Scope::of(action, None, untrusted)
                }
                // Na co se ptá pokaždé, to povolení k práci v okně nepokryje.
                (_, Action::Keys(_) | Action::Drag { .. }) => Scope::default(),
                (Rule::Ask(_), _) => match self.front_app() {
                    Ok(app) if screen::is_browser(&app) => {
                        let view = self.device.view(false).ok();
                        let bar = view.as_ref().and_then(View::address_bar);
                        Scope::browsing(bar.map(|(_, url)| url))
                    }
                    Ok(app) => Scope::working(&app),
                    Err(_) => Scope::default(),
                },
                // Platbu ani mazání žádné povolení nepokryje.
                _ => Scope::default(),
            };
            return (rule, scope);
        }
        if *action == Action::Undo {
            // Zavřít znovu otevřenou aplikaci chce totéž svolení jako kterékoli zavření.
            let rules = self.undo.actions().into_iter();
            let mut rules = rules.map(|a| self.rule(&a, untrusted));
            let asks = rules.find(|r| *r != Rule::Allow);
            return (asks.unwrap_or(Rule::Allow), Scope::default());
        }
        if let Action::Terminal { command, purpose } = action {
            let place = self.device.terminal();
            *self.terminal.lock().unwrap() = Some(place);
            return (
                terminal::consent(command, purpose.as_deref(), place, untrusted),
                Scope::terminal(command, place, untrusted),
            );
        }
        if let Action::File(ask) = action
            && !matches!(ask, FileAsk::Open { .. })
        {
            let (plan, rule) = match self.plan_file(ask) {
                Ok((plan, rule)) => (Ok(plan), rule),
                // Ptát se není na co, větu řekne až provedení.
                Err(told) => (Err(told), Rule::Allow),
            };
            *self.file_plan.lock().unwrap() = Some((ask.clone(), plan));
            return (rule, Scope::default());
        }
        if *action == Action::StopTerminal {
            *self.terminal.lock().unwrap() = Some(self.device.terminal());
        }
        // Co není nebo už je vypnuté, na to se ptát netřeba.
        if *action == Action::Bluetooth(false)
            && matches!(self.device.bluetooth(), Ok(None | Some(false)))
        {
            return (Rule::Allow, Scope::default());
        }
        let app = match action {
            Action::OpenApp(name) => self.find_app(name).ok().cloned(),
            Action::CloseApp(name) | Action::CloseAnd { app: name, .. } => self
                .closable(name)
                .filter(|name| self.device.is_running(name))
                .map(|name| App {
                    name,
                    id: String::new(),
                }),
            Action::Uninstall(name) => {
                match self.device.programs() {
                    Ok(programs) => *self.programs.lock().unwrap() = programs,
                    Err(e) => crate::problem!("{e:#}"),
                }
                self.find_program(name).ok()
            }
            _ => None,
        };
        let rule = policy::judge(action, app.as_ref(), untrusted);
        let scope = match (&rule, action) {
            // Odinstalátor se otevírá jako každá jiná aplikace, ale vrátit nejde.
            (Rule::Firm(_), Action::OpenApp(_)) => Scope::default(),
            _ => Scope::of(action, app.as_ref().map(|a| a.name.as_str()), untrusted),
        };
        (rule, scope)
    }

    /// Aplikacím, které mají při soustředění mlčet, vypne nebo vrátí zvuk.
    pub fn check_focus(&self) {
        self.focus.check(self.device.as_ref());
    }

    pub fn check_watches(&self) {
        self.watches.check(self.device.as_ref());
    }

    pub fn selected(&self, all: bool) -> Result<Option<Selected>> {
        if all {
            // Celý text zůstane označený, další klávesa by ho přepsala.
            return self.touching(|| self.device.selected(all));
        }
        self.device.selected(all)
    }

    /// Přepíše označený text v okně.
    pub fn replace(&self, was: &Selected, text: &str) -> Result<()> {
        ensure!(
            !screen::is_card_or_account(text),
            Text(
                "platební údaje do okna nepíšu",
                "I do not type payment details into a window"
            )
            .now()
        );
        check_typed(text)?;
        self.touching(|| self.device.replace(was, text))
    }

    /// Podle změny diktování pozná, že Luna mezitím v okně klikala nebo psala.
    pub fn touches(&self) -> u64 {
        self.touches.load(Ordering::SeqCst)
    }

    /// Práce, která v okně kliká nebo píše. Počítá se začátek i konec, ať diktování pozná i tu,
    /// která běžela, zrovna když psalo.
    fn touching<T>(&self, work: impl FnOnce() -> T) -> T {
        self.touches.fetch_add(1, Ordering::SeqCst);
        let done = work();
        self.touches.fetch_add(1, Ordering::SeqCst);
        done
    }

    /// Okno vepředu a jméno jeho programu.
    pub fn front(&self) -> Result<(isize, String)> {
        self.device.front_window()
    }

    /// Dá dopředu okno, do kterého se bude diktovat. Zavřenou aplikaci otevře a vrátí `true`.
    pub fn show_for_dictation(&self, name: &str) -> Result<(String, bool)> {
        const PATIENCE: Duration = Duration::from_secs(8);
        let name = self.closable(name).unwrap_or_else(|| name.into());
        let show = || self.device.arrange(Some(&name), Place::Front);
        let Err(problem) = show() else {
            return Ok((name, false));
        };
        let open = Action::OpenApp(name.clone());
        if !self.is_installed(&name) || self.rule(&open, false) != Rule::Allow {
            return Err(problem);
        }
        self.perform(&open)?;
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(300));
            if show().is_ok() {
                return Ok((name, true));
            }
        }
        bail!(say!(
            "{name} se zatím neotevřelo",
            "{name} has not opened yet"
        ))
    }

    /// Počká na okno aplikace, kterou táž věta otevřela, a dá ho dopředu. `stopped`: uživatel
    /// mezitím práci zastavil.
    pub fn await_window(&self, name: &str, stopped: &AtomicBool) -> Result<()> {
        // Ve zkouškách se na skutečné okno nečeká.
        const PATIENCE: Duration = match cfg!(test) {
            true => Duration::from_millis(50),
            false => Duration::from_secs(10),
        };
        const PAUSE: Duration = match cfg!(test) {
            true => Duration::from_millis(5),
            false => Duration::from_millis(300),
        };
        let start = Instant::now();
        while self.device.arrange(Some(name), Place::Front).is_err() {
            if start.elapsed() >= PATIENCE {
                bail!(Told(say!(
                    "{name} se do deseti sekund neotevřel.",
                    "{name} did not open within ten seconds."
                )));
            }
            std::thread::sleep(PAUSE);
            ensure!(
                !stopped.load(Ordering::Relaxed),
                Text("čekání je zastavené", "the waiting is stopped").now()
            );
        }
        Ok(())
    }

    /// Napíše diktovaný text, nebo smaže poslední kus v okně `last`.
    pub fn dictate(&self, text: &str, erase: usize, last: Option<isize>) -> Result<isize> {
        ensure!(
            !screen::is_card_or_account(text),
            Text(
                "hesla a platební údaje vyplňte prosím sám",
                "please fill in passwords and payment details yourself"
            )
            .now()
        );
        check_typed(text)?;
        self.device.dictate(text, erase, last)
    }

    pub fn copied(&self, selection: bool) -> Result<String> {
        self.device.copied(selection)
    }

    pub fn copy(&self, text: &str) -> Result<()> {
        self.device.copy(text)
    }

    pub fn copy_picture(&self, png: &[u8]) -> Result<()> {
        self.device.copy_picture(png)
    }

    pub fn front_title(&self) -> Result<String> {
        self.device.front_title()
    }

    /// Uloží soubor do stažených a vrátí jeho cestu.
    pub fn save(&self, name: &str, data: &[u8]) -> Result<String> {
        self.device.save(name, data)
    }

    pub fn open_place(&self, target: &str) -> Result<()> {
        self.device.open_place(target)
    }

    pub fn front_app(&self) -> Result<String> {
        self.device.front_app()
    }

    /// Program, který smí Claude vidět, nebo `None` na začátku rozhovoru.
    pub fn show_to_claude(&self, app: Option<String>) {
        *self.shown.lock().unwrap() = None;
        *self.shot.lock().unwrap() = None;
        *self.blind.lock().unwrap() = false;
        *self.allowed.lock().unwrap() = app;
    }

    pub fn shown_to_claude(&self) -> Option<String> {
        self.allowed.lock().unwrap().clone()
    }

    /// Výsledek zavření jako věta. Otázku aplikace si zapamatuje, další věta na ni odpoví.
    fn closed(&self, name: &str, closed: Closed) -> String {
        if closed == Closed::Done {
            self.undo.push(if self.is_installed(name) {
                Step::Do(Action::OpenApp(name.into()))
            } else {
                Step::Never(Text(
                    "aplikaci nemám v nabídce Start",
                    "I do not have the application in the Start menu",
                ))
            });
        }
        match closed {
            Closed::Done => say!(
                "Hotovo, {name} už neběží.",
                "Done, {name} is no longer running."
            ),
            Closed::Kept => say!(
                "Dobře, okno {name} nechávám otevřené.",
                "All right, I am leaving the {name} window open."
            ),
            Closed::NotRunning => say!("{name} neběží.", "{name} is not running."),
            Closed::Asking(dialog) => {
                let said = dialog.sentence();
                *self.dialog.lock().unwrap() = Some((dialog, Instant::now(), true));
                said
            }
        }
    }

    /// Je věta odpovědí na otázku zavírané aplikace? Po jiné větě už nestačí holé „ano“.
    pub fn dialog_reply(&self, text: &str) -> Option<Reply> {
        let mut pending = self.dialog.lock().unwrap();
        pending.take_if(|(_, at, _)| at.elapsed() > TOPIC);
        let (dialog, at, fresh) = pending.as_mut()?;
        let reply = dialog.reply(text, *fresh && at.elapsed() < ANSWER_IN);
        *fresh = false;
        reply
    }

    /// Aplikace, která se při zavírání na něco zeptala od chvíle `since`.
    pub fn asking_since(&self, since: Instant) -> Option<String> {
        let pending = self.dialog.lock().unwrap();
        let (dialog, ..) = pending.as_ref().filter(|(_, at, _)| *at >= since)?;
        Some(dialog.app.clone())
    }

    /// Je to odpověď na otázku zavírané aplikace? Nic tím neodpoví.
    pub fn is_dialog_reply(&self, text: &str) -> bool {
        let pending = self.dialog.lock().unwrap();
        pending.as_ref().is_some_and(|(dialog, at, fresh)| {
            at.elapsed() < TOPIC
                && dialog
                    .reply(text, *fresh && at.elapsed() < ANSWER_IN)
                    .is_some()
        })
    }

    /// Na otázku zavírané aplikace už odpověď nepřijde, okno zůstane otevřené.
    pub fn forget_dialog(&self) {
        *self.dialog.lock().unwrap() = None;
    }
}
