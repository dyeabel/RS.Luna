//! Okno instalace: průvodce celým nastavením a odinstalace.
//!
//! Stahuje se na pozadí, takže se mezitím dá pokračovat. Nastavení se ukládá průběžně a krok
//! také, po restartu se proto naváže.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use eframe::egui::{
    self, Align, Button, Frame, Layout, Margin, Panel, ProgressBar, RichText, ScrollArea, Slider,
    TextEdit, Ui, vec2,
};

use super::{
    ACCENT, BACK, BAD, DIM, SIDE, TEXT, WARN, card, dress, language_card, options, pick, row,
    serif_font, styles, switch, toggle, voice_name,
};
use crate::{
    autostart,
    hex::Hex,
    icons::{self, Icon},
    reply::{self, Lang, Text},
    say,
    settings::{self, Settings, Store, WINDOWS_VOICE},
    setup::{
        self, Machine, Saved, Speech,
        catalog::{self, GB, Part},
        download::{self, Progress},
        place::{self, Remove},
    },
    speech, wake,
};

/// Jak dlouho se zkouší mikrofon.
const LISTEN: Duration = Duration::from_secs(4);
/// Jak často se dívat, jestli už Hex běží.
const AGAIN: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd)]
enum Step {
    Welcome,
    Place,
    Parts,
    Download,
    Speech,
    Claude,
    You,
    Habits,
    Done,
}

impl Step {
    const ALL: [Self; 9] = [
        Self::Welcome,
        Self::Place,
        Self::Parts,
        Self::Download,
        Self::Speech,
        Self::Claude,
        Self::You,
        Self::Habits,
        Self::Done,
    ];

    fn name(self) -> (Text, Icon) {
        match self {
            Self::Welcome => (Text("Vítejte", "Welcome"), icons::BULB),
            Self::Place => (Text("Umístění", "Location"), icons::FOLDER),
            Self::Parts => (Text("Co má umět", "Features"), icons::CHIP),
            Self::Download => (Text("Stahování", "Download"), icons::BACKUP),
            Self::Speech => (Text("Řeč", "Speech"), icons::MIC),
            Self::Claude => (Text("Claude", "Claude"), icons::CLAUDE),
            Self::You => (Text("O vás", "About you"), icons::PERSON),
            Self::Habits => (Text("Chování", "Behavior"), icons::TUNE),
            Self::Done => (Text("Hotovo", "All set"), icons::CHECK),
        }
    }
}

/// Práce mimo okno, na jejíž výsledek se čeká.
struct Job<T>(Option<Receiver<T>>);

impl<T> Default for Job<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Job<T> {
    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) {
        let (done, result) = channel();
        let (ctx, lang) = (ctx.clone(), reply::current());
        // bez odpovědi: jazyk okna si vlákno nese samo
        std::thread::spawn(move || {
            let _ = done.send(reply::within(lang, work));
            ctx.request_repaint();
        });
        self.0 = Some(result);
    }

    fn runs(&self) -> bool {
        self.0.is_some()
    }

    fn take(&mut self) -> Option<T> {
        let result = self.0.as_ref()?.try_recv();
        if !matches!(result, Err(TryRecvError::Empty)) {
            self.0 = None;
        }
        result.ok()
    }
}

type Work = Box<dyn FnOnce() -> Result<()> + Send>;

/// Počká na výsledek asynchronní práce ve vlastním vlákně.
fn wait<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(work)
}

pub struct Start {
    /// Složka programu, vedle něj jsou `data` a `profily`.
    pub home: PathBuf,
    pub data: PathBuf,
    /// Program se má teprve nainstalovat.
    pub installs: bool,
    /// Jazyk aplikace, než si uživatel vybere jiný.
    pub language: Lang,
}

struct Wizard {
    start: Start,
    /// Instalace už proběhla, nebo nebyla potřeba.
    installed: bool,
    /// Ve vybrané složce už Luna je, jde tedy o novou verzi.
    updates: bool,
    /// Zjišťovat stav počítače a služeb. Zkoušky to nechtějí.
    live: bool,
    machine: Machine,
    step: Step,
    saved: Saved,
    store: Store,
    before: Settings,
    draft: Settings,
    home: String,
    models: String,
    problem: Option<String>,
    note: Option<String>,
    progress: Progress,
    /// Stáhl se další soubor a nastavení o něm ještě neví.
    arrived: Arc<AtomicBool>,
    installing: Job<Result<()>>,
    folder: Job<Result<Option<PathBuf>>>,
    /// Patří vybraná složka modelům, nebo programu?
    folder_for_models: bool,
    speech: Speech,
    speech_at: Option<Instant>,
    looking: Job<Speech>,
    hex: Job<Result<()>>,
    hex_does: Text,
    hex_progress: Progress,
    trial: Job<Result<Option<String>>>,
    heard: Option<Result<String, String>>,
    claude: Option<Result<(), String>>,
    asking: Job<Result<()>>,
    signing: Job<Result<()>>,
    /// Přihlášení proběhlo teď, dřív spuštěná Luna o něm neví.
    signed: bool,
    speaking: Job<Result<()>>,
    startup: bool,
}

pub fn open(start: Start) -> Result<()> {
    reply::within(start.language, || {
        let mut wizard = Wizard::new(start, Machine::look(), true)?;
        let mut options = options();
        options.viewport = options
            .viewport
            .with_title(Text("Luna – průvodce nastavením", "Luna – setup guide").now())
            .with_inner_size([960.0, 720.0]);
        eframe::run_native(
            "Luna",
            options,
            Box::new(|cc| {
                dress(&cc.egui_ctx);
                wizard.resume(&cc.egui_ctx);
                Ok(Box::new(wizard))
            }),
        )
        .map_err(|e| anyhow::anyhow!(say!("okno průvodce: {e}", "the guide window: {e}")))
    })
}

/// Složka, ve které už modely leží, podle cest v nastavení.
fn folder_in_use(s: &Settings) -> Option<PathBuf> {
    let model = [&s.mistni_model_soubor, &s.mistni_model_maly]
        .into_iter()
        .find(|m| !m.is_empty())?;
    let modely = Path::new(model).parent()?;
    let is_ours = modely.file_name().is_some_and(|n| n == "modely");
    is_ours.then(|| modely.parent().map(Path::to_path_buf))?
}

fn shown(path: &Path) -> String {
    path.display().to_string().replace('/', "\\")
}

fn size(bytes: u64) -> String {
    let gb = bytes as f64 / GB as f64;
    let text = match gb {
        gb if gb >= 10.0 => format!("{gb:.0} GB"),
        gb if gb >= 0.1 => format!("{gb:.1} GB"),
        _ => format!("{:.0} MB", (gb * 1024.0).ceil()),
    };
    match reply::current() {
        Lang::Cs => text.replace('.', ","),
        Lang::En => text,
    }
}

fn minutes(left: Duration) -> String {
    match left.as_secs().div_ceil(60) {
        0 | 1 => Text("do minuty", "under a minute").now().into(),
        m if m < 90 => say!("asi {m} min", "about {m} min"),
        m => say!("asi {} h", "about {} h", (m as f64 / 60.0).round()),
    }
}

const STILL_RUNNING: Text = Text(
    "Luna ještě běží. Ukončete ji u hodin a zkuste to znovu.",
    "Luna is still running. Quit her by the clock and try again.",
);

impl Wizard {
    fn new(start: Start, machine: Machine, live: bool) -> Result<Self> {
        let settings = start.data.join("nastaveni.toml");
        // Otevření nastavení soubor založí, proto se ptá předem.
        let is_new = !settings.is_file();
        let store = match !start.installs || !is_new {
            true => Store::open(&settings)?,
            false => Store::in_memory(),
        };
        if is_new {
            store.change(|s| s.jazyk = start.language)?;
        }
        let mut now = store.get();
        let saved = Saved::load(&start.data);
        let folder = saved
            .as_ref()
            .filter(|s| !s.slozka.is_empty())
            .map(|s| PathBuf::from(&s.slozka))
            .or_else(|| folder_in_use(&now))
            .unwrap_or_else(|| machine.models_folder());
        // Kdo už Lunu používá, tomu se nic nového nevnucuje, jen se ukáže, co má.
        let first = is_new || saved.as_ref().is_some_and(|s| !s.hotovo);
        let parts = match &saved {
            Some(saved) if !saved.casti.is_empty() => saved.casti.clone(),
            _ if first => machine.recommended(),
            _ => Part::ALL
                .into_iter()
                .filter(|p| p.is_there(&folder, &now))
                .collect(),
        };
        let step = match &saved {
            Some(saved) if !saved.hotovo && !start.installs => {
                *Step::ALL.get(saved.krok).unwrap_or(&Step::Welcome)
            }
            _ => Step::Welcome,
        };
        Ok(Self {
            installed: !start.installs,
            updates: start.installs && start.home.join(place::PROGRAM).is_file(),
            live,
            machine,
            step,
            saved: Saved {
                hotovo: !first,
                krok: 0,
                slozka: String::new(),
                casti: parts,
            },
            before: now.clone(),
            draft: {
                // Koho má Luna před sebou, zatím neví.
                if is_new {
                    now.osloveni.clear();
                }
                now
            },
            store,
            home: shown(&start.home),
            models: shown(&folder),
            problem: None,
            note: None,
            progress: Progress::default(),
            arrived: Arc::default(),
            installing: Job::default(),
            folder: Job::default(),
            folder_for_models: false,
            speech: Speech::Missing,
            speech_at: None,
            looking: Job::default(),
            hex: Job::default(),
            hex_does: Text::default(),
            hex_progress: Progress::default(),
            trial: Job::default(),
            heard: None,
            claude: None,
            asking: Job::default(),
            signing: Job::default(),
            signed: false,
            speaking: Job::default(),
            startup: live && autostart::is_on(),
            start,
        })
    }

    /// Přerušené stahování pokračuje samo, uživatel o něj už jednou požádal.
    fn resume(&mut self, ctx: &egui::Context) {
        if self.installed && self.step > Step::Parts && self.missing_size() > 0 {
            self.download(ctx);
        }
    }

    fn folder(&self) -> PathBuf {
        PathBuf::from(self.models.trim())
    }

    /// Zapamatuje si krok a výběr. Před instalací ještě není kam.
    fn remember(&mut self) {
        if !self.installed {
            return;
        }
        self.saved.krok = Step::ALL.iter().position(|s| *s == self.step).unwrap_or(0);
        self.saved.slozka = self.models.trim().to_string();
        self.saved.hotovo |= self.step == Step::Done;
        if let Err(e) = self.saved.save(&self.start.data) {
            self.problem = Some(format!("{e:#}"));
        }
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.problem = None;
        self.note = None;
        self.heard = None;
        self.remember();
    }

    fn next(&mut self) {
        let at = Step::ALL.iter().position(|s| *s == self.step).unwrap_or(0);
        if let Some(step) = Step::ALL.get(at + 1) {
            self.go(*step);
        }
    }

