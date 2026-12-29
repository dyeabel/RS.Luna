use anthropic::{
    transport::mock::MockHttpClient,
    types::beta::messages::{BetaContentBlockParam, BetaMessage, BetaToolUseBlockParam},
};
use serde_json::json;

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::files::tests::Trial;
use crate::form::Form;
use crate::phone::{Opened, tests::fake_phone};
use crate::router::tests::slow_talker;
use crate::{feed::PlanPhase, plan};
use crate::{
    games::tests::{Log, fake_games},
    router::tests::{fake_model, fake_model_with, fake_talker, slow_model},
    tools::tests::{Fake, fake_tools, files_in, give_files},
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
    phones: Phones,
    /// Kolikrát Luna otevřela okno.
    windows: Arc<AtomicUsize>,
    /// Co Luna řekla u počítače a jakou řečí.
    voiced: Voiced,
    running: JoinHandle<Result<()>>,
}

fn start(name: &str) -> Setup {
    start_with(name, None)
}

/// `model` je pevná odpověď místního modelu.
fn start_with(name: &str, model: Option<&str>) -> Setup {
    start_on(name, model.map(fake_model))
}

fn start_on(name: &str, model: Option<u16>) -> Setup {
    start_prepared(name, model, |_| {})
}

/// `prepare` upraví Lunu dřív, než se rozběhne.
fn start_prepared(name: &str, model: Option<u16>, prepare: impl FnOnce(&mut Assistant)) -> Setup {
    let api = MockHttpClient::new();
    let (tools, fake) = fake_tools(name);
    let tools = Arc::new(tools);
    let (store, spending) = (tools.db.store(), Spending::in_memory());
    let router = match model {
        Some(port) => Router::connected(store.clone(), port),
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
    let mut assistant = Assistant::new(
        Arc::clone(&tools),
        Some(brain),
        None,
        hud.clone(),
        store,
        spending.clone(),
        router,
        games,
    );
    let windows = Arc::new(AtomicUsize::new(0));
    let opened = Arc::clone(&windows);
    assistant.show_window = Some(Box::new(move || {
        opened.fetch_add(1, Ordering::Relaxed);
    }));
    prepare(&mut assistant);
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
        phones: assistant.phones.clone(),
        windows,
        voiced: Arc::clone(&assistant.voiced),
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

/// Uživatel mluví dál, zatímco Luna přemýšlí nebo už odpovídá.
#[tokio::test]
async fn waiting_is_heard_only_in_silence_at_the_computer() {
    let (tools, _) = fake_tools("cekani");
    let store = tools.db.store();
    let (games, ..) = fake_games("cekani", store.clone());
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
    let start = Instant::now();
    let after = |ms: u64| start + Duration::from_millis(ms);
    // Bez otázky se nečeká na nic.
    assert!(!a.is_awaited(false, after(0)) && !a.is_awaited(false, after(5000)));
    a.turn = Some(tokio::spawn(std::future::pending()));
    assert!(!a.is_awaited(false, after(6000)) && a.is_awaited(false, after(7000)));
    // Luna mluví nebo mluví uživatel.
    assert!(!a.is_awaited(true, after(20_000)) && !a.is_awaited(false, after(20_100)));
    // Na svolení čeká Luna, ne uživatel.
    let (answer, _asked) = oneshot::channel();
    a.waiting = Some(answer);
    assert!(!a.is_awaited(false, after(30_000)));
    a.waiting = None;
    assert!(!a.is_awaited(false, after(40_000)) && a.is_awaited(false, after(41_000)));
    a.interrupt().await;
    assert!(!a.is_awaited(false, after(50_000)));
}

/// Zámek na Claudovi drží i odložená otázka. Nový rozhovor na ni nesmí čekat.
#[tokio::test]
async fn new_conversation_does_not_wait_for_claude() {
    let (tools, _) = fake_tools("zamek");
    let (tools, store) = (Arc::new(tools), Store::in_memory());
    let brain = Brain::new(
        MockHttpClient::new().client(),
        store.clone(),
        Spending::in_memory(),
        Arc::clone(&tools),
    );
    let (games, ..) = fake_games("zamek", store.clone());
    let mut a = Assistant::new(
        tools,
        Some(brain),
        None,
        Hud::off(),
        store.clone(),
        Spending::in_memory(),
        Router::new(store, || false),
        games,
    );
    // Přemýšlející Claude, a pošta, která si k němu došla, až když běžela stranou.
    for chore in [None, Some(Chore::Mail)] {
        let brain = Arc::clone(a.brain.as_ref().unwrap());
        let (locked, is_locked) = oneshot::channel();
        a.turn = Some(tokio::spawn(async move {
            let _brain = brain.lock().await;
            let _ = locked.send(());
            std::future::pending().await
        }));
        is_locked.await.unwrap();
        a.by_claude = chore.is_none();
        a.claude_since = Instant::now().checked_sub(Duration::from_secs(9));
        a.chore = chore.map(|c| Work::new(c, "Dívám se do pošty"));
        a.make_way().await;
        assert_eq!(a.asides.len(), 1);
        let done = tokio::time::timeout(Duration::from_secs(3), a.begin_again()).await;
        assert!(done.is_ok() && a.asides.is_empty(), "{chore:?}");
    }
}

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
    // Naučený přeslech „anko“ → „ano“ nesmí nic potvrdit.
    for (reply, remaining) in [("ne", 1), ("anko", 1), ("ano", 0)] {
        let s = start("souhlas");
        s.tools
            .learned
            .misheard(("anko".into(), "ano".into()))
            .unwrap();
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
async fn consent_needs_the_voice_of_the_user() {
    let s = start("cizi-souhlas");
    let _ = s.tools.memory.remember("Pes je Rex", &[]);
    s.api.push_message_stream(forget());
    s.api
        .push_message_stream(BetaMessage::mock("Jak si přejete."));
    s.say("zapomeň na psa");
    s.wait_for(State::Confirm).await;
    for whose in [Whose::Other, Whose::Unsure] {
        s.ear.hears(whose);
        s.say("ano");
        s.wait_for_state_text(State::Confirm, "nepoznala").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(s.tools.memory.facts().unwrap().len(), 1);
    }
    // Otázka platí dál a delší věta uživatele ji potvrdí.
    s.ear.hears(Whose::Owner);
    s.say("Ano, Luno, prosím, udělej to.");
    s.wait_for(State::Done).await;
    assert!(s.tools.memory.facts().unwrap().is_empty());
    // Odmítnout smí kdokoli.
    let _ = s.tools.memory.remember("Pes je Rex", &[]);
    s.api.push_message_stream(forget());
    s.api
        .push_message_stream(BetaMessage::mock("Jak si přejete."));
    s.say("zapomeň na psa");
    s.wait_for(State::Confirm).await;
    s.ear.hears(Whose::Other);
    s.say("ne");
    s.wait_for(State::Done).await;
    assert_eq!(s.tools.memory.facts().unwrap().len(), 1);
    s.end().await;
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

/// Obrázek nakreslený u počítače jde poslat do telefonu dodatečně.
#[tokio::test]
async fn drawn_picture_is_sent_to_the_phone() {
    let s = start("obrazek-do-telefonu");
    let (line, mut events) = fake_phone("a");
    line.set_shows_pictures();
    let ask = || Order::Text("Pošli mi ten obrázek do telefonu".into());
    s.phone(&line, ask());
    let answer = told(&mut events, "jarvis").await;
    assert!(
        answer["text"]
            .as_str()
            .unwrap()
            .contains("nic nenakreslila")
    );

    *s.tools.drawn.lock().unwrap() = Some(crate::drawing::Drawn {
        prompt: crate::drawing::Prompt {
            czech: "hroch v zimě".into(),
            english: "a hippo".into(),
            main: Vec::new(),
        },
        size: (64, 64),
        picture: Some(Arc::new(vec![1, 2, 3])),
    });
    s.phone(&line, ask());
    assert_eq!(told(&mut events, "obrazek").await["text"], "hroch v zimě");
    let answer = told(&mut events, "jarvis").await;
    assert!(answer["text"].as_str().unwrap().contains("je v telefonu"));

    // Řečeno u počítače a žádný telefon se ještě neozval.
    s.say("Pošli mi ten obrázek do telefonu");
    s.wait_for_shown("ještě neozval").await;
    assert!(s.api.requests().is_empty());
    s.end().await;
}

fn photo() -> Attached {
    Attached {
        photos: vec![vec![0xFF, 0xD8, 0xFF, 7]],
        ..Attached::default()
    }
}

#[tokio::test]
async fn photo_from_the_phone_is_answered_locally() {
    let s = start_with("fotka", Some("{}"));
    let change = |s: &mut crate::settings::Settings| s.mistni_model_obraz = "m.gguf".into();
    s.tools.db.store().change(change).unwrap();
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::With("co je to za kytku".into(), photo()));
    let heard = told(&mut events, "vy").await;
    assert_eq!(
        (&heard["text"], &heard["fotek"]),
        (&"co je to za kytku".into(), &1.into())
    );
    let said = told(&mut events, "jarvis").await;
    assert_eq!(said["text"], "Odpovídám místně.");
    assert!(
        !["", "bez modelu"].contains(&said["kdo"].as_str().unwrap()),
        "{said}"
    );
    // Další otázka na fotku se ptá na tutéž, i když ji telefon neposlal znovu.
    s.phone(&line, Order::Text("co je na té fotce vlevo".into()));
    assert_eq!(
        told(&mut events, "jarvis").await["text"],
        "Odpovídám místně."
    );
    assert!(s.fake.0.lock().unwrap().is_empty());
    let (_, log) = s.tools.db.since(0, 50).unwrap().unwrap();
    assert!(
        log.iter().all(|e| !e.text.contains("Odpovídám místně")),
        "{log:?}"
    );
    s.end().await;
}

#[tokio::test]
async fn photo_reaches_claude_only_with_consent() {
    let s = start("fotka-claude");
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::With("co je to za kytku".into(), photo()));
    let question = told(&mut events, "otazka").await;
    assert!(
        question["text"]
            .as_str()
            .unwrap()
            .contains("fotku ukázat Claudovi")
    );
    s.phone(&line, Order::Text("ne".into()));
    told(&mut events, "vyrizeno").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.api.requests().len(), 0);

    s.api.push_message_stream(BetaMessage::mock("Je to růže."));
    s.phone(&line, Order::With("co je to za kytku".into(), photo()));
    told(&mut events, "otazka").await;
    s.phone(&line, Order::Text("ano".into()));
    let said = told(&mut events, "jarvis").await;
    assert_eq!(said["text"], "Je to růže.");
    assert!(
        said["kdo"].as_str().unwrap().starts_with("Claude "),
        "{said}"
    );
    // Pevný povel hned po Claudovi už jeho jméno nenese.
    s.phone(&line, Order::Text("kolik je hodin".into()));
    assert_eq!(told(&mut events, "jarvis").await["kdo"], "bez modelu");
    let sent = s.api.requests()[0].json().to_string();
    assert!(
        sent.contains("image/jpeg") && sent.contains("/9j/Bw=="),
        "{sent}"
    );

    // Kdo si o Clauda řekne sám, toho se už neptá.
    s.api.push_message_stream(BetaMessage::mock("Pořád růže."));
    s.phone(
        &line,
        Order::With("zeptej se Clauda co to je".into(), photo()),
    );
    assert_eq!(told(&mut events, "jarvis").await["text"], "Pořád růže.");
    s.end().await;
}

#[tokio::test]
async fn text_and_links_from_the_phone_reach_the_computer() {
    let s = start("vlozeny-text");
    let (line, mut events) = fake_phone("a");
    let with = |text: &str| Attached {
        text: text.into(),
        ..Attached::default()
    };
    s.phone(
        &line,
        Order::With("dej to do schránky".into(), with("tajný text")),
    );
    assert!(
        told(&mut events, "jarvis").await["text"]
            .as_str()
            .unwrap()
            .contains("schránce")
    );
    assert_eq!(*s.fake.2.lock().unwrap(), "tajný text");
    s.phone(
        &line,
        Order::With("otevři to".into(), with("https://a.cz/x")),
    );
    told(&mut events, "jarvis").await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["copy", "url https://a.cz/x"]);
    let (_, log) = s.tools.db.since(0, 50).unwrap().unwrap();
    assert!(log.iter().all(|e| !e.text.contains("tajný")), "{log:?}");
    s.end().await;
}

#[tokio::test]
async fn files_from_the_phone_are_read_and_saved() {
    let s = start_with("soubory", Some("{}"));
    let (line, mut events) = fake_phone("a");
    let file = |name: &str| Attached {
        files: vec![crate::attached::file(name, "QWhvag==").unwrap()],
        ..Attached::default()
    };
    s.phone(&line, Order::With("shrň to".into(), file("a.txt")));
    assert_eq!(told(&mut events, "vy").await["soubory"][0], "a.txt");
    assert_eq!(
        told(&mut events, "jarvis").await["text"],
        "Odpovídám místně."
    );
    s.phone(&line, Order::Text("a co je v tom souboru dál".into()));
    assert_eq!(
        told(&mut events, "jarvis").await["text"],
        "Odpovídám místně."
    );
    s.phone(&line, Order::With("otevři to".into(), file("a.txt")));
    told(&mut events, "jarvis").await;
    // Program se uloží, ale nespustí.
    s.phone(&line, Order::With("otevři to".into(), file("a.exe")));
    assert!(
        told(&mut events, "jarvis").await["text"]
            .as_str()
            .unwrap()
            .contains("neotevírám")
    );
    let done = ["save a.txt", "place C:/a.txt", "save a.exe"];
    assert_eq!(*s.fake.0.lock().unwrap(), done);
    s.end().await;
}

#[tokio::test]
async fn phone_opens_what_was_asked_there() {
    let s = start("v-telefonu");
    let (line, mut events) = fake_phone("a");
    s.phone(
        &line,
        Order::Text("pusť v telefonu Queen na Spotify".into()),
    );
    assert_eq!(
        told(&mut events, "jarvis").await["text"],
        "Pouštím v telefonu Queen."
    );
    let open = told(&mut events, "otevri").await;
    assert_eq!(
        (&open["co"], &open["aplikace"]),
        (&"hudba".into(), &"Spotify".into())
    );
    // U počítače není komu to poslat a na počítači se nic otevřít nesmí.
    s.say("otevři v telefonu Spotify");
    s.wait_for_text("přímo z něj").await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    // S volbou v telefonu jde hudba do něj i bez toho, programy zůstávají na počítači.
    line.set_opens_here();
    s.phone(&line, Order::Text("pusť Kabát".into()));
    assert_eq!(told(&mut events, "otevri").await["text"], "Kabát");
    s.phone(&line, Order::Text("pusť Google Chrome".into()));
    told(&mut events, "jarvis").await;
    assert_eq!(s.fake.0.lock().unwrap().len(), 1);
    s.end().await;
}

type Events = tokio::sync::broadcast::Receiver<Option<serde_json::Value>>;

/// Telefon s aplikací, která umí budík.
fn alarm_phone(name: &str) -> (Line, Events) {
    let (line, events) = fake_phone(name);
    line.set_sets_alarms();
    (line, events)
}

fn id_of(wish: &serde_json::Value) -> u64 {
    wish["id"].as_u64().unwrap()
}

