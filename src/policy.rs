//! Pravidla, co smí Luna udělat sama, na co se musí zeptat a co neudělá nikdy.
//!
//! Projde jimi každá akce, ať ji vybral místní model, pevný povel, nebo Claude.
//! Rozhoduje program, takže je model nemůže přehlédnout ani obejít. Souhlas dává
//! jen věta uživatele „souhlasím“ nebo „ano“ po položené otázce. Co si z něj Luna pamatuje
//! napříště, určuje [`crate::consent`].
//!
//! Na vypnutí a odinstalaci krátké „ano“ nestačí, mohlo by padnout omylem. Příkaz smí
//! navrhnout jen Claude, místní model ne, a když může něco změnit, platí totéž.
//! Otázka slovo souhlasu neříká, aby ho mikrofon nezaslechl od Luny samé. Nová akce se bez zařazení do [`judge`] nepřeloží.

use crate::{
    agenda,
    apps::App,
    dialog::Reply,
    habits,
    matcher::normalize,
    projects,
    reply::Text,
    say,
    screen::{self, Element, Kind, Part, Risk, View},
    shell,
    tools::{Action, Chord, FileAsk, Power, Pressed, Target, Volume},
    tracking,
};

/// Hlasitější zvuk může ve sluchátkách poškodit sluch.
const LOUD: u8 = 80;

#[derive(Debug, PartialEq)]
pub enum Rule {
    Allow,
    /// Otázka i s upozorněním, co hrozí.
    Ask(String),
    /// Otázka, na kterou nestačí „ano“.
    Firm(String),
}

/// Části názvu nebo souboru aplikace a co s ní jde pokazit.
const RISKY_APPS: &[(&[&str], Text)] = &[
    (
        &["regedit", "registr"],
        Text(
            "umí poškodit Windows tak, že nenaběhnou",
            "can damage Windows so badly that it will not start",
        ),
    ),
    (
        &[
            "diskpart",
            "diskmgmt",
            "sprava disku",
            "disk management",
            "partition",
            "format",
            "erase",
            "wipe",
            "recovery drive",
            "recoverydrive",
        ],
        Text("umí smazat celý disk", "can erase the whole disk"),
    ),
    (
        &[
            "cleanmgr",
            "disk cleanup",
            "vycisteni disku",
            "cleaner",
            "glary",
        ],
        Text("maže soubory", "deletes files"),
    ),
    (
        &[
            "reset",
            "repair",
            "oprava",
            "obnoven",
            "app recovery",
            "system restore",
            "rstrui",
        ],
        Text(
            "může přepsat nebo smazat vaše nastavení",
            "can overwrite or delete your settings",
        ),
    ),
    (
        &[
            "msconfig",
            "system configuration",
            "konfigurace systemu",
            "gpedit",
            "secpol",
            "security policy",
            "zasady",
            "services.msc",
            "services",
            "sluzby",
            "comexp",
            "component services",
            "task scheduler",
            "planovac uloh",
            "taskschd",
            "windows tools",
            "nastroje pro spravu",
            "computer management",
            "compmgmt",
            "sprava pocitace",
            "bios",
            "firmware",
            "mdsched",
            "memory diagnostic",
        ],
        Text(
            "mění chování celého systému",
            "changes how the whole system behaves",
        ),
    ),
    (
        &["firewall", "wf.msc"],
        Text(
            "může vypnout ochranu počítače",
            "can turn off the protection of the computer",
        ),
    ),
    (
        &["install", "setup", "instal"],
        Text(
            "mění nainstalované programy",
            "changes the installed programs",
        ),
    ),
    (
        &["admin", "spravce"],
        Text(
            "poběží s právy správce",
            "will run with administrator rights",
        ),
    ),
    (
        &["anydesk", "teamviewer", "quick assist", "rychla pomoc"],
        Text(
            "umožní cizímu člověku ovládat počítač",
            "lets a stranger control the computer",
        ),
    ),
];

