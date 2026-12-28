//! Které jméno uživatel myslel, když ho přepis řeči napsal jinak, a kdy se na něj zeptat.

use crate::{reply::Text, say};
use std::path::Path;

use super::*;
use crate::{
    files::{self, File},
    habits,
    matcher::normalize,
    projects, reminders,
    screen::is_vault,
    similar::{self, Near},
    tasks::{self, Hit, covers, pick},
    windows_settings,
};
use similar::Kind as Sort;

/// Věc, kterou uživatel mohl myslet.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Jak ji Luna nazve v otázce.
    pub label: String,
    /// Celé jméno, podle kterého ji akce najde.
    pub value: String,
    /// Složka souboru, jinak prázdné.
    pub place: String,
}

impl Candidate {
    fn new(name: &str) -> Self {
        Self {
            label: screen::short(name, 60),
            value: name.into(),
            place: String::new(),
        }
    }

    fn file(file: &File) -> Self {
        Self {
            label: say!(
                "{} ze složky {}",
                "{} from the folder {}",
                filing::name_of(&file.path),
                places::spoken_title(&file.place)
            ),
            value: file.path.to_string_lossy().into_owned(),
            place: file.place.clone(),
        }
    }

    /// Jméno k zapamatování. U souboru bez cesty, ta by po přesunu neplatila.
    fn name(&self) -> String {
        match self.place.is_empty() {
            true => self.value.clone(),
            false => filing::name_of(Path::new(&self.value)),
        }
    }
}

/// Jméno, které uživatel neřekl přesně a Luna ho odhadla nebo si ho dala vybrat.
#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    /// Kolikáté jméno akce to je, viz [`Action::names`].
    pub slot: usize,
    pub kind: Sort,
    pub heard: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // vzniká po jednom a hned se rozebere
pub enum Resolved {
    /// Jméno najde akce sama, nebo žádné nemá.
    Same,
    /// Nic podobného není.
    Nothing,
    Guessed {
        action: Action,
        guess: Guess,
    },
    /// Musí vybrat uživatel. Nejpodobnější je první.
    Which {
        slot: usize,
        kind: Sort,
        heard: String,
        names: Vec<Candidate>,
    },
}

/// Povel, který čeká, až uživatel vybere jméno.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub actions: Vec<Action>,
    /// Pořadí akce a její odhadnuté jméno.
    pub guesses: Vec<(usize, Guess)>,
    /// U které akce a jména se vybírá.
    pub at: usize,
    pub slot: usize,
    pub kind: Sort,
    pub heard: String,
    pub names: Vec<Candidate>,
}

impl Choice {
    /// Vybírá se z připomínek samotných? Podle zvuku se nabízejí jen jejich texty.
    pub fn is_of_reminders(&self) -> bool {
        self.kind == Sort::Reminder && self.names.iter().all(|n| reminders::is_id(&n.value))
    }

    /// Co z výběru zazní v otázce.
    pub fn offered(&self) -> &[Candidate] {
        match self.is_of_reminders() {
            true => &self.names[..self.names.len().min(4)],
            false => &self.names,
        }
    }

    pub fn question(&self) -> String {
        let name = |c: &Candidate| c.label.trim_end_matches(['.', '?', '!']).to_string();
        if self.is_of_reminders() {
            let offered = self.offered();
            let lead = match offered.len() < self.names.len() {
                true => Text(
                    "Je jich víc, nejbližší jsou",
                    "There are several, the closest are",
                ),
                false => Text("Je jich víc", "There are several"),
            }
            .now();
            let names: Vec<String> = offered.iter().map(name).collect();
            let verb = match self.actions[self.at] {
                Action::MoveReminder { .. } => Text("odložit", "postpone"),
                _ => Text("zrušit", "cancel"),
            }
            .now();
            let names = names.join("; ");
            return say!(
                "{lead}: {names}. Kterou mám {verb}?",
                "{lead}: {names}. Which one should I {verb}?"
            );
        }
        match &self.names[..] {
            [] => String::new(),
            [only] => say!("Myslel jste {}?", "Did you mean {}?", name(only)),
            // Všechny mají řečená slova v popisku, žádný není přeslech.
            [a, b, ..] if self.kind == Sort::Element && !is_slip(self.kind, &self.heard, a) => {
                say!(
                    "Vidím jich víc: {}; {}. Kterou myslíte?",
                    "I see several: {}; {}. Which one do you mean?",
                    name(a),
                    name(b)
                )
            }
            [a, b, ..] => say!(
                "Myslel jste {}, nebo {}?",
                "Did you mean {}, or {}?",
                name(a),
                name(b)
            ),
        }
    }

    /// Povel s vybraným jménem. Stejné jméno v dalších akcích téže věty znamená totéž.
    pub fn pick(mut self, chosen: usize) -> (Vec<Action>, Vec<(usize, Guess)>) {
        let to = &self.names[chosen];
        for (at, action) in self.actions.iter_mut().enumerate().skip(self.at) {
            for (slot, (kind, heard)) in action.names().into_iter().enumerate() {
                if kind == self.kind && heard == self.heard {
                    *action = action.renamed(slot, to);
                    // Připomínka vybraná ze seznamu není odhad, podruhé se na ni neptá.
                    if kind == Sort::Reminder && reminders::is_id(&to.value) {
                        continue;
                    }
                    let name = to.name();
                    let guess = Guess {
                        slot,
                        kind,
                        heard,
                        name,
                    };
                    self.guesses.push((at, guess));
                }
            }
        }
        (self.actions, self.guesses)
    }