async fn told_text(events: &mut Events) -> String {
    told(events, "jarvis").await["text"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn phone_alarm_is_claimed_only_after_the_phone_did_it() {
    let s = start("budik-potvrzeni");
    let (line, mut events) = alarm_phone("a");
    let no_clock = "V telefonu nejsou hodiny, které to umí";
    for (text, what, done, failed) in [
        (
            "nastav budík na sedm",
            "budik",
            "Budík v telefonu je nastavený na 7:00.",
            "V telefonu nejsou hodiny, které to umí. Budík jsem nenastavila.",
        ),
        (
            "nastav v telefonu budík na sedm každý pracovní den",
            "budik",
            "Budík v telefonu je nastavený: každý pracovní den v 7:00.",
            "V telefonu nejsou hodiny, které to umí. Budík jsem nenastavila.",
        ),
        (
            "nastav v telefonu časovač na deset minut",
            "casovac",
            "Časovač v telefonu běží, zazní za 10 minut.",
            "V telefonu nejsou hodiny, které to umí. Časovač jsem nenastavila.",
        ),
        (
            "ukaž budíky v telefonu",
            "budiky",
            "Otevřela jsem budíky v telefonu, zrušit se musí tam.",
            "V telefonu nejsou hodiny, které to umí.",
        ),
    ] {
        for (how, said) in [
            (Opened::Failed(no_clock.into()), failed),
            (Opened::Done, done),
        ] {
            s.phone(&line, Order::Text(text.into()));
            let wish = told(&mut events, "otevri").await;
            assert_eq!(wish["co"], what, "{text}");
            tokio::time::sleep(Duration::from_millis(100)).await;
            while let Ok(message) = events.try_recv() {
                assert_ne!(message.unwrap()["typ"], "jarvis", "{text}");
            }
            line.opened(id_of(&wish), how);
            assert_eq!(told_text(&mut events).await, said, "{text}");
        }
    }
    assert!(s.tools.reminders.all().is_empty());
    s.end().await;
}

/// Aplikace na pozadí nic otevřít nesmí, přání v ní čeká na ťuknutí.
#[tokio::test]
async fn wish_waiting_in_the_phone_is_not_done() {
    let s = start("prani-ceka");
    let (line, mut events) = alarm_phone("a");
    let say = |text: &str| s.phone(&line, Order::Text(text.into()));
    line.set_background(true);
    let waits = "V telefonu čeká oznámení, otevřete to ťuknutím.";
    for (text, what, said) in [
        (
            "nastav budík na sedm",
            "budik",
            "V telefonu čeká oznámení, budík se nastaví, až na něj ťuknete.",
        ),
        (
            "nastav v telefonu časovač na deset minut",
            "casovac",
            "V telefonu čeká oznámení, časovač se spustí, až na něj ťuknete.",
        ),
        ("otevři v telefonu seznam.cz", "odkaz", waits),
        ("otevři v telefonu Mapy", "aplikace", waits),
        ("pusť v telefonu Queen na Spotify", "hudba", waits),
    ] {
        say(text);
        let wish = told(&mut events, "otevri").await;
        assert_eq!(wish["co"], what, "{text}");
        line.opened(id_of(&wish), Opened::Waiting);
        assert_eq!(told_text(&mut events).await, said, "{text}");
        say("vrať to zpátky");
        let undone = told_text(&mut events).await;
        assert!(undone.contains("není co vracet"), "{text}: {undone}");
    }
    say("otevři v telefonu seznam.cz");
    let wish = told(&mut events, "otevri").await;
    let off = "Oznámení Luny jsou v telefonu vypnutá";
    line.opened(id_of(&wish), Opened::Failed(off.into()));
    assert_eq!(told_text(&mut events).await, format!("{off}."));

    line.set_background(false);
    say("otevři v telefonu seznam.cz");
    assert_eq!(told_text(&mut events).await, "Otevírám to v telefonu.");
    assert!(told(&mut events, "otevri").await["id"].is_null());
    s.end().await;
}

/// Do telefonu na pozadí rozhovor přejde, ale uživatel ho v něm musí otevřít.
#[tokio::test]
async fn talk_waits_in_a_phone_in_the_background() {
    let s = start("prechod-pozadi");
    let (line, mut events) = fake_phone("a");
    s.phones.add(&line);
    line.set_background(true);
    s.say("kolikátého je dnes");
    s.wait_for_text("Dnes je").await;
    s.say("pokračuj v telefonu");
    told(&mut events, "rozhovor").await;
    s.wait_for_text("Rozhovor čeká v telefonu, stačí v něm otevřít Lunu")
        .await;
    s.end().await;
}

#[tokio::test]
async fn only_a_confirmed_alarm_is_remembered_for_undo() {
    let s = start("budik-zpet");
    let (line, mut events) = alarm_phone("a");
    let say = |text: &str| s.phone(&line, Order::Text(text.into()));
    say("nastav budík na sedm");
    let wish = told(&mut events, "otevri").await;
    line.opened(id_of(&wish), Opened::Failed("Nejde to".into()));
    told_text(&mut events).await;
    say("vrať to zpátky");
    assert!(told_text(&mut events).await.contains("není co vracet"));
    for (text, why) in [
        (
            "nastav budík na sedm",
            "budík v telefonu zrušíte v Hodinách",
        ),
        (
            "nastav v telefonu časovač na deset minut",
            "časovač v telefonu zrušíte v Hodinách",
        ),
    ] {
        say(text);
        let wish = told(&mut events, "otevri").await;
        line.opened(id_of(&wish), Opened::Done);
        told_text(&mut events).await;
        say("vrať to zpátky");
        let said = told_text(&mut events).await;
        assert_eq!(said, format!("Tohle vrátit nejde, {why}."));
    }
    s.end().await;
}

#[tokio::test]
async fn silent_phone_claims_nothing() {
    let s = start("budik-ticho");
    let (line, mut events) = alarm_phone("a");
    s.phone(&line, Order::Text("nastav budík na sedm".into()));
    let wish = told(&mut events, "otevri").await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(
        told_text(&mut events).await,
        "Telefon mi to nepotvrdil. Podívejte se do něj, jestli je budík nastavený."
    );
    line.opened(id_of(&wish), Opened::Done);
    s.phone(&line, Order::Text("vrať to zpátky".into()));
    assert!(told_text(&mut events).await.contains("není co vracet"));
    s.end().await;
}

/// Věta řečená během čekání potvrzení nezahodí a přání se nepošle podruhé.
#[tokio::test]
async fn confirmation_survives_another_sentence() {
    let s = start("budik-mezitim");
    let (line, mut events) = alarm_phone("a");
    s.phone(&line, Order::Text("nastav budík na sedm".into()));
    let wish = told(&mut events, "otevri").await;
    s.phone(&line, Order::Text("kolik je hodin".into()));
    assert!(told_text(&mut events).await.starts_with("Je "));
    s.phone(&line, Order::Text("zruš to".into()));
    line.opened(id_of(&wish), Opened::Done);
    let mut said = Vec::new();
    while !said.iter().any(|t: &String| t.contains("nastavený")) {
        said.push(told_text(&mut events).await);
    }
    assert!(!said.iter().any(|t| t.contains("zrušila")), "{said:?}");
    s.end().await;
}

#[tokio::test]
async fn alarm_without_a_ready_phone_is_refused() {
    let s = start("budik-nejde");
    let unknown = "Žádný telefon zatím neznám. Řekněte „spáruj telefon“ a ukážu vám kód.";
    s.say("nastav v telefonu budík na sedm");
    s.wait_for_text(&format!("{unknown} Budík jsem nenastavila."))
        .await;
    s.say("nastav v telefonu časovač na deset minut");
    s.wait_for_text(&format!("{unknown} Časovač jsem nenastavila."))
        .await;

    let (line, events) = alarm_phone("a");
    s.phones.add(&line);
    drop(events);
    s.phone(&line, Order::Text("nastav budík na sedm".into()));
    s.wait_for_text(
        "Telefon není připojený, budík jsem nenastavila. \
         Otevřete v něm Lunu a řekněte mi to znovu.",
    )
    .await;

    // Starší aplikace o budíku neví, bez slova telefon ho Luna ohlásí sama.
    let (old, mut events) = fake_phone("b");
    s.phone(&old, Order::Text("nastav v telefonu budík na sedm".into()));
    assert_eq!(
        told_text(&mut events).await,
        "Tohle umí až novější verze aplikace v telefonu. Budík jsem nenastavila."
    );
    assert!(s.tools.reminders.all().is_empty());
    s.phone(&old, Order::Text("nastav budík na sedm".into()));
    told_text(&mut events).await;
    assert_eq!(s.tools.reminders.all()[0].text, "budíček");
    s.end().await;
}

#[tokio::test]
async fn computer_sets_the_alarm_in_the_nearest_phone() {
    let s = start("budik-pocitac");
    let (line, mut events) = alarm_phone("a");
    s.phones.add(&line);
    s.say("nastav v telefonu budík na sedm");
    let wish = told(&mut events, "otevri").await;
    line.opened(id_of(&wish), Opened::Done);
    s.wait_for_text("Budík v telefonu je nastavený na 7:00.")
        .await;
    // Vzdálenější den Hodiny neumějí.
    s.say("vzbuď mě v telefonu za tři dny v sedm");
    s.wait_for_text("Budík v telefonu umím jen na nejbližší den, proto vám to připomenu sama.")
        .await;
    assert_eq!(s.tools.reminders.all()[0].text, "budíček");
    s.end().await;
}

#[tokio::test]
async fn alarm_without_time_is_completed_by_the_hour() {
    let s = start("budik-na-kdy");
    let (line, mut events) = alarm_phone("a");
    s.phone(&line, Order::Text("nastav v telefonu budík".into()));
    assert_eq!(told_text(&mut events).await, "Na kdy to má být?");
    s.phone(&line, Order::Text("na sedm".into()));
    let wish = told(&mut events, "otevri").await;
    assert_eq!((&wish["co"], &wish["hodina"]), (&"budik".into(), &7.into()));
    line.opened(id_of(&wish), Opened::Done);
    told_text(&mut events).await;

    s.say("nastav budík");
    s.wait_for_text("Na kdy to má být?").await;
    s.say("na sedm");
    s.wait_for_text("budíček").await;
    let all = s.tools.reminders.all();
    let label = s.tools.reminders.label(&all[0].id(), Now::local()).unwrap();
    assert!(label.contains("v 7:00"), "{label}");

    // U připomínky může být „na sedm“ cokoli, počítá se s ním jako dřív.
    s.api.push_message_stream(BetaMessage::mock("Nerozumím."));
    s.say("připomeň mi koupit mléko");
    s.wait_for_text("Na kdy to má být?").await;
    s.say("na sedm");
    s.wait_for_text("Nerozumím.").await;
    assert_eq!(s.tools.reminders.all().len(), 1);
    s.end().await;
}

#[tokio::test]
async fn alarm_set_in_the_phone_is_cancelled_there() {
    let s = start("budik-zrusit");
    let (line, mut events) = alarm_phone("a");
    let (old, mut old_events) = fake_phone("b");
    let in_phone = "Otevřela jsem budíky v telefonu, zrušit se musí tam.";
    s.phone(&line, Order::Text("zruš budík".into()));
    let wish = told(&mut events, "otevri").await;
    assert_eq!(wish["co"], "budiky");
    line.opened(id_of(&wish), Opened::Done);
    assert_eq!(told_text(&mut events).await, in_phone);

    let now = Now::local();
    let eight = (now.stamp().div_euclid(86_400) + 1) * 86_400 + 8 * 3600;
    let once = when::Repeat::Jednou;
    let reminders = &s.tools.reminders;
    reminders.add(eight, "budíček", once, false, now).unwrap();
    s.phone(&line, Order::Text("zruš budík na sedm".into()));
    let wish = told(&mut events, "otevri").await;
    assert_eq!(wish["co"], "budiky");
    line.opened(id_of(&wish), Opened::Done);
    assert_eq!(told_text(&mut events).await, in_phone);

    // Počítač a starší aplikace budíky v telefonu neotevřou.
    s.say("zruš budík na sedm");
    s.wait_for_shown("Takovou připomínku nemám").await;
    s.phone(&old, Order::Text("zruš budík na sedm".into()));
    assert!(
        told_text(&mut old_events)
            .await
            .contains("Takovou připomínku nemám")
    );
    assert_eq!(reminders.all().len(), 1);

    s.phone(&line, Order::Text("zruš budík".into()));
    assert!(told_text(&mut events).await.contains("Zrušeno"));
    assert!(reminders.all().is_empty());

    // Budík v počítači se v telefonu nehledá, ani když v počítači žádný není.
    s.phone(&line, Order::Text("zruš budík v počítači".into()));
    assert!(told_text(&mut events).await.contains("Žádné připomínky"));
    reminders.add(eight, "budíček", once, false, now).unwrap();
    s.phone(&line, Order::Text("zruš budík v počítači".into()));
    assert!(told_text(&mut events).await.contains("Zrušeno"));
    assert!(reminders.all().is_empty());
    s.end().await;
}

#[tokio::test]
async fn stopwatch_is_not_music_nor_a_timer() {
    let s = start("stopky");
    s.say("spusť stopky");
    s.wait_for_text("Stopky běží.").await;
    s.say("zastav stopky");
    s.wait_for_text("Zastavila jsem stopky, máte na nich").await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.say("vynuluj stopky a ztlum zvuk");
    s.wait_for_text("Stopky jsou vynulované.").await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["volume Mute"]);
    // Z telefonu jsou to pořád stopky Luny, i s hudbou v telefonu.
    let (line, mut events) = alarm_phone("a");
    line.set_opens_here();
    s.phone(&line, Order::Text("pusť stopky v telefonu".into()));
    assert_eq!(told_text(&mut events).await, "Stopky běží.");
    s.end().await;
}

#[tokio::test]
async fn speculative_sentence_forgets_once() {
    let s = start("domysleni-zapomina");
    for fact in ["Pracuje v Brně", "Má rád kávu", "Jezdí na kole"] {
        assert!(s.tools.memory.remember_from_talk(fact).unwrap());
    }
    let shown = vec![Action::Screen(crate::tools::Screen::Desktop)];
    assert!(s.tools.learned.teach("jdeme pracovat", shown).unwrap());
    let text = "to si nepamatuj";
    let _ = s.input.send(Input::Voice(Voice::KeyDown));
    let _ = s.input.send(Input::Voice(Voice::Likely(text.into())));
    let _ = s.input.send(Input::Voice(Voice::Text(text.into())));
    s.wait_for_text("Zapomenuto: Jezdí na kole.").await;
    assert_eq!(
        s.tools.memory.facts().unwrap(),
        ["Pracuje v Brně", "Má rád kávu"]
    );
    s.say("zapomeň povel jdeme pracovat");
    s.wait_for_text("Povel „jdeme pracovat“ je pryč.").await;
    let shown = vec![Action::Screen(crate::tools::Screen::Desktop)];
    assert!(s.tools.learned.teach("jdeme pracovat", shown).unwrap());
    s.say("to jsem nechtěl");
    s.wait_for_text("Omlouvám se. Příště to tak dělat nebudu.")
        .await;
    assert!(!s.tools.learned.knows("jdeme pracovat"));
    assert!(s.api.requests().is_empty());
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

/// Model větu bere jako práci v okně, pravidlo ho ale předběhne.
#[tokio::test]
async fn loudness_does_not_wait_for_the_model() {
    let s = start_with("hlasitost-pravidlo", Some(r#"{"akce":"claude"}"#));
    for (text, done) in [
        ("Vypni mi ten zvuk, prosím.", "volume Mute"),
        ("Ztlum to úplně", "volume Mute"),
        ("Zruš ztlumení", "volume Unmute"),
        ("Trochu to ztiš", "volume Down"),
    ] {
        s.fake.0.lock().unwrap().clear();
        s.say(text);
        s.wait_for(State::Done).await;
        assert_eq!(*s.fake.0.lock().unwrap(), [done], "{text}");
        s.say("stačí");
        s.wait_for(State::Idle).await;
    }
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
async fn permission_lasts_until_it_is_taken_back() {
    let s = start("povoleni");
    let opened = || s.fake.0.lock().unwrap().len();
    s.say("otevři registry editor");
    s.wait_for(State::Confirm).await;
    s.say("Souhlasím.");
    s.wait_for_text("Registry").await;
    s.say("co máš povolené?");
    s.wait_for_text("smím: otevírat Registry Editor").await;
    // Podruhé už se neptá.
    s.say("otevři registry editor");
    s.wait_for_text("Otevírám").await;
    assert_eq!(opened(), 2);
    // Nový rozhovor povolení nezruší, výslovné odvolání ano.
    let _ = s.input.send(Input::NewConversation);
    s.say("už nesmíš otevírat registry editor");
    s.wait_for_text("Všechna povolení jsou zrušená").await;
    s.say("otevři registry editor");
    s.wait_for(State::Confirm).await;
    assert_eq!(opened(), 2);
    s.say("ne");
    s.end().await;
}

#[tokio::test]
async fn permission_is_taken_back_even_during_a_question() {
    let s = start("povoleni-v-otazce");
    s.say("zavři spotify");
    s.wait_for(State::Confirm).await;
    s.say("souhlasím");
    s.wait_for(State::Done).await;
    s.say("otevři registry editor");
    s.wait_for(State::Confirm).await;
    s.say("Zruš všechna povolení.");
    s.wait_for_text("Všechna povolení jsou zrušená").await;
    assert!(s.tools.grants.all().is_empty());
    // Otázka tím dostala zápornou odpověď.
    let done = s.fake.0.lock().unwrap().clone();
    assert!(!done.iter().any(|a| a.starts_with("app ")), "{done:?}");
    s.end().await;
}

#[tokio::test]
async fn whole_kind_is_allowed_only_when_asked_for() {
    let s = start("povoleni-druh");
    let ask = |app: &str| s.say(&format!("zavři {app}"));
    ask("spotify");
    s.wait_for(State::Confirm).await;
    s.say("souhlasím");
    s.wait_for(State::Done).await;
    s.say("a příště už se neptej");
    s.wait_for_text("zavírat aplikace").await;
    let _ = s.input.send(Input::NewConversation);
    ask("spotify");
    s.wait_for(State::Done).await;
    // Vypnutí se nepamatuje, ani když si o to uživatel řekne.
    s.say("vypni počítač");
    s.wait_for(State::Confirm).await;
    s.say("Souhlasím a už se neptej.");
    s.wait_for_text("za 15 sekund").await;
    s.say("nech to být");
    s.wait_for_text("zrušené").await;
    s.say("vypni počítač");
    s.wait_for(State::Confirm).await;
    assert!(!s.tools.cancel_power());
    s.say("ne");
    s.end().await;
}

#[tokio::test]
async fn shutdown_needs_the_firm_word_and_can_be_stopped() {
    let s = start("vypnuti");
    s.say("vypni počítač");
    s.wait_for(State::Confirm).await;
    // „Ano“ nestačí, ale otázka platí dál.
    s.say("ano");
    s.wait_for_state_text(State::Confirm, "souhlasím").await;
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
    s.say("Luno, připrav mi prosím poslechový koutek.");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.fake.0.lock().unwrap()[3..], first[..]);
    assert_eq!(s.api.requests().len(), 1);
    s.end().await;
}

#[tokio::test]
async fn luna_learns_from_a_second_try() {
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
async fn luna_learns_from_a_second_try_in_english() {
    let s = start_with("pouceni-z-anglictiny", Some("ANO"));
    for (kind, text) in [
        ("uživatel", "Open my browser."),
        ("chyba", "na tohle potřebuji Claude"),
        ("uživatel", "Open Chrome."),
        ("akce", "Otevírám Google Chrome."),
        ("uživatel", "Open the flux capacitor."),
        ("chyba", "na tohle potřebuji Claude"),
        ("uživatel", "Open it."),
        ("chyba", "na tohle potřebuji Claude"),
        ("uživatel", "Open Chrome."),
        ("akce", "Otevírám Google Chrome."),
    ] {
        s.tools.db.record(kind, text);
    }
    s.say("vyhodnoť rozhovory");
    s.wait_for_text("„Open my browser“ znamená „Open Chrome“")
        .await;
    s.wait_for_text("flux capacitor").await;
    assert!(!s.tools.learned.knows("Open it."));
    s.end().await;
}

/// Ohlédnutí běží česky, hlášení, o které si uživatel řekl anglicky, je anglické celé.
#[tokio::test]
async fn english_review_tells_what_was_learned_in_english() {
    let s = start_with("pouceni-anglicky", Some("ANO"));
    for (kind, text) in [
        ("uživatel", "Otevři můj prohlížeč."),
        ("chyba", "na tohle potřebuji Claude"),
        ("uživatel", "Otevři Chrome."),
        ("akce", "Otevírám Google Chrome."),
    ] {
        s.tools.db.record(kind, text);
    }
    s.say("review our conversations");
    let (said, lang) = voiced(&s, "What I take from it").await;
    assert!(
        said.ends_with("“Otevři můj prohlížeč” means “Otevři Chrome”."),
        "{said}"
    );
    assert_eq!(lang, Some(Lang::En));
    // Do záznamu a do okna jde poučení česky.
    let reports: Vec<Report> = s.tools.db.load(reflection::REPORTS).unwrap();
    assert_eq!(
        reports[0].nove,
        ["„Otevři můj prohlížeč“ znamená „Otevři Chrome“."]
    );
    s.end().await;
}

#[tokio::test]
async fn user_teaches_corrects_and_asks_what_was_learned() {
    let s = start("uceni");
    s.say("když řeknu pracovní režim, otevři Spotify a Chrome a ztlum zvuk");
    s.wait_for_text("pamatuji").await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.say("Luno, pracovní režim.");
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
    s.wait_for_shown("souhlasím").await;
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
    assert_eq!(s.tools.run(&remember).unwrap(), NOT_SAVED.now());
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
    s.say("Luno, kdo napsal drama RUR?");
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
        let _ = s.input.send(Input::Answer {
            question,
            yes,
            lasting: false,
        });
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
    for text in ["Ano.", "Ano, udělej to.", "Jo, proveď to.", "Potvrzuji."] {
        assert!(is_consent(text), "{text}");
    }
    for text in [
        "Jo.",
        "Ano, ale až zítra.",
        "Neprováděj to.",
        "Neudělej to.",
        "Zavři okno.",
        "Zavři ho.",
        "",
    ] {
        assert!(!is_consent(text), "{text}");
    }
    assert!(is_repeated("Zavři ho.", "Mám ukončit Discord?"));
    for question in [
        "Kvůli tomu pošlu Claudovi text ze schránky. Můžu?",
        "Mám přidat úkol: ukončit smlouvu?",
        "Mám zrušit časovače?",
    ] {
        assert!(!is_repeated("Zavři to.", question), "{question}");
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
async fn english_yes_outside_a_question_runs_nothing() {
    let asked = |s: &Setup| {
        let found = s.tools.db.search("", None, 99).unwrap();
        found.iter().any(|e| e.kind == "souhlas")
    };
    for (i, text) in ["yes", "go ahead", "I agree"].into_iter().enumerate() {
        let s = start(&format!("anglicke-ano-bez-otazky-{i}"));
        s.say(text);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(s.fake.0.lock().unwrap().is_empty(), "{text}");
        assert!(!asked(&s), "{text}");
        s.end().await;
    }
    // Ani propadlá nabídka se anglickým ano neoživí.
    let (mut a, _api, fake) = offering("anglicke-ano-po-nabidce");
    tokio::time::pause();
    tokio::time::advance(plan::OFFER).await;
    tokio::time::resume();
    a.expire_offer();
    assert!(a.errand.is_none());
    for text in ["yes", "go ahead", "I agree"] {
        a.hear(text).await;
    }
    assert!(a.errand.is_none());
    assert!(fake.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn firm_question_needs_i_agree() {
    let s = start("anglicka-odinstalace");
    s.say("odinstaluj stará hra");
    s.wait_for(State::Confirm).await;
    s.say("yes");
    s.wait_for_shown("souhlasím").await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.say("I agree");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let expected = r"launch C:\Hry\Stará hra\unins000.exe [/x]";
    assert_eq!(*s.fake.0.lock().unwrap(), [expected]);
    s.end().await;

    let s = start("anglicke-zruseni");
    s.say("odinstaluj stará hra");
    s.wait_for(State::Confirm).await;
    s.say("cancel");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    assert!(s.api.requests().is_empty());
    assert!(records(&s).contains("nepovoleno: "), "{}", records(&s));
    s.end().await;
}

#[tokio::test]
async fn english_consent_needs_the_voice_of_the_user() {
    let s = start("cizi-anglicky-souhlas");
    let _ = s.tools.memory.remember("Pes je Rex", &[]);
    s.api.push_message_stream(forget());
    s.api
        .push_message_stream(BetaMessage::mock("Jak si přejete."));
    s.say("zapomeň na psa");
    s.wait_for(State::Confirm).await;
    for whose in [Whose::Other, Whose::Unsure] {
        s.ear.hears(whose);
        s.say("yes");
        s.wait_for_state_text(State::Confirm, "nepoznala").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(s.tools.memory.facts().unwrap().len(), 1);
    }
    s.ear.hears(Whose::Owner);
    s.say("yes");
    s.wait_for(State::Done).await;
    assert!(s.tools.memory.facts().unwrap().is_empty());
    s.end().await;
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

/// Okno Chromu se stránkou a tlačítky.
fn chrome_page(buttons: &[&str]) -> crate::screen::View {
    use crate::screen::{Element, Kind, View};
    let element = |kind, name: &str| Element {
        kind,
        name: name.into(),
        visible: true,
        enabled: true,
        ..Element::default()
    };
    let mut elements = vec![element(Kind::Text, "Dnes bude celý den pěkně.")];
    elements.extend(buttons.iter().map(|b| element(Kind::Button, b)));
    View {
        window: 1,
        app: "chrome".into(),
        elements,
        ..View::default()
    }
}

const SWITCHED: &str = "window Some(\"Google Chrome\") Front";

/// Řekne větu, na případnou otázku odpoví a vrátí, co se provedlo.
async fn done_after(s: &Setup, text: &str, reply: Option<&str>) -> Vec<String> {
    s.say(text);
    if let Some(reply) = reply {
        s.wait_for(State::Confirm).await;
        assert!(s.fake.0.lock().unwrap().is_empty(), "{text}");
        s.say(reply);
        // Druhá otázka už přijít nesmí.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    for _ in 0..200 {
        if matches!(s.hud.state(), State::Done | State::Error | State::Confirm) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_ne!(s.hud.state(), State::Confirm, "{text}: {}", s.hud.text());
    s.fake.0.lock().unwrap().clone()
}

/// Připraví odpověď Clauda, který dostane větu, na kterou tu pravidla nestačí.
fn claude_answers(s: &Setup) {
    let answer = BetaMessage::mock("Odpovídá Claude.");
    s.api.push_message_stream(answer);
}

fn is_told(s: &Setup, text: &str) -> bool {
    s.feed.entries().iter().any(|e| e.text.contains(text))
}

#[tokio::test]
async fn three_commands_run_and_go_back_together() {
    let s = start("tri-povely");
    let text = "Otevři Chrome, dej ho doleva a ztlum hudbu";
    let left = "window Some(\"Google Chrome\") Left";
    let wanted = ["app Google Chrome", SWITCHED, left, "volume Mute"];
    assert_eq!(done_after(&s, text, None).await, wanted);
    s.fake.0.lock().unwrap().clear();
    s.say("vrať to zpátky");
    s.wait_for_text("Hlasitost je zpátky").await;
    assert_eq!(
        *s.fake.0.lock().unwrap(),
        [
            "volume Set(70)",
            "volume Unmute",
            "window 5 back",
            "close Google Chrome"
        ]
    );
    assert!(s.api.requests().is_empty());
    s.end().await;
}

#[tokio::test]
async fn pronoun_never_reaches_into_an_earlier_talk() {
    let s = start("ho-v-jedne-vete");
    s.tools.notice_app("co umí Chrome");
    let done = done_after(&s, "Zavři Spotify a dej ho doleva", Some("ano")).await;
    assert_eq!(done, ["close Spotify", "window Some(\"Spotify\") Left"]);
    assert!(s.api.requests().is_empty());
    s.end().await;
    for (name, text) in [
        ("ho-odjinud", "Ztlum zvuk a zavři ho"),
        ("to-odjinud", "ztlum zvuk a zavři to"),
    ] {
        let s = start(name);
        s.tools.notice_app("co hraje Spotify");
        claude_answers(&s);
        assert!(done_after(&s, text, None).await.is_empty(), "{text}");
        assert_eq!(s.api.requests().len(), 1, "{text}");
        s.end().await;
    }
}

#[tokio::test]
async fn window_that_never_opens_stops_the_rest() {
    let s = start("okno-se-neotevre");
    *s.fake.8.lock().unwrap() = usize::MAX;
    let text = "Otevři Chrome, dej ho doleva a ztlum hudbu";
    assert_eq!(done_after(&s, text, None).await, ["app Google Chrome"]);
    let told = "Otevírám Google Chrome. Druhý povel se nepovedl: Google Chrome se do deseti \
                sekund neotevřel. Další jsem už neudělala.";
    assert!(is_told(&s, told), "{:?}", s.feed.entries());
    s.end().await;

    // Na pomalé okno se počká.
    let s = start("okno-pomalu");
    *s.fake.8.lock().unwrap() = 2;
    let done = done_after(&s, "Otevři Chrome a dej ho doleva", None).await;
    assert_eq!(done.len(), 3, "{done:?}");
    s.end().await;

    // Po posledním povelu už žádný další nezbývá.
    let s = start("okno-posledni");
    *s.fake.8.lock().unwrap() = usize::MAX;
    done_after(&s, "Otevři Chrome a dej ho doleva", None).await;
    assert!(is_told(&s, "neotevřel.") && !is_told(&s, "Další jsem už"));
    s.end().await;
}

/// Otázka zavírané aplikace je vepředu. Text ani klávesa z téže věty jí nesmějí odpovědět.
#[tokio::test]
async fn question_of_a_closed_app_stops_the_rest() {
    use crate::dialog::{Question, Reply};
    let front = "window Some(\"Spotify\") Front";
    for (i, (text, wanted, whole)) in [
        (
            "zavři Spotify a napiš sem ahoj",
            &["close Spotify"][..],
            false,
        ),
        (
            "zavři Spotify a maximalizuj okno",
            &["close Spotify"],
            false,
        ),
        (
            "zavři Spotify, ztlum zvuk a obnov stránku",
            &["close Spotify", "volume Mute"],
            false,
        ),
        // Otázka je v okně, které se tím dá dopředu.
        (
            "zavři Spotify, přepni na Spotify a obnov stránku",
            &["close Spotify", front],
            false,
        ),
        (
            "zavři Spotify, přepni na Chrome a obnov stránku",
            &["close Spotify", SWITCHED, SWITCHED, "key Reload"],
            true,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let s = start(&format!("otazka-pri-zavreni-{i}"));
        *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
        s.fake.4.lock().unwrap().push(Question::Save);
        assert_eq!(done_after(&s, text, Some("ano")).await, wanted, "{text}");
        assert!(is_told(&s, "Spotify má neuložené změny."), "{text}");
        let stopped = is_told(&s, "povel se nepovedl: vepředu je otázka aplikace Spotify.");
        assert_eq!(stopped, !whole, "{text}: {:?}", s.feed.entries());
        // Odpovědět jde dál.
        assert_eq!(s.tools.dialog_reply("Neukládej."), Some(Reply::Discard));
        s.end().await;
    }

    // Starší otázka, kterou už uživatel vyřídil sám, nevadí.
    let s = start("otazka-starsi");
    *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
    s.fake.4.lock().unwrap().push(Question::Save);
    s.tools.run(&Action::CloseApp("Spotify".into())).unwrap();
    s.fake.0.lock().unwrap().clear();
    let done = done_after(&s, "zavři Spotify a obnov stránku", Some("ano")).await;
    assert_eq!(done, ["close Spotify", "key Reload"]);
    s.end().await;
}

/// „Ticho“ při čekání na okno zastaví i zbytek věty.
#[tokio::test]
async fn stop_during_the_wait_stops_the_rest() {
    let s = start("ticho-pri-cekani");
    *s.fake.8.lock().unwrap() = usize::MAX;
    s.say("Otevři Chrome, dej ho doleva a ztlum hudbu");
    for _ in 0..2000 {
        if !s.fake.0.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_ne!(s.hud.state(), State::Idle);
    let _ = s.input.send(Input::Stop);
    while s.hud.state() != State::Idle {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    // Okno se objeví až po zastavení.
    *s.fake.8.lock().unwrap() = 0;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["app Google Chrome"]);
    s.end().await;
}

#[tokio::test]
async fn several_commands_run_all_or_none() {
    let s = start("sest-povelu");
    claude_answers(&s);
    let six = "zesil, zeslab, zesil, zeslab, zesil a ztlum zvuk";
    assert!(done_after(&s, six, None).await.is_empty());
    assert_eq!(s.api.requests().len(), 1);
    s.end().await;

    let s = start("pet-povelu");
    let five = "zesil, zeslab, zesil, zeslab a ztlum zvuk";
    assert_eq!(done_after(&s, five, None).await.len(), 5);
    s.end().await;

    let s = start("otazka-uprostred");
    s.say("zesil, zavři Spotify a ztlum zvuk");
    s.wait_for(State::Confirm).await;
    s.say("ne");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.end().await;

    for (name, text, reply, wanted) in [
        (
            "slozka-a-zavrit",
            "otevři Dokumenty a zavři Spotify",
            Some("ano"),
            ["place shell:Personal", "close Spotify"],
        ),
        (
            "zalozka-a-zvuk",
            "zavři záložku, ztlum zvuk",
            None,
            ["tab Close(None)", "volume Mute"],
        ),
    ] {
        let s = start(name);
        assert_eq!(done_after(&s, text, reply).await, wanted, "{text}");
        assert!(s.api.requests().is_empty());
        s.end().await;
    }
}

/// Po jiné akci se nedá předem říct, co bude vepředu. Co tabulka nejmenuje, nesmí.
#[test]
fn only_named_actions_fit_after_a_change() {
    use crate::tools::{PageKey, Place, Screen, Volume};
    let app = |name: &str| Some(name.to_string());
    let window = |app, place| Action::Window { app, place };
    let open = || Action::OpenApp("Word".into());
    let page = || Action::OpenUrl("https://a.cz".into());
    let click = || Action::Click(Target::Named("Další".into()));
    let (down, reload) = (PageKey::Down, PageKey::Reload);
    for (before, next, fits) in [
        (vec![], click(), true),
        (vec![], Action::PressKey(PageKey::Enter), true),
        (vec![Action::Volume(Volume::Up)], click(), true),
        (vec![Action::PressKey(down)], click(), true),
        (vec![Action::PressKey(down), click()], click(), false),
        (vec![Action::ReadAloud], click(), false),
        (vec![window(None, Place::Maximized)], click(), false),
        (vec![Action::Screen(Screen::Desktop)], click(), false),
        (vec![Action::Screen(Screen::Lock)], Action::ReadAloud, false),
        (
            vec![Action::Screen(Screen::Desktop)],
            Action::PressKey(reload),
            true,
        ),
        // Otevření platí do konce věty, i když po něm přišlo přepnutí nebo zavření.
        (
            vec![open(), window(app("Excel"), Place::Front)],
            Action::PressKey(reload),
            false,
        ),
        (
            vec![open(), Action::CloseApp("Excel".into())],
            Action::PressKey(reload),
            false,
        ),
        (vec![page(), open()], window(None, Place::Left), false),
        (vec![page(), open()], window(app("Word"), Place::Left), true),
        (vec![open(), page()], Action::Volume(Volume::Up), true),
    ] {
        assert_eq!(fits_after(&before, &next), fits, "{before:?} → {next:?}");
    }
}

/// Mazání povelu se v delší větě nesmí spustit.
#[tokio::test]
async fn learned_command_survives_a_longer_sentence() {
    let s = start("smazat-povel-ve-vete");
    let action = Action::Volume(crate::tools::Volume::Up);
    s.tools.learned.teach("kafe", vec![action]).unwrap();
    claude_answers(&s);
    let text = "ztlum zvuk a smaž povel kafe";
    assert!(done_after(&s, text, None).await.is_empty());
    assert!(s.tools.learned.knows("kafe"));
    s.end().await;
}

#[tokio::test]
async fn window_step_next_to_another_command() {
    for (name, text, wanted) in [
        (
            "krok-a-zvuk",
            "Klikni na Další a ztlum zvuk",
            &["click Další", "volume Mute"][..],
        ),
        (
            "zvuk-a-krok",
            "ztlum zvuk a sjeď dolů",
            &["volume Mute", "key Down"],
        ),
        (
            "posun-klik-zvuk",
            "sjeď dolů, klikni na Další a ztlum zvuk",
            &["key Down", "click Další", "volume Mute"],
        ),
        (
            "az-na-konec",
            "sjeď až na konec stránky a ztlum zvuk",
            &["key Bottom", "volume Mute"],
        ),
        (
            "jdi-az-na-konec",
            "jdi až na konec stránky a ztlum zvuk",
            &["key Bottom", "volume Mute"],
        ),
        (
            "az-uplne-na-konec",
            "sjeď až úplně na konec stránky prosím a ztlum zvuk",
            &["key Bottom", "volume Mute"],
        ),
    ] {
        let s = start(name);
        *s.fake.1.lock().unwrap() = chrome_page(&["Další", "Košík"]);
        assert_eq!(done_after(&s, text, None).await, wanted, "{text}");
        assert!(s.api.requests().is_empty(), "{text}");
        s.end().await;
    }

    let s = start("krok-bez-tlacitka");
    *s.fake.1.lock().unwrap() = chrome_page(&["Košík"]);
    claude_answers(&s);
    let text = "Klikni na Další a ztlum zvuk";
    assert!(done_after(&s, text, None).await.is_empty());
    assert_eq!(s.api.requests().len(), 1);
    s.end().await;

    let model = Some(r#"{"krok":"hotovo","cislo":0,"text":"Hotovo."}"#);
    for (name, text, wanted) in [
        (
            "kroky-a-zvuk",
            "klikni na Další, klikni na Košík a ztlum zvuk.",
            "Hotovo. Neudělala jsem: ztlum zvuk.",
        ),
        (
            "kroky-a-ukoly",
            "klikni na Další, klikni na Košík a přidej úkoly koupit chleba a zaplatit nájem",
            "Hotovo. Neudělala jsem: přidej úkoly koupit chleba a zaplatit nájem.",
        ),
        ("jen-kroky", "sjeď dolů a zmáčkni Další", "Hotovo."),
        (
            "jen-zalozky",
            "přepni v prohlížeči na tu záložku se seriálem a pusť další díl",
            "Hotovo.",
        ),
    ] {
        let s = start_with(name, model);
        *s.fake.1.lock().unwrap() = chrome_page(&["Další", "Košík"]);
        let done = done_after(&s, text, None).await;
        assert_eq!(s.hud.text(), wanted, "{text}");
        assert!(!done.iter().any(|d| d.starts_with("volume")), "{done:?}");
        assert!(s.api.requests().is_empty(), "{text}");
        s.end().await;
    }
}

/// Věty, které se nesmějí provést ani zčásti. Bez místního modelu je dostane Claude.
async fn go_to_claude(name: &str, texts: &[&str]) {
    for (i, text) in texts.iter().enumerate() {
        let s = start(&format!("{name}-{i}"));
        *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
        claude_answers(&s);
        let done = done_after(&s, text, None).await;
        assert!(done.is_empty(), "{text}: {done:?}");
        assert_eq!(s.api.requests().len(), 1, "{text}");
        s.end().await;
    }
}

#[tokio::test]
async fn opened_window_takes_only_placing() {
    go_to_claude(
        "po-otevreni",
        &[
            "otevři Chrome a zavři záložku",
            "otevři Chrome a obnov stránku",
            "otevři Chrome, dej ho doleva a obnov stránku",
            "otevři Chrome a přečti stránku",
            "otevři Chrome a napiš sem ahoj",
            "otevři Chrome a klikni na Další",
            "otevři stažené soubory a dej to doleva",
            "otevři stránku seznam.cz a maximalizuj okno",
            // Zájmeno po složce nebo stránce už neukazuje na dřívější aplikaci.
            "Dej Spotify doleva, otevři stažené soubory a dej to doprava",
            "otevři Chrome, otevři stažené soubory a zavři to",
            "Dej Spotify doleva, otevři stránku seznam.cz a dej ho doprava",
        ],
    )
    .await;
    for (name, text, wanted) in [
        (
            "otevrit-roztahnout",
            "otevři Chrome a maximalizuj okno",
            &["app Google Chrome", SWITCHED, "window None Maximized"][..],
        ),
        (
            "slozka-a-okno",
            "otevři stažené soubory a dej Spotify doleva",
            &["place shell:Downloads", "window Some(\"Spotify\") Left"],
        ),
        (
            "slozka-a-jeho-okno",
            "otevři stažené soubory, dej Spotify doleva a maximalizuj ho",
            &[
                "place shell:Downloads",
                "window Some(\"Spotify\") Left",
                "window Some(\"Spotify\") Maximized",
            ],
        ),
    ] {
        let s = start(name);
        assert_eq!(done_after(&s, text, None).await, wanted, "{text}");
        assert!(s.api.requests().is_empty());
        s.end().await;
    }
}

#[tokio::test]
async fn page_commands_stay_after_a_switch_or_a_close() {
    const PAGE: &str = "Dnes bude celý den pěkně.";
    let left = "window Some(\"Google Chrome\") Left";
    let twice = |then: &'static str| vec![SWITCHED, SWITCHED, then];
    let closed = |then: &'static str| vec!["close Spotify", then];
    let cases = [
        ("Přepni na Chrome a obnov stránku", twice("key Reload")),
        ("Přepni na Chrome a zavři záložku", twice("tab Close(None)")),
        ("přepni na Chrome a zavři kartu", twice("tab Close(None)")),
        (
            "přepni na Chrome a vrať se o stránku zpět",
            twice("key Back"),
        ),
        ("přepni na Chrome a stiskni escape", twice("key Escape")),
        (
            "Přepni na Chrome a přečti stránku",
            vec![SWITCHED, SWITCHED],
        ),
        ("přepni na Chrome a napiš sem ahoj", twice("write : ahoj")),
        (
            "přepni na Chrome a ztlum zvuk",
            vec![SWITCHED, "volume Mute"],
        ),
        (
            "dej Chrome doleva a obnov stránku",
            vec![left, "key Reload"],
        ),
        (
            "minimalizuj okno a obnov stránku",
            vec!["window None Minimized", "key Reload"],
        ),
        ("zavři Spotify a obnov stránku", closed("key Reload")),
        ("zavři Spotify a přečti stránku", vec!["close Spotify"]),
        ("zavři Spotify a napiš sem ahoj", closed("write : ahoj")),
        (
            "zavři Spotify, přepni na Chrome a obnov stránku",
            vec!["close Spotify", SWITCHED, SWITCHED, "key Reload"],
        ),
    ];
    for (i, (text, wanted)) in cases.iter().enumerate() {
        let asks = text.starts_with("zavři");
        let s = start(&format!("po-prepnuti-{i}"));
        *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
        let done = done_after(&s, text, asks.then_some("ano")).await;
        assert_eq!(done, *wanted, "{text}");
        assert_eq!(is_told(&s, PAGE), text.contains("přečti"), "{text}");
        assert!(s.api.requests().is_empty(), "{text}");
        s.end().await;
        if asks {
            let s = start(&format!("po-prepnuti-ne-{i}"));
            *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
            s.say(text);
            s.wait_for(State::Confirm).await;
            s.say("ne");
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(s.fake.0.lock().unwrap().is_empty(), "{text}");
            s.end().await;
        }
    }
}

#[tokio::test]
async fn saving_answers_the_closed_app_first() {
    use crate::dialog::Question;
    let s = start("uloz-to");
    *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
    assert_eq!(done_after(&s, "ulož to", None).await, ["chord Ctrl+S"]);
    s.fake.0.lock().unwrap().clear();
    s.fake.4.lock().unwrap().push(Question::Save);
    s.tools.run(&Action::CloseApp("Spotify".into())).unwrap();
    s.say("ulož to");
    s.wait_for_text("už neběží").await;
    let done = s.fake.0.lock().unwrap().clone();
    assert_eq!(done, ["close Spotify", "answer Save"]);
    s.end().await;

    let s = start("uloz-pri-zavreni");
    *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
    claude_answers(&s);
    assert!(
        done_after(&s, "zavři vort a ulož to", None)
            .await
            .is_empty()
    );
    s.end().await;
}

#[tokio::test]
async fn shortcuts_follow_only_a_known_window() {
    for (i, (text, wanted)) in [
        (
            "otevři Chrome a vlož to",
            &["app Google Chrome", SWITCHED, "chord Ctrl+V"][..],
        ),
        (
            "přepni na Chrome a vlož to",
            &[SWITCHED, SWITCHED, "chord Ctrl+V"],
        ),
        (
            "klikni na Další a ulož to",
            &["click Další", "chord Ctrl+S"],
        ),
        (
            "označ všechno a zkopíruj to",
            &["chord Ctrl+A", "chord Ctrl+C"],
        ),
        (
            "maximalizuj okno a ulož to",
            &["window None Maximized", "chord Ctrl+S"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let s = start(&format!("zkratka-po-{i}"));
        *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
        assert_eq!(done_after(&s, text, None).await, wanted, "{text}");
        assert!(s.api.requests().is_empty(), "{text}");
        s.end().await;
    }
    go_to_claude(
        "zkratka-naslepo",
        &[
            "otevři Chrome a stiskni control shift S",
            "přepni na Chrome a stiskni control shift S",
            "přepni na Chrome a klikni pravým na Další",
            "přepni na Chrome a přetáhni Další na Další",
            "otevři stažené soubory a vyber všechno",
            "zavři Spotify a vlož to",
            "minimalizuj okno a vlož to",
            "stiskni windows E a vlož to",
        ],
    )
    .await;
}

#[tokio::test]
async fn last_window_change_decides() {
    let s = start("posledni-okno");
    *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
    let text = "zavři Spotify, přepni na Chrome a vlož to";
    let done = done_after(&s, text, Some("ano")).await;
    assert_eq!(done, ["close Spotify", SWITCHED, SWITCHED, "chord Ctrl+V"]);
    assert!(s.api.requests().is_empty());
    s.end().await;
    go_to_claude(
        "posledni-zavreni",
        &[
            "přepni na Chrome, zavři Spotify a vlož to",
            "otevři Chrome, zavři Spotify a vlož to",
            // Zvětšit jde i okno, které po zavření zbylo.
            "zavři Spotify, maximalizuj okno a vlož to",
        ],
    )
    .await;
}

/// Model by v okně, které zůstalo vepředu, našel třeba tlačítko „Vložit“.
#[tokio::test]
async fn shortcut_for_another_window_is_never_left_to_the_steps() {
    let model = Some(r#"{"akce":"claude","druh":"okno","krok":"klikni","cislo":1}"#);
    for (i, text) in [
        "minimalizuj okno a vlož to",
        "zavři Spotify a vlož to",
        "zavři spatyfaj a vlož to",
        "zavři Spotify a Chrome a vlož to",
        "přepni na Firefox a vlož to",
        "zavři Spotify a ukaž čísla",
        // Okno beze jména pravidla zavřít ani přepnout neumějí.
        "zavři okno a vlož to",
        "zavři to okno a ukaž čísla",
        "zavři to a vlož to",
        "zavřete okno a vlož to",
        "přepni okno a vlož to",
        "přepněte na Firefox a vlož to",
        "otevři okno a vlož to",
        "minimalizujte okno a vlož to",
        // Slova, která pravidla neznají.
        "zmenši okno a vlož to",
        "přejdi na Firefox a vlož to",
        "zminimalizuj okno a vlož to",
        "vrať se do Wordu a vlož to",
        "jdi do Firefoxu a ukaž čísla",
        // Okno zmizí i bez zavření.
        "odinstaluj Spotify a vlož to",
        "zamkni počítač a vlož to",
        "vrať to zpátky a vlož to",
    ]
    .into_iter()
    .enumerate()
    {
        let s = start_with(&format!("zkratka-kroky-{i}"), model);
        *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
        claude_answers(&s);
        assert!(done_after(&s, text, None).await.is_empty(), "{text}");
        assert_eq!(s.api.requests().len(), 1, "{text}");
        s.end().await;
    }
}

/// Kroky v okně pravé tlačítko neumějí, klikly by levým.
#[tokio::test]
async fn right_click_is_never_left_to_the_steps() {
    let model = Some(r#"{"krok":"klikni","cislo":1,"text":""}"#);
    let s = start_with("pravym-ne-levym", model);
    *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
    claude_answers(&s);
    let text = "přepni na Chrome a klikni pravým na Další";
    assert!(done_after(&s, text, None).await.is_empty());
    assert_eq!(s.api.requests().len(), 1);
    s.end().await;
    // Slovosled, který pravidla neznají.
    for (i, text) in [
        "klikni na Další pravým tlačítkem nahoře",
        "na Další klikni pravým",
        "použij pravé tlačítko a klikni na Další",
        "klikni pravou na Další",
        "klikni na Další pravou",
    ]
    .into_iter()
    .enumerate()
    {
        let s = start_with(&format!("pravym-jinak-{i}"), model);
        *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
        claude_answers(&s);
        assert!(done_after(&s, text, None).await.is_empty(), "{text}");
        assert_eq!(s.api.requests().len(), 1, "{text}");
        s.end().await;
    }
}

#[tokio::test]
async fn clicks_and_enter_wait_for_the_window() {
    go_to_claude(
        "klik-po-prepnuti",
        &[
            "přepni na Chrome a klikni na Další",
            "přepni na Chrome a stiskni enter",
            "přepni na Chrome a napiš do vyhledávání ahoj",
            "přepni na Chrome a napiš sem ahoj a odešli",
            "zavři Spotify a klikni na Další",
            "zavři Spotify a stiskni enter",
            "obnov stránku a zmáčkni Další",
        ],
    )
    .await;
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

#[tokio::test]
async fn routine_is_done_as_if_it_was_said() {
    let s = start("rutina");
    let plan = routines::Plan {
        at: Now::local().stamp() - 5,
        repeat: crate::when::Repeat::Denne,
        sentence: "ztlum zvuk".into(),
    };
    s.tools.routines.add(plan, Now::local()).unwrap();
    s.wait_for(State::Done).await;
    assert_eq!(s.tools.routines.due(Now::local()), None, "příště až zítra");
}

#[tokio::test]
async fn dictation_goes_to_the_named_window_and_survives_a_failure() {
    let s = start("diktovani-okno");
    s.say("Diktuj do Spotify: Dobrý den.");
    s.wait_for_shown("Dobrý den.").await;
    // S drženou klávesou je věta pořád diktát.
    let key = |text: &str| {
        let _ = s.input.send(Input::Voice(Voice::KeyDown));
        let _ = s.input.send(Input::Voice(Voice::Transcribing));
        let _ = s.input.send(Input::Voice(Voice::Text(text.into())));
    };
    key("Vypni počítač.");
    s.wait_for_shown("Vypni počítač.").await;
    // Co napsat nejde, se jen ohlásí a další věta se zase píše.
    key("4111 1111 1111 1111");
    s.wait_for(State::Error).await;
    key("Děkuji.");
    s.wait_for_shown("Děkuji.").await;
    key("Luno, zesil.");
    s.wait_for_state_text(State::Done, "40").await;
    let done = s.fake.0.lock().unwrap().clone();
    assert_eq!(
        done,
        [
            "window Some(\"Spotify\") Front",
            "dictate 0 Dobrý den.",
            "dictate 0  Vypni počítač.",
            "dictate 0  Děkuji.",
            "volume Up",
        ]
    );
}

#[tokio::test]
async fn dictated_sentences_are_typed_until_the_end() {
    let s = start("diktovani");
    s.say("Budu diktovat.");
    s.wait_for_shown("Diktujte").await;
    let dictate = |text: &str| {
        let _ = s.input.send(Input::Voice(Voice::KeyDown));
        let _ = s.input.send(Input::Voice(Voice::More(text.into())));
    };
    dictate("Dobrý den, posílám fakturu.");
    s.wait_for_shown("Dobrý den, posílám fakturu.").await;
    dictate("Vypni počítač.");
    s.wait_for_shown("Vypni počítač.").await;
    dictate("Smaž to.");
    s.wait_for_shown("Smazáno").await;
    // S oslovením je to povel i uprostřed diktátu.
    s.say("Zesil.");
    s.wait_for_state_text(State::Done, "40").await;
    dictate("Konec diktování.");
    s.wait_for_shown("Diktování končí").await;
    let done = s.fake.0.lock().unwrap().clone();
    assert_eq!(
        done,
        [
            "dictate 0 Dobrý den, posílám fakturu.",
            "dictate 0  Vypni počítač.",
            "dictate 15 ",
            "volume Up",
        ]
    );
    // Obsah diktátu v záznamu není.
    let log = s.tools.db.search("fakturu", None, 10).unwrap();
    assert!(log.is_empty(), "{:?}", log.len());
}

#[tokio::test]
async fn dictated_word_is_corrected_by_voice() {
    let s = start("diktovani-oprava");
    s.say("Budu diktovat.");
    s.wait_for_shown("Diktujte").await;
    let dictate = |text: &str| {
        let _ = s.input.send(Input::Voice(Voice::KeyDown));
        let _ = s.input.send(Input::Voice(Voice::More(text.into())));
    };
    dictate("Posílám fakturu.");
    s.wait_for_shown("Posílám fakturu.").await;
    dictate("Nahraď fakturu smlouvou.");
    s.wait_for_shown("Opraveno").await;
    // Co opravit nejde, řekne Luna doslova a diktování běží dál.
    dictate("Místo pondělí napiš úterý.");
    s.wait_for_shown("Slovo pondělí jsem v tomhle diktování nenapsala.")
        .await;
    dictate("Smaž poslední slovo.");
    s.wait_for_shown("Smazáno").await;
    let done = s.fake.0.lock().unwrap().clone();
    assert_eq!(
        done,
        [
            "dictate 0 Posílám fakturu.",
            "dictate 8 smlouvu.",
            "dictate 9 "
        ]
    );
    let log = s.tools.db.search("smlouv", None, 10).unwrap();
    assert!(log.is_empty(), "{:?}", log.len());
}

#[tokio::test]
async fn finished_work_is_announced() {
    let s = start("hlidani");
    *s.fake.6.lock().unwrap() = Some("PS C:\\> cargo build\nCompiling".into());
    s.say("Řekni mi, až doběhne sestavení.");
    s.wait_for_shown("Ozvu se").await;
    *s.fake.6.lock().unwrap() = Some("PS C:\\> cargo build\nFinished\nPS C:\\>".into());
    s.tools.check_watches();
    s.tools.check_watches();
    s.wait_for_shown("Příkaz v terminálu doběhl.").await;
    assert!(s.fake.0.lock().unwrap().contains(&"beep".to_string()));
}

#[tokio::test]
async fn weekly_summary_stays_out_of_the_conversation() {
    let s = start("tyden");
    s.tools.db.record("chyba", "tajná věc se nepovedla");
    s.say("Týdenní souhrn.");
    s.wait_for_shown("Za poslední týden").await;
    let log = s.tools.db.search("tajná", None, 10).unwrap();
    assert_eq!(log.len(), 1);
}

#[tokio::test]
async fn waiting_is_measured() {
    let s = start("tempo");
    for _ in 0..4 {
        s.say("kolik je hodin");
        s.wait_for(State::Done).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        s.hud.set(State::Idle, "");
    }
    s.api.push_message_stream(BetaMessage::mock("Dobrý večer."));
    s.say("jaké jsou dnes zprávy");
    s.wait_for(State::Done).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let report = s.tools.pace.report(Now::local()).unwrap();
    assert_eq!((report.count, report.by_claude), (5, 1));
    let week = crate::handoffs::overview(&s.tools.db, Now::local(), 1).unwrap();
    assert!(week.total == 1 && week.reasons[0].examples[0].0 == "jaké jsou dnes zprávy");
    s.end().await;
}

#[tokio::test]
async fn claude_desktop_asks_through_luna() {
    let s = start("claude-desktop-souhlas");
    for (said, allowed) in [("Ano", true), ("Ne", false)] {
        let (answer, reply) = oneshot::channel();
        let _ = s.input.send(Input::Desktop(crate::desktop::Asking {
            question: "Žádá o to Claude Desktop. Mám otevřít stránku?".into(),
            note: "stránka".into(),
            firm: false,
            answer,
        }));
        s.wait_for(State::Confirm).await;
        // Druhá žádost první otázku nepřebije.
        let (second, refused) = oneshot::channel();
        let _ = s.input.send(Input::Desktop(crate::desktop::Asking {
            question: "Jiná otázka?".into(),
            note: String::new(),
            firm: false,
            answer: second,
        }));
        assert!(refused.await.is_err());
        s.say(said);
        assert_eq!(reply.await, Ok(allowed));
        s.wait_for(State::Idle).await;
    }
}

#[tokio::test]
async fn answer_is_carried_to_the_claude_app() {
    let s = start("do-aplikace-claude");
    s.say("Pošli to do Clauda");
    s.wait_for_shown("nemám co předat").await;
    s.say("Napiš do Clauda, ať mi vysvětlí monády");
    s.wait_for_shown("připravené v Claudovi").await;
    let done = s.fake.0.lock().unwrap().join(" ");
    assert!(
        done.contains("claude://claude.ai/new?q=a%C5%A5%20mi"),
        "{done}"
    );
}

#[tokio::test]
async fn code_is_answered_locally_and_stays_private() {
    let answer = "Stačí sečíst obě čísla.\n\n```python\ndef secti(a, b):\n    return a + b\n```";
    let s = start_with("vyvoj", Some(answer));
    s.say("Napiš v Pythonu funkci, která sečte dvě čísla");
    s.wait_for_shown("Zbytek máte napsaný.").await;
    let shown = s
        .feed
        .entries()
        .iter()
        .map(|e| e.text.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(shown.contains("def secti"), "{shown}");
    assert_eq!(s.api.requests().len(), 0);

    // Telefon ukáže celou odpověď, přečte jen začátek.
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::Text("A v Pythonu bez parametrů?".into()));
    let answer = told(&mut events, "jarvis").await;
    assert_eq!(
        answer["cist"],
        "Stačí sečíst obě čísla. Zbytek máte napsaný."
    );
    assert!(answer["bloky"].to_string().contains("def secti"));

    // Kód ze schránky se ke Claudovi nedostane ani s další otázkou.
    s.tools.copy("fn tajna_funkce() {}").unwrap();
    s.say("Vysvětli mi tenhle kód ve schránce");
    s.wait_for_shown("Zbytek máte napsaný.").await;
    let kept = format!("{:?}", s.tools.db.search("", None, 100).unwrap());
    assert!(!kept.contains("tajna_funkce"), "{kept}");
}

#[tokio::test]
async fn question_from_the_claude_app_does_not_repeat_the_last_answer() {
    let s = start("claude-app-otazka");
    s.api.push_message_stream(BetaMessage::mock("Bude mír."));
    s.say("jaké jsou dnes zprávy");
    s.wait_for(State::Done).await;
    let kept = || {
        let all = s.tools.db.search("", None, 100).unwrap();
        format!("{all:?}").matches("Bude mír.").count()
    };
    assert_eq!(kept(), 1);
    let (answer, reply) = oneshot::channel();
    let _ = s.input.send(Input::Desktop(crate::desktop::Asking {
        question: "Žádá o to Claude Desktop. Mám otevřít stránku?".into(),
        note: "stránka".into(),
        firm: false,
        answer,
    }));
    s.wait_for(State::Confirm).await;
    s.say("ne");
    assert_eq!(reply.await, Ok(false));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(kept(), 1);
    s.end().await;
}

/// Odpověď se do historie uloží i s formátováním a po návratu na ni jde navázat.
#[tokio::test]
async fn older_talk_can_be_continued() {
    let s = start("historie-navazani");
    let formatted = "Stačí **dva kroky**:\n\n1. Otevřete složku.\n2. Spusťte `git pull`.";
    s.api.push_message_stream(BetaMessage::mock(formatted));
    s.say("jak si vezmu změny z gitu");
    let kept = || crate::history::talks(&s.tools.db, "").unwrap();
    for _ in 0..200 {
        let done = kept().first().map(|t| t.parts[0].1);
        if done.is_some_and(|last| last > 2) && s.hud.state() == State::Done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let first = kept().remove(0);
    let shown = crate::history::read(&s.tools.db, &first).unwrap();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown[1].text.contains("**dva kroky**") && shown[1].by_claude);

    let _ = s.input.send(Input::NewConversation);
    s.wait_for_text("Začínáme znovu").await;
    let _ = s.input.send(Input::Resume(first.clone()));
    s.wait_for_text("Pokračujeme").await;
    assert_eq!(s.feed.entries().len(), 2);
    s.api
        .push_message_stream(BetaMessage::mock("Ten nic nepřepíše."));
    s.say("Zeptej se Clauda, jestli je to bezpečné");
    s.wait_for_text("nepřepíše").await;
    let sent = format!("{:?}", s.api.requests().last().unwrap());
    assert!(sent.contains("dva kroky"), "{sent}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let now = kept();
    assert_eq!((now.len(), now[0].id(), now[0].said), (1, first.id(), 2));

    // Z telefonu jde navázat a začít znovu stejně, telefon se dozví, co má ukázat.
    let (line, mut sent) = crate::phone::tests::fake_phone("telefon-historie");
    let mut talk = async || loop {
        let message = sent.recv().await.unwrap().unwrap();
        if message["typ"] == "rozhovor" {
            return message["rozhovor"].clone();
        }
    };
    s.phone(&line, Order::Resume(first.id()));
    assert_eq!(talk().await, first.id());
    assert_eq!(s.feed.entries().len(), 4);
    s.phone(&line, Order::NewTalk);
    assert!(talk().await.is_null());
    for _ in 0..200 {
        if s.feed.entries().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(s.feed.entries().is_empty());
    s.end().await;
}

#[tokio::test]
async fn follow_up_on_private_code_stays_private() {
    let secret = "Tajne tak.\n\n```rust\nfn tajna_funkce() {}\n```";
    let s = start_with("vyvoj-navazani", Some(secret));
    s.tools.copy("fn tajna_funkce() {}").unwrap();
    s.say("Vysvětli mi tenhle kód ve schránce");
    s.wait_for_shown("Zbytek máte napsaný.").await;
    s.say("Přidej k tomu testy");
    // Navazující odpověď vychází ze stejného kódu.
    let mut kept = String::new();
    for _ in 0..100 {
        kept = format!("{:?}", s.tools.db.search("", None, 100).unwrap());
        if kept.contains("předchozí odpověď") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!kept.contains("tajna_funkce"), "{kept}");
    assert!(kept.contains("předchozí odpověď"), "{kept}");
    s.api.push_message_stream(BetaMessage::mock("Dobře."));
    s.say("Zeptej se Clauda na počasí na Marsu");
    s.wait_for_text("Dobře.").await;
    let sent = format!("{:?}", s.api.requests());
    assert!(
        !sent.contains("tajna_funkce") && !sent.contains("Tajne tak"),
        "{sent}"
    );
}

#[tokio::test]
async fn without_claude_code_the_local_model_answers_and_says_why() {
    let s = start_with("claude-code", Some("Stačí `a + b`."));
    s.tools
        .db
        .store()
        .change(|x| x.vyvoj_claude = true)
        .unwrap();
    s.say("Napiš v Pythonu funkci, která sečte dvě čísla");
    s.wait_for_shown("Stačí").await;
    let shown = format!(
        "{:?}",
        s.feed
            .entries()
            .iter()
            .map(|e| e.text.clone())
            .collect::<Vec<_>>()
    );
    assert!(shown.contains("Odpověděl místní model"), "{shown}");
    assert_eq!(s.api.requests().len(), 0);

    // Úpravy patří do okna Claude Code, bez projektu nemají kam.
    s.say("Oprav v Claude Code chybu v tom přihlášení");
    s.wait_for_shown("projekty").await;
    let home = std::env::temp_dir().join(format!("luna-projekty-{}", std::process::id()));
    std::fs::create_dir_all(home.join("RS.Kalkulacka")).unwrap();
    let path = home.to_string_lossy().into_owned();
    s.tools
        .db
        .store()
        .change(|x| x.vyvoj_slozka = path)
        .unwrap();
    s.say("Oprav v Claude Code chybu v projektu kalkulačka");
    s.wait_for_text("Zadala jsem to").await;
    let done = s.fake.0.lock().unwrap().clone();
    std::fs::remove_dir_all(&home).unwrap();
    let opened = "claude code RS.Kalkulacka: Oprav chybu v projektu kalkulačka";
    assert!(done.iter().any(|d| d == opened), "{done:?}");
    s.end().await;
}

/// Navazující věty ze sad na měření dostane k doplnění model. Pevný povel z nich smí být jen
/// otázka na chybějící údaj.
#[test]
fn related_sentences_reach_the_conversation() {
    let (tools, _) = fake_tools("navazujici");
    let talk = vec![("otázka".to_string(), "odpověď".to_string())];
    for file in ["rozhovory-ladeni", "rozhovory-kontrola"] {
        let cases = std::fs::read_to_string(format!("mereni/{file}.tsv")).unwrap();
        let cases = cases.lines().filter(|l| !l.starts_with('#'));
        for (talked, want) in cases.filter_map(|l| l.split_once('\t')) {
            let said = talked.rsplit(" => ").next().unwrap();
            // Čas, který zbývá, ví jen časovač.
            if want.trim() == "=" || said == "kolik zbývá" {
                continue;
            }
            let local = local::find(said, &tools);
            let left = matches!(local, None | Some(Local::AskWhen { .. }));
            assert!(left, "{said}: {local:?}");
            assert!(crate::context::may_follow(said, &talk), "{said}");
        }
    }
}

const SLOW: &str = "Dobry den, posilam";
const FIXED: &str = "Dobrý den, posílám fakturu.";

/// Rozdělaná oprava textu ve schránce, která chvíli trvá.
async fn with_long_work(name: &str) -> Setup {
    let s = start_on(
        name,
        Some(slow_model(SLOW, Duration::from_millis(700), FIXED)),
    );
    *s.fake.2.lock().unwrap() = format!("{SLOW} fakturu.");
    s.say("oprav text ve schránce");
    s.wait_for_state_text(State::Working, "Pracuji s textem")
        .await;
    s
}

async fn wait_for_clipboard(s: &Setup, text: &str) {
    for _ in 0..300 {
        if *s.fake.2.lock().unwrap() == text {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("schránka: {}", s.fake.2.lock().unwrap());
}

#[tokio::test]
async fn long_work_survives_other_sentences() {
    for (n, other) in ["Kolik je hodin?", "Pšt.", ""].into_iter().enumerate() {
        let s = with_long_work(&format!("stranou-{n}")).await;
        s.say(other);
        if n == 0 {
            s.wait_for_state_text(State::Done, "Je ").await;
            assert_ne!(*s.fake.2.lock().unwrap(), FIXED, "čas zazní hned");
        }
        wait_for_clipboard(&s, FIXED).await;
        s.wait_for_state_text(State::Done, "ve schránce").await;
        s.end().await;
    }
}

#[tokio::test]
async fn long_work_ends_only_by_an_order() {
    for (n, order) in ["Zruš to.", "Přestaň s tím překladem."]
        .into_iter()
        .enumerate()
    {
        let s = with_long_work(&format!("zrusit-{n}")).await;
        s.say(order);
        s.wait_for_state_text(State::Done, "zrušila").await;
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_ne!(*s.fake.2.lock().unwrap(), FIXED);
        s.end().await;
    }
}

/// Hotová práce nesmí zůstat v seznamu rozdělaných.
#[tokio::test]
async fn finished_work_leaves_the_list() {
    let s = with_long_work("seznam").await;
    let shown = async |want: usize| {
        for _ in 0..300 {
            if s.feed.working().len() == want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("prací je {}", s.feed.working().len());
    };
    shown(1).await;
    wait_for_clipboard(&s, FIXED).await;
    shown(0).await;
    s.end().await;
}

/// Tlačítko Zastavit je výslovné přání.
#[tokio::test]
async fn button_stops_long_work() {
    let s = with_long_work("tlacitko").await;
    let _ = s.input.send(Input::Stop);
    s.wait_for(State::Idle).await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_ne!(*s.fake.2.lock().unwrap(), FIXED);
    s.end().await;
}

#[tokio::test]
async fn sentence_is_completed_from_the_conversation() {
    let s = start_on("doplneni", Some(fake_model_with(vec![" zavři Spotify"])));
    s.say("Otevři Spotify.");
    s.wait_for_state_text(State::Done, "Spotify").await;
    s.say("Tak ji zase zavři.");
    s.wait_for_shown("ukončit Spotify").await;
    s.end().await;
}

/// „Pokračuj v telefonu“ ukáže rozhovor v telefonu a zpátky ho vrátí stejná věta odtamtud.
#[tokio::test]
async fn talk_moves_to_the_phone_and_back() {
    let s = start("prechod");
    let (line, mut events) = fake_phone("a");
    s.say("pokračuj v telefonu");
    s.wait_for_text("Žádný telefon").await;
    s.phones.add(&line);
    s.say("kolikátého je dnes");
    s.wait_for_text("Dnes je").await;
    s.say("Luno, pokračuj v telefonu");
    let moved = told(&mut events, "rozhovor").await;
    let live = crate::history::live(&s.tools.db).unwrap();
    assert_eq!(moved["rozhovor"].as_i64(), live);
    s.wait_for_text("Pokračujeme v telefonu").await;
    // Paměť je společná, další odpověď už patří telefonu.
    s.phone(&line, Order::Text("kolik je hodin".into()));
    told(&mut events, "jarvis").await;
    s.phone(&line, Order::Text("pokračuj na počítači".into()));
    let said = told(&mut events, "jarvis").await;
    assert_eq!(said["text"], "Pokračujeme u počítače.");
    s.wait_for_text("Pokračujeme u počítače").await;
    assert_eq!(crate::history::live(&s.tools.db).unwrap(), live);
    // Telefon si rozhovor vezme i sám, bez smazání paměti a obrazovky u počítače.
    let shown = s.feed.entries().len();
    s.phone(&line, Order::Resume(live.unwrap()));
    assert_eq!(
        told(&mut events, "rozhovor").await["rozhovor"].as_i64(),
        live
    );
    s.wait_for_text("Pokračujeme v telefonu").await;
    assert_eq!(s.feed.entries().len(), shown);
    s.end().await;
}

/// Rozdělaná odpověď přejde taky: po hlasu zazní znovu, po tlačítku jen doteče jinam.
#[tokio::test]
async fn unfinished_answer_moves_too() {
    let port = slow_talker(
        r#"odpoved"}"#,
        "Praha je hlavní město.",
        Duration::from_millis(400),
    );
    let s = start_on("prechod-odpoved", Some(port));
    let (line, mut events) = fake_phone("a");
    s.phones.add(&line);
    let ask = "řekni mi něco o Praze";
    let answered = async |events: &mut _| {
        let mut all = String::new();
        while !all.contains("hlavní město") {
            all += told(events, "jarvis").await["text"].as_str().unwrap();
        }
    };
    s.say(ask);
    s.wait_for(State::Working).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = s.input.send(Input::ToPhone);
    told(&mut events, "rozhovor").await;
    answered(&mut events).await;

    let _ = s.input.send(Input::NewConversation);
    s.wait_for_text("Začínáme znovu").await;
    s.say(ask);
    s.wait_for(State::Working).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.say("pokračuj v telefonu");
    told(&mut events, "rozhovor").await;
    answered(&mut events).await;
    s.end().await;
}

/// Svolení se nepřenáší a anonymní rozhovor se nikam nezapíše, telefon ho dostane rovnou.
#[tokio::test]
async fn consent_does_not_move_and_anonymous_talk_stays_unsaved() {
    let s = start("prechod-svoleni");
    let (line, mut events) = fake_phone("a");
    s.phones.add(&line);
    s.say("otevři registry editor");
    s.wait_for(State::Confirm).await;
    s.say("pokračuj v telefonu");
    s.wait_for_text("už neplatí").await;
    s.phone(&line, Order::Text("ano".into()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.fake.0.lock().unwrap().is_empty());

    let _ = s.input.send(Input::Anonymous(true));
    s.wait_for_text("Anonymní režim je zapnutý").await;
    s.say("kolikátého je dnes");
    s.wait_for_text("Dnes je").await;
    while events.try_recv().is_ok() {}
    s.say("pokračuj v telefonu");
    assert!(told(&mut events, "rozhovor").await["rozhovor"].is_null());
    let mut all = String::new();
    while !all.contains("Dnes je") {
        all += told(&mut events, "jarvis").await["text"].as_str().unwrap();
    }
    s.end().await;
}

/// Zkouška hlasem sama jde větu po větě a řekne, co nevyšlo.
#[tokio::test]
async fn trial_goes_through_sentences_and_reports() {
    let s = start("zkouska");
    let shown = async |part: &str| {
        for _ in 0..500 {
            if s.feed.entries().iter().any(|e| e.text.contains(part)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("chybí „{part}“: {:?}", s.feed.entries());
    };
    s.say("začni zkoušku");
    shown("1 z 15").await;
    s.say("kolik je hodin");
    shown("2 z 15").await;
    s.say("kolikátého je dne");
    s.say("dál");
    shown("3 z 15").await;
    // Vrátit se jde k minulé větě i přeskočit tu, která zrovna čeká.
    s.say("znovu");
    s.say("kolikátého je dnes");
    s.say("dál");
    s.say("dál");
    shown("4 z 15").await;
    s.say("konec zkoušky");
    shown("V pořádku 2 z 3").await;
    // Potom už je „dál“ obyčejná věta.
    s.say("kolik je hodin");
    s.wait_for_text("Je ").await;
    s.end().await;
}

/// Řekne větu a počká na otázku. Vrátí její celé znění.
async fn question_after(s: &Setup, text: &str, question: &str) -> String {
    s.say(text);
    s.wait_for_shown(question).await;
    s.hud.text()
}

fn tasks_of(s: &Setup) -> Vec<String> {
    s.tools.tasks.all().iter().map(|t| t.title()).collect()
}

fn add_tasks(s: &Setup, texts: &[&str]) {
    for text in texts {
        s.tools.tasks.add(text).unwrap();
    }
    assert_eq!(tasks_of(s), texts);
}

#[tokio::test]
async fn unclear_name_is_asked_about() {
    let s = start("vyber-dve-faktury");
    add_tasks(&s, &["Faktura leden", "Faktura únor"]);
    let asked = question_after(&s, "odškrtni fakturu", "Myslel jste").await;
    let both = [
        ("Myslel jste Faktura leden, nebo Faktura únor?", "leden"),
        ("Myslel jste Faktura únor, nebo Faktura leden?", "únor"),
    ];
    let left = both.iter().find(|(q, _)| *q == asked).expect(&asked).1;
    assert_eq!(s.tools.tasks.count(), 2);
    s.say("druhé");
    s.wait_for_text("Hotovo").await;
    assert_eq!(tasks_of(&s), [format!("Faktura {left}")]);
    let kind = crate::similar::Kind::Task;
    assert_eq!(s.tools.learned.name_for(kind, "fakturu"), None);

    // „Fakturu“ přeslech není, příště se zeptá znovu. „Ano“ na dvě jména nestačí.
    s.tools.tasks.add("Faktura březen").unwrap();
    let asked = question_after(&s, "odškrtni fakturu", "Myslel jste").await;
    s.say("ano");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.hud.text(), asked);
    assert_eq!(s.tools.tasks.count(), 2);
    s.say("ne");
    s.wait_for_text("Dobře, nechám to být.").await;
    s.say("druhé");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.tools.tasks.count(), 2);

    // Jiná věta otázku zruší a vyřídí se.
    question_after(&s, "odškrtni fakturu", "Myslel jste").await;
    s.say("ztlum zvuk");
    s.wait_for_text("vypnutý").await;
    s.say("první");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.tools.tasks.count(), 2);
    s.end().await;
}

/// Čas na konci věty není část jména, na zavření hned se Luna neptá.
#[tokio::test]
async fn closing_for_later_is_not_offered_now() {
    let later = ["zavři Spotify v pět", "close Spotify at ten"];
    go_to_claude("zavrit-pozdeji", &later).await;
}

/// Oprava po výběru patří původní větě, ne slovu „druhé“.
#[tokio::test]
async fn correction_after_a_choice_belongs_to_the_sentence() {
    let s = start("vyber-oprava");
    add_tasks(&s, &["Faktura leden", "Faktura únor"]);
    question_after(&s, "odškrtni fakturu", "Myslel jste").await;
    // Po nejasné odpovědi se Luna zeptá znovu.
    s.say("ano");
    tokio::time::sleep(Duration::from_millis(300)).await;
    s.say("druhé");
    s.wait_for_text("Hotovo").await;
    s.say("ne, myslel jsem otevři Spotify");
    s.wait_for_text("Otevírám Spotify").await;
    assert_eq!(s.tools.learned.own("druhé"), None);
    let open = vec![Action::OpenApp("Spotify".into())];
    assert_eq!(s.tools.learned.own("odškrtni fakturu"), Some(open));
    s.end().await;
}

#[tokio::test]
async fn pronoun_with_a_window_volume_or_page() {
    let left = "window Some(\"Google Chrome\") Left";
    let wide = "window Some(\"Google Chrome\") Maximized";
    for (i, (text, wanted)) in [
        (
            "otevři Chrome a dej to okno doleva",
            ["app Google Chrome", SWITCHED, left],
        ),
        (
            "přepni na Chrome a maximalizuj to okno",
            [SWITCHED, SWITCHED, wide],
        ),
        (
            "přepni na Chrome a sjeď to dolů",
            [SWITCHED, SWITCHED, "key Down"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let s = start(&format!("to-okno-{i}"));
        assert_eq!(done_after(&s, text, None).await, wanted, "{text}");
        s.end().await;
    }
    let s = start("to-hlasiteji");
    let done = done_after(&s, "přepni na Chrome a dej to hlasitěji", None).await;
    assert_eq!(done, [SWITCHED, "volume Up"]);
    s.end().await;
}

#[tokio::test]
async fn confirmed_mishearing_is_remembered() {
    let s = start("vyber-preslech");
    add_tasks(&s, &["Zavolat Hrochovi"]);
    let asked = question_after(&s, "odškrtni prochovi", "Myslel jste").await;
    assert_eq!(asked, "Myslel jste Zavolat Hrochovi?");
    s.say("ano");
    s.wait_for_text("Hotovo: Zavolat Hrochovi").await;
    add_tasks(&s, &["Zavolat Hrochovi"]);
    s.say("ztlum zvuk");
    s.wait_for_text("vypnutý").await;
    s.say("odškrtni prochovi");
    s.wait_for_text("Hotovo: Zavolat Hrochovi").await;
    assert!(tasks_of(&s).is_empty());
    s.end().await;
}

#[tokio::test]
async fn guessed_task_is_deleted_after_one_question() {
    let s = start("smazat-odhad");
    add_tasks(&s, &["Napsat na Slack"]);
    s.say("smaž úkol slek");
    s.wait_for(State::Confirm).await;
    assert_eq!(s.hud.text(), "Mám smazat úkol Napsat na Slack?");
    assert_eq!(s.tools.tasks.count(), 1);
    s.say("ano");
    s.wait_for_text("je smazaný").await;
    assert_eq!(s.tools.tasks.count(), 0);
    let kind = crate::similar::Kind::Task;
    let known = s.tools.learned.name_for(kind, "slek");
    assert_eq!(known.as_deref(), Some("Napsat na Slack"));

    add_tasks(&s, &["Napsat na Slack"]);
    s.say("smaž úkol napsat na Slack");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_ne!(s.hud.state(), State::Confirm);
    assert_eq!(s.tools.tasks.count(), 0);
    s.end().await;
}

#[tokio::test]
async fn chosen_task_is_deleted_only_after_another_yes() {
    let s = start("smazat-vyber");
    add_tasks(&s, &["Faktura leden", "Faktura únor"]);
    question_after(&s, "smaž úkol fakturu", "Myslel jste").await;
    s.say("první");
    s.wait_for(State::Confirm).await;
    let asked = s.hud.text();
    assert!(asked.starts_with("Mám smazat úkol Faktura"), "{asked}");
    s.say("ne");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.tools.tasks.count(), 2);
    s.end().await;
}

/// Jméno, které Luna jen odhadla podle zvuku, nezavře ani po dřívějším „a už se neptej“.
#[tokio::test]
async fn guessed_app_is_never_closed_silently() {
    let s = start("zavrit-odhad");
    s.say("zavři Spotify");
    s.wait_for(State::Confirm).await;
    s.say("souhlasím a už se neptej");
    s.wait_for_text("už neběží").await;
    s.fake.0.lock().unwrap().clear();

    s.say("zavři spatyfaj");
    s.wait_for(State::Confirm).await;
    assert_eq!(s.hud.text(), "Mám ukončit Spotify?");
    s.say("ne");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    let closed = done_after(&s, "zavři Spotify", None).await;
    assert_eq!(closed, ["close Spotify"]);

    // Ani jako „ho“ v delší větě, kde ji předtím jen odhadla.
    s.fake.0.lock().unwrap().clear();
    s.say("přepni na spatyfaj a zavři ho");
    s.wait_for(State::Confirm).await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.say("ne");
    s.end().await;

    let s = start("zavrit-odhad-ulozit");
    *s.fake.4.lock().unwrap() = vec![crate::dialog::Question::Save];
    let done = done_after(&s, "zavři spatyfaj a ulož to", Some("ano")).await;
    assert_eq!(done, ["close Spotify", "answer Save"]);
    s.end().await;
}

/// Odpověď na výběr není nová věta: aplikace odhadnutá v téže větě zůstává odhadem.
#[tokio::test]
async fn guessed_app_stays_a_guess_after_a_choice() {
    let s = start("zavrit-odhad-vyber");
    s.say("zavři Spotify");
    s.wait_for(State::Confirm).await;
    s.say("souhlasím a už se neptej");
    s.wait_for_text("už neběží").await;
    s.fake.0.lock().unwrap().clear();

    add_tasks(&s, &["Faktura leden", "Faktura únor"]);
    question_after(&s, "odškrtni fakturu a zavři spatyfaj", "Myslel jste").await;
    // I po odpovědi, ze které jméno nejde poznat.
    s.say("ano");
    tokio::time::sleep(Duration::from_millis(300)).await;
    s.say("druhé");
    s.wait_for_state_text(State::Confirm, "Mám ukončit Spotify?")
        .await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    assert_eq!(s.tools.tasks.count(), 2);
    s.say("ano");
    s.wait_for_text("už neběží").await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["close Spotify"]);
    assert_eq!(s.tools.tasks.count(), 1);
    s.end().await;
}

#[tokio::test]
async fn unknown_app_is_closed_with_its_reply() {
    let s = start("zavrit-slabe");
    *s.fake.4.lock().unwrap() = vec![crate::dialog::Question::Save];
    // „Spokifaj“ pravidla neznají, podobá se jen zdálky.
    let done = done_after(&s, "zavři spokisaj a ulož to", Some("ano")).await;
    assert_eq!(done, ["close Spotify", "answer Save"]);
    s.end().await;
}

/// Asistent bez hlavní smyčky a bez Clauda.
fn alone(name: &str) -> (Assistant, Fake) {
    let (tools, fake) = fake_tools(name);
    let store = tools.db.store();
    let (games, ..) = fake_games(name, store.clone());
    let assistant = Assistant::new(
        Arc::new(tools),
        None,
        None,
        Hud::off(),
        store.clone(),
        Spending::in_memory(),
        Router::new(store, || false),
        games,
    );
    (assistant, fake)
}

#[tokio::test]
async fn late_yes_does_nothing() {
    for (name, late) in [("vyber-vcas", false), ("vyber-pozde", true)] {
        let (mut a, _) = alone(name);
        a.tools.tasks.add("Zavolat Hrochovi").unwrap();
        a.hear("odškrtni prochovi").await;
        let Some(Event::Which(choice)) = a.answers.recv().await else {
            panic!("chybí otázka");
        };
        a.ask_which(choice);
        assert!(a.is_choosing());
        if late {
            a.choice.as_mut().unwrap().1 = Instant::now() - Duration::from_millis(1);
            assert!(!a.is_choosing());
        }
        a.hear("ano").await;
        let _ = tokio::time::timeout(Duration::from_secs(2), a.answers.recv()).await;
        assert_eq!(a.tools.tasks.count(), usize::from(late), "{name}");
    }
}

#[tokio::test]
async fn name_question_stays_where_it_was_asked() {
    let (line, mut events) = fake_phone("a");
    let s = start("vyber-pocitac");
    add_tasks(&s, &["Zavolat Hrochovi"]);
    question_after(&s, "odškrtni prochovi", "Myslel jste").await;
    s.phone(&line, Order::Text("ano".into()));
    told(&mut events, "vy").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    s.say("ano");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.tools.tasks.count(), 1);
    s.end().await;
}

#[tokio::test]
async fn choice_is_not_dictated() {
    let s = start("vyber-diktovani");
    add_tasks(&s, &["Faktura leden", "Faktura únor"]);
    s.say("Budu diktovat.");
    s.wait_for_shown("Diktujte").await;
    let dictate = |text: &str| {
        let _ = s.input.send(Input::Voice(Voice::KeyDown));
        let _ = s.input.send(Input::Voice(Voice::More(text.into())));
    };
    question_after(&s, "Luno, odškrtni fakturu", "Myslel jste").await;
    dictate("druhé");
    s.wait_for_text("Hotovo").await;
    assert_eq!(s.tools.tasks.count(), 1);
    assert!(s.fake.0.lock().unwrap().is_empty());
    dictate("Dobrý den.");
    s.wait_for_shown("Dobrý den.").await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["dictate 0 Dobrý den."]);
}

#[tokio::test]
async fn unknown_name_in_a_longer_sentence() {
    let (tools, _) = fake_tools("nezname-jmeno");
    let app = |name: &str| crate::apps::App {
        name: name.into(),
        id: name.into(),
    };
    let tools = Arc::new(tools.with_apps(vec![app("Discord"), app("Spotify")]));
    let router = Router::new(tools.db.store(), || false);
    let parts = async |parts: &[&str]| {
        let parts: Vec<String> = parts.iter().map(ToString::to_string).collect();
        all_parts(&router, &tools, &parts, &Talk::default(), false).await
    };
    let done = parts(&["otevři diskont", "ztlum zvuk"]).await.unwrap();
    let [Event::Local(local)] = &done[..] else {
        panic!("čekal jsem jednu akci");
    };
    let mute = Action::Volume(crate::tools::Volume::Mute);
    let wanted = vec![Action::OpenApp("diskont".into()), mute];
    assert_eq!(*local, Local::All(wanted));
    assert!(parts(&["otevři ponorku", "ztlum zvuk"]).await.is_err());
}

#[tokio::test]
async fn similar_app_is_offered_instead_of_the_model() {
    let s = start("podobna-aplikace");
    let asked = question_after(&s, "otevři spokisaj", "Myslel jste").await;
    assert_eq!(asked, "Myslel jste Spotify?");
    s.say("ano");
    s.wait_for_text("Otevírám Spotify").await;
    assert!(s.api.requests().is_empty());
    s.fake.0.lock().unwrap().clear();
    s.end().await;
    go_to_claude("nepodobna-aplikace", &["otevři něco, co není"]).await;
}

#[tokio::test]
async fn guessed_button_is_not_named() {
    let s = start("klik-odhad");
    let page = |name: &str| {
        *s.fake.1.lock().unwrap() = crate::screen::View {
            app: "editor".into(),
            ..chrome_page(&[name])
        };
    };
    let take = || std::mem::take(&mut *s.fake.0.lock().unwrap());
    page("Vypnout");
    assert_eq!(
        done_after(&s, "klikni na vypnout", None).await,
        ["click Vypnout"]
    );
    take();
    // Ani povolení pro celé okno odhad nepokryje.
    s.tools.grants.allow(&[Scope::working("editor")], true);
    for (reply, done) in [("ne", &[][..]), ("ano", &["click Vypnout"])] {
        s.say("klikni na fypnout");
        s.wait_for(State::Confirm).await;
        assert_eq!(s.hud.text(), "Mám kliknout na „Vypnout“?");
        assert!(s.fake.0.lock().unwrap().is_empty());
        s.say(reply);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(take(), done, "{reply}");
    }
    page("Novinky");
    s.say("klikni na navanka");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(take(), ["click Novinky"]);
    s.end().await;
}

/// Popisky z okna se zeptat smí, do záznamu ale nepatří.
#[tokio::test]
async fn names_from_the_window_stay_out_of_the_record() {
    let s = start("vyber-v-okne");
    *s.fake.1.lock().unwrap() = crate::screen::sample();
    question_after(&s, "klikni na pračky", "Vidím jich víc").await;
    s.say("druhou");
    s.wait_for_text("Hotovo").await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["click Pračky předem plněné"]);
    let log = s.tools.db.search("sušičky", None, 10).unwrap();
    assert!(log.is_empty(), "{}", log.len());
    s.end().await;
}

/// Za kolik dní, v kolik hodin a co.
fn add_reminders(s: &Setup, items: &[(i64, i64, &str)]) {
    let now = Now::local();
    for (days, hour, text) in items {
        let day = now.stamp().div_euclid(crate::clock::DAY) + days;
        let at = day * crate::clock::DAY + hour * 3600;
        let once = crate::when::Repeat::Jednou;
        s.tools.reminders.add(at, text, once, false, now).unwrap();
    }
}

fn reminders_of(s: &Setup) -> Vec<String> {
    let all = s.tools.reminders.all().into_iter();
    all.map(|r| r.text).collect()
}

#[tokio::test]
async fn reminder_is_chosen_and_cancelled_at_once() {
    let s = start("vyber-pripominky");
    let both = "Je jich víc: zítra v 10:00 zubař levý; pozítří v 9:00 zubař pravý. \
                Kterou mám zrušit?";
    add_reminders(&s, &[(1, 10, "zubař levý"), (2, 9, "zubař pravý")]);
    for reply in ["druhou", "pozítří", "pravý"] {
        assert_eq!(
            question_after(&s, "zruš připomínku na zubaře", "víc").await,
            both
        );
        s.say(reply);
        s.wait_for_text("Zrušeno: pozítří v 9:00 zubař pravý.")
            .await;
        assert_eq!(reminders_of(&s), ["zubař levý"], "{reply}");
        s.say("vrať to zpátky");
        s.wait_for_text("jsou zpátky").await;
        assert_eq!(reminders_of(&s), ["zubař levý", "zubař pravý"], "{reply}");
    }
    question_after(&s, "zruš připomínku na zubaře", "víc").await;
    s.say("ne");
    s.wait_for_text("Dobře, nechám to být.").await;
    assert_eq!(reminders_of(&s).len(), 2);

    let more = [(3, 9, "zubař c"), (3, 10, "zubař d"), (3, 11, "zubař e")];
    add_reminders(&s, &more);
    question_after(&s, "zruš připomínku na zubaře", "nejbližší jsou").await;
    s.say("všechny");
    s.wait_for_text("Zrušeno").await;
    assert_eq!(reminders_of(&s), ["zubař e"]);
    s.say("vrať to zpátky");
    s.wait_for_text("jsou zpátky").await;
    assert_eq!(reminders_of(&s).len(), 5);
    assert!(s.api.requests().is_empty());
    s.end().await;
}

#[tokio::test]
async fn reminder_guessed_by_sound_is_asked_about_as_before() {
    let s = start("pripominka-podle-zvuku");
    add_reminders(&s, &[(1, 10, "Zavolat Hrochovi")]);
    s.say("zruš připomínku prochovi");
    s.wait_for_shown("Mám zrušit připomínku Zavolat Hrochovi?")
        .await;
    assert_eq!(reminders_of(&s).len(), 1);
    s.say("ano");
    s.wait_for_text("Zrušeno").await;
    assert!(reminders_of(&s).is_empty());
    s.end().await;
}

#[tokio::test]
async fn reminder_gone_before_the_answer() {
    let s = start("pripominka-zmizela");
    add_reminders(&s, &[(1, 10, "zubař"), (2, 9, "zubař")]);
    question_after(&s, "zruš připomínku na zubaře", "víc").await;
    let first = s.tools.reminders.all()[0].id();
    s.tools.reminders.cancel(&first, Now::local()).unwrap();
    s.say("první");
    s.wait_for_text("Takovou připomínku nemám").await;
    assert_eq!(reminders_of(&s).len(), 1);
    s.end().await;
}

#[tokio::test]
async fn listed_reminders_are_forgotten_after_one_sentence() {
    let s = start("zrus-ji");
    let two = [(1, 10, "zubař"), (2, 9, "banka")];
    let list = || async {
        s.say("jaké mám připomínky");
        s.wait_for_text("Připomínky:").await;
    };
    add_reminders(&s, &two);
    list().await;
    s.say("zruš tu druhou");
    s.wait_for_text("Zrušeno: pozítří v 9:00 banka.").await;
    add_reminders(&s, &two[1..]);
    list().await;
    s.say("zruš tu zítřejší");
    s.wait_for_text("Zrušeno: zítra v 10:00 zubař.").await;
    s.say("připomeň mi zítra v osm léky");
    s.wait_for_text("Připomenu").await;
    s.say("zruš ji");
    s.wait_for_text("Zrušeno: zítra v 8:00 léky.").await;
    assert_eq!(reminders_of(&s), ["banka"]);
    add_reminders(&s, &two[..1]);
    list().await;
    question_after(&s, "zruš ji", "Je jich víc").await;
    s.say("ne");
    s.wait_for_text("Dobře").await;

    // Jiná věta mezi tím a starý výčet.
    for between in [
        "kolik je hodin",
        "otevři v telefonu mapy",
        "pokračuj v telefonu",
    ] {
        list().await;
        s.say(between);
        tokio::time::sleep(Duration::from_millis(300)).await;
        s.say("zruš tu první");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(reminders_of(&s).len(), 2, "{between}");
    }
    list().await;
    let old = Instant::now()
        .checked_sub(Duration::from_secs(121))
        .unwrap();
    s.tools.mentioned.lock().unwrap().as_mut().unwrap().at = old;
    s.say("zruš tu první");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reminders_of(&s).len(), 2);
    s.end().await;
}

#[tokio::test]
async fn new_conversation_forgets_the_last_list() {
    use crate::wording::Kind;
    let s = start("posledni-vypis");
    add_reminders(&s, &[(1, 10, "zubař")]);
    let plan = crate::routines::Plan {
        at: Now::local().stamp() + 7200,
        repeat: crate::when::Repeat::Denne,
        sentence: "řekni počasí".into(),
    };
    s.tools.routines.add(plan, Now::local()).unwrap();
    s.say("jaké mám připomínky");
    s.wait_for_text("Připomínky:").await;
    assert_eq!(s.tools.listed(None).unwrap().kind, Kind::Reminder);
    s.say("vypiš mi rutiny");
    s.wait_for_text("Každý den v").await;
    let listed = s.tools.listed(Some(Kind::Routine)).unwrap();
    assert_eq!(listed.ids.len(), 1);
    s.say("ukaž události");
    s.wait_for_text("v kalendáři nic nemáte").await;
    assert_eq!(s.tools.listed(None).unwrap().kind, Kind::Event);
    s.say("nová konverzace");
    s.wait_for_text("Začínáme znovu").await;
    assert_eq!(s.tools.listed(None), None);
    s.end().await;
}

#[tokio::test]
async fn all_reminders_of_one_sentence_are_mentioned() {
    let s = start("dve-pripominky");
    // Claude založí obě během jedné věty.
    let create = || {
        let day = Now::local().stamp().div_euclid(crate::clock::DAY) + 1;
        for (hour, text) in [(8, "léky"), (9, "banka")] {
            let remind = Action::Remind {
                at: day * crate::clock::DAY + hour * 3600,
                text: text.into(),
                repeat: crate::when::Repeat::Jednou,
                home: false,
            };
            s.tools.run_for("akce Clauda", &remind).unwrap();
        }
    };
    create();
    question_after(&s, "zruš ji", "Je jich víc").await;
    s.say("ne");
    s.wait_for_text("Dobře").await;
    s.tools.reminders.cancel_all().unwrap();
    create();
    s.say("zruš tu první");
    s.wait_for_text("Zrušeno: zítra v 8:00 léky.").await;
    // Další věta už zmiňuje jen svou připomínku.
    s.say("připomeň mi zítra v deset kolo");
    s.wait_for_text("Připomenu").await;
    s.say("připomeň mi zítra v jedenáct vlak");
    s.wait_for_text("v 11:00").await;
    s.say("zruš ji");
    s.wait_for_text("Zrušeno: zítra v 11:00 vlak.").await;
    assert_eq!(reminders_of(&s), ["banka", "kolo"]);
    s.end().await;
}

#[tokio::test]
async fn photo_ends_the_talk_about_reminders() {
    let s = start("pripominky-a-fotka");
    add_reminders(&s, &[(1, 10, "zubař")]);
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::Text("jaké mám připomínky".into()));
    told(&mut events, "vy").await;
    told(&mut events, "jarvis").await;
    s.phone(&line, Order::With("co je to za kytku".into(), photo()));
    told(&mut events, "vy").await;
    assert!(s.tools.mentioned.lock().unwrap().as_ref().unwrap().heard);
    told(&mut events, "otazka").await;
    s.phone(&line, Order::Text("ne".into()));
    told(&mut events, "vyrizeno").await;
    s.end().await;
}

/// Ukáže čísla u `count` tlačítek, sedmé se jmenuje „Prvek 7“.
async fn show_numbers(s: &Setup, count: usize) {
    let names: Vec<String> = (1..=count).map(|n| format!("Prvek {n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    *s.fake.1.lock().unwrap() = chrome_page(&names);
    s.say("Luno, ukaž čísla");
    s.wait_for_text("Řekněte číslo.").await;
    assert!(s.tools.numbers_shown());
}

#[tokio::test]
async fn spoken_number_clicks_and_labels_go_away() {
    let s = start("cisla-klik");
    show_numbers(&s, 8).await;
    s.say("sedm");
    s.wait_for_text("Hotovo").await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["numbers 8", "click Prvek 7"]);
    assert!(!s.tools.numbers_shown());
    assert!(s.api.requests().is_empty());
    s.end().await;

    let s = start("cisla-po-povelu");
    *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
    let done = done_after(&s, "ztlum zvuk a očísluj to", None).await;
    assert_eq!(done, ["volume Mute", "numbers 1"]);
    s.end().await;
    go_to_claude(
        "cisla-po-okne",
        &[
            "otevři Chrome a ukaž čísla",
            "přepni na Chrome a očísluj to",
            "zavři Spotify a ukaž čísla",
        ],
    )
    .await;
}

#[tokio::test]
async fn labels_are_gone_before_the_question() {
    let s = start("cisla-otazka");
    *s.fake.1.lock().unwrap() = chrome_page(&["Odeslat"]);
    s.say("ukaž čísla");
    s.wait_for_text("Řekněte číslo.").await;
    s.say("číslo jedna");
    s.wait_for_state_text(State::Confirm, "Mám kliknout na „Odeslat“?")
        .await;
    assert!(!s.tools.numbers_shown());
    assert_eq!(*s.fake.0.lock().unwrap(), ["numbers 1"]);
    s.say("ano");
    s.wait_for_text("Hotovo").await;
    assert_eq!(*s.fake.0.lock().unwrap(), ["numbers 1", "click Odeslat"]);
    s.end().await;
}

#[tokio::test]
async fn unknown_number_keeps_the_labels() {
    let s = start("cisla-neznama");
    show_numbers(&s, 3).await;
    let told = || {
        let all = s.feed.entries();
        let missing = all.iter().filter(|e| e.text == "Číslo 40 tu není.");
        missing.count()
    };
    for (i, text) in ["číslo čtyřicet", "přetáhni čtyřicet na Koš"]
        .into_iter()
        .enumerate()
    {
        s.say(text);
        for _ in 0..200 {
            if told() > i {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(told(), i + 1, "{text}");
        assert!(s.tools.numbers_shown(), "{text}");
    }
    // Jiná věta je schová a splní se.
    s.say("kolik je hodin");
    s.wait_for_text("Je ").await;
    assert!(!s.tools.numbers_shown());
    assert_eq!(*s.fake.0.lock().unwrap(), ["numbers 3"]);
    s.end().await;
}

#[tokio::test]
async fn number_without_labels_is_an_ordinary_sentence() {
    for (i, end) in ["", "čas", "schovej čísla", "stop"].into_iter().enumerate() {
        let s = start(&format!("cisla-pryc-{i}"));
        if !end.is_empty() {
            show_numbers(&s, 8).await;
        }
        match end {
            "" => {}
            "čas" => crate::tools::tests::expire_numbers(&s.tools),
            "stop" => {
                let _ = s.input.send(Input::Stop);
                s.wait_for(State::Idle).await;
            }
            text => {
                s.say(text);
                s.wait_for_text("Hotovo").await;
            }
        }
        assert!(!s.tools.numbers_shown(), "{end}");
        claude_answers(&s);
        s.say("sedm");
        s.wait_for_text("Odpovídá Claude.").await;
        assert_eq!(s.api.requests().len(), 1, "{end}");
        let clicked = |l: &String| l.starts_with("click");
        assert!(!s.fake.0.lock().unwrap().iter().any(clicked), "{end}");
        s.end().await;
    }
}

#[tokio::test]
async fn numbers_are_only_for_the_computer_outside_games() {
    let s = start("cisla-telefon");
    show_numbers(&s, 2).await;
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::Text("ukaž čísla".into()));
    let answer = told(&mut events, "jarvis").await;
    assert_eq!(answer["text"], "Čísla ukážu jen u počítače.");
    assert!(!s.tools.numbers_shown());
    // Zbytek věty se splní.
    s.phone(&line, Order::Text("ztlum zvuk a očísluj to".into()));
    let answer = told(&mut events, "jarvis").await;
    let wanted = "Zvuk je vypnutý. Čísla ukážu jen u počítače.";
    assert_eq!(answer["text"], wanted);
    assert_eq!(*s.fake.0.lock().unwrap(), ["numbers 2", "volume Mute"]);
    s.end().await;

    let s = start("cisla-hra");
    s.front.lock().unwrap().push("hra.exe".into());
    s.say("ukaž čísla");
    s.wait_for_text("Ve hře čísla neukazuji.").await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.end().await;
}

#[tokio::test]
async fn number_wins_over_dictation_only_while_shown() {
    let s = start("cisla-diktovani");
    s.say("Budu diktovat.");
    s.wait_for_shown("Diktujte").await;
    let dictate = |text: &str| {
        let _ = s.input.send(Input::Voice(Voice::KeyDown));
        let _ = s.input.send(Input::Voice(Voice::More(text.into())));
    };
    show_numbers(&s, 8).await;
    dictate("sedm");
    s.wait_for_text("Hotovo").await;
    dictate("Sedm.");
    s.wait_for_shown("Sedm.").await;
    // Jiná věta se napíše a štítky schová.
    show_numbers(&s, 8).await;
    dictate("Dobrý den.");
    s.wait_for_shown("Dobrý den.").await;
    assert!(!s.tools.numbers_shown());
    let done = s.fake.0.lock().unwrap().clone();
    let wanted = [
        "numbers 8",
        "click Prvek 7",
        "dictate 0 Sedm.",
        "numbers 8",
        "dictate 0  Dobrý den.",
    ];
    assert_eq!(done, wanted);
    s.end().await;
}

#[tokio::test]
async fn number_is_awaited_without_the_name() {
    let (tools, fake) = fake_tools("cisla-poslech");
    let store = tools.db.store();
    let (games, ..) = fake_games("cisla-poslech", store.clone());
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
    *fake.1.lock().unwrap() = chrome_page(&["Další"]);
    let said = a.tools.run(&Action::ShowNumbers).unwrap();
    a.report(brain::Outcome {
        said,
        problem: None,
        told: None,
        private: true,
        content: false,
    });
    let left = a.expects_until.unwrap() - Instant::now();
    assert!(left > Duration::from_secs(14), "{left:?}");
    // Po chybném čísle se poslouchá dál, po jiné větě ne.
    a.hear("čtyřicet").await;
    assert!(a.expects_until.is_some() && a.tools.numbers_shown());
    a.hear("kolik je hodin").await;
    assert!(a.expects_until.is_none());
}

fn two_invoices(s: &Setup, name: &str) -> Trial {
    let names = ["stazene/Faktura 5.pdf", "dokumenty/Faktura 6.pdf"];
    give_files(&s.fake, name, &names)
}

const TWO_INVOICES: [&str; 2] = [
    "dokumenty/Faktura 6.pdf < dokumenty/Faktura 6.pdf",
    "stazene/Faktura 5.pdf < stazene/Faktura 5.pdf",
];
const TO_BIN: &str = "Mám dát do koše Faktura 5.pdf ze složky Stažené soubory?";

#[tokio::test]
async fn chosen_file_is_recycled_only_after_another_yes() {
    let s = start("soubor-vyber");
    let trial = two_invoices(&s, "vyber");
    let asked = question_after(&s, "dej fakturu do koše", "Myslel jste").await;
    assert_eq!(
        asked,
        "Myslel jste Faktura 5.pdf ze složky Stažené soubory, \
         nebo Faktura 6.pdf ze složky Dokumenty?"
    );
    s.say("první");
    s.wait_for(State::Confirm).await;
    assert_eq!(s.hud.text(), TO_BIN);
    assert_eq!(files_in(&trial), TWO_INVOICES);
    s.say("ano");
    s.wait_for_text("do koše").await;
    let gone = "kos/Faktura 5.pdf < stazene/Faktura 5.pdf";
    assert_eq!(files_in(&trial), [TWO_INVOICES[0], gone]);
    s.say("vrať to zpátky");
    s.wait_for_text("Soubor je zpátky.").await;
    assert_eq!(files_in(&trial), TWO_INVOICES);
    s.end().await;
}

/// Anglická otázka na výběr jmenuje složku anglicky a odpověď tím jménem soubor vybere.
#[tokio::test]
async fn file_is_chosen_by_its_english_folder() {
    let s = start("soubor-vyber-anglicky");
    let trial = two_invoices(&s, "vyber-anglicky");
    let asked = question_after(&s, "delete the file faktura", "Did you mean").await;
    assert_eq!(
        asked,
        "Did you mean Faktura 5.pdf from the folder Downloads, \
         or Faktura 6.pdf from the folder Documents?"
    );
    s.say("Downloads");
    s.wait_for(State::Confirm).await;
    assert_eq!(
        s.hud.text(),
        "Should I move Faktura 5.pdf from the folder Downloads to the Recycle Bin?"
    );
    assert_eq!(files_in(&trial), TWO_INVOICES);
    s.say("yes");
    s.wait_for_text("to the Recycle Bin.").await;
    let gone = "kos/Faktura 5.pdf < stazene/Faktura 5.pdf";
    assert_eq!(files_in(&trial), [TWO_INVOICES[0], gone]);
    s.end().await;
}

#[tokio::test]
async fn misheard_file_is_asked_about_once() {
    let s = start("soubor-preslech-kos");
    let trial = give_files(&s.fake, "preslech-kos", &["stazene/Faktura 5.pdf"]);
    s.say("dej vakturu do koše");
    s.wait_for(State::Confirm).await;
    assert_eq!(s.hud.text(), TO_BIN);
    s.say("ano");
    s.wait_for_text("do koše").await;
    assert_eq!(
        files_in(&trial),
        ["kos/Faktura 5.pdf < stazene/Faktura 5.pdf"]
    );
    s.end().await;
}

#[tokio::test]
async fn misheard_document_is_chosen_and_remembered() {
    let (mut a, fake) = alone("soubor-otevrit");
    let names = ["stazene/Faktura 5.pdf", "dokumenty/Faktura 6.pdf"];
    let _trial = give_files(&fake, "otevrit", &names);
    a.act(vec![Action::OpenFile("vakturu".into())]);
    let Some(Event::Which(choice)) = a.answers.recv().await else {
        panic!("chybí otázka");
    };
    assert!(choice.question().starts_with("Myslel jste Faktura"));
    let second = choice.names[1]
        .label
        .split(" ze ")
        .next()
        .unwrap()
        .to_string();
    a.ask_which(choice);
    a.hear("druhé").await;
    let Some(Event::Finished(done)) = a.answers.recv().await else {
        panic!("neotevřelo se");
    };
    assert_eq!(done.said, format!("Otevírám {second}."));
    let kind = crate::similar::Kind::File;
    assert_eq!(a.tools.learned.name_for(kind, "vakturu"), Some(second));
}

#[tokio::test]
async fn one_file_in_a_sentence() {
    // Ani kroky v okně to nesmějí zkusit, třeba v Průzkumníku.
    let steps = Some(r#"{"akce":"claude","druh":"okno","krok":"klikni","cislo":1}"#);
    for (name, model) in [("soubor-dva", None), ("soubor-dva-kroky", steps)] {
        let s = start_with(name, model);
        *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
        let names = ["stazene/faktura.pdf", "stazene/smlouva.pdf"];
        let trial = give_files(&s.fake, name, &names);
        let before = files_in(&trial);
        claude_answers(&s);
        // `done_after` hlídá, že nezazní žádná otázka.
        let done = done_after(&s, "smaž soubor faktura a smaž soubor smlouva", None).await;
        assert!(done.is_empty(), "{done:?}");
        assert_eq!(s.api.requests().len(), 1);
        assert_eq!(files_in(&trial), before);
        s.end().await;
    }
}

#[tokio::test]
async fn file_changed_before_the_answer() {
    let s = start("soubor-mezitim");
    let trial = give_files(&s.fake, "mezitim", &["stazene/Faktura 5.pdf"]);
    let file = trial.0.join("stazene/Faktura 5.pdf");
    s.say("přesuň fakturu do dokumentů");
    s.wait_for(State::Confirm).await;
    std::fs::write(trial.0.join("dokumenty/Faktura 5.pdf"), "jiný").unwrap();
    s.say("ano");
    s.wait_for_shown("Soubor s tím jménem už tam je, nic jsem nezměnila.")
        .await;
    assert_eq!(
        files_in(&trial),
        [
            "dokumenty/Faktura 5.pdf < jiný",
            "stazene/Faktura 5.pdf < stazene/Faktura 5.pdf"
        ]
    );
    std::fs::remove_file(trial.0.join("dokumenty/Faktura 5.pdf")).unwrap();
    s.say("dej fakturu do koše");
    s.wait_for(State::Confirm).await;
    std::fs::remove_file(file).unwrap();
    s.say("ano");
    s.wait_for_shown("Ten soubor už tam není, nic jsem nezměnila.")
        .await;
    s.end().await;
}

#[tokio::test]
async fn file_question_belongs_to_the_phone() {
    let s = start("soubor-telefon");
    let (line, mut events) = fake_phone("a");
    let trial = give_files(&s.fake, "telefon", &["stazene/Faktura 5.pdf"]);
    let before = files_in(&trial);
    let ask = || Order::Text("dej fakturu do koše".into());
    s.phone(&line, ask());
    assert_eq!(told(&mut events, "otazka").await["text"], TO_BIN);
    s.say("ano");
    told(&mut events, "vyrizeno").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(files_in(&trial), before);

    s.phone(&line, ask());
    told(&mut events, "otazka").await;
    s.phone(&line, Order::Text("ano".into()));
    told(&mut events, "jarvis").await;
    assert_eq!(
        files_in(&trial),
        ["kos/Faktura 5.pdf < stazene/Faktura 5.pdf"]
    );
    s.end().await;
}

#[tokio::test]
async fn file_and_another_command() {
    let s = start("soubor-a-zvuk");
    let trial = give_files(&s.fake, "a-zvuk", &["stazene/Faktura 5.pdf"]);
    let text = "přejmenuj fakturu na x a ztlum zvuk";
    assert_eq!(done_after(&s, text, Some("ano")).await, ["volume Mute"]);
    assert_eq!(files_in(&trial), ["stazene/x.pdf < stazene/Faktura 5.pdf"]);
    s.fake.0.lock().unwrap().clear();
    // Po chybě se další povel neprovede.
    trial.file("stazene/Faktura 5.pdf", 1);
    s.say(text);
    s.wait_for_shown("Soubor s tím jménem už tam je").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.end().await;
}

/// Co pravidlo pro zvuk nezná, nesmí spolknout jako jméno výstupu, ani se to naučit.
#[tokio::test]
async fn sound_output_and_another_command() {
    use crate::windows_settings::{Form, Level, Output};
    let s = start("zvuk-a-jas");
    let output = |id: &str, name: &str, form| Output {
        id: id.into(),
        name: name.into(),
        form,
    };
    {
        let mut panel = s.fake.9.lock().unwrap();
        panel.outputs = vec![
            output("a", "Reproduktory (Realtek)", Form::Speakers),
            output("b", "Sluchátka (Arctis)", Form::Headphones),
        ];
        panel.output = "a".into();
        panel.levels = vec![Level {
            monitor: 0,
            percent: 70,
        }];
    }
    let done = || std::mem::take(&mut *s.fake.0.lock().unwrap());
    for text in [
        "přepni zvuk na sluchátka, jas na 40",
        "přepni zvuk na sluchátka a jas na 40",
    ] {
        s.say(text);
        s.wait_for_text("Jas je 40 procent").await;
        assert_eq!(done(), ["output b", "brightness 0=40"], "{text}");
        s.say("vrať to zpátky");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(done(), ["brightness 0=70", "output a"], "{text}");
    }
    for text in [
        "přepni zvuk na sluchátka v osm",
        "přepni zvuk na sluchátka jas na 40",
    ] {
        // Větu dostane Claude, „ano“ po ní už nic nepotvrzuje.
        for (said, answer) in [(text, "Nerozumím."), ("ano", "Dobře.")] {
            s.api.push_message_stream(BetaMessage::mock(answer));
            s.say(said);
            s.wait_for_text(answer).await;
        }
        assert!(done().is_empty(), "{text}");
    }
    for heard in ["sluchátka, jas na 40", "sluchátka v osm"] {
        let learned = s
            .tools
            .learned
            .name_for(crate::similar::Kind::Output, heard);
        assert_eq!(learned, None, "{heard}");
    }
    s.end().await;
}

const OFFER: &str = "Mám vás na to v 8:00 i upozornit?";

fn reminders_told(s: &Setup) -> Vec<String> {
    let all = s.tools.reminders.all();
    all.iter().map(|r| format!("{r:?}")).collect()
}

#[tokio::test]
async fn task_with_an_hour_offers_a_reminder() {
    let s = start("nabidka-pripominky");
    s.say("přidej úkol vynést koš každé pondělí v osm");
    s.wait_for_state_text(State::Confirm, OFFER).await;
    assert_eq!(tasks_of(&s), ["vynést koš"]);
    assert!(reminders_told(&s).is_empty());
    s.say("ano");
    s.wait_for_text("každé pondělí v 8:00: vynést koš").await;
    assert_eq!(reminders_told(&s).len(), 1);
    s.say("vrať to");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(reminders_told(&s).is_empty());
    assert_eq!(tasks_of(&s), ["vynést koš"]);

    // Připomínka každý měsíc nejde, stejný úkol se nepřidal: není co nabízet.
    for (text, answer) in [
        ("přidej úkol zaplatit nájem každý měsíc v osm", "nájem"),
        ("přidej úkol vynést koš každé pondělí v osm", "už máte"),
        ("přidej úkol zavolat v osm", "zavolat v osm"),
    ] {
        s.say(text);
        s.wait_for_text(answer).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(s.hud.state(), State::Done, "{text}");
    }
    assert!(s.api.requests().is_empty());

    let (line, mut events) = fake_phone("a");
    s.phone(
        &line,
        Order::Text("přidej úkol zalít kytky zítra v osm".into()),
    );
    assert_eq!(told(&mut events, "otazka").await["text"], OFFER);
    s.phone(&line, Order::Text("ano".into()));
    told(&mut events, "jarvis").await;
    assert_eq!(reminders_told(&s).len(), 1);
    s.end().await;
}

#[tokio::test]
async fn offer_without_answer_changes_nothing() {
    let s = start("nabidka-bez-odpovedi");
    let mut count = 0;
    for reply in ["ne", "vypni zvuk", ""] {
        count += 1;
        s.say(&format!("přidej úkol číslo {count} zítra v osm"));
        s.wait_for_state_text(State::Confirm, OFFER).await;
        match reply {
            "" => {
                tokio::time::pause();
                tokio::time::advance(Duration::from_secs(31)).await;
                tokio::time::resume();
            }
            _ => s.say(reply),
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_ne!(s.hud.state(), State::Confirm, "{reply}");
        // Pozdní „ano“ už nic nepřidá.
        s.api.push_message_stream(BetaMessage::mock("Prosím?"));
        s.say("ano");
        s.wait_for_text("Prosím?").await;
        assert_eq!(tasks_of(&s).len(), count, "{reply}");
        assert!(reminders_told(&s).is_empty(), "{reply}");
    }
    s.end().await;
}

#[tokio::test]
async fn offer_belongs_to_the_local_command() {
    let s = start("nabidka-cizi");
    for (i, who) in ["akce Clauda", "Claude Desktop", "krok plánu"]
        .iter()
        .enumerate()
    {
        let add = Action::AddTask(format!("úkol {i} zítra v osm"));
        s.tools.run_for(who, &add).unwrap();
        assert!(s.tools.offer.lock().unwrap().is_none(), "{who}");
        s.say("vypni zvuk");
        s.wait_for_text("Zvuk je vypnutý").await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(s.hud.state(), State::Done, "{who}");
    }
    // Ani nabídka, kterou si nikdo nevyzvedl, nepatří k další větě.
    let add = Action::AddTask("umýt auto zítra v osm".into());
    s.tools.run(&add).unwrap();
    assert!(s.tools.offer.lock().unwrap().is_some());
    s.say("vypni zvuk");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.hud.state(), State::Done);
    assert!(s.tools.offer.lock().unwrap().is_none());
    s.end().await;
}

#[tokio::test]
async fn unsupported_repeat_offers_a_task() {
    const SAID: &str = "Tohle opakování u připomínek neumím, jen každý den, ve všední dny \
                        nebo v určené dny v týdnu.";
    const QUESTION: &str = "Mám z toho udělat opakovaný úkol? Nebo řekněte, kdy se mám ozvat.";
    for (reply, tasks, reminders) in [("ano", 1, 0), ("zítra v osm", 0, 1), ("ne", 0, 0)] {
        let s = start("opakovani-jako-ukol");
        s.say("připomeň mi každý měsíc zaplatit nájem");
        s.wait_for_state_text(State::Confirm, QUESTION).await;
        assert!(is_told(&s, SAID) && !is_told(&s, "Kdy se mám ozvat?"));
        s.say(reply);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(tasks_of(&s).len(), tasks, "{reply}");
        assert_eq!(reminders_told(&s).len(), reminders, "{reply}");
        if reply == "ano" {
            assert!(is_told(&s, "Opakovaný úkol: zaplatit nájem"));
        }
        if reminders == 1 {
            assert!(is_told(&s, "zítra v 8:00: zaplatit nájem"));
        }
        assert!(s.api.requests().is_empty(), "{reply}");
        s.end().await;
    }
    // „Nezapomenout“ v textu připomínky není odmítnutí.
    let s = start("opakovani-nezapomenout");
    s.say("připomeň mi každý měsíc že ne vždy platí sleva");
    s.wait_for_state_text(State::Confirm, QUESTION).await;
    s.say("zítra v osm");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(reminders_told(&s).len(), 1);
    s.end().await;
}

/// Zítra v tolik hodin.
fn tomorrow_at(hour: i64) -> i64 {
    let day = Now::local().stamp().div_euclid(crate::clock::DAY) + 1;
    day * crate::clock::DAY + hour * 3600
}

fn add_habit(s: &Setup, name: &str) {
    let ask = crate::habits::Ask::New(name.into());
    s.tools.habits.ask(&ask, Now::local()).unwrap();
}

fn add_routine(s: &Setup, sentence: &str) {
    let plan = crate::routines::Plan {
        at: tomorrow_at(9),
        repeat: crate::when::Repeat::Denne,
        sentence: sentence.into(),
    };
    s.tools.routines.add(plan, Now::local()).unwrap();
}

#[tokio::test]
async fn order_without_a_list_is_asked() {
    let s = start("poradi-bez-vypisu");
    add_reminders(&s, &[(1, 8, "zavolat mámě"), (2, 9, "vynést koš")]);
    s.say("smaž první připomínku");
    s.wait_for_shown("První připomínka je zavolat mámě, zítra v 8:00. Mám ji smazat?")
        .await;
    s.say("kolik je hodin");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reminders_of(&s).len(), 2);
    s.say("smaž první připomínku");
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("Smazáno: zavolat mámě.").await;
    assert_eq!(reminders_of(&s), ["vynést koš"]);
    s.end().await;
}

#[tokio::test]
async fn other_kind_is_told_and_asked() {
    let s = start("jiny-druh");
    s.tools.tasks.add("zalít kytky každý den").unwrap();
    add_habit(&s, "číst");
    add_reminders(&s, &[(1, 8, "vynést koš"), (1, 10, "zubař")]);
    for (said, question) in [
        (
            "smaž připomínku zalít kytky",
            "Připomínku zalít kytky nemám, je to opakovaný úkol. Mám ho smazat?",
        ),
        (
            "smaž připomínku číst",
            "Připomínku číst nemám, je to návyk. Mám ho smazat?",
        ),
        (
            "smaž úkol zubař",
            "Úkol zubař nemám, je to připomínka. Mám ji smazat?",
        ),
        (
            "smaž úkol vynést koš",
            "Úkol vynést koš nemám, je to připomínka. Mám ji smazat?",
        ),
        (
            "smaž návyk zalít kytky",
            "Návyk zalít kytky nemám, je to opakovaný úkol. Mám ho smazat?",
        ),
        (
            "zruš rutinu zubař",
            "Rutinu zubař nemám, je to připomínka. Mám ji smazat?",
        ),
    ] {
        s.say(said);
        s.wait_for_shown(question).await;
        s.say("ne");
        s.wait_for_shown("Dobře").await;
        assert_eq!(s.tools.tasks.count(), 1, "{said}");
        assert_eq!(s.tools.habits.all().len(), 1, "{said}");
        assert_eq!(reminders_of(&s).len(), 2, "{said}");
    }
    s.say("smaž úkol zubař");
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("Smazáno: zubař.").await;
    assert_eq!(reminders_of(&s), ["vynést koš"]);
    s.end().await;
}

#[tokio::test]
async fn same_name_elsewhere_is_offered() {
    let s = start("stejne-jmeno");
    add_reminders(&s, &[(1, 8, "vynést koš")]);
    add_routine(&s, "vynést koš");
    s.say("smaž připomínku vynést koš");
    s.wait_for_shown("Stejně se jmenuje i rutina. Mám ji smazat taky?")
        .await;
    assert!(reminders_of(&s).is_empty());
    assert_eq!(s.tools.routines.all().len(), 1);
    s.say("ano");
    s.wait_for_text("Smazáno: vynést koš.").await;
    assert!(s.tools.routines.all().is_empty());
    s.end().await;
}

#[tokio::test]
async fn repeating_reminders_only() {
    let s = start("jen-pravidelne");
    add_reminders(&s, &[(1, 8, "zubař")]);
    let now = Now::local();
    for (hour, text) in [(9, "vzít léky"), (10, "vynést koš")] {
        let daily = crate::when::Repeat::Denne;
        s.tools
            .reminders
            .add(tomorrow_at(hour), text, daily, false, now)
            .unwrap();
    }
    s.say("smaž všechny pravidelné připomínky");
    s.wait_for_shown("Smažu pravidelné připomínky, celkem 2. Můžu?")
        .await;
    s.say("ano");
    s.wait_for_text("Smazáno").await;
    assert_eq!(reminders_of(&s), ["zubař"]);

    s.tools.tasks.add("zalít kytky každý den").unwrap();
    s.say("zruš pravidelný úkol zalít kytky");
    s.wait_for(State::Done).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.tools.tasks.count(), 0);
    s.end().await;
}

#[tokio::test]
async fn ticking_searches_tasks_and_habits() {
    for (name, said) in [
        ("odskrt-cist", "odškrtni číst"),
        ("odskrt-cteni", "splnil jsem čtení"),
    ] {
        let s = start(name);
        add_habit(&s, "číst");
        s.say(said);
        s.wait_for(State::Done).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(s.tools.habits.waiting(Now::local()).is_empty(), "{said}");
        s.end().await;
    }
    let s = start("odskrt-oboji");
    add_habit(&s, "číst");
    add_tasks(&s, &["číst"]);
    s.say("odškrtni číst");
    s.wait_for_text("Je to úkol i návyk. Který myslíte?").await;
    assert_eq!(s.tools.tasks.count(), 1);
    assert_eq!(s.tools.habits.waiting(Now::local()).len(), 1);
    s.say("odškrtni úkol číst");
    s.wait_for_text("Hotovo").await;
    assert_eq!(s.tools.tasks.count(), 0);
    s.end().await;
}

#[tokio::test]
async fn bulk_delete_says_how_many() {
    let now = Now::local();
    let s = start("hromadne-s-poctem");
    // Při nule se neptá.
    s.say("zruš všechny připomínky");
    s.wait_for_text("Žádné připomínky nemáte.").await;
    for text in ["jedna", "dvě", "tři", "čtyři"] {
        let at = now.stamp() + 3600;
        let repeat = crate::when::Repeat::Jednou;
        s.tools.reminders.add(at, text, repeat, false, now).unwrap();
    }
    for sentence in ["ztlum zvuk", "zesil"] {
        let plan = routines::Plan {
            at: now.stamp() + 3600,
            repeat: crate::when::Repeat::Denne,
            sentence: sentence.into(),
        };
        s.tools.routines.add(plan, now).unwrap();
    }
    let action = vec![Action::Volume(crate::tools::Volume::Up)];
    assert!(s.tools.learned.teach("kafe", action).unwrap());
    for label in ["vajíčka", "těsto"] {
        s.tools.timers.set(600, label).unwrap();
    }
    let watch = |name: &str| {
        let object = crate::watch::Object::Program(name.into());
        s.tools.watches.start(&object, &s.fake, false).unwrap();
    };
    watch("Spotify");
    watch("Spotify");
    for (said, question) in [
        (
            "zruš všechny připomínky",
            "Pozor, smažu všechny připomínky, celkem 4. Opravdu?",
        ),
        (
            "zruš všechny rutiny",
            "Pozor, zruším všechny rutiny, celkem 2. Opravdu?",
        ),
        (
            "zapomeň naučené povely",
            "Pozor, zapomenu všechno, co jsem se naučila, povelů celkem 1. Opravdu?",
        ),
        (
            "zruš všechny časovače",
            "Zruším všechny časovače, celkem 2. Můžu?",
        ),
        (
            "přestaň hlídat všechno",
            "Přestanu hlídat všechno, celkem 2. Můžu?",
        ),
    ] {
        s.say(said);
        s.wait_for_shown(question).await;
        assert_eq!(s.hud.text(), question);
        s.say("ne");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert_eq!(s.tools.reminders.all().len(), 4);
    assert_eq!(s.tools.routines.all().len(), 2);
    assert_eq!(s.tools.learned.count(), 1);
    assert_eq!(s.tools.timers.all().len(), 2);
    assert_eq!(s.tools.watches.names().len(), 2);

    // I jediný časovač a hlídání se u „všechny“ ptá.
    s.tools.timers.cancel();
    s.tools.watches.cancel();
    s.tools.timers.set(600, "").unwrap();
    watch("Spotify");
    for (said, question) in [
        (
            "zruš všechny časovače",
            "Zruším všechny časovače, celkem 1. Můžu?",
        ),
        (
            "přestaň hlídat všechno",
            "Přestanu hlídat všechno, celkem 1. Můžu?",
        ),
    ] {
        s.say(said);
        s.wait_for_shown(question).await;
        s.say("ano");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(s.tools.timers.all().is_empty());
    assert!(s.tools.watches.names().is_empty());
    s.end().await;

    // Do počtu patří i věta, kterou o smazání žádá.
    let s = start("smazat-zaznam-s-poctem");
    s.tools.db.record("akce", "první");
    s.tools.db.record("akce", "druhý");
    s.say("smaž záznam");
    s.wait_for(State::Confirm).await;
    assert_eq!(
        s.hud.text(),
        "Pozor, smažu celý záznam, zápisů celkem 3. Opravdu?"
    );
    s.say("ne");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.tools.db.log_count().unwrap() >= 3);
    s.end().await;
}

#[tokio::test]
async fn two_tabs_are_not_the_second() {
    let closed = |s: &Setup| {
        let done = s.fake.0.lock().unwrap();
        done.iter().filter(|d| d.starts_with("tab Close")).count()
    };
    let s = start("dve-zalozky");
    s.front.lock().unwrap().push("chrome.exe".into());
    s.say("zavři dvě záložky");
    s.wait_for(State::Confirm).await;
    assert_eq!(s.hud.text(), "Mám zavřít poslední dvě záložky?");
    assert_eq!(closed(&s), 0);
    s.say("ano");
    for _ in 0..200 {
        if closed(&s) == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(closed(&s), 2);
    s.end().await;

    let s = start("druha-zalozka");
    s.front.lock().unwrap().push("chrome.exe".into());
    let found = crate::local::find("zavři druhou záložku", &s.tools);
    let second = Action::Tab(crate::tools::Tabs::Close(Some(crate::tools::Which::At(1))));
    assert_eq!(found, Some(crate::local::Local::Do(second)));
    s.end().await;
}

/// Rutina na pondělí v 9:00, jak ji dřív založila Luna.
fn add_monday_routine(s: &Setup, sentence: &str) {
    add_weekly_routine(s, sentence, 1);
}

fn add_weekly_routine(s: &Setup, sentence: &str, weekday: u16) {
    let mut at = tomorrow_at(9);
    while crate::clock::Now::from_stamp(at).weekday != weekday {
        at += crate::clock::DAY;
    }
    add_routine_at(s, sentence, at, crate::when::Repeat::Tydne);
}

fn add_routine_at(s: &Setup, sentence: &str, at: i64, repeat: crate::when::Repeat) {
    let plan = crate::routines::Plan {
        at,
        repeat,
        sentence: sentence.into(),
    };
    s.tools.routines.add(plan, Now::local()).unwrap();
}

#[tokio::test]
async fn daily_and_workday_routines_are_converted() {
    use crate::tasks::Unit::{Den, Pracovni};
    use crate::when::Repeat;
    let s = start("prevod-denne");
    for (sentence, repeat) in [
        ("přidej úkol vynést koš", Repeat::Pracovni),
        ("přidej úkol zalít kytky", Repeat::Denne),
        ("přidej návyk cvičit", Repeat::Pracovni),
        ("přidej návyk číst", Repeat::Denne),
    ] {
        add_routine_at(&s, sentence, tomorrow_at(9), repeat);
    }
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("Převedeno:").await;
    assert!(s.tools.routines.all().is_empty());
    let mut tasks: Vec<_> = s
        .tools
        .tasks
        .all()
        .into_iter()
        .map(|t| (t.text, t.opakovani.map(|e| (e.jednotka, e.po))))
        .collect();
    tasks.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        tasks,
        [
            ("vynést koš".to_string(), Some((Pracovni, 1))),
            ("zalít kytky".to_string(), Some((Den, 1))),
        ]
    );
    let habits: Vec<_> = s
        .tools
        .habits
        .all()
        .into_iter()
        .map(|h| (h.nazev, h.tydne))
        .collect();
    assert_eq!(habits, [("cvičit".to_string(), 5), ("číst".to_string(), 7)]);
    s.end().await;
}

#[tokio::test]
async fn conversion_is_offered_once() {
    let one = "Mám 1 rutinu, která měla být opakovaný úkol. Mám to převést?";
    // Prázdná odpověď nechá otázku vypršet.
    for (name, reply) in [("prevod-ne", "ne"), ("prevod-ticho", "")] {
        let s = start(name);
        add_monday_routine(&s, "přidej úkol vynést koš");
        s.wait_for_state_text(State::Confirm, one).await;
        match reply {
            "" => {
                tokio::time::pause();
                tokio::time::advance(Duration::from_secs(31)).await;
                tokio::time::resume();
            }
            _ => s.say(reply),
        }
        // Na otázku se přijde nejvýš jednou za sekundu, po dvou by tu už byla znovu.
        tokio::time::sleep(Duration::from_millis(2200)).await;
        assert_ne!(s.hud.state(), State::Confirm, "{reply}");
        assert_eq!(s.tools.routines.all().len(), 1, "{reply}");
        assert_eq!(s.tools.tasks.count(), 0, "{reply}");
        s.say("převeď rutiny na úkoly");
        s.wait_for_text("Převedeno: vynést koš, každé pondělí.")
            .await;
        assert!(s.tools.routines.all().is_empty(), "{reply}");
        s.end().await;
    }
    let s = start("prevod-tri");
    add_monday_routine(&s, "přidej úkol vynést koš");
    add_monday_routine(&s, "přidej úkol zalít kytky");
    add_monday_routine(&s, "přidej návyk cvičit");
    s.wait_for_state_text(
        State::Confirm,
        "Mám 3 rutiny, které měly být úkoly nebo návyky. Mám je převést?",
    )
    .await;
    s.end().await;
}

#[tokio::test]
async fn conversion_waits_while_something_is_fullscreen() {
    let s = start("prevod-cela-obrazovka");
    s.fake.9.lock().unwrap().fullscreen = true;
    add_monday_routine(&s, "přidej úkol vynést koš");
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert_ne!(s.hud.state(), State::Confirm);
    s.fake.9.lock().unwrap().fullscreen = false;
    s.wait_for(State::Confirm).await;
    s.end().await;
}

#[tokio::test]
async fn conversion_can_be_taken_back() {
    let s = start("prevod-vratit");
    add_monday_routine(&s, "přidej úkol vynést koš");
    let before = s.tools.routines.all();
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("Převedeno: vynést koš, každé pondělí. Hodinu úkol nemá.")
        .await;
    assert!(s.tools.routines.all().is_empty());
    assert_eq!(tasks_of(&s), ["vynést koš"]);
    s.say("vrať to");
    s.wait_for_text("zpátky").await;
    assert_eq!(s.tools.routines.all(), before);
    assert_eq!(s.tools.tasks.count(), 0);
    s.end().await;
}

#[tokio::test]
async fn converted_task_that_exists_starts_repeating() {
    let s = start("prevod-uz-je");
    add_tasks(&s, &["vynést koš"]);
    add_monday_routine(&s, "přidej úkol vynést koš");
    add_monday_routine(&s, "přidej návyk cvičit");
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("Hodinu úkol ani návyk nemá.").await;
    assert!(s.tools.routines.all().is_empty());
    assert_eq!(tasks_of(&s), ["vynést koš"]);
    assert!(s.tools.tasks.all()[0].opakovani.is_some());
    assert_eq!(s.tools.habits.all()[0].nazev, "cvičit");
    assert_eq!(s.tools.habits.all()[0].tydne, 1);
    s.end().await;
}

#[tokio::test]
async fn converted_task_keeps_project_and_priority() {
    let s = start("prevod-vlastnosti");
    s.tools.tasks.add("zalít kytky, důležité").unwrap();
    // Tenhle se už opakuje stejně jako rutina, ta ho jen přestane přidávat.
    s.tools.tasks.add("vyprat, každé pondělí").unwrap();
    add_monday_routine(&s, "přidej úkol vyprat");
    add_monday_routine(&s, "přidej úkol vynést koš, projekt Luna");
    add_monday_routine(&s, "přidej úkol zalít kytky, důležité");
    add_monday_routine(&s, "přidej úkol umýt auto, důležité");
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("Převedeno:").await;
    assert!(s.tools.routines.all().is_empty());
    let mut tasks = s.tools.tasks.all();
    tasks.sort_by(|a, b| a.text.cmp(&b.text));
    let found: Vec<_> = tasks
        .iter()
        .map(|t| (t.text.as_str(), t.projekt.as_deref(), t.priorita))
        .collect();
    use crate::tasks::Priority::{Bezna, Vysoka};
    assert_eq!(
        found,
        [
            ("umýt auto", None, Vysoka),
            ("vynést koš", Some("Luna"), Bezna),
            ("vyprat", None, Bezna),
            ("zalít kytky", None, Vysoka),
        ]
    );
    assert!(tasks.iter().all(|t| t.opakovani.is_some()));
    assert_eq!(s.tools.projects.all()[0].nazev, "Luna");
    s.end().await;
}

#[tokio::test]
async fn routine_with_another_rhythm_stays() {
    let s = start("prevod-dva-dny");
    add_weekly_routine(&s, "přidej úkol zalít kytky", 1);
    add_weekly_routine(&s, "přidej úkol zalít kytky", 4);
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("úkol „zalít kytky“ se už opakuje jinak")
        .await;
    assert_eq!(tasks_of(&s), ["zalít kytky"]);
    let left = s.tools.routines.all();
    assert_eq!(left.len(), 1);
    let due = s.tools.tasks.all()[0].termin.unwrap();
    assert_ne!(left[0].at().div_euclid(crate::clock::DAY) % 7, due % 7);
    s.end().await;
}

#[tokio::test]
async fn routine_for_a_differently_frequent_habit_stays() {
    let s = start("prevod-navyk-je");
    let habit = crate::habits::Ask::New("cvičit".into());
    s.tools.habits.ask(&habit, Now::local()).unwrap();
    add_monday_routine(&s, "přidej návyk cvičit");
    add_monday_routine(&s, "přidej úkol vynést koš");
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text(
        "Hodinu úkol nemá. Nepovedlo se „přidej návyk cvičit“: návyk „cvičit“ už máte každý den.",
    )
    .await;
    let left = s.tools.routines.all();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].veta, "přidej návyk cvičit");
    assert_eq!(s.tools.habits.all()[0].tydne, 7);
    s.end().await;
}

#[tokio::test]
async fn converted_habit_keeps_its_frequency() {
    let s = start("prevod-navyk-za-tyden");
    add_monday_routine(&s, "přidej návyk běhat dvakrát za týden");
    s.wait_for(State::Confirm).await;
    s.say("ano");
    s.wait_for_text("Převedeno:").await;
    let habits = s.tools.habits.all();
    assert_eq!((habits[0].nazev.as_str(), habits[0].tydne), ("běhat", 2));
    s.end().await;
}

/// Dva monitory vedle sebe, okno v popředí na levém.
fn two_screens(s: &Setup) {
    use crate::sight::{Area, Monitor};
    let eye = |s: &mut crate::settings::Settings| s.mistni_model_obraz = "m.gguf".into();
    s.tools.db.store().change(eye).unwrap();
    let monitor = |left: i32, front| Monitor {
        area: Area {
            left,
            top: 0,
            right: left + 1920,
            bottom: 1080,
        },
        front,
        empty: false,
    };
    s.fake.9.lock().unwrap().monitors = vec![monitor(0, true), monitor(1920, false)];
}

const PROGRAMS: &str = "V popředí máte Spotify.";
const UNSEEN: &str = "Obrazovku teď popsat neumím.";
const DOING_NOTE: &str = "(popsala jsem, co se děje na počítači)";

#[tokio::test]
async fn programs_first_then_the_screen() {
    let slow = slow_model(
        "image_url",
        Duration::from_millis(700),
        "Máte otevřený editor.",
    );
    let s = start_on("deni-poradi", Some(slow));
    two_screens(&s);
    s.say("co se děje na počítači");
    for _ in 0..100 {
        if is_told(&s, PROGRAMS) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(is_told(&s, PROGRAMS), "{:?}", s.feed.entries());
    assert!(!is_told(&s, "editor"), "{:?}", s.feed.entries());
    s.wait_for_text("Máte otevřený editor.").await;
    let log = s.tools.db.search("", None, 20).unwrap();
    let luna: Vec<_> = log.iter().filter(|e| e.kind == "Luna").collect();
    assert_eq!(luna.len(), 1, "{luna:?}");
    assert_eq!(luna[0].text, DOING_NOTE);
    assert!(s.api.requests().is_empty());
    s.end().await;
}

#[tokio::test]
async fn screen_that_cannot_be_seen_is_said() {
    let without = start("deni-bez-modelu");
    let locked = start_with("deni-zamek", Some("Vidím editor."));
    locked.fake.1.lock().unwrap().app = "LockApp".into();
    let game = start_with("deni-hra", Some("Vidím editor."));
    game.fake.9.lock().unwrap().fullscreen = true;
    for s in [without, locked, game] {
        two_screens(&s);
        s.say("co dělá počítač");
        s.wait_for_text(UNSEEN).await;
        assert!(is_told(&s, PROGRAMS), "{:?}", s.feed.entries());
        assert!(!is_told(&s, "editor"), "{:?}", s.feed.entries());
        s.end().await;
    }
}

#[tokio::test]
async fn two_monitors_two_sentences() {
    let model = fake_model_with(vec![
        "Máte otevřený editor. Vlevo je strom souborů.",
        "Běží tam pošta. Jsou v ní tři zprávy.",
    ]);
    let s = start_on("deni-dva", Some(model));
    two_screens(&s);
    s.say("co tam běží");
    s.wait_for_text("Na pravé obrazovce: Běží tam pošta.").await;
    assert_eq!(
        s.hud.text(),
        "Na levé obrazovce: Máte otevřený editor.\nNa pravé obrazovce: Běží tam pošta."
    );
    // Místnímu modelu se soukromé okno nefotí.
    let shots = monitor_shots(&s);
    assert!(!shots.is_empty());
    assert!(
        shots.iter().all(|l| l.contains("everything: false")),
        "{shots:?}"
    );
    s.end().await;
}

#[tokio::test]
async fn phone_asks_what_goes_on_there_and_hears_lunas_own_work() {
    let s = start("deni-telefon");
    let timer = s.tools.timers.set(600, "vejce");
    timer.unwrap();
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::Text("co se tam děje".into()));
    let said = told(&mut events, "jarvis").await;
    let text = said["text"].as_str().unwrap();
    assert!(text.starts_with(PROGRAMS), "{text}");
    assert!(text.ends_with("Já právě hlídám časovač."), "{text}");
    s.end().await;
}

/// Dva monitory s nějakým obsahem, zapnutá volba a telefon, který umí obrázky.
fn screens_setup(
    s: &Setup,
) -> (
    Line,
    tokio::sync::broadcast::Receiver<Option<serde_json::Value>>,
) {
    two_screens(s);
    let on = |s: &mut crate::settings::Settings| s.telefon_snimky = true;
    s.tools.db.store().change(on).unwrap();
    let (line, events) = fake_phone("a");
    line.set_shows_pictures();
    (line, events)
}

const SCREENS_OFF: &str = "Snímky do telefonu jsou vypnuté. Zapnete je u počítače v Nastavení, \
                           v kartě Telefon.";
const SCREENS_LOCKED: &str = "Obrazovku teď vyfotit nejde, počítač je nejspíš zamčený.";

/// Popisek bez času, ten musí být na konci jako „14:32“.
fn untimed(picture: &serde_json::Value) -> String {
    let text = picture["text"].as_str().unwrap();
    let (what, time) = text.rsplit_once(", ").unwrap();
    let (hour, minute) = time.split_once(':').unwrap();
    assert!(hour.parse::<u8>().is_ok() && minute.len() == 2, "{text}");
    what.into()
}

fn monitor_shots(s: &Setup) -> Vec<String> {
    let log = s.fake.0.lock().unwrap();
    let shots = log.iter().filter(|l| l.starts_with("shot Monitor"));
    shots.cloned().collect()
}

#[tokio::test]
async fn screens_reach_the_phone() {
    let s = start("snimky-do-telefonu");
    let (line, mut events) = screens_setup(&s);
    s.phone(&line, Order::Text("pošli mi snímky obrazovek".into()));
    assert_eq!(
        untimed(&told(&mut events, "obrazek").await),
        "Levá obrazovka"
    );
    assert_eq!(
        untimed(&told(&mut events, "obrazek").await),
        "Pravá obrazovka"
    );
    s.wait_for_text("Snímek obrazovky odešel do telefonu").await;
    let shots = monitor_shots(&s);
    assert_eq!(shots.len(), 2, "{shots:?}");
    assert!(shots.iter().all(|l| l.contains("sharp: true")), "{shots:?}");
    // Na vyžádaném snímku je i terminál a správce hesel.
    assert!(
        shots.iter().all(|l| l.contains("everything: true")),
        "{shots:?}"
    );
    let log = s.tools.db.search("", None, 20).unwrap();
    let luna: Vec<_> = log.iter().filter(|e| e.kind == "Luna").collect();
    assert_eq!(luna.len(), 1, "{luna:?}");
    assert_eq!(luna[0].text, "Poslala jsem do telefonu 2 snímky obrazovky.");

    s.phone(&line, Order::Text("pošli to podrobněji".into()));
    for expected in [
        "Levá obrazovka, levá půlka",
        "Levá obrazovka, pravá půlka",
        "Pravá obrazovka, levá půlka",
        "Pravá obrazovka, pravá půlka",
    ] {
        assert_eq!(untimed(&told(&mut events, "obrazek").await), expected);
    }
    // Na disk ani do historie nic.
    let log = s.tools.db.search("", None, 20).unwrap();
    assert!(log.iter().all(|e| e.kind != history::PICTURE), "{log:?}");
    let fake = s.fake.0.lock().unwrap().clone();
    assert!(fake.iter().all(|l| !l.starts_with("save")), "{fake:?}");
    assert!(s.api.requests().is_empty());
    s.end().await;
}

#[tokio::test]
async fn only_the_asking_phone_gets_the_screens() {
    let s = start("snimky-jen-tazateli");
    let (line, mut events) = screens_setup(&s);
    let (other, mut others) = fake_phone("b");
    other.set_shows_pictures();
    s.phone(&line, Order::Text("pošli mi druhou obrazovku".into()));
    assert_eq!(
        untimed(&told(&mut events, "obrazek").await),
        "Pravá obrazovka"
    );

    // Rozhovor se přesune hned po žádosti.
    s.phone(&line, Order::Text("pošli mi screenshot".into()));
    s.phone(&other, Order::Text("kolik je hodin".into()));
    told(&mut others, "jarvis").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    while let Ok(message) = others.try_recv() {
        assert_ne!(message.unwrap()["typ"], "obrazek");
    }

    s.say("pošli mi snímky obrazovek");
    s.wait_for_text("Snímky posílám jen na přání z telefonu.")
        .await;
    s.end().await;
}

#[tokio::test]
async fn screens_are_refused_when_off() {
    let s = start("snimky-vypnute");
    two_screens(&s);
    let (line, mut events) = fake_phone("a");
    line.set_shows_pictures();
    s.phone(&line, Order::Text("pošli mi screenshot".into()));
    assert_eq!(told(&mut events, "jarvis").await["text"], SCREENS_OFF);
    s.phone(&line, Order::Text("zašlete mi screenshot".into()));
    assert_eq!(told(&mut events, "jarvis").await["text"], SCREENS_OFF);
    s.phone(
        &line,
        Order::Text("zapni snímky obrazovek do telefonu".into()),
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!s.tools.db.store().get().telefon_snimky);
    assert!(monitor_shots(&s).is_empty());

    let on = |s: &mut crate::settings::Settings| s.telefon_snimky = true;
    s.tools.db.store().change(on).unwrap();
    let (old, mut olds) = fake_phone("b");
    s.phone(&old, Order::Text("zašlete mi screenshot".into()));
    assert_eq!(
        told(&mut olds, "jarvis").await["text"],
        "Tahle verze aplikace obrázky neukáže."
    );
    assert!(monitor_shots(&s).is_empty());
    s.end().await;
}

#[tokio::test]
async fn show_me_stays_a_description_until_a_picture_can_go() {
    let s = start_with("snimky-popis", Some("{}"));
    two_screens(&s);
    let ask = || Order::Text("ukaž mi, co je na monitorech".into());
    // Vypnutá volba.
    let (line, mut events) = fake_phone("a");
    line.set_shows_pictures();
    s.phone(&line, ask());
    let said = told_text(&mut events).await;
    assert!(said.starts_with("Na levé obrazovce"), "{said}");
    let shots = monitor_shots(&s);
    assert!(!shots.is_empty(), "obrazovky se nepopisovaly");
    assert!(shots.iter().all(|l| l.contains("everything: false")));

    // Aplikace bez obrázků.
    let on = |s: &mut crate::settings::Settings| s.telefon_snimky = true;
    s.tools.db.store().change(on).unwrap();
    let (old, mut olds) = fake_phone("b");
    s.phone(&old, ask());
    let said = told_text(&mut olds).await;
    assert!(said.starts_with("Na levé obrazovce"), "{said}");
    s.end().await;
}

#[tokio::test]
async fn overview_offers_the_screens() {
    let s = start("snimky-nabidka");
    let (line, mut events) = screens_setup(&s);
    let ask = || Order::Text("co se děje na počítači".into());
    s.phone(&line, ask());
    let question = told(&mut events, "otazka").await;
    assert_eq!(question["text"], "Mám poslat i snímky?");
    assert!(monitor_shots(&s).iter().all(|l| !l.contains("sharp: true")));
    s.phone(&line, Order::Text("ne".into()));
    tokio::time::sleep(Duration::from_millis(200)).await;
    while let Ok(message) = events.try_recv() {
        assert_ne!(message.unwrap()["typ"], "obrazek");
    }

    s.phone(&line, ask());
    told(&mut events, "otazka").await;
    s.phone(&line, Order::Text("ano".into()));
    assert_eq!(
        untimed(&told(&mut events, "obrazek").await),
        "Levá obrazovka"
    );

    let off = |s: &mut crate::settings::Settings| s.telefon_snimky = false;
    s.tools.db.store().change(off).unwrap();
    s.phone(&line, ask());
    tokio::time::sleep(Duration::from_millis(500)).await;
    while let Ok(message) = events.try_recv() {
        assert_ne!(message.unwrap()["typ"], "otazka");
    }
    s.end().await;
}

#[tokio::test]
async fn locked_screen_sends_nothing() {
    let locked = start("snimky-zamek");
    let (line, mut events) = screens_setup(&locked);
    locked.fake.1.lock().unwrap().app = "LockApp".into();
    // Žádný monitor nejde vyfotit, i když se program v popředí tváří jinak.
    let black = start("snimky-cerne");
    let (second, mut seconds) = screens_setup(&black);
    black.fake.9.lock().unwrap().hidden = [0, 1920].into();
    for (s, line, events) in [(locked, line, &mut events), (black, second, &mut seconds)] {
        s.phone(&line, Order::Text("pošli mi screenshot".into()));
        loop {
            let message = events.recv().await.unwrap().unwrap();
            assert_ne!(message["typ"], "obrazek");
            if message["typ"] == "jarvis" {
                assert_eq!(message["text"], SCREENS_LOCKED);
                break;
            }
        }
        s.end().await;
    }
}

#[tokio::test]
async fn own_window_in_front_does_not_mean_locked() {
    let s = start("snimky-vlastni-okno");
    let (line, mut events) = screens_setup(&s);
    s.fake.1.lock().unwrap().app = crate::tools::tests::OWN_WINDOW.into();
    s.phone(&line, Order::Text("pošli mi screenshot".into()));
    assert_eq!(
        untimed(&told(&mut events, "obrazek").await),
        "Levá obrazovka"
    );
    s.end().await;
}

#[tokio::test]
async fn finer_screens_follow_only_their_own_request() {
    let s = start("snimky-podrobneji");
    let (line, mut events) = screens_setup(&s);
    let (other, mut others) = fake_phone("b");
    other.set_shows_pictures();
    // Věta, která o snímky nežádá, jde ke Claudovi. Bez odpovědi by zkušební Claude padal.
    for _ in 0..8 {
        s.api.push_message_stream(BetaMessage::mock("Nevím."));
    }
    let finer = || Order::Text("pošli mi to podrobněji".into());
    let note = Attached {
        text: "poznámka".into(),
        ..Attached::default()
    };
    let between = [
        (&other, finer()),
        (&line, Order::Text("kolik je hodin".into())),
        (&line, Order::NewTalk),
        (&line, Order::With("dej to do schránky".into(), note)),
        // Rozhovor odejde k počítači a s další větou se vrátí.
        (&line, Order::ToComputer),
    ];
    for (from, order) in between {
        s.phone(&line, Order::Text("pošli mi druhou obrazovku".into()));
        told(&mut events, "obrazek").await;
        s.wait_for_text("Snímek obrazovky odešel do telefonu").await;
        let before = monitor_shots(&s).len();
        let asked = from == &other;
        s.phone(from, order);
        // Druhý telefon se ptá sám, po ostatním se ptá ten první znovu.
        if !asked {
            tokio::time::sleep(Duration::from_millis(200)).await;
            s.phone(&line, finer());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(monitor_shots(&s).len(), before);
        while let Ok(message) = others.try_recv() {
            assert_ne!(message.unwrap()["typ"], "obrazek");
        }
        while let Ok(message) = events.try_recv() {
            assert_ne!(message.unwrap()["typ"], "obrazek");
        }
    }
    s.end().await;
}

#[tokio::test]
async fn screenshot_at_the_computer_is_only_saved() {
    let s = start("snimky-u-pocitace");
    let (_line, mut events) = screens_setup(&s);
    s.say("udělej screenshot");
    s.wait_for(State::Done).await;
    let log = s.fake.0.lock().unwrap().clone();
    assert!(log.iter().any(|l| l == "screen Screenshot"), "{log:?}");
    assert!(monitor_shots(&s).is_empty());
    while let Ok(message) = events.try_recv() {
        assert_ne!(message.unwrap()["typ"], "obrazek");
    }
    s.end().await;
}

/// Pravidla na tuhle větu sama založí událost.
const STEP_BY_STEP: &str = "naplánuj a udělej schůzku s Petrem v pátek v deset";

#[tokio::test]
async fn step_by_step_wish_skips_local_rules() {
    let s = start("po-krocich-claude");
    claude_answers(&s);
    s.say(&format!("{STEP_BY_STEP} a mail k ní"));
    s.wait_for_text("Odpovídá Claude.").await;
    assert_eq!(s.api.requests().len(), 1);
    let sent = s.api.requests()[0].json()["messages"].to_string();
    assert!(
        sent.contains("Uživatel chce plán, použij plan_task."),
        "{sent}"
    );
    assert!(s.tools.agenda.all().is_empty());
    s.end().await;
}

#[tokio::test]
async fn step_by_step_without_claude_stays_as_today() {
    // Vyčerpaný měsíční limit.
    let s = start("po-krocich-limit");
    s.tools
        .db
        .store()
        .change(|c| c.limit_mesicne = 1.0)
        .unwrap();
    s.spending.add(2.0);
    s.say(STEP_BY_STEP);
    for _ in 0..200 {
        if !s.tools.agenda.all().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(s.tools.agenda.all().len(), 1);
    assert!(s.api.requests().is_empty());
    s.end().await;

    // Bez klíče.
    let (tools, _) = fake_tools("po-krocich-bez-klice");
    let (tools, store) = (Arc::new(tools), Store::in_memory());
    let (games, front, _) = fake_games("po-krocich-bez-klice", store.clone());
    front.lock().unwrap().push("explorer.exe".into());
    let assistant = Assistant::new(
        Arc::clone(&tools),
        None,
        None,
        Hud::off(),
        store.clone(),
        Spending::in_memory(),
        Router::new(store, || false),
        games,
    );
    let (input, inputs) = mpsc::unbounded_channel();
    let running = tokio::spawn(assistant.run(inputs));
    let _ = input.send(Input::Voice(Voice::KeyDown));
    let _ = input.send(Input::Voice(Voice::Text(STEP_BY_STEP.into())));
    for _ in 0..200 {
        if !tools.agenda.all().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(tools.agenda.all().len(), 1);
    let _ = input.send(Input::End);
    running.await.unwrap().unwrap();

    // Dotaz skončí bez spojení.
    let s = start("po-krocich-spojeni");
    s.api.push_api_error(
        401,
        anthropic::types::shared::ErrorType::Authentication,
        "bad",
    );
    s.say(STEP_BY_STEP);
    s.wait_for_shown("přihlášení ke Claude neplatí").await;
    assert!(s.tools.agenda.all().is_empty());
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.end().await;
}

fn tool(s: &Setup, name: &str, input: serde_json::Value) {
    let call = BetaToolUseBlockParam::builder()
        .id("toolu_1")
        .name(name)
        .input(input)
        .build();
    s.api.push_message_stream(BetaMessage::mock([call]));
}

/// Volání nástroje a konec kroku.
fn tool_step(s: &Setup, name: &str, input: serde_json::Value) {
    tool(s, name, input);
    s.api.push_message_stream(BetaMessage::mock("Hotovo."));
}

/// Odpověď Clauda s plánem; kroky jsou dvojice popisu a nástroje.
fn plans(s: &Setup, steps: &[(&str, &str)]) {
    let steps: Vec<_> = steps
        .iter()
        .map(|(what, tool)| json!({"what": what, "tool": tool}))
        .collect();
    tool(s, "plan_task", json!({"steps": steps}));
}

fn quiet(s: &Setup) {
    tool_step(s, "volume", json!({"change": "mute"}));
}

const MUTE: (&str, &str) = ("ztlumit zvuk", "volume");
const LOUDER: (&str, &str) = ("přidat zvuk", "volume");
const ASK_STEP: (&str, &str) = ("zapsat úkol", "add_task");
const PAUSED_SAID: &str = "Úkol jsem pozastavila. Řekněte „pokračuj“, nebo „ukonči úkol“.";
const AT_PHONE: &str = "Tenhle úkol se potvrzuje v telefonu.";

/// Druhý krok se zeptá na údaj.
fn asking_plan(s: &Setup) {
    plans(s, &[MUTE, ASK_STEP]);
    quiet(s);
}

fn asks(s: &Setup) {
    tool(
        s,
        "ask_user",
        json!({"question": "Na jakou adresu to mám připravit?"}),
    );
}

fn done(s: &Setup) -> Vec<String> {
    s.fake.0.lock().unwrap().clone()
}

fn times(s: &Setup, text: &str) -> usize {
    s.feed
        .entries()
        .iter()
        .filter(|e| e.text.contains(text))
        .count()
}

async fn until(what: &str, mut is: impl FnMut() -> bool) {
    for _ in 0..300 {
        if is() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nedočkal jsem se: {what}");
}

async fn said(s: &Setup, text: &str, count: usize) {
    let what = format!("{text} {count}×, záznam: {:?}", s.feed.entries());
    until(&what, || times(s, text) >= count).await;
}

async fn in_phase(s: &Setup, phase: PlanPhase) -> crate::feed::Plan {
    until(&format!("{phase:?}"), || {
        s.feed.plan().is_some_and(|p| p.phase == phase)
    })
    .await;
    s.feed.plan().unwrap()
}

async fn no_plan(s: &Setup) {
    until("konec úkolu", || {
        s.feed.plan().is_none() && !s.tools.plan_open.load(Ordering::Relaxed)
    })
    .await;
}

/// Posune hodiny o `time`, jako by uživatel mlčel.
async fn pass(time: Duration) {
    tokio::time::sleep(Duration::from_millis(150)).await;
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

#[tokio::test]
async fn plan_waits_for_yes() {
    let s = start("ukol-souhlas");
    plans(&s, &[MUTE, LOUDER]);
    s.say("udělej úklid");
    s.wait_for_text("Mám to na 2 kroky. První: ztlumit zvuk. Mám začít?")
        .await;
    let offered = in_phase(&s, PlanPhase::Offered).await;
    assert_eq!(offered.steps.len(), 2);
    assert_eq!(s.windows.load(Ordering::Relaxed), 1);
    assert!(done(&s).is_empty());
    pass(plan::OFFER + Duration::from_secs(1)).await;
    no_plan(&s).await;
    s.api
        .push_message_stream(BetaMessage::mock("Nevím, co myslíte."));
    s.say("ano");
    s.wait_for_text("Nevím, co myslíte.").await;
    assert!(done(&s).is_empty());

    plans(&s, &[MUTE, LOUDER, ("otevřít Spotify", "open_app")]);
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("vynech ten druhý");
    s.wait_for_text("Mám to na 2 kroky. První: ztlumit zvuk. Mám začít?")
        .await;
    assert_eq!(s.feed.plan().unwrap().steps.len(), 2);
    s.say("ne");
    s.wait_for_text("Dobře, nechám to být.").await;
    no_plan(&s).await;

    plans(&s, &[MUTE, LOUDER]);
    quiet(&s);
    tool_step(&s, "volume", json!({"change": "up"}));
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("ano");
    s.wait_for_text("Neověřeno: ztlumit zvuk; přidat zvuk.")
        .await;
    assert_eq!(done(&s), ["volume Mute", "volume Up"]);
    no_plan(&s).await;
    s.end().await;
}

/// Úkol z počítače se rozběhne a stojí na otázce z druhého kroku.
async fn start_asking(s: &Setup) -> crate::feed::Plan {
    asking_plan(s);
    asks(s);
    s.say("udělej úklid");
    in_phase(s, PlanPhase::Offered).await;
    s.say("ano");
    said(s, "Na jakou adresu to mám připravit?", 1).await;
    in_phase(s, PlanPhase::Running).await
}

fn click(s: &Setup, order: PlanOrder) {
    let _ = s.input.send(Input::Plan(order));
}

#[tokio::test]
async fn old_or_foreign_click_does_nothing() {
    let s = start("ukol-kliknuti");
    let (line, mut events) = fake_phone("a");
    plans(&s, &[MUTE, LOUDER]);
    s.say("udělej úklid");
    let old = in_phase(&s, PlanPhase::Offered).await;
    plans(&s, &[MUTE, LOUDER]);
    s.phone(&line, Order::Text("udělej úklid".into()));
    until("nový plán", || {
        s.feed.plan().is_some_and(|p| p.id != old.id)
    })
    .await;
    let new = s.feed.plan().unwrap();
    // Nabídka z telefonu okno na počítači neotevře.
    assert_eq!(s.windows.load(Ordering::Relaxed), 1);
    click(&s, PlanOrder::Start(old.id));
    click(&s, PlanOrder::Start(new.id));
    click(&s, PlanOrder::Go(new.id));
    said(&s, AT_PHONE, 2).await;
    assert_eq!(times(&s, AT_PHONE), 2);
    assert!(done(&s).is_empty());
    assert_eq!(s.feed.plan().unwrap().phase, PlanPhase::Offered);
    click(&s, PlanOrder::End(old.id));
    click(&s, PlanOrder::End(new.id));
    said(&s, "Dobře, nechám to být.", 1).await;
    no_plan(&s).await;
    while events.try_recv().is_ok() {}
    s.end().await;
}

#[tokio::test]
async fn answer_reaches_the_plan() {
    let s = start("ukol-odpoved");
    start_asking(&s).await;
    tool_step(&s, "add_task", json!({"text": "mail účetní"}));
    s.say("ucetni@firma.cz");
    said(&s, "Neověřeno", 1).await;
    no_plan(&s).await;
    // Věta šla do úkolu, běžný rozhovor s Claudem ji nedostal.
    let sent: Vec<String> = s
        .api
        .requests()
        .iter()
        .map(|r| r.json().to_string())
        .collect();
    let with_answer: Vec<&String> = sent
        .iter()
        .filter(|r| r.contains("ucetni@firma.cz"))
        .collect();
    assert!(!with_answer.is_empty());
    assert!(
        with_answer
            .iter()
            .all(|r| r.contains("Uživatel odpověděl: ucetni@firma.cz")),
        "{with_answer:?}"
    );

    let s = start("ukol-odpoved-povel");
    start_asking(&s).await;
    s.say("ztlum zvuk");
    in_phase(&s, PlanPhase::Paused).await;
    until("povel", || done(&s) == ["volume Mute", "volume Mute"]).await;
    s.say("pokračuj");
    said(&s, "Na jakou adresu to mám připravit?", 2).await;
    pass(CONFIRM_TIMEOUT + Duration::from_secs(1)).await;
    let paused = in_phase(&s, PlanPhase::Paused).await;
    assert_eq!(paused.note, "Úkol čeká na vaši odpověď.");
    s.end().await;
}

#[tokio::test]
async fn stop_ends_the_plan() {
    for (name, way) in [
        ("ukol-stop", "stop"),
        ("ukol-prestan", "přestaň"),
        ("ukol-zrus", "zruš ten úkol"),
        ("ukol-prace", ""),
        ("ukol-tlacitko", "!"),
        ("ukol-klavesa", "#"),
    ] {
        let s = start(name);
        let plan = start_asking(&s).await;
        match way {
            "" => {
                let _ = s.input.send(Input::StopWork(plan.work));
            }
            "!" => click(&s, PlanOrder::End(plan.id)),
            "#" => {
                let _ = s.input.send(Input::Stop);
            }
            text => s.say(text),
        }
        said(
            &s,
            "Neověřeno: ztlumit zvuk. Neudělala jsem: zapsat úkol.",
            1,
        )
        .await;
        no_plan(&s).await;
        assert_eq!(done(&s), ["volume Mute"], "{way}");
        assert_eq!(s.api.requests().len(), 4, "{way}");
        s.end().await;
    }
}

#[tokio::test]
async fn ordinary_command_pauses_the_plan() {
    let s = start("ukol-povel");
    let plan = start_asking(&s).await;
    s.say("ztlum zvuk");
    in_phase(&s, PlanPhase::Paused).await;
    until("povel", || done(&s) == ["volume Mute", "volume Mute"]).await;
    s.fake.0.lock().unwrap().clear();
    s.say("vrať to");
    until("vrácený povel", || {
        done(&s).iter().any(|a| a.contains("Unmute"))
    })
    .await;
    s.wait_for(State::Done).await;
    let first = done(&s).len();
    s.say("vrať to");
    until("vrácený úkol", || done(&s).len() > first).await;
    assert_eq!(s.feed.plan().unwrap().id, plan.id);
    assert_eq!(s.feed.plan().unwrap().phase, PlanPhase::Paused);
    plans(&s, &[MUTE, LOUDER]);
    s.say("udělej další úklid");
    said(
        &s,
        "Nejdřív dodělám rozdělaný úkol, nebo řekněte „ukonči úkol“.",
        1,
    )
    .await;
    assert_eq!(s.feed.plan().unwrap().id, plan.id);

    let s = start("ukol-pokracuj");
    start_asking(&s).await;
    s.say("ztlum zvuk");
    in_phase(&s, PlanPhase::Paused).await;
    s.say("pokračuj");
    said(&s, "Na jakou adresu to mám připravit?", 2).await;
    tool_step(&s, "add_task", json!({"text": "mail účetní"}));
    s.say("ucetni@firma.cz");
    said(&s, "Neověřeno", 1).await;
    no_plan(&s).await;
}

/// Úkol, jehož druhý krok potřebuje svolení.
fn confirm_plan(s: &Setup) {
    plans(s, &[MUTE, ("otevřít registry", "open_app")]);
    quiet(s);
    tool(s, "open_app", json!({"name": "registry editor"}));
}

#[tokio::test]
async fn unanswered_question_pauses() {
    let s = start("ukol-bez-odpovedi");
    confirm_plan(&s);
    s.say("udělej úklid");
    let plan = in_phase(&s, PlanPhase::Offered).await;
    s.say("ano");
    s.wait_for(State::Confirm).await;
    pass(CONFIRM_TIMEOUT + Duration::from_secs(1)).await;
    let paused = in_phase(&s, PlanPhase::Paused).await;
    assert_eq!(paused.note, "Úkol čeká na vaši odpověď.");
    assert_eq!(done(&s), ["volume Mute"]);
    click(&s, PlanOrder::Go(plan.id));
    s.wait_for(State::Confirm).await;
    assert_eq!(done(&s), ["volume Mute"]);
    s.api.push_message_stream(BetaMessage::mock("Hotovo."));
    s.say("ano");
    until("akce", || {
        done(&s).contains(&"app Registry Editor".to_string())
    })
    .await;
    no_plan(&s).await;

    let s = start("ukol-dlouho");
    confirm_plan(&s);
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("ano");
    s.wait_for(State::Confirm).await;
    pass(CONFIRM_TIMEOUT + Duration::from_secs(1)).await;
    in_phase(&s, PlanPhase::Paused).await;
    pass(plan::PAUSED + Duration::from_secs(1)).await;
    said(
        &s,
        "Neověřeno: ztlumit zvuk. Neudělala jsem: otevřít registry.",
        1,
    )
    .await;
    no_plan(&s).await;
    s.end().await;
}

/// Úkol z telefonu, který po 30 s ticha stojí.
async fn paused_from_phone(s: &Setup, line: &Line, events: &mut Events) {
    asking_plan(s);
    asks(s);
    s.phone(line, Order::Text("udělej úklid".into()));
    in_phase(s, PlanPhase::Offered).await;
    s.phone(line, Order::Text("ano".into()));
    heard(events, "Na jakou adresu to mám připravit?").await;
    pass(CONFIRM_TIMEOUT + Duration::from_secs(1)).await;
    heard(events, PAUSED_SAID).await;
}

/// Počká, až telefon dostane tuhle větu.
async fn heard(events: &mut Events, text: &str) {
    while told_text(events).await != text {}
}

#[tokio::test]
async fn paused_plan_is_told_on_the_phone() {
    let (line, mut events) = fake_phone("a");
    let s = start("ukol-telefon");
    paused_from_phone(&s, &line, &mut events).await;
    assert_eq!(s.windows.load(Ordering::Relaxed), 0);
    s.phone(&line, Order::Text("pokračuj".into()));
    heard(&mut events, "Na jakou adresu to mám připravit?").await;
    s.phone(&line, Order::Text("ukonči úkol".into()));
    heard(
        &mut events,
        "Neověřeno: ztlumit zvuk. Neudělala jsem: zapsat úkol.",
    )
    .await;
    no_plan(&s).await;
    s.end().await;
}

#[tokio::test]
async fn resumed_plan_moves_with_the_user() {
    let (line, mut events) = fake_phone("a");
    let s = start("ukol-presun");
    let plan = start_asking(&s).await;
    s.say("ztlum zvuk");
    in_phase(&s, PlanPhase::Paused).await;
    s.phone(&line, Order::Text("pokračuj".into()));
    heard(&mut events, "Na jakou adresu to mám připravit?").await;
    click(&s, PlanOrder::Go(plan.id));
    said(&s, AT_PHONE, 1).await;
    s.phone(&line, Order::Text("ukonči úkol".into()));
    until("hlášení v telefonu", || s.feed.plan().is_none()).await;
    loop {
        if told_text(&mut events)
            .await
            .starts_with("Neověřeno: ztlumit zvuk.")
        {
            break;
        }
    }
    s.end().await;
}

#[tokio::test]
async fn sources_reach_the_main_brain() {
    let (tools, _) = fake_tools("ukol-zdroje");
    let tools = Arc::new(tools);
    let store = tools.db.store();
    let api = MockHttpClient::new();
    let brain = Brain::new(
        api.client(),
        store.clone(),
        Spending::in_memory(),
        Arc::clone(&tools),
    );
    let (games, ..) = fake_games("ukol-zdroje", store.clone());
    let mut a = Assistant::new(
        Arc::clone(&tools),
        Some(brain),
        None,
        Hud::off(),
        store.clone(),
        Spending::in_memory(),
        Router::new(store, || false),
        games,
    );
    let call = BetaToolUseBlockParam::builder()
        .id("toolu_1")
        .name("search_history")
        .input(json!({"query": "faktura"}))
        .build();
    api.push_message_stream(BetaMessage::mock([call]));
    api.push_message_stream(BetaMessage::mock("Hotovo."));
    api.push_message_stream(BetaMessage::mock("Hotovo."));
    let steps = [
        ("projít záznam", "search_history"),
        ("shrnout", "search_history"),
    ];
    let steps = steps.map(|(w, t)| (w.to_string(), t.to_string()));
    a.offer_plan(plan::Plan::new("projdi záznam", steps.to_vec()).unwrap());
    assert!(tools.plan_open.load(Ordering::Relaxed));
    a.hear("ano").await;
    while a.errand.is_some() {
        let event = errand::next_event(&mut a.errand).await;
        if a.errand.is_some() {
            assert!(tools.plan_open.load(Ordering::Relaxed));
        }
        a.on_errand_event(event).await;
    }
    assert!(!tools.plan_open.load(Ordering::Relaxed));
    let brain = a.brain.clone().unwrap();
    assert!(brain.lock().await.is_untrusted());
}

/// Další Luna nad stejnými daty, jako po novém spuštění.
fn start_again(tools: &Arc<Tools>) -> (mpsc::UnboundedSender<Input>, Feed, JoinHandle<Result<()>>) {
    let store = tools.db.store();
    let (games, ..) = fake_games("ukol-po-startu", store.clone());
    let a = Assistant::new(
        Arc::clone(tools),
        None,
        None,
        Hud::off(),
        store.clone(),
        Spending::in_memory(),
        Router::new(store, || false),
        games,
    );
    let (input, inputs) = mpsc::unbounded_channel();
    let feed = a.feed.clone();
    (input, feed, tokio::spawn(a.run(inputs)))
}

/// Co po novém spuštění zazní na `Input::Unfinished`.
async fn after_start(tools: &Arc<Tools>) -> Vec<String> {
    let (input, feed, running) = start_again(tools);
    let _ = input.send(Input::Unfinished);
    let _ = input.send(Input::Unfinished);
    let _ = input.send(Input::End);
    running.await.unwrap().unwrap();
    feed.entries().into_iter().map(|e| e.text).collect()
}

#[tokio::test]
async fn unfinished_plan_is_told_after_a_start() {
    const TOLD: &str = "Minule jsem nedokončila úkol udělej úklid. Hotové je: přidat úkol. \
                        Neověřeno: zapsat adresu. Zbývá: ztlumit zvuk.";
    let steps = [
        ("přidat úkol", "add_task"),
        ("zapsat adresu", "add_task"),
        MUTE,
    ];
    for (name, quits) in [("ukol-pad", false), ("ukol-konec-luny", true)] {
        let s = start(name);
        plans(&s, &steps);
        tool_step(&s, "add_task", json!({"text": "koupit mléko"}));
        asks(&s);
        s.say("udělej úklid");
        in_phase(&s, PlanPhase::Offered).await;
        s.say("ano");
        said(&s, "Na jakou adresu to mám připravit?", 1).await;
        let tools = Arc::clone(&s.tools);
        let done_before = done(&s);
        if quits {
            let _ = s.input.send(Input::Quit);
            s.running.await.unwrap().unwrap();
        } else {
            s.running.abort();
            let _ = s.running.await;
        }
        assert!(!tools.plan_open.load(Ordering::Relaxed));
        assert_eq!(after_start(&tools).await, [TOLD], "{name}");
        assert_eq!(s.fake.0.lock().unwrap().clone(), done_before);
        assert!(after_start(&tools).await.is_empty());
    }

    // Po dokončeném, ukončeném ani zahozeném úkolu nezazní nic.
    for (name, end) in [
        ("ukol-hotovy", "ucetni@firma.cz"),
        ("ukol-ukonceny", "stop"),
    ] {
        let s = start(name);
        start_asking(&s).await;
        if end != "stop" {
            tool_step(&s, "add_task", json!({"text": "mail"}));
        }
        s.say(end);
        no_plan(&s).await;
        assert!(after_start(&s.tools).await.is_empty(), "{name}");
        s.end().await;
    }
    for (name, anonymous) in [
        ("ukol-novy-rozhovor", false),
        ("ukol-zapnuta-anonymita", true),
    ] {
        let s = start(name);
        start_asking(&s).await;
        let _ = s.input.send(match anonymous {
            true => Input::Anonymous(true),
            false => Input::NewConversation,
        });
        no_plan(&s).await;
        assert!(after_start(&s.tools).await.is_empty(), "{name}");
        assert_eq!(times(&s, "Neověřeno"), 0, "{name}");
        s.end().await;
    }

    let s = start("ukol-zahozeny");
    plans(&s, &[MUTE, LOUDER]);
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("ne");
    no_plan(&s).await;
    assert!(after_start(&s.tools).await.is_empty());
    s.end().await;

    let s = start("ukol-anonymne");
    s.tools.db.store().set_anonymous(true);
    start_asking(&s).await;
    assert!(
        s.tools
            .db
            .load::<serde_json::Value>(errand::SAVED)
            .unwrap()
            .is_empty()
    );
    s.end().await;
}

/// Asistent bez hlavní smyčky s nabídnutým plánem, když se zkouší jeho vnitřek.
fn offering(name: &str) -> (Assistant, MockHttpClient, Fake) {
    let (tools, fake) = fake_tools(name);
    let tools = Arc::new(tools);
    let store = tools.db.store();
    let api = MockHttpClient::new();
    let brain = Brain::new(
        api.client(),
        store.clone(),
        Spending::in_memory(),
        Arc::clone(&tools),
    );
    let (games, ..) = fake_games(name, store.clone());
    let mut a = Assistant::new(
        tools,
        Some(brain),
        None,
        Hud::off(),
        store.clone(),
        Spending::in_memory(),
        Router::new(store, || false),
        games,
    );
    let steps = [MUTE, ASK_STEP].map(|(w, t)| (w.to_string(), t.to_string()));
    a.offer_plan(plan::Plan::new("udělej úklid", steps.to_vec()).unwrap());
    (a, api, fake)
}

#[tokio::test]
async fn question_of_the_plan_keeps_the_ear_open() {
    let (mut a, _api, _) = offering("ukol-otazka-okno");
    a.hear("ano").await;
    let (answer, _kept) = oneshot::channel();
    let question = "Na jakou adresu to mám připravit?".to_string();
    a.on_errand_event(Some(Event::Ask { question, answer }))
        .await;
    // Podle `said` se poslouchá i po domluvení, jako u `ask_when`.
    assert_eq!(a.said, "Na jakou adresu to mám připravit?");
}

#[tokio::test]
async fn only_a_whole_refusal_drops_the_offer() {
    for (i, text) in ["zruš budík", "stop hudbu", "zruš připomínku na mléko"]
        .into_iter()
        .enumerate()
    {
        let s = start(&format!("ukol-neodmitnuti-{i}"));
        plans(&s, &[MUTE, LOUDER]);
        s.say("udělej úklid");
        in_phase(&s, PlanPhase::Offered).await;
        s.say(text);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(times(&s, "nechám to být"), 0, "{text}");
        assert!(s.feed.plan().is_some(), "{text}");
        s.end().await;
    }

    // „Ne, …“ s povelem: nabídka padá a povel se provede.
    let s = start("ukol-ne-povel");
    plans(&s, &[MUTE, LOUDER]);
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("ne, ztlum zvuk");
    until("povel", || done(&s) == ["volume Mute"]).await;
    no_plan(&s).await;
    assert_eq!(times(&s, "nechám to být"), 0);
    s.end().await;

    for (i, text) in ["Ne, nech to být.", "ne, zruš to", "nedělej to", "radši ne"]
        .into_iter()
        .enumerate()
    {
        let s = start(&format!("ukol-odmitnuti-{i}"));
        plans(&s, &[MUTE, LOUDER]);
        s.say("udělej úklid");
        in_phase(&s, PlanPhase::Offered).await;
        s.say(text);
        said(&s, "Dobře, nechám to být.", 1).await;
        no_plan(&s).await;
        assert!(done(&s).is_empty(), "{text}");
        s.end().await;
    }
}

#[tokio::test]
async fn english_no_drops_the_offer() {
    let (mut a, _api, fake) = offering("ukol-anglicke-ne");
    a.hear("No, thanks.").await;
    assert!(a.errand.is_none());
    assert!(fake.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn offered_plan_does_not_open_the_dialog_to_strangers() {
    let (mut a, _api, fake) = offering("ukol-cizi-dialog");
    *fake.1.lock().unwrap() = chrome_page(&["Další"]);
    fake.4.lock().unwrap().push(crate::dialog::Question::Save);
    a.tools.run(&Action::CloseApp("Spotify".into())).unwrap();
    let (line, mut events) = fake_phone("a");
    a.phone = Some(line);
    a.spoken = Some(Spoken {
        ended: Instant::now(),
        written: Duration::ZERO,
        whose: Some(Whose::Other),
    });
    assert!(a.is_doubtful("neukládej"));
    // Rada nesmí vést ke spuštění nabídnutého plánu.
    a.spoken = Some(Spoken {
        ended: Instant::now(),
        written: Duration::ZERO,
        whose: Some(Whose::Unsure),
    });
    while events.try_recv().is_ok() {}
    assert!(a.is_doubtful("neukládej"));
    let hint = told_text(&mut events).await;
    assert!(hint.contains("celou větou"), "{hint}");
}

/// Úkol neposuzuje hlas, takže „ano“ cizího člověka musí zastavit už tohle.
#[tokio::test]
async fn stranger_does_not_confirm_the_offered_plan() {
    let (mut a, _api, _) = offering("ukol-cizi-ano");
    for whose in [Whose::Other, Whose::Unsure] {
        a.spoken = Some(Spoken {
            ended: Instant::now(),
            written: Duration::ZERO,
            whose: Some(whose),
        });
        assert!(a.is_doubtful("ano"), "{whose:?}");
    }
}

#[tokio::test]
async fn wait_pauses_the_running_plan() {
    // „Stop“ přes Lunin hlas je totéž co „počkej“.
    for (i, (text, silenced)) in [("počkej", false), ("moment", false), ("stop", true)]
        .into_iter()
        .enumerate()
    {
        let (mut a, _api, _) = offering(&format!("ukol-pockej-{i}"));
        a.hear("ano").await;
        a.silenced = silenced;
        assert_eq!(a.continued(text.into(), false), None);
        assert!(!a.errand.as_ref().unwrap().is_running(), "{text}");
    }

    // Otázka na údaj na odpověď počká.
    let (mut a, _api, _) = offering("ukol-pockej-otazka");
    a.hear("ano").await;
    let (answer, mut kept) = oneshot::channel();
    let question = "Na jakou adresu to mám připravit?".to_string();
    a.on_errand_event(Some(Event::Ask { question, answer }))
        .await;
    assert_eq!(a.continued("moment".into(), false), None);
    assert!(a.errand.as_ref().unwrap().is_running());
    assert_eq!(kept.try_recv(), Err(oneshot::error::TryRecvError::Empty));
}

#[tokio::test]
async fn progress_question_does_not_stop_the_plan() {
    let said = |a: &Assistant| a.feed.entries().pop().unwrap().text;
    let paused = "Úkol: udělej úklid. Je pozastavený, řekněte „pokračuj“, nebo „ukonči úkol“.";

    let (mut a, _api, _) = offering("ukol-jak-daleko");
    a.hear("ano").await;
    for text in ["jak jsi daleko?", "na čem pracuješ?"] {
        a.hear(text).await;
        assert!(a.errand.as_ref().unwrap().is_running(), "{text}");
        assert!(said(&a).starts_with("Úkol: udělej úklid."), "{}", said(&a));
        assert!(!said(&a).contains("pozastavený"), "{}", said(&a));
    }
    // Pozastavený úkol se nevydává za běžící.
    a.pause_errand();
    a.hear("jak jsi daleko?").await;
    assert_eq!(said(&a), paused);

    // Otázku na svolení jiná věta zahodí a úkol pak stojí, to se musí říct hned.
    let (mut a, _api, _) = offering("ukol-jak-daleko-svoleni");
    a.hear("ano").await;
    let (answer, _reply) = oneshot::channel();
    a.on_errand_event(Some(Event::Confirm {
        shown: "Smím?".into(),
        note: "zkouška".into(),
        question: "Smím?".into(),
        detail: None,
        firm: false,
        about: Vec::new(),
        answer,
    }))
    .await;
    a.hear("jak jsi daleko?").await;
    assert!(!a.errand.as_ref().unwrap().is_running());
    assert_eq!(said(&a), paused);
}

#[tokio::test]
async fn overview_does_not_tell_the_paused_plan_as_running() {
    const PAUSED: &str =
        "Úkol: udělej úklid. Je pozastavený, řekněte „pokračuj“, nebo „ukonči úkol“.";
    let (mut a, _api, _) = offering("ukol-co-se-deje");
    a.hear("ano").await;
    // Tahle otázka úkol pozastaví, odpověď to tedy musí říct.
    a.hear("co se děje na počítači").await;
    let Some(Event::Told { said, .. }) = a.answers.recv().await else {
        panic!("přehled nezazněl");
    };
    assert!(said.ends_with(PAUSED), "{said}");
    assert!(!said.contains("Já právě"), "{said}");

    a.tools.timers.set(600, "vejce").unwrap();
    let own = a.own_work().unwrap();
    assert_eq!(own, format!("Já právě hlídám časovač. {PAUSED}"));
}

#[tokio::test]
async fn game_question_is_not_taken_for_the_offer() {
    for (i, (answer, pressed)) in [("ano", &["LShift+Delete"][..]), ("ne", &[])]
        .into_iter()
        .enumerate()
    {
        let s = start(&format!("ukol-hra-{i}"));
        plans(&s, &[MUTE, LOUDER]);
        s.say("udělej úklid");
        in_phase(&s, PlanPhase::Offered).await;
        s.front.lock().unwrap().pop();
        s.say("katapultuj se");
        s.wait_for(State::Confirm).await;
        s.say(answer);
        s.wait_for(State::Done).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let phase = s.feed.plan().map(|p| p.phase);
        assert_eq!(phase, Some(PlanPhase::Offered), "{answer}");
        assert_eq!(*s.pressed.lock().unwrap(), pressed, "{answer}");
        assert!(done(&s).is_empty(), "{answer}");
        s.end().await;
    }
}

#[tokio::test]
async fn routine_waits_while_the_plan_asks() {
    let s = start("ukol-rutina");
    start_asking(&s).await;
    let sent = s.api.requests().len();
    let plan = routines::Plan {
        at: Now::local().stamp() - 5,
        repeat: crate::when::Repeat::Denne,
        sentence: "řekni vtip".into(),
    };
    s.tools.routines.add(plan, Now::local()).unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    // Věta rutiny není uživatelova odpověď.
    assert_eq!(s.api.requests().len(), sent);
    assert_eq!(s.feed.plan().unwrap().phase, PlanPhase::Running);
    let _ = s.input.send(Input::Quit);
    s.running.await.unwrap().unwrap();
}

#[tokio::test]
async fn click_ends_the_phone_plan_without_offering_to_go_on() {
    let (line, mut events) = fake_phone("a");
    let s = start("ukol-konec-z-okna");
    asking_plan(&s);
    asks(&s);
    s.phone(&line, Order::Text("udělej úklid".into()));
    let plan = in_phase(&s, PlanPhase::Offered).await;
    s.phone(&line, Order::Text("ano".into()));
    heard(&mut events, "Na jakou adresu to mám připravit?").await;
    click(&s, PlanOrder::End(plan.id));
    loop {
        let text = told_text(&mut events).await;
        assert_ne!(text, PAUSED_SAID);
        if text.starts_with("Neověřeno: ztlumit zvuk.") {
            break;
        }
    }
    no_plan(&s).await;
    s.end().await;
}

#[tokio::test]
async fn new_plan_while_the_old_one_is_ending() {
    let (mut a, _api, _) = offering("ukol-dobiha");
    a.hear("ano").await;
    a.end_errand();
    let steps = [MUTE, LOUDER].map(|(w, t)| (w.to_string(), t.to_string()));
    a.offer_plan(plan::Plan::new("udělej úklid", steps.to_vec()).unwrap());
    assert_eq!(
        a.feed.entries().pop().unwrap().text,
        "Předchozí úkol ještě končí. Řekněte to prosím za chvíli znovu."
    );
}

#[tokio::test]
async fn phone_stops_only_its_own_plan() {
    // Tlačítko u práce i tlačítko „stop“.
    for button in [false, true] {
        let (mut a, _api, _) = offering(&format!("ukol-telefon-stop-{button}"));
        a.hear("ano").await;
        let (line, _events) = fake_phone("a");
        let work = a.errand.as_ref().unwrap().work.id;
        let order = || match button {
            true => Order::Stop,
            false => Order::StopWork(work),
        };
        a.on_phone(line.clone(), order()).await;
        assert!(a.feed.plan().is_some(), "úkol z počítače");
        a.errand.as_mut().unwrap().phone = Some(line.clone());
        a.on_phone(line, order()).await;
        assert!(a.feed.plan().is_none(), "vlastní úkol");
    }
}

fn pictures(s: &Setup) -> Vec<crate::feed::Entry> {
    let mut all = s.feed.entries();
    all.retain(|e| e.kind == crate::feed::Kind::Picture);
    all
}

/// Řekne větu a počká na `count`-tý obrázek v rozhovoru i na odpověď k němu.
async fn draws(s: &Setup, text: &str, count: usize) -> crate::feed::Picture {
    s.say(text);
    for _ in 0..300 {
        if pictures(s).len() >= count && s.hud.state() == State::Done {
            return pictures(s).pop().unwrap().picture.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("„{text}“ nic nenakreslilo, je „{}“", s.hud.text());
}

fn shown_chart(s: &Setup) -> Option<crate::chart::Chart> {
    let shown = s.tools.figure.lock().unwrap().clone()?;
    match shown.figure {
        crate::chart::Figure::Chart(chart) => Some(chart),
        crate::chart::Figure::Diagram(_) => None,
    }
}

fn records(s: &Setup) -> String {
    let all = s.tools.db.search("", None, 99).unwrap();
    all.into_iter().map(|e| e.text + "\n").collect()
}

fn hippo(s: &Setup) {
    *s.tools.drawn.lock().unwrap() = Some(crate::drawing::Drawn {
        prompt: crate::drawing::Prompt {
            czech: "hroch".into(),
            english: "a hippo".into(),
            main: Vec::new(),
        },
        size: (64, 64),
        picture: Some(Arc::new(vec![1, 2, 3])),
    });
}

fn anna_habit(s: &Setup) {
    let now = Now::local();
    let new = crate::habits::Ask::New("cvičení".into());
    s.tools.habits.ask(&new, now).unwrap();
    let mark = crate::habits::Ask::Mark("cvičení".into());
    s.tools.habits.ask(&mark, now).unwrap();
}

#[tokio::test]
async fn chart_comes_before_other_rules() {
    let s = start("graf-pred");
    anna_habit(&s);
    s.spending.add(0.5);
    s.tools
        .learned
        .teach("ukaž graf útraty", vec![Action::OpenApp("Spotify".into())])
        .unwrap();
    draws(&s, "ukaž graf návyků", 1).await;
    assert!(s.tools.figure.lock().unwrap().is_some());
    assert!(!is_told(&s, "Návyky:"));
    hippo(&s);
    draws(&s, "ukaž graf útraty", 2).await;
    assert!(s.tools.drawn.lock().unwrap().is_none());
    assert!(shown_chart(&s).unwrap().title.contains("Útrata"));
    let done = s.fake.0.lock().unwrap().join(";");
    assert!(!done.contains("Spotify"), "{done}");
    s.end().await;
}

#[tokio::test]
async fn own_data_need_no_claude() {
    let s = start("graf-vlastni");
    let now = Now::local().stamp();
    let start = crate::tracking::Ask::Start("psaní".into());
    let at = Now::from_stamp(now - 5400);
    s.tools.tracking.ask(&start, at).unwrap();
    let stop = crate::tracking::Ask::Stop;
    s.tools.tracking.ask(&stop, Now::from_stamp(now)).unwrap();
    let picture = draws(&s, "ukaž graf měření času za tenhle týden", 1).await;
    assert!(s.api.requests().is_empty());
    assert!(picture.about.contains("psaní"), "{}", picture.about);
    assert!(picture.about.contains(" h"), "{}", picture.about);
    let title = pictures(&s).pop().unwrap().text;
    assert!(!title.contains("psaní"), "{title}");
    assert!(records(&s).contains(&title));
    assert!(!records(&s).contains(&picture.about));
    let talk = crate::history::talks(&s.tools.db, "").unwrap().remove(0);
    let shown = crate::history::read(&s.tools.db, &talk).unwrap();
    let old: Vec<_> = shown
        .iter()
        .filter(|e| e.kind == crate::feed::Kind::Picture)
        .collect();
    assert_eq!(old[0].text, title);
    // Uložený soubor je jen v náhradním zařízení, proto ještě záznam se skutečným.
    let files = give_files(&s.fake, "graf-vlastni", &["stazene/graf.png"]);
    let path = files.0.join("stazene/graf.png");
    std::fs::write(&path, &*picture.png).unwrap();
    let path = path.to_string_lossy();
    s.tools
        .db
        .record_shown(now, crate::history::PICTURE, &title, Some(&path));
    let talks = crate::history::talks(&s.tools.db, "").unwrap();
    let opened: Vec<_> = talks
        .iter()
        .flat_map(|t| crate::history::read(&s.tools.db, t).unwrap())
        .filter_map(|e| e.picture)
        .collect();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].about, "");
    s.end().await;
}

#[tokio::test]
async fn table_never_reaches_claude() {
    let s = start("graf-tabulka");
    let files = give_files(&s.fake, "graf-tabulka", &["dokumenty/rozpocet.csv"]);
    let path = files.0.join("dokumenty/rozpocet.csv");
    std::fs::write(path, "měsíc;částka\nleden;48213\núnor;39127\n").unwrap();
    *s.fake.11.lock().unwrap() = "Poznámkový blok".into();
    s.say("udělej z té tabulky graf");
    s.wait_for_text("V popředí nevidím tabulku, kterou bych mohla přečíst.")
        .await;
    assert!(pictures(&s).is_empty());
    *s.fake.11.lock().unwrap() = "rozpocet.csv - Excel".into();
    draws(&s, "udělej z té tabulky graf", 1).await;
    assert!(is_told(&s, "Beru naposledy uloženou podobu."));
    // Nadpis je záhlaví sloupce, do záznamu ani do jména souboru nesmí.
    assert_eq!(pictures(&s).pop().unwrap().text, "graf");
    let saved = s.fake.0.lock().unwrap().join(";");
    assert!(!saved.contains("částka"), "{saved}");
    assert!(!records(&s).contains("částka"), "{}", records(&s));
    // Slovo z věty není jméno souboru, platí otevřený a řekne se který.
    draws(&s, "udělej z té tabulky graf výdajů", 2).await;
    assert!(is_told(&s, "Beru otevřený soubor rozpocet.csv"));
    claude_answers(&s);
    s.say("kdo napsal drama RUR");
    s.wait_for_text("Claude").await;
    let sent = s.api.requests()[0].json().to_string() + &records(&s);
    for number in ["48213", "48 213", "39127", "39 127"] {
        assert!(!sent.contains(number), "{number}");
    }
    s.end().await;
}

#[tokio::test]
async fn last_chart_is_changed_and_copied() {
    let s = start("graf-uprava");
    let first = draws(&s, "graf: leden 5, únor 7", 1).await;
    assert!(first.about.contains("leden: 5; únor: 7"), "{}", first.about);
    draws(&s, "udělej z toho koláč", 2).await;
    assert_eq!(shown_chart(&s).unwrap().kind, crate::chart::Kind::Pie);
    draws(&s, "otoč to na výšku", 3).await;
    assert!(shown_chart(&s).unwrap().tall);
    draws(&s, "přidej tam březen 300", 4).await;
    assert_eq!(shown_chart(&s).unwrap().labels, ["leden", "únor", "březen"]);
    s.say("zkopíruj ten graf");
    s.wait_for_text("Graf je ve schránce.").await;
    let png = s.tools.figure.lock().unwrap().clone().unwrap().png;
    assert_eq!(*s.fake.12.lock().unwrap(), *png);

    s.say("přidej úkol koupit mléko");
    s.wait_for_text("mléko").await;
    assert_eq!(s.tools.tasks.all().len(), 1);
    s.say("přidej do kalendáře poradu zítra v deset");
    s.wait_for_text("Porada").await;
    assert_eq!(s.tools.agenda.all().len(), 1);
    assert_eq!(pictures(&s).len(), 4);
    assert_eq!(shown_chart(&s).unwrap().labels.len(), 3);

    // Po grafu se kreslí obrázek hrocha, graf tím přestává platit.
    let missing = |settings: &mut crate::settings::Settings| {
        settings.obrazky_program = "Z:/nikde/sd-cli.exe".into();
        settings.obrazky_slozka = "Z:/nikde".into();
    };
    s.tools.db.store().change(missing).unwrap();
    s.say("nakresli hrocha");
    s.wait_for_text("Nakreslit to nejde").await;
    assert!(shown_chart(&s).is_none());
    claude_answers(&s);
    s.say("udělej z toho koláč");
    s.wait_for_text("Claude").await;
    assert_eq!(pictures(&s).len(), 4);
    s.end().await;
}

#[tokio::test]
async fn anonymous_chart_is_forgotten() {
    let s = start("graf-anonym");
    s.say("Zapni anonymní režim.");
    s.wait_for_text("zapnutý").await;
    draws(&s, "graf: leden 5, únor 7", 1).await;
    s.say("Vypni anonymní režim.");
    s.wait_for_text("zapomněl").await;
    s.say("zkopíruj ten graf");
    s.wait_for_text("Žádný graf tu teď nemám.").await;
    assert!(s.fake.12.lock().unwrap().is_empty());
    s.end().await;
}

/// Sešit s jedním listem, texty vložené přímo do buněk.
fn workbook(rows: &[[&str; 2]]) -> Vec<u8> {
    use std::io::Write;
    let cell = |value: &str| match value.parse::<f64>() {
        Ok(number) => format!("<c><v>{number}</v></c>"),
        Err(_) => format!("<c t=\"inlineStr\"><is><t>{value}</t></is></c>"),
    };
    let rows: String = rows
        .iter()
        .map(|row| format!("<row>{}</row>", row.map(cell).concat()))
        .collect();
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let parts = [
        (
            "_rels/.rels",
            format!(
                "<Relationships><Relationship Id=\"r1\" Type=\"{office}/officeDocument\" \
                 Target=\"xl/workbook.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                "<workbook xmlns:r=\"{office}\"><sheets>\
                 <sheet name=\"List1\" sheetId=\"1\" r:id=\"r1\"/></sheets></workbook>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                "<Relationships><Relationship Id=\"r1\" Type=\"{office}/worksheet\" \
                 Target=\"worksheets/sheet1.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!("<worksheet><sheetData>{rows}</sheetData></worksheet>"),
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[tokio::test]
async fn sent_table_becomes_a_chart() {
    let s = start("graf-telefon");
    let (line, _events) = fake_phone("a");
    let sent = || Attached {
        files: vec![crate::attached::File {
            name: "prodeje.xlsx".into(),
            data: workbook(&[["měsíc", "tržby"], ["leden", "5"], ["únor", "7"]]),
        }],
        ..Attached::default()
    };
    let wait = async |count: usize| {
        for _ in 0..300 {
            if pictures(&s).len() >= count && s.hud.state() == State::Done {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("chybí obrázek {count}, je „{}“", s.hud.text());
    };
    s.phone(
        &line,
        Order::With("udělej z té tabulky koláč".into(), sent()),
    );
    wait(1).await;
    assert_eq!(shown_chart(&s).unwrap().kind, crate::chart::Kind::Pie);
    s.phone(&line, Order::Text("udělej z toho sloupce".into()));
    wait(2).await;
    assert_eq!(shown_chart(&s).unwrap().kind, crate::chart::Kind::Bars);
    let asked = "zeptej se Clauda a udělej z té tabulky graf";
    s.phone(&line, Order::With(asked.into(), sent()));
    wait(3).await;
    // Tabulka je přiložená, „z té tabulky“ se říkat nemusí.
    s.phone(&line, Order::With("udělej graf".into(), sent()));
    wait(4).await;
    s.phone(&line, Order::With("udělej z ní graf".into(), sent()));
    wait(5).await;
    // S přiloženou tabulkou jsou „výdaje“ ty z ní, ne útrata za Claude.
    s.spending.add(0.5);
    s.phone(&line, Order::With("udělej graf výdajů".into(), sent()));
    wait(6).await;
    assert_eq!(shown_chart(&s).unwrap().title, "tržby");
    // Fotka vlastním datům nepřekáží.
    let photo = Attached {
        photos: vec![vec![0xFF, 0xD8]],
        ..Attached::default()
    };
    s.phone(&line, Order::With("ukaž graf útraty".into(), photo.clone()));
    wait(7).await;
    assert!(shown_chart(&s).unwrap().title.contains("Útrata"));
    // Otázka na graf z fotky patří fotce, ne grafu, který už je.
    let talk = Talk::default();
    let (events, _rest) = mpsc::unbounded_channel();
    let prose = |text: &str| Attached {
        text: text.into(),
        ..Attached::default()
    };
    let decimals = prose("Jídlo 1250,50 Kč\nNájem 15000,00 Kč");
    // Čárka ve větě ani desetinná z ní tabulku nedělají.
    let line_of_text = prose("Inflace vzrostla o 12,5 %");
    let article = prose("Inflace vzrostla o 12,5 %\nDál už to neporoste.");
    for (text, attached) in [
        ("můžeš mi z toho grafu říct, co roste", &photo),
        ("udělej z toho koláč", &photo),
        ("udělej z toho grafu koláč", &photo),
        // Desetinné čárky nejsou sloupce tabulky.
        ("udělej z té tabulky graf", &decimals),
        ("můžeš mi z toho grafu říct, co roste", &line_of_text),
        ("můžeš mi z toho grafu říct, co roste", &article),
        ("můžeš mi říct, co je na grafu z roku 2024", &photo),
        ("můžeš mi říct, co je na grafu v té tabulce", &photo),
        ("udělej graf z tabulky prodeje", &photo),
    ] {
        let done = figures::on_figure(&s.tools, text, &talk, Some(attached), &events).await;
        assert!(done.is_none(), "{text} {}", attached.text);
    }
    // Text s tabulkou má přednost před útratou stejně jako soubor.
    let pasted = prose("měsíc;tržby\nleden;5\núnor;7");
    s.phone(&line, Order::With("udělej graf výdajů".into(), pasted));
    wait(8).await;
    assert_eq!(shown_chart(&s).unwrap().title, "tržby");
    assert!(s.api.requests().is_empty());
    s.end().await;
}

#[tokio::test]
async fn decimal_commas_in_the_clipboard_are_no_table() {
    let s = start("graf-desetinna");
    *s.fake.2.lock().unwrap() = "1250,50\n980,20\n455,90".into();
    s.say("graf ze schránky");
    s.wait_for_text("Ve schránce nevidím tabulku.").await;
    assert!(pictures(&s).is_empty());
    // Čárka za názvem sloupce odděluje.
    *s.fake.2.lock().unwrap() = "měsíc,tržby\nleden,5\núnor,7".into();
    draws(&s, "graf ze schránky", 1).await;
    assert_eq!(shown_chart(&s).unwrap().labels, ["leden", "únor"]);
    s.end().await;
}

#[tokio::test]
async fn remembered_table_gives_way_to_a_named_file() {
    let s = start("graf-pamatovana");
    let (line, _events) = fake_phone("a");
    let names = ["dokumenty/rozpocet.csv", "dokumenty/prodeje-2024.csv"];
    let files = give_files(&s.fake, "graf-pamatovana", &names);
    for name in names {
        std::fs::write(files.0.join(name), "co;kolik\nz počítače;5\n").unwrap();
    }
    let sent = Attached {
        files: vec![crate::attached::File {
            name: "prodeje.xlsx".into(),
            data: workbook(&[["měsíc", "tržby"], ["leden", "5"], ["únor", "7"]]),
        }],
        ..Attached::default()
    };
    let wait = async |count: usize| {
        for _ in 0..300 {
            if pictures(&s).len() >= count && s.hud.state() == State::Done {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("chybí obrázek {count}, je „{}“", s.hud.text());
    };
    s.phone(&line, Order::With("udělej z té tabulky graf".into(), sent));
    wait(1).await;
    s.phone(
        &line,
        Order::Text("otoč ten graf z tabulky na výšku".into()),
    );
    wait(2).await;
    assert!(shown_chart(&s).unwrap().tall);
    // Jméno přílohy znamená přílohu, i když má počítač podobný soubor.
    s.phone(&line, Order::Text("udělej graf z tabulky prodeje".into()));
    wait(3).await;
    assert_eq!(shown_chart(&s).unwrap().labels, ["leden", "únor"]);
    s.phone(&line, Order::Text("udělej graf z tabulky rozpočet".into()));
    wait(4).await;
    assert_eq!(shown_chart(&s).unwrap().labels, ["z počítače"]);
    s.end().await;
}

#[tokio::test]
async fn empty_own_data_are_said() {
    let s = start("graf-prazdno");
    let none = "Zatím k tomu nemám žádná data.";
    for text in [
        "ukaž graf útraty",
        "ukaž graf návyků",
        "ukaž graf splněných úkolů",
        "ukaž graf měření času",
    ] {
        s.say(text);
        s.wait_for_text(none).await;
        s.say("kolikátého je dnes");
        s.wait_for_text("Dnes je").await;
    }
    s.spending.add(0.0);
    s.say("ukaž graf útraty");
    s.wait_for_text(none).await;
    assert!(pictures(&s).is_empty());

    s.spending.add(0.25);
    let picture = draws(&s, "ukaž graf útraty", 1).await;
    // Počítá se teprve od dneška, starší dny v grafu nejsou.
    assert_eq!(
        shown_chart(&s).unwrap().labels.len(),
        1,
        "{}",
        picture.about
    );
    s.end().await;
}

#[tokio::test]
async fn chart_goes_to_the_clipboard_and_is_not_read_from_it() {
    let s = start("graf-schranka");
    draws(&s, "graf: leden 5, únor 7", 1).await;
    s.say("dej ten graf do schránky");
    s.wait_for_text("Graf je ve schránce.").await;
    let png = s.tools.figure.lock().unwrap().clone().unwrap().png;
    assert_eq!(*s.fake.12.lock().unwrap(), *png);
    assert_eq!(pictures(&s).len(), 1);

    s.fake.12.lock().unwrap().clear();
    draws(&s, "udělej z toho grafu koláč", 2).await;
    *s.fake.2.lock().unwrap() = "Dobrý den".into();
    claude_answers(&s);
    s.say("přečti mi to, co mám ve schránce");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(s.fake.12.lock().unwrap().is_empty(), "{}", s.hud.text());
    s.end().await;
}

#[tokio::test]
async fn sentence_for_later_draws_nothing() {
    let s = start("graf-na-potom");
    s.spending.add(0.5);
    anna_habit(&s);
    s.say("připomeň mi zítra udělat graf výdajů");
    s.wait_for_text("graf výdajů").await;
    assert_eq!(s.tools.reminders.all().len(), 1);
    s.say("přidej úkol udělat graf útraty");
    s.wait_for_text("graf útraty").await;
    assert_eq!(s.tools.tasks.all().len(), 1);
    s.say("když řeknu přehled, ukaž graf návyků");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(pictures(&s).is_empty(), "{}", s.hud.text());

    // Ani úprava ukázaného grafu lekci nevezme.
    draws(&s, "graf: leden 5, únor 7", 1).await;
    s.say("když řeknu přehled, udělej z toho koláč");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(pictures(&s).len(), 1, "{}", s.hud.text());
    s.end().await;
}

#[tokio::test]
async fn planned_work_is_not_taken_by_a_chart() {
    let s = start("graf-plan");
    s.spending.add(0.5);
    claude_answers(&s);
    s.say("udělej to postupně a ukaž graf útraty");
    s.wait_for_text("Claude").await;
    assert!(pictures(&s).is_empty());
    s.end().await;
}

#[tokio::test]
async fn one_value_is_added_to_the_chart() {
    let s = start("graf-pridat");
    draws(&s, "graf: leden 5, únor 7", 1).await;
    draws(&s, "přidej k tomu březen 300", 2).await;
    draws(&s, "přidej do toho grafu duben 2", 3).await;
    draws(&s, "dej do grafu květen 1", 4).await;
    assert_eq!(
        shown_chart(&s).unwrap().labels,
        ["leden", "únor", "březen", "duben", "květen"]
    );
    draws(&s, "dej do grafu červen 300 a červenec 200", 5).await;
    assert_eq!(shown_chart(&s).unwrap().labels.len(), 7);
    s.end().await;
}

#[tokio::test]
async fn open_file_is_the_longest_name_in_the_title() {
    let s = start("graf-jmeno");
    let names = ["dokumenty/rozpocet.csv", "dokumenty/muj-rozpocet.csv"];
    let files = give_files(&s.fake, "graf-jmeno", &names);
    let write = |name: &str, label: &str, age: u64| {
        let path = files.0.join(name);
        std::fs::write(&path, format!("co;kolik\n{label};5\n")).unwrap();
        let changed = std::time::SystemTime::now() - Duration::from_secs(age);
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(changed).unwrap();
    };
    write("dokumenty/rozpocet.csv", "cizí", 0);
    write("dokumenty/muj-rozpocet.csv", "otevřené", 3600);
    *s.fake.11.lock().unwrap() = "muj-rozpocet.csv - Excel".into();
    draws(&s, "udělej z té tabulky graf", 1).await;
    assert_eq!(shown_chart(&s).unwrap().labels, ["otevřené"]);
    s.end().await;
}

#[tokio::test]
async fn open_file_with_a_hidden_extension_is_the_longest_name() {
    let s = start("graf-kopie");
    let names = [
        "dokumenty/prodeje.csv",
        "dokumenty/prodeje – kopie.csv",
        "dokumenty/rozpocet.csv",
        "dokumenty/rozpocet - 2025.csv",
    ];
    let files = give_files(&s.fake, "graf-kopie", &names);
    for (at, name) in names.iter().enumerate() {
        let path = files.0.join(name);
        std::fs::write(&path, format!("co;kolik\nsoubor {at};5\n")).unwrap();
        // Kratší jméno je vždycky novější.
        let age = Duration::from_secs(3600 * (at as u64 % 2));
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - age)
            .unwrap();
    }
    for (count, title, label) in [
        (1, "prodeje – kopie - Excel", "soubor 1"),
        (2, "Rozpocet - 2025 - Excel", "soubor 3"),
    ] {
        *s.fake.11.lock().unwrap() = title.into();
        draws(&s, "udělej z té tabulky graf", count).await;
        assert_eq!(shown_chart(&s).unwrap().labels, [label], "{title}");
    }
    s.end().await;
}

fn diagram_call(nodes: &[&str]) -> BetaMessage {
    let all: Vec<_> = nodes
        .iter()
        .map(|text| json!({"id": text, "text": text}))
        .collect();
    let links: Vec<_> = nodes[1..]
        .iter()
        .map(|text| json!({"from": nodes[0], "to": text}))
        .collect();
    let input = json!({"shape": "net", "title": "Domácí síť", "nodes": all, "links": links});
    let call = json!({"type": "tool_use", "id": "toolu_1", "name": "draw_diagram", "input": input});
    let text = json!({"type": "text", "text": "Hned to bude."});
    let blocks: Vec<BetaContentBlockParam> = [text, call]
        .into_iter()
        .map(|b| serde_json::from_value(b).unwrap())
        .collect();
    BetaMessage::mock(blocks)
}

fn request_tools(s: &Setup, at: usize) -> String {
    s.api.requests()[at].json()["tools"].to_string()
}

/// Povely z návodu o grafech a diagramech jdou Claudovi, ne modelu obrázků.
#[tokio::test]
async fn english_diagram_is_drawn_by_claude() {
    let s = start("diagram-anglicky");
    s.api
        .push_message_stream(diagram_call(&["Router", "Počítač"]));
    draws(&s, "draw a diagram of the home network", 1).await;
    assert_eq!(s.api.requests().len(), 1);
    assert!(request_tools(&s, 0).contains("draw_diagram"));
    s.end().await;
}

#[test]
fn charts_and_diagrams_are_not_pictures() {
    let czech = |said: &str| crate::mixed::to_czech(said).unwrap_or_else(|| said.into());
    for said in [
        "draw a chart: rent 500, food 300",
        "draw a bar chart of my spending",
        "draw a flowchart of how a complaint works",
        "draw a diagram of the home network",
    ] {
        assert_eq!(crate::english::picture(said), None, "{said}");
    }
    for said in [
        "draw a chart: rent 500, food 300",
        "draw a bar chart of my spending",
        "make a chart from that table",
    ] {
        assert!(crate::chart::wanted(&czech(said)).is_some(), "{said}");
    }
    for said in [
        "draw a flowchart of how a complaint works",
        "draw a diagram of the home network",
    ] {
        assert!(crate::diagram::wanted(&czech(said)), "{said}");
    }
    assert!(crate::english::picture("draw a cat").is_some());
    assert!(crate::english::picture("draw a picture of a chart").is_some());
}

/// Claude dostane u anglické prosby o souborech nástroje i poznámku o plánu jako u české.
#[tokio::test]
async fn english_file_wishes_reach_claude_like_czech_ones() {
    const NOTE: &str = "Uživatel chce plán, použij plan_task.";
    for (name, said, plans) in [
        (
            "soubory-anglicky",
            "find the invoice from the power company in my files",
            false,
        ),
        (
            "plan-anglicky",
            "find the last invoice from the power company and rename it by its date",
            true,
        ),
    ] {
        let s = start(name);
        s.api.push_message_stream(BetaMessage::mock("Sure."));
        s.say(said);
        s.wait_for_text("Sure.").await;
        assert!(request_tools(&s, 0).contains("find_file"), "{said}");
        let sent = s.api.requests()[0].json()["messages"].to_string();
        assert_eq!(sent.contains(NOTE), plans, "{said}: {sent}");
        s.end().await;
    }
}

#[tokio::test]
async fn diagram_is_drawn_changed_and_copied() {
    let s = start("diagram");
    s.api
        .push_message_stream(diagram_call(&["Router", "Počítač"]));
    let picture = draws(&s, "nakresli diagram domácí sítě", 1).await;
    assert!(picture.about.contains("Router"), "{}", picture.about);
    assert_eq!(s.api.requests().len(), 1);
    assert!(request_tools(&s, 0).contains("draw_diagram"));
    assert!(is_told(&s, "Domácí síť: 2 prvky."));

    let added = ["Router", "Počítač", "Tiskárna"];
    s.api.push_message_stream(diagram_call(&added));
    draws(&s, "přidej tam tiskárnu", 2).await;
    let asked = s.api.requests()[1].json();
    let last = asked["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .to_string();
    assert!(last.contains("flowchart TD"), "{last}");
    assert!(last.contains("Počítač"), "{last}");

    let renamed = ["Brána", "Počítač", "Tiskárna"];
    s.api.push_message_stream(diagram_call(&renamed));
    draws(&s, "přejmenuj router na bránu", 3).await;
    assert_eq!(s.api.requests().len(), 3);
    assert!(!is_told(&s, "soubor"));

    draws(&s, "otoč to na šířku", 4).await;
    s.say("zkopíruj ten diagram jako text");
    s.wait_for_text("Diagram je ve schránce").await;
    assert_eq!(s.api.requests().len(), 3);
    let copied = s.fake.2.lock().unwrap().clone();
    assert!(copied.starts_with("flowchart LR"), "{copied}");
    assert!(copied.contains("Brána"), "{copied}");
    assert!(
        s.tools
            .learned
            .own("nakresli diagram domácí sítě")
            .is_none()
    );
    s.end().await;
}

#[tokio::test]
async fn completed_follow_up_is_a_diagram() {
    // Místní model doplní „a ještě tiskárnu“ na povel k úpravě diagramu.
    let model = fake_talker("{}", " přidej do diagramu tiskárnu");
    let s = start_on("diagram-navazani", Some(model));
    s.api
        .push_message_stream(diagram_call(&["Router", "Počítač"]));
    draws(&s, "nakresli diagram domácí sítě", 1).await;
    s.api
        .push_message_stream(diagram_call(&["Router", "Počítač", "Tiskárna"]));
    draws(&s, "a ještě tiskárnu", 2).await;
    assert!(request_tools(&s, 1).contains("draw_diagram"));
    let asked = s.api.requests()[1].json()["messages"].to_string();
    assert!(asked.contains("flowchart TD"), "{asked}");
    s.end().await;
}

#[tokio::test]
async fn completed_follow_up_is_a_chart() {
    let model = fake_talker("{}", " ukaž graf návyků");
    let s = start_on("graf-navazani", Some(model));
    anna_habit(&s);
    s.spending.add(0.5);
    draws(&s, "ukaž graf útraty", 1).await;
    draws(&s, "a teď to druhé", 2).await;
    assert!(shown_chart(&s).unwrap().title.contains("návyků"));
    s.end().await;
}

#[tokio::test]
async fn answer_to_claudes_question_may_still_draw() {
    let s = start("diagram-otazka");
    for (said, question) in [
        ("nakresli diagram naší sítě", "Jaká zařízení v síti máte?"),
        ("router a dva notebooky", "Je tam i tiskárna?"),
    ] {
        s.api.push_message_stream(BetaMessage::mock(question));
        s.say(said);
        s.wait_for_text(question).await;
    }
    s.api
        .push_message_stream(diagram_call(&["Router", "Tiskárna"]));
    draws(&s, "ano, jedna laserová", 1).await;
    assert!(request_tools(&s, 2).contains("draw_diagram"));
    // Po odpovědi už nástroj nezůstává.
    s.api.push_message_stream(BetaMessage::mock("Karel Čapek."));
    s.say("kdo napsal drama RUR");
    s.wait_for_text("Čapek").await;
    assert!(!request_tools(&s, 3).contains("draw_diagram"));
    s.end().await;
}

#[tokio::test]
async fn diagram_comes_before_other_rules() {
    let s = start("diagram-pred");
    hippo(&s);
    s.api
        .push_message_stream(diagram_call(&["Router", "Počítač"]));
    draws(&s, "nakresli diagram domácí sítě", 1).await;
    assert!(request_tools(&s, 0).contains("draw_diagram"));
    assert!(s.tools.drawn.lock().unwrap().is_none());
    assert!(!is_told(&s, "Kreslím"));
    s.end().await;
}

#[tokio::test]
async fn ordinary_question_has_no_diagram_tool() {
    let s = start("diagram-ne");
    let questions = [
        ("kdo napsal drama RUR", "Karel Čapek."),
        ("co je to diagram", "Nákres vztahů."),
    ];
    for (at, (question, answer)) in questions.into_iter().enumerate() {
        s.api.push_message_stream(BetaMessage::mock(answer));
        s.say(question);
        s.wait_for_text(answer).await;
        let tools = request_tools(&s, at);
        assert!(!tools.contains("draw_diagram"), "{question}");
    }
    s.api
        .push_message_stream(diagram_call(&["Router", "Počítač"]));
    draws(&s, "nakresli diagram domácí sítě", 1).await;
    s.say("přidej úkol koupit mléko");
    s.wait_for_text("mléko").await;
    assert_eq!(s.tools.tasks.all().len(), 1);
    assert_eq!(s.api.requests().len(), 3);
    s.end().await;
}

const FILL: &str = "Vyplňte mi to v okně, nebo mi to řekněte.";

#[tokio::test]
async fn two_missing_pieces_open_a_form() {
    let s = start("formular-otevrit");
    for (at, said) in [
        "přidej událost do kalendáře",
        "nastav připomínku",
        "přidej nový úkol",
    ]
    .into_iter()
    .enumerate()
    {
        s.say(said);
        for _ in 0..200 {
            if s.windows.load(Ordering::Relaxed) == at + 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(s.windows.load(Ordering::Relaxed), at + 1, "{said}");
        s.wait_for_text(FILL).await;
    }
    s.say("přidej do kalendáře schůzka s Petrem");
    s.wait_for_text("Na kdy to má být?").await;
    s.end().await;
}

/// Počká, až formulář splní podmínku.
async fn form_where(s: &Setup, ready: impl Fn(&Form) -> bool) -> Form {
    for _ in 0..300 {
        if let Some((form, _)) = s.feed.form()
            && ready(&form)
        {
            return form;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("formulář: {:?}, ukazatel: {}", s.feed.form(), s.hud.text());
}

async fn form_titled(s: &Setup, title: &str) -> Form {
    form_where(s, |f| f.title == title).await
}

async fn no_form(s: &Setup) {
    for _ in 0..300 {
        if s.feed.form().is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("formulář zůstal: {:?}", s.feed.form());
}

fn form_set(s: &Setup, id: u64, key: &str, raw: &str) {
    let (key, raw) = (key.into(), raw.into());
    let _ = s.input.send(Input::Form(FormInput::Set { id, key, raw }));
}

fn submit(s: &Setup, id: u64) {
    let _ = s.input.send(Input::Form(FormInput::Submit(id)));
}

async fn events_count(s: &Setup, count: usize) {
    for _ in 0..300 {
        if s.tools.agenda.all().len() == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "událostí: {:?}, ukazatel {}, {:?}",
        s.tools.agenda.all(),
        s.hud.text(),
        s.feed.entries()
    );
}

#[tokio::test]
async fn sentence_that_refers_back_opens_no_form() {
    for (name, completion) in [
        (
            "formular-navazani",
            " přidej do kalendáře porada v pátek v deset",
        ),
        ("formular-nedoplneno", " ="),
    ] {
        let s = start_on(name, Some(fake_talker("{}", completion)));
        s.say("zapiš si poznámku porada je v pátek v deset");
        s.wait_for(State::Done).await;
        s.say("přidej to do kalendáře");
        if completion == " =" {
            form_titled(&s, "Nová událost").await;
        } else {
            events_count(&s, 1).await;
            assert!(s.feed.form().is_none());
        }
        s.end().await;
    }
}

#[tokio::test]
async fn phone_is_asked_in_sentences() {
    let s = start("formular-telefon");
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::Text("přidej událost do kalendáře".into()));
    assert_eq!(told_text(&mut events).await, "Co mám do kalendáře zapsat?");
    s.phone(&line, Order::Text("přidej nový úkol".into()));
    assert_eq!(told_text(&mut events).await, "Jaký úkol mám přidat?");
    s.phone(&line, Order::Text("koupit mléko do pátku".into()));
    told_text(&mut events).await;
    let tasks = s.tools.tasks.all();
    assert_eq!(tasks.len(), 1);
    assert!(tasks[0].termin.is_some(), "{tasks:?}");
    // Infinitiv na začátku odpovědi není povel, i když jako povel začíná.
    s.phone(&line, Order::Text("přidej nový úkol".into()));
    assert_eq!(told_text(&mut events).await, "Jaký úkol mám přidat?");
    s.phone(&line, Order::Text("zavolat mámě".into()));
    told_text(&mut events).await;
    let tasks = s.tools.tasks.all();
    assert!(tasks.iter().any(|t| t.text == "zavolat mámě"), "{tasks:?}");
    // Důležitost z věty nezmizí s formulářem, který telefon neukáže.
    s.phone(&line, Order::Text("přidej důležitý úkol".into()));
    assert_eq!(told_text(&mut events).await, "Jaký úkol mám přidat?");
    s.phone(&line, Order::Text("zaplatit daně".into()));
    told_text(&mut events).await;
    let tasks = s.tools.tasks.all();
    let taxes = tasks.iter().find(|t| t.text == "zaplatit daně");
    assert_eq!(
        taxes.map(|t| t.priorita),
        Some(crate::tasks::Priority::Vysoka),
        "{tasks:?}"
    );
    assert_eq!(s.windows.load(Ordering::Relaxed), 0);
    assert!(s.feed.form().is_none());
    s.end().await;
}

/// Povel s časem po otázce na úkol se splní, úkol z něj nevznikne.
#[tokio::test]
async fn command_with_time_is_not_the_asked_task() {
    let s = start("formular-povel-s-casem");
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::Text("přidej nový úkol".into()));
    assert_eq!(told_text(&mut events).await, "Jaký úkol mám přidat?");
    let said = "připomeň mi zítra v pět zavolat mámě";
    s.phone(&line, Order::Text(said.into()));
    until("připomínka", || !s.tools.reminders.all().is_empty()).await;
    assert!(s.tools.tasks.all().is_empty(), "{:?}", s.tools.tasks.all());
    // Den před infinitivem z odpovědi povel nedělá.
    s.phone(&line, Order::Text("přidej nový úkol".into()));
    until("otázka", || times(&s, "Jaký úkol mám přidat?") == 2).await;
    s.phone(&line, Order::Text("v pátek zavolat mámě".into()));
    until("úkol", || !s.tools.tasks.all().is_empty()).await;
    let tasks = s.tools.tasks.all();
    assert!(tasks[0].termin.is_some(), "{tasks:?}");
    s.end().await;
}

#[tokio::test]
async fn form_is_filled_by_voice_and_mouse() {
    let s = start("formular-vyplneni");
    s.say("přidej událost do kalendáře");
    let id = form_titled(&s, "Nová událost").await.id;
    s.say("název porada, v pátek v deset");
    form_where(&s, |f| f.missing().is_empty()).await;
    form_set(&s, id, "misto", "zasedačka");
    s.say("hotovo");
    events_count(&s, 1).await;
    let event = &s.tools.agenda.all()[0];
    assert_eq!(
        (event.nazev.as_str(), event.misto.as_str()),
        ("Porada", "zasedačka")
    );
    no_form(&s).await;

    s.say("přidej událost do kalendáře");
    let id = form_titled(&s, "Nová událost").await.id;
    form_set(&s, id, "nazev", "oběd");
    s.say("hotovo");
    s.wait_for_text("Ještě chybí: Kdy.").await;
    s.say("zruš to");
    no_form(&s).await;
    assert_eq!(s.tools.agenda.all().len(), 1);

    s.say("přidej nový úkol");
    let id = form_titled(&s, "Nový úkol").await.id;
    s.say("název koupit mléko");
    form_where(&s, |f| f.missing().is_empty()).await;
    form_set(&s, id, "termin", "zítra");
    form_set(&s, id, "dulezity", "ano");
    submit(&s, id);
    for _ in 0..300 {
        if !s.tools.tasks.all().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let task = s.tools.tasks.all().remove(0);
    assert_eq!(task.text, "Koupit mléko");
    let tomorrow = Now::local().stamp().div_euclid(86_400) + 1;
    assert_eq!(task.termin, Some(tomorrow));
    assert_eq!(task.priorita, crate::tasks::Priority::Vysoka);
    s.end().await;
}

#[tokio::test]
async fn day_without_hour_lasts_the_whole_day() {
    let s = start("formular-cely-den");
    s.say("přidej událost do kalendáře");
    let id = form_titled(&s, "Nová událost").await.id;
    form_set(&s, id, "nazev", "dovolená");
    form_set(&s, id, "kdy", "zítra");
    form_set(&s, id, "delka", "60");
    submit(&s, id);
    events_count(&s, 1).await;
    let event = &s.tools.agenda.all()[0];
    assert!(event.cely_den);
    assert_eq!(event.konec - event.zacatek, crate::clock::DAY);
    s.end().await;
}

/// Rozsah a délka řečené ve formuláři platí stejně jako ve větě.
#[tokio::test]
async fn length_said_in_the_form_is_kept() {
    let s = start("formular-delka");
    // `same`: kolik událostí s touhle délkou v kalendáři po kroku je.
    for (count, when, minutes, lasts, same) in [
        (1, "zítra od devíti do jedenácti", "", 7200, 1),
        (2, "zítra v deset na dvě hodiny", "", 7200, 2),
        (3, "od 28. do 30. ledna", "", 3 * crate::clock::DAY, 1),
        // Vyplněná délka má před rozsahem přednost.
        (4, "zítra od devíti do jedenácti", "30", 1800, 1),
    ] {
        s.say("přidej událost do kalendáře");
        let id = form_titled(&s, "Nová událost").await.id;
        form_set(&s, id, "nazev", "porada");
        s.say(&format!("kdy {when}"));
        form_where(&s, |f| !f.shown("kdy").is_empty()).await;
        form_set(&s, id, "delka", minutes);
        submit(&s, id);
        events_count(&s, count).await;
        no_form(&s).await;
        let events = s.tools.agenda.all();
        let found = events.iter().filter(|e| e.konec - e.zacatek == lasts);
        assert_eq!(found.count(), same, "{when}: {events:?}");
    }
    s.end().await;
}

/// Tajný údaj řečený do otevřeného formuláře se nezapíše ani do záznamu.
#[tokio::test]
async fn secret_said_at_the_form_is_not_recorded() {
    let s = start("formular-tajny-udaj");
    s.say("přidej událost do kalendáře");
    form_titled(&s, "Nová událost").await;
    s.say("místo heslo je Pes123");
    s.wait_for_text(crate::form::SECRET.0).await;
    let found = s.tools.db.search("Pes123", None, 10).unwrap();
    assert!(found.is_empty(), "{found:?}");
    let (form, note) = s.feed.form().unwrap();
    assert_eq!(form.shown("misto"), "");
    assert_eq!(note, crate::form::SECRET.0);
    s.end().await;
}

/// Odeslání starého formuláře nedělá nic s tím, který ho nahradil.
#[tokio::test]
async fn late_submit_does_not_touch_the_newer_form() {
    let s = start("formular-stare-odeslani");
    s.say("přidej událost do kalendáře");
    let first = form_titled(&s, "Nová událost").await.id;
    s.say("nastav připomínku");
    let second = form_titled(&s, "Nová připomínka").await.id;
    form_set(&s, second, "co", "koupit mléko");
    form_set(&s, second, "kdy", "zítra v deset");
    form_where(&s, |f| f.missing().is_empty()).await;
    submit(&s, first);
    let _ = s.input.send(Input::Form(FormInput::Close(first)));
    // Další údaj projde až po obou starých tlačítkách.
    form_set(&s, second, "co", "koupit chleba");
    form_where(&s, |f| f.shown("co").contains("chleba")).await;
    assert!(s.tools.reminders.all().is_empty());
    s.end().await;
}

#[tokio::test]
async fn only_one_form_and_ten_minutes() {
    let s = start("formular-jeden");
    s.say("přidej událost do kalendáře");
    let first = form_titled(&s, "Nová událost").await.id;
    s.say("nastav připomínku");
    let second = form_titled(&s, "Nová připomínka").await.id;
    assert_ne!(first, second);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(601)).await;
    tokio::time::resume();
    no_form(&s).await;
    s.wait_for_text("Formulář jsem zavřela, nic jsem neudělala.")
        .await;
    submit(&s, second);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(s.tools.reminders.all().is_empty());
    s.end().await;
}

fn tool_call(name: &str, input: serde_json::Value) -> BetaMessage {
    BetaMessage::mock([BetaToolUseBlockParam::builder()
        .id("toolu_1")
        .name(name)
        .input(input)
        .build()])
}

/// Claude zavolá cizí nástroj bez povinných údajů a počká se na formulář.
async fn booking_form(s: &Setup, name: &str) -> Form {
    let trace = std::env::temp_dir().join(format!("luna-tests-{}-{name}", std::process::id()));
    crate::mcp::tests::switched_on_as(&s.tools.foreign, "zkouska", "formular", &trace);
    s.api
        .push_message_stream(tool_call("cizi_zkouska_rezervuj", json!({})));
    s.say("zarezervuj mi stůl přes zkoušku");
    form_where(s, |f| f.fields.len() == 3).await
}

#[tokio::test]
async fn form_does_not_swallow_commands() {
    let s = start("formular-povely");
    booking_form(&s, "povely").await;
    s.say("kolik je hodin");
    s.wait_for_text("Je ").await;
    assert!(s.feed.form().is_some());
    s.api
        .push_message_stream(BetaMessage::mock("Zarezervováno."));
    s.say("místo Praha, počet 2, kdy zítra v deset");
    form_where(&s, |f| f.missing().is_empty()).await;
    s.say("hotovo");
    s.wait_for(State::Confirm).await;
    s.say("souhlasím");
    s.wait_for_text("Zarezervováno.").await;
    let sent = s.api.requests().last().unwrap().json()["messages"].to_string();
    assert!(sent.contains("Odpověď cizího nástroje"), "{sent}");
    s.end().await;
}

/// Věta, která začíná názvem pole, vyplní formulář, i když vypadá jako otázka nebo povel.
#[tokio::test]
async fn field_name_beats_question_and_command() {
    let s = start("formular-nazev-pole");
    s.say("přidej událost do kalendáře");
    form_titled(&s, "Nová událost").await;
    s.say("kdy zítra v deset");
    form_where(&s, |f| !f.shown("kdy").is_empty()).await;
    s.say("název zavolat mámě");
    form_where(&s, |f| f.shown("nazev") == "Zavolat mámě").await;
    s.say("nastav připomínku");
    form_titled(&s, "Nová připomínka").await;
    s.say("co koupit mléko");
    form_where(&s, |f| f.shown("co") == "Koupit mléko").await;
    // Otázka, která stejným slovem jen začíná, jde dál.
    s.api
        .push_message_stream(BetaMessage::mock("Rostliny tak vyrábějí cukr."));
    s.say("co je to fotosyntéza");
    s.wait_for_text("Rostliny tak vyrábějí cukr.").await;
    let (form, _) = s.feed.form().expect("formulář zůstal");
    assert_eq!(form.shown("co"), "Koupit mléko");
    s.end().await;
}

/// Otázka bez otazníku, která začíná názvem pole, do něj nepatří.
#[tokio::test]
async fn question_without_mark_does_not_fill_a_field() {
    let s = start("formular-otazka-bez-otazniku");
    s.say("nastav připomínku");
    form_titled(&s, "Nová připomínka").await;
    s.api
        .push_message_stream(BetaMessage::mock("Praha je hlavní město."));
    s.say("co víš o Praze");
    s.wait_for_text("Praha je hlavní město.").await;
    let (form, _) = s.feed.form().expect("formulář zůstal");
    assert_eq!(form.shown("co"), "");
    s.end().await;
}

/// Údaj, který se za názvem pole nedá přečíst, formulář nechá otevřený a řekne proč.
#[tokio::test]
async fn unreadable_value_keeps_the_form() {
    let s = start("formular-necitelny-udaj");
    booking_form(&s, "necitelny").await;
    for (said, why) in [
        ("počet dva lidi", "Tomu číslu nerozumím."),
        ("kdy včera v deset", "Tomu času nerozumím."),
    ] {
        s.say(said);
        s.wait_for_text(why).await;
        assert!(s.feed.form().is_some(), "{said}");
    }
    assert_eq!(s.api.requests().len(), 1);
    // Otázka, která stejným slovem jen začíná a žádný čas nenese, jde dál.
    s.api
        .push_message_stream(BetaMessage::mock("Hraje v sobotu."));
    s.say("kdy hraje Sparta");
    s.wait_for_text("Hraje v sobotu.").await;
    s.end().await;
}

#[tokio::test]
async fn far_due_date_keeps_its_year() {
    let s = start("formular-vzdaleny-termin");
    let year = Now::local().year + 3;
    s.say("přidej nový úkol");
    let id = form_titled(&s, "Nový úkol").await.id;
    form_set(&s, id, "nazev", "obnovit pas");
    form_set(&s, id, "termin", &format!("5. 1. {year}"));
    submit(&s, id);
    until("úkol", || !s.tools.tasks.all().is_empty()).await;
    let task = s.tools.tasks.all().remove(0);
    assert_eq!(task.termin, Some(Now::days(year.into(), 1, 5)), "{task:?}");
    s.end().await;
}

/// „Zruš to“ patří otázce, která zazněla až po formuláři.
#[tokio::test]
async fn closing_words_go_to_the_newer_question() {
    let s = start("formular-novejsi-otazka");
    s.say("přidej událost do kalendáře");
    form_titled(&s, "Nová událost").await;
    plans(&s, &[MUTE, LOUDER]);
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("zruš to");
    no_plan(&s).await;
    assert!(s.feed.form().is_some());
    // Formulář mladší než nabídka si je vezme.
    plans(&s, &[MUTE, LOUDER]);
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("nastav připomínku");
    form_titled(&s, "Nová připomínka").await;
    s.say("zruš to");
    no_form(&s).await;
    assert!(s.feed.plan().is_some());
    s.say("zruš to");
    no_plan(&s).await;

    s.say("přidej událost do kalendáře");
    form_titled(&s, "Nová událost").await;
    *s.fake.1.lock().unwrap() = chrome_page(&["Další"]);
    s.fake.4.lock().unwrap().push(crate::dialog::Question::Save);
    s.say("zavři Spotify");
    s.wait_for(State::Confirm).await;
    s.say("ano");
    until("otázka", || is_told(&s, "Spotify má neuložené změny.")).await;
    let before = done(&s).len();
    s.say("zruš to");
    until("odpověď aplikaci", || done(&s).len() > before).await;
    assert!(s.feed.form().is_some(), "{:?}", done(&s));
    s.end().await;
}

/// Úkol, který mezitím stojí, po odeslání formuláře nehlásí, že pokračuje.
#[tokio::test]
async fn paused_errand_says_it_waits() {
    let s = start("formular-pozastaveny");
    let trace = std::env::temp_dir().join(format!("luna-tests-{}-stoji", std::process::id()));
    crate::mcp::tests::switched_on_as(&s.tools.foreign, "zkouska", "formular", &trace);
    plans(&s, &[("zarezervovat stůl", "cizi_zkouska_rezervuj"), MUTE]);
    tool(&s, "cizi_zkouska_rezervuj", json!({}));
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("ano");
    form_where(&s, |f| f.fields.len() == 3).await;
    s.say("kolik je hodin");
    s.wait_for_text("Je ").await;
    in_phase(&s, PlanPhase::Paused).await;
    s.say("místo Praha, počet 2, kdy zítra v deset");
    form_where(&s, |f| f.missing().is_empty()).await;
    s.say("hotovo");
    s.wait_for_text("Údaje mám. Řekněte „pokračuj“.").await;
    s.end().await;
}

/// Čas v odpovědi na otázku úkolu patří úkolu, ne poli „Kdy“ otevřeného formuláře.
#[tokio::test]
async fn answer_to_the_errand_does_not_fill_the_form() {
    let s = start("formular-odpoved-ukolu");
    s.say("přidej událost do kalendáře");
    form_titled(&s, "Nová událost").await;
    asking_plan(&s);
    asks(&s);
    tool_step(&s, "add_task", json!({"text": "oběd"}));
    s.say("udělej úklid");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("ano");
    s.wait_for_shown("Na jakou adresu").await;
    s.say("v sedm");
    said(&s, "Hotovo: zapsat úkol.", 1).await;
    let sent: Vec<String> = s
        .api
        .requests()
        .iter()
        .map(|r| r.json().to_string())
        .collect();
    assert!(
        sent.iter()
            .any(|r| r.contains("Uživatel odpověděl: v sedm")),
        "{sent:?}"
    );
    let (form, _) = s.feed.form().expect("formulář zůstal");
    assert_eq!(form.shown("kdy"), "");
    // Se jménem pole věta formuláři patří.
    s.say("kdy zítra v sedm");
    form_where(&s, |f| !f.shown("kdy").is_empty()).await;
    s.end().await;
}

/// Přechod do telefonu během odpovědi formulář zavře a Claude se doptá větou.
#[tokio::test]
async fn move_to_phone_closes_the_form() {
    let s = start("formular-presun");
    let (line, _events) = fake_phone("a");
    s.phones.add(&line);
    booking_form(&s, "presun").await;
    s.api
        .push_message_stream(BetaMessage::mock("Kolik vás bude?"));
    s.phone(&line, Order::Text("pokračuj v telefonu".into()));
    no_form(&s).await;
    s.wait_for_text("Kolik vás bude?").await;
    let sent = s.api.requests().last().unwrap().json()["messages"].to_string();
    assert!(sent.contains("Formulář teď ukázat nejde."), "{sent}");
    s.end().await;
}

/// Jiný povel, starší rozhovor ani věta z telefonu úkol s formulářem neukončí.
#[tokio::test]
async fn replaced_form_does_not_end_the_errand() {
    for name in ["povel", "rozhovor", "telefon"] {
        let s = start(&format!("formular-ukol-{name}"));
        let (line, _events) = fake_phone("a");
        s.phones.add(&line);
        let trace = std::env::temp_dir().join(format!("luna-tests-{}-{name}", std::process::id()));
        crate::mcp::tests::switched_on_as(&s.tools.foreign, "zkouska", "formular", &trace);
        plans(&s, &[("zarezervovat stůl", "cizi_zkouska_rezervuj"), MUTE]);
        tool(&s, "cizi_zkouska_rezervuj", json!({}));
        s.say("udělej úklid");
        in_phase(&s, PlanPhase::Offered).await;
        s.say("ano");
        let id = form_where(&s, |f| f.fields.len() == 3).await.id;
        // Kdyby úkol po náhradě formuláře nestál, zeptá se Claude větou.
        s.api
            .push_message_stream(BetaMessage::mock("Kolik vás bude?"));
        match name {
            "povel" => s.say("přidej nový úkol"),
            "rozhovor" => {
                let talk = crate::history::talks(&s.tools.db, "").unwrap().remove(0);
                let _ = s.input.send(Input::Resume(talk));
            }
            _ => s.phone(&line, Order::Text("kolik je hodin".into())),
        }
        for _ in 0..300 {
            if s.feed.form().is_none_or(|(f, _)| f.id != id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(times(&s, "nevyplnil jste údaje"), 0, "{name}");
        if name != "rozhovor" {
            assert!(s.feed.plan().is_some(), "{name}: {:?}", s.feed.entries());
        }
        s.end().await;
    }
}

/// Věta z telefonu pošle otázku Claudova formuláře větou, neřekne mu, že ho uživatel zavřel.
#[tokio::test]
async fn phone_sentence_asks_in_words() {
    let s = start("formular-veta-z-telefonu");
    let (line, _events) = fake_phone("a");
    s.phones.add(&line);
    booking_form(&s, "veta-z-telefonu").await;
    s.api
        .push_message_stream(BetaMessage::mock("Kolik vás bude?"));
    s.phone(&line, Order::Text("kolik je hodin".into()));
    no_form(&s).await;
    until("dotaz", || s.api.requests().len() == 2).await;
    let sent = s.api.requests().last().unwrap().json()["messages"].to_string();
    assert!(sent.contains("Formulář teď ukázat nejde."), "{sent}");
    s.end().await;
}

/// Přesun hlasem hned v první otázce: odložená práce se nesmí zahodit s rozhovorem.
#[tokio::test]
async fn voice_move_keeps_the_first_question() {
    let s = start("formular-presun-hlasem");
    let (line, _events) = fake_phone("a");
    s.phones.add(&line);
    booking_form(&s, "presun-hlasem").await;
    s.api
        .push_message_stream(BetaMessage::mock("Kolik vás bude?"));
    s.say("pokračuj v telefonu");
    no_form(&s).await;
    until("dotaz", || s.api.requests().len() == 2).await;
    let sent = s.api.requests().last().unwrap().json()["messages"].to_string();
    assert!(sent.contains("Formulář teď ukázat nejde."), "{sent}");
    s.end().await;
}

#[tokio::test]
async fn question_for_claude_closes_his_form() {
    let s = start("formular-nova-otazka");
    booking_form(&s, "nova-otazka").await;
    s.api
        .push_message_stream(BetaMessage::mock("Rostliny tak vyrábějí cukr."));
    s.say("co je to fotosyntéza");
    s.wait_for_text("Rostliny tak vyrábějí cukr.").await;
    no_form(&s).await;
    let undone = "Formulář jsem zavřela, nic jsem neudělala.";
    assert!(s.feed.entries().iter().any(|e| e.text == undone));

    s.say("přidej událost do kalendáře");
    let local = form_titled(&s, "Nová událost").await.id;
    s.api
        .push_message_stream(BetaMessage::mock("Protože se světlo rozptyluje."));
    s.say("proč je nebe modré");
    s.wait_for_text("Protože se světlo rozptyluje.").await;
    assert_eq!(s.feed.form().map(|(f, _)| f.id), Some(local));
    s.end().await;
}

fn add_reminder(s: &Setup, text: &str) {
    let now = Now::local();
    let repeat = crate::when::Repeat::Jednou;
    let at = now.stamp() + 3600;
    s.tools.reminders.add(at, text, repeat, false, now).unwrap();
}

#[tokio::test]
async fn answer_keeps_the_language_of_the_command() {
    let s = start("rec-povelu");
    add_reminder(&s, "vynést koš");
    s.say("delete all reminders");
    s.wait_for_shown("Careful, I will delete all reminders, 1 in total. Really?")
        .await;
    s.say("ano");
    s.wait_for_shown("All reminders are cancelled.").await;

    add_reminder(&s, "vynést koš");
    s.say("smaž všechny připomínky");
    s.wait_for_shown("Pozor, smažu všechny připomínky, celkem 1. Opravdu?")
        .await;
    s.say("yes");
    s.wait_for_shown("Všechny připomínky jsou zrušené.").await;

    // Další česká věta vrátí češtinu i po anglické.
    add_reminder(&s, "vynést koš");
    s.say("delete all reminders");
    s.wait_for_shown("Careful, I will delete all reminders")
        .await;
    s.say("ne");
    s.say("smaž všechny připomínky");
    s.wait_for_shown("Pozor, smažu všechny připomínky").await;
    s.say("ne");
    s.end().await;
}

/// Počká, až Luna u počítače řekne větu s `part`, a vrátí celou i s řečí.
async fn voiced(s: &Setup, part: &str) -> (String, Option<Lang>) {
    for _ in 0..800 {
        let found = s
            .voiced
            .lock()
            .unwrap()
            .iter()
            .find(|(t, _)| t.contains(part))
            .cloned();
        if let Some(found) = found {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nezaznělo „{part}“: {:?}", s.voiced.lock().unwrap());
}

/// Založí připomínku, časovač, hlídání a rutinu ve dané řeči, jako by zazněly za chvíli.
fn start_everything(s: &Setup, lang: Lang) {
    crate::reply::within(lang, || {
        let now = Now::local();
        let (at, repeat) = (now.stamp() + 1, crate::when::Repeat::Jednou);
        s.tools
            .reminders
            .add(at, "koš", repeat, false, now)
            .unwrap();
        s.tools.timers.set(1, "čaj").unwrap();
        *s.fake.6.lock().unwrap() = Some("stahuji".into());
        let object = crate::watch::Object::Text("nahráno".into());
        s.tools.watches.start(&object, &s.fake, false).unwrap();
        let plan = routines::Plan {
            at,
            repeat,
            sentence: "zruš všechny připomínky".into(),
        };
        s.tools.routines.add(plan, now).unwrap();
    });
    // Ať se hlídání má co dočkat i po prvním pohledu.
    *s.fake.6.lock().unwrap() = Some("nahráno".into());
}

#[tokio::test]
async fn reminder_speaks_the_language_it_was_made_in() {
    for (lang, last, said) in [
        (
            Lang::En,
            "kolik je hodin",
            [
                "Reminder: koš.",
                "The one second timer finished. It was for: čaj.",
                "has appeared in the",
                "Careful, I will delete all reminders",
            ],
        ),
        (
            Lang::Cs,
            "what time is it",
            [
                "Připomínka: koš.",
                "Časovač na 1 sekundu skončil. Zadání bylo: čaj.",
                "se objevilo „nahráno“",
                "Pozor, smažu všechny připomínky",
            ],
        ),
    ] {
        let s = start(&format!("rec-polozek-{lang:?}"));
        s.say(last);
        s.wait_for(State::Done).await;
        start_everything(&s, lang);
        // Rutina si maže připomínky, tak ať nějaká zbývá.
        add_reminder(&s, "vynést koš");
        let _ = s.input.send(Input::Stop);
        for part in said {
            assert_eq!(voiced(&s, part).await.1, Some(lang), "{part}");
        }
        s.end().await;
    }

    let s = start("rec-casovace");
    s.say("kolik je hodin");
    s.wait_for(State::Done).await;
    s.say("set a timer for ten minutes");
    let confirmed = voiced(&s, "timer is running").await;
    assert_eq!(
        confirmed,
        ("The ten minute timer is running.".into(), Some(Lang::En))
    );
    assert_eq!(s.tools.timers.all()[0].jazyk, Lang::En);
    s.end().await;
}

#[tokio::test]
async fn english_form_names_the_missing_hour_in_english() {
    let s = start("formular-chybi-hodina-anglicky");
    s.say("remind me");
    let id = form_titled(&s, "New reminder").await.id;
    form_set(&s, id, "co", "call mom");
    form_set(&s, id, "kdy", "zítra");
    submit(&s, id);
    s.wait_for_text("Still missing").await;
    assert_eq!(s.hud.text(), "Still missing: When.");
    assert!(s.tools.reminders.all().is_empty());
    s.end().await;
}

/// Doplněný čas řeč nemění, ani když sám vypadá česky.
#[tokio::test]
async fn filled_in_time_keeps_the_language() {
    let s = start("rec-doplneny-cas");
    s.say("remind me to call mom");
    s.wait_for_state_text(State::Done, "?").await;
    s.say("zítra v pět");
    until("připomínka", || !s.tools.reminders.all().is_empty()).await;
    assert_eq!(s.tools.reminders.all()[0].jazyk, Lang::En);
    s.end().await;
}

#[tokio::test]
async fn phone_reads_in_the_same_language() {
    let s = start("rec-v-telefonu");
    let (line, mut events) = fake_phone("a");
    s.phones.add(&line);
    add_reminder(&s, "vynést koš");
    s.phone(&line, Order::Text("delete all reminders".into()));
    let question = told(&mut events, "otazka").await;
    let lang = |message: &serde_json::Value| line.text_of(id_of(message)).unwrap().1;
    assert_eq!(lang(&question), Some(Lang::En));
    s.phone(&line, Order::Text("ano".into()));
    let answer = told(&mut events, "jarvis").await;
    assert_eq!(answer["text"], "All reminders are cancelled.");
    assert_eq!(lang(&answer), Some(Lang::En));
    crate::reply::within(Lang::En, || s.tools.timers.set(1, "")).unwrap();
    let notice = told(&mut events, "oznameni").await;
    assert_eq!(lang(&notice), Some(Lang::En));
    s.end().await;
}

#[tokio::test]
async fn own_notices_stay_czech_after_english() {
    let s = start_prepared("rec-vlastnich-hlaseni", None, |a| {
        a.computer = || crate::alerts::Status {
            battery: Some(10),
            ..Default::default()
        };
        a.last_alert = Instant::now() - Duration::from_secs(61);
    });
    s.say("what time is it");
    s.wait_for(State::Done).await;
    let _ = s.input.send(Input::Stop);
    assert_eq!(voiced(&s, "Baterie").await.1, Some(Lang::Cs));

    let now = Now::local();
    let event = crate::ics::Event {
        nazev: "porada".into(),
        // Upozornění před začátkem získá jen událost, která do okna teprve vstoupí.
        zacatek: now.stamp() + 15 * 60 + 2,
        konec: now.stamp() + 3600,
        ..Default::default()
    };
    crate::reply::within(Lang::En, || {
        let (at, repeat) = (now.stamp() + 2, crate::when::Repeat::Jednou);
        s.tools
            .reminders
            .add(at, "koš", repeat, false, now)
            .unwrap();
        s.tools.focus.start(now.stamp() + 2, now, &s.fake).unwrap();
    });
    let add = crate::agenda::Ask::Add(event);
    s.tools.agenda.ask(&add, now).unwrap();
    assert_eq!(voiced(&s, "porada").await.1, Some(Lang::Cs));
    assert_eq!(voiced(&s, "Soustředění skončilo").await.1, Some(Lang::Cs));
    assert_eq!(voiced(&s, "Reminder: koš.").await.1, Some(Lang::En));

    // Řeč rozhovoru je před ranním přehledem zase anglická.
    s.say("what time is it");
    until("druhá odpověď", || {
        let voiced = s.voiced.lock().unwrap();
        voiced
            .iter()
            .filter(|(t, _)| t.starts_with("It is "))
            .count()
            == 2
    })
    .await;
    let before = s.voiced.lock().unwrap().len();
    s.tools.morning.arrive();
    let _ = s.input.send(Input::Stop);
    until("ranní přehled", || {
        s.voiced.lock().unwrap().len() > before
    })
    .await;
    let morning = s.voiced.lock().unwrap()[before].clone();
    assert_eq!(morning.1, Some(Lang::Cs), "{}", morning.0);
    s.end().await;
}

#[tokio::test]
async fn own_notices_follow_the_application() {
    let s = start_prepared("rec-hlaseni-aplikace", None, |a| {
        a.computer = || crate::alerts::Status {
            battery: Some(10),
            ..Default::default()
        };
        a.last_alert = Instant::now() - Duration::from_secs(61);
        a.store.change(|s| s.jazyk = Lang::En).unwrap();
    });
    assert_eq!(voiced(&s, "battery").await.1, Some(Lang::En));

    let now = Now::local();
    let event = crate::ics::Event {
        nazev: "porada".into(),
        zacatek: now.stamp() + 15 * 60 + 2,
        konec: now.stamp() + 3600,
        ..Default::default()
    };
    crate::reply::within(Lang::Cs, || {
        let (at, repeat) = (now.stamp() + 2, crate::when::Repeat::Jednou);
        s.tools
            .reminders
            .add(at, "koš", repeat, false, now)
            .unwrap();
        s.tools.focus.start(now.stamp() + 2, now, &s.fake).unwrap();
    });
    let add = crate::agenda::Ask::Add(event);
    s.tools.agenda.ask(&add, now).unwrap();
    assert_eq!(voiced(&s, "porada").await.1, Some(Lang::En));
    assert_eq!(voiced(&s, "Focus").await.1, Some(Lang::En));
    assert_eq!(voiced(&s, "Připomínka: koš.").await.1, Some(Lang::Cs));

    let before = s.voiced.lock().unwrap().len();
    s.tools.morning.arrive();
    let _ = s.input.send(Input::Stop);
    until("ranní přehled", || {
        s.voiced.lock().unwrap().len() > before
    })
    .await;
    let morning = s.voiced.lock().unwrap()[before].clone();
    assert_eq!(morning.1, Some(Lang::En), "{}", morning.0);
    s.end().await;
}

/// Text delší, než aby ho Luna po úpravě řekla: zazní jen věta, že je ve schránce.
const LONG_FIXED: &str = "Dobrý den, posílám fakturu za minulý měsíc a k ní i přehled všech \
     odpracovaných hodin. Prosím o její úhradu do konce příštího týdne na účet, který je \
     uvedený v záhlaví. Děkuji.";

#[tokio::test]
async fn resumed_work_keeps_its_language() {
    for (order, other, part, lang) in [
        (
            "oprav text ve schránce",
            "what time is it",
            "výsledek máte ve schránce",
            Lang::Cs,
        ),
        (
            "translate this into czech",
            "kolik je hodin",
            "I rewrote it",
            Lang::En,
        ),
    ] {
        let port = slow_model(SLOW, Duration::from_millis(700), LONG_FIXED);
        let s = start_on(&format!("rec-stranou-{lang:?}"), Some(port));
        let text = format!("{SLOW} fakturu.");
        *s.fake.2.lock().unwrap() = text.clone();
        // Anglický povel přepisuje označený text, česká práce bere schránku.
        if lang == Lang::En {
            *s.fake.7.lock().unwrap() = Some(crate::clipboard::Selected {
                window: 1,
                text,
                editable: true,
            });
        }
        s.say(order);
        s.wait_for_state_text(State::Working, "Pracuji s textem")
            .await;
        s.say(other);
        assert_eq!(voiced(&s, part).await.1, Some(lang), "{order}");
        s.end().await;
    }
}

/// Věta s přílohou odloží práci dřív, než rozhovor přejde na její řeč.
#[tokio::test]
async fn work_set_aside_by_an_attachment_keeps_its_language() {
    let port = slow_model(SLOW, Duration::from_millis(700), LONG_FIXED);
    let s = start_on("rec-stranou-priloha", Some(port));
    let change = |s: &mut crate::settings::Settings| s.mistni_model_obraz = "m.gguf".into();
    s.tools.db.store().change(change).unwrap();
    *s.fake.2.lock().unwrap() = format!("{SLOW} fakturu.");
    let (line, mut events) = fake_phone("a");
    s.phone(&line, Order::Text("oprav text ve schránce".into()));
    s.wait_for_state_text(State::Working, "Pracuji s textem")
        .await;
    s.phone(&line, Order::With("what is this".into(), photo()));
    let lang = |message: &serde_json::Value| line.text_of(id_of(message)).unwrap().1;
    // Odpověď místního modelu na přílohu si řeč drží sama.
    let answer = told(&mut events, "jarvis").await;
    assert_eq!(lang(&answer), None, "{answer}");
    let done = told(&mut events, "jarvis").await;
    assert!(
        done["text"].as_str().unwrap().contains("ve schránce"),
        "{done}"
    );
    assert_eq!(lang(&done), Some(Lang::Cs));
    s.end().await;
}

/// Co Luna jen předčítá, má svou řeč, ať byl povel v kterékoli.
#[tokio::test]
async fn read_content_is_voiced_by_its_own_language() {
    const ENGLISH: &str = "The invoice is in the attachment.";
    // Na každý dotaz odpoví hned a anglicky.
    let port = slow_model(ENGLISH, Duration::ZERO, ENGLISH);
    let s = start_on("rec-obsahu", Some(port));
    *s.fake.1.lock().unwrap() = crate::screen::sample();
    s.say("přečti mi stránku");
    assert_eq!(voiced(&s, "Vybrali").await.1, None);
    *s.fake.2.lock().unwrap() = "The meeting was moved to Friday.".into();
    s.say("přečti mi schránku");
    assert_eq!(voiced(&s, "meeting").await.1, None);
    s.say("zapiš poznámku buy milk");
    s.wait_for_text("buy milk").await;
    s.say("přečti mi poznámky");
    assert_eq!(voiced(&s, "Poslední poznámky").await.1, None);
    *s.fake.2.lock().unwrap() = "Faktura je v příloze.".into();
    s.say("přelož schránku do angličtiny");
    assert_eq!(voiced(&s, "invoice").await.1, None);
    s.end().await;
}

/// Program na obrázky, který hned napíše soubor, a jeho modely.
#[cfg(windows)]
fn fake_painter(name: &str) -> (String, String) {
    let folder = std::env::temp_dir().join(format!("luna-malir-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for file in [
        "z_image.gguf",
        "qwen3.gguf",
        "ae.safetensors",
        "flux.gguf",
        "vae.sft",
    ] {
        std::fs::write(folder.join(file), "").unwrap();
    }
    let program = folder.join("malir.cmd");
    let script = [
        "@echo off",
        ":next",
        "if \"%~1\"==\"\" exit /b 1",
        "if \"%~1\"==\"-o\" goto write",
        "shift",
        "goto next",
        ":write",
        "echo png> \"%~2\"",
    ];
    std::fs::write(&program, script.join("\r\n")).unwrap();
    let text = |p: &std::path::Path| p.to_string_lossy().into_owned();
    (text(&program), text(&folder))
}

/// Jestli poslední odpověď ohlásila obrázek, si Luna pamatuje. Z jejího znění to nečte.
#[cfg(windows)]
#[tokio::test]
async fn picture_is_remembered_not_read_from_the_answer() {
    for (name, draw, drawn, change, edited) in [
        (
            "cs",
            "nakresli hrocha",
            "Hotovo, obrázek",
            "udělej ho červený",
            "Hotovo, upravený obrázek",
        ),
        (
            "en",
            "draw a hippo",
            "Done, the picture",
            "make it red",
            "Done, the edited picture",
        ),
    ] {
        // Jedna odpověď poslouží popisu nového obrázku i jeho úpravě.
        const HIPPO: &str = "úprava\nčesky: hroch\nanglicky: A hippo";
        let port = slow_model(HIPPO, Duration::ZERO, HIPPO);
        let mut router = None;
        let keep = |a: &mut Assistant| router = Some(a.router.clone());
        let s = start_prepared(&format!("obrazek-udaj-{name}"), Some(port), keep);
        let (program, folder) = fake_painter(name);
        let painter = |s: &mut crate::settings::Settings| {
            s.obrazky_program = program;
            s.obrazky_slozka = folder.clone();
            s.obrazky_upravy = folder;
        };
        s.tools.db.store().change(painter).unwrap();
        s.say(draw);
        voiced(&s, drawn).await;
        crate::router::tests::reconnect(&router.unwrap(), port);
        s.say(change);
        voiced(&s, edited).await;
        s.end().await;
    }
}

#[tokio::test]
async fn dictation_answers_in_english() {
    let s = start("diktovani-anglicky");
    s.say("take dictation");
    let (said, lang) = voiced(&s, "end dictation").await;
    assert_eq!(lang, Some(Lang::En), "{said}");
    assert!(!crate::reply::tests::czech_left(&said, &[]), "{said}");
    let _ = s.input.send(Input::Voice(Voice::KeyDown));
    let _ = s
        .input
        .send(Input::Voice(Voice::More("delete that".into())));
    let nothing = voiced(&s, "I have not typed anything in this window yet.").await;
    assert_eq!(nothing.1, Some(Lang::En));
    let dictate = |text: &str| {
        let _ = s.input.send(Input::Voice(Voice::KeyDown));
        let _ = s.input.send(Input::Voice(Voice::More(text.into())));
    };
    dictate("I am sending the invoice.");
    s.wait_for_shown("I am sending the invoice.").await;
    dictate("Replace invoice with contract.");
    s.wait_for_shown("Fixed").await;
    s.end().await;
}

/// Řekne `between`, dokud se nakreslený obrázek ještě kontroluje, a po celé práci ho chce
/// poslat „to“ do telefonu. `heard`: odpověď na větu mezitím.
#[cfg(windows)]
async fn sent_after_a_sentence_during_the_check(name: &str, between: &str, heard: &str) {
    const HIPPO: &str = "úprava\nčesky: hroch\nanglicky: A hippo";
    let port = slow_model(HIPPO, Duration::ZERO, HIPPO);
    let mut router = None;
    let keep = |a: &mut Assistant| router = Some(a.router.clone());
    let s = start_prepared(name, Some(port), keep);
    let router = router.unwrap();
    let (program, folder) = fake_painter(name);
    let painter = |s: &mut crate::settings::Settings| {
        s.obrazky_program = program;
        s.obrazky_slozka = folder.clone();
        s.obrazky_upravy = folder;
    };
    s.tools.db.store().change(painter).unwrap();
    s.say("nakresli hrocha");
    // Kartu si zkouška vezme hned po kreslení, kontrola obrázku pak čeká, až ji vrátí.
    while router.phase() == crate::router::Phase::Ready {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let card = router.lend_card().await.unwrap();
    s.wait_for_shown("kontroluji").await;
    s.say(between);
    voiced(&s, heard).await;
    drop(card);
    voiced(&s, "Hotovo, obrázek").await;
    s.say("pošli mi ho do telefonu");
    voiced(&s, "Telefon s aplikací").await;
    s.end().await;
}

/// Věta mezi ukázaným obrázkem a konečnou odpovědí obrázek z odpovědi nesmaže.
#[cfg(windows)]
#[tokio::test]
async fn picture_survives_a_sentence_during_its_check() {
    sent_after_a_sentence_during_the_check("obrazek-mezi", "kolik je hodin", "Je ").await;
}

/// I odpověď, jak daleko kreslení je, mluví o obrázku.
#[cfg(windows)]
#[tokio::test]
async fn progress_of_a_drawing_speaks_of_the_picture() {
    let name = "obrazek-postup";
    const HIPPO: &str = "úprava\nčesky: hroch\nanglicky: A hippo";
    let port = slow_model(HIPPO, Duration::ZERO, HIPPO);
    let mut router = None;
    let keep = |a: &mut Assistant| router = Some(a.router.clone());
    let s = start_prepared(name, Some(port), keep);
    let router = router.unwrap();
    let (program, folder) = fake_painter(name);
    let painter = |s: &mut crate::settings::Settings| {
        s.obrazky_program = program;
        s.obrazky_slozka = folder.clone();
        s.obrazky_upravy = folder;
    };
    s.tools.db.store().change(painter).unwrap();
    s.say("nakresli hrocha");
    while router.phase() == crate::router::Phase::Ready {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let card = router.lend_card().await.unwrap();
    s.wait_for_shown("kontroluji").await;
    s.say("jak je na tom ten obrázek?");
    voiced(&s, "Kreslím obrázek: hroch. Kontroluji").await;
    // Kreslení ještě běží, „ho“ je obrázek z odpovědi o postupu.
    s.say("pošli mi ho do telefonu");
    voiced(&s, "Telefon s aplikací").await;
    drop(card);
    s.end().await;
}

/// Otázku na převod rutin klade Luna sama, je česky i po anglickém rozhovoru.
#[tokio::test]
async fn conversion_question_is_czech_after_english() {
    let s = start("prevod-po-anglicku");
    s.say("what time is it");
    voiced(&s, "It is ").await;
    add_routine_at(
        &s,
        "přidej úkol vynést koš",
        tomorrow_at(9),
        crate::when::Repeat::Denne,
    );
    let _ = s.input.send(Input::Stop);
    assert_eq!(voiced(&s, "1 rutinu").await.1, Some(Lang::Cs));
    // Otevřená otázka by konec zdržela.
    let _ = s.input.send(Input::Stop);
    s.end().await;
}

/// Pokyny zkoušky jsou v řeči věty, která ji začala, ne v řeči zkoušené věty.
#[tokio::test]
async fn trial_keeps_the_language_it_was_started_in() {
    let s = start("zkouska-rec");
    let shown = async |part: &str| {
        for _ in 0..800 {
            if s.feed.entries().iter().any(|e| e.text.starts_with(part)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("chybí „{part}“: {:?}", s.feed.entries());
    };
    s.say("začni zkoušku");
    shown("1 z 15").await;
    for next in 2..=14 {
        s.say("dál");
        shown(&format!("{next} z 15")).await;
    }
    s.say("Luna, what time is it?");
    assert_eq!(voiced(&s, "Rychle a trochu").await.1, Some(Lang::Cs));
    s.say("konec zkoušky");
    assert_eq!(voiced(&s, "Konec zkoušky").await.1, Some(Lang::Cs));
    s.end().await;

    let s = start("zkouska-rec-anglicky");
    s.say("Start a voice test.");
    assert_eq!(voiced(&s, "Let's start").await.1, Some(Lang::En));
    assert_eq!(voiced(&s, "Sentence 1.").await.1, Some(Lang::En));
    // Česká věta zkoušky řeč pokynů nemění.
    s.say("kolik je hodin");
    assert_eq!(voiced(&s, "Sentence 2.").await.1, Some(Lang::En));
    s.say("end the test");
    assert_eq!(voiced(&s, "The test is over").await.1, Some(Lang::En));
    s.end().await;
}

/// Tlačítko řeč rozhovoru nemění ani u otázky hry.
#[tokio::test]
async fn button_keeps_the_language_of_a_game_question() {
    let s = start("tlacitko-hra-anglicky");
    s.front.lock().unwrap().pop();
    // Anglickou rutinou se hra zeptá v anglickém rozhovoru.
    crate::reply::within(Lang::En, || {
        let at = Now::local().stamp() - 5;
        add_routine_at(&s, "katapultuj se", at, crate::when::Repeat::Denne);
    });
    s.wait_for(State::Confirm).await;
    let question = s.feed.question().unwrap().id;
    let _ = s.input.send(Input::Answer {
        question,
        yes: false,
        lasting: false,
    });
    assert_eq!(voiced(&s, "leave it").await.1, Some(Lang::En));
    s.end().await;
}

/// Po otevření staršího rozhovoru je obrázek jen odpověď, která ho jménem ohlásila.
#[tokio::test]
async fn reopened_answer_is_a_picture_only_when_announced() {
    let (tools, _) = fake_tools("obrazek-otevreny");
    let (tools, store) = (Arc::new(tools), Store::in_memory());
    let (games, ..) = fake_games("obrazek-otevreny", store.clone());
    *tools.drawn.lock().unwrap() = Some(crate::drawing::Drawn {
        prompt: crate::drawing::Prompt {
            czech: "hroch".into(),
            english: "A hippo".into(),
            main: Vec::new(),
        },
        size: (1024, 1024),
        picture: None,
    });
    let answers = [
        ("Dospělý hroch váží 1500 kg.", false),
        ("Hotovo, obrázek „hroch“ máte otevřený.", true),
        ("Done, the picture “hroch” is open.", true),
        ("Kreslím obrázek: hroch. Krok 3 z 8.", true),
        ("Drawing a picture: hroch.", true),
    ];
    for (answer, _) in answers {
        tools.db.record("uživatel", "a co dál");
        tools.db.record("Luna", answer);
    }
    let talk = crate::history::talks(&tools.db, "").unwrap().remove(0);
    let mut a = Assistant::new(
        tools,
        None,
        None,
        Hud::off(),
        store.clone(),
        Spending::in_memory(),
        Router::new(store, || false),
        games,
    );
    a.reopen(&talk).await;
    let pictured: Vec<_> = a
        .history
        .iter()
        .map(|e| (e.answer.as_str(), e.pictured))
        .collect();
    assert_eq!(pictured, answers);
}

/// Zastavená odpověď nenechá příznak obrázku té další.
#[tokio::test]
async fn stopped_turn_takes_its_picture_with_it() {
    let (tools, _) = fake_tools("obrazek-zastaveny");
    let store = tools.db.store();
    let (games, ..) = fake_games("obrazek-zastaveny", store.clone());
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
    // Takhle to nechá ukázaný obrázek, jehož kontrola ještě běží.
    a.turn = Some(tokio::spawn(std::future::pending()));
    a.pictured = true;
    a.stop().await;
    a.asked = "co je na té fotce".into();
    a.remember("Kytka.".into(), false);
    assert!(!a.history.last().unwrap().pictured);
}

/// Co anglická odpověď o pozastaveném úkolu radí říct, to úkol opravdu rozjede a ukončí.
#[tokio::test]
async fn english_words_resume_and_end_the_paused_task() {
    let s = start("ukol-anglicky");
    start_asking(&s).await;
    for (asked, go) in [(2, "continue"), (3, "Please continue the task.")] {
        s.say("ztlum zvuk");
        in_phase(&s, PlanPhase::Paused).await;
        s.say(go);
        said(&s, "Na jakou adresu to mám připravit?", asked).await;
    }
    s.say("ztlum zvuk");
    in_phase(&s, PlanPhase::Paused).await;
    s.say("End the task.");
    said(&s, "Neudělala jsem: zapsat úkol.", 1).await;
    no_plan(&s).await;
    s.end().await;
}

/// Povel k přechodu se vysloví v řeči věty, která o přechod požádala, ne té předchozí.
#[tokio::test]
async fn move_command_is_answered_in_its_own_language() {
    let s = start("prechod-anglicky");
    let (line, _events) = fake_phone("a");
    s.phones.add(&line);
    s.say("Continue on my phone.");
    assert_eq!(
        voiced(&s, "We continue on the phone").await.1,
        Some(Lang::En)
    );
    s.end().await;

    let s = start("prechod-cesky-po-anglicku");
    let (line, mut events) = fake_phone("a");
    s.phones.add(&line);
    s.say("what time is it");
    voiced(&s, "It is ").await;
    s.say("pokračuj v telefonu");
    assert_eq!(voiced(&s, "Pokračujeme v telefonu").await.1, Some(Lang::Cs));
    told(&mut events, "rozhovor").await;
    s.phone(&line, Order::Text("what time is it".into()));
    told(&mut events, "jarvis").await;
    s.phone(&line, Order::Text("pokračuj na počítači".into()));
    assert_eq!(
        told(&mut events, "jarvis").await["text"],
        "Pokračujeme u počítače."
    );
    s.end().await;
}

/// Rutina, ze které úkol udělat nejde, řeč rozhovoru nemění.
#[tokio::test]
async fn nothing_to_convert_keeps_the_language() {
    let (tools, _) = fake_tools("prevod-nic");
    let store = tools.db.store();
    let (games, front, _) = fake_games("prevod-nic", store.clone());
    front.lock().unwrap().push("explorer.exe".into());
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
    let plan = crate::routines::Plan {
        at: tomorrow_at(9),
        repeat: crate::when::Repeat::Denne,
        sentence: "přidej úkol vynést koš a ztlum zvuk".into(),
    };
    a.tools.routines.add(plan, Now::local()).unwrap();
    assert!(!a.tools.routines.misplaced().is_empty());
    assert!(a.tools.conversions().is_empty());
    // Bez klidu by se neptala vůbec a zkouška by nic neřekla.
    a.hud.set(State::Idle, "");
    assert!(!a.is_quiet());
    crate::reply::scope(Lang::En, async {
        a.offer_conversion();
        assert_eq!(crate::reply::current(), Lang::En);
    })
    .await;
}

/// Chybové věty po anglickém povelu zazní anglicky.
#[tokio::test]
async fn errors_are_english_too() {
    // Záložka okna se do části 8 jmenuje česky.
    let english = |said: &str| {
        assert!(
            !crate::reply::tests::czech_left(said, &["Přehled"]),
            "{said}"
        )
    };

    let s = start("chyby-limit-anglicky");
    s.spending.add(100.0);
    s.say("tell me a joke");
    s.wait_for(State::Error).await;
    assert!(s.hud.text().contains("limit"), "{}", s.hud.text());
    english(&s.hud.text());
    s.end().await;

    let s = start("chyby-posta-anglicky");
    s.say("do I have any new mail");
    let (said, lang) = voiced(&s, "Proton").await;
    english(&said);
    // Jméno karty v okně nesmí větu dát českému hlasu.
    assert_eq!(lang, Some(Lang::En));
    s.end().await;

    let s = start("chyby-soubor-anglicky");
    s.say("delete the file zzyzx");
    let said = voiced(&s, "zzyzx").await.0;
    english(&said);
    s.end().await;

    // Chybějící soubor místního modelu.
    let router = Router::new(Store::in_memory(), || false);
    let found = crate::reply::scope(Lang::En, router.meaning()).await;
    english(&found.err().expect("bez souboru modelu").to_string());
}

/// Celý rozhovor po anglickém povelu jde anglicky.
#[tokio::test]
async fn whole_talk_is_english() {
    let english = |said: &str| {
        assert!(
            !crate::reply::tests::czech_left(said, &["Stará hra", "stará hra"]),
            "{said}"
        )
    };

    let s = start("cely-rozhovor-anglicky");
    s.say("add a task take out the trash every Monday at eight");
    english(&voiced(&s, "Should I also remind you at 8:00?").await.0);
    s.say("yes");
    voiced(&s, "I will remind you").await;
    s.say("uninstall the program stará hra");
    s.wait_for(State::Confirm).await;
    s.say("yes");
    voiced(&s, "For this I need the words “I agree”.").await;
    s.say("cancel");
    s.say("undo that");
    voiced(&s, "back as they were").await;
    for (said, lang) in s.voiced.lock().unwrap().iter() {
        english(said);
        assert_eq!(*lang, Some(Lang::En), "{said}");
    }
    assert!(s.fake.0.lock().unwrap().is_empty());
    s.end().await;
}

/// Každá anglická věta ze sady dvojic dostane anglickou odpověď.
#[test]
fn every_pair_answers_in_english() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/mereni/dvojice.tsv");
    let set = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let rows: Vec<(String, String)> = set
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|line| {
            let mut cells = line.split('\t').skip(1);
            let english = cells.next().expect("anglická věta");
            (english.into(), cells.next().unwrap_or_default().into())
        })
        .collect();
    // Odpověď o discích skládá z živého počítače a písmeno „Z“ by zkouška četla jako češtinu.
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|(english, _)| english != "how much disk space do I have")
        .collect();
    let wrong = super::decide::tests::english_answers(&rows);
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// Co po Claudovi říká program, čte hlas řeči rozhovoru.
#[tokio::test]
async fn a_program_sentence_after_claude_keeps_the_language() {
    let s = start("claude-program-anglicky");
    let call = |id: &str, name: &str, input: serde_json::Value| {
        BetaToolUseBlockParam::builder()
            .id(id)
            .name(name)
            .input(input)
            .build()
    };
    s.api.push_message_stream(BetaMessage::mock([
        call("toolu_1", "add_task", json!({"text": "vynést koš"})),
        call("toolu_2", "finish", json!({})),
    ]));
    s.say("could you sort my evening out");
    assert_eq!(voiced(&s, "vynést koš").await.1, Some(Lang::En));
    s.end().await;
}

/// Úkol si drží řeč své žádosti, Claudova otázka se čte svou.
#[tokio::test]
async fn an_errand_keeps_the_language_of_its_request() {
    let s = start("ukol-rec-anglicky");
    plans(&s, &[MUTE, LOUDER]);
    quiet(&s);
    quiet(&s);
    s.say("could you sort my evening out");
    in_phase(&s, PlanPhase::Offered).await;
    // Česká věta mezitím řeč úkolu nemění.
    s.say("ztlum zvuk");
    until("ztlumení", || !done(&s).is_empty()).await;
    s.say("ano");
    assert_eq!(voiced(&s, "Not verified:").await.1, Some(Lang::En));
    s.end().await;

    let s = start("ukol-otazka-anglicky");
    asking_plan(&s);
    asks(&s);
    s.say("could you sort my evening out");
    in_phase(&s, PlanPhase::Offered).await;
    s.say("yes");
    assert_eq!(voiced(&s, "Na jakou adresu").await.1, None);
    s.end().await;
}

/// „No“ na otázku hry je odpověď, ne nová česká žádost.
#[tokio::test]
async fn typed_no_keeps_the_language_of_a_game_question() {
    let s = start("ne-hra-anglicky");
    s.front.lock().unwrap().pop();
    crate::reply::within(Lang::En, || {
        let at = Now::local().stamp() - 5;
        add_routine_at(&s, "katapultuj se", at, crate::when::Repeat::Denne);
    });
    s.wait_for(State::Confirm).await;
    s.say("No.");
    assert_eq!(voiced(&s, "leave it").await.1, Some(Lang::En));
    s.end().await;
}

/// Rozhodnutí udělané dopředu mluví řečí věty, ne té předchozí.
#[tokio::test]
async fn a_decision_made_ahead_speaks_the_language_of_the_sentence() {
    let s = start_on("domysleni-rec", Some(fake_model(r#"datum"}"#)));
    s.say("what time is it");
    voiced(&s, "It is").await;
    let text = "tak mi ten kalendářní údaj prozraď";
    let _ = s.input.send(Input::Voice(Voice::KeyDown));
    let _ = s.input.send(Input::Voice(Voice::Likely(text.into())));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let _ = s.input.send(Input::Voice(Voice::Text(text.into())));
    assert_eq!(voiced(&s, "Dnes je").await.1, Some(Lang::Cs));
    s.end().await;
}

/// Příloha beze slov řeč rozhovoru nemění.
#[tokio::test]
async fn a_wordless_share_keeps_the_language() {
    let s = start("priloha-beze-slov");
    s.say("what time is it");
    voiced(&s, "It is").await;
    let (line, mut events) = fake_phone("a");
    let file = Attached {
        files: vec![crate::attached::file("a.exe", "QWhvag==").unwrap()],
        ..Attached::default()
    };
    s.phone(&line, Order::With(String::new(), file));
    let heard = told(&mut events, "vy").await;
    assert_eq!(heard["text"], "Ulož to do počítače");
    let said = told_text(&mut events).await;
    assert!(said.contains("Downloads"), "{said}");
    s.end().await;
}
