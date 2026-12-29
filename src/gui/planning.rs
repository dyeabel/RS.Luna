//! Záložka Plán: úkoly, návyky, dlouhodobé projekty a měření času.

use std::collections::HashMap;

use eframe::egui::{TextureHandle, TextureOptions, pos2};

use super::*;
use crate::{
    agenda::{Item, capital, day_words},
    clock::DAY,
    habits::{self, Habit},
    local::Local,
    places,
    projects::{self, Board},
    tasks::{self, Category, Due, Filter, Priority, Task, today},
    tools::Action,
    tracking::{self, Range, short_length, spoken_length},
};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum View {
    #[default]
    Tasks,
    Habits,
    Projects,
    Time,
    Agenda,
}

#[derive(Default)]
pub struct Plan {
    pub view: View,
    /// Rozepsaný text, každá část má svůj.
    text: [String; 5],
    filter: Filter,
    /// Rozbalený úkol a rozepsaná změna.
    pub open: Option<i64>,
    change: String,
    range: Option<Range>,
    /// Co se povedlo, nebo proč ne.
    told: Option<(String, bool)>,
    /// Mazání čeká na druhé kliknutí.
    sure: Option<i64>,
    /// Zmenšené přílohy. `None` = nejde ukázat.
    small: HashMap<String, Option<TextureHandle>>,
}

/// Odstíny jsou ověřené i pro barvoslepé na podkladu karty. Název stojí vždy vedle.
fn color_of(category: Category) -> Color32 {
    match category {
        Category::Prace => Color32::from_rgb(51, 140, 237),
        Category::Domacnost => Color32::from_rgb(231, 102, 36),
        Category::Zdravi => Color32::from_rgb(0, 168, 136),
        Category::Nakupy => Color32::from_rgb(210, 142, 5),
        Category::Osobni => Color32::from_rgb(226, 77, 139),
        Category::Finance => Color32::from_rgb(10, 172, 35),
    }
}

fn stripe_of(priority: Priority) -> Color32 {
    match priority {
        Priority::Vysoka => BAD,
        Priority::Bezna => ACCENT,
        Priority::Nizka => EDGE,
    }
}