    fn back(&mut self) {
        let at = Step::ALL.iter().position(|s| *s == self.step).unwrap_or(0);
        self.go(Step::ALL[at.saturating_sub(1)]);
    }

    fn missing(&self) -> Vec<&'static catalog::File> {
        let folder = self.folder();
        catalog::files(&self.saved.casti, &self.draft)
            .into_iter()
            .filter(|f| !f.is_there(&folder))
            .collect()
    }

    fn missing_size(&self) -> u64 {
        self.missing().iter().map(|f| f.size).sum()
    }

    fn download(&mut self, ctx: &egui::Context) {
        if self.progress.get().running {
            return;
        }
        self.progress = Progress::default();
        let files = catalog::files(&self.saved.casti, &self.draft);
        let (arrived, ctx) = (Arc::clone(&self.arrived), ctx.clone());
        download::start(
            files.into_iter().copied().collect(),
            self.folder(),
            self.progress.clone(),
            move || {
                arrived.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            },
        );
    }

    /// Uloží rozepsané změny, až uživatel pustí myš a opustí pole.
    fn store(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        self.store_now();
    }

    fn store_now(&mut self) {
        if self.draft != self.before {
            let mut merged = Ok(());
            let stored = self
                .store
                .change(|s| match s.with_changes(&self.before, &self.draft) {
                    Ok(next) => *s = next,
                    Err(e) => merged = Err(e),
                });
            if let Err(e) = stored.and(merged) {
                self.problem = Some(say!(
                    "Nastavení nejde uložit: {e:#}",
                    "The settings cannot be saved: {e:#}"
                ));
                return;
            }
        }
        self.before = self.store.get();
        self.draft = self.before.clone();
    }

    /// Nově stažené se hned zapíše do nastavení.
    fn use_arrived(&mut self) {
        if !self.installed || !self.arrived.swap(false, Ordering::Relaxed) {
            return;
        }
        self.store_now();
        let (chosen, folder) = (self.saved.casti.clone(), self.folder());
        let stored = self.store.change(|s| catalog::apply(s, &chosen, &folder));
        if let Err(e) = stored {
            self.problem = Some(say!(
                "Nastavení nejde uložit: {e:#}",
                "The settings cannot be saved: {e:#}"
            ));
        }
        self.before = self.store.get();
        self.draft = self.before.clone();
    }

    fn collect(&mut self, ctx: &egui::Context) {
        self.use_arrived();
        if let Some(chosen) = self.folder.take() {
            match chosen {
                Ok(Some(path)) if self.folder_for_models => self.models = shown(&path),
                Ok(Some(path)) => self.home = shown(&path),
                Ok(None) => {}
                Err(e) => self.problem = Some(format!("{e:#}")),
            }
        }
        if let Some(done) = self.installing.take() {
            match done.and_then(|()| self.settle()) {
                Ok(()) if self.updates => self.go(Step::Done),
                Ok(()) => self.next(),
                Err(e) => self.problem = Some(format!("{e:#}")),
            }
        }
        if let Some(speech) = self.looking.take() {
            self.speech = speech;
        }
        if let Some(done) = self.hex.take() {
            self.speech_at = None;
            if let Err(e) = done {
                self.problem = Some(format!("{e:#}"));
            }
        }
        if let Some(heard) = self.trial.take() {
            self.heard = Some(match heard {
                Ok(Some(text)) => Ok(text),
                Ok(None) => Err(Text(
                    "Nic jsem neslyšela. Zkontrolujte mikrofon ve Windows.",
                    "I heard nothing. Check the microphone in Windows.",
                )
                .now()
                .into()),
                Err(e) => Err(format!("{e:#}")),
            });
        }
        if let Some(done) = self.asking.take() {
            self.claude = Some(done.map_err(|e| format!("{e:#}")));
        }
        if let Some(done) = self.signing.take() {
            self.claude = None;
            match done {
                Ok(()) => self.signed = true,
                Err(e) => self.problem = Some(format!("{e:#}")),
            }
        }
        if let Some(Err(e)) = self.speaking.take() {
            self.problem = Some(format!("{e:#}"));
        }
        if !self.live {
            return;
        }
        if self.step == Step::Speech || self.step == Step::Done {
            let due = self.speech_at.is_none_or(|at| at.elapsed() > AGAIN);
            let settled = self.speech == Speech::Ready && self.speech_at.is_some();
            if due && !settled && !self.looking.runs() && !self.hex.runs() {
                self.speech_at = Some(Instant::now());
                self.looking.start(ctx, setup::speech);
            }
            ctx.request_repaint_after(AGAIN);
        }
        if (self.step == Step::Claude || self.step == Step::Done)
            && self.claude.is_none()
            && !self.asking.runs()
            && !self.signing.runs()
        {
            let model = self.draft.model.clone();
            self.asking.start(ctx, move || wait(setup::claude(&model)));
        }
        if self.progress.get().running || self.hex.runs() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// Po zkopírování programu se začne psát do jeho složky.
    fn settle(&mut self) -> Result<()> {
        self.start.home = PathBuf::from(self.home.trim());
        self.start.data = self.start.home.join("data");
        let draft = self.draft.clone();
        let chosen = (draft.jazyk != self.before.jazyk).then_some(draft.jazyk);
        let there = self.start.data.join("nastaveni.toml").is_file();
        self.store = Store::open(&self.start.data.join("nastaveni.toml"))?;
        if !there {
            self.store.change(|s| *s = draft)?;
        } else if let Some(jazyk) = chosen {
            self.store.change(|s| s.jazyk = jazyk)?;
        }
        self.before = self.store.get();
        self.draft = self.before.clone();
        self.installed = true;
        self.saved.hotovo |= self.updates;
        self.remember();
        Ok(())
    }

    fn install(&mut self, ctx: &egui::Context) {
        self.problem = None;
        let home = PathBuf::from(self.home.trim());
        self.installing.start(ctx, move || {
            if place::is_in_use(&home) {
                anyhow::ensure!(
                    place::quit_running(Duration::from_secs(20)) && !place::is_in_use(&home),
                    STILL_RUNNING.now()
                );
            }
            place::install(&home)
        });
    }

    /// Celý průvodce v jazyce aplikace. Výběr jazyka se projeví hned v dalším snímku.
    fn whole(&mut self, ui: &mut Ui) {
        let language = self.draft.jazyk;
        reply::within(language, || self.contents(ui));
        if self.draft.jazyk != language {
            ui.ctx().request_repaint();
        }
    }

    fn contents(&mut self, ui: &mut Ui) {
        self.collect(&ui.ctx().clone());
        Panel::left("kroky")
            .exact_size(212.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(SIDE).inner_margin(14))
            .show(ui, |ui| self.steps(ui));
        Panel::bottom("ovladani")
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(BACK)
                    .inner_margin(Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| self.controls(ui));
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BACK)
                    .inner_margin(Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt(self.step as usize)
                    .auto_shrink(false)
                    .show(ui, |ui| match self.step {
                        Step::Welcome => self.welcome(ui),
                        Step::Place => self.place(ui),
                        Step::Parts => self.parts(ui),
                        Step::Download => self.downloading(ui),
                        Step::Speech => self.hearing(ui),
                        Step::Claude => self.signs_in(ui),
                        Step::You => self.you(ui),
                        Step::Habits => self.habits(ui),
                        Step::Done => self.done(ui),
                    });
            });
        if self.installed {
            self.store(ui.ctx());
        }
    }

    fn steps(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add(icons::logo(ui, 34.0));
            ui.label(RichText::new("Luna").font(egui::FontId::new(22.0, serif_font())));
        });
        ui.add_space(14.0);
        for step in Step::ALL {
            let (name, icon) = step.name();
            let passed = step < self.step;
            let ink = match step {
                step if step == self.step => TEXT,
                _ if passed => ACCENT,
                _ => DIM,
            };
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                let icon = if passed { icons::CHECK } else { icon };
                ui.add(icons::show(ui, icon, 17.0, ink));
                let text = RichText::new(name.now()).color(if passed { DIM } else { ink });
                ui.label(if step == self.step {
                    text.strong()
                } else {
                    text
                });
            });
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        if let Some(problem) = &self.problem {
            ui.label(RichText::new(problem).color(BAD));
        }
        let state = self.progress.get();
        if state.running && self.step != Step::Download {
            let part = state.done as f32 / state.total.max(1) as f32;
            ui.horizontal(|ui| {
                ui.add(ProgressBar::new(part).desired_width(180.0).fill(ACCENT));
                let left = state.left().map(minutes);
                let left = left
                    .map(|t| say!(", {t}", ", {t} left"))
                    .unwrap_or_default();
                ui.label(
                    RichText::new(say!("Stahuje se dál{left}", "Still downloading{left}"))
                        .small()
                        .color(DIM),
                );
            });
        }
        ui.horizontal(|ui| {
            // Zpátky před instalaci už to nejde, program je na místě.
            let first = match self.start.installs && self.installed {
                true => Step::Parts,
                false => Step::Welcome,
            };
            if self.step > first
                && !self.installing.runs()
                && ui.button(Text("Zpět", "Back").now()).clicked()
            {
                self.back();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.forward(ui));
        });
    }

    /// Hlavní tlačítko. Říká, co se po něm stane.
    fn forward(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.installing.runs() {
            ui.spinner();
            ui.label(RichText::new(Text("Instaluji…", "Installing…").now()).color(DIM));
            return;
        }
        match self.step {
            Step::Welcome if self.updates => {
                if primary(ui, Text("Aktualizovat", "Update").now(), true) {
                    self.install(&ctx);
                }
                if ui
                    .button(Text("Projít i nastavení", "Go through the settings too").now())
                    .clicked()
                {
                    self.updates = false;
                    self.next();
                }
            }
            Step::Place => {
                let why = self.wrong_place();
                let label = if self.installed {
                    Text("Pokračovat", "Continue").now()
                } else {
                    Text("Nainstalovat", "Install").now()
                };
                if primary(ui, label, why.is_none()) {
                    match self.installed {
                        true => self.next(),
                        false => self.install(&ctx),
                    }
                }
                if let Some(why) = why {
                    let text = RichText::new(why.now()).color(WARN);
                    ui.add(egui::Label::new(text).wrap());
                }
            }
            Step::Parts => {
                let missing = self.missing_size();
                let label = match missing {
                    0 => Text("Pokračovat", "Continue").now().into(),
                    bytes => say!("Stáhnout {}", "Download {}", size(bytes)),
                };
                let running = self.progress.get().running;
                if primary(ui, &label, running || missing == 0 || self.fits()) {
                    if missing > 0 {
                        self.download(&ctx);
                    } else {
                        self.arrived.store(true, Ordering::Relaxed);
                    }
                    self.next();
                }
            }
            Step::Speech if self.speech != Speech::Ready => {
                if primary(ui, Text("Přeskočit", "Skip").now(), !self.hex.runs()) {
                    self.next();
                }
            }
            Step::Claude if !matches!(self.claude, Some(Ok(()))) => {
                if primary(ui, Text("Přeskočit", "Skip").now(), !self.signing.runs()) {
                    self.next();
                }
            }
            Step::Habits => {
                if primary(ui, Text("Pokračovat", "Continue").now(), true) {
                    match self.set_startup() {
                        Ok(()) => self.next(),
                        Err(e) => self.problem = Some(format!("{e:#}")),
                    }
                }
            }
            Step::Done => self.leave(ui),
            _ => {
                if primary(ui, Text("Pokračovat", "Continue").now(), true) {
                    self.next();
                }
            }
        }
    }

    fn set_startup(&self) -> Result<()> {
        if !self.live {
            return Ok(());
        }
        let command = self
            .startup
            .then(|| place::startup(&self.start.home))
            .transpose()?;
        // Zapnuté může být i pro Lunu v jiné složce.
        if command == autostart::startup_command() {
            return Ok(());
        }
        autostart::set(command.as_deref()).context(
            Text(
                "spouštění po přihlášení nejde nastavit",
                "starting after sign-in cannot be set",
            )
            .now(),
        )
    }

    fn leave(&mut self, ui: &mut Ui) {
        let running = self.live && autostart::is_running();
        // Běžící Luna si změny přečte sama, jen nová instalace ji musí vystřídat.
        let switch = self.start.installs && running;
        let label = match (switch, running) {
            (true, _) => Text(
                "Ukončit běžící a spustit tuhle",
                "Quit the running one and start this one",
            )
            .now(),
            (_, true) => Text("Zavřít", "Close").now(),
            _ => Text("Spustit Lunu", "Start Luna").now(),
        };
        if primary(ui, label, true) {
            self.store_now();
            let started = match (switch, running) {
                (false, true) => Ok(()),
                (true, _) if !place::quit_running(Duration::from_secs(20)) => {
                    Err(anyhow::anyhow!(STILL_RUNNING.now()))
                }
                _ => place::launch(&self.start.home),
            };
            match started {
                // Dokud se stahuje, okno zůstane, jinak by se stahování přerušilo.
                Ok(()) if self.progress.get().running => {
                    self.note = Some(
                        Text(
                            "Luna běží. Okno nechte otevřené, než se dostáhne zbytek.",
                            "Luna is running. Keep this window open until the rest is downloaded.",
                        )
                        .now()
                        .into(),
                    );
                }
                Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.problem = Some(format!("{e:#}")),
            }
        }
    }

    fn wrong_place(&self) -> Option<Text> {
        if !self.installed
            && let Some(why) = place::refusal(Path::new(self.home.trim()))
        {
            return Some(why);
        }
        let models = self.folder();
        (!models.is_absolute() || models.parent().is_none()).then_some(Text(
            "Napište celou cestu ke složce s modely.",
            "Enter the full path to the model folder.",
        ))
    }

    fn fits(&self) -> bool {
        self.machine
            .drive_of(&self.folder())
            .is_none_or(|d| d.free > self.missing_size() + 2 * GB)
    }

    fn welcome(&mut self, ui: &mut Ui) {
        title(
            ui,
            if self.updates {
                Text("Nová verze Luny", "A new version of Luna").now()
            } else {
                Text("Vítejte u Luny", "Welcome to Luna").now()
            },
            match (self.updates, self.start.installs) {
                (true, _) => Text(
                    "Luna už na počítači je. Vymění se jen program, vaše data, nastavení a modely \
                     zůstanou. Běžící Luna se napřed ukončí.",
                    "Luna is already on this computer. Only the program is replaced, your data, \
                     settings and models stay. A running Luna is closed first.",
                )
                .now(),
                (_, true) => Text(
                    "Hlasová asistentka, která většinu věcí vyřídí přímo na vašem počítači. \
                     Průvodce ji nainstaluje, stáhne potřebné modely a nastaví. Všechno jde \
                     později změnit.",
                    "A voice assistant that handles most things right on your computer. This \
                     guide installs her, downloads the models she needs and sets her up. \
                     Everything can be changed later.",
                )
                .now(),
                _ => Text(
                    "Projdete znovu celé nastavení. Co už máte, zůstane, jak je, dokud to \
                     nezměníte.",
                    "You go through the whole setup again. What you already have stays as it is \
                     until you change it.",
                )
                .now(),
            },
        );
        language_card(ui, &mut self.draft.jazyk);
        card(
            ui,
            icons::SCREEN,
            Text("Tento počítač", "This computer").now(),
            |ui| {
                let memory = self.machine.card_memory();
                let (card, verdict, good) = match &self.machine.card {
                    Some(card) => (
                        format!("{}, {}", card.name, size(card.memory)),
                        match memory {
                            m if m >= Part::Model.needs() => Text(
                                "Zvládne větší místní model i obrázky.",
                                "It can run the larger local model and pictures.",
                            )
                            .now(),
                            m if m >= Part::Maly.needs() => Text(
                                "Zvládne menší místní model.",
                                "It can run the smaller local model.",
                            )
                            .now(),
                            _ => Text(
                                "Na místní model nestačí. Volné věty bude vyřizovat Claude.",
                                "Not enough for a local model. Claude will handle \
                                 free-form sentences.",
                            )
                            .now(),
                        },
                        memory >= Part::Maly.needs(),
                    ),
                    None => (
                        Text("nerozpoznaná", "not recognized").now().into(),
                        Text(
                            "Bez místního modelu bude volné věty vyřizovat Claude.",
                            "Without a local model, Claude will handle free-form sentences.",
                        )
                        .now(),
                        false,
                    ),
                };
                check(
                    ui,
                    good,
                    Text("Grafická karta", "Graphics card").now(),
                    &card,
                    verdict,
                );
                let ram = self.machine.ram;
                let enough = ram >= 15 * GB;
                check(
                    ui,
                    enough,
                    Text("Paměť", "Memory").now(),
                    &size(ram),
                    if enough {
                        ""
                    } else {
                        Text(
                            "S modely bude počítač pomalejší, doporučujeme 16 GB.",
                            "With models the computer will be slower, we recommend 16 GB.",
                        )
                        .now()
                    },
                );
                for drive in &self.machine.disks {
                    let kind = match drive.fast {
                        Some(true) => {
                            Text("rychlý, hodí se na modely", "fast, good for models").now()
                        }
                        Some(false) => Text(
                            "pomalý, modely by se načítaly přes minutu",
                            "slow, models would take over a minute to load",
                        )
                        .now(),
                        None => "",
                    };
                    check(
                        ui,
                        drive.fast != Some(false),
                        &say!("Disk {}", "Drive {}", drive.letter),
                        &say!("volných {}", "{} free", size(drive.free)),
                        kind,
                    );
                }
            },
        );
        if !self.updates {
            card(
                ui,
                icons::SHIELD,
                Text("Než začnete", "Before you start").now(),
                |ui| {
                    for text in [
                        Text(
                            "Nic se nestáhne ani nezapne, dokud to nepotvrdíte.",
                            "Nothing is downloaded or turned on until you confirm it.",
                        )
                        .now(),
                        Text(
                            "Zvuk z mikrofonu zpracovává jen tento počítač.",
                            "Only this computer processes the sound from the microphone.",
                        )
                        .now(),
                        Text(
                            "Průvodce můžete kdykoli zavřít, příště naváže.",
                            "You can close the guide at any time, it continues next time.",
                        )
                        .now(),
                    ] {
                        ui.label(format!("•  {text}"));
                    }
                },
            );
        }
    }

    fn place(&mut self, ui: &mut Ui) {
        title(
            ui,
            Text("Umístění", "Location").now(),
            Text(
                "Program je malý. Modely zaberou i desítky GB a čtou se při každém použití, patří \
                 proto na rychlý disk.",
                "The program is small. Models can take tens of GB and are read on every use, so \
                 they belong on a fast drive.",
            )
            .now(),
        );
        let ctx = ui.ctx().clone();
        if !self.installed {
            card(
                ui,
                icons::FOLDER,
                Text("Program a vaše data", "The program and your data").now(),
                |ui| {
                    let (button, _) = folder_field(ui, &mut self.home);
                    if button && !self.folder.runs() {
                        self.folder_for_models = false;
                        self.folder.start(&ctx, setup::choose_folder);
                    }
                    hint(
                        ui,
                        Text(
                            "Instaluje se jen pro vás, správce počítače není potřeba.",
                            "It is installed only for you, no administrator is needed.",
                        )
                        .now(),
                    );
                },
            );
        }
        card(ui, icons::CHIP, Text("Modely", "Models").now(), |ui| {
            let (button, _) = folder_field(ui, &mut self.models);
            if button && !self.folder.runs() {
                self.folder_for_models = true;
                self.folder.start(&ctx, setup::choose_folder);
            }
            match self.machine.drive_of(&self.folder()) {
                Some(drive) => {
                    let free = say!(
                        "Na disku {} je volných {}.",
                        "Drive {} has {} free.",
                        drive.letter,
                        size(drive.free)
                    );
                    match drive.fast {
                        Some(false) => {
                            ui.label(
                                RichText::new(say!(
                                    "{free} Je ale pomalý.",
                                    "{free} But it is slow."
                                ))
                                .color(WARN),
                            );
                        }
                        _ => hint(ui, &free),
                    }
                }
                None => hint(
                    ui,
                    Text("Tenhle disk neznám.", "I do not know this drive.").now(),
                ),
            }
        });
    }

    fn parts(&mut self, ui: &mut Ui) {
        title(
            ui,
            Text("Co má umět", "Features").now(),
            Text(
                "Vybrané se stáhne. Cokoli jde přidat později, průvodce najdete v Nastavení.",
                "What you select is downloaded. Anything can be added later, you will find this \
                 guide in Settings.",
            )
            .now(),
        );
        let card_memory = self.machine.card_memory();
        ui.horizontal(|ui| {
            if ui.button(Text("Doporučené", "Recommended").now()).clicked() {
                self.saved.casti = self.machine.recommended();
            }
            if ui
                .button(
                    Text(
                        "Všechno, co počítač zvládne",
                        "Everything this computer can run",
                    )
                    .now(),
                )
                .clicked()
            {
                self.saved.casti = Part::ALL
                    .into_iter()
                    .filter(|p| p.needs() <= card_memory)
                    .collect();
            }
            if ui.button(Text("Jen hlas", "Voice only").now()).clicked() {
                self.saved.casti = vec![Part::Hlas];
            }
        });
        let folder = self.folder();
        let groups: [(Text, Icon, &[Part]); 3] = [
            (
                Text("Základ", "Basics"),
                icons::TALK,
                &[Part::Hlas, Part::Model, Part::Maly],
            ),
            (
                Text("Dokumenty a jazyky", "Documents and languages"),
                icons::MEMORY,
                &[Part::Skeny, Part::Hledani, Part::Preklad],
            ),
            (
                Text("Navíc", "Extras"),
                icons::BOLT,
                &[Part::Kresleni, Part::Upravy, Part::Klikani, Part::Majitel],
            ),
        ];
        for (name, icon, parts) in groups {
            card(ui, icon, name.now(), |ui| {
                for part in parts {
                    let there = part.is_there(&folder, &self.draft);
                    let mut on = self.saved.casti.contains(part);
                    if part_row(ui, *part, &mut on, there, card_memory) {
                        self.saved.casti.retain(|p| p != part);
                        if on {
                            self.saved.casti.push(*part);
                        }
                    }
                }
            });
        }
        if !self.fits() {
            ui.label(
                RichText::new(
                    Text(
                        "Na vybraném disku na to není dost místa. Uberte, nebo zvolte jiný.",
                        "The selected drive does not have enough space for this. Select less, or \
                         choose another drive.",
                    )
                    .now(),
                )
                .color(WARN),
            );
        }
        hint(
            ui,
            Text(
                "Stažením souhlasíte s licencemi vybraných součástí.",
                "By downloading you accept the licenses of the selected features.",
            )
            .now(),
        );
    }

    fn downloading(&mut self, ui: &mut Ui) {
        let state = self.progress.get();
        let left = self.missing_size();
        let done = left == 0 && !state.running;
        title(
            ui,
            if done {
                Text("Staženo", "Downloaded").now()
            } else {
                Text("Stahování", "Downloading").now()
            },
            if done {
                Text(
                    "Všechno vybrané je na místě a prošlo kontrolou.",
                    "Everything you selected is in place and has been checked.",
                )
                .now()
            } else {
                Text(
                    "Můžete pokračovat, stahuje se dál. Co přijde, začne Luna hned používat.",
                    "You can continue, the download goes on. Luna starts using each part as soon \
                     as it arrives.",
                )
                .now()
            },
        );
        if !done {
            card(ui, icons::BACKUP, Text("Průběh", "Progress").now(), |ui| {
                let part = state.done as f32 / state.total.max(1) as f32;
                ui.add(ProgressBar::new(part).show_percentage().fill(ACCENT));
                if state.running {
                    ui.label(format!("{} {}", state.doing.now(), state.file));
                    let speed = format!("{:.0} MB/s", state.speed / 1e6);
                    let left = state.left().map(minutes);
                    let left = left
                        .map(|t| say!(", zbývá {t}", ", {t} left"))
                        .unwrap_or_default();
                    hint(
                        ui,
                        &say!(
                            "{} z {}, {speed}{left}",
                            "{} of {}, {speed}{left}",
                            size(state.done),
                            size(state.total)
                        ),
                    );
                    if ui.button(Text("Pozastavit", "Pause").now()).clicked() {
                        self.progress.stop();
                    }
                } else {
                    ui.label(say!(
                        "Zbývá stáhnout {}.",
                        "{} left to download.",
                        size(left)
                    ));
                    if let Some(problem) = &state.problem {
                        ui.label(RichText::new(problem).color(BAD));
                    }
                    if ui
                        .button(Text("Pokračovat ve stahování", "Resume the download").now())
                        .clicked()
                    {
                        self.download(&ui.ctx().clone());
                    }
                }
            });
        }
        card(
            ui,
            icons::CHIP,
            Text("Součásti", "Selected features").now(),
            |ui| {
                let folder = self.folder();
                for part in &self.saved.casti {
                    let there = part.is_there(&folder, &self.draft);
                    check(ui, there, part.name().now(), &size(part.size()), "");
                }
                if self.saved.casti.is_empty() {
                    hint(
                        ui,
                        Text(
                            "Nic jste nevybrali, stahovat není co.",
                            "You selected nothing, there is nothing to download.",
                        )
                        .now(),
                    );
                }
            },
        );
    }

    fn hearing(&mut self, ui: &mut Ui) {
        title(
            ui,
            Text("Řeč", "Speech").now(),
            Text(
                "Co řeknete, přepisuje program Hex. Běží jen na vašem počítači a je zdarma. Bez \
                 něj můžete Luně psát.",
                "What you say is transcribed by a program called Hex. It runs only on your \
                 computer and is free. Without it you can type to Luna.",
            )
            .now(),
        );
        let ctx = ui.ctx().clone();
        let mut job: Option<(Text, Work)> = None;
        card(ui, icons::MIC, "Hex", |ui| {
            let looking = self.speech_at.is_none() && self.live;
            if self.hex.runs() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.hex_does.now());
                });
                let state = self.hex_progress.get();
                if state.running {
                    let part = state.done as f32 / state.total.max(1) as f32;
                    ui.add(ProgressBar::new(part).fill(ACCENT));
                }
                return;
            }
            if looking {
                hint(ui, Text("Zjišťuji…", "Checking…").now());
                return;
            }
            match &self.speech {
                Speech::Missing => {
                    ui.label(Text("Hex na počítači není.", "Hex is not on this computer.").now());
                    hint(
                        ui,
                        &say!(
                            "Stáhne se jeho instalace z GitHubu ({}), ověří se a otevře. Dál vás \
                             povede sama.",
                            "Its installer is downloaded from GitHub ({}), checked and opened. It \
                             guides you from there.",
                            size(catalog::HEX.size)
                        ),
                    );
                    if ui
                        .button(
                            Text("Stáhnout a nainstalovat Hex", "Download and install Hex").now(),
                        )
                        .clicked()
                    {
                        let (folder, progress) = (self.folder(), self.hex_progress.clone());
                        job = Some((
                            Text(
                                "Instaluji Hex, dokončete to v jeho okně…",
                                "Installing Hex, finish it in its window…",
                            ),
                            Box::new(move || wait(setup::install_hex(&folder, &progress))),
                        ));
                    }
                }
                Speech::Off => {
                    ui.label(
                        Text(
                            "Hex je nainstalovaný, ale neběží.",
                            "Hex is installed but not running.",
                        )
                        .now(),
                    );
                    if ui.button(Text("Spustit Hex", "Start Hex").now()).clicked() {
                        job = Some((
                            Text("Spouštím Hex…", "Starting Hex…"),
                            Box::new(|| {
                                Hex::new(None).open()?;
                                std::thread::sleep(Duration::from_secs(3));
                                Ok(())
                            }),
                        ));
                    }
                }
                Speech::NoModel => {
                    ui.label(Text("Hexu chybí model řeči.", "Hex has no speech model.").now());
                    hint(
                        ui,
                        Text(
                            "Parakeet v3 umí česky i anglicky. Stáhne se asi 0,7 GB.",
                            "Parakeet v3 understands Czech and English. The download is about 0.7 \
                             GB.",
                        )
                        .now(),
                    );
                    if ui
                        .button(Text("Stáhnout model řeči", "Download the speech model").now())
                        .clicked()
                    {
                        job = Some((
                            Text(
                                "Stahuji model řeči, trvá to několik minut…",
                                "Downloading the speech model, it takes a few minutes…",
                            ),
                            Box::new(|| Hex::new(None).get_model(setup::SPEECH_MODEL)),
                        ));
                    }
                }
                Speech::Ready => {
                    check(
                        ui,
                        true,
                        Text("Hex je připravený", "Hex is ready").now(),
                        "",
                        "",
                    );
                }
                Speech::Problem(why) => {
                    ui.label(RichText::new(why).color(WARN));
                    hint(
                        ui,
                        Text("Zkouším to dál sama.", "I keep trying on my own.").now(),
                    );
                }
            }
        });
        if let Some((does, work)) = job {
            self.problem = None;
            self.hex_does = does;
            self.hex.start(&ctx, work);
        }
        if self.speech == Speech::Ready {
            card(
                ui,
                icons::SPEAKER,
                Text("Zkouška mikrofonu", "Microphone test").now(),
                |ui| {
                    if self.trial.runs() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                Text(
                                    "Mluvte, nahrávám čtyři sekundy…",
                                    "Speak, I am recording for four seconds…",
                                )
                                .now(),
                            );
                        });
                    } else if ui
                        .button(Text("Nahrát a přepsat", "Record and transcribe").now())
                        .clicked()
                    {
                        self.heard = None;
                        self.trial.start(&ctx, || {
                            let recording = wake::Recording::start()?;
                            std::thread::sleep(LISTEN);
                            recording.transcribe(&Hex::new(None))
                        });
                    }
                    match &self.heard {
                        Some(Ok(text)) => {
                            ui.label(say!("Slyšela jsem: „{text}“", "I heard: “{text}”"));
                        }
                        Some(Err(why)) => {
                            ui.label(RichText::new(why).color(WARN));
                        }
                        None => hint(
                            ui,
                            Text(
                                "Zkuste třeba „Luno, kolik je hodin?“ Nahrávka se neuloží.",
                                "Try for example “Luna, what time is it?” The recording \
                             is not saved.",
                            )
                            .now(),
                        ),
                    }
                },
            );
            let s = &mut self.draft;
            card(
                ui,
                icons::TUNE,
                Text("Jak Lunu oslovíte", "How you call Luna").now(),
                |ui| {
                    toggle(
                        ui,
                        &mut s.poslouchat_osloveni,
                        Text("Poslouchat na „Luno“", "Listen for “Luno”").now(),
                        Text(
                            "Jinak se mluví jen s podrženou klávesou, obvykle pravý Ctrl.",
                            "Otherwise you speak only while holding a key, usually the right Ctrl.",
                        )
                        .now(),
                    );
                    toggle(
                        ui,
                        &mut s.spoustet_hex,
                        Text("Spouštět i Hex", "Start Hex too").now(),
                        Text(
                            "Když po spuštění Luny neběží, otevře ho sama.",
                            "If it is not running when Luna starts, she opens it herself.",
                        )
                        .now(),
                    );
                },
            );
        }
    }

    fn signs_in(&mut self, ui: &mut Ui) {
        title(
            ui,
            "Claude",
            Text(
                "Vyřídí, na co místní model nestačí: internet, delší texty a složitější úkoly. \
                 Bez něj funguje jen to, co zvládne počítač.",
                "Handles what the local model cannot: the internet, longer texts and harder \
                 tasks. Without it only what the computer can manage works.",
            )
            .now(),
        );
        let ctx = ui.ctx().clone();
        card(
            ui,
            icons::CLAUDE,
            Text("Připojení", "Connection").now(),
            |ui| {
                if self.signing.runs() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            Text(
                                "Dokončete přihlášení v prohlížeči…",
                                "Finish signing in in the browser…",
                            )
                            .now(),
                        );
                    });
                    return;
                }
                match &self.claude {
                    None => hint(ui, Text("Zjišťuji…", "Checking…").now()),
                    Some(Ok(())) => {
                        check(
                            ui,
                            true,
                            Text("Claude je připojený", "Claude is connected").now(),
                            "",
                            "",
                        );
                        return;
                    }
                    Some(Err(why)) => {
                        ui.label(
                            Text(
                                "Claude zatím připojený není.",
                                "Claude is not connected yet.",
                            )
                            .now(),
                        );
                        hint(ui, why);
                    }
                }
                ui.label(
                    Text(
                        "Potřebujete účet v Claude Console. Je jiný než claude.ai a platí se v \
                         něm podle spotřeby.",
                        "You need a Claude Console account. It is separate from claude.ai and you \
                         pay for what you use.",
                    )
                    .now(),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button(Text("Přihlásit se v prohlížeči", "Sign in in the browser").now())
                        .clicked()
                    {
                        self.problem = None;
                        let (folder, progress) = (self.folder(), Progress::default());
                        self.signing
                            .start(&ctx, move || wait(setup::sign_in(&folder, &progress)));
                    }
                    if ui.button(Text("Zkusit znovu", "Try again").now()).clicked() {
                        self.claude = None;
                    }
                });
                hint(
                    ui,
                    &say!(
                        "Stáhne se přihlašovací program od Anthropicu ({}). Heslo zadáte jen na \
                         jejich stránce, Luna ho neuvidí.",
                        "The sign-in program from Anthropic is downloaded ({}). You enter the \
                         password only on their page, Luna does not see it.",
                        size(catalog::ANT.size)
                    ),
                );
            },
        );
        let s = &mut self.draft;
        card(ui, icons::BOLT, Text("Útrata", "Spending").now(), |ui| {
            row(ui, Text("Model", "Model").now(), "", |ui| {
                super::claude_model(ui, s);
            });
            row(
                ui,
                Text("Měsíční limit", "Monthly limit").now(),
                Text(
                    "V dolarech. Po vyčerpání Claude nedostane nic. Nula znamená bez limitu.",
                    "In dollars. Once it is used up, Claude gets nothing. Zero means no limit.",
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
    }

    fn you(&mut self, ui: &mut Ui) {
        title(
            ui,
            Text("O vás", "About you").now(),
            Text(
                "Ať Luna ví, s kým mluví a jak má znít.",
                "So Luna knows who she is talking to and how to sound.",
            )
            .now(),
        );
        let ctx = ui.ctx().clone();
        let s = &mut self.draft;
        card(ui, icons::PERSON, Text("Vy", "You").now(), |ui| {
            row(
                ui,
                Text("Oslovení", "Form of address").now(),
                Text(
                    "Jak vás má oslovovat, prázdné znamená nijak.",
                    "What Luna calls you, empty means nothing.",
                )
                .now(),
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.osloveni).desired_width(200.0));
                },
            );
            row(ui, Text("Povaha", "Personality").now(), "", |ui| {
                styles(ui, s)
            });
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
        let mut say = false;
        card(
            ui,
            icons::SPEAKER,
            Text("Hlas Luny", "Luna's voice").now(),
            |ui| {
                toggle(
                    ui,
                    &mut s.hlas,
                    Text("Odpovídat nahlas", "Answer aloud").now(),
                    "",
                );
                let natural = !s.hlas_slozka.is_empty();
                let about = match natural {
                    true => "",
                    false => Text(
                        "Přirozené hlasy přibudou, až se stáhnou.",
                        "Natural voices appear once they are downloaded.",
                    )
                    .now(),
                };
                row(ui, Text("Hlas", "Voice").now(), about, |ui| {
                    // stejně: názvy hlasů
                    let all = [
                        WINDOWS_VOICE,
                        "F1",
                        "F2",
                        "F3",
                        "F4",
                        "F5",
                        "M1",
                        "M2",
                        "M3",
                        "M4",
                        "M5",
                    ];
                    let shown = if natural { all.len() } else { 1 };
                    let voices = all[..shown].iter().map(|v| (voice_name(v), v.to_string()));
                    pick(
                        ui,
                        "hlas",
                        voice_name(&s.hlas_jmeno),
                        voices,
                        &mut s.hlas_jmeno,
                    );
                });
                row(ui, Text("Rychlost řeči", "Speech rate").now(), "", |ui| {
                    ui.add(
                        Slider::new(&mut s.rychlost_reci, 0.5..=2.0)
                            .step_by(0.05)
                            .fixed_decimals(2),
                    );
                });
                ui.horizontal(|ui| {
                    let button = Button::new(Text("Vyzkoušet hlas", "Try the voice").now());
                    say = ui.add_enabled(!self.speaking.runs(), button).clicked();
                    if self.speaking.runs() {
                        ui.spinner();
                    }
                });
            },
        );
        if say {
            self.store_now();
            let store = self.store.clone();
            self.speaking.start(&ctx, move || {
                let wav = speech::to_wav(
                    &store,
                    Text(
                        "Dobrý den, jsem Luna. Takhle budu znít.",
                        "Hello, I am Luna. This is how I will sound.",
                    )
                    .now(),
                )?;
                speech::play(&wav);
                Ok(())
            });
        }
    }

    fn habits(&mut self, ui: &mut Ui) {
        title(
            ui,
            Text("Chování", "Behavior").now(),
            Text(
                "Co má Luna dělat sama a co smí.",
                "What Luna does on her own and what she may do.",
            )
            .now(),
        );
        let s = &mut self.draft;
        card(
            ui,
            icons::REPEAT,
            Text("Sama od sebe", "On her own").now(),
            |ui| {
                toggle(
                    ui,
                    &mut self.startup,
                    Text(
                        "Spustit po přihlášení do Windows",
                        "Start after signing in to Windows",
                    )
                    .now(),
                    Text(
                        "Poběží na pozadí, najdete ji u hodin.",
                        "She runs in the background, you will find her by the clock.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.ranni_prehled,
                    Text("Ranní přehled", "Morning overview").now(),
                    Text(
                        "Při prvním ranním rozhovoru řekne počasí, kalendář a úkoly.",
                        "In the first conversation of the morning she tells you the \
                         weather, calendar and tasks.",
                    )
                    .now(),
                );
                toggle(
                    ui,
                    &mut s.upozorneni,
                    Text("Upozornění", "Warnings").now(),
                    Text(
                        "Ozve se, když dochází místo na disku nebo baterie.",
                        "She speaks up when the disk is almost full or the battery is low.",
                    )
                    .now(),
                );
            },
        );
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
                    &mut s.wikipedie,
                    Text("Hledat na Wikipedii", "Search Wikipedia").now(),
                    Text(
                        "Pošle jí hledané slovo, nic jiného.",
                        "It gets the word being looked up, nothing else.",
                    )
                    .now(),
                );
            },
        );
        card(ui, icons::MEMORY, Text("Paměť", "Memory").now(), |ui| {
            toggle(
                ui,
                &mut s.zaznam,
                Text("Vést záznam rozhovorů", "Keep a history of conversations").now(),
                Text(
                    "Zašifrovaný a jen na tomto počítači. Díky němu ví, o čem jste mluvili.",
                    "Encrypted and only on this computer. It lets her know what you talked about.",
                )
                .now(),
            );
            toggle(
                ui,
                &mut s.uceni,
                Text("Učit se z rozhovorů", "Learn from conversations").now(),
                Text(
                    "Zapamatuje si, co jste řekli o sobě a jak to máte rádi.",
                    "She remembers what you said about yourself and how you like things.",
                )
                .now(),
            );
        });
        card(ui, icons::PHONE, Text("Telefon", "Phone").now(), |ui| {
            toggle(
                ui,
                &mut s.telefon,
                Text(
                    "Pustit k Luně aplikaci v telefonu",
                    "Let the phone app reach Luna",
                )
                .now(),
                Text(
                    "Na domácí síti. Windows se při prvním spuštění zeptají, jestli ji smí pustit \
                     přes bránu firewall.",
                    "On your home network. On the first start Windows asks whether to let her \
                     through the firewall.",
                )
                .now(),
            );
        });
    }

    fn done(&mut self, ui: &mut Ui) {
        let (heading, text) = match self.updates {
            true => (
                Text("Aktualizováno", "Updated").now(),
                Text(
                    "Luna má novou verzi. Data i nastavení zůstaly.",
                    "Luna has a new version. Your data and settings stayed.",
                )
                .now(),
            ),
            false => (
                Text("Hotovo", "All set").now(),
                Text(
                    "Všechno jde kdykoli změnit v Nastavení, i tenhle průvodce tam najdete.",
                    "Everything can be changed in Settings at any time, you will find this guide \
                     there too.",
                )
                .now(),
            ),
        };
        title(ui, heading, text);
        if let Some(note) = &self.note {
            ui.label(RichText::new(note).color(ACCENT));
        }
        card(
            ui,
            icons::CHECK,
            Text("Jak to vypadá", "Where things stand").now(),
            |ui| {
                let s = &self.draft;
                let file = |path: &str| !path.is_empty() && Path::new(path).is_file();
                let natural = s.hlas_jmeno != WINDOWS_VOICE && !s.hlas_slozka.is_empty();
                check(
                    ui,
                    natural,
                    Text("Hlas", "Voice").now(),
                    &voice_name(&s.hlas_jmeno),
                    "",
                );
                let model = s.mistni_model && file(&s.mistni_model_soubor);
                check(
                    ui,
                    model,
                    Text("Místní model", "Local model").now(),
                    if model {
                        Text("připravený", "ready").now()
                    } else {
                        Text("není", "missing").now()
                    },
                    if model {
                        ""
                    } else {
                        Text(
                            "Volné věty bude vyřizovat Claude.",
                            "Claude will handle free-form sentences.",
                        )
                        .now()
                    },
                );
                let ready = self.speech == Speech::Ready;
                check(
                    ui,
                    ready,
                    Text("Přepis řeči", "Speech transcription").now(),
                    if ready {
                        Text("Hex je připravený", "Hex is ready").now()
                    } else {
                        Text("zatím ne", "not yet").now()
                    },
                    if ready {
                        ""
                    } else {
                        Text(
                            "Zatím můžete psát, hlas se připojí, až Hex poběží.",
                            "You can type for now, voice joins in once Hex is running.",
                        )
                        .now()
                    },
                );
                let claude = matches!(self.claude, Some(Ok(())));
                check(
                    ui,
                    claude,
                    "Claude",
                    if claude {
                        Text("připojený", "connected").now()
                    } else {
                        Text("zatím ne", "not yet").now()
                    },
                    if claude && self.signed {
                        Text(
                            "Už běžící Luna se k němu připojí po novém spuštění.",
                            "A Luna that is already running connects to it after a restart.",
                        )
                        .now()
                    } else {
                        ""
                    },
                );
                let left = self.missing_size();
                if left > 0 {
                    check(
                        ui,
                        false,
                        Text("Stahování", "Download").now(),
                        &say!("zbývá {}", "{} left", size(left)),
                        "",
                    );
                }
            },
        );
        card(ui, icons::BULB, Text("Co dál", "What next").now(), |ui| {
            for text in [
                Text(
                    "Řekněte „Luno, co všechno umíš?“ nebo „Luno, začni zkoušku“, ta s vámi \
                     projde hlavní povely.",
                    "Say “Luna, what can you do?” or “Luna, start the voice test”, which takes \
                     you through the main commands.",
                )
                .now(),
                Text(
                    "Telefon a kalendář Proton připojíte v okně Luny na záložce Přehled.",
                    "Connect the phone and the Proton calendar in Luna's window on the Overview \
                     tab.",
                )
                .now(),
                Text(
                    "Aby Luna poznala jen váš hlas, ukažte jí ho v Nastavení.",
                    "To make Luna recognize only your voice, show it to her in Settings.",
                )
                .now(),
            ] {
                ui.label(format!("•  {text}"));
            }
        });
    }
}

