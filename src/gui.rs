//! Okno Luny: rozhovor s psaním, nastavení, paměť a přehled. Otevírá se z ikony u hodin.
//!
//! Vznikne až při prvním otevření. Křížek ho jen schová, Luna běží dál.

mod filling;
mod planning;
pub(crate) mod talk;
mod toolbox;
pub mod wizard;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align, Button, Color32, ComboBox, CornerRadius, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Grid, Key, Label, Layout, Margin, Panel, ProgressBar, RichText, Role,
    ScrollArea, Sense, Slider, Stroke, TextEdit, Theme, Ui, ViewportCommand, WidgetInfo,
    text::{LayoutJob, TextFormat},
    vec2,
};
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::{
    assistant::Input,
    autostart,
    clock::Now,
    feed::{Entry, Feed, Kind, Question},
    games::Games,
    handoffs::{self, Advice},
    hud::{Hud, State},
    icons::{self, Icon},
    keys::key_name,
    markdown::{self, Block, Span},
    pace::seconds,
    phone::Server,
    problem,
    proton::Progress,
    reflection::{self, Report},
    reply::{self, Lang, Text},
    router::{Phase, Router},
    say,
    settings::{Corner, Settings, Store, Style, WINDOWS_VOICE},
    spending::{Spending, decimal},
    tools::Tools,
    tuning::{Heard, Mine, Tuning},
    tunnel::State as Tunnel,
    voiceprint::{self, Reading, Whose},
    wake::Ear,
    when::{self, Repeat},
};

// Teplé neutrální tóny jako v aplikaci Claude, modrá patří měsíci na ikoně Luny.
const BACK: Color32 = Color32::from_rgb(38, 38, 36);
const SIDE: Color32 = Color32::from_rgb(31, 30, 29);
const CARD: Color32 = Color32::from_rgb(48, 48, 46);
const FIELD: Color32 = Color32::from_rgb(58, 57, 54);
const HOVER: Color32 = Color32::from_rgb(72, 71, 66);
const EDGE: Color32 = Color32::from_rgb(66, 65, 61);
const TEXT: Color32 = Color32::from_rgb(240, 238, 230);
const DIM: Color32 = Color32::from_rgb(168, 165, 155);
const ACCENT: Color32 = Color32::from_rgb(112, 190, 240);
const MINE: Color32 = Color32::from_rgb(20, 20, 19);
const WARN: Color32 = Color32::from_rgb(255, 180, 60);
const BAD: Color32 = Color32::from_rgb(255, 120, 120);

/// Jak často se za otevřeného okna kontroluje, co je nového.
const LOOK: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Talk,
    Settings,
    Memory,
    Overview,
    Plan,
}

/// Části programu, které okno ukazuje a ovládá.
#[derive(Clone)]
pub struct Parts {
    pub store: Store,
    pub spending: Spending,
    pub router: Router,
    pub games: Games,
    pub hud: Hud,
    pub phone: Server,
    pub tools: Arc<Tools>,
    pub feed: Feed,
    pub ear: Ear,
    /// Příkaz pro spouštění po přihlášení.
    pub startup: String,
}

impl Parts {
    fn send(&self, input: Input) {
        let _ = self.phone.inputs.send(input);
    }
}

#[derive(Default)]
struct Shared {
    /// Která záložka se má otevřít.
    wanted: Mutex<Option<Tab>>,
    ctx: Mutex<Option<egui::Context>>,
    started: Mutex<bool>,
    #[cfg(test)]
    view: Mutex<Option<planning::View>>,
    #[cfg(test)]
    past: Mutex<Option<usize>>,
    /// Co má být v hledání a jestli má být u rozhovoru otevřená nabídka.
    #[cfg(test)]
    query: Mutex<Option<String>>,
    #[cfg(test)]
    menu: Mutex<bool>,
    /// Při zkoušce okno nebere klávesnici.
    #[cfg(test)]
    quiet: bool,
}

#[derive(Clone)]
pub struct Window {
    pub parts: Parts,
    shared: Arc<Shared>,
}

impl Window {
    pub fn new(parts: Parts) -> Self {
        Self {
            parts,
            shared: Arc::default(),
        }
    }

    pub fn open(&self, tab: Tab) {
        *self.shared.wanted.lock().unwrap() = Some(tab);
        if !std::mem::replace(&mut *self.shared.started.lock().unwrap(), true) {
            let (parts, shared) = (self.parts.clone(), Arc::clone(&self.shared));
            let lang = parts.store.get().jazyk;
            // bez odpovědi: okno
            std::thread::spawn(move || {
                let hud = parts.hud.clone();
                if let Err(e) = run(parts, shared, options()) {
                    problem!("okno Luny: {e}"; "Luna's window: {e}");
                    let text = Text(
                        "Okno se nepodařilo otevřít",
                        "The window could not be opened",
                    );
                    hud.set(State::Error, reply::within(lang, || text.now()));
                }
            });
        } else if let Some(ctx) = &*self.shared.ctx.lock().unwrap() {
            ctx.request_repaint();
        }
    }
}

fn options() -> eframe::NativeOptions {
    let icon = egui::IconData {
        rgba: crate::hud::icon(64),
        width: 64,
        height: 64,
    };
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Luna")
            .with_icon(icon)
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([720.0, 460.0]),
        renderer: eframe::Renderer::Glow,
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        centered: true,
        ..Default::default()
    }
}

fn run(parts: Parts, shared: Arc<Shared>, options: eframe::NativeOptions) -> eframe::Result {
    eframe::run_native(
        "Luna",
        options,
        Box::new(|cc| {
            dress(&cc.egui_ctx);
            *shared.ctx.lock().unwrap() = Some(cc.egui_ctx.clone());
            Ok(Box::new(App::new(parts, shared)))
        }),
    )
}

/// Písmo z Windows a barvy podle ukazatele v rohu.
fn dress(ctx: &egui::Context) {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()); // stejně: složka Windows
    let mut fonts = FontDefinitions::default();
    let mut names = Vec::new();
    let mut load = |name: &str, names: &mut Vec<String>| {
        if let Ok(data) = std::fs::read(format!(r"{dir}\Fonts\{name}.ttf")) {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(data)));
            names.push(name.to_string());
        }
    };
    for name in ["segoeui", "seguisym", "arial"] {
        load(name, &mut names);
    }
    let (mut bold, mut code) = (Vec::new(), Vec::new());
    load("segoeuib", &mut bold);
    load("consola", &mut code);
    let mut serif = Vec::new();
    load("georgia", &mut serif);
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        list.splice(0..0, names.iter().cloned());
    }
    // Znak, který tučné nebo strojové písmo nemá, se vezme z běžného.
    for (family, own) in [
        (bold_font(), bold),
        (code_font(), code),
        (serif_font(), serif),
    ] {
        let rest = fonts.families[&FontFamily::Proportional].clone();
        fonts
            .families
            .insert(family, own.into_iter().chain(rest).collect());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|style| {
        for (kind, size) in [
            (egui::TextStyle::Body, 14.5),
            (egui::TextStyle::Button, 14.5),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 25.0),
        ] {
            let family = match kind {
                egui::TextStyle::Heading => serif_font(),
                _ => FontFamily::Proportional,
            };
            style.text_styles.insert(kind, FontId::new(size, family));
        }
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.slider_width = 170.0;
        style.spacing.combo_width = 200.0;
        let v = &mut style.visuals;
        v.panel_fill = BACK;
        v.window_fill = CARD;
        v.extreme_bg_color = FIELD;
        v.faint_bg_color = CARD;
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = Color32::from_rgb(52, 92, 122);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.override_text_color = Some(TEXT);
        v.weak_text_color = Some(DIM);
        for (w, fill, edge) in [
            (&mut v.widgets.noninteractive, CARD, EDGE),
            (&mut v.widgets.inactive, FIELD, EDGE),
            (&mut v.widgets.hovered, HOVER, ACCENT),
            (&mut v.widgets.active, HOVER, ACCENT),
            (&mut v.widgets.open, HOVER, EDGE),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, edge);
            w.corner_radius = CornerRadius::same(9);
        }
    });
}

/// Co se nečte při každém překreslení, protože to stojí disk nebo registr.
#[derive(Default)]
struct Slow {
    at: Option<Instant>,
    startup: bool,
    facts: Vec<String>,
    lessons: Vec<Report>,
}

/// Rozepsané údaje k Protonu. Do nastavení nepatří, tam by zůstaly nešifrované.
#[derive(Default)]
struct ProtonDraft {
    link: String,
    user: String,
    password: String,
    port: String,
}

struct App {
    parts: Parts,
    shared: Arc<Shared>,
    tab: Tab,
    text: String,
    past: talk::Past,
    /// Obrázky z rozhovoru připravené k zobrazení, podle čísla. Prázdný nejde přečíst.
    pictures: HashMap<usize, Option<egui::TextureHandle>>,
    /// Napsané věty, šipkou nahoru se k nim jde vrátit.
    typed: Vec<String>,
    recalled: usize,
    focus: bool,
    /// Nastavení, jak ho okno naposledy načetlo a jak ho uživatel upravuje.
    before: Settings,
    draft: Settings,
    refused: Option<(Settings, String)>,
    slow: Slow,
    /// Fakt, u kterého se čeká na druhé kliknutí.
    forgetting: Option<String>,
    /// Je vidět záchranný klíč?
    key_shown: bool,
    told_hidden: bool,
    /// Má ještě Luna nabídnout spouštění po přihlášení?
    offers: bool,
    proton: ProtonDraft,
    tools: toolbox::ToolDraft,
    /// Proč z vyplněných polí nejde přidat cizí program.
    tools_refused: Option<String>,
    /// Cizí program, u kterého se čeká na druhé kliknutí.
    removing: Option<String>,
    plan: planning::Plan,
    filling: filling::Filling,
    /// Co dostal Claude a kdy se to počítalo.
    handed: Option<(Instant, Option<handoffs::Overview>)>,
}

impl App {
    fn new(parts: Parts, shared: Arc<Shared>) -> Self {
        let s = parts.store.get();
        let offered = parts.tools.db.load::<bool>(talk::OFFERED);
        let offers = !parts.startup.is_empty() && offered.is_ok_and(|o| o.is_empty());
        Self {
            parts,
            shared,
            tab: Tab::Talk,
            plan: planning::Plan::default(),
            filling: filling::Filling::default(),
            text: String::new(),
            past: talk::Past::default(),
            pictures: HashMap::new(),
            typed: Vec::new(),
            recalled: 0,
            focus: true,
            before: s.clone(),
            draft: s,
            refused: None,
            slow: Slow::default(),
            forgetting: None,
            key_shown: false,
            told_hidden: false,
            offers,
            proton: ProtonDraft::default(),
            tools: toolbox::ToolDraft::default(),
            tools_refused: None,
            removing: None,
            handed: None,
        }
    }

    fn refresh(&mut self) {
        if self
            .slow
            .at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.slow = Slow {
            at: Some(Instant::now()),
            startup: autostart::is_on(),
            facts: self.parts.tools.memory.facts().unwrap_or_default(),
            lessons: self
                .parts
                .tools
                .db
                .load(reflection::REPORTS)
                .unwrap_or_default(),
        };
    }

    fn say(&mut self, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.typed.last() != Some(&text) {
            self.typed.push(text.clone());
        }
        self.recalled = self.typed.len();
        self.parts.send(Input::Line(text));
    }