fn dot(ui: &mut Ui, color: Color32) {
    let (area, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
    ui.painter().circle_filled(area.center(), 4.5, color);
}

fn small(ui: &mut Ui, text: impl Into<String>, color: Color32) {
    ui.label(RichText::new(text).size(12.5).color(color));
}

fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> bool {
    let image = icons::show(ui, icon, 15.0, DIM);
    let button = ui
        .add(Button::image(image).frame(false))
        .on_hover_text(name);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    button.clicked()
}

/// Pruh s podílem. Konec je zakulacený, začátek drží osu.
fn bar(ui: &mut Ui, width: f32, height: f32, part: f32, color: Color32) -> egui::Response {
    let (area, response) = ui.allocate_exact_size(vec2(width, height.max(18.0)), Sense::hover());
    let mut area = egui::Rect::from_center_size(area.center(), vec2(width, height));
    ui.painter().rect_filled(area, 3.0, FIELD);
    area.set_width((width * part.clamp(0.0, 1.0)).max(if part > 0.0 { 3.0 } else { 0.0 }));
    let round = CornerRadius {
        ne: 4,
        se: 4,
        nw: 0,
        sw: 0,
    };
    ui.painter().rect_filled(area, round, color);
    response
}

/// Úsek, který je celý časem, česky. `word`: smí to být i jedno slovo „daily“ a spol., na
/// začátku názvu je to spíš jméno: „daily standup“.
fn czech_time(words: &[&str], word: bool) -> Option<String> {
    let text = words.join(" ");
    let repeat = match text.trim_end_matches(['.', '!']).to_lowercase().as_str() {
        "daily" => Some("denně"),     // jen česky: čtou to úkoly
        "weekly" => Some("týdně"),    // jen česky: čtou to úkoly
        "monthly" => Some("měsíčně"), // jen česky: čtou to úkoly
        "yearly" => Some("ročně"),    // jen česky: čtou to úkoly
        _ => None,
    };
    match repeat {
        Some(czech) => word.then(|| czech.into()),
        None => crate::english::typed_phrase(&text),
    }
}

/// Anglický čas z konce názvu, a s `head` i z jeho začátku, česky, pokud ho `read` přečte.
/// Ostatní slova zůstanou, jak je uživatel napsal.
fn timed_ends(text: &str, head: bool, read: impl Fn(&str) -> bool) -> String {
    if reply::current() == Lang::Cs {
        return text.into();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let found = |part: &[&str], word| czech_time(part, word).filter(|czech| read(czech));
    let (mut from, mut to) = (0, words.len());
    let (mut before, mut after) = (Vec::new(), Vec::new());
    // Od nejdelšího úseku. Aspoň jedno slovo vždy zůstane názvu.
    while let Some((cut, czech)) =
        (from + 1..to).find_map(|cut| Some((cut, found(&words[cut..to], true)?)))
    {
        after.insert(0, czech);
        to = cut;
    }
    while head
        && let Some((cut, czech)) = (from + 1..to)
            .rev()
            .find_map(|cut| Some((cut, found(&words[from..cut], false)?)))
    {
        before.push(czech);
        from = cut;
    }
    if before.is_empty() && after.is_empty() {
        return text.into();
    }
    before.push(words[from..to].join(" "));
    before.extend(after);
    before.join(" ")
}

/// Název úkolu nebo projektu s termínem a opakováním.
fn title_in_czech(text: &str, now: Now) -> String {
    timed_ends(text, true, |czech| tasks::is_property(czech, now))
}

/// Návyk čte jen to, kolikrát se dělá, a to na konci.
fn habit_in_czech(text: &str) -> String {
    let read = |czech: &str| habits::often(&format!("x {czech}")).0 == "x";
    timed_ends(text, false, read)
}

fn english_time(text: &str) -> Option<String> {
    match reply::current() {
        Lang::Cs => None,
        Lang::En => crate::english::typed_time(text),
    }
}

/// Údaj o úkolu česky: „important“, „project Web“, „by Friday“, „rename to …“.
fn property(part: &str, now: Now) -> String {
    let part = part.trim();
    let names = |lang| {
        reply::within(lang, || {
            let priorities = Priority::ALL.iter().map(|p| p.name());
            let categories = Category::ALL.iter().map(|c| c.name());
            priorities.chain(categories).collect::<Vec<_>>()
        })
    };
    let mut named = names(Lang::En).into_iter().zip(names(Lang::Cs));
    if let Some((_, czech)) = named.find(|(name, _)| part.eq_ignore_ascii_case(name)) {
        return czech.into();
    }
    // jen česky: slova, která čtou úkoly
    const LEADS: [(&str, &str); 2] = [("project ", "projekt "), ("rename to ", "přejmenuj na ")];
    for (english, czech) in LEADS {
        if let Some((lead, name)) = part.split_at_checked(english.len())
            && lead.eq_ignore_ascii_case(english)
        {
            return format!("{czech}{name}");
        }
    }
    let words: Vec<&str> = part.split_whitespace().collect();
    (reply::current() == Lang::En)
        .then(|| czech_time(&words, true))
        .flatten()
        .filter(|czech| tasks::is_property(czech, now))
        .unwrap_or_else(|| part.into())
}

fn task_in_czech(text: &str, now: Now) -> String {
    let (what, rest) = text.split_once(", ").unwrap_or((text, ""));
    let mut parts = vec![title_in_czech(what, now)];
    parts.extend(
        rest.split(", ")
            .filter(|p| !p.is_empty())
            .map(|p| property(p, now)),
    );
    parts.join(", ")
}

/// Kolik úkolů je hotových, i z kolika.
fn tasks_done(done: usize, all: Option<usize>) -> String {
    let tasks = reply::count(all.unwrap_or(done), "task", "tasks");
    match all {
        // jiné údaje: anglický tvar
        Some(all) => say!("{done} z {all} úkolů", "{done} of {tasks}"),
        // jiné údaje: anglický tvar
        None => say!("{done} úkolů", "{tasks}"),
    }
}

impl App {
    /// Provede změnu z okna. Jde vrátit stejně jako povel, mluví jazykem aplikace.
    fn by_hand(&mut self, work: impl FnOnce(&Tools) -> anyhow::Result<String>) {
        let done = || match self.parts.tools.by_hand(work) {
            Ok(answer) => (answer, true),
            Err(e) => (format!("{e:#}"), false),
        };
        let told = reply::within(self.parts.store.get().jazyk, done);
        self.plan.told = Some(told);
    }

    fn act(&mut self, action: Action) {
        self.by_hand(|tools| tools.perform(&action));
    }

    pub fn planning(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (view, name) in [
                (View::Tasks, Text("Úkoly", "Tasks").now()),
                (View::Agenda, Text("Kalendář", "Calendar").now()),
                (View::Habits, Text("Návyky", "Habits").now()),
                (View::Projects, Text("Projekty", "Projects").now()),
                (View::Time, Text("Čas", "Time").now()),
            ] {
                let on = self.plan.view == view;
                let text = RichText::new(name)
                    .size(16.0)
                    .color(if on { TEXT } else { DIM });
                let button = Button::new(text)
                    .selected(on)
                    .fill(if on { FIELD } else { Color32::TRANSPARENT })
                    .min_size(vec2(0.0, 32.0));
                if ui.add(button).clicked() {
                    self.plan.view = view;
                    self.plan.told = None;
                }
            }
        });
        ui.add_space(6.0);
        let (hint, button) = match self.plan.view {
            View::Tasks => (
                Text(
                    "Nový úkol, třeba „poslat výkaz každý pátek, důležité, projekt Web“",
                    "e.g. “pay rent on Friday, important”",
                )
                .now(),
                Text("Přidat", "Add").now(),
            ),
            View::Habits => (
                Text(
                    "Nový návyk, třeba „běhat třikrát týdně“",
                    "e.g. “run three times a week”",
                )
                .now(),
                Text("Přidat", "Add").now(),
            ),
            View::Projects => (
                Text(
                    "Nový projekt, třeba „Web do konce března“",
                    "e.g. “Web by Friday”",
                )
                .now(),
                Text("Založit", "Create").now(),
            ),
            View::Time => (
                Text("Na čem budete pracovat?", "What will you work on?").now(),
                Text("Měřit čas", "Track time").now(),
            ),
            View::Agenda => (
                Text(
                    "Nová událost, třeba „schůzka s Petrem v úterý ve dvě“",
                    "e.g. “lunch with Petr on Tuesday at two”",
                )
                .now(),
                Text("Přidat", "Add").now(),
            ),
        };
        if let Some(text) = self.adding(ui, hint, button) {
            self.add(text);
        }
        if let Some((text, fine)) = &self.plan.told {
            small(ui, text, if *fine { DIM } else { BAD });
        }
        let now = Now::local();
        if self.plan.view == View::Tasks {
            self.filters(ui);
        }
        ScrollArea::vertical()
            .id_salt(("plan", self.plan.view as u8))
            .auto_shrink(false)
            .show(ui, |ui| match self.plan.view {
                View::Tasks => self.tasks(ui, now),
                View::Habits => self.habits(ui, now),
                View::Projects => self.projects(ui, now),
                View::Time => self.time(ui, now),
                View::Agenda => self.agenda(ui, now),
            });
    }

    /// Založí, co uživatel napsal do pole nahoře.
    fn add(&mut self, text: String) {
        let now = Now::local();
        // Bez opakování by se uložilo jen jednou.
        if self.plan.view != View::Time && crate::english::has_unread_repeat(&text) {
            let why = Text(
                "Tohle opakování neumím, jen každý den, týden, měsíc nebo rok.",
                "I cannot repeat it like that, only daily, weekly, monthly or yearly.",
            );
            return self.refuse(why.now(), &text);
        }
        self.act(match self.plan.view {
            View::Tasks => Action::AddTask(task_in_czech(&text, now)),
            View::Habits => Action::Habit(habits::Ask::New(habit_in_czech(&text))),
            View::Projects => Action::Project(projects::Ask::New(title_in_czech(&text, now))),
            View::Time => Action::Time(tracking::Ask::Start(text)),
            View::Agenda => return self.new_event(&text),
        });
    }

    /// Řekne, co chybí. Rozepsané nezmizí.
    fn refuse(&mut self, why: &str, text: &str) {
        self.plan.told = Some((why.into(), false));
        self.plan.text[self.plan.view as usize] = text.into();
    }

    fn adding(&mut self, ui: &mut Ui, hint: &str, name: &str) -> Option<String> {
        let text = &mut self.plan.text[self.plan.view as usize];
        let mut sent = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(text)
                    .hint_text(hint)
                    .margin(Margin::symmetric(12, 9))
                    .desired_width(ui.available_width() - 100.0),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let button = Button::new(RichText::new(name).color(BACK))
                .fill(ACCENT)
                .min_size(vec2(88.0, 36.0));
            sent = ui.add(button).clicked() || enter;
            if enter {
                field.request_focus();
            }
        });
        // Měřit jde i bez názvu.
        let ready = !text.trim().is_empty() || self.plan.view == View::Time;
        (sent && ready).then(|| std::mem::take(text))
    }

    fn filters(&mut self, ui: &mut Ui) {
        let projects = self.parts.tools.projects.all();
        let f = &mut self.plan.filter;
        ui.horizontal_wrapped(|ui| {
            choice(
                ui,
                "kategorie",
                Text("Všechny kategorie", "All categories").now(),
                &mut f.category,
                &Category::ALL,
                |c| c.name().into(),
            );
            choice(
                ui,
                "priorita",
                Text("Každá priorita", "Any priority").now(),
                &mut f.priority,
                &Priority::ALL,
                |p| p.name().into(),
            );
            let dues = [Due::Today, Due::Week, Due::Late, Due::Never];
            choice(
                ui,
                "termin",
                Text("Kdykoli", "Any time").now(),
                &mut f.due,
                &dues,
                |d| {
                    match d {
                        Due::Today => Text("Do dneška", "Due by today").now(),
                        Due::Week => Text("Do týdne", "Due within a week").now(),
                        Due::Late => Text("Po termínu", "Overdue").now(),
                        Due::Never => Text("Bez termínu", "No due date").now(),
                    }
                    .into()
                },
            );
            if !projects.is_empty() {
                let names: Vec<String> = projects.iter().map(|p| p.nazev.clone()).collect();
                choice(
                    ui,
                    "projekt",
                    Text("Všechny projekty", "All projects").now(),
                    &mut f.project,
                    &names,
                    |p| p.clone(),
                );
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut f.repeating, Text("Opakované", "Recurring").now());
            ui.checkbox(&mut f.files, Text("S přílohou", "With an attachment").now());
            ui.add(
                TextEdit::singleline(&mut f.words)
                    .hint_text(Text("Hledat v úkolech", "Search tasks").now())
                    .desired_width(180.0),
            );
            if !f.is_empty()
                && ui
                    .button(Text("Zrušit filtr", "Clear the filter").now())
                    .clicked()
            {
                *f = Filter::default();
            }
        });
        ui.add_space(4.0);
    }

    fn tasks(&mut self, ui: &mut Ui, now: Now) {
        let list = self.parts.tools.tasks.filtered(&self.plan.filter, now);
        let dropped: Vec<String> = ui.input(|i| {
            let files = i.raw.dropped_files.iter();
            files
                .map(|f| f.path().to_string_lossy().into_owned())
                .collect()
        });
        for path in dropped {
            match self.plan.open {
                Some(id) => self.by_hand(|t| t.tasks.attach_id(id, &path)),
                None => {
                    let hint = Text(
                        "Nejdřív klikněte na úkol, ke kterému soubor patří.",
                        "First click the task the file belongs to.",
                    )
                    .now();
                    self.plan.told = Some((hint.into(), false));
                }
            }
        }
        if list.is_empty() {
            let text = match self.plan.filter.is_empty() {
                true => Text(
                    "Žádné úkoly. Napište první nahoru, nebo řekněte „Luno, přidej úkol…“.",
                    "No tasks. Write the first one above, or say “Luno, add a task…”.",
                )
                .now(),
                false => Text(
                    "Filtru neodpovídá žádný úkol.",
                    "No task matches the filter.",
                )
                .now(),
            };
            ui.label(RichText::new(text).color(DIM));
        }
        for task in &list {
            self.task(ui, task, now);
        }
    }

    fn task(&mut self, ui: &mut Ui, task: &Task, now: Now) {
        let open = self.plan.open == Some(task.od);
        let day = today(now);
        let frame = Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, if open { ACCENT } else { EDGE }))
            .corner_radius(10)
            .inner_margin(Margin {
                left: 16,
                right: 12,
                top: 8,
                bottom: 8,
            });
        ui.add_space(4.0);
        let shown = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (area, tick) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                let edge = if tick.hovered() { ACCENT } else { DIM };
                ui.painter()
                    .circle_stroke(area.center(), 8.5, Stroke::new(1.6, edge));
                let title = task.title();
                tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, false, &title));
                if tick.on_hover_text(Text("Hotovo", "Done").now()).clicked() {
                    let id = task.od;
                    self.by_hand(|t| t.tasks.finish(id, now));
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let name = Label::new(RichText::new(title).size(15.0)).sense(Sense::click());
                    if ui
                        .add(name)
                        .on_hover_text(Text("Upravit", "Edit").now())
                        .clicked()
                    {
                        self.plan.open = (!open).then_some(task.od);
                        self.plan.change.clear();
                        self.plan.sure = None;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        dot(ui, color_of(task.kategorie));
                        small(ui, task.kategorie.name(), DIM);
                        if task.priorita != Priority::Bezna {
                            let color = match task.priorita {
                                Priority::Vysoka => BAD,
                                _ => DIM,
                            };
                            ui.add(icons::show(ui, icons::FLAG, 13.0, color));
                            small(ui, task.priorita.name(), color);
                        }
                        let due = task.due_words(day);
                        if !due.is_empty() {
                            let color = match task.is_late(day) {
                                true => BAD,
                                false if task.termin == Some(day) => WARN,
                                false => DIM,
                            };
                            ui.add(icons::show(ui, icons::WEEK, 13.0, color));
                            small(ui, due, color);
                        }
                        if let Some(every) = task.opakovani {
                            ui.add(icons::show(ui, icons::REPEAT, 13.0, DIM));
                            small(ui, every.name(), DIM);
                        }
                        if let Some(project) = &task.projekt {
                            ui.add(icons::show(ui, icons::FOLDER, 13.0, DIM));
                            small(ui, project, DIM);
                        }
                        if !task.prilohy.is_empty() {
                            ui.add(icons::show(ui, icons::CLIP, 13.0, DIM));
                            small(ui, task.prilohy.len().to_string(), DIM);
                        }
                    });
                });
            });
            if open {
                self.editing(ui, task, now);
            }
        });
        // Barevný proužek vlevo je priorita.
        let mut stripe = shown.response.rect;
        stripe.set_width(5.0);
        let round = CornerRadius {
            nw: 10,
            sw: 10,
            ne: 0,
            se: 0,
        };
        ui.painter()
            .rect_filled(stripe, round, stripe_of(task.priorita));
    }

    fn editing(&mut self, ui: &mut Ui, task: &Task, now: Now) {
        let id = task.od;
        ui.add_space(6.0);
        let mut change = None;
        ui.horizontal_wrapped(|ui| {
            let mut priority = Some(task.priorita);
            choice(
                ui,
                "uprava-priority",
                "",
                &mut priority,
                &Priority::ALL,
                |p| p.name().into(),
            );
            if let Some(p) = priority.filter(|p| *p != task.priorita) {
                change = Some(p.name().to_string());
            }
            let mut category = Some(task.kategorie);
            choice(
                ui,
                "uprava-kategorie",
                "",
                &mut category,
                &Category::ALL,
                |c| c.name().into(),
            );
            if let Some(c) = category.filter(|c| *c != task.kategorie) {
                change = Some(c.name().to_string());
            }
            let field = ui.add(
                TextEdit::singleline(&mut self.plan.change)
                    .hint_text(
                        Text(
                            "do pátku, projekt Web, přejmenuj na …",
                            "by Friday, project Web, rename to …",
                        )
                        .now(),
                    )
                    .desired_width(260.0),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (ui.button(Text("Změnit", "Change").now()).clicked() || enter)
                && !self.plan.change.trim().is_empty()
            {
                change = Some(std::mem::take(&mut self.plan.change));
            }
        });
        if let Some(change) = change {
            self.change(id, &change, now);
        }
        for path in &task.prilohy {
            self.attachment(ui, id, path);
        }
        ui.horizontal(|ui| {
            small(
                ui,
                Text(
                    "Soubor nebo obrázek připojíte přetažením do okna.",
                    "Drag a file or picture into the window to attach it.",
                )
                .now(),
                DIM,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.asked_twice(ui, id, Text("Smazat úkol", "Delete the task").now()) {
                    self.by_hand(|t| t.tasks.edit_id(id, "smazat", now));
                    self.plan.open = None;
                }
            });
        });
    }

    fn change(&mut self, id: i64, change: &str, now: Now) {
        let parts: Vec<String> = change.split(',').map(|p| property(p, now)).collect();
        let change = parts.join(", ");
        self.by_hand(|t| {
            let answer = t.tasks.edit_id(id, &change, now)?;
            t.know_project(&change)?;
            Ok(answer)
        });
    }

    fn attachment(&mut self, ui: &mut Ui, id: i64, path: &str) {
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        let picture = self.thumbnail(ui, path);
        ui.horizontal(|ui| {
            match picture {
                Some(picture) => {
                    let size = picture.resolution_vec2();
                    let size = size * (72.0 / size.max_elem()).min(1.0);
                    ui.add(egui::Image::new((picture.id(), size)).corner_radius(6));
                }
                None => {
                    ui.add(icons::show(ui, icons::CLIP, 15.0, DIM));
                }
            }
            ui.label(name).on_hover_text(path);
            if ui.button(Text("Otevřít", "Open").now()).clicked() {
                self.plan.told = Some(match self.parts.tools.open_attachment(path) {
                    Ok(()) => (say!("Otevírám {name}.", "Opening {name}."), true),
                    Err(e) => (format!("{e:#}"), false),
                });
            }
            if ui.button(Text("Odebrat", "Remove").now()).clicked() {
                self.by_hand(|t| {
                    t.tasks.detach(id, path)?;
                    Ok(say!(
                        "{name} už u úkolu není. Soubor zůstal na disku.",
                        "{name} is no longer attached. The file stayed on the disk."
                    ))
                });
            }
        });
    }

    /// Zmenšený obrázek. Načte se jednou, ostatní soubory ho nemají.
    fn thumbnail(&mut self, ui: &Ui, path: &str) -> Option<TextureHandle> {
        if let Some(ready) = self.plan.small.get(path) {
            return ready.clone();
        }
        let load = || -> Option<TextureHandle> {
            if !places::is_picture(path) || std::fs::metadata(path).ok()?.len() > 30 << 20 {
                return None;
            }
            let picture = crate::sight::decode(&std::fs::read(path).ok()?).ok()?;
            let map = tiny_skia::Pixmap::decode_png(&picture.png).ok()?;
            let size = [map.width() as usize, map.height() as usize];
            let image = egui::ColorImage::from_rgba_premultiplied(size, map.data());
            Some(ui.ctx().load_texture(path, image, TextureOptions::LINEAR))
        };
        let made = load();
        self.plan.small.insert(path.into(), made.clone());
        made
    }

    /// Mazání chce kliknout dvakrát.
    fn asked_twice(&mut self, ui: &mut Ui, id: i64, name: &str) -> bool {
        let sure = self.plan.sure == Some(id);
        let text = if sure {
            Text("Opravdu smazat?", "Really delete?").now()
        } else {
            name
        };
        if !ui.button(text).clicked() {
            return false;
        }
        self.plan.sure = (!sure).then_some(id);
        sure
    }

    fn new_event(&mut self, text: &str) {
        // Čas se překládá před českým začátkem, za ním by „at two“ už čas nebyl.
        let timed = english_time(text).unwrap_or_else(|| text.into());
        let said = format!("přidej do kalendáře {timed}"); // jen česky: povel
        match crate::local::agenda::new_event(&said, Now::local()) {
            Some(Local::Do(action)) => self.act(action),
            Some(Local::AskWhen { question, .. } | Local::Form { question, .. }) => {
                // Stačí doplnit den.
                self.refuse(question, text);
            }
            _ => {}
        }
    }

    fn agenda(&mut self, ui: &mut Ui, now: Now) {
        let day = today(now);
        let list = self.parts.tools.agenda.on(day, day + 60);
        if list.is_empty() {
            ui.label(
                RichText::new(
                    Text(
                        "V příštích dvou měsících v kalendáři nic není.",
                        "There is nothing in the calendar for the next two months.",
                    )
                    .now(),
                )
                .color(DIM),
            );
        }
        let mut days: Vec<(i64, Vec<&Item>)> = Vec::new();
        for item in &list {
            let at = item.day().max(day);
            match days.last_mut() {
                Some((d, items)) if *d == at => items.push(item),
                _ => days.push((at, vec![item])),
            }
        }
        for (at, items) in days {
            card(ui, icons::WEEK, &capital(&day_words(at, now)), |ui| {
                for item in items {
                    self.event(ui, item);
                }
            });
        }
        if self.parts.tools.agenda.all().is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .button(
                    Text(
                        "Uložit pro jiný kalendář (.ics)",
                        "Save for another calendar (.ics)",
                    )
                    .now(),
                )
                .clicked()
            {
                self.act(Action::Calendar(crate::agenda::Ask::Export));
            }
            small(
                ui,
                Text(
                    "Události z Protonu v souboru nejsou.",
                    "Proton events are not in the file.",
                )
                .now(),
                DIM,
            );
        });
    }

    fn event(&mut self, ui: &mut Ui, item: &Item) {
        ui.horizontal(|ui| {
            ui.add_sized(
                [112.0, 24.0],
                egui::Label::new(RichText::new(item.hours()).color(DIM)),
            );
            if item.place.is_empty() {
                ui.label(item.title());
            } else {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(item.title());
                    small(ui, item.place.replace('\n', ", "), DIM);
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if item.foreign {
                    small(ui, "Proton", DIM);
                    return;
                }
                let id = item.uid.split('@').next().and_then(|n| n.parse().ok());
                let name = if item.repeats {
                    Text("Smazat řadu", "Delete the series").now()
                } else {
                    Text("Smazat", "Delete").now()
                };
                if self.asked_twice(ui, id.unwrap_or(0), name) {
                    let uid = item.uid.clone();
                    self.by_hand(|t| {
                        t.agenda.remove_id(&uid)?;
                        Ok(say!(
                            "Událost je smazaná. Zpátky ji vrátí „vrať to“.",
                            "The event is deleted. “Undo that” brings it back."
                        ))
                    });
                }
            });
        });
    }

    fn habits(&mut self, ui: &mut Ui, now: Now) {
        let list = self.parts.tools.habits.all();
        if list.is_empty() {
            ui.label(
                RichText::new(
                    Text(
                        "Zatím žádný návyk nesledujete.",
                        "You are not tracking any habit yet.",
                    )
                    .now(),
                )
                .color(DIM),
            );
        }
        for habit in &list {
            self.habit(ui, habit, now);
        }
    }

    fn habit(&mut self, ui: &mut Ui, habit: &Habit, now: Now) {
        let day = today(now);
        let done = habit.is_done(day);
        let mut toggled = None;
        card(ui, icons::CHECK, &habit.nazev, |ui| {
            ui.horizontal(|ui| {
                let streak = habit.streak(day);
                let color = if streak > 0 { WARN } else { DIM };
                ui.add(icons::show(ui, icons::FLAME, 26.0, color));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(habit.streak_words(day)).size(17.0));
                    small(ui, habit.how_often(), DIM);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let id = habit.od;
                    if self.asked_twice(ui, id, Text("Smazat", "Delete").now()) {
                        self.by_hand(|t| {
                            t.habits.remove(id)?;
                            Ok(say!(
                                "Návyk je smazaný. Zpátky ho vrátí „vrať to“.",
                                "The habit is deleted. “Undo that” brings it back."
                            ))
                        });
                    }
                    let (text, fill) = match done {
                        true => (
                            RichText::new(Text("Dnes splněno", "Done today").now()).color(TEXT),
                            FIELD,
                        ),
                        false => (
                            RichText::new(Text("Splnit dnes", "Mark today").now()).color(BACK),
                            ACCENT,
                        ),
                    };
                    if ui.add(Button::new(text).fill(fill)).clicked() {
                        toggled = Some(day);
                    }
                });
            });
            ui.add_space(4.0);
            let days = |ui: &mut Ui| {
                if let Some(day) = calendar(ui, habit, day) {
                    toggled = Some(day);
                }
                ui.add_space(14.0);
                badges(ui, habit);
            };
            // V nejužším okně se odznaky vedle kalendáře nevejdou.
            match ui.available_width() < 500.0 {
                true => ui.vertical(days),
                false => ui.horizontal(days),
            };
        });
        if let Some(day) = toggled {
            let id = habit.od;
            let name = habit.nazev.clone();
            let today = today(now);
            self.by_hand(|t| {
                // Dnešek jde stejnou cestou jako povel, i s pochvalou za odznak.
                if day == today && !done {
                    return t.habits.ask(&habits::Ask::Mark(name), now);
                }
                t.habits.toggle(id, day)?;
                Ok(say!(
                    "Den {} je změněný.",
                    "{} is changed.",
                    Now::from_stamp(day * DAY).day_and_month()
                ))
            });
        }
    }

    fn projects(&mut self, ui: &mut Ui, now: Now) {
        let tools = Arc::clone(&self.parts.tools);
        let boards = tools.projects.boards(&tools.tasks, &tools.tracking, now);
        let (finished, open): (Vec<_>, Vec<_>) =
            boards.into_iter().partition(|b| b.project.hotovo.is_some());
        if open.is_empty() {
            ui.label(
                RichText::new(Text("Žádný rozdělaný projekt.", "No project in progress.").now())
                    .color(DIM),
            );
        }
        for board in &open {
            self.project(ui, board, now);
        }
        if !finished.is_empty() {
            card(
                ui,
                icons::CHECK,
                Text("Dokončené", "Finished").now(),
                |ui| {
                    for board in &finished {
                        ui.horizontal(|ui| {
                            ui.label(&board.project.nazev);
                            let mut note = tasks_done(board.done, None);
                            if board.total > 0 {
                                note += &format!(", {}", spoken_length(board.total));
                            }
                            small(ui, note, DIM);
                        });
                    }
                },
            );
        }
    }

    fn project(&mut self, ui: &mut Ui, board: &Board, now: Now) {
        card(ui, icons::FOLDER, &board.project.nazev, |ui| {
            let part = board.part();
            ui.horizontal(|ui| {
                let percent = part.map_or("–".into(), |p| format!("{} %", (p * 100.0).round()));
                ui.label(RichText::new(percent).size(24.0));
                let width = (ui.available_width() - 180.0).max(120.0);
                let all = board.done + board.open.len();
                bar(ui, width, 8.0, part.unwrap_or(0.0), ACCENT).on_hover_text(say!(
                    "Hotovo {} z {all} úkolů",
                    "{} of {all} tasks done",
                    board.done
                ));
                small(ui, tasks_done(board.done, Some(all)), DIM);
            });
            ui.horizontal(|ui| {
                figure(
                    ui,
                    Text("Tento týden", "This week").now(),
                    &short_length(board.week),
                );
                figure(
                    ui,
                    Text("Celkem", "Total").now(),
                    &short_length(board.total),
                );
                if let Some(deadline) = board.deadline(now) {
                    figure(ui, Text("Termín", "Deadline").now(), &deadline);
                }
                ui.vertical(|ui| {
                    small(
                        ui,
                        Text("Splněné úkoly po týdnech", "Tasks done by week").now(),
                        DIM,
                    );
                    columns(ui, &board.weeks);
                });
            });
            for task in board.open.iter().take(3) {
                ui.horizontal(|ui| {
                    dot(ui, stripe_of(task.priorita));
                    ui.label(task.title());
                    small(ui, task.due_words(today(now)), DIM);
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let name = board.project.nazev.clone();
                let measured = self.parts.tools.tracking.running();
                if measured.is_some_and(|s| s.co == name) {
                    if ui
                        .button(Text("Zastavit měření", "Stop tracking").now())
                        .clicked()
                    {
                        self.act(Action::Time(tracking::Ask::Stop));
                    }
                } else if ui.button(Text("Měřit čas", "Track time").now()).clicked() {
                    self.act(Action::Time(tracking::Ask::Start(name.clone())));
                }
                if ui
                    .button(Text("Ukázat úkoly", "Show tasks").now())
                    .clicked()
                {
                    self.plan.filter = Filter {
                        project: Some(name),
                        ..Filter::default()
                    };
                    self.plan.view = View::Tasks;
                }
                let id = board.project.od;
                if ui.button(Text("Dokončit", "Finish").now()).clicked() {
                    self.by_hand(|t| t.projects.finish(id, now));
                }
                if self.asked_twice(ui, id, Text("Smazat", "Delete").now()) {
                    self.by_hand(|t| {
                        t.projects.remove(id)?;
                        Ok(say!(
                            "Projekt je smazaný, jeho úkoly zůstaly.",
                            "The project is deleted, its tasks stayed."
                        ))
                    });
                }
            });
        });
    }

    fn time(&mut self, ui: &mut Ui, now: Now) {
        let tools = Arc::clone(&self.parts.tools);
        if let Some(running) = tools.tracking.running() {
            card(ui, icons::CLOCK, &running.co, |ui| {
                ui.horizontal(|ui| {
                    let seconds = (now.stamp() - running.od).max(0);
                    let clock = format!("{}:{:02}", short_length(seconds), seconds % 60);
                    ui.label(RichText::new(clock).size(28.0));
                    if ui.button(Text("Zastavit", "Stop").now()).clicked() {
                        self.act(Action::Time(tracking::Ask::Stop));
                    }
                });
            });
        }
        let range = self.plan.range.unwrap_or(Range::Tyden);
        card(
            ui,
            icons::OVERVIEW,
            Text("Na čem jste pracovali", "What you worked on").now(),
            |ui| {
                ui.horizontal(|ui| {
                    for r in [Range::Dnes, Range::Tyden, Range::Mesic] {
                        if ui.selectable_label(range == r, r.name()).clicked() {
                            self.plan.range = Some(r);
                        }
                    }
                });
                let totals = tools.tracking.totals(range.start(now), now);
                let sum: i64 = totals.iter().map(|(_, s)| s).sum();
                if sum == 0 {
                    ui.label(RichText::new(Text("Zatím nic.", "Nothing yet.").now()).color(DIM));
                    return;
                }
                ui.label(RichText::new(spoken_length(sum)).size(20.0));
                let most = totals[0].1 as f32;
                // Co se nevejde, je v posledním řádku dohromady.
                let mut lines: Vec<(String, i64)> = totals.iter().take(8).cloned().collect();
                let rest: i64 = totals.iter().skip(8).map(|(_, s)| s).sum();
                if rest > 0 {
                    lines.push((Text("ostatní", "other").now().into(), rest));
                }
                for (what, seconds) in lines {
                    ui.horizontal(|ui| {
                        let size = vec2(150.0, 18.0);
                        ui.allocate_ui_with_layout(
                            size,
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_width(size.x);
                                ui.add(Label::new(&what).truncate());
                            },
                        );
                        let width = (ui.available_width() - 70.0).max(80.0);
                        let share = (seconds * 100 + sum / 2) / sum;
                        bar(ui, width, 10.0, seconds as f32 / most, ACCENT).on_hover_text(format!(
                            "{what}: {}, {share} %",
                            spoken_length(seconds)
                        ));
                        small(ui, short_length(seconds), DIM);
                    });
                }
            },
        );
        let spans = tools.tracking.all();
        if spans.is_empty() {
            return;
        }
        card(
            ui,
            icons::WEEK,
            Text("Poslední záznamy", "Latest entries").now(),
            |ui| {
                for span in spans.iter().rev().take(12) {
                    ui.horizontal(|ui| {
                        let from = Now::from_stamp(span.od);
                        let to = span.konec.map(|k| Now::from_stamp(k).time());
                        let when = format!(
                            "{} {}–{}",
                            from.day_and_month(),
                            from.time(),
                            to.unwrap_or(Text("teď", "now").now().into())
                        );
                        small(ui, when, DIM);
                        ui.label(&span.co);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(
                                ui,
                                icons::TRASH,
                                Text("Smazat záznam", "Delete the entry").now(),
                            ) {
                                let id = span.od;
                                self.by_hand(|t| {
                                    t.tracking.remove(id)?;
                                    Ok(say!(
                                        "Záznam je smazaný. Zpátky ho vrátí „vrať to“.",
                                        "The entry is deleted. “Undo that” brings it back."
                                    ))
                                });
                            }
                            let length = span.konec.unwrap_or(now.stamp()) - span.od;
                            small(ui, short_length(length.max(0)), DIM);
                        });
                    });
                }
            },
        );
    }
}

