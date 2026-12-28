//! Zapisování změn a jejich vracení, viz [`crate::undo`].

use super::*;
use crate::{
    files,
    habits::Habit,
    plan::Check,
    projects::Project,
    reminders::Reminder,
    routines::Routine,
    stopwatch::Run,
    tasks::Task,
    timers::Timer,
    tracking::Span,
    undo::{self, Change, Step},
    wording::Kind,
};
use crate::{reply::Text, say};

/// Jak to vypadalo před akcí.
pub(super) struct Before {
    steps: Vec<Step>,
    tasks: Vec<Task>,
    habits: Vec<Habit>,
    agenda: Vec<crate::ics::Event>,
    projects: Vec<Project>,
    time: Vec<Span>,
    reminders: Vec<Reminder>,
    timers: Vec<Timer>,
    stopwatch: Vec<Run>,
    routines: Vec<Routine>,
    /// Soubor se čte jen u dávky, jiná akce poznámky nemaže.
    notes: Option<Vec<String>>,
}

const UNCHANGED: Text = Text("soubor se nezměnil", "the file has not changed");

impl Tools {
    pub(super) fn before(&self, action: &Action) -> Before {
        Before {
            steps: self.step_for(action).into_iter().collect(),
            tasks: self.tasks.all(),
            habits: self.habits.all(),
            agenda: self.agenda.all(),
            projects: self.projects.all(),
            time: self.tracking.all(),
            reminders: self.reminders.all(),
            timers: self.timers.all(),
            stopwatch: self.stopwatch.all(),
            routines: self.routines.all(),
            notes: matches!(action, Action::Batch(_))
                .then(|| self.notes.last(usize::MAX).ok())
                .flatten(),
        }
    }

    /// Akce se povedla, zapíše se, jak ji vrátit.
    pub(super) fn noticed(&self, before: Before) {
        for step in before.steps {
            self.undo.push(step);
        }
        let tasks = Change::between(&before.tasks, &self.tasks.all());
        let reminders = Change::between(&before.reminders, &self.reminders.all());
        let timers = Change::between(&before.timers, &self.timers.all());
        let stopwatch = Change::between(&before.stopwatch, &self.stopwatch.all());
        let habits = Change::between(&before.habits, &self.habits.all());
        let agenda = Change::between(&before.agenda, &self.agenda.all());
        let projects = Change::between(&before.projects, &self.projects.all());
        let time = Change::between(&before.time, &self.tracking.all());
        let routines = Change::between(&before.routines, &self.routines.all());
        let notes = before.notes.and_then(|was| {
            let now = self.notes.last(usize::MAX).ok()?;
            Change::between(&was, &now)
        });
        let steps = tasks
            .map(Step::Tasks)
            .into_iter()
            .chain(reminders.map(Step::Reminders))
            .chain(timers.map(Step::Timers))
            .chain(stopwatch.map(Step::Stopwatch))
            .chain(habits.map(Step::Habits))
            .chain(agenda.map(Step::Agenda))
            .chain(projects.map(Step::Projects))
            .chain(time.map(Step::Time))
            .chain(routines.map(Step::Routines))
            .chain(notes.map(Step::Notes));
        steps.for_each(|s| self.undo.push(s));
    }

