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
        matches!(&done[..], [Event::Local(Local::Private { said, note, .. })]
                if said.contains("posílám") && !note.contains("fakturu"))
    );
    assert_eq!(*fake.2.lock().unwrap(), "Dobrý den, posílám fakturu.");
    *fake.2.lock().unwrap() = "a".repeat(9000);
    assert!(run("shrň schránku").await.is_err());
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
