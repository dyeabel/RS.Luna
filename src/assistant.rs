//! Spojuje vstup, místní povely, Claude, hlas a HUD.

use std::{
    io::BufRead,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use tokio::{
    sync::{Mutex, mpsc, oneshot},
    task::JoinHandle,
};

use crate::{
    alerts::{self, Alerts},
    brain::{self, Brain, CONFIRM_TIMEOUT, Event, sentences},
    clipboard::{self, Job, Outcome},
    clock::Now,
    db,
    feed::{Feed, Kind},
    games::{Games, Reply},
    guard,
    hex::{Hex, Voice, listen},
    hud::{Hud, State},
    input::PushToTalk,
    keys::parse_key,
    learned::{self, Known},
    local::{self, Local},
    matcher::{is_negated, normalize},
    phone::{Line, Order, Phones},
    policy::Rule,
    reflection::{self, Report},
    router::{Router, Talk, Verdict},
    settings::Store,
    sight,
    speech::Speaker,
    spending::Spending,
    steps,
    terminal::{self, Said},
    tools::{Action, NOT_SAVED, Target, Tools},
    wake::{self, Ear, Situation},
    when,
};

pub enum Input {
    Voice(Voice),
    Line(String),
    /// Povel, odpověď nebo „ticho“ z telefonu.
    Phone(Line, Order),
    NewConversation,
    Anonymous(bool),
    /// Tlačítko v okně pod otázkou s tímto číslem.
    Answer {
        question: u64,
        yes: bool,
    },
    /// Přestat mluvit i pracovat.
    Stop,
    /// Uživatel změnil hlas a chce ho slyšet.
    TryVoice,
    /// Konec vstupu: nejdřív se dokončí rozdělaná odpověď.
    End,
    /// Skončit hned.
    Quit,
}

/// Jedna otázka s odpovědí, kterou zná rozhovor.
struct Exchange {
    question: String,
    answer: String,
    /// Ví o ní i Claude?
    told_claude: bool,
}

pub struct Assistant {
    pub tools: Arc<Tools>,
    /// Bez přístupu ke Claude fungují jen místní povely.
    pub brain: Option<Arc<Mutex<Brain>>>,
    pub speaker: Option<Speaker>,
    pub hud: Hud,
    pub store: Store,
    pub spending: Spending,
    pub router: Router,
    pub games: Games,
    turn: Option<JoinHandle<Result<()>>>,
    waiting: Option<oneshot::Sender<bool>>,
    /// Na čekající otázku nestačí „ano“.
    firm: bool,
    /// Na co se Jarvis ptá, pro záznam souhlasu.
    question: String,
    /// Připomínka, u které chyběl čas, a kdy se na něj Jarvis zeptal.
    unfinished: Option<(String, Instant)>,
    /// Kanál právě běžící odpovědi. Zrušená odpověď ho ztratí i s větami ve frontě.
    answers: mpsc::UnboundedReceiver<Event>,
    /// Co zatím zaznělo v této odpovědi, pro HUD při vypnutém hlasu.
    said: String,
    /// Na co se uživatel ptal v této odpovědi a jestli ji dává Claude.
    asked: String,
    by_claude: bool,
    /// Co ukazuje okno Jarvise.
    pub feed: Feed,
    /// Udělal už Claude v této odpovědi něco?
    acted: bool,
    cut_short: Option<CutShort>,
    /// Umlčela právě začatá věta Jarvise?
    silenced: bool,
    history: Vec<Exchange>,
    /// Věta, kterou uživatel právě opravuje. Naučí se k ní akce z opravy.
    correcting: Option<String>,
    /// Běžící ohlédnutí za rozhovorem, viz [`reflection`], a kdy smí začít další.
    looking_back: Option<JoinHandle<Result<Option<Report>>>>,
    look_back_at: Option<Instant>,
    /// Dokdy se ohlédne, i když rozhovor pořád běží.
    look_back_by: Option<Instant>,
    /// Řekl si o ohlédnutí uživatel? Pak čeká na výsledek.
    look_back_asked: bool,
    last_exchange: Instant,
    /// Kdy se Claude naposledy na něco zeptal. Odpověď patří jemu, ne místnímu modelu.
    claude_asked: Option<Instant>,
    last_upkeep: Instant,
    alerts: Alerts,
    last_alert: Instant,
    /// Poslech na oslovení, který potřebuje vědět, kdy se Jarvis ptá a mluví.
    pub ear: Ear,
    /// Do kdy se po otázce čeká odpověď i bez oslovení.
    expects_until: Option<Instant>,
    /// Kolik sekund ticha vydrží rozhovor bez oslovení.
    patience: u16,
    /// Kolik navíc počkat, jestli uživatel větu nedokončí.
    wait: Duration,
    /// Herní povel, který čeká na „ano“, a do kdy.
    game_question: Option<(String, Instant)>,
    /// Spárované telefony, dostávají i připomínky.
    pub phones: Phones,
    /// Ukáže na obrazovce QR kód pro spárování.
    pub show_code: Option<Box<dyn Fn() -> Result<()> + Send>>,
    /// Telefon, ze kterého přišel poslední povel. Odpověď a otázky patří jen jemu.
    phone: Option<Line>,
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
/// Jak dlouho po své otázce Jarvis poslouchá i bez oslovení.
const ANSWER_WINDOW: Duration = Duration::from_secs(10);
/// Jak dlouho po rozhovoru se Jarvis ohlédne, co se o uživateli dozvěděl, a kdy to zkusí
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
        let brain = brain.map(|b| Arc::new(Mutex::new(b)));
        Self {
            tools,
            brain,
            speaker,
            hud,
            store,
            spending,
            router,
            games,
            turn: None,
            waiting: None,
            firm: false,
            question: String::new(),
            unfinished: None,
            answers: nothing(),
            said: String::new(),
            asked: String::new(),
            by_claude: false,
            feed: Feed::default(),
            acted: false,
            cut_short: None,
            silenced: false,
            history: Vec::new(),
            correcting: None,
            looking_back: None,
            look_back_at: Some(Instant::now() + QUIET),
            look_back_by: None,
            look_back_asked: false,
            last_exchange: Instant::now(),
            claude_asked: None,
            last_upkeep: Instant::now(),
            alerts: Alerts::default(),
            last_alert: Instant::now(),
            ear: Ear::default(),
            expects_until: None,
            patience: 0,
            wait: Duration::ZERO,
            game_question: None,
            phones: Phones::default(),
            show_code: None,
            phone: None,
        }
    }

    pub async fn run(mut self, mut inputs: mpsc::UnboundedReceiver<Input>) -> Result<()> {
        let mut tick = tokio::time::interval(Duration::from_millis(60));
        let mut ending = false;
        loop {
            tokio::select! {
                // Vstup uživatele má přednost před tím, co právě říká Jarvis.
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
                        if self.store.get().hlas && self.speaker.is_some() {
                            crate::speech::chime();
                        }
                    }
                    Some(Input::Voice(Voice::Transcribing)) => self.hud.set(State::Working, ""),
                    Some(Input::Voice(voice @ (Voice::Text(_) | Voice::More(_)))) => {
                        let (text, follows) = match voice {
                            Voice::More(text) => (text, true),
                            Voice::Text(text) => (text, false),
                            _ => unreachable!(),
                        };
                        // Okno příkazové řádky si může uživatel ukládat.
                        if !self.store.is_anonymous() {
                            println!("Vy: {text}");
                        }
                        self.feed.push(Kind::User, &text);
                        self.switch_to(None).await;
                        if let Some(text) = self.continued(text, follows) {
                            self.hear(&text).await;
                        }
                    }
                    Some(Input::Voice(Voice::Silence)) => self.settle(),
                    Some(Input::Voice(Voice::Failed(e))) => self.fail(&e),
                    Some(Input::Line(text)) => {
                        self.feed.push(Kind::User, &text);
                        self.switch_to(None).await;
                        self.hear(&text).await;
                    }
                    Some(Input::NewConversation) => {
                        self.switch_to(None).await;
                        self.new_conversation().await;
                    }
                    Some(Input::Anonymous(on)) => {
                        self.switch_to(None).await;
                        self.anonymous(on).await;
                    }
                    Some(Input::Answer { question, yes }) => self.on_answer(question, yes).await,
                    Some(Input::Stop) => {
                        self.switch_to(None).await;
                        self.stop().await;
                    }
                    // Rozdělanou odpověď ukázka nepřeruší.
                    Some(Input::TryVoice) => self.speak_here("Dobrý den. Takhle teď budu znít."),
                    Some(Input::Quit) => return Ok(()),
                    Some(Input::End) | None => ending = true,
                },
                // Dokud uživatel mluví, nic se neřekne ani neudělá. Třeba větu ještě dokončí.
                Some(event) = self.answers.recv(), if !self.ear.is_user_talking() => match event {
                    Event::Sentence(text) => {
                        println!("Jarvis: {text}");
                        let follows = !self.said.is_empty();
                        self.feed.answer(&text, self.by_claude, follows);
                        self.said += &format!("{text} ");
                        self.speak(&text);
                    }
                    Event::AskingClaude => {
                        self.by_claude = true;
                        self.router.count(true);
                        self.hud.source("Claude");
                    }
                    Event::AnsweringLocally => {
                        self.router.count(false);
                        self.hud.source("místně");
                    }
                    Event::Local(local) => {
                        self.router.count(false);
                        // Úloha tím končí, výsledek ukáže provedení akce.
                        self.turn = None;
                        self.perform(local).await;
                    }
                    Event::Finished(outcome) => {
                        self.turn = None;
                        self.report(outcome);
                    }
                    Event::Refused { shown, spoken } => {
                        self.turn = None;
                        self.fail(shown);
                        self.speak(spoken);
                    }
                    Event::Working(what) => {
                        self.acted = true;
                        self.hud.set(State::Working, what);
                    }
                    Event::Confirm { shown, note, question, detail, firm, answer } => {
                        self.waiting = Some(answer);
                        self.firm = firm;
                        self.ask(&question, detail.as_deref(), firm);
                        self.hud.set(State::Confirm, &shown);
                        self.question = note;
                    }
                },
                _ = tick.tick() => {
                    self.tick().await;
                    self.tell_phone();
                    let busy = self.turn.is_some() || self.speaker.as_ref().is_some_and(Speaker::is_busy);
                    if ending && !busy && self.answers.is_empty() {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// Povel přišel odjinud než minule. Otázka platí jen tam, kde zazněla, jinak by „ano“
    /// z telefonu mohlo potvrdit, na co se Jarvis ptal u počítače.
    async fn switch_to(&mut self, phone: Option<Line>) {
        if self.phone == phone {
            return;
        }
        if self.waiting.is_some() {
            let missed = format!("bez odpovědi: {}", self.question);
            self.tools.db.record("souhlas", &missed);
        }
        self.cancel_turn().await;
        self.game_question = None;
        self.games.forget_question();
        self.tools.forget_dialog();
        self.unfinished = None;
        self.expects_until = None;
        self.claude_asked = None;
        if let Some(left) = std::mem::replace(&mut self.phone, phone) {
            left.settled();
            left.state(State::Idle, "");
        }
    }

    /// Tlačítko platí jen pro otázku, pod kterou v okně bylo.
    async fn on_answer(&mut self, question: u64, yes: bool) {
        let open = self.waiting.is_some() || self.game_question.is_some();
        let same = self.feed.question().is_some_and(|q| q.id == question);
        if open && same && self.phone.is_none() {
            self.feed.settled();
            self.feed.push(Kind::User, if yes { "Ano" } else { "Ne" });
            self.hear(if yes { "potvrzuji" } else { "ne" }).await;
        }
    }

    async fn stop(&mut self) {
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        self.cancel_turn().await;
        self.tools.cancel_power();
        self.hud.set(State::Idle, "");
    }

    async fn on_phone(&mut self, line: Line, order: Order) {
        match order {
            Order::Text(text) => {
                self.switch_to(Some(line.clone())).await;
                self.router.wake();
                line.heard(&text);
                if !self.store.is_anonymous() {
                    println!("Telefon: {text}");
                }
                self.feed.push(Kind::Phone, &text);
                self.hear(&text).await;
            }
            // Tlačítko platí jen pro otázku, pod kterou na telefonu bylo.
            Order::Answer { question, yes } => {
                let open = self.waiting.is_some() || self.game_question.is_some();
                match line.question() {
                    Some((id, _))
                        if id == question && open && self.phone.as_ref() == Some(&line) =>
                    {
                        self.hear(if yes { "potvrzuji" } else { "ne" }).await;
                    }
                    _ => line.say("Tahle otázka už neplatí."),
                }
            }
            Order::Stop => {
                if self.phone.as_ref() == Some(&line) {
                    self.cancel_turn().await;
                    self.tools.cancel_power();
                    self.hud.set(State::Idle, "");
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
        phone.state(self.hud.state(), &self.hud.text());
    }

    /// Sám se ozve, jen když se nic neděje.
    fn alert(&mut self) {
        if self.last_alert.elapsed() < Duration::from_secs(60) || !self.store.get().upozorneni {
            return;
        }
        self.last_alert = Instant::now();
        let busy = self.turn.is_some()
            || self.waiting.is_some()
            || self.game_question.is_some()
            || self.ear.is_open()
            || self.hud.state() != State::Idle
            || self.speaker.as_ref().is_some_and(Speaker::is_busy);
        let quiet = busy || self.games.playing().is_some() || crate::input::is_fullscreen();
        if let Some(text) = self.alerts.check(Instant::now(), &alerts::status(), quiet) {
            self.tools.db.record("Jarvis", &text);
            println!("Jarvis: {text}");
            self.feed.answer(&text, false, false);
            self.speak_here(&text);
            self.hud.set(State::Done, &text);
        }
    }

    async fn tick(&mut self) {
        if self
            .waiting
            .as_ref()
            .is_some_and(oneshot::Sender::is_closed)
        {
            self.waiting = None;
            let missed = format!("bez odpovědi: {}", self.question);
            self.tools.db.record("souhlas", &missed);
        }
        // Nevyzvednuté věty čekají, až uživatel domluví.
        if self.turn.as_ref().is_some_and(JoinHandle::is_finished) && self.answers.is_empty() {
            if self.by_claude && self.said.trim_end().ends_with('?') {
                self.claude_asked = Some(Instant::now());
            }
            let result = self.turn.take().unwrap().await;
            if matches!(result, Ok(Ok(()))) && !self.said.is_empty() {
                let who = if self.by_claude { "Claude" } else { "Jarvis" };
                self.tools.db.record(who, &self.said);
                self.remember(self.said.trim().into(), self.by_claude);
            }
            match result {
                Ok(Err(e)) => {
                    self.fail(&format!("{e:#}"));
                    self.speak("Omlouvám se, to se nepovedlo.");
                }
                Err(e) if e.is_panic() => self.fail("vnitřní chyba"),
                _ if self.said.is_empty() => self.hud.set(State::Idle, ""),
                _ if self.speaker.as_ref().is_some_and(Speaker::is_busy) => {}
                _ => self.hud.set(State::Done, self.said.trim()),
            }
        }
        let speaking = self.speaker.as_ref().is_some_and(Speaker::is_busy);
        if self.turn.is_none() && speaking && self.said.trim_end().ends_with('?') {
            self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
        }
        // Na otázku z telefonu mikrofon u počítače nečeká, řeč v místnosti by ji zrušila.
        let expecting = self.waiting.is_some()
            || self.game_question.is_some()
            || self.expects_until.is_some_and(|t| t > Instant::now());
        let asking = self.waiting.is_some() || self.game_question.is_some();
        self.ear.update(Situation {
            expecting: expecting && self.phone.is_none(),
            asking: asking && self.phone.is_none(),
            speaking: self.speaker.as_ref().is_some_and(|s| s.current().is_some()),
            busy: self.turn.is_some() || speaking,
            patience: self.patience,
            wait: self.wait,
        });
        if self.last_upkeep.elapsed() > Duration::from_secs(1) {
            self.last_upkeep = Instant::now();
            // Ve hře se mluví na spoluhráče, tam je oslovení potřeba vždy.
            self.patience = if self.games.playing().is_some() {
                0
            } else {
                self.store.get().rozhovor_sekund
            };
            self.wait = self.store.get().wait();
            self.router.tick();
            self.look_back().await;
            self.alert();
            if let Some(upcoming) = self.tools.upcoming() {
                self.phones.plan(&upcoming);
            }
            // Chyba počká, až bude na obrazovce místo.
            if self.waiting.is_none()
                && self.game_question.is_none()
                && matches!(self.hud.state(), State::Idle | State::Open)
                && let Some(problem) = self.speaker.as_ref().and_then(Speaker::problem)
            {
                self.fail(&problem);
            }
        }
        let shown = self.hud.state();
        // Do nahrávání časovač nemluví, počká na jeho konec.
        if shown != State::Listening {
            for (notice, hidden) in self.tools.due() {
                if !hidden {
                    self.tools.db.record("Jarvis", &notice);
                }
                println!("Jarvis: {notice}");
                self.feed.answer(&notice, false, false);
                self.speak_here(&notice);
                if !hidden {
                    self.phones.notice(&notice);
                }
                self.hud.set(State::Done, &notice);
                // Zůstane v centru oznámení, i když u počítače nikdo není.
                #[cfg(all(windows, not(test)))]
                if !hidden {
                    crate::tray::notify(&notice);
                }
            }
            if let Err(e) = self.tools.power_off_if_due() {
                self.fail(&format!("{e:#}"));
            }
        }
        if self
            .game_question
            .as_ref()
            .is_some_and(|(_, until)| *until < Instant::now())
            && shown != State::Listening
        {
            self.game_question = None;
            if shown == State::Confirm {
                self.hud.set(State::Idle, "");
            }
        }
        // Otázka i nahrávání zůstávají vidět, i když Jarvis zrovna mluví.
        if self.waiting.is_some() || self.game_question.is_some() || shown == State::Listening {
            return;
        }
        if let Some(sentence) = self.speaker.as_ref().and_then(Speaker::current) {
            self.hud.set(State::Speaking, &sentence);
        } else if self.turn.is_none()
            && !self.speaker.as_ref().is_some_and(Speaker::is_busy)
            && matches!(shown, State::Speaking | State::Confirm)
        {
            self.hud.set(State::Idle, "");
        } else if self.ear.is_open() && shown == State::Idle {
            self.hud.set(State::Open, "");
        } else if !self.ear.is_open() && shown == State::Open {
            self.hud.set(State::Idle, "");
        }
    }

    /// „Vyhodnoť rozhovory“
    fn look_back_now(&mut self) {
        let settings = self.store.get();
        if settings.anonymni {
            return self.finish(NOT_SAVED);
        }
        if !(settings.uceni && settings.zaznam && settings.mistni_model) {
            return self.finish("Učení, záznam nebo místní model máte v nastavení vypnuté.");
        }
        self.look_back_asked = true;
        self.look_back_at = Some(Instant::now());
        self.look_back_by = self.look_back_at;
        self.finish("Projdu si, o čem jsme mluvili.");
    }

    /// Pravidelně si projde rozhovory a poučí se z nich, viz [`reflection`].
    async fn look_back(&mut self) {
        if let Some(done) = self.looking_back.take_if(|t| t.is_finished()) {
            let asked = std::mem::take(&mut self.look_back_asked);
            let said = match done.await {
                Ok(Ok(Some(report))) => {
                    for new in &report.nove {
                        crate::note!("Poučil jsem se: {new}");
                        self.tools.db.record("učení", new);
                    }
                    report.sentence()
                }
                Ok(Ok(None)) => {
                    let again = Instant::now() + RETRY;
                    self.look_back_at.get_or_insert(again);
                    self.look_back_by.get_or_insert(again);
                    "Místní model teď nemám v paměti karty, projdu si to později.".into()
                }
                Ok(Err(e)) => {
                    crate::problem!("poučení: {e:#}");
                    "Rozhovory se mi projít nepovedlo.".into()
                }
                Err(e) => {
                    crate::problem!("poučení: {e}");
                    "Rozhovory se mi projít nepovedlo.".into()
                }
            };
            if asked && self.turn.is_none() {
                self.finish(&said);
            }
        }
        let past = |at: Option<Instant>| at.is_some_and(|at| at <= Instant::now());
        let overdue = past(self.look_back_by);
        let settings = self.store.get();
        if !(overdue || past(self.look_back_at) && !self.ear.is_open())
            || self.turn.is_some()
            || self.looking_back.is_some()
            || self.speaker.as_ref().is_some_and(Speaker::is_busy)
            || self.games.playing().is_some()
            || settings.anonymni
            || !(settings.uceni && settings.zaznam && settings.mistni_model)
        {
            return;
        }
        self.look_back_at = None;
        self.look_back_by = None;
        let (tools, router) = (Arc::clone(&self.tools), self.router.clone());
        self.looking_back = Some(tokio::spawn(async move {
            reflection::look_back(&tools, &router).await
        }));
    }

    /// Klávesa je dole: Jarvis ztichne a poslouchá. Čekající otázka platí dál.
    async fn interrupt(&mut self) {
        // Načtení modelu proběhne, zatímco uživatel mluví.
        self.router.wake();
        self.silenced = self.turn.is_some() || self.speaker.as_ref().is_some_and(Speaker::is_busy);
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        if self.waiting.is_none() {
            self.cut_short();
            self.cancel_turn().await;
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
            self.acted |= matches!(event, Event::Working(_) | Event::Confirm { .. });
        }
        let said = std::mem::take(&mut self.said);
        self.cut_short = (!self.asked.is_empty()).then(|| CutShort {
            question: self.asked.clone(),
            answered: !said.is_empty(),
            acted: self.acted,
            at: Instant::now(),
        });
        if !said.is_empty() {
            self.remember(format!("{} (uživatel mě přerušil)", said.trim()), false);
        }
    }

    /// Celá myšlenka, pokud věta navazuje na přerušenou otázku. `None`, když má Jarvis jen
    /// počkat. `follows`: věta zazněla bez oslovení uprostřed rozhovoru.
    fn continued(&mut self, text: String, follows: bool) -> Option<String> {
        let cut = self
            .cut_short
            .take()
            .filter(|c| c.at.elapsed() < CONTINUE_WINDOW && self.waiting.is_none());
        // Samotné „stop“ jinak patří hudbě nebo hře.
        let hush = wake::is_hush(&text) || self.silenced && normalize(&text) == ["stop"];
        if hush && self.waiting.is_none() && !self.tools.is_powering_off() {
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
        self.answers = nothing();
        if let Some(turn) = self.turn.take() {
            turn.abort();
            let _ = turn.await;
        }
    }

    /// Nic nezaznělo: zpět k otázce, nebo do klidu.
    fn settle(&self) {
        if self.waiting.is_some() {
            let options = if self.firm {
                "potvrzuji / ne"
            } else {
                "ano / ne"
            };
            self.hud.set(State::Confirm, options);
        } else if let Some((name, _)) = &self.game_question {
            self.hud.set(State::Confirm, name);
        } else {
            self.hud.set(State::Idle, "");
        }
    }

    async fn hear(&mut self, text: &str) {
        if text.trim().is_empty() {
            return self.settle();
        }
        self.tools.db.record("uživatel", text);
        self.look_back_at = Some(Instant::now() + QUIET);
        self.look_back_by.get_or_insert(Instant::now() + REGULARLY);
        self.game_question = None;
        self.expects_until = None;
        // Cokoli řečeného během odpočtu vypnutí zastaví.
        if self.tools.cancel_power() {
            return self.finish("Vypínání je zrušené.");
        }
        let completed = self
            .unfinished
            .take()
            .filter(|(_, at)| {
                let known = when::find(text, Now::local(), false).0;
                at.elapsed() < REPLY_WINDOW && known != when::Found::Nothing
            })
            .map(|(sentence, _)| format!("{sentence} {text}"));
        let text = completed.as_deref().unwrap_or(text);
        self.correcting = None;
        // „Neukládej“ po otázce zavírané aplikace patří jí, ne opravám a povelům.
        let reply = match self.waiting {
            Some(_) => None,
            None => self.tools.dialog_reply(text),
        };
        let corrected = match reply {
            Some(_) => None,
            None => self.corrected(text),
        };
        let text = corrected.as_deref().unwrap_or(text);
        if corrected.is_none()
            && let Some(answer) = self.waiting.take()
        {
            let yes = is_consent(text);
            if yes && self.firm && !is_firm_consent(text) {
                self.waiting = Some(answer);
                self.speak("Na tohle potřebuji slovo potvrzuji.");
                self.hud.set(State::Confirm, "řekněte „potvrzuji“");
                return;
            }
            if yes || is_negated(text) {
                self.games.forget_question();
                self.hud.set(
                    State::Working,
                    if yes {
                        "Provádím"
                    } else {
                        "Dobře, nechám to být"
                    },
                );
                let what = if yes { "povoleno" } else { "nepovoleno" };
                let record = format!("{what}: {}", self.question);
                self.tools.db.record("souhlas", &record);
                let _ = answer.send(yes);
                return;
            }
            // Jiná věta není souhlas, bere se jako nový požadavek.
        }
        self.cancel_turn().await;
        self.said.clear();
        self.asked.clear();
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }

        if let Some(reply) = reply {
            self.asked = text.to_string();
            return self.perform(Local::Do(Action::AnswerDialog(reply))).await;
        }
        let lesson = learned::lesson(text).is_some();
        let local = match self.tools.learned.own(text) {
            Some(actions) => Some(Local::All(actions)),
            // V „když řeknu…, otevři…“ se nic otevírat nemá.
            None if lesson => None,
            None => local::find(text, &self.tools),
        };
        // Co se na obrazovce doslova tak nejmenuje, najde podle smyslu místní model.
        let local = match local {
            Some(Local::Do(Action::Click(Target::Named(name)))) if self.router.is_enabled() => {
                let (tools, said) = (Arc::clone(&self.tools), name.clone());
                let seen = tokio::task::spawn_blocking(move || tools.can_click(&said)).await;
                seen.unwrap_or(true)
                    .then_some(Local::Do(Action::Click(Target::Named(name))))
            }
            local => local,
        };
        self.tools.notice_app(text);
        let (games, heard, known) = (self.games.clone(), text.to_string(), local.is_some());
        let game = tokio::task::spawn_blocking(move || games.command(&heard, known)).await;
        match game {
            Ok(Some(reply)) => return self.play(reply),
            Ok(None) => {}
            Err(_) => return self.fail("vnitřní chyba"),
        }

        let reply_to_claude = self
            .claude_asked
            .take()
            .is_some_and(|at| at.elapsed() < REPLY_WINDOW);
        // „Zeptej se Clauda“ platí pro předchozí otázku, „zeptej se Clauda na…“ pro tuhle.
        let (text, forced) = match (&local, guard::for_claude(text)) {
            (Some(Local::AskClaude), _) => match self.history.last() {
                Some(last) => {
                    let question = last.question.clone();
                    self.doubt(&question);
                    (question, true)
                }
                None => return self.finish("Na co se ho mám zeptat?"),
            },
            (Some(_), _) => (text.to_string(), false),
            (None, Some(question)) => (question, true),
            (None, None) => (text.to_string(), false),
        };
        if let Some(local) = local
            && !forced
        {
            self.router.count(false);
            self.asked = text;
            return self.perform(local).await;
        }
        if self.last_exchange.elapsed() > FORGET_HISTORY {
            self.history.clear();
        }

        self.hud.source("");
        self.hud.set(State::Working, &format!("„{text}“"));
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        self.asked = text.clone();
        self.by_claude = false;
        self.acted = false;
        let recall = !forced && !reply_to_claude && db::is_recall(&text);
        let talk = Talk {
            history: self
                .history
                .iter()
                .map(|e| (e.question.clone(), e.answer.clone()))
                .collect(),
            facts: self.tools.memory.relevant(&text).unwrap_or_else(|e| {
                crate::problem!("paměť: {e:#}");
                Vec::new()
            }),
            examples: self.tools.learned.similar(&text),
            // Navázat na minulé dny se hodí jen na začátku povídání.
            topics: if self.history.is_empty() && guard::is_small_talk(&text) {
                self.tools.db.topics().unwrap_or_default()
            } else {
                Vec::new()
            },
            known: self.tools.knowledge.related(&text).unwrap_or_default(),
        };
        let untold: Vec<_> = self
            .history
            .iter()
            .filter(|e| !e.told_claude)
            .map(|e| (e.question.clone(), e.answer.clone()))
            .collect();
        let (router, tools, brain) = (
            self.router.clone(),
            Arc::clone(&self.tools),
            self.brain.clone(),
        );
        let game = self.games.playing();
        let over_limit = self.spending.is_over(self.store.get().limit_mesicne);
        self.turn = Some(tokio::spawn(async move {
            let why = if forced {
                "přál jste si to"
            } else if reply_to_claude && !lesson && !guard::is_command(&text) {
                "odpověď na jeho otázku"
            } else {
                let outcome = if recall {
                    let (tools, question) = (Arc::clone(&tools), text.clone());
                    let found = tokio::task::spawn_blocking(move || {
                        tools.db.recall(&question, Now::local())
                    });
                    match found.await {
                        Ok(Ok(Some(answer))) => {
                            let _ = events.send(Event::Local(Local::Say(answer)));
                            return Ok(());
                        }
                        Ok(Ok(None)) => {}
                        Ok(Err(e)) => crate::problem!("{e:#}"),
                        Err(e) => crate::problem!("{e}"),
                    }
                    // Místní model by si minulost vymyslel.
                    Err("potřebuje projít záznam")
                } else {
                    decide(&router, &tools, &text, &talk, &events).await
                };
                match outcome {
                    // Na Claudovu otázku smí místně jen jasný povel, ne odpověď.
                    Ok(done) if reply_to_claude && !matches!(done[..], [Event::Local(_), ..]) => {
                        "odpověď na jeho otázku"
                    }
                    Ok(done) => {
                        for event in done {
                            let _ = events.send(event);
                        }
                        return Ok(());
                    }
                    Err(why) => why,
                }
            };
            crate::note!("Předávám Claudovi: {why}");
            tools.db.record(db::HANDOFF, &format!("{why}: {text}"));
            let refusal = match brain {
                Some(_) if over_limit => Event::Refused {
                    shown: "měsíční limit útraty je vyčerpaný",
                    spoken: "Měsíční limit na Claude je vyčerpaný. Místní povely fungují dál.",
                },
                Some(brain) => {
                    let _ = events.send(Event::AskingClaude);
                    let mut brain = brain.lock().await;
                    brain.game = game;
                    brain.missed = untold;
                    return brain.ask(&text, &events).await;
                }
                None => Event::Refused {
                    shown: "na tohle potřebuji Claude",
                    spoken: "Na to potřebuji připojení ke Claudovi.",
                },
            };
            let _ = events.send(refusal);
            Ok(())
        }));
    }

    /// Ukáže výsledek herního povelu. Povedený stisk je vidět ve hře, tak o něm nemluví.
    fn play(&mut self, reply: Reply) {
        self.hud.source("hra");
        match reply {
            Reply::Pressed(name) => {
                crate::note!("Hra: {name}");
                self.tools.db.record("hra", &name);
                self.hud.set(State::Done, &name);
            }
            Reply::AlreadySet(text) => self.finish(&text),
            Reply::Confirm(name) => {
                self.ask(&format!("{name}, opravdu?"), None, false);
                self.hud.set(State::Confirm, &name);
                self.game_question = Some((name, Instant::now() + Reply::CONFIRM_WINDOW));
            }
            Reply::Cancelled => self.finish("Dobře, nechám to být."),
            Reply::Unsure(options) => {
                self.fail(&format!("Nevím jistě: {options}?"));
                self.speak(&format!("Nevím jistě. {options}?"));
            }
            Reply::Failed(problem) => {
                self.fail(&problem);
                self.speak(&problem);
            }
        }
    }

    /// Vyřídí větu na tomto počítači.
    async fn perform(&mut self, local: Local) {
        self.hud.source("místně");
        match local {
            Local::Silence => self.hud.set(State::Idle, ""),
            Local::AskClaude => {}
            Local::NewConversation => self.new_conversation().await,
            Local::PairPhone => self.pair_phone(),
            Local::LookBack => self.look_back_now(),
            Local::Anonymous(on) => self.anonymous(on).await,
            Local::Spending => {
                let spent = self.spending.sentence(self.store.get().limit_mesicne);
                self.finish(&spent);
            }
            Local::Say(answer) => self.finish(&answer),
            Local::Private { said, note } => {
                self.tools.db.record("Jarvis", &note);
                self.announce_as(&said, note);
            }
            Local::AskWhen { question, sentence } => {
                self.unfinished = Some((sentence, Instant::now()));
                self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
                // Podle otazníku se poslouchá i po domluvení.
                self.said = question.into();
                self.finish(question);
            }
            Local::Teach { .. } if self.store.is_anonymous() => self.finish(NOT_SAVED),
            Local::Teach { phrase, actions } => {
                let named = format!("„{phrase}“");
                let done = self.tools.learned.teach(&phrase, actions);
                let said = match done {
                    Ok(true) => format!("Dobře, povel {named} si pamatuji."),
                    Ok(false) => format!("{named} jako povel použít nejde."),
                    Err(e) => return self.fail(&format!("{e:#}")),
                };
                self.finish(&said);
            }
            Local::Do(action) => self.act(vec![action]),
            Local::All(actions) => self.act(actions),
        }
    }

    /// „Ne, myslel jsem Discord“ převede na celý povel a zapamatuje si, co se opravuje.
    fn corrected(&mut self, text: &str) -> Option<String> {
        let meant = learned::correction(text)?;
        let asked = if self.asked.is_empty() {
            let last = self.history.last()?;
            if self.last_exchange.elapsed() > REPLY_WINDOW {
                return None;
            }
            last.question.clone()
        } else {
            self.asked.clone()
        };
        let command = if guard::is_command(&meant) {
            meant
        } else {
            // Stejné sloveso, jen jiná aplikace. Špatně slyšené jméno se stane přezdívkou.
            let verb = asked.split_whitespace().find(|w| guard::is_command(w))?;
            if let Some(said) = local::said_app(&asked)
                && self.tools.find_app(&said).is_err()
                && let Ok(app) = self.tools.find_app(&meant)
                && let Err(e) = self.tools.learned.nickname(&said, &app.name)
            {
                crate::problem!("{e:#}");
            }
            format!("{verb} {meant}")
        };
        self.correcting = Some(asked);
        Some(command)
    }

    /// Místní odpověď uživatele nepřesvědčila, příště ji dá rovnou Claude.
    fn doubt(&self, question: &str) {
        if self.store.is_anonymous() {
            return;
        }
        let forgotten = self.tools.knowledge.forget(question);
        if self.store.get().uceni
            && let Err(e) = forgotten.and_then(|_| self.tools.learned.doubt(question))
        {
            crate::problem!("{e:#}");
        }
    }

    /// Provede akce, na rizikové se nejdřív jednou zeptá. Běží vedle hlavní smyčky, takže
    /// ani pomalý internet nebo zamrzlé okno nezdrží klávesu, časovač a „ticho“.
    fn act(&mut self, actions: Vec<Action>) {
        if let Some(asked) = self.correcting.take()
            && !learned::refers_back(&asked)
            && let Ok(true) = self.tools.learned.teach(&asked, actions.clone())
        {
            crate::note!("Naučil jsem se: {asked}");
        }
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        let tools = Arc::clone(&self.tools);
        self.turn = Some(tokio::spawn(async move {
            let (judge, judged) = (Arc::clone(&tools), actions.clone());
            let rules = tokio::task::spawn_blocking(move || {
                judged
                    .iter()
                    .map(|a| judge.rule(a, false))
                    .collect::<Vec<_>>()
            })
            .await?;
            let firm = rules.iter().any(|r| matches!(r, Rule::Firm(_)));
            let (mut questions, mut notes) = (Vec::new(), Vec::new());
            for (action, rule) in actions.iter().zip(rules) {
                if let Rule::Ask(question) | Rule::Firm(question) = rule {
                    notes.push(action.consent_note(&question));
                    questions.push(question);
                }
            }
            if !questions.is_empty() {
                let question = questions.join(" ");
                let commands: Vec<_> = actions.iter().filter_map(Action::command).collect();
                let detail = (!commands.is_empty()).then(|| commands.join("\n"));
                let (answer, reply) = oneshot::channel();
                let _ = events.send(Event::Confirm {
                    shown: question.clone(),
                    note: notes.join(" "),
                    question,
                    detail,
                    firm,
                    answer,
                });
                // Rizikovou akci provede, jen když uživatel po upozornění souhlasí.
                if !matches!(
                    tokio::time::timeout(CONFIRM_TIMEOUT, reply).await,
                    Ok(Ok(true))
                ) {
                    return Ok(());
                }
            }
            let private = actions.iter().any(Action::is_on_screen);
            let done = tokio::task::spawn_blocking(move || {
                let mut said = Vec::new();
                for action in &actions {
                    match tools.run(action) {
                        Ok(answer) => said.push(answer),
                        // Další akce by mohly na nepovedené stavět.
                        Err(e) => return (said, Some(format!("{e:#}"))),
                    }
                }
                (said, None)
            });
            let (said, problem) = done.await?;
            let _ = events.send(Event::Finished(brain::Outcome {
                said: said.join(" "),
                problem,
                private,
            }));
            Ok(())
        }));
    }

    /// Oznámí výsledek akcí. Zápis udělaly už nástroje.
    fn report(&mut self, done: brain::Outcome) {
        match done.problem {
            // Obsah okna uživatel Claudovi ukázat nedovolil.
            None if done.private => {
                self.announce_as(&done.said, "(pracoval jsem v okně uživatele)".into());
            }
            None => self.announce(&done.said),
            Some(problem) => {
                self.fail(&problem);
                self.speak(&format!("{} To se bohužel nepovedlo.", done.said));
            }
        }
    }

    /// QR kód je na obrazovce počítače, takže další telefon přidá jen ten, kdo je u ní.
    fn pair_phone(&mut self) {
        let shown = match &self.show_code {
            _ if self.phone.is_some() => return self.finish("Nový telefon spárujete u počítače."),
            Some(show) => show(),
            None => Err(anyhow::anyhow!("spojení s telefonem tu nefunguje")),
        };
        match shown {
            Ok(()) => self.finish("Kód je na obrazovce. Načtěte ho aplikací Jarvis v telefonu."),
            Err(e) => {
                self.fail(&format!("{e:#}"));
                self.speak("Kód se nepodařilo ukázat.");
            }
        }
    }

    async fn new_conversation(&mut self) {
        self.cancel_turn().await;
        self.forget_conversation().await;
        self.finish("Začínáme znovu.");
    }

    async fn forget_conversation(&mut self) {
        if let Some(brain) = &self.brain {
            brain.lock().await.reset();
        }
        self.history.clear();
        self.claude_asked = None;
        self.unfinished = None;
        self.correcting = None;
    }

    /// V anonymním režimu se nic nezapisuje ani neučí. S jeho koncem zmizí i rozhovor
    /// z paměti, aby se obsah nedostal do záznamu oklikou přes další otázky.
    async fn anonymous(&mut self, on: bool) {
        if on == self.store.is_anonymous() {
            let state = if on { "zapnutý" } else { "vypnutý" };
            return self.finish(&format!("Anonymní režim už je {state}."));
        }
        self.cancel_turn().await;
        if on {
            self.store.set_anonymous(true);
            self.feed.hide_from_now();
            self.finish(
                "Anonymní režim je zapnutý. Co řeknete, si neuložím. \
                 Těžší otázky dál posílám Claudovi.",
            );
        } else {
            self.forget_conversation().await;
            self.tools.forget_last_app();
            self.store.set_anonymous(false);
            self.feed.forget_hidden();
            self.finish("Anonymní režim je vypnutý. Co v něm zaznělo, jsem zapomněl.");
        }
    }

    /// Odpoví tam, odkud přišel povel.
    fn speak(&self, text: &str) {
        match &self.phone {
            Some(phone) => phone.say(text),
            None => self.speak_here(text),
        }
    }

    fn speak_here(&self, text: &str) {
        if let Some(speaker) = &self.speaker {
            speaker.say(text);
        }
    }

    fn ask(&self, question: &str, detail: Option<&str>, firm: bool) {
        println!("Jarvis: {question}");
        self.feed.answer(question, self.by_claude, false);
        match &self.phone {
            Some(phone) => phone.ask(question, detail, firm),
            None => {
                self.feed.ask(question, detail, firm);
                self.speak_here(question);
            }
        }
    }

    fn say(&self, text: &str) {
        println!("Jarvis: {text}");
        self.feed.answer(text, self.by_claude, false);
        self.speak(text);
    }

    fn finish(&mut self, text: &str) {
        self.tools.db.record("Jarvis", text);
        self.announce(text);
    }

    fn announce(&mut self, text: &str) {
        self.announce_as(text, text.into());
    }

    fn announce_as(&mut self, text: &str, remembered: String) {
        // I místní povel patří do rozhovoru, další věta na něj může navazovat.
        if !self.asked.is_empty() {
            self.remember(remembered, false);
        }
        self.say(text);
        self.hud.set(State::Done, text);
    }

    fn remember(&mut self, answer: String, told_claude: bool) {
        self.history.push(Exchange {
            question: std::mem::take(&mut self.asked),
            answer,
            told_claude,
        });
        self.history
            .drain(..self.history.len().saturating_sub(HISTORY));
        self.last_exchange = Instant::now();
    }

    fn fail(&self, text: &str) {
        println!("! {text}");
        self.feed.push(Kind::Problem, text);
        self.tools.db.record("chyba", text);
        self.hud.set(State::Error, text);
    }
}

/// Souhlas s tím, na co se Jarvis zeptal. Každé slovo věty musí patřit k souhlasu,
/// „ano, ale nejdřív…“ jím není.
fn is_consent(text: &str) -> bool {
    let words = normalize(text);
    let agrees = |w: &str| {
        w == "ano"
            || ["potvrz", "potvrd", "udelej", "proved"]
                .iter()
                .any(|p| w.starts_with(p))
    };
    // „Zavři ho“ na otázku „Mám ukončit Discord?“
    let repeats = matches!(
        words.iter().map(String::as_str).collect::<Vec<_>>()[..],
        ["zavri" | "ukonci" | "spust", "ho" | "ji" | "jej" | "to"]
    );
    let polite = [
        "jarvisi",
        "jarvis",
        "jo",
        "jasne",
        "prosim",
        "to",
        "tak",
        "muzes",
        "samozrejme",
    ];
    repeats
        || (words.iter().any(|w| agrees(w))
            && words
                .iter()
                .all(|w| agrees(w) || polite.contains(&w.as_str())))
}

/// Souhlas, který v řeči nepadne omylem.
fn is_firm_consent(text: &str) -> bool {
    normalize(text).iter().any(|w| {
        ["potvr", "udelej", "proved"]
            .iter()
            .any(|p| w.starts_with(p))
    })
}

/// Zkusí větu vyřídit na tomto počítači. Chyba je důvod, proč ji má dostat Claude.
async fn decide(
    router: &Router,
    tools: &Arc<Tools>,
    text: &str,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let said = text;
    let czech = crate::mixed::to_czech(said);
    let text = czech.as_deref().unwrap_or(said);
    if guard::is_refusal(text) {
        let nothing = Local::Say("Dobře, nechám to být.".into());
        return Ok(vec![Event::Local(nothing)]);
    }
    match terminal::said(text) {
        Some(Said::Look) => return on_picture(router, tools, text, None).await,
        Some(Said::Prepare) => return Err("příkaz pro terminál připraví Claude"),
        _ => {}
    }
    if let Some(to) = sight::inside(text) {
        let device = Arc::clone(tools);
        let (page, steps) = (to.page.is_some(), to.steps);
        let went = tokio::task::spawn_blocking(move || device.go_inside(&to)).await;
        match went.unwrap_or(None) {
            Some(Ok(true)) if steps => return steps::work(router, tools, text, events).await,
            Some(Ok(true)) => {
                return on_picture(router, tools, text, Some(sight::Source::Window)).await;
            }
            Some(_) if page => return Err("stránka není otevřená, najde ji Claude"),
            Some(Err(e)) => {
                return Ok(vec![Event::Local(Local::Say(format!("Nejde to: {e:#}.")))]);
            }
            _ => {}
        }
    }
    if let Some(source) = sight::wanted(text) {
        return on_picture(router, tools, text, Some(source)).await;
    }
    if let Some(job) = clipboard::job(text, talk.history.is_empty()) {
        return on_text(router, tools, text, job).await;
    }
    if steps::is_for(text) {
        return steps::work(router, tools, text, events).await;
    }
    if let Some((phrase, rest)) = learned::lesson(text) {
        return teach(router, tools, talk, phrase, &rest).await;
    }
    let parts = guard::split(text).or_else(|| local::both_apps(text, tools));
    if let Some(parts) = parts {
        // Provede se obojí, nebo nic.
        let mut actions = Vec::new();
        for part in &parts {
            let local = match local::find(part, tools) {
                Some(local) => local,
                None => match router.decide(part, talk).await {
                    Verdict::Act(local) => local,
                    _ => return Err("víc úkolů najednou"),
                },
            };
            if !is_doable(&local, Arc::clone(tools)).await {
                return Err("aplikaci v nabídce Start nevidím");
            }
            match local {
                Local::Do(action) => actions.push(action),
                _ => return Err("víc úkolů najednou"),
            }
        }
        return Ok(vec![Event::Local(Local::All(actions))]);
    }
    if let Some(answer) = tools.knowledge.answer(text).unwrap_or(None) {
        let mut events = vec![Event::AnsweringLocally];
        events.extend(sentences(&answer).into_iter().map(Event::Sentence));
        return Ok(events);
    }
    match tools.learned.find(said) {
        Some(Known::Do(actions)) => return Ok(vec![Event::Local(Local::All(actions))]),
        Some(Known::AskClaude) => return Err("minule jsem se v tom spletl"),
        None => {}
    }
    match router.decide(text, talk).await {
        Verdict::Act(local) if is_doable(&local, Arc::clone(tools)).await => {
            Ok(vec![Event::Local(local)])
        }
        Verdict::Act(_) => Err("aplikaci v nabídce Start nevidím"),
        Verdict::Answer(answer) => {
            let mut events = vec![Event::AnsweringLocally];
            events.extend(sentences(&answer).into_iter().map(Event::Sentence));
            Ok(events)
        }
        Verdict::Claude(why) => Err(why),
    }
}

/// „Co vidíš?“, „co je na tom obrázku?“, bez `source` „co je v terminálu?“ Obsah počítač
/// neopustí, dokud stačí místní model.
async fn on_picture(
    router: &Router,
    tools: &Arc<Tools>,
    asked: &str,
    source: Option<sight::Source>,
) -> Result<Vec<Event>, &'static str> {
    let answer = |said: String, note: &str| {
        let note = format!("({note})");
        Ok(vec![Event::Local(Local::Private { said, note })])
    };
    let device = Arc::clone(tools);
    let is_file = matches!(source, Some(sight::Source::File(_)));
    let (picture, page) = match tokio::task::spawn_blocking(move || match source {
        Some(source) => device.picture(&source),
        None => Ok((None, device.terminal_text()?)),
    })
    .await
    {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => return answer(format!("Nejde to: {e:#}."), "obrázek se nepodařilo získat"),
        Err(_) => return Err("obrázek se nepodařilo získat"),
    };
    let question = sight::question(asked);
    match router.see(picture.as_ref(), &page, &question).await {
        Some(said) => answer(said, "řekl jsem, co je vidět na obrázku"),
        // Soubory z disku Claude nedostává, schránku po svolení ano.
        None if is_file => answer(
            "Obrázek jsem našel, ale nepoznám, co na něm je. Když ho zkopírujete do schránky, \
             můžu ho ukázat Claudovi."
                .into(),
            "obrázek jsem nepoznal",
        ),
        None => Err("místní model to z obrázku nepoznal"),
    }
}

/// „Přelož text ve schránce do angličtiny“
async fn on_text(
    router: &Router,
    tools: &Arc<Tools>,
    order: &str,
    job: Job,
) -> Result<Vec<Event>, &'static str> {
    let answer = |said: String, note: &str| {
        let note = format!("({note})");
        Ok(vec![Event::Local(Local::Private { said, note })])
    };
    let device = Arc::clone(tools);
    let copied = tokio::task::spawn_blocking(move || device.copied(job.selection));
    let text = match copied.await {
        Ok(Ok(text)) if text.trim().is_empty() => {
            return answer(
                "Ve schránce není žádný text.".into(),
                "schránka byla prázdná",
            );
        }
        Ok(Ok(text)) => text,
        Ok(Err(e)) => {
            return answer(
                format!("Nejde to: {e:#}."),
                "schránku se nepodařilo přečíst",
            );
        }
        Err(_) => return Err("schránku se nepodařilo přečíst"),
    };
    let length = text.chars().count();
    if job.outcome == Outcome::Read {
        let mut said: String = text.chars().take(job.limit()).collect();
        if length > job.limit() {
            said += "… Dál už je to dlouhé.";
        }
        return answer(said, "přečetl jsem nahlas text ze schránky");
    }
    if length > job.limit() {
        return Err("text ve schránce je na místní model dlouhý");
    }
    let Some(done) = router.rework(order, &text).await else {
        return Err("místní model text nezpracoval");
    };
    if job.outcome == Outcome::Say {
        return answer(done, "řekl jsem, co je v textu ze schránky");
    }
    let (device, copy) = (Arc::clone(tools), done.clone());
    match tokio::task::spawn_blocking(move || device.copy(&copy)).await {
        Ok(Ok(())) => {}
        _ => return Err("výsledek se nepodařilo dát do schránky"),
    }
    let said = if done.chars().count() <= 150 {
        format!("{done} Máte to ve schránce.")
    } else {
        "Hotovo, výsledek máte ve schránce.".into()
    };
    answer(said, "upravil jsem text ve schránce")
}

/// „Když řeknu pracovní režim, otevři Outlook a ztlum zvuk“
async fn teach(
    router: &Router,
    tools: &Arc<Tools>,
    talk: &Talk,
    phrase: String,
    rest: &str,
) -> Result<Vec<Event>, &'static str> {
    let say = |text: String| Ok(vec![Event::Local(Local::Say(text))]);
    if let Some(name) = learned::meaning(rest) {
        return match tools.find_app(&name) {
            Ok(app) if tools.learned.nickname(&phrase, &app.name).is_ok() => {
                say(format!("Dobře, „{phrase}“ je {}.", app.name))
            }
            _ => say(format!("Aplikaci „{name}“ v nabídce Start nevidím.")),
        };
    }
    let mut actions = Vec::new();
    for order in learned::orders(rest) {
        let local = match local::find(&order, tools) {
            Some(local) => Some(local),
            None => match router.decide(&order, talk).await {
                Verdict::Act(local) if is_doable(&local, Arc::clone(tools)).await => Some(local),
                _ => None,
            },
        };
        match local {
            Some(Local::Do(action)) if action.is_repeatable() => actions.push(action),
            _ => return say(format!("Krok „{order}“ do povelu dát neumím.")),
        }
    }
    Ok(vec![Event::Local(Local::Teach { phrase, actions })])
}

/// Aplikaci, kterou nabídka Start nezná, zkusí pochopit Claude („fotošop“ je Photoshop).
async fn is_doable(local: &Local, tools: Arc<Tools>) -> bool {
    let (name, close) = match local {
        Local::Do(Action::OpenApp(name)) => (name.clone(), false),
        Local::Do(Action::CloseApp(name) | Action::CloseAnd { app: name, .. }) => {
            (name.clone(), true)
        }
        _ => return true,
    };
    let known = move || match close {
        true => tools.closable(&name).is_some(),
        false => tools.find_app(&name).is_ok(),
    };
    tokio::task::spawn_blocking(known).await.unwrap_or(false)
}

fn nothing() -> mpsc::UnboundedReceiver<Event> {
    mpsc::unbounded_channel().1
}

/// Řádky ze standardního vstupu.
pub fn read_lines(tx: mpsc::UnboundedSender<Input>) {
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = tx.send(Input::Line(line));
        }
        let _ = tx.send(Input::End);
    });
}

