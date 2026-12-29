//! Rozhodnutí o větě: souhlas, místní vyřízení, nebo Claude.

use super::*;
use crate::{
    drawing::{Change, Drawn, Progress, Prompt},
    encyclopedia, english, misheard,
    router::UNSURE,
    tools::{PageKey, Place, Screen},
};

/// „Zavři ho“ na otázku „Mám ukončit Discord?“ Jinde by totéž znamenalo „nech toho“.
pub(super) fn is_repeated(text: &str, question: &str) -> bool {
    let words = normalize(text);
    let asked = normalize(question).join(" ");
    let about = |starts: &[&str]| starts.iter().any(|s| asked.starts_with(s));
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["zavri" | "ukonci", "ho" | "ji" | "jej" | "to"] => about(&["mam ukoncit", "mam zavrit"]),
        ["spust", "ho" | "ji" | "jej" | "to"] => about(&["mam spustit"]),
        _ => false,
    }
}

/// Co ze záznamu se týká otázky na minulost, když to nejmenuje stejnými slovy.
pub(super) async fn recollected(
    router: &Router,
    tools: &Tools,
    text: &str,
    events: &mpsc::UnboundedSender<Event>,
) -> Vec<db::Entry> {
    const LONGEST: Duration = Duration::from_secs(15);
    if !recollect::is_on(&tools.db.store().get()) {
        return Vec::new();
    }
    let Some((topic, range)) = tools.db.vague_topic(text, Now::local()) else {
        return Vec::new();
    };
    let _ = events.send(Event::Working(
        crate::reply::Text("Vzpomínám", "Remembering").now(),
    ));
    router.wake();
    let found = recollect::search(&tools.db, router, recollect::Of::Talk, &topic, range);
    match tokio::time::timeout(LONGEST, found).await {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => {
            crate::problem!("hledání podle významu: {e:#}"; "search by meaning: {e:#}");
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

/// Pevný povel ve větě, kterou doplnil model. Řízení samotné Luny si z rozhovoru domýšlet
/// nesmí, to musí uživatel říct sám.
pub(super) fn by_rules(full: &str, tools: &Tools) -> Option<Local> {
    local::find(full, tools).filter(|l| {
        matches!(
            l,
            Local::Do(_)
                | Local::All(_)
                | Local::Doing
                | Local::Say(_)
                | Local::AskWhen { .. }
                | Local::Form { .. }
                | Local::Offer { .. }
                | Local::Private { .. }
                | Local::Events { .. }
        )
    })
}

/// Stojí věta za doplnění podle rozhovoru? Pohled na obrazovku, kód a kroky v okně si
/// souvislosti hledají samy.
pub(super) fn may_follow(text: &str, talk: &Talk) -> bool {
    crate::context::may_follow(text, &talk.history)
        && !talk.private
        && sight::wanted(text).is_none()
        && sight::inside(text).is_none()
        && !steps::is_for(text)
        && !crate::dev::is_about(text, &talk.coding)
}

/// Má si věta vyžádat plán od Clauda? Jen když je Claude k dispozici.
pub(super) fn wants_plan(tools: &Tools, text: &str) -> bool {
    !tools.no_claude.load(std::sync::atomic::Ordering::Relaxed) && crate::plan::is_wanted(text)
}

/// Skončí věta v [`decide`] dotazem na místní model? Ostatní se pozná už podle slov.
pub(super) fn is_for_model(tools: &Tools, said: &str) -> bool {
    let czech = crate::mixed::to_czech(said);
    let text = czech.as_deref().unwrap_or(said);
    let by_words = guard::is_refusal(text)
        || wants_plan(tools, text)
        || terminal::said(text).is_some()
        || crate::chart::wanted(text).is_some()
        || crate::diagram::wanted(text)
        || crate::drawing::wanted(text).is_some()
        || sight::inside(text).is_some()
        || crate::mail::wanted(text).is_some()
        || crate::mail::planning::wanted_after(said, text, tools.proton.recent().is_some())
            .is_some()
        || sight::wanted(text).is_some()
        || crate::library::wanted(text).is_some()
        || steps::is_for(text)
        || learned::lesson(text).is_some()
        || guard::split(text).is_some();
    !by_words && !tools.learned.knows(said)
}

/// Zkusí větu vyřídit na tomto počítači. Chyba je důvod, proč ji má dostat Claude.
pub(super) async fn decide(
    router: &Router,
    tools: &Arc<Tools>,
    text: &str,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let said = text;
    let czech = crate::mixed::to_czech(said);
    let text = czech.as_deref().unwrap_or(said);
    // Anglickou větu dostane model, jak zazněla. Pevná pravidla a pojistky čtou obě podoby.
    let heard = crate::mixed::for_model(said);
    if guard::is_refusal(text) {
        let nothing = Local::Say(say!("Dobře, nechám to být.", "Okay, I will leave it."));
        return Ok(vec![Event::Local(nothing)]);
    }
    if wants_plan(tools, text) {
        return Err("úkol na více kroků"); // jen česky: důvod předání Claudovi
    }
    match terminal::said(text) {
        Some(Said::Look) => return on_picture(router, tools, text, None, events).await,
        Some(Said::Prepare) => return Err("příkaz pro terminál připraví Claude"), // jen česky: důvod předání Claudovi
        _ => {}
    }
    if let Some(done) = figures::on_figure(tools, text, talk, None, events).await {
        return Ok(done);
    }
    if figures::wants_diagram(tools, text, talk) {
        return Err("diagram popíše Claude"); // jen česky: důvod předání Claudovi
    }
    if let Some(wish) = crate::drawing::wanted(text) {
        return draw(router, tools, wish, talk, events).await;
    }
    if let Some(to) = sight::inside(text) {
        let device = Arc::clone(tools);
        let (page, steps) = (to.page.is_some(), to.steps);
        let went = crate::reply::spawn_blocking(move || device.go_inside(&to)).await;
        match went.unwrap_or(None) {
            Some(Ok(true)) if steps => return steps::work(router, tools, text, events).await,
            Some(Ok(true)) => {
                return on_picture(router, tools, text, Some(sight::Source::Window), events).await;
            }
            Some(_) if page => return Err("stránka není otevřená, najde ji Claude"), // jen česky: důvod předání Claudovi
            Some(Err(e)) => {
                return Ok(vec![Event::Local(Local::Say(say!(
                    "Nejde to: {e:#}.",
                    "That does not work: {e:#}."
                )))]);
            }
            _ => {}
        }
    }
    let recent = tools.proton.recent().is_some();
    if let Some(plan) = crate::mail::planning::wanted_after(said, text, recent) {
        return Ok(crate::mail::planning::work(tools, router, &plan, events).await);
    }
    if let Some(wish) = crate::mail::wanted(text) {
        if tools.proton.login().is_some() {
            let _ = events.send(Event::Long(
                Chore::Mail,
                crate::reply::Text("Dívám se do pošty", "Looking into your mail"),
            ));
        }
        if let Some(said) = crate::mail::answer(tools, router, &wish).await {
            return Ok(vec![about_mail(said)]);
        }
    }
    if let Some(source) = sight::wanted(text) {
        return on_picture(router, tools, text, Some(source), events).await;
    }
    if crate::library::is_on(&tools.db.store().get())
        && let Some(query) = crate::library::wanted(text)
    {
        return in_documents(router, tools, &query, events).await;
    }
    if crate::dev::is_about(said, &talk.coding) {
        return develop(router, tools, said, talk, events).await;
    }
    if let Some((job, found)) = text_job(tools, text, talk.history.is_empty()).await {
        return on_text(router, tools, text, job, found, events).await;
    }
    let lesson = learned::lesson(text);
    let parts = guard::split(text);
    let in_window = steps::is_for(text);
    // „Klikni na Další a ztlum zvuk“: zvuk kroky v okně neumějí.
    let mixed =
        in_window && lesson.is_none() && parts.as_deref().is_some_and(|p| is_mixed(p, tools));
    if in_window && !mixed {
        return steps::work(router, tools, text, events).await;
    }
    if let Some((phrase, rest)) = lesson {
        return teach(router, tools, talk, phrase, &rest).await;
    }
    // „Zavři diskont a ulož to“ je jedno zavření, i když aplikaci zná Luna jen zdálky.
    if parts.is_some()
        && let Some(close) = by_similar_name(tools, text).await
    {
        return Ok(vec![Event::Local(Local::Do(close))]);
    }
    if let Some(parts) = parts.or_else(|| local::both_apps(text, tools)) {
        return match all_parts(router, tools, &parts, talk, mixed).await {
            // „Sjeď dolů a zmáčkni Další“ jsou dva kroky v jednom okně.
            Err(_)
                if !is_beyond_steps(&parts, tools).await
                    && (mixed || router.kind(text).await == Need::Okno) =>
            {
                let done = steps::work(router, tools, text, events).await?;
                Ok(with_undone(done, &parts, tools))
            }
            done => done,
        };
    }
    if let Some(answer) = tools.knowledge.answer(text).unwrap_or(None) {
        let mut events = vec![Event::AnsweringLocally];
        events.extend(markdown::pieces(&answer).into_iter().map(Event::Sentence));
        return Ok(events);
    }
    match tools.learned.find(said) {
        Some(Known::Do(actions)) => return Ok(vec![Event::Local(Local::All(actions))]),
        Some(Known::AskClaude) => return Err("minule jsem se v tom spletla"),
        None => {}
    }
    if let Some(action) = by_similar_name(tools, text).await {
        return Ok(vec![Event::Local(Local::Do(action))]);
    }
    // Směs dostane model česky, a tam by se anglický zápor nebo odklad už nepoznal.
    if heard != said && english::is_risky(said) && !guard::is_question(said) {
        return Err("složitější povel"); // jen česky: důvod předání Claudovi
    }
    let mut verdict = router.decide(&heard, talk).await;
    if let Verdict::Special(kind) = &verdict {
        if let Some(done) = special(router, tools, &heard, kind.clone(), talk, events).await {
            return done;
        }
        verdict = router.decide_without_tools(&heard, talk).await;
    }
    if matches!(verdict, Verdict::Answer(_) | Verdict::Claude(UNSURE))
        && let Some(checked) = by_encyclopedia(router, tools, text).await
    {
        return match checked {
            Some((title, answer)) => {
                let mut events = vec![Event::FromWikipedia(title)];
                events.extend(markdown::pieces(&answer).into_iter().map(Event::Sentence));
                Ok(events)
            }
            None => Err("ve Wikipedii jsem to nenašla"), // jen česky: důvod předání Claudovi
        };
    }
    match verdict {
        Verdict::Act(local) if is_doable(&local, Arc::clone(tools)).await => {
            Ok(vec![Event::Local(local)])
        }
        Verdict::Act(local) => match meant(router, tools, local).await {
            Some(local) => Ok(vec![Event::Local(local)]),
            // „Chtěl bych tapetu s horami“ se modelu plete s názvem aplikace.
            None => {
                let kind = router.kind(&heard).await;
                let done = special(router, tools, &heard, kind, talk, events).await;
                done.unwrap_or(Err("aplikaci v nabídce Start nevidím")) // jen česky: důvod předání Claudovi
            }
        },
        Verdict::Answer(answer) => {
            let mut events = vec![Event::AnsweringLocally];
            events.extend(markdown::pieces(&answer).into_iter().map(Event::Sentence));
            Ok(events)
        }
        Verdict::Claude(why) => Err(why),
        Verdict::Special(_) => Err("nejasný povel"), // jen česky: důvod předání Claudovi
    }
}

/// Odpověď na otázku podle Wikipedie i s názvem článku. Vnější `None`: ověřovat není co nebo
/// to nejde, platí, co řekl model. Vnitřní: v článku odpověď není a z hlavy by byla nejistá.
pub(crate) async fn by_encyclopedia(
    router: &Router,
    tools: &Tools,
    text: &str,
) -> Option<Option<(String, String)>> {
    let store = tools.db.store();
    if !store.get().wikipedie
        || store.is_anonymous()
        || english::is_english(text)
        || !encyclopedia::is_factual(text)
    {
        return None;
    }
    let topic = router.article(text).await?;
    let page = match encyclopedia::find(&topic).await {
        Ok(page) => page,
        Err(e) => {
            crate::note!(
                "Ve Wikipedii teď nic neověřím: {e:#}";
                "I cannot check anything on Wikipedia now: {e:#}"
            );
            return None;
        }
    };
    let Some(mut page) = page else {
        return Some(None);
    };
    let mut answer = router.answer_from(&page, text).await;
    if answer == encyclopedia::Reading::Silent
        && let Ok(Some(other)) = encyclopedia::find_other(&topic, &page).await
    {
        answer = router.answer_from(&other, text).await;
        page = other;
    }
    let encyclopedia::Reading::Answer(answer) = answer else {
        return Some(None);
    };
    let title = &page.title;
    crate::note!("Ověřeno ve Wikipedii, článek {title}."; "Checked on Wikipedia, article {title}.");
    // Příště odpoví rovnou z paměti.
    if store.get().uceni
        && let Err(e) = tools.knowledge.learn(text, &answer)
    {
        crate::problem!("{e:#}");
    }
    Some(Some((page.title, answer)))
}

/// Po „ne, hrocha“ si zapamatuje, co Luna místo hrocha slyšela.
pub(super) fn learn_slip(tools: &Tools, talk: &Talk, text: &str, full: &str) {
    let Some((before, _)) = talk.history.last() else {
        return;
    };
    let store = tools.db.store();
    if !store.get().uceni || store.is_anonymous() || !misheard::is_correction(text) {
        return;
    }
    if let Some((heard, meant)) = misheard::slip(before, text, full) {
        crate::note!(
            "Přeslech „{heard}“ je {meant}, budu si to pamatovat.";
            "The mishearing “{heard}” is {meant}, I will remember that."
        );
        if let Err(e) = tools.learned.misheard((heard, meant)) {
            crate::problem!("{e:#}");
        }
    }
}

/// Povel se jménem, které pravidla neznají, ale něčemu se podobá. Čemu, vyřeší až provedení,
/// případně se zeptá.
async fn by_similar_name(tools: &Arc<Tools>, text: &str) -> Option<Action> {
    let (tools, text) = (Arc::clone(tools), text.to_string());
    let find = move || {
        let action = local::nearly(&text, &tools)?;
        (tools.resolve(&action) != Resolved::Nothing).then_some(action)
    };
    crate::reply::spawn_blocking(find).await.ok().flatten()
}

/// Umí tuhle akci i [`steps::work`]?
fn is_step(action: &Action) -> bool {
    matches!(
        action,
        Action::Click(_)
            | Action::Write { .. }
            | Action::PressKey(_)
            | Action::Tab(_)
            | Action::OpenUrl(_)
    )
}

/// Je ve větě o okně i povel, který kroky v okně neumějí?
fn is_mixed(parts: &[String], tools: &Tools) -> bool {
    parts.iter().any(|part| match local::find(part, tools) {
        Some(Local::Do(action)) => !is_step(&action),
        // „Přidej úkoly chleba a nájem“ je víc akcí naráz.
        Some(Local::All(actions)) => !actions.iter().all(is_step),
        _ => false,
    })
}

/// Je ve větě něco, co kroky v okně nesmějí ani zkusit? Místo pravého tlačítka, přetažení
/// a zkratky by klikly levým a soubor by v okně změnily bez otázky. Vložení nebo čísla by po
/// změně okna patřily jinému oknu.
async fn is_beyond_steps(parts: &[String], tools: &Arc<Tools>) -> bool {
    let (tools, parts) = (Arc::clone(tools), parts.to_vec());
    let find = move || {
        let parts = parts
            .iter()
            .flat_map(|p| local::both_apps(p, &tools).unwrap_or(vec![p.clone()]));
        let mut other_window = false;
        let mut actions: Vec<Action> = Vec::new();
        for part in parts {
            match local::find(&part, &tools) {
                Some(Local::Do(action)) => actions.push(action),
                Some(_) => {}
                None => match local::nearly(&part, &tools) {
                    // I aplikace, kterou Luna zná jen zdálky nebo vůbec.
                    Some(action) => actions.push(action),
                    // „Zmenši okno“ pravidla neumějí, okno po něm ale vepředu nezůstane.
                    None => other_window = true,
                },
            }
        }
        let has = |what: fn(&Action) -> bool| actions.iter().any(what);
        has(|a| {
            matches!(
                a,
                Action::RightClick(_) | Action::Drag { .. } | Action::Keys(_) | Action::File(_)
            )
        }) || (has(|a| matches!(a, Action::Shortcut(_) | Action::ShowNumbers))
            && (other_window || has(changes_window)))
    };
    // Když to nejde zjistit, kroky se radši nepustí.
    crate::reply::spawn_blocking(find).await.unwrap_or(true)
}

/// Bude po téhle akci vepředu jiné okno, nebo aspoň jinde?
fn changes_window(action: &Action) -> bool {
    opens_unnamed(action)
        || replaces_window(action)
        || matches!(
            action,
            Action::OpenApp(_)
                | Action::CloseApp(_)
                | Action::CloseAnd { .. }
                | Action::Window { .. }
                | Action::Screen(Screen::Desktop)
        )
}

/// Může po téhle akci okno vzniknout nebo zmizet jinak než otevřením a zavřením aplikace?
fn replaces_window(action: &Action) -> bool {
    matches!(
        action,
        Action::Terminal { .. }
            | Action::StopTerminal
            | Action::Uninstall(_)
            | Action::AnswerDialog(_)
            | Action::Power(_)
            | Action::Screen(Screen::Lock)
            | Action::Undo
            | Action::Keys(_)
    )
}

/// K odpovědi z kroků v okně přidá povely, které kroky udělat nemohly.
fn with_undone(mut done: Vec<Event>, parts: &[String], tools: &Tools) -> Vec<Event> {
    let undone: Vec<&str> = parts
        .iter()
        .filter(|part| match local::find(part, tools) {
            Some(Local::Do(action)) => !is_step(&action),
            other => other.is_some(),
        })
        .map(|part| part.trim_end_matches(['.', '!', '?']))
        .collect();
    if !undone.is_empty() {
        for event in &mut done {
            if let Event::Local(Local::Private { said, .. } | Local::Events { said, .. }) = event {
                *said = say!(
                    "{said} Neudělala jsem: {}.",
                    "{said} I did not do: {}.",
                    undone.join("; ")
                );
            }
        }
    }
    done
}

/// Smí `next` v téže větě následovat po `before`? Jediné místo, které to říká.
///
/// Pravidla pro okno se posuzují předem, kdy je vepředu ještě to staré. Po změně okna proto
/// smí jen to, na co se neptají v žádném okně. Čerstvě otevřené okno se navíc teprve načítá,
/// takže jde jen umístit nebo v něm po čekání stisknout zkratku.
pub(super) fn fits_after(before: &[Action], next: &Action) -> bool {
    let is_window = |a: &Action| matches!(a, Action::Window { .. });
    if !next.is_on_screen() && !is_window(next) {
        return true;
    }
    let has = |what: fn(&Action) -> bool| before.iter().any(what);
    // Co se otevře, platí do konce věty.
    if has(opens_unnamed) {
        return matches!(next, Action::Window { app: Some(_), .. });
    }
    // Okno, které vznikne nebo zmizí jinak, tu žádné pravidlo nemá.
    if has(replaces_window) {
        return false;
    }
    if matches!(next, Action::Shortcut(_)) {
        // Neptá se na nic a na okno se počká, stačí tedy vědět, které bude vepředu. To určuje
        // poslední otevření, přepnutí nebo zavření.
        let known = before.iter().rev().find_map(|a| match a {
            Action::CloseApp(_)
            | Action::CloseAnd { .. }
            | Action::Screen(Screen::Desktop)
            | Action::Window {
                place: Place::Minimized,
                ..
            } => Some(false),
            Action::OpenApp(_) | Action::Window { app: Some(_), .. } => Some(true),
            _ => None,
        });
        return known.unwrap_or(true);
    }
    if has(|a| matches!(a, Action::OpenApp(_))) {
        return is_window(next);
    }
    let mut touched = before.iter().filter(|a| {
        a.is_on_screen()
            || is_window(a)
            || matches!(
                a,
                Action::CloseApp(_) | Action::CloseAnd { .. } | Action::Screen(Screen::Desktop)
            )
    });
    match next {
        Action::Window { .. } | Action::Tab(_) | Action::ReadAloud => true,
        Action::PressKey(key) if *key != PageKey::Enter => true,
        Action::Write {
            field: None,
            submit: false,
            ..
        } => true,
        // Posunutím se okno nezmění, jen je v něm vidět něco jiného.
        Action::Click(_) => touched.all(|a| {
            matches!(
                a,
                Action::PressKey(PageKey::Down | PageKey::Up | PageKey::Top | PageKey::Bottom)
            )
        }),
        _ => touched.next().is_none(),
    }
}

/// Otevře stránku, složku nebo dokument? V jaké aplikaci, se předem neví.
fn opens_unnamed(action: &Action) -> bool {
    matches!(
        action,
        Action::OpenUrl(_) | Action::OpenFolder(_) | Action::OpenFile(_) | Action::WebSearch(_)
    )
}

/// Aplikace, o které akce mluví. Na ni ukazuje „ho“ v další části věty.
fn app_of(action: &Action) -> Option<&str> {
    match action {
        Action::OpenApp(app)
        | Action::CloseApp(app)
        | Action::CloseAnd { app, .. }
        | Action::Window { app: Some(app), .. }
        | Action::AppVolume { app, .. } => Some(app),
        _ => None,
    }
}

/// Víc povelů v jedné větě. Provede se všechno, nebo nic.
///
/// `mixed`: věta mluví o okně. Část, kterou neznají pravidla, pak model nehádá, udělají ji
/// kroky v okně.
pub(super) async fn all_parts(
    router: &Router,
    tools: &Arc<Tools>,
    parts: &[String],
    talk: &Talk,
    mixed: bool,
) -> Result<Vec<Event>, &'static str> {
    const MOST: usize = 5;
    const SEVERAL: &str = "víc úkolů najednou"; // jen česky: důvod předání Claudovi
    let parts: Vec<String> = parts
        .iter()
        .flat_map(|p| local::both_apps(p, tools).unwrap_or_else(|| vec![p.clone()]))
        .collect();
    if parts.len() > MOST {
        return Err(SEVERAL);
    }
    let mut actions: Vec<Action> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        // „Otevři stažené soubory a dej to doleva“ už nemluví o dřívější aplikaci.
        let mut latest = actions.iter().rev().take_while(|a| !opens_unnamed(a));
        let thing = latest.find_map(app_of);
        let said = part;
        let part = match i {
            0 => part.clone(),
            _ => local::with_thing(part, thing).ok_or(SEVERAL)?,
        };
        // „Přepni na spatyfaj a zavři ho“: ani „ho“ neznamená, že si je Luna aplikací jistá.
        let guess = thing.filter(|_| part != *said);
        let guess = guess.and_then(|app| Some((tools.heard_app(app)?, app)));
        let found = local::find(&part, tools);
        if let Some((heard, app)) = guess {
            tools.note_guess(&heard, app);
        }
        let similar = match found {
            Some(_) => None,
            None => by_similar_name(tools, &part).await,
        };
        let is_similar = similar.is_some();
        let mut local = match found.or(similar.map(Local::Do)) {
            Some(local) => local,
            None if mixed => return Err(SEVERAL),
            None => match router.decide(&part, talk).await {
                Verdict::Act(local) => local,
                _ => return Err(SEVERAL),
            },
        };
        if !is_similar && !is_doable(&local, Arc::clone(tools)).await {
            local = meant(router, tools, local)
                .await
                .ok_or("aplikaci v nabídce Start nevidím")?; // jen česky: důvod předání Claudovi
        }
        let Local::Do(action) = local else {
            return Err(SEVERAL);
        };
        // Povel a přeslech se z delší věty nemažou, mohla je myslet jinak.
        if matches!(action, Action::ForgetCommand(_) | Action::ForgetSlip(_)) {
            return Err(SEVERAL);
        }
        if !fits_after(&actions, &action) {
            return Err(SEVERAL);
        }
        if let Action::Click(Target::Named(_)) = &action {
            let (device, click) = (Arc::clone(tools), action.clone());
            let found = crate::reply::spawn_blocking(move || device.resolve(&click)).await;
            if matches!(found, Err(_) | Ok(Resolved::Nothing)) {
                return Err(SEVERAL);
            }
        }
        actions.push(action);
    }
    // Otázka i svolení platí jednomu souboru.
    let files = actions.iter().filter(|a| matches!(a, Action::File(_)));
    if files.count() > 1 {
        return Err(SEVERAL);
    }
    Ok(vec![Event::Local(Local::All(actions))])
}

/// Použije nástroj, který poznal model. `None`, když tu použít nejde.
async fn special(
    router: &Router,
    tools: &Arc<Tools>,
    text: &str,
    kind: Need,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> Option<Result<Vec<Event>, &'static str>> {
    let settings = tools.db.store().get();
    match kind {
        Need::Obrazek(what) if crate::drawing::is_on(&settings) => {
            let wish = crate::drawing::Wish {
                what,
                size: crate::drawing::size(text),
                again: false,
            };
            Some(draw(router, tools, wish, talk, events).await)
        }
        Need::Dokumenty(query) if crate::library::is_on(&settings) => {
            Some(in_documents(router, tools, &query, events).await)
        }
        Need::Prepis | Need::Vyklad => {
            let outcome = match kind {
                Need::Prepis => Outcome::Replace,
                _ => Outcome::Say,
            };
            let source = Source::Here;
            let job = Job { source, outcome };
            // V rozhovoru „to“ znamená poslední odpověď, ledaže má uživatel něco označené.
            let device = Arc::clone(tools);
            let found = crate::reply::spawn_blocking(move || device.selected(false)).await;
            let found = found.ok().and_then(Result::ok).flatten();
            (found.is_some() || talk.history.is_empty()).then_some(())?;
            Some(on_text(router, tools, text, job, found, events).await)
        }
        Need::Pohled => {
            Some(on_picture(router, tools, text, Some(sight::Source::Window), events).await)
        }
        Need::Okno => Some(steps::work(router, tools, text, events).await),
        // Bez dne to událost není, jen se o ní mluví. A s druhým dnem si ji vezme Claude.
        Need::Udalost => {
            let local = local::agenda::new_event(text, Now::local())?;
            let whole = matches!(local, Local::Do(_)) && !local::loses_a_part(text, &local);
            whole.then(|| Ok(vec![Event::Local(local)]))
        }
        Need::Kalendar => {
            let local = local::agenda::read_days(text, tools, Now::local())?;
            Some(Ok(vec![Event::Local(local)]))
        }
        Need::Posta => {
            let wish = crate::mail::meant(text);
            let _ = events.send(Event::Long(
                Chore::Mail,
                crate::reply::Text("Dívám se do pošty", "Looking into your mail"),
            ));
            let said = crate::mail::answer(tools, router, &wish).await?;
            Some(Ok(vec![about_mail(said)]))
        }
        _ => None,
    }
}

/// Obsah pošty zůstává mezi Lunou a uživatelem.
/// `content`: je ve větě něco z pošty? Věta jen od programu se čte řečí rozhovoru.
fn about_mail((said, content): (String, bool)) -> Event {
    let note = "(přečetla jsem uživateli poštu)".into(); // jen česky: poznámka do záznamu
    Event::Local(Local::Private {
        said,
        note,
        content,
    })
}

async fn in_documents(
    router: &Router,
    tools: &Arc<Tools>,
    query: &str,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let _ = events.send(Event::Long(
        Chore::Documents,
        crate::reply::Text("Hledám v dokumentech", "Searching the documents"),
    ));
    let said = match crate::library::answer(&tools.db, router, query).await {
        Ok(said) => said,
        Err(e) => say!(
            "Hledat v dokumentech teď nejde: {e:#}.",
            "I cannot search the documents now: {e:#}."
        ),
    };
    let note = "(odpověděla jsem z dokumentů v počítači)".into(); // jen česky: poznámka do záznamu
    Ok(vec![Event::Local(Local::Private {
        said,
        note,
        content: true,
    })])
}

/// Nakreslí obrázek, uloží ho do stažených souborů a otevře.
async fn draw(
    router: &Router,
    tools: &Arc<Tools>,
    wish: crate::drawing::Wish,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let say = |text: &str| Ok(vec![Event::Local(Local::Say(text.into()))]);
    if !crate::drawing::is_on(&tools.db.store().get()) {
        return say(&say!(
            "Na kreslení nemám model, cestu k němu doplníte v nastavení.",
            "I have no drawing model, add the path to it in settings."
        ));
    }
    let progress = Progress::default();
    let begun = |what: &str| {
        let label = say!("Kreslím obrázek: {what}", "Drawing a picture: {what}");
        let _ = events.send(Event::Drawing(label, progress.clone()));
    };
    let last = tools.drawn.lock().unwrap().clone();
    let (prompt, size) = match last {
        Some(last) if wish.again => {
            begun(&last.prompt.czech);
            (last.prompt, last.size)
        }
        _ if wish.what.is_empty() => {
            return say(&say!("Co mám nakreslit?", "What should I draw?"));
        }
        _ => {
            begun(&wish.what);
            let prompt = router
                .picture_prompt(&wish.what, &talk.history, &tools.learned.slips())
                .await;
            begun(&prompt.czech);
            // Uživatel hned uslyší, jestli mu Luna rozuměla.
            let sentence = say!(
                "Kreslím obrázek: {}.",
                "Drawing a picture: {}.",
                prompt.czech
            );
            let _ = events.send(Event::Program(sentence));
            (prompt, wish.size)
        }
    };
    let mut drawn = Drawn {
        prompt,
        size,
        picture: None,
    };
    *tools.drawn.lock().unwrap() = Some(drawn.clone());
    *tools.figure.lock().unwrap() = None;
    let settings = tools.db.store().get();
    let main = drawn.prompt.main.clone();
    let mut english = drawn.prompt.english.clone();
    let mut fits = true;
    // Když je na obrázku něco jiného, dostane kreslení ještě jednu možnost.
    for attempt in 0..2 {
        let draw = crate::drawing::draw(router, &settings, &english, size, seed(), &progress);
        let picture = match draw.await {
            Ok(picture) => Arc::new(picture),
            Err(e) => {
                return say(&say!(
                    "Nakreslit to nejde: {e:#}.",
                    "I cannot draw it: {e:#}."
                ));
            }
        };
        drawn.picture = Some(Arc::clone(&picture));
        *tools.drawn.lock().unwrap() = Some(drawn.clone());
        if let Err(e) = show(
            tools,
            &drawn.prompt.czech,
            &picture,
            talk.shows_pictures,
            events,
        )
        .await
        {
            return say(&e);
        }
        progress.set(&say!(
            "kontroluji, jestli na něm je, co má",
            "checking that it shows what it should"
        ));
        let seen = crate::sight::data_url("image/png", &picture);
        fits = router.shows(&seen, &main).await != Some(false);
        if fits {
            break;
        }
        let missed = main.join(" / ");
        crate::note!("Na obrázku není {missed}."; "The picture does not show {missed}.");
        if attempt == 0 {
            english = format!("{}. {english}", main[0]);
            let sentence = say!(
                "Na obrázku není to, co na něm má být, kreslím ho znovu.",
                "The picture does not show what it should, I am drawing it again."
            );
            let _ = events.send(Event::Program(sentence));
        }
    }
    let what = &drawn.prompt.czech;
    say(&match fits {
        true if talk.shows_pictures => say!(
            "Hotovo, tady je obrázek „{what}“. V počítači je ve stažených souborech.",
            "Done, here is the picture “{what}”. On the computer it is in Downloads."
        ),
        true => say!(
            "Hotovo, obrázek „{what}“ máte otevřený a uložený ve stažených souborech.",
            "Done, the picture “{what}” is open and saved in Downloads."
        ),
        false => say!(
            "Obrázek „{what}“ je hotový, ale ani napodruhé na něm asi není to pravé. \
             Zkuste mi ho popsat jinak.",
            "The picture “{what}” is ready, but even the second try is probably not right. \
             Try describing it differently."
        ),
    })
}

fn seed() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |t| t.subsec_nanos() / 7)
}

