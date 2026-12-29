//! Práce v okně krok za krokem: místní model vidí celé okno, vybere jeden krok, program ho
//! posoudí a provede, a model dostane nový pohled. Obsah okna přitom počítač neopustí.

use std::{sync::Arc, time::Duration};

use anyhow::Context;
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot};

use crate::{
    brain::{CONFIRM_TIMEOUT, Event},
    consent::Scope,
    guard,
    hands::{self, Hands},
    labels::{self, Label},
    local::{self, Local},
    matcher::normalize,
    policy::Rule,
    reply::Text,
    router::{Locator, Move, Router},
    say,
    screen::{self, Kind, PAGE_FOR_LOCAL, Part, View},
    sight::Shot,
    tools::{Action, After, PageKey, Tabs, Target, Tools, Which},
};

/// Delší práci převezme Claude.
const MOST: usize = 7;
const FAILED: Text = Text("nepovedlo se", "failed");

/// Krok, jak ho vybral model.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Step {
    pub krok: String,
    #[serde(default)]
    pub cislo: usize,
    #[serde(default)]
    pub text: String,
}

/// Mluví věta o prohlížeči nebo záložkách?
fn names_browser(text: &str) -> bool {
    normalize(text)
        .iter()
        .any(|w| w.starts_with("prohlizec") || w.starts_with("zaloz"))
}

/// Má se něco udělat v okně nebo na stránce? Otázky na Lunaovy schopnosti sem nepatří.
pub fn is_for(text: &str) -> bool {
    let first = normalize(text);
    let ability = first
        .iter()
        .take(3)
        .any(|w| ["umis", "dokazes", "proc", "jak", "znamena"].contains(&w.as_str()));
    !ability
        && !guard::is_rework(text)
        && (screen::is_about(text) || (names_browser(text) && guard::is_command(text)))
}

/// Odeslat jde hledání, jinde jen když o to uživatel řekl. V chatu by odešla zpráva.
fn may_submit(view: &View, field: usize, asked: &str) -> bool {
    view.elements.get(field).is_some_and(screen::is_search)
        || guard::has(asked, &["odesl", "posl", "potvr", "enter"])
}

/// Co se má provést. `Err` je důvod, proč to předat Claudovi.
// jen česky: důvody předání Claudovi, jdou do záznamu
fn action(step: &Step, view: &View, asked: &str) -> Result<Action, &'static str> {
    Ok(match step.krok.as_str() {
        "klikni" => Action::Click(Target::Mine(step.cislo)),
        "napis" | "napis_odesli" => Action::Write {
            field: Some(Target::Mine(step.cislo)),
            text: step.text.clone(),
            submit: step.krok == "napis_odesli" && may_submit(view, step.cislo, asked),
        },
        "adresa" => {
            let url = step.text.trim();
            let url = match url.contains("://") {
                true => url.to_string(),
                false => format!("https://{url}"),
            };
            // Adresu mohla podstrčit stránka. Jen web, který uživatel jmenoval, a bez dalších údajů.
            let host = url.split('/').nth(2).unwrap_or_default();
            let name = host.trim_start_matches("www.");
            let name = name.split('.').next().unwrap_or_default();
            if url.contains(['?', '#']) || !screen::names_page(name, asked) {
                return Err("adresu stránky musí najít Claude");
            }
            Action::OpenUrl(url)
        }
        "nova_zalozka" => Action::Tab(Tabs::New),
        "zavri_zalozku" => {
            let (at, _) = view.tab_order(Some(step.cislo)).ok_or("neplatný krok")?;
            Action::Tab(Tabs::Close(Some(Which::At(at))))
        }
        "dolu" => Action::PressKey(PageKey::Down),
        "nahoru" => Action::PressKey(PageKey::Up),
        "zpet" => Action::PressKey(PageKey::Back),
        _ => return Err("práci v okně místní model nezvládl"),
    })
}

