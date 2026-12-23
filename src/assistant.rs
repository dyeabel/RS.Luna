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
    brain::{Brain, CONFIRM_TIMEOUT, Event, sentences},
    clock::Now,
    db,
    engine::is_confirmation,
    games::{Games, Reply},
    guard,
    hex::{Hex, Voice, listen},
    hud::{Hud, State},
    input::PushToTalk,
    keys::parse_key,
    local::{self, Local},
    matcher::{is_negated, normalize},
    policy::Rule,
    router::{Router, Talk, Verdict},
    settings::Store,
    speech::Speaker,
    spending::Spending,
    tools::{Action, Tools},
    wake::{self, Ear},
    when,
};

pub enum Input {
    Voice(Voice),
    Line(String),
    NewConversation,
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
    history: Vec<Exchange>,
    last_exchange: Instant,
    /// Kdy se Claude naposledy na něco zeptal. Odpověď patří jemu, ne místnímu modelu.
    claude_asked: Option<Instant>,
    last_upkeep: Instant,
    /// Poslech na oslovení, který potřebuje vědět, kdy se Jarvis ptá a mluví.
    pub ear: Ear,
    /// Do kdy se po otázce čeká odpověď i bez oslovení.
    expects_until: Option<Instant>,
    /// Kolik sekund ticha vydrží rozhovor bez oslovení.
    patience: u16,
    /// Herní povel, který čeká na „ano“, a do kdy.
    game_question: Option<(String, Instant)>,
}

