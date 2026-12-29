//! Provedení akcí.

use super::{
    look::{PRIVATE, VAULT},
    *,
};
use crate::{
    db::Entry,
    habits,
    hands::Hands,
    local::Local,
    matcher::normalize,
    plan::Check,
    recollect,
    reminders::Reminder,
    routines::Routine,
    tasks::{Every, Filter, Hit, Unit},
    windows_settings::{self, Form, Level},
    wording::Kind,
};

/// Tmavší obrazovka by nešla přečíst.
const DARKEST: u8 = 10;
/// O kolik procent se jas změní na „zesvětli“ a „ztmav“.
const BRIGHTER: u8 = 10;
/// Kolik úkolů a projektů jejich výpis vyjmenuje.
const SPOKEN: usize = 6;

impl Tools {
    /// Co se hledaného týká podle smyslu. Bez modelu na hledání nic.
    fn meant(&self, of: recollect::Of, topic: &str, range: Option<(i64, i64)>) -> Vec<Entry> {
        const LONGEST: std::time::Duration = std::time::Duration::from_secs(15);
        let on = recollect::is_on(&self.db.store().get()) && !topic.trim().is_empty();
        let (Some(router), Ok(runtime)) = (
            self.meaning.get().filter(|_| on),
            tokio::runtime::Handle::try_current(),
        ) else {
            return Vec::new();
        };
        let search = async {
            let found = recollect::search(&self.db, router, of, topic, range);
            tokio::time::timeout(LONGEST, found).await
        };
        // Vlastní vlákno: na tomhle může běžet i jiná práce.
        // bez odpovědi: jen hledá, větu skládá volající
        let found = std::thread::scope(|s| s.spawn(|| runtime.block_on(search)).join());
        match found {
            Ok(Ok(Ok(found))) => found,
            Ok(Ok(Err(e))) => {
                crate::problem!("hledání podle významu: {e:#}"; "search by meaning: {e:#}");
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn run(&self, action: &Action) -> Result<String> {
        self.run_for("akce", action)
    }

    /// Krok v okně: `None`, když se prostě provedl, jinak věta pro uživatele.
    pub fn run_step(&self, action: &Action) -> Result<Option<String>> {
        let said = self.run(action)?;
        Ok((said != DONE.now() && said != WRITTEN.now()).then_some(said))
    }

    /// Provede akci a zapíše ji. `who` říká, kdo o ni požádal.
    pub fn run_for(&self, who: &str, action: &Action) -> Result<String> {
        if who != "akce" {
            self.undo.begin();
        }
        self.carry_out(who, action)
    }

    /// Krok úkolu `plan`: provede, zapíše do skupiny úkolu a rovnou ověří.
    pub fn run_in_plan(&self, plan: u64, action: &Action) -> Result<(String, Check)> {
        let from = self.undo.begin_plan(plan);
        let said = self
            .undo
            .in_plan(plan, || self.carry_out("akce úkolu", action))?; // jen česky: do záznamu
        self.await_app(action);
        let check = self
            .undo
            .look(plan, from, |steps| self.check(action, steps));
        Ok((said, check))
    }

    fn carry_out(&self, who: &str, action: &Action) -> Result<String> {
        // Dlouhý příkaz může doběhnout až po konci anonymního režimu.
        let anonymous = self.db.is_anonymous();
        let before = self.before(action);
        let tasks = self.tasks.count();
        let gone = (who == "akce")
            .then(|| self.about_to_remove(action, Now::local()))
            .flatten();
        let result = if action.takes_control() {
            self.touching(|| self.perform(action))
        } else {
            self.perform(action)
        };
        // Vrácení se nezapisuje, jinak by se dalším „vrať to“ jen provedlo znovu.
        // Po odmítnutí v anonymním režimu se nic nezměnilo.
        if result.as_ref().is_ok_and(|said| said != NOT_SAVED.now()) && *action != Action::Undo {
            self.noticed(before);
        }
        // Cizímu volajícímu by na otázku neměl kdo odpovědět.
        if let Action::AddTask(text) = action
            && who == "akce"
            && self.tasks.count() > tasks
        {
            self.offer_reminder(text, Now::local());
        }
        if let Some(item) = gone.filter(|_| result.is_ok()) {
            self.offer_same(&item, Now::local());
        }
        if anonymous {
            return result;
        }
        // Obsah obrazovky, schránky ani psaný text do záznamu nepatří, ani v popisu chyby.
        if self.is_private(action)
            || matches!(
                action,
                Action::ReadClipboard | Action::LookAtClipboard | Action::Copy(_)
            )
        {
            let failed = if result.is_err() {
                " Nepovedlo se." // jen česky: do záznamu
            } else {
                ""
            };
            self.db.record(who, &(self.screen_note(action) + failed));
            return result;
        }
        match (action, &result) {
            // Čtení nic nemění a záznam by opisoval sám sebe.
            (
                Action::SearchLog { .. }
                | Action::SearchMemory(_)
                | Action::ReadNotes
                | Action::SpeakNotes,
                Ok(_),
            ) => {}
            // Výstup může být dlouhý a soukromý, do záznamu stačí příkaz.
            (Action::Terminal { command, .. }, Ok(_)) => {
                self.db
                    .record(who, &format!("V terminálu {}", terminal::mask(command))); // jen česky: do záznamu
            }
            (Action::ReadTerminal, Ok(_)) => self.db.record(who, "Claude četl terminál."), // jen česky: do záznamu
            (Action::Command { command, .. }, Ok(output)) => {
                self.db.record(who, &format!("Příkaz {command}\n{output}")); // jen česky: do záznamu
            }
            (_, Ok(text)) => self.db.record(who, text),
            // Celá cesta do záznamu nepatří.
            (Action::File(ask), Err(e)) => {
                let note = reply::within(Lang::Cs, || ask.note());
                self.db.record(who, &format!("Nepovedlo se, {note}: {e:#}"));
            }
            (_, Err(e)) => self
                .db
                .record(who, &format!("Nepovedlo se {action:?}: {e:#}")),
        }
        result
    }

    /// K právě přidanému úkolu, u kterého zazněla hodina, nabídne připomínku.
    fn offer_reminder(&self, text: &str, now: Now) {
        let said = crate::tasks::read(text, now);
        let (Some((hour, minute)), Some(due), Some(task)) =
            (said.hour, said.due, self.tasks.all().pop())
        else {
            return;
        };
        let repeat = match said.every {
            None => Repeat::Jednou,
            Some(Every { po: 1, jednotka }) => match jednotka {
                Unit::Den => Repeat::Denne,
                Unit::Pracovni => Repeat::Pracovni,
                Unit::Tyden => Repeat::Tydne,
                Unit::Mesic | Unit::Rok => return,
            },
            Some(_) => return,
        };
        let mut at = due * DAY + i64::from(hour) * 3600 + i64::from(minute) * 60;
        while at <= now.stamp() {
            if repeat == Repeat::Jednou {
                return;
            }
            at = crate::when::next(at, repeat);
        }
        let remind = Action::Remind {
            at,
            text: task.title(),
            repeat,
            home: false,
        };
        let mut offer = self.offer.lock().unwrap();
        // Víc úkolů z jedné věty má jednu otázku.
        // Jiná nabídka se nepřibírá, na její akci by „ano“ padlo bez otázky.
        if let Some(offer) = offer.as_mut()
            && offer.yes.iter().all(|a| matches!(a, Action::Remind { .. }))
        {
            offer.yes.push(remind);
            offer.question = say!(
                "Mám vás na to i upozornit?",
                "Should I also remind you about it?"
            );
            return;
        }
        let v = match hour {
            2..=4 | 12..=14 | 20..=23 => "ve",
            _ => "v",
        };
        *offer = Some(Offer {
            // jiné údaje: česká předložka
            question: say!(
                "Mám vás na to {v} {hour}:{minute:02} i upozornit?",
                "Should I also remind you at {hour}:{minute:02}?"
            ),
            yes: vec![remind],
            unfinished: None,
        });
    }

    /// Rutiny, které jde převést, a to, co místo nich vznikne. Věta s dalším povelem
    /// zůstane rutinou, jinak by se ten povel ztratil.
    pub(crate) fn conversions(&self) -> Vec<(Routine, Vec<Action>)> {
        let all = self.routines.all();
        let creates =
            |a: &Action| matches!(a, Action::AddTask(_) | Action::Habit(habits::Ask::New(_)));
        self.routines
            .misplaced()
            .into_iter()
            .filter_map(|i| {
                let routine = all.get(i)?;
                let actions = match crate::local::find(&routine.veta, self)? {
                    Local::Do(action) => vec![action],
                    Local::All(actions) => actions,
                    _ => return None,
                };
                actions
                    .iter()
                    .all(creates)
                    .then(|| (routine.clone(), actions))
            })
            .collect()
    }

    fn convert_routines(&self, now: Now) -> Result<String> {
        let found = self.conversions();
        if found.is_empty() {
            return Ok(say!(
                "Žádnou rutinu, která by měla být úkolem nebo návykem, nemám.",
                "I have no routine that should be a task or a habit."
            ));
        }
        let (mut done, mut problems) = (Vec::new(), Vec::new());
        let (mut tasks, mut habits) = (false, false);
        for (routine, actions) in found {
            let is_habit = |a: &Action| matches!(a, Action::Habit(_));
            let converted = actions
                .iter()
                .map(|action| match action {
                    Action::AddTask(text) => self.repeating_task(text, &routine, now),
                    Action::Habit(habits::Ask::New(text)) => {
                        self.habit_instead(text, routine.opakovat, now)
                    }
                    _ => bail!(say!("tohle převést neumím", "I can't convert this")),
                })
                .collect::<Result<Vec<_>>>()
                // Rutina mizí, až když je místo ní všechno založené.
                .and_then(|said| self.routines.remove(&routine.id()).map(|()| said));
            match converted {
                Ok(said) => {
                    done.extend(said);
                    habits |= actions.iter().any(is_habit);
                    tasks |= !actions.iter().all(is_habit);
                }
                Err(e) => problems.push(say!("„{}“: {e:#}", "“{}”: {e:#}", routine.veta)),
            }
        }
        ensure!(!done.is_empty(), "{}", problems.join("; "));
        let without = match (tasks, habits) {
            (true, false) => say!("Hodinu úkol nemá.", "A task has no time of day."),
            (false, _) => say!("Hodinu návyk nemá.", "A habit has no time of day."),
            (true, true) => say!(
                "Hodinu úkol ani návyk nemá.",
                "Neither a task nor a habit has a time of day."
            ),
        };
        let done = done.join("; ");
        let mut said = say!(
            "Převedeno: {done}. {without}",
            "Converted: {done}. {without}"
        );
        if !problems.is_empty() {
            let problems = problems.join("; ");
            said += &say!(" Nepovedlo se {problems}.", " Failed: {problems}.");
        }
        Ok(said)
    }

    /// Úkol s opakováním rutiny. Stejný úkol, který rutina už přidala, se opakovat začne.
    fn repeating_task(&self, text: &str, routine: &Routine, now: Now) -> Result<String> {
        // „každé pondělí v 9:00“ bez hodiny
        let described = || crate::when::describe(routine.at(), routine.opakovat, now);
        let (when, shown) = (reply::within(Lang::Cs, described), described());
        let day_of = |said: &str| said.rsplitn(3, ' ').nth(2).map(str::to_string);
        let no_day = || say!("rutina nemá den", "the routine has no day");
        let every = &day_of(&when).with_context(no_day)?;
        let shown = day_of(&shown).with_context(no_day)?;
        // Opakování jako vlastní úsek, přilepené za větu by spolklo projekt i důležitost.
        let sentence = format!("{text}, {every}");
        // Rutina úkol přidala bez opakování, to své proměnné v názvu teprve doplní.
        let names = [text, &sentence].map(|s| normalize(&crate::tasks::read(s, now).text));
        let find = || {
            let all = self.tasks.all();
            all.into_iter()
                .find(|t| names.contains(&normalize(&t.text)))
        };
        let existing = find();
        // Úkol, který se opakuje jinak, rutinu nenahradí a ta proto zůstane.
        let said = crate::tasks::read(text, now);
        let want = crate::tasks::read(&format!("-, {every}"), now);
        let (repeats, day) = existing.as_ref().map_or((said.every, said.due), |t| {
            (t.opakovani, t.poprve.or(t.termin))
        });
        // Den v týdnu v opakování není, ten drží termín.
        let same = |r: crate::tasks::Every| {
            let weekday = || day.zip(want.due).is_some_and(|(a, b)| (a - b) % 7 == 0);
            Some(r) == want.every && (r.jednotka != crate::tasks::Unit::Tyden || weekday())
        };
        ensure!(
            repeats.is_none_or(same),
            "{}",
            say!(
                "úkol „{}“ se už opakuje jinak",
                "the task “{}” already repeats differently",
                existing
                    .as_ref()
                    .map_or(said.text, crate::tasks::Task::title)
            )
        );
        if existing.is_none() {
            self.tasks.add_at(&sentence, now)?;
            self.know_project(text)?;
        }
        let task = find().context(say!(
            "úkol se nepodařilo založit",
            "the task could not be created"
        ))?;
        // Den se nastaví i novému úkolu, věta s vlastním termínem by ho jinak posunula.
        if existing.is_none_or(|t| t.opakovani.is_none()) {
            self.tasks.edit_id(task.od, every, now)?;
        }
        Ok(format!("{}, {shown}", task.title()))
    }

    /// Návyk tak častý jako rutina, pokud to věta neřekla sama.
    fn habit_instead(&self, text: &str, repeat: Repeat, now: Now) -> Result<String> {
        let text = text.trim_end_matches(['.', '!']);
        let words = normalize(text);
        let said = words
            .last()
            .is_some_and(|w| ["tidne", "tiden", "denne", "den"].contains(&w.as_str()));
        let often = match repeat {
            Repeat::Tydne if !said => " jednou týdně", // jen česky: čte to návyk
            Repeat::Pracovni if !said => " pětkrát týdně", // jen česky: čte to návyk
            _ => "",
        };
        let wanted = format!("{text}{often}");
        let (name, times) = habits::often(&wanted);
        self.habits.ask(&habits::Ask::New(wanted), now)?;
        let name = normalize(&name);
        let all = self.habits.all();
        let habit = all.iter().find(|h| normalize(&h.nazev) == name);
        let habit = habit.context(say!(
            "návyk se nepodařilo založit",
            "the habit could not be created"
        ))?;
        // Návyk, který už tu byl jinak častý, rutinu nenahradí.
        ensure!(
            habit.tydne == times,
            "{}",
            say!(
                "návyk „{}“ už máte {}",
                "you already have the habit “{}” {}",
                habit.nazev,
                habit.how_often()
            )
        );
        Ok(say!("návyk {}", "habit {}", habit.nazev))
    }

    /// Zapamatuje si výpis, ze kterého zazní prvních `count` položek.
    fn note_first(&self, kind: Kind, count: usize) {
        let all = self.items(kind, Now::local());
        self.note_listed(kind, &all[..all.len().min(count)]);
    }

    pub(super) fn today(&self, now: Now) -> String {
        let hello = match now.hour {
            4..=9 => say!("Dobré ráno.", "Good morning."),
            18.. => say!("Dobrý večer.", "Good evening."),
            _ => say!("Dobrý den.", "Hello."),
        };
        let mut out = say!("{hello} Je {}", "{hello} It is {}", now.date());
        if let Some(name) = day::name_day(now) {
            out += &format!(", {name}");
        }
        if let Some(day) = day::holiday(now) {
            out += &say!(", a je {day}", ", and it is {day}");
        }
        out += ".";
        let city = self.db.store().get().mesto;
        // Bez internetu se přehled obejde bez počasí.
        if !city.trim().is_empty()
            && let Ok(weather) = self.device.weather(&city, false)
        {
            out += &format!(" {}", weather.spoken(false));
        }
        let day = now.stamp().div_euclid(DAY);
        if !self.agenda.on(day, day).is_empty() {
            let events = self.agenda.spoken(day, day, now);
            let today = Text("Dnes: ", "Today: ").now();
            out += &match events.strip_prefix(today) {
                Some(list) => say!(
                    " V kalendáři máte {list}",
                    " In your calendar you have {list}"
                ),
                None => say!(
                    " V kalendáři už dnes nic nemáte.",
                    " You have nothing left in the calendar today."
                ),
            };
        }
        let today = self.reminders.today(now);
        out += &match today.len() {
            0 => say!(
                " Dnes nemáte žádnou připomínku.",
                " You have no reminders today."
            ),
            _ => say!(" Dnes: {}.", " Today: {}.", today.join("; ")),
        };
        if self.tasks.count() > 0 {
            out += &format!(" {}", self.tasks.brief(now));
        }
        let habits = self.habits.waiting(now);
        if !habits.is_empty() {
            out += &say!(
                " Návyky na dnes: {}.",
                " Habits for today: {}.",
                habits.join(", ")
            );
        }
        out
    }

    /// Projekt, který uživatel u úkolu jmenoval, dostane i svůj přehled.
    pub fn know_project(&self, text: &str) -> Result<()> {
        let now = Now::local();
        match crate::tasks::read(&format!("-, {text}"), now).project {
            Some(name) => self.projects.ensure(&name, now),
            None => Ok(()),
        }
    }

    // jen česky: do záznamu
    pub(super) fn screen_note(&self, action: &Action) -> String {
        match action {
            Action::Click(Target::Named(name)) => format!("Kliknuto na „{name}“."),
            Action::Click(_) | Action::ClickAt { .. } => "Kliknuto na obrazovce.".into(),
            Action::Look => "Claude dostal snímek okna.".into(),
            Action::LookAtClipboard => "Claude dostal obrázek ze schránky.".into(),
            Action::Write { .. } | Action::WriteHere { .. } => "Napsán text do okna.".into(),
            Action::PressKey(key) | Action::KeyForClaude(key) => {
                format!("Klávesa v okně: {key:?}.")
            }
            Action::Shortcut(shortcut) => format!("Stisknuta zkratka {}.", shortcut.chord()),
            Action::Keys(chord) => format!("Stisknuta zkratka {chord}."),
            Action::RightClick(Some(Target::Named(name))) => {
                format!("Kliknuto pravým tlačítkem na „{name}“.")
            }
            Action::RightClick(_) => "Kliknuto pravým tlačítkem.".into(),
            Action::Drag { .. } => "Přetažení myší v okně.".into(),
            Action::ShowNumbers => "Ukázána čísla u prvků okna.".into(),
            Action::HideNumbers => "Čísla u prvků okna schována.".into(),
            Action::Tab(Tabs::List) => "Přečten seznam záložek.".into(),
            Action::Tab(_) | Action::TabForClaude(_) => "Přepnuta nebo změněna záložka.".into(),
            Action::ReadClipboard => "Claude dostal text ze schránky.".into(),
            Action::Copy(_) => "Text dán do schránky.".into(),
            Action::Today | Action::Morning => "Přečten přehled dne.".into(),
            _ => "Přečtena obrazovka.".into(),
        }
    }

    pub fn open_link(&self, link: &str) -> Result<()> {
        self.device.open_url(link)
    }

    pub fn open_claude_code(&self, folder: &std::path::Path, task: &str) -> Result<()> {
        self.device.claude_code(folder, task)
    }

    /// Příloha úkolu. Program se takhle spustit nedá.
    pub fn open_attachment(&self, path: &str) -> Result<()> {
        ensure!(
            std::path::Path::new(path).is_file(),
            "{}",
            say!("soubor už tam není", "the file is no longer there")
        );
        self.device.open_place(path)
    }

    /// Změna z okna. Jde vrátit jako povel, v anonymním režimu se neprovede.
    pub fn by_hand<R>(&self, work: impl FnOnce(&Self) -> Result<R>) -> Result<R> {
        ensure!(!self.db.is_anonymous(), "{}", NOT_SAVED.now());
        self.undo.begin();
        let before = self.before(&Action::SpeakTasks);
        let done = work(self)?;
        self.noticed(before);
        Ok(done)
    }

    fn switch_output(&self, said: &str) -> Result<String> {
        let outputs = self.device.outputs()?;
        let at = match windows_settings::pick(said, &outputs) {
            Hit::One(at) => at,
            // Stejně pojmenované se rozlišit nedají, na jiné se zeptala už [`Tools::resolve`].
            Hit::Many(all) => all[0],
            Hit::None => {
                let what = match windows_settings::form(said) {
                    Some(Form::Headphones) => say!("Sluchátka", "Headphones"),
                    Some(Form::Speakers) => say!("Reproduktory", "Speakers"),
                    _ => say!("Výstup {said}", "The output {said}"),
                };
                bail!(Told(say!(
                    "{what} mezi připojenými výstupy nevidím.",
                    "{what} is not among the connected outputs."
                )));
            }
        };
        if let Err(e) = self.device.set_output(&outputs[at].id) {
            crate::problem!("přepnutí zvuku: {e:#}"; "switching the sound: {e:#}");
            self.device.open_sound_settings()?;
            bail!(Told(say!(
                "Přepnout to nešlo, otevřela jsem nastavení zvuku.",
                "I couldn't switch it, I opened the sound settings."
            )));
        }
        Ok(say!(
            "Zvuk jde do {}.",
            "Sound goes to {}.",
            outputs[at].name
        ))
    }

    fn change_brightness(&self, change: Brightness) -> Result<String> {
        let before = self.device.brightness()?;
        if before.is_empty() {
            bail!(Told(say!(
                "Tenhle monitor jas po kabelu změnit nedovolí.",
                "This monitor does not allow changing its brightness over the cable."
            )));
        }
        let wanted = |now: u8| match change {
            Brightness::Set(percent) => percent,
            Brightness::Up => now.saturating_add(BRIGHTER),
            Brightness::Down => now.saturating_sub(BRIGHTER),
        };
        let after: Vec<Level> = before
            .iter()
            .map(|level| Level {
                percent: wanted(level.percent).clamp(DARKEST, 100),
                ..*level
            })
            .collect();
        if let Err(e) = self.device.set_brightness(&after) {
            // Některý z monitorů se změnit mohl a krok zpátky se po chybě nezapíše.
            let _ = self.device.set_brightness(&before);
            return Err(e);
        }
        let mut percents: Vec<String> = after.iter().map(|l| l.percent.to_string()).collect();
        percents.dedup();
        let too_dark = before.iter().any(|l| wanted(l.percent) < DARKEST);
        if too_dark && after.iter().all(|l| l.percent == DARKEST) {
            return Ok(say!(
                "Nastavila jsem {DARKEST} procent, tmavší obrazovka by nebyla vidět.",
                "I set {DARKEST} percent, a darker screen could not be seen."
            ));
        }
        let percents = percents.join(Text(" a ", " and ").now());
        Ok(say!(
            "Jas je {percents} procent.",
            "Brightness is {percents} percent."
        ))
    }

    pub(crate) fn perform(&self, action: &Action) -> Result<String> {
        Ok(match action {
            // Telefon zná jen rozhovor, ten je posílá sám.
            Action::SendScreens { .. } => bail!(SCREENS_FROM_PHONE.now()),
            Action::Remember(..)
            | Action::Note(_)
            | Action::Remind { .. }
            | Action::AddTask(_)
            | Action::EditTask { .. }
            | Action::TaskDone(_)
            | Action::Attach { .. }
            | Action::Habit(
                crate::habits::Ask::New(_)
                | crate::habits::Ask::Mark(_)
                | crate::habits::Ask::Remove(_),
            )
            | Action::Project(
                crate::projects::Ask::New(_)
                | crate::projects::Ask::Finish(_)
                | crate::projects::Ask::Remove(_),
            )
            | Action::Batch(_)
            | Action::Time(crate::tracking::Ask::Start(_) | crate::tracking::Ask::Stop)
            | Action::Calendar(
                crate::agenda::Ask::Add(_)
                | crate::agenda::Ask::Remove(..)
                | crate::agenda::Ask::Move(..)
                | crate::agenda::Ask::Shift(..),
            )
            | Action::MoveReminder { .. }
            | Action::MoveRoutine { .. }
            | Action::ConvertRoutines
            | Action::SetAddress(_)
            | Action::SetCity(_)
                if self.db.is_anonymous() =>
            {
                NOT_SAVED.now().into()
            }
            Action::OpenApp(name) => {
                let app = self.find_app(name)?;
                self.device.open_app(app)?;
                self.set_last_app(&app.name);
                say!("Otevírám {}.", "Opening {}.", app.name)
            }
            Action::CloseApp(name) => {
                let name = self.closable(name).unwrap_or_else(|| name.clone());
                self.set_last_app(&name);
                let closed = self.device.close_app(&name)?;
                self.closed(&name, closed)
            }
            Action::CloseAnd { app, reply } => {
                let name = self.closable(app).unwrap_or_else(|| app.clone());
                self.set_last_app(&name);
                let mut closed = match reply {
                    Reply::Force => self.device.kill_app(&name)?,
                    _ => self.device.close_app(&name)?,
                };
                // Každý dokument se ptá zvlášť.
                for _ in 0..MOST_DOCUMENTS {
                    match &closed {
                        Closed::Asking(d) if d.question == Question::Save => {
                            closed = self.device.answer_dialog(d, reply)?;
                        }
                        _ => break,
                    }
                }
                self.closed(&name, closed)
            }
            Action::AnswerDialog(reply) => {
                let Some((dialog, ..)) = self.dialog.lock().unwrap().take() else {
                    bail!(say!(
                        "na nic se teď neptám",
                        "I am not asking about anything right now"
                    ));
                };
                let closed = self.device.answer_dialog(&dialog, reply)?;
                self.closed(&dialog.app, closed)
            }
            Action::OpenUrl(url) => {
                self.device.open_url(url)?;
                say!("Stránka se otevírá.", "The page is opening.")
            }
            Action::Volume(change) => {
                let percent = self.device.volume(*change)?;
                match change {
                    Volume::Mute => say!("Zvuk je vypnutý.", "Sound is off."),
                    Volume::Unmute => say!(
                        "Zvuk je zapnutý, hlasitost {percent} procent.",
                        "Sound is on, volume {percent} percent."
                    ),
                    _ => say!("Hlasitost {percent} procent.", "Volume {percent} percent."),
                }
            }
            Action::AppVolume { app, change } => {
                let name = self.closable(app).unwrap_or_else(|| app.clone());
                match (self.device.app_volume(&name, *change)?, change) {
                    (None, _) => say!(
                        "{name} teď nic nehraje.",
                        "{name} is not playing anything now."
                    ),
                    (_, Volume::Mute) => say!("{name} je ztlumený.", "{name} is muted."),
                    (_, Volume::Unmute) => say!("{name} zase hraje.", "{name} is playing again."),
                    (Some(percent), _) => say!(
                        "{name} má hlasitost {percent} procent.",
                        "{name} is at {percent} percent volume."
                    ),
                }
            }
            Action::Output(said) => self.switch_output(said)?,
            Action::Brightness(change) => self.change_brightness(*change)?,
            Action::Bluetooth(on) => {
                let state = if *on {
                    Text("zapnutý", "on")
                } else {
                    Text("vypnutý", "off")
                };
                let state = state.now();
                match self.device.bluetooth()? {
                    None => bail!(Told(say!(
                        "Tenhle počítač Bluetooth nemá.",
                        "This computer has no Bluetooth."
                    ))),
                    Some(was) if was == *on => {
                        say!("Bluetooth už je {state}.", "Bluetooth is already {state}.")
                    }
                    Some(_) => {
                        self.device.set_bluetooth(*on)?;
                        say!("Bluetooth je {state}.", "Bluetooth is {state}.")
                    }
                }
            }
            Action::Window { app, place } => {
                let name = app
                    .as_ref()
                    .map(|a| self.closable(a).unwrap_or_else(|| a.clone()));
                if let Some(name) = &name {
                    self.set_last_app(name);
                }
                match (self.device.arrange(name.as_deref(), *place), name) {
                    (Ok(()), _) => DONE.now().into(),
                    // Přepnout na aplikaci, která neběží, znamená ji otevřít.
                    (Err(_), Some(name)) if *place == Place::Front && self.is_installed(&name) => {
                        return self.perform(&Action::OpenApp(name));
                    }
                    (Err(e), _) => return Err(e),
                }
            }
            Action::Screen(what) => {
                self.device.screen(*what)?;
                match what {
                    Screen::Desktop => Text("Hotovo.", "Done."),
                    Screen::Lock => Text("Zamykám.", "Locking."),
                    Screen::Screenshot => Text(
                        "Snímek je v obrázcích, ve složce snímků obrazovky.",
                        "The screenshot is in your pictures, in the screenshots folder.",
                    ),
                }
                .now()
                .into()
            }
            Action::ReadClipboard => {
                let text = self.device.copied(false)?;
                ensure!(
                    !text.trim().is_empty(),
                    "{}",
                    say!("ve schránce není text", "there is no text in the clipboard")
                );
                text.chars().take(CLIPBOARD_MAX).collect()
            }
            Action::Copy(text) => {
                self.device.copy(text)?;
                say!("Máte to ve schránce.", "It is in your clipboard.")
            }
            Action::ReadScreen => {
                self.check_window(&self.device.front_app()?, true)?;
                self.look_for_claude()?.listing()
            }
            Action::ReadAloud => match self.look()?.aloud() {
                text if text.is_empty() => say!(
                    "Žádný souvislý text tu nevidím.",
                    "I don't see any continuous text here."
                ),
                text => text,
            },
            Action::Click(target) => {
                let claude = matches!(target, Target::Number(_));
                let (view, index) = match self.element(target, false) {
                    Ok(found) => found,
                    Err(problem) => {
                        // Důvodem může být zakázané okno, to je potřeba říct.
                        screen::check_app(&self.device.front_app()?, claude)?;
                        return Ok(problem);
                    }
                };
                self.check_view(&view, claude)?;
                ensure!(
                    !screen::is_vault(&view.elements[index].name),
                    "{}",
                    VAULT.now()
                );
                self.device.click(&view, index)?;
                self.after_action(claude)?
            }
            Action::Write {
                field,
                text,
                submit,
            } => {
                let claude = matches!(field, Some(Target::Number(_)));
                let found = match field.as_ref().map(|t| self.element(t, true)).transpose() {
                    Ok(found) => found,
                    Err(problem) => {
                        screen::check_app(&self.device.front_app()?, claude)?;
                        return Ok(problem);
                    }
                };
                match &found {
                    Some((view, _)) => self.check_view(view, claude)?,
                    None => self.check_window(&self.device.front_app()?, claude)?,
                }
                let private = found
                    .as_ref()
                    .is_some_and(|(view, i)| screen::is_private_field(&view.elements[*i]));
                if private || screen::is_card_or_account(text) {
                    return Ok(PRIVATE.now().into());
                }
                check_typed(text)?;
                self.device
                    .write(found.as_ref().map(|(v, i)| (v, *i)), text)?;
                if *submit {
                    self.device.press_key(PageKey::Enter)?;
                }
                match field {
                    Some(_) => self.after_action(claude)?,
                    None => WRITTEN.now().into(),
                }
            }
            Action::Look => self.shoot_for_claude()?,
            Action::LookAtClipboard => {
                let picture = self.device.picture(None)?;
                *self.picture.lock().unwrap() = Some(picture);
                "Obrázek ze schránky.".into() // jen česky: pro Clauda
            }
            Action::ClickAt { x, y, double, .. } => {
                let shot = self.shot.lock().unwrap().take();
                let shot = shot.context("nejdřív si okno prohlédni přes look_at_screen")?; // jen česky: pro Clauda
                let at = shot.place(*x, *y)?;
                self.check_window(&shot.app, true)?;
                self.check_window(&self.device.front_app()?, true)?;
                if self.device.element_at(shot.window, at).is_none() {
                    // Sem se dostane jen kliknutí, které uživatel povolil.
                    *self.blind.lock().unwrap() = true;
                }
                self.device.click_at(shot.window, at, *double)?;
                self.after_look()
            }
            Action::WriteHere { text, submit } => {
                self.check_window(&self.device.front_app()?, true)?;
                if screen::is_card_or_account(text) {
                    return Ok(PRIVATE.now().into());
                }
                check_typed(text)?;
                self.device.write(None, text)?;
                if *submit {
                    self.device.press_key(PageKey::Enter)?;
                }
                self.after_look()
            }
            Action::PressKey(key) => {
                self.check_window(&self.device.front_app()?, false)?;
                self.device.press_key(*key)?;
                DONE.now().into()
            }
            Action::Shortcut(shortcut) => {
                self.check_hands()?;
                self.device.chord(&shortcut.chord())?;
                DONE.now().into()
            }
            Action::Keys(chord) => {
                self.check_hands()?;
                self.check_asked()?;
                self.device.chord(chord)?;
                DONE.now().into()
            }
            Action::RightClick(target) => {
                self.check_hands()?;
                let found = match target.as_ref().map(|t| self.element(t, false)).transpose() {
                    Ok(found) => found,
                    Err(problem) => return Ok(problem),
                };
                if let Some((view, index)) = &found {
                    self.check_view(view, false)?;
                    self.check_element(&view.elements[*index])?;
                }
                self.device
                    .right_click(found.as_ref().map(|(view, index)| (view, *index)))?;
                DONE.now().into()
            }
            Action::Drag { from, to } => {
                self.check_hands()?;
                let (view, from, to) = match self.ends(from, to) {
                    Ok(ends) => ends,
                    Err(problem) => return Ok(problem),
                };
                self.check_asked()?;
                self.check_view(&view, false)?;
                self.check_element(&view.elements[from])?;
                self.check_element(&view.elements[to])?;
                // Napůl přetažená věc by skončila jinde, ruka na myši proto platí vždycky.
                let hands = Hands::watch(true);
                hands.arm_after_leaving();
                hands.during(|| self.device.drag(&view, from, to))?;
                DONE.now().into()
            }
            Action::ShowNumbers => self.show_numbers()?,
            Action::HideNumbers => {
                self.hide_numbers();
                DONE.now().into()
            }
            Action::KeyForClaude(key) => {
                self.check_window(&self.device.front_app()?, true)?;
                self.device.press_key(*key)?;
                self.after_action(true)?
            }
            Action::Tab(step) => self.device.tab(step)?,
            Action::TabForClaude(step) => {
                self.check_window(&self.device.front_app()?, true)?;
                let step = match step {
                    Tabs::Close(which) => {
                        Tabs::Close(Some(Which::At(self.tab_order(which.as_ref())?.0)))
                    }
                    step => step.clone(),
                };
                self.device.tab(&step)?;
                self.after_action(true)?
            }
            Action::OpenFolder(name) => {
                let (title, target) = places::folder(name).with_context(|| {
                    say!("složku „{name}“ neznám", "I don't know the folder “{name}”")
                })?;
                self.device.open_place(target)?;
                let title = places::spoken_title(title);
                say!("Otevírám složku {title}.", "Opening the {title} folder.")
            }
            Action::OpenFile(name) => {
                let path = self.device.find_file(name)?;
                self.device.open_place(&path)?;
                let file = path.rsplit('\\').next().unwrap_or(&path);
                say!("Otevírám {file}.", "Opening {file}.")
            }
            Action::File(FileAsk::Open { file }) => self.open_found(file)?,
            Action::File(ask) => self.change_file(ask)?,
            Action::WebSearch(query) => {
                self.device.open_url(&places::search_url(query))?;
                let query = query.trim().trim_end_matches('.');
                say!("Hledám {query}.", "Searching for {query}.")
            }
            Action::Media(key) => {
                self.device.media(*key)?;
                DONE.now().into()
            }
            Action::SystemStatus => system_status()?,
            Action::Computer(Topic::Hardware) => pc::hardware()?,
            Action::Computer(Topic::Disks) => pc::disks_spoken(),
            Action::Computer(Topic::Windows) => pc::windows_spoken(),
            Action::Computer(Topic::Habits) => {
                let apps: Vec<_> = self
                    .db
                    .favourite_apps()?
                    .into_iter()
                    .map(|(name, n)| {
                        let times = reply::count(n as usize, "time", "times");
                        // jiné údaje: anglický tvar
                        say!("{name} {n}krát", "{name} {times}")
                    })
                    .collect();
                if apps.is_empty() {
                    say!(
                        "Zatím jste přese mě žádnou aplikaci neotevřel.",
                        "You haven't opened any app through me yet."
                    )
                } else {
                    say!(
                        "Nejčastěji otevírám {}.",
                        "I most often open {}.",
                        apps.join(", ")
                    )
                }
            }
            Action::ComputerInfo => format!(
                "{}\n{}\n{}\n{}",
                pc::hardware()?,
                system_status()?,
                pc::disks_spoken(),
                pc::windows_spoken()
            ),
            Action::Remember(fact, related) => {
                self.memory.remember(fact, related)?;
                say!(
                    "Zapamatováno: {}.",
                    "Remembered: {}.",
                    fact.trim_end_matches('.')
                )
            }
            Action::Forget(fact) => {
                self.memory.forget(fact)?;
                say!("Zapomenuto.", "Forgotten.")
            }
            Action::ForgetHeard => match self.memory.forget_last_from_talk()? {
                Some(fact) => say!(
                    "Zapomenuto: {}.",
                    "Forgotten: {}.",
                    fact.trim_end_matches('.')
                ),
                None => say!(
                    "Nic takového si nepamatuji.",
                    "I don't remember anything like that."
                ),
            },
            Action::ForgetCommand(phrase) => {
                if self.learned.forget(phrase)? {
                    say!(
                        "Povel „{phrase}“ je pryč.",
                        "The command “{phrase}” is gone."
                    )
                } else {
                    say!(
                        "Povel „{phrase}“ neznám.",
                        "I don't know the command “{phrase}”."
                    )
                }
            }
            Action::ForgetSlip(word) => {
                if self.learned.forget_slip(word)? {
                    say!(
                        "Přeslech „{word}“ je pryč.",
                        "The mishearing “{word}” is gone."
                    )
                } else {
                    say!(
                        "Přeslech „{word}“ v paměti nemám.",
                        "I don't have the mishearing “{word}” in memory."
                    )
                }
            }
            Action::Regret => {
                if self.learned.forget_last()? {
                    say!(
                        "Omlouvám se. Příště to tak dělat nebudu.",
                        "I am sorry. I won't do it that way next time."
                    )
                } else {
                    say!(
                        "Nevím, co z toho bych se měla odnaučit.",
                        "I don't know which of that I should unlearn."
                    )
                }
            }
            Action::Timer { seconds, label } => self.timers.set(*seconds, label)?,
            Action::CancelTimers => self.timers.cancel(),
            Action::CancelTimer(which) => self.cancel_timer(which, Now::local())?,
            Action::TimerStatus => {
                self.note_first(Kind::Timer, usize::MAX);
                self.timers.remaining()
            }
            Action::Stopwatch(ask) => self.stopwatch.ask(*ask, crate::clock::utc())?,
            Action::Note(text) => {
                self.notes.add(text)?;
                say!("Poznamenáno: {}.", "Noted: {}.", text.trim_end_matches('.'))
            }
            Action::SpeakNotes => {
                let all = self.items(Kind::Note, Now::local());
                self.note_listed(Kind::Note, &all[all.len().saturating_sub(3)..]);
                self.notes.spoken()?
            }
            Action::Remind {
                at,
                text,
                repeat,
                home,
            } => {
                let said = self
                    .reminders
                    .add(*at, text, *repeat, *home, Now::local())?;
                self.mention_new(Reminder::new(*at, text, *repeat, *home).id());
                said
            }
            Action::AddTask(text) => {
                let answer = self.tasks.add(text)?;
                self.know_project(text)?;
                answer
            }
            Action::TaskDone(text) => self.tasks.done(text)?,
            Action::SpeakTasks => {
                self.note_first(Kind::Task, SPOKEN);
                self.tasks.spoken()
            }
            Action::ListTasks(words) => {
                let filter = Filter::read(words).unwrap_or_else(|| Filter {
                    words: words.clone(),
                    ..Filter::default()
                });
                let all = self.tasks_only(&filter, Now::local());
                self.note_listed(Kind::Task, &all[..all.len().min(SPOKEN)]);
                self.tasks.spoken_only(&filter, Now::local())
            }
            Action::EditTask { task, change } => {
                let answer = self.tasks.edit(task, change)?;
                self.know_project(change)?;
                answer
            }
            Action::Attach { task, file } => {
                let path = self.device.find_file(file)?;
                self.tasks.attach(task, &path)?
            }
            Action::Habit(ask) => {
                if *ask == crate::habits::Ask::List {
                    self.note_first(Kind::Habit, usize::MAX);
                }
                self.habits.ask(ask, Now::local())?
            }
            Action::Calendar(crate::agenda::Ask::Export) => {
                let Some(file) = self.agenda.file(crate::clock::utc()) else {
                    return Ok(say!(
                        "Vlastní události v kalendáři žádné nemáte.",
                        "You have no events of your own in the calendar."
                    ));
                };
                let name = say!("Luna kalendář.ics", "Luna calendar.ics");
                self.device.save(&name, file.as_bytes())?;
                self.device.open_place("shell:Downloads")?;
                say!(
                    "Kalendář je ve stažených souborech. V Protonu ho nahrajete v nastavení, \
                     Import a export, Importovat z ICS.",
                    "The calendar is in your downloads. In Proton you upload it in Settings, \
                     Import and export, Import from ICS."
                )
            }
            Action::Calendar(ask) => self.agenda.ask(ask, Now::local())?,
            Action::Project(ask) => {
                if *ask == crate::projects::Ask::List {
                    self.note_first(Kind::Project, SPOKEN);
                }
                self.projects
                    .ask(ask, &self.tasks, &self.tracking, Now::local())?
            }
            Action::Time(ask) => self.tracking.ask(ask, Now::local())?,
            Action::Weather { city, tomorrow } => {
                let home = self.db.store().get().mesto;
                let city = city.clone().unwrap_or(home);
                if city.trim().is_empty() {
                    return Ok(NO_CITY.now().into());
                }
                self.device.weather(&city, *tomorrow)?.spoken(*tomorrow)
            }
            Action::SetCity(city) => {
                // Uloží se název, který služba opravdu zná.
                let found = self.device.weather(city, false)?;
                self.db
                    .store()
                    .change(|s| s.mesto.clone_from(&found.place))?;
                say!(
                    "Počasí budu hlásit pro {}. {}",
                    "I will report the weather for {}. {}",
                    found.place,
                    found.spoken(false)
                )
            }
            Action::SetStyle(style) => {
                self.db.store().change(|s| s.styl = *style)?;
                match style {
                    Style::Strucny => Text("Rozumím, stručně.", "Understood, briefly."),
                    Style::Majordom => Text(
                        "Jak si přejete. Decentně, jako vždy.",
                        "As you wish. Discreetly, as always.",
                    ),
                    Style::Kamarad => Text(
                        "Tak jo, škrobený límec letí do koše.",
                        "All right, the starched collar goes in the bin.",
                    ),
                }
                .now()
                .into()
            }
            Action::SetAddress(name) => {
                self.db.store().change(|s| s.osloveni.clone_from(name))?;
                match name.as_str() {
                    "" => say!(
                        "Dobře, oslovení vynechám.",
                        "All right, I will leave the form of address out."
                    ),
                    name => say!("Dobře, {name}.", "All right, {name}."),
                }
            }
            Action::SetAlerts(on) => {
                self.db.store().change(|s| s.upozorneni = *on)?;
                match on {
                    true => Text(
                        "Dobře, na důležité věci upozorním sama.",
                        "All right, I will point out important things myself.",
                    ),
                    false => Text(
                        "Dobře, sama od sebe se ozývat nebudu. Připomínky a časovače platí dál.",
                        "All right, I won't speak up on my own. Reminders and timers still apply.",
                    ),
                }
                .now()
                .into()
            }
            Action::Today => {
                let now = Now::local();
                self.morning.done(now);
                self.today(now)
            }
            Action::Morning => {
                let now = Now::local();
                self.morning.done(now);
                let mut said = self.today(now);
                let last_week = Some((now.stamp() - 7 * DAY, i64::MAX));
                if self.morning.is_new_week(now) && !self.db.search("", last_week, 1)?.is_empty() {
                    said += &say!(
                        " Mám i týdenní souhrn, stačí si o něj říct.",
                        " I also have a weekly summary, just ask for it."
                    );
                }
                said
            }
            Action::SetMorning(on) => {
                self.db.store().change(|s| s.ranni_prehled = *on)?;
                if *on {
                    say!(
                        "Dobře, ráno vám sama řeknu, co vás čeká.",
                        "All right, in the morning I will tell you what is ahead."
                    )
                } else {
                    say!(
                        "Dobře, ranní přehled řeknu, jen když si o něj řeknete.",
                        "All right, I will give the morning briefing only when you ask for it."
                    )
                }
            }
            Action::Watch(object) => {
                // Uživatel aplikaci neříká vždy přesně jménem z nabídky Start.
                let object = match object {
                    Object::Program(name) => {
                        Object::Program(self.closable(name).unwrap_or_else(|| name.clone()))
                    }
                    other => other.clone(),
                };
                let hidden = self.db.is_anonymous();
                self.watches.start(&object, self.device.as_ref(), hidden)?
            }
            Action::SpeakWatches => {
                self.note_first(Kind::Watch, usize::MAX);
                self.watches.spoken()
            }
            Action::CancelWatches => self.watches.cancel(),
            Action::CancelWatch(which) => self.cancel_watch(which)?,
            Action::SpeakReminders => self.read_reminders("", Now::local()),
            Action::ListReminders(words) => self.read_reminders(words, Now::local()),
            // „Je jich víc“ není porucha, uživatel to má slyšet.
            Action::CancelReminder(text) => self
                .reminders
                .cancel(text, Now::local())
                .unwrap_or_else(|e| e.to_string()),
            Action::CancelReminders => self.reminders.cancel_all()?,
            Action::CancelRoutines => self.routines.cancel_all()?,
            Action::ConvertRoutines => self.convert_routines(Now::local())?,
            Action::MoveReminder { which, to } => self
                .move_reminder(which, *to, Now::local())
                .unwrap_or_else(|e| e.to_string()),
            Action::MoveRoutine { which, to } => self
                .move_routine(which, *to, Now::local())
                .unwrap_or_else(|e| e.to_string()),
            // [`Tools::settle`] z toho dělá jinou akci.
            Action::RemoveItems { .. } => {
                say!("Nevím, co mám smazat.", "I don't know what to delete.")
            }
            Action::Batch(batch) => self.batch(batch, Now::local())?,
            Action::CancelRoutine(id) => {
                let routine = self.routines.all().into_iter().find(|r| r.id() == *id);
                let routine =
                    routine.context(say!("takovou rutinu nemám", "I don't have such a routine"))?;
                self.routines.remove(id)?;
                say!("Zrušeno: {}.", "Cancelled: {}.", routine.veta)
            }
            Action::Power(power) => {
                *self.power.lock().unwrap() = Some((Instant::now(), *power));
                let what = match power {
                    Power::Shutdown => Text("Vypínám", "Shutting down"),
                    Power::Restart => Text("Restartuji", "Restarting"),
                }
                .now();
                say!(
                    "{what} za 15 sekund. Zastavíte to slovy „zruš vypnutí“.",
                    "{what} in 15 seconds. To stop it, say “cancel the shutdown”."
                )
            }
            Action::Uninstall(name) => {
                let program = self.find_program(name)?;
                let (file, args) = shell::split(&program.id).context(say!(
                    "odinstalační příkaz nejde přečíst",
                    "the uninstall command cannot be read"
                ))?;
                self.device.launch(&file, &args)?;
                say!(
                    "Odinstalátor programu {} se otevírá.",
                    "The uninstaller of {} is opening.",
                    program.name
                )
            }
            Action::Command { command, .. } => terminal::mask(&self.device.shell(command)?),
            Action::Terminal { command, purpose } => {
                let place = self.asked_terminal()?;
                let done = self.device.run_in_terminal(place, command)?;
                match (purpose, done.finished) {
                    (None, true) => say!(
                        "Hotovo, výsledek je v terminálu.",
                        "Done, the result is in the terminal."
                    ),
                    (None, false) => say!(
                        "Příkaz v terminálu ještě běží.",
                        "The command is still running in the terminal."
                    ),
                    (Some(_), true) if done.output.is_empty() => {
                        say!("Hotovo, nic nevypsal.", "Done, it printed nothing.")
                    }
                    (Some(_), true) => {
                        say!("Hotovo. Výstup:\n{}", "Done. Output:\n{}", done.output)
                    }
                    (Some(_), false) => say!(
                        "Příkaz ještě běží. Zatím:\n{}",
                        "The command is still running. So far:\n{}",
                        done.output
                    ),
                }
            }
            Action::StopTerminal => {
                self.device.stop_terminal(self.asked_terminal()?)?;
                say!("Zastavila jsem to.", "I stopped it.")
            }
            Action::ReadTerminal => {
                self.allow_terminal()?;
                self.device.read_terminal(TERMINAL_FOR_CLAUDE)?
            }
            Action::SearchLog { query, range } => {
                let mut found = self.db.search(query, *range, 40)?;
                // Podle slov se našlo málo, podle smyslu toho může být víc.
                if found.len() < 5 {
                    for one in self.meant(recollect::Of::Talk, query, *range) {
                        if !found.contains(&one) {
                            found.push(one);
                        }
                    }
                }
                let lines: Vec<_> = found.iter().map(|e| e.line()).collect();
                if lines.is_empty() {
                    say!(
                        "V záznamu nic takového není.",
                        "There is nothing like that in the log."
                    )
                } else {
                    lines.join("\n").chars().take(6000).collect()
                }
            }
            Action::SearchMemory(query) => {
                let found = if query.trim().is_empty() {
                    self.memory.facts()?
                } else {
                    let mut found = self.memory.search(query)?;
                    for one in self.meant(recollect::Of::Fact, query, None) {
                        if !found.contains(&one.text) {
                            found.push(one.text);
                        }
                    }
                    found
                };
                if found.is_empty() {
                    say!(
                        "V paměti nic takového není.",
                        "There is nothing like that in memory."
                    )
                } else {
                    found.join("\n").chars().take(6000).collect()
                }
            }
            Action::Undo => self.take_back()?,
            Action::Focus(until) => {
                let device = self.device.as_ref();
                self.focus.start(*until, Now::local(), device)?
            }
            Action::EndFocus => match self.focus.end(self.device.as_ref()) {
                Some((said, _)) => said,
                None => say!(
                    "Soustředění teď zapnuté není.",
                    "Focus mode is not on right now."
                ),
            },
            Action::SpeakFocus => self.focus.spoken(Now::local()),
            Action::SpeakHandoffs => crate::handoffs::spoken(&self.db, Now::local())?,
            Action::ForgetLearned => {
                self.learned.clear()?;
                self.knowledge.clear()?;
                say!(
                    "Naučené povely a vědomosti jsou pryč. Fakta o vás v paměti zůstala.",
                    "Learned commands and knowledge are gone. Facts about you stayed in memory."
                )
            }
            Action::SpeakLearned => {
                let mut said = self.learned.overview();
                match self.knowledge.count()? {
                    0 => {}
                    n => said.push(say!(
                        "Ověřené odpovědi na otázky: {n}.",
                        "Verified answers to questions: {n}."
                    )),
                }
                match self.memory.from_talks()?.as_slice() {
                    [] => {}
                    [.., last] => said.push(say!(
                        "O vás z rozhovorů, naposledy: {}.",
                        "About you from our conversations, most recently: {}.",
                        last.trim_end_matches('.')
                    )),
                }
                if said.is_empty() {
                    say!(
                        "Zatím nic. Naučit mě můžete třeba větou „když řeknu pracovní režim, otevři Outlook“.",
                        "Nothing yet. You can teach me for example by saying “when I say work mode, open Outlook”."
                    )
                } else {
                    said.join(" ")
                }
            }
            Action::SpeakFacts => {
                let facts = self.memory.facts()?;
                let shown: Vec<_> = facts
                    .iter()
                    .rev()
                    .take(8)
                    .map(|f| f.trim_end_matches('.').to_string())
                    .collect();
                match facts.len().saturating_sub(shown.len()) {
                    _ if shown.is_empty() => say!(
                        "Zatím o vás nic uloženého nemám.",
                        "I have nothing saved about you yet."
                    ),
                    0 => format!("{}.", shown.join(". ")),
                    n => {
                        let more = reply::count(n, "more thing", "more things");
                        // jiné údaje: anglický tvar
                        say!(
                            "{}. A ještě {n} dalších věcí.",
                            "{}. And {more}.",
                            shown.join(". ")
                        )
                    }
                }
            }
            Action::ClearLog => {
                self.db.clear()?;
                self.pace.clear()?;
                match self.backup.start_over(Now::local()) {
                    Ok(()) => say!("Záznam je smazaný.", "The log is deleted."),
                    Err(_) => say!(
                        "Záznam je smazaný, ale ve starších zálohách zůstal. Nejdou teď \
                         přepsat, možná je odpojený disk.",
                        "The log is deleted, but it remains in older backups. They cannot be \
                         rewritten now, perhaps a drive is disconnected."
                    ),
                }
            }
            Action::BackUp => {
                self.backup.make(Now::local())?;
                say!("Paměť je zálohovaná.", "Memory is backed up.")
            }
            Action::ReadNotes => match self.notes.last(30)? {
                notes if notes.is_empty() => say!("Žádné poznámky.", "No notes."),
                notes => notes.join("\n"),
            },
        })
    }
}

fn system_status() -> Result<String> {
    use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
    let what = RefreshKind::nothing()
        .with_cpu(CpuRefreshKind::nothing().with_usage())
        .with_memory(MemoryRefreshKind::nothing().with_ram());
    let mut system = System::new_with_specifics(what)?;
    // Vytížení je rozdíl dvou měření.
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_specifics(what);
    let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
    let uptime = System::uptime()? / 60;
    Ok(say!(
        "Procesor {:.0} procent, paměť {:.0} z {:.0} gigabajtů, počítač běží {} hodin a {} minut.",
        "Processor {:.0} percent, memory {:.0} of {:.0} gigabytes, the computer has been running for {} hours and {} minutes.",
        system.global_cpu_usage(),
        gb(system.used_memory()),
        gb(system.total_memory()),
        uptime / 60,
        uptime % 60
    ))
}