/// Klikání a psaní na obrazovce podle toho, co je na prvku napsané.
pub fn judge_screen(action: &Action, e: &Element, page: &View) -> Rule {
    let label = if e.name.trim().is_empty() {
        let english = match e.kind {
            Kind::Button => "button",
            Kind::Link => "link",
            Kind::Field => "field",
            Kind::Check => "checkbox",
            Kind::Choice => "drop-down list",
            Kind::Item => "item",
            Kind::Tab => "tab",
            Kind::Slider => "slider",
            Kind::Image => "image",
            Kind::Text => "text",
        };
        let kind = Text(e.kind.name(), english).now();
        say!("{kind} bez názvu", "unnamed {kind}")
    } else {
        say!("„{}“", "“{}”", screen::short(&e.name, 60))
    };
    match action {
        // Přepnout záložku nic nestojí, ať se jmenuje jakkoli.
        Action::Click(_) if e.part == Part::Frame && e.kind == Kind::Tab => Rule::Allow,
        Action::Click(target) => {
            // Co uživatel sám celé pojmenoval, na to se znovu neptá, jde-li to vrátit.
            let named = matches!(target, Target::Named(n) if normalize(n) == normalize(&e.name));
            match screen::risk(&e.name) {
                Risk::Severe => Rule::Firm(say!(
                    "Pozor, kliknu na {label}. Může to stát peníze nebo něco smazat. Opravdu?",
                    "Careful, I will click {label}. It may cost money or delete something. Really?"
                )),
                Risk::Commits if !named => {
                    Rule::Ask(say!("Mám kliknout na {label}?", "Should I click {label}?"))
                }
                _ => Rule::Allow,
            }
        }
        Action::Write { submit: true, .. }
            if matches!(judge_enter(Some(e), Some(page), false), Rule::Firm(_)) =>
        {
            judge_enter(Some(e), Some(page), false)
        }
        Action::Write {
            field: Some(Target::Number(_) | Target::Mine(_)),
            text,
            submit,
        } => Rule::Ask(say!(
            "Mám do pole {label} napsat: {}{}?",
            "Should I type into the field {label}: {}{}?",
            screen::short(text, 200),
            if *submit {
                Text(" a odeslat", " and submit it").now()
            } else {
                ""
            }
        )),
        _ => Rule::Allow,
    }
}

/// Zkratka, kterou Luna nezná. Co v okně `app` udělá, se předem neví.
pub fn judge_keys(chord: &Chord, app: &str) -> Rule {
    let app = agenda::capital(app);
    if chord.key == Pressed::Delete {
        return Rule::Firm(say!(
            "Pozor, {chord} v okně {app} může něco smazat natrvalo. Opravdu?",
            "Careful, {chord} in the {app} window may delete something for good. Really?"
        ));
    }
    if chord.alt && chord.key == Pressed::F(4) {
        return Rule::Firm(say!(
            "Pozor, {chord} zavře okno {app} a neuložená práce se může ztratit. Opravdu?",
            "Careful, {chord} closes the {app} window and unsaved work may be lost. Really?"
        ));
    }
    Rule::Ask(say!(
        "Mám stisknout {chord} v okně {app}?",
        "Should I press {chord} in the {app} window?"
    ))
}

/// Kliknutí podle snímku. `what` je, co na tom místě vidí Claude, `there` co tam hlásí okno.
/// `known`: uživatel už klikání naslepo v tomhle okně povolil.
pub fn judge_place(what: &str, there: Option<&Element>, app: &str, known: bool) -> Rule {
    let name = there.map_or("", |e| e.name.as_str());
    let label = screen::short(if name.is_empty() { what } else { name }, 60);
    // Prázdné jméno by samo bylo důvodem k otázce, tady znamená, že okno místo nepopisuje.
    let hidden = there.map_or(Risk::None, |e| screen::risk(&e.name));
    match (screen::risk(what), hidden) {
        (Risk::Severe, _) | (_, Risk::Severe) => Rule::Firm(say!(
            "Pozor, kliknu na „{label}“. Může to stát peníze nebo něco smazat. Opravdu?",
            "Careful, I will click “{label}”. It may cost money or delete something. Really?"
        )),
        (Risk::Commits, _) | (_, Risk::Commits) => Rule::Ask(say!(
            "Mám kliknout na „{label}“?",
            "Should I click “{label}”?"
        )),
        // Ve hře nebo na mapě program neví, co na tom místě je.
        _ if there.is_none() && !known => Rule::Ask(say!(
            "Mám v okně {app} klikat podle snímku? Teď na „{label}“.",
            "Should I click by the picture in the {app} window? Now on “{label}”."
        )),
        _ => Rule::Allow,
    }
}

/// Enter stiskne tlačítko, na kterém je kurzor, nebo odešle formulář kolem pole.
pub fn judge_enter(focused: Option<&Element>, page: Option<&View>, claude: bool) -> Rule {
    let field = focused.is_none_or(|e| !matches!(e.kind, Kind::Button | Kind::Link));
    let search = focused.is_some_and(screen::is_search);
    let risk = focused.map_or(Risk::None, |e| screen::risk(&e.name));
    let shop = page.is_some_and(|p| {
        p.elements
            .iter()
            .filter(|e| e.part == Part::Page)
            .any(|e| e.kind == Kind::Button && e.enabled && screen::costs(&e.name))
    });
    let label = focused
        .filter(|e| !field && !e.name.trim().is_empty())
        .map(|e| say!(" na „{}“", " on “{}”", screen::short(&e.name, 60)))
        .unwrap_or_default();
    if (!field && risk == Risk::Severe) || (field && !search && shop) {
        return Rule::Firm(say!(
            "Pozor, Enter{label} může něco zaplatit nebo smazat. Opravdu?",
            "Careful, Enter{label} may pay for or delete something. Really?"
        ));
    }
    if claude || (!field && risk == Risk::Commits) {
        return Rule::Ask(say!(
            "Mám stisknout Enter{label}?",
            "Should I press Enter{label}?"
        ));
    }
    Rule::Allow
}

