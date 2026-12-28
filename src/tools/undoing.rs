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
                Ok(app) => fits(self.device.is_running(&app.name), "aplikace neběží"),
                Err(_) => Check::Unknown,
            },
            Action::CloseApp(name) => {
                let name = self.closable(name).unwrap_or_else(|| name.clone());
                fits(!self.device.is_running(&name), "aplikace pořád běží")
            }
            Action::File(FileAsk::Rename { .. } | FileAsk::Move { .. }) => {
                let moved = steps.iter().find_map(|s| match s {
                    Step::Moved(moved) => Some(moved),
                    _ => None,
                });
                let Some(files::Moved { from, to }) = moved else {
                    return fits(false, "soubor se nezměnil");
                };
                // Po změně jen velikosti písmen najde Windows soubor pod oběma názvy.
                let same =
                    from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
                match (to.exists(), same || !from.exists()) {
                    (false, _) => fits(false, "soubor na novém místě není"),
                    (true, gone) => fits(gone, "soubor je pořád i na starém místě"),
                }
            }
            Action::File(FileAsk::Recycle { .. }) => {
                let binned = steps.iter().find_map(|s| match s {
                    Step::Recycled(gone) => Some(gone),
                    _ => None,
                });
                let Some(files::Recycled { from, bin }) = binned else {
                    return fits(false, "soubor se nezměnil");
                };
                match (bin.exists(), !from.exists()) {
                    (false, _) => fits(false, "soubor v koši není"),
                    (true, gone) => fits(gone, "soubor je pořád na původním místě"),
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
                        "v úkolech se nic nezměnilo",
                    ),
                    Action::Remind { .. }
                    | Action::CancelReminder(_)
                    | Action::CancelReminders
                    | Action::MoveReminder { .. } => (
                        |s| matches!(s, Step::Reminders(_)),
                        "v připomínkách se nic nezměnilo",
                    ),
                    Action::Calendar(ask) if !matches!(ask, crate::agenda::Ask::Export) => (
                        |s| matches!(s, Step::Agenda(_)),
                        "v kalendáři se nic nezměnilo",
                    ),
                    Action::Habit(ask) if !matches!(ask, crate::habits::Ask::List) => (
                        |s| matches!(s, Step::Habits(_)),
                        "v návycích se nic nezměnilo",
                    ),
                    Action::CancelRoutines
                    | Action::ConvertRoutines
                    | Action::CancelRoutine(_)
                    | Action::MoveRoutine { .. } => (
                        |s| matches!(s, Step::Routines(_)),
                        "v rutinách se nic nezměnilo",
                    ),
                    Action::Time(crate::tracking::Ask::Start(_) | crate::tracking::Ask::Stop) => (
                        |s| matches!(s, Step::Time(_)),
                        "v měření času se nic nezměnilo",
                    ),
                    Action::Note(_) => (|s| matches!(s, Step::Note(_)), "poznámka nepřibyla"),
                    _ => return Check::Unknown,
                };
                fits(steps.iter().any(added), why)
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
                    Kind::Task => "v úkolech",
                    Kind::Habit => "v návycích",
                    Kind::Reminder => "v připomínkách",
                    Kind::Routine => "v rutinách",
                    Kind::Event => "v kalendáři",
                    Kind::Project => "v projektech",
                    Kind::Note => "v poznámkách",
                    Kind::Alarm | Kind::Timer | Kind::Watch => return Check::Unknown,
                };
                return Check::Differs(format!("{among} se nic nezměnilo"));
            }
        }
        match wanted.is_empty() {
            true => Check::Differs("nebylo co změnit".into()),
            false => Check::Fits,
        }
    }

    /// Vrátí poslední povel a řekne, co se stalo.
    pub(super) fn take_back(&self) -> Result<String> {
        let Some(steps) = self.undo.take() else {
            return Ok("Za poslední hodinu jsem nic nezměnila, není co vracet.".into());
        };
        // Vracení samo se nezapisuje, další „vrať to“ jde o krok dál do minulosti.
        let mut again = Vec::new();
        let result = self.undo.quietly(|| {
            let mut said: Vec<String> = Vec::new();
            let mut problems = Vec::new();
            let mut nevers: Vec<&str> = Vec::new();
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
                said.push(format!("Tohle vrátit nejde, {}.", nevers.join("; ")));
            }
            if problems.is_empty() {
                return Ok(said.join(" "));
            }
            if said.is_empty() {
                return Err(problems.remove(0));
            }
            let why: Vec<String> = problems.iter().map(|e| format!("{e:#}")).collect();
            bail!(Told(format!(
                "{} Všechno se ale vrátit nepovedlo: {}.",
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
        let late = |kept: bool, back: &str| {
            if kept {
                back.to_string()
            } else {
                "Vrátit už to nejde, čas mezitím uplynul.".into()
            }
        };
        Ok(match step {
            Step::Do(Action::Screen(what)) => {
                self.device.screen(what)?;
                "Okna jsou zpátky.".into()
            }
            Step::Do(Action::Media(key)) => {
                self.device.media(key)?;
                "Přehrávání jsem vrátila.".into()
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
                let whose = app.map_or("Hlasitost".into(), |a| format!("{a}: hlasitost"));
                let quiet = if muted { " a zvuk je vypnutý" } else { "" };
                format!("{whose} je zpátky na {percent} procentech{quiet}.")
            }
            Step::Output { id, name } => {
                self.device.set_output(&id)?;
                format!("Zvuk jde zpátky do {name}.")
            }
            Step::Brightness(levels) => {
                self.device.set_brightness(&levels)?;
                "Jas je zpátky, jak byl.".into()
            }
            Step::Window(spot) => {
                self.device.put_back(&spot)?;
                "Okno je zpátky, jak bylo.".into()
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
                "Úkoly jsou zpátky, jak byly.".into()
            }
            Step::Habits(change) => {
                self.habits.put_back(&change)?;
                "Návyky jsou zpátky, jak byly.".into()
            }
            Step::Agenda(change) => {
                self.agenda.put_back(&change)?;
                "Kalendář je zpátky, jak byl.".into()
            }
            Step::Projects(change) => {
                self.projects.put_back(&change)?;
                "Projekty jsou zpátky, jak byly.".into()
            }
            Step::Time(change) => {
                self.tracking.put_back(&change)?;
                "Měření času je zpátky, jak bylo.".into()
            }
            Step::Reminders(change) => {
                let kept = self.reminders.put_back(&change, Now::local())?;
                late(kept, "Připomínky jsou zpátky, jak byly.")
            }
            Step::Timers(change) => late(
                self.timers.put_back(&change),
                "Časovače jsou zpátky, jak byly.",
            ),
            Step::Stopwatch(change) => {
                self.stopwatch.put_back(&change)?;
                "Stopky jsou zpátky, jak byly.".into()
            }
            Step::Routines(change) => {
                let kept = self.routines.put_back(&change, Now::local())?;
                late(kept, "Rutiny jsou zpátky, jak byly.")
            }
            Step::Setting(change) => {
                self.db.store().change(|s| change(s))?;
                "Nastavení je zpátky.".into()
            }
            Step::Learned(fact) => {
                self.memory.forget(&fact)?;
                "Zase jsem to zapomněla.".into()
            }
            Step::Forgotten(fact) => {
                self.memory.remember(&fact, &[])?;
                "Už si to zase pamatuji.".into()
            }
            Step::ForgottenHeard(fact) => {
                self.memory.restore_from_talk(&fact)?;
                "Už si to zase pamatuji.".into()
            }
            Step::ForgottenWish(fact) => {
                self.memory.remember_wish(&fact)?;
                "Už si to zase pamatuji.".into()
            }
            Step::Note(text) => {
                if self.notes.drop_last(&text)? {
                    "Poznámka je smazaná.".into()
                } else {
                    "Poznámku už na konci souboru nevidím, nechávám ji být.".into()
                }
            }
            Step::Notes(change) => {
                self.notes.put_back(&change)?;
                "Poznámky jsou zpátky, jak byly.".into()
            }
            Step::Command(phrase) => {
                self.learned.forget(&phrase)?;
                format!("Povel „{phrase}“ je pryč.")
            }
            Step::Never(why) => format!("Tohle vrátit nejde, {why}."),
        })
    }
}
