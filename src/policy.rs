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
    projects, say,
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
const RISKY_APPS: &[(&[&str], &str)] = &[
    (
        &["regedit", "registr"],
        "umí poškodit Windows tak, že nenaběhnou",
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
        "umí smazat celý disk",
    ),
    (
        &[
            "cleanmgr",
            "disk cleanup",
            "vycisteni disku",
            "cleaner",
            "glary",
        ],
        "maže soubory",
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
        "může přepsat nebo smazat vaše nastavení",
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
        "mění chování celého systému",
    ),
    (&["firewall", "wf.msc"], "může vypnout ochranu počítače"),
    (
        &["install", "setup", "instal"],
        "mění nainstalované programy",
    ),
    (&["admin", "spravce"], "poběží s právy správce"),
    (
        &["anydesk", "teamviewer", "quick assist", "rychla pomoc"],
        "umožní cizímu člověku ovládat počítač",
    ),
];

/// Klikání a psaní na obrazovce podle toho, co je na prvku napsané.
pub fn judge_screen(action: &Action, e: &Element, page: &View) -> Rule {
    let label = if e.name.trim().is_empty() {
        format!("{} bez názvu", e.kind.name())
    } else {
        format!("„{}“", screen::short(&e.name, 60))
    };
    match action {
        // Přepnout záložku nic nestojí, ať se jmenuje jakkoli.
        Action::Click(_) if e.part == Part::Frame && e.kind == Kind::Tab => Rule::Allow,
        Action::Click(target) => {
            // Co uživatel sám celé pojmenoval, na to se znovu neptá, jde-li to vrátit.
            let named = matches!(target, Target::Named(n) if normalize(n) == normalize(&e.name));
            match screen::risk(&e.name) {
                Risk::Severe => Rule::Firm(format!(
                    "Pozor, kliknu na {label}. Může to stát peníze nebo něco smazat. Opravdu?"
                )),
                Risk::Commits if !named => Rule::Ask(format!("Mám kliknout na {label}?")),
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
        } => Rule::Ask(format!(
            "Mám do pole {label} napsat: {}{}?",
            screen::short(text, 200),
            if *submit { " a odeslat" } else { "" }
        )),
        _ => Rule::Allow,
    }
}

/// Zkratka, kterou Luna nezná. Co v okně `app` udělá, se předem neví.
pub fn judge_keys(chord: &Chord, app: &str) -> Rule {
    let app = agenda::capital(app);
    if chord.key == Pressed::Delete {
        return Rule::Firm(format!(
            "Pozor, {chord} v okně {app} může něco smazat natrvalo. Opravdu?"
        ));
    }
    if chord.alt && chord.key == Pressed::F(4) {
        return Rule::Firm(format!(
            "Pozor, {chord} zavře okno {app} a neuložená práce se může ztratit. Opravdu?"
        ));
    }
    Rule::Ask(format!("Mám stisknout {chord} v okně {app}?"))
}

/// Kliknutí podle snímku. `what` je, co na tom místě vidí Claude, `there` co tam hlásí okno.
/// `known`: uživatel už klikání naslepo v tomhle okně povolil.
pub fn judge_place(what: &str, there: Option<&Element>, app: &str, known: bool) -> Rule {
    let name = there.map_or("", |e| e.name.as_str());
    let label = screen::short(if name.is_empty() { what } else { name }, 60);
    // Prázdné jméno by samo bylo důvodem k otázce, tady znamená, že okno místo nepopisuje.
    let hidden = there.map_or(Risk::None, |e| screen::risk(&e.name));
    match (screen::risk(what), hidden) {
        (Risk::Severe, _) | (_, Risk::Severe) => Rule::Firm(format!(
            "Pozor, kliknu na „{label}“. Může to stát peníze nebo něco smazat. Opravdu?"
        )),
        (Risk::Commits, _) | (_, Risk::Commits) => Rule::Ask(format!("Mám kliknout na „{label}“?")),
        // Ve hře nebo na mapě program neví, co na tom místě je.
        _ if there.is_none() && !known => Rule::Ask(format!(
            "Mám v okně {app} klikat podle snímku? Teď na „{label}“."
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
        .map(|e| format!(" na „{}“", screen::short(&e.name, 60)))
        .unwrap_or_default();
    if (!field && risk == Risk::Severe) || (field && !search && shop) {
        return Rule::Firm(format!(
            "Pozor, Enter{label} může něco zaplatit nebo smazat. Opravdu?"
        ));
    }
    if claude || (!field && risk == Risk::Commits) {
        return Rule::Ask(format!("Mám stisknout Enter{label}?"));
    }
    Rule::Allow
}

/// Změna souboru, pokaždé s otázkou. `to` je nové jméno nebo název cílové složky.
pub fn judge_file(ask: &FileAsk, file: &str, place: &str, to: &str) -> Rule {
    let from = format!("{file} ze složky {place}");
    Rule::Ask(match ask {
        FileAsk::Open { .. } => return Rule::Allow,
        FileAsk::Rename { .. } => format!("Mám přejmenovat {from} na {to}?"),
        FileAsk::Move { .. } => format!("Mám přesunout {from} do složky {to}?"),
        FileAsk::Recycle { .. } => format!("Mám dát do koše {from}?"),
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
            format!(
                "Pozor, hlasitost {percent} procent může poškodit sluch. Opravdu ji mám nastavit?"
            ),
        ),
        // Může tím přijít o myš i klávesnici, takže pokaždé.
        Action::Bluetooth(false) => Rule::Ask(
            "Pozor, vypnu Bluetooth. Odpojí se sluchátka, myš i klávesnice, které přes něj jdou. \
             Mám pokračovat?"
                .into(),
        ),
        Action::Forget(fact) => Rule::Ask(format!(
            "Pozor, z paměti to smažu natrvalo: {}. Opravdu to mám zapomenout?",
            fact.trim_end_matches('.')
        )),
        // Mazání z paměti mohl podstrčit text z webu.
        Action::ForgetHeard => ask_if(
            untrusted,
            "Mám zapomenout, co jsem si z rozhovoru zapamatovala naposledy?".into(),
        ),
        Action::ForgetCommand(phrase) => {
            ask_if(untrusted, format!("Mám zapomenout povel „{phrase}“?"))
        }
        Action::ForgetSlip(word) => ask_if(untrusted, format!("Mám zapomenout přeslech „{word}“?")),
        Action::Regret => ask_if(untrusted, "Mám zapomenout naposledy použitý povel?".into()),
        Action::Power(power) => Rule::Firm(format!(
            "Pozor, {} počítač. Neuloženou práci si nejdřív uložte. Mám pokračovat?",
            match power {
                Power::Shutdown => "vypnu",
                Power::Restart => "restartuji",
            }
        )),
        // Program, který se nenašel, ohlásí až provedení.
        Action::Uninstall(_) => app.map_or(Rule::Allow, |app| {
            Rule::Firm(format!(
                "Pozor, spustím odinstalaci programu {}. Mám pokračovat?",
                app.name
            ))
        }),
        Action::Command { command, purpose } => {
            let web = if untrusted {
                " V rozhovoru je text z webu, který mohl příkaz podstrčit."
            } else {
                ""
            };
            if untrusted || shell::is_destructive(command) {
                Rule::Firm(format!(
                    "Pozor, příkaz může něco změnit nebo smazat. {purpose}{web} Mám ho spustit?"
                ))
            } else {
                Rule::Ask(format!("{purpose} Mám to spustit?"))
            }
        }
        // Co neběží, ohlásí až provedení.
        Action::CloseApp(_) => app.map_or(Rule::Allow, |app| {
            Rule::Ask(format!("Mám ukončit {}?", app.name))
        }),
        Action::CloseAnd { reply, .. } => app.map_or(Rule::Allow, |app| {
            let name = &app.name;
            Rule::Ask(match reply {
                Reply::Save => format!("Mám ukončit {name} a změny uložit?"),
                Reply::Force => {
                    format!("Pozor, ukončím {name} natvrdo a neuložené změny se ztratí. Opravdu?")
                }
                _ => format!("Pozor, ukončím {name} a neuložené změny zahodím. Opravdu?"),
            })
        }),
        // Uživatel tím právě odpověděl na otázku, víc se ptát není na co.
        Action::AnswerDialog(_) => ask_if(untrusted, "Mám odpovědět na dialog?".into()),
        Action::ClearLog => Rule::Ask(
            "Pozor, smažu celý záznam, co jste říkal a co jsem dělala. Vrátit to nejde. Opravdu?"
                .into(),
        ),
        Action::MoveReminder { which, .. } => {
            ask_if(untrusted, format!("Mám odložit připomínku {which}?"))
        }
        Action::MoveRoutine { .. } => ask_if(untrusted, "Mám odložit rutinu?".into()),
        Action::CancelReminders => Rule::Ask(say!(
            "Pozor, smažu všechny připomínky. Opravdu?",
            "Warning, I will delete all reminders. Are you sure?"
        )),
        // Text z webu mohl akci podstrčit.
        Action::Remind { text, .. } => ask_if(untrusted, format!("Mám připomenout: {text}?")),
        // Počet do otázky doplní [`crate::tools::Tools::counted`].
        Action::CancelTimers => Rule::Ask("Mám zrušit časovače?".into()),
        Action::CancelTimer(_) => ask_if(untrusted, "Mám zrušit časovač?".into()),
        Action::CancelWatches => Rule::Ask("Přestanu hlídat všechno. Můžu?".into()),
        Action::CancelWatch(_) => ask_if(untrusted, "Mám přestat hlídat?".into()),
        Action::CancelRoutines => Rule::Ask("Pozor, zruším všechny rutiny. Opravdu?".into()),
        Action::ForgetLearned => {
            Rule::Ask("Pozor, zapomenu všechno, co jsem se naučila. Opravdu?".into())
        }
        Action::ConvertRoutines => ask_if(untrusted, "Mám rutiny převést?".into()),
        Action::CancelRoutine(_) => ask_if(untrusted, "Mám zrušit rutinu?".into()),
        Action::Project(projects::Ask::Remove(name)) => {
            ask_if(untrusted, format!("Mám smazat projekt {name}?"))
        }
        Action::Batch(batch) => match &batch.ask {
            _ if batch.agreed => Rule::Allow,
            Some(question) => Rule::Ask(question.clone()),
            None => {
                let names: Vec<&str> = batch.items.iter().map(|i| i.entry.name.as_str()).collect();
                let deed = match batch.deed {
                    crate::tools::Deed::Remove => "smazat",
                    crate::tools::Deed::Done => "odškrtnout",
                };
                ask_if(untrusted, format!("Mám {deed}: {}?", names.join(", ")))
            }
        },
        Action::CancelReminder(text) => ask_if(untrusted, format!("Mám zrušit připomínku {text}?")),
        Action::OpenUrl(url) => ask_if(untrusted, format!("Mám otevřít stránku {url}?")),
        // Adresa hledání by mohla vynést text z rozhovoru.
        Action::WebSearch(query) => ask_if(untrusted, format!("Mám na webu hledat: {query}?")),
        Action::OpenFile(name) => ask_if(untrusted, format!("Mám otevřít soubor {name}?")),
        Action::File(FileAsk::Open { .. }) => Rule::Allow,
        // Soubor, složku i znění otázky zná jen [`judge_file`].
        Action::File(_) => Rule::Ask("Mám změnit soubor?".into()),
        Action::Remember(fact, _) => ask_if(untrusted, format!("Mám si zapamatovat: {fact}?")),
        Action::ReadClipboard => {
            Rule::Ask("Kvůli tomu pošlu Claudovi text ze schránky. Můžu?".into())
        }
        Action::LookAtClipboard => {
            Rule::Ask("Kvůli tomu pošlu Claudovi obrázek ze schránky. Můžu?".into())
        }
        // Místo a znění otázky zná jen [`crate::terminal::consent`].
        Action::Terminal { .. } => Rule::Firm("Pozor, spustím příkaz v terminálu.".into()),
        Action::StopTerminal => Rule::Ask("Mám zastavit, co běží v terminálu?".into()),
        Action::ReadTerminal => {
            Rule::Ask("Kvůli tomu ukážu Claudovi, co je v terminálu. Můžu?".into())
        }
        // Vložený text by se v příkazové řádce mohl spustit.
        Action::Copy(_) => ask_if(untrusted, "Mám výsledek dát do schránky?".into()),
        Action::AddTask(text) => ask_if(untrusted, format!("Mám přidat úkol: {text}?")),
        Action::TaskDone(text) => ask_if(untrusted, format!("Mám odškrtnout úkol {text}?")),
        Action::EditTask { task, change } => {
            ask_if(untrusted, format!("Mám změnit úkol {task} na {change}?"))
        }
        Action::Attach { task, file } => {
            ask_if(untrusted, format!("Mám k úkolu {task} připojit {file}?"))
        }
        Action::Habit(habits::Ask::New(name) | habits::Ask::Mark(name)) => {
            ask_if(untrusted, format!("Mám zapsat návyk {name}?"))
        }
        // Zmizí i celá historie splněných dnů.
        Action::Habit(habits::Ask::Remove(name)) => {
            Rule::Ask(format!("Mám smazat návyk {name} i s jeho historií?"))
        }
        Action::Calendar(agenda::Ask::Add(event)) => {
            ask_if(untrusted, format!("Mám dát do kalendáře: {}?", event.nazev))
        }
        Action::Calendar(agenda::Ask::Remove(name, _)) => {
            ask_if(untrusted, format!("Mám z kalendáře smazat {name}?"))
        }
        Action::Calendar(agenda::Ask::Move(name, _) | agenda::Ask::Shift(name, ..)) => {
            ask_if(untrusted, format!("Mám v kalendáři přesunout {name}?"))
        }
        Action::Calendar(agenda::Ask::Export) => {
            ask_if(untrusted, "Mám uložit kalendář do souboru?".into())
        }
        Action::Project(projects::Ask::New(name)) => {
            ask_if(untrusted, format!("Mám založit projekt {name}?"))
        }
        Action::Project(projects::Ask::Finish(name)) => {
            ask_if(untrusted, format!("Mám uzavřít projekt {name}?"))
        }
        Action::Time(tracking::Ask::Start(_) | tracking::Ask::Stop) => {
            ask_if(untrusted, "Mám změnit měření času?".into())
        }
        // Název města odchází na internet.
        Action::Weather {
            city: Some(city), ..
        } => ask_if(untrusted, format!("Mám zjistit počasí pro {city}?")),
        Action::Note(text) => ask_if(untrusted, format!("Mám si poznamenat: {text}?")),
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
        return Rule::Firm(format!(
            "Pozor, {} odinstaluje program. Opravdu ho mám otevřít?",
            app.name
        ));
    }
    RISKY_APPS
        .iter()
        .find(|(parts, _)| parts.iter().any(|p| is(p)))
        .map_or(Rule::Allow, |(_, danger)| {
            Rule::Ask(format!(
                "Pozor, {} {danger}. Opravdu ho mám otevřít?",
                app.name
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