    fn step_for(&self, action: &Action) -> Option<Step> {
        if let Some(why) = undo::never(action) {
            return Some(Step::Never(why));
        }
        let old = self.db.store().get();
        let sound = |app: Option<String>| {
            let (percent, muted) = self.device.sound(app.as_deref()).ok()??;
            Some(Step::Sound {
                app,
                percent,
                muted,
            })
        };
        match action {
            Action::Volume(_) => sound(None),
            Action::AppVolume { app, .. } => {
                sound(Some(self.closable(app).unwrap_or_else(|| app.clone())))
            }
            Action::Output(_) => {
                let id = self.device.output().ok()?;
                let mut outputs = self.device.outputs().ok()?.into_iter();
                let name = outputs.find(|o| o.id == id)?.name;
                Some(Step::Output { id, name })
            }
            Action::Brightness(_) => self.device.brightness().ok().map(Step::Brightness),
            Action::Bluetooth(on) => {
                let was = self.device.bluetooth().ok()??;
                (was != *on).then_some(Step::Do(Action::Bluetooth(was)))
            }
            Action::Window { app, .. } => {
                let name = app
                    .as_ref()
                    .map(|a| self.closable(a).unwrap_or_else(|| a.clone()));
                self.device.spot(name.as_deref()).map(Step::Window)
            }
            Action::OpenApp(name) => {
                let app = self.find_app(name).ok()?;
                if self.device.is_running(&app.name) {
                    // Okno se jen dá dopředu, zpátky půjde to, které tam bylo.
                    return self.device.spot(None).map(Step::Window);
                }
                Some(Step::Do(Action::CloseApp(app.name.clone())))
            }
            Action::Screen(Screen::Desktop) => Some(Step::Do(Action::Screen(Screen::Desktop))),
            Action::Focus(_) => Some(Step::Do(Action::EndFocus)),
            Action::Media(key) => Some(Step::Do(Action::Media(match key {
                MediaKey::PlayPause => MediaKey::PlayPause,
                MediaKey::Next => MediaKey::Previous,
                MediaKey::Previous => MediaKey::Next,
            }))),
            Action::Remember(fact, _) => {
                let fact = fact.split_whitespace().collect::<Vec<_>>().join(" ");
                let known = self.memory.facts().ok()?.contains(&fact);
                (!known).then_some(Step::Learned(fact))
            }
            Action::Forget(fact) => Some(Step::Forgotten(fact.trim().into())),
            Action::ForgetHeard => {
                let fact = self.memory.from_talks().ok()?.pop()?;
                Some(if self.memory.wishes().ok()?.contains(&fact) {
                    Step::ForgottenWish(fact)
                } else {
                    Step::ForgottenHeard(fact)
                })
            }
            Action::Note(text) => Some(Step::Note(text.clone())),
            Action::SetCity(_) => Some(Step::Setting(Box::new(|s| s.mesto = old.mesto))),
            Action::SetMorning(_) => Some(Step::Setting(Box::new(move |s| {
                s.ranni_prehled = old.ranni_prehled;
            }))),
            Action::SetStyle(_) => Some(Step::Setting(Box::new(move |s| s.styl = old.styl))),
            Action::SetAddress(_) => Some(Step::Setting(Box::new(|s| s.osloveni = old.osloveni))),
            Action::SetAlerts(_) => Some(Step::Setting(Box::new(move |s| {
                s.upozorneni = old.upozorneni;
            }))),
            _ => None,
        }
    }