    fn side(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let area = ui.add(icons::logo(ui, 28.0)).rect;
            // Co Luna právě dělá, ukazuje barevná tečka v rohu ikony.
            let (r, g, b) = self.parts.hud.state().color();
            let dot = area.right_bottom() - vec2(3.0, 3.0);
            ui.painter().circle_filled(dot, 5.5, SIDE);
            ui.painter()
                .circle_filled(dot, 3.8, Color32::from_rgb(r, g, b));
            ui.label(RichText::new("Luna").font(FontId::new(22.0, serif_font())));
        });
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        if side_button(
            ui,
            icons::NEW,
            Text("Nová konverzace", "New conversation").now(),
            false,
            ACCENT,
        ) {
            self.begin();
        }
        let tabs = [
            (
                Tab::Talk,
                icons::TALK,
                Text("Rozhovor", "Conversation").now(),
            ),
            (Tab::Plan, icons::PLAN, Text("Plán", "Plan").now()),
            (Tab::Memory, icons::MEMORY, Text("Paměť", "Memory").now()),
            (
                Tab::Overview,
                icons::OVERVIEW,
                Text("Přehled", "Overview").now(),
            ),
        ];
        for (tab, icon, name) in tabs {
            let on = self.tab == tab && (tab != Tab::Talk || self.past.open.is_none());
            if side_button(ui, icon, name, on, DIM) {
                self.tab = tab;
                self.focus = tab == Tab::Talk;
                if tab == Tab::Talk {
                    self.past.open = None;
                }
            }
        }
        ui.add_space(10.0);
        Panel::bottom("dole")
            .frame(Frame::new().inner_margin(Margin {
                top: 8,
                ..Margin::ZERO
            }))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let on = self.tab == Tab::Settings;
                if side_button(
                    ui,
                    icons::SETTINGS,
                    Text("Nastavení", "Settings").now(),
                    on,
                    DIM,
                ) {
                    self.tab = Tab::Settings;
                }
                let private = self.parts.store.is_anonymous();
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    let mut on = private;
                    if switch(ui, &mut on, Text("Anonymní režim", "Private mode").now()).changed()
                    {
                        self.parts.send(Input::Anonymous(on));
                    }
                    ui.label(
                        RichText::new(Text("Anonymně", "Private").now()).color(if private {
                            WARN
                        } else {
                            DIM
                        }),
                    )
                    .on_hover_text(
                        Text(
                            "Nic z rozhovoru se neuloží a po vypnutí se zapomene.",
                            "Nothing from the conversation is saved, and it is forgotten when \
                             you turn this off.",
                        )
                        .now(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if talk::icon_button(
                            ui,
                            icons::QUIT,
                            17.0,
                            Text("Ukončit Lunu", "Quit Luna").now(),
                        )
                        .clicked()
                        {
                            self.parts.send(Input::Quit);
                        }
                    });
                });
            });
        self.past(ui);
    }

    fn settings(&mut self, ui: &mut Ui) {
        ui.heading(Text("Nastavení", "Settings").now());
        let note = match &self.refused {
            Some((_, why)) => {
                RichText::new(say!("Neuloženo: {why}", "Not saved: {why}")).color(BAD)
            }
            None => RichText::new(
                Text(
                    "Změny platí hned a ukládají se samy.",
                    "Changes apply at once and save themselves.",
                )
                .now(),
            )
            .color(DIM),
        };
        ui.label(note);
        ui.add_space(4.0);
        ScrollArea::vertical()
            .id_salt("nastaveni")
            .auto_shrink(false)
            .show(ui, |ui| {
                self.choices(ui);
                ui.add_space(12.0);
            });
        self.store(ui.ctx());
    }

    fn choices(&mut self, ui: &mut Ui) {
        language_card(ui, &mut self.draft.jazyk);
        self.guide(ui);
        self.permissions(ui);
        self.toolbox(ui);
        let s = &mut self.draft;
        card(
            ui,
            icons::MIC,
            Text("Poslouchání", "Listening").now(),
            |ui| {
                toggle(
                    ui,
                    &mut s.poslouchat_osloveni,
                    Text("Poslouchat na „Luno“", "Listen for “Luno”").now(),
                    Text(
                        "Mikrofon zpracovává jen tento počítač.",
                        "Only this computer processes the microphone.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.spoustet_hex,
                    Text("Spouštět i Hex", "Start Hex too").now(),
                    Text(
                        "Přepisuje řeč. Když po spuštění Luny neběží, otevře ho sama.",
                        "It transcribes speech. If it is not running when Luna starts, she \
                         opens it.",
                    )
                    .now(),
                );
                row(
                    ui,
                    Text(
                        "Poslouchat dál bez oslovení",
                        "Keep listening without the name",
                    )
                    .now(),
                    Text(
                        "Kolik sekund ticha rozhovor vydrží. Nula znamená oslovit vždy.",
                        "How many seconds of silence the conversation survives. Zero means \
                         always say the name.",
                    )
                    .now(),
                    |ui| {
                        ui.add(
                            Slider::new(&mut s.rozhovor_sekund, 0..=120)
                                .step_by(5.0)
                                .suffix(" s"),
                        );
                    },
                );
                row(
                    ui,
                    Text(
                        "Čekat na dokončení myšlenky",
                        "Wait for the end of a thought",
                    )
                    .now(),
                    Text(
                        "Kolik sekund počkat po delší větě. Jasný povel nečeká.",
                        "How many seconds to wait after a longer sentence. A clear command does \
                         not wait.",
                    )
                    .now(),
                    |ui| {
                        ui.add(
                            Slider::new(&mut s.pauza_sekund, 0.0..=5.0)
                                .step_by(0.5)
                                .suffix(" s"),
                        );
                    },
                );
                toggle(
                    ui,
                    &mut s.zvuky,
                    Text(
                        "Cinknout na začátku a na konci",
                        "Chime at the start and the end",
                    )
                    .now(),
                    Text(
                        "Tichý tón nahoru, když Luna začne poslouchat, a dolů, když přestane.",
                        "A quiet rising tone when Luna starts listening and a falling one when \
                         she stops.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.zvuk_premysleni,
                    Text(
                        "Ťuknout, když odpověď trvá",
                        "Tick when an answer takes long",
                    )
                    .now(),
                    Text(
                        "Po sekundě čekání a pak každé čtyři sekundy, ať víte, že na ní Luna \
                         pracuje.",
                        "After one second of waiting and then every four seconds, so you know \
                         Luna is working on it.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.ztisit_hudbu,
                    Text(
                        "Ztišit hudbu při rozhovoru",
                        "Lower music during a conversation",
                    )
                    .now(),
                    Text(
                        "Když mluvíte nebo Luna odpovídá. Hovor v Teams a podobně se neztišuje.",
                        "When you speak or Luna answers. Calls in Teams and similar apps are \
                         not lowered.",
                    )
                    .now(),
                );
                row(
                    ui,
                    Text("Klávesa pro mluvení", "Push-to-talk key").now(),
                    Text(
                        "Držte ji a mluvte. Zároveň Lunu přeruší.",
                        "Hold it and speak. It also interrupts Luna.",
                    )
                    .now(),
                    |ui| {
                        let names = ["RCtrl", "RShift", "F9", "F13", "ScrollLock"]; // stejně: názvy kláves
                        let name = key_name(&s.klavesa).to_string();
                        pick(
                            ui,
                            "klavesa",
                            name,
                            names.map(|k| (key_name(k), k.to_string())),
                            &mut s.klavesa,
                        );
                    },
                );
            },
        );
        tuning(ui, &self.parts, s);
        recognition(ui, &self.parts, s);
        let mut try_voice = false;
        card(ui, icons::SPEAKER, Text("Hlas", "Voice").now(), |ui| {
            toggle(
                ui,
                &mut s.hlas,
                Text("Odpovídat nahlas", "Answer aloud").now(),
                "",
            );
            row(
                ui,
                Text("Hlas", "Voice").now(),
                Text(
                    "Kromě Jakuba potřebují stažené hlasy Supertonic.",
                    "All except Jakub need the downloaded Supertonic voices.",
                )
                .now(),
                |ui| {
                    // stejně: názvy hlasů
                    let voices = [
                        WINDOWS_VOICE,
                        "M1",
                        "M2",
                        "M3",
                        "M4",
                        "M5",
                        "F1",
                        "F2",
                        "F3",
                        "F4",
                        "F5",
                    ];
                    pick(
                        ui,
                        "hlas",
                        voice_name(&s.hlas_jmeno),
                        voices.map(|v| (voice_name(v), v.to_string())),
                        &mut s.hlas_jmeno,
                    );
                },
            );
            row(ui, Text("Rychlost řeči", "Speech rate").now(), "", |ui| {
                ui.add(
                    Slider::new(&mut s.rychlost_reci, 0.5..=2.0)
                        .step_by(0.05)
                        .fixed_decimals(2),
                );
            });
            if s.hlas_jmeno == WINDOWS_VOICE {
                row(
                    ui,
                    Text("Výška hlasu", "Voice pitch").now(),
                    Text(
                        "Nižší číslo znamená hlubší hlas.",
                        "A lower number means a deeper voice.",
                    )
                    .now(),
                    |ui| {
                        ui.add(
                            Slider::new(&mut s.vyska_hlasu, 0.0..=2.0)
                                .step_by(0.05)
                                .fixed_decimals(2),
                        );
                    },
                );
            }
            try_voice = ui
                .button(Text("Vyzkoušet hlas", "Try the voice").now())
                .clicked();
        });
        card(ui, icons::PERSON, Text("O vás", "About you").now(), |ui| {
            row(
                ui,
                Text("Oslovení", "Form of address").now(),
                Text(
                    "Jak vás má oslovovat, prázdné znamená nijak. Platí od nové konverzace.",
                    "What Luna calls you, empty means nothing. Applies from a new \
                     conversation.",
                )
                .now(),
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.osloveni).desired_width(200.0));
                },
            );
            row(
                ui,
                Text("Povaha", "Personality").now(),
                Text(
                    "Platí od nové konverzace.",
                    "Applies from a new conversation.",
                )
                .now(),
                |ui| styles(ui, s),
            );
            row(
                ui,
                Text("Město pro počasí", "City for the weather").now(),
                Text(
                    "Posílá se službě Open-Meteo, prázdné znamená počasí nehlásit.",
                    "It is sent to the Open-Meteo service, empty means no weather.",
                )
                .now(),
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.mesto).desired_width(200.0));
                },
            );
        });
        card(ui, icons::CLAUDE, "Claude", |ui| {
            row(
                ui,
                Text("Model", "Model").now(),
                Text(
                    "Platí od nové konverzace.",
                    "Applies from a new conversation.",
                )
                .now(),
                |ui| claude_model(ui, s),
            );
            row(
                ui,
                Text("Měsíční limit", "Monthly limit").now(),
                Text(
                    "V dolarech, nula znamená bez limitu.",
                    "In dollars, zero means no limit.",
                )
                .now(),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.limit_mesicne)
                            .range(0.0..=10_000.0)
                            .speed(0.5)
                            .suffix(" $"),
                    );
                },
            );
        });
        card(
            ui,
            icons::CHIP,
            Text("Místní model", "Local model").now(),
            |ui| {
                toggle(
                    ui,
                    &mut s.mistni_model,
                    Text("Používat místní model", "Use the local model").now(),
                    Text(
                        "Povely a otázky vyřizuje váš počítač zdarma.",
                        "Your computer handles commands and questions for free.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.mistni_model_odpovida,
                    Text("Odpovídat na otázky", "Answer questions").now(),
                    Text(
                        "Claude pak dostane jen to, na co místní model nestačí.",
                        "Claude then gets only what the local model cannot manage.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.mistni_model_ve_hre,
                    Text("Používat i při hře", "Use it during games too").now(),
                    Text(
                        "Zabírá paměť grafické karty.",
                        "It takes up graphics card memory.",
                    )
                    .now(),
                );
                row(
                    ui,
                    Text("Uvolnit paměť karty", "Free the card memory").now(),
                    Text(
                        "Po kolika minutách nečinnosti, nula znamená nikdy.",
                        "After how many idle minutes, zero means never.",
                    )
                    .now(),
                    |ui| {
                        ui.add(Slider::new(&mut s.mistni_model_uvolnit_po, 0..=120).suffix(" min"));
                    },
                );
            },
        );
        card(ui, icons::WEEK, Text("Kalendář", "Calendar").now(), |ui| {
            row(
                ui,
                Text("Upozornit předem", "Remind in advance").now(),
                Text(
                    "Kolik minut před začátkem události. Nula upozornění vypne.",
                    "How many minutes before an event starts. Zero turns reminders \
                     off.",
                )
                .now(),
                |ui| {
                    ui.add(Slider::new(&mut s.kalendar_predem, 0..=120).step_by(5.0));
                },
            );
        });
        card(
            ui,
            icons::SHIELD,
            Text("Co smí", "What Luna may do").now(),
            |ui| {
                toggle(
                    ui,
                    &mut s.terminal,
                    Text("Příkazy v terminálu", "Terminal commands").now(),
                    Text(
                        "Každý až po vašem potvrzení.",
                        "Each one only after you approve it.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.prevzeti_ovladani,
                    Text(
                        "Pustit ovládání, když sáhnu na myš",
                        "Let go when I touch the mouse",
                    )
                    .now(),
                    Text(
                        "Stačí i klávesa. Luna přestane v okně klikat a psát.",
                        "A key is enough too. Luna stops clicking and typing in the \
                         window.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.herni_povely,
                    Text("Herní povely", "Game commands").now(),
                    Text(
                        "Když je vepředu hra, která má profil.",
                        "When a game with a profile is in front.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.upozorneni,
                    Text("Sama upozornit", "Warn me").now(),
                    Text(
                        "Na plný disk, slabou baterii a dlouhé sezení.",
                        "About a full disk, a low battery and sitting too long.",
                    )
                    .now(),
                );
                row(
                    ui,
                    Text("Ztlumit při soustředění", "Mute while I focus").now(),
                    Text(
                        "Komu vypnout zvuk po „hodinu se soustředím“. Názvy oddělte čárkou.",
                        "Which apps to mute after “focus for an hour”. Separate the names with \
                         commas.",
                    )
                    .now(),
                    |ui| {
                        ui.add(
                            TextEdit::singleline(&mut s.soustredeni_ztlumit).desired_width(260.0),
                        );
                    },
                );
                toggle(
                    ui,
                    &mut s.ranni_prehled,
                    Text("Ranní přehled", "Morning overview").now(),
                    Text(
                        "Řekne ho sama, když ráno poprvé usednete k počítači.",
                        "Luna says it on her own when you first sit down at the computer in the \
                         morning.",
                    )
                    .now(),
                );
            },
        );
        card(
            ui,
            icons::LOCK,
            Text("Soukromí a učení", "Privacy and learning").now(),
            |ui| {
                toggle(
                    ui,
                    &mut s.uceni,
                    Text("Učit se z rozhovorů", "Learn from conversations").now(),
                    Text(
                        "Povely, vědomosti a co o sobě řeknete.",
                        "Commands, knowledge and what you say about yourself.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.wikipedie,
                    Text("Ověřovat fakta ve Wikipedii", "Check facts in Wikipedia").now(),
                    Text(
                        "Ven jde jen název článku a nejvýš jedno slovo, ne vaše věta. V \
                         anonymním režimu nic.",
                        "Only the article name and at most one word leave the computer, not \
                         your sentence. In private mode nothing does.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.zaznam,
                    Text("Zapisovat, co se dělo", "Keep a history").now(),
                    Text("Zůstává v tomto počítači.", "It stays on this computer.").now(),
                );
                row(
                    ui,
                    Text("Mazat starší záznam", "Delete older history").now(),
                    Text(
                        "Po kolika dnech, nula znamená nikdy.",
                        "After how many days, zero means never.",
                    )
                    .now(),
                    |ui| {
                        let days = match s.zaznam_dni {
                            1 => Text(" dní", " day"),
                            _ => Text(" dní", " days"),
                        }
                        .now();
                        ui.add(
                            egui::DragValue::new(&mut s.zaznam_dni)
                                .range(0..=3650)
                                .suffix(days),
                        );
                    },
                );
                row(
                    ui,
                    Text("Denní zálohy paměti", "Daily memory backups").now(),
                    Text(
                        "Kolik jich držet, nula znamená nezálohovat.",
                        "How many to keep, zero means no backups.",
                    )
                    .now(),
                    |ui| {
                        ui.add(egui::DragValue::new(&mut s.zaloh).range(0..=60));
                    },
                );
                ui.label(
                    RichText::new(
                        Text(
                            "Složka záloh, nejlépe na jiném disku",
                            "Backup folder, ideally on another disk",
                        )
                        .now(),
                    )
                    .color(DIM),
                );
                ui.add(
                    TextEdit::singleline(&mut s.zaloha_slozka)
                        .hint_text("data/zalohy")
                        .desired_width(f32::INFINITY),
                );
            },
        );
        card(
            ui,
            icons::SCREEN,
            Text(
                "Ukazatel v rohu obrazovky",
                "Indicator in the screen corner",
            )
            .now(),
            |ui| {
                toggle(
                    ui,
                    &mut s.hud,
                    Text("Ukazovat stav", "Show the state").now(),
                    "",
                );
                toggle(
                    ui,
                    &mut s.hud_text,
                    Text("I s textem", "With text too").now(),
                    "",
                );
                row(ui, Text("Umístění", "Position").now(), "", |ui| {
                    let corners = Corner::ALL.map(|c| (corner_name(c), c));
                    pick(
                        ui,
                        "roh",
                        corner_name(s.hud_umisteni),
                        corners,
                        &mut s.hud_umisteni,
                    );
                });
                row(ui, Text("Velikost", "Size").now(), "", |ui| {
                    ui.add(Slider::new(&mut s.hud_velikost, 0.5..=3.0).step_by(0.1));
                });
            },
        );
        let mut startup = self.slow.startup;
        card(
            ui,
            icons::FOLDER,
            Text("Spouštění a soubory", "Startup and files").now(),
            |ui| {
                if toggle(
                    ui,
                    &mut startup,
                    Text(
                        "Spouštět po přihlášení do Windows",
                        "Start after signing in to Windows",
                    )
                    .now(),
                    Text(
                        "Poběží na pozadí, najdete ji u hodin.",
                        "She runs in the background, you will find her by the clock.",
                    )
                    .now(),
                ) {
                    let command = startup.then_some(self.parts.startup.as_str());
                    if let Err(e) = autostart::set(command) {
                        problem!("{e:#}");
                    }
                    self.slow.at = None;
                }
                toggle(
                    ui,
                    &mut s.vyvoj_claude,
                    Text(
                        "Na programování se ptát Claude Code",
                        "Ask Claude Code about programming",
                    )
                    .now(),
                    Text(
                        "Jede na vašem předplatném, ne na placeném API. Kód, na který se ptáte, \
                         odchází do Anthropicu. Musíte v něm být přihlášený.",
                        "It runs on your subscription, not on the paid API. The code you ask \
                         about goes to Anthropic. You have to be signed in to it.",
                    )
                    .now(),
                );
                ui.collapsing(
                    Text("Cesty k modelům a hlasům", "Paths to models and voices").now(),
                    |ui| {
                        for (name, path) in [
                            ("llama-server.exe", &mut s.mistni_model_server),
                            (
                                Text("Model (.gguf)", "Model (.gguf)").now(),
                                &mut s.mistni_model_soubor,
                            ),
                            (
                                Text("Doplněk na obrázky (.gguf)", "Picture add-on (.gguf)").now(),
                                &mut s.mistni_model_obraz,
                            ),
                            (
                                Text(
                                    "Menší model pro plnou kartu (.gguf)",
                                    "Smaller model for a full card (.gguf)",
                                )
                                .now(),
                                &mut s.mistni_model_maly,
                            ),
                            (
                                Text("Model na vývoj (.gguf)", "Model for development (.gguf)")
                                    .now(),
                                &mut s.mistni_model_vyvoj,
                            ),
                            (
                                Text("Složka s vašimi projekty", "Folder with your projects").now(),
                                &mut s.vyvoj_slozka,
                            ),
                            (
                                Text(
                                    "Model na čtení skenů (.gguf)",
                                    "Model for reading scans (.gguf)",
                                )
                                .now(),
                                &mut s.cteni_model,
                            ),
                            (
                                Text(
                                    "Doplněk ke čtení skenů (.gguf)",
                                    "Add-on for reading scans (.gguf)",
                                )
                                .now(),
                                &mut s.cteni_obraz,
                            ),
                            (
                                Text(
                                    "Model na klikání podle snímku (.gguf)",
                                    "Model for clicking by screenshot (.gguf)",
                                )
                                .now(),
                                &mut s.klikani_model,
                            ),
                            (
                                Text(
                                    "Doplněk ke klikání podle snímku (.gguf)",
                                    "Add-on for clicking by screenshot (.gguf)",
                                )
                                .now(),
                                &mut s.klikani_obraz,
                            ),
                            (
                                Text(
                                    "Model na překlady (.gguf)",
                                    "Model for translations (.gguf)",
                                )
                                .now(),
                                &mut s.preklad_model,
                            ),
                            (
                                Text(
                                    "Složka s dokumenty k hledání",
                                    "Folder with documents to search",
                                )
                                .now(),
                                &mut s.dokumenty_slozka,
                            ),
                            (
                                Text(
                                    "Model na hledání v dokumentech (.gguf)",
                                    "Model for searching documents (.gguf)",
                                )
                                .now(),
                                &mut s.hledani_model,
                            ),
                            (
                                Text(
                                    "Program na obrázky (sd-cli.exe)",
                                    "Program for pictures (sd-cli.exe)",
                                )
                                .now(),
                                &mut s.obrazky_program,
                            ),
                            (
                                Text(
                                    "Složka s modelem na obrázky",
                                    "Folder with the picture model",
                                )
                                .now(),
                                &mut s.obrazky_slozka,
                            ),
                            (
                                Text(
                                    "Složka s modelem na úpravy obrázků",
                                    "Folder with the picture editing model",
                                )
                                .now(),
                                &mut s.obrazky_upravy,
                            ),
                            (
                                Text("Složka hlasů Supertonic", "Folder with Supertonic voices")
                                    .now(),
                                &mut s.hlas_slozka,
                            ),
                        ] {
                            ui.label(RichText::new(name).color(DIM));
                            ui.add(TextEdit::singleline(path).desired_width(f32::INFINITY));
                        }
                    },
                );
                if ui
                    .button(Text("Otevřít soubor s nastavením", "Open the settings file").now())
                    .clicked()
                {
                    open_file(&self.parts.store);
                }
            },
        );
        if try_voice {
            self.parts.send(Input::TryVoice);
        }
    }

    /// Co Luna smí bez ptaní. Povolení se dávají jen odpovědí na otázku, tady se dají vzít.
    fn permissions(&mut self, ui: &mut Ui) {
        let grants = &self.parts.tools.grants;
        let all = grants.all();
        card(
            ui,
            icons::SHIELD,
            Text("Povolení", "Permissions").now(),
            |ui| {
                if all.is_empty() {
                    let text = RichText::new(
                        Text(
                            "Žádné. Co povolíte slovem „souhlasím“, si Luna pamatuje do vypnutí. \
                             Celý druh akcí povolí „souhlasím a už se neptej“, a to do konce \
                             rozhovoru.",
                            "None. What you allow by saying “I agree” Luna remembers until she \
                             is turned off. “I agree and don't ask again” allows the whole kind \
                             of action until the end of the conversation.",
                        )
                        .now(),
                    );
                    ui.add(egui::Label::new(text.color(DIM)).wrap());
                    return;
                }
                for grant in &all {
                    row(
                        ui,
                        &crate::agenda::capital(grant.said()),
                        grant.until(),
                        |ui| {
                            if ui.button(Text("Odebrat", "Remove").now()).clicked() {
                                grants.revoke(grant);
                            }
                        },
                    );
                }
                if ui
                    .button(Text("Zrušit všechna", "Remove all").now())
                    .clicked()
                {
                    grants.revoke_all();
                }
            },
        );
    }

    /// Cesta k průvodci. Otevře se zvlášť a změny z něj si Luna načte sama.
    fn guide(&mut self, ui: &mut Ui) {
        card(
            ui,
            icons::BULB,
            Text("Průvodce nastavením", "Setup guide").now(),
            |ui| {
                row(
                    ui,
                    Text(
                        "Projít všechno krok za krokem",
                        "Go through everything step by step",
                    )
                    .now(),
                    Text(
                        "Stáhne i další hlasy a modely, třeba na překlady nebo kreslení.",
                        "It also downloads more voices and models, for example for translations \
                         or drawing.",
                    )
                    .now(),
                    |ui| {
                        if ui
                            .button(Text("Otevřít průvodce", "Open the guide").now())
                            .clicked()
                        {
                            let path = self.parts.store.path();
                            let data = path.as_deref().and_then(std::path::Path::parent);
                            self.report(crate::setup::open_wizard(
                                data.unwrap_or(std::path::Path::new("data")),
                            ));
                        }
                    },
                );
            },
        );
    }

    /// Uloží změny, jakmile uživatel pustí myš a dopíše. Jinak převezme, co se změnilo jinde.
    fn store(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if self.draft == self.before {
            self.refused = None;
            self.before = self.parts.store.get();
            self.draft = self.before.clone();
            return;
        }
        if self.refused.as_ref().is_some_and(|(s, _)| *s == self.draft) {
            return;
        }
        let (before, draft) = (&self.before, &self.draft);
        let mut merged = Ok(());
        let stored = self
            .parts
            .store
            .change(|s| match s.with_changes(before, draft) {
                Ok(next) => *s = next,
                Err(e) => merged = Err(e),
            });
        match stored.and(merged) {
            Ok(()) => {
                let voice = |s: &Settings| (s.hlas_jmeno.clone(), s.rychlost_reci, s.vyska_hlasu);
                if voice(before) != voice(draft) {
                    self.parts.send(Input::TryVoice);
                }
                self.before = self.parts.store.get();
                self.draft = self.before.clone();
                self.refused = None;
            }
            Err(e) => self.refused = Some((self.draft.clone(), format!("{e:#}"))),
        }
    }

    fn memory(&mut self, ui: &mut Ui) {
        ui.heading(Text("Paměť", "Memory").now());
        ui.label(
            RichText::new(
                Text(
                    "Co o vás Luna ví a co se naučila. Je to jen v tomto počítači.",
                    "What Luna knows about you and what she has learned. It is only on this \
                     computer.",
                )
                .now(),
            )
            .color(DIM),
        );
        ScrollArea::vertical()
            .id_salt("pamet")
            .auto_shrink(false)
            .show(ui, |ui| {
                card(ui, icons::PERSON, Text("O vás", "About you").now(), |ui| {
                    if self.slow.facts.is_empty() {
                        ui.label(
                            RichText::new(
                                Text(
                                    "Zatím nic. Řekněte třeba „pamatuj si, že…“.",
                                    "Nothing yet. Say for example “remember that…”.",
                                )
                                .now(),
                            )
                            .color(DIM),
                        );
                    }
                    for fact in self.slow.facts.clone().iter().rev() {
                        row(ui, fact, "", |ui| {
                            let sure = self.forgetting.as_ref() == Some(fact);
                            let name = if sure {
                                Text("Opravdu zapomenout?", "Really forget?").now()
                            } else {
                                Text("Zapomenout", "Forget").now()
                            };
                            if !ui.button(name).clicked() {
                                return;
                            }
                            if !sure {
                                self.forgetting = Some(fact.clone());
                                return;
                            }
                            if let Err(e) = self.parts.tools.memory.forget(fact) {
                                problem!("paměť: {e:#}"; "memory: {e:#}");
                            }
                            self.forgetting = None;
                            self.slow.at = None;
                        });
                    }
                });
                card(
                    ui,
                    icons::BOLT,
                    Text("Naučené povely", "Learned commands").now(),
                    |ui| {
                        let learned = self.parts.tools.learned.overview();
                        if learned.is_empty() {
                            ui.label(
                                RichText::new(
                                    Text(
                                        "Zatím nic. Řekněte třeba „když řeknu…, otevři…“.",
                                        "Nothing yet. Say for example “when I say…, open…”.",
                                    )
                                    .now(),
                                )
                                .color(DIM),
                            );
                        }
                        for line in &learned {
                            ui.label(line);
                        }
                    },
                );
                card(
                    ui,
                    icons::BULB,
                    Text("Poučení z rozhovorů", "Lessons from conversations").now(),
                    |ui| self.lessons(ui),
                );
            });
    }

    fn backup(&mut self, ui: &mut Ui) {
        let (hint, color) = match self.parts.tools.backup.status() {
            Err(problem) => (problem, BAD),
            Ok(done) => (done, DIM),
        };
        ui.label(RichText::new(hint).color(color));
        let mut now = false;
        row(
            ui,
            Text("Zálohovat", "Back up").now(),
            Text(
                "Jinak se zálohuje každý den samo.",
                "Otherwise it backs up by itself every day.",
            )
            .now(),
            |ui| {
                now = ui
                    .button(Text("Zálohovat teď", "Back up now").now())
                    .clicked();
            },
        );
        if now {
            self.say(Text("Zálohuj paměť", "Back up your memory").now().into());
        }
        let hint = Text(
            "Databáze je zašifrovaná. Na jiném počítači ji odemkne jen tento klíč, \
             opište si ho.",
            "The database is encrypted. On another computer only this key unlocks \
             it, write it down.",
        )
        .now();
        row(
            ui,
            Text("Záchranný klíč", "Rescue key").now(),
            hint,
            |ui| {
                let name = if self.key_shown {
                    Text("Skrýt", "Hide").now()
                } else {
                    Text("Ukázat", "Show").now()
                };
                if ui.button(name).clicked() {
                    self.key_shown = !self.key_shown;
                }
            },
        );
        if self.key_shown
            && let Some(key) = self.parts.tools.backup.rescue_key()
        {
            ui.add(egui::Label::new(RichText::new(key).monospace()).selectable(true));
        }
    }

    fn lessons(&mut self, ui: &mut Ui) {
        let hint = match self.slow.lessons.last() {
            None => Text(
                "Luna si rozhovory projde po chvíli klidu, nejpozději za hodinu.",
                "Luna goes through the conversations after a quiet moment, within an \
                 hour at the latest.",
            )
            .now()
            .into(),
            Some(last) => say!(
                "Naposledy {} prošel {}.",
                "Last done {}, {} reviewed.",
                when::describe(last.at, Repeat::Jednou, Now::local()),
                reflection::sentences(last.vet)
            ),
        };
        let mut now = false;
        row(ui, Text("Vyhodnocení", "Review").now(), &hint, |ui| {
            now = ui
                .button(Text("Vyhodnotit teď", "Review now").now())
                .clicked();
        });
        if now {
            self.say(
                Text("Vyhodnoť rozhovory", "Review our conversations")
                    .now()
                    .into(),
            );
        }
        let new = self.slow.lessons.iter().rev().flat_map(|r| &r.nove);
        for line in new.take(8) {
            ui.label(line);
        }
        let mut failed: Vec<&String> = Vec::new();
        for said in self.slow.lessons.iter().rev().flat_map(|r| &r.nejde) {
            if failed.len() < 5 && !failed.contains(&said) {
                failed.push(said);
            }
        }
        if !failed.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    Text(
                        "Tohle se nepovedlo. Naučíte mě to větou „když řeknu…, otevři…“.",
                        "This did not work out. Teach me with the sentence “when I say…, \
                         open…”.",
                    )
                    .now(),
                )
                .color(DIM),
            );
            for said in failed {
                ui.label(said);
            }
        }
    }

    fn pace(&self, ui: &mut Ui) {
        let dim = |text: String| RichText::new(text).color(DIM);
        let Some(report) = self.parts.tools.pace.report(Now::local()) else {
            ui.label(dim(Text(
                "Zatím mám změřeno málo vět.",
                "I have not measured enough sentences yet.",
            )
            .now()
            .into()));
            return;
        };
        for (who, wait) in &report.waits {
            row(ui, who.name(), "", |ui| {
                ui.label(say!("obvykle {}", "usually {}", seconds(*wait)));
            });
        }
        if let Some((_, most)) = report.slowest() {
            ui.label(dim(Text(
                "Z čeho se čekání skládá, průměrně:",
                "What the wait is made of, on average:",
            )
            .now()
            .into()));
            for (part, wait) in &report.parts {
                row(ui, part, "", |ui| {
                    ui.label(seconds(*wait));
                    let color = if *wait == most { WARN } else { ACCENT };
                    ui.add(
                        ProgressBar::new((wait / most.max(0.001)).clamp(0.0, 1.0))
                            .fill(color)
                            .desired_width(130.0)
                            .desired_height(8.0),
                    );
                });
            }
        }
    }

    /// Co dostává Claude a co z toho by šlo vyřídit na počítači.
    fn handoffs(&mut self, ui: &mut Ui) {
        let dim = |text: String| RichText::new(text).color(DIM);
        if self
            .handed
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(30))
        {
            let db = &self.parts.tools.db;
            let all = handoffs::overview(db, Now::local(), handoffs::WEEKS);
            self.handed = Some((Instant::now(), all.ok()));
        }
        let Some((_, Some(all))) = &self.handed else {
            ui.label(dim(Text(
                "Záznam nejde přečíst.",
                "The history cannot be read.",
            )
            .now()
            .into()));
            return;
        };
        if all.sentences == 0 {
            ui.label(dim(Text(
                "Za poslední měsíc tu nic není.",
                "There is nothing here for the past month.",
            )
            .now()
            .into()));
            return;
        }
        if all.total == 0 {
            ui.label(
                Text(
                    "Za poslední měsíc jsem si se vším poradila sama.",
                    "In the past month I managed everything on my own.",
                )
                .now(),
            );
            return;
        }
        let (given, n) = (all.total, all.sentences);
        let sentences = reply::count(n, "sentence", "sentences");
        // jiné údaje: anglický počet má tvar jednotného čísla
        ui.label(say!(
            "Za poslední měsíc dostal Claude {given} z {n} vět.",
            "In the past month Claude got {given} of {sentences}."
        ));
        let names = [
            Text("před 3 týdny", "3 weeks ago"),
            Text("před 2 týdny", "2 weeks ago"),
            Text("minulý týden", "last week"),
            Text("tento týden", "this week"),
        ];
        for (name, share) in names.iter().zip(&all.weeks) {
            let Some(share) = share else { continue };
            row(ui, name.now(), "", |ui| {
                ui.label(say!("{share} %", "{share}%"));
                ui.add(
                    ProgressBar::new(*share as f32 / 100.0)
                        .fill(ACCENT)
                        .desired_width(130.0)
                        .desired_height(8.0),
                );
            });
        }
        let mut teach = None;
        for reason in all.reasons.iter().take(6) {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "{}× {}",
                    reason.count,
                    handoffs::reason(&reason.why)
                ))
                .strong(),
            );
            let advice = handoffs::advice(&reason.why);
            for (text, n) in &reason.examples {
                ui.horizontal_wrapped(|ui| {
                    let times = if *n > 1 {
                        format!(" ({n}×)")
                    } else {
                        String::new()
                    };
                    ui.label(dim(say!(
                        "„{}“{times}",
                        "“{}”{times}",
                        handoffs::short(text)
                    )));
                    if advice == Some(Advice::Teach)
                        && ui.small_button(Text("Naučit", "Teach").now()).clicked()
                    {
                        teach = Some(handoffs::lesson(text));
                    }
                });
            }
            match advice {
                Some(Advice::Note(note)) => _ = ui.label(dim(note.now().into())),
                Some(Advice::Teach) => {
                    ui.label(dim(Text(
                        "Naučený povel příště vyřídím sama a hned.",
                        "Next time I will handle a learned command myself, right away.",
                    )
                    .now()
                    .into()));
                }
                None => {}
            }
        }
        if let Some(start) = teach {
            self.text = start;
            self.tab = Tab::Talk;
            self.focus = true;
        }
    }

    fn overview(&mut self, ui: &mut Ui) {
        ui.heading(Text("Přehled", "Overview").now());
        ScrollArea::vertical()
            .id_salt("prehled")
            .auto_shrink(false)
            .show(ui, |ui| {
                let s = self.parts.store.get();
                card(
                    ui,
                    icons::SHIELD,
                    Text("Funguje všechno?", "Is everything working?").now(),
                    |ui| {
                        let mut now = false;
                        let hint = Text(
                            "Projde mikrofon, modely, telefon, Proton i zálohu. Výsledek najdete \
                             v rozhovoru.",
                            "It goes through the microphone, models, phone, Proton and the \
                             backup. You will find the result in the conversation.",
                        )
                        .now();
                        row(ui, Text("Kontrola", "Check").now(), hint, |ui| {
                            now = ui
                                .button(Text("Zkontrolovat", "Run the check").now())
                                .clicked();
                        });
                        if now {
                            self.say(Text("Zkontroluj se", "Check yourself").now().into());
                            self.tab = Tab::Talk;
                        }
                    },
                );
                card(
                    ui,
                    icons::CLAUDE,
                    Text("Claude tento měsíc", "Claude this month").now(),
                    |ui| {
                        let spent = self.parts.spending.this_month();
                        if s.limit_mesicne > 0.0 {
                            let part = (spent / s.limit_mesicne) as f32;
                            ui.label(say!(
                                "{} $ z {} $",
                                "${} of ${}",
                                decimal(spent),
                                decimal(s.limit_mesicne)
                            ));
                            let color = if part > 0.8 { WARN } else { ACCENT };
                            ui.add(
                                ProgressBar::new(part.min(1.0))
                                    .fill(color)
                                    .desired_height(8.0),
                            );
                        } else {
                            ui.label(say!("{} $, bez limitu", "${}, no limit", decimal(spent)));
                        }
                        let (local, claude) = self.parts.router.handled();
                        ui.label(
                            RichText::new(say!(
                                "Od spuštění vyřízeno {local}× místně a {claude}× přes Clauda.",
                                "Since the start, {local}× handled locally and {claude}× by \
                             Claude."
                            ))
                            .color(DIM),
                        );
                    },
                );
                card(
                    ui,
                    icons::CLAUDE,
                    Text("Co jde ke Claudovi a proč", "What goes to Claude and why").now(),
                    |ui| self.handoffs(ui),
                );
                card(
                    ui,
                    icons::SPEED,
                    Text("Jak rychle odpovídám", "How fast I answer").now(),
                    |ui| self.pace(ui),
                );
                card(
                    ui,
                    icons::WEEK,
                    Text("Poslední týden", "The past week").now(),
                    |ui| {
                        if ui
                            .button(Text("Říct týdenní souhrn", "Say the weekly summary").now())
                            .clicked()
                        {
                            self.say(Text("Týdenní souhrn", "Weekly summary").now().into());
                        }
                    },
                );
                card(
                    ui,
                    icons::CHIP,
                    Text("Místní model", "Local model").now(),
                    |ui| {
                        let (text, color) = match self.parts.router.phase() {
                            _ if !s.mistni_model => (Text("Vypnutý", "Off").now(), DIM),
                            Phase::Off => (
                                Text(
                                    "Odpočívá, načte se při první otázce",
                                    "Resting, it loads with the first question",
                                )
                                .now(),
                                DIM,
                            ),
                            Phase::Loading => (
                                Text("Načítá se do paměti karty", "Loading into the card memory")
                                    .now(),
                                WARN,
                            ),
                            Phase::Ready if self.parts.router.is_small() => (
                                Text(
                                    "Karta je plná, odpovídá menší model",
                                    "The card is full, a smaller model answers",
                                )
                                .now(),
                                WARN,
                            ),
                            Phase::Ready => (
                                Text("Připravený v paměti karty", "Ready in the card memory").now(),
                                ACCENT,
                            ),
                            Phase::Failed => (
                                Text(
                                    "Nejde spustit, zkontrolujte cesty v nastavení",
                                    "It cannot be started, check the paths in settings",
                                )
                                .now(),
                                BAD,
                            ),
                        };
                        ui.label(RichText::new(text).color(color));
                    },
                );
                card(
                    ui,
                    icons::BACKUP,
                    Text("Záloha paměti", "Memory backup").now(),
                    |ui| self.backup(ui),
                );
                card(
                    ui,
                    icons::BELL,
                    Text(
                        "Připomínky, časovače a hlídání",
                        "Reminders, timers and watches",
                    )
                    .now(),
                    |ui| {
                        ui.label(self.parts.tools.reminders.spoken(Now::local()));
                        ui.label(self.parts.tools.timers.remaining());
                        ui.label(self.parts.tools.watches.spoken());
                    },
                );
                card(ui, icons::REPEAT, Text("Rutiny", "Routines").now(), |ui| {
                    ui.label(self.parts.tools.routines.spoken(Now::local()));
                    ui.label(
                        RichText::new(
                            Text(
                                "Přidáte ji třeba větou „každý všední den v osm mi řekni počasí \
                                 a úkoly“.",
                                "Add one for example by saying “every weekday at eight tell me \
                                 the weather and tasks”.",
                            )
                            .now(),
                        )
                        .color(DIM),
                    );
                });
                card(ui, icons::GAME, Text("Hry", "Games").now(), |ui| {
                    ui.label(self.parts.games.status().trim());
                });
                card(ui, icons::CLAUDE, "Claude Desktop", |ui| {
                    let mut on = s.claude_desktop;
                    let hint = Text(
                        "Claude Desktop pak čte a zapisuje vaše úkoly, poznámky a připomínky. \
                         Na otevření stránky nebo souboru se Luna zeptá.",
                        "Claude Desktop then reads and writes your tasks, notes and reminders. \
                         Luna asks before opening a page or a file.",
                    )
                    .now();
                    if toggle(
                        ui,
                        &mut on,
                        Text("Pustit Clauda k úkolům", "Let Claude use my tasks").now(),
                        hint,
                    ) {
                        self.report(self.parts.store.change(|s| s.claude_desktop = on));
                    }
                    if on {
                        ui.label(
                            RichText::new(
                                Text(
                                    "V Claude Desktop otevřete Settings › Developer › Edit \
                                     Config, vložte zkopírovaný text a Clauda spusťte znovu.",
                                    "In Claude Desktop open Settings › Developer › Edit Config, \
                                     paste the copied text and restart Claude.",
                                )
                                .now(),
                            )
                            .color(DIM),
                        );
                        if ui
                            .button(
                                Text(
                                    "Zkopírovat nastavení pro Clauda",
                                    "Copy the settings for Claude",
                                )
                                .now(),
                            )
                            .clicked()
                        {
                            match crate::desktop::config() {
                                Ok(text) => ui.ctx().copy_text(text),
                                Err(e) => self.report(Err(e)),
                            }
                        }
                    }
                });
                self.proton(ui);
                card(ui, icons::PHONE, Text("Telefon", "Phone").now(), |ui| {
                    let mut on = s.telefon;
                    if toggle(
                        ui,
                        &mut on,
                        Text("Spojení v domácí síti", "Connection on the home network").now(),
                        "",
                    ) {
                        self.report(self.parts.store.change(|s| s.telefon = on));
                    }
                    let mut away = s.telefon_mimo_domov;
                    let hint = match (away, crate::vpn::seen()) {
                        (false, _) => Text(
                            "Přes vaši vlastní VPN. Jak ji založit, je v návodu k telefonu.",
                            "Through your own VPN. The phone guide says how to set it up.",
                        )
                        .now()
                        .into(),
                        (true, Some(card)) => say!(
                            "Telefon se připojí na {}.",
                            "The phone connects to {}.",
                            card.address
                        ),
                        (true, None) => Text(
                            "Na počítači teď žádná vlastní VPN neběží.",
                            "No VPN of your own is running on the computer now.",
                        )
                        .now()
                        .to_string(),
                    };
                    if toggle(
                        ui,
                        &mut away,
                        Text("I mimo domov", "Away from home too").now(),
                        &hint,
                    ) {
                        self.report(self.parts.store.change(|s| s.telefon_mimo_domov = away));
                    }
                    self.tunnel(ui, &s);
                    let mut screens = s.telefon_snimky;
                    let hint = Text(
                        "Na snímku je všechno, co je na monitoru, i hesla a terminál. Telefon \
                         si obrázek podrží do dalšího spuštění aplikace.",
                        "A screenshot shows everything on the monitor, even passwords and the \
                         terminal. The phone keeps the picture until the app starts again.",
                    )
                    .now();
                    if toggle(
                        ui,
                        &mut screens,
                        Text(
                            "Posílat snímky obrazovky do telefonu",
                            "Send screenshots to the phone",
                        )
                        .now(),
                        hint,
                    ) {
                        self.report(self.parts.store.change(|s| s.telefon_snimky = screens));
                    }
                    for (id, name) in self.parts.phone.phones.list() {
                        row(ui, &name, "", |ui| {
                            if ui.button(Text("Odebrat", "Remove").now()).clicked() {
                                self.report(self.parts.phone.phones.remove(&id));
                            }
                        });
                    }
                    if ui
                        .button(Text("Spárovat telefon…", "Pair a phone…").now())
                        .clicked()
                    {
                        self.report(self.parts.phone.show_code());
                    }
                });
            });
    }

    fn tunnel(&mut self, ui: &mut Ui, s: &Settings) {
        let state = self.parts.phone.phones.tunnel();
        let hint = match &state {
            _ if s.telefon_tunel && !s.telefon => Text(
                "Nejdřív zapněte spojení v domácí síti.",
                "First turn on the connection on the home network.",
            )
            .now()
            .into(),
            Tunnel::Off => Text(
                "Přes Tailscale Funnel. Luna pak na internetu odpovídá, pustí ale jen \
                 spárovaný telefon.",
                "Through Tailscale Funnel. Luna then answers on the internet, but lets \
                 in only a paired phone.",
            )
            .now()
            .into(),
            Tunnel::Opening => Text("Otevírám cestu…", "Opening the way…").now().into(),
            Tunnel::Allow(_) => Text(
                "Funnel je potřeba jednou povolit ve vašem účtu Tailscale.",
                "Funnel has to be allowed once in your Tailscale account.",
            )
            .now()
            .into(),
            Tunnel::Open(address) => say!(
                "Telefon se připojí na {address}.",
                "The phone connects to {address}."
            ),
            Tunnel::Failed(why) => say!("Nejde to: {why}.", "It does not work: {why}."),
        };
        let mut on = s.telefon_tunel;
        if toggle(
            ui,
            &mut on,
            Text("Z internetu bez VPN", "From the internet without a VPN").now(),
            &hint,
        ) {
            self.report(self.parts.store.change(|s| s.telefon_tunel = on));
        }
        if let Tunnel::Allow(page) = state
            && ui
                .button(Text("Povolit Funnel…", "Allow Funnel…").now())
                .clicked()
        {
            self.report(self.parts.tools.open_link(&page));
        }
    }

    fn proton(&mut self, ui: &mut Ui) {
        let tools = Arc::clone(&self.parts.tools);
        let status = tools.proton.status();
        card(ui, icons::LOCK, "Proton", |ui| {
            let about = |ui: &mut Ui, text: &str| {
                ui.label(RichText::new(text).color(DIM));
            };
            let field = |ui: &mut Ui, text: &mut String, hint: &str, secret: bool| {
                ui.add(
                    TextEdit::singleline(text)
                        .hint_text(hint)
                        .password(secret)
                        .desired_width(f32::INFINITY),
                );
            };
            ui.label(Text("Kalendář", "Calendar").now());
            if tools.proton.has_calendar() {
                let said = match &status.calendar {
                    Progress::Idle => Text("Připojený", "Connected").now().into(),
                    calendar => calendar.said(),
                };
                row(
                    ui,
                    &said,
                    Text(
                        "Události z Protonu Luna jen čte.",
                        "Luna only reads events from Proton.",
                    )
                    .now(),
                    |ui| {
                        if ui.button(Text("Odpojit", "Disconnect").now()).clicked() {
                            let done = tools.proton.forget_calendar();
                            self.report(done.and_then(|()| tools.agenda.set_foreign(Vec::new())));
                        }
                    },
                );
            } else {
                about(
                    ui,
                    Text(
                        "V Proton Calendar na webu otevřete nastavení kalendáře, Share with \
                         anyone, vytvořte odkaz s plným zobrazením a vložte ho sem. Kdo odkaz \
                         má, kalendář přečte, Luna ho drží jen v šifrované paměti.",
                        "In Proton Calendar on the web open the calendar settings, Share with \
                         anyone, create a link with full view and paste it here. Anyone with \
                         the link can read the calendar, Luna keeps it only in encrypted \
                         memory.",
                    )
                    .now(),
                );
                field(
                    ui,
                    &mut self.proton.link,
                    "https://calendar.proton.me/…",
                    true,
                );
                let ready = !self.proton.link.trim().is_empty();
                if ui
                    .add_enabled(
                        ready,
                        Button::new(Text("Připojit kalendář", "Connect the calendar").now()),
                    )
                    .clicked()
                {
                    let link = std::mem::take(&mut self.proton.link);
                    self.report(tools.proton.set_calendar(&link));
                }
            }
            ui.add_space(8.0);
            ui.label(Text("Pošta", "Mail").now());
            if let Some(login) = tools.proton.login() {
                let said = match &status.mail {
                    Progress::Idle => Text("Připojená", "Connected").now().into(),
                    mail => mail.said(),
                };
                row(ui, &said, &login.jmeno, |ui| {
                    if ui.button(Text("Odpojit", "Disconnect").now()).clicked() {
                        self.report(tools.proton.forget_mail());
                    }
                });
                return;
            }
            about(
                ui,
                Text(
                    "Potřebuje spuštěný Proton Mail Bridge na tomhle počítači. Údaje pro \
                     IMAP opište z něj, heslo je jiné než k vašemu účtu. Luna poštu jen čte \
                     a zpracuje ji místní model, ke Claudovi nejde.",
                    "It needs Proton Mail Bridge running on this computer. Copy the IMAP \
                     details from it, the password is not the one for your account. Luna \
                     only reads the mail and the local model processes it, it does not go \
                     to Claude.",
                )
                .now(),
            );
            field(
                ui,
                &mut self.proton.user,
                Text("Uživatelské jméno z Bridge", "User name from Bridge").now(),
                false,
            );
            field(
                ui,
                &mut self.proton.password,
                Text("Heslo z Bridge", "Password from Bridge").now(),
                true,
            );
            field(
                ui,
                &mut self.proton.port,
                Text("Port IMAP, obvykle 1143", "IMAP port, usually 1143").now(),
                false,
            );
            let ready = !self.proton.user.is_empty() && !self.proton.password.is_empty();
            if ui
                .add_enabled(
                    ready,
                    Button::new(Text("Připojit poštu", "Connect the mail").now()),
                )
                .clicked()
            {
                let port = self.proton.port.trim().parse().unwrap_or(0);
                let password = std::mem::take(&mut self.proton.password);
                self.report(tools.proton.set_mail(&self.proton.user, &password, port));
            }
        });
    }

    fn report(&self, done: anyhow::Result<()>) {
        if let Err(e) = done {
            problem!("{e:#}");
            self.parts.hud.set(State::Error, &format!("{e:#}"));
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        reply::within(self.parts.store.get().jazyk, || self.react(ctx));
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.whole(ui);
    }
}