impl eframe::App for Wizard {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.whole(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.progress.stop();
        self.use_arrived();
        if self.installed {
            self.store_now();
            self.remember();
        }
    }
}

fn title(ui: &mut Ui, heading: &str, text: &str) {
    ui.heading(heading);
    ui.label(RichText::new(text).color(DIM));
    ui.add_space(4.0);
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(DIM));
}

fn primary(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let text = RichText::new(label).color(SIDE).strong();
    let button = Button::new(text)
        .fill(ACCENT)
        .stroke(egui::Stroke::NONE)
        .min_size(vec2(120.0, 34.0));
    ui.add_enabled(enabled, button).clicked()
}

/// Pole s cestou a tlačítko na výběr. Vrátí, jestli se na něj kliklo a jestli se text změnil.
fn folder_field(ui: &mut Ui, path: &mut String) -> (bool, bool) {
    ui.horizontal(|ui| {
        let width = ui.available_width() - 100.0;
        let field = ui.add(TextEdit::singleline(path).desired_width(width));
        (
            ui.button(Text("Vybrat…", "Browse…").now()).clicked(),
            field.changed(),
        )
    })
    .inner
}

/// Řádek se stavem: v pořádku, nebo na co si dát pozor. Rada, která se vedle nevejde, jde pod něj.
fn check(ui: &mut Ui, good: bool, name: &str, value: &str, hint: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        if good {
            ui.add(icons::show(ui, icons::CHECK, 17.0, ACCENT));
        } else {
            let (area, _) = ui.allocate_exact_size(vec2(17.0, 17.0), egui::Sense::hover());
            ui.painter().circle_filled(area.center(), 4.0, WARN);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(name);
            ui.label(RichText::new(value).color(DIM));
            if !hint.is_empty() {
                let hint = RichText::new(hint).small().color(DIM);
                ui.add(egui::Label::new(hint).extend());
            }
        });
    });
}