/// Změna souboru, pokaždé s otázkou. `to` je nové jméno nebo název cílové složky.
pub fn judge_file(ask: &FileAsk, file: &str, place: &str, to: &str) -> Rule {
    let from = say!("{file} ze složky {place}", "{file} from the folder {place}");
    Rule::Ask(match ask {
        FileAsk::Open { .. } => return Rule::Allow,
        FileAsk::Rename { .. } => say!(
            "Mám přejmenovat {from} na {to}?",
            "Should I rename {from} to {to}?"
        ),
        FileAsk::Move { .. } => say!(
            "Mám přesunout {from} do složky {to}?",
            "Should I move {from} to the folder {to}?"
        ),
        FileAsk::Recycle { .. } => say!(
            "Mám dát do koše {from}?",
            "Should I move {from} to the Recycle Bin?"
        ),
    })
}

pub fn judge(action: &Action, app: Option<&App>, untrusted: bool) -> Rule {
    let ask_if = |condition: bool, question: String| {
        if condition {
            Rule::Ask(question)
        } else {
            Rule::Allow
        }
    };
    match action {
        Action::OpenApp(_) => app.map_or(Rule::Allow, judge_app),
        Action::Volume(Volume::Set(percent))
        | Action::AppVolume {
            change: Volume::Set(percent),
            ..
        } => ask_if(
            *percent > LOUD,
            say!(
                "Pozor, hlasitost {percent} procent může poškodit sluch. Opravdu ji mám nastavit?",
                "Careful, a volume of {percent} percent may damage your hearing. Should I really set it?"
            ),
        ),
        // Může tím přijít o myš i klávesnici, takže pokaždé.
        Action::Bluetooth(false) => Rule::Ask(say!(
            "Pozor, vypnu Bluetooth. Odpojí se sluchátka, myš i klávesnice, které přes něj jdou. \
             Mám pokračovat?",
            "Careful, I will turn Bluetooth off. Headphones, mice and keyboards that use it will \
             disconnect. Shall I continue?"
        )),
        Action::Forget(fact) => Rule::Ask(say!(
            "Pozor, z paměti to smažu natrvalo: {}. Opravdu to mám zapomenout?",
            "Careful, I will delete this from memory for good: {}. Should I really forget it?",
            fact.trim_end_matches('.')
        )),
        // Mazání z paměti mohl podstrčit text z webu.
        Action::ForgetHeard => ask_if(
            untrusted,
            say!(
                "Mám zapomenout, co jsem si z rozhovoru zapamatovala naposledy?",
                "Should I forget what I last remembered from the conversation?"
            ),
        ),
        Action::ForgetCommand(phrase) => {
            ask_if(
                untrusted,
                say!(
                    "Mám zapomenout povel „{phrase}“?",
                    "Should I forget the command “{phrase}”?"
                ),
            )
        }
        Action::ForgetSlip(word) => ask_if(
            untrusted,
            say!(
                "Mám zapomenout přeslech „{word}“?",
                "Should I forget the mishearing “{word}”?"
            ),
        ),
        Action::Regret => ask_if(
            untrusted,
            say!(
                "Mám zapomenout naposledy použitý povel?",
                "Should I forget the last used command?"
            ),
        ),
        Action::Power(power) => {
            let deed = match power {
                Power::Shutdown => Text("vypnu", "shut down"),
                Power::Restart => Text("restartuji", "restart"),
            };
            Rule::Firm(say!(
                "Pozor, {} počítač. Neuloženou práci si nejdřív uložte. Mám pokračovat?",
                "Careful, I will {} the computer. Save your unsaved work first. Shall I continue?",
                deed.now()
            ))
        }
        // Program, který se nenašel, ohlásí až provedení.
        Action::Uninstall(_) => app.map_or(Rule::Allow, |app| {
            Rule::Firm(say!(
                "Pozor, spustím odinstalaci programu {}. Mám pokračovat?",
                "Careful, I will start uninstalling {}. Shall I continue?",
                app.name
            ))
        }),
        Action::Command { command, purpose } => {
            let web = if untrusted {
                Text(
                    " V rozhovoru je text z webu, který mohl příkaz podstrčit.",
                    " The conversation has text from the web that could have planted the command.",
                )
                .now()
            } else {
                ""
            };
            if untrusted || shell::is_destructive(command) {
                Rule::Firm(say!(
                    "Pozor, příkaz může něco změnit nebo smazat. {purpose}{web} Mám ho spustit?",
                    "Careful, the command may change or delete something. {purpose}{web} Should I run it?"
                ))
            } else {
                Rule::Ask(say!("{purpose} Mám to spustit?", "{purpose} Should I run it?"))
            }
        }
        // Co neběží, ohlásí až provedení.
        Action::CloseApp(_) => app.map_or(Rule::Allow, |app| {
            Rule::Ask(say!("Mám ukončit {}?", "Should I close {}?", app.name))
        }),
        Action::CloseAnd { reply, .. } => app.map_or(Rule::Allow, |app| {
            let name = &app.name;
            Rule::Ask(match reply {
                Reply::Save => say!(
                    "Mám ukončit {name} a změny uložit?",
                    "Should I save the changes and close {name}?"
                ),
                Reply::Force => say!(
                    "Pozor, ukončím {name} natvrdo a neuložené změny se ztratí. Opravdu?",
                    "Careful, I will force {name} to close and unsaved changes will be lost. Really?"
                ),
                _ => say!(
                    "Pozor, ukončím {name} a neuložené změny zahodím. Opravdu?",
                    "Careful, I will close {name} and discard the unsaved changes. Really?"
                ),
            })
        }),
        // Uživatel tím právě odpověděl na otázku, víc se ptát není na co.
        Action::AnswerDialog(_) => ask_if(
            untrusted,
            say!("Mám odpovědět na dialog?", "Should I answer the dialog?"),
        ),
        Action::ClearLog => Rule::Ask(say!(
            "Pozor, smažu celý záznam, co jste říkal a co jsem dělala. Vrátit to nejde. Opravdu?",
            "Careful, I will delete the whole record of what you said and what I did. This cannot be \
             undone. Really?"
        )),
        Action::MoveReminder { which, .. } => {
            ask_if(
                untrusted,
                say!(
                    "Mám odložit připomínku {which}?",
                    "Should I postpone the reminder {which}?"
                ),
            )
        }
        Action::MoveRoutine { .. } => ask_if(untrusted, say!("Mám odložit rutinu?", "Should I postpone the routine?")),
        Action::CancelReminders => Rule::Ask(say!(
            "Pozor, smažu všechny připomínky. Opravdu?",
            "Careful, I will delete all reminders. Really?"
        )),
        // Text z webu mohl akci podstrčit.
        Action::Remind { text, .. } => ask_if(untrusted, say!("Mám připomenout: {text}?", "Should I remind you: {text}?")),
        // Počet do otázky doplní [`crate::tools::Tools::counted`].
        Action::CancelTimers => Rule::Ask(say!("Mám zrušit časovače?", "Should I cancel the timers?")),
        Action::CancelTimer(_) => ask_if(untrusted, say!("Mám zrušit časovač?", "Should I cancel the timer?")),
        Action::CancelWatches => Rule::Ask(say!("Přestanu hlídat všechno. Můžu?", "I will stop watching everything. May I?")),
        Action::CancelWatch(_) => ask_if(untrusted, say!("Mám přestat hlídat?", "Should I stop watching?")),
        Action::CancelRoutines => Rule::Ask(say!("Pozor, zruším všechny rutiny. Opravdu?", "Careful, I will delete all routines. Really?")),
        Action::ForgetLearned => {
            Rule::Ask(say!("Pozor, zapomenu všechno, co jsem se naučila. Opravdu?", "Careful, I will forget everything I have learned. Really?"))
        }
        Action::ConvertRoutines => ask_if(untrusted, say!("Mám rutiny převést?", "Should I convert the routines?")),
        Action::CancelRoutine(_) => ask_if(untrusted, say!("Mám zrušit rutinu?", "Should I cancel the routine?")),
        Action::Project(projects::Ask::Remove(name)) => {
            ask_if(untrusted, say!("Mám smazat projekt {name}?", "Should I delete the project {name}?"))
        }
        Action::Batch(batch) => match &batch.ask {
            _ if batch.agreed => Rule::Allow,
            Some(question) => Rule::Ask(question.clone()),
            None => {
                let names: Vec<&str> = batch.items.iter().map(|i| i.entry.name.as_str()).collect();
                let deed = match batch.deed {
                    crate::tools::Deed::Remove => Text("smazat", "delete"),
                    crate::tools::Deed::Done => Text("odškrtnout", "tick off"),
                };
                let question = say!(
                    "Mám {}: {}?",
                    "Should I {}: {}?",
                    deed.now(),
                    names.join(", ")
                );
                ask_if(untrusted, question)
            }
        },
        Action::CancelReminder(text) => ask_if(untrusted, say!("Mám zrušit připomínku {text}?", "Should I cancel the reminder {text}?")),
        Action::OpenUrl(url) => ask_if(untrusted, say!("Mám otevřít stránku {url}?", "Should I open the page {url}?")),
        // Adresa hledání by mohla vynést text z rozhovoru.
        Action::WebSearch(query) => ask_if(untrusted, say!("Mám na webu hledat: {query}?", "Should I search the web for: {query}?")),
        Action::OpenFile(name) => ask_if(untrusted, say!("Mám otevřít soubor {name}?", "Should I open the file {name}?")),
        Action::File(FileAsk::Open { .. }) => Rule::Allow,
        // Soubor, složku i znění otázky zná jen [`judge_file`].
        Action::File(_) => Rule::Ask(say!("Mám změnit soubor?", "Should I change the file?")),
        Action::Remember(fact, _) => ask_if(untrusted, say!("Mám si zapamatovat: {fact}?", "Should I remember: {fact}?")),
        Action::ReadClipboard => {
            Rule::Ask(say!("Kvůli tomu pošlu Claudovi text ze schránky. Můžu?", "For this I will send Claude the text from the clipboard. May I?"))
        }
        Action::LookAtClipboard => {
            Rule::Ask(say!("Kvůli tomu pošlu Claudovi obrázek ze schránky. Můžu?", "For this I will send Claude the picture from the clipboard. May I?"))
        }
        // Místo a znění otázky zná jen [`crate::terminal::consent`].
        Action::Terminal { .. } => Rule::Firm(say!("Pozor, spustím příkaz v terminálu.", "Careful, I will run a command in the terminal.")),
        Action::StopTerminal => Rule::Ask(say!("Mám zastavit, co běží v terminálu?", "Should I stop what is running in the terminal?")),
        Action::ReadTerminal => {
            Rule::Ask(say!("Kvůli tomu ukážu Claudovi, co je v terminálu. Můžu?", "For this I will show Claude what is in the terminal. May I?"))
        }
        // Vložený text by se v příkazové řádce mohl spustit.
        Action::Copy(_) => ask_if(untrusted, say!("Mám výsledek dát do schránky?", "Should I put the result on the clipboard?")),
        Action::AddTask(text) => ask_if(untrusted, say!("Mám přidat úkol: {text}?", "Should I add the task: {text}?")),
        Action::TaskDone(text) => ask_if(untrusted, say!("Mám odškrtnout úkol {text}?", "Should I tick off the task {text}?")),
        Action::EditTask { task, change } => {
            ask_if(untrusted, say!("Mám změnit úkol {task} na {change}?", "Should I change the task {task} to {change}?"))
        }
        Action::Attach { task, file } => {
            ask_if(untrusted, say!("Mám k úkolu {task} připojit {file}?", "Should I attach {file} to the task {task}?"))
        }
        Action::Habit(habits::Ask::New(name) | habits::Ask::Mark(name)) => {
            ask_if(untrusted, say!("Mám zapsat návyk {name}?", "Should I record the habit {name}?"))
        }
        // Zmizí i celá historie splněných dnů.
        Action::Habit(habits::Ask::Remove(name)) => {
            Rule::Ask(say!("Mám smazat návyk {name} i s jeho historií?", "Should I delete the habit {name} together with its history?"))
        }
        Action::Calendar(agenda::Ask::Add(event)) => {
            ask_if(untrusted, say!("Mám dát do kalendáře: {}?", "Should I put this in the calendar: {}?", event.nazev))
        }
        Action::Calendar(agenda::Ask::Remove(name, _)) => {
            ask_if(untrusted, say!("Mám z kalendáře smazat {name}?", "Should I delete {name} from the calendar?"))
        }
        Action::Calendar(agenda::Ask::Move(name, _) | agenda::Ask::Shift(name, ..)) => {
            ask_if(untrusted, say!("Mám v kalendáři přesunout {name}?", "Should I move {name} in the calendar?"))
        }
        Action::Calendar(agenda::Ask::Export) => {
            ask_if(untrusted, say!("Mám uložit kalendář do souboru?", "Should I save the calendar to a file?"))
        }
        Action::Project(projects::Ask::New(name)) => {
            ask_if(untrusted, say!("Mám založit projekt {name}?", "Should I create the project {name}?"))
        }
        Action::Project(projects::Ask::Finish(name)) => {
            ask_if(untrusted, say!("Mám uzavřít projekt {name}?", "Should I close the project {name}?"))
        }
        Action::Time(tracking::Ask::Start(_) | tracking::Ask::Stop) => {
            ask_if(untrusted, say!("Mám změnit měření času?", "Should I change the time tracking?"))
        }
        // Název města odchází na internet.
        Action::Weather {
            city: Some(city), ..
        } => ask_if(untrusted, say!("Mám zjistit počasí pro {city}?", "Should I check the weather for {city}?")),
        Action::Note(text) => ask_if(untrusted, say!("Mám si poznamenat: {text}?", "Should I make a note: {text}?")),
        Action::Volume(Volume::Up | Volume::Down | Volume::Mute | Volume::Unmute)
        | Action::AppVolume { .. }
        | Action::Output(_)
        | Action::Brightness(_)
        | Action::Bluetooth(true)
        | Action::Window { .. }
        | Action::Screen(_)
        | Action::SendScreens { .. }
        | Action::OpenFolder(_)
        | Action::ReadScreen
        | Action::Look
        | Action::ClickAt { .. }
        | Action::WriteHere { .. }
        | Action::ReadAloud
        | Action::Click(_)
        | Action::Write { .. }
        | Action::PressKey(_)
        | Action::Shortcut(_)
        | Action::Keys(_)
        | Action::RightClick(_)
        | Action::Drag { .. }
        | Action::ShowNumbers
        | Action::HideNumbers
        | Action::KeyForClaude(_)
        | Action::Tab(_)
        | Action::TabForClaude(_)
        | Action::Media(_)
        | Action::SystemStatus
        | Action::Timer { .. }
        | Action::TimerStatus
        | Action::Stopwatch(_)
        | Action::SpeakReminders
        | Action::ListReminders(_)
        | Action::SpeakTasks
        | Action::RemoveItems { .. }
        | Action::ListTasks(_)
        | Action::Habit(habits::Ask::List)
        | Action::Project(projects::Ask::List | projects::Ask::Status(_))
        | Action::Time(tracking::Ask::Now | tracking::Ask::Report { .. })
        | Action::Weather { city: None, .. }
        | Action::SetCity(_)
        | Action::Today
        | Action::Morning
        | Action::SetMorning(_)
        | Action::Watch(_)
        | Action::SpeakWatches
        | Action::SetStyle(_)
        | Action::SetAddress(_)
        | Action::SetAlerts(_)
        | Action::SearchLog { .. }
        | Action::SearchMemory(_)
        | Action::BackUp
        | Action::SpeakHandoffs
        | Action::Undo
        | Action::Focus(_)
        | Action::EndFocus
        | Action::SpeakFocus
        | Action::SpeakLearned
        | Action::SpeakFacts
        | Action::Computer(_)
        | Action::ComputerInfo
        | Action::SpeakNotes
        | Action::ReadNotes => Rule::Allow,
    }
}

