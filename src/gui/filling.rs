//! Krátký formulář v rozhovoru: pole podle druhu, „Hotovo“ a „Zrušit“.

use eframe::egui::{Id, Modifiers, Popup};

use super::*;
use crate::{
    assistant::FormInput,
    form::{Form, Kind as Fill, Value},
};

/// Šířka sloupce s názvy polí a místa pro rozpoznaný čas.
const NAMES: f32 = 150.0;
const TIME: f32 = 140.0;
/// Jeden řádek formuláře je vidět vždycky.
const ROW: f32 = 40.0;

/// Co uživatel v otevřeném formuláři rozepsal a formulář to ještě nemá.
#[derive(Default)]
pub struct Filling {
    /// [`Form::id`], kterému rozepsané patří.
    id: u64,
    texts: HashMap<String, String>,
    /// Co v rozepsaném poli formulář měl. Když se to změní, platí formulář.
    before: HashMap<String, String>,
    /// Co z rozepsaného už je poslané, ať to kliknutí na „Hotovo“ nepošle podruhé.
    sent: HashMap<String, String>,
    /// Poslední pole, Enter v něm odesílá.
    last: Option<Id>,
}

/// Jak možnost poslat, aby ji formulář poznal. Názvy lišící se jen znaménkem rozliší pořadí.
fn choice_text(form: &Form, key: &str, at: usize, name: &str, now: Now) -> String {
    let fits = |raw: &String| {
        let mut form = form.clone();
        let set = form.set(key, raw, now).is_ok();
        let field = form.fields.iter().find(|f| f.key == key);
        set && field.is_some_and(|f| f.value == Some(Value::Choice(at)))
    };
    let ways = [name.to_string(), (at + 1).to_string()];
    ways.into_iter().find(fits).unwrap_or_else(|| name.into())
}

/// Čas z [`Form::shown`] v jazyce okna.
fn time_words(shown: &str) -> String {
    if reply::current() == Lang::Cs {
        return shown.into();
    }
    // jen česky: podoba z formuláře
    const WORDS: [(&str, &str); 6] = [
        ("od ", "from "),
        (" do ", " to "),
        (" v ", " at "),
        (" ráno", " in the morning"),
        (" na ", " for "),
        (" minut", " minutes"),
    ];
    let english = |said: String, (cs, en): (&str, &str)| said.replace(cs, en);
    WORDS.into_iter().fold(shown.into(), english)
}

/// Totéž do pole, které uživatel může upravit: jen podoba, kterou formulář přečte zpátky.
fn written_time(form: &Form, key: &str, now: Now) -> String {
    let shown = form.shown(key);
    let words = time_words(&shown);
    let mut mine = form.clone();
    let fits = mine.set(key, &words, now).is_ok() && mine.shown(key) == shown;
    if fits { words } else { shown }
}

