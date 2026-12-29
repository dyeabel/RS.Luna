//! Graf a diagram na přání: odkud vzít čísla, ukázat obrázek a dál ho upravovat.

use std::time::SystemTime;

use super::*;
use crate::attached::Attached;
use crate::chart::{
    self, Chart, Figure, Kind as Graph, Series, Shown, Source, Wish,
    data::{Cell, Table, said_values},
    is_other_kind,
};
use crate::diagram::{self, Diagram};
use crate::tracking::Range;

/// Co z grafu cizích čísel zůstane v rozhovoru.
const NOTE: crate::reply::Text = crate::reply::Text("(ukázala jsem graf)", "(I showed a chart)");
const NO_CHART: crate::reply::Text = crate::reply::Text(
    "Žádný graf tu teď nemám.",
    "I have no chart here right now.",
);
const NO_DATA: crate::reply::Text = crate::reply::Text(
    "Zatím k tomu nemám žádná data.",
    "I have no data for that yet.",
);
const NO_TABLE: crate::reply::Text = crate::reply::Text(
    "V popředí nevidím tabulku, kterou bych mohla přečíst.",
    "I do not see a table in the foreground that I could read.",
);
const HOW_TO_SAY: crate::reply::Text = crate::reply::Text(
    "Kolik je čeho? Řekněte mi třeba „graf: leden 5, únor 7“.",
    "How much of what? Tell me for example “chart: January 5, February 7”.",
);
const DAY: i64 = 86400;
const DAYS: i64 = 30;
const FILES: [&str; 6] = ["xlsx", "xlsm", "xls", "ods", "csv", "tsv"];

/// Byla poslední odpověď v rozhovoru o grafu?
pub(super) fn just_shown(tools: &Tools, talk: &Talk) -> bool {
    let shown = tools.figure.lock().unwrap();
    talk.history.last().is_some_and(|(_, answer)| {
        // Před ohlášením mohl Claude ještě něco říct.
        let said = |s: &Shown| {
            answer
                .trim_end()
                .ends_with(crate::markdown::plain(&s.said).trim())
        };
        answer == NOTE.0 || answer == NOTE.1 || shown.as_ref().is_some_and(said)
    })
}

fn copies(words: &[String]) -> bool {
    const COPY: [&str; 3] = ["kopiruj", "zkopiruj", "skopiruj"];
    words.iter().any(|w| COPY.iter().any(|s| w.starts_with(s)))
        || chart::led_by(words, &chart::CLIPBOARD, &["do"])
}

fn names_graph(words: &[String]) -> bool {
    words.iter().any(|w| w.starts_with("graf") && w.len() < 7)
}

/// „Do grafu“, „do toho grafu“: hodnota patří do grafu, který už je.
fn into_graph(words: &[String]) -> bool {
    chart::led_by(words, &["graf"], &["do"])
}

/// Věta, která může být úprava nebo kopie něčeho ukázaného.
fn is_order(text: &str, words: &[String]) -> bool {
    !text.trim_end().ends_with('?')
        && words.len() <= 25
        && !is_other_kind(words)
        && crate::learned::lesson(text).is_none()
}

fn has_chart(tools: &Tools) -> bool {
    let shown = tools.figure.lock().unwrap();
    matches!(shown.as_ref().map(|s| &s.figure), Some(Figure::Chart(_)))
}

fn diagram_shown(tools: &Tools) -> Option<Diagram> {
    match tools.figure.lock().unwrap().as_ref()?.figure {
        Figure::Diagram(ref diagram) => Some(diagram.clone()),
        Figure::Chart(_) => None,
    }
}

/// Otočí nebo zkopíruje věta poslední diagram? To Claude nepotřebuje.
pub(super) fn changes_diagram(tools: &Tools, text: &str, talk: &Talk) -> bool {
    let words = normalize(text);
    let turns = words
        .iter()
        .any(|w| w.starts_with("visku") || w.starts_with("sirku"));
    diagram_shown(tools).is_some()
        && is_order(text, &words)
        && (turns || copies(&words))
        && (words.iter().any(|w| diagram::names(w))
            || words.iter().any(|w| w == "to") && just_shown(tools, talk))
}