/// Výběr jedné hodnoty. S názvem v `all` jde i nevybrat nic.
fn choice<T: Clone + PartialEq>(
    ui: &mut Ui,
    id: &str,
    all: &str,
    value: &mut Option<T>,
    options: &[T],
    name: impl Fn(&T) -> String,
) {
    ComboBox::from_id_salt(id)
        .width(148.0)
        .selected_text(value.as_ref().map_or(all.to_string(), &name))
        .show_ui(ui, |ui| {
            if !all.is_empty() {
                ui.selectable_value(value, None, all);
            }
            for option in options {
                ui.selectable_value(value, Some(option.clone()), name(option));
            }
        });
}

/// Číslo s popiskem.
fn figure(ui: &mut Ui, name: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        small(ui, name, DIM);
        ui.label(RichText::new(value).size(17.0));
    });
    ui.add_space(16.0);
}

/// Sloupečky po týdnech, poslední je tento.
fn columns(ui: &mut Ui, weeks: &[usize; 8]) {
    let most = weeks.iter().max().copied().unwrap_or(0).max(1) as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, count) in weeks.iter().enumerate() {
            let (area, response) = ui.allocate_exact_size(vec2(14.0, 26.0), Sense::hover());
            let height = (24.0 * *count as f32 / most).max(2.0);
            let column = egui::Rect::from_min_max(
                pos2(area.left(), area.bottom() - height),
                area.right_bottom(),
            );
            let round = CornerRadius {
                nw: 3,
                ne: 3,
                sw: 0,
                se: 0,
            };
            let color = if *count > 0 { ACCENT } else { EDGE };
            ui.painter().rect_filled(column, round, color);
            let ago = match 7 - i {
                0 => say!("posledních 7 dní", "last 7 days"),
                1 => say!("o týden dřív", "a week earlier"),
                n => say!("před {n} týdny", "{n} weeks ago"),
            };
            response.on_hover_text(format!("{ago}: {count}"));
        }
    });
}