impl App {
    /// Zavření a otevření okna.
    fn react(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            if !std::mem::replace(&mut self.told_hidden, true) {
                self.parts.hud.set(
                    State::Done,
                    Text(
                        "Běžím dál, najdete mě u hodin",
                        "Still running, you will find me by the clock",
                    )
                    .now(),
                );
            }
        }
        if let Some(tab) = self.shared.wanted.lock().unwrap().take() {
            self.tab = tab;
            self.focus = tab == Tab::Talk;
            // Kdo si okno zavolá, chce vidět, co se děje teď, ne dávno čtený rozhovor.
            self.past.open = None;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            #[cfg(test)]
            if self.shared.quiet {
                return;
            }
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    /// Celé okno v jazyce aplikace.
    fn whole(&mut self, ui: &mut Ui) {
        reply::within(self.parts.store.get().jazyk, || self.contents(ui));
    }

    fn contents(&mut self, ui: &mut Ui) {
        ui.ctx().request_repaint_after(LOOK);
        self.refresh();
        Panel::left("zalozky")
            .exact_size(252.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(SIDE).inner_margin(12))
            .show(ui, |ui| self.side(ui));
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BACK)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ui, |ui| {
                #[cfg(test)]
                {
                    let which = self.shared.past.lock().unwrap().take();
                    let all = crate::history::talks(&self.parts.tools.db, "").unwrap();
                    if let Some(talk) = which.and_then(|i| all.get(i)) {
                        self.show_talk(talk);
                    }
                }
                if self.tab == Tab::Talk {
                    return self.talk(ui);
                }
                talk::column(ui, 860.0, |ui| match self.tab {
                    Tab::Talk => {}
                    Tab::Settings => self.settings(ui),
                    Tab::Memory => self.memory(ui),
                    Tab::Overview => self.overview(ui),
                    Tab::Plan => {
                        #[cfg(test)]
                        if let Some(view) = self.shared.view.lock().unwrap().take() {
                            self.plan.view = view;
                            let first = self.parts.tools.tasks.all().first().map(|t| t.od);
                            self.plan.open = first;
                        }
                        self.planning(ui)
                    }
                });
            });
    }
}

