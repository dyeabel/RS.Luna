//! Spojuje vstup, místní povely, Claude, hlas a HUD.

mod aside;
mod attached;
mod choice;
#[cfg(test)]
pub(crate) use choice::is_reply;
#[cfg(test)]
mod clipboard_tests;
mod decide;
mod dictation;
mod entry;
mod errand;
pub(crate) mod figures;
mod filling;
mod handover;
mod hear;
mod idle;
mod recap;
mod screens;
#[cfg(test)]
mod tests;
mod trial;
#[cfg(test)]
mod understanding;

use std::{
    io::BufRead,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use tokio::{
    sync::{Mutex, OwnedMutexGuard, mpsc, oneshot},
    task::JoinHandle,
};

use crate::{
    alerts::About,
    alerts::{self, Alerts},
    attached::Attached,
    brain::{self, Brain, CONFIRM_TIMEOUT, Event},
    checkup,
    clipboard::{self, Job, Outcome, Selected, Source},
    clock::Now,
    consent::{Scope, is_afterthought, is_consent, is_firm_consent, is_lasting},
    db,
    duck::{self, Hush},
    feed::{Feed, Kind},
    games::{Games, Reply},
    guard,
    hex::{Hex, Voice, listen},
    history,
    hud::{Hud, State},
    input::PushToTalk,
    keys::parse_key,
    learned::{self, Known},
    local::{self, Local},
    markdown,
    matcher::{is_negated, normalize},
    pace::{Running, Spoken, Who},
    phone::{Line, Order, Phones},
    policy::Rule,
    recollect,
    reflection::{self, Report},
    reply::{self, Lang, Later},
    router::{Need, Router, Talk, Verdict},
    routines, say, scan,
    settings::Store,
    sight,
    speech::{Pulse, Speaker},
    spending::Spending,
    steps,
    terminal::{self, Said},
    tools::{Action, Choice, NOT_SAVED, Offer, Resolved, Target, Tools},
    undo::{Change, Step},
    voiceprint::Whose,
    wake::{self, Ear, Situation},
    watch::Object,
    week, when,
};

pub use aside::Chore;
use aside::Work;
use decide::*;
pub use entry::{read_lines, read_voice};
pub use filling::FormInput;

pub enum Input {
    Voice(Voice),
    Line(String),
    /// Povel, odpověď nebo „ticho“ z telefonu.
    Phone(Line, Order),
    NewConversation,
    /// Pokračovat v telefonu, tlačítko v okně.
    ToPhone,
    /// Navázat na rozhovor z historie.
    Resume(history::Talk),
    /// Souhlas s akcí, o kterou žádá Claude Desktop.
    Desktop(crate::desktop::Asking),
    Anonymous(bool),
    /// Tlačítko v okně pod otázkou s tímto číslem.
    Answer {
        question: u64,
        yes: bool,
        /// A příště se už neptat.
        lasting: bool,
    },
    /// Přestat mluvit i pracovat.
    Stop,
    /// Zastavit jednu dlouhou práci, viz [`crate::feed::Work`].
    StopWork(u64),
    /// Tlačítko v okně u úkolu na víc kroků.
    Plan(PlanOrder),
    /// Co uživatel udělal s formulářem v okně.
    Form(FormInput),
    /// Po startu: ohlásit úkol, který se minule nedokončil.
    Unfinished,
    /// Uživatel změnil hlas a chce ho slyšet.
    TryVoice,
    /// Hlídač Luny po pádu znovu spustil. Nese důvod.
    Restarted(String),
    /// Konec vstupu: nejdřív se dokončí rozdělaná odpověď.
    End,
    /// Skončit hned.
    Quit,
}

/// Číslo je [`crate::feed::Plan::id`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlanOrder {
    Start(u64),
    Go(u64),
    End(u64),
}

/// Jedna otázka s odpovědí, kterou zná rozhovor.
struct Exchange {
    question: String,
    answer: String,
    /// Ví o ní i Claude?
    told_claude: bool,
    /// Vychází z kódu uživatele. Smí ji vidět jen model na vývoj.
    private: bool,
    /// Odpověď ohlásila kreslený obrázek.
    pictured: bool,
}

/// Odkud odpověď je, v ukazateli.
/// Po „začni znovu“. Okno podle ní pozná prázdný rozhovor.
pub const ANEW: reply::Text = reply::Text("Začínáme znovu.", "Starting over.");
const LOCALLY: reply::Text = reply::Text("místně", "locally");
const CLAUDE_CODE: reply::Text = reply::Text("Claude Code", "Claude Code");

const INTERNAL: reply::Text = reply::Text("vnitřní chyba", "internal error");

/// Věty a jejich řeč, `None` u věty modelu.
#[cfg(test)]
type Voiced = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<Lang>)>>>;

