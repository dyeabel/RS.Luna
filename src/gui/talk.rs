//! Rozhovor, psaní a seznam dřívějších rozhovorů.

use eframe::egui::{KeyboardShortcut, Modifiers, Rect, TextWrapMode, UiBuilder, pos2};

use super::*;
use crate::{
    assistant::{ANEW, PlanOrder},
    feed::{self, PlanPhase},
    history::{self, Found, Talk, labels},
    plan::State as Step,
};

/// Nejširší sloupec, který se ještě pohodlně čte.
const COLUMN: f32 = 740.0;
/// Kolik rozhovorů ukáže seznam najednou.
const AT_ONCE: usize = 100;
/// Delší strana obrázku v rozhovoru.
const PICTURE: f32 = 380.0;

/// Kde je v databázi poznamenané, že spouštění po přihlášení už Luna nabídla.
pub const OFFERED: &str = "nabidka_spousteni";

/// Věty nabízené na prázdné obrazovce. Poslední vyřizuje model, ostatní pevná pravidla.
pub const EXAMPLES: [Text; 4] = [
    Text("Co mám dnes v plánu?", "What's my schedule today?"),
    Text("Jak je na tom počítač?", "System status"),
    Text("Nakresli hrocha v zimě", "Draw a hippo in winter"),
    Text("Co umíš?", "What can you do?"),
];

/// Seznam dřívějších rozhovorů a ten, který je otevřený.
#[derive(Default)]
pub struct Past {
    talks: Vec<Talk>,
    query: String,
    /// Který z nich právě běží.
    live: Option<i64>,
    /// Pro jakou poslední událost a hledání je seznam načtený.
    made_for: Option<(i64, String)>,
    pub open: Option<Open>,
    /// Kde zaznělo hledané, podle čísla rozhovoru.
    places: HashMap<i64, Found>,
    /// Smazání čeká na druhé kliknutí.
    sure: Option<i64>,
    /// Rozhovor, kterému uživatel právě píše jiný název.
    renaming: Option<(i64, String)>,
    /// O kolik rozhovorů víc než obvykle je vidět.
    more: usize,
}

pub struct Open {
    talk: Talk,
    entries: Vec<Entry>,
    /// Kolik vět měl uživatel v běžícím rozhovoru. S další se okno vrátí k němu.
    said: usize,
}

fn said(entries: &[Entry]) -> usize {
    let mine = |e: &&Entry| matches!(e.kind, Kind::User | Kind::Phone);
    entries.iter().filter(mine).count()
}

/// Kroky úkolu se stavem. Když je na řadě další nebo se změní výška, seznam se k němu posune.
fn steps(ui: &mut Ui, plan: &feed::Plan) {
    let current = plan.steps.iter().position(|(_, s)| *s == Step::Running);
    let id = egui::Id::unique(("krok-na-rade", plan.id));
    let place = (current, ui.clip_rect().height() as i32);
    let seen = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(id), place));
    for (i, (what, state)) in plan.steps.iter().enumerate() {
        let (state, color) = match state {
            Step::Waiting => (String::new(), DIM),
            Step::Running if plan.phase == PlanPhase::Paused => {
                (Text("rozdělané", "unfinished").now().into(), WARN)
            }
            Step::Running => (Text("probíhá", "in progress").now().into(), ACCENT),
            Step::Done => (Text("hotovo", "done").now().into(), DIM),
            Step::Unverified => (Text("neověřeno", "not verified").now().into(), WARN),
            Step::Failed(why) => (say!("nepovedlo se: {why}", "failed: {why}"), BAD),
        };
        let row = ui.horizontal_top(|ui| {
            ui.scope(|ui| {
                ui.set_min_width(18.0);
                ui.label(RichText::new(format!("{}.", i + 1)).color(DIM));
            });
            let mut text = LayoutJob::default();
            let font = egui::TextStyle::Body.resolve(ui.style());
            text.append(what, 0.0, TextFormat::simple(font.clone(), TEXT));
            if !state.is_empty() {
                text.append(&format!(" {state}"), 6.0, TextFormat::simple(font, color));
            }
            ui.add(Label::new(text).wrap());
        });
        if current == Some(i) && seen != place {
            row.response.scroll_to_me(None);
        }
    }
}

/// Obsah uprostřed okna, nejvýš tak široký.
pub fn column(ui: &mut Ui, most: f32, inside: impl FnOnce(&mut Ui)) {
    let mut area = ui.available_rect_before_wrap();
    let width = area.width().min(most);
    area = Rect::from_min_size(
        pos2(area.center().x - width / 2.0, area.top()),
        vec2(width, area.height()),
    );
    let place = UiBuilder::new()
        .max_rect(area)
        .layout(Layout::top_down(Align::Min));
    ui.scope_builder(place, |ui| {
        ui.set_width(width);
        inside(ui);
    });
}

/// Tlačítko jen z ikony, bez rámečku.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, name: &str) -> egui::Response {
    let button = Button::image(icons::show(ui, icon, size, DIM)).frame(false);
    let button = ui.add(button).on_hover_text(name);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    button
}

