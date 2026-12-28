//! Celá místní cesta věty s opravdovým modelem, ale s náhradním počítačem.

use super::*;
use crate::{apps::App, settings::Store, tools::tests::fake_tools};

const APPS: &str = "Spotify,Google Chrome,Brave,Discord,Visual Studio Code,Visual Studio 2022,\
        Steam,Microsoft Teams,Outlook,Word,Excel,PowerPoint,OneNote,OBS Studio,Notepad,Notepad++,\
        File Explorer,Task Manager,Settings,Calculator,Snipping Tool,Microsoft Edge,WhatsApp,Slack,\
        GitHub Desktop,Docker Desktop,Postman,Figma,Blender,VLC media player,Terminal,\
        Epic Games Launcher,Battle.net,NVIDIA App,Microsoft To Do,Photos,Paint,Zoom Workplace,\
        7-Zip File Manager,Claude,Power BI Desktop,Adobe Acrobat,Control Panel,Command Prompt,Clock";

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
    let (said, text) = (text, czech.as_deref().unwrap_or(text));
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
    match decide(router, tools, said, &Talk::default(), &events).await {
        Err(why) => format!("claude: {why}"),
        Ok(events) => match events.first() {
            Some(Event::Local(local)) => shown(local),
            _ => {
                let said = events.iter().filter_map(|e| match e {
                    Event::Sentence(s) | Event::Program(s) => Some(s.as_str()),
                    _ => None,
                });
                format!("odpoved {}", said.collect::<Vec<_>>().join(" "))
            }
        },
    }
}

/// Věty ze souboru LUNA_VETY (věta, co má vyjít, původní věta), model z LUNA_DATA.
#[tokio::test]
#[ignore = "potřebuje místní model"]
async fn speech_is_understood() {
    let env = |name| std::env::var(name).unwrap();
    let data = std::path::PathBuf::from(env("LUNA_DATA"));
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
    for line in std::fs::read_to_string(env("LUNA_VETY")).unwrap().lines() {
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