/// Posledních patnáct týdnů po dnech. Kliknutím jde den doplnit.
fn calendar(ui: &mut Ui, habit: &Habit, today: i64) -> Option<i64> {
    const WEEKS: i64 = 15;
    const STEP: f32 = 15.0;
    let monday = today - (today + 3).rem_euclid(7);
    let first = monday - 7 * (WEEKS - 1);
    let size = vec2(WEEKS as f32 * STEP, 7.0 * STEP);
    let (area, response) = ui.allocate_exact_size(size, Sense::click());
    let cell = |day: i64| {
        let (week, line) = ((day - first) / 7, (day - first) % 7);
        let at = area.min + vec2(week as f32 * STEP, line as f32 * STEP);
        egui::Rect::from_min_size(at, vec2(STEP - 2.0, STEP - 2.0))
    };
    for day in first..=today {
        let color = if habit.is_done(day) { ACCENT } else { FIELD };
        ui.painter().rect_filled(cell(day), 3.0, color);
    }
    let edge = Stroke::new(1.2, TEXT);
    ui.painter()
        .rect_stroke(cell(today), 3.0, edge, egui::StrokeKind::Inside);
    let under = |p: egui::Pos2| (first..=today).find(|d| cell(*d).contains(p));
    let clicked = response
        .clicked()
        .then(|| response.interact_pointer_pos().and_then(under))
        .flatten();
    if let Some(day) = response.hover_pos().and_then(under) {
        let done = if habit.is_done(day) {
            Text("splněno", "done").now()
        } else {
            Text("nesplněno", "not done").now()
        };
        let date = Now::from_stamp(day * DAY).date();
        response.on_hover_text_at_pointer(format!("{date}: {done}"));
    }
    clicked
}