impl App {
    /// Otevřený formulář. `note` je hláška, proč ho ještě nejde odeslat.
    pub fn filling(&mut self, ui: &mut Ui, form: &Form, note: &str) {
        if self.filling.id != form.id {
            self.filling = Filling {
                id: form.id,
                ..Filling::default()
            };
        }
        let last = self.filling.last;
        // Dřív než pole: přepínač a výběr by si Enter vzaly jako kliknutí.
        let mut submit = last.is_some_and(|id| ui.memory(|m| m.has_focus(id)))
            && !Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut close = false;
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, WARN))
            .corner_radius(14)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&form.title).strong());
                ui.add_space(2.0);
                // S otázkou nebo plánem musí zbýt místo i na ně a na psaní.
                let alone =
                    self.parts.feed.question().is_none() && self.parts.feed.plan().is_none();
                let share = if alone { 0.35 } else { 0.12 };
                let height = (ui.ctx().content_rect().height() * share).min(260.0);
                let mut refused = None;
                ui.scope(|ui| {
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                    ScrollArea::vertical()
                        .id_salt(("formular", form.id))
                        .max_height(height)
                        .min_scrolled_height(ROW)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for at in 0..form.fields.len() {
                                let wrong = self.field(ui, form, at);
                                refused = refused.take().or(wrong);
                            }
                        });
                });
                let note = match note {
                    "" => refused.unwrap_or_default(),
                    note => note.into(),
                };
                if !note.is_empty() {
                    ui.label(RichText::new(note).color(WARN));
                }
                ui.horizontal_wrapped(|ui| {
                    let done = Button::new(RichText::new(Text("Hotovo", "Done").now()).color(BACK))
                        .fill(TEXT);
                    submit |= ui.add(done).clicked();
                    close = ui.button(Text("Zrušit", "Cancel").now()).clicked();
                    let text = Text(
                        "Hesla ani čísla karet sem nepište.",
                        "Don't put passwords or card numbers here.",
                    )
                    .now();
                    ui.add(Label::new(RichText::new(text).small().color(DIM)).extend());
                });
            });
        ui.add_space(8.0);
        if close {
            self.parts.send(Input::Form(FormInput::Close(form.id)));
        } else if submit {
            self.submit(form);
        }
    }

    /// Jedno pole. Vrátí, proč formulář nevezme text, který v něm uživatel nechal.
    fn field(&mut self, ui: &mut Ui, form: &Form, at: usize) -> Option<String> {
        let field = &form.fields[at];
        let (key, now) = (&field.key, Now::local());
        let id = Id::unique(("pole-formulare", form.id, key));
        let name = match field.required {
            true => say!("{} (povinné)", "{} (required)", field.name),
            false => field.name.clone(),
        };
        let draft = self.filling.texts.get(key).cloned();
        // Formulář, jak bude vypadat, až rozepsané převezme.
        let mut mine = form.clone();
        let refused = draft.as_ref().and_then(|d| mine.set(key, d, now).err());
        let known = mine.shown(key);
        let mut text = draft.clone().unwrap_or_else(|| match &field.kind {
            Fill::When => written_time(form, key, now),
            _ => known.clone(),
        });
        let mut chosen = None;
        let row = ui.horizontal_top(|ui| {
            let label = ui.vertical(|ui| {
                ui.set_width(NAMES);
                ui.add_space(5.0);
                ui.add(Label::new(&name).wrap()).id
            });
            let response = match &field.kind {
                Fill::Text | Fill::Number => ui.add(
                    TextEdit::singleline(&mut text)
                        .id(id)
                        .desired_width(f32::INFINITY),
                ),
                Fill::When => {
                    // V nejužším okně by vedle času na pole nezbylo místo, čas je proto pod ním.
                    let narrow = ui.available_width() < 2.0 * TIME;
                    let taken = if narrow {
                        0.0
                    } else {
                        TIME + ui.spacing().item_spacing.x
                    };
                    let width = ui.available_width() - taken;
                    let hint = Text("třeba v pátek v deset", "e.g. Friday at ten").now();
                    let mut both = |ui: &mut Ui| {
                        let line = TextEdit::singleline(&mut text).id(id);
                        let line = line.hint_text(hint).desired_width(width);
                        let response = ui.add(line);
                        // Srovnává se to, co by bylo vidět: anglický čas je v poli přeložený.
                        if refused.is_none() && time_words(&known) != text {
                            ui.vertical(|ui| {
                                ui.add_space(if narrow { 0.0 } else { 7.0 });
                                let known = RichText::new(time_words(&known)).small().color(DIM);
                                ui.add(Label::new(known).wrap());
                            });
                        }
                        response
                    };
                    match narrow {
                        true => ui.vertical(both).inner,
                        false => both(ui),
                    }
                }
                Fill::Choice(options) => {
                    let value = mine.fields[at].value.as_ref();
                    let before = match value {
                        Some(Value::Choice(n)) => Some(*n),
                        _ => None,
                    };
                    let mut now_chosen = before;
                    let none = (!field.required).then(|| (say!("Nevybráno", "Not chosen"), None));
                    let named = options.iter().cloned().zip((0..).map(Some));
                    let shown = match before {
                        Some(_) => known.as_str(),
                        None => Text("Vyberte", "Choose").now(),
                    };
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    let response = pick(
                        ui,
                        key,
                        shown,
                        none.into_iter().chain(named),
                        &mut now_chosen,
                    );
                    if now_chosen != before {
                        chosen = Some(now_chosen.map_or_else(String::new, |n| {
                            choice_text(form, key, n, &options[n], now)
                        }));
                    }
                    response
                }
                Fill::YesNo => {
                    let mut on = mine.fields[at].value == Some(Value::Yes(true));
                    ui.horizontal(|ui| {
                        let response = switch(ui, &mut on, &name);
                        if response.changed() {
                            chosen = Some(if on { "ano" } else { "ne" }.into());
                        }
                        // Vypnutý přepínač sám neřekne, jestli už je to odpověď.
                        let state = match known.as_str() {
                            "" => Text("nevyplněno", "not filled in").now(),
                            "ano" => Text("ano", "yes").now(),
                            "ne" => Text("ne", "no").now(),
                            known => known,
                        };
                        ui.label(RichText::new(state).color(DIM));
                        response
                    })
                    .inner
                }
            };
            response.labelled_by(label.inner)
        });
        let response = row.inner;
        if response.gained_focus() {
            row.response.scroll_to_me(None);
        }
        if at + 1 == form.fields.len() {
            self.filling.last = Some(response.id);
        }
        let shown = form.shown(key);
        if let Some(raw) = chosen {
            self.filling.texts.insert(key.clone(), raw);
            self.hand_over(form, key);
        } else if response.changed() {
            self.filling.texts.insert(key.clone(), text);
            self.filling.before.entry(key.clone()).or_insert(shown);
        } else if response.lost_focus() {
            self.hand_over(form, key);
        } else if draft.is_some()
            && self.filling.before.get(key) != Some(&shown)
            // Po Enteru pole zůstává vybrané; co už odešlo, platnost formuláře nepřebije.
            && (!response.has_focus() || self.filling.sent.get(key) == draft.as_ref())
        {
            self.forget(key);
            ui.ctx().request_repaint();
            return None;
        }
        refused
            .filter(|_| !response.has_focus())
            .map(|e| format!("{e:#}"))
    }

    fn forget(&mut self, key: &str) {
        self.filling.texts.remove(key);
        self.filling.before.remove(key);
        self.filling.sent.remove(key);
    }

    /// Pošle rozepsané pole. Vrátí, jestli ho formulář vezme.
    fn hand_over(&mut self, form: &Form, key: &str) -> bool {
        let Some(raw) = self.filling.texts.get(key).cloned() else {
            return true;
        };
        let shown = form.shown(key);
        let mut mine = form.clone();
        let taken = mine.set(key, &raw, Now::local()).is_ok();
        // Jiný text na cestě může formulář ještě změnit, i když teď ukazuje totéž.
        let settled = self.filling.sent.get(key).is_none_or(|s| *s == raw);
        if taken && settled && mine.shown(key) == shown {
            self.forget(key);
            return true;
        }
        // V okně text zůstane, dokud ho formulář nepřevezme.
        let before = self.filling.before.insert(key.into(), shown.clone());
        let sent = self.filling.sent.insert(key.into(), raw.clone());
        if taken && before == Some(shown) && sent.as_ref() == Some(&raw) {
            return true;
        }
        self.parts.send(Input::Form(FormInput::Set {
            id: form.id,
            key: key.into(),
            raw,
        }));
        taken
    }

    /// Nejdřív rozepsaná pole, pak odeslání. Odmítnutý text odeslání zastaví, jinak by se
    /// místo něj poslal údaj, který v poli byl předtím.
    fn submit(&mut self, form: &Form) {
        let mut fits = true;
        for field in &form.fields {
            fits &= self.hand_over(form, &field.key);
        }
        if fits {
            self.parts.send(Input::Form(FormInput::Submit(form.id)));
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::{Node, NodeId, TreeUpdate};
    use tokio::sync::mpsc;

    use super::super::tests::{fake_parts, misfits, speak};
    use super::*;
    use crate::form::{Field, Value};

    const FIELDS: [&str; 5] = [
        "Název (povinné)",
        "Počet",
        "Kdy (povinné)",
        "Priorita",
        "Celý den",
    ];

    /// Okno bez obrazovky a s ním to, co s údaji dělá asistent.
    struct Window {
        ctx: egui::Context,
        app: App,
        size: egui::Vec2,
        inputs: mpsc::UnboundedReceiver<Input>,
        feed: Feed,
        form: Form,
        sent: Vec<String>,
        tree: Option<TreeUpdate>,
    }

    impl Window {
        fn open(name: &str, size: egui::Vec2, form: Form) -> Self {
            let (parts, inputs) = fake_parts(name);
            let feed = parts.feed.clone();
            let ctx = egui::Context::default();
            dress(&ctx);
            ctx.enable_accesskit();
            feed.set_form(Some((form.clone(), String::new())));
            let mut window = Self {
                ctx,
                app: App::new(parts, Arc::default()),
                size,
                inputs,
                feed,
                form,
                sent: Vec::new(),
                tree: None,
            };
            window.settle();
            window
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<String> {
            fn look(shape: &egui::Shape, clip: egui::Rect, all: &mut Vec<String>) {
                match shape {
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| look(s, clip, all)),
                    egui::Shape::Text(t) if clip.contains(t.pos + t.galley.size() / 2.0) => {
                        all.push(t.galley.text().into());
                    }
                    _ => {}
                }
            }
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, self.size);
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| app.whole(ui));
            out.textures_delta.clear();
            self.tree = out.platform_output.accesskit_update.take();
            let mut all = Vec::new();
            for shape in &out.shapes {
                look(&shape.shape, shape.clip_rect.intersect(screen), &mut all);
            }
            self.assist();
            all
        }

        /// Zapíše, co okno poslalo, a formulář podle toho změní jako asistent.
        fn assist(&mut self) {
            while let Ok(input) = self.inputs.try_recv() {
                let Input::Form(input) = input else {
                    panic!("okno poslalo něco jiného než formulář");
                };
                match input {
                    FormInput::Set { id, key, raw } => {
                        assert_eq!(id, self.form.id);
                        let note = match self.form.set(&key, &raw, Now::local()) {
                            Ok(()) => String::new(),
                            Err(e) => format!("{e:#}"),
                        };
                        self.feed.set_form(Some((self.form.clone(), note)));
                        self.sent.push(format!("{key}={raw}"));
                    }
                    FormInput::Submit(id) => {
                        assert_eq!(id, self.form.id);
                        self.sent.push("hotovo".into());
                    }
                    FormInput::Close(id) => {
                        assert_eq!(id, self.form.id);
                        self.sent.push("zrušit".into());
                    }
                }
            }
        }

        fn settle(&mut self) -> Vec<String> {
            for _ in 0..4 {
                self.frame(Vec::new());
            }
            self.frame(Vec::new())
        }

        fn sees(&mut self, text: &str) -> bool {
            self.settle().iter().any(|t| t.contains(text))
        }

        fn node(&self, id: NodeId) -> Option<&Node> {
            let tree = self.tree.as_ref()?;
            tree.nodes.iter().find(|(i, _)| *i == id).map(|(_, n)| n)
        }

        /// Název, jak ho přečte čtečka.
        fn name(&self, node: &Node) -> String {
            let by = node.labelled_by().iter().filter_map(|id| self.node(*id));
            let label = by.filter_map(|n| n.value().or(n.label())).next();
            label.or(node.label()).unwrap_or_default().into()
        }

        fn focused(&self) -> String {
            let focus = self.tree.as_ref().unwrap().focus;
            self.node(focus).map_or(String::new(), |n| self.name(n))
        }

        fn click(&mut self, name: &str) {
            self.settle();
            let tree = self.tree.as_ref().unwrap();
            let acts = |n: &Node| n.role() != Role::Label && self.name(n) == name;
            let node = tree.nodes.iter().find(|(_, n)| acts(n));
            let area = node.unwrap_or_else(|| panic!("{name} tu není")).1.bounds();
            let area = area.unwrap();
            let at = egui::pos2(
                (area.x0 + area.x1) as f32 / 2.0,
                (area.y0 + area.y1) as f32 / 2.0,
            );
            self.frame(vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            self.settle();
        }

        fn press(&mut self, key: Key) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            self.settle();
        }

        fn write(&mut self, text: &str) {
            self.frame(vec![egui::Event::Text(text.into())]);
        }

        /// Uživatel údaj řekl.
        fn hears(&mut self, key: &str, raw: &str) {
            self.form.set(key, raw, Now::local()).unwrap();
            self.feed.set_form(Some((self.form.clone(), String::new())));
        }

        fn sent(&mut self) -> Vec<String> {
            std::mem::take(&mut self.sent)
        }
    }

    fn field(key: &str, name: &str, kind: Fill, required: bool) -> Field {
        Field {
            key: key.into(),
            name: name.into(),
            kind,
            required,
            value: None,
        }
    }

    fn form() -> Form {
        let options = ["nízká", "vysoká"].map(String::from).to_vec();
        let fields = vec![
            field("nazev", "Název", Fill::Text, true),
            field("pocet", "Počet", Fill::Number, false),
            field("kdy", "Kdy", Fill::When, true),
            field("priorita", "Priorita", Fill::Choice(options), false),
            field("cely", "Celý den", Fill::YesNo, false),
        ];
        Form::new("Nová událost", fields).unwrap()
    }

    #[test]
    fn form_is_filled_in_the_window() {
        let mut window = Window::open("okno-formular", vec2(1120.0, 760.0), form());
        assert!(window.sees("Nová událost"));
        assert!(window.sees("Hesla ani čísla karet sem nepište."));

        // Tab jde po polích shora dolů a čtečka každé pojmenuje.
        window.click(FIELDS[0]);
        let mut order = vec![window.focused()];
        for _ in 1..FIELDS.len() {
            window.press(Key::Tab);
            order.push(window.focused());
        }
        assert_eq!(order, FIELDS);
        assert!(window.sent().is_empty(), "nic se nezměnilo");

        // Pole se pošle, až když ho uživatel opustí. Hlas rozepsané nepřepíše, jiné vyplní.
        window.click(FIELDS[0]);
        window.write("Porada");
        window.hears("nazev", "Oběd");
        window.hears("pocet", "3");
        let seen = window.settle();
        assert!(seen.iter().any(|t| t == "Porada"), "{seen:?}");
        assert!(seen.iter().any(|t| t == "3"), "{seen:?}");
        assert!(window.sent().is_empty());
        window.press(Key::Tab);
        assert_eq!(window.sent(), ["nazev=Porada"]);
        assert_eq!(window.form.shown("nazev"), "Porada");
        // Do opuštěného pole hlas zase smí.
        window.hears("nazev", "Večeře");
        assert!(window.sees("Večeře"));

        // Chybějící údaj hlásí asistent, okno hlášku jen ukáže.
        let missing = "Ještě chybí: Kdy.";
        window
            .feed
            .set_form(Some((window.form.clone(), missing.into())));
        assert!(window.sees(missing));

        // Rozpoznaný čas stojí vedle pole už při psaní.
        window.click(FIELDS[2]);
        window.write("1. 5. 2090 v deset ráno");
        assert!(window.sees("1. 5. 2090 v 10:00"));
        window.click(FIELDS[4]);
        assert_eq!(window.sent(), ["kdy=1. 5. 2090 v deset ráno", "cely=ano"]);
        window.click(FIELDS[4]);
        assert_eq!(window.sent(), ["cely=ne"]);

        window.click(FIELDS[3]);
        window.click("vysoká");
        assert_eq!(window.sent(), ["priorita=vysoká"]);
        assert!(window.sees("vysoká"));

        window.click(FIELDS[1]);
        window.write("0");
        window.click("Hotovo");
        assert_eq!(window.sent(), ["pocet=30", "hotovo"]);
        window.click("Zrušit");
        assert_eq!(window.sent(), ["zrušit"]);
        window.feed.set_form(None);
        assert!(!window.sees("Nová událost"));
    }

    /// Enter v posledním poli odešle i to, co je v něm rozepsané, v jiném poli ne.
    #[test]
    fn enter_in_the_last_field_submits() {
        let fields = vec![
            field("co", "Co", Fill::Text, true),
            field("kdy", "Kdy", Fill::When, true),
        ];
        let form = Form::new("Připomínka", fields).unwrap();
        let mut window = Window::open("okno-formular-enter", vec2(1120.0, 760.0), form);
        window.click("Co (povinné)");
        window.write("zubař");
        window.press(Key::Enter);
        assert_eq!(window.sent(), ["co=zubař"]);
        window.click("Kdy (povinné)");
        window.write("1. 5. 2090");
        window.press(Key::Enter);
        assert_eq!(window.sent(), ["kdy=1. 5. 2090", "hotovo"]);

        // I na přepínači: Enter odesílá, mezerník přepíná.
        let mut window = Window::open("okno-formular-prepinac", vec2(1120.0, 760.0), self::form());
        window.click(FIELDS[0]);
        for _ in 1..FIELDS.len() {
            window.press(Key::Tab);
        }
        window.press(Key::Enter);
        assert_eq!(window.sent(), ["hotovo"]);
        window.press(Key::Space);
        assert_eq!(window.sent(), ["cely=ano"]);
    }

    /// Enter v posledním poli ho nechá v něm; co uživatel pak řekne, rozepsané nepřepíše.
    #[test]
    fn spoken_value_beats_text_already_sent() {
        let fields = vec![
            field("co", "Co", Fill::Text, true),
            field("kdy", "Kdy", Fill::When, true),
        ];
        let form = Form::new("Připomínka", fields).unwrap();
        let mut window = Window::open("okno-formular-po-enteru", vec2(1120.0, 760.0), form);
        window.click("Kdy (povinné)");
        window.write("1. 5. 2090");
        window.press(Key::Enter);
        assert_eq!(window.sent(), ["kdy=1. 5. 2090", "hotovo"]);
        window.hears("kdy", "2. 5. 2090");
        assert!(window.sees("2. 5. 2090"));
        window.press(Key::Tab);
        window.click("Co (povinné)");
        assert_eq!(window.sent(), Vec::<String>::new());
        assert!(window.sees("2. 5. 2090"));
        assert!(!window.sees("1. 5. 2090"));
    }

    /// Starý údaj by se jinak odeslal místo toho, co uživatel vidí v poli.
    #[test]
    fn refused_text_is_not_submitted() {
        let mut form = form();
        form.set("nazev", "Porada", Now::local()).unwrap();
        form.set("kdy", "1. 5. 2090", Now::local()).unwrap();
        let mut window = Window::open("okno-formular-odmitnute", vec2(1120.0, 760.0), form);
        window.click(FIELDS[2]);
        window.write(" blbost");
        window.click("Hotovo");
        let sent = window.sent();
        assert!(!sent.contains(&"hotovo".into()), "{sent:?}");
        // Hláška zůstane, i když se mezitím správně vyplní jiné pole.
        assert!(window.sees("Tomu času nerozumím."));
        window.click(FIELDS[4]);
        assert!(window.sees("Tomu času nerozumím."));
        // Řečený čas nahradí i odmítnutý text.
        window.hears("kdy", "2. 5. 2090");
        assert!(window.sees("2. 5. 2090"));
        assert!(!window.sees("Tomu času nerozumím."));
        window.sent();
        window.click("Hotovo");
        assert_eq!(window.sent(), ["hotovo"]);
    }

    /// Názvy možností píše i cizí program a mohou se lišit jen znaménkem.
    #[test]
    fn similar_choices_are_told_apart() {
        let options = ["C", "C++", "C#"].map(String::from).to_vec();
        let fields = vec![field("jazyk", "Jazyk", Fill::Choice(options), false)];
        let form = Form::new("Projekt", fields).unwrap();
        let mut window = Window::open("okno-formular-vyber", vec2(1120.0, 760.0), form);
        window.click("Jazyk");
        window.click("C++");
        assert_eq!(window.form.fields[0].value, Some(Value::Choice(1)));
        assert!(window.sees("C++"));
        window.click("Jazyk");
        window.click("Nevybráno");
        assert_eq!(window.form.fields[0].value, None);
    }

    /// Ani nejdelší formulář s plánem nevytlačí z nejmenšího okna tlačítka a pole na psaní.
    #[test]
    fn long_form_leaves_room_for_typing() {
        let fields = (1..=6).map(|i| {
            let name = format!("Údaj {i} s názvem, který se na jeden řádek nevejde");
            field(&format!("u{i}"), &name, Fill::When, true)
        });
        let form = Form::new("Dlouhý formulář", fields.collect()).unwrap();
        let mut window = Window::open("okno-formular-dlouhy", vec2(720.0, 460.0), form);
        let plan = crate::feed::Plan {
            id: 7,
            work: 3,
            steps: (1..=9)
                .map(|i| (format!("Krok {i}"), crate::plan::State::Waiting))
                .collect(),
            phase: crate::feed::PlanPhase::Running,
            note: String::new(),
        };
        window.feed.set_plan(Some(plan));
        let missing = "Ještě chybí: Údaj 1.";
        window
            .feed
            .set_form(Some((window.form.clone(), missing.into())));
        for text in [
            "Dlouhý formulář",
            "Údaj 1",
            missing,
            "Hotovo",
            "Zrušit",
            "Napište Luně",
            // Spodní řádek pole na psaní.
            "Řekněte „Luno“",
        ] {
            assert!(window.sees(text), "{text}: {:?}", window.settle());
        }
        // Pole, na které dojde Tab, se posune do okna.
        window.click("Údaj 1 s názvem, který se na jeden řádek nevejde (povinné)");
        for _ in 0..5 {
            window.press(Key::Tab);
        }
        assert!(window.sees("Údaj 6"));
    }

    /// Nápověda u času je příklad, který formulář opravdu vezme.
    #[test]
    fn english_form_accepts_its_own_hint() {
        let mut window = Window::open("okno-formular-anglicky", vec2(1120.0, 760.0), form());
        speak(&window.app, Lang::En);
        let seen = window.settle();
        for text in [
            "Nová událost",
            "Název (required)",
            "Choose",
            "not filled in",
            "Done",
            "Cancel",
        ] {
            assert!(seen.iter().any(|t| t == text), "{text}: {seen:?}");
        }
        for lang in [Lang::En, Lang::Cs] {
            speak(&window.app, lang);
            let found = misfits(&mut window.app, &window.ctx, vec2(720.0, 460.0), &[]);
            assert_eq!(found, [""; 0], "{lang:?}");
        }
        speak(&window.app, Lang::En);
        window.settle();
        let hint = seen.iter().find(|t| t.starts_with("e.g. ")).unwrap();
        assert_eq!(hint, "e.g. Friday at ten");
        let example = hint.trim_start_matches("e.g. ").to_string();
        window.click("Kdy (required)");
        window.write(&example);
        window.press(Key::Tab);
        assert_eq!(window.sent(), [format!("kdy={example}")]);
        let Some(Value::When { at, timed, .. }) = window.form.fields[2].value else {
            panic!("{:?}", window.form.fields[2]);
        };
        let at = Now::from_stamp(at);
        assert_eq!((at.weekday, at.hour, timed), (5, 10, true));
        // Převzatý čas je nakreslený jen v poli, ne ještě jednou vedle.
        let seen = window.settle();
        let drawn = seen.iter().filter(|t| t.contains(" at 10:00")).count();
        assert_eq!(drawn, 1, "{seen:?}");
        // Přepínač posílá údaj, ne text okna.
        for (sent, shown) in [("cely=ano", "yes"), ("cely=ne", "no")] {
            window.click("Celý den");
            assert_eq!(window.sent(), [sent]);
            assert!(window.settle().iter().any(|t| t == shown), "{shown}");
        }
    }
}