/// Hlas přes Hex, dokud uživatel drží klávesu.
pub fn read_voice(hex: Hex, store: Store, ear: Ear, tx: mpsc::UnboundedSender<Input>) {
    let (hex_too, store_too, ear_too, tx_too) =
        (hex.clone(), store.clone(), ear.clone(), tx.clone());
    thread::spawn(move || {
        wake::listen(&hex_too, &store_too, &ear_too, |v| {
            tx_too.send(Input::Voice(v)).is_ok()
        });
    });
    let store_key = store.clone();
    let key = move || PushToTalk::new(parse_key(&store_key.get().klavesa).ok()?).ok();
    thread::spawn(move || {
        listen(
            &hex,
            key,
            || store.is_anonymous(),
            |v| {
                match v {
                    Voice::KeyDown => ear.key(true),
                    Voice::Transcribing | Voice::Called => {}
                    _ => ear.key(false),
                }
                tx.send(Input::Voice(v)).is_ok()
            },
        );
    });
}

/// Celá místní cesta věty s opravdovým modelem, ale s náhradním počítačem.
#[cfg(test)]
mod understanding {
    use super::*;
    use crate::{apps::App, settings::Store, tools::tests::fake_tools};

    const APPS: &str = "Spotify,Google Chrome,Brave,Discord,Visual Studio Code,Visual Studio 2022,\
        Steam,Microsoft Teams,Outlook,Word,Excel,PowerPoint,OneNote,OBS Studio,Notepad,Notepad++,\
        File Explorer,Task Manager,Settings,Calculator,Snipping Tool,Microsoft Edge,WhatsApp,Slack,\
        GitHub Desktop,Docker Desktop,Postman,Figma,Blender,VLC media player,Terminal,\
        Epic Games Launcher,Battle.net,NVIDIA App,Microsoft To Do,Photos,Paint,Zoom Workplace,\
        7-Zip File Manager,Power BI Desktop,Adobe Acrobat,Control Panel,Command Prompt,Clock";