/// Má Claude k větě popsat diagram? Jediné místo, které to rozhoduje.
pub(super) fn wants_diagram(tools: &Tools, text: &str, talk: &Talk) -> bool {
    let change = || {
        diagram_shown(tools)
            .is_some_and(|last| diagram::may_change(text, &last, just_shown(tools, talk)))
    };
    !changes_diagram(tools, text, talk) && (diagram::wanted(text) || change())
}

/// Upravuje nebo kopíruje věta poslední graf?
pub(super) fn changes_chart(tools: &Tools, text: &str, talk: &Talk) -> bool {
    const CHANGE: [&str; 13] = [
        "zmen", "uprav", "prepni", "predelej", "udelej", "dej", "pridej", "dopln", "otoc",
        "prehod", "odeber", "odstran", "smaz",
    ];
    let words = normalize(text);
    let changes = words
        .iter()
        .any(|w| CHANGE.iter().any(|s| w.starts_with(s)));
    if !has_chart(tools) || !is_order(text, &words) || !(changes || copies(&words)) {
        return false;
    }
    let to_it = words.iter().any(|w| ["tam", "to"].contains(&w.as_str()))
        || words.windows(2).any(|w| {
            matches!(
                (w[0].as_str(), w[1].as_str()),
                ("z", "toho") | ("k", "tomu")
            )
        })
        || chart::kind_in(&words).is_some();
    names_graph(&words) || to_it && just_shown(tools, talk)
}

/// „Zkopíruj ten graf“, když žádný není.
fn misses_chart(tools: &Tools, text: &str) -> bool {
    let words = normalize(text);
    !has_chart(tools) && is_order(text, &words) && names_graph(&words) && copies(&words)
}

/// Patří věta grafu? Pak ji nesmí vzít naučený povel, pravidla ani kreslení.
pub(super) fn takes(tools: &Tools, text: &str, talk: &Talk) -> bool {
    chart::wanted(text).is_some()
        || changes_chart(tools, text, talk)
        || changes_diagram(tools, text, talk)
        || misses_chart(tools, text)
}

fn say(text: impl Into<String>) -> Vec<Event> {
    vec![Event::Local(Local::Say(text.into()))]
}

/// Ohlásí výsledek. Co vychází z cizích čísel, do záznamu nejde.
fn told(said: String, private: bool) -> Event {
    Event::Local(match private {
        true => Local::Private {
            said,
            note: NOTE.now().into(),
            content: false,
        },
        false => Local::Say(said),
    })
}