/// Jak dlouho se další věta bere jako odpověď na otázku od Clauda.
const REPLY_WINDOW: Duration = Duration::from_secs(45);
/// Jak dlouho po své otázce Jarvis poslouchá i bez oslovení.
const ANSWER_WINDOW: Duration = Duration::from_secs(10);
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
            history: Vec::new(),
            last_exchange: Instant::now(),
            claude_asked: None,
            last_upkeep: Instant::now(),
            ear: Ear::default(),
            expects_until: None,
            patience: 0,
            game_question: None,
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
                    Some(Input::Voice(Voice::KeyDown)) => self.interrupt().await,
                    Some(Input::Voice(Voice::Called)) => {
                        self.interrupt().await;
                        if self.store.get().hlas && self.speaker.is_some() {
                            crate::speech::chime();
                        }
                    }
                    Some(Input::Voice(Voice::Transcribing)) => self.hud.set(State::Working, ""),
                    Some(Input::Voice(Voice::Text(text))) => {
                        println!("Vy: {text}");
                        self.hear(&text).await;
                    }
                    Some(Input::Voice(Voice::Silence)) => self.settle(),
                    Some(Input::Voice(Voice::Failed(e))) => self.fail(&e),
                    Some(Input::Line(text)) => self.hear(&text).await,
                    Some(Input::NewConversation) => self.new_conversation().await,
                    // Rozdělanou odpověď ukázka nepřeruší.
                    Some(Input::TryVoice) => self.speak("Dobrý den. Takhle teď budu znít."),
                    Some(Input::Quit) => return Ok(()),
                    Some(Input::End) | None => ending = true,
                },
                Some(event) = self.answers.recv() => match event {
                    Event::Sentence(text) => {
                        self.said += &format!("{text} ");
                        self.say(&text);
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
                    Event::Approved(action) => {
                        self.turn = None;
                        self.execute(action).await;
                    }
                    Event::Refused { shown, spoken } => {
                        self.turn = None;
                        self.fail(shown);
                        self.speak(spoken);
                    }
                    Event::Working(what) => self.hud.set(State::Working, what),
                    Event::Confirm { question, firm, answer } => {
                        self.waiting = Some(answer);
                        self.firm = firm;
                        self.say(&question);
                        self.hud.set(State::Confirm, &question);
                        self.question = question;
                    }
                },
                _ = tick.tick() => {
                    self.tick().await;
                    let busy = self.turn.is_some() || self.speaker.as_ref().is_some_and(Speaker::is_busy);
                    if ending && !busy && self.answers.is_empty() {
                        return Ok(());
                    }
                }
            }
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
        if self.turn.as_ref().is_some_and(JoinHandle::is_finished) {
            if self.by_claude && self.said.trim_end().ends_with('?') {
                self.claude_asked = Some(Instant::now());
            }
            let result = self.turn.take().unwrap().await;
            if matches!(result, Ok(Ok(()))) && !self.said.is_empty() {
                let who = if self.by_claude { "Claude" } else { "Jarvis" };
                self.tools.db.record(who, &self.said);
                self.history.push(Exchange {
                    question: std::mem::take(&mut self.asked),
                    answer: self.said.trim().into(),
                    told_claude: self.by_claude,
                });
                self.history
                    .drain(..self.history.len().saturating_sub(HISTORY));
                self.last_exchange = Instant::now();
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
        self.ear.update(
            self.waiting.is_some()
                || self.game_question.is_some()
                || self.expects_until.is_some_and(|t| t > Instant::now()),
            self.speaker.as_ref().is_some_and(|s| s.current().is_some()),
            self.turn.is_some() || speaking,
            self.patience,
        );
        if self.last_upkeep.elapsed() > Duration::from_secs(1) {
            self.last_upkeep = Instant::now();
            // Ve hře se mluví na spoluhráče, tam je oslovení potřeba vždy.
            self.patience = if self.games.playing().is_some() {
                0
            } else {
                self.store.get().rozhovor_sekund
            };
            self.router.tick();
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
            for notice in self.tools.due() {
                self.finish(&notice);
                // Zůstane v centru oznámení, i když u počítače nikdo není.
                #[cfg(all(windows, not(test)))]
                crate::tray::notify(&notice);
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

    /// Klávesa je dole: Jarvis ztichne a poslouchá. Čekající otázka platí dál.
    async fn interrupt(&mut self) {
        // Načtení modelu proběhne, zatímco uživatel mluví.
        self.router.wake();
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
        if self.waiting.is_none() {
            self.cancel_turn().await;
        }
        self.hud.set(State::Listening, "");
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
        if let Some(answer) = self.waiting.take() {
            let yes = is_confirmation(text);
            if yes && self.firm && !normalize(text).iter().any(|w| w.starts_with("potvr")) {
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
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }

        let local = local::find(text, &self.tools);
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
                Some(last) => (last.question.clone(), true),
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
        let recall = !forced && !reply_to_claude && db::is_recall(&text);
        let talk = Talk {
            history: self
                .history
                .iter()
                .map(|e| (e.question.clone(), e.answer.clone()))
                .collect(),
            facts: self.tools.memory.relevant(&text).unwrap_or_else(|e| {
                eprintln!("! paměť: {e:#}");
                Vec::new()
            }),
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
            } else if reply_to_claude {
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
                        Ok(Err(e)) => eprintln!("! {e:#}"),
                        Err(e) => eprintln!("! {e}"),
                    }
                    // Místní model by si minulost vymyslel.
                    Err("potřebuje projít záznam")
                } else {
                    decide(&router, &tools, &text, &talk).await
                };
                match outcome {
                    Ok(done) => {
                        for event in done {
                            let _ = events.send(event);
                        }
                        return Ok(());
                    }
                    Err(why) => why,
                }
            };
            println!("→ Claude: {why}");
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
                println!("Hra: {name}");
                self.tools.db.record("hra", &name);
                self.hud.set(State::Done, &name);
            }
            Reply::AlreadySet(text) => self.finish(&text),
            Reply::Confirm(name) => {
                self.say(&format!("{name}, opravdu?"));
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
            Local::Spending => {
                self.finish(&self.spending.sentence(self.store.get().limit_mesicne));
            }
            Local::Say(answer) => self.finish(&answer),
            Local::AskWhen { question, sentence } => {
                self.unfinished = Some((sentence, Instant::now()));
                self.expects_until = Some(Instant::now() + ANSWER_WINDOW);
                // Podle otazníku se poslouchá i po domluvení.
                self.said = question.into();
                self.finish(question);
            }
            Local::Do(action) => {
                let (tools, judged) = (Arc::clone(&self.tools), action.clone());
                let rule = tokio::task::spawn_blocking(move || tools.rule(&judged, false)).await;
                match rule {
                    Ok(Rule::Allow) => self.execute(action).await,
                    Ok(Rule::Ask(question)) => self.ask_first(question, false, action),
                    Ok(Rule::Firm(question)) => self.ask_first(question, true, action),
                    // Příkazy smí navrhnout jen Claude.
                    Ok(Rule::Window(_)) => self.fail("příkaz může připravit jen Claude"),
                    Err(_) => self.fail("vnitřní chyba"),
                }
            }
        }
    }

    /// Rizikovou akci provede, jen když uživatel po upozornění řekne „ano“.
    fn ask_first(&mut self, question: String, firm: bool, action: Action) {
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        self.turn = Some(tokio::spawn(async move {
            let (answer, reply) = oneshot::channel();
            let _ = events.send(Event::Confirm {
                question,
                firm,
                answer,
            });
            if let Ok(Ok(true)) = tokio::time::timeout(CONFIRM_TIMEOUT, reply).await {
                let _ = events.send(Event::Approved(action));
            }
            Ok(())
        }));
    }

    async fn execute(&mut self, action: Action) {
        let tools = Arc::clone(&self.tools);
        match tokio::task::spawn_blocking(move || tools.run(&action)).await {
            // Zápis udělaly už nástroje.
            Ok(Ok(answer)) => self.announce(&answer),
            Ok(Err(e)) => {
                self.fail(&format!("{e:#}"));
                self.speak("To se bohužel nepovedlo.");
            }
            Err(_) => self.fail("vnitřní chyba"),
        }
    }

    async fn new_conversation(&mut self) {
        self.cancel_turn().await;
        if let Some(brain) = &self.brain {
            brain.lock().await.reset();
        }
        self.history.clear();
        self.finish("Začínáme znovu.");
    }

    fn speak(&self, text: &str) {
        if let Some(speaker) = &self.speaker {
            speaker.say(text);
        }
    }

    fn say(&self, text: &str) {
        println!("Jarvis: {text}");
        self.speak(text);
    }

    fn finish(&self, text: &str) {
        self.tools.db.record("Jarvis", text);
        self.announce(text);
    }

    fn announce(&self, text: &str) {
        self.say(text);
        self.hud.set(State::Done, text);
    }

    fn fail(&self, text: &str) {
        println!("! {text}");
        self.tools.db.record("chyba", text);
        self.hud.set(State::Error, text);
    }
}

/// Zkusí větu vyřídit na tomto počítači. Chyba je důvod, proč ji má dostat Claude.
async fn decide(
    router: &Router,
    tools: &Arc<Tools>,
    text: &str,
    talk: &Talk,
) -> Result<Vec<Event>, &'static str> {
    if guard::is_refusal(text) {
        let nothing = Local::Say("Dobře, nechám to být.".into());
        return Ok(vec![Event::Local(nothing)]);
    }
    if let Some(parts) = guard::split(text) {
        // Provede se obojí, nebo nic.
        let mut done = Vec::new();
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
            // Na upozornění musí být klid, rizikovou akci z dvojice vyřídí Claude.
            if let Local::Do(action) = &local {
                let (tools, action) = (Arc::clone(tools), action.clone());
                let rule = tokio::task::spawn_blocking(move || tools.rule(&action, false)).await;
                if !matches!(rule, Ok(Rule::Allow)) {
                    return Err("jeden z úkolů potřebuje svolení");
                }
            }
            done.push(Event::Local(local));
        }
        return Ok(done);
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

/// Aplikaci, kterou nabídka Start nezná, zkusí pochopit Claude („krom“ je Chrome).
async fn is_doable(local: &Local, tools: Arc<Tools>) -> bool {
    let Local::Do(Action::OpenApp(name)) = local else {
        return true;
    };
    let name = name.clone();
    tokio::task::spawn_blocking(move || tools.find_app(&name).is_ok())
        .await
        .unwrap_or(false)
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
    let key = move || PushToTalk::new(parse_key(&store.get().klavesa).ok()?).ok();
    thread::spawn(move || {
        listen(&hex, key, |v| {
            match v {
                Voice::KeyDown => ear.key(true),
                Voice::Transcribing | Voice::Called => {}
                _ => ear.key(false),
            }
            tx.send(Input::Voice(v)).is_ok()
        });
    });
}

#[cfg(test)]
mod tests {
    use anthropic::{
        transport::mock::MockHttpClient,
        types::beta::messages::{BetaMessage, BetaToolUseBlockParam},
    };
    use serde_json::json;

    use super::*;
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
        let (store, spending) = (Store::in_memory(), Spending::in_memory());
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
            running: tokio::spawn(assistant.run(inputs)),
        }
    }

    impl Setup {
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
        s.say("ahoj jak se máš");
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

    #[tokio::test]
    async fn another_request_replaces_an_unanswered_question() {
        let s = start("jiny-dotaz");
        s.tools.memory.remember("Pes je Rex", &[]).unwrap();
        s.api.push_message_stream(forget());
        s.say("zapomeň na psa");
        s.wait_for(State::Confirm).await;
        s.api.push_message_stream(BetaMessage::mock("Je zataženo."));
        s.say("jak je venku");
        s.wait_for(State::Done).await;
        assert_eq!(s.hud.text(), "Je zataženo.");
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
                "model-krom",
                r#"{"akce":"otevri","text":"krom"}"#,
                "ukaž mi krom",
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