    async fn path(router: &Router, tools: &Arc<Tools>, text: &str) -> String {
        if guard::is_refusal(text) {
            return "nic".into();
        }
        let shown = |local: &Local| {
            let mut out = format!("{local:?}");
            // Rozhoduje aplikace, která se opravdu otevře, ne jak ji pojmenoval model.
            let name = match local {
                Local::Do(Action::OpenApp(name) | Action::CloseApp(name)) => Some(name),
                Local::Do(Action::Window { app, .. }) => app.as_ref(),
                _ => None,
            };
            if let Some(name) = name
                && let Ok(app) = tools.find_app(name)
            {
                out = out.replace(&format!("{name:?}"), &format!("{:?}", app.name));
            }
            out
        };
        if let Some(local) = local::find(text, tools) {
            return format!("pevně {}", shown(&local));
        }
        let czech = crate::mixed::to_czech(text);
        let text = czech.as_deref().unwrap_or(text);
        if sight::inside(text).is_some() || sight::wanted(text).is_some() {
            return "pohled".into();
        }
        if clipboard::job(text, true).is_some() {
            return "schranka".into();
        }
        if steps::is_for(text) {
            return "krok".into();
        }
        let events = mpsc::unbounded_channel().0;
        match decide(router, tools, text, &Talk::default(), &events).await {
            Err(why) => format!("claude: {why}"),
            Ok(events) => match events.first() {
                Some(Event::Local(local)) => shown(local),
                _ => {
                    let said = events.iter().filter_map(|e| match e {
                        Event::Sentence(s) => Some(s.as_str()),
                        _ => None,
                    });
                    format!("odpoved {}", said.collect::<Vec<_>>().join(" "))
                }
            },
        }
    }