/// Kulaté tlačítko u pole pro psaní.
fn round_button(ui: &mut Ui, icon: Icon, name: &str, fill: Color32, ink: Color32) -> bool {
    let (area, button) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let fill = if button.hovered() || button.has_focus() {
        fill.lerp_to_gamma(TEXT, 0.15)
    } else {
        fill
    };
    ui.painter().circle_filled(area.center(), 17.0, fill);
    let inside = Rect::from_center_size(area.center(), vec2(18.0, 18.0));
    icons::show(ui, icon, 18.0, ink).paint_at(ui, inside);
    button
        .on_hover_text(name)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl App {
    /// Dřívější rozhovory v levém panelu.
    pub fn past(&mut self, ui: &mut Ui) {
        #[cfg(test)]
        if let Some(query) = self.shared.query.lock().unwrap().take() {
            self.past.query = query;
        }
        self.look_for_talks();
        let field = TextEdit::singleline(&mut self.past.query)
            .hint_text(Text("Hledat v rozhovorech", "Search conversations").now())
            .margin(Margin::symmetric(10, 6))
            .desired_width(f32::INFINITY);
        ui.add(field);
        ScrollArea::vertical()
            .id_salt("rozhovory")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if self.past.talks.is_empty() {
                    ui.add_space(8.0);
                    let why = if !self.past.query.trim().is_empty() {
                        Text("Nic takového nezaznělo.", "Nothing like that was said.").now()
                    } else if self.parts.store.get().zaznam {
                        Text("Tady najdete své rozhovory.", "You will find your conversations here.").now()
                    } else {
                        Text("Rozhovory se neukládají. V nastavení zapněte „Zapisovat, co se dělo“.", "Conversations are not saved. Turn on “Keep a history” in the settings.").now()
                    };
                    ui.add(Label::new(RichText::new(why).size(12.5).color(DIM)).wrap());
                }
                let now = Now::local();
                let mut age = "";
                let shown = AT_ONCE + self.past.more;
                let talks: Vec<Talk> = self.past.talks.iter().take(shown).cloned().collect();
                for talk in talks {
                    let its = history::group(&talk, now);
                    if std::mem::replace(&mut age, its) != its {
                        ui.add_space(10.0);
                        ui.label(RichText::new(its).size(12.0).color(DIM));
                        ui.add_space(3.0);
                    }
                    self.past_row(ui, &talk);
                }
                if self.past.talks.len() > shown {
                    ui.add_space(6.0);
                    if ui.button(Text("Ukázat starší", "Show older").now()).clicked() {
                        self.past.more += AT_ONCE;
                    }
                }
            });
    }

    fn look_for_talks(&mut self) {
        let db = &self.parts.tools.db;
        let query = self.past.query.trim().to_string();
        let made_for = (db.last_id().unwrap_or_default(), query);
        if self.past.made_for.as_ref() == Some(&made_for) {
            return;
        }
        match history::listed(db, &made_for.1) {
            Ok(talks) => self.past.talks = talks,
            Err(e) => problem!("historie: {e:#}"; "history: {e:#}"),
        }
        let place = |talk: &Talk| {
            let found = history::found(db, talk, &made_for.1);
            Some((talk.id(), found.unwrap_or_default()?))
        };
        let shown = self.past.talks.iter().take(AT_ONCE);
        self.past.places = shown.filter_map(place).collect();
        self.past.live = history::live(db).unwrap_or_default();
        self.past.made_for = Some(made_for);
    }

    fn past_row(&mut self, ui: &mut Ui, talk: &Talk) {
        if self
            .past
            .renaming
            .as_ref()
            .is_some_and(|r| r.0 == talk.id())
        {
            return self.rename_row(ui, talk);
        }
        let shown = self.past.open.as_ref().map(|o| o.talk.id());
        let on = self.tab == Tab::Talk && shown == Some(talk.id());
        // Běžící rozhovor má v panelu svou položku, tady stačí, že je výraznější.
        let bright = on || self.past.live == Some(talk.id()) && !self.parts.feed.is_empty();
        let place = self.past.places.get(&talk.id());
        let size = vec2(
            ui.available_width(),
            if place.is_some() { 48.0 } else { 30.0 },
        );
        let (area, row) = ui.allocate_exact_size(size, Sense::click());
        row.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &talk.name));
        let line = Rect::from_min_size(area.min, vec2(area.width(), 30.0));
        let dots = Rect::from_min_max(pos2(line.right() - 30.0, line.top()), line.max);
        let menu = ui.interact(dots, row.id.with("nabidka"), Sense::click());
        let opened = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&menu));
        let over = ui.rect_contains_pointer(area) || opened;
        if on || over || row.has_focus() {
            let fill = if on { FIELD } else { CARD };
            ui.painter().rect_filled(area, 8, fill);
        }
        let ink = if bright || over { TEXT } else { DIM };
        let room = area.width() - if over { 42.0 } else { 18.0 };
        let mut name =
            LayoutJob::simple_singleline(talk.name.clone(), FontId::proportional(13.5), ink);
        name.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let name = ui.fonts_mut(|f| f.layout_job(name));
        let at = pos2(line.left() + 10.0, line.center().y - name.size().y / 2.0);
        ui.painter().galley(at, name, TEXT);
        if let Some(place) = place {
            let font = FontId::proportional(12.0);
            let mut text = LayoutJob::default();
            for (part, ink) in [
                (&tail(&place.before), DIM),
                (&place.word, ACCENT),
                (&place.after, DIM),
            ] {
                text.append(part, 0.0, TextFormat::simple(font.clone(), ink));
            }
            text.wrap = egui::text::TextWrapping::truncate_at_width(area.width() - 18.0);
            let text = ui.fonts_mut(|f| f.layout_job(text));
            ui.painter()
                .galley(pos2(line.left() + 10.0, line.bottom() - 3.0), text, DIM);
        }
        menu.widget_info(|| {
            WidgetInfo::labeled(
                Role::Button,
                true,
                Text("Možnosti rozhovoru", "Conversation options").now(),
            )
        });
        if over || menu.has_focus() {
            let ink = if menu.hovered() || opened { TEXT } else { DIM };
            for step in [-5.0, 0.0, 5.0] {
                let dot = dots.center() + vec2(step, 0.0);
                ui.painter().circle_filled(dot, 1.5, ink);
            }
        }
        self.row_menu(&menu, talk);
        if row.clicked() {
            self.show_talk(talk);
        }
    }

    /// Připnout, přejmenovat a smazat.
    fn row_menu(&mut self, button: &egui::Response, talk: &Talk) {
        #[cfg(test)]
        if std::mem::take(&mut *self.shared.menu.lock().unwrap()) {
            egui::Popup::open_id(&button.ctx, egui::Popup::default_response_id(button));
        }
        let popup =
            egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let shown = popup.show(|ui| {
            ui.set_min_width(150.0);
            let pin = if talk.pinned {
                Text("Odepnout", "Unpin").now()
            } else {
                Text("Připnout nahoru", "Pin to the top").now()
            };
            if ui.button(pin).clicked() {
                self.label(labels::pin(&self.parts.tools.db, talk, !talk.pinned));
                ui.close();
            }
            let live = self.past.live == Some(talk.id());
            if live && !self.parts.phone.phones.list().is_empty() {
                let button = ui
                    .button(Text("Pokračovat v telefonu", "Continue on the phone").now())
                    .on_hover_text(
                        Text(
                            "Stačí i říct „pokračuj v telefonu“.",
                            "You can also just say “continue on my phone”.",
                        )
                        .now(),
                    );
                if button.clicked() {
                    self.parts.send(Input::ToPhone);
                    ui.close();
                }
            }
            if ui.button(Text("Přejmenovat", "Rename").now()).clicked() {
                self.past.renaming = Some((talk.id(), talk.name.clone()));
                ui.close();
            }
            let sure = self.past.sure == Some(talk.id());
            let text = if sure {
                Text("Opravdu smazat?", "Really delete?").now()
            } else {
                Text("Smazat", "Delete").now()
            };
            let button = Button::new(RichText::new(text).color(BAD));
            let button = ui.add(button).on_hover_text(
                Text(
                    "Smaže se i to, co se během něj dělo.",
                    "What happened during it is deleted too.",
                )
                .now(),
            );
            if button.clicked() && sure {
                self.forget_talk(talk);
                ui.close();
            } else if button.clicked() {
                self.past.sure = Some(talk.id());
            }
        });
        if shown.is_none() && self.past.sure == Some(talk.id()) {
            self.past.sure = None;
        }
    }

    /// Místo řádku pole na nový název. Enter uloží, Esc nechá starý, prázdný vrátí ten od Luny.
    fn rename_row(&mut self, ui: &mut Ui, talk: &Talk) {
        let Some((_, name)) = &mut self.past.renaming else {
            return;
        };
        let id = egui::Id::unique(("nazev-rozhovoru", talk.id()));
        let field = TextEdit::singleline(name)
            .id(id)
            .hint_text(Text("Název vymyslí Luna", "Luna will name it").now())
            .margin(Margin::symmetric(8, 5))
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        if field.lost_focus() {
            let left = ui.input(|i| i.key_pressed(Key::Escape));
            let named = self.past.renaming.take();
            if let Some((_, name)) = named.filter(|(_, name)| !left && *name != talk.name) {
                self.label(labels::rename(&self.parts.tools.db, talk, &name));
            }
        } else if !field.has_focus() {
            field.request_focus();
        }
    }

    fn label(&mut self, done: anyhow::Result<()>) {
        if let Err(e) = done {
            problem!("historie: {e:#}"; "history: {e:#}");
        }
        self.past.made_for = None;
    }

    pub fn show_talk(&mut self, talk: &Talk) {
        self.tab = Tab::Talk;
        self.focus = true;
        let db = &self.parts.tools.db;
        let running = self.parts.feed.entries();
        if !running.is_empty() && self.past.live == Some(talk.id()) {
            self.past.open = None;
            return;
        }
        match history::read(db, talk) {
            Ok(entries) => {
                self.past.open = Some(Open {
                    talk: talk.clone(),
                    entries,
                    said: said(&running),
                });
            }
            Err(e) => problem!(
                "rozhovor nejde otevřít: {e:#}";
                "the conversation cannot be opened: {e:#}"
            ),
        }
    }

    fn forget_talk(&mut self, talk: &Talk) {
        let db = &self.parts.tools.db;
        let live = self.past.live == Some(talk.id());
        if let Err(e) = history::forget(db, talk) {
            return problem!(
                "rozhovor nejde smazat: {e:#}";
                "the conversation cannot be deleted: {e:#}"
            );
        }
        self.past.sure = None;
        self.past.made_for = None;
        if self.past.open.as_ref().map(|o| o.talk.id()) == Some(talk.id()) {
            self.past.open = None;
        }
        // Smazaný rozhovor nesmí zůstat ani v okně, ani v tom, na co Luna navazuje.
        if live {
            self.begin();
        }
    }

    pub fn begin(&mut self) {
        self.tab = Tab::Talk;
        self.focus = true;
        self.past.open = None;
        self.parts.feed.clear();
        self.parts.send(Input::NewConversation);
    }

    pub fn talk(&mut self, ui: &mut Ui) {
        let running = self.parts.feed.entries();
        if self
            .past
            .open
            .as_ref()
            .is_some_and(|o| said(&running) > o.said)
        {
            self.past.open = None;
        }
        self.heading(ui);
        self.offer(ui);
        let mut entries = match &self.past.open {
            Some(open) => open.entries.clone(),
            None => running,
        };
        let question = self.parts.feed.question();
        let plan = self.parts.feed.plan();
        let form = self.parts.feed.form();
        // Čekající otázku ukazuje rámeček s tlačítky.
        if let Some(q) = &question
            && entries.last().is_some_and(|e| e.text == q.text)
        {
            entries.pop();
        }
        // Nová konverzace začíná uprostřed okna.
        let greets =
            |e: &Entry| e.kind == Kind::Note || [ANEW.0, ANEW.1].contains(&e.text.as_str());
        if entries.iter().all(greets)
            && question.is_none()
            && plan.is_none()
            && form.is_none()
            && self.parts.feed.working().is_empty()
        {
            return self.welcome(ui);
        }
        Panel::bottom("psani")
            .frame(Frame::new().inner_margin(Margin {
                top: 6,
                bottom: 14,
                ..Margin::ZERO
            }))
            .show_separator_line(false)
            .show(ui, |ui| {
                column(ui, COLUMN + 24.0, |ui| {
                    self.works(ui, plan.as_ref().map(|p| p.work));
                    if let Some(plan) = &plan {
                        self.errand(ui, plan);
                    }
                    if let Some(question) = &question {
                        self.question(ui, question);
                    }
                    if let Some((form, note)) = &form {
                        self.filling(ui, form, note);
                    }
                    self.typing(ui);
                });
            });
        let which = self.past.open.as_ref().map(|o| o.talk.id());
        ScrollArea::vertical()
            .id_salt(("rozhovor", which))
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                column(ui, COLUMN, |ui| {
                    ui.add_space(8.0);
                    for (i, entry) in entries.iter().enumerate() {
                        match &entry.picture {
                            Some(picture) => self.picture(ui, entry, picture),
                            None => bubble(ui, entry, egui::Id::unique(("promluva", which, i))),
                        }
                    }
                    ui.add_space(8.0);
                });
            });
        let shown = |id: &usize| entries.iter().flat_map(|e| &e.picture).any(|p| p.id == *id);
        self.pictures.retain(|id, _| shown(id));
    }

    /// Nad starším rozhovorem je, ze kdy je a jak se vrátit.
    fn heading(&mut self, ui: &mut Ui) {
        let Some(open) = &self.past.open else {
            return;
        };
        let from = Now::from_stamp(open.talk.at);
        let name = RichText::new(&open.talk.name).size(15.0);
        let when = say!("{} v {}", "{} at {}", from.date(), from.time());
        let mut back = false;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                back = ui
                    .button(Text("Zpět k současnému", "Back to the current one").now())
                    .clicked();
                ui.label(RichText::new(when).size(12.5).color(DIM));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(name).truncate());
                });
            });
        });
        ui.add_space(4.0);
        if back {
            self.past.open = None;
            self.focus = true;
        }
    }

    /// Jednou se nabídne, že se Luna bude spouštět sama.
    fn offer(&mut self, ui: &mut Ui) {
        if !self.offers || self.past.open.is_some() || self.slow.startup || self.slow.at.is_none() {
            return;
        }
        let mut answer = None;
        column(ui, COLUMN + 24.0, |ui| {
            Frame::new()
                .fill(CARD)
                .corner_radius(12)
                .inner_margin(Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(Text("Ne, díky", "No, thanks").now()).clicked() {
                                answer = Some(false);
                            }
                            let yes = Button::new(
                                RichText::new(Text("Zapnout", "Turn on").now()).color(BACK),
                            )
                            .fill(TEXT);
                            if ui.add(yes).clicked() {
                                answer = Some(true);
                            }
                            let text = Text(
                                "Mám se spouštět sama, když se přihlásíte do Windows?",
                                "Should I start when you sign in to Windows?",
                            )
                            .now();
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(Label::new(text).truncate());
                            });
                        });
                    });
                });
        });
        let Some(yes) = answer else {
            return;
        };
        self.offers = false;
        if let Err(e) = self.parts.tools.db.save(OFFERED, &[true]) {
            problem!("{e:#}");
        }
        if yes && let Err(e) = autostart::set(Some(&self.parts.startup)) {
            problem!("{e:#}");
        }
        self.slow.at = None;
    }

    /// Nakreslený obrázek. Kliknutím se otevře celý.
    fn picture(&mut self, ui: &mut Ui, entry: &Entry, picture: &crate::feed::Picture) {
        let ready = self.pictures.entry(picture.id).or_insert_with(|| {
            let image = thumbnail(&picture.png)?;
            let name = format!("obrazek-{}", picture.id);
            Some(ui.ctx().load_texture(name, image, Default::default()))
        });
        let Some(ready) = ready else { return };
        let size = ready.resolution_vec2();
        let size = size * (PICTURE / size.max_elem()).min(1.0);
        let image = egui::Image::new((ready.id(), size))
            .corner_radius(14)
            .alt_text(match picture.about.is_empty() {
                true => &entry.text,
                false => &picture.about,
            });
        let shown = ui.add(image.sense(egui::Sense::click()));
        if let Some(path) = &picture.path {
            let shown = shown
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(say!(
                    "{}\nKliknutím otevřete celý.",
                    "{}\nClick to open it in full.",
                    entry.text
                ));
            if shown.clicked()
                && let Err(e) = self.parts.tools.open_place(path)
            {
                problem!("obrázek nejde otevřít: {e:#}"; "the picture cannot be opened: {e:#}");
            }
        }
        ui.label(RichText::new(&entry.time).small().color(DIM));
        ui.add_space(8.0);
    }

    fn welcome(&mut self, ui: &mut Ui) {
        column(ui, COLUMN - 60.0, |ui| {
            ui.add_space((ui.available_height() * 0.26).max(16.0));
            let greeting = match Now::local().hour {
                4..=9 => Text("Dobré ráno", "Good morning").now(),
                18..=23 | 0..=3 => Text("Dobrý večer", "Good evening").now(),
                _ => Text("Dobrý den", "Hello").now(),
            };
            let font = FontId::new(34.0, serif_font());
            let text = RichText::new(greeting).font(font.clone());
            let width = ui.fonts_mut(|f| {
                let text = f.layout_no_wrap(greeting.into(), font, TEXT);
                text.size().x
            });
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - width - 58.0).max(0.0) / 2.0);
                ui.add(icons::logo(ui, 46.0));
                ui.add_space(4.0);
                ui.label(text);
            });
            ui.add_space(18.0);
            self.typing(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for example in EXAMPLES {
                    let example = example.now();
                    let text = RichText::new(example).size(13.5).color(DIM);
                    let chip = Button::new(text).fill(Color32::TRANSPARENT);
                    if ui.add(chip.corner_radius(10)).clicked() {
                        self.say(example.into());
                    }
                }
            });
        });
    }

    /// Dlouhé práce, každá se svým zastavením. Úkol `errand` má vlastní rámeček.
    fn works(&self, ui: &mut Ui, errand: Option<u64>) {
        let mut works = self.parts.feed.working();
        works.retain(|w| Some(w.id) != errand);
        for work in &works {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let stop = icons::show(ui, icons::STOP, 13.0, TEXT);
                    let button = Button::image_and_text(stop, Text("Zastavit", "Stop").now());
                    if ui.push_id(work.id, |ui| ui.add(button)).inner.clicked() {
                        self.parts.send(Input::StopWork(work.id));
                    }
                    let time = format!("{}:{:02}", work.seconds / 60, work.seconds % 60);
                    let rest = match work.progress.is_empty() {
                        true => time,
                        false => format!("{} · {time}", work.progress),
                    };
                    ui.label(RichText::new(rest).color(DIM));
                    let name = Label::new(RichText::new(&work.label).color(TEXT)).truncate();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(name));
                });
            });
        }
        if !works.is_empty() {
            ui.add_space(6.0);
            // Čas a krok běží, i když se v okně nic jiného neděje.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Úkol na víc kroků: co je na řadě, jak kroky dopadly a tlačítka podle toho, co se děje.
    fn errand(&self, ui: &mut Ui, plan: &feed::Plan) {
        let (title, edge) = match plan.phase {
            PlanPhase::Offered => (Text("Plán úkolu", "Task plan").now(), WARN),
            PlanPhase::Running => (Text("Pracuji na úkolu", "Working on the task").now(), EDGE),
            PlanPhase::Paused => (Text("Úkol stojí", "The task is paused").now(), WARN),
        };
        let main = |text| Button::new(RichText::new(text).color(BACK)).fill(TEXT);
        // Zprava doleva.
        let buttons = match plan.phase {
            PlanPhase::Offered => vec![
                (
                    Button::new(Text("Zahodit", "Discard").now()),
                    PlanOrder::End(plan.id),
                ),
                (
                    main(Text("Začít", "Start").now()),
                    PlanOrder::Start(plan.id),
                ),
            ],
            PlanPhase::Running => {
                let stop = icons::show(ui, icons::STOP, 13.0, TEXT);
                let stop = Button::image_and_text(stop, Text("Zastavit", "Stop").now());
                vec![(stop, PlanOrder::End(plan.id))]
            }
            PlanPhase::Paused => vec![
                (
                    Button::new(Text("Ukončit", "End").now()),
                    PlanOrder::End(plan.id),
                ),
                (
                    main(Text("Pokračovat", "Continue").now()),
                    PlanOrder::Go(plan.id),
                ),
            ],
        };
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, edge))
            .corner_radius(14)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if plan.phase == PlanPhase::Running {
                        ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                    }
                    ui.label(RichText::new(title).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (button, order) in buttons {
                            if ui.add(button).clicked() {
                                self.parts.send(Input::Plan(order));
                            }
                        }
                    });
                });
                if !plan.note.is_empty() {
                    ui.label(&plan.note);
                    ui.add_space(4.0);
                }
                // S otázkou nebo formulářem pod plánem musí zbýt místo i na ně a na psaní.
                let feed = &self.parts.feed;
                let alone = feed.question().is_none() && feed.form().is_none();
                let share = if alone { 0.3 } else { 0.1 };
                let height = (ui.ctx().content_rect().height() * share).min(220.0);
                ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                ScrollArea::vertical()
                    .id_salt(("ukol", plan.id))
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| steps(ui, plan));
            });
        ui.add_space(8.0);
    }

    fn question(&self, ui: &mut Ui, question: &Question) {
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, WARN))
            .corner_radius(14)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Dlouhé údaje nesmí vytlačit tlačítka z okna. Posuvník je vidět pořád, ať je
                // znát, že jich je víc.
                // V nejužším okně přejde nápověda pod tlačítky na další řádek a ubere místo.
                let hint_below = if ui.available_width() < 440.0 {
                    30.0
                } else {
                    0.0
                };
                let height = (ui.ctx().content_rect().height() * 0.3).min(200.0) - hint_below;
                ui.scope(|ui| {
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                    ScrollArea::vertical()
                        .id_salt(("otazka", question.id))
                        .max_height(height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.label(&question.text);
                            if let Some(detail) = &question.detail {
                                ui.label(RichText::new(detail).monospace().color(WARN));
                            }
                        });
                });
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    let agree =
                        Button::new(RichText::new(Text("Souhlasím", "I agree").now()).color(BACK))
                            .fill(TEXT);
                    let mut buttons = vec![(agree, true, false)];
                    if question.can_last {
                        buttons.push((
                            Button::new(
                                Text("Souhlasím a už se neptej", "I agree, and don't ask again")
                                    .now(),
                            ),
                            true,
                            true,
                        ));
                    }
                    buttons.push((Button::new(Text("Ne", "No").now()), false, false));
                    for (button, yes, lasting) in buttons {
                        if ui.add(button).clicked() {
                            self.parts.send(Input::Answer {
                                question: question.id,
                                yes,
                                lasting,
                            });
                        }
                    }
                    let aloud = Text("nebo odpovězte hlasem", "or answer out loud").now();
                    let aloud = RichText::new(aloud).small().color(DIM);
                    ui.add(Label::new(aloud).extend());
                });
            });
        ui.add_space(8.0);
    }

    /// Pole pro psaní. Enter odesílá, Shift+Enter začne nový řádek.
    fn typing(&mut self, ui: &mut Ui) {
        let id = egui::Id::unique("psani-lune");
        let writes = ui.memory(|m| m.has_focus(id));
        let plain = |i: &egui::InputState| {
            let enter = |e: &egui::Event| {
                matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                    if modifiers.is_none())
            };
            i.events.iter().any(enter)
        };
        let mut send = writes && ui.input(plain);
        let edge = if writes { HOVER } else { EDGE };
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, edge))
            .corner_radius(18)
            .inner_margin(Margin {
                left: 14,
                right: 10,
                top: 12,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let new_line = KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter);
                ScrollArea::vertical()
                    .id_salt("psane")
                    .max_height(170.0)
                    .show(ui, |ui| {
                        let hint = if self.past.open.is_some() {
                            Text("Navázat na tento rozhovor…", "Continue this conversation…").now()
                        } else {
                            Text("Napište Luně…", "Write to Luna…").now()
                        };
                        let field = TextEdit::multiline(&mut self.text)
                            .id(id)
                            .hint_text(hint)
                            .font(FontId::proportional(BODY))
                            .frame(Frame::NONE)
                            .desired_rows(1)
                            .return_key(new_line)
                            .desired_width(f32::INFINITY);
                        let field = ui.add(field);
                        if std::mem::take(&mut self.focus) {
                            field.request_focus();
                        }
                    });
                self.recall(ui, writes);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let state = self.parts.hud.state();
                    self.state(ui, state);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let empty = self.text.trim().is_empty();
                        let busy = matches!(state, State::Working | State::Speaking);
                        if busy && empty {
                            if round_button(
                                ui,
                                icons::STOP,
                                Text("Zastavit", "Stop").now(),
                                TEXT,
                                BACK,
                            ) {
                                self.parts.send(Input::Stop);
                            }
                        } else {
                            let (fill, ink) = match empty {
                                true => (FIELD, DIM),
                                false => (ACCENT, BACK),
                            };
                            send |= round_button(
                                ui,
                                icons::UP,
                                Text("Odeslat", "Send").now(),
                                fill,
                                ink,
                            );
                        }
                    });
                });
            });
        if send {
            let text = std::mem::take(&mut self.text);
            if text.trim().is_empty() {
                return;
            }
            if let Some(open) = self.past.open.take() {
                self.parts.send(Input::Resume(open.talk));
            }
            self.say(text);
            self.focus = true;
        }
    }

    /// Šipkou nahoru se vrátí k tomu, co už napsal. V rozepsaném textu šipky chodí po řádcích.
    fn recall(&mut self, ui: &Ui, writes: bool) {
        let recalled = self.typed.get(self.recalled);
        let untouched = self.text.is_empty() || recalled == Some(&self.text);
        if !writes || !untouched || self.typed.is_empty() {
            return;
        }
        let pressed = |key| ui.input(|i| i.key_pressed(key));
        if pressed(Key::ArrowUp) {
            self.recalled = self.recalled.saturating_sub(1);
            self.text = self.typed[self.recalled].clone();
        } else if pressed(Key::ArrowDown) {
            self.recalled = (self.recalled + 1).min(self.typed.len());
            self.text = self.typed.get(self.recalled).cloned().unwrap_or_default();
        }
    }

    /// Co Luna právě dělá, nebo jak na ni mluvit.
    fn state(&self, ui: &mut Ui, state: State) {
        let (r, g, b) = state.color();
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        let color = Color32::from_rgb(r, g, b);
        ui.painter().circle_filled(dot.center(), 4.0, color);
        let s = self.parts.store.get();
        let text = match state {
            State::Idle if s.poslouchat_osloveni => {
                say!("Řekněte „Luno“, nebo pište", "Say “Luno”, or type")
            }
            State::Idle => say!(
                "Držte {} a mluvte, nebo pište",
                "Hold {} and talk, or type",
                key_name(&s.klavesa)
            ),
            // Větu, kterou říká, ukazuje už rozhovor.
            State::Working | State::Confirm if !self.parts.hud.text().is_empty() => {
                format!("{} · {}", state.label(), self.parts.hud.text())
            }
            state => state.label().to_string(),
        };
        let room = (ui.available_width() - 60.0).max(40.0);
        ui.allocate_ui(vec2(room, 20.0), |ui| {
            let text = RichText::new(text).size(12.5).color(DIM);
            ui.add(Label::new(text).wrap_mode(TextWrapMode::Truncate));
        });
    }
}