pub fn open_file(store: &Store) {
    let Some(path) = store.path().and_then(|p| std::path::absolute(p).ok()) else {
        return;
    };
    // Poznámkový blok je vždy po ruce, .toml často nemá přiřazený program.
    if let Err(e) = std::process::Command::new("notepad.exe").arg(path).spawn() {
        problem!("Poznámkový blok: {e}"; "Notepad: {e}");
    }
}

/// Názvy jazyků zůstávají každý ve své řeči, aby je našel i ten, kdo té druhé nerozumí.
fn language_card(ui: &mut Ui, jazyk: &mut Lang) {
    let title = Text("Obecné", "General").now();
    card(ui, icons::SETTINGS, title, |ui| {
        row(
            ui,
            Text("Jazyk aplikace", "App language").now(),
            Text(
                "Odpovědi se řídí řečí vaší věty.",
                "Replies follow the language you speak.",
            )
            .now(),
            |ui| {
                let name = |lang| match lang {
                    Lang::Cs => "Čeština", // jen česky: jazyk pod svým jménem
                    Lang::En => "English", // stejně: jazyk pod svým jménem
                };
                let choices = [Lang::Cs, Lang::En].map(|lang| (name(lang), lang));
                pick(ui, "jazyk", name(*jazyk), choices, jazyk);
            },
        );
    });
}