    /// Povel se vším, co v otázce zaznělo: pro každé jméno jedna akce.
    #[allow(clippy::type_complexity)] // stejný tvar jako `pick`
    pub fn pick_all(mut self) -> (Vec<Action>, Vec<(usize, Guess)>) {
        let action = &self.actions[self.at];
        let offered = self.offered().iter();
        let all: Vec<Action> = offered.map(|to| action.renamed(self.slot, to)).collect();
        for (at, _) in self.guesses.iter_mut().filter(|(at, _)| *at > self.at) {
            *at += all.len() - 1;
        }
        self.actions.splice(self.at..=self.at, all);
        (self.actions, self.guesses)
    }
}

/// Je to jméno zkomolené, nebo jen neúplné či v jiném pádě? „Fakturu“ u „Faktura leden“
/// přeslech není.
fn is_slip(kind: Sort, heard: &str, name: &Candidate) -> bool {
    match kind {
        Sort::App | Sort::Program => {
            let app = App {
                name: name.value.clone(),
                id: String::new(),
            };
            apps::find_sure(&[app], heard).is_none()
        }
        // „Sluchátka“ jsou druh, ne přeslechnuté „Headphones“.
        Sort::Output if windows_settings::form(heard).is_some() => false,
        _ => !covers(&normalize(heard), &normalize(&name.value)),
    }
}

/// Zmizí touhle změnou úkol?
fn deletes(change: &str) -> bool {
    change.split(',').any(|part| {
        let renames = normalize(part).first().is_some_and(|w| w == "prejmenuj");
        tasks::loses(part) && !renames
    })
}