/// Nakreslí obrázek, uloží ho do stažených a ukáže v rozhovoru. Vrací větu, kterou ho
/// ohlásit, chyba je věta pro uživatele. `said`: co k němu dodat.
pub(crate) fn put(
    tools: &Arc<Tools>,
    figure: Figure,
    title: &str,
    about: String,
    said: String,
    private: bool,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<String, String> {
    // Nadpis z cizích čísel je jejich obsah, do záznamu ani do jména souboru nesmí.
    let title = if private { "graf" } else { title };
    let (png, kind) = match &figure {
        Figure::Chart(chart) => (chart.draw(), crate::reply::Text("Graf", "Chart").now()),
        Figure::Diagram(diagram) => (diagram.draw(), "Diagram"),
    };
    let png = match png {
        Ok(png) => Arc::new(png),
        Err(e) => {
            return Err(crate::say!(
                "{kind} nakreslit nejde: {e:#}.",
                "{kind} cannot be drawn: {e:#}."
            ));
        }
    };
    let saved = tools.save(&crate::drawing::name(title), &png);
    let said = match &saved {
        Ok(_) => said,
        Err(e) => crate::say!(
            "{said} Uložit ho ale nejde: {e:#}.",
            "{said} But it cannot be saved: {e:#}."
        ),
    };
    let _ = events.send(Event::Picture {
        what: title.into(),
        png: Arc::clone(&png),
        path: saved.ok(),
        about,
    });
    // Platí vždycky jen poslední obrázek.
    *tools.drawn.lock().unwrap() = None;
    *tools.figure.lock().unwrap() = Some(Shown {
        figure,
        png,
        said: said.clone(),
        private,
    });
    Ok(said)
}

/// [`put`] i s ohlášením.
fn present(
    tools: &Arc<Tools>,
    figure: Figure,
    title: &str,
    about: String,
    said: String,
    private: bool,
    events: &mpsc::UnboundedSender<Event>,
) -> Vec<Event> {
    match put(tools, figure, title, about, said, private, events) {
        Ok(said) => vec![told(said, private)],
        Err(e) => say(e),
    }
}

/// Ukáže diagram. Vrací větu k ohlášení.
pub(crate) fn put_diagram(
    tools: &Arc<Tools>,
    diagram: Diagram,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<String, String> {
    let title = match diagram.title.is_empty() {
        true => "diagram".to_string(),
        false => diagram.title.clone(),
    };
    let (about, said) = (diagram.described(), diagram.spoken());
    let figure = Figure::Diagram(diagram);
    put(tools, figure, &title, about, said, false, events)
}

/// Otočení nebo kopie posledního diagramu.
fn turn_diagram(
    tools: &Arc<Tools>,
    text: &str,
    events: &mpsc::UnboundedSender<Event>,
) -> Option<Vec<Event>> {
    let shown = tools.figure.lock().unwrap().clone()?;
    let Figure::Diagram(mut diagram) = shown.figure else {
        return None;
    };
    let words = normalize(text);
    let has = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    if copies(&words) {
        // „Jako text“ je Mermaid, jinak obrázek.
        let (done, said) = match has(&["text", "mermaid", "kod"]) {
            true => (
                tools.copy(&diagram.mermaid()),
                crate::reply::Text(
                    "Diagram je ve schránce jako Mermaid.",
                    "The diagram is in the clipboard as Mermaid.",
                )
                .now(),
            ),
            false => (
                tools.copy_picture(&shown.png),
                crate::reply::Text(
                    "Diagram je ve schránce.",
                    "The diagram is in the clipboard.",
                )
                .now(),
            ),
        };
        return Some(say(match done {
            Ok(()) => said.into(),
            Err(e) => crate::say!(
                "Do schránky to nejde: {e:#}.",
                "It cannot be copied to the clipboard: {e:#}."
            ),
        }));
    }
    diagram.wide = has(&["sirku"]);
    Some(match put_diagram(tools, diagram, events) {
        Ok(said) => vec![told(said, false)],
        Err(e) => say(e),
    })
}

/// Zkontroluje meze grafu a ukáže ho.
fn show(
    tools: &Arc<Tools>,
    chart: Chart,
    tail: Option<String>,
    private: bool,
    events: &mpsc::UnboundedSender<Event>,
) -> Vec<Event> {
    let (chart, note) = match chart.checked() {
        Ok(checked) => checked,
        Err(e) => return say(e.to_string()),
    };
    let mut said: Vec<String> = note.into_iter().collect();
    said.push(chart.spoken());
    said.extend(tail);
    let title = match chart.title.is_empty() {
        true => "graf".to_string(),
        false => chart.title.clone(),
    };
    let about = chart.described();
    let said = said.join(" ");
    present(
        tools,
        Figure::Chart(chart),
        &title,
        about,
        said,
        private,
        events,
    )
}

/// Vyřídí větu o grafu. `None`, když žádná taková není.
pub(super) async fn on_figure(
    tools: &Arc<Tools>,
    text: &str,
    talk: &Talk,
    attached: Option<&Attached>,
    events: &mpsc::UnboundedSender<Event>,
) -> Option<Vec<Event>> {
    // Na dřív poslanou přílohu se věta jen odkazuje, poslední obrázek jde dál upravovat.
    let fresh = attached.is_some_and(|a| !a.remembered);
    if !fresh && changes_diagram(tools, text, talk) {
        let (tools, text, events) = (Arc::clone(tools), text.to_string(), events.clone());
        let done = crate::reply::spawn_blocking(move || turn_diagram(&tools, &text, &events));
        return done.await.unwrap_or_else(|e| Some(say(failed(e))));
    }
    // „Udělej z toho koláč“ bez přílohy je úprava, stejně jako jedna hodnota „do grafu“.
    // Z přílohy bez tabulky kreslit není z čeho, „co je na grafu z roku 2024“ se ptá na ni.
    let wish = chart::wanted(text)
        .filter(|w| match w.source {
            Source::Attached => attached.is_some_and(has_table),
            Source::OpenFile | Source::Named(_) => attached.is_none_or(has_table),
            Source::Said => attached.is_none_or(has_table) || said_values(text).len() > 1,
            _ => true,
        })
        // „Do grafu“ se hodnoty přidávají, s čerstvou přílohou jen jedna.
        .filter(|w| {
            w.source != Source::Said
                || said_values(text).is_empty()
                || fresh && said_values(text).len() > 1
                || !into_graph(&normalize(text))
                || !changes_chart(tools, text, talk)
        })
        .or_else(|| {
            // S přiloženou tabulkou stačí povel ke grafu, odkud vzít čísla, je jasné.
            table_file(attached?)?;
            let source = Source::Attached;
            chart::ordered(text).map(|kind| Wish { source, kind })
        });
    let Some(wish) = wish else {
        if misses_chart(tools, text) {
            return Some(say(NO_CHART.now()));
        }
        // S přílohou věta mluví o ní, poslední graf nechá být.
        if fresh || !changes_chart(tools, text, talk) {
            return None;
        }
        let (tools, text, events) = (Arc::clone(tools), text.to_string(), events.clone());
        let done = crate::reply::spawn_blocking(move || change(&tools, &text, &events));
        return done.await.unwrap_or_else(|e| Some(say(failed(e))));
    };
    let gathered = {
        let (tools, text, wish) = (Arc::clone(tools), text.to_string(), wish.clone());
        let attached = attached.cloned();
        crate::reply::spawn_blocking(move || gather(&tools, &wish, &text, attached.as_ref()))
    };
    let (mut chart, tail, private) = match gathered.await {
        Ok(Ok(Data::Ready(chart, private))) => (chart, None, private),
        Ok(Ok(Data::Table(table, tail))) => match from_table(tools, text, &table).await {
            Ok(chart) => (chart, tail, true),
            Err(e) => return Some(say(e)),
        },
        Ok(Err(e)) => return Some(say(e)),
        Err(e) => return Some(say(failed(e))),
    };
    if let Some(kind) = wish.kind {
        chart.kind = kind;
    }
    let (tools, events) = (Arc::clone(tools), events.clone());
    let done = crate::reply::spawn_blocking(move || show(&tools, chart, tail, private, &events));
    Some(done.await.unwrap_or_else(|e| say(failed(e))))
}

fn failed(e: tokio::task::JoinError) -> String {
    crate::problem!("graf: {e}"; "chart: {e}");
    crate::reply::Text(
        "Graf se nepodařilo nakreslit.",
        "I could not draw the chart.",
    )
    .now()
    .into()
}

/// Úprava nebo kopie posledního grafu.
fn change(
    tools: &Arc<Tools>,
    text: &str,
    events: &mpsc::UnboundedSender<Event>,
) -> Option<Vec<Event>> {
    let shown = tools.figure.lock().unwrap().clone()?;
    let words = normalize(text);
    if copies(&words) {
        return Some(say(match tools.copy_picture(&shown.png) {
            Ok(()) => crate::reply::Text("Graf je ve schránce.", "The chart is in the clipboard.")
                .now()
                .into(),
            Err(e) => crate::say!(
                "Do schránky to nejde: {e:#}.",
                "It cannot be copied to the clipboard: {e:#}."
            ),
        }));
    }
    let Figure::Chart(mut chart) = shown.figure else {
        return None;
    };
    let has = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    let mut changed = false;
    if let Some(kind) = chart::kind_in(&words) {
        chart.kind = kind;
        changed = true;
    }
    if has(&["visku", "sirku"]) {
        chart.tall = has(&["visku"]);
        changed = true;
    }
    if has(&["pridej", "dopln"]) || into_graph(&words) {
        for (label, value) in said_values(text) {
            add(&mut chart, label, value);
            changed = true;
        }
    }
    changed.then(|| show(tools, chart, None, shown.private, events))
}

/// Přidá hodnotu do první řady, stejný popisek sečte.
fn add(chart: &mut Chart, label: String, value: f64) {
    let same = |l: &String| normalize(l) == normalize(&label);
    let at = chart.labels.iter().position(same).unwrap_or_else(|| {
        chart.labels.push(label);
        chart.series.iter_mut().for_each(|s| s.values.push(None));
        chart.labels.len() - 1
    });
    if let Some(series) = chart.series.first_mut() {
        *series.values[at].get_or_insert(0.0) += value;
    }
}

enum Data {
    /// Graf a jestli jsou čísla z něčího textu.
    Ready(Chart, bool),
    /// Tabulka, ze které se teprve vybírá, a co k jejímu původu dodat.
    Table(Table, Option<String>),
}

/// Sežene čísla. Chyba je věta pro uživatele.
fn gather(
    tools: &Tools,
    wish: &Wish,
    text: &str,
    attached: Option<&Attached>,
) -> Result<Data, String> {
    let said = said_values(text);
    let own = |chart: Option<Chart>| {
        chart
            .map(|c| Data::Ready(c, false))
            .ok_or_else(|| NO_DATA.now().to_string())
    };
    match (&wish.source, attached) {
        // S přiloženou tabulkou jde o její čísla, i když věta zní jako o vlastních.
        (Source::Spending | Source::Habits | Source::Time | Source::Tasks, Some(attached))
            if has_table(attached) =>
        {
            sent(attached)
        }
        (Source::Named(name), Some(attached))
            if attached.remembered && names_another(tools, name, attached) =>
        {
            named_file(tools, name)
        }
        (Source::Spending, _) => own(spending(tools)),
        (Source::Habits, _) => own(habits(tools)),
        (Source::Time, _) => own(time(tools, text)),
        (Source::Tasks, _) => own(tasks(tools)),
        (Source::Clipboard, _) => {
            let copied = tools.copied(false).map_err(|e| format!("{e:#}."))?;
            let table = pasted_table(&copied).ok_or(
                crate::reply::Text(
                    "Ve schránce nevidím tabulku.",
                    "I do not see a table in the clipboard.",
                )
                .now(),
            )?;
            Ok(Data::Table(table, None))
        }
        (Source::Said, _) if said.len() > 1 => {
            let (labels, values) = said.into_iter().map(|(l, v)| (l, Some(v))).unzip();
            let chart = plain(Graph::Bars, "", "", labels, values);
            Ok(Data::Ready(chart, false))
        }
        (_, Some(attached)) => sent(attached),
        (Source::OpenFile, None) => open_file(tools),
        (Source::Named(name), None) => named_file(tools, name),
        (Source::Said | Source::Attached, None) => Err(HOW_TO_SAY.now().into()),
    }
}

/// Graf s jednou řadou.
fn plain(
    kind: Graph,
    title: &str,
    unit: &str,
    labels: Vec<String>,
    values: Vec<Option<f64>>,
) -> Chart {
    Chart {
        kind,
        title: title.into(),
        unit: unit.into(),
        labels,
        series: vec![Series {
            name: String::new(),
            values,
        }],
        tall: false,
    }
}

/// Graf z vlastních dat. `None`, když není co ukázat nebo jsou samé nuly.
fn counted(kind: Graph, title: &str, unit: &str, points: Vec<(String, f64)>) -> Option<Chart> {
    if points.iter().all(|p| p.1 == 0.0) {
        return None;
    }
    let (labels, values) = points.into_iter().map(|(l, v)| (l, Some(v))).unzip();
    Some(plain(kind, title, unit, labels, values))
}

fn spending(tools: &Tools) -> Option<Chart> {
    let days = tools.spending.get()?.days(DAYS, Now::local());
    let points = days.into_iter().map(|(key, dollars)| {
        let day = Now::parse(&format!("{key} 00:00"));
        let label = day.map_or(key, |d| format!("{}. {}.", d.day, d.month));
        (label, (dollars * 100.0).round() / 100.0)
    });
    let title = crate::reply::Text("Útrata za Claude po dnech", "Claude spending by day").now();
    counted(Graph::Lines, title, "$", points.collect())
}

fn today() -> i64 {
    Now::local().stamp().div_euclid(DAY)
}

fn habits(tools: &Tools) -> Option<Chart> {
    let month = today() - DAYS + 1..=today();
    let points = tools.habits.all().into_iter().map(|h| {
        let done = h.dny.iter().filter(|d| month.contains(*d)).count();
        (h.nazev, done as f64)
    });
    let title = crate::reply::Text(
        "Splněné dny návyků za 30 dnů",
        "Habit days done in the last 30 days",
    )
    .now();
    counted(
        Graph::Bars,
        title,
        crate::reply::Text("dnů", "days").now(),
        points.collect(),
    )
}

fn time(tools: &Tools, text: &str) -> Option<Chart> {
    let words = normalize(text);
    let has = |start: &str| words.iter().any(|w| w.starts_with(start));
    let range = if has("dnes") {
        Range::Dnes
    } else if has("mesic") {
        Range::Mesic
    } else {
        Range::Tyden
    };
    let now = Now::local();
    let totals = tools.tracking.totals(range.start(now), now).into_iter();
    let points = totals.map(|(what, seconds)| (what, (seconds as f64 / 36.0).round() / 100.0));
    let title = crate::say!(
        "Čas podle činnosti, {}",
        "Time by activity, {}",
        range.name().to_lowercase()
    );
    counted(Graph::Bars, &title, "h", points.collect())
}

fn tasks(tools: &Tools) -> Option<Chart> {
    let done = tools.tasks.done_list();
    let points = (today() - DAYS + 1..=today()).map(|day| {
        let at = Now::from_stamp(day * DAY);
        let count = done.iter().filter(|d| d.kdy.div_euclid(DAY) == day).count();
        (format!("{}. {}.", at.day, at.month), count as f64)
    });
    let title = crate::reply::Text("Splněné úkoly po dnech", "Tasks done by day").now();
    counted(Graph::Lines, title, "", points.collect())
}

fn read_file(path: &std::path::Path, tail: String) -> Result<Data, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let table = std::fs::read(path)
        .map_err(anyhow::Error::from)
        .and_then(|data| crate::document::cells(&name, &data));
    match table {
        Ok(table) => Ok(Data::Table(table, Some(tail))),
        Err(e) => Err(crate::say!(
            "Tabulku se nepodařilo přečíst: {e:#}.",
            "I could not read the table: {e:#}."
        )),
    }
}

/// Uživatelovy soubory s tabulkou, od nejnovějšího.
fn tables(tools: &Tools) -> Vec<crate::files::File> {
    let mut files = match tools.user_files() {
        Ok(files) => files,
        Err(_) => return Vec::new(),
    };
    files.retain(|f| {
        let end = f
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase());
        end.is_some_and(|end| FILES.contains(&end.as_str()))
    });
    files.sort_by_cached_key(|f| {
        let changed = f.path.metadata().and_then(|m| m.modified());
        std::cmp::Reverse(changed.unwrap_or(SystemTime::UNIX_EPOCH))
    });
    files
}