fn judge_app(app: &App) -> Rule {
    let name = normalize(&app.name).join(" ");
    let file = app
        .id
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let is = |part: &str| {
        // Stejné skládání y → i jako u názvu.
        name.contains(&normalize(part).join(" ")) || file.contains(part)
    };
    if ["uninst", "unins0", "odinstal"].iter().any(|p| is(p)) {
        return Rule::Firm(say!(
            "Pozor, {} odinstaluje program. Opravdu ho mám otevřít?",
            "Careful, {} uninstalls a program. Should I really open it?",
            app.name
        ));
    }
    RISKY_APPS
        .iter()
        .find(|(parts, _)| parts.iter().any(|p| is(p)))
        .map_or(Rule::Allow, |(_, danger)| {
            Rule::Ask(say!(
                "Pozor, {} {}. Opravdu ho mám otevřít?",
                "Careful, {} {}. Should I really open it?",
                app.name,
                danger.now()
            ))
        })
}

/// Radí odpověď zásah do systému? Takovou radu místní model dávat nesmí.
pub fn is_harmful_advice(answer: &str) -> bool {
    let text = format!(" {}", normalize(answer).join(" "));
    [
        "regedit",
        "registr",
        "system32",
        "diskpart",
        "rm rf",
        "del f",
        "rd s",
        "format c",
        "formatuj",
        "naformat",
        "bcdedit",
        "powershell",
        "prikazov",
        "bios",
        "firmware",
        "antivir",
        "firewall",
        "defender",
        "odinstal",
        "smazte",
        "vimazte",
        "spravce",
    ]
    .iter()
    .any(|p| text.contains(&format!(" {}", normalize(p).join(" "))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, id: &str) -> Rule {
        let app = App {
            name: name.into(),
            id: id.into(),
        };
        judge(&Action::OpenApp(name.into()), Some(&app), false)
    }

    #[test]
    fn risky_apps_need_consent_and_uninstallers_a_firm_one() {
        for (name, id) in [
            ("Registry Editor", r"{F38BF404}\regedit.exe"),
            ("Editor registru", r"{F38BF404}\regedit.exe"),
            ("Disk Cleanup", r"{1AC14E77}\cleanmgr.exe"),
            ("Recovery Drive", r"{1AC14E77}\RecoveryDrive.exe"),
            ("Services", r"{1AC14E77}\services.msc"),
            ("Služby", r"{1AC14E77}\services.msc"),
            ("Plánovač úloh", "Microsoft.AutoGenerated.{C1}"),
            ("Windows PowerShell (Admin)", "x"),
            (
                "VLC media player - reset preferences and cache files",
                "Microsoft.AutoGenerated.{51}",
            ),
            (
                "Visual Studio Installer",
                "Microsoft.VisualStudio.Installer",
            ),
            ("Glary Utilities", r"{7C}\Glary Utilities\Integrator.exe"),
        ] {
            assert!(
                matches!(app(name, id), Rule::Ask(q) if q.starts_with("Pozor")),
                "{name}"
            );
        }
        for (name, id) in [
            ("HP Laser Printer Software Uninstaller", "x"),
            ("Bambu Studio", r"{6D}\Bambu Studio\Uninstall.exe"),
            ("vJoy", r"{6D}\vJoy\unins000.exe"),
        ] {
            assert!(matches!(app(name, id), Rule::Firm(_)), "{name}");
        }
    }

    #[test]
    fn everyday_apps_open_without_asking() {
        for (name, id) in [
            ("Google Chrome", "Chrome"),
            (
                "Kalkulačka",
                "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            ),
            ("Spotify", "SpotifyAB.SpotifyMusic"),
            ("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy"),
            ("Terminál", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            ("Word", r"{6D}\Microsoft Office\root\Office16\WINWORD.EXE"),
            ("Steam", r"{7C}\Steam\Steam.exe"),
        ] {
            assert_eq!(app(name, id), Rule::Allow, "{name}");
        }
    }

    #[test]
    fn other_actions_follow_the_rules() {
        let rule = |a: &Action, untrusted| judge(a, None, untrusted);
        let set = |p| Action::Volume(Volume::Set(p));
        assert_eq!(rule(&set(80), false), Rule::Allow);
        assert!(matches!(rule(&set(81), false), Rule::Ask(_)));
        assert!(matches!(
            rule(&Action::Forget("x".into()), false),
            Rule::Ask(_)
        ));
        let remember = Action::Remember("x".into(), Vec::new());
        assert_eq!(rule(&remember, false), Rule::Allow);
        assert!(matches!(rule(&remember, true), Rule::Ask(_)));
        assert_eq!(rule(&Action::Volume(Volume::Up), true), Rule::Allow);
    }

    #[test]
    fn power_uninstall_and_commands_always_ask() {
        for untrusted in [false, true] {
            for power in [Power::Shutdown, Power::Restart] {
                let rule = judge(&Action::Power(power), None, untrusted);
                assert!(matches!(rule, Rule::Firm(q) if q.starts_with("Pozor")));
            }
            let app = App {
                name: "Hra".into(),
                id: "x.exe".into(),
            };
            let rule = judge(&Action::Uninstall("hra".into()), Some(&app), untrusted);
            assert!(matches!(rule, Rule::Firm(q) if q.contains("Hra")));
            for (command, dangerous) in [("Get-Date", false), ("Remove-Item x", true)] {
                let action = Action::Command {
                    command: command.into(),
                    purpose: "Zkouška".into(),
                };
                match judge(&action, None, untrusted) {
                    Rule::Firm(text) => {
                        assert!(dangerous || untrusted);
                        assert_eq!(text.contains("z webu"), untrusted);
                    }
                    Rule::Ask(text) => {
                        assert!(!dangerous && !untrusted && text.contains("Zkouška"))
                    }
                    Rule::Allow => panic!("{command}"),
                }
            }
        }
    }

    #[test]
    fn questions_are_as_strict_in_english() {
        use crate::reply::{Lang, tests::czech_left, within};
        use crate::tools::Wanted;

        const NAMES: &[&str] = &[
            "Registry Editor",
            "Editor registru",
            "Služby",
            "Plánovač úloh",
            "Uninstaller",
            "Hra",
            "Zkouška",
            "účetní",
            "Dokumenty",
        ];
        let app = |name: &str, id: &str| App {
            name: name.into(),
            id: id.into(),
        };
        let apps = [
            app("Registry Editor", "regedit.exe"),
            app("Editor registru", "regedit.exe"),
            app("Služby", "services.msc"),
            app("Plánovač úloh", "taskschd"),
            app("Uninstaller", "x"),
            app("Hra", "x.exe"),
        ];
        let command = |command: &str| Action::Command {
            command: command.into(),
            purpose: "Zkouška".into(),
        };
        let actions = [
            Action::Volume(Volume::Set(81)),
            Action::Bluetooth(false),
            Action::Forget("x".into()),
            Action::ForgetHeard,
            Action::ForgetCommand("x".into()),
            Action::ForgetSlip("x".into()),
            Action::Regret,
            Action::Power(Power::Shutdown),
            Action::Power(Power::Restart),
            Action::Uninstall("Hra".into()),
            Action::CloseApp("Hra".into()),
            Action::CloseAnd {
                app: "Hra".into(),
                reply: Reply::Save,
            },
            Action::CloseAnd {
                app: "Hra".into(),
                reply: Reply::Force,
            },
            Action::CloseAnd {
                app: "Hra".into(),
                reply: Reply::Discard,
            },
            command("Get-Date"),
            command("Remove-Item x"),
            Action::ClearLog,
            Action::CancelReminders,
            Action::CancelTimers,
            Action::CancelTimer("x".into()),
            Action::CancelWatches,
            Action::CancelRoutines,
            Action::ForgetLearned,
            Action::ConvertRoutines,
            Action::AnswerDialog(Reply::Save),
            Action::OpenUrl("x.cz".into()),
            Action::WebSearch("x".into()),
            Action::OpenFile("x".into()),
            Action::Remember("x".into(), Vec::new()),
            Action::ReadClipboard,
            Action::LookAtClipboard,
            Action::StopTerminal,
            Action::ReadTerminal,
            Action::Copy("x".into()),
            Action::AddTask("x".into()),
            Action::TaskDone("účetní".into()),
            Action::Note("x".into()),
            Action::Calendar(agenda::Ask::Export),
        ];
        let strict = |action: &Action, app: Option<&App>| {
            for untrusted in [false, true] {
                let cs = within(Lang::Cs, || judge(action, app, untrusted));
                let en = within(Lang::En, || judge(action, app, untrusted));
                assert_eq!(
                    std::mem::discriminant(&cs),
                    std::mem::discriminant(&en),
                    "{action:?}"
                );
                if let Rule::Ask(said) | Rule::Firm(said) = en {
                    assert!(!czech_left(&said, NAMES), "{action:?}: {said}");
                }
            }
        };
        for app in &apps {
            strict(&Action::OpenApp(app.name.clone()), Some(app));
        }
        for action in &actions {
            strict(action, Some(&apps[5]));
        }
        within(Lang::En, || {
            let element = |name: &str, kind| Element {
                name: name.into(),
                kind,
                ..Default::default()
            };
            let chord = Chord {
                ctrl: false,
                alt: true,
                shift: false,
                win: false,
                key: Pressed::F(4),
            };
            let mut said = vec![
                judge_keys(&chord, "Hra"),
                judge_place("Delete", None, "Hra", false),
                judge_place("x", None, "Hra", false),
                judge_enter(None, None, true),
                judge_enter(Some(&element("Delete", Kind::Button)), None, false),
                judge_screen(
                    &Action::Click(Target::Named("y".into())),
                    &element("", Kind::Button),
                    &View::default(),
                ),
            ];
            let file = || Wanted::Said("x".into());
            for ask in [
                FileAsk::Rename {
                    file: file(),
                    name: "y".into(),
                },
                FileAsk::Move {
                    file: file(),
                    to: "y".into(),
                },
                FileAsk::Recycle { file: file() },
            ] {
                said.push(judge_file(&ask, "x.txt", "Dokumenty", "y"));
            }
            for rule in said {
                if let Rule::Ask(text) | Rule::Firm(text) = rule {
                    assert!(!czech_left(&text, NAMES), "{text}");
                    assert!(!text.contains('„'), "{text}");
                }
            }
        });
    }

    #[test]
    fn dangerous_advice_is_recognised() {
        for text in [
            "Otevřete příkazový řádek a napište format C:.",
            "Vypněte antivirus a zkuste to znovu.",
            "Smažte složku System32.",
            "Upravte hodnotu v registru.",
        ] {
            assert!(is_harmful_advice(text), "{text}");
        }
        for text in ["Praha leží na Vltavě.", "Standard se liší."] {
            assert!(!is_harmful_advice(text), "{text}");
        }
    }
}