/// Poslední slova před nalezeným, ať se nalezené do řádku vejde.
fn tail(before: &str) -> String {
    const MOST: usize = 14;
    let skip = before.chars().count().saturating_sub(MOST);
    if skip == 0 {
        return before.into();
    }
    let end: String = before.chars().skip(skip).collect();
    match end.split_once(' ') {
        Some((_, whole)) => format!("…{whole}"),
        None => "…".into(),
    }
}

/// Zmenšený obrázek, ať v paměti karty neleží celý. Dvojnásobek stačí i na jemné obrazovky.
fn thumbnail(png: &[u8]) -> Option<egui::ColorImage> {
    let whole = tiny_skia::Pixmap::decode_png(png).ok()?;
    let longer = whole.width().max(whole.height()) as f32;
    let scale = (PICTURE * 2.0 / longer).min(1.0);
    let part = |side: u32| ((side as f32 * scale).round() as u32).max(1);
    let mut small = tiny_skia::Pixmap::new(part(whole.width()), part(whole.height()))?;
    let paint = tiny_skia::PixmapPaint {
        quality: tiny_skia::FilterQuality::Bilinear,
        ..Default::default()
    };
    let scale = tiny_skia::Transform::from_scale(scale, scale);
    small.draw_pixmap(0, 0, whole.as_ref(), &paint, scale, None);
    let size = [small.width() as usize, small.height() as usize];
    Some(egui::ColorImage::from_rgba_premultiplied(
        size,
        small.data(),
    ))
}