const SAVED: crate::reply::Text = crate::reply::Text(
    "Beru naposledy uloženou podobu.",
    "I am taking the last saved version.",
);

fn open_file(tools: &Tools) -> Result<Data, String> {
    let path = front_file(tools).ok_or(NO_TABLE.now())?;
    read_file(&path, SAVED.now().into())
}

/// Soubor, jehož jméno je v titulku okna vepředu.
fn front_file(tools: &Tools) -> Option<std::path::PathBuf> {
    let title = tools.front_title().unwrap_or_default().to_lowercase();
    let files = tables(tools);
    let lower = |part: Option<&std::ffi::OsStr>| {
        part.map(|p| p.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    // Celé jméno s příponou je jistější než jen jeho začátek.
    // „rozpocet.csv“ je i koncem „muj-rozpocet.csv“, platí delší jméno.
    let full = files
        .iter()
        .filter(|f| title.contains(&lower(f.path.file_name())))
        .min_by_key(|f| std::cmp::Reverse(lower(f.path.file_name()).len()));
    // I mezi začátky platí delší: „prodeje – kopie“ není „prodeje“.
    let stem = || {
        files
            .iter()
            .filter(|f| {
                let stem = lower(f.path.file_stem());
                let rest = title.strip_prefix(&stem);
                rest.is_some_and(|r| r.is_empty() || r.starts_with(" - ") || r.starts_with(" – "))
            })
            .min_by_key(|f| std::cmp::Reverse(lower(f.path.file_stem()).len()))
    };
    full.or_else(stem).map(|f| f.path.clone())
}

fn named_file(tools: &Tools, name: &str) -> Result<Data, String> {
    let files = tables(tools);
    if let Some(at) = crate::files::matching(&files, name).first() {
        return read_file(&files[*at].path, SAVED.now().into());
    }
    // Co nesedí na žádný soubor, bývá slovo z věty: platí otevřený a řekne se který.
    let path = front_file(tools).ok_or(
        crate::reply::Text(
            "Takovou tabulku jsem nenašla.",
            "I did not find such a table.",
        )
        .now(),
    )?;
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let which = crate::say!(
        "Beru otevřený soubor {file}, jeho naposledy uloženou podobu.",
        "I am taking the open file {file}, as last saved."
    );
    read_file(&path, which)
}

/// Jmenuje věta uživatelův soubor, a ne dřív poslanou přílohu?
fn names_another(tools: &Tools, name: &str, attached: &Attached) -> bool {
    let sent: Vec<_> = attached
        .files
        .iter()
        .map(|f| crate::files::File {
            path: f.name.clone().into(),
            place: String::new(),
        })
        .collect();
    crate::files::matching(&sent, name).is_empty()
        && !crate::files::matching(&tables(tools), name).is_empty()
}

/// Přiložený soubor s tabulkou.
fn table_file(attached: &Attached) -> Option<&crate::attached::File> {
    attached.files.iter().find(|f| {
        let end = f.name.rsplit('.').next().unwrap_or_default().to_lowercase();
        FILES.contains(&end.as_str())
    })
}

/// Text ze schránky nebo z telefonu rozdělený na sloupce. Desetinné čárky je nedělí.
fn pasted_table(text: &str) -> Option<Table> {
    let digit = |c: char| c.is_ascii_digit();
    let decimal = !text.contains(['\t', ';'])
        && text
            .match_indices(',')
            .all(|(at, _)| text[..at].ends_with(digit) && text[at + 1..].starts_with(digit));
    Table::from_text(text).filter(|_| !decimal)
}

/// Vložený text je tabulka jen s aspoň dvěma stejně širokými řádky a číslem, čárka ve větě nestačí.
fn text_table(text: &str) -> Option<Table> {
    let table = pasted_table(text)?;
    let head = (!table.head.is_empty()).then_some(table.head.len());
    let widths: Vec<usize> = head
        .into_iter()
        .chain(table.rows.iter().map(Vec::len))
        .collect();
    let width = table.columns();
    let even = widths.len() > 1 && width > 1 && widths.iter().all(|w| *w == width);
    (even && (0..width).any(|c| table.has_numbers(c))).then_some(table)
}

fn has_table(attached: &Attached) -> bool {
    table_file(attached).is_some() || text_table(&attached.text).is_some()
}

/// Tabulka z toho, co přišlo z telefonu.
fn sent(attached: &Attached) -> Result<Data, String> {
    let table = match table_file(attached) {
        Some(file) => crate::document::cells(&file.name, &file.data).ok(),
        None => text_table(&attached.text),
    };
    let table = table.ok_or(
        crate::reply::Text(
            "V tom, co jste poslal, nevidím tabulku.",
            "I do not see a table in what you sent.",
        )
        .now(),
    )?;
    Ok(Data::Table(table, None))
}

/// Sloupce vybere místní model, bez něj pevné pravidlo.
async fn from_table(tools: &Tools, asked: &str, table: &Table) -> Result<Chart, String> {
    let fallback = table.default_pick();
    let numbers = |row: &Vec<Cell>| row.iter().any(|c| matches!(c, Cell::Number(_)));
    if !table.rows.iter().any(numbers) {
        return Err(crate::reply::Text(
            "V tabulce nejsou žádná čísla.",
            "There are no numbers in the table.",
        )
        .now()
        .into());
    }
    let pick = match tools.meaning.get() {
        Some(router) => router.chart(asked, table).await,
        None => None,
    };
    let pick = pick.or(fallback).ok_or(
        crate::reply::Text(
            "V tabulce nejsou žádná čísla.",
            "There are no numbers in the table.",
        )
        .now(),
    )?;
    table.chart(&pick).map_err(|e| e.to_string())
}