/// Text opravdu řekl uživatel, nebo ho mohla podstrčit stránka? Kvůli tomu se ptá.
fn rule(tools: &Tools, action: &Action, asked: &str) -> (Rule, Scope) {
    let (judged, scope) = tools.permitted(action, false);
    let rule = match (action, judged) {
        // Co se odesílá mimo hledání, to uživatel nejdřív uslyší.
        (Action::Write { text, submit, .. }, Rule::Ask(_))
            if screen::is_from_user(text, asked)
                && (!submit || tools.is_plain_search(action, asked)) =>
        {
            Rule::Allow
        }
        (Action::Tab(Tabs::Close(_)), Rule::Allow) if !guard::is_closing(asked) => {
            let scope = Scope::of(action, None, false);
            let question = say!("Mám zavřít záložku?", "Should I close the tab?");
            return tools.pass(Rule::Ask(question), scope);
        }
        (_, rule) => rule,
    };
    (rule, scope)
}

/// Popis hotového kroku pro model.
// jen česky: pro místní model
fn describe(step: &Step, view: &View) -> String {
    let name = view
        .elements
        .get(step.cislo)
        .map(|e| screen::short(&e.name, 60))
        .unwrap_or_default();
    match step.krok.as_str() {
        "klikni" => format!("kliknuto na „{name}“"),
        "napis" => format!("do pole „{name}“ napsáno: {}", step.text),
        "napis_odesli" => format!("napsáno: {}", step.text),
        "adresa" => format!("otevřeno {}", step.text),
        "dolu" => "stránka posunutá dolů".into(),
        "nahoru" => "stránka posunutá nahoru".into(),
        other => other.replace('_', " "),
    }
}

/// Zeptá se uživatele a počká na odpověď.
pub(crate) async fn agreed(
    events: &mpsc::UnboundedSender<Event>,
    question: &str,
    note: String,
    firm: bool,
    about: Vec<Scope>,
) -> bool {
    let (answer, reply) = oneshot::channel();
    let _ = events.send(Event::Confirm {
        shown: question.into(),
        question: question.into(),
        note,
        detail: None,
        firm,
        about,
        answer,
    });
    matches!(
        tokio::time::timeout(CONFIRM_TIMEOUT, reply).await,
        Ok(Ok(true))
    )
}

/// Postup podle snímku. Jedno pojmenované kliknutí se pozná i bez modelu.
async fn plan(router: &Router, asked: &str) -> Option<Vec<Move>> {
    match local::click_target(asked) {
        Some(what) => Some(vec![Move::Klik(what)]),
        None => router.plan(asked).await,
    }
}

/// Umí okno samo říct, co v něm je? Mapa nebo plátno popíše nanejvýš pár tlačítek kolem.
fn is_blind(view: &View) -> bool {
    let named = |e: &&screen::Element| {
        e.part == Part::Page && e.visible && !matches!(e.kind, Kind::Text) && !e.name.is_empty()
    };
    view.elements.iter().filter(named).count() < 4
}

pub(crate) const LOST: Text = Text(
    "místo na snímku se nepodařilo najít",
    "the place on the capture could not be found",
);
pub(crate) const BROKEN: Text = Text("krok v okně selhal", "the step in the window failed");

/// Splní kroky v okně, které jde ovládat jen podle snímku. Než klikne, ukáže místo myší
/// a zeptá se. Model na klikání zůstane načtený po celou dobu.
async fn by_sight(
    router: &Router,
    tools: &Arc<Tools>,
    plan: &[Move],
    asked: &str,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    follow(router, None, tools, plan, asked, events).await
}

/// Místo na snímku. Co je v okně přesně takhle napsané, to se najde hned. Jinak model vybere
/// prvek nebo nápis podle smyslu. U prvku okno samo řeklo, kde je, u nápisu se hledá kolem něj
/// a teprve bez nápisu na celém snímku.
async fn place(
    router: &Router,
    locator: &mut Option<Locator>,
    shot: &Shot,
    labels: &[Label],
    what: &str,
) -> anyhow::Result<Option<(u32, u32)>> {
    if let Some(label) = labels::exact(labels, what) {
        return Ok(Some(label.at));
    }
    let mut near = None;
    if locator.is_none() {
        // Potom už na kartě místo pro oba modely není.
        near = router.label(what, labels).await.map(|i| &labels[i]);
        if let Some(label) = near.filter(|l| l.is_control) {
            return Ok(Some(label.at));
        }
        *locator = Some(router.locator().await?);
    }
    let locator = locator.as_ref().with_context(|| {
        say!(
            "model na klikání není načtený",
            "the clicking model is not loaded"
        )
    })?;
    locator.find(&shot.picture, what, near.map(|l| l.at)).await
}

