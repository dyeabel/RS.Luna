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