pub struct Assistant {
    pub tools: Arc<Tools>,
    /// Bez přístupu ke Claude fungují jen místní povely.
    pub brain: Option<Arc<Mutex<Brain>>>,
    /// Věty, které na Claude čekají.
    queue: brain::Queue,
    pub speaker: Option<Speaker>,
    pub hud: Hud,
    pub store: Store,
    pub spending: Spending,
    pub router: Router,
    pub games: Games,
    turn: Option<JoinHandle<Result<()>>>,
    waiting: Option<oneshot::Sender<bool>>,
    /// Otevřený formulář, viz [`filling`].
    form: Option<filling::Open>,
    /// Úkol na víc kroků, nabídnutý nebo běžící.
    errand: Option<errand::Errand>,
    /// Na čekající otázku nestačí „ano“.
    firm: bool,
    /// Znění otázky, která čeká na souhlas.
    pending: String,
    /// Na co se Luna ptá, pro záznam souhlasu.
    question: String,
    /// Co může souhlas s čekající otázkou povolit napříště.
    about: Vec<Scope>,
    /// Poslední souhlas. Dodatek „a už se neptej“ ho ještě rozšíří.
    agreed: Option<(Vec<Scope>, Instant)>,
    /// Připomínka, u které chyběl čas, a kdy se na něj Luna zeptala.
    unfinished: Option<(String, Instant)>,
    /// Kanál právě běžící odpovědi. Zrušená odpověď ho ztratí i s větami ve frontě.
    answers: mpsc::UnboundedReceiver<Event>,
    /// Co zatím zaznělo v této odpovědi, pro HUD při vypnutém hlasu.
    said: String,
    /// Na co se uživatel ptal v této odpovědi a jestli ji dává Claude.
    asked: String,
    by_claude: bool,
    /// Odkdy se čeká na Clauda.
    claude_since: Option<Instant>,
    by_claude_code: bool,
    /// Co ukazuje okno Luny.
    pub feed: Feed,
    /// Udělal už Claude v této odpovědi něco?
    acted: bool,
    cut_short: Option<CutShort>,
    /// Umlčela právě začatá věta Luny?
    silenced: bool,
    history: Vec<Exchange>,
    earlier: recap::Earlier,
    /// Práce ve volné chvíli a kdy naposledy nebylo co pojmenovat, viz [`recap`].
    tidying: Option<JoinHandle<recap::Done>>,
    named_at: Option<Instant>,
    /// Věta, kterou uživatel právě opravuje. Naučí se k ní akce z opravy.
    correcting: Option<String>,
    /// Běžící ohlédnutí za rozhovorem, viz [`reflection`], a kdy smí začít další.
    looking_back: Option<JoinHandle<Result<Option<Report>>>>,
    papers: crate::library::Upkeep,
    /// Dlouhá práce, kterou právě vyřizuje `turn`, a jak ji ukázat.
    chore: Option<Work>,
    /// Od poslední zapsané výměny přibyl kreslený obrázek.
    pictured: bool,
    /// Dlouhé práce, které uživatel přerušil jinou větou. Běží dál.
    asides: Vec<aside::Aside>,
    /// Telefony, které vidí nějakou práci. Až skončí, musí se to dozvědět.
    busy_phones: Vec<Line>,
    trial: Option<trial::Trial>,
    look_back_at: Option<Instant>,
    /// Dokdy se ohlédne, i když rozhovor pořád běží.
    look_back_by: Option<Instant>,
    /// Řekl si o ohlédnutí uživatel? Pak čeká na výsledek v řeči toho povelu.
    look_back_asked: Option<Lang>,
    /// Další věta řeč rozhovoru nemění: rutina ji má ze záznamu a tlačítko je jen odpověď.
    keeps_language: bool,
    /// Jak je na tom počítač; zkouška si ho vymýšlí.
    computer: fn() -> alerts::Status,
    /// Co Luna řekla u počítače a jakou řečí, ať to zkouška vidí bez hlasu.
    #[cfg(test)]
    voiced: Voiced,
    last_exchange: Instant,
    /// Kdy se Claude naposledy na něco zeptal. Odpověď patří jemu, ne místnímu modelu.
    claude_asked: Option<Instant>,
    last_upkeep: Instant,
    alerts: Alerts,
    last_alert: Instant,
    /// Každá další věta se píše do okna.
    dictation: Option<dictation::Dictation>,
    /// Právě se dívá, jestli hlídané věci doběhly.
    watching: Option<JoinHandle<()>>,
    /// Poslech na oslovení, který potřebuje vědět, kdy se Luna ptá a mluví.
    pub ear: Ear,
    /// Poslouchala Luna bez oslovení už minule a kdy naposledy cinkla?
    was_open: bool,
    chimed_at: Option<Instant>,
    pulse: Pulse,
    hush: Hush,
    /// Do kdy se po otázce čeká odpověď i bez oslovení.
    expects_until: Option<Instant>,
    /// Kolik sekund ticha vydrží rozhovor bez oslovení.
    patience: u16,
    /// Kolik navíc počkat, jestli uživatel větu nedokončí.
    wait: Duration,
    /// Herní povel, který čeká na „ano“, a do kdy.
    game_question: Option<(String, Instant)>,
    /// Povel, u kterého uživatel vybírá jméno, a do kdy.
    choice: Option<(Box<Choice>, Instant, String)>,
    /// Spárované telefony, dostávají i připomínky.
    pub phones: Phones,
    /// Kterým Hexem se přepisuje řeč. Jen pro kontrolu, jestli běží.
    pub hex: Option<Hex>,
    /// Spuštěná s `--potichu`.
    pub quiet: bool,
    /// Ukáže na obrazovce QR kód pro spárování.
    pub show_code: Option<Box<dyn Fn() -> Result<()> + Send>>,
    /// Otevře okno s rozhovorem.
    pub show_window: Option<Box<dyn Fn() + Send>>,
    /// Poslední fotky z telefonu, aby se na ně šlo ptát dál.
    seen: Option<(Attached, Instant)>,
    /// Naposledy vyžádané snímky obrazovek, pro „pošli to podrobněji“.
    shared_screens: Option<screens::Shared>,
    /// Telefon, ze kterého přišel poslední povel. Odpověď a otázky patří jen jemu.
    phone: Option<Line>,
    /// Kdy uživatel pustil klávesu a kdy domluvil větu, která se teď předává.
    released: Option<Instant>,
    spoken: Option<Spoken>,
    /// Věta, u které se měří, jak dlouho trvá odpověď.
    running: Option<Running>,
}

/// Odpověď, kterou uživatel přerušil, protože ještě mluvil.
struct CutShort {
    question: String,
    /// Už něco zaznělo?
    answered: bool,
    /// Něco se už stalo, takže se otázka nesmí poslat celá znovu.
    acted: bool,
    at: Instant,
}

/// Jak dlouho se dá na přerušenou otázku navázat.
const CONTINUE_WINDOW: Duration = Duration::from_secs(20);
/// Jak dlouho se další věta bere jako odpověď na otázku od Clauda.
const REPLY_WINDOW: Duration = Duration::from_secs(45);
/// Jak dlouho po své otázce Luna poslouchá i bez oslovení.
const ANSWER_WINDOW: Duration = Duration::from_secs(10);
/// Jak dlouho po rozhovoru se Luna ohlédne, co se o uživateli dozvěděla, a kdy to zkusí
/// znovu, když je grafická karta zabraná.
const QUIET: Duration = Duration::from_secs(2 * 60);
const RETRY: Duration = Duration::from_secs(20 * 60);
/// Dlouhý rozhovor klid mít nemusí, nejpozději za hodinu se projde i tak.
const REGULARLY: Duration = Duration::from_secs(60 * 60);
/// Kolik předchozích otázek zná místní model a za jak dlouho je zapomene.
const HISTORY: usize = 5;
const FORGET_HISTORY: Duration = Duration::from_secs(10 * 60);

