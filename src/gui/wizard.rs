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
    ACCENT, BACK, BAD, DIM, SIDE, TEXT, WARN, card, dress, options, pick, row, serif_font, styles,
    switch, toggle, voice_name,
};
use crate::{
    autostart,
    hex::Hex,
    icons::{self, Icon},
    settings::{Settings, Store, WINDOWS_VOICE},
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

    fn name(self) -> (&'static str, Icon) {
        match self {
            Self::Welcome => ("Vítejte", icons::BULB),
            Self::Place => ("Umístění", icons::FOLDER),
            Self::Parts => ("Co má umět", icons::CHIP),
            Self::Download => ("Stahování", icons::BACKUP),
            Self::Speech => ("Řeč", icons::MIC),
            Self::Claude => ("Claude", icons::CLAUDE),
            Self::You => ("O vás", icons::PERSON),
            Self::Habits => ("Chování", icons::TUNE),
            Self::Done => ("Hotovo", icons::CHECK),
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
        let ctx = ctx.clone();
        // bez odpovědi: průvodce
        std::thread::spawn(move || {
            let _ = done.send(work());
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
    hex_does: &'static str,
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
    let mut wizard = Wizard::new(start, Machine::look(), true)?;
    let mut options = options();
    options.viewport = options
        .viewport
        .with_title("Luna – průvodce nastavením")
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
    .map_err(|e| anyhow::anyhow!("okno průvodce: {e}"))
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
    text.replace('.', ",")
}

fn minutes(left: Duration) -> String {
    match left.as_secs().div_ceil(60) {
        0 | 1 => "do minuty".into(),
        m if m < 90 => format!("asi {m} min"),
        m => format!("asi {} h", (m as f64 / 60.0).round()),
    }
}

impl Wizard {
    fn new(start: Start, machine: Machine, live: bool) -> Result<Self> {
        let settings = start.data.join("nastaveni.toml");
        // Otevření nastavení soubor založí, proto se ptá předem.
        let is_new = !settings.is_file();
        let store = match !start.installs || !is_new {
            true => Store::open(&settings)?,
            false => Store::in_memory(),
        };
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
            hex_does: "",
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
                self.problem = Some(format!("Nastavení nejde uložit: {e:#}"));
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
            self.problem = Some(format!("Nastavení nejde uložit: {e:#}"));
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
                Ok(None) => Err("Nic jsem neslyšela. Zkontrolujte mikrofon ve Windows.".into()),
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
        let there = self.start.data.join("nastaveni.toml").is_file();
        self.store = Store::open(&self.start.data.join("nastaveni.toml"))?;
        if !there {
            self.store.change(|s| *s = draft)?;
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
                    "Luna ještě běží. Ukončete ji u hodin a zkuste to znovu."
                );
            }
            place::install(&home)
        });
    }

    fn whole(&mut self, ui: &mut Ui) {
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
                    .id_salt(self.step.name().0)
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
                let text = RichText::new(name).color(if passed { DIM } else { ink });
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
                let left = state.left().map(minutes).unwrap_or_default();
                ui.label(
                    RichText::new(format!("Stahuje se dál, {left}"))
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
            if self.step > first && !self.installing.runs() && ui.button("Zpět").clicked() {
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
            ui.label(RichText::new("Instaluji…").color(DIM));
            return;
        }
        match self.step {
            Step::Welcome if self.updates => {
                if primary(ui, "Aktualizovat", true) {
                    self.install(&ctx);
                }
                if ui.button("Projít i nastavení").clicked() {
                    self.updates = false;
                    self.next();
                }
            }
            Step::Place => {
                let why = self.wrong_place();
                let label = if self.installed {
                    "Pokračovat"
                } else {
                    "Nainstalovat"
                };
                if primary(ui, label, why.is_none()) {
                    match self.installed {
                        true => self.next(),
                        false => self.install(&ctx),
                    }
                }
                if let Some(why) = why {
                    ui.label(RichText::new(why).color(WARN));
                }
            }
            Step::Parts => {
                let missing = self.missing_size();
                let label = match missing {
                    0 => "Pokračovat".into(),
                    bytes => format!("Stáhnout {}", size(bytes)),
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
                if primary(ui, "Přeskočit", !self.hex.runs()) {
                    self.next();
                }
            }
            Step::Claude if !matches!(self.claude, Some(Ok(()))) => {
                if primary(ui, "Přeskočit", !self.signing.runs()) {
                    self.next();
                }
            }
            Step::Habits => {
                if primary(ui, "Pokračovat", true) {
                    match self.set_startup() {
                        Ok(()) => self.next(),
                        Err(e) => self.problem = Some(format!("{e:#}")),
                    }
                }
            }
            Step::Done => self.leave(ui),
            _ => {
                if primary(ui, "Pokračovat", true) {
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
        autostart::set(command.as_deref()).context("spouštění po přihlášení nejde nastavit")
    }

    fn leave(&mut self, ui: &mut Ui) {
        let running = self.live && autostart::is_running();
        // Běžící Luna si změny přečte sama, jen nová instalace ji musí vystřídat.
        let switch = self.start.installs && running;
        let label = match (switch, running) {
            (true, _) => "Ukončit běžící a spustit tuhle",
            (_, true) => "Zavřít",
            _ => "Spustit Lunu",
        };
        if primary(ui, label, true) {
            self.store_now();
            let started = match (switch, running) {
                (false, true) => Ok(()),
                (true, _) if !place::quit_running(Duration::from_secs(20)) => Err(anyhow::anyhow!(
                    "Luna ještě běží. Ukončete ji u hodin a zkuste to znovu."
                )),
                _ => place::launch(&self.start.home),
            };
            match started {
                // Dokud se stahuje, okno zůstane, jinak by se stahování přerušilo.
                Ok(()) if self.progress.get().running => {
                    self.note =
                        Some("Luna běží. Okno nechte otevřené, než se dostáhne zbytek.".into());
                }
                Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.problem = Some(format!("{e:#}")),
            }
        }
    }

    fn wrong_place(&self) -> Option<&'static str> {
        if !self.installed
            && let Some(why) = place::refusal(Path::new(self.home.trim()))
        {
            return Some(why);
        }
        let models = self.folder();
        (!models.is_absolute() || models.parent().is_none())
            .then_some("Napište celou cestu ke složce s modely.")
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
                "Nová verze Luny"
            } else {
                "Vítejte u Luny"
            },
            match (self.updates, self.start.installs) {
                (true, _) => {
                    "Luna už na počítači je. Vymění se jen program, vaše data, nastavení a modely zůstanou. Běžící Luna se napřed ukončí."
                }
                (_, true) => {
                    "Hlasová asistentka, která většinu věcí vyřídí přímo na vašem počítači. Průvodce ji nainstaluje, stáhne potřebné modely a nastaví. Všechno jde později změnit."
                }
                _ => {
                    "Projdete znovu celé nastavení. Co už máte, zůstane, jak je, dokud to nezměníte."
                }
            },
        );
        card(ui, icons::SCREEN, "Tento počítač", |ui| {
            let memory = self.machine.card_memory();
            let (card, verdict, good) = match &self.machine.card {
                Some(card) => (
                    format!("{}, {}", card.name, size(card.memory)),
                    match memory {
                        m if m >= Part::Model.needs() => "Zvládne větší místní model i obrázky.",
                        m if m >= Part::Maly.needs() => "Zvládne menší místní model.",
                        _ => "Na místní model nestačí. Volné věty bude vyřizovat Claude.",
                    },
                    memory >= Part::Maly.needs(),
                ),
                None => (
                    "nerozpoznaná".into(),
                    "Bez místního modelu bude volné věty vyřizovat Claude.",
                    false,
                ),
            };
            check(ui, good, "Grafická karta", &card, verdict);
            let ram = self.machine.ram;
            let enough = ram >= 15 * GB;
            check(
                ui,
                enough,
                "Paměť",
                &size(ram),
                if enough {
                    ""
                } else {
                    "S modely bude počítač pomalejší, doporučujeme 16 GB."
                },
            );
            for drive in &self.machine.disks {
                let kind = match drive.fast {
                    Some(true) => "rychlý, hodí se na modely",
                    Some(false) => "pomalý, modely by se načítaly přes minutu",
                    None => "",
                };
                check(
                    ui,
                    drive.fast != Some(false),
                    &format!("Disk {}", drive.letter),
                    &format!("volných {}", size(drive.free)),
                    kind,
                );
            }
        });
        if !self.updates {
            card(ui, icons::SHIELD, "Než začnete", |ui| {
                for text in [
                    "Nic se nestáhne ani nezapne, dokud to nepotvrdíte.",
                    "Zvuk z mikrofonu zpracovává jen tento počítač.",
                    "Průvodce můžete kdykoli zavřít, příště naváže.",
                ] {
                    ui.label(format!("•  {text}"));
                }
            });
        }
    }

    fn place(&mut self, ui: &mut Ui) {
        title(
            ui,
            "Umístění",
            "Program je malý. Modely zaberou i desítky GB a čtou se při každém použití, patří proto na rychlý disk.",
        );
        let ctx = ui.ctx().clone();
        if !self.installed {
            card(ui, icons::FOLDER, "Program a vaše data", |ui| {
                let (button, _) = folder_field(ui, &mut self.home);
                if button && !self.folder.runs() {
                    self.folder_for_models = false;
                    self.folder.start(&ctx, setup::choose_folder);
                }
                hint(
                    ui,
                    "Instaluje se jen pro vás, správce počítače není potřeba.",
                );
            });
        }
        card(ui, icons::CHIP, "Modely", |ui| {
            let (button, _) = folder_field(ui, &mut self.models);
            if button && !self.folder.runs() {
                self.folder_for_models = true;
                self.folder.start(&ctx, setup::choose_folder);
            }
            match self.machine.drive_of(&self.folder()) {
                Some(drive) => {
                    let free =
                        format!("Na disku {} je volných {}.", drive.letter, size(drive.free));
                    match drive.fast {
                        Some(false) => {
                            ui.label(RichText::new(format!("{free} Je ale pomalý.")).color(WARN));
                        }
                        _ => hint(ui, &free),
                    }
                }
                None => hint(ui, "Tenhle disk neznám."),
            }
        });
    }

    fn parts(&mut self, ui: &mut Ui) {
        title(
            ui,
            "Co má umět",
            "Vybrané se stáhne. Cokoli jde přidat později, průvodce najdete v Nastavení.",
        );
        let card_memory = self.machine.card_memory();
        ui.horizontal(|ui| {
            if ui.button("Doporučené").clicked() {
                self.saved.casti = self.machine.recommended();
            }
            if ui.button("Všechno, co počítač zvládne").clicked() {
                self.saved.casti = Part::ALL
                    .into_iter()
                    .filter(|p| p.needs() <= card_memory)
                    .collect();
            }
            if ui.button("Jen hlas").clicked() {
                self.saved.casti = vec![Part::Hlas];
            }
        });
        let folder = self.folder();
        let groups: [(&str, Icon, &[Part]); 3] = [
            (
                "Základ",
                icons::TALK,
                &[Part::Hlas, Part::Model, Part::Maly],
            ),
            (
                "Dokumenty a jazyky",
                icons::MEMORY,
                &[Part::Skeny, Part::Hledani, Part::Preklad],
            ),
            (
                "Navíc",
                icons::BOLT,
                &[Part::Kresleni, Part::Upravy, Part::Klikani, Part::Majitel],
            ),
        ];
        for (name, icon, parts) in groups {
            card(ui, icon, name, |ui| {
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
                RichText::new("Na vybraném disku na to není dost místa. Uberte, nebo zvolte jiný.")
                    .color(WARN),
            );
        }
        hint(ui, "Stažením souhlasíte s licencemi vybraných součástí.");
    }

    fn downloading(&mut self, ui: &mut Ui) {
        let state = self.progress.get();
        let left = self.missing_size();
        let done = left == 0 && !state.running;
        title(
            ui,
            if done { "Staženo" } else { "Stahování" },
            if done {
                "Všechno vybrané je na místě a prošlo kontrolou."
            } else {
                "Můžete pokračovat, stahuje se dál. Co přijde, začne Luna hned používat."
            },
        );
        if !done {
            card(ui, icons::BACKUP, "Průběh", |ui| {
                let part = state.done as f32 / state.total.max(1) as f32;
                ui.add(ProgressBar::new(part).show_percentage().fill(ACCENT));
                if state.running {
                    ui.label(format!("{} {}", state.doing, state.file));
                    let speed = format!("{:.0} MB/s", state.speed / 1e6);
                    let left = state.left().map(minutes).unwrap_or_default();
                    hint(
                        ui,
                        &format!(
                            "{} z {}, {speed}, zbývá {left}",
                            size(state.done),
                            size(state.total)
                        ),
                    );
                    if ui.button("Pozastavit").clicked() {
                        self.progress.stop();
                    }
                } else {
                    ui.label(format!("Zbývá stáhnout {}.", size(left)));
                    if let Some(problem) = &state.problem {
                        ui.label(RichText::new(problem).color(BAD));
                    }
                    if ui.button("Pokračovat ve stahování").clicked() {
                        self.download(&ui.ctx().clone());
                    }
                }
            });
        }
        card(ui, icons::CHIP, "Součásti", |ui| {
            let folder = self.folder();
            for part in &self.saved.casti {
                let there = part.is_there(&folder, &self.draft);
                check(ui, there, part.name(), &size(part.size()), "");
            }
            if self.saved.casti.is_empty() {
                hint(ui, "Nic jste nevybrali, stahovat není co.");
            }
        });
    }

    fn hearing(&mut self, ui: &mut Ui) {
        title(
            ui,
            "Řeč",
            "Co řeknete, přepisuje program Hex. Běží jen na vašem počítači a je zdarma. Bez něj můžete Luně psát.",
        );
        let ctx = ui.ctx().clone();
        let mut job: Option<(&'static str, Work)> = None;
        card(ui, icons::MIC, "Hex", |ui| {
            let looking = self.speech_at.is_none() && self.live;
            if self.hex.runs() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.hex_does);
                });
                let state = self.hex_progress.get();
                if state.running {
                    let part = state.done as f32 / state.total.max(1) as f32;
                    ui.add(ProgressBar::new(part).fill(ACCENT));
                }
                return;
            }
            if looking {
                hint(ui, "Zjišťuji…");
                return;
            }
            match &self.speech {
                Speech::Missing => {
                    ui.label("Hex na počítači není.");
                    hint(
                        ui,
                        &format!(
                            "Stáhne se jeho instalace z GitHubu ({}), ověří se a otevře. Dál vás povede sama.",
                            size(catalog::HEX.size)
                        ),
                    );
                    if ui.button("Stáhnout a nainstalovat Hex").clicked() {
                        let (folder, progress) = (self.folder(), self.hex_progress.clone());
                        job = Some((
                            "Instaluji Hex, dokončete to v jeho okně…",
                            Box::new(move || wait(setup::install_hex(&folder, &progress))),
                        ));
                    }
                }
                Speech::Off => {
                    ui.label("Hex je nainstalovaný, ale neběží.");
                    if ui.button("Spustit Hex").clicked() {
                        job = Some((
                            "Spouštím Hex…",
                            Box::new(|| {
                                Hex::new(None).open()?;
                                std::thread::sleep(Duration::from_secs(3));
                                Ok(())
                            }),
                        ));
                    }
                }
                Speech::NoModel => {
                    ui.label("Hexu chybí model řeči.");
                    hint(
                        ui,
                        "Parakeet v3 umí česky i anglicky. Stáhne se asi 0,7 GB.",
                    );
                    if ui.button("Stáhnout model řeči").clicked() {
                        job = Some((
                            "Stahuji model řeči, trvá to několik minut…",
                            Box::new(|| Hex::new(None).get_model(setup::SPEECH_MODEL)),
                        ));
                    }
                }
                Speech::Ready => {
                    check(ui, true, "Hex je připravený", "", "");
                }
                Speech::Problem(why) => {
                    ui.label(RichText::new(why).color(WARN));
                    hint(ui, "Zkouším to dál sama.");
                }
            }
        });
        if let Some((does, work)) = job {
            self.problem = None;
            self.hex_does = does;
            self.hex.start(&ctx, work);
        }
        if self.speech == Speech::Ready {
            card(ui, icons::SPEAKER, "Zkouška mikrofonu", |ui| {
                if self.trial.runs() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Mluvte, nahrávám čtyři sekundy…");
                    });
                } else if ui.button("Nahrát a přepsat").clicked() {
                    self.heard = None;
                    self.trial.start(&ctx, || {
                        let recording = wake::Recording::start()?;
                        std::thread::sleep(LISTEN);
                        recording.transcribe(&Hex::new(None))
                    });
                }
                match &self.heard {
                    Some(Ok(text)) => {
                        ui.label(format!("Slyšela jsem: „{text}“"));
                    }
                    Some(Err(why)) => {
                        ui.label(RichText::new(why).color(WARN));
                    }
                    None => hint(
                        ui,
                        "Zkuste třeba „Luno, kolik je hodin?“ Nahrávka se neuloží.",
                    ),
                }
            });
            let s = &mut self.draft;
            card(ui, icons::TUNE, "Jak Lunu oslovíte", |ui| {
                toggle(
                    ui,
                    &mut s.poslouchat_osloveni,
                    "Poslouchat na „Luno“",
                    "Jinak se mluví jen s podrženou klávesou, obvykle pravý Ctrl.",
                );
                toggle(
                    ui,
                    &mut s.spoustet_hex,
                    "Spouštět i Hex",
                    "Když po spuštění Luny neběží, otevře ho sama.",
                );
            });
        }
    }

    fn signs_in(&mut self, ui: &mut Ui) {
        title(
            ui,
            "Claude",
            "Vyřídí, na co místní model nestačí: internet, delší texty a složitější úkoly. Bez něj funguje jen to, co zvládne počítač.",
        );
        let ctx = ui.ctx().clone();
        card(ui, icons::CLAUDE, "Připojení", |ui| {
            if self.signing.runs() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Dokončete přihlášení v prohlížeči…");
                });
                return;
            }
            match &self.claude {
                None => hint(ui, "Zjišťuji…"),
                Some(Ok(())) => {
                    check(ui, true, "Claude je připojený", "", "");
                    return;
                }
                Some(Err(why)) => {
                    ui.label("Claude zatím připojený není.");
                    hint(ui, why);
                }
            }
            ui.label(
                "Potřebujete účet v Claude Console. Je jiný než claude.ai a platí se v něm podle spotřeby.",
            );
            ui.horizontal(|ui| {
                if ui.button("Přihlásit se v prohlížeči").clicked() {
                    self.problem = None;
                    let (folder, progress) = (self.folder(), Progress::default());
                    self.signing
                        .start(&ctx, move || wait(setup::sign_in(&folder, &progress)));
                }
                if ui.button("Zkusit znovu").clicked() {
                    self.claude = None;
                }
            });
            hint(
                ui,
                &format!(
                    "Stáhne se přihlašovací program od Anthropicu ({}). Heslo zadáte jen na jejich stránce, Luna ho neuvidí.",
                    size(catalog::ANT.size)
                ),
            );
        });
        let s = &mut self.draft;
        card(ui, icons::BOLT, "Útrata", |ui| {
            row(ui, "Model", "", |ui| {
                super::claude_model(ui, s);
            });
            row(
                ui,
                "Měsíční limit",
                "V dolarech. Po vyčerpání Claude nedostane nic. Nula znamená bez limitu.",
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
        title(ui, "O vás", "Ať Luna ví, s kým mluví a jak má znít.");
        let ctx = ui.ctx().clone();
        let s = &mut self.draft;
        card(ui, icons::PERSON, "Vy", |ui| {
            row(
                ui,
                "Oslovení",
                "Jak vás má oslovovat, prázdné znamená nijak.",
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.osloveni).desired_width(200.0));
                },
            );
            row(ui, "Povaha", "", |ui| styles(ui, s));
            row(
                ui,
                "Město pro počasí",
                "Posílá se službě Open-Meteo, prázdné znamená počasí nehlásit.",
                |ui| {
                    ui.add(TextEdit::singleline(&mut s.mesto).desired_width(200.0));
                },
            );
        });
        let mut say = false;
        card(ui, icons::SPEAKER, "Hlas Luny", |ui| {
            toggle(ui, &mut s.hlas, "Odpovídat nahlas", "");
            let natural = !s.hlas_slozka.is_empty();
            let about = match natural {
                true => "",
                false => "Přirozené hlasy přibudou, až se stáhnou.",
            };
            row(ui, "Hlas", about, |ui| {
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
            row(ui, "Rychlost řeči", "", |ui| {
                ui.add(
                    Slider::new(&mut s.rychlost_reci, 0.5..=2.0)
                        .step_by(0.05)
                        .fixed_decimals(2),
                );
            });
            ui.horizontal(|ui| {
                let button = Button::new("Vyzkoušet hlas");
                say = ui.add_enabled(!self.speaking.runs(), button).clicked();
                if self.speaking.runs() {
                    ui.spinner();
                }
            });
        });
        if say {
            self.store_now();
            let store = self.store.clone();
            self.speaking.start(&ctx, move || {
                let wav = speech::to_wav(&store, "Dobrý den, jsem Luna. Takhle budu znít.")?;
                speech::play(&wav);
                Ok(())
            });
        }
    }

    fn habits(&mut self, ui: &mut Ui) {
        title(ui, "Chování", "Co má Luna dělat sama a co smí.");
        let s = &mut self.draft;
        card(ui, icons::REPEAT, "Sama od sebe", |ui| {
            toggle(
                ui,
                &mut self.startup,
                "Spustit po přihlášení do Windows",
                "Poběží na pozadí, najdete ji u hodin.",
            );
            toggle(
                ui,
                &mut s.ranni_prehled,
                "Ranní přehled",
                "Při prvním ranním rozhovoru řekne počasí, kalendář a úkoly.",
            );
            toggle(
                ui,
                &mut s.upozorneni,
                "Upozornění",
                "Ozve se, když dochází místo na disku nebo baterie.",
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
                &mut s.wikipedie,
                "Hledat na Wikipedii",
                "Pošle jí hledané slovo, nic jiného.",
            );
        });
        card(ui, icons::MEMORY, "Paměť", |ui| {
            toggle(
                ui,
                &mut s.zaznam,
                "Vést záznam rozhovorů",
                "Zašifrovaný a jen na tomto počítači. Díky němu ví, o čem jste mluvili.",
            );
            toggle(
                ui,
                &mut s.uceni,
                "Učit se z rozhovorů",
                "Zapamatuje si, co jste řekli o sobě a jak to máte rádi.",
            );
        });
        card(ui, icons::PHONE, "Telefon", |ui| {
            toggle(
                ui,
                &mut s.telefon,
                "Pustit k Luně aplikaci v telefonu",
                "Na domácí síti. Windows se při prvním spuštění zeptají, jestli ji smí pustit přes bránu firewall.",
            );
        });
    }

    fn done(&mut self, ui: &mut Ui) {
        let (heading, text) = match self.updates {
            true => (
                "Aktualizováno",
                "Luna má novou verzi. Data i nastavení zůstaly.",
            ),
            false => (
                "Hotovo",
                "Všechno jde kdykoli změnit v Nastavení, i tenhle průvodce tam najdete.",
            ),
        };
        title(ui, heading, text);
        if let Some(note) = &self.note {
            ui.label(RichText::new(note).color(ACCENT));
        }
        card(ui, icons::CHECK, "Jak to vypadá", |ui| {
            let s = &self.draft;
            let file = |path: &str| !path.is_empty() && Path::new(path).is_file();
            let natural = s.hlas_jmeno != WINDOWS_VOICE && !s.hlas_slozka.is_empty();
            check(ui, natural, "Hlas", &voice_name(&s.hlas_jmeno), "");
            let model = s.mistni_model && file(&s.mistni_model_soubor);
            check(
                ui,
                model,
                "Místní model",
                if model { "připravený" } else { "není" },
                if model {
                    ""
                } else {
                    "Volné věty bude vyřizovat Claude."
                },
            );
            let ready = self.speech == Speech::Ready;
            check(
                ui,
                ready,
                "Přepis řeči",
                if ready {
                    "Hex je připravený"
                } else {
                    "zatím ne"
                },
                if ready {
                    ""
                } else {
                    "Zatím můžete psát, hlas se připojí, až Hex poběží."
                },
            );
            let claude = matches!(self.claude, Some(Ok(())));
            check(
                ui,
                claude,
                "Claude",
                if claude { "připojený" } else { "zatím ne" },
                if claude && self.signed {
                    "Už běžící Luna se k němu připojí po novém spuštění."
                } else {
                    ""
                },
            );
            let left = self.missing_size();
            if left > 0 {
                check(ui, false, "Stahování", &format!("zbývá {}", size(left)), "");
            }
        });
        card(ui, icons::BULB, "Co dál", |ui| {
            for text in [
                "Řekněte „Luno, co všechno umíš?“ nebo „Luno, začni zkoušku“, ta s vámi projde hlavní povely.",
                "Telefon a kalendář Proton připojíte v okně Luny na záložce Přehled.",
                "Aby Luna poznala jen váš hlas, ukažte jí ho v Nastavení.",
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
        (ui.button("Vybrat…").clicked(), field.changed())
    })
    .inner
}

/// Řádek se stavem: v pořádku, nebo na co si dát pozor.
fn check(ui: &mut Ui, good: bool, name: &str, value: &str, hint: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        if good {
            ui.add(icons::show(ui, icons::CHECK, 17.0, ACCENT));
        } else {
            let (area, _) = ui.allocate_exact_size(vec2(17.0, 17.0), egui::Sense::hover());
            ui.painter().circle_filled(area.center(), 4.0, WARN);
        }
        ui.label(name);
        ui.label(RichText::new(value).color(DIM));
        if !hint.is_empty() {
            ui.label(RichText::new(hint).small().color(DIM));
        }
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
            ui.label(part.name());
            ui.label(RichText::new(part.about()).small().color(DIM));
            if part.needs() > card && !there {
                let text = format!(
                    "Chce kartu aspoň s {} paměti, jinak bude pomalá.",
                    size(part.needs())
                );
                ui.label(RichText::new(text).small().color(WARN));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = switch(ui, on, part.name()).changed();
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let state = if there {
                    "staženo".into()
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
    home: PathBuf,
    models: Option<PathBuf>,
    models_size: u64,
    what: Remove,
    work: Job<Result<()>>,
    done: Option<Result<(), String>>,
}

pub fn open_uninstaller(home: PathBuf) -> Result<()> {
    let window = Uninstaller::new(home);
    let mut options = options();
    options.viewport = options
        .viewport
        .with_title("Odinstalace Luny")
        .with_inner_size([620.0, 440.0])
        .with_min_inner_size([520.0, 380.0]);
    eframe::run_native(
        "Odinstalace Luny",
        options,
        Box::new(|cc| {
            dress(&cc.egui_ctx);
            Ok(Box::new(window))
        }),
    )
    .map_err(|e| anyhow::anyhow!("okno odinstalace: {e}"))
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
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if gone {
                        if primary(ui, "Zavřít", true) {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        return;
                    }
                    if self.work.runs() {
                        ui.spinner();
                        return;
                    }
                    if primary(ui, "Odinstalovat", true) {
                        let (home, models, what) =
                            (self.home.clone(), self.models.clone(), self.what);
                        self.work.start(&ui.ctx().clone(), move || {
                            if place::is_in_use(&home) {
                                anyhow::ensure!(
                                    place::quit_running(Duration::from_secs(20)),
                                    "Luna ještě běží. Ukončete ji u hodin a zkuste to znovu."
                                );
                            }
                            place::uninstall(&home, models.as_deref(), what)
                        });
                    }
                    if ui.button("Nechat Lunu").clicked() {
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
                        true => "Nezůstalo po ní nic.",
                        false => "Vaše data zůstala ve složce, nová instalace je zase najde.",
                    };
                    return title(ui, "Luna je pryč", kept);
                }
                title(ui, "Odinstalovat Lunu", &shown(&self.home));
                card(ui, icons::TRASH, "Smazat i", |ui| {
                    toggle(
                        ui,
                        &mut self.what.data,
                        "Moje data",
                        "Rozhovory, paměť, úkoly a nastavení. Vrátit to nejde.",
                    );
                    if self.models_size > 0 {
                        let hint = format!(
                            "{}. Jen to, co stáhla Luna, vaše soubory zůstanou.",
                            size(self.models_size)
                        );
                        toggle(ui, &mut self.what.models, "Stažené modely", &hint);
                    }
                });
                hint(
                    ui,
                    "Hex zůstane, odinstaluje se zvlášť v Nastavení Windows.",
                );
                if let Some(Err(why)) = &self.done {
                    ui.label(RichText::new(why).color(BAD));
                }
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
    use crate::{pc, setup::Drive};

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
        let start = Start {
            home: home.into(),
            data: home.join("data"),
            installs,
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
        let mut app = wizard(&home, true);
        app.machine.disks.retain(|d| d.letter != 'C');
        app.speech = Speech::Ready;
        app.speech_at = Some(Instant::now());
        app.claude = Some(Err("chybí přihlášení".into()));
        app.heard = Some(Ok("Luno, kolik je hodin?".into()));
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