async fn follow(
    router: &Router,
    mut locator: Option<Locator>,
    tools: &Arc<Tools>,
    plan: &[Move],
    asked: &str,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let say = |said: String| {
        let note = "(klikala jsem v okně uživatele)".into(); // jen česky: záznam
        Ok(vec![Event::Local(Local::Private {
            said,
            note,
            content: false,
        })])
    };
    let hands = Hands::watch(tools.db.store().get().prevzeti_ovladani);
    let mut after = After::Changed;
    for (i, step) in plan.iter().enumerate() {
        if hands.taken() {
            return say(hands::YOURS.now().into());
        }
        let (what, double) = match step {
            Move::Klik(what) => (what, false),
            Move::Dvojklik(what) => (what, true),
            Move::Napis(text) => {
                if let Some(said) = type_here(tools, text, asked, &hands, events).await? {
                    return say(said);
                }
                continue;
            }
        };
        let _ = events.send(Event::Working(
            Text("Hledám to na snímku", "Looking for it on the capture").now(),
        ));
        let device = Arc::clone(tools);
        let shot = crate::reply::spawn_blocking(move || device.shoot_for_local()).await;
        let shot = shot.map_err(|_| LOST.0)?;
        let found = match &shot {
            Ok((shot, labels)) => place(router, &mut locator, shot, labels, what).await,
            Err(e) => Err(anyhow::anyhow!("snímek okna: {e:#}")), // jen česky: do logu
        };
        let found = found
            .inspect_err(|e| {
                crate::problem!(
                    "hledání na snímku: {e:#}";
                    "searching the screenshot: {e:#}"
                )
            })
            .ok()
            .flatten();
        let on_screen = |(x, y)| shot.as_ref().ok()?.0.place(x, y).ok();
        let (Some(at), Ok((shot, _))) = (found.and_then(on_screen), &shot) else {
            // Co už je hotové, by Claude udělal znovu.
            return match i {
                0 => Err("na snímku to místní model nevidí"), // jen česky: záznam
                _ => say(say!(
                    "Dál to nejde, „{what}“ na snímku nevidím.",
                    "I can’t go on, I don’t see “{what}” on the capture."
                )),
            };
        };
        let (device, seen, named) = (Arc::clone(tools), shot.clone(), what.clone());
        let rule = crate::reply::spawn_blocking(move || device.point(&seen, at, &named)).await;
        match rule.map_err(|_| BROKEN.0)? {
            Err(e) => return say(say!("Nejde to: {e:#}.", "That doesn’t work: {e:#}.")),
            Ok(Rule::Allow) => {}
            Ok(rule @ (Rule::Ask(_) | Rule::Firm(_))) => {
                let firm = matches!(rule, Rule::Firm(_));
                let (Rule::Ask(question) | Rule::Firm(question)) = rule else {
                    unreachable!()
                };
                hands.rest();
                if !agreed(
                    events,
                    &question,
                    "práce v okně".into(), // jen česky: záznam
                    firm,
                    Vec::new(),
                )
                .await
                {
                    return Ok(vec![Event::Local(Local::Silence)]);
                }
            }
        }
        hands.arm();
        let (device, seen, hold) = (Arc::clone(tools), shot.clone(), hands.hold());
        let clicked = crate::reply::spawn_blocking(move || {
            hold(Box::new(move || device.click_pointed(&seen, at, double)))
        });
        after = match clicked.await.map_err(|_| BROKEN.0)? {
            Ok(After::Same) => {
                return say(say!(
                    "Na „{what}“ jsem klikla, ale v okně se nic nezměnilo.",
                    "I clicked “{what}”, but nothing changed in the window."
                ));
            }
            Ok(after) => after,
            Err(_) if hands.taken() => return say(hands::YOURS.now().into()),
            Err(e) => return say(say!("Nejde to: {e:#}.", "That doesn’t work: {e:#}.")),
        };
    }
    say(match after {
        After::Unknown if plan.len() == 1 => Text("Kliknuto.", "Clicked.").now().into(),
        _ => crate::tools::DONE.now().into(),
    })
}

