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
    brain::{Brain, Event},
    engine::is_confirmation,
    games::{Games, Reply},
    hex::{Hex, Voice, listen},
    hud::{Hud, State},
    input::PushToTalk,
    keys::parse_key,
    local::{self, Local},
    matcher::is_negated,
    router::Router,
    settings::Store,
    speech::Speaker,
    spending::Spending,
    tools::{Action, Tools},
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
    /// Kanál právě běžící odpovědi. Zrušená odpověď ho ztratí i s větami ve frontě.
    answers: mpsc::UnboundedReceiver<Event>,
    /// Co zatím zaznělo v této odpovědi, pro HUD při vypnutém hlasu.
    said: String,
    /// Kdy se Claude naposledy na něco zeptal. Odpověď patří jemu, ne místnímu modelu.
    claude_asked: Option<Instant>,
    last_upkeep: Instant,
    /// Herní povel, který čeká na „ano“, a do kdy.
    game_question: Option<(String, Instant)>,
}

/// Jak dlouho se další věta bere jako odpověď na otázku od Clauda.
const REPLY_WINDOW: Duration = Duration::from_secs(45);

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
            answers: nothing(),
            said: String::new(),
            claude_asked: None,
            last_upkeep: Instant::now(),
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
                    Event::AskingClaude => self.hud.source("Claude"),
                    Event::Local(local) => {
                        // Úloha tím končí, výsledek ukáže provedení akce.
                        self.turn = None;
                        self.perform(local).await;
                    }
                    Event::Refused { shown, spoken } => {
                        self.turn = None;
                        self.fail(shown);
                        self.speak(spoken);
                    }
                    Event::Working(what) => self.hud.set(State::Working, what),
                    Event::Confirm { question, answer } => {
                        self.waiting = Some(answer);
                        self.say(&question);
                        self.hud.set(State::Confirm, &question);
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
        }
        if self.turn.as_ref().is_some_and(JoinHandle::is_finished) {
            if self.said.trim_end().ends_with('?') {
                self.claude_asked = Some(Instant::now());
            }
            match self.turn.take().unwrap().await {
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
        if self.last_upkeep.elapsed() > Duration::from_secs(1) {
            self.last_upkeep = Instant::now();
            self.router.tick();
        }
        let shown = self.hud.state();
        // Do nahrávání časovač nemluví, počká na jeho konec.
        if shown != State::Listening {
            for notice in self.tools.due_timers() {
                self.finish(&notice);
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
            self.hud.set(State::Confirm, "ano / ne");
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
        self.game_question = None;
        if let Some(answer) = self.waiting.take() {
            let yes = is_confirmation(text);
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
                let _ = answer.send(yes);
                return;
            }
            // Jiná věta není souhlas, bere se jako nový požadavek.
        }
        self.cancel_turn().await;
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
        if let Some(local) = local {
            return self.perform(local).await;
        }

        self.hud.source("");
        self.hud.set(State::Working, &format!("„{text}“"));
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        let (router, tools, brain) = (
            self.router.clone(),
            Arc::clone(&self.tools),
            self.brain.clone(),
        );
        let game = self.games.playing();
        let over_limit = self.spending.is_over(self.store.get().limit_mesicne);
        let text = text.to_string();
        self.turn = Some(tokio::spawn(async move {
            if !reply_to_claude
                && let Some(local) = router.choose(&text).await
                && is_doable(&local, tools).await
            {
                let _ = events.send(Event::Local(local));
                return Ok(());
            }
            let refusal = match brain {
                Some(_) if over_limit => Event::Refused {
                    shown: "měsíční limit útraty je vyčerpaný",
                    spoken: "Měsíční limit na Claude je vyčerpaný. Místní povely fungují dál.",
                },
                Some(brain) => {
                    let _ = events.send(Event::AskingClaude);
                    let mut brain = brain.lock().await;
                    brain.game = game;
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
            Local::NewConversation => self.new_conversation().await,
            Local::Spending => {
                self.finish(&self.spending.sentence(self.store.get().limit_mesicne));
            }
            Local::Say(answer) => self.finish(&answer),
            Local::Do(action) => {
                let tools = Arc::clone(&self.tools);
                match tokio::task::spawn_blocking(move || tools.run(&action)).await {
                    Ok(Ok(answer)) => self.finish(&answer),
                    Ok(Err(e)) => {
                        self.fail(&format!("{e:#}"));
                        self.speak("To se bohužel nepovedlo.");
                    }
                    Err(_) => self.fail("vnitřní chyba"),
                }
            }
        }
    }

    async fn new_conversation(&mut self) {
        self.cancel_turn().await;
        if let Some(brain) = &self.brain {
            brain.lock().await.reset();
        }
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
        self.say(text);
        self.hud.set(State::Done, text);
    }

    fn fail(&self, text: &str) {
        println!("! {text}");
        self.hud.set(State::Error, text);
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
pub fn read_voice(hex: Hex, store: Store, tx: mpsc::UnboundedSender<Input>) {
    let key = move || PushToTalk::new(parse_key(&store.get().klavesa).ok()?).ok();
    thread::spawn(move || listen(&hex, key, |v| tx.send(Input::Voice(v)).is_ok()));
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
            let _ = s.tools.memory.remember("Pes je Rex");
            s.api.push_message_stream(forget());
            s.api
                .push_message_stream(BetaMessage::mock("Jak si přejete."));
            s.say("zapomeň na psa");
            s.wait_for(State::Confirm).await;
            // Pouhý stisk klávesy ani ticho otázku nezruší ani nepotvrdí.
            let _ = s.input.send(Input::Voice(Voice::KeyDown));
            let _ = s.input.send(Input::Voice(Voice::Silence));
            s.wait_for(State::Confirm).await;
            assert_eq!(s.tools.memory.facts().len(), 1);
            s.say(reply);
            s.wait_for(State::Done).await;
            assert_eq!(s.tools.memory.facts().len(), remaining, "{reply}");
            s.end().await;
        }
    }

    #[tokio::test]
    async fn another_request_replaces_an_unanswered_question() {
        let s = start("jiny-dotaz");
        s.tools.memory.remember("Pes je Rex").unwrap();
        s.api.push_message_stream(forget());
        s.say("zapomeň na psa");
        s.wait_for(State::Confirm).await;
        s.api.push_message_stream(BetaMessage::mock("Je zataženo."));
        s.say("jak je venku");
        s.wait_for(State::Done).await;
        assert_eq!(s.hud.text(), "Je zataženo.");
        assert_eq!(s.tools.memory.facts().len(), 1);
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
                "model-zapor",
                r#"{"akce":"hlasitost_nahoru"}"#,
                "nezesiluj to prosím",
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
        // Záporná věta projde pojistkou rovnou ke Claudovi.
        s.say("nezesiluj to prosím");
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