impl Assistant {
    #[allow(clippy::too_many_arguments)] // jedno místo volání, každá část má vlastní typ
    pub fn new(
        tools: Arc<Tools>,
        brain: Option<Brain>,
        speaker: Option<Speaker>,
        hud: Hud,
        store: Store,
        spending: Spending,
        router: Router,
        games: Games,
    ) -> Self {
        let queue = brain.as_ref().map(|b| b.queue.clone()).unwrap_or_default();
        let brain = brain.map(|b| Arc::new(Mutex::new(b)));
        let _ = tools.meaning.set(router.clone());
        let _ = tools.spending.set(spending.clone());
        Self {
            tools,
            brain,
            queue,
            speaker,
            hud,
            store,
            spending,
            router,
            games,
            turn: None,
            waiting: None,
            form: None,
            errand: None,
            firm: false,
            question: String::new(),
            about: Vec::new(),
            agreed: None,
            pending: String::new(),
            unfinished: None,
            answers: nothing(),
            said: String::new(),
            asked: String::new(),
            by_claude: false,
            claude_since: None,
            by_claude_code: false,
            feed: Feed::default(),
            acted: false,
            cut_short: None,
            silenced: false,
            history: Vec::new(),
            earlier: Default::default(),
            tidying: None,
            named_at: None,
            correcting: None,
            looking_back: None,
            papers: Default::default(),
            chore: None,
            pictured: false,
            asides: Vec::new(),
            busy_phones: Vec::new(),
            trial: None,
            look_back_at: Some(Instant::now() + QUIET),
            look_back_by: None,
            look_back_asked: None,
            keeps_language: false,
            computer: alerts::status,
            #[cfg(test)]
            voiced: Default::default(),
            last_exchange: Instant::now(),
            claude_asked: None,
            last_upkeep: Instant::now(),
            alerts: Alerts::default(),
            last_alert: Instant::now(),
            dictation: None,
            watching: None,
            ear: Ear::default(),
            was_open: false,
            chimed_at: None,
            pulse: Pulse::default(),
            hush: Hush::default(),
            expects_until: None,
            patience: 0,
            wait: Duration::ZERO,
            game_question: None,
            choice: None,
            phones: Phones::default(),
            hex: None,
            quiet: false,
            show_code: None,
            show_window: None,
            seen: None,
            shared_screens: None,
            phone: None,
            released: None,
            spoken: None,
            running: None,
        }
    }

    /// Smyčka drží řeč rozhovoru, začíná česky.
    pub async fn run(self, inputs: mpsc::UnboundedReceiver<Input>) -> Result<()> {
        reply::scope(Lang::Cs, self.serve(inputs)).await
    }