/// Napíše text tam, kde je kurzor. Vrátí větu, když se dál pokračovat nemá.
async fn type_here(
    tools: &Arc<Tools>,
    text: &str,
    asked: &str,
    hands: &Hands,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Option<String>, &'static str> {
    if !screen::is_from_user(text, asked) {
        hands.rest();
        let question = say!(
            "Mám napsat: {}?",
            "Should I type: {}?",
            screen::short(text, 200)
        );
        if !agreed(
            events,
            &question,
            "práce v okně".into(), // jen česky: záznam
            false,
            Vec::new(),
        )
        .await
        {
            return Ok(Some(
                Text("Dobře, nic nepíšu.", "All right, I won’t type anything.")
                    .now()
                    .into(),
            ));
        }
    }
    hands.arm();
    let (device, hold) = (Arc::clone(tools), hands.hold());
    let action = Action::Write {
        field: None,
        text: text.into(),
        submit: false,
    };
    let ran =
        crate::reply::spawn_blocking(move || hold(Box::new(move || device.run_step(&action))));
    Ok(match ran.await.map_err(|_| BROKEN.0)? {
        _ if hands.taken() => Some(hands::YOURS.now().into()),
        Ok(said) => said,
        Err(e) => Some(say!("Napsat to nejde: {e:#}.", "I can’t type that: {e:#}.")),
    })
}

/// Krok pro samotné „klikni na …“: který prvek okna to podle smyslu je.
async fn pressed(router: &Router, view: &View, what: &str) -> Option<Step> {
    let can = |e: &screen::Element| {
        e.visible && e.enabled && !e.secret && e.kind != Kind::Text && !screen::is_vault(&e.name)
    };
    let elements = view.elements.iter().enumerate();
    let (numbers, labels): (Vec<usize>, Vec<Label>) = elements
        .filter(|(_, e)| can(e) && !e.name.trim().is_empty())
        .take(labels::MOST)
        .map(|(i, e)| {
            let label = Label {
                text: screen::short(e.name.trim(), 60),
                at: (0, 0),
                is_control: true,
            };
            (i, label)
        })
        .unzip();
    let picked = router.label(what, &labels).await?;
    Some(Step {
        krok: "klikni".into(),
        cislo: numbers[picked],
        text: String::new(),
    })
}