fn styles(ui: &mut Ui, s: &mut Settings) {
    let styles = [
        (Text("Stručný", "Brief").now(), Style::Strucny),
        (Text("Majordom", "Butler").now(), Style::Majordom),
        (Text("Kamarád", "Friend").now(), Style::Kamarad),
    ];
    let now = styles.iter().find(|x| x.1 == s.styl).unwrap().0;
    pick(ui, "styl", now, styles, &mut s.styl);
}

fn claude_model(ui: &mut Ui, s: &mut Settings) {
    let models = [
        (
            Text("Sonnet 5.6 (doporučený)", "Sonnet 5.6 (recommended)").now(),
            "claude-sonnet-5-6",
        ),
        (
            Text(
                "Opus 5.6 (chytřejší, 2× dražší)",
                "Opus 5.6 (smarter, 2× the price)",
            )
            .now(),
            "claude-opus-5-6",
        ),
        (
            Text("Haiku 5.5 (nejlevnější)", "Haiku 5.5 (cheapest)").now(),
            "claude-haiku-5-5",
        ),
    ];
    let now = models
        .iter()
        .find(|m| m.1 == s.model)
        .map_or(s.model.clone(), |m| m.0.into());
    pick(
        ui,
        "model",
        now,
        models.map(|(n, m)| (n, m.to_string())),
        &mut s.model,
    );
}

fn voice_name(voice: &str) -> String {
    match voice.as_bytes() {
        [b'M', _] => say!("Mužský {voice}", "Male {voice}"),
        [b'F', _] => say!("Ženský {voice}", "Female {voice}"),
        _ => Text("Jakub z Windows", "Jakub from Windows").now().into(),
    }
}

fn corner_name(corner: Corner) -> &'static str {
    match corner {
        Corner::VpravoDole => Text("Vpravo dole", "Bottom right").now(),
        Corner::VlevoDole => Text("Vlevo dole", "Bottom left").now(),
        Corner::VpravoNahore => Text("Vpravo nahoře", "Top right").now(),
        Corner::VlevoNahore => Text("Vlevo nahoře", "Top left").now(),
    }
}

fn card(ui: &mut Ui, icon: Icon, title: &str, inside: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, EDGE))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(icons::show(ui, icon, 18.0, DIM));
                ui.label(RichText::new(title).size(16.0).strong());
            });
            ui.add_space(2.0);
            inside(ui);
        });
}

/// Položka v levém panelu. Vrátí, jestli na ni uživatel klikl.
fn side_button(ui: &mut Ui, icon: Icon, name: &str, on: bool, ink: Color32) -> bool {
    let text = RichText::new(name).color(if on { TEXT } else { DIM });
    let icon = icons::show(ui, icon, 17.0, if on { TEXT } else { ink });
    let button = Button::image_and_text(icon, text)
        .fill(if on { FIELD } else { Color32::TRANSPARENT })
        .stroke(Stroke::NONE)
        .selected(on)
        .min_size(vec2(ui.available_width(), 34.0));
    ui.add(button).clicked()
}

/// Doladění poslechu na hlas uživatele.
fn tuning(ui: &mut Ui, parts: &Parts, s: &Settings) {
    let ear = &parts.ear;
    card(
        ui,
        icons::TUNE,
        Text("Doladit na můj hlas", "Tune to my voice").now(),
        |ui| {
            let Some(now) = ear.tuning() else {
                let mine = Mine::of(s);
                let blocked = if !s.poslouchat_osloveni {
                    Text(
                        "Nejdřív zapněte poslouchání na „Luno“.",
                        "First turn on listening for “Luno”.",
                    )
                    .now()
                } else if parts.store.is_anonymous() {
                    Text(
                        "V anonymním režimu se nic neukládá, nejdřív ho vypněte.",
                        "Nothing is saved in private mode, turn it off first.",
                    )
                    .now()
                } else {
                    ""
                };
                let hint = if blocked.is_empty() {
                    Text(
                        "Asi dvě minuty budete opakovat jméno, slova na konec rozhovoru a \
                         nakonec běžné povely. Zvuk se neuloží, jen to, jak ho Hex přepsal.",
                        "For about two minutes you repeat the name, words that end a \
                         conversation and then common commands, all in Czech. The sound is not \
                         saved, only how Hex transcribed it.",
                    )
                    .now()
                } else {
                    blocked
                };
                row(
                    ui,
                    Text("Naučit se, jak mluvíte", "Learn how you speak").now(),
                    hint,
                    |ui| {
                        let start = Button::new(Text("Začít", "Start").now());
                        if ui.add_enabled(blocked.is_empty(), start).clicked() {
                            ear.stop_reading();
                            ear.tune(crate::local::rules(Arc::clone(&parts.tools)));
                        }
                    },
                );
                if mine.is_empty() {
                    return;
                }
                let mut left = mine.clone();
                for (heard, meant) in mine.words() {
                    ui.horizontal(|ui| {
                        ui.label(say!(
                            "„{heard}“ znamená „{meant}“",
                            "“{heard}” means “{meant}”"
                        ));
                        if ui
                            .small_button(Text("Zapomenout", "Forget").now())
                            .clicked()
                        {
                            left.forget(heard);
                        }
                    });
                }
                if mine.wide_hiss {
                    ui.horizontal(|ui| {
                        ui.label(
                            Text(
                                "„Pšt“ pozná i podle vašeho syčení",
                                "Recognises “Pšt” by your hiss too",
                            )
                            .now(),
                        );
                        if ui
                            .small_button(Text("Zapomenout", "Forget").now())
                            .clicked()
                        {
                            left.wide_hiss = false;
                        }
                    });
                }
                if left != mine {
                    ear.learn(left.clone());
                    if let Err(e) = parts.store.change(|s| left.save(s)) {
                        problem!(
                            "doladění hlasu nejde uložit: {e:#}";
                            "the voice tuning cannot be saved: {e:#}"
                        );
                    }
                }
                return;
            };
            for (say, heard) in now.results.iter().rev().take(4).rev() {
                let (text, color) = match heard {
                    Heard::Known => (say!("{say}: rozumím", "{say}: understood"), DIM),
                    Heard::Learned(as_) => (
                        say!(
                            "{say}: slyšela jsem „{as_}“, zapamatuji si",
                            "{say}: I heard “{as_}”, I will remember it"
                        ),
                        ACCENT,
                    ),
                    Heard::Missed(as_) if as_.is_empty() => (
                        say!("{say}: nerozuměla jsem", "{say}: I did not understand"),
                        WARN,
                    ),
                    Heard::Missed(as_) => (
                        say!(
                            "{say}: slyšela jsem „{as_}“, to je moc jiné",
                            "{say}: I heard “{as_}”, that is too different"
                        ),
                        WARN,
                    ),
                };
                ui.label(RichText::new(text).color(color));
            }
            let Some(wanted) = now.wanted() else {
                let count = |f: fn(&Heard) -> bool| now.results.iter().filter(|r| f(&r.1)).count();
                ui.label(say!(
                    "Hotovo. Rozuměla jsem {} z {}, nově poznám {}.",
                    "Done. I understood {} of {} and learned {} new.",
                    count(|h| *h == Heard::Known),
                    now.results.len(),
                    count(|h| matches!(h, Heard::Learned(_))),
                ));
                if ui.button(Text("Zavřít", "Close").now()).clicked() {
                    ear.close_tuning();
                }
                return;
            };
            ui.label(RichText::new(say!("Řekněte: {wanted}", "Say: {wanted}")).size(24.0));
            ui.label(
                RichText::new(say!(
                    "{} z {}. Luna teď na nic jiného nereaguje.",
                    "{} of {}. Luna does not react to anything else now.",
                    now.at() + 1,
                    Tuning::total()
                ))
                .color(DIM),
            );
            if now.silent() > Duration::from_secs(12) {
                ui.label(
                    RichText::new(
                        Text(
                            "Nic neslyším. Běží Hex a máte zapnutý správný mikrofon?",
                            "I hear nothing. Is Hex running and the right microphone on?",
                        )
                        .now(),
                    )
                    .color(WARN),
                );
            }
            ui.horizontal(|ui| {
                if ui.button(Text("Přeskočit", "Skip").now()).clicked() {
                    ear.change_tuning(Tuning::skip);
                }
                if ui.button(Text("Ukončit", "Stop").now()).clicked() {
                    ear.change_tuning(Tuning::stop);
                }
            });
        },
    );
}

/// Poznávání hlasu uživatele.
fn recognition(ui: &mut Ui, parts: &Parts, s: &mut Settings) {
    let ear = &parts.ear;
    card(
        ui,
        icons::VOICE,
        Text("Poznat můj hlas", "Recognise my voice").now(),
        |ui| {
            if let Some(now) = ear.reading() {
                let Some(wanted) = now.wanted() else {
                    ui.label(Text("Ukládám otisk hlasu.", "Saving the voice print.").now());
                    return;
                };
                ui.label(
                    Text(
                        "Přečtěte nahlas, tak jak běžně mluvíte:",
                        "Read aloud, the way you normally speak:",
                    )
                    .now(),
                );
                ui.label(RichText::new(wanted).size(20.0));
                if let Some(trouble) = &now.trouble {
                    ui.label(RichText::new(trouble.now()).color(WARN));
                } else if now.silent() > Duration::from_secs(20) {
                    ui.label(
                        RichText::new(
                            Text(
                                "Nic neslyším. Máte zapnutý správný mikrofon?",
                                "I hear nothing. Is the right microphone on?",
                            )
                            .now(),
                        )
                        .color(WARN),
                    );
                }
                let at = say!(
                    "Věta {} z {}.",
                    "Sentence {} of {}.",
                    now.at() + 1,
                    Reading::total()
                );
                ui.label(RichText::new(at).color(DIM));
                if ui.button(Text("Ukončit", "Stop").now()).clicked() {
                    ear.stop_reading();
                }
                return;
            }
            let model = voiceprint::model_file(&s.poznat_hlas_model, &s.mistni_model_soubor);
            let blocked = if !model.is_file() {
                Text(
                    "Chybí model na poznávání hlasu. Kde ho vzít, je v návodu k instalaci.",
                    "The voice recognition model is missing. The installation guide says \
                     where to get it.",
                )
                .now()
            } else if !s.poslouchat_osloveni {
                Text(
                    "Nejdřív zapněte poslouchání na „Luno“.",
                    "First turn on listening for “Luno”.",
                )
                .now()
            } else if parts.store.is_anonymous() {
                Text(
                    "V anonymním režimu se nic neukládá, nejdřív ho vypněte.",
                    "Nothing is saved in private mode, turn it off first.",
                )
                .now()
            } else {
                ""
            };
            let known = ear.knows_owner();
            let hint = match (blocked, known) {
                ("", false) => Text(
                    "Přečtete šest vět. Uloží se jen číselný otisk hlasu do zašifrované \
                     databáze, zvuk ne.",
                    "You read six sentences. Only a numeric voice print is saved to the \
                     encrypted database, not the sound.",
                )
                .now(),
                ("", true) => Text(
                    "Hodí se po výměně mikrofonu, nebo když vás Luna nepoznává.",
                    "Useful after changing the microphone, or when Luna does not recognise \
                     you.",
                )
                .now(),
                _ => blocked,
            };
            let name = if known {
                Text("Přečíst věty znovu", "Read the sentences again").now()
            } else {
                Text("Ukázat Luně svůj hlas", "Show Luna your voice").now()
            };
            row(ui, name, hint, |ui| {
                if ui
                    .add_enabled(
                        blocked.is_empty(),
                        Button::new(Text("Začít", "Start").now()),
                    )
                    .clicked()
                {
                    ear.close_tuning();
                    ear.read();
                }
            });
            if !known {
                return;
            }
            toggle(
                ui,
                &mut s.poznat_hlas,
                Text(
                    "Bez oslovení reagovat jen na mě",
                    "Without the name react only to me",
                )
                .now(),
                Text(
                    "Cizí hlas musí říct „Luno“ a nic nepovolí. Není to zámek, nahrávku \
                     vašeho hlasu nerozezná.",
                    "Another voice has to say “Luno” and cannot allow anything. It is not a \
                     lock, it does not recognise a recording of your voice.",
                )
                .now(),
            );
            if s.poznat_hlas
                && let Some((whose, alike)) = ear.last_judged()
            {
                let (text, color) = match whose {
                    Whose::Owner => (Text("váš hlas", "your voice").now(), ACCENT),
                    Whose::Unsure => (
                        Text("moc krátká, nebo nejistá", "too short, or uncertain").now(),
                        DIM,
                    ),
                    Whose::Other => (Text("cizí hlas", "another voice").now(), WARN),
                };
                let text = say!(
                    "Poslední věta: {text} (podobnost {:.0} %)",
                    "Last sentence: {text} ({:.0}% similar)",
                    alike * 100.0
                );
                ui.label(RichText::new(text).color(color));
            }
            row(
                ui,
                Text("Zapomenout můj hlas", "Forget my voice").now(),
                Text(
                    "Smaže otisk z databáze. Ze záloh zmizí, až je nahradí novější.",
                    "Deletes the print from the database. It leaves the backups once newer \
                     ones replace them.",
                )
                .now(),
                |ui| {
                    if ui.button(Text("Smazat", "Delete").now()).clicked() {
                        ear.recognise(None);
                        s.poznat_hlas = false;
                        if let Err(e) = parts.tools.db.erase(voiceprint::LIST) {
                            problem!(
                                "otisk hlasu nejde smazat: {e:#}";
                                "the voiceprint cannot be deleted: {e:#}"
                            );
                        }
                    }
                },
            );
        },
    );
}