    /// Věty ze souboru JARVIS_VETY (věta, co má vyjít, původní věta), model z JARVIS_DATA.
    #[tokio::test]
    #[ignore = "potřebuje místní model"]
    async fn speech_is_understood() {
        let env = |name| std::env::var(name).unwrap();
        let data = std::path::PathBuf::from(env("JARVIS_DATA"));
        let router = Router::new(Store::open(&data.join("nastaveni.toml")).unwrap(), || false);
        let (tools, _) = fake_tools("cestina");
        let apps = APPS.split(',').map(|n| App {
            name: n.trim().into(),
            id: n.trim().into(),
        });
        let tools = Arc::new(tools.with_apps(apps.collect()));
        // Načtení modelu se do vět nepočítá.
        while !matches!(
            router.decide("ahoj", &Talk::default()).await,
            Verdict::Answer(_)
        ) {}
        let (mut good, mut all) = ([0, 0], [0, 0]);
        for line in std::fs::read_to_string(env("JARVIS_VETY")).unwrap().lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let start = Instant::now();
            let got = path(&router, &tools, parts[0]).await;
            let right = parts[1].split('|').any(|want| got.contains(want));
            let heard = usize::from(parts[0] != parts[2]);
            good[heard] += usize::from(right);
            all[heard] += 1;
            println!(
                "{} {:.1} s | {} -> {got}{}",
                if right { "  " } else { "X " },
                start.elapsed().as_secs_f32(),
                parts[0],
                if right {
                    String::new()
                } else {
                    format!("  (chci {})", parts[1])
                }
            );
        }
        println!(
            "CELKEM napsané {}/{}, přepisy řeči {}/{}",
            good[0], all[0], good[1], all[1]
        );
        router.stop();
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;
    use crate::{router::tests::fake_talker, settings::Store, tools::tests::fake_tools};