impl Action {
    fn names_mut(&mut self) -> Vec<(Sort, &mut String)> {
        match self {
            Self::OpenApp(name)
            | Self::CloseApp(name)
            | Self::CloseAnd { app: name, .. }
            | Self::Window {
                app: Some(name), ..
            }
            | Self::AppVolume { app: name, .. } => vec![(Sort::App, name)],
            Self::Uninstall(name) => vec![(Sort::Program, name)],
            Self::Click(Target::Named(name))
            | Self::Write {
                field: Some(Target::Named(name)),
                ..
            }
            | Self::RightClick(Some(Target::Named(name))) => vec![(Sort::Element, name)],
            Self::Drag { from, to } => [from, to]
                .into_iter()
                .filter_map(|end| match end {
                    Target::Named(name) => Some((Sort::Element, name)),
                    _ => None,
                })
                .collect(),
            Self::Tab(Tabs::Go(Which::Named(name)) | Tabs::Close(Some(Which::Named(name)))) => {
                vec![(Sort::Tab, name)]
            }
            Self::TaskDone(name) | Self::EditTask { task: name, .. } => vec![(Sort::Task, name)],
            Self::Habit(habits::Ask::Mark(name) | habits::Ask::Remove(name)) => {
                vec![(Sort::Habit, name)]
            }
            Self::Project(
                projects::Ask::Status(name)
                | projects::Ask::Finish(name)
                | projects::Ask::Remove(name),
            ) => {
                vec![(Sort::Project, name)]
            }
            Self::CancelReminder(name) | Self::MoveReminder { which: name, .. } => {
                vec![(Sort::Reminder, name)]
            }
            Self::Output(name) => vec![(Sort::Output, name)],
            Self::OpenFile(name) => vec![(Sort::File, name)],
            Self::File(ask) => match ask.file_mut() {
                Wanted::Said(name) => vec![(Sort::File, name)],
                Wanted::Found { .. } => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// Jména věcí, se kterými akce něco udělá, jak je řekl uživatel.
    pub fn names(&self) -> Vec<(Sort, String)> {
        let mut copy = self.clone();
        let names = copy.names_mut().into_iter();
        names.map(|(kind, name)| (kind, name.clone())).collect()
    }

    /// Tatáž akce s jinou věcí.
    pub fn renamed(&self, slot: usize, to: &Candidate) -> Action {
        let mut action = self.clone();
        // Podle samotného jména by se soubor po otázce hledal znovu a mohl by to být jiný.
        let found = || Wanted::Found {
            path: to.value.clone(),
            place: to.place.clone(),
        };
        match &mut action {
            Self::OpenFile(_) => return Self::File(FileAsk::Open { file: found() }),
            Self::File(ask) => {
                *ask.file_mut() = found();
                return action;
            }
            _ => {}
        }
        if let Some((_, name)) = action.names_mut().into_iter().nth(slot) {
            name.clone_from(&to.value);
        }
        action
    }

    /// Na co se zeptat, když je jméno jen odhad a pravidla by se na akci neptala. `None`
    /// u toho, co jde snadno vrátit.
    pub fn guess_question(&self) -> Option<String> {
        let short = |name: &str| screen::short(name, 60);
        Some(match self {
            Self::EditTask { task, change } if deletes(change) => {
                say!(
                    "Mám smazat úkol {task}?",
                    "Should I delete the task {task}?"
                )
            }
            Self::Habit(habits::Ask::Remove(name)) => {
                say!(
                    "Mám smazat návyk {name}?",
                    "Should I delete the habit {name}?"
                )
            }
            Self::CancelReminder(name) => say!(
                "Mám zrušit připomínku {name}?",
                "Should I cancel the reminder {name}?"
            ),
            Self::Project(projects::Ask::Remove(name)) => say!(
                "Mám smazat projekt {name}?",
                "Should I delete the project {name}?"
            ),
            Self::Tab(Tabs::Close(Some(Which::Named(name)))) => {
                say!(
                    "Mám zavřít záložku {}?",
                    "Should I close the tab {}?",
                    short(name)
                )
            }
            Self::Click(Target::Named(name)) if screen::risk(name) >= screen::Risk::Commits => {
                say!("Mám kliknout na „{}“?", "Should I click “{}”?", short(name))
            }
            Self::Write {
                field: Some(Target::Named(name)),
                text,
                submit: true,
            } => say!(
                "Mám do pole „{}“ napsat: {} a odeslat?",
                "Should I type into the field “{}”: {} and send it?",
                short(name),
                screen::short(text, 200)
            ),
            _ => return None,
        })
    }
}

impl Tools {
    /// Najde, co uživatel jménem v akci myslel. Nic tím neprovede.
    pub fn resolve(&self, action: &Action) -> Resolved {
        self.resolve_rest(action, &[])
    }

    /// Totéž bez jmen, o kterých už je rozhodnuto.
    fn resolve_rest(&self, action: &Action, decided: &[usize]) -> Resolved {
        for (slot, (kind, heard)) in action.names().into_iter().enumerate() {
            if decided.contains(&slot) {
                continue;
            }
            let resolved = self.resolve_name(action, slot, kind, &heard);
            if resolved != Resolved::Same {
                return resolved;
            }
        }
        Resolved::Same
    }

    fn resolve_name(&self, action: &Action, slot: usize, kind: Sort, heard: &str) -> Resolved {
        if kind == Sort::Reminder {
            let now = Now::local();
            let hits = self.reminders.matching(heard, now);
            match hits.len() {
                // Proč na ten čas nic není, řekne zrušení samo.
                0 if !reminders::is_id(heard) && !reminders::is_timed(heard, now) => {}
                0 | 1 => return Resolved::Same,
                _ => {
                    let names = hits.iter().filter_map(|r| {
                        let value = r.id();
                        let label = self.reminders.label(&value, now)?;
                        Some(Candidate {
                            label: screen::short(&label, 100),
                            value,
                            place: String::new(),
                        })
                    });
                    return Resolved::Which {
                        slot,
                        kind,
                        heard: heard.into(),
                        names: names.collect(),
                    };
                }
            }
        }
        if normalize(heard).is_empty() {
            return Resolved::Same;
        }
        if kind == Sort::File {
            return self.resolve_file(action, slot, heard);
        }
        let guessed = |name: &str, heard: &str| Resolved::Guessed {
            action: action.renamed(slot, &Candidate::new(name)),
            guess: Guess {
                slot,
                kind,
                heard: heard.into(),
                name: name.into(),
            },
        };
        let which = |names: Vec<Candidate>| Resolved::Which {
            slot,
            kind,
            heard: heard.into(),
            names,
        };
        if kind == Sort::App
            && let Ok(app) = self.find_app(heard)
        {
            // Plný název už mohla do akce dát pravidla nebo model podle zvuku.
            return match self.heard_app(&app.name) {
                Some(said) => guessed(&app.name, &said),
                None if self.is_sure(heard, app) => Resolved::Same,
                None => guessed(&app.name, heard),
            };
        }
        let (names, today) = match self.known(action, kind, heard) {
            Some(known) => known,
            None => return Resolved::Same,
        };
        match today {
            Hit::One(_) => return Resolved::Same,
            Hit::Many(hits) => {
                let few = unique(hits.iter().map(|i| names[*i].clone()));
                // Vybrat není z čeho: nic nezbylo, nebo se všechny jmenují stejně.
                let alike = |name: &String| normalize(name) == normalize(&few[0]);
                if hits.len() != 1 && few.iter().all(alike) {
                    return Resolved::Same;
                }
                let mut order = match similar::near(kind, heard, &few) {
                    Near::None => Vec::new(),
                    Near::One(best) => vec![best],
                    Near::Unsure(best) => best,
                };
                let rest: Vec<usize> = (0..few.len()).filter(|i| !order.contains(i)).collect();
                order.extend(rest);
                return which(order.iter().map(|i| Candidate::new(&few[*i])).collect());
            }
            Hit::None => {}
        }
        // Kdo z několika stejně popsaných prvků je ten pravý, se jménem říct nedá.
        let same = |i: &usize| {
            let name = normalize(&names[*i]);
            names.iter().filter(|n| normalize(n) == name).count()
        };
        if let Some(name) = self.learned.name_for(kind, heard)
            && let Some(at) = names.iter().position(|n| *n == name)
            && same(&at) == 1
        {
            return guessed(&name, heard);
        }
        match similar::near(kind, heard, &names) {
            Near::None => Resolved::Nothing,
            Near::One(i) if same(&i) == 1 => guessed(&names[i], heard),
            Near::One(_) => Resolved::Nothing,
            Near::Unsure(mut hits) => {
                hits.retain(|i| same(i) == 1);
                match hits[..] {
                    [] => Resolved::Nothing,
                    [only]
                        if self
                            .asks_itself(&action.renamed(slot, &Candidate::new(&names[only]))) =>
                    {
                        guessed(&names[only], heard)
                    }
                    _ => which(hits.iter().map(|i| Candidate::new(&names[*i])).collect()),
                }
            }
        }
    }

    /// Soubor ve složkách uživatele. Víc stejně dobrých rozhodne uživatel, jen otevřít jde
    /// rovnou ten nejnovější.
    fn resolve_file(&self, action: &Action, slot: usize, heard: &str) -> Resolved {
        let opens = matches!(action, Action::OpenFile(_));
        let files = match self.user_files() {
            Ok(files) => files,
            Err(trouble) => {
                if let Action::File(ask) = action {
                    let told = Err(trouble.to_string());
                    *self.file_plan.lock().unwrap() = Some((ask.clone(), told));
                }
                return Resolved::Nothing;
            }
        };
        let mut hits = files::matching(&files, heard);
        if opens && (!hits.is_empty() || self.device.find_file(heard).is_ok()) {
            return Resolved::Same;
        }
        if hits.is_empty()
            && let Some(name) = self.learned.name_for(Sort::File, heard)
        {
            let known = (0..files.len()).filter(|i| filing::name_of(&files[*i].path) == name);
            hits = known.collect();
        }
        if hits.is_empty() {
            let stem = |file: &File| {
                let stem = file.path.file_stem().unwrap_or_default();
                stem.to_string_lossy().into_owned()
            };
            let names: Vec<String> = files.iter().map(stem).collect();
            hits = match similar::near(Sort::File, heard, &names) {
                Near::None => return Resolved::Nothing,
                Near::One(best) => vec![best],
                Near::Unsure(best) => best,
            };
        }
        let names: Vec<Candidate> = hits.iter().map(|i| Candidate::file(&files[*i])).collect();
        let heard = heard.to_string();
        match &names[..] {
            // Otevření nic nezmění a na změnu se Luna ptá sama, jedna otázka stačí.
            [only] => Resolved::Guessed {
                action: action.renamed(slot, only),
                guess: Guess {
                    slot,
                    kind: Sort::File,
                    heard,
                    name: only.name(),
                },
            },
            _ => Resolved::Which {
                slot,
                kind: Sort::File,
                heard,
                names,
            },
        }
    }

    /// Jména, ze kterých se vybírá, a co mezi nimi najde akce sama. `None`, když se dívat
    /// nedá nebo netřeba a důvod řekne až provedení.
    fn known(&self, action: &Action, kind: Sort, heard: &str) -> Option<(Vec<String>, Hit)> {
        let named = |names: Vec<String>| {
            let hit = pick(heard, &names);
            Some((names, hit))
        };
        let among = |apps: &[App], names: Vec<String>| {
            let hits: Vec<usize> = apps::find_all(apps, heard)
                .iter()
                .filter_map(|app| names.iter().position(|n| *n == app.name))
                .collect();
            let hit = match hits[..] {
                [] | [_] => Hit::None,
                _ => Hit::Many(hits),
            };
            Some((names, hit))
        };
        match kind {
            Sort::App => {
                let opens = matches!(action, Action::OpenApp(_));
                if !opens && self.closable(heard).is_some() {
                    return None;
                }
                let start = self.app_names().into_iter().map(Into::into);
                let names = unique(start.chain(self.device.open_apps()));
                let apps = self.apps.get().map(Vec::as_slice).unwrap_or_default();
                among(apps, names)
            }
            Sort::Program => {
                let programs = self.device.programs().ok()?;
                if apps::find(&programs, heard).is_ok() {
                    return None;
                }
                among(&programs, unique(programs.iter().map(|p| p.name.clone())))
            }
            Sort::Tab => {
                if self.device.has_tab(heard) {
                    return None;
                }
                let view = self.look().ok();
                let view = view.filter(|v| screen::check_app(&v.app, false).is_ok());
                let tabs = view.iter().flat_map(View::tabs);
                let names = unique(tabs.map(|(_, tab)| tab.name.clone()));
                Some((names, Hit::None))
            }
            Sort::Element => {
                let view = self.look_for(action).ok()?;
                screen::check_app(&view.app, false).ok()?;
                let field = matches!(action, Action::Write { .. });
                let wanted = |k: Kind| k.is_target(field);
                let usable: Vec<usize> = (0..view.elements.len())
                    .filter(|i| {
                        let e = &view.elements[*i];
                        wanted(e.kind) && e.enabled && !is_vault(&e.name)
                    })
                    .collect();
                let place = |i: usize| usable.iter().position(|u| *u == i);
                let hit = match view.alike(heard, wanted)[..] {
                    [] => Hit::None,
                    [_] => return None,
                    ref more => Hit::Many(more.iter().filter_map(|i| place(*i)).collect()),
                };
                let names = usable.iter().map(|i| view.elements[*i].name.clone());
                Some((names.collect(), hit))
            }
            // Soubory hledá [`Tools::resolve_file`].
            Sort::File => None,
            Sort::Task => named(self.tasks.all().iter().map(|t| t.title()).collect()),
            Sort::Habit => named(self.habits.all().into_iter().map(|h| h.nazev).collect()),
            Sort::Project => named(self.projects.all().into_iter().map(|p| p.nazev).collect()),
            Sort::Output => {
                let outputs = self.device.outputs().ok()?;
                let hit = windows_settings::pick(heard, &outputs);
                Some((outputs.into_iter().map(|o| o.name).collect(), hit))
            }
            Sort::Reminder => named(self.reminders.all().into_iter().map(|r| r.text).collect()),
        }
    }

    /// Zeptá se Luna před touhle akcí v každém případě?
    fn asks_itself(&self, action: &Action) -> bool {
        matches!(
            action,
            Action::CloseApp(_) | Action::CloseAnd { .. } | Action::Uninstall(_)
        ) || self.guess_rule(action) != Rule::Allow
    }

    /// Pravidla pro akci s odhadnutým jménem. Na dřívější souhlas se nedívá.
    pub fn guess_rule(&self, action: &Action) -> Rule {
        match self.rule(action, false) {
            Rule::Allow => action.guess_question().map_or(Rule::Allow, Rule::Ask),
            rule => rule,
        }
    }

    /// Doplní jména všech akcí jedné věty. `guesses` jsou ta, o kterých už je rozhodnuto.
    /// Chyba je první, na které se musí zeptat. Nic neprovede.
    #[allow(clippy::type_complexity)] // dvojice, které si volající hned rozebere
    pub fn settle(
        &self,
        mut actions: Vec<Action>,
        mut guesses: Vec<(usize, Guess)>,
    ) -> std::result::Result<(Vec<Action>, Vec<(usize, Guess)>), Box<Choice>> {
        for at in 0..actions.len() {
            let (before, action) = (&actions[..at], &actions[at]);
            // Vepředu je ještě okno, které táž věta teprve vymění.
            let moved = action.is_on_screen() && before.iter().any(changes_window);
            if moved {
                continue;
            }
            if let Some(chosen) = self.chosen(&actions[at], Now::local()) {
                // U jednoho úkolu nebo návyku se jméno teprve dohledá, ostatní je rozhodnuté.
                let named = matches!(
                    chosen,
                    Action::TaskDone(_) | Action::Habit(habits::Ask::Mark(_))
                );
                actions[at] = chosen;
                if !named {
                    continue;
                }
            }
            // Přetažení má jména dvě.
            loop {
                let decided = guesses.iter().filter(|(i, _)| *i == at);
                let decided: Vec<usize> = decided.map(|(_, guess)| guess.slot).collect();
                match self.resolve_rest(&actions[at], &decided) {
                    Resolved::Same | Resolved::Nothing => break,
                    Resolved::Guessed { action, guess } => {
                        actions[at] = action;
                        guesses.push((at, guess));
                    }
                    Resolved::Which {
                        slot,
                        kind,
                        heard,
                        names,
                    } => {
                        return Err(Box::new(Choice {
                            actions,
                            guesses,
                            at,
                            slot,
                            kind,
                            heard,
                            names,
                        }));
                    }
                }
            }
            if let Some(other) = self.elsewhere(&actions[at], Now::local()) {
                actions[at] = other;
            }
        }
        Ok((actions, guesses))
    }

    /// Zapamatuje si přeslech, který uživatel potvrdil.
    pub fn learn_name(&self, guess: &Guess) {
        let name = Candidate::new(&guess.name);
        if !self.db.store().get().uceni || !is_slip(guess.kind, &guess.heard, &name) {
            return;
        }
        let done = self.learned.heard_as(guess.kind, &guess.heard, &guess.name);
        if let Err(e) = done {
            crate::problem!("{e:#}");
        }
    }

    /// Najde aplikaci podle řečeného jména a vrátí plný název. Poznamená si, když ji našel jen
    /// zvuk nebo zkomolený zápis.
    pub fn app_said(&self, said: &str) -> Option<String> {
        let app = self.find_app(said).ok()?;
        let name = app.name.clone();
        let mut guesses = self.guesses.lock().unwrap();
        match self.is_sure(said, app) {
            true => guesses.remove(&name),
            false => guesses.insert(name.clone(), said.into()),
        };
        Some(name)
    }

    /// Ukazuje řečené jméno na aplikaci samo, bez odhadu podle zvuku?
    fn is_sure(&self, said: &str, app: &App) -> bool {
        self.learned.real_name(said).is_some()
            || apps::is_browser_word(said)
            || apps::find_sure(self.apps.get().map_or(&[], Vec::as_slice), said)
                .is_some_and(|sure| sure.name == app.name)
    }

    /// Aplikaci místo zkomoleného jména vybral místní model.
    pub fn note_guess(&self, heard: &str, name: &str) {
        let mut guesses = self.guesses.lock().unwrap();
        guesses.insert(name.into(), heard.into());
    }

    /// Jak zazněla aplikace, kterou Luna v poslední větě jen odhadla.
    pub fn heard_app(&self, name: &str) -> Option<String> {
        self.guesses.lock().unwrap().get(name).cloned()
    }

    /// S novou větou odhady z té minulé neplatí.
    pub fn forget_guesses(&self) {
        self.guesses.lock().unwrap().clear();
    }
}

/// Dostane se touhle akcí dopředu jiné okno?
fn changes_window(action: &Action) -> bool {
    matches!(
        action,
        Action::OpenApp(_)
            | Action::OpenUrl(_)
            | Action::Window { .. }
            | Action::CloseApp(_)
            | Action::CloseAnd { .. }
            | Action::Screen(Screen::Desktop)
    )
}

fn unique(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for name in names {
        if !name.is_empty() && !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        local::{self, Local},
        screen::Element,
        tools::tests::{Fake, fake_tools},
    };

    fn close(name: &str) -> Action {
        Action::CloseApp(name.into())
    }

    fn done(name: &str) -> Action {
        Action::TaskDone(name.into())
    }

    /// Co našla, bez zbytku: odhad jménem, výběr seznamem.
    fn found(tools: &Tools, action: &Action) -> Vec<String> {
        match tools.resolve(action) {
            Resolved::Same => vec!["=".into()],
            Resolved::Nothing => Vec::new(),
            Resolved::Guessed { action, guess } => {
                assert_eq!(action.names()[guess.slot].1, guess.name);
                vec![format!("odhad {}", guess.name)]
            }
            Resolved::Which { names, .. } => names.into_iter().map(|n| n.value).collect(),
        }
    }

    fn show(fake: &Fake, app: &str, elements: &[(Kind, &str)]) {
        let elements = elements.iter().map(|(kind, name)| Element {
            kind: *kind,
            name: (*name).into(),
            visible: true,
            enabled: true,
            ..Element::default()
        });
        *fake.1.lock().unwrap() = View {
            window: 1,
            app: app.into(),
            elements: elements.collect(),
            ..View::default()
        };
    }

    fn click(name: &str) -> Action {
        Action::Click(Target::Named(name.into()))
    }

    #[test]
    fn task_is_found_guessed_or_offered() {
        let (tools, _) = fake_tools("ktery-ukol");
        let add = |text: &str| tools.tasks.add(text).map(drop).unwrap();
        assert!(found(&tools, &done("účetní")).is_empty());
        add("Zavolat účetní");
        assert_eq!(found(&tools, &done("účetní")), ["="]);
        add("Napsat na Slack");
        assert_eq!(found(&tools, &done("slek")), ["odhad Napsat na Slack"]);
        assert!(found(&tools, &done("rakovina")).is_empty());

        add("Faktura leden");
        add("Faktura únor");
        let mut both = found(&tools, &done("fakturu"));
        both.sort();
        assert_eq!(both, ["Faktura leden", "Faktura únor"]);
        assert_eq!(found(&tools, &done("Faktura leden")), ["="]);

        // Naučené jméno platí, jen dokud v seznamu je.
        let learn = |name| tools.learned.heard_as(Sort::Task, "hučetní", name).unwrap();
        learn("Zavolat účetní");
        assert_eq!(found(&tools, &done("hučetní")), ["odhad Zavolat účetní"]);
        learn("Zaplatit daně");
        assert_ne!(found(&tools, &done("hučetní")), ["odhad Zaplatit daně"]);
    }

    /// Slabou, ale jedinou podobu stačí dát do otázky, kterou by akce položila stejně.
    #[test]
    fn weak_name_joins_the_question_of_the_action() {
        let (tools, fake) = fake_tools("slaba-podoba");
        tools.tasks.add("Zavolat Hrochovi").unwrap();
        let name = "Zavolat Hrochovi";
        let edit = |change: &str| Action::EditTask {
            task: "prochovi".into(),
            change: change.into(),
        };
        let guessed = format!("odhad {name}");
        assert_eq!(found(&tools, &done("prochovi")), [name]);
        assert_eq!(found(&tools, &edit("důležité")), [name]);
        assert_eq!(found(&tools, &edit("přejmenuj na x")), [name]);
        assert_eq!(found(&tools, &edit("smazat")), [guessed]);

        assert_eq!(found(&tools, &close("spokisaj")), ["odhad Spotify"]);
        let open = Action::OpenApp("spokisaj".into());
        assert_eq!(found(&tools, &open), ["Spotify"]);
        let hra = Action::Uninstall("stala hrad".into());
        assert_eq!(found(&tools, &hra), ["odhad Stará hra 2.1"]);

        let page = [
            (Kind::Button, "Vypnout"),
            (Kind::Link, "Novinky"),
            (Kind::Field, "Zpráva"),
        ];
        show(&fake, "editor", &page);
        assert_eq!(found(&tools, &click("fypnout")), ["odhad Vypnout"]);
        assert_eq!(found(&tools, &click("dofinky")), ["Novinky"]);
        assert_eq!(found(&tools, &click("novinky")), ["="]);
        let write = |submit| Action::Write {
            field: Some(Target::Named("správa".into())),
            text: "ahoj".into(),
            submit,
        };
        assert_eq!(found(&tools, &write(true)), ["odhad Zpráva"]);
        assert_eq!(found(&tools, &write(false)), ["Zpráva"]);

        // Které z několika stejných tlačítek to je, se jménem určit nedá.
        show(&fake, "editor", &[(Kind::Button, "Vypnout"); 2]);
        assert!(found(&tools, &click("fypnout")).is_empty());
        // Kam se dívat nesmí, tam nic nehledá a důvod řekne provedení.
        show(&fake, "keepass", &page);
        assert_eq!(found(&tools, &click("fypnout")), ["="]);
    }

    /// Peněženky se nenabízejí. Když nic jiného nesedí, důvod řekne provedení.
    #[test]
    fn choice_without_names_is_not_offered() {
        let (tools, fake) = fake_tools("vyber-beze-jmen");
        let wallets = [
            (Kind::Link, "Dámské peněženky"),
            (Kind::Link, "Pánské peněženky"),
        ];
        show(&fake, "chrome", &wallets);
        assert_eq!(found(&tools, &click("peněženky")), ["="]);
    }

    /// Stejná připomínka se nabídne jednou, stejně nazvané v jiný čas zvlášť.
    #[test]
    fn same_names_are_not_offered() {
        let (tools, _) = fake_tools("vyber-stejnych-jmen");
        remind(&tools, 1, 10, "zubař");
        remind(&tools, 1, 10, "zubař");
        let cancel = |text: &str| Action::CancelReminder(text.into());
        assert_eq!(found(&tools, &cancel("zubare")), ["="]);
        remind(&tools, 2, 9, "zubař");
        let ids: Vec<String> = tools.reminders.all().iter().map(|r| r.id()).collect();
        for query in ["zubare", ""] {
            let Resolved::Which { names, .. } = tools.resolve(&cancel(query)) else {
                panic!("{query}");
            };
            let values: Vec<_> = names.iter().map(|n| n.value.clone()).collect();
            assert_eq!(values, [ids[0].clone(), ids[2].clone()], "{query}");
            let labels: Vec<_> = names.iter().map(|n| n.label.as_str()).collect();
            assert_eq!(labels, ["zítra v 10:00 zubař", "pozítří v 9:00 zubař"]);
        }
        // Čas, na který nic není, zvuk nehledá.
        assert_eq!(found(&tools, &cancel("zitra v 11")), ["="]);
        assert_eq!(found(&tools, &cancel(&ids[2])), ["="]);
    }

    fn remind(tools: &Tools, days: i64, hour: i64, text: &str) {
        let now = Now::local();
        let at = (now.stamp().div_euclid(DAY) + days) * DAY + hour * 3600;
        let once = crate::when::Repeat::Jednou;
        tools.reminders.add(at, text, once, false, now).unwrap();
    }

    fn listed(tools: &Tools, actions: Vec<Action>) -> Box<Choice> {
        tools.settle(actions, Vec::new()).unwrap_err()
    }

    #[test]
    fn postponing_asks_which_one_to_postpone() {
        let (tools, _) = fake_tools("otazka-odlozeni");
        remind(&tools, 1, 10, "zubař");
        remind(&tools, 2, 9, "zubař");
        let postpone = vec![Action::MoveReminder {
            which: "zubař".into(),
            to: crate::reminders::Moved::By(3600),
        }];
        assert_eq!(
            listed(&tools, postpone).question(),
            "Je jich víc: zítra v 10:00 zubař; pozítří v 9:00 zubař. Kterou mám odložit?"
        );
    }

    #[test]
    fn listed_reminders_are_read_with_their_times() {
        let (tools, _) = fake_tools("otazka-pripominky");
        remind(&tools, 1, 10, "zubař");
        remind(&tools, 2, 9, "zubař.");
        let cancel = vec![Action::CancelReminder(String::new())];
        assert_eq!(
            listed(&tools, cancel.clone()).question(),
            "Je jich víc: zítra v 10:00 zubař; pozítří v 9:00 zubař. Kterou mám zrušit?"
        );
        for hour in 10..13 {
            remind(&tools, 2, hour, "zubař");
        }
        let choice = listed(&tools, cancel);
        assert_eq!(
            choice.question(),
            "Je jich víc, nejbližší jsou: zítra v 10:00 zubař; pozítří v 9:00 zubař; \
             pozítří v 10:00 zubař; pozítří v 11:00 zubař. Kterou mám zrušit?"
        );
        assert_eq!((choice.names.len(), choice.offered().len()), (5, 4));
        // Vybraná je jistá, žádný odhad z ní není.
        let (actions, guesses) = choice.pick(4);
        assert_eq!(actions.len(), 1);
        assert!(guesses.is_empty());
        assert_eq!(
            tools.settle(actions.clone(), guesses),
            Ok((actions, vec![]))
        );
    }

    #[test]
    fn all_listed_keep_the_other_guesses() {
        let (tools, _) = fake_tools("vsechny-pripominky");
        for hour in 9..12 {
            remind(&tools, 1, hour, "zubař");
        }
        let actions = vec![Action::CancelReminder("zubare".into()), close("Spotify")];
        let mut choice = listed(&tools, actions);
        let guess = Guess {
            slot: 0,
            kind: Sort::App,
            heard: "spatyfaj".into(),
            name: "Spotify".into(),
        };
        choice.guesses.push((1, guess.clone()));
        let (actions, guesses) = choice.pick_all();
        let ids = tools.reminders.all().into_iter();
        let mut wanted: Vec<_> = ids.map(|r| Action::CancelReminder(r.id())).collect();
        wanted.push(close("Spotify"));
        assert_eq!(actions, wanted);
        assert_eq!(guesses, [(3, guess)]);
    }

    #[test]
    fn app_guessed_by_sound_is_remembered() {
        let said = |text: &str| {
            let (tools, _) = fake_tools("odhad-aplikace");
            let Some(Local::Do(action)) = local::find(text, &tools) else {
                panic!("{text}");
            };
            assert_eq!(action.names()[0].1, "Spotify", "{text}");
            assert_eq!(tools.heard_app("Spotify").as_deref(), Some("spatyfaj"));
            let guess = Guess {
                slot: 0,
                kind: Sort::App,
                heard: "spatyfaj".into(),
                name: "Spotify".into(),
            };
            let wanted = Resolved::Guessed { action, guess };
            let Resolved::Guessed { action, .. } = &wanted else {
                unreachable!();
            };
            assert_eq!(tools.resolve(action), wanted, "{text}");
            tools
        };
        said("dej spatyfaj doleva");
        said("ztlum spatyfaj");
        let tools = said("Zavři, prosím, spatyfaj.");
        // Totéž jméno od místního modelu.
        tools.forget_guesses();
        assert_eq!(found(&tools, &close("spatyfaj")), ["odhad Spotify"]);

        let sure = |tools: &Tools, text: &str, name: &str| {
            let action = local::find(text, tools);
            assert_eq!(action, Some(Local::Do(close(name))), "{text}");
            assert_eq!(tools.heard_app(name), None, "{text}");
            assert_eq!(tools.resolve(&close(name)), Resolved::Same, "{text}");
        };
        let guess = || local::find("zavři spatyfaj", &tools);
        for text in ["zavři Spotify", "zavři ho", "zavři to"] {
            guess();
            tools.set_last_app("Spotify");
            sure(&tools, text, "Spotify");
        }
        sure(&tools, "zavři prohlížeč", "Google Chrome");
        tools.learned.nickname("spatyfaj", "Spotify").unwrap();
        sure(&tools, "zavři spatyfaj", "Spotify");
        // Jméno, které vybral model, je taky jen odhad.
        tools.note_guess("hudebník", "Spotify");
        assert_eq!(found(&tools, &close("Spotify")), ["odhad Spotify"]);
    }

    #[test]
    fn several_apps_with_the_said_word_are_offered() {
        let (tools, _) = fake_tools("vic-aplikaci");
        let app = |name: &str| App {
            name: name.into(),
            id: name.into(),
        };
        let names = ["Visual Studio Code", "Visual Studio 2022"];
        let tools = tools.with_apps(names.map(app).to_vec());
        let open = Action::OpenApp("visual studio".into());
        let mut offered = found(&tools, &open);
        offered.sort();
        assert_eq!(offered, ["Visual Studio 2022", "Visual Studio Code"]);
    }

    #[test]
    fn tab_is_guessed_only_in_the_window_in_front() {
        let (tools, fake) = fake_tools("ktera-zalozka");
        show(&fake, "chrome", &[(Kind::Tab, "Discord")]);
        fake.1.lock().unwrap().elements[0].part = screen::Part::Frame;
        let go = Action::Tab(Tabs::Go(Which::Named("dyskord".into())));
        assert_eq!(found(&tools, &go), ["odhad Discord"]);
        let tab = |text: &str| local::nearly(text, &tools);
        assert_eq!(tab("přepni na dyskord"), Some(go.clone()));
        // Po přepnutí okna ve stejné větě je vepředu ještě to staré.
        let switch = Action::Window {
            app: Some("Google Chrome".into()),
            place: Place::Front,
        };
        let both = vec![switch, go];
        assert_eq!(tools.settle(both.clone(), Vec::new()), Ok((both, vec![])));
    }

    #[test]
    fn unknown_name_keeps_the_command() {
        let (tools, _) = fake_tools("nezname-jmeno-povel");
        let app = || "spokisaj".to_string();
        let window = |place| Action::Window {
            app: Some(app()),
            place,
        };
        let close = Action::CloseAnd {
            app: app(),
            reply: Reply::Save,
        };
        let mute = Action::AppVolume {
            app: app(),
            change: Volume::Mute,
        };
        for (text, action) in [
            ("otevři spokisaj", Action::OpenApp(app())),
            ("Zavři spokisaj.", Action::CloseApp(app())),
            ("zavři spokisaj a ulož to", close),
            ("přepni na spokisaj", window(Place::Front)),
            ("dej spokisaj doleva", window(Place::Left)),
            ("ztlum spokisaj", mute),
        ] {
            assert_eq!(local::nearly(text, &tools), Some(action), "{text}");
        }
        for text in [
            "kdy otevřít spokisaj",
            "otevři spokisaj?",
            "neotvírej spokisaj",
            "otevři spokisaj a ztlum zvuk",
            "otevři mi prosím jednu moc hezkou starou hru",
            "otevři spokisaj za hodinu",
            // Otázka by čas zamlčela a „ano“ by zavřelo hned.
            "zavři Spotify v pět",
            "zavři Spotify v 18",
            "zavři Spotify at ten",
            "zavři Spotify tonight",
            "zavři spokisaj v osm a ulož to",
            "zapomeň spokisaj",
        ] {
            assert_eq!(local::nearly(text, &tools), None, "{text}");
        }
    }

    #[test]
    fn chosen_name_goes_to_every_action_of_the_sentence() {
        let (tools, _) = fake_tools("vybrane-jmeno");
        let app = |name: &str| Action::OpenApp(name.into());
        let left = |name: &str| Action::Window {
            app: Some(name.into()),
            place: Place::Left,
        };
        let actions = vec![app("spokisaj"), left("spokisaj")];
        let choice = tools.settle(actions, Vec::new()).unwrap_err();
        assert_eq!(choice.question(), "Myslel jste Spotify?");
        let (actions, guesses) = choice.pick(0);
        assert_eq!(actions, [app("Spotify"), left("Spotify")]);
        let at: Vec<usize> = guesses.iter().map(|(at, _)| *at).collect();
        assert_eq!(at, [0, 1]);
        // Co je vybrané, se znovu nehledá.
        let again = tools.settle(actions.clone(), guesses.clone());
        assert_eq!(again, Ok((actions, guesses)));
    }

    #[test]
    fn guess_that_cannot_be_undone_is_asked_about() {
        let write = |submit| Action::Write {
            field: Some(Target::Named("Zpráva".into())),
            text: "ahoj".into(),
            submit,
        };
        let tab = Tabs::Close(Some(Which::Named("Zprávy".into())));
        for (action, question) in [
            (
                write(true),
                Some("Mám do pole „Zpráva“ napsat: ahoj a odeslat?"),
            ),
            (write(false), None),
            (click("Vypnout"), Some("Mám kliknout na „Vypnout“?")),
            (click("Novinky"), None),
            (Action::Tab(tab), Some("Mám zavřít záložku Zprávy?")),
            (
                Action::CancelReminder("zubař".into()),
                Some("Mám zrušit připomínku zubař?"),
            ),
            (done("Koupit mléko"), None),
        ] {
            assert_eq!(action.guess_question().as_deref(), question, "{action:?}");
        }
    }
}