/// Popis vlevo, ovládání vpravo.
fn row(ui: &mut Ui, name: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(38.0);
        let width = (ui.available_width() - 270.0).max(150.0);
        if hint.is_empty() {
            ui.allocate_ui_with_layout(
                vec2(width, 38.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(width);
                    ui.label(name);
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), control);
            return;
        }
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(name);
            ui.label(RichText::new(hint).small().color(DIM));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

/// Řádek s vypínačem. Vrátí, jestli ho uživatel právě přepnul.
fn toggle(ui: &mut Ui, on: &mut bool, name: &str, hint: &str) -> bool {
    let mut changed = false;
    row(ui, name, hint, |ui| {
        changed = switch(ui, on, name).changed()
    });
    changed
}

fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    let (area, mut response) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, name));
    let part = ui.ctx().animate_bool(response.id, *on);
    let fill = HOVER.lerp_to_gamma(ACCENT, part);
    let edge = if response.hovered() || response.has_focus() {
        Stroke::new(1.0, TEXT)
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect(area, 11, fill, edge, egui::StrokeKind::Outside);
    let x = egui::lerp(area.left() + 11.0..=area.right() - 11.0, part);
    ui.painter()
        .circle_filled(egui::pos2(x, area.center().y), 8.0, Color32::WHITE);
    response
}

fn pick<T: PartialEq + Clone, N: Into<String>>(
    ui: &mut Ui,
    id: &str,
    now: impl Into<String>,
    choices: impl IntoIterator<Item = (N, T)>,
    value: &mut T,
) -> egui::Response {
    ComboBox::from_id_salt(id)
        .selected_text(now.into())
        .width(230.0)
        .show_ui(ui, |ui| {
            for (name, choice) in choices {
                ui.selectable_value(value, choice, name.into());
            }
        })
        .response
}

fn bold_font() -> FontFamily {
    FontFamily::Name("tucne".into())
}

/// Pozdrav a nadpisy.
fn serif_font() -> FontFamily {
    FontFamily::Name("serif".into())
}

fn code_font() -> FontFamily {
    FontFamily::Name("strojove".into())
}

/// Řádek s tučným textem, kurzívou, kódem a odkazy.
fn styled(line: &[Span], size: f32, heading: bool, color: Color32, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let height = (size * 1.5).round();
    for span in line {
        let size = if span.code { size - 1.5 } else { size };
        let family = match span {
            s if s.code => code_font(),
            s if s.bold || heading => bold_font(),
            _ => FontFamily::Proportional,
        };
        job.append(
            &span.text,
            0.0,
            TextFormat {
                font_id: FontId::new(size, family),
                line_height: Some(height),
                color: if span.link.is_some() { ACCENT } else { color },
                italics: span.italic,
                background: if span.code {
                    FIELD
                } else {
                    Color32::TRANSPARENT
                },
                ..TextFormat::default()
            },
        );
    }
    job
}

/// Vypíše řádek. Odkazy v něm jdou otevřít.
fn line(ui: &mut Ui, spans: &[Span], size: f32, heading: bool, color: Color32) {
    if spans.iter().all(|s| s.link.is_none()) {
        let job = styled(spans, size, heading, color, ui.available_width());
        ui.add(Label::new(job).wrap().selectable(true));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for span in spans {
            let one = std::slice::from_ref(span);
            let job = styled(one, size, heading, color, f32::INFINITY);
            match &span.link {
                Some(url) => {
                    ui.hyperlink_to(job, url).on_hover_text(url);
                }
                None => {
                    ui.add(Label::new(job).wrap().selectable(true));
                }
            }
        }
    });
}

const BODY: f32 = 15.0;
const CODE: f32 = 13.0;
/// Odsazení textu položky od odrážky a vnořené položky od okraje.
const INDENT: f32 = 20.0;
const CELL: f32 = 14.0;