    #[tokio::test]
    async fn text_is_reworked_by_the_local_model() {
        let (tools, fake) = fake_tools("schranka");
        let tools = Arc::new(tools);
        *fake.2.lock().unwrap() = "Dobry den, posilam fakturu.".into();
        let router = Router::connected(
            Store::in_memory(),
            fake_talker("", "Dobrý den, posílám fakturu."),
        );
        let events = mpsc::unbounded_channel().0;
        let run = async |text: &str| decide(&router, &tools, text, &Talk::default(), &events).await;
        let done = run("oprav text ve schránce").await.unwrap();
        assert!(
            matches!(&done[..], [Event::Local(Local::Private { said, note })]
                if said.contains("posílám") && !note.contains("fakturu"))
        );
        assert_eq!(*fake.2.lock().unwrap(), "Dobrý den, posílám fakturu.");
        *fake.2.lock().unwrap() = "a".repeat(9000);
        assert!(run("shrň schránku").await.is_err());
    }
}

#[cfg(test)]
mod tests {
    use anthropic::{
        transport::mock::MockHttpClient,
        types::beta::messages::{BetaMessage, BetaToolUseBlockParam},
    };
    use serde_json::json;

    use super::*;
    use crate::phone::tests::fake_phone;
    use crate::{
        games::tests::{Log, fake_games},
        router::tests::fake_model,
        tools::tests::{Fake, fake_tools},
    };

    struct Setup {
        api: MockHttpClient,
        fake: Fake,
        tools: Arc<Tools>,
        hud: Hud,
        spending: Spending,
        front: Log,
        pressed: Log,
        input: mpsc::UnboundedSender<Input>,
        ear: Ear,
        feed: Feed,
        running: JoinHandle<Result<()>>,
    }

    fn start(name: &str) -> Setup {
        start_with(name, None)
    }