/// Uloží obrázek do stažených a otevře ho. Chyba je věta pro uživatele.
async fn show(
    tools: &Arc<Tools>,
    what: &str,
    picture: &Arc<Vec<u8>>,
    on_phone: bool,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<(), String> {
    let (device, name) = (Arc::clone(tools), crate::drawing::name(what));
    let png = Arc::clone(picture);
    let saved = crate::reply::spawn_blocking(move || device.save(&name, &png));
    let saved = saved.await.unwrap_or_else(|e| Err(e.into()));
    let _ = events.send(Event::Picture {
        what: what.into(),
        png: Arc::clone(picture),
        path: saved.as_ref().ok().cloned(),
        about: String::new(),
    });
    let path = saved.map_err(|e| {
        say!(
            "Obrázek je hotový, ale uložit ho nejde: {e:#}.",
            "The picture is ready, but I cannot save it: {e:#}."
        )
    })?;
    // U počítače nikdo nesedí, obrázek je v telefonu.
    if on_phone {
        return Ok(());
    }
    let device = Arc::clone(tools);
    let opened = crate::reply::spawn_blocking(move || device.open_place(&path));
    opened.await.unwrap_or_else(|e| Err(e.into())).map_err(|e| {
        say!(
            "Obrázek je hotový, ale otevřít ho nejde: {e:#}.",
            "The picture is ready, but I cannot open it: {e:#}."
        )
    })
}

/// „Přidej mu brýle“, „ne, hrocha“: věta o posledním obrázku. `None`, když mluví o něčem jiném.
pub(super) async fn on_drawn(
    router: &Router,
    tools: &Arc<Tools>,
    text: &str,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> Option<Vec<Event>> {
    let last = tools.drawn.lock().unwrap().clone()?;
    let just_drawn = talk.pictured;
    let settings = tools.db.store().get();
    if !crate::drawing::may_change(text, just_drawn)
        || guard::is_small_talk(text)
        || !crate::drawing::is_on(&settings)
    {
        return None;
    }
    let change = router.change(&last.prompt, text).await?;
    let size = match crate::drawing::size(text) {
        (w, h) if w == h => last.size,
        size => size,
    };
    let understood = |czech: &str| {
        learn_slip(tools, talk, text, czech);
        let full = say!("Nakresli obrázek: {czech}", "Draw a picture: {czech}");
        let _ = events.send(Event::Understood(full));
    };
    let (order, before) = match (change, last.picture) {
        (Change::Edit(order), Some(before)) if crate::drawing::can_edit(&settings) => {
            (order, before)
        }
        // Bez hotové předlohy nebo bez modelu na úpravy zbývá nakreslit obrázek celý.
        (Change::Edit(Prompt { czech: what, .. }) | Change::Redraw(what), _) => {
            understood(&what);
            let wish = crate::drawing::Wish {
                what,
                size,
                again: false,
            };
            // Předchozí přání bylo špatně, k novému by jen mátlo.
            let alone = Talk {
                shows_pictures: talk.shows_pictures,
                ..Talk::default()
            };
            return draw(router, tools, wish, &alone, events).await.ok();
        }
    };
    understood(&order.czech);
    let progress = Progress::default();
    let label = say!(
        "Upravuji obrázek: {}",
        "Editing the picture: {}",
        order.czech
    );
    let _ = events.send(Event::Program(format!("{label}.")));
    let _ = events.send(Event::Drawing(label, progress.clone()));
    let say = |text: String| Some(vec![Event::Local(Local::Say(text))]);
    let edit = crate::drawing::edit(
        router,
        &settings,
        &before,
        &order.english,
        size,
        seed(),
        &progress,
    );
    let picture = match edit.await {
        Ok(picture) => Arc::new(picture),
        Err(e) => return say(say!("Upravit to nejde: {e:#}.", "I cannot edit it: {e:#}.")),
    };
    let change = order.english.replace("Keep everything else the same.", ""); // jen česky: příkaz pro model
    *tools.drawn.lock().unwrap() = Some(Drawn {
        prompt: Prompt {
            czech: order.czech.clone(),
            english: format!("{}. {}", last.prompt.english, change.trim()),
            main: last.prompt.main,
        },
        size,
        picture: Some(Arc::clone(&picture)),
    });
    match show(tools, &order.czech, &picture, talk.shows_pictures, events).await {
        Ok(()) if talk.shows_pictures => say(say!(
            "Hotovo, tady je upravený obrázek „{}“.",
            "Done, here is the edited picture “{}”.",
            order.czech
        )),
        Ok(()) => say(say!(
            "Hotovo, upravený obrázek „{}“ máte otevřený.",
            "Done, the edited picture “{}” is open.",
            order.czech
        )),
        Err(e) => say(e),
    }
}

/// Kód, o kterém otázka mluví.
async fn material(tools: &Arc<Tools>, asked: &str) -> anyhow::Result<Option<crate::dev::Material>> {
    let (device, question) = (Arc::clone(tools), asked.to_string());
    crate::reply::spawn_blocking(move || crate::dev::material(&device, &question)).await?
}

/// Odpověď od Claude Code na předplatném. Projekt si přečte sám, kód ze schránky dostane.
async fn by_claude_code(
    tools: &Arc<Tools>,
    asked: &str,
    code: Option<&crate::dev::Material>,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> anyhow::Result<Event> {
    let _ = events.send(Event::AskingClaudeCode);
    let written = |piece: &str| {
        let _ = events.send(Event::Written(piece.into()));
    };
    let shown = code.filter(|c| !c.in_project);
    let text = shown.map(|c| c.text.as_str());
    let settings = tools.db.store().get();
    let code_of = &tools.claude_code;
    let (answer, project) = code_of.ask(&settings, asked, text, talk, written).await?;
    Ok(Event::Developed {
        by_claude_code: true,
        said: crate::dev::aloud(&answer),
        text: answer,
        from: shown
            .map(|c| c.from.clone())
            .or(project)
            .or_else(|| talk.private.then(|| "předchozí odpověď".into())), // jen česky: poznámka do záznamu
    })
}

/// „Zeptej se Clauda, jak v Rustu…“ `None`: na programování to není, nebo se to nepovedlo.
pub(super) async fn for_claude_code(
    tools: &Arc<Tools>,
    asked: &str,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> Option<Event> {
    let on = crate::claude_code::ClaudeCode::is_on(&tools.db.store().get());
    if !on || !crate::dev::is_about(asked, &talk.coding) {
        return None;
    }
    let code = material(tools, asked).await.ok()?;
    let done = by_claude_code(tools, asked, code.as_ref(), talk, events).await;
    done.inspect_err(|e| crate::problem!("{e:#}")).ok()
}

/// Po [`normalize`] je z „locally“ „localli“.
fn wants_local(asked: &str) -> bool {
    let words = normalize(asked);
    words
        .iter()
        .any(|w| w.starts_with("mistn") || w == "localli")
        || words.windows(2).any(|w| w[0] == "local" && w[1] == "model")
}

/// Otázka z programování, případně i s kódem z projektu nebo ze schránky.
async fn develop(
    router: &Router,
    tools: &Arc<Tools>,
    asked: &str,
    talk: &Talk,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    // „Zeptej se místního modelu“ nebo „zkus to místně“ platí i se zapnutým Claude Code.
    let claude =
        crate::claude_code::ClaudeCode::is_on(&tools.db.store().get()) && !wants_local(asked);
    if !claude && !router.is_enabled() {
        return Err("místní model je vypnutý"); // jen česky: důvod předání Claudovi
    }
    let code = match material(tools, asked).await {
        Ok(code) => code,
        Err(e) => {
            return Ok(vec![Event::Local(Local::Say(say!(
                "Nejde to: {e:#}.",
                "That does not work: {e:#}."
            )))]);
        }
    };
    let mut missing = None;
    if claude {
        match by_claude_code(tools, asked, code.as_ref(), talk, events).await {
            Ok(done) => return Ok(vec![done]),
            Err(e) => {
                crate::problem!("{e:#}");
                missing = Some(format!("{e:#}"));
            }
        }
        if !router.is_enabled() {
            return Err("Claude Code neodpověděl"); // jen česky: důvod předání Claudovi
        }
    }
    // Promyšlená odpověď trvá půl minuty i déle.
    let _ = events.send(Event::Thinking);
    let written = |piece: &str| {
        let _ = events.send(Event::Written(piece.into()));
    };
    let text = code.as_ref().map(|c| format!("{}\n{}", c.from, c.text));
    let Some(answer) = router.develop(asked, text.as_deref(), talk, written).await else {
        return Err("místní model na vývoj neodpověděl"); // jen česky: důvod předání Claudovi
    };
    let said = crate::dev::aloud(&answer);
    Ok(vec![Event::Developed {
        by_claude_code: false,
        said,
        // Ať je jasné, proč neodpověděl lepší model.
        text: match missing {
            Some(why) => say!(
                "{answer}\n\n*Odpověděl místní model. {why}.*",
                "{answer}\n\n*The local model answered. {why}.*"
            ),
            None => answer,
        },
        // Odpověď navazující na kód uživatele z něj vychází taky.
        from: code
            .map(|c| c.from)
            .or_else(|| talk.private.then(|| "předchozí odpověď".into())), // jen česky: poznámka do záznamu
    }])
}

/// „Co vidíš?“, „co je na tom obrázku?“, bez `source` „co je v terminálu?“ Obsah počítač
/// neopustí, dokud stačí místní model.
pub(super) async fn on_picture(
    router: &Router,
    tools: &Arc<Tools>,
    asked: &str,
    source: Option<sight::Source>,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let answer = |said: String, note: &str| Ok(vec![private(said, note, false)]);
    let read_out = |said: String, note: &str| Ok(vec![private(said, note, true)]);
    if let Some(sight::Source::Monitors(which)) = source {
        return on_monitors(router, tools, asked, which, events).await;
    }
    let device = Arc::clone(tools);
    let is_file = matches!(source, Some(sight::Source::File(_)));
    let (picture, page) = match crate::reply::spawn_blocking(move || match source {
        Some(source) => device.picture(&source),
        None => Ok((None, device.terminal_text()?)),
    })
    .await
    {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => {
            return answer(
                say!("Nejde to: {e:#}.", "That does not work: {e:#}."),
                "obrázek se nepodařilo získat", // jen česky: poznámka do záznamu
            );
        }
        Err(_) => return Err("obrázek se nepodařilo získat"), // jen česky: důvod předání Claudovi
    };
    // Obrázek už je pořízený, okno se mezitím může změnit.
    let _ = events.send(Event::Long(
        Chore::Text,
        crate::reply::Text("Prohlížím si to", "Looking at it"),
    ));
    let question = sight::question(asked);
    let pictures: Vec<_> = picture.iter().map(sight::Picture::url).collect();
    // Okno svůj text řekne samo, sken ve schránce nebo v souboru ne.
    let page = if page.trim().is_empty() && !pictures.is_empty() && scan::wants_text(asked) {
        let read = scan::read(router, &pictures).await;
        if let Some(text) = &read
            && scan::is_verbatim(asked)
        {
            return read_out(text.clone(), "přečetla jsem text z obrázku"); // jen česky: poznámka do záznamu
        }
        read.unwrap_or_default().chars().take(9000).collect()
    } else {
        page
    };
    match router.see(&pictures, &page, &question).await {
        Some(said) => read_out(said, "řekla jsem, co je vidět na obrázku"), // jen česky: poznámka do záznamu
        // Soubory z disku Claude nedostává, schránku po svolení ano.
        None if is_file => answer(
            say!(
                "Obrázek jsem našla, ale nepoznám, co na něm je. Když ho zkopírujete do schránky, \
                 můžu ho ukázat Claudovi.",
                "I found the picture, but I cannot tell what is in it. If you copy it to the \
                 clipboard, I can show it to Claude."
            ),
            "obrázek jsem nepoznala", // jen česky: poznámka do záznamu
        ),
        None => Err("místní model to z obrázku nepoznal"), // jen česky: důvod předání Claudovi
    }
}

/// „Co se děje na počítači“: programy a stav hned, popis obrazovek od místního modelu potom.
/// Do záznamu jde jen poznámka.
pub(super) async fn on_doing(
    router: &Router,
    tools: &Arc<Tools>,
    asked: &str,
    luna: Option<String>,
    offer_screens: bool,
    events: &mpsc::UnboundedSender<Event>,
) -> anyhow::Result<()> {
    const UNSEEN: crate::reply::Text = crate::reply::Text(
        "Obrazovku teď popsat neumím.",
        "I cannot describe the screen now.",
    );
    let device = Arc::clone(tools);
    // Zátěž se měří dvěma vzorky, na vlákně rozhovoru by zdržela.
    let now = crate::reply::spawn_blocking(move || {
        let now = crate::doing::Now {
            luna,
            ..device.computer_now()
        };
        (now, device.screen_hidden())
    });
    let (now, hidden) = now.await?;
    let _ = events.send(Event::Told {
        shown: now.shown(),
        said: now.spoken(),
    });
    let seen = if hidden || !router.is_enabled() {
        None
    } else {
        monitors_said(router, tools, asked, sight::Which::All, true, events)
            .await
            .ok()
            .and_then(Result::ok)
    };
    let content = seen.is_some();
    let said = seen.unwrap_or_else(|| UNSEEN.now().into());
    let _ = events.send(private(
        said,
        "popsala jsem, co se děje na počítači", // jen česky: poznámka do záznamu
        content,
    ));
    if offer_screens && !hidden {
        let yes = vec![Action::SendScreens {
            which: sight::Which::All,
            halves: false,
        }];
        let offer = crate::tools::Offer {
            question: say!("Mám poslat i snímky?", "Should I send screenshots too?"),
            yes,
            unfinished: None,
        };
        let said = String::new();
        let _ = events.send(Event::Local(Local::Offer { said, offer }));
    }
    Ok(())
}

/// „Co je na druhé obrazovce?“ Každý monitor popíše místní model zvlášť.
async fn on_monitors(
    router: &Router,
    tools: &Arc<Tools>,
    asked: &str,
    which: sight::Which,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let seen = monitors_said(router, tools, asked, which, false, events).await?;
    let content = seen.is_ok();
    let (said, note) = match seen {
        Ok(said) => (said, "řekla jsem, co je vidět na obrazovkách"), // jen česky: poznámka do záznamu
        Err(refused) => refused,
    };
    Ok(vec![private(said, note, content)])
}

/// Popis monitorů, nebo proč žádný není a poznámka k tomu. `short`: z každého jen první věta.
async fn monitors_said(
    router: &Router,
    tools: &Arc<Tools>,
    asked: &str,
    which: sight::Which,
    short: bool,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Result<String, (String, &'static str)>, &'static str> {
    // Pátý a další monitor se vynechá.
    const MOST: usize = 4;
    let device = Arc::clone(tools);
    // Snímky vzniknou všechny hned, model s každým stráví chvíli.
    let taken = crate::reply::spawn_blocking(move || -> anyhow::Result<_> {
        let mut monitors = device.monitors()?;
        let more = monitors.len() > MOST && which == sight::Which::All;
        monitors.truncate(MOST);
        let picked = match which.pick(&monitors) {
            Ok(picked) => picked,
            Err(e) => return Ok(Err(e.to_string())),
        };
        let places = sight::places(&monitors);
        let views: Vec<_> = picked
            .into_iter()
            .map(|i| {
                let view = (!monitors[i].empty).then(|| device.monitor_view(&monitors[i]));
                (places[i], view)
            })
            .collect();
        Ok(Ok((views, more)))
    });
    let (views, more) = match taken.await {
        Ok(Ok(Ok(taken))) => taken,
        Ok(Ok(Err(said))) => return Ok(Err((said, "takovou obrazovku nemáte"))), // jen česky: poznámka do záznamu
        Ok(Err(e)) => {
            let said = say!("Nejde to: {e:#}.", "That does not work: {e:#}.");
            // jen česky: poznámka do záznamu
            return Ok(Err((said, "obrázek se nepodařilo získat"))); // jen česky: poznámka do záznamu
        }
        Err(_) => return Err("obrázek se nepodařilo získat"), // jen česky: důvod předání Claudovi
    };
    let _ = events.send(Event::Long(
        Chore::Text,
        crate::reply::Text("Prohlížím si to", "Looking at it"),
    ));
    let question = sight::question(asked);
    let (mut said, mut asked_model, mut seen) = (Vec::new(), false, false);
    for (place, view) in views {
        let on = on_screen(place);
        said.push(match view {
            None => say!("{on} je jen plocha.", "{on} there is only the desktop."),
            Some(Err(e)) => {
                crate::problem!("snímek monitoru: {e:#}"; "monitor screenshot: {e:#}");
                screens::cannot_capture(place)
            }
            Some(Ok((pictures, page))) => {
                asked_model = true;
                let pictures: Vec<_> = pictures.iter().map(sight::Picture::url).collect();
                match router.see(&pictures, &page, &question).await {
                    Some(mut answer) => {
                        seen = true;
                        if short {
                            answer = crate::doing::first_sentence(&answer).into();
                        }
                        match place {
                            "" => answer,
                            _ => format!("{on}: {answer}"),
                        }
                    }
                    None => say!("{on} nepoznám, co je.", "{on} I cannot tell what there is."),
                }
            }
        });
    }
    // Nepoznal nic: jako u jednoho snímku rozhodne ten, kdo se ptal.
    if asked_model && !seen {
        return Err("místní model to z obrázku nepoznal"); // jen česky: důvod předání Claudovi
    }
    if more {
        said.push(say!(
            "Víc než čtyři obrazovky nepopisuji.",
            "I do not describe more than four screens."
        ));
    }
    Ok(Ok(said.join("\n")))
}

/// „Přelož text ve schránce do angličtiny“, „přepiš to slušněji“. Co je označené v poli, do
/// kterého jde psát, se přepíše rovnou tam.
pub(super) async fn on_text(
    router: &Router,
    tools: &Arc<Tools>,
    order: &str,
    job: Job,
    found: Option<Selected>,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<Vec<Event>, &'static str> {
    let answer = |said: String, note: &str| Ok(vec![private(said, note, false)]);
    let read_out = |said: String, note: &str| Ok(vec![private(said, note, true)]);
    let device = Arc::clone(tools);
    let read = crate::reply::spawn_blocking(move || -> Result<(String, Option<Selected>)> {
        let found = match (found, job.source) {
            (Some(found), _) => Some(found),
            (None, Source::Clipboard) => None,
            // Schránka zbývá, i když program nic o označení neprozradí.
            (None, Source::Here) => device.selected(false).unwrap_or(None),
            (None, Source::Selection) => device.selected(false)?,
            (None, Source::Field) => Some(device.selected(true)?.ok_or_else(|| {
                anyhow::anyhow!(say!(
                    "text v poli nevidím, zkuste ho označit",
                    "I do not see the text in the field, try selecting it"
                ))
            })?),
        };
        Ok(match found {
            Some(found) => (found.text.clone(), Some(found)),
            None => (device.copied(job.source == Source::Selection)?, None),
        })
    });
    let (text, place) = match read.await {
        Ok(Ok((text, _))) if text.trim().is_empty() => {
            return answer(
                say!(
                    "Nic označeného nevidím a ve schránce žádný text není.",
                    "I see nothing selected and there is no text on the clipboard."
                ),
                "nebyl žádný text", // jen česky: poznámka do záznamu
            );
        }
        Ok(Ok(read)) => read,
        Ok(Err(e)) => {
            return answer(
                say!("Nejde to: {e:#}.", "That does not work: {e:#}."),
                "text se nepodařilo přečíst", // jen česky: poznámka do záznamu
            );
        }
        Err(_) => return Err("text se nepodařilo přečíst"), // jen česky: důvod předání Claudovi
    };
    // Claude čte jen schránku, a to po svolení.
    let hand_over = |why: &'static str| {
        if let Some(place) = &place {
            let _ = tools.copy(&place.text);
        }
        Err(why)
    };
    let length = text.chars().count();
    if job.outcome == Outcome::Read {
        let mut said: String = text.chars().take(job.limit()).collect();
        if length > job.limit() {
            said += &say!("… Dál už je to dlouhé.", "… The rest is long.");
        }
        return read_out(said, "přečetla jsem nahlas text"); // jen česky: poznámka do záznamu
    }
    if length > job.limit() {
        return hand_over("text ve schránce je na místní model dlouhý"); // jen česky: důvod předání Claudovi
    }
    let _ = events.send(Event::Long(
        Chore::Text,
        crate::reply::Text("Pracuji s textem", "Working with the text"),
    ));
    let translated = match crate::translating::target(order, &text) {
        Some(to) => router.translate(&text, to).await.unwrap_or_else(|e| {
            crate::problem!("překlad: {e:#}"; "translation: {e:#}");
            None
        }),
        None => None,
    };
    let done = match translated {
        Some(done) => Some(done),
        None if job.outcome == Outcome::Replace => router.rework(order, &text).await,
        // Odpověď se řekne nahlas, proto řečí rozhovoru.
        None => {
            let order = format!("{order}{}", crate::router::reply_order());
            router.rework(&order, &text).await
        }
    };
    let Some(done) = done else {
        return hand_over("místní model text nezpracoval"); // jen česky: důvod předání Claudovi
    };
    if job.outcome == Outcome::Say {
        return read_out(done, "řekla jsem, co je v textu"); // jen česky: poznámka do záznamu
    }
    let mut problem = None;
    if let Some(place) = place.filter(|p| p.editable) {
        // Mezery a konec řádku na krajích označení patří k okolnímu textu.
        let kept = place.text.trim();
        let start = place.text.find(kept).unwrap_or(0);
        let (before, after) = (&place.text[..start], &place.text[start + kept.len()..]);
        if done == kept {
            return answer(
                say!(
                    "Nic bych na tom neměnila.",
                    "I would not change anything there."
                ),
                "text jsem nechala, jak je", // jen česky: poznámka do záznamu
            );
        }
        let new = format!("{before}{done}{after}");
        let device = Arc::clone(tools);
        match crate::reply::spawn_blocking(move || device.replace(&place, &new)).await {
            Ok(Ok(())) => {
                return answer(
                    say!(
                        "Přepsala jsem to. Zpátky to vrátíte klávesami Ctrl a Z.",
                        "I rewrote it. Press Ctrl and Z to undo."
                    ),
                    "přepsala jsem označený text", // jen česky: poznámka do záznamu
                );
            }
            Ok(Err(e)) => problem = Some(format!("{e:#}")),
            Err(_) => return Err("text se nepodařilo přepsat"), // jen česky: důvod předání Claudovi
        }
    }
    let (device, copy) = (Arc::clone(tools), done.clone());
    match crate::reply::spawn_blocking(move || device.copy(&copy)).await {
        Ok(Ok(())) => {}
        _ => return Err("výsledek se nepodařilo dát do schránky"), // jen česky: důvod předání Claudovi
    }
    let short = problem.is_none() && done.chars().count() <= 150;
    let said = match problem {
        Some(problem) => say!(
            "Do okna jsem to nevložila, protože {problem}. Výsledek máte ve schránce.",
            "I did not insert it into the window because {problem}. The result is on the clipboard."
        ),
        None if short => say!(
            "{done} Máte to ve schránce.",
            "{done} It is on the clipboard."
        ),
        None => say!(
            "Hotovo, výsledek máte ve schránce.",
            "Done, the result is on the clipboard."
        ),
    };
    Ok(vec![private(said, "upravila jsem text ve schránce", short)]) // jen česky: poznámka do záznamu
}

/// Odpověď, ze které do záznamu a rozhovoru jde jen poznámka.
fn private(said: String, note: &str, content: bool) -> Event {
    Event::Local(Local::Private {
        said,
        note: format!("({note})"),
        content,
    })
}

/// Práce s textem, o kterou věta žádá. Uprostřed rozhovoru patří „přelož to“ k odpovědi,
/// ledaže má uživatel zrovna něco označeného.
async fn text_job(tools: &Arc<Tools>, text: &str, fresh: bool) -> Option<(Job, Option<Selected>)> {
    if let Some(job) = clipboard::job(text, fresh) {
        return Some((job, None));
    }
    let job = clipboard::job(text, true).filter(|j| j.outcome == Outcome::Replace)?;
    let device = Arc::clone(tools);
    let found = crate::reply::spawn_blocking(move || device.selected(false)).await;
    let found = found.ok()?.ok()??;
    found.editable.then_some((job, Some(found)))
}

/// „Když řeknu pracovní režim, otevři Outlook a ztlum zvuk“
pub(super) async fn teach(
    router: &Router,
    tools: &Arc<Tools>,
    talk: &Talk,
    phrase: String,
    rest: &str,
) -> Result<Vec<Event>, &'static str> {
    let say = |text: String| Ok(vec![Event::Local(Local::Say(text))]);
    if let Some(name) = learned::meaning(rest) {
        return match tools.find_app(&name) {
            Ok(app) if tools.learned.nickname(&phrase, &app.name).is_ok() => say(say!(
                "Dobře, „{phrase}“ je {}.",
                "Okay, “{phrase}” is {}.",
                app.name
            )),
            _ => say(say!(
                "Aplikaci „{name}“ v nabídce Start nevidím.",
                "I do not see the app “{name}” in the Start menu."
            )),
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
            _ => {
                return say(say!(
                    "Krok „{order}“ do povelu dát neumím.",
                    "I cannot put the step “{order}” into the command."
                ));
            }
        }
    }
    Ok(vec![Event::Local(Local::Teach { phrase, actions })])
}

/// Aplikaci, kterou nabídka Start nezná, zkusí pochopit Claude („fotošop“ je Photoshop).
pub(super) async fn is_doable(local: &Local, tools: Arc<Tools>) -> bool {
    let (name, close) = match local {
        Local::Do(Action::OpenApp(name)) => (name.clone(), false),
        Local::Do(Action::CloseApp(name) | Action::CloseAnd { app: name, .. }) => {
            (name.clone(), true)
        }
        Local::Do(Action::Window {
            app: Some(name), ..
        }) => (name.clone(), true),
        Local::Do(Action::Watch(Object::Program(name))) => (name.clone(), true),
        _ => return true,
    };
    let known = move || match close {
        true => tools.closable(&name).is_some(),
        false => tools.find_app(&name).is_ok(),
    };
    crate::reply::spawn_blocking(known).await.unwrap_or(false)
}

/// Tentýž povel s aplikací, kterou uživatel asi myslel. Přepis ji zkomolil, vybírá místní model.
async fn meant(router: &Router, tools: &Tools, mut local: Local) -> Option<Local> {
    let name = match &mut local {
        Local::Do(
            Action::OpenApp(name)
            | Action::CloseApp(name)
            | Action::CloseAnd { app: name, .. }
            | Action::Window {
                app: Some(name), ..
            },
        ) => name,
        _ => return None,
    };
    let app = router.which_app(name, &tools.app_names()).await?;
    tools.note_guess(name, &app);
    *name = app;
    Some(local)
}

/// „Na levé obrazovce“ z české strany od [`sight::places`].
fn on_screen(place: &str) -> String {
    match place {
        "" => say!("Na obrazovce", "On the screen"),
        "levá" => say!("Na levé obrazovce", "On the left screen"), // jen česky: jméno strany
        "pravá" => say!("Na pravé obrazovce", "On the right screen"), // jen česky: jméno strany
        "horní" => say!("Na horní obrazovce", "On the top screen"), // jen česky: jméno strany
        "dolní" => say!("Na dolní obrazovce", "On the bottom screen"), // jen česky: jméno strany
        _ => say!("Na prostřední obrazovce", "On the middle screen"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{habits, projects, tools::Volume, tools::tests::fake_tools, tracking};
    use std::{
        collections::HashSet,
        path::Path,
        sync::atomic::{AtomicUsize, Ordering},
    };

    /// Událost, kterou poznal model, nesmí uložit jen jeden ze dvou dnů.
    #[tokio::test]
    async fn model_event_does_not_keep_one_day_of_two() {
        let (tools, _) = fake_tools("udalost-dva-dny");
        let tools = Arc::new(tools);
        let router = Router::new(tools.db.store(), || false);
        let (events, _kept) = mpsc::unbounded_channel();
        let talk = Talk::default();
        let event =
            async |said: &str| special(&router, &tools, said, Need::Udalost, &talk, &events).await;
        for said in [
            "naplánuj schůzku s Petrem v pondělí a ve středu v devět",
            "schedule a meeting with Petr on Monday and Wednesday at nine",
        ] {
            assert!(event(said).await.is_none(), "{said}");
        }
        assert!(event("v úterý ve dvě mám schůzku").await.is_some());
    }

    #[tokio::test]
    async fn each_monitor_is_described_alone() {
        use crate::{
            router::tests::fake_model_with,
            sight::{Area, Monitor},
        };
        let (tools, fake) = fake_tools("monitory");
        let tools = Arc::new(tools);
        let store = tools.db.store();
        store
            .change(|s| s.mistni_model_obraz = "obraz.gguf".into())
            .unwrap();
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
        fake.9.lock().unwrap().monitors = vec![monitor(0, true), monitor(-1920, false)];
        let answers = vec![
            "Dopis.",
            "Graf.",
            "Jen dopis.",
            "Film.",
            "Chyba v kódu.",
            "Tabulka.",
        ];
        let router = Router::connected(store, fake_model_with(answers));
        let (events, _kept) = mpsc::unbounded_channel();
        let ask = async |asked: &str| {
            let source = crate::sight::wanted(asked);
            let done = on_picture(&router, &tools, asked, source, &events).await;
            // Všechno zůstává soukromé nebo je to jen věta, ke Claudovi nejde nic.
            match done.as_deref() {
                Ok([Event::Local(Local::Private { said, .. })]) => said.clone(),
                _ => panic!("{asked}: místo soukromé odpovědi přišlo něco jiného"),
            }
        };
        let shots = || {
            let mut log = fake.0.lock().unwrap();
            let shots: Vec<String> = log.drain(..).filter(|l| l.starts_with("shot")).collect();
            shots
        };
        let said = ask("co je na obou monitorech").await;
        assert_eq!(said, "Na pravé obrazovce: Dopis.\nNa levé obrazovce: Graf.");
        let taken = shots();
        assert_eq!(taken.len(), 2, "{taken:?}");
        assert!(taken[0].contains("left: 0,"), "{taken:?}");

        fake.9.lock().unwrap().monitors[1].empty = true;
        let said = ask("co se děje na obrazovkách").await;
        assert_eq!(
            said,
            "Na pravé obrazovce: Jen dopis.\nNa levé obrazovce je jen plocha."
        );
        assert_eq!(shots().len(), 1);

        fake.9.lock().unwrap().monitors[1].empty = false;
        fake.9.lock().unwrap().hidden = vec![-1920];
        let said = ask("co se děje na obrazovkách").await;
        assert_eq!(
            said,
            "Na pravé obrazovce: Film.\nLevou obrazovku teď vyfotit nejde."
        );
        shots();

        // Terminál v popředí se nefotí, model dostane jen začerněný text.
        fake.9.lock().unwrap().hidden.clear();
        fake.1.lock().unwrap().app = "windowsterminal".into();
        let said = ask("co mám na pravém monitoru").await;
        assert_eq!(said, "Na pravé obrazovce: Chyba v kódu.");
        assert_eq!(shots(), Vec::<String>::new());
        fake.1.lock().unwrap().app.clear();

        let said = ask("co je na třetí obrazovce").await;
        assert_eq!(said, "Třetí obrazovku nemáte, připojené jsou 2.");

        // Pátý monitor se nefotí a řekne se to.
        let five = (0..5).map(|i| monitor(i * 1920, i == 0));
        let five = five.map(|m| Monitor { empty: true, ..m });
        fake.9.lock().unwrap().monitors = five.collect();
        let said = ask("co je na všech obrazovkách").await;
        assert_eq!(said.matches("je jen plocha").count(), 4);
        assert!(
            said.ends_with("\nVíc než čtyři obrazovky nepopisuji."),
            "{said}"
        );
    }

    /// Co s větou udělají pevná pravidla v pořadí `hear` a `decide`, nebo „-“.
    pub(crate) async fn rules_say(text: &str, tools: &Arc<Tools>) -> String {
        use crate::assistant::{aside, handover, screens};
        let now = crate::clock::Now::local();
        // Přechod rozhovoru se vyřídí dřív, než se na větu podívá `hear`.
        let heard = handover::wanted(text)
            .map(|p| format!("HANDOVER {p:?}"))
            .or_else(|| crate::numbers::said(text).map(|s| format!("NUMBER {s:?}")))
            .or_else(|| crate::drawing::wants_on_phone(text, false).then(|| "PHONE_PICTURE".into()))
            .or_else(|| screens::wanted(text).map(|w| format!("SCREENS {w:?}")))
            .or_else(|| screens::finer(text).then(|| "FINER".into()))
            .or_else(|| {
                let wish = crate::on_phone::clock(text, false, now);
                wish.map(|w| format!("PHONE_CLOCK {w:?}"))
            })
            .or_else(|| crate::on_phone::wanted(text, false).map(|o| format!("PHONE_OPEN {o:?}")))
            .or_else(|| aside::is_stop(text, Chore::Drawing, false).then(|| "STOP_DRAWING".into()))
            .or_else(|| aside::asks_about_work(text).map(|sure| format!("WORK {sure}")))
            .or_else(|| local::find(text, tools).map(|found| format!("{found:?}")));
        if let Some(heard) = heard {
            return heard;
        }
        let converted = crate::mixed::to_czech(text);
        let czech = converted.as_deref().unwrap_or(text);
        let terminal = match terminal::said(czech) {
            Some(said @ (Said::Look | Said::Prepare)) => Some(format!("TERMINAL {said:?}")),
            _ => None,
        };
        let decided = terminal
            .or_else(|| crate::db::is_recall(text).then(|| "RECALL".into()))
            .or_else(|| crate::mail::planning::wanted(czech, false).map(|p| format!("PLAN {p:?}")))
            .or_else(|| crate::mail::wanted(czech).map(|w| format!("MAIL {w:?}")))
            .or_else(|| sight::wanted(czech).map(|s| format!("SIGHT {s:?}")))
            .or_else(|| crate::library::wanted(czech).map(|q| format!("LIBRARY {q:?}")))
            .or_else(|| clipboard::job(czech, true).map(|j| format!("TEXTJOB {j:?}")))
            .or_else(|| learned::lesson(czech).map(|l| format!("TEACH {l:?}")))
            // Kreslení rozumí anglicky samo, proto dostane větu, jak zazněla. Diagram má stejně
            // jako v asistentovi přednost.
            .or_else(|| {
                let drawn = (!crate::diagram::wanted(czech)).then(|| crate::drawing::wanted(text));
                drawn.flatten().map(|w| format!("DRAW {w:?}"))
            });
        match decided {
            Some(decided) => decided,
            None => match split_say(text, tools).await {
                none if none == "-" => dictated(text).unwrap_or(none),
                split => split,
            },
        }
    }

    /// Povel k diktátu. Text, který by se jen napsal, povel není, konce řádků ano.
    fn dictated(text: &str) -> Option<String> {
        use crate::assistant::dictation::{Said, parse};
        match parse(text) {
            Said::Write(out) if out.is_empty() || !out.chars().all(|c| c == '\n') => None,
            said => Some(format!("DICTATION {said:?}")),
        }
    }

    /// Jen povel, víc povelů spojených „ + “, nebo „-“.
    async fn local_say(text: &str, tools: &Arc<Tools>) -> String {
        if let Some(found) = local::find(text, tools) {
            return format!("{found:?}");
        }
        split_say(text, tools).await
    }

    async fn split_say(text: &str, tools: &Arc<Tools>) -> String {
        // Víc povelů dělí `decide` až v českém znění.
        let czech = crate::mixed::to_czech(text);
        let text = czech.as_deref().unwrap_or(text);
        let Some(parts) = guard::split(text).or_else(|| local::both_apps(text, tools)) else {
            return "-".into();
        };
        let router = Router::new(tools.db.store(), || false);
        let done = all_parts(&router, tools, &parts, &Talk::default(), false).await;
        match done.as_deref() {
            Ok([Event::Local(Local::All(actions))]) => {
                let actions: Vec<String> = actions.iter().map(|a| format!("{a:?}")).collect();
                actions.join(" + ")
            }
            _ => "-".into(),
        }
    }

    /// Věty z prověrky povelů (`mereni/pravidla.tsv`) a co s nimi pravidla mají udělat.
    #[tokio::test]
    async fn rules_match_the_audit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |file: &str| {
            std::fs::read_to_string(root.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
        };
        let set = read("mereni/pravidla.tsv");
        let app = |name: &str| crate::apps::App {
            name: name.into(),
            id: name.into(),
        };
        let apps = ["Spotify", "Google Chrome", "Teams", "Word", "Excel"].map(app);
        let tools = crate::tools::tests::probe("proverka-povelu");
        crate::tools::tests::add_coming_dentist(&tools);
        let tools = Arc::new(Arc::into_inner(tools).unwrap().with_apps(apps.to_vec()));
        let mut sentences = HashSet::new();
        let mut wrong = Vec::new();
        for line in set.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut cells = line.split('\t');
            let text = cells.next().unwrap();
            // „pohled“ na konci je jen značka pro zkoušku pohledu na obrazovku.
            let wanted: Vec<&str> = cells.filter(|c| *c != "pohled").collect();
            assert!(!wanted.is_empty(), "{text}: chybí očekávání");
            sentences.insert(text);
            let said = local_say(text, &tools).await;
            let fits = |w: &&str| match *w {
                "-" => said == "-",
                "vic" => said.contains(" + ") || said.starts_with("All(["),
                _ => said.contains(*w),
            };
            if !wanted.iter().all(fits) {
                wrong.push(format!("{text}\t{wanted:?}\t{said}"));
            }
        }
        // Žádná vážná ani střední chyba z prověrky v sadě nechybí.
        let audit = read("docs/relay/specs/2026-12-27-proverka-povelu.md");
        let serious = audit.split("## HIGH").nth(1).unwrap();
        let serious = serious.split("## Part A").next().unwrap();
        for row in serious.lines().filter(|l| l.starts_with("| ")) {
            let text = row.split(" | ").nth(1).unwrap_or_default();
            // „(also …)“ a „(round 2)“ jsou poznámky ve sloupci s příčinou, ne ve větě.
            if text != "sentence" && !sentences.contains(text) {
                wrong.push(format!("{text}\tchybí v sadě"));
            }
        }
        assert!(sentences.len() >= 556, "vět je jen {}", sentences.len());
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    }

    /// Otázka a výsledek, které na větu přijdou. Model ani obrazovky se neptají.
    fn answers(text: &str, tools: &Arc<Tools>) -> Vec<String> {
        let run = |action: Action| -> Vec<String> {
            let (actions, guesses) = match tools.settle(vec![action], Vec::new()) {
                Ok(settled) => settled,
                Err(choice) => return vec![choice.question()],
            };
            let mut said = Vec::new();
            for (at, action) in actions.iter().enumerate() {
                if guesses.iter().any(|(guessed, _)| *guessed == at) {
                    said.extend(action.guess_question());
                }
                if let Action::Batch(batch) = action {
                    said.extend(batch.ask.clone());
                }
                // Jako doopravdy: nejdřív otázka, ta u souboru i připraví jeho změnu.
                match tools.permitted(action, false).0 {
                    crate::policy::Rule::Allow => {}
                    crate::policy::Rule::Ask(question) | crate::policy::Rule::Firm(question) => {
                        said.push(question)
                    }
                }
                said.push(tools.run(action).unwrap_or_else(|e| format!("{e:#}")));
            }
            said
        };
        match local::find(text, tools) {
            Some(Local::Say(said)) => vec![said],
            Some(Local::Private { said, .. } | Local::Events { said, .. }) => vec![said],
            Some(Local::AskWhen { question, .. }) => vec![question.into()],
            Some(Local::Form { form, question, .. }) => {
                let names = form.fields.into_iter().map(|f| f.name);
                [question.into(), form.title]
                    .into_iter()
                    .chain(names)
                    .collect()
            }
            Some(Local::Offer { said, offer }) => vec![said, offer.question],
            Some(Local::Do(action)) => run(action),
            Some(Local::All(actions)) => actions.into_iter().flat_map(run).collect(),
            Some(Local::Routine(crate::routines::Request::CancelAll)) => {
                run(Action::CancelRoutines)
            }
            Some(Local::Routine(crate::routines::Request::Speak)) => {
                vec![tools.routines.spoken(crate::clock::Now::local())]
            }
            _ => Vec::new(),
        }
    }

    /// Anglické věty, na které přišla česká otázka nebo výsledek. Řádky jsou anglická věta
    /// a její obsah ze sady dvojic.
    pub(crate) fn english_answers(rows: &[(String, String)]) -> Vec<String> {
        const NAMES: &[&str] = &[
            "koupit mléko",
            "zalít kytky",
            "zavolat účetní",
            "zavolat účetní do pátku",
            "vzít léky",
            "zavolat mámě",
            "vynést koš",
            "účetní",
            "Zubař",
            "zubař",
            "číst",
            "běhat",
            "řekni počasí",
            "otevři Teams",
            // Co stojí v okně, na webu a mezi aplikacemi.
            "Přihlásit",
            "Obrázek",
            "Koš",
            "Nový soubor",
            "vánočka",
            "Stará hra",
            // Klávesa „S“ vypadá jako česká předložka.
            "Ctrl+Shift+S",
            "Porada",
            "Schůzka s Petrem",
            "žárovky",
            "poradu",
            "Dům",
            "tužka",
            // Soubory zkušebního počítače a jejich složka.
            "faktura březen",
            "faktura",
            "Účty",
            // Názvy, které vzniknou ze slov věty.
            "New website do konce března",
            "Nový web",
            "schůzku s Petr",
            "budíček",
        ];
        // Kdo má dnes svátek, je jméno a mění se s datem.
        let name_day = crate::reply::within(crate::reply::Lang::En, || {
            crate::day::name_day(crate::clock::Now::local())
        });
        let mut names = NAMES.to_vec();
        names.extend(name_day.as_deref());
        let mut wrong = Vec::new();
        for (english, content) in rows {
            if ["model", "pohled", "vývoj"].contains(&content.as_str()) {
                continue;
            }
            // Jméno podle věty: zkoušky běží souběžně a adresář souborů nesmí být společný.
            // I počítadlo: tutéž větu zkouší víc testů najednou.
            static CALL: AtomicUsize = AtomicUsize::new(0);
            let call = CALL.fetch_add(1, Ordering::Relaxed);
            let name = english.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
            let name = format!("{name}-{call}");
            let (tools, fake) = crate::tools::tests::probe_with_fake(&format!("odpovedi-{name}"));
            crate::tools::tests::add_coming_dentist(&tools);
            let files = [
                "stazene/faktura.pdf",
                "stazene/invoice.pdf",
                "dokumenty/Účty/smlouva.pdf",
            ];
            let _trial = crate::tools::tests::give_files(&fake, &name, &files);
            // Bez Bluetooth by se na jeho vypnutí neptala.
            fake.9.lock().unwrap().bluetooth = Some(true);
            let said = crate::reply::within(crate::reply::Lang::En, || answers(english, &tools));
            if said
                .iter()
                .any(|s| crate::reply::tests::czech_left(s, &names))
            {
                wrong.push(format!("{english}\n  {said:?}"));
            }
        }
        wrong
    }

    #[tokio::test]
    async fn permission_is_shared_between_languages() {
        use crate::{
            consent::{self, Scope, Wish},
            reply::{Lang, within},
        };

        let tools = audit_tools("povoleni-obe-reci");
        let close = Action::CloseApp("Spotify".into());
        let scope = || Scope::of(&close, Some("Spotify"), false);
        let said = "I agree and don't ask again";
        assert!(consent::is_consent(said) && consent::is_lasting(said));
        within(Lang::En, || {
            tools.grants.allow(&[scope()], true);
            assert_eq!(
                tools.grants.answer(&Wish::Ask),
                "Without asking, I may now: close apps."
            );
        });
        within(Lang::Cs, || {
            assert_eq!(
                tools.grants.answer(&Wish::Ask),
                "Bez ptaní teď smím: zavírat aplikace."
            );
            let rule = crate::policy::Rule::Ask("Mám ukončit Spotify?".into());
            assert_eq!(tools.pass(rule, scope()).0, crate::policy::Rule::Allow);
        });
    }

    /// Řádky sady dvojic, jejichž anglická věta stojí v prověrce na řádcích `wanted`.
    fn audit_rows(wanted: &[std::ops::RangeInclusive<usize>]) -> Vec<(String, String)> {
        let root = env!("CARGO_MANIFEST_DIR");
        let read = |path: &str| std::fs::read_to_string(format!("{root}/{path}")).unwrap();
        let audit = read("docs/relay/specs/2026-12-27-proverka-anglictiny.md");
        let wanted: Vec<&str> = audit
            .lines()
            .enumerate()
            .filter(|(at, _)| wanted.iter().any(|lines| lines.contains(&(at + 1))))
            .filter_map(|(_, line)| line.split('|').nth(4))
            .map(|english| english.trim().trim_start_matches('>'))
            .collect();
        let pairs = read("mereni/dvojice.tsv");
        pairs
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let mut cells = line.split('\t').skip(1);
                let english = cells.next()?;
                let content = cells.next().unwrap_or_default();
                wanted
                    .contains(&english)
                    .then(|| (english.into(), content.into()))
            })
            .collect()
    }

    #[test]
    fn actions_answer_in_english() {
        let mut rows = audit_rows(&[13..=28, 89..=116]);
        // Odpovídají podle živého počítače: názvy programů a písmena disků (třeba „Z“)
        // by zkouška četla jako češtinu.
        let live = ["what's running", "how much disk space do I have"];
        rows.retain(|(english, _)| !live.contains(&english.as_str()));
        assert!(rows.len() > 20, "{}", rows.len());
        let wrong = english_answers(&rows);
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));

        // Kontrola výše hlídá jen češtinu. Tady otázky a výsledky opravdu zazní.
        let (tools, fake) = crate::tools::tests::probe_with_fake("soubory-anglicky");
        let files = ["stazene/faktura.pdf", "dokumenty/smlouva.pdf"];
        let _trial = crate::tools::tests::give_files(&fake, "soubory-anglicky", &files);
        let said =
            |text: &str| crate::reply::within(crate::reply::Lang::En, || answers(text, &tools));
        assert_eq!(
            said("rename the file faktura to faktura březen"),
            [
                "Should I rename faktura.pdf from the folder Downloads to faktura březen.pdf?",
                "I renamed faktura.pdf from the Downloads folder to faktura březen.pdf.",
            ]
        );
        assert_eq!(
            said("move the file faktura březen to documents"),
            [
                "Should I move faktura březen.pdf from the folder Downloads to the folder Documents?",
                "I moved faktura březen.pdf from the Downloads folder to the Documents folder.",
            ]
        );
        assert_eq!(
            said("delete the file faktura březen"),
            [
                "Should I move faktura březen.pdf from the folder Documents to the Recycle Bin?",
                "I moved faktura březen.pdf from the Documents folder to the Recycle Bin.",
            ]
        );
        assert_eq!(
            said("shut down the computer")[0],
            "Careful, I will shut down the computer. Save your unsaved work first. Shall I continue?"
        );
    }

    #[test]
    fn computer_answers_in_english() {
        let mut rows = audit_rows(std::slice::from_ref(&(7..=122)));
        // Odpovídají podle živého počítače, viz `actions_answer_in_english`.
        let live = ["what's running", "how much disk space do I have"];
        rows.retain(|(english, _)| !live.contains(&english.as_str()));
        assert!(rows.len() > 40, "{}", rows.len());
        let wrong = english_answers(&rows);
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn lists_answer_in_english() {
        let rows = audit_rows(&[123..=193, 212..=222, 229..=231]);
        assert!(rows.len() > 50, "{}", rows.len());
        let wrong = english_answers(&rows);
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));

        let tools = audit_tools("vsechny-pripominky-anglicky");
        let said = crate::reply::within(crate::reply::Lang::En, || {
            answers("delete all reminders", &tools)
        });
        assert_eq!(
            said[0],
            "Careful, I will delete all reminders, 4 in total. Really?"
        );

        let tools = audit_tools("ukol-anglicky");
        let said = crate::reply::within(crate::reply::Lang::En, || {
            answers("add a task buy milk", &tools)
        });
        assert_eq!(said, ["Task added: buy milk."]);
    }

    /// Sada `mereni/dvojice.tsv` má všechny věty prověrky; „a / b“ v ní jsou dvě.
    #[test]
    fn every_audited_pair_is_kept() {
        let root = env!("CARGO_MANIFEST_DIR");
        let read = |path: &str| std::fs::read_to_string(format!("{root}/{path}")).unwrap();
        let audit = read("docs/relay/specs/2026-12-27-proverka-anglictiny.md");
        let pairs = read("mereni/dvojice.tsv");
        let kept: Vec<&str> = pairs
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split('\t').nth(1))
            .collect();
        // Řádky 7 až 272; pod nimi jsou odpovědi na otázky.
        let rows: Vec<&str> = audit.lines().skip(6).take(266).collect();
        assert_eq!(rows.len(), 266);
        let missing: Vec<&str> = rows
            .iter()
            .flat_map(|row| row.split('|').nth(4).expect(row).split(" / "))
            .map(|english| english.trim().trim_start_matches('>'))
            .filter(|english| !kept.contains(english))
            .collect();
        assert!(missing.is_empty(), "{}", missing.join("\n"));
    }

    #[test]
    fn the_local_model_is_asked_for_in_english() {
        for said in [
            "try it locally and add a test",
            "try it locally in Python",
            "ask the local model",
            "zkus to místně",
        ] {
            assert!(super::wants_local(said), "{said}");
        }
        assert!(!super::wants_local("why does the local variable change"));
    }

    /// Sada `mereni/dvojice.tsv`: anglická věta udělá totéž co česká.
    #[tokio::test]
    async fn pairs_do_the_same() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/mereni/dvojice.tsv");
        let set = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        // Bez nainstalovaných aplikací by věty o nich neporovnaly nic.
        let app = |name: &str| crate::apps::App {
            name: name.into(),
            id: name.into(),
        };
        let apps = ["Spotify", "Google Chrome", "Teams", "Word", "Excel"].map(app);
        let tools = Arc::into_inner(audit_tools("dvojice")).unwrap();
        let tools = Arc::new(tools.with_apps(apps.to_vec()));
        let mut wrong = Vec::new();
        for line in set.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let cells: Vec<&str> = line.split('\t').collect();
            let (czech, english, content) = (
                cells[0],
                cells[1],
                cells.get(2).copied().unwrap_or_default(),
            );
            let wanted = unstamped(rules_say(czech, &tools).await);
            let mut said = unstamped(rules_say(english, &tools).await);
            // „Za hodinu“: mezi oběma větami mohla přeskočit sekunda.
            let after = unstamped(rules_say(czech, &tools).await);
            let fits = match content {
                "model" | "vývoj" => wanted == "-" && said == "-",
                _ => {
                    for pair in content.split(';') {
                        if let Some((from, to)) = pair.split_once('=') {
                            said = said.replace(from, to);
                        }
                    }
                    // „-“ na obou stranách by prošlo, i kdyby angličtině vzor chyběl.
                    wanted != "-" && (said == wanted || said == after)
                }
            };
            if !fits {
                wrong.push(format!("{czech}\t{english}\n  cz {wanted}\n  en {said}"));
            }
        }
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    }

    /// Věty nabízené na prázdné obrazovce dělají v obou jazycích totéž a odpoví se jejich řečí.
    #[tokio::test]
    async fn offered_sentences_work_in_english() {
        let tools = audit_tools("nabizene-vety");
        for crate::reply::Text(czech, english) in crate::gui::talk::EXAMPLES {
            let mut wanted = rules_say(czech, &tools).await;
            // Na práci se „jak je na tom“ ptá, jen když nějaká běží, jinak věta patří dál.
            if wanted == "WORK false" {
                wanted = format!("{:?}", local::find(czech, &tools).unwrap());
            }
            let said = rules_say(english, &tools).await;
            let said = said.replace("a hippo in winter", "hrocha v zimě");
            assert_eq!(said, wanted, "{english}");
            // „Co umíš?“ vyřizuje model, ostatní pevná pravidla.
            assert_eq!(wanted == "-", czech == "Co umíš?", "{czech}: {wanted}");
            assert_eq!(crate::reply::language(czech), Lang::Cs, "{czech}");
            assert_eq!(crate::reply::language(english), Lang::En, "{english}");
        }
        // Aplikace v telefonu nabízí vlastní věty, posílá je stejně.
        let offered = |xml: &str| -> Vec<(String, String)> {
            xml.lines()
                .filter_map(|line| line.trim().strip_prefix("<string name=\"napad_"))
                .map(|rest| rest.strip_suffix("</string>").unwrap())
                .map(|rest| rest.split_once("\">").unwrap())
                .map(|(name, text)| (name.into(), text.replace("\\'", "'")))
                .collect()
        };
        let czech = offered(include_str!(
            "../../android/app/src/main/res/values-cs/texty.xml"
        ));
        let english = offered(include_str!(
            "../../android/app/src/main/res/values/texty.xml"
        ));
        assert!(czech.len() > 10);
        let attached = [
            ("https://a.cz", "", false),
            ("Sejdeme se v pět.", "", false),
            ("", "a.pdf", false),
            ("", "a.zip", false),
            ("", "", true),
        ]
        .map(|(text, file, photo)| crate::attached::Attached {
            text: text.into(),
            files: (!file.is_empty())
                .then(|| crate::attached::file(file, "QQ==").unwrap())
                .into_iter()
                .collect(),
            photos: photo.then(|| vec![0xFF, 0xD8, 0xFF]).into_iter().collect(),
            ..Default::default()
        });
        assert_eq!(czech.len(), english.len());
        let mut wrong = Vec::new();
        for ((name, czech), (same, english)) in czech.iter().zip(&english) {
            assert_eq!(name, same);
            let wanted = rules_say(czech, &tools).await;
            let said = rules_say(english, &tools).await;
            if said != wanted {
                wrong.push(format!("{czech}: {wanted}\n{english}: {said}"));
            }
            // S přílohou rozhoduje o větě ona, a co s textem, poznává se až pak.
            let meant = |text: &str| {
                let wishes = attached.each_ref().map(|a| a.wish(text));
                let reads = crate::attached::reading(text, "Good evening, everyone.");
                format!("{wishes:?} {reads:?}")
            };
            if meant(english) != meant(czech) {
                let (cs, en) = (meant(czech), meant(english));
                wrong.push(format!("{czech}: {cs}\n{english}: {en}"));
            }
            assert_eq!(crate::reply::language(czech), Lang::Cs, "{czech}");
            assert_eq!(crate::reply::language(english), Lang::En, "{english}");
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    }

    /// Formulář nese pořadí a okamžik vzniku, ty se mezi dvěma větami liší.
    fn unstamped(said: String) -> String {
        let said = match said.split_once("Form { id: ") {
            Some((before, after)) => {
                let rest = after.split_once(", ").map_or("", |(_, rest)| rest);
                format!("{before}Form {{ {rest}")
            }
            None => said,
        };
        match said.split_once("created: Instant {") {
            Some((before, after)) => {
                let rest = after.split_once('}').map_or("", |(_, rest)| rest);
                format!("{before}created{rest}")
            }
            None => said,
        }
    }

    #[tokio::test]
    async fn this_is_not_a_task_name() {
        let tools = audit_tools("ukol-z-toho");
        for english in ["make a task from it", "make a task from that email"] {
            let said = rules_say(english, &tools).await;
            assert!(!said.contains("AddTask"), "{english}: {said}");
            // Hned po přečtení e-mailu udělá totéž co česká věta.
            let czech = crate::mixed::to_czech(english).unwrap_or_else(|| english.into());
            let wanted = crate::mail::planning::wanted("udělej z toho úkol", true);
            assert!(wanted.is_some());
            assert_eq!(
                crate::mail::planning::wanted(&czech, true),
                wanted,
                "{english}"
            );
        }
    }

    #[tokio::test]
    async fn english_content_is_not_a_mail_pronoun() {
        let tools = audit_tools("to-neni-zajmeno");
        let letter = crate::mail::Letter {
            uid: 1,
            from: "Petr".into(),
            address: "petr@example.com".into(),
            subject: "Smlouva".into(),
            sent: None,
        };
        tools.proton.remember(&letter, "Pošli mi prosím smlouvu.");
        let mut wrong = Vec::new();
        for said in [
            "add a task go to the bank",
            "add a task reply to Petr",
            "add to my calendar a visit to mum tomorrow",
        ] {
            let found = local::find(said, &tools);
            let own = matches!(
                &found,
                Some(local::Local::Do(Action::AddTask(_) | Action::Calendar(_)))
            );
            if !own || !is_for_model(&tools, said) {
                wrong.push(format!("{said}: {found:?}"));
            }
        }
        // Prosby o poštu dál čtou zprávu.
        for said in ["make a task from it", "put it in my calendar"] {
            let found = local::find(said, &tools);
            if found.is_some() || is_for_model(&tools, said) {
                wrong.push(format!("{said}: {found:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    fn audit_tools(name: &str) -> Arc<Tools> {
        let tools = crate::tools::tests::probe(name);
        crate::tools::tests::add_coming_dentist(&tools);
        tools
    }

    #[tokio::test]
    async fn selection_works_in_english() {
        let tools = audit_tools("vyber-anglicky");
        let mut wrong = Vec::new();
        for (english, czech) in [
            (
                "delete the first two reminders",
                "smaž první dvě připomínky",
            ),
            ("delete reminder number two", "smaž připomínku číslo dvě"),
            ("delete the last task", "smaž poslední úkol"),
            ("delete Monday's reminder", "smaž pondělní připomínku"),
            ("delete tomorrow's meetings", "smaž zítřejší schůzky"),
            (
                "delete the reminders koš and léky",
                "smaž připomínky koš a léky",
            ),
            (
                "delete all recurring reminders",
                "smaž všechny opakované připomínky",
            ),
            ("tick off mléko and kytky", "odškrtni mléko a kytky"),
            (
                "what are my reminders for tomorrow",
                "jaké mám připomínky na zítra",
            ),
            ("delete all reminders", "smaž všechny připomínky"),
            ("remove all reminders", "smaž všechny připomínky"),
            ("clear my reminders", "smaž všechny připomínky"),
            ("delete all my reminders", "smaž všechny připomínky"),
            ("remove all of my reminders", "smaž všechny připomínky"),
            ("cancel all my reminders", "zruš všechny připomínky"),
            ("clear all my reminders", "smaž všechny připomínky"),
        ] {
            let wanted = rules_say(czech, &tools).await;
            let said = rules_say(english, &tools).await;
            if said != wanted || wanted == "-" {
                wrong.push(format!("{english}\n  cz {wanted}\n  en {said}"));
            }
        }
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    }

    #[tokio::test]
    async fn meeting_with_petr_is_found() {
        let tools = audit_tools("schuzka-s-petrem");
        for text in [
            "přidej do kalendáře schůzku s Petrem zítra ve dvě",
            "add a meeting with Petr to my calendar tomorrow at three",
        ] {
            let Some(Local::Do(action)) = local::find(text, &tools) else {
                panic!("{text}");
            };
            tools.run(&action).unwrap();
        }
        let said = local::find("cancel the meeting with Petr", &tools);
        let Some(Local::Do(Action::Calendar(crate::agenda::Ask::Remove(query, None)))) = said
        else {
            panic!("{said:?}");
        };
        let found = tools.agenda.find(&query, Now::local());
        let names: Vec<&str> = found.iter().map(|i| i.title()).collect();
        for name in ["Schůzka s Petrem", "Meeting with Petr"] {
            assert!(names.contains(&name), "{query}: {names:?}");
        }
    }

    #[tokio::test]
    async fn three_wrong_ones_are_right() {
        let tools = audit_tools("tri-spatne");
        for (said, wanted) in [
            (
                "close the YouTube tab",
                Action::Tab(crate::tools::Tabs::Close(Some(crate::tools::Which::Named(
                    "YouTube".into(),
                )))),
            ),
            (
                "close the tab",
                Action::Tab(crate::tools::Tabs::Close(None)),
            ),
            (
                "close that tab",
                Action::Tab(crate::tools::Tabs::Close(None)),
            ),
            (
                "close the current tab",
                Action::Tab(crate::tools::Tabs::Close(None)),
            ),
            (
                "close the active tab",
                Action::Tab(crate::tools::Tabs::Close(None)),
            ),
            (
                "close this browser tab",
                Action::Tab(crate::tools::Tabs::Close(None)),
            ),
            (
                "close the browser tab",
                Action::Tab(crate::tools::Tabs::Close(None)),
            ),
            (
                "close the current browser tab",
                Action::Tab(crate::tools::Tabs::Close(None)),
            ),
            (
                "close that YouTube tab",
                Action::Tab(crate::tools::Tabs::Close(Some(crate::tools::Which::Named(
                    "YouTube".into(),
                )))),
            ),
            (
                "close that last tab",
                Action::Tab(crate::tools::Tabs::Close(Some(crate::tools::Which::Last))),
            ),
            (
                "click on Přihlásit",
                Action::Click(Target::Named("Přihlásit".into())),
            ),
        ] {
            assert_eq!(local::find(said, &tools), Some(Local::Do(wanted)), "{said}");
        }
        let wanted = rules_say("klikni na třetí výsledek", &tools).await;
        let said = rules_say("click on the third result", &tools).await;
        assert_eq!(said, wanted);
    }

    /// Stejná akce jako česky znamená i stejnou otázku a stejnou přísnost.
    #[tokio::test]
    async fn dangerous_ones_still_ask() {
        let tools = audit_tools("nebezpecne-anglicky");
        for (english, czech) in [
            ("delete history", "smaž historii"),
            ("forget learned commands", "zapomeň naučené povely"),
            ("put the invoice in the bin", "dej fakturu do koše"),
            ("turn off bluetooth", "vypni bluetooth"),
            ("restart the computer", "restartuj počítač"),
        ] {
            let wanted = rules_say(czech, &tools).await;
            assert_ne!(wanted, "-", "{czech}");
            let said = rules_say(english, &tools).await;
            assert_eq!(said.replace("invoice", "fakturu"), wanted, "{english}");
        }
        for text in ["shut up", "shut it down"] {
            let said = rules_say(text, &tools).await;
            assert!(!said.contains("Power"), "{text}: {said}");
        }
    }

    #[tokio::test]
    async fn postponing_works_in_english() {
        let tools = audit_tools("odklad-anglicky");
        for (english, czech) in [
            (
                "postpone the reminder koš to Tuesday at nine",
                "odlož připomínku koš na úterý v devět",
            ),
            (
                "postpone the routine počasí to tomorrow at ten",
                "odlož rutinu počasí na zítra v deset",
            ),
        ] {
            let wanted = rules_say(czech, &tools).await;
            assert_ne!(wanted, "-", "{czech}");
            assert_eq!(rules_say(english, &tools).await, wanted, "{english}");
        }
    }

    fn setup(name: &str) -> (Arc<Tools>, Router) {
        let (tools, _) = fake_tools(name);
        let app = |name: &str| crate::apps::App {
            name: name.into(),
            id: name.into(),
        };
        let tools = Arc::new(tools.with_apps(vec![app("Spotify"), app("Teams")]));
        // Model neběží, takže co by potřebovalo jeho odpověď, skončí chybou.
        let router = Router::new(tools.db.store(), || false);
        (tools, router)
    }

    #[tokio::test]
    async fn step_by_step_wish_goes_to_claude() {
        let (tools, router) = setup("po-krocich");
        let (events, _kept) = mpsc::unbounded_channel();
        for text in [
            "naplánuj a udělej úklid stažených",
            "udělej to postupně",
            "Najdi poslední fakturu od elektrárny, přejmenuj ji podle data a připrav mail účetní.",
        ] {
            let done = decide(&router, &tools, text, &Talk::default(), &events).await;
            assert_eq!(done.err(), Some("úkol na více kroků"), "{text}");
            assert!(!is_for_model(&tools, text), "{text}");
        }
        assert!(steps::is_for("klikni na Další a pak na Hotovo"));
        for text in [
            "klikni na Další a pak na Hotovo",
            "najdi mi dokument o reklamaci pračky",
            "najdi mi levné letenky do říma a porovnej je",
            "najdi na internetu recept na svíčkovou",
        ] {
            assert!(!crate::plan::is_wanted(text), "{text}");
        }
    }

    #[tokio::test]
    async fn both_commands_are_done() {
        let (tools, router) = setup("oba-povely");
        let task = |name: &str| Action::AddTask(name.into());
        let open = |name: &str| Action::OpenApp(name.into());
        let mute = || Action::Volume(Volume::Mute);
        let done = async |text: &str| {
            let parts = guard::split(text).unwrap_or_default();
            let done = all_parts(&router, &tools, &parts, &Talk::default(), false).await;
            match done.as_deref() {
                Ok([Event::Local(Local::All(actions))]) => actions.clone(),
                _ => panic!("{text}: {parts:?}"),
            }
        };
        for (text, wanted) in [
            (
                "přidej úkol koupit chleba a přidej úkol zavolat mámě",
                [task("koupit chleba"), task("zavolat mámě")],
            ),
            (
                "smaž úkol mléko a zesil",
                [
                    Action::EditTask {
                        task: "mléko".into(),
                        change: "smazat".into(),
                    },
                    Action::Volume(Volume::Up),
                ],
            ),
            (
                "přidej úkol koupit mléko a otevři Spotify",
                [task("koupit mléko"), open("Spotify")],
            ),
            (
                "přidej návyk číst a ztlum zvuk",
                [Action::Habit(habits::Ask::New("číst".into())), mute()],
            ),
            (
                "založ projekt Dům a otevři Spotify",
                [
                    Action::Project(projects::Ask::New("Dům".into())),
                    open("Spotify"),
                ],
            ),
            (
                "začni měřit čas na web a otevři Teams",
                [
                    Action::Time(tracking::Ask::Start("web".into())),
                    open("Teams"),
                ],
            ),
        ] {
            assert_eq!(done(text).await, wanted, "{text}");
        }
        // Čas závisí na dnešku, proto jen to ostatní.
        let two = async |text: &str| -> [Action; 2] { done(text).await.try_into().unwrap() };
        let [event, second] = two("přidej do kalendáře zítra v devět poradu a otevři Teams").await;
        assert!(
            format!("{event:?}").contains("nazev: \"Porada\""),
            "{event:?}"
        );
        assert_eq!(second, open("Teams"));
        let [gone, second] = two("zruš schůzku s Petrem a otevři Teams").await;
        let removes = r#"Calendar(Remove("schůzku s Petrem", None))"#;
        assert_eq!(format!("{gone:?}"), removes);
        assert_eq!(second, open("Teams"));
        let [alarm, second] = two("nastav budík na sedm a vypni bluetooth").await;
        assert!(matches!(&alarm, Action::Remind { text, .. } if text == "budíček"));
        assert_eq!(
            Some(Local::Do(second)),
            local::find("vypni bluetooth", &tools)
        );
        let [reminder, second] = two("připomeň mi zítra v osm mléko a ztlum zvuk").await;
        assert!(matches!(&reminder, Action::Remind { text, .. } if text == "mléko"));
        assert_eq!(second, mute());
    }

    #[tokio::test]
    async fn unknown_second_command_stops_both() {
        let (tools, router) = setup("neznamy-druhy-povel");
        let text = "přidej úkol koupit mléko a vyluxuj obývák";
        assert_eq!(by_rules(text, &tools), None);
        let (events, _shown) = mpsc::unbounded_channel();
        let done = decide(&router, &tools, text, &Talk::default(), &events).await;
        assert!(done.is_err(), "větu má dostat celou Claude");
        assert_eq!(tools.tasks.count(), 0);
    }
}
