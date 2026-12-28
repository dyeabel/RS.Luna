use super::*;
use crate::{
    router::tests::{fake_talker, recording_model},
    settings::Store,
    tools::tests::fake_tools,
};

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
        matches!(&done[..], [Event::Local(Local::Private { said, note, .. })]
                if said.contains("posílám") && !note.contains("fakturu"))
    );
    assert_eq!(*fake.2.lock().unwrap(), "Dobrý den, posílám fakturu.");
    *fake.2.lock().unwrap() = "a".repeat(9000);
    assert!(run("shrň schránku").await.is_err());
}

#[tokio::test]
async fn an_english_summary_of_the_clipboard_is_asked_in_english() {
    let (tools, fake) = fake_tools("souhrn-anglicky");
    let tools = Arc::new(tools);
    let (port, asked) = recording_model();
    let router = Router::connected(Store::in_memory(), port);
    let events = mpsc::unbounded_channel().0;
    let run = async |text: &str| {
        *fake.2.lock().unwrap() = "Dobry den, posilam fakturu.".into();
        let talk = Talk::default();
        let done = decide(&router, &tools, text, &talk, &events);
        let done = crate::reply::scope(crate::reply::Lang::En, done).await;
        assert!(done.is_ok(), "{text}");
        std::mem::take(&mut *asked.lock().unwrap()).concat()
    };
    let sent = run("summarise my clipboard").await;
    assert!(sent.contains(crate::english::ORDER), "{sent}");
    // Oprava zůstává v řeči textu.
    let sent = run("oprav text ve schránce").await;
    assert!(
        !sent.is_empty() && !sent.contains(crate::english::ORDER),
        "{sent}"
    );
}

#[tokio::test]
async fn selected_text_is_rewritten_in_place() {
    let (tools, fake) = fake_tools("oznaceny");
    let tools = Arc::new(tools);
    let router = Router::connected(Store::in_memory(), fake_talker("", "Pošlete to, prosím."));
    let events = mpsc::unbounded_channel().0;
    let talk = |asked: bool| Talk {
        history: if asked {
            vec![("Kolik je hodin?".into(), "Je osm.".into())]
        } else {
            Vec::new()
        },
        ..Talk::default()
    };
    let select = |editable: bool| {
        *fake.7.lock().unwrap() = Some(Selected {
            window: 1,
            text: "tak uz to poslete \n".into(),
            editable,
        });
    };
    let done = || std::mem::take(&mut *fake.0.lock().unwrap());
    let run = async |text: &str, asked: bool| {
        let talk = talk(asked);
        let events = decide(&router, &tools, text, &talk, &events).await.unwrap();
        match &events[..] {
            [Event::Local(Local::Private { said, .. })] => said.clone(),
            _ => panic!("{text}"),
        }
    };
    select(true);
    // I uprostřed rozhovoru, když je v poli něco označené.
    for asked in [false, true] {
        let said = run("Přepiš to slušněji.", asked).await;
        assert!(said.contains("Ctrl a Z"), "{said}");
        assert!(done().contains(&"replace Pošlete to, prosím. \n".to_string()));
    }
    // Na stránce, kam psát nejde, zbývá schránka.
    select(false);
    let said = run("Oprav označený text.", false).await;
    assert!(said.contains("ve schránce"), "{said}");
    assert!(!done().iter().any(|d| d.starts_with("replace")));
    // Celé pole.
    select(true);
    run("Oprav, co jsem napsal.", false).await;
    assert_eq!(done()[0], "selected true");
}