fn badges(ui: &mut Ui, habit: &Habit) {
    let all = habit.badges();
    let best = habit.best();
    let unit = match habit.is_daily() {
        true => Text("dní", "days"),
        false => Text("týdnů", "weeks"),
    }
    .now();
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            for badge in &all {
                ui.vertical(|ui| {
                    ui.set_width(62.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let color = if badge.earned { WARN } else { EDGE };
                    ui.add(icons::show(ui, icons::MEDAL, 34.0, color));
                    small(ui, badge.name, if badge.earned { TEXT } else { DIM });
                })
                .response
                .on_hover_text(say!(
                    "{} {unit} v řadě",
                    "{} {unit} in a row",
                    badge.needed
                ));
            }
        });
        if let Some(next) = all.iter().find(|b| !b.earned) {
            bar(ui, 240.0, 6.0, best as f32 / next.needed as f32, WARN);
            let text = say!(
                "Nejdelší řada {best}, další odznak při {}",
                "Longest streak {best}, next badge at {}",
                next.needed
            );
            small(ui, text, DIM);
        } else {
            small(
                ui,
                say!(
                    "Všechny odznaky. Nejdelší řada {best}.",
                    "All badges. Longest streak {best}."
                ),
                DIM,
            );
        }
    });
}

/// Ukázka pro obrázky okna. První úkol je rozbalený i s přílohou.
#[cfg(test)]
pub(super) fn sample(tools: &Tools) {
    let now = Now::local();
    let picture = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/ikona.png");
    for text in [
        "poslat klientovi nabídku do dneška, důležité, projekt Nový web",
        "zaplatit nájem každého prvního",
        "koupit mléko a chleba",
        "vybrat fotky na úvod za tři dny, projekt Nový web, kategorie práce",
        "objednat se k zubaři, nespěchá",
        "napsat texty, projekt Nový web, kategorie práce",
        "sehnat dárek, osobní",
    ] {
        tools.perform(&Action::AddTask(text.into())).unwrap();
    }
    tools.tasks.attach("nabídku", picture).unwrap();
    tools.tasks.done("dárek").unwrap();
    tools.tasks.done("texty").unwrap();
    for name in ["cvičit", "běhat třikrát týdně"] {
        let ask = habits::Ask::New(name.into());
        tools.habits.ask(&ask, now).unwrap();
    }
    for text in [
        "schůzka s Petrem zítra ve dvě",
        "porada každé pondělí od devíti do jedenácti",
        "dovolená od 28. do 30. prosince",
    ] {
        let (crate::agenda::Timing::At(when), rest) = crate::agenda::timing(text, now) else {
            panic!("{text}");
        };
        let ask = crate::agenda::Ask::Add(when.event(&rest.join(" ")));
        tools.agenda.ask(&ask, now).unwrap();
    }
    let ids: Vec<i64> = tools.habits.all().iter().map(|h| h.od).collect();
    for ago in (1..12).chain(16..40) {
        tools.habits.toggle(ids[0], today(now) - ago).unwrap();
    }
    for ago in [2, 4, 6, 9, 11, 13] {
        tools.habits.toggle(ids[1], today(now) - ago).unwrap();
    }
    let mut at = now.stamp() - 9 * 3600;
    for (what, minutes) in [
        ("Nový web", 185),
        ("faktury", 50),
        ("porady", 95),
        ("Nový web", 40),
    ] {
        let ask = tracking::Ask::Start(what.into());
        tools.tracking.ask(&ask, Now::from_stamp(at)).unwrap();
        at += minutes * 60;
        let end = Now::from_stamp(at);
        tools.tracking.ask(&tracking::Ask::Stop, end).unwrap();
    }
    let ask = tracking::Ask::Start("Nový web".into());
    tools.tracking.ask(&ask, Now::from_stamp(at)).unwrap();
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Seen, fake_parts, misfits, speak, texts_in};
    use super::*;
    use crate::{reply::tests::czech_left, when::Repeat};

    /// Co do okna vložila ukázka.
    const DATA: &[&str] = &[
        "poslat klientovi nabídku",
        "zaplatit nájem",
        "koupit mléko a chleba",
        "vybrat fotky na úvod",
        "objednat se k zubaři",
        "napsat texty",
        "Nový web",
        "cvičit",
        "běhat",
        "schůzka s Petrem",
        "porada",
        "dovolená",
        "faktury",
        "porady",
        "ikona.png",
        "Luno",
    ];
    const VIEWS: [View; 5] = [
        View::Tasks,
        View::Habits,
        View::Projects,
        View::Time,
        View::Agenda,
    ];

    fn window(name: &str, lang: Lang) -> (egui::Context, App) {
        let (parts, _) = fake_parts(name);
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut app = App::new(parts, Arc::default());
        speak(&app, lang);
        app.tab = Tab::Plan;
        (ctx, app)
    }

    /// Pole nahoře: opakování v angličtině se přečte, nebo se založení odmítne.
    #[test]
    fn english_repeats_in_the_window_fields() {
        let now = Now::local();
        reply::within(Lang::En, || {
            for (typed, czech) in [
                ("call Petr weekly", "call Petr týdně"),
                ("call Petr daily", "call Petr denně"),
                ("call Petr each Monday", "call Petr každé pondělí"),
                ("call Petr on Mondays", "call Petr každé pondělí"),
                ("daily standup", "daily standup"),
                ("send the weekly report", "send the weekly report"),
            ] {
                assert_eq!(title_in_czech(typed, now), czech, "{typed}");
                assert!(!crate::english::has_unread_repeat(typed), "{typed}");
            }
            assert_eq!(
                english_time("meeting with Petr daily at nine").as_deref(),
                Some("meeting with Petr každý den v 9:00")
            );
            for typed in [
                "clean every weekend",
                "clean on weekends",
                "drink twice daily",
            ] {
                assert!(crate::english::has_unread_repeat(typed), "{typed}");
            }
        });
    }

    #[test]
    fn plan_tab_speaks_english() {
        let (ctx, mut app) = window("okno-plan-anglicky", Lang::En);
        let mut wrong = std::collections::BTreeSet::new();
        for full in [false, true] {
            if full {
                sample(&app.parts.tools);
                app.plan.open = Some(app.parts.tools.tasks.all()[0].od);
            }
            for view in VIEWS {
                app.plan.view = view;
                speak(&app, Lang::Cs);
                let czech = texts_in(&mut app, &ctx, vec2(1120.0, 9000.0));
                speak(&app, Lang::En);
                let english = texts_in(&mut app, &ctx, vec2(1120.0, 9000.0));
                // Co je vidět v širokém okně, nesmí v nejužším zmizet za okrajem.
                let narrow = texts_in(&mut app, &ctx, vec2(720.0, 9000.0));
                for seen in &english {
                    let is_there = |n: &&Seen| n.text == seen.text && n.clip.intersects(n.rect);
                    if !narrow.iter().any(|n| is_there(&n)) {
                        wrong.insert(format!("{view:?} chybí: {}", seen.text));
                    }
                }
                for seen in &english {
                    let said = DATA
                        .iter()
                        .fold(seen.text.clone(), |rest, data| rest.replace(data, " "));
                    let bare = said.trim_matches(|c: char| !c.is_alphabetic());
                    let same = czech.iter().any(|c| c.text == seen.text);
                    let kept = bare.is_empty() || ["Luna", "finance"].contains(&bare);
                    if !kept && (same || czech_left(&said, &[])) {
                        wrong.insert(format!("{view:?}: {}", seen.text));
                    }
                }
                for size in [vec2(720.0, 460.0), vec2(720.0, 9000.0)] {
                    let found = misfits(&mut app, &ctx, size, &[]);
                    wrong.extend(found.into_iter().map(|w| format!("{view:?} {w}")));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Připomínka založená z okna se později ohlásí jazykem aplikace.
    #[test]
    fn items_made_in_the_window_speak_its_language() {
        for lang in [Lang::En, Lang::Cs] {
            let (_, mut app) = window("okno-plan-pripominka", lang);
            app.act(Action::Remind {
                at: Now::local().stamp() + 3600,
                text: "koš".into(),
                repeat: Repeat::Jednou,
                home: false,
            });
            assert_eq!(app.parts.tools.reminders.all()[0].jazyk, lang);
            let (told, fine) = app.plan.told.clone().unwrap();
            assert!(
                fine && czech_left(&told, &["koš"]) == (lang == Lang::Cs),
                "{told}"
            );
        }
    }

    /// Příklady z anglických polí udělají totéž co české.
    #[test]
    fn english_fields_are_understood() {
        let now = Now::local();
        let made = |lang, name: &str, all: &[(View, &str)]| {
            let (_, mut app) = window(name, lang);
            for (view, text) in all {
                app.plan.view = *view;
                reply::within(lang, || app.add(text.to_string()));
                let told = app.plan.told.clone().unwrap();
                assert!(told.1, "{text}: {told:?}");
            }
            app
        };
        let cs = made(
            Lang::Cs,
            "okno-plan-pole-cesky",
            &[
                (
                    View::Tasks,
                    "poslat výkaz každý pátek, důležité, projekt Web",
                ),
                (View::Habits, "běhat třikrát týdně"),
                (View::Projects, "Dům do pátku"),
                (View::Agenda, "schůzka s Petrem v úterý ve dvě"),
            ],
        );
        let mut en = made(
            Lang::En,
            "okno-plan-pole-anglicky",
            &[
                (
                    View::Tasks,
                    "send the report every Friday, important, project Web",
                ),
                (View::Habits, "run three times a week"),
                (View::Projects, "Dům by Friday"),
                (View::Agenda, "meeting with Petr on Tuesday at two"),
            ],
        );
        let task = |app: &App| {
            let t = app.parts.tools.tasks.all()[0].clone();
            (t.termin, t.opakovani, t.priorita, t.projekt)
        };
        assert_eq!(task(&en), task(&cs));
        assert_eq!(en.parts.tools.tasks.all()[0].title(), "send the report");
        let habit = |app: &App| app.parts.tools.habits.all()[0].tydne;
        assert_eq!((habit(&en), habit(&cs)), (3, 3));
        let deadline = |app: &App| {
            let all = app.parts.tools.projects.all();
            all.iter()
                .find(|p| p.nazev == "Dům")
                .unwrap_or_else(|| panic!("{all:?}"))
                .termin
        };
        assert_eq!(deadline(&en), deadline(&cs));
        let event = |app: &App| {
            let e = app.parts.tools.agenda.all()[0].clone();
            (e.zacatek, e.konec, e.cely_den)
        };
        assert_eq!(event(&en), event(&cs));
        assert_eq!(en.parts.tools.agenda.all()[0].nazev, "Meeting with Petr");

        // Změna úkolu, i ta z výběru v okně.
        let id = en.parts.tools.tasks.all()[0].od;
        for (change, wanted) in [
            ("not urgent", Priority::Nizka),
            ("important", Priority::Vysoka),
            ("normal", Priority::Bezna),
        ] {
            reply::within(Lang::En, || en.change(id, change, now));
            assert_eq!(en.parts.tools.tasks.all()[0].priorita, wanted, "{change}");
        }
        for category in Category::ALL {
            let name = reply::within(Lang::En, || category.name());
            reply::within(Lang::En, || en.change(id, name, now));
            assert_eq!(en.parts.tools.tasks.all()[0].kategorie, category);
        }
        reply::within(Lang::En, || {
            en.change(id, "by Friday, project House, rename to invoice", now)
        });
        let task = en.parts.tools.tasks.all()[0].clone();
        assert_eq!(task.text, "invoice");
        assert_eq!(task.projekt.as_deref(), Some("House"));
        assert_eq!(Now::from_stamp(task.termin.unwrap() * DAY).weekday, 5);
        assert!(
            en.parts
                .tools
                .projects
                .all()
                .iter()
                .any(|p| p.nazev == "House")
        );
    }

    /// Anglický čas z pole se přeloží, jen když ho úkol, návyk nebo událost přečte. Slova
    /// v názvu zůstanou, jak je uživatel napsal.
    #[test]
    fn english_title_keeps_its_words() {
        let now = Now::local();
        let (_, mut app) = window("okno-plan-nazev", Lang::En);
        let mut add = |view, text: &str| {
            app.plan.view = view;
            reply::within(Lang::En, || app.add(text.into()));
            let told = app.plan.told.clone().unwrap();
            assert!(told.1, "{text}: {told:?}");
        };
        for text in [
            "water plants, every day",
            "feed the cat, every week",
            "pay the bill, monthly",
            "check the roof, yearly",
            "send today's report by Friday",
            "buy flowers for 10 minutes on Friday",
            "tomorrow call mum every week",
        ] {
            add(View::Tasks, text);
        }
        for text in ["gym every Monday", "swim daily", "read every day"] {
            add(View::Habits, text);
        }
        add(
            View::Agenda,
            "meeting about Monday's report on Friday at two",
        );
        let tasks = app.parts.tools.tasks.all();
        let got: Vec<_> = tasks
            .iter()
            .map(|t| {
                (
                    t.title(),
                    t.opakovani.map(|e| e.jednotka),
                    t.termin.is_some(),
                )
            })
            .collect();
        use crate::tasks::Unit;
        let want = [
            ("water plants", Some(Unit::Den), true),
            ("feed the cat", Some(Unit::Tyden), true),
            ("pay the bill", Some(Unit::Mesic), true),
            ("check the roof", Some(Unit::Rok), true),
            ("send today's report", None, true),
            ("buy flowers for 10 minutes", None, true),
            ("call mum", Some(Unit::Tyden), true),
        ];
        for (title, every, due) in want {
            let found = got.iter().find(|g| g.0.eq_ignore_ascii_case(title));
            assert_eq!(
                found.map(|g| (g.1, g.2)),
                Some((every, due)),
                "{title}: {got:?}"
            );
        }
        let habits: Vec<_> = app.parts.tools.habits.all();
        let habits: Vec<_> = habits
            .iter()
            .map(|h| (h.nazev.to_lowercase(), h.tydne))
            .collect();
        for want in [("gym every monday", 7), ("swim", 7), ("read", 7)] {
            assert!(
                habits.iter().any(|h| (h.0.as_str(), h.1) == want),
                "{habits:?}"
            );
        }
        let event = app.parts.tools.agenda.all()[0].clone();
        assert_eq!(event.nazev, "Meeting about Monday's report");

        // Změna úkolu rozumí i opakování.
        app.parts.tools.tasks.add("water the garden").unwrap();
        let id = app.parts.tools.tasks.all().last().unwrap().od;
        for change in ["every day", "weekly"] {
            reply::within(Lang::En, || app.change(id, change, now));
            let told = app.plan.told.clone().unwrap();
            assert!(told.1, "{change}: {told:?}");
            let task = app.parts.tools.tasks.all();
            assert!(
                task.iter().any(|t| t.od == id && t.opakovani.is_some()),
                "{change}"
            );
        }
    }

    /// Nepřečtené opakování se nesmí uložit jako jednorázové.
    #[test]
    fn unread_repeat_is_not_saved_once() {
        let (_, mut app) = window("okno-plan-obden", Lang::En);
        for (view, text) in [
            (View::Tasks, "pay rent every other Monday"),
            (View::Agenda, "yoga every other Monday at six"),
        ] {
            app.plan.view = view;
            reply::within(Lang::En, || app.add(text.into()));
            let (told, fine) = app.plan.told.clone().unwrap();
            assert!(!fine && told.contains("cannot repeat"), "{told}");
            // Rozepsané nezmizí.
            assert_eq!(app.plan.text[view as usize], text);
        }
        assert!(app.parts.tools.tasks.all().is_empty());
        assert!(app.parts.tools.agenda.all().is_empty());
    }
}
