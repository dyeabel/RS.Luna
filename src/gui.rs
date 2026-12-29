//! Okno Luny: rozhovor s psaním, nastavení, paměť a přehled. Otevírá se z ikony u hodin.
//!
//! Vznikne až při prvním otevření. Křížek ho jen schová, Luna běží dál.

mod filling;
mod planning;
mod talk;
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
    reflection::{self, Report},
    reply::{self, Lang},
    router::{Phase, Router},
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
            // bez odpovědi: okno
            std::thread::spawn(move || {
                let hud = parts.hud.clone();
                if let Err(e) = run(parts, shared, options()) {
                    problem!("okno Luny: {e}");
                    hud.set(State::Error, "Okno se nepodařilo otevřít");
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
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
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
    learned: Vec<String>,
    lessons: Vec<Report>,
    /// Kdy byla poslední záloha, nebo proč se nepovedla.
    backup: Option<Result<String, String>>,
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
            learned: self.parts.tools.learned.overview(),
            backup: Some(self.parts.tools.backup.status()),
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
        if side_button(ui, icons::NEW, "Nová konverzace", false, ACCENT) {
            self.begin();
        }
        let tabs = [
            (Tab::Talk, icons::TALK, "Rozhovor"),
            (Tab::Plan, icons::PLAN, "Plán"),
            (Tab::Memory, icons::MEMORY, "Paměť"),
            (Tab::Overview, icons::OVERVIEW, "Přehled"),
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
                if side_button(ui, icons::SETTINGS, "Nastavení", on, DIM) {
                    self.tab = Tab::Settings;
                }
                let private = self.parts.store.is_anonymous();
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    let mut on = private;
                    if switch(ui, &mut on, "Anonymní režim").changed() {
                        self.parts.send(Input::Anonymous(on));
                    }
                    ui.label(RichText::new("Anonymně").color(if private { WARN } else { DIM }))
                        .on_hover_text("Nic z rozhovoru se neuloží a po vypnutí se zapomene.");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if talk::icon_button(ui, icons::QUIT, 17.0, "Ukončit Lunu").clicked() {
                            self.parts.send(Input::Quit);
                        }
                    });
                });
            });
        self.past(ui);
    }

    fn settings(&mut self, ui: &mut Ui) {
        ui.heading("Nastavení");
        let note = match &self.refused {
            Some((_, why)) => RichText::new(format!("Neuloženo: {why}")).color(BAD),
            None => RichText::new("Změny platí hned a ukládají se samy.").color(DIM),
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
        self.general(ui);
        self.guide(ui);
        self.permissions(ui);
        self.toolbox(ui);
        let s = &mut self.draft;
        card(ui, icons::MIC, "Poslouchání", |ui| {
            toggle(
                ui,
                &mut s.poslouchat_osloveni,
                "Poslouchat na „Luno“",
                "Mikrofon zpracovává jen tento počítač.",
            );
            toggle(
                ui,
                &mut s.spoustet_hex,
                "Spouštět i Hex",
                "Přepisuje řeč. Když po spuštění Luny neběží, otevře ho sama.",
            );
            row(
                ui,
                "Poslouchat dál bez oslovení",
                "Kolik sekund ticha rozhovor vydrží. Nula znamená oslovit vždy.",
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
                "Čekat na dokončení myšlenky",
                "Kolik sekund počkat po delší větě. Jasný povel nečeká.",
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
                "Cinknout na začátku a na konci",
                "Tichý tón nahoru, když Luna začne poslouchat, a dolů, když přestane.",
            );
            toggle(
                ui,
                &mut s.zvuk_premysleni,
                "Ťuknout, když odpověď trvá",
                "Po sekundě čekání a pak každé čtyři sekundy, ať víte, že na ní Luna pracuje.",
            );
            toggle(
                ui,
                &mut s.ztisit_hudbu,
                "Ztišit hudbu při rozhovoru",
                "Když mluvíte nebo Luna odpovídá. Hovor v Teams a podobně se neztišuje.",
            );
            row(
                ui,
                "Klávesa pro mluvení",
                "Držte ji a mluvte. Zároveň Lunu přeruší.",
                |ui| {
                    let names = ["RCtrl", "RShift", "F9", "F13", "ScrollLock"];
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
        });
        tuning(ui, &self.parts, s);
        recognition(ui, &self.parts, s);
        let mut try_voice = false;
        card(ui, icons::SPEAKER, "Hlas", |ui| {
            toggle(ui, &mut s.hlas, "Odpovídat nahlas", "");
            row(
                ui,
                "Hlas",
                "Kromě Jakuba potřebují stažené hlasy Supertonic.",
                |ui| {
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
            row(ui, "Rychlost řeči", "", |ui| {
                ui.add(
                    Slider::new(&mut s.rychlost_reci, 0.5..=2.0)
                        .step_by(0.05)
                        .fixed_decimals(2),
                );
            });
            if s.hlas_jmeno == WINDOWS_VOICE {
                row(
                    ui,
                    "Výška hlasu",
                    "Nižší číslo znamená hlubší hlas.",
                    |ui| {
                        ui.add(
                            Slider::new(&mut s.vyska_hlasu, 0.0..=2.0)
                                .step_by(0.05)
                                .fixed_decimals(2),
                        );
                    },
                );
            }
            try_voice = ui.button("Vyzkoušet hlas").clicked();
        });
        card(ui, icons::PERSON, "O vás", |ui| {
            row(
                ui,
                "Oslovení",
                "Jak vás má oslovovat, prázdné znamená nijak. Platí od nové konverzace.",
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.osloveni).desired_width(200.0));
                },
            );
            row(ui, "Povaha", "Platí od nové konverzace.", |ui| {
                styles(ui, s)
            });
            row(
                ui,
                "Město pro počasí",
                "Posílá se službě Open-Meteo, prázdné znamená počasí nehlásit.",
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.mesto).desired_width(200.0));
                },
            );
        });
        card(ui, icons::CLAUDE, "Claude", |ui| {
            row(ui, "Model", "Platí od nové konverzace.", |ui| {
                claude_model(ui, s)
            });
            row(
                ui,
                "Měsíční limit",
                "V dolarech, nula znamená bez limitu.",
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
        card(ui, icons::CHIP, "Místní model", |ui| {
            toggle(
                ui,
                &mut s.mistni_model,
                "Používat místní model",
                "Povely a otázky vyřizuje váš počítač zdarma.",
            );
            toggle(
                ui,
                &mut s.mistni_model_odpovida,
                "Odpovídat na otázky",
                "Claude pak dostane jen to, na co místní model nestačí.",
            );
            toggle(
                ui,
                &mut s.mistni_model_ve_hre,
                "Používat i při hře",
                "Zabírá paměť grafické karty.",
            );
            row(
                ui,
                "Uvolnit paměť karty",
                "Po kolika minutách nečinnosti, nula znamená nikdy.",
                |ui| {
                    ui.add(Slider::new(&mut s.mistni_model_uvolnit_po, 0..=120).suffix(" min"));
                },
            );
        });
        card(ui, icons::WEEK, "Kalendář", |ui| {
            row(
                ui,
                "Upozornit předem",
                "Kolik minut před začátkem události. Nula upozornění vypne.",
                |ui| {
                    ui.add(Slider::new(&mut s.kalendar_predem, 0..=120).step_by(5.0));
                },
            );
        });
        card(ui, icons::SHIELD, "Co smí", |ui| {
            toggle(
                ui,
                &mut s.terminal,
                "Příkazy v terminálu",
                "Každý až po vašem potvrzení.",
            );
            toggle(
                ui,
                &mut s.prevzeti_ovladani,
                "Pustit ovládání, když sáhnu na myš",
                "Stačí i klávesa. Luna přestane v okně klikat a psát.",
            );
            toggle(
                ui,
                &mut s.herni_povely,
                "Herní povely",
                "Když je vepředu hra, která má profil.",
            );
            toggle(
                ui,
                &mut s.upozorneni,
                "Sama upozornit",
                "Na plný disk, slabou baterii a dlouhé sezení.",
            );
            row(
                ui,
                "Ztlumit při soustředění",
                "Komu vypnout zvuk po „hodinu se soustředím“. Názvy oddělte čárkou.",
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.soustredeni_ztlumit).desired_width(260.0));
                },
            );
            toggle(
                ui,
                &mut s.ranni_prehled,
                "Ranní přehled",
                "Řekne ho sama, když ráno poprvé usednete k počítači.",
            );
        });
        card(ui, icons::LOCK, "Soukromí a učení", |ui| {
            toggle(
                ui,
                &mut s.uceni,
                "Učit se z rozhovorů",
                "Povely, vědomosti a co o sobě řeknete.",
            );
            toggle(
                ui,
                &mut s.wikipedie,
                "Ověřovat fakta ve Wikipedii",
                "Ven jde jen název článku a nejvýš jedno slovo, ne vaše věta. V anonymním režimu nic.",
            );
            toggle(
                ui,
                &mut s.zaznam,
                "Zapisovat, co se dělo",
                "Zůstává v tomto počítači.",
            );
            row(
                ui,
                "Mazat starší záznam",
                "Po kolika dnech, nula znamená nikdy.",
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.zaznam_dni)
                            .range(0..=3650)
                            .suffix(" dní"),
                    );
                },
            );
            row(
                ui,
                "Denní zálohy paměti",
                "Kolik jich držet, nula znamená nezálohovat.",
                |ui| {
                    ui.add(egui::DragValue::new(&mut s.zaloh).range(0..=60));
                },
            );
            ui.label(RichText::new("Složka záloh, nejlépe na jiném disku").color(DIM));
            ui.add(
                TextEdit::singleline(&mut s.zaloha_slozka)
                    .hint_text("data/zalohy")
                    .desired_width(f32::INFINITY),
            );
        });
        card(ui, icons::SCREEN, "Ukazatel v rohu obrazovky", |ui| {
            toggle(ui, &mut s.hud, "Ukazovat stav", "");
            toggle(ui, &mut s.hud_text, "I s textem", "");
            row(ui, "Umístění", "", |ui| {
                let corners = Corner::ALL.map(|c| (corner_name(c), c));
                pick(
                    ui,
                    "roh",
                    corner_name(s.hud_umisteni),
                    corners,
                    &mut s.hud_umisteni,
                );
            });
            row(ui, "Velikost", "", |ui| {
                ui.add(Slider::new(&mut s.hud_velikost, 0.5..=3.0).step_by(0.1));
            });
        });
        let mut startup = self.slow.startup;
        card(ui, icons::FOLDER, "Spouštění a soubory", |ui| {
            if toggle(
                ui,
                &mut startup,
                "Spouštět po přihlášení do Windows",
                "Poběží na pozadí, najdete ji u hodin.",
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
                "Na programování se ptát Claude Code",
                "Jede na vašem předplatném, ne na placeném API. Kód, na který se ptáte, odchází do \
                 Anthropicu. Musíte v něm být přihlášený.",
            );
            ui.collapsing("Cesty k modelům a hlasům", |ui| {
                for (name, path) in [
                    ("llama-server.exe", &mut s.mistni_model_server),
                    ("Model (.gguf)", &mut s.mistni_model_soubor),
                    ("Doplněk na obrázky (.gguf)", &mut s.mistni_model_obraz),
                    (
                        "Menší model pro plnou kartu (.gguf)",
                        &mut s.mistni_model_maly,
                    ),
                    ("Model na vývoj (.gguf)", &mut s.mistni_model_vyvoj),
                    ("Složka s vašimi projekty", &mut s.vyvoj_slozka),
                    ("Model na čtení skenů (.gguf)", &mut s.cteni_model),
                    ("Doplněk ke čtení skenů (.gguf)", &mut s.cteni_obraz),
                    (
                        "Model na klikání podle snímku (.gguf)",
                        &mut s.klikani_model,
                    ),
                    (
                        "Doplněk ke klikání podle snímku (.gguf)",
                        &mut s.klikani_obraz,
                    ),
                    ("Model na překlady (.gguf)", &mut s.preklad_model),
                    ("Složka s dokumenty k hledání", &mut s.dokumenty_slozka),
                    (
                        "Model na hledání v dokumentech (.gguf)",
                        &mut s.hledani_model,
                    ),
                    ("Program na obrázky (sd-cli.exe)", &mut s.obrazky_program),
                    ("Složka s modelem na obrázky", &mut s.obrazky_slozka),
                    ("Složka s modelem na úpravy obrázků", &mut s.obrazky_upravy),
                    ("Složka hlasů Supertonic", &mut s.hlas_slozka),
                ] {
                    ui.label(RichText::new(name).color(DIM));
                    ui.add(TextEdit::singleline(path).desired_width(f32::INFINITY));
                }
            });
            if ui.button("Otevřít soubor s nastavením").clicked() {
                open_file(&self.parts.store);
            }
        });
        if try_voice {
            self.parts.send(Input::TryVoice);
        }
    }

    /// Názvy jazyků zůstávají každý ve své řeči, aby je našel i ten, kdo té druhé nerozumí.
    fn general(&mut self, ui: &mut Ui) {
        let title = reply::Text("Obecné", "General").now();
        card(ui, icons::SETTINGS, title, |ui| {
            row(
                ui,
                reply::Text("Jazyk aplikace", "App language").now(),
                reply::Text(
                    "Odpovědi se řídí řečí vaší věty.",
                    "Replies follow the language you speak.",
                )
                .now(),
                |ui| {
                    let name = |lang| match lang {
                        Lang::Cs => "Čeština",
                        Lang::En => "English",
                    };
                    let choices = [Lang::Cs, Lang::En].map(|lang| (name(lang), lang));
                    let jazyk = &mut self.draft.jazyk;
                    pick(ui, "jazyk", name(*jazyk), choices, jazyk);
                },
            );
        });
    }

    /// Co Luna smí bez ptaní. Povolení se dávají jen odpovědí na otázku, tady se dají vzít.
    fn permissions(&mut self, ui: &mut Ui) {
        let grants = &self.parts.tools.grants;
        let all = grants.all();
        card(ui, icons::SHIELD, "Povolení", |ui| {
            if all.is_empty() {
                let text = RichText::new(
                    "Žádné. Co povolíte slovem „souhlasím“, si Luna pamatuje do vypnutí. Celý druh \
                     akcí povolí „souhlasím a už se neptej“, a to do konce rozhovoru.",
                );
                ui.add(egui::Label::new(text.color(DIM)).wrap());
                return;
            }
            for grant in &all {
                row(
                    ui,
                    &crate::agenda::capital(&grant.what),
                    grant.until(),
                    |ui| {
                        if ui.button("Odebrat").clicked() {
                            grants.revoke(grant);
                        }
                    },
                );
            }
            if ui.button("Zrušit všechna").clicked() {
                grants.revoke_all();
            }
        });
    }

    /// Cesta k průvodci. Otevře se zvlášť a změny z něj si Luna načte sama.
    fn guide(&mut self, ui: &mut Ui) {
        card(ui, icons::BULB, "Průvodce nastavením", |ui| {
            row(
                ui,
                "Projít všechno krok za krokem",
                "Stáhne i další hlasy a modely, třeba na překlady nebo kreslení.",
                |ui| {
                    if ui.button("Otevřít průvodce").clicked() {
                        let path = self.parts.store.path();
                        let data = path.as_deref().and_then(std::path::Path::parent);
                        self.report(crate::setup::open_wizard(
                            data.unwrap_or(std::path::Path::new("data")),
                        ));
                    }
                },
            );
        });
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
        ui.heading("Paměť");
        ui.label(
            RichText::new("Co o vás Luna ví a co se naučila. Je to jen v tomto počítači.")
                .color(DIM),
        );
        ScrollArea::vertical()
            .id_salt("pamet")
            .auto_shrink(false)
            .show(ui, |ui| {
                card(ui, icons::PERSON, "O vás", |ui| {
                    if self.slow.facts.is_empty() {
                        ui.label(
                            RichText::new("Zatím nic. Řekněte třeba „pamatuj si, že…“.").color(DIM),
                        );
                    }
                    for fact in self.slow.facts.clone().iter().rev() {
                        row(ui, fact, "", |ui| {
                            let sure = self.forgetting.as_ref() == Some(fact);
                            let name = if sure {
                                "Opravdu zapomenout?"
                            } else {
                                "Zapomenout"
                            };
                            if !ui.button(name).clicked() {
                                return;
                            }
                            if !sure {
                                self.forgetting = Some(fact.clone());
                                return;
                            }
                            if let Err(e) = self.parts.tools.memory.forget(fact) {
                                problem!("paměť: {e:#}");
                            }
                            self.forgetting = None;
                            self.slow.at = None;
                        });
                    }
                });
                card(ui, icons::BOLT, "Naučené povely", |ui| {
                    if self.slow.learned.is_empty() {
                        ui.label(
                            RichText::new("Zatím nic. Řekněte třeba „když řeknu…, otevři…“.")
                                .color(DIM),
                        );
                    }
                    for line in &self.slow.learned {
                        ui.label(line);
                    }
                });
                card(ui, icons::BULB, "Poučení z rozhovorů", |ui| {
                    self.lessons(ui)
                });
            });
    }

    fn backup(&mut self, ui: &mut Ui) {
        let (hint, color) = match &self.slow.backup {
            Some(Err(problem)) => (problem.as_str(), BAD),
            Some(Ok(done)) => (done.as_str(), DIM),
            None => ("", DIM),
        };
        ui.label(RichText::new(hint).color(color));
        let mut now = false;
        row(
            ui,
            "Zálohovat",
            "Jinak se zálohuje každý den samo.",
            |ui| {
                now = ui.button("Zálohovat teď").clicked();
            },
        );
        if now {
            self.say("Zálohuj paměť".into());
        }
        let hint = "Databáze je zašifrovaná. Na jiném počítači ji odemkne jen tento klíč, \
                    opište si ho.";
        row(ui, "Záchranný klíč", hint, |ui| {
            let name = if self.key_shown { "Skrýt" } else { "Ukázat" };
            if ui.button(name).clicked() {
                self.key_shown = !self.key_shown;
            }
        });
        if self.key_shown
            && let Some(key) = self.parts.tools.backup.rescue_key()
        {
            ui.add(egui::Label::new(RichText::new(key).monospace()).selectable(true));
        }
    }

    fn lessons(&mut self, ui: &mut Ui) {
        let hint = match self.slow.lessons.last() {
            None => "Luna si rozhovory projde po chvíli klidu, nejpozději za hodinu.".into(),
            Some(last) => format!(
                "Naposledy {} prošel {}.",
                when::describe(last.at, Repeat::Jednou, Now::local()),
                reflection::sentences(last.vet)
            ),
        };
        let mut now = false;
        row(ui, "Vyhodnocení", &hint, |ui| {
            now = ui.button("Vyhodnotit teď").clicked();
        });
        if now {
            self.say("Vyhodnoť rozhovory".into());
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
                RichText::new("Tohle se nepovedlo. Naučíte mě to větou „když řeknu…, otevři…“.")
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
            ui.label(dim("Zatím mám změřeno málo vět.".into()));
            return;
        };
        for (who, wait) in &report.waits {
            row(ui, who.name(), "", |ui| {
                ui.label(format!("obvykle {}", seconds(*wait)));
            });
        }
        if let Some((_, most)) = report.slowest() {
            ui.label(dim("Z čeho se čekání skládá, průměrně:".into()));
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
            ui.label(dim("Záznam nejde přečíst.".into()));
            return;
        };
        if all.sentences == 0 {
            ui.label(dim("Za poslední měsíc tu nic není.".into()));
            return;
        }
        if all.total == 0 {
            ui.label("Za poslední měsíc jsem si se vším poradila sama.");
            return;
        }
        ui.label(format!(
            "Za poslední měsíc dostal Claude {} z {} vět.",
            all.total, all.sentences
        ));
        let names = [
            "před 3 týdny",
            "před 2 týdny",
            "minulý týden",
            "tento týden",
        ];
        for (name, share) in names.iter().zip(&all.weeks) {
            let Some(share) = share else { continue };
            row(ui, name, "", |ui| {
                ui.label(format!("{share} %"));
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
            ui.label(RichText::new(format!("{}× {}", reason.count, reason.why)).strong());
            let advice = handoffs::advice(&reason.why);
            for (text, n) in &reason.examples {
                ui.horizontal_wrapped(|ui| {
                    let times = if *n > 1 {
                        format!(" ({n}×)")
                    } else {
                        String::new()
                    };
                    ui.label(dim(format!("„{}“{times}", handoffs::short(text))));
                    if advice == Some(Advice::Teach) && ui.small_button("Naučit").clicked() {
                        teach = Some(handoffs::lesson(text));
                    }
                });
            }
            match advice {
                Some(Advice::Note(note)) => _ = ui.label(dim(note.into())),
                Some(Advice::Teach) => {
                    ui.label(dim("Naučený povel příště vyřídím sama a hned.".into()));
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
        ui.heading("Přehled");
        ScrollArea::vertical()
            .id_salt("prehled")
            .auto_shrink(false)
            .show(ui, |ui| {
                let s = self.parts.store.get();
                card(ui, icons::SHIELD, "Funguje všechno?", |ui| {
                    let mut now = false;
                    let hint = "Projde mikrofon, modely, telefon, Proton i zálohu. \
                                Výsledek najdete v rozhovoru.";
                    row(ui, "Kontrola", hint, |ui| {
                        now = ui.button("Zkontrolovat").clicked();
                    });
                    if now {
                        self.say("Zkontroluj se".into());
                        self.tab = Tab::Talk;
                    }
                });
                card(ui, icons::CLAUDE, "Claude tento měsíc", |ui| {
                    let spent = self.parts.spending.this_month();
                    if s.limit_mesicne > 0.0 {
                        let part = (spent / s.limit_mesicne) as f32;
                        ui.label(format!(
                            "{} $ z {} $",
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
                        ui.label(format!("{} $, bez limitu", decimal(spent)));
                    }
                    let (local, claude) = self.parts.router.handled();
                    ui.label(
                        RichText::new(format!(
                            "Od spuštění vyřízeno {local}× místně a {claude}× přes Clauda."
                        ))
                        .color(DIM),
                    );
                });
                card(ui, icons::CLAUDE, "Co jde ke Claudovi a proč", |ui| self.handoffs(ui));
                card(ui, icons::SPEED, "Jak rychle odpovídám", |ui| self.pace(ui));
                card(ui, icons::WEEK, "Poslední týden", |ui| {
                    if ui.button("Říct týdenní souhrn").clicked() {
                        self.say("Týdenní souhrn".into());
                    }
                });
                card(ui, icons::CHIP, "Místní model", |ui| {
                    let (text, color) = match self.parts.router.phase() {
                        _ if !s.mistni_model => ("Vypnutý", DIM),
                        Phase::Off => ("Odpočívá, načte se při první otázce", DIM),
                        Phase::Loading => ("Načítá se do paměti karty", WARN),
                        Phase::Ready if self.parts.router.is_small() => {
                            ("Karta je plná, odpovídá menší model", WARN)
                        }
                        Phase::Ready => ("Připravený v paměti karty", ACCENT),
                        Phase::Failed => ("Nejde spustit, zkontrolujte cesty v nastavení", BAD),
                    };
                    ui.label(RichText::new(text).color(color));
                });
                card(ui, icons::BACKUP, "Záloha paměti", |ui| self.backup(ui));
                card(ui, icons::BELL, "Připomínky, časovače a hlídání", |ui| {
                    ui.label(self.parts.tools.reminders.spoken(Now::local()));
                    ui.label(self.parts.tools.timers.remaining());
                    ui.label(self.parts.tools.watches.spoken());
                });
                card(ui, icons::REPEAT, "Rutiny", |ui| {
                    ui.label(self.parts.tools.routines.spoken(Now::local()));
                    ui.label(
                        RichText::new("Přidáte ji třeba větou „každý všední den v osm mi řekni počasí a úkoly“.")
                            .color(DIM),
                    );
                });
                card(ui, icons::GAME, "Hry", |ui| {
                    ui.label(self.parts.games.status().trim());
                });
                card(ui, icons::CLAUDE, "Claude Desktop", |ui| {
                    let mut on = s.claude_desktop;
                    let hint = "Claude Desktop pak čte a zapisuje vaše úkoly, poznámky a \
                                připomínky. Na otevření stránky nebo souboru se Luna zeptá.";
                    if toggle(ui, &mut on, "Pustit Clauda k úkolům", hint) {
                        self.report(self.parts.store.change(|s| s.claude_desktop = on));
                    }
                    if on {
                        ui.label(
                            RichText::new(
                                "V Claude Desktop otevřete Settings › Developer › Edit Config, \
                                 vložte zkopírovaný text a Clauda spusťte znovu.",
                            )
                            .color(DIM),
                        );
                        if ui.button("Zkopírovat nastavení pro Clauda").clicked() {
                            match crate::desktop::config() {
                                Ok(text) => ui.ctx().copy_text(text),
                                Err(e) => self.report(Err(e)),
                            }
                        }
                    }
                });
                self.proton(ui);
                card(ui, icons::PHONE, "Telefon", |ui| {
                    let mut on = s.telefon;
                    if toggle(ui, &mut on, "Spojení v domácí síti", "") {
                        self.report(self.parts.store.change(|s| s.telefon = on));
                    }
                    let mut away = s.telefon_mimo_domov;
                    let hint = match (away, crate::vpn::seen()) {
                        (false, _) => "Přes vaši vlastní VPN. Jak ji založit, je v návodu k telefonu.".into(),
                        (true, Some(card)) => format!("Telefon se připojí na {}.", card.address),
                        (true, None) => "Na počítači teď žádná vlastní VPN neběží.".to_string(),
                    };
                    if toggle(ui, &mut away, "I mimo domov", &hint) {
                        self.report(self.parts.store.change(|s| s.telefon_mimo_domov = away));
                    }
                    self.tunnel(ui, &s);
                    let mut screens = s.telefon_snimky;
                    let hint = "Na snímku je všechno, co je na monitoru, i hesla a terminál. \
                                Telefon si obrázek podrží do dalšího spuštění aplikace.";
                    if toggle(ui, &mut screens, "Posílat snímky obrazovky do telefonu", hint) {
                        self.report(self.parts.store.change(|s| s.telefon_snimky = screens));
                    }
                    for (id, name) in self.parts.phone.phones.list() {
                        row(ui, &name, "", |ui| {
                            if ui.button("Odebrat").clicked() {
                                self.report(self.parts.phone.phones.remove(&id));
                            }
                        });
                    }
                    if ui.button("Spárovat telefon…").clicked() {
                        self.report(self.parts.phone.show_code());
                    }
                });
            });
    }

    fn tunnel(&mut self, ui: &mut Ui, s: &Settings) {
        let state = self.parts.phone.phones.tunnel();
        let hint = match &state {
            _ if s.telefon_tunel && !s.telefon => "Nejdřív zapněte spojení v domácí síti.".into(),
            Tunnel::Off => "Přes Tailscale Funnel. Luna pak na internetu odpovídá, pustí ale \
                            jen spárovaný telefon."
                .into(),
            Tunnel::Opening => "Otevírám cestu…".into(),
            Tunnel::Allow(_) => "Funnel je potřeba jednou povolit ve vašem účtu Tailscale.".into(),
            Tunnel::Open(address) => format!("Telefon se připojí na {address}."),
            Tunnel::Failed(why) => format!("Nejde to: {why}."),
        };
        let mut on = s.telefon_tunel;
        if toggle(ui, &mut on, "Z internetu bez VPN", &hint) {
            self.report(self.parts.store.change(|s| s.telefon_tunel = on));
        }
        if let Tunnel::Allow(page) = state
            && ui.button("Povolit Funnel…").clicked()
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
            ui.label("Kalendář");
            if tools.proton.has_calendar() {
                let said = match status.calendar.as_str() {
                    "" => "Připojený",
                    said => said,
                };
                row(ui, said, "Události z Protonu Luna jen čte.", |ui| {
                    if ui.button("Odpojit").clicked() {
                        let done = tools.proton.forget_calendar();
                        self.report(done.and_then(|()| tools.agenda.set_foreign(Vec::new())));
                    }
                });
            } else {
                about(
                    ui,
                    "V Proton Calendar na webu otevřete nastavení kalendáře, Share with anyone, \
                     vytvořte odkaz s plným zobrazením a vložte ho sem. Kdo odkaz má, kalendář \
                     přečte, Luna ho drží jen v šifrované paměti.",
                );
                field(
                    ui,
                    &mut self.proton.link,
                    "https://calendar.proton.me/…",
                    true,
                );
                let ready = !self.proton.link.trim().is_empty();
                if ui
                    .add_enabled(ready, Button::new("Připojit kalendář"))
                    .clicked()
                {
                    let link = std::mem::take(&mut self.proton.link);
                    self.report(tools.proton.set_calendar(&link));
                }
            }
            ui.add_space(8.0);
            ui.label("Pošta");
            if let Some(login) = tools.proton.login() {
                let said = match status.mail.as_str() {
                    "" => "Připojená",
                    said => said,
                };
                row(ui, said, &login.jmeno, |ui| {
                    if ui.button("Odpojit").clicked() {
                        self.report(tools.proton.forget_mail());
                    }
                });
                return;
            }
            about(
                ui,
                "Potřebuje spuštěný Proton Mail Bridge na tomhle počítači. Údaje pro IMAP opište \
                 z něj, heslo je jiné než k vašemu účtu. Luna poštu jen čte a zpracuje ji místní \
                 model, ke Claudovi nejde.",
            );
            field(
                ui,
                &mut self.proton.user,
                "Uživatelské jméno z Bridge",
                false,
            );
            field(ui, &mut self.proton.password, "Heslo z Bridge", true);
            field(ui, &mut self.proton.port, "Port IMAP, obvykle 1143", false);
            let ready = !self.proton.user.is_empty() && !self.proton.password.is_empty();
            if ui
                .add_enabled(ready, Button::new("Připojit poštu"))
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
                self.parts
                    .hud
                    .set(State::Done, "Běžím dál, najdete mě u hodin");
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
        problem!("Poznámkový blok: {e}");
    }
}

fn styles(ui: &mut Ui, s: &mut Settings) {
    let styles = [
        ("Stručný", Style::Strucny),
        ("Majordom", Style::Majordom),
        ("Kamarád", Style::Kamarad),
    ];
    let now = styles.iter().find(|x| x.1 == s.styl).unwrap().0;
    pick(ui, "styl", now, styles, &mut s.styl);
}

fn claude_model(ui: &mut Ui, s: &mut Settings) {
    let models = [
        ("Sonnet 5.6 (doporučený)", "claude-sonnet-5-6"),
        ("Opus 5.6 (chytřejší, 2× dražší)", "claude-opus-5-6"),
        ("Haiku 5.5 (nejlevnější)", "claude-haiku-5-5"),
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
        [b'M', _] => format!("Mužský {voice}"),
        [b'F', _] => format!("Ženský {voice}"),
        _ => "Jakub z Windows".into(),
    }
}

fn corner_name(corner: Corner) -> &'static str {
    match corner {
        Corner::VpravoDole => "Vpravo dole",
        Corner::VlevoDole => "Vlevo dole",
        Corner::VpravoNahore => "Vpravo nahoře",
        Corner::VlevoNahore => "Vlevo nahoře",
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
    card(ui, icons::TUNE, "Doladit na můj hlas", |ui| {
        let Some(now) = ear.tuning() else {
            let mine = Mine::of(s);
            let blocked = if !s.poslouchat_osloveni {
                "Nejdřív zapněte poslouchání na „Luno“."
            } else if parts.store.is_anonymous() {
                "V anonymním režimu se nic neukládá, nejdřív ho vypněte."
            } else {
                ""
            };
            let hint = if blocked.is_empty() {
                "Asi dvě minuty budete opakovat jméno, slova na konec rozhovoru a nakonec běžné povely. Zvuk se neuloží, jen to, jak ho Hex přepsal."
            } else {
                blocked
            };
            row(ui, "Naučit se, jak mluvíte", hint, |ui| {
                let start = Button::new("Začít");
                if ui.add_enabled(blocked.is_empty(), start).clicked() {
                    ear.stop_reading();
                    ear.tune(crate::local::rules(Arc::clone(&parts.tools)));
                }
            });
            if mine.is_empty() {
                return;
            }
            let mut left = mine.clone();
            for (heard, meant) in mine.words() {
                ui.horizontal(|ui| {
                    ui.label(format!("„{heard}“ znamená „{meant}“"));
                    if ui.small_button("Zapomenout").clicked() {
                        left.forget(heard);
                    }
                });
            }
            if mine.wide_hiss {
                ui.horizontal(|ui| {
                    ui.label("„Pšt“ pozná i podle vašeho syčení");
                    if ui.small_button("Zapomenout").clicked() {
                        left.wide_hiss = false;
                    }
                });
            }
            if left != mine {
                ear.learn(left.clone());
                if let Err(e) = parts.store.change(|s| left.save(s)) {
                    problem!("doladění hlasu nejde uložit: {e:#}");
                }
            }
            return;
        };
        for (say, heard) in now.results.iter().rev().take(4).rev() {
            let (text, color) = match heard {
                Heard::Known => (format!("{say}: rozumím"), DIM),
                Heard::Learned(as_) => (
                    format!("{say}: slyšela jsem „{as_}“, zapamatuji si"),
                    ACCENT,
                ),
                Heard::Missed(as_) if as_.is_empty() => (format!("{say}: nerozuměla jsem"), WARN),
                Heard::Missed(as_) => {
                    (format!("{say}: slyšela jsem „{as_}“, to je moc jiné"), WARN)
                }
            };
            ui.label(RichText::new(text).color(color));
        }
        let Some(wanted) = now.wanted() else {
            let count = |f: fn(&Heard) -> bool| now.results.iter().filter(|r| f(&r.1)).count();
            ui.label(format!(
                "Hotovo. Rozuměla jsem {} z {}, nově poznám {}.",
                count(|h| *h == Heard::Known),
                now.results.len(),
                count(|h| matches!(h, Heard::Learned(_))),
            ));
            if ui.button("Zavřít").clicked() {
                ear.close_tuning();
            }
            return;
        };
        ui.label(RichText::new(format!("Řekněte: {wanted}")).size(24.0));
        ui.label(
            RichText::new(format!(
                "{} z {}. Luna teď na nic jiného nereaguje.",
                now.at() + 1,
                Tuning::total()
            ))
            .color(DIM),
        );
        if now.silent() > Duration::from_secs(12) {
            ui.label(
                RichText::new("Nic neslyším. Běží Hex a máte zapnutý správný mikrofon?")
                    .color(WARN),
            );
        }
        ui.horizontal(|ui| {
            if ui.button("Přeskočit").clicked() {
                ear.change_tuning(Tuning::skip);
            }
            if ui.button("Ukončit").clicked() {
                ear.change_tuning(Tuning::stop);
            }
        });
    });
}

/// Poznávání hlasu uživatele.
fn recognition(ui: &mut Ui, parts: &Parts, s: &mut Settings) {
    let ear = &parts.ear;
    card(ui, icons::VOICE, "Poznat můj hlas", |ui| {
        if let Some(now) = ear.reading() {
            let Some(wanted) = now.wanted() else {
                ui.label("Ukládám otisk hlasu.");
                return;
            };
            ui.label("Přečtěte nahlas, tak jak běžně mluvíte:");
            ui.label(RichText::new(wanted).size(20.0));
            if !now.trouble.is_empty() {
                ui.label(RichText::new(&now.trouble).color(WARN));
            } else if now.silent() > Duration::from_secs(20) {
                ui.label(RichText::new("Nic neslyším. Máte zapnutý správný mikrofon?").color(WARN));
            }
            let at = format!("Věta {} z {}.", now.at() + 1, Reading::total());
            ui.label(RichText::new(at).color(DIM));
            if ui.button("Ukončit").clicked() {
                ear.stop_reading();
            }
            return;
        }
        let model = voiceprint::model_file(&s.poznat_hlas_model, &s.mistni_model_soubor);
        let blocked = if !model.is_file() {
            "Chybí model na poznávání hlasu. Kde ho vzít, je v návodu k instalaci."
        } else if !s.poslouchat_osloveni {
            "Nejdřív zapněte poslouchání na „Luno“."
        } else if parts.store.is_anonymous() {
            "V anonymním režimu se nic neukládá, nejdřív ho vypněte."
        } else {
            ""
        };
        let known = ear.knows_owner();
        let hint = match (blocked, known) {
            ("", false) => {
                "Přečtete šest vět. Uloží se jen číselný otisk hlasu do zašifrované databáze, zvuk ne."
            }
            ("", true) => "Hodí se po výměně mikrofonu, nebo když vás Luna nepoznává.",
            _ => blocked,
        };
        let name = if known {
            "Přečíst věty znovu"
        } else {
            "Ukázat Luně svůj hlas"
        };
        row(ui, name, hint, |ui| {
            if ui
                .add_enabled(blocked.is_empty(), Button::new("Začít"))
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
            "Bez oslovení reagovat jen na mě",
            "Cizí hlas musí říct „Luno“ a nic nepovolí. Není to zámek, nahrávku vašeho hlasu nerozezná.",
        );
        if s.poznat_hlas
            && let Some((whose, alike)) = ear.last_judged()
        {
            let (text, color) = match whose {
                Whose::Owner => ("váš hlas", ACCENT),
                Whose::Unsure => ("moc krátká, nebo nejistá", DIM),
                Whose::Other => ("cizí hlas", WARN),
            };
            let text = format!("Poslední věta: {text} (podobnost {:.0} %)", alike * 100.0);
            ui.label(RichText::new(text).color(color));
        }
        row(
            ui,
            "Zapomenout můj hlas",
            "Smaže otisk z databáze. Ze záloh zmizí, až je nahradí novější.",
            |ui| {
                if ui.button("Smazat").clicked() {
                    ear.recognise(None);
                    s.poznat_hlas = false;
                    if let Err(e) = parts.tools.db.erase(voiceprint::LIST) {
                        problem!("otisk hlasu nejde smazat: {e:#}");
                    }
                }
            },
        );
    });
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
                            let copy = ui.add(copy).on_hover_text("Zkopírovat");
                            copy.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, true, "Zkopírovat kód")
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
        let feed = parts.feed.clone();
        feed.push(Kind::Note, "Claude je připojený (claude-sonnet-5-6).");
        feed.push(Kind::User, "Kolik je hodin?");
        feed.answer("Je 14:32.", false, false);
        feed.push(Kind::Phone, "Připomeň mi večer popelnice");
        feed.answer("Připomenu dnes v 19:00: popelnice.", false, false);
        feed.push(Kind::User, "Naplánuj mi třídenní cestu do Itálie autem, nechci řídit víc než pět hodin denně a rád bych viděl moře.");
        feed.push(Kind::Note, "Předávám Claudovi: delší plánování");
        feed.answer("První den dojeďte do Villachu, je to asi pět hodin. Druhý den pokračujte do Benátek a odpoledne na pláž v Lidu. Třetí den zbývá Rimini, kde se dá koupat hned u hotelu.", true, false);
        feed.push(
            Kind::Problem,
            "Hex neběží. Zatím můžete psát, hlas se připojí sám.",
        );
        feed.push(Kind::User, "Jak si vezmu změny z gitu?");
        for piece in markdown::pieces(
            "Stačí **dva kroky**, víc je v [návodu](https://git-scm.com/docs):\n\n1. Otevřete složku projektu.\n\
             2. Spusťte `git pull`\n   - s čistou složkou\n\n```powershell\ncd Z:\\Projekt\ngit pull\n```\n\n\
             | Příkaz | Co udělá |\n|---|---|\n| fetch | jen stáhne |\n| pull | stáhne a *sloučí* |\n\n\
             > Rozdělanou práci nejdřív uložte.",
        ) {
            let follows = feed.entries().last().is_some_and(|e| e.kind == Kind::Luna);
            feed.reply(&piece, true, follows);
        }
        feed.push(Kind::User, "Smaž dočasné soubory");
        feed.answer("Mám spustit příkaz?", true, false);
        feed.ask(
            "Mám spustit příkaz?",
            Some("Remove-Item $env:TEMP\\* -Recurse"),
            true,
            true,
        );
        parts.hud.set(State::Confirm, "smazat dočasné soubory");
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
            .remember("Uživatel má rád kávu bez cukru.", &[])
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
                "Jaké jsou dnes zprávy?",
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
                    "Luno, jak se vaří svíčková?",
                    "Hovězí se naloží do zeleniny a den odpočívá.",
                ][..],
            ),
            (3, &["Napiš mi vtip o hrochovi", "Hroch jde k zubaři…"]),
            (
                1,
                &[
                    "Jaké bude zítra počasí v Brně?",
                    "Zítra bude v Brně polojasno, ráno minus dva stupně a odpoledne kolem čtyř.",
                    "a v neděli",
                    "V neděli se zatáhne a večer začne sněžit.",
                ],
            ),
            (0, &["Přelož mi do angličtiny: dobrou noc", "Good night."]),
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
        let found = crate::history::talks(&history, "Brně").unwrap().remove(0);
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
                    label: "Kreslím obrázek: hroch v řece při západu slunce".into(),
                    progress: "krok 5 z 8".into(),
                    seconds: 23,
                },
                crate::feed::Work {
                    id: 2,
                    label: "Hledám v dokumentech".into(),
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
            *remote.query.lock().unwrap() = Some("poča".into());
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