    /// Čerstvě otevíraná aplikace nemusí mít proces hned.
    pub(super) fn await_app(&self, action: &Action) {
        let Action::OpenApp(name) = action else {
            return;
        };
        let Ok(app) = self.find_app(name) else {
            return;
        };
        // shortcut: nejvýš 3 s, pomaleji startující program vyjde jako neběžící.
        for _ in 0..30 {
            if self.device.is_running(&app.name) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// Stalo se to opravdu? `steps` jsou kroky, které po akci ve skupině přibyly.
    pub(super) fn check(&self, action: &Action, steps: &[Step]) -> Check {
        let fits = |fits: bool, why: &str| match fits {
            true => Check::Fits,
            false => Check::Differs(why.into()),
        };
        match action {
            Action::OpenApp(name) => match self.find_app(name) {
                Ok(app) => fits(
                    self.device.is_running(&app.name),
                    Text("aplikace neběží", "the application is not running").now(),
                ),
                Err(_) => Check::Unknown,
            },
            Action::CloseApp(name) => {
                let name = self.closable(name).unwrap_or_else(|| name.clone());
                let why = Text("aplikace pořád běží", "the application is still running").now();
                fits(!self.device.is_running(&name), why)
            }
            Action::File(FileAsk::Rename { .. } | FileAsk::Move { .. }) => {
                let moved = steps.iter().find_map(|s| match s {
                    Step::Moved(moved) => Some(moved),
                    _ => None,
                });
                let Some(files::Moved { from, to }) = moved else {
                    return fits(false, UNCHANGED.now());
                };
                // Po změně jen velikosti písmen najde Windows soubor pod oběma názvy.
                let same =
                    from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
                match (to.exists(), same || !from.exists()) {
                    (false, _) => fits(
                        false,
                        Text(
                            "soubor na novém místě není",
                            "the file is not at the new place",
                        )
                        .now(),
                    ),
                    (true, gone) => fits(
                        gone,
                        Text(
                            "soubor je pořád i na starém místě",
                            "the file is still at the old place too",
                        )
                        .now(),
                    ),
                }
            }
            Action::File(FileAsk::Recycle { .. }) => {
                let binned = steps.iter().find_map(|s| match s {
                    Step::Recycled(gone) => Some(gone),
                    _ => None,
                });
                let Some(files::Recycled { from, bin }) = binned else {
                    return fits(false, UNCHANGED.now());
                };
                match (bin.exists(), !from.exists()) {
                    (false, _) => fits(
                        false,
                        Text("soubor v koši není", "the file is not in the bin").now(),
                    ),
                    (true, gone) => fits(
                        gone,
                        Text(
                            "soubor je pořád na původním místě",
                            "the file is still at its original place",
                        )
                        .now(),
                    ),
                }
            }
            Action::Batch(batch) => self.check_batch(batch, steps),
            _ => {
                let (added, why): (fn(&Step) -> bool, _) = match action {
                    Action::AddTask(_)
                    | Action::TaskDone(_)
                    | Action::EditTask { .. }
                    | Action::Attach { .. } => (
                        |s| matches!(s, Step::Tasks(_)),
                        Text("v úkolech se nic nezměnilo", "nothing changed in the tasks"),
                    ),
                    Action::Remind { .. }
                    | Action::CancelReminder(_)
                    | Action::CancelReminders
                    | Action::MoveReminder { .. } => (
                        |s| matches!(s, Step::Reminders(_)),
                        Text(
                            "v připomínkách se nic nezměnilo",
                            "nothing changed in the reminders",
                        ),
                    ),
                    Action::Calendar(ask) if !matches!(ask, crate::agenda::Ask::Export) => (
                        |s| matches!(s, Step::Agenda(_)),
                        Text(
                            "v kalendáři se nic nezměnilo",
                            "nothing changed in the calendar",
                        ),
                    ),
                    Action::Habit(ask) if !matches!(ask, crate::habits::Ask::List) => (
                        |s| matches!(s, Step::Habits(_)),
                        Text(
                            "v návycích se nic nezměnilo",
                            "nothing changed in the habits",
                        ),
                    ),
                    Action::CancelRoutines
                    | Action::ConvertRoutines
                    | Action::CancelRoutine(_)
                    | Action::MoveRoutine { .. } => (
                        |s| matches!(s, Step::Routines(_)),
                        Text(
                            "v rutinách se nic nezměnilo",
                            "nothing changed in the routines",
                        ),
                    ),
                    Action::Time(crate::tracking::Ask::Start(_) | crate::tracking::Ask::Stop) => (
                        |s| matches!(s, Step::Time(_)),
                        Text(
                            "v měření času se nic nezměnilo",
                            "nothing changed in the time tracking",
                        ),
                    ),
                    Action::Note(_) => (
                        |s| matches!(s, Step::Note(_)),
                        Text("poznámka nepřibyla", "no note was added"),
                    ),
                    _ => return Check::Unknown,
                };
                fits(steps.iter().any(added), why.now())
            }
        }
    }

    /// Z každého seznamu ubylo aspoň tolik, kolik v něm mělo dávkou projít položek.
    fn check_batch(&self, batch: &Batch, steps: &[Step]) -> Check {
        fn gone<T: PartialEq + Clone>(change: &Change<T>) -> usize {
            change.removed().count()
        }
        if let Some(missing) = batch.missing.first() {
            return Check::Differs(missing.trim_end_matches('.').into());
        }
        let mut wanted: Vec<(Kind, &str)> = batch
            .items
            .iter()
            .map(|item| match item.kind {
                // Dva dny jedné řady mění jedinou událost.
                Kind::Event => (
                    item.kind,
                    item.id.rsplit_once(' ').map_or(&*item.id, |(uid, _)| uid),
                ),
                Kind::Alarm => (Kind::Reminder, &*item.id),
                kind => (kind, &*item.id),
            })
            .collect();
        wanted.sort_by(|a, b| a.1.cmp(b.1));
        wanted.dedup();
        for (kind, _) in &wanted {
            let count = wanted.iter().filter(|(k, _)| k == kind).count();
            let removed: usize = steps
                .iter()
                .map(|step| match (kind, step) {
                    (Kind::Task, Step::Tasks(c)) => gone(c),
                    (Kind::Habit, Step::Habits(c)) => gone(c),
                    (Kind::Reminder, Step::Reminders(c)) => gone(c),
                    (Kind::Routine, Step::Routines(c)) => gone(c),
                    (Kind::Event, Step::Agenda(c)) => gone(c),
                    (Kind::Project, Step::Projects(c)) => gone(c),
                    (Kind::Note, Step::Notes(c)) => gone(c),
                    _ => 0,
                })
                .sum();
            if removed < count {
                let among = match kind {
                    Kind::Task => Text("v úkolech", "in the tasks"),
                    Kind::Habit => Text("v návycích", "in the habits"),
                    Kind::Reminder => Text("v připomínkách", "in the reminders"),
                    Kind::Routine => Text("v rutinách", "in the routines"),
                    Kind::Event => Text("v kalendáři", "in the calendar"),
                    Kind::Project => Text("v projektech", "in the projects"),
                    Kind::Note => Text("v poznámkách", "in the notes"),
                    Kind::Alarm | Kind::Timer | Kind::Watch => return Check::Unknown,
                };
                let among = among.now();
                return Check::Differs(say!("{among} se nic nezměnilo", "nothing changed {among}"));
            }
        }
        match wanted.is_empty() {
            true => Check::Differs(
                Text("nebylo co změnit", "there was nothing to change")
                    .now()
                    .into(),
            ),
            false => Check::Fits,
        }
    }

    /// Vrátí poslední povel a řekne, co se stalo.
    pub(super) fn take_back(&self) -> Result<String> {
        let Some(steps) = self.undo.take() else {
            return Ok(say!(
                "Za poslední hodinu jsem nic nezměnila, není co vracet.",
                "I have not changed anything in the last hour, there is nothing to undo."
            ));
        };
        // Vracení samo se nezapisuje, další „vrať to“ jde o krok dál do minulosti.
        let mut again = Vec::new();
        let result = self.undo.quietly(|| {
            let mut said: Vec<String> = Vec::new();
            let mut problems = Vec::new();
            let mut nevers: Vec<Text> = Vec::new();
            for step in steps {
                // Důvody zazní nakonec jednou větou.
                if let Step::Never(why) = step {
                    if !nevers.contains(&why) {
                        nevers.push(why);
                    }
                    continue;
                }
                match self.back(step, &mut again) {
                    Ok(done) if said.contains(&done) => {}
                    Ok(done) => said.push(done),
                    // Ostatní kroky na něm nezávisí.
                    Err(e) => problems.push(e),
                }
            }
            if !nevers.is_empty() {
                let why: Vec<&str> = nevers.iter().map(Text::now).collect();
                let why = why.join("; ");
                said.push(say!(
                    "Tohle vrátit nejde, {why}.",
                    "This cannot be undone, {why}."
                ));
            }
            if problems.is_empty() {
                return Ok(said.join(" "));
            }
            if said.is_empty() {
                return Err(problems.remove(0));
            }
            let why: Vec<String> = problems.iter().map(|e| format!("{e:#}")).collect();
            bail!(Told(say!(
                "{} Všechno se ale vrátit nepovedlo: {}.",
                "{} But not everything could be undone: {}.",
                said.join(" "),
                why.join("; ")
            )))
        });
        // Jako samostatný povel, jinak by se vrátily i s tím, co bylo před ním.
        if !again.is_empty() {
            self.undo.begin();
            again.into_iter().rev().for_each(|s| self.undo.push(s));
        }
        result
    }

    /// Vrátí jeden krok. Do `again` dá ten, který příště vyjít může.
    fn back(&self, step: Step, again: &mut Vec<Step>) -> Result<String> {
        let late = |kept: bool, back: Text| {
            if kept {
                back
            } else {
                Text(
                    "Vrátit už to nejde, čas mezitím uplynul.",
                    "It cannot be undone any more, the time has already passed.",
                )
            }
            .now()
            .to_string()
        };
        let learned_again = || say!("Už si to zase pamatuji.", "I remember it again.");
        Ok(match step {
            Step::Do(Action::Screen(what)) => {
                self.device.screen(what)?;
                say!("Okna jsou zpátky.", "The windows are back.")
            }
            Step::Do(Action::Media(key)) => {
                self.device.media(key)?;
                say!("Přehrávání jsem vrátila.", "I restored the playback.")
            }
            Step::Do(action) => self.perform(&action)?,
            Step::Sound {
                app,
                percent,
                muted,
            } => {
                for action in undo::sound(app.as_deref(), percent, muted) {
                    self.perform(&action)?;
                }
                let whose = app.map_or_else(
                    || say!("Hlasitost", "Volume"),
                    |a| say!("{a}: hlasitost", "{a}: volume"),
                );
                let quiet = if muted {
                    Text(" a zvuk je vypnutý", " and the sound is muted").now()
                } else {
                    ""
                };
                say!(
                    "{whose} je zpátky na {percent} procentech{quiet}.",
                    "{whose} is back at {percent} percent{quiet}."
                )
            }
            Step::Output { id, name } => {
                self.device.set_output(&id)?;
                say!("Zvuk jde zpátky do {name}.", "Sound goes to {name} again.")
            }
            Step::Brightness(levels) => {
                self.device.set_brightness(&levels)?;
                say!(
                    "Jas je zpátky, jak byl.",
                    "The brightness is back as it was."
                )
            }
            Step::Window(spot) => {
                self.device.put_back(&spot)?;
                say!("Okno je zpátky, jak bylo.", "The window is back as it was.")
            }
            Step::Moved(moved) => {
                let done = files::back(&moved);
                self.file_back(done, Step::Moved(moved), again)?
            }
            Step::Recycled(gone) => {
                let done = self.device.restore(&gone);
                self.file_back(done, Step::Recycled(gone), again)?
            }
            Step::Tasks(change) => {
                self.tasks.put_back(&change)?;
                say!(
                    "Úkoly jsou zpátky, jak byly.",
                    "The tasks are back as they were."
                )
            }
            Step::Habits(change) => {
                self.habits.put_back(&change)?;
                say!(
                    "Návyky jsou zpátky, jak byly.",
                    "The habits are back as they were."
                )
            }
            Step::Agenda(change) => {
                self.agenda.put_back(&change)?;
                say!(
                    "Kalendář je zpátky, jak byl.",
                    "The calendar is back as it was."
                )
            }
            Step::Projects(change) => {
                self.projects.put_back(&change)?;
                say!(
                    "Projekty jsou zpátky, jak byly.",
                    "The projects are back as they were."
                )
            }
            Step::Time(change) => {
                self.tracking.put_back(&change)?;
                say!(
                    "Měření času je zpátky, jak bylo.",
                    "The time tracking is back as it was."
                )
            }
            Step::Reminders(change) => {
                let kept = self.reminders.put_back(&change, Now::local())?;
                late(
                    kept,
                    Text(
                        "Připomínky jsou zpátky, jak byly.",
                        "The reminders are back as they were.",
                    ),
                )
            }
            Step::Timers(change) => late(
                self.timers.put_back(&change),
                Text(
                    "Časovače jsou zpátky, jak byly.",
                    "The timers are back as they were.",
                ),
            ),
            Step::Stopwatch(change) => {
                self.stopwatch.put_back(&change)?;
                say!(
                    "Stopky jsou zpátky, jak byly.",
                    "The stopwatch is back as it was."
                )
            }
            Step::Routines(change) => {
                let kept = self.routines.put_back(&change, Now::local())?;
                late(
                    kept,
                    Text(
                        "Rutiny jsou zpátky, jak byly.",
                        "The routines are back as they were.",
                    ),
                )
            }
            Step::Setting(change) => {
                self.db.store().change(|s| change(s))?;
                say!("Nastavení je zpátky.", "The settings are back.")
            }
            Step::Learned(fact) => {
                self.memory.forget(&fact)?;
                say!("Zase jsem to zapomněla.", "I have forgotten it again.")
            }
            Step::Forgotten(fact) => {
                self.memory.remember(&fact, &[])?;
                learned_again()
            }
            Step::ForgottenHeard(fact) => {
                self.memory.restore_from_talk(&fact)?;
                learned_again()
            }
            Step::ForgottenWish(fact) => {
                self.memory.remember_wish(&fact)?;
                learned_again()
            }
            Step::Note(text) => {
                if self.notes.drop_last(&text)? {
                    say!("Poznámka je smazaná.", "The note is deleted.")
                } else {
                    say!(
                        "Poznámku už na konci souboru nevidím, nechávám ji být.",
                        "I no longer see the note at the end of the file, I am leaving it alone."
                    )
                }
            }
            Step::Notes(change) => {
                self.notes.put_back(&change)?;
                say!(
                    "Poznámky jsou zpátky, jak byly.",
                    "The notes are back as they were."
                )
            }
            Step::Command(phrase) => {
                self.learned.forget(&phrase)?;
                say!(
                    "Povel „{phrase}“ je pryč.",
                    "The command “{phrase}” is gone."
                )
            }
            Step::Never(why) => {
                let why = why.now();
                say!(
                    "Tohle vrátit nejde, {why}.",
                    "This cannot be undone, {why}."
                )
            }
        })
    }
}