/// Součást s vypínačem, velikostí a licencí. Vrátí, jestli ji uživatel přepnul.
fn part_row(ui: &mut Ui, part: Part, on: &mut bool, there: bool, card: u64) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 150.0).max(150.0);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(part.name().now());
            ui.label(RichText::new(part.about().now()).small().color(DIM));
            if part.needs() > card && !there {
                let text = say!(
                    "Chce kartu aspoň s {} paměti, jinak bude pomalá.",
                    "Needs a card with at least {} of memory, otherwise it will be slow.",
                    size(part.needs())
                );
                ui.label(RichText::new(text).small().color(WARN));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = switch(ui, on, part.name().now()).changed();
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let state = if there {
                    Text("staženo", "downloaded").now().into()
                } else {
                    size(part.size())
                };
                ui.label(RichText::new(state).small());
                let (license, link) = part.license();
                ui.hyperlink_to(RichText::new(license).small().color(ACCENT), link);
            });
        });
    });
    changed
}

/// Okno odinstalace.
struct Uninstaller {
    /// Přečte se jednou při otevření, nastavení se pak může smazat.
    language: Lang,
    home: PathBuf,
    models: Option<PathBuf>,
    models_size: u64,
    what: Remove,
    work: Job<Result<()>>,
    done: Option<Result<(), String>>,
}