    /// `model` je pevná odpověď místního modelu.
    fn start_with(name: &str, model: Option<&str>) -> Setup {
        let api = MockHttpClient::new();
        let (tools, fake) = fake_tools(name);
        let tools = Arc::new(tools);
        let (store, spending) = (tools.db.store(), Spending::in_memory());
        let router = match model {
            Some(answer) => Router::connected(store.clone(), fake_model(answer)),
            None => Router::new(store.clone(), || false),
        };
        let brain = Brain::new(
            api.client(),
            store.clone(),
            spending.clone(),
            Arc::clone(&tools),
        );
        let hud = Hud::off();
        let (games, front, pressed) = fake_games(name, store.clone());
        front.lock().unwrap().push("explorer.exe".into());
        let (input, inputs) = mpsc::unbounded_channel();
        let assistant = Assistant::new(
            Arc::clone(&tools),
            Some(brain),
            None,
            hud.clone(),
            store,
            spending.clone(),
            router,
            games,
        );
        Setup {
            api,
            fake,
            tools,
            hud,
            spending,
            front,
            pressed,
            input,
            ear: assistant.ear.clone(),
            feed: assistant.feed.clone(),
            running: tokio::spawn(assistant.run(inputs)),
        }
    }

    impl Setup {
        fn phone(&self, line: &Line, order: Order) {
            let _ = self.input.send(Input::Phone(line.clone(), order));
        }

        fn say(&self, text: &str) {
            let _ = self.input.send(Input::Voice(Voice::KeyDown));
            let _ = self.input.send(Input::Voice(Voice::Text(text.into())));
        }