/// Splní přání v okně vepředu. `Err` je důvod, proč ho předat Claudovi.
pub async fn work(
    router: &Router,
    tools: &Arc<Tools>,
    asked: &str,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let told = |said: String, content: bool| {
        let note = "(pracovala jsem v okně uživatele)".into(); // jen česky: záznam
        Ok(vec![Event::Local(Local::Private {
            said,
            note,
            content,
        })])
    };
    let say = |said: String| told(said, false);
    let look = |browser: bool, settle: bool| {
        let tools = Arc::clone(tools);
        crate::reply::spawn_blocking(move || {
            if browser {
                tools.go_to_browser()?;
            }
            tools.look_for_local(settle)
        })
    };
    if !router.is_enabled() {
        return Err("potřebuje vidět obrazovku"); // jen česky: záznam
    }
    if local::window::is_right_button(asked) {
        return Err("kroky v okně umějí jen levé tlačítko"); // jen česky: záznam
    }
    router.wake();
    let mut view = match look(names_browser(asked), false).await {
        Ok(Ok(view)) => view,
        Ok(Err(e)) => return say(say!("Nejde to: {e:#}.", "That doesn’t work: {e:#}.")),
        Err(_) => return Err("okno se nepodařilo přečíst"), // jen česky: záznam
    };
    // Když okno samo nic neprozradí, jde se řídit snímkem.
    let by_picture = router.can_locate() && guard::is_command(asked);
    if by_picture
        && is_blind(&view)
        && let Some(plan) = plan(router, asked).await
    {
        return by_sight(router, tools, &plan, asked, events).await;
    }
    let hands = Hands::watch(tools.db.store().get().prevzeti_ovladani);
    // U samotného kliknutí je výběr z názvů přesnější a rychlejší než další krok z výpisu.
    let mut only = match local::click_target(asked).filter(|_| !names_browser(asked)) {
        Some(what) => pressed(router, &view, &what).await,
        None => None,
    };
    let mut done: Vec<String> = Vec::new();
    let mut last: Option<(Step, String)> = None;
    // Selhal poslední krok?
    let mut failed = false;
    for _ in 0..MOST {
        let page = view.listing_in(PAGE_FOR_LOCAL);
        let only = only.take();
        let step = match &only {
            Some(step) => step.clone(),
            None => match router.step(asked, &done, &page).await {
                Some(step) => step,
                None => return Err("místní model selhal"), // jen česky: záznam
            },
        };
        if step.krok == "hotovo" {
            let said = step.text.replace(['*', '#', '`'], "");
            if guard::denies_ability(&said) {
                return Err("místní model tvrdil, že to neumím"); // jen česky: záznam
            }
            // Závěr píše model.
            return told(said, true);
        }
        if hands.taken() {
            return say(hands::YOURS.now().into());
        }
        // Stejný krok na stejné stránce znovu nic nezmění. Když se napoprvé povedl, je hotovo.
        if last.replace((step.clone(), page.clone())) == Some((step.clone(), page)) {
            return match done.last() {
                Some(_) if !failed => say(crate::tools::DONE.now().into()),
                _ => Err("místní model se v okně zasekl"), // jen česky: záznam
            };
        }
        if step.krok == "claude"
            && done.is_empty()
            && by_picture
            && let Some(plan) = plan(router, asked).await
        {
            return by_sight(router, tools, &plan, asked, events).await;
        }
        let action = action(&step, &view, asked)?;
        let (judge, judged, said) = (Arc::clone(tools), action.clone(), asked.to_string());
        let rule = crate::reply::spawn_blocking(move || rule(&judge, &judged, &said)).await;
        let (rule, scope) = rule.map_err(|_| "krok se nepodařilo posoudit")?; // jen česky: záznam
        if let Rule::Ask(question) | Rule::Firm(question) = &rule {
            hands.rest();
            let note = action.consent_note(question);
            let firm = matches!(rule, Rule::Firm(_));
            if !agreed(events, question, note, firm, vec![scope]).await {
                return Ok(vec![Event::Local(Local::Silence)]);
            }
        }
        let _ = events.send(Event::Working(
            Text("Pracuji v okně", "Working in the window").now(),
        ));
        let device = Arc::clone(tools);
        let opened = matches!(action, Action::OpenUrl(_));
        hands.arm();
        let hold = hands.hold();
        let ran =
            crate::reply::spawn_blocking(move || hold(Box::new(move || device.run_step(&action))))
                .await;
        if hands.taken() {
            return say(hands::YOURS.now().into());
        }
        failed = matches!(ran, Ok(Err(_)));
        done.push(match ran {
            Ok(Ok(None)) if only.is_some() => return say(crate::tools::DONE.now().into()),
            Ok(Ok(None)) => describe(&step, &view),
            Ok(Ok(Some(_))) if opened => describe(&step, &view),
            // Pole s heslem a podobné věty jsou pro uživatele.
            Ok(Ok(Some(said))) => return say(said),
            // Historii čte místní model, proto česky.
            Ok(Err(e)) => format!("{}: {} ({e:#})", FAILED.0, describe(&step, &view)),
            Err(_) => return Err(BROKEN.0),
        });
        if opened {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        view = match look(opened, true).await {
            Ok(Ok(view)) => view,
            // Akce proběhla a vepředu je teď okno, do kterého Luna nesmí.
            _ => return say(crate::tools::DONE.now().into()),
        };
    }
    Err("na místní model je to moc kroků") // jen česky: záznam
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{router::tests::fake_model_with, settings::Store, tools::tests::fake_tools};

    fn step(krok: &str, cislo: usize, text: &str) -> Step {
        Step {
            krok: krok.into(),
            cislo,
            text: text.into(),
        }
    }

    #[test]
    fn work_in_a_window_is_recognised() {
        for text in [
            "klikni na první výsledek",
            "najdi na téhle stránce kontakt",
            "přepni v prohlížeči na tu záložku se seriálem a pusť další díl",
            "zavři všechny záložky kromě téhle",
            "Otevři v prohlížeči nastavení.",
        ] {
            assert!(is_for(text), "{text}");
        }
        for text in [
            "umíš ovládat prohlížeč",
            "proč neumíš ovládat webový prohlížeč",
            "shrň mi tuhle stránku",
            "kolik je hodin",
            "co je to prohlížeč",
            "zesil hudbu",
        ] {
            assert!(!is_for(text), "{text}");
        }
    }

    #[test]
    fn page_cannot_choose_address_or_text() {
        let view = screen::whole_sample();
        let asked = "otevři v prohlížeči Seznam";
        assert_eq!(
            action(&step("adresa", 0, "seznam.cz"), &view, asked),
            Ok(Action::OpenUrl("https://seznam.cz".into()))
        );
        for bad in [
            "evil.example",
            "seznam.cz/?q=tajne",
            "https://evil.example/seznam",
        ] {
            assert!(
                action(&step("adresa", 0, bad), &view, asked).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            action(&step("zavri_zalozku", 10, ""), &view, asked),
            Ok(Action::Tab(Tabs::Close(Some(Which::At(2)))))
        );
        assert!(action(&step("zavri_zalozku", 5, ""), &view, asked).is_err());

        let (tools, fake) = fake_tools("kroky-pravidla");
        *fake.1.lock().unwrap() = view;
        tools.look_for_local(false).unwrap();
        let write = |text: &str| Action::Write {
            field: Some(Target::Mine(0)),
            text: text.into(),
            submit: false,
        };
        let asked = "napiš na stránce do hledání pračku";
        assert_eq!(rule(&tools, &write("pračku"), asked).0, Rule::Allow);
        assert!(matches!(
            rule(&tools, &write("moje heslo je"), asked).0,
            Rule::Ask(_)
        ));
        // Mimo hledání se nic neodešle samo a na žádost až po svolení.
        let send = step("napis_odesli", 6, "ahoj");
        let submits = |asked: &str| {
            let view = screen::whole_sample();
            matches!(
                action(&send, &view, asked),
                Ok(Action::Write { submit: true, .. })
            )
        };
        assert!(!submits("napiš na stránce ahoj") && submits("napiš na stránce ahoj a odešli to"));
        let sent = Action::Write {
            field: Some(Target::Mine(6)),
            text: "ahoj".into(),
            submit: true,
        };
        assert_ne!(
            rule(&tools, &sent, "napiš na stránce ahoj a odešli to").0,
            Rule::Allow
        );
        // Záložka se jmenuje „Zaplatit objednávku“, tlačítko na stránce taky.
        let click = |n| Action::Click(Target::Mine(n));
        assert_eq!(rule(&tools, &click(10), asked).0, Rule::Allow);
        assert!(matches!(rule(&tools, &click(5), asked).0, Rule::Firm(_)));
    }

    #[tokio::test]
    async fn local_model_works_step_by_step() {
        let (tools, fake) = fake_tools("kroky");
        *fake.1.lock().unwrap() = screen::whole_sample();
        let tools = Arc::new(tools);
        let port = fake_model_with(vec![
            r#"{"krok":"klikni","cislo":8}"#,
            r#"{"krok":"klikni","cislo":1}"#,
            r#"{"krok":"hotovo","text":"Pračky jsou otevřené."}"#,
        ]);
        let router = Router::connected(Store::in_memory(), port);
        let (events, _seen) = mpsc::unbounded_channel();
        let done = work(&router, &tools, "ukaž v prohlížeči pračky", &events).await;
        let Ok([Event::Local(Local::Private { said, note, .. })]) = done.as_deref() else {
            panic!("nečekaný výsledek");
        };
        assert_eq!(said, "Pračky jsou otevřené.");
        assert!(!note.contains("Pračky"));
        assert_eq!(
            *fake.0.lock().unwrap(),
            [
                "click Seznam – najdu tam, co neznám",
                "click Pračky a sušičky"
            ]
        );
    }

    /// Projde postup s falešným modelem, který odpovídá předem danými místy.
    async fn followed(
        name: &str,
        plan: &[Move],
        asked: &str,
        places: Vec<&'static str>,
        agrees: bool,
    ) -> (Result<Vec<Event>, &'static str>, Vec<String>, Vec<String>) {
        let (tools, fake) = fake_tools(name);
        let tools = Arc::new(tools);
        let (events, mut seen) = mpsc::unbounded_channel();
        let questions = tokio::spawn(async move {
            let mut all = Vec::new();
            while let Some(event) = seen.recv().await {
                if let Event::Confirm {
                    question, answer, ..
                } = event
                {
                    all.push(question);
                    let _ = answer.send(agrees);
                }
            }
            all
        });
        let router = Router::connected(Store::in_memory(), fake_model_with(vec![]));
        let locator = Some(Locator::connected(fake_model_with(places)));
        let done = follow(&router, locator, &tools, plan, asked, &events).await;
        drop(events);
        let log = fake.0.lock().unwrap().clone();
        let log = log.into_iter().filter(|l| !l.starts_with("shot"));
        (done, questions.await.unwrap(), log.collect())
    }

    #[tokio::test]
    async fn pointed_place_is_clicked_only_after_consent() {
        const PLACE: &str = r#"{"x": 500, "y": 500}"#;
        let click = |what: &str| [Move::Klik(what.into())];
        let (done, asked, log) = followed(
            "platno-ano",
            &click("žlutý kruh"),
            "",
            vec![PLACE, PLACE],
            true,
        )
        .await;
        assert!(done.is_ok());
        assert_eq!(asked, ["Mám kliknout sem, kam ukazuje myš?"]);
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log[0].starts_with("point") && log[1].starts_with("click at"));

        let (_, asked, log) = followed(
            "platno-ne",
            &click("Zaplatit"),
            "",
            vec![PLACE, PLACE],
            false,
        )
        .await;
        assert!(asked[0].starts_with("Pozor"));
        assert_eq!(log.len(), 1, "{log:?}");
    }

    #[tokio::test]
    async fn written_name_needs_no_model() {
        let picture = crate::sight::encode(&[9; 40 * 40 * 4], 40, 40).unwrap().0;
        let shot = Shot {
            picture,
            window: 1,
            app: "mapy".into(),
            origin: (0, 0),
            scale: 1.0,
        };
        let label = |text: &str, at| Label {
            text: text.into(),
            at,
            is_control: false,
        };
        let labels = [label("Hotel Praha", (10, 12)), label("Uložit", (30, 31))];
        let router = Router::connected(Store::in_memory(), fake_model_with(vec![]));
        let mut none = None;
        let at = place(&router, &mut none, &shot, &labels, "uložit").await;
        assert_eq!(at.unwrap(), Some((30, 31)));
        assert!(none.is_none());

        // U nápisu se hledá na dvojnásobně zvětšeném okolí a výsledek se přepočte zpátky.
        let locator = Locator::connected(fake_model_with(vec![r#"{"x": 500, "y": 250}"#]));
        let at = locator.find(&shot.picture, "hotel", Some((10, 12))).await;
        assert_eq!(at.unwrap(), Some((20, 10)));

        // Číslo mimo seznam ani nula nápis nevyberou.
        let answers = vec!["1", "0", "9"];
        let router = Router::connected(Store::in_memory(), fake_model_with(answers));
        assert_eq!(router.label("hotel", &labels).await, Some(0));
        assert_eq!(router.label("hotel", &labels).await, None);
        assert_eq!(router.label("hotel", &labels).await, None);

        // Na prvek, o kterém řeklo okno, se klikne rovnou, model na klikání se ani nenačte.
        let mut named = labels.clone();
        named[1].is_control = true;
        let router = Router::connected(Store::in_memory(), fake_model_with(vec!["1", "1"]));
        let at = place(&router, &mut none, &shot, &named, "zapsat na disk").await;
        assert_eq!(at.unwrap(), Some((30, 31)));
        assert!(none.is_none());
    }

    #[tokio::test]
    async fn canvas_is_worked_step_by_step() {
        const PLACE: &str = r#"{"x": 500, "y": 500}"#;
        const NOTHING: &str = r#"{"not_found": true}"#;
        let steps = [
            Move::Klik("nástroj text".into()),
            Move::Napis("ahoj".into()),
            Move::Dvojklik("kruh".into()),
        ];
        let asked = "vyber nástroj text, napiš ahoj a dvakrát klikni na kruh";
        let places = vec![PLACE; 4];
        let (_, questions, log) = followed("platno-kroky", &steps, asked, places, true).await;
        assert_eq!(questions.len(), 2);
        assert_eq!(log.len(), 5, "{log:?}");
        assert!(
            log[2].contains("ahoj") && log[4].ends_with("true"),
            "{log:?}"
        );

        // Text, který uživatel neřekl, se nenapíše bez otázky.
        let (_, questions, log) = followed(
            "platno-text",
            &[Move::Napis("tajné".into())],
            asked,
            vec![],
            false,
        )
        .await;
        assert!(questions[0].contains("tajné") && log.is_empty());

        // Claude dostane přání, jen dokud se nic neudělalo.
        let first = followed("platno-nic", &steps[..1], asked, vec![NOTHING], true).await;
        assert!(first.0.is_err());
        let later = [steps[0].clone(), steps[2].clone()];
        let places = vec![PLACE, PLACE, NOTHING];
        let (done, ..) = followed("platno-pul", &later, asked, places, true).await;
        let Ok([Event::Local(Local::Private { said, .. })]) = done.as_deref() else {
            panic!("nečekaný výsledek");
        };
        assert!(said.contains("„kruh“ na snímku nevidím"), "{said}");
        assert!(!is_blind(&screen::whole_sample()) && is_blind(&View::default()));
    }

    #[tokio::test]
    async fn hand_on_the_mouse_stops_the_work() {
        let (tools, fake) = fake_tools("kroky-ruka");
        let mut view = screen::whole_sample();
        view.elements[1].name = hands::TOUCHED.into();
        *fake.1.lock().unwrap() = view;
        let router = Router::connected(
            Store::in_memory(),
            fake_model_with(vec![
                r#"{"krok":"klikni","cislo":1}"#,
                r#"{"krok":"klikni","cislo":8}"#,
            ]),
        );
        let (events, _seen) = mpsc::unbounded_channel();
        let done = work(
            &router,
            &Arc::new(tools),
            "ukaž v prohlížeči pračky",
            &events,
        )
        .await;
        let Ok([Event::Local(Local::Private { said, .. })]) = done.as_deref() else {
            panic!("nečekaný výsledek");
        };
        assert_eq!(said, hands::YOURS.0);
        assert_eq!(fake.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn plain_click_needs_one_answer() {
        let (tools, fake) = fake_tools("kroky-klik");
        let view = screen::whole_sample();
        let wanted = view.elements.iter().filter(|e| e.kind != Kind::Text);
        let first = wanted
            .clone()
            .find(|e| e.visible && e.enabled && !e.name.is_empty());
        let first = format!("{:?}", first.unwrap().name);
        *fake.1.lock().unwrap() = view;
        let router = Router::connected(Store::in_memory(), fake_model_with(vec!["1"]));
        let (events, _seen) = mpsc::unbounded_channel();
        let done = work(&router, &Arc::new(tools), "klikni na sušičky", &events).await;
        let Ok([Event::Local(Local::Private { said, .. })]) = done.as_deref() else {
            panic!("nečekaný výsledek");
        };
        assert_eq!(said, "Hotovo.");
        let log = fake.0.lock().unwrap();
        assert!(
            log.len() == 1 && log[0].contains(first.trim_matches('"')),
            "{log:?} {first}"
        );
    }

    #[tokio::test]
    async fn stuck_or_paying_model_is_stopped() {
        let (tools, fake) = fake_tools("kroky-stop");
        *fake.1.lock().unwrap() = screen::whole_sample();
        let tools = Arc::new(tools);
        let same = r#"{"krok":"klikni","cislo":1}"#;
        let answers = vec!["0", same, same, same];
        let router = Router::connected(Store::in_memory(), fake_model_with(answers));
        let (events, mut seen) = mpsc::unbounded_channel();
        let done = work(&router, &tools, "klikni na pračky", &events).await;
        assert!(done.is_ok() && fake.0.lock().unwrap().len() == 1);

        // Platbu bez „souhlasím“ neudělá, ani když si ji model vybere sám.
        let pay = r#"{"krok":"klikni","cislo":5}"#;
        let router = Router::connected(Store::in_memory(), fake_model_with(vec!["0", pay]));
        let refuse = tokio::spawn(async move {
            while let Some(event) = seen.recv().await {
                if let Event::Confirm { firm, answer, .. } = event {
                    let _ = answer.send(false);
                    return firm;
                }
            }
            false
        });
        let done = work(&router, &tools, "klikni na objednávku", &events).await;
        assert!(matches!(
            done.as_deref(),
            Ok([Event::Local(Local::Silence)])
        ));
        assert!(refuse.await.unwrap());
        assert_eq!(fake.0.lock().unwrap().len(), 1);
    }
}