pub fn open_uninstaller(home: PathBuf) -> Result<()> {
    let window = Uninstaller::new(home);
    let language = window.language;
    let title = reply::within(language, || {
        Text("Odinstalace Luny", "Uninstall Luna").now()
    });
    let mut options = options();
    options.viewport = options
        .viewport
        .with_title(title)
        .with_inner_size([620.0, 440.0])
        .with_min_inner_size([520.0, 380.0]);
    eframe::run_native(
        title,
        options,
        Box::new(|cc| {
            dress(&cc.egui_ctx);
            Ok(Box::new(window))
        }),
    )
    .map_err(|e| {
        reply::within(language, || {
            anyhow::anyhow!(say!("okno odinstalace: {e}", "the uninstall window: {e}"))
        })
    })
}

impl Uninstaller {
    fn new(home: PathBuf) -> Self {
        let models = Saved::load(&home.join("data"))
            .map(|s| PathBuf::from(s.slozka))
            .filter(|p| p.is_absolute());
        let models_size = models.as_ref().map_or(0, |folder| {
            let checked = download::Checked::load(folder);
            checked.size_of_ours(folder)
        });
        Self {
            language: settings::language(&home.join("data/nastaveni.toml")),
            home,
            models,
            models_size,
            what: Remove {
                data: false,
                models: models_size > 0,
            },
            work: Job::default(),
            done: None,
        }
    }

