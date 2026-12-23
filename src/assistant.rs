//! Spojuje vstup, místní povely, Claude, hlas a HUD.

use std::{io::BufRead, sync::Arc, thread, time::Duration};

use anyhow::Result;
use tokio::{
    sync::{Mutex, mpsc, oneshot},
    task::JoinHandle,
};

use crate::{
    brain::{Brain, Event},
    engine::is_confirmation,
    hex::{Hex, Voice, listen},
    hud::{Hud, State},
    input::PushToTalk,
    keys::parse_key,
    local::{self, Local},
    matcher::is_negated,
    settings::Store,
    speech::Speaker,
    spending::Spending,
    tools::Tools,
};

pub enum Input {
    Voice(Voice),
    Line(String),
    NewConversation,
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
    turn: Option<JoinHandle<Result<()>>>,
    waiting: Option<oneshot::Sender<bool>>,
    /// Kanál právě běžící odpovědi. Zrušená odpověď ho ztratí i s větami ve frontě.
    answers: mpsc::UnboundedReceiver<Event>,
    /// Co zatím zaznělo v této odpovědi, pro HUD při vypnutém hlasu.
    said: String,
}

impl Assistant {
    pub fn new(
        tools: Arc<Tools>,
        brain: Option<Brain>,
        speaker: Option<Speaker>,
        hud: Hud,
        store: Store,
        spending: Spending,
    ) -> Self {
        let brain = brain.map(|b| Arc::new(Mutex::new(b)));
        Self {
            tools,
            brain,
            speaker,
            hud,
            store,
            spending,
            turn: None,
            waiting: None,
            answers: nothing(),
            said: String::new(),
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
                    Some(Input::Quit) => return Ok(()),
                    Some(Input::End) | None => ending = true,
                },
                Some(event) = self.answers.recv() => match event {
                    Event::Sentence(text) => {
                        self.said += &format!("{text} ");
                        self.say(&text);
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
            match self.turn.take().unwrap().await {
                Ok(Err(e)) => {
                    self.fail(&format!("{e:#}"));
                    self.speak("Omlouvám se, to se nepovedlo.");
                }
                Err(e) if e.is_panic() => self.fail("vnitřní chyba"),
                _ if self.speaker.as_ref().is_some_and(Speaker::is_busy) => {}
                _ => self.hud.set(State::Done, self.said.trim()),
            }
        }
        let shown = self.hud.state();
        // Otázka i nahrávání zůstávají vidět, i když Jarvis zrovna mluví.
        if self.waiting.is_some() || shown == State::Listening {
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
            if let Some(brain) = &self.brain {
                brain.lock().await.mark_interrupted();
            }
        }
    }

    /// Nic nezaznělo: zpět k otázce, nebo do klidu.
    fn settle(&self) {
        if self.waiting.is_some() {
            self.hud.set(State::Confirm, "ano / ne");
        } else {
            self.hud.set(State::Idle, "");
        }
    }

    async fn hear(&mut self, text: &str) {
        if text.trim().is_empty() {
            return self.settle();
        }
        if let Some(answer) = self.waiting.take() {
            let yes = is_confirmation(text);
            if yes || is_negated(text) {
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

        match local::find(text, &self.tools) {
            Some(Local::Silence) => self.hud.set(State::Idle, ""),
            Some(Local::NewConversation) => {
                self.new_conversation().await;
            }
            Some(Local::Spending) => {
                self.finish(&self.spending.sentence(self.store.get().limit_mesicne));
            }
            Some(Local::Say(answer)) => self.finish(&answer),
            Some(Local::Do(action)) => {
                self.hud.set(State::Working, text);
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
            None if self.brain.is_some()
                && self.spending.is_over(self.store.get().limit_mesicne) =>
            {
                self.fail("měsíční limit útraty je vyčerpaný");
                self.speak("Měsíční limit na Claude je vyčerpaný. Místní povely fungují dál.");
            }
            None => match &self.brain {
                Some(brain) => {
                    self.hud.set(State::Working, &format!("„{text}“"));
                    let (events, answers) = mpsc::unbounded_channel();
                    self.answers = answers;
                    self.said.clear();
                    let (brain, text) = (Arc::clone(brain), text.to_string());
                    self.turn = Some(tokio::spawn(async move {
                        brain.lock().await.ask(&text, &events).await
                    }));
                }
                None => {
                    self.fail("bez přístupu ke Claude umím jen místní povely");
                    self.speak("Na to potřebuji připojení ke Claudovi.");
                }
            },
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
    use crate::tools::tests::{Fake, fake_tools};

    struct Setup {
        api: MockHttpClient,
        fake: Fake,
        tools: Arc<Tools>,
        hud: Hud,
        spending: Spending,
        input: mpsc::UnboundedSender<Input>,
        running: JoinHandle<Result<()>>,
    }

    fn start(name: &str) -> Setup {
        let api = MockHttpClient::new();
        let (tools, fake) = fake_tools(name);
        let tools = Arc::new(tools);
        let (store, spending) = (Store::in_memory(), Spending::in_memory());
        let brain = Brain::new(
            api.client(),
            store.clone(),
            spending.clone(),
            Arc::clone(&tools),
        );
        let hud = Hud::off();
        let (input, inputs) = mpsc::unbounded_channel();
        let assistant = Assistant::new(
            Arc::clone(&tools),
            Some(brain),
            None,
            hud.clone(),
            store,
            spending.clone(),
        );
        Setup {
            api,
            fake,
            tools,
            hud,
            spending,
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
    async fn quit_ends_immediately() {
        let s = start("konec");
        s.input.send(Input::Quit).unwrap();
        s.running.await.unwrap().unwrap();
    }
}