/// Odpověď s formátováním.
fn formatted(ui: &mut Ui, blocks: &[Block], id: egui::Id) {
    ui.spacing_mut().item_spacing.y = 5.0;
    for (i, block) in blocks.iter().enumerate() {
        match block {
            Block::Odstavec { radek } => line(ui, radek, BODY, false, TEXT),
            Block::Nadpis { radek } => line(ui, radek, BODY + 1.5, true, TEXT),
            Block::Citace { radek } => {
                let done = ui.horizontal_top(|ui| {
                    ui.add_space(6.0);
                    ui.vertical(|ui| line(ui, radek, BODY, false, DIM));
                });
                let edge = done.response.rect;
                let stroke = Stroke::new(2.0, ACCENT);
                ui.painter()
                    .vline(edge.left() + 1.0, edge.y_range(), stroke);
            }
            Block::Polozka {
                uroven,
                znak,
                radek,
            } => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(INDENT * f32::from(*uroven));
                    let start = ui.cursor().left();
                    let mark = [Span {
                        text: znak.clone(),
                        ..Span::default()
                    }];
                    ui.label(styled(&mark, BODY, false, ACCENT, f32::INFINITY));
                    ui.add_space((start + INDENT - ui.cursor().left()).max(4.0));
                    ui.vertical(|ui| line(ui, radek, BODY, false, TEXT));
                });
            }
            Block::Kod { text } => {
                Frame::new()
                    .fill(SIDE)
                    .stroke(Stroke::new(1.0, EDGE))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                            let copy =
                                Button::image(icons::show(ui, icons::COPY, 15.0, DIM)).frame(false);
                            let copy = ui.add(copy).on_hover_text(Text("Zkopírovat", "Copy").now());
                            copy.widget_info(|| {
                                WidgetInfo::labeled(
                                    Role::Button,
                                    true,
                                    Text("Zkopírovat kód", "Copy the code").now(),
                                )
                            });
                            if copy.clicked() {
                                ui.ctx().copy_text(text.clone());
                            }
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                let code = RichText::new(text)
                                    .font(FontId::new(CODE, code_font()))
                                    .color(TEXT);
                                ui.add(Label::new(code).wrap().selectable(true));
                            });
                        });
                    });
            }
            Block::Tabulka { radky } => {
                let columns = radky.iter().map(Vec::len).max().unwrap_or(1).max(1);
                let widest = ui.available_width() / columns as f32 - CELL;
                Grid::new(id.with(i))
                    .striped(true)
                    .spacing(vec2(CELL, 4.0))
                    .min_row_height(20.0)
                    .max_col_width(widest.max(60.0))
                    .show(ui, |ui| {
                        for (at, row) in radky.iter().enumerate() {
                            for cell in row {
                                let color = if at == 0 { DIM } else { TEXT };
                                ui.vertical(|ui| line(ui, cell, BODY, at == 0, color));
                            }
                            ui.end_row();
                        }
                    });
            }
            Block::Mezera => ui.add_space(4.0),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::pace::{Turn, Voiced, Who};
    use crate::{games::tests::fake_games, phone::Phones, tools::tests::fake_tools};
    use tokio::sync::mpsc;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};

    pub fn fake_parts(name: &str) -> (Parts, mpsc::UnboundedReceiver<Input>) {
        let (tools, _) = fake_tools(name);
        let tools = Arc::new(tools);
        let store = tools.db.store();
        let (games, ..) = fake_games(name, store.clone());
        let (inputs, received) = mpsc::unbounded_channel();
        let hud = Hud::off();
        let parts = Parts {
            store: store.clone(),
            spending: Spending::in_memory(),
            router: Router::new(store.clone(), || false),
            games,
            hud: hud.clone(),
            phone: Server {
                phones: Phones::default(),
                store,
                inputs,
                hud,
                hex: Arc::new(crate::hex::Hex::new(None)),
                tools: Arc::clone(&tools),
                voice: None,
            },
            tools,
            feed: Feed::default(),
            ear: Ear::default(),
            startup: String::new(),
        };
        (parts, received)
    }

    /// Změny se uloží, chybné ne a cizí úprava se nepřepíše.
    #[test]
    fn settings_are_stored_when_editing_ends() {
        let (parts, mut inputs) = fake_parts("okno-nastaveni");
        let store = parts.store.clone();
        let mut app = App::new(parts, Arc::default());
        let ctx = egui::Context::default();
        app.draft.pauza_sekund = 2.5;
        app.draft.hlas_jmeno = "F5".into();
        store.change(|s| s.mesto = "Brno".into()).unwrap();
        app.store(&ctx);
        let s = store.get();
        assert_eq!((s.pauza_sekund, s.mesto.as_str()), (2.5, "Brno"));
        assert!(matches!(inputs.try_recv(), Ok(Input::TryVoice)));
        app.draft.klavesa = "Blbost".into();
        app.store(&ctx);
        assert!(app.refused.is_some());
        assert_eq!(store.get().klavesa, "RCtrl");
        app.draft.klavesa = "F9".into();
        app.store(&ctx);
        assert!(app.refused.is_none());
        assert_eq!(store.get().klavesa, "F9");
        // Změna odjinud se v okně ukáže.
        store.change(|s| s.hlas = false).unwrap();
        app.store(&ctx);
        assert!(!app.draft.hlas);
    }

    /// Okno bez obrazovky, které jde ovládat myší a klávesnicí.
    struct Hand {
        ctx: egui::Context,
        app: App,
    }

    impl Hand {
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(1120.0, 760.0),
                )),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| app.whole(ui));
            out.textures_delta.clear();
            out.shapes
        }

        /// Kde je v okně text.
        fn find(&mut self, text: &str) -> Option<egui::Pos2> {
            fn look(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Vec(all) => all.iter().find_map(|s| look(s, text)),
                    egui::Shape::Text(t) if t.galley.text().contains(text) => {
                        Some(t.pos + t.galley.size() / 2.0)
                    }
                    _ => None,
                }
            }
            self.frame(Vec::new());
            let shapes = self.frame(Vec::new());
            shapes.iter().find_map(|s| look(&s.shape, text))
        }

        fn click(&mut self, at: egui::Pos2) {
            self.frame(vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            self.frame(Vec::new());
        }

        fn enter(&mut self, modifiers: egui::Modifiers) {
            self.frame(vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
        }
    }

    #[test]
    fn past_talk_is_found_continued_and_deleted() {
        let (parts, mut inputs) = fake_parts("okno-historie");
        let db = parts.tools.db.clone();
        let now = Now::local().stamp();
        for (ago, kind, text) in [
            (90_000, "uživatel", "Luno, jaké je hlavní město Norska?"),
            (90_000, "Luna", "Je to Oslo."),
            (60, "uživatel", "kolik je hodin"),
            (60, "Luna", "Je devět."),
        ] {
            db.record_at(now - ago, kind, text);
        }
        parts.feed.push(Kind::User, "kolik je hodin");
        parts.feed.answer("Je devět.", false, false);
        let ctx = egui::Context::default();
        dress(&ctx);
        let app = App::new(parts, Arc::default());
        let mut hand = Hand { ctx, app };
        assert!(hand.find("Je devět.").is_some());
        // Prohlížení staršího rozhovoru běžící nepřeruší.
        let row = hand.find("Jaké je hlavní město Norska?").unwrap();
        hand.click(row);
        assert!(hand.find("Je to Oslo.").is_some());
        assert!(hand.find("Je devět.").is_none());
        assert!(inputs.try_recv().is_err());
        let type_in = |text: &str| vec![egui::Event::Text(text.into())];
        hand.frame(type_in("a kolik má"));
        hand.enter(egui::Modifiers::SHIFT);
        hand.frame(type_in("obyvatel"));
        assert_eq!(hand.app.text, "a kolik má\nobyvatel");
        hand.enter(egui::Modifiers::NONE);
        let Ok(Input::Resume(talk)) = inputs.try_recv() else {
            panic!("na rozhovor se nenavázalo");
        };
        assert_eq!(talk.name, "Jaké je hlavní město Norska?");
        assert!(matches!(inputs.try_recv(), Ok(Input::Line(t)) if t == "a kolik má\nobyvatel"));
        assert!(hand.app.text.is_empty());
        // Připnutí a jiný název jsou v nabídce u řádku.
        let menu = |row: egui::Pos2| egui::pos2(225.0, row.y);
        hand.click(menu(row));
        let pin = hand.find("Připnout nahoru").unwrap();
        hand.click(pin);
        assert!(hand.find("Připnuté").is_some());
        let row = hand.find("Jaké je hlavní město Norska?").unwrap();
        hand.click(menu(row));
        let rename = hand.find("Přejmenovat").unwrap();
        hand.click(rename);
        hand.frame(type_in(" A Švédska"));
        hand.enter(egui::Modifiers::NONE);
        let row = hand.find("Norska? A Švédska").unwrap();
        // Smaže se až druhým kliknutím.
        hand.click(menu(row));
        let delete = hand.find("Smazat").unwrap();
        hand.click(delete);
        assert_eq!(crate::history::talks(&db, "").unwrap().len(), 2);
        let sure = hand.find("Opravdu smazat?").unwrap();
        hand.click(sure);
        assert_eq!(crate::history::talks(&db, "").unwrap().len(), 1);
        assert!(hand.find("Norska").is_none());
        // S běžícím rozhovorem zmizí i to, na co Luna navazuje.
        let row = hand.find("Kolik je hodin").unwrap();
        hand.click(menu(row));
        for text in ["Smazat", "Opravdu smazat?"] {
            let button = hand.find(text).unwrap();
            hand.click(button);
        }
        assert!(matches!(inputs.try_recv(), Ok(Input::NewConversation)));
        assert!(hand.find("Je devět.").is_none());
    }

    /// Otázka s dlouhými údaji nesmí z okna vytlačit tlačítka ani psací pole.
    #[test]
    fn long_question_keeps_the_buttons_in_sight() {
        let (parts, _inputs) = fake_parts("okno-dlouha-otazka");
        parts.feed.push(Kind::User, "zapiš to do souboru");
        let detail = "řádek souboru\n".repeat(100);
        let feed = parts.feed.clone();
        feed.ask("Mám použít nástroj write_file?", Some(&detail), true, false);
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut app = App::new(parts, Arc::default());
        // Nejmenší okno, na jaké se dá zmenšit.
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(720.0, 460.0));
        let mut frame = || {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.whole(ui));
            out.textures_delta.clear();
            out.shapes
        };
        fn seen(shape: &egui::Shape, clip: egui::Rect, all: &mut Vec<String>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| seen(s, clip, all)),
                egui::Shape::Text(t) => {
                    let first = t.pos + vec2(4.0, 4.0);
                    if clip.contains(first) {
                        all.push(t.galley.text().into());
                    }
                }
                _ => {}
            }
        }
        // Panel si výšku srovná až během několika snímků.
        for _ in 0..4 {
            frame();
        }
        let mut all = Vec::new();
        for shape in frame() {
            seen(&shape.shape, shape.clip_rect.intersect(screen), &mut all);
        }
        for text in [
            "Mám použít nástroj write_file?",
            "Souhlasím a už se neptej",
            "Napište Luně",
        ] {
            assert!(all.iter().any(|t| t.contains(text)), "{text}: {all:?}");
        }
    }

    /// Text nakreslený v okně, i ten, který je zčásti nebo celý za okrajem své plochy.
    #[derive(Debug, Clone)]
    pub struct Seen {
        pub text: String,
        pub rect: egui::Rect,
        pub clip: egui::Rect,
        /// Text se nevešel a končí třemi tečkami.
        pub cut: bool,
    }

    /// Všechno, co je v okně napsané.
    pub(super) fn texts_in(app: &mut App, ctx: &egui::Context, size: egui::Vec2) -> Vec<Seen> {
        drawn(app, ctx, size).0
    }

    /// Texty a plochy v okně. Panely si místo srovnají až během několika snímků.
    fn drawn(app: &mut App, ctx: &egui::Context, size: egui::Vec2) -> Drawn {
        drawn_by(ctx, size, |ui| app.whole(ui))
    }

    pub type Drawn = (Vec<Seen>, Vec<egui::Rect>);

    /// Totéž pro jakékoli okno, `paint` ho nakreslí.
    pub fn drawn_by(
        ctx: &egui::Context,
        size: egui::Vec2,
        mut paint: impl FnMut(&mut Ui),
    ) -> Drawn {
        fn collect(shape: &egui::Shape, clip: egui::Rect, all: &mut Drawn) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, clip, all)),
                // Co je odrolované, na obrazovce není.
                egui::Shape::Rect(r) if r.rect.intersects(clip) => {
                    let y = r.rect.y_range().intersection(clip.y_range());
                    all.1.push(egui::Rect::from_x_y_ranges(r.rect.x_range(), y));
                }
                egui::Shape::Text(t) => {
                    let mut rect = t.galley.rect.translate(t.pos.to_vec2());
                    // Mezi ostatními na řádku začíná text odsazením, které nic nezakrývá.
                    let starts = t.galley.rows.iter();
                    let starts = starts.filter_map(|r| Some(r.pos.x + r.row.glyphs.first()?.pos.x));
                    if let Some(left) = starts.min_by(f32::total_cmp) {
                        rect.min.x = rect.min.x.max(t.pos.x + left);
                    }
                    all.0.push(Seen {
                        text: t.galley.text().into(),
                        rect,
                        clip,
                        cut: t.galley.elided,
                    });
                }
                _ => {}
            }
        }
        let mut all = Drawn::default();
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, &mut paint);
            out.textures_delta.clear();
            all = Drawn::default();
            for shape in out.shapes {
                collect(&shape.shape, shape.clip_rect, &mut all);
            }
        }
        all
    }

    /// Texty, které jsou v obou jazycích stejné. Porovnávají se bez čísel a znamének na krajích.
    const SAME: &[&str] = &[
        "Luna",
        "Claude",
        "Claude Desktop",
        "Proton",
        "Model",
        "s",
        "min",
        "data/zalohy",
        "https://calendar.proton.me",
    ];

    /// Obsah textových polí. Pole si dlouhý text posouvá samo.
    const FIELDS: &[&str] = &[
        "Discord, Slack, WhatsApp, Telegram, Signal",
        "npx -y @modelcontextprotocol/server-filesystem C:\\Dokumenty",
    ];

    /// Co do okna vložila zkouška, a slova, která Luna poznává jen česky.
    const DATA: &[&str] = &[
        "Má rád kávu bez cukru",
        "pracovní režim",
        "kompík",
        "Hoď mi to vedle",
        "Zavři kalkulátor",
        "Zalít kytky",
        "„Luno“",
        "“Luno”",
        "Luno",
        "Vlna",
        "Pšt",
        "jan@proton.me",
        "pane",
    ];

    /// Okno s prázdnou Lunou, s Lunou plnou údajů a s rozdělaným doladěním a čtením hlasu.
    fn scenes(name: &str) -> Vec<App> {
        let bare = |name: String| App::new(fake_parts(&name).0, Arc::default());
        let empty = bare(format!("{name}-prazdne"));

        let mut full = bare(format!("{name}-plne"));
        let parts = &full.parts;
        let tools = &parts.tools;
        let now = Now::local();
        tools
            .memory
            .remember("Má rád kávu bez cukru.", &[])
            .unwrap();
        let close = crate::tools::Action::CloseApp("discord".into());
        tools.learned.nickname("kompík", "Discord").unwrap();
        tools
            .learned
            .teach("pracovní režim", vec![close.clone()])
            .unwrap();
        let scope = crate::consent::Scope::of(&close, Some("Discord"), false);
        tools.grants.allow(std::slice::from_ref(&scope), false);
        tools.grants.allow(&[scope], true);
        let lesson = Report {
            at: now.stamp(),
            vet: 23,
            nove: Vec::new(),
            nejde: vec!["Zavři kalkulátor".into()],
        };
        tools.db.save(reflection::REPORTS, &[lesson]).unwrap();
        for (days, why) in [
            (0, "potřebuje internet nebo víc kroků"),
            (1, "místní model je vypnutý"),
            (2, "nejasný povel"),
            (2, "nejasný povel"),
            (9, "odpovědi má na starosti Claude"),
            (16, "místní model selhal"),
            (23, "minule jsem se v tom spletla"),
        ] {
            let at = now.stamp() - days * crate::clock::DAY;
            tools.db.record_at(at, "uživatel", "Hoď mi to vedle");
            let handed = format!("{why}: Hoď mi to vedle");
            tools.db.record_at(at, crate::db::HANDOFF, &handed);
        }
        for kdo in [
            Who::Pevne,
            Who::Pevne,
            Who::Mistni,
            Who::Mistni,
            Who::Claude,
        ] {
            tools.pace.add(Turn {
                kdy: now.stamp(),
                kdo,
                proc: String::new(),
                hlas: Some(Voiced {
                    ticho: 510,
                    prepis: 280,
                    reci: 140,
                }),
                mysleni: 620,
            });
        }
        tools
            .reminders
            .add(
                now.stamp() + 7200,
                "Zalít kytky",
                Repeat::Jednou,
                false,
                now,
            )
            .unwrap();
        tools
            .proton
            .set_calendar("https://calendar.proton.me/a")
            .unwrap();
        tools.proton.set_mail("jan@proton.me", "tajne", 0).unwrap();
        parts
            .store
            .change(|s| {
                s.limit_mesicne = 0.0;
                s.claude_desktop = true;
                s.telefon = true;
                s.telefon_mimo_domov = true;
                s.telefon_tunel = true;
                s.hlas_jmeno = "F1".into();
                s.muj_hlas.insert("vlna".into(), "Luno".into());
                s.pst_sirsi = true;
            })
            .unwrap();
        full.before = parts.store.get();
        full.draft = full.before.clone();

        let tuned = bare(format!("{name}-doladeni"));
        let ear = &tuned.parts.ear;
        ear.tune(crate::local::rules(Arc::clone(&tuned.parts.tools)));
        ear.change_tuning(|t| {
            for text in ["Luno.", "Vlna."] {
                t.hear(&[], 16000, Some(text.into()), Instant::now());
            }
        });
        let model = std::env::current_exe().unwrap().display().to_string();
        let with_model = |app: &App| {
            let store = &app.parts.store;
            store
                .change(|s| s.poznat_hlas_model = model.clone())
                .unwrap();
        };
        with_model(&tuned);
        tuned.parts.ear.read();

        let mut known = bare(format!("{name}-hlas"));
        with_model(&known);
        known.parts.store.change(|s| s.poznat_hlas = true).unwrap();
        known.before = known.parts.store.get();
        known.draft = known.before.clone();
        known
            .parts
            .ear
            .recognise(Some(voiceprint::sample(1.0, 1.0).0));
        vec![empty, full, tuned, known]
    }

    pub(super) fn speak(app: &App, lang: Lang) {
        app.parts.store.change(|s| s.jazyk = lang).unwrap();
    }

    const TABS: [Tab; 3] = [Tab::Settings, Tab::Memory, Tab::Overview];

    #[test]
    fn every_tab_speaks_english() {
        let ctx = egui::Context::default();
        dress(&ctx);
        let all = vec2(1120.0, 9000.0);
        let mut wrong = std::collections::BTreeSet::new();
        for mut app in scenes("okno-anglicky") {
            for tab in TABS {
                app.tab = tab;
                speak(&app, Lang::Cs);
                let czech = texts_in(&mut app, &ctx, all);
                speak(&app, Lang::En);
                let english = texts_in(&mut app, &ctx, all);
                assert!(czech.len() > 15 && english.len() > 15, "{tab:?}");
                for seen in &english {
                    let said = DATA
                        .iter()
                        .fold(seen.text.clone(), |rest, data| rest.replace(data, " "));
                    let bare = said.trim_matches(|c: char| !c.is_alphabetic());
                    let same = czech.iter().any(|c| c.text == seen.text);
                    let kept = SAME.contains(&bare) || FIELDS.contains(&seen.text.as_str());
                    if bare.is_empty() || kept {
                        continue;
                    }
                    if same || reply::tests::czech_left(&said, &[]) {
                        wrong.insert(format!("{tab:?}: {}", seen.text));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn switching_the_language_shows_at_once() {
        let (parts, _inputs) = fake_parts("okno-jazyk-hned");
        let store = parts.store.clone();
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut app = App::new(parts, Arc::default());
        app.tab = Tab::Settings;
        app.text = "rozepsaná věta".into();
        let mut hand = Hand { ctx, app };
        let open = hand.find("Čeština").unwrap();
        hand.click(open);
        let english = hand.find("English").unwrap();
        hand.click(english);
        assert_eq!(store.get().jazyk, Lang::En);
        let next = hand.frame(Vec::new());
        let headings = next.iter().filter(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text() == "Settings",
            _ => false,
        });
        assert_eq!(headings.count(), 2, "nadpis a položka v panelu");
        assert_eq!(hand.app.tab, Tab::Settings);
        assert_eq!(hand.app.text, "rozepsaná věta");
    }

    /// Co v okně přesahuje do stran, je zkrácené nebo leží přes jiný text. `fields`: obsah polí.
    pub(super) fn misfits(
        app: &mut App,
        ctx: &egui::Context,
        size: egui::Vec2,
        fields: &[&str],
    ) -> Vec<String> {
        misfits_among(drawn(app, ctx, size), fields)
    }

    pub fn misfits_among((mut all, areas): Drawn, fields: &[&str]) -> Vec<String> {
        let mut wrong = Vec::new();
        all.retain(|s| !s.text.trim().is_empty() && s.clip.intersects(s.rect));
        for (i, seen) in all.iter().enumerate() {
            let (rect, clip) = (seen.rect.shrink(1.0), seen.clip);
            let is_field = fields.contains(&seen.text.as_str());
            let is_out = rect.left() < clip.left() || rect.right() > clip.right();
            if (is_out || seen.cut) && !is_field {
                wrong.push(format!("přesahuje: {}", seen.text));
            }
            // Do stran leží text v tlačítku nebo na kartě celý a ukazatele vedle něj se nedotkne.
            let crossed = |a: &&egui::Rect| {
                a.width() > 5.0
                    && a.intersects(rect)
                    && (a.left() > rect.left() || a.right() < rect.right())
            };
            if let Some(area) = areas.iter().find(crossed)
                && !is_field
            {
                wrong.push(format!("přes okraj plochy {area:?}: {}", seen.text));
            }
            for other in &all[i + 1..] {
                if rect.intersects(other.rect.shrink(1.0)) {
                    wrong.push(format!("přes sebe: {} × {}", seen.text, other.text));
                }
            }
        }
        wrong
    }

    /// V nejužším okně se nic nepřekrývá a nepřesahuje do stran.
    #[test]
    fn english_fits_the_window() {
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut wrong = std::collections::BTreeSet::new();
        for mut app in scenes("okno-uzke") {
            for (lang, tab) in [Lang::Cs, Lang::En]
                .into_iter()
                .flat_map(|lang| TABS.map(|tab| (lang, tab)))
            {
                app.tab = tab;
                speak(&app, lang);
                // Nejmenší okno a k němu stejně široké, ve kterém jsou vidět i karty pod okrajem.
                for size in [vec2(720.0, 460.0), vec2(720.0, 12_000.0)] {
                    let found = misfits(&mut app, &ctx, size, FIELDS);
                    wrong.extend(found.into_iter().map(|w| format!("{lang:?} {tab:?} {w}")));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Tlačítka mluví za uživatele. Anglická věta musí udělat totéž co česká.
    #[test]
    fn buttons_say_the_same_in_english() {
        let (parts, mut inputs) = fake_parts("okno-tlacitka");
        let mut app = App::new(parts, Arc::default());
        app.tab = Tab::Overview;
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut hand = Hand { ctx, app };
        let mut press = |lang, tab, button: &str| {
            speak(&hand.app, lang);
            hand.app.tab = tab;
            let at = hand.find(button).unwrap();
            hand.click(at);
            match inputs.try_recv() {
                Ok(Input::Line(said)) => said,
                _ => panic!("{button} nic neřeklo"),
            }
        };
        for (tab, czech, english) in [
            (Tab::Overview, "Zkontrolovat", "Run the check"),
            (
                Tab::Overview,
                "Říct týdenní souhrn",
                "Say the weekly summary",
            ),
            (Tab::Memory, "Vyhodnotit teď", "Review now"),
        ] {
            let cs = press(Lang::Cs, tab, czech);
            let en = press(Lang::En, tab, english);
            assert_eq!(reply::language(&en), Lang::En, "{en}");
            let meant = crate::mixed::templates::find(&en).unwrap();
            assert_eq!(meant.to_lowercase(), cs.to_lowercase());
        }
    }

    #[test]
    fn language_can_be_switched_in_settings() {
        let (parts, _inputs) = fake_parts("okno-jazyk");
        let store = parts.store.clone();
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut app = App::new(parts, Arc::default());
        app.tab = Tab::Settings;
        let mut hand = Hand { ctx, app };
        assert!(hand.find("Jazyk aplikace").is_some());
        let open = hand.find("Čeština").unwrap();
        hand.click(open);
        let english = hand.find("English").unwrap();
        hand.click(english);
        assert!(hand.find("App language").is_some());
        assert!(hand.find("Jazyk aplikace").is_none());
        assert_eq!(store.get().jazyk, Lang::En);
    }

    #[test]
    fn start_after_sign_in_is_offered_once() {
        // Kdo ho už zapnuté má, tomu se nenabízí. „Zapnout“ by sáhlo do registru.
        if autostart::is_on() {
            return;
        }
        let (mut parts, _inputs) = fake_parts("okno-nabidka");
        parts.startup = "luna.exe".into();
        let db = parts.tools.db.clone();
        let ctx = egui::Context::default();
        dress(&ctx);
        let app = App::new(parts, Arc::default());
        let mut hand = Hand { ctx, app };
        let no = hand.find("Ne, díky").unwrap();
        hand.click(no);
        assert!(hand.find("Ne, díky").is_none());
        assert_eq!(db.load::<bool>(talk::OFFERED).unwrap(), [true]);
        assert!(!autostart::is_on());
    }

    /// Celé okno se vykreslí mimo obrazovku do složky `LUNA_OKNO`, bez převzetí klávesnice.
    #[test]
    #[ignore = "otevře okno mimo obrazovku"]
    fn window_is_painted() {
        let dir = std::path::PathBuf::from(std::env::var("LUNA_OKNO").unwrap());
        let (mut parts, _inputs) = fake_parts("okno-obrazky");
        // S `LUNA_JAZYK=en` anglicky, pro README.
        let english = std::env::var("LUNA_JAZYK").is_ok_and(|l| l == "en");
        let said =
            move |czech: &'static str, english_text| if english { english_text } else { czech };
        if english {
            parts.store.change(|s| s.jazyk = Lang::En).unwrap();
        }
        let feed = parts.feed.clone();
        feed.push(
            Kind::Note,
            said(
                "Claude je připojený (claude-sonnet-5-6).",
                "Claude is connected (claude-sonnet-5-6).",
            ),
        );
        feed.push(Kind::User, said("Kolik je hodin?", "What time is it?"));
        feed.answer(said("Je 14:32.", "It is 14:32."), false, false);
        feed.push(
            Kind::Phone,
            said(
                "Připomeň mi večer popelnice",
                "Remind me about the bins tonight",
            ),
        );
        feed.answer(
            said(
                "Připomenu dnes v 19:00: popelnice.",
                "I will remind you today at 19:00: the bins.",
            ),
            false,
            false,
        );
        feed.push(Kind::User, said("Naplánuj mi třídenní cestu do Itálie autem, nechci řídit víc než pět hodin denně a rád bych viděl moře.", "Plan a three-day trip to Italy by car. I do not want to drive more than five hours a day and I would like to see the sea."));
        feed.push(
            Kind::Note,
            said(
                "Předávám Claudovi: delší plánování",
                "Passing it to Claude: longer planning",
            ),
        );
        feed.answer(said("První den dojeďte do Villachu, je to asi pět hodin. Druhý den pokračujte do Benátek a odpoledne na pláž v Lidu. Třetí den zbývá Rimini, kde se dá koupat hned u hotelu.", "On the first day drive to Villach, about five hours. On the second day continue to Venice and spend the afternoon on the Lido beach. The third day is for Rimini, where you can swim right by the hotel."), true, false);
        feed.push(
            Kind::Problem,
            said(
                "Hex neběží. Zatím můžete psát, hlas se připojí sám.",
                "Hex is not running. You can type for now, voice will connect by itself.",
            ),
        );
        feed.push(
            Kind::User,
            said(
                "Jak si vezmu změny z gitu?",
                "How do I get the changes from git?",
            ),
        );
        for piece in markdown::pieces(said(
            "Stačí **dva kroky**, víc je v [návodu](https://git-scm.com/docs):\n\n1. Otevřete složku projektu.\n\
             2. Spusťte `git pull`\n   - s čistou složkou\n\n```powershell\ncd Z:\\Projekt\ngit pull\n```\n\n\
             | Příkaz | Co udělá |\n|---|---|\n| fetch | jen stáhne |\n| pull | stáhne a *sloučí* |\n\n\
             > Rozdělanou práci nejdřív uložte.",
            "**Two steps** are enough, there is more in the [manual](https://git-scm.com/docs):\n\n1. Open the project folder.\n\
                 2. Run `git pull`\n   - with a clean folder\n\n```powershell\ncd Z:\\Project\ngit pull\n```\n\n\
                 | Command | What it does |\n|---|---|\n| fetch | only downloads |\n| pull | downloads and *merges* |\n\n\
                 > Save your unfinished work first.",
        )) {
            let follows = feed.entries().last().is_some_and(|e| e.kind == Kind::Luna);
            feed.reply(&piece, true, follows);
        }
        feed.push(
            Kind::User,
            said("Smaž dočasné soubory", "Delete the temporary files"),
        );
        feed.answer(
            said("Mám spustit příkaz?", "Should I run the command?"),
            true,
            false,
        );
        feed.ask(
            said("Mám spustit příkaz?", "Should I run the command?"),
            Some("Remove-Item $env:TEMP\\* -Recurse"),
            true,
            true,
        );
        parts.hud.set(
            State::Confirm,
            said("smazat dočasné soubory", "delete the temporary files"),
        );
        let close = crate::tools::Action::CloseApp("discord".into());
        let scope = crate::consent::Scope::of(&close, Some("Discord"), false);
        parts
            .tools
            .grants
            .allow(std::slice::from_ref(&scope), false);
        parts.tools.grants.allow(&[scope], true);
        parts
            .tools
            .memory
            .remember(
                said(
                    "Uživatel má rád kávu bez cukru.",
                    "The user likes coffee without sugar.",
                ),
                &[],
            )
            .unwrap();
        let lesson = Report {
            at: Now::local().stamp(),
            vet: 23,
            nove: vec![
                "„Pusť mi muzičku“ znamená „Pusť hudbu“.".into(),
                "Uživatel chce, aby Luna odpovídala stručněji.".into(),
            ],
            nejde: vec!["„Zavři kalkulátor“".into()],
        };
        parts.tools.db.save(reflection::REPORTS, &[lesson]).unwrap();
        parts.spending.add(4.2);
        for (days, why, said) in [
            (
                0,
                "potřebuje internet nebo víc kroků",
                said("Jaké jsou dnes zprávy?", "What is in the news today?"),
            ),
            (
                1,
                "potřebuje internet nebo víc kroků",
                "Kdo vyhrál včerejší zápas?",
            ),
            (2, "nejasný povel", "Hoď mi to vedle"),
            (3, "nejasný povel", "Hoď mi to vedle."),
            (9, "nejasný povel", "Udělej to jako minule"),
            (10, "přál jste si to", "Naplánuj mi cestu do Itálie"),
            (
                17,
                "dlouhá odpověď",
                "Vysvětli mi podrobně, jak funguje tepelné čerpadlo",
            ),
        ] {
            let at = Now::local().stamp() - days * crate::clock::DAY;
            parts.tools.db.record_at(at, "uživatel", said);
            parts.tools.db.record_at(at, "uživatel", "zesil");
            parts
                .tools
                .db
                .record_at(at, crate::db::HANDOFF, &format!("{why}: {said}"));
        }
        planning::sample(&parts.tools);
        for (days, talk) in [
            (
                12,
                &[
                    said(
                        "Luno, jak se vaří svíčková?",
                        "Luna, how do you cook a sirloin?",
                    ),
                    said(
                        "Hovězí se naloží do zeleniny a den odpočívá.",
                        "Marinate the beef with vegetables and let it rest for a day.",
                    ),
                ][..],
            ),
            (
                3,
                &[
                    said("Napiš mi vtip o hrochovi", "Tell me a joke about a hippo"),
                    said("Hroch jde k zubaři…", "A hippo goes to the dentist…"),
                ],
            ),
            (
                1,
                &[
                    said(
                        "Jaké bude zítra počasí v Brně?",
                        "What will the weather be in Brno tomorrow?",
                    ),
                    said(
                        "Zítra bude v Brně polojasno, ráno minus dva stupně a odpoledne kolem čtyř.",
                        "Tomorrow will be partly cloudy in Brno, minus two in the morning and about four in the afternoon.",
                    ),
                    said("a v neděli", "and on Sunday"),
                    said(
                        "V neděli se zatáhne a večer začne sněžit.",
                        "On Sunday it will cloud over and start snowing in the evening.",
                    ),
                ],
            ),
            (
                0,
                &[
                    said(
                        "Přelož mi do angličtiny: dobrou noc",
                        "Translate into Czech: good night",
                    ),
                    said("Good night.", "Dobrou noc."),
                ],
            ),
        ] {
            for (i, text) in talk.iter().enumerate() {
                let at = Now::local().stamp() - days * crate::clock::DAY - 7200 + i as i64;
                let who = if i % 2 == 0 { "uživatel" } else { "Luna" };
                parts.tools.db.record_at(at, who, text);
            }
        }
        for (kdo, mysleni) in [
            (Who::Pevne, 5),
            (Who::Pevne, 9),
            (Who::Mistni, 620),
            (Who::Mistni, 480),
            (Who::Claude, 3100),
        ] {
            parts.tools.pace.add(Turn {
                kdy: Now::local().stamp(),
                kdo,
                proc: "delší plánování".into(),
                hlas: Some(Voiced {
                    ticho: 510,
                    prepis: 280,
                    reci: 140,
                }),
                mysleni,
            });
        }
        parts
            .ear
            .tune(crate::local::rules(Arc::clone(&parts.tools)));
        parts.ear.change_tuning(|t| {
            for text in ["Luno.", "Vuno.", "Vlna."] {
                t.hear(&[], 16000, Some(text.into()), Instant::now());
            }
        });
        let history = parts.tools.db.clone();
        let found = crate::history::talks(&history, said("Brně", "Brno"))
            .unwrap()
            .remove(0);
        parts.startup = "luna.exe".into();
        let ear = parts.ear.clone();
        let shared = Arc::new(Shared {
            quiet: true,
            ..Shared::default()
        });
        let (remote, feed, learned) = (Arc::clone(&shared), feed.clone(), parts.store.clone());
        // bez odpovědi: okno
        let _painter = std::thread::spawn(move || {
            let ctx = loop {
                std::thread::sleep(Duration::from_millis(100));
                if let Some(ctx) = remote.ctx.lock().unwrap().clone() {
                    break ctx;
                }
            };
            let shot = |name: &str| {
                let file = dir.join(format!("{name}.png"));
                std::thread::sleep(Duration::from_millis(700));
                let (done, wait) = std::sync::mpsc::channel();
                let picture = move |image: Arc<egui::ColorImage>| {
                    let _ = done.send(image);
                };
                ctx.request_screenshot(picture);
                ctx.request_repaint();
                let image = wait.recv_timeout(Duration::from_secs(5)).unwrap();
                let bytes = image.pixels().iter().flat_map(|p| p.to_array()).collect();
                let size = tiny_skia::IntSize::from_wh(image.width() as u32, image.height() as u32);
                let map = tiny_skia::Pixmap::from_vec(bytes, size.unwrap()).unwrap();
                map.save_png(file).unwrap();
            };
            feed.works(vec![
                crate::feed::Work {
                    id: 1,
                    label: said(
                        "Kreslím obrázek: hroch v řece při západu slunce",
                        "Drawing a picture: a hippo in a river at sunset",
                    )
                    .into(),
                    progress: said("krok 5 z 8", "step 5 of 8").into(),
                    seconds: 23,
                },
                crate::feed::Work {
                    id: 2,
                    label: said("Hledám v dokumentech", "Searching the documents").into(),
                    progress: String::new(),
                    seconds: 71,
                },
            ]);
            for (tab, name) in [
                (Tab::Talk, "rozhovor"),
                (Tab::Settings, "nastaveni"),
                (Tab::Memory, "pamet"),
                (Tab::Overview, "prehled"),
                (Tab::Plan, "plan"),
            ] {
                *remote.wanted.lock().unwrap() = Some(tab);
                ctx.request_repaint();
                shot(name);
            }
            // Obrázek z vlastního souboru, nebo barevný přechod.
            let picture = std::env::var("LUNA_OBRAZEK").map_or_else(
                |_| {
                    tiny_skia::Pixmap::new(900, 600)
                        .unwrap()
                        .encode_png()
                        .unwrap()
                },
                |file| std::fs::read(file).unwrap(),
            );
            let path = Some("C:/hroch.png".to_string());
            feed.settled();
            feed.works(Vec::new());
            *remote.wanted.lock().unwrap() = Some(Tab::Talk);
            shot("odpoved");
            *remote.past.lock().unwrap() = Some(1);
            shot("starsi");
            crate::history::labels::pin(&history, &found, true).unwrap();
            *remote.query.lock().unwrap() = Some(said("poča", "wea").into());
            *remote.menu.lock().unwrap() = true;
            shot("hledani");
            *remote.query.lock().unwrap() = Some(String::new());
            *remote.past.lock().unwrap() = None;
            feed.clear();
            feed.answer(
                "2 z 15: „Luno, kolikátého je dnes?“\nŘekněte ji z větší dálky, třeba od dveří.",
                false,
                false,
            );
            *remote.wanted.lock().unwrap() = Some(Tab::Talk);
            shot("zkouska");
            *remote.query.lock().unwrap() = Some(String::new());
            shot("nabidka");
            feed.push(Kind::User, "Nakresli hrocha v řece");
            feed.picture("hroch v řece", &Arc::new(picture), path, String::new());
            feed.answer("Hotovo, tady je obrázek.", false, false);
            *remote.wanted.lock().unwrap() = Some(Tab::Talk);
            shot("obrazek");
            *remote.wanted.lock().unwrap() = Some(Tab::Plan);
            for (view, name) in [
                (planning::View::Tasks, "uprava"),
                (planning::View::Habits, "navyky"),
                (planning::View::Projects, "projekty"),
                (planning::View::Time, "cas"),
                (planning::View::Agenda, "kalendar"),
            ] {
                *remote.view.lock().unwrap() = Some(view);
                shot(name);
            }
            // Celý přehled i s kartami pod okrajem.
            let size = |height| ViewportCommand::InnerSize(egui::vec2(920.0, height));
            ctx.send_viewport_cmd(size(3200.0));
            *remote.wanted.lock().unwrap() = Some(Tab::Overview);
            shot("prehled-cely");
            ctx.send_viewport_cmd(size(680.0));
            // Naučená slova po dokončeném doladění.
            ear.change_tuning(Tuning::stop);
            *remote.wanted.lock().unwrap() = Some(Tab::Settings);
            shot("doladeno");
            learned
                .change(|s| ear.tuning().unwrap().learned().unwrap().save(s))
                .unwrap();
            ear.close_tuning();
            shot("naucene");
            // Čtení vět a hotový otisk hlasu.
            let anything = std::env::current_exe().unwrap().display().to_string();
            learned.change(|s| s.poznat_hlas_model = anything).unwrap();
            ctx.send_viewport_cmd(size(1000.0));
            ear.read();
            shot("cteni");
            ear.stop_reading();
            ear.recognise(Some(voiceprint::sample(1.0, 1.0).0));
            learned.change(|s| s.poznat_hlas = true).unwrap();
            shot("poznat");
            ctx.send_viewport_cmd(size(680.0));
            feed.settled();
            feed.clear();
            *remote.wanted.lock().unwrap() = Some(Tab::Talk);
            shot("prazdne");
            // Křížek okno jen schová a jde znovu otevřít.
            let visible = || {
                std::thread::sleep(Duration::from_millis(400));
                let title: Vec<u16> = "Luna zkouška\0".encode_utf16().collect();
                // SAFETY: název je ukončený nulou.
                unsafe {
                    let window = FindWindowW(std::ptr::null(), title.as_ptr());
                    !window.is_null() && IsWindowVisible(window) != 0
                }
            };
            let memory = || {
                let pid = sysinfo::get_current_pid().unwrap();
                let mut system = sysinfo::System::new().unwrap();
                system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
                let me = system.process(pid).unwrap();
                (me.memory() >> 20, me.accumulated_cpu_time())
            };
            assert!(visible());
            for _ in 0..3 {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                ctx.request_repaint();
                assert!(!visible());
                *remote.wanted.lock().unwrap() = Some(Tab::Talk);
                ctx.request_repaint();
                assert!(visible());
            }
            let open = memory();
            std::thread::sleep(Duration::from_secs(5));
            println!("otevřené: {open:?} MB a ms, po 5 s {:?}", memory());
            ctx.send_viewport_cmd(ViewportCommand::Close);
            ctx.request_repaint();
            assert!(!visible());
            let hidden = memory();
            std::thread::sleep(Duration::from_secs(5));
            println!("schované: {hidden:?}, po 5 s {:?}", memory());
            std::process::exit(0);
        });
        let mut options = options();
        options.centered = false;
        options.viewport = options
            .viewport
            .with_title("Luna zkouška")
            .with_position([-5000.0, 100.0])
            .with_active(false)
            .with_taskbar(false);
        run(parts, shared, options).unwrap();
    }
}