    fn whole(&mut self, ui: &mut Ui) {
        reply::within(self.language, || self.contents(ui));
    }

    fn contents(&mut self, ui: &mut Ui) {
        if let Some(done) = self.work.take() {
            self.done = Some(done.map_err(|e| format!("{e:#}")));
        }
        let gone = matches!(self.done, Some(Ok(())));
        Panel::bottom("ovladani")
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(BACK)
                    .inner_margin(Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| {
                if let Some(Err(why)) = &self.done {
                    ui.label(RichText::new(why).color(BAD));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if gone {
                        if primary(ui, Text("Zavřít", "Close").now(), true) {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        return;
                    }
                    if self.work.runs() {
                        ui.spinner();
                        return;
                    }
                    if primary(ui, Text("Odinstalovat", "Uninstall").now(), true) {
                        let (home, models, what) =
                            (self.home.clone(), self.models.clone(), self.what);
                        self.work.start(&ui.ctx().clone(), move || {
                            if place::is_in_use(&home) {
                                anyhow::ensure!(
                                    place::quit_running(Duration::from_secs(20)),
                                    STILL_RUNNING.now()
                                );
                            }
                            place::uninstall(&home, models.as_deref(), what)
                        });
                    }
                    if ui.button(Text("Nechat Lunu", "Keep Luna").now()).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BACK)
                    .inner_margin(Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                if gone {
                    let kept = match self.what.data {
                        true => Text("Nezůstalo po ní nic.", "Nothing is left of her.").now(),
                        false => Text(
                            "Vaše data zůstala ve složce, nová instalace je zase najde.",
                            "Your data stayed in the folder, a new installation will find it \
                             again.",
                        )
                        .now(),
                    };
                    return title(ui, Text("Luna je pryč", "Luna is gone").now(), kept);
                }
                ScrollArea::vertical().show(ui, |ui| {
                    title(
                        ui,
                        Text("Odinstalovat Lunu", "Uninstall Luna").now(),
                        &shown(&self.home),
                    );
                    card(
                        ui,
                        icons::TRASH,
                        Text("Smazat i", "Also delete").now(),
                        |ui| {
                            toggle(
                                ui,
                                &mut self.what.data,
                                Text("Moje data", "My data").now(),
                                Text(
                                    "Rozhovory, paměť, úkoly a nastavení. Vrátit to nejde.",
                                    "Conversations, memory, tasks and settings. This cannot be \
                                     undone.",
                                )
                                .now(),
                            );
                            if self.models_size > 0 {
                                let hint = say!(
                                    "{}. Jen to, co stáhla Luna, vaše soubory zůstanou.",
                                    "{}. Only what Luna downloaded, your files stay.",
                                    size(self.models_size)
                                );
                                toggle(
                                    ui,
                                    &mut self.what.models,
                                    Text("Stažené modely", "Downloaded models").now(),
                                    &hint,
                                );
                            }
                        },
                    );
                    hint(
                        ui,
                        Text(
                            "Hex zůstane, odinstaluje se zvlášť v Nastavení Windows.",
                            "Hex stays, uninstall it separately in Windows Settings.",
                        )
                        .now(),
                    );
                });
            });
    }
}

impl eframe::App for Uninstaller {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.whole(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gui::tests::{drawn_by, misfits_among},
        pc,
        reply::{tests::czech_left, within},
        settings,
        setup::{Drive, download::tests::showing},
    };

    fn machine() -> Machine {
        Machine {
            card: Some(pc::Card {
                name: "NVIDIA GeForce RTX 4070".into(),
                memory: 12 * GB - GB / 50,
            }),
            ram: 32 * GB,
            disks: vec![
                Drive {
                    letter: 'C',
                    free: 120 * GB,
                    fast: Some(true),
                },
                Drive {
                    letter: 'E',
                    free: 900 * GB,
                    fast: Some(false),
                },
                Drive {
                    letter: 'F',
                    free: 300 * GB,
                    fast: Some(true),
                },
            ],
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("luna-okno-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn wizard(home: &Path, installs: bool) -> Wizard {
        wizard_in(Lang::Cs, home, installs)
    }

    fn wizard_in(language: Lang, home: &Path, installs: bool) -> Wizard {
        let start = Start {
            home: home.into(),
            data: home.join("data"),
            installs,
            language,
        };
        Wizard::new(start, machine(), false).unwrap()
    }

    fn draw(
        ctx: &egui::Context,
        app: &mut Wizard,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        fn texts(shape: &egui::Shape, all: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Vec(inside) => inside.iter().for_each(|s| texts(s, all)),
                egui::Shape::Text(t) => {
                    all.push((t.galley.text().into(), t.pos + t.galley.size() / 2.0));
                }
                _ => {}
            }
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(960.0, 720.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.whole(ui));
        out.textures_delta.clear();
        let mut all = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut all));
        all
    }

    fn click(ctx: &egui::Context, app: &mut Wizard, text: &str) {
        draw(ctx, app, Vec::new());
        let seen = draw(ctx, app, Vec::new());
        let at = seen
            .iter()
            .rev()
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("„{text}“ není vidět: {seen:?}"))
            .1;
        draw(ctx, app, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let event = egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(ctx, app, vec![event]);
        }
        draw(ctx, app, Vec::new());
    }

    #[test]
    fn whole_guide_can_be_clicked_through() {
        let home = folder("pruchod");
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut app = wizard(&home, false);
        assert_eq!(app.saved.casti, [Part::Hlas, Part::Model, Part::Skeny]);
        assert_eq!(app.models, r"F:\Luna-modely");
        click(&ctx, &mut app, "Pokračovat");
        assert_eq!(app.step, Step::Place);
        click(&ctx, &mut app, "Pokračovat");
        // Bez výběru se nestahuje nic, jinak by zkouška sahala na internet.
        app.saved.casti.clear();
        click(&ctx, &mut app, "Pokračovat");
        assert_eq!(app.step, Step::Download);
        click(&ctx, &mut app, "Pokračovat");
        click(&ctx, &mut app, "Přeskočit");
        assert_eq!(app.step, Step::Claude);
        assert!(setup::is_unfinished(&home.join("data")));
        // Po zavření se naváže na stejném kroku.
        drop(app);
        let mut app = wizard(&home, false);
        assert_eq!(app.step, Step::Claude);
        click(&ctx, &mut app, "Přeskočit");
        app.draft.osloveni = "kapitáne".into();
        click(&ctx, &mut app, "Pokračovat");
        click(&ctx, &mut app, "Pokračovat");
        assert_eq!(app.step, Step::Done);
        assert!(setup::is_finished(&home.join("data")));
        let stored = Store::open(&home.join("data/nastaveni.toml")).unwrap();
        assert_eq!(stored.get().osloveni, "kapitáne");
        click(&ctx, &mut app, "Zpět");
        assert_eq!(app.step, Step::Habits);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn existing_setup_is_only_shown() {
        let home = folder("stavajici");
        let store = Store::open(&home.join("data/nastaveni.toml")).unwrap();
        store
            .change(|s| s.mistni_model_soubor = "Q:/Luna/modely/gemma.gguf".into())
            .unwrap();
        let app = wizard(&home, false);
        assert_eq!(app.models, r"Q:\Luna");
        assert!(app.saved.hotovo && app.saved.casti.is_empty());
        assert_eq!(app.step, Step::Welcome);
        // Nový program do složky, kde už Luna je, nabídne aktualizaci.
        std::fs::write(home.join(place::PROGRAM), "stará").unwrap();
        let mut app = wizard(&home, true);
        assert!(app.updates && !app.installed);
        let ctx = egui::Context::default();
        dress(&ctx);
        click(&ctx, &mut app, "Projít i nastavení");
        assert_eq!(app.step, Step::Place);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn wrong_place_stops_the_installation() {
        let home = folder("cizi");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("dopis.txt"), "můj").unwrap();
        let mut app = wizard(&home, true);
        assert!(app.wrong_place().is_some());
        app.home = shown(&home.join("Luna"));
        assert_eq!(app.wrong_place(), None);
        app.models = "Luna".into();
        assert!(app.wrong_place().is_some());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn sizes_and_times_are_readable() {
        assert_eq!(size(12 * GB), "12 GB");
        assert_eq!(size(7 * GB + GB / 2), "7,5 GB");
        assert_eq!(size(31_157_500), "30 MB");
        assert_eq!(minutes(Duration::from_secs(20)), "do minuty");
        assert_eq!(minutes(Duration::from_secs(600)), "asi 10 min");
        assert_eq!(minutes(Duration::from_secs(7200)), "asi 2 h");
    }

    #[test]
    fn sizes_and_times_have_english() {
        within(Lang::En, || {
            assert_eq!(size(12 * GB), "12 GB");
            assert_eq!(size(GB + GB / 2), "1.5 GB");
            assert_eq!(size(31_157_500), "30 MB");
            assert_eq!(minutes(Duration::from_secs(20)), "under a minute");
            assert_eq!(minutes(Duration::from_secs(600)), "about 10 min");
            assert_eq!(minutes(Duration::from_secs(7200)), "about 2 h");
        });
    }

    fn sees(ctx: &egui::Context, app: &mut Wizard, text: &str) -> bool {
        draw(ctx, app, Vec::new());
        draw(ctx, app, Vec::new()).iter().any(|(t, _)| t == text)
    }

    fn stored(home: &Path) -> String {
        std::fs::read_to_string(home.join("data/nastaveni.toml")).unwrap()
    }

    #[test]
    fn new_guide_starts_in_the_given_language() {
        let home = folder("jazyk-novy");
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut app = wizard_in(Lang::En, &home, true);
        assert!(sees(&ctx, &mut app, "Welcome to Luna"));
        assert!(!sees(&ctx, &mut app, "Vítejte u Luny"));
        click(&ctx, &mut app, "English");
        click(&ctx, &mut app, "Čeština");
        assert!(sees(&ctx, &mut app, "Vítejte u Luny"));
        assert!(sees(&ctx, &mut app, "Pokračovat"));
        // Zkopírování programu by sáhlo do registru, zapíše se jen to, co po něm.
        app.settle().unwrap();
        assert!(stored(&home).contains("jazyk = \"cs\""));
        std::fs::remove_dir_all(&home).unwrap();

        let mut app = wizard_in(Lang::En, &home, true);
        app.settle().unwrap();
        app.go(Step::Done);
        assert!(stored(&home).contains("jazyk = \"en\""));
        assert!(sees(&ctx, &mut app, "All set"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn existing_settings_keep_their_language_until_it_is_changed() {
        let home = folder("jazyk-stary");
        let ctx = egui::Context::default();
        dress(&ctx);
        let file = home.join("data/nastaveni.toml");
        std::fs::create_dir_all(home.join("data")).unwrap();
        std::fs::write(&file, "mesto = \"Brno\"").unwrap();
        let mut app = wizard_in(settings::language(&file), &home, false);
        assert!(sees(&ctx, &mut app, "Vítejte u Luny"));
        app.draft.osloveni = "kapitáne".into();
        app.store_now();
        assert!(stored(&home).contains("jazyk = \"cs\""));

        // Aktualizace nechá nastavení být, jen nově vybraný jazyk se zapíše.
        std::fs::write(home.join(place::PROGRAM), "stará").unwrap();
        let mut app = wizard_in(Lang::Cs, &home, true);
        click(&ctx, &mut app, "Čeština");
        click(&ctx, &mut app, "English");
        assert!(sees(&ctx, &mut app, "A new version of Luna"));
        app.settle().unwrap();
        let now = Store::open(&file).unwrap().get();
        assert_eq!((now.jazyk, now.osloveni.as_str()), (Lang::En, "kapitáne"));
        assert_eq!(now.mesto, "Brno");

        // Ve vybrané složce už nastavení je. Jazyk nikdo nevybral, zůstane tedy ten její.
        let other = folder("jazyk-jinde");
        let mut app = wizard_in(Lang::Cs, &other, true);
        app.home = shown(&home);
        app.settle().unwrap();
        assert_eq!(app.draft.jazyk, Lang::En);
        std::fs::remove_dir_all(home).unwrap();
    }

    fn progress(running: bool) -> Progress {
        showing(download::State {
            doing: Text("Stahuji", "Downloading"),
            file: "model.gguf".into(),
            done: GB,
            total: 7 * GB,
            speed: 50e6,
            running,
            problem: (!running).then(|| "QQQ".into()),
        })
    }

    type Scene = (&'static str, Box<dyn FnMut(&mut Ui)>);

    /// Všechno, co průvodce a odinstalace umí ukázat, v jednom jazyce.
    fn scenes(language: Lang, home: &Path) -> Vec<Scene> {
        let mut all: Vec<Scene> = Vec::new();
        let mut add = |name, home: PathBuf, installs: bool, change: &dyn Fn(&mut Wizard)| {
            let mut app = wizard_in(language, &home, installs);
            app.speech_at = Some(Instant::now());
            change(&mut app);
            all.push((name, Box::new(move |ui| app.whole(ui))));
        };
        let new = |name: &str| home.join(name);
        for step in Step::ALL {
            add("krok nové instalace", new("a"), true, &|a| a.step = step);
            add("krok hotové Luny", new("b"), false, &|a| {
                a.step = step;
                a.speech = Speech::Ready;
                a.claude = Some(Ok(()));
                a.signed = true;
            });
        }
        let old = new("stara");
        std::fs::create_dir_all(old.join("data")).unwrap();
        std::fs::write(old.join(place::PROGRAM), "stará").unwrap();
        let store = Store::open(&old.join("data/nastaveni.toml")).unwrap();
        store.change(|s| s.jazyk = language).unwrap();
        add("aktualizace", old.clone(), true, &|_| {});
        add("aktualizováno", old.clone(), true, &|a| {
            a.step = Step::Done
        });
        for (card, ram) in [(0, 8), (3, 8), (6, 32)] {
            add("slabší počítač", new("c"), true, &|a| {
                a.machine.ram = ram * GB;
                a.machine.card = (card > 0).then(|| pc::Card {
                    name: "NVIDIA".into(),
                    memory: card * GB,
                });
            });
        }
        std::fs::write(home.join("soubor"), "").unwrap();
        std::fs::create_dir_all(home.join("cizi/x")).unwrap();
        for place in ["Luna", "C:\\", &shown(&new("soubor")), &shown(&new("cizi"))] {
            add("špatné místo", new("d"), true, &|a| {
                a.step = Step::Place;
                a.home = place.into();
            });
        }
        for models in ["Luna", "E:\\Luna", "X:\\Luna"] {
            add("složka modelů", new("e"), true, &|a| {
                a.step = Step::Place;
                a.models = models.into();
            });
        }
        add("instaluje se", new("f"), true, &|a| {
            a.step = Step::Place;
            a.installing = Job(Some(channel().1));
        });
        add("málo místa", new("g"), false, &|a| {
            a.step = Step::Parts;
            a.saved.casti = Part::ALL.to_vec();
            a.machine.disks.iter_mut().for_each(|d| d.free = GB);
        });
        add("málo paměti karty", new("g2"), false, &|a| {
            a.step = Step::Parts;
            a.machine.card = None;
        });
        for step in [Step::Download, Step::Habits] {
            add("stahuje se", new("h"), false, &|a| {
                a.step = step;
                a.progress = progress(true);
            });
        }
        add("stahování selhalo", new("h"), false, &|a| {
            a.step = Step::Download;
            a.progress = progress(false);
        });
        add("nic vybraného", new("h"), false, &|a| {
            a.step = Step::Download;
            a.saved.casti.clear();
        });
        for speech in [
            Speech::Missing,
            Speech::Off,
            Speech::NoModel,
            Speech::Problem("QQQ".into()),
        ] {
            add("řeč", new("i"), false, &|a| {
                a.step = Step::Speech;
                a.speech = speech.clone();
            });
        }
        add("mikrofon nahrává", new("i"), false, &|a| {
            a.step = Step::Speech;
            a.speech = Speech::Ready;
            a.trial = Job(Some(channel().1));
        });
        for heard in [Ok("QQQ".into()), Err("QQQ".into())] {
            add("mikrofon slyšel", new("i"), false, &|a| {
                a.step = Step::Speech;
                a.speech = Speech::Ready;
                a.heard = Some(heard.clone());
            });
        }
        add("mikrofon neslyšel", new("i"), false, &|a| {
            a.step = Step::Speech;
            a.speech = Speech::Ready;
            let (send, result) = channel();
            send.send(Ok(None)).unwrap();
            a.trial = Job(Some(result));
        });
        add("Claude není", new("j"), false, &|a| {
            a.step = Step::Claude;
            a.claude = Some(Err("QQQ".into()));
        });
        add("přihlašuje se", new("j"), false, &|a| {
            a.step = Step::Claude;
            a.signing = Job(Some(channel().1));
        });
        add("přirozený hlas", new("k"), false, &|a| {
            a.step = Step::You;
            a.draft.hlas_slozka = "x".into();
            a.draft.hlas_jmeno = "F1".into();
        });

        let mut gone = |name, change: &dyn Fn(&mut Uninstaller)| {
            let mut window = Uninstaller::new(old.clone());
            change(&mut window);
            all.push((name, Box::new(move |ui| window.whole(ui))));
        };
        gone("odinstalace", &|_| {});
        gone("odinstalace s modely", &|w| w.models_size = 7 * GB + GB / 2);
        gone("odinstaluje se", &|w| w.work = Job(Some(channel().1)));
        gone("odinstalace selhala", &|w| {
            w.models_size = 7 * GB;
            w.done = Some(Err(within(language, || STILL_RUNNING.now().into())));
        });
        for data in [true, false] {
            gone("odinstalováno", &|w| {
                w.what.data = data;
                w.done = Some(Ok(()));
            });
        }
        all
    }

    /// Texty stejné v obou jazycích, bez čísel a znamének na krajích.
    const SAME: &[&str] = &[
        "Luna",
        "Claude",
        "Hex",
        "Model",
        "GB",
        "MB",
        "model.gguf",
        "QQQ",
        "NVIDIA",
        "NVIDIA GeForce RTX 4070, 12 GB",
        "pane",
        "Apache",
        "MIT",
        "OpenRAIL-M",
        "CC BY",
        "Čeština",
        "English",
    ];

    /// Je to cesta ke složce, a ne text průvodce?
    fn is_path(text: &str) -> bool {
        text == "Luna" || text.get(1..3) == Some(":\\")
    }

    #[test]
    fn whole_guide_speaks_english() {
        let ctx = egui::Context::default();
        dress(&ctx);
        let size = vec2(960.0, 3000.0);
        let (cs, en) = (folder("cesky"), folder("anglicky"));
        std::fs::create_dir_all(&cs).unwrap();
        std::fs::create_dir_all(&en).unwrap();
        let mut wrong = std::collections::BTreeSet::new();
        let pairs = scenes(Lang::Cs, &cs).into_iter().zip(scenes(Lang::En, &en));
        for ((name, mut czech), (_, mut english)) in pairs {
            let czech = drawn_by(&ctx, size, &mut czech).0;
            let english = drawn_by(&ctx, size, &mut english).0;
            assert!(english.len() > 1, "{name}: {english:?}");
            for seen in &english {
                let bare = seen.text.trim_matches(|c: char| !c.is_alphabetic());
                if bare.is_empty() || SAME.contains(&bare) || is_path(&seen.text) {
                    continue;
                }
                let same = czech.iter().any(|c| c.text == seen.text);
                if same || czech_left(&seen.text, &["“Luno”", "MB/s", "Z-Image"]) {
                    wrong.insert(format!("{name}: {}", seen.text));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        std::fs::remove_dir_all(cs).unwrap();
        std::fs::remove_dir_all(en).unwrap();
    }

    /// Okno jde zmenšit až na nejmenší velikost a nic se v něm nepřekrývá ani nepřesahuje.
    #[test]
    fn guide_fits_the_window() {
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut wrong = std::collections::BTreeSet::new();
        for language in [Lang::Cs, Lang::En] {
            let home = folder("velikost");
            std::fs::create_dir_all(&home).unwrap();
            for (name, mut paint) in scenes(language, &home) {
                let is_guide = !name.starts_with("odinstal");
                let sizes: &[(f32, f32)] = match is_guide {
                    // Vysoké okno ukáže i to, k čemu se jinak musí posunout.
                    true => &[(960.0, 720.0), (720.0, 460.0), (720.0, 3000.0)],
                    false => &[(620.0, 440.0), (520.0, 380.0)],
                };
                for (width, height) in sizes {
                    let mut drawn = drawn_by(&ctx, vec2(*width, *height), &mut paint);
                    // Pole si dlouhou cestu posouvá samo a co je odrolované, nevadí.
                    drawn.0.retain(|s| !is_guide || !is_path(&s.text));
                    for seen in drawn.0.iter_mut().filter(|_| is_guide) {
                        let y = seen.rect.y_range().intersection(seen.clip.y_range());
                        seen.rect = egui::Rect::from_x_y_ranges(seen.rect.x_range(), y);
                    }
                    let below = drawn.0.iter().filter(|s| {
                        let floor = s.clip.bottom().min(*height);
                        // K poslední radě se dá posunout, zbytek musí být vidět hned.
                        !is_guide && s.rect.bottom() > floor + 1.0 && !s.text.starts_with("Hex ")
                    });
                    let below: Vec<String> =
                        below.map(|s| format!("pod okrajem: {}", s.text)).collect();
                    let found = misfits_among(drawn, &[]).into_iter().chain(below);
                    wrong
                        .extend(found.map(|w| format!("{language:?} {name} {width}×{height} {w}")));
                }
            }
            std::fs::remove_dir_all(home).unwrap();
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Projde průvodce naostro: instalace, stahování a odinstalace ve složce `LUNA_KAM`.
    /// Lunu nespustí, ke Claudovi se nehlásí a spouštění po přihlášení nechá být.
    #[test]
    #[ignore = "instaluje a stahuje z internetu"]
    fn real_installation_runs() {
        let top = PathBuf::from(std::env::var("LUNA_KAM").unwrap());
        let (home, models) = (top.join("Luna"), top.join("modely"));
        let start = Start {
            home: home.clone(),
            data: home.join("data"),
            installs: true,
            language: Lang::Cs,
        };
        let ctx = egui::Context::default();
        dress(&ctx);
        let mut app = Wizard::new(start, Machine::look(), true).unwrap();
        println!("{:#?}\nvybráno {:?}", app.machine, app.saved.casti);
        let until = |app: &mut Wizard, what: &str, done: &dyn Fn(&Wizard) -> bool| {
            let since = Instant::now();
            while !done(app) {
                assert_eq!(app.problem, None);
                assert!(since.elapsed() < Duration::from_secs(400), "{what}");
                std::thread::sleep(Duration::from_millis(100));
                draw(&ctx, app, Vec::new());
            }
            println!("{what}: {:.1?}", since.elapsed());
        };
        click(&ctx, &mut app, "Pokračovat");
        app.models = shown(&models);
        click(&ctx, &mut app, "Nainstalovat");
        until(&mut app, "instalace", &|a| a.step == Step::Parts);
        assert!(home.join(place::PROGRAM).is_file());
        assert_eq!(place::installed(), Some(home.clone()));
        app.saved.casti = vec![Part::Hlas, Part::Majitel];
        let label = format!("Stáhnout {}", size(app.missing_size()));
        click(&ctx, &mut app, &label);
        assert_eq!(app.step, Step::Download);
        until(&mut app, "první soubory", &|a| {
            a.progress.get().done > 100 << 20
        });
        click(&ctx, &mut app, "Pozastavit");
        until(&mut app, "pozastavení", &|a| !a.progress.get().running);
        click(&ctx, &mut app, "Pokračovat ve stahování");
        until(&mut app, "zbytek", &|a| !a.progress.get().running);
        draw(&ctx, &mut app, Vec::new());
        assert_eq!(app.missing_size(), 0);
        assert_eq!(app.draft.hlas_jmeno, "F5");
        // Načtenou knihovnu by zkouška na konci nesmazala, hlas se proto zkouší jen na přání.
        if std::env::var_os("LUNA_HLAS").is_some() {
            let wav = speech::to_wav(&app.store, "Dobrý den.").unwrap();
            println!("hlas: {} kB zvuku", wav.len() / 1024);
        }
        click(&ctx, &mut app, "Pokračovat");
        until(&mut app, "Hex", &|a| {
            a.speech_at.is_some() && !a.looking.runs()
        });
        println!("Hex: {:?}", app.speech);
        app.go(Step::Done);
        let store = Store::open(&home.join("data/nastaveni.toml")).unwrap();
        assert!(store.get().hlas_slozka.ends_with("supertonic-3"));
        drop(app);
        let gone = Uninstaller::new(home.clone());
        assert!(gone.models_size > 400 << 20);
        let what = Remove {
            data: true,
            models: true,
        };
        place::uninstall(&home, gone.models.as_deref(), what).unwrap();
        assert!(!home.exists() && !models.exists());
        assert_eq!(place::installed(), None);
    }

    /// Všechny kroky se vykreslí mimo obrazovku do složky `LUNA_OKNO`.
    #[test]
    #[ignore = "otevře okno mimo obrazovku"]
    fn guide_is_painted() {
        struct Shots {
            app: Wizard,
            dir: PathBuf,
            at: usize,
            frame: u32,
        }
        impl eframe::App for Shots {
            fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
                let ctx = ui.ctx().clone();
                if let Some(step) = Step::ALL.get(self.at) {
                    self.app.step = *step;
                }
                self.app.whole(ui);
                self.frame += 1;
                if self.frame == 6 {
                    let file = self.dir.join(format!("pruvodce-{}.png", self.at));
                    ctx.request_screenshot(move |image: Arc<egui::ColorImage>| {
                        let bytes = image.pixels().iter().flat_map(|p| p.to_array()).collect();
                        let (w, h) = (image.width() as u32, image.height() as u32);
                        let size = tiny_skia::IntSize::from_wh(w, h).unwrap();
                        let map = tiny_skia::Pixmap::from_vec(bytes, size).unwrap();
                        map.save_png(&file).unwrap();
                    });
                }
                if self.frame > 12 {
                    (self.frame, self.at) = (0, self.at + 1);
                }
                match self.at {
                    at if at < Step::ALL.len() => ctx.request_repaint(),
                    _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                }
            }
        }
        let dir = PathBuf::from(std::env::var("LUNA_OKNO").unwrap());
        let home = folder("obrazky");
        // S `LUNA_JAZYK=en` anglicky, pro README.
        let english = std::env::var("LUNA_JAZYK").is_ok_and(|l| l == "en");
        let language = if english { Lang::En } else { Lang::Cs };
        let said = |czech: &'static str, en| if english { en } else { czech };
        let mut app = wizard_in(language, &home, true);
        app.machine.disks.retain(|d| d.letter != 'C');
        app.speech = Speech::Ready;
        app.speech_at = Some(Instant::now());
        app.claude = Some(Err(said("chybí přihlášení", "sign-in is missing").into()));
        app.heard = Some(Ok(
            said("Luno, kolik je hodin?", "Luna, what time is it?").into()
        ));
        let mut options = options();
        options.viewport = options
            .viewport
            .with_inner_size([960.0, 720.0])
            .with_position([-4000.0, 0.0])
            .with_active(false)
            .with_taskbar(false);
        options.centered = false;
        let shots = Shots {
            app,
            dir,
            at: 0,
            frame: 0,
        };
        eframe::run_native(
            "Luna",
            options,
            Box::new(|cc| {
                dress(&cc.egui_ctx);
                Ok(Box::new(shots))
            }),
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(home);
    }
}