        async fn wait_for(&self, state: State) {
            for _ in 0..200 {
                if self.hud.state() == state {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("čekal jsem {state:?}, je {:?}", self.hud.state());
        }

        async fn wait_for_state_text(&self, state: State, part: &str) {
            for _ in 0..200 {
                if self.hud.state() == state && self.hud.text().contains(part) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("čekal jsem {state:?} „{part}“, je „{}“", self.hud.text());
        }

        /// Text na ukazateli v jakémkoli stavu, i u otázky a chyby.
        async fn wait_for_shown(&self, text: &str) {
            for _ in 0..150 {
                if self.hud.text().contains(text) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("čekal jsem „{text}“, je „{}“", self.hud.text());
        }

        async fn wait_for_text(&self, part: &str) {
            for _ in 0..200 {
                if self.hud.state() == State::Done && self.hud.text().contains(part) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("čekal jsem „{part}“, je „{}“", self.hud.text());
        }

        async fn end(self) {
            let _ = self.input.send(Input::End);
            self.running.await.unwrap().unwrap();
        }
    }

    /// Uživatel mluví dál, zatímco Jarvis přemýšlí nebo už odpovídá.
    #[tokio::test]
    async fn interrupted_question_is_completed() {
        let (tools, _) = fake_tools("dokonceni");
        let store = tools.db.store();
        let (games, ..) = fake_games("dokonceni", store.clone());
        let mut a = Assistant::new(
            Arc::new(tools),
            None,
            None,
            Hud::off(),
            store.clone(),
            Spending::in_memory(),
            Router::new(store, || false),
            games,
        );
        let whole = "Jak se vaří guláš pro deset lidí";
        for (said, acted, text, follows, expected) in [
            ("", false, "Pro deset lidí", true, whole),
            (
                "Osmahněte cibuli.",
                false,
                "Kolik je hodin?",
                true,
                "Kolik je hodin?",
            ),
            (
                "Osmahněte cibuli.",
                false,
                "A bez masa",
                true,
                "Jak se vaří guláš a bez masa",
            ),
            // Co se už stalo, se nesmí zopakovat.
            ("", true, "A bez masa", true, "A bez masa"),
            // S oslovením, povelem nebo opravou začíná nová věta.
            ("", false, "Pro deset lidí", false, "Pro deset lidí"),
            ("", false, "Zesil hudbu", true, "Zesil hudbu"),
            (
                "",
                false,
                "Ne, jak se vaří svíčková?",
                true,
                "Ne, jak se vaří svíčková?",
            ),
        ] {
            a.turn = Some(tokio::spawn(std::future::pending()));
            (a.asked, a.said, a.acted) = ("Jak se vaří guláš".into(), said.into(), acted);
            a.interrupt().await;
            assert!(a.turn.is_none());
            let heard = a.continued(text.into(), follows);
            assert_eq!(heard.as_deref(), Some(expected), "{said} {acted} {text}");
        }
        let last = a.history.last().unwrap();
        assert!(
            last.answer
                .contains("Osmahněte cibuli. (uživatel mě přerušil)")
        );

        // „Počkej“ jen umlčí a myšlenka může pokračovat.
        a.turn = Some(tokio::spawn(std::future::pending()));
        (a.asked, a.said, a.acted) = ("Jak se vaří guláš".into(), String::new(), false);
        a.interrupt().await;
        assert_eq!(a.continued("Počkej, moment.".into(), true), None);
        a.interrupt().await;
        assert_eq!(
            a.continued("pro deset lidí".into(), true).as_deref(),
            Some(whole)
        );
        assert_eq!(a.continued("stop".into(), true), Some("stop".into()));
    }

    fn forget() -> BetaMessage {
        BetaMessage::mock([BetaToolUseBlockParam::builder()
            .id("toolu_1")
            .name("forget")
            .input(json!({"fact": "Pes je Rex"}))
            .build()])
    }

    #[tokio::test]
    async fn answer_is_shown_even_without_voice() {
        let s = start("hud-odpoved");
        s.api.push_message_stream(BetaMessage::mock("Dobrý večer."));
        s.say("jaké jsou dnes zprávy");
        s.wait_for(State::Done).await;
        assert_eq!(s.hud.text(), "Dobrý večer.");
        s.end().await;
    }

    #[tokio::test]
    async fn local_command_does_not_need_the_model() {
        let s = start("mistni");
        s.say("otevři spotify");
        s.wait_for(State::Done).await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["app Spotify"]);
        s.end().await;
    }

    #[tokio::test]
    async fn only_a_spoken_yes_is_consent() {
        for (reply, remaining) in [("ne", 1), ("ano", 0)] {
            let s = start("souhlas");
            let _ = s.tools.memory.remember("Pes je Rex", &[]);
            s.api.push_message_stream(forget());
            s.api
                .push_message_stream(BetaMessage::mock("Jak si přejete."));
            s.say("zapomeň na psa");
            s.wait_for(State::Confirm).await;
            // Pouhý stisk klávesy ani ticho otázku nezruší ani nepotvrdí.
            let _ = s.input.send(Input::Voice(Voice::KeyDown));
            let _ = s.input.send(Input::Voice(Voice::Silence));
            s.wait_for(State::Confirm).await;
            assert_eq!(s.tools.memory.facts().unwrap().len(), 1);
            s.say(reply);
            s.wait_for(State::Done).await;
            assert_eq!(s.tools.memory.facts().unwrap().len(), remaining, "{reply}");
            s.end().await;
        }
    }

    /// Počká na zprávu daného druhu.
    async fn told(
        events: &mut tokio::sync::broadcast::Receiver<Option<serde_json::Value>>,
        kind: &str,
    ) -> serde_json::Value {
        let wait = async {
            loop {
                if let Some(message) = events.recv().await.unwrap()
                    && message["typ"] == kind
                {
                    return message;
                }
            }
        };
        let told = tokio::time::timeout(Duration::from_secs(3), wait).await;
        told.unwrap_or_else(|_| panic!("telefon nedostal „{kind}“"))
    }

    #[tokio::test]
    async fn phone_asks_and_gets_the_answer() {
        let s = start("telefon");
        let (line, mut events) = fake_phone("a");
        s.phone(&line, Order::Text("kolik je hodin".into()));
        assert_eq!(told(&mut events, "vy").await["text"], "kolik je hodin");
        let answer = told(&mut events, "jarvis").await;
        assert!(answer["text"].as_str().unwrap().starts_with("Je "));
        // Co se řekne u počítače, telefon nedostane.
        s.say("kolikátého je dnes");
        s.wait_for_text("Dnes je").await;
        while let Ok(message) = events.try_recv() {
            assert_ne!(message.unwrap()["typ"], "jarvis");
        }
        s.end().await;
    }

    #[tokio::test]
    async fn consent_counts_only_where_the_question_was_asked() {
        let opened = |s: &Setup| !s.fake.0.lock().unwrap().is_empty();
        let ask = "otevři registry editor";
        let (line, mut events) = fake_phone("a");
        let (other, mut others) = fake_phone("b");

        // Otázku u počítače telefon nepotvrdí, ani když ji pak zopakuje mikrofon.
        let s = start("svoleni-pocitac");
        s.say(ask);
        s.wait_for(State::Confirm).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(s.ear.is_expecting());
        s.phone(&line, Order::Text("ano".into()));
        told(&mut events, "vy").await;
        s.say("ano");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!opened(&s));
        s.end().await;

        // Otázku na telefonu nepotvrdí počítač, jiný telefon ani tlačítko staré otázky.
        let s = start("svoleni-telefon");
        s.phone(&line, Order::Text(ask.into()));
        let id = told(&mut events, "otazka").await["id"].as_u64().unwrap();
        // Řeč v místnosti u počítače otázku na telefonu nezruší.
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(!s.ear.is_expecting());
        let press = |question, yes| Order::Answer { question, yes };
        s.phone(&other, press(id, true));
        told(&mut others, "jarvis").await;
        s.phone(&line, press(id - 1, true));
        told(&mut events, "jarvis").await;
        assert!(!opened(&s));
        s.say("ano");
        assert_eq!(told(&mut events, "vyrizeno").await["id"], id);
        s.phone(&line, press(id, true));
        told(&mut events, "jarvis").await;
        assert!(!opened(&s));

        // Správné tlačítko ano.
        s.phone(&line, Order::Text(ask.into()));
        let id = told(&mut events, "otazka").await["id"].as_u64().unwrap();
        s.phone(&line, press(id, true));
        told(&mut events, "jarvis").await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["app Registry Editor"]);
        s.end().await;
    }

    #[tokio::test]
    async fn another_request_replaces_an_unanswered_question() {
        let s = start("jiny-dotaz");
        s.tools.memory.remember("Pes je Rex", &[]).unwrap();
        s.api.push_message_stream(forget());
        s.say("zapomeň na psa");
        s.wait_for(State::Confirm).await;
        s.api
            .push_message_stream(BetaMessage::mock("Nic zvláštního."));
        s.say("jaké jsou dnes zprávy");
        s.wait_for(State::Done).await;
        assert_eq!(s.hud.text(), "Nic zvláštního.");
        assert_eq!(s.tools.memory.facts().unwrap().len(), 1);
        s.end().await;
    }

    #[tokio::test]
    async fn over_the_limit_only_local_commands_work() {
        let s = start("limit");
        s.spending.add(100.0);
        s.say("vyprávěj mi vtip");
        s.wait_for(State::Error).await;
        assert!(s.hud.text().contains("limit"));
        assert!(s.api.requests().is_empty());
        s.say("kolik jsem utratil");
        s.wait_for(State::Done).await;
        assert!(s.hud.text().contains("100,00"));
        s.end().await;
    }

    #[tokio::test]
    async fn loosely_named_button_is_found_by_the_model() {
        let s = start_with("klik-smysl", Some(r#"{"krok":"klikni","cislo":4}"#));
        *s.fake.1.lock().unwrap() = crate::screen::sample();
        s.say("klikni na košík");
        s.wait_for(State::Done).await;
        s.say("klikni na nákupní vozík");
        for _ in 0..200 {
            if s.fake.0.lock().unwrap().len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let clicks = s.fake.0.lock().unwrap().clone();
        assert_eq!(clicks, ["click Přidat do košíku", "click Přidat do košíku"]);
        s.end().await;
    }

    #[tokio::test]
    async fn local_model_acts_without_claude() {
        let s = start_with("model-akce", Some(r#"{"akce":"hlasitost_dolu"}"#));
        s.say("bolí mě z toho uši");
        s.wait_for(State::Done).await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["volume Down"]);
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn claude_gets_what_the_local_model_cannot_do() {
        for (name, model, text) in [
            (
                "model-claude",
                r#"{"akce":"claude"}"#,
                "kdo byl Karel čtvrtý",
            ),
            (
                "model-neznama",
                r#"{"akce":"otevri","text":"blender"}"#,
                "ukaž mi blender",
            ),
            (
                "model-podminka",
                r#"{"akce":"hlasitost_nahoru"}"#,
                "jestli to hraje moc nahlas tak to zesil",
            ),
        ] {
            let s = start_with(name, Some(model));
            s.api.push_message_stream(BetaMessage::mock("Rozumím."));
            s.say(text);
            s.wait_for(State::Done).await;
            assert_eq!(s.hud.text(), "Rozumím.", "{name}");
            assert!(s.fake.0.lock().unwrap().is_empty(), "{name}");
            s.end().await;
        }
    }

    #[tokio::test]
    async fn answer_to_claudes_question_skips_the_local_model() {
        let s = start_with("model-odpoved", Some(r#"{"akce":"hlasitost_nahoru"}"#));
        s.api
            .push_message_stream(BetaMessage::mock("Chcete to nahlas, nebo potichu?"));
        // Podmínku pojistka pošle rovnou Claudovi.
        s.say("jestli to hraje moc nahlas tak to zesil");
        s.wait_for(State::Done).await;
        s.api.push_message_stream(BetaMessage::mock("Dobře."));
        s.say("radši trochu nahlas");
        for _ in 0..200 {
            if s.hud.text() == "Dobře." {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(s.api.requests().len(), 2);
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn risky_app_opens_only_after_yes() {
        let model = r#"{"akce":"otevri","text":"registry editor"}"#;
        for (name, reply, opened) in [
            ("riziko-ne", "ne", false),
            ("riziko-jine", "kolik je hodin", false),
            ("riziko-ok", "jo jasně", false),
            ("riziko-ano", "ano", true),
        ] {
            let s = start_with(name, Some(model));
            s.say("pusť mi ten registr");
            s.wait_for(State::Confirm).await;
            assert!(
                s.hud.text().contains("poškodit Windows"),
                "{}",
                s.hud.text()
            );
            assert!(s.fake.0.lock().unwrap().is_empty());
            // Další věta modelu nesmí souhlas nahradit, i kdyby vybral totéž.
            s.say(reply);
            tokio::time::sleep(Duration::from_millis(300)).await;
            let done = s.fake.0.lock().unwrap().clone();
            assert_eq!(done == ["app Registry Editor"], opened, "{name}: {done:?}");
            s.say("ne");
            s.end().await;
        }
    }

    #[tokio::test]
    async fn fixed_command_follows_the_rules_too() {
        let s = start("riziko-pevny");
        s.say("otevři registry editor");
        s.wait_for(State::Confirm).await;
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.say("ano");
        s.wait_for_text("Registry").await;
        s.end().await;
    }

    #[tokio::test]
    async fn shutdown_needs_the_firm_word_and_can_be_stopped() {
        let s = start("vypnuti");
        s.say("vypni počítač");
        s.wait_for(State::Confirm).await;
        // „Ano“ nestačí, ale otázka platí dál.
        s.say("ano");
        s.wait_for_state_text(State::Confirm, "potvrzuji").await;
        assert!(!s.tools.cancel_power());
        s.say("potvrzuji");
        s.wait_for_text("za 15 sekund").await;
        s.say("kolik je hodin");
        s.wait_for_text("zrušené").await;
        assert!(!s.tools.cancel_power());
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn claude_helps_once_and_the_program_takes_over() {
        let s = start("predani");
        let calls = |list: &[(&str, serde_json::Value)]| {
            let blocks: Vec<_> = list
                .iter()
                .enumerate()
                .map(|(i, (name, input))| {
                    BetaToolUseBlockParam::builder()
                        .id(format!("toolu_{i}"))
                        .name(*name)
                        .input(input.clone())
                        .build()
                })
                .collect();
            BetaMessage::mock(blocks)
        };
        s.api.push_message_stream(calls(&[
            ("open_app", serde_json::json!({"name": "Spotify"})),
            (
                "volume",
                serde_json::json!({"change": "set", "percent": 30}),
            ),
            ("finish", serde_json::json!({})),
        ]));
        s.say("připrav mi poslechový koutek");
        s.wait_for_text("Otevírám Spotify").await;
        s.wait_for(State::Done).await;
        // Výsledek oznámil program, druhý dotaz Claude nedostal.
        assert_eq!(s.api.requests().len(), 1);
        let first = s.fake.0.lock().unwrap().clone();
        assert_eq!(first, ["app Spotify", "volume Set(30)"]);

        // Navazující i stejná věta už jsou místní.
        s.say("zavři ho");
        s.wait_for(State::Confirm).await;
        s.say("ano");
        s.wait_for_text("už neběží").await;
        s.say("Jarvisi, připrav mi prosím poslechový koutek.");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(s.fake.0.lock().unwrap()[3..], first[..]);
        assert_eq!(s.api.requests().len(), 1);
        s.end().await;
    }

    #[tokio::test]
    async fn jarvis_learns_from_a_second_try() {
        let s = start_with("pouceni", Some("ANO"));
        for (kind, text) in [
            ("uživatel", "Otevři můj prohlížeč."),
            ("chyba", "na tohle potřebuji Claude"),
            ("uživatel", "Otevři Chrome."),
            ("akce", "Otevírám Google Chrome."),
        ] {
            s.tools.db.record(kind, text);
        }
        s.say("vyhodnoť rozhovory");
        s.wait_for_text("znamená „Otevři Chrome“").await;
        s.say("otevři můj prohlížeč");
        s.wait_for_text("Otevírám Google Chrome").await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["app Google Chrome"]);
        assert!(s.api.requests().is_empty());

        // V anonymním režimu se z ničeho neučí.
        s.say("zapni anonymní režim");
        s.wait_for_text("nonymní").await;
        s.say("vyhodnoť rozhovory");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let reports: Vec<Report> = s.tools.db.load(reflection::REPORTS).unwrap();
        assert_eq!(reports.len(), 1, "{reports:?}");
        s.end().await;
    }

    #[tokio::test]
    async fn user_teaches_corrects_and_asks_what_was_learned() {
        let s = start("uceni");
        s.say("když řeknu pracovní režim, otevři Spotify a Chrome a ztlum zvuk");
        s.wait_for_text("pamatuji").await;
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.say("Jarvisi, pracovní režim.");
        s.wait_for_text("Zvuk je vypnutý").await;
        let all = ["app Spotify", "app Google Chrome", "volume Mute"];
        assert_eq!(*s.fake.0.lock().unwrap(), all);

        // Zkomolené jméno se opraví jednou, i uprostřed otázky na svolení.
        s.say("zavři Spotify");
        s.wait_for(State::Confirm).await;
        s.say("ne, myslel jsem Chrome");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(s.hud.text().contains("Chrome"), "{}", s.hud.text());
        s.say("ne");
        s.say("co ses naučil");
        s.wait_for_text("pracovní režim").await;
        s.say("zapomeň povel pracovní režim");
        s.wait_for_text("je pryč").await;
        assert!(s.tools.learned.own("pracovní režim").is_none());
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn claude_works_on_the_page_only_with_permission() {
        let s = start("obrazovka");
        *s.fake.1.lock().unwrap() = crate::screen::sample();
        let call = |name: &str, input: serde_json::Value| {
            s.api
                .push_message_stream(BetaMessage::mock([BetaToolUseBlockParam::builder()
                    .id("toolu_1")
                    .name(name)
                    .input(input)
                    .build()]));
        };
        call("read_screen", json!({}));
        // Text ke hledání řekl uživatel, tak se na něj neptá.
        call(
            "type_text",
            json!({"number": 0, "text": "levnou pračku", "submit": true}),
        );
        call("click", json!({"number": 4}));
        // Tohle uživatel neřekl, mohla to podstrčit stránka.
        call(
            "type_text",
            json!({"number": 0, "text": "bydlí v Brně", "submit": false}),
        );
        call("click", json!({"number": 5}));
        s.api
            .push_message_stream(BetaMessage::mock("Pračka je v košíku."));

        s.say("najdi na téhle stránce levnou pračku a dej ji do košíku");
        s.wait_for(State::Confirm).await;
        assert!(
            s.hud.text().contains("obsah okna chrome"),
            "{}",
            s.hud.text()
        );
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.say("ano");
        s.wait_for_shown("bydlí v Brně").await;
        assert_eq!(
            *s.fake.0.lock().unwrap(),
            [
                "write Hledat v obchodě: levnou pračku",
                "key Enter",
                "click Přidat do košíku"
            ]
        );
        s.say("ne");
        s.wait_for_shown("Zaplatit objednávku").await;
        // Na placení obyčejné „ano“ nestačí.
        s.say("ano");
        s.wait_for_shown("potvrzuji").await;
        assert_eq!(s.fake.0.lock().unwrap().len(), 3);
        s.say("ne");
        s.wait_for_text("v košíku").await;
        assert_eq!(s.fake.0.lock().unwrap().len(), 3);
        let sent = s.api.requests()[5].json().to_string();
        assert!(sent.contains("Pračky předem plněné") && !sent.contains("tajne"));
        s.end().await;
    }

    #[tokio::test]
    async fn what_was_read_stays_here() {
        let s = start("soukrome");
        *s.fake.1.lock().unwrap() = crate::screen::sample();
        s.say("přečti mi stránku");
        s.wait_for_text("Vybrali").await;
        *s.fake.2.lock().unwrap() = "tajná smlouva".into();
        s.say("přečti mi schránku");
        s.wait_for_text("tajná smlouva").await;
        // Bez místního modelu by text zpracoval Claude, na to se musí zeptat.
        s.api
            .push_message_stream(BetaMessage::mock([BetaToolUseBlockParam::builder()
                .id("toolu_1")
                .name("read_clipboard")
                .input(json!({}))
                .build()]));
        s.api.push_message_stream(BetaMessage::mock("Dobře."));
        s.say("shrň mi text ve schránce");
        s.wait_for_shown("pošlu Claudovi text ze schránky").await;
        s.say("ne");
        s.wait_for_text("Dobře").await;
        for request in s.api.requests() {
            let sent = request.json().to_string();
            assert!(!sent.contains("tajná smlouva") && !sent.contains("nejlepší spotřebiče"));
        }
        s.end().await;
    }

    #[tokio::test]
    async fn user_clicks_by_voice() {
        let s = start("klik");
        *s.fake.1.lock().unwrap() = crate::screen::sample();
        s.say("klikni na přidat do košíku");
        s.wait_for_text("Hotovo").await;
        s.say("klikni na pračky");
        s.wait_for_text("Vidím jich víc").await;
        s.say("klikni na odeslat");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(
            *s.fake.0.lock().unwrap(),
            ["click Přidat do košíku", "click Odeslat"]
        );
        s.say("klikni na zaplatit objednávku");
        s.wait_for(State::Confirm).await;
        s.say("potvrzuji");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(s.fake.0.lock().unwrap().len(), 3);
        s.say("napiš do heslo tajnost");
        s.wait_for_text("vyplňte prosím sám").await;
        // V příkazové řádce by psaní obešlo pravidla pro příkazy.
        s.fake.1.lock().unwrap().app = "windowsterminal".into();
        s.say("napiš sem format c");
        s.wait_for_shown("neovládám").await;
        assert_eq!(s.fake.0.lock().unwrap().len(), 3);
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn nothing_is_kept_from_anonymous_mode() {
        let s = start("anonym");
        s.say("Zapni anonymní režim.");
        s.wait_for_text("zapnutý").await;
        s.api
            .push_message_stream(BetaMessage::mock("Napsal ho Karel Čapek."));
        s.say("kdo napsal drama RUR");
        s.wait_for_text("Čapek").await;
        let remember = Action::Remember("Nesnáší tajemství".into(), Vec::new());
        assert_eq!(s.tools.run(&remember).unwrap(), NOT_SAVED);
        s.say("když řeknu tajemství, otevři Spotify");
        s.wait_for_text("nic neukládám").await;
        s.say("Vypni anonymní režim.");
        s.wait_for_text("zapomněl").await;

        let kept: Vec<String> = s
            .tools
            .db
            .search("", None, 99)
            .unwrap()
            .into_iter()
            .map(|e| e.text)
            .collect();
        assert!(
            !kept
                .iter()
                .any(|t| t.contains("RUR") || t.contains("Čapek") || t.contains("tajemství")),
            "{kept:?}"
        );
        assert!(s.tools.memory.facts().unwrap().is_empty());
        assert_eq!(s.tools.knowledge.count().unwrap(), 0);
        assert!(s.tools.learned.own("tajemství").is_none());

        // Ani Claude už o tom neví a dál se zase zapisuje.
        s.api
            .push_message_stream(BetaMessage::mock("Napsala ji Božena Němcová."));
        s.say("kdo napsal knihu Babička");
        s.wait_for_text("Němcová").await;
        let requests = s.api.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].json().to_string().contains("RUR"));
        assert!(!requests[1].json().to_string().contains("RUR"));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!s.tools.db.search("Babička", None, 9).unwrap().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn lasting_answer_is_asked_only_once() {
        let s = start("vedomosti");
        s.api
            .push_message_stream(BetaMessage::mock("Napsal ho Karel Čapek."));
        s.say("kdo napsal drama RUR");
        s.wait_for_text("Čapek").await;
        s.say("ztlum zvuk");
        s.wait_for_text("vypnutý").await;
        s.say("Jarvisi, kdo napsal drama RUR?");
        s.wait_for_text("Čapek").await;
        assert_eq!(s.api.requests().len(), 1);
        // Nedůvěra odpověď smaže a zeptá se znovu.
        s.api
            .push_message_stream(BetaMessage::mock("Opravdu Karel Čapek."));
        s.say("zeptej se Clauda");
        s.wait_for_text("Opravdu").await;
        assert_eq!(s.api.requests().len(), 2);
        s.end().await;
    }

    #[tokio::test]
    async fn app_is_closed_after_a_spoken_yes() {
        for (name, reply, closes) in [
            ("zavrit-ano", "ano, udělej to", true),
            ("zavrit-znovu", "zavři ho", true),
            ("zavrit-ne", "ne", false),
        ] {
            let s = start(name);
            s.say("dobře, tak zavři Spotify");
            s.wait_for(State::Confirm).await;
            assert_eq!(s.hud.text(), "Mám ukončit Spotify?");
            s.say(reply);
            tokio::time::sleep(Duration::from_millis(300)).await;
            let done = s.fake.0.lock().unwrap().clone();
            assert_eq!(done == ["close Spotify"], closes, "{reply}: {done:?}");
            assert!(s.api.requests().is_empty());
            s.end().await;
        }
    }

    /// Tlačítko v okně platí jen pro otázku, pod kterou bylo.
    #[tokio::test]
    async fn button_answers_only_its_own_question() {
        for (name, late, yes, closes) in [
            ("tlacitko-ano", false, true, true),
            ("tlacitko-ne", false, false, false),
            ("tlacitko-pozde", true, true, false),
        ] {
            let s = start(name);
            s.say("dobře, tak zavři Spotify");
            s.wait_for(State::Confirm).await;
            let asked = s.feed.question().unwrap();
            assert_eq!(asked.text, "Mám ukončit Spotify?");
            let question = if late { asked.id - 1 } else { asked.id };
            let _ = s.input.send(Input::Answer { question, yes });
            tokio::time::sleep(Duration::from_millis(300)).await;
            let done = s.fake.0.lock().unwrap().clone();
            assert_eq!(done == ["close Spotify"], closes, "{name}: {done:?}");
            assert_eq!(s.feed.question().is_some(), late, "{name}");
            // Otevřená otázka by konec zdržela.
            let _ = s.input.send(Input::Stop);
            s.end().await;
        }
    }

    #[test]
    fn consent_is_only_a_clear_yes() {
        for text in [
            "Ano.",
            "Ano, udělej to.",
            "Jo, proveď to.",
            "Potvrzuji.",
            "Zavři ho.",
        ] {
            assert!(is_consent(text), "{text}");
        }
        for text in [
            "Jo.",
            "Ano, ale až zítra.",
            "Neprováděj to.",
            "Neudělej to.",
            "Zavři okno.",
            "",
        ] {
            assert!(!is_consent(text), "{text}");
        }
        assert!(is_firm_consent("Udělej to.") && !is_firm_consent("Ano."));
    }

    #[tokio::test]
    async fn uninstall_needs_the_firm_word() {
        for (name, reply, runs) in [
            ("odinstalace-ne", "ne", false),
            ("odinstalace-jine", "tak jo", false),
            ("odinstalace-ano", "potvrzuji", true),
        ] {
            let s = start(name);
            s.say("odinstaluj stará hra");
            s.wait_for(State::Confirm).await;
            assert!(s.hud.text().contains("Stará hra 2.1"), "{}", s.hud.text());
            s.say(reply);
            tokio::time::sleep(Duration::from_millis(300)).await;
            let done = s.fake.0.lock().unwrap().clone();
            let expected = r"launch C:\Hry\Stará hra\unins000.exe [/x]";
            assert_eq!(done == [expected], runs, "{name}: {done:?}");
            s.say("ne");
            s.end().await;
        }
    }

    #[tokio::test]
    async fn reminder_without_time_is_completed_by_the_reply() {
        let s = start("pripominka");
        s.say("připomeň mi koupit mléko");
        s.wait_for_text("Na kdy").await;
        s.say("zítra v osm");
        s.wait_for_text("zítra v 8:00: koupit mléko").await;
        // Jiná věta otázku opustí.
        s.say("připomeň mi zavolat");
        s.wait_for_text("Na kdy").await;
        s.say("vypni zvuk");
        s.wait_for_text("Zvuk").await;
        s.say("jaké mám připomínky");
        s.wait_for_text("mléko").await;
        assert!(!s.hud.text().contains("zavolat"));
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn everything_is_recorded_with_consent() {
        let s = start("zaznam");
        s.say("vypni zvuk");
        s.wait_for_text("Zvuk").await;
        s.say("odinstaluj stará hra");
        s.wait_for(State::Confirm).await;
        s.say("ne");
        tokio::time::sleep(Duration::from_millis(200)).await;
        let found = s.tools.db.search("", None, 20).unwrap();
        let lines: Vec<_> = found
            .iter()
            .rev()
            .map(|e| format!("{}: {}", e.kind, e.text))
            .collect();
        assert_eq!(
            lines[..2],
            ["uživatel: vypni zvuk", "akce: Zvuk je vypnutý."]
        );
        assert_eq!(lines[2], "uživatel: odinstaluj stará hra");
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("souhlas: nepovoleno: ") && l.contains("Stará hra 2.1")),
            "{lines:?}"
        );
        s.end().await;
    }

    #[tokio::test]
    async fn questions_about_the_past_are_answered_from_the_record() {
        let s = start("minulost");
        // Prázdný záznam nepotřebuje model ani Clauda.
        s.say("co jsme řešili včera");
        s.wait_for_text("nic nemám").await;
        s.say("vypni zvuk");
        s.wait_for_text("Zvuk").await;
        s.say("co jsme dělali dneska");
        s.wait_for_text("„vypni zvuk“").await;
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn plain_refusal_needs_nobody() {
        let s = start("zakaz");
        s.say("nevypínej to");
        s.wait_for_text("nechám to být").await;
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn local_answer_can_be_checked_with_claude() {
        let s = start_with("model-mluvi", Some(r#"{"akce":"odpoved"}"#));
        s.say("proč je nebe modré");
        s.wait_for_text("Odpovídám místně").await;
        assert!(s.api.requests().is_empty());
        s.api
            .push_message_stream(BetaMessage::mock("Kvůli rozptylu."));
        s.say("zeptej se Clauda");
        s.wait_for_text("rozptylu").await;
        let sent = format!("{:?}", s.api.requests());
        assert!(sent.contains("nebe modr"), "{sent}");
        assert!(sent.contains("Odpov"), "{sent}");
        s.end().await;
    }

    #[tokio::test]
    async fn call_by_name_listens_and_keeps_a_pending_question() {
        let s = start("zavolani");
        let _ = s.input.send(Input::Voice(Voice::Called));
        s.wait_for(State::Listening).await;
        let _ = s.input.send(Input::Voice(Voice::Silence));
        s.wait_for(State::Idle).await;
        s.say("otevři registry editor");
        s.wait_for(State::Confirm).await;
        // Zavolání není souhlas a otázku nezruší.
        let _ = s.input.send(Input::Voice(Voice::Called));
        let _ = s.input.send(Input::Voice(Voice::Silence));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(s.hud.state(), State::Confirm);
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.say("ne");
        s.end().await;
    }

    #[tokio::test]
    async fn two_commands_run_without_claude() {
        let s = start("dva-povely");
        s.say("vypni zvuk a pak otevři spotify");
        s.wait_for_text("Spotify").await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["volume Mute", "app Spotify"]);
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn several_risky_actions_are_confirmed_at_once() {
        let s = start("dve-otazky");
        s.say("zavři Spotify a ztlum zvuk");
        s.wait_for(State::Confirm).await;
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.say("ano");
        s.wait_for_text("neběží").await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["close Spotify", "volume Mute"]);
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn timer_announces_itself() {
        let s = start_with(
            "model-casovac",
            Some(r#"{"akce":"casovac","cislo":1,"jednotka":"s"}"#),
        );
        s.say("za sekundu mi dej vědět");
        s.wait_for(State::Done).await;
        assert!(s.hud.text().contains("běží"));
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(s.hud.text().contains("skončil"), "{}", s.hud.text());
        assert_eq!(*s.fake.0.lock().unwrap(), ["beep"]);
        s.end().await;
    }

    #[tokio::test]
    async fn game_has_priority_only_while_in_front() {
        let s = start("hra-prednost");
        // „vypni zvuk“ zná asistent i profil hry.
        s.say("vypni zvuk");
        s.wait_for(State::Done).await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["volume Mute"]);
        s.front.lock().unwrap().pop();
        s.say("vypni zvuk");
        s.wait_for_text("Motor").await;
        assert_eq!(*s.pressed.lock().unwrap(), ["M"]);
        // Co v profilu není, vyřídí asistent i ve hře.
        s.say("otevři spotify");
        s.wait_for_text("Spotify").await;
        assert_eq!(*s.fake.0.lock().unwrap(), ["volume Mute", "app Spotify"]);
        s.api.push_message_stream(BetaMessage::mock("Obejděte ho."));
        s.say("jak porazím tohohle bosse");
        s.wait_for_text("Obejděte ho.").await;
        let sent = s.api.requests()[0].json().to_string();
        assert!(sent.contains("právě hraje Letadlo"), "{sent}");
        s.end().await;
    }

    #[tokio::test]
    async fn dangerous_game_command_waits_for_yes() {
        let s = start("hra-potvrzeni");
        s.front.lock().unwrap().pop();
        s.say("katapultuj se");
        s.wait_for(State::Confirm).await;
        // Otázka vydrží ticho i údržbu ukazatele.
        let _ = s.input.send(Input::Voice(Voice::KeyDown));
        let _ = s.input.send(Input::Voice(Voice::Silence));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(s.hud.state(), State::Confirm);
        assert!(s.pressed.lock().unwrap().is_empty());
        s.say("ano");
        s.wait_for(State::Done).await;
        assert_eq!(*s.pressed.lock().unwrap(), ["LShift+Delete"]);
        assert!(s.api.requests().is_empty());
        s.end().await;
    }

    #[tokio::test]
    async fn quit_ends_immediately() {
        let s = start("konec");
        s.input.send(Input::Quit).unwrap();
        s.running.await.unwrap().unwrap();
    }
}