    async fn serve(mut self, mut inputs: mpsc::UnboundedReceiver<Input>) -> Result<()> {
        let mut tick = tokio::time::interval(Duration::from_millis(60));
        let mut ending = false;
        loop {
            tokio::select! {
                // Vstup uživatele má přednost před tím, co právě říká Luna.
                biased;
                input = inputs.recv(), if !ending => match input {
                    Some(Input::Phone(line, order)) => self.on_phone(line, order).await,
                    Some(Input::Voice(Voice::KeyDown)) => {
                        self.switch_to(None).await;
                        self.interrupt().await;
                    }
                    Some(Input::Voice(Voice::Called)) => {
                        self.switch_to(None).await;
                        self.interrupt().await;
                        self.chime(true);
                    }
                    Some(Input::Voice(Voice::Transcribing)) => {
                        self.released = Some(Instant::now());
                        self.hud.set(State::Working, "");
                    }
                    Some(Input::Voice(voice @ (Voice::Text(_) | Voice::More(_)))) => {
                        let (text, follows) = match voice {
                            Voice::More(text) => (text, true),
                            Voice::Text(text) => (text, false),
                            _ => unreachable!(),
                        };
                        let by_ear = self.ear.take_spoken();
                        let by_key = self.released.take().map(|ended| Spoken {
                            ended,
                            written: ended.elapsed(),
                            whose: None,
                        });
                        self.spoken = by_key.or(by_ear);
                        // „Luno, …“ zůstává povelem, odpověď na otázku odpovědí.
                        let asked = self.waiting.is_some()
                            || self.game_question.is_some()
                            || self.is_choosing();
                        // S drženou klávesou se diktuje taky, jen bez „Luno“ na začátku.
                        let follows = follows
                            || by_key.is_some() && wake::addressed(&text).is_none();
                        // Dokud jsou čísla vidět, „sedm“ vybírá, i když se diktuje.
                        let picks = self.number_said(&text).is_some();
                        if follows && self.is_dictating() && !asked && !picks {
                            self.tools.hide_numbers();
                            self.dictate(&text).await;
                            continue;
                        }
                        // Okno příkazové řádky si může uživatel ukládat.
                        if !self.store.is_anonymous() && !self.is_form_secret(&text) {
                            println!("Vy: {text}");
                        }
                        self.feed.push(Kind::User, &text);
                        self.switch_to(None).await;
                        if self.is_doubtful(&text) {
                            continue;
                        }
                        if self.trial_hears(&text).await || self.moves_talk(&text).await {
                            continue;
                        }
                        if let Some(text) = self.continued(text, follows) {
                            self.hear(&text).await;
                        }
                    }
                    Some(Input::Voice(Voice::Likely(text))) => self.think_ahead(&text),
                    Some(Input::Voice(Voice::Silence)) => self.settle(),
                    Some(Input::Voice(Voice::Failed(e))) => self.fail(&e),
                    Some(Input::Line(text)) => {
                        self.ear.vouch();
                        self.feed.push(Kind::User, &text);
                        self.switch_to(None).await;
                        if self.trial_hears(&text).await || self.moves_talk(&text).await {
                            continue;
                        }
                        self.hear(&text).await;
                    }
                    Some(Input::NewConversation) => {
                        self.switch_to(None).await;
                        self.new_conversation().await;
                    }
                    Some(Input::ToPhone) => {
                        if self.phone.is_none() {
                            let lang = reply::current();
                            self.said_to_move(handover::Place::Phone, lang).await;
                        }
                    }
                    Some(Input::Resume(talk)) => {
                        self.switch_to(None).await;
                        self.reopen(&talk).await;
                    }
                    Some(Input::Desktop(asking)) => self.ask_for_desktop(asking).await,
                    Some(Input::Anonymous(on)) => {
                        self.switch_to(None).await;
                        self.anonymous(on).await;
                    }
                    Some(Input::Answer { question, yes, lasting }) => {
                        self.on_answer(question, yes, lasting).await;
                    }
                    Some(Input::Stop) => {
                        self.switch_to(None).await;
                        self.stop().await;
                    }
                    Some(Input::StopWork(id)) => self.stop_work(id).await,
                    // Rozdělanou odpověď ukázka nepřeruší.
                    Some(Input::TryVoice) => reply::within(self.store.get().jazyk, || {
                        self.speak_here(&say!(
                            "Dobrý den. Takhle teď budu znít.",
                            "Hello. This is how I will sound now."
                        ))
                    }),
                    Some(Input::Restarted(why)) => {
                        crate::problem!(
                            "Luna spadla a znovu se spustila: {why}";
                            "Luna crashed and started again: {why}"
                        );
                        self.tools.db.record("chyba", &format!("pád: {why}")); // jen česky: záznam
                        const NOTICE: reply::Text = reply::Text(
                            "Omlouvám se, spadla jsem a znovu se spustila. \
                             Rozdělaný povel prosím zopakujte.",
                            "Sorry, I crashed and started again. \
                             Please repeat the command you were in the middle of.",
                        );
                        reply::within(self.store.get().jazyk, || self.speak_here(NOTICE.now()));
                        #[cfg(all(windows, not(test)))]
                        crate::tray::notify(reply::within(self.store.get().jazyk, || NOTICE.now()));
                    }
                    Some(Input::Plan(order)) => self.on_plan_order(order).await,
                    Some(Input::Form(input)) => self.on_form(input).await,
                    Some(Input::Unfinished) => {
                        reply::within(self.store.get().jazyk, || self.tell_unfinished())
                    }
                    Some(Input::Quit) => return Ok(()),
                    Some(Input::End) | None => ending = true,
                },
                // Dokud uživatel mluví, nic se neřekne ani neudělá. Třeba větu ještě dokončí.
                Some(event) = self.answers.recv(), if !self.ear.is_user_talking() => match event {
                    Event::Sentence(text) => self.piece(&text, false),
                    Event::Program(text) => self.piece(&text, true),
                    Event::Told { shown, said } => {
                        println!("Luna: {shown}");
                        self.feed.answer(&shown, false, false);
                        self.speak(&said);
                    }
                    Event::Understood(full) => {
                        self.hud.set(State::Working, &format!("„{full}“"));
                        // Zřetelněji řečené přání na obrázek nahrazuje to předchozí.
                        let picture = crate::drawing::wanted(&full).is_some();
                        if picture && !crate::context::adds(&self.asked) {
                            self.drop_last_drawing();
                        }
                        self.asked = full;
                    }
                    Event::AskingClaude(why) => {
                        self.drop_offer();
                        // Odložený Claude čeká na formulář a drží zámek.
                        if self.drop_form_aside() {
                            self.close_form();
                            self.tell_form_closed();
                        }
                        self.chore = None;
                        self.feed.drop_draft();
                        if let Some(running) = &mut self.running {
                            running.why = why;
                        }
                        self.by_claude = true;
                        self.claude_since = Some(Instant::now());
                        self.router.count(true);
                        self.hud.source(reply::Text("Claude", "Claude"));
                    }
                    Event::AnsweringLocally => {
                        self.router.count(false);
                        self.hud.source(LOCALLY);
                    }
                    Event::FromWikipedia(_) => {
                        self.router.count(false);
                        self.hud
                            .source(reply::Text("z Wikipedie", "from Wikipedia"));
                    }
                    Event::AskingClaudeCode => {
                        self.by_claude_code = true;
                        self.chore = Some(Work::new(Chore::Code, &say!("Ptám se Claude Code", "Asking Claude Code")));
                        self.hud.source(CLAUDE_CODE);
                        self.hud
                            .set(
                                State::Working,
                                &say!(
                                    "Ptám se Claude Code, chvíli to potrvá",
                                    "Asking Claude Code, this will take a while"
                                ),
                            );
                    }
                    Event::Thinking => {
                        // Claude Code mohl selhat uprostřed věty.
                        self.feed.drop_draft();
                        self.by_claude_code = false;
                        self.chore = Some(Work::new(Chore::Code, &say!("Promýšlím to", "Thinking it over")));
                        self.hud.source(LOCALLY);
                        self.hud
                            .set(
                                State::Working,
                                &say!(
                                    "Promýšlím to, chvíli to potrvá",
                                    "Thinking it over, this will take a while"
                                ),
                            );
                    }
                    Event::Written(piece) => self.feed.draft(&piece),
                    Event::Developed { by_claude_code, text, said, from } => {
                        self.feed.drop_draft();
                        self.by_claude_code = by_claude_code;
                        self.router.count(by_claude_code);
                        self.hud.source(if by_claude_code {
                            CLAUDE_CODE
                        } else {
                            LOCALLY
                        });
                        self.turn = None;
                        self.chore = None;
                        self.developed(&text, &said, from);
                    }
                    Event::Local(local) => {
                        self.router.count(false);
                        // Úloha tím končí, výsledek ukáže provedení akce.
                        self.turn = None;
                        self.chore = None;
                        self.perform(local).await;
                    }
                    Event::Long(chore, label) => {
                        self.acted = true;
                        // Ukazatel jmenuje práci jazykem aplikace, práce se jmenuje řečí odpovědi.
                        let shown = reply::within(self.store.get().jazyk, || label.now());
                        self.hud.set(State::Working, shown);
                        self.chore = Some(Work::new(chore, label.now()));
                    }
                    Event::Drawing(label, progress) => {
                        self.acted = true;
                        self.hud.set(State::Working, &label);
                        let since = self.chore.as_ref().map_or_else(Instant::now, |w| w.since);
                        self.chore = Some(Work {
                            progress,
                            since,
                            ..Work::new(Chore::Drawing, &label)
                        });
                    }
                    Event::Picture { what, png, path, about } => {
                        // Grafy a diagramy jdou stejnou cestou, kreslený obrázek pozná práce.
                        self.pictured = self.chore.as_ref().is_some_and(Work::is_drawing);
                        let at = Now::local().stamp();
                        self.tools
                            .db
                            .record_shown(at, history::PICTURE, &what, path.as_deref());
                        self.feed.picture(&what, &png, path, about);
                        if let Some(phone) = &self.phone {
                            phone.picture(&what, &png);
                        }
                    }
                    Event::Screens { line, pictures, missing } => {
                        self.turn = None;
                        self.chore = None;
                        self.deliver_screens(&line, pictures, missing);
                    }
                    Event::Which(choice) => {
                        self.turn = None;
                        self.chore = None;
                        self.ask_which(choice);
                    }
                    Event::Finished(outcome) => {
                        self.turn = None;
                        self.chore = None;
                        self.report(outcome);
                    }
                    Event::Refused { shown, spoken } => {
                        self.feed.drop_draft();
                        self.turn = None;
                        self.chore = None;
                        self.fail(shown);
                        self.speak(spoken);
                    }
                    Event::Working(what) => {
                        self.acted = true;
                        self.hud.set(State::Working, what);
                    }
                    Event::Planned(plan) => self.offer_plan(plan),
                    // Mozek na formulář nepočkal, za ním už čekala další věta.
                    Event::Form { answer, .. } if answer.is_closed() => {}
                    Event::Form { form, answer } => {
                        if self.claude_form(form, answer, false) {
                            let label = say!("Čekám na vyplnění formuláře", "Waiting for the form");
                            self.chore = Some(Work::new(Chore::Form, &label));
                            self.say(&say!(
                                "Vyplňte mi to v okně, nebo mi to řekněte.",
                                "Fill it in for me in the window, or tell me."
                            ));
                            self.hud.set(State::Working, &label);
                        }
                    }
                    // Tyhle posílá jen běžící úkol svým kanálem. Zahozená otázka je ticho.
                    Event::Step { .. } | Event::Paused(_) | Event::Ask { .. } => {}
                    // Na otázku, která propadla, dokud práce běžela stranou, už nemá kdo čekat.
                    Event::Confirm { answer, .. } if answer.is_closed() => {}
                    Event::Confirm { .. } => self.confirm(event),
                },
                // Události úkolu počkají, až nic jiného neodpovídá a neptá se.
                event = errand::next_event(&mut self.errand), if self.turn.is_none()
                    && self.waiting.is_none()
                    && self.game_question.is_none()
                    && !self.is_choosing()
                    && !self.ear.is_user_talking() => self.on_errand_event(event).await,
                _ = tick.tick() => {
                    self.tick().await;
                    self.tell_phone();
                    self.expire_offer();
                    self.expire_form();
                    self.show_works();
                    self.resume().await;
                    self.watch_trial().await;
                    let busy = self.turn.is_some()
                        || !self.asides.is_empty()
                        || self.errand.as_ref().is_some_and(errand::Errand::is_running)
                        || self.speaker.as_ref().is_some_and(Speaker::is_busy);
                    if ending && !busy && self.answers.is_empty() {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// Zeptá se na svolení a počká na odpověď.
    fn confirm(&mut self, event: Event) {
        let Event::Confirm {
            shown,
            note,
            question,
            detail,
            firm,
            about,
            answer,
        } = event
        else {
            return;
        };
        self.tools.hide_numbers();
        self.waiting = Some(answer);
        self.firm = firm;
        let can_last = about.iter().any(Scope::can_last);
        self.ask(&question, detail.as_deref(), can_last, firm);
        self.about = about;
        self.pending = question;
        self.hud.set(State::Confirm, &shown);
        self.question = note;
    }

    /// Povel přišel odjinud než minule. Otázka platí jen tam, kde zazněla, jinak by „ano“
    /// z telefonu mohlo potvrdit, na co se Luna ptala u počítače.
    async fn switch_to(&mut self, phone: Option<Line>) {
        if self.phone == phone {
            return;
        }
        self.tools.hide_numbers();
        self.dictation = None;
        if self.waiting.is_some() {
            let missed = format!("bez odpovědi: {}", self.question); // jen česky: záznam
            self.tools.db.record("souhlas", &missed);
        }
        self.make_way().await;
        self.game_question = None;
        self.choice = None;
        self.games.forget_question();
        self.tools.forget_dialog();
        self.tools.forget_mentioned();
        self.tools.forget_listed();
        self.unfinished = None;
        self.expects_until = None;
        self.claude_asked = None;
        self.place(phone);
    }

    /// Kam patří odpovědi.
    fn place(&mut self, phone: Option<Line>) {
        if self.errand.as_ref().is_some_and(|e| e.phone != phone) {
            self.pause_errand();
        }
        self.shared_screens = None;
        self.leave_form();
        if let Some(left) = std::mem::replace(&mut self.phone, phone) {
            left.settled();
            left.state(State::Idle, "", "");
            left.set_here(false);
        }
        if let Some(phone) = &self.phone {
            phone.set_here(true);
        }
    }

    /// Zeptá se místo Claude Desktop. Rozdělanou práci kvůli tomu nepřeruší, raději odmítne.
    async fn ask_for_desktop(&mut self, asking: crate::desktop::Asking) {
        let busy = self.turn.is_some()
            || self.waiting.is_some()
            || self.game_question.is_some()
            || self.is_choosing()
            || self.is_dictating()
            || self.ear.is_user_talking();
        if busy {
            return;
        }
        self.switch_to(None).await;
        reply::set(self.store.get().jazyk);
        // Minulou odpověď by konec otázky zapsal znovu, i tu z anonymního režimu.
        self.said.clear();
        self.asked.clear();
        self.by_claude = false;
        self.by_claude_code = false;
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.turn = Some(crate::reply::spawn(async move {
            let (answer, reply) = oneshot::channel();
            let _ = events.send(Event::Confirm {
                shown: asking.question.clone(),
                note: asking.note,
                question: asking.question,
                detail: None,
                firm: asking.firm,
                // Cizí program si povolení nestřádá.
                about: Vec::new(),
                answer,
            });
            let yes = tokio::time::timeout(CONFIRM_TIMEOUT, reply).await;
            let _ = asking.answer.send(yes == Ok(Ok(true)));
            Ok(())
        }));
    }

    /// Tlačítko platí jen pro otázku, pod kterou v okně bylo.
    async fn on_answer(&mut self, question: u64, yes: bool, lasting: bool) {
        let open = self.waiting.is_some() || self.game_question.is_some();
        let same = self.feed.question().is_some_and(|q| q.id == question);
        if open && same && self.phone.is_none() {
            self.feed.settled();
            let reply = match (yes, lasting) {
                (true, true) => {
                    reply::Text("Souhlasím a už se neptej", "I agree, and don't ask again")
                }
                (true, false) => reply::Text("Souhlasím", "I agree"),
                (false, _) => reply::Text("Ne", "No"),
            };
            self.feed.push(Kind::User, reply.now());
            // K rozpoznání jde česky, řeč rozhovoru tlačítko nemění.
            self.keeps_language = true;
            self.hear(reply.0).await;
        }
    }

    async fn stop(&mut self) {
        let talking = self.speaker.as_ref().is_some_and(Speaker::is_busy);
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        // Dlouhá práce se kvůli ztišení nezahodí, zastaví ji tlačítko, až když Luna nemluví.
        if talking && self.chore.is_some() {
            return;
        }
        self.cancel_turn().await;
        // Ztišení úkol neukončí.
        if !talking {
            self.end_errand();
        }
        self.tools.hide_numbers();
        self.choice = None;
        self.dictation = None;
        self.tools.cancel_power();
        self.hud.set(State::Idle, "");
    }

    async fn on_phone(&mut self, line: Line, order: Order) {
        match order {
            Order::With(text, attached) => {
                self.switch_to(Some(line.clone())).await;
                // Sdílení beze slov se na telefonu ukáže otázkou, kterou za uživatele doplní program.
                let shown = match text.is_empty() {
                    true => attached.question(),
                    false => &text,
                };
                line.heard_with(shown, &attached);
                self.hear_with(text, attached).await;
            }
            Order::Text(text) if handover::wanted(&text).is_some() => {
                line.heard(&text);
                self.feed.push(Kind::Phone, &text);
                let here = self.phone.as_ref() == Some(&line);
                let lang = reply::language(&text);
                match handover::wanted(&text) {
                    Some(handover::Place::Phone) if !here => {
                        self.hand_over(Some(line), None, lang).await;
                    }
                    Some(place) if here => self.said_to_move(place, lang).await,
                    _ => reply::within(lang, || {
                        line.say(&say!(
                            "U počítače už jsme.",
                            "We are already at the computer."
                        ));
                    }),
                }
            }
            Order::ToComputer if self.phone.as_ref() == Some(&line) => {
                let lang = reply::current();
                self.said_to_move(handover::Place::Computer, lang).await;
            }
            Order::ToComputer => {}
            Order::Text(text) => {
                self.switch_to(Some(line.clone())).await;
                self.router.wake();
                line.heard(&text);
                if !self.store.is_anonymous() {
                    println!("Telefon: {text}");
                }
                self.feed.push(Kind::Phone, &text);
                match self.more_about(&text) {
                    Some(attached) => self.hear_with(text, attached).await,
                    None => self.hear(&text).await,
                }
            }
            // Tlačítko platí jen pro otázku, pod kterou na telefonu bylo.
            Order::Answer { question, yes } => {
                let open = self.waiting.is_some() || self.game_question.is_some();
                match line.question() {
                    Some((id, _))
                        if id == question && open && self.phone.as_ref() == Some(&line) =>
                    {
                        self.keeps_language = true;
                        self.hear(if yes { "souhlasím" } else { "ne" }).await; // jen česky: věta k rozpoznání
                    }
                    _ => line.say(&say!(
                        "Tahle otázka už neplatí.",
                        "That question no longer applies."
                    )),
                }
            }
            Order::StopWork(id) => self.stop_work_of(&line, id).await,
            // Telefon prázdnou obrazovku ukáže sám, říkat k tomu není co.
            Order::NewTalk => {
                self.switch_to(Some(line)).await;
                self.begin_again().await;
                self.feed.clear();
                self.hud.set(State::Idle, "");
            }
            // Právě vedený rozhovor se neotvírá znovu, jen přejde i s tím, co Luna dělá.
            Order::Resume(id)
                if self.phone.as_ref() != Some(&line)
                    && !self.store.is_anonymous()
                    && history::live(&self.tools.db).is_ok_and(|l| l == Some(id)) =>
            {
                self.hand_over(Some(line), None, reply::current()).await;
            }
            Order::Resume(id) => match history::find(&self.tools.db, id) {
                Ok(talk) => {
                    self.switch_to(Some(line)).await;
                    self.reopen(&talk).await;
                }
                Err(e) => line.say(&format!("{e:#}")),
            },
            Order::Stop => {
                if self.phone.as_ref() == Some(&line) {
                    self.cancel_turn().await;
                    self.choice = None;
                    self.tools.cancel_power();
                    self.hud.set(State::Idle, "");
                }
                if self
                    .errand
                    .as_ref()
                    .is_some_and(|e| e.phone.as_ref() == Some(&line))
                {
                    self.end_errand();
                }
            }
        }
        self.tell_phone();
    }

    /// Telefon vidí totéž co ukazatel, ale jen u vlastních povelů.
    fn tell_phone(&self) {
        if self.phone.is_some() || self.waiting.is_none() && self.game_question.is_none() {
            self.feed.settled();
        }
        let Some(phone) = &self.phone else { return };
        if self.waiting.is_none() && self.game_question.is_none() {
            phone.settled();
        }
        let who = self.model().unwrap_or_default();
        phone.state(self.hud.state(), &self.hud.text(), &who);
    }

    /// Sám se ozve, jen když se nic neděje.
    fn alert(&mut self) {
        if self.last_alert.elapsed() < Duration::from_secs(60) || !self.store.get().upozorneni {
            return;
        }
        self.last_alert = Instant::now();
        let quiet = self.is_quiet();
        if let Some((about, text)) = self.alerts.check(Instant::now(), &(self.computer)(), quiet) {
            // Vybitá baterie na konec soustředění nepočká, protažení se už nepřipomíná.
            if self.tools.focus.is_on() && about != About::Battery {
                if about == About::Disk {
                    self.tools.focus.hold((text, self.store.is_anonymous()));
                }
                return;
            }
            self.tools.db.record("Luna", &text);
            println!("Luna: {text}");
            self.feed.answer(&text, false, false);
            self.speak_here(&text);
            self.hud.set(State::Done, &text);
        }
    }

    /// Teď by Luna neměla mluvit sama od sebe: rozhovor, diktování, hra nebo film.
    fn is_quiet(&self) -> bool {
        self.turn.is_some()
            || self.waiting.is_some()
            || self.game_question.is_some()
            || self.is_choosing()
            || self.is_dictating()
            || self.ear.is_open()
            || self.hud.state() != State::Idle
            || self.speaker.as_ref().is_some_and(Speaker::is_busy)
            || self.games.playing().is_some()
            || self.tools.fullscreen()
    }

    /// Ráno sám řekne, co uživatele čeká.
    fn greet(&mut self) {
        let due = self.tools.morning.is_due(Now::local(), alerts::idle());
        let free = !self.is_quiet() && !self.tools.focus.is_on();
        if due && self.store.get().ranni_prehled && free {
            // Výsledek ohlásí smyčka až později, řeč proto zůstane nastavená.
            reply::set(self.store.get().jazyk);
            self.phone = None;
            self.correcting = None;
            self.asked.clear();
            self.act(vec![Action::Morning]);
        }
    }

    /// Jednou se zeptá, jestli převést rutiny, které měly být úkoly nebo návyky.
    fn offer_conversion(&mut self) {
        let answering = self.expects_until.is_some_and(|t| t > Instant::now());
        if self.quiet
            || self.phone.is_some()
            || self.store.is_anonymous()
            || self.tools.focus.is_on()
            || answering
            || self.is_quiet()
            || self.tools.routines.misplaced().is_empty()
        {
            return;
        }
        const ASKED: &str = "prevod_rutin";
        if !matches!(self.tools.db.load::<bool>(ASKED), Ok(asked) if asked.is_empty()) {
            return;
        }
        let found = self.tools.conversions();
        if found.is_empty() {
            return;
        }
        // Ptá se sama od sebe, jazykem aplikace, a otázka se skládá až po tomhle.
        reply::set(self.store.get().jazyk);
        let question = match found.as_slice() {
            [(_, actions)] => {
                let what = match actions.first() {
                    Some(Action::Habit(_)) => say!("návyk", "a habit"),
                    _ => say!("opakovaný úkol", "a repeating task"),
                };
                say!(
                    "Mám 1 rutinu, která měla být {what}. Mám to převést?",
                    "I have 1 routine that should have been {what}. Should I convert it?"
                )
            }
            many => say!(
                "Mám {}, které měly být úkoly nebo návyky. Mám je převést?",
                "I have {} that should have been tasks or habits. Should I convert them?",
                crate::wording::Kind::Routine.count(many.len())
            ),
        };
        // Bez zápisu by se ptala po každém spuštění.
        if let Err(e) = self.tools.db.save(ASKED, &[true]) {
            crate::problem!("převod rutin: {e:#}"; "converting routines: {e:#}");
            return;
        }
        self.correcting = None;
        self.asked.clear();
        self.by_claude = false;
        self.offer(Offer {
            question,
            yes: vec![Action::ConvertRoutines],
            unfinished: None,
        });
    }

    /// Klávesa je dole: Luna ztichne a poslouchá. Čekající otázka platí dál.
    async fn interrupt(&mut self) {
        // Načtení modelu proběhne, zatímco uživatel mluví.
        self.router.wake();
        self.running = None;
        self.silenced = self.turn.is_some() || self.speaker.as_ref().is_some_and(Speaker::is_busy);
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        if self.waiting.is_none() {
            if self.chore.is_none() && self.long_thought().is_none() {
                self.cut_short();
            }
            self.make_way().await;
        }
        self.hud.set(State::Listening, "");
    }

    /// Poznamená si přerušenou odpověď, aby na ni další věta mohla navázat.
    fn cut_short(&mut self) {
        if self.turn.is_none() {
            // „Počkej“ po dokončené odpovědi už nemá na co navazovat.
            self.cut_short.take_if(|c| c.at.elapsed() > CONTINUE_WINDOW);
            return;
        }
        while let Ok(event) = self.answers.try_recv() {
            self.acted |= matches!(
                event,
                Event::Working(_) | Event::Confirm { .. } | Event::Form { .. }
            );
        }
        let said = std::mem::take(&mut self.said);
        self.cut_short = (!self.asked.is_empty()).then(|| CutShort {
            question: self.asked.clone(),
            answered: !said.is_empty(),
            acted: self.acted,
            at: Instant::now(),
        });
        if !said.is_empty() {
            self.remember(format!("{} {}", said.trim(), handover::INTERRUPTED), false);
        }
    }

    /// Celá myšlenka, pokud věta navazuje na přerušenou otázku. `None`, když má Luna jen
    /// počkat. `follows`: věta zazněla bez oslovení uprostřed rozhovoru.
    fn continued(&mut self, text: String, follows: bool) -> Option<String> {
        // „Pokračuj“ patří úkolu, na přerušenou otázku nenavazuje.
        if self.errand.is_some() && errand::is_go(&text) {
            return Some(text);
        }
        let cut = self
            .cut_short
            .take()
            .filter(|c| c.at.elapsed() < CONTINUE_WINDOW && self.waiting.is_none());
        // Samotné „stop“ jinak patří hudbě nebo hře.
        let hush = wake::is_hush(&text) || self.silenced && normalize(&text) == ["stop"];
        if hush && self.waiting.is_none() && !self.tools.is_powering_off() {
            // „Počkej“ platí i pro úkol. Jeho otázka na údaj na odpověď počká.
            if !self.errand.as_ref().is_some_and(errand::Errand::is_asking) {
                self.pause_errand();
            }
            self.cut_short = cut.map(|c| CutShort {
                at: Instant::now(),
                ..c
            });
            self.settle();
            return None;
        }
        let Some(cut) = cut.filter(|c| !c.acted) else {
            return Some(text);
        };
        // „Ne, myslel jsem…“ a jiný povel začínají znovu.
        let fresh = guard::is_command(&text) || is_negated(&text) || wake::is_goodbye(&text);
        if wake::continues(&text) || follows && !cut.answered && !fresh {
            return Some(wake::join(&cut.question, &text));
        }
        Some(text)
    }

    async fn cancel_turn(&mut self) {
        self.waiting = None;
        self.chore = None;
        // Obrázek zastavené odpovědi nepatří k té další.
        self.pictured = false;
        self.answers = nothing();
        self.feed.keep_draft();
        if let Some(turn) = self.turn.take() {
            turn.abort();
            let _ = turn.await;
        }
    }

    /// Nic nezaznělo: zpět k otázce, nebo do klidu.
    fn settle(&self) {
        if self.waiting.is_some() {
            let options = if self.firm {
                say!("souhlasím / ne", "I agree / no")
            } else {
                say!("souhlasím nebo ano / ne", "I agree or yes / no")
            };
            self.hud.set(State::Confirm, &options);
        } else if let Some((name, _)) = &self.game_question {
            self.hud.set(State::Confirm, name);
        } else if let Some((choice, ..)) = self.choice.as_ref().filter(|_| self.is_choosing()) {
            self.hud.set(State::Done, &choice.question());
        } else {
            self.hud.set(State::Idle, "");
        }
    }

    /// QR kód je na obrazovce počítače, takže další telefon přidá jen ten, kdo je u ní.
    fn pair_phone(&mut self) {
        let shown = match &self.show_code {
            _ if self.phone.is_some() => {
                return self.finish(&say!(
                    "Nový telefon spárujete u počítače.",
                    "You pair a new phone at the computer."
                ));
            }
            Some(show) => show(),
            None => Err(anyhow::anyhow!(say!(
                "spojení s telefonem tu nefunguje",
                "the phone connection does not work here"
            ))),
        };
        match shown {
            Ok(()) => self.finish(&say!(
                "Kód je na obrazovce. Načtěte ho aplikací Luna v telefonu.",
                "The code is on the screen. Scan it with the Luna app on your phone."
            )),
            Err(e) => {
                self.fail(&format!("{e:#}"));
                self.speak(&say!(
                    "Kód se nepodařilo ukázat.",
                    "I could not show the code."
                ));
            }
        }
    }

    async fn new_conversation(&mut self) {
        self.begin_again().await;
        self.finish(ANEW.now());
    }

    async fn begin_again(&mut self) {
        self.close_form();
        self.make_way().await;
        self.forget_errand();
        self.forget_conversation().await;
        history::begin(&self.tools.db, None);
        if let Some(phone) = &self.phone {
            phone.begin(None);
        }
    }

    /// Vrátí se ke staršímu rozhovoru: ukáže ho a další věta na něj navazuje.
    async fn reopen(&mut self, talk: &history::Talk) {
        // Úkol jde dál i ve starším rozhovoru, jeho formulář proto není zavřený uživatelem.
        self.leave_form();
        self.make_way().await;
        let entries = match history::read(&self.tools.db, talk) {
            Ok(entries) => entries,
            Err(e) => {
                return self.fail(&say!(
                    "rozhovor nejde otevřít: {e:#}",
                    "the conversation cannot be opened: {e:#}"
                ));
            }
        };
        self.forget_conversation().await;
        let known = history::exchanges(&entries, HISTORY + recap::KEPT);
        self.history = known
            .into_iter()
            .map(|(question, answer)| {
                // Záznam údaj nemá, obrázek se pozná podle jména, jak ho Luna ohlašuje.
                let drawn = self.tools.drawn.lock().unwrap();
                let pictured = drawn.as_ref().is_some_and(|d| {
                    let name = &d.prompt.czech;
                    [
                        format!("„{name}“"),
                        format!("“{name}”"),
                        format!("obrázek: {name}"), // jen česky: tvar ze záznamu
                        format!("picture: {name}"),
                    ]
                    .iter()
                    .any(|announced| answer.contains(announced))
                });
                Exchange {
                    question,
                    answer,
                    told_claude: false,
                    private: false,
                    pictured,
                }
            })
            .collect();
        let extra = self.history.len().saturating_sub(HISTORY);
        self.earlier.add(self.history.drain(..extra));
        self.last_exchange = Instant::now();
        // Z čeho odpovědi tehdy vycházely, záznam neříká. Mohl to být i cizí text z webu.
        if let Some(mut brain) = self.claim_brain().await {
            brain.reopened = true;
        }
        self.feed.restore(entries);
        history::begin(&self.tools.db, Some(talk));
        if let Some(phone) = &self.phone {
            let last = self.tools.db.last_id().unwrap_or(i64::MAX);
            phone.begin(Some((talk.id(), last)));
        }
        self.hud.set(
            State::Done,
            &say!("Pokračujeme: {}", "Continuing: {}", talk.name),
        );
    }

    async fn forget_conversation(&mut self) {
        if let Some(mut brain) = self.claim_brain().await {
            brain.reset();
            brain.reopened = false;
        }
        self.history.clear();
        self.forget_earlier();
        self.tools.grants.end_talk();
        self.said.clear();
        self.seen = None;
        self.shared_screens = None;
        self.claude_asked = None;
        self.unfinished = None;
        self.choice = None;
        self.correcting = None;
        self.tools.forget_mentioned();
        self.tools.forget_listed();
    }

    /// V anonymním režimu se nic nezapisuje ani neučí. S jeho koncem zmizí i rozhovor
    /// z paměti, aby se obsah nedostal do záznamu oklikou přes další otázky.
    async fn anonymous(&mut self, on: bool) {
        if on == self.store.is_anonymous() {
            let state = if on {
                say!("zapnutý", "on")
            } else {
                say!("vypnutý", "off")
            };
            return self.finish(&say!(
                "Anonymní režim už je {state}.",
                "Anonymous mode is already {state}."
            ));
        }
        self.close_form();
        self.make_way().await;
        self.forget_errand();
        if on {
            self.store.set_anonymous(true);
            self.feed.hide_from_now();
            self.tools.foreign.stop_all();
            self.finish(&say!(
                "Anonymní režim je zapnutý. Co řeknete, si neuložím. \
                 Těžší otázky dál posílám Claudovi.",
                "Anonymous mode is on. I will not save what you say. \
                 I still send harder questions to Claude."
            ));
        } else {
            // Výsledek práce z anonymního režimu by se už zapsal.
            self.asides.clear();
            *self.tools.drawn.lock().unwrap() = None;
            *self.tools.figure.lock().unwrap() = None;
            self.forget_conversation().await;
            self.tools.forget_last_app();
            self.store.set_anonymous(false);
            self.feed.forget_hidden();
            self.tools.focus.forget_hidden();
            self.finish(&say!(
                "Anonymní režim je vypnutý. Co v něm zaznělo, jsem zapomněla.",
                "Anonymous mode is off. I have forgotten what was said in it."
            ));
        }
    }

    /// Odpoví tam, odkud přišel povel.
    fn speak(&self, text: &str) {
        match &self.phone {
            Some(phone) => {
                phone.say_as(text, &self.model_shown());
            }
            None => self.speak_here(text),
        }
    }

    /// Model, který zpracovává nebo zpracoval poslední větu. Pevné povely žádný nepotřebují.
    fn model(&self) -> Option<String> {
        if self.by_claude_code {
            return Some("Claude Code".into());
        }
        if self.by_claude {
            return Some(crate::router::model_name(&self.store.get().model));
        }
        self.router.used()
    }

    fn model_shown(&self) -> String {
        self.model().unwrap_or_else(|| "bez modelu".into())
    }

    /// Kus odpovědi. Větu programu čte hlas řeči rozhovoru, text modelu hlas podle textu.
    fn piece(&mut self, text: &str, ours: bool) {
        let follows = !self.said.is_empty();
        let plain = markdown::plain(text);
        println!("Luna: {plain}");
        self.feed.reply(text, self.by_claude, follows);
        self.said += &format!("{plain} ");
        match &self.phone {
            Some(phone) if ours => phone.reply_here(text, &self.model_shown(), follows),
            Some(phone) => phone.reply(text, &self.model_shown(), follows),
            None if ours => self.speak_here(&markdown::spoken(text)),
            None => self.speak_model(&markdown::spoken(text)),
        }
    }

    /// Věta programu, řekne se řečí odpovědi.
    fn speak_here(&self, text: &str) {
        let lang = reply::current();
        #[cfg(test)]
        self.voiced.lock().unwrap().push((text.into(), Some(lang)));
        if let Some(speaker) = &self.speaker {
            speaker.say_in(text, lang);
        }
    }

    /// Věta modelu, řeč se pozná z textu.
    fn speak_model(&self, text: &str) {
        #[cfg(test)]
        self.voiced.lock().unwrap().push((text.into(), None));
        if let Some(speaker) = &self.speaker {
            speaker.say(text);
        }
    }

    fn ask(&self, question: &str, detail: Option<&str>, can_last: bool, firm: bool) {
        println!("Luna: {question}");
        self.feed.answer(question, self.by_claude, false);
        match &self.phone {
            Some(phone) => phone.ask(question, detail, firm),
            None => {
                self.feed.ask(question, detail, can_last, firm);
                self.speak_here(question);
            }
        }
    }

    fn say(&self, text: &str) {
        println!("Luna: {text}");
        self.feed.answer(text, self.by_claude, false);
        self.speak(text);
    }

    fn finish(&mut self, text: &str) {
        self.tools.db.record("Luna", text);
        self.announce(text);
    }

    fn announce(&mut self, text: &str) {
        self.announce_as(text, text.into());
    }

    fn announce_as(&mut self, text: &str, remembered: String) {
        self.announce_read(text, remembered, false);
    }

    /// `content`: předčítá se obsah, jeho řeč se pozná z textu jako u věty modelu.
    fn announce_read(&mut self, text: &str, remembered: String, content: bool) {
        // I místní povel patří do rozhovoru, další věta na něj může navazovat.
        if !self.asked.is_empty() {
            self.remember(remembered, false);
        }
        println!("Luna: {text}");
        self.feed.answer(text, self.by_claude, false);
        match &self.phone {
            _ if !content => self.speak(text),
            Some(phone) => phone.read_as(text, &self.model_shown()),
            None => self.speak_model(text),
        }
        self.hud.set(State::Done, text);
    }

    fn remember(&mut self, answer: String, told_claude: bool) {
        self.history.push(Exchange {
            question: std::mem::take(&mut self.asked),
            answer,
            told_claude,
            private: false,
            pictured: std::mem::take(&mut self.pictured),
        });
        if told_claude {
            // S otázkou dostal i to, co do té doby nevěděl.
            self.history.iter_mut().for_each(|e| e.told_claude = true);
            self.earlier.told_claude = true;
        }
        let extra = self.history.len().saturating_sub(HISTORY);
        self.earlier.add(self.history.drain(..extra));
        self.last_exchange = Instant::now();
    }

    fn fail(&self, text: &str) {
        println!("! {text}");
        self.feed.push(Kind::Problem, text);
        self.tools.db.record("chyba", text);
        self.hud.set(State::Error, text);
    }
}

fn nothing() -> mpsc::UnboundedReceiver<Event> {
    mpsc::unbounded_channel().1
}