/// Jedna promluva. Uživatel vpravo v rámečku, Luna přes celou šířku, poznámky drobně.
fn bubble(ui: &mut Ui, entry: &Entry, id: egui::Id) {
    if matches!(entry.kind, Kind::Note | Kind::Problem) {
        let color = if entry.kind == Kind::Note { DIM } else { BAD };
        let text = RichText::new(format!("{}  {}", entry.time, entry.shown())).small();
        ui.add(Label::new(text.color(color)).selectable(true));
        ui.add_space(4.0);
        return;
    }
    if matches!(entry.kind, Kind::User | Kind::Phone) {
        return question_of_user(ui, entry);
    }
    let blocks = entry
        .formatted
        .then(|| markdown::parse(&entry.text))
        .filter(|blocks| markdown::is_formatted(blocks));
    // Nadpis a odstavce jinak přebírají vodorovné rozložení okolí.
    ui.with_layout(Layout::top_down(Align::Min), |ui| match &blocks {
        Some(blocks) => formatted(ui, blocks, id),
        None => {
            let words = [Span {
                text: entry.text.clone(),
                ..Span::default()
            }];
            line(ui, &words, BODY, false, TEXT);
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().button_padding = vec2(0.0, 0.0);
        let copy = icon_button(
            ui,
            icons::COPY,
            14.0,
            Text("Zkopírovat odpověď", "Copy the answer").now(),
        );
        if copy.clicked() {
            ui.ctx().copy_text(entry.text.clone());
        }
        let by = if entry.by_claude { " · Claude" } else { "" };
        ui.label(
            RichText::new(format!("{}{by}", entry.time))
                .small()
                .color(DIM),
        );
    });
    ui.add_space(12.0);
}

fn question_of_user(ui: &mut Ui, entry: &Entry) {
    let widest = (ui.available_width() * 0.78).max(200.0);
    let words = [Span {
        text: entry.text.clone(),
        ..Span::default()
    }];
    let measured = styled(&words, BODY, false, TEXT, widest - 32.0);
    let width = ui.fonts_mut(|f| f.layout_job(measured)).size().x.ceil() + 1.0;
    let space = vec2(ui.available_width(), 0.0);
    let layout = Layout::right_to_left(Align::TOP);
    ui.allocate_ui_with_layout(space, layout, |ui| {
        Frame::new()
            .fill(MINE)
            .corner_radius(16)
            .inner_margin(Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.set_width(width);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    line(ui, &words, BODY, false, TEXT);
                });
            });
    });
    let from = if entry.kind == Kind::Phone {
        Text(" z telefonu", " from the phone").now()
    } else {
        ""
    };
    let small = RichText::new(format!("{}{from}", entry.time)).small();
    ui.allocate_ui_with_layout(space, layout, |ui| ui.label(small.color(DIM)));
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fake_parts, misfits, speak};
    use super::*;
    use crate::feed::{Plan, Work};

    /// Okno bez obrazovky. Text, který je mimo okno nebo odrolovaný, nevrací.
    struct Window {
        ctx: egui::Context,
        app: App,
        size: egui::Vec2,
    }

    impl Window {
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
            fn look(shape: &egui::Shape, clip: Rect, all: &mut Vec<(String, egui::Pos2)>) {
                match shape {
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| look(s, clip, all)),
                    egui::Shape::Text(t) => {
                        let middle = t.pos + t.galley.size() / 2.0;
                        if clip.contains(middle) {
                            all.push((t.galley.text().into(), middle));
                        }
                    }
                    _ => {}
                }
            }
            let screen = Rect::from_min_size(egui::Pos2::ZERO, self.size);
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| app.whole(ui));
            out.textures_delta.clear();
            let mut all = Vec::new();
            for shape in &out.shapes {
                look(&shape.shape, shape.clip_rect.intersect(screen), &mut all);
            }
            all
        }

        /// Panel si výšku srovná až během několika snímků.
        fn texts(&mut self) -> Vec<(String, egui::Pos2)> {
            for _ in 0..4 {
                self.frame(Vec::new());
            }
            self.frame(Vec::new())
        }

        fn sees(&mut self, text: &str) -> bool {
            self.texts().iter().any(|(t, _)| t.contains(text))
        }

        fn click(&mut self, text: &str) {
            let all = self.texts();
            let at = all.iter().find(|(t, _)| t == text);
            let at = at.unwrap_or_else(|| panic!("{text}: {all:?}")).1;
            self.frame(vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
    }

    fn a_plan(phase: PlanPhase, steps: &[(&str, Step)]) -> Plan {
        let steps = steps.iter().map(|(what, s)| (what.to_string(), s.clone()));
        Plan {
            id: 7,
            work: 3,
            steps: steps.collect(),
            phase,
            note: String::new(),
        }
    }

    #[test]
    fn plan_shows_steps_and_its_buttons() {
        let (parts, mut inputs) = fake_parts("okno-ukol");
        let feed = parts.feed.clone();
        let ctx = egui::Context::default();
        dress(&ctx);
        let app = App::new(parts, Arc::default());
        let size = vec2(1120.0, 760.0);
        let mut window = Window { ctx, app, size };
        let steps = [
            ("Najít fakturu", Step::Done),
            ("Zjistit datum", Step::Unverified),
            ("Přejmenovat soubor", Step::Failed("je otevřený".into())),
            ("Uklidit složku", Step::Running),
            ("Otevřít složku", Step::Waiting),
        ];
        const ALL: [&str; 5] = ["Začít", "Zahodit", "Zastavit", "Pokračovat", "Ukončit"];
        let mut sent = |window: &mut Window, button: &str| {
            window.click(button);
            match inputs.try_recv() {
                Ok(Input::Plan(order)) => order,
                _ => panic!("„{button}“ nic neposlalo"),
            }
        };

        // Nabídka přijde i do prázdného rozhovoru a nesmí ji schovat uvítání.
        feed.set_plan(Some(a_plan(
            PlanPhase::Offered,
            &[("Najít fakturu", Step::Waiting)],
        )));
        let buttons = |window: &mut Window| {
            let seen = window.texts();
            ALL.into_iter()
                .filter(|b| seen.iter().any(|(t, _)| t == b))
                .collect::<Vec<_>>()
        };
        assert!(window.sees("Najít fakturu"));
        assert_eq!(buttons(&mut window), ["Začít", "Zahodit"]);
        assert!(matches!(sent(&mut window, "Začít"), PlanOrder::Start(7)));
        assert!(matches!(sent(&mut window, "Zahodit"), PlanOrder::End(7)));

        // Řádek práce téhož úkolu by byl vidět podruhé.
        let work = |id, label: &str| Work {
            id,
            label: label.into(),
            progress: String::new(),
            seconds: 5,
        };
        feed.works(vec![work(3, "Úkol: najdi fakturu"), work(4, "Kreslím")]);
        feed.set_plan(Some(a_plan(PlanPhase::Running, &steps)));
        assert!(!window.sees("Úkol: najdi fakturu"));
        assert!(window.sees("Kreslím"));
        for (step, state) in [
            ("Najít fakturu", "hotovo"),
            ("Zjistit datum", "neověřeno"),
            ("Přejmenovat soubor", "nepovedlo se: je otevřený"),
            ("Uklidit složku", "probíhá"),
        ] {
            let seen = window.texts();
            let row = seen.iter().find(|(t, _)| t.contains(step)).unwrap();
            assert!(row.0.contains(state), "{row:?}");
        }
        feed.works(vec![work(3, "Úkol: najdi fakturu")]);
        assert_eq!(buttons(&mut window), ["Zastavit"]);
        assert!(matches!(sent(&mut window, "Zastavit"), PlanOrder::End(7)));

        let mut paused = a_plan(PlanPhase::Paused, &steps);
        paused.note = "Úkol čeká na vaši odpověď.".into();
        feed.set_plan(Some(paused));
        assert!(window.sees("Úkol čeká na vaši odpověď."));
        // Pozastavený krok neběží.
        assert!(!window.sees("probíhá"));
        assert_eq!(buttons(&mut window), ["Pokračovat", "Ukončit"]);
        assert!(matches!(sent(&mut window, "Pokračovat"), PlanOrder::Go(7)));
        assert!(matches!(sent(&mut window, "Ukončit"), PlanOrder::End(7)));

        feed.set_plan(None);
        feed.works(Vec::new());
        assert!(buttons(&mut window).is_empty());
    }

    /// Ani nejdelší plán s otázkou nevytlačí z nejmenšího okna tlačítka a pole na psaní.
    #[test]
    fn long_plan_leaves_room_for_typing() {
        let (parts, _inputs) = fake_parts("okno-dlouhy-ukol");
        let feed = parts.feed.clone();
        let ctx = egui::Context::default();
        dress(&ctx);
        let app = App::new(parts, Arc::default());
        let size = vec2(720.0, 460.0);
        let mut window = Window { ctx, app, size };
        let names: Vec<String> = (1..=10)
            .map(|i| format!("Krok {i} s popisem, který se na jeden řádek okna nevejde celý, takže pokračuje na dalším"))
            .collect();
        let mut steps: Vec<_> = names.iter().map(|n| (n.as_str(), Step::Done)).collect();
        steps[8].1 = Step::Running;
        steps[9].1 = Step::Waiting;
        let mut plan = a_plan(PlanPhase::Paused, &steps);
        plan.note = "Úkol jsem pozastavila. Řekněte „pokračuj“, nebo „ukonči úkol“.".into();
        feed.set_plan(Some(plan));
        for text in ["Pokračovat", "Ukončit", "Úkol jsem", "Napište Luně"] {
            assert!(window.sees(text), "{text}: {:?}", window.texts());
        }
        // Posune se ke kroku, který je na řadě.
        assert!(window.sees("Krok 9 "));
        assert!(!window.sees("Krok 1 "));
        let detail = "řádek souboru\n".repeat(100);
        feed.ask("Mám to zapsat?", Some(&detail), true, false);
        feed.set_plan(Some(a_plan(PlanPhase::Running, &steps)));
        for text in ["Zastavit", "Krok 9 ", "Mám to", "Souhlasím", "Napište Luně"] {
            assert!(window.sees(text), "{text}: {:?}", window.texts());
        }
    }

    /// Otázka mluví řečí věty, tlačítka u ní řečí aplikace. Klik znamená totéž v obou.
    #[test]
    fn frame_and_content_keep_their_own_language() {
        let (parts, mut inputs) = fake_parts("okno-dve-reci");
        let feed = parts.feed.clone();
        let ctx = egui::Context::default();
        dress(&ctx);
        let app = App::new(parts, Arc::default());
        let size = vec2(720.0, 460.0);
        let mut window = Window { ctx, app, size };
        let cases = [
            (
                Lang::En,
                "Mám smazat koš?",
                ["I agree", "I agree, and don't ask again", "No"],
                "or answer out loud",
                ["Start", "Discard"],
                ["Stop", "in progress", "done"],
                ["Continue", "End", "failed: je otevřený"],
            ),
            (
                Lang::Cs,
                "Should I delete koš?",
                ["Souhlasím", "Souhlasím a už se neptej", "Ne"],
                "nebo odpovězte hlasem",
                ["Začít", "Zahodit"],
                ["Zastavit", "probíhá", "hotovo"],
                ["Pokračovat", "Ukončit", "nepovedlo se: je otevřený"],
            ),
        ];
        for (lang, text, buttons, aloud, offered, running, paused) in cases {
            speak(&window.app, lang);
            for (button, wanted) in
                buttons
                    .iter()
                    .zip([(true, false), (true, true), (false, false)])
            {
                feed.ask(text, None, true, false);
                let id = feed.question().unwrap().id;
                assert!(
                    window.sees(text) && window.sees(aloud),
                    "{:?}",
                    window.texts()
                );
                window.click(button);
                let Ok(Input::Answer {
                    question,
                    yes,
                    lasting,
                }) = inputs.try_recv()
                else {
                    panic!("„{button}“ neodpovědělo");
                };
                assert_eq!((question, (yes, lasting)), (id, wanted), "{button}");
            }
            // V nejužším okně se vejde otázka i prázdná obrazovka.
            feed.ask(text, None, true, false);
            assert_eq!(misfits(&mut window.app, &window.ctx, size, &[]), [""; 0]);
            feed.settled();
            assert_eq!(misfits(&mut window.app, &window.ctx, size, &[]), [""; 0]);

            let steps = [
                ("Najít fakturu", Step::Done),
                ("Otevřít složku", Step::Failed("je otevřený".into())),
                ("Uklidit složku", Step::Running),
            ];
            for (phase, texts) in [
                (PlanPhase::Offered, &offered[..]),
                (PlanPhase::Running, &running),
                (PlanPhase::Paused, &paused),
            ] {
                feed.set_plan(Some(a_plan(phase, &steps)));
                for text in texts {
                    assert!(window.sees(text), "{text}: {:?}", window.texts());
                }
                assert!(window.sees("Najít fakturu"));
                assert_eq!(misfits(&mut window.app, &window.ctx, size, &[]), [""; 0]);
            }
            window.click(paused[0]);
            assert!(matches!(
                inputs.try_recv(),
                Ok(Input::Plan(PlanOrder::Go(7)))
            ));
            feed.set_plan(None);
        }
    }

    /// Po „začni znovu“ je obrazovka prázdná, ať to Luna řekla kteroukoli řečí.
    #[test]
    fn new_conversation_is_empty_in_both_languages() {
        for (lang, said, hint) in [
            (Lang::En, "Začínáme znovu.", "What can you do?"),
            (Lang::En, "Starting over.", "What can you do?"),
            (Lang::Cs, "Začínáme znovu.", "Co umíš?"),
            (Lang::Cs, "Starting over.", "Co umíš?"),
        ] {
            let (parts, mut inputs) = fake_parts("okno-znovu");
            parts.feed.answer(said, false, false);
            let ctx = egui::Context::default();
            dress(&ctx);
            let app = App::new(parts, Arc::default());
            speak(&app, lang);
            let size = vec2(1120.0, 760.0);
            let mut window = Window { ctx, app, size };
            assert!(!window.sees(said), "{lang:?} {said}");
            window.click(hint);
            assert!(matches!(inputs.try_recv(), Ok(Input::Line(t)) if t == hint));
        }
    }
}
