//! Jednoduché povely, které se vyřídí hned na tomto počítači bez modelu.

pub mod agenda;
pub mod files;
mod planning;
pub mod settings;
pub mod window;

use std::sync::Arc;

use crate::terminal::Said;
use crate::{
    clock::Now,
    dialog, focus,
    form::{self, Field, Form},
    matcher::{is_courtesy, is_negated, normalize, says, says_whole},
    reminders::{self, Request},
    reply::Text,
    routines, say,
    settings::Style,
    tools::{
        Action, Item, Listing, MediaKey, Offer, PageKey, Place, Power, Resolved, Screen, Tabs,
        Target, Tools, Topic, Volume, Which,
    },
    watch, when,
    wording::{self, Kind, Selection},
};

/// Co se z vyplněného formuláře udělá.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum About {
    Event,
    Reminder,
    Task,
}

/// Za tuhle větu se připojí odpověď na „Jaký úkol mám přidat?“.
pub const ADD_TASK: &str = "přidej úkol"; // jen česky: věta se čte znovu jako povel
/// Totéž, když už zaznělo, že je důležitý.
pub const ADD_IMPORTANT_TASK: &str = "přidej důležitý úkol"; // jen česky: věta se čte znovu jako povel

impl Local {
    pub(crate) fn form(about: About, question: &'static str, sentence: String) -> Local {
        let field = |key: &str, name: Text, kind: form::Kind, required| Field {
            key: key.into(),
            name: name.now().into(),
            kind,
            required,
            value: None,
        };
        let text = form::Kind::Text;
        let (title, fields) = match about {
            About::Event => (
                Text("Nová událost", "New event"),
                vec![
                    field("nazev", Text("Název", "Title"), text.clone(), true),
                    field("kdy", Text("Kdy", "When"), form::Kind::When, true),
                    field("misto", Text("Místo", "Place"), text, false),
                    field(
                        "delka",
                        Text("Délka v minutách", "Length in minutes"),
                        form::Kind::Number,
                        false,
                    ),
                ],
            ),
            About::Reminder => (
                Text("Nová připomínka", "New reminder"),
                vec![
                    field("co", Text("Co", "What"), text, true),
                    field("kdy", Text("Kdy", "When"), form::Kind::When, true),
                ],
            ),
            About::Task => (
                Text("Nový úkol", "New task"),
                vec![
                    field("nazev", Text("Název", "Title"), text, true),
                    field("termin", Text("Termín", "Due"), form::Kind::When, false),
                    field(
                        "dulezity",
                        Text("Důležitý", "Important"),
                        form::Kind::YesNo,
                        false,
                    ),
                ],
            ),
        };
        Local::Form {
            form: Form::new(title.now(), fields).expect("pevná pole"), // jen česky: chyba programu
            about,
            question,
            sentence,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Local {
    /// Chybí dva a víc údajů. `question` a `sentence` jako v [`Local::AskWhen`], platí tam,
    /// kde formulář ukázat nejde.
    Form {
        form: Form,
        about: About,
        question: &'static str,
        sentence: String,
    },
    Say(String),
    /// „Co se děje na počítači“: programy hned, popis obrazovek potom.
    Doing,
    /// Obsah z uživatelova okna nebo schránky. Řekne se, ale do záznamu a rozhovoru jde
    /// jen poznámka, jinak by se s další otázkou dostal ke Claudovi.
    Private {
        said: String,
        note: String,
        /// Celé je to cizí text nebo text modelu, který Luna jen předčítá: hlas si řeč pozná
        /// z něj. Jinak je to věta programu v řeči povelu.
        content: bool,
    },
    /// Přečtené události. Nakládá se s nimi jako s [`Local::Private`] a zapamatuje se jejich
    /// pořadí.
    Events {
        said: String,
        items: Vec<Item>,
    },
    Do(Action),
    /// Víc akcí za sebou. Svolení se dává ke všem najednou.
    All(Vec<Action>),
    /// Uživatel naučil vlastní povel.
    Teach {
        phrase: String,
        actions: Vec<Action>,
    },
    Silence,
    /// Projít rozhovory hned a říct, co z nich vyšlo.
    LookBack,
    /// Prověřit, jestli všechno funguje.
    CheckUp,
    NewConversation,
    PairPhone,
    /// Povel na pravidelný čas nebo něco o takových povelech.
    Routine(routines::Request),
    /// Zapnout nebo vypnout anonymní režim.
    Anonymous(bool),
    Spending,
    /// Souhrn posledního týdne.
    Week,
    /// Co smí Luna bez ptaní, nebo odvolání.
    Permissions(crate::consent::Wish),
    /// Začít psát každou další větu tam, kde je kurzor.
    /// Okno, které uživatel jmenoval, a text, kterým v téže větě rovnou začal.
    Dictate {
        app: Option<String>,
        text: Option<String>,
    },
    EndDictation,
    /// Položit Claudovi znovu předchozí otázku.
    AskClaude,
    /// Připravit text v aplikaci Claude, bez textu poslední odpověď.
    ToClaudeApp(Option<String>),
    /// Dát práci na kódu Claude Code v jeho okně.
    InClaudeCode(crate::claude_code::Work),
    /// Připomínka bez času. Odpověď se připojí za `sentence`.
    AskWhen {
        question: &'static str,
        sentence: String,
    },
    /// Co věta chtěla, nejde, ale jde něco podobného.
    Offer {
        said: String,
        offer: Offer,
    },
}

/// Slova, která smějí být ve větě „budu ti teď diktovat text“. S jiným slovem to povel není.
const AROUND_DICTATION: &[&str] = &[
    "budu",
    "ti",
    "vam",
    "chci",
    "chtel",
    "chtela",
    "bich",
    "zacni",
    "zacnu",
    "zacneme",
    "zacit",
    "zapni",
    "zapnout",
    "spust",
    "pojd",
    "pojdme",
    "ted",
    "hned",
    "sem",
    "tady",
    "tam",
    "prosim",
    "te",
    "text",
    "neco",
    "muzu",
    "muzes",
    "rezim",
    "mi",
    "to",
    "toho",
    "vse",
    "vsechno",
    "co",
    "kam",
    "kde",
    "mam",
    "je",
    "kurzor",
    "kliknu",
    "dalsi",
    "nasledujici",
    "vetu",
    "veti",
    "a",
    "dopis",
    "mail",
    "email",
    "zpravu",
    "poznamku",
    "jen",
    "po",
    "mne",
    "me",
    "podle",
    "ja",
    "si",
];
const WRITE: &[&str] = &[
    "pis",
    "zapisuj",
    "prepisuj",
    "piste",
    "zapisujte",
    "prepisujte",
];
const TELL: &[&str] = &["rikam", "reknu", "rikat", "diktuju", "diktuji", "nadiktuju"];

/// „Budu diktovat“, „diktuj do Wordu“, „piš do Discordu, co říkám“, „konec diktování“
fn dictation(text: &str) -> Option<Local> {
    if let Some(app) = begins_dictation(text) {
        return Some(Local::Dictate { app, text: None });
    }
    let words = normalize(text);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    if words.len() <= 7
        && has(&["dikt"])
        && has(&["konec", "ukonci", "vipni", "prestan", "stop", "dost"])
    {
        return Some(Local::EndDictation);
    }
    // „Budu diktovat: Dobrý den, …“ rovnou pokračuje textem.
    text.match_indices([':', '.', ',', '!'])
        .filter(|(at, _)| at + 1 < text.len())
        .find_map(|(at, _)| {
            let app = begins_dictation(&text[..at])?;
            let rest = text[at + 1..].trim();
            // „Diktuj do Wordu, co říkám“ je pořád jen povel.
            let only_command = normalize(rest)
                .iter()
                .all(|w| AROUND_DICTATION.contains(&w.as_str()) || TELL.contains(&w.as_str()));
            (!only_command).then(|| Local::Dictate {
                app,
                text: Some(rest.into()),
            })
        })
}

/// Zapíná věta diktování? Vrátí i okno, které uživatel jmenoval.
fn begins_dictation(text: &str) -> Option<Option<String>> {
    let words: Vec<(String, &str)> = text
        .split_whitespace()
        .map(|w| (normalize(w).concat(), w))
        .filter(|(plain, _)| !plain.is_empty())
        .collect();
    let is_dictation = |w: &str| {
        ["diktuj", "diktov", "nadiktuj", "nadiktov"]
            .iter()
            .any(|s| w.starts_with(s))
    };
    let known = |w: &str| {
        is_dictation(w) || AROUND_DICTATION.contains(&w) || WRITE.contains(&w) || TELL.contains(&w)
    };
    if words.len() > 14 || is_negated(text) || text.trim_end().ends_with('?') {
        return None;
    }
    let has = |list: &[&str]| words.iter().any(|(w, _)| list.contains(&w.as_str()));
    let dictates = words.iter().any(|(w, _)| is_dictation(w));
    if !dictates && !(has(WRITE) && has(TELL)) {
        return None;
    }
    let mut app = None;
    let mut at = 0;
    while at < words.len() {
        let (word, _) = &words[at];
        if ["do", "v", "ve"].contains(&word.as_str()) && app.is_none() {
            let mut name = Vec::new();
            for (_, said) in words[at + 1..].iter().take_while(|(w, _)| !known(w)) {
                name.push(said.trim_matches(|c: char| !c.is_alphanumeric()));
                if said.ends_with([',', ':', '.', '!']) {
                    break;
                }
            }
            at += 1 + name.len();
            if name.len() > 5 {
                return None;
            }
            // „Do okna“ nebo „do otevřeného okna“ znamená tam, kde je kurzor.
            let name: Vec<&str> = name
                .into_iter()
                .filter(|w| {
                    let w = normalize(w).concat();
                    ![
                        "okna", "okne", "aplikace", "aplikaci", "programu", "pole", "poli",
                    ]
                    .contains(&w.as_str())
                        && ![
                            "otevren", "aktivn", "vibran", "zvolen", "tohoto", "tohohle", "oznacen",
                        ]
                        .iter()
                        .any(|s| w.starts_with(s))
                })
                .collect();
            app = Some(name.join(" ")).filter(|n| !n.is_empty());
        } else if known(word) {
            at += 1;
        } else {
            return None;
        }
    }
    Some(app)
}

pub fn find(text: &str, tools: &Tools) -> Option<Local> {
    // Co je v mailu, se musí nejdřív přečíst.
    let recent = tools.proton.recent().is_some();
    // Anglickou prosbu o úkol nebo událost ze zprávy pozná až český převod.
    let converted = crate::mixed::templates::find(text);
    let czech = converted.as_deref().unwrap_or(text);
    if crate::mail::planning::wanted_after(text, czech, recent).is_some() {
        return None;
    }
    // Co platí tak, jak to zaznělo, se nepřekládá. Aplikace se může jmenovat anglicky.
    let found = find_czech(text, tools).or_else(|| {
        // „Close Spotify at ten“ nesmí zavřít hned. Připomínka a časovač s odkladem počítají.
        let czech = crate::mixed::to_czech(text).filter(|_| !crate::english::is_risky(text))?;
        find_czech(&czech, tools)
    })?;
    // Co by z věty uložilo jen část nebo cizí slova, si vezme model.
    if loses_a_part(text, &found) {
        return None;
    }
    // Úkol ani událost s „every other Monday“ se neuloží jen jednou, vezme si je model.
    let saves = |action: &Action| {
        matches!(
            action,
            Action::AddTask(_) | Action::Calendar(crate::agenda::Ask::Add(_))
        )
    };
    let saved_once = match &found {
        Local::Do(action) => saves(action),
        Local::All(actions) => actions.iter().any(saves),
        _ => false,
    };
    (!saved_once || !crate::english::has_unread_repeat(text)).then_some(found)
}

/// Založila by se jedna položka z víc jmenovaných dnů, nebo z anglické věty jméno se slovy,
/// která uživatel neřekl („read každý den ráno“), či s nepřečteným opakováním?
pub(crate) fn loses_a_part(text: &str, found: &Local) -> bool {
    let now = Now::local();
    let name = |action: &Action| match action {
        Action::Remind { text, .. } => Some(text.clone()),
        Action::Timer { label, .. } => Some(label.clone()),
        Action::AddTask(said) => Some(crate::tasks::read(said, now).text),
        Action::Habit(crate::habits::Ask::New(said)) => Some(crate::habits::often(said).0),
        Action::Project(crate::projects::Ask::New(said)) => {
            Some(crate::tasks::read(said, now).text)
        }
        Action::Calendar(crate::agenda::Ask::Add(event)) => Some(event.nazev.clone()),
        _ => None,
    };
    let names: Vec<String> = match found {
        Local::Do(action) => name(action).into_iter().collect(),
        Local::All(actions) => actions.iter().filter_map(name).collect(),
        _ => Vec::new(),
    };
    // „Nastav budík na sedm a na osm“ založí všechny, jedna položka ne.
    let one = matches!(found, Local::AskWhen { .. })
        || matches!(found, Local::Do(_)) && !names.is_empty();
    if one && crate::when::several_moments(text) {
        return true;
    }
    if crate::reply::language(text) != crate::reply::Lang::En {
        return false;
    }
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect()
    };
    let said = words(text);
    names.iter().any(|name| {
        // „Budíček“ dává budíku program.
        let foreign = |w: &String| w != "budíček" && !said.contains(w); // jen česky: ukládá se
        words(name).iter().any(foreign) || crate::english::keeps_repeat(name)
    })
}

// jen česky: slova k rozpoznání
const REGRETS: &[&str] = &["to jsem nechtěl", "to jsem nechtěla", "to bylo špatně"];
// jen česky: slova k rozpoznání
const FORGET_THAT: &[&str] = &["to o mně zapomeň", "tohle o mně zapomeň"];

/// Co na přepis řeknou pevná pravidla při doladění na hlas. Povely, které mažou z paměti,
/// odmítne [`crate::tuning`] podle slov. Zkomolené poznají jen pravidla sama.
pub fn rules(tools: Arc<Tools>) -> crate::tuning::Rules {
    Arc::new(move |heard, wanted| {
        // Hledání zkouší i překlad.
        let czech = crate::mixed::to_czech(heard).unwrap_or_default();
        let is_said = |p: &&str| says(heard, p) || says(&czech, p);
        if REGRETS.iter().chain(FORGET_THAT).any(is_said) {
            return Some(false);
        }
        Some(find(heard, &tools)? == find(wanted, &tools)?)
    })
}

/// „Kolik bude za dvě hodiny hodin?“
fn clock_later(text: &str, now: Now) -> Option<String> {
    let words = normalize(text);
    let has = |w: &str| words.iter().any(|x| x == w);
    if !(has("kolik") && has("za") && (has("bude") || has("hodin"))) {
        return None;
    }
    let (crate::when::Found::At(when), rest) = crate::when::find(text, now, false) else {
        return None;
    };
    let known = [
        "kolik", "bude", "je", "hodin", "luno", "luna", "a", "ted", "od",
    ];
    let clear = rest
        .iter()
        .flat_map(|w| normalize(w))
        .all(|w| known.contains(&w.as_str()));
    clear.then(|| {
        let time = Now::from_stamp(when.at).time();
        say!("Bude {time}.", "It will be {time}.")
    })
}

/// „To si nepamatuj“: ve větě není nic jiného. „Nepamatuju si heslo“ příkaz není.
fn is_forget_order(words: &[String]) -> bool {
    let rest: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !["si", "uz", "prosim", "radsi", "luno", "luna"].contains(w))
        .collect();
    let order = |w: &&str| ["nepamatuj", "nepamatujte"].contains(w);
    let thing = |w: &&str| ["to", "tohle", "toto"].contains(w);
    match rest.as_slice() {
        [a, b] => (order(a) && thing(b)) || (thing(a) && order(b)),
        _ => false,
    }
}

fn find_czech(text: &str, tools: &Tools) -> Option<Local> {
    let any = |phrases: &[&str]| phrases.iter().any(|p| says(text, p));
    // Co maže všechno, potřebuje slyšet každé slovo.
    let whole = |phrases: &[&str]| phrases.iter().any(|p| says_whole(text, p));
    let volume = |v| Some(Local::Do(Action::Volume(v)));
    let media = |k| Some(Local::Do(Action::Media(k)));

    // Anglické „stop“ jen jako celá věta, „stop the music“ je hudba.
    // jen česky: slova k rozpoznání
    if any(&["ticho", "přestaň", "buď zticha", "mlč"])
        || normalize(text) == ["stop"]
        || crate::wake::is_goodbye(text)
    {
        return Some(Local::Silence);
    }
    if crate::undo::is_wanted(text) {
        return Some(Local::Do(Action::Undo));
    }
    if let Some(wish) = crate::consent::wish(text) {
        return Some(Local::Permissions(wish));
    }
    if let Some(local) = anonymous(text, tools.db.is_anonymous()) {
        return Some(local);
    }
    if let Some(work) = crate::claude_code::wanted(text) {
        return Some(Local::InClaudeCode(work));
    }
    if let Some(text) = crate::desktop::wanted(text) {
        return Some(Local::ToClaudeApp(text));
    }
    // jen česky: slova k rozpoznání
    if any(&["to není pravda zeptej se clauda"])
        || crate::guard::for_claude(text).is_some_and(|q| q.is_empty())
    {
        return Some(Local::AskClaude);
    }
    match crate::terminal::said(text) {
        Some(Said::Run(command)) if crate::terminal::check(&command).is_ok() => {
            return Some(Local::Do(Action::Terminal {
                command,
                purpose: None,
            }));
        }
        Some(Said::Stop) => return Some(Local::Do(Action::StopTerminal)),
        // Příkaz připraví Claude, obsah okna místní model. Vyřídí to až `decide`.
        Some(_) => return None,
        None => {}
    }
    if let Some(local) = dictation(text) {
        return Some(local);
    }
    if let Some(wish) = focus::request(text, Now::local()) {
        return Some(Local::Do(match wish {
            focus::Request::Start(until) => Action::Focus(until),
            focus::Request::End => Action::EndFocus,
            focus::Request::Ask => Action::SpeakFocus,
        }));
    }
    if crate::week::is_wanted(text) {
        return Some(Local::Week);
    }
    for (phrases, on) in [
        (
            // jen česky: slova k rozpoznání
            &[
                "vypni ranní přehled",
                "neříkej mi ráno přehled",
                "nechci ranní přehled",
            ][..],
            false,
        ),
        // jen česky: slova k rozpoznání
        (&["zapni ranní přehled", "říkej mi ráno přehled"], true),
    ] {
        if any(phrases) {
            return Some(Local::Do(Action::SetMorning(on)));
        }
    }
    match watch::request(text, Now::local()) {
        // „Až skončí platnost pasu“ žádný program není.
        Some(watch::Request::Start(watch::Object::Program(name)))
            if tools.closable(&name).is_none() =>
        {
            // Jméno programu poznáme podle velkého písmene, „platnost pasu“ program není.
            if name.starts_with(char::is_uppercase) {
                return Some(Local::Say(watch::not_running(&name)));
            }
        }
        Some(watch::Request::Start(object)) => return Some(Local::Do(Action::Watch(object))),
        Some(watch::Request::Speak) => return Some(Local::Do(Action::SpeakWatches)),
        Some(watch::Request::Cancel) => {
            // „Zruš hlídání“ je to jediné, „všechno“ se ptá s počtem.
            let all = normalize(text).iter().any(|w| watch::is_every(w));
            return Some(Local::Do(match all {
                true => Action::CancelWatches,
                false => Action::CancelWatch(String::new()),
            }));
        }
        Some(watch::Request::CancelOne(which)) => {
            return Some(Local::Do(Action::CancelWatch(which)));
        }
        Some(watch::Request::Then) => {
            return Some(Local::Say(say!(
                "Nic odloženého sama neprovedu, ale ozvat se umím. Řekněte třeba: \
                 řekni mi, až se to stáhne.",
                "I will not do anything later on my own, but I can let you know. Say for example: \
                 let me know when the download is done."
            )));
        }
        None => {}
    }
    // jen česky: slova k rozpoznání
    if any(&["nová konverzace", "nový rozhovor", "začni znovu"]) {
        return Some(Local::NewConversation);
    }
    if is_pairing(text) {
        return Some(Local::PairPhone);
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "kolik jsem utratil",
        "kolik jsi utratil",
        "kolik stojí claude",
        "jaká je útrata",
        "útrata",
    ]) {
        return Some(Local::Spending);
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "jak rychle odpovídáš",
        "jak dlouho ti trvá odpověď",
        "co tě zdržuje",
        "proč ti to tak trvá",
    ]) {
        return Some(Local::Say(tools.pace.spoken(Now::local())));
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "co šlo přes clauda",
        "co šlo do clauda",
        "co dělal claude",
        "kdy jsi potřeboval clauda",
        "proč jsi se ptal clauda",
        "proč ses ptal clauda",
        "proč ses ptala clauda",
        "proč jsi se ptala clauda",
        "proč se ptáš clauda",
        "kdy jsi potřebovala clauda",
        "co jde ke claudovi",
        "co jde ke claudovi a proč",
        "co jde přes clauda",
        "co ti nejde",
        "co ti moc nejde",
        "co neumíš",
    ]) {
        return Some(Local::Do(Action::SpeakHandoffs));
    }
    if let Some(action) = cancel_timer(text, tools) {
        return Some(Local::Do(action));
    }
    if let Some(ask) = crate::stopwatch::request(text) {
        return Some(Local::Do(Action::Stopwatch(ask)));
    }
    // jen česky: slova k rozpoznání
    if whole(&[
        "zruš všechny připomínky",
        "smaž všechny připomínky",
        "zruš připomínky",
        "smaž připomínky",
    ]) {
        return Some(Local::Do(Action::CancelReminders));
    }
    if crate::doing::wanted(text, false) {
        return Some(Local::Doing);
    }
    for (topic, phrases) in [
        (
            Topic::Disks,
            // jen česky: slova k rozpoznání
            &[
                "kolik mám místa na disku",
                "kolik je místa na disku",
                "místo na disku",
            ][..],
        ),
        (
            Topic::Windows,
            // jen česky: slova k rozpoznání
            &[
                "co mám otevřené",
                "co mám spuštěné",
                "jaká okna mám otevřená",
                "co všechno běží",
            ],
        ),
        (
            Topic::Hardware,
            // jen česky: slova k rozpoznání
            &[
                "co mám za počítač",
                "kolik mám ramky",
                "kolik mám paměti",
                "jaký mám počítač",
                "co mám za grafiku",
                "jaký mám procesor",
            ],
        ),
        (
            Topic::Habits,
            // jen česky: slova k rozpoznání
            &[
                "co nejčastěji otevírám",
                "jaké aplikace používám nejčastěji",
            ],
        ),
    ] {
        if any(phrases) {
            return Some(Local::Do(Action::Computer(topic)));
        }
    }
    for (what, phrases) in [
        (
            Screen::Desktop,
            // jen česky: slova k rozpoznání
            &[
                "ukaž plochu",
                "schovej všechna okna",
                "minimalizuj všechno",
                "vrať okna",
            ][..],
        ),
        (
            Screen::Lock,
            // jen česky: slova k rozpoznání
            &["zamkni počítač", "zamkni obrazovku", "zamkni to"],
        ),
        (
            Screen::Screenshot,
            // jen česky: slova k rozpoznání
            &[
                "udělej snímek obrazovky",
                "vyfoť obrazovku",
                "udělej screenshot",
            ],
        ),
    ] {
        if any(phrases) {
            return Some(Local::Do(Action::Screen(what)));
        }
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "vyhodnoť rozhovor",
        "vyhodnoť rozhovory",
        "vyhodnoť naše rozhovory",
        "pouč se z rozhovorů",
        "pouč se z našich rozhovorů",
        "projdi naše rozhovory",
        "projdi si naše rozhovory",
    ]) {
        return Some(Local::LookBack);
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "zkontroluj se",
        "zkontroluj sama sebe",
        "zkontroluj jestli všechno funguje",
        "zkontroluj jestli ti všechno funguje",
        "udělej kontrolu",
        "udělej si kontrolu",
        "udělej diagnostiku",
        "spusť diagnostiku",
        "co ti nefunguje",
        "funguje ti všechno",
        "funguje všechno",
        "funguje všechno jak má",
        "je s tebou všechno v pořádku",
        "jsi v pořádku",
    ]) {
        return Some(Local::CheckUp);
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "co ses naučil",
        "co ses naučila",
        "co jsi se naučil",
        "co všechno ses naučil",
        "jaké znáš moje povely",
    ]) {
        return Some(Local::Do(Action::SpeakLearned));
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "co o mně víš",
        "co všechno o mně víš",
        "co si o mně pamatuješ",
        "co víš o mně",
    ]) {
        return Some(Local::Do(Action::SpeakFacts));
    }
    let words = normalize(text);
    if is_forget_order(&words) || (words.len() <= 5 && any(FORGET_THAT)) {
        if tools.memory.from_talks().is_ok_and(|f| !f.is_empty()) {
            return Some(Local::Do(Action::ForgetHeard));
        }
        // Co uživatel nadiktoval sám, se maže až po dotazu.
        return Some(match tools.memory.facts().ok().and_then(|mut f| f.pop()) {
            Some(fact) => Local::Do(Action::Forget(fact)),
            None => Local::Say(say!(
                "V paměti o vás nic nemám.",
                "I have nothing about you in my memory."
            )),
        });
    }
    if let Some(phrase) = after_verb(text, &["zapomen", "smaz", "zrus"], &["muj", "naucenou"])
        && let Some(phrase) = phrase
            .strip_prefix("povel ")
            .or_else(|| phrase.strip_prefix("vetu "))
    {
        return Some(if tools.learned.knows(phrase) {
            Local::Do(Action::ForgetCommand(phrase.into()))
        } else {
            Local::Say(say!(
                "Povel „{phrase}“ neznám.",
                "I do not know the command “{phrase}”."
            ))
        });
    }
    if let Some(word) = after_verb(text, &["zapomen", "smaz", "zrus"], &["muj", "ten"])
        && let Some(word) = word
            .strip_prefix("přeslech ") // jen česky: slovo k rozpoznání
            .or_else(|| word.strip_prefix("preslech "))
    {
        return Some(if tools.learned.has_slip(word) {
            Local::Do(Action::ForgetSlip(word.into()))
        } else {
            Local::Say(say!(
                "Přeslech „{word}“ v paměti nemám.",
                "I do not have the mishearing “{word}” in my memory."
            ))
        });
    }
    // jen česky: slova k rozpoznání
    if whole(&[
        "zapomeň naučené povely",
        "zapomeň co ses naučil",
        "zapomeň co ses naučila",
    ]) {
        return Some(Local::Do(Action::ForgetLearned));
    }
    if any(REGRETS) && tools.learned.has_fresh() {
        return Some(Local::Do(Action::Regret));
    }
    // jen česky: slova k rozpoznání
    if whole(&[
        "smaž záznam",
        "vymaž záznam",
        "smaž historii",
        "vymaž historii",
        "smaž záznam o tom co se dělo",
    ]) {
        return Some(Local::Do(Action::ClearLog));
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "zálohuj paměť",
        "zálohuj se",
        "zálohuj databázi",
        "zálohuj data",
        "udělej zálohu",
        "udělej zálohu paměti",
        "vytvoř zálohu",
    ]) {
        return Some(Local::Do(Action::BackUp));
    }
    // jen česky: slova k rozpoznání
    if any(&["co mám v plánu", "co mám naplánováno"]) {
        return Some(Local::Do(Action::SpeakReminders));
    }
    if let Some(local) = listing(text, tools, Now::local()) {
        return Some(local);
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "vypni počítač",
        "vypni pc",
        "vypni windows",
        "vypni celý počítač",
    ]) {
        return Some(Local::Do(Action::Power(Power::Shutdown)));
    }
    // jen česky: slova k rozpoznání
    if any(&["restartuj počítač", "restartuj pc", "restartuj windows"]) {
        return Some(Local::Do(Action::Power(Power::Restart)));
    }
    // jen česky: slova k rozpoznání
    if any(&["zruš vypnutí", "zruš vypínání", "zruš restart"]) {
        return Some(Local::Say(say!(
            "Žádné vypnutí neběží.",
            "No shutdown is pending."
        )));
    }
    // Dřív než aplikace, „vypni bluetooth“ by jinak hledalo program.
    if let Some(action) = window::find(text).or_else(|| settings::find(text)) {
        return Some(Local::Do(action));
    }
    // Pravidla, která berou zbytek věty jako jméno, by druhý povel spolkla.
    let parts = crate::guard::split(text);
    let is_chain = parts.as_deref().is_some_and(crate::guard::is_chain);
    // Dřív než zakládání úkolu, „převeď rutiny na úkoly“ nic nového nezakládá.
    if !is_chain && converts_routines(text) {
        return Some(Local::Do(Action::ConvertRoutines));
    }
    // Pořadí, přívlastek nebo víc jmen. Dřív než pravidla, která berou jedno jméno.
    if let Some(local) = removal(text, tools, Now::local(), is_chain) {
        return Some(local);
    }
    // Dřív než kalendář, „zruš připomínku na schůzku“ by jinak vzal on.
    if parts.is_none()
        && let Some(local) = cancel_reminder(text).or_else(|| cancel_mentioned(text, tools))
    {
        return Some(local);
    }
    // Dřív než připomínky, „odlož“ patří tomu, co je jmenované.
    if !is_chain && let Some(local) = planning::postpone(text, tools, Now::local()) {
        return Some(local);
    }
    // Dřív než připomínky a rutiny, „přidej úkol X každé pondělí“ by jinak vzaly ony.
    if !is_chain
        && let Some(local) = create(text, tools, Now::local()).or_else(|| planning::change(text))
    {
        return Some(local);
    }
    let is_other = wording::creates(text).is_some_and(|(kind, _)| kind != Kind::Event);
    if !is_chain
        && !is_other
        && let Some(local) = agenda::agenda(text, tools, Now::local())
    {
        return Some(local);
    }
    let reminder = match is_chain {
        true => None,
        false => reminders::request(text, tools.reminders.last(), Now::local()),
    };
    if let Some(request) = reminder {
        return Some(on_reminder(request, text, Now::local()));
    }
    // Nová rutina smí mít povelů víc: „každý den v osm ztlum zvuk a otevři Spotify“.
    if let Some(request) = routines::request(text, Now::local())
        .filter(|request| !is_chain || matches!(request, routines::Request::Add(_)))
    {
        return Some(match request {
            routines::Request::Cancel(which) => Local::Do(Action::RemoveItems {
                kind: Kind::Routine,
                which: format!("rutinu {which}").trim_end().into(),
            }),
            routines::Request::CancelAll => Local::Do(Action::CancelRoutines),
            request => Local::Routine(request),
        });
    }
    if !is_chain && let Some(local) = guessed(text, tools, Now::local()) {
        return Some(local);
    }
    // jen česky: slova k rozpoznání
    if any(&["kolik zbývá", "kolik zbývá času", "kolik zbývá na časovači"]) {
        return Some(Local::Do(Action::TimerStatus));
    }
    if let Some(answer) = courtesy(text, tools) {
        return Some(Local::Say(answer));
    }
    if let Some(answer) = crate::day::name_day_answer(text, Now::local()) {
        return Some(Local::Say(answer));
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "dobré ráno",
        "ranní přehled",
        "co mě dnes čeká",
        "co mám dnes v plánu",
        "co mám dneska v plánu",
        "přehled dne",
        "jaký mám dnes program",
    ]) {
        return Some(Local::Do(Action::Today));
    }
    for (phrases, tomorrow) in [
        (
            // jen česky: slova k rozpoznání
            &[
                "jaké bude počasí",
                "jaké je počasí",
                "jaké bude dnes počasí",
                "počasí",
                "jak je venku",
                "kolik je venku stupňů",
                "bude pršet",
                "bude dnes pršet",
            ][..],
            false,
        ),
        (
            // jen česky: slova k rozpoznání
            &[
                "jaké bude zítra počasí",
                "počasí na zítra",
                "počasí zítra",
                "bude zítra pršet",
                "jak bude zítra",
            ],
            true,
        ),
    ] {
        if any(phrases) {
            return Some(Local::Do(Action::Weather {
                city: None,
                tomorrow,
            }));
        }
    }
    for (phrases, action) in [
        (
            // jen česky: slova k rozpoznání
            &[
                "mluv stručně",
                "buď stručný",
                "buď vážný",
                "nech si ty vtipy",
                "mluv věcně",
            ][..],
            Action::SetStyle(Style::Strucny),
        ),
        (
            // jen česky: slova k rozpoznání
            &["mluv normálně", "mluv jako majordom", "buď zase normální"],
            Action::SetStyle(Style::Majordom),
        ),
        (
            // jen česky: slova k rozpoznání
            &[
                "mluv uvolněně",
                "buď vtipný",
                "buď vtipnější",
                "buď víc v pohodě",
                "mluv jako kamarád",
                "víc humoru",
            ],
            Action::SetStyle(Style::Kamarad),
        ),
        (
            // jen česky: slova k rozpoznání
            &["vypni upozornění", "neupozorňuj mě", "neozývej se sám"],
            Action::SetAlerts(false),
        ),
        (
            // jen česky: slova k rozpoznání
            &["zapni upozornění", "upozorňuj mě"],
            Action::SetAlerts(true),
        ),
        (
            // jen česky: slova k rozpoznání
            &["neoslovuj mě", "přestaň mě oslovovat"],
            Action::SetAddress(String::new()),
        ),
    ] {
        if any(phrases) {
            return Some(Local::Do(action));
        }
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "jak se zlepšuješ",
        "zlepšuješ se",
        "kolik toho zvládneš sám",
    ]) {
        return Some(Local::Say(match tools.db.progress(Now::local()) {
            Ok(answer) => answer,
            Err(e) => say!("Nejde to zjistit: {e:#}", "I cannot find that out: {e:#}"),
        }));
    }
    if !is_chain && let Some(local) = planning::planning(text) {
        return Some(local);
    }
    if parts.is_none()
        && let Some(local) = errands(text)
    {
        return Some(local);
    }
    if let Some(said) = clock_later(text, Now::local()) {
        return Some(Local::Say(said));
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "kolik je hodin",
        "kolik je",
        "kolik máme hodin",
        "řekni mi čas",
    ]) {
        let time = Now::local().time();
        return Some(Local::Say(say!("Je {time}.", "It is {time}.")));
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "jaké je dnes datum",
        "kolikátého je",
        "kolikátého je dnes",
        "co je dnes za den",
        "jaký je dnes den",
    ]) {
        let date = Now::local().date();
        return Some(Local::Say(say!("Dnes je {date}.", "Today is {date}.")));
    }
    if let Some(change) = loudness(text) {
        return volume(change);
    }
    // jen česky: slova k rozpoznání
    if any(&[
        "pauza",
        "dej pauzu",
        "zapauzuj to",
        "zastav hudbu",
        "pozastav hudbu",
        "pusť hudbu",
        "pokračuj v hudbě",
    ]) {
        return media(MediaKey::PlayPause);
    }
    // jen česky: slova k rozpoznání
    if any(&["další skladba", "další písnička", "přeskoč skladbu"]) {
        return media(MediaKey::Next);
    }
    // jen česky: slova k rozpoznání
    if any(&["předchozí skladba", "předchozí písnička"]) {
        return media(MediaKey::Previous);
    }
    // jen česky: slova k rozpoznání
    if any(&["stav systému", "jak je na tom počítač", "stav počítače"]) {
        return Some(Local::Do(Action::SystemStatus));
    }
    if let Some(parts) = parts {
        return close_and_reply(text, &parts, tools);
    }
    let named = |name: &str| named_app(text, name, tools);
    tab(text)
        .or_else(|| uninstall(text))
        .or_else(|| on_screen(text, tools))
        .or_else(|| places(text, tools))
        .or_else(|| app_volume(text, &named))
        .or_else(|| arrange(text, &named, tools))
        .or_else(|| open_app(text, &named))
        .or_else(|| close_app(text, &named, tools))
        .or_else(|| files::find(text).map(Local::Do))
}

/// Výpis čehokoli, co Luna eviduje: „ukaž připomínky“, „seznam úkolů na zítra“.
fn listing(text: &str, tools: &Tools, now: Now) -> Option<Local> {
    let asked = Listing::read(text, now)?;
    let is_bare = asked.day.is_none() && !asked.repeating;
    let sentence = text.trim().trim_end_matches(['.', '!', '?']).to_string();
    Some(match asked.kind {
        Kind::Event => return agenda::list(&asked, text, tools, now),
        Kind::Reminder if is_bare => Local::Do(Action::SpeakReminders),
        Kind::Alarm if is_bare => Local::Do(Action::ListReminders("budíky".into())), // jen česky: povel
        Kind::Reminder | Kind::Alarm => Local::Do(Action::ListReminders(sentence)),
        Kind::Task if is_bare => Local::Do(Action::SpeakTasks),
        Kind::Task => {
            crate::tasks::Filter::read(&sentence)?;
            Local::Do(Action::ListTasks(sentence))
        }
        // Návyky a rutiny jsou pravidelné všechny.
        Kind::Habit if asked.day.is_none() => Local::Do(Action::Habit(crate::habits::Ask::List)),
        Kind::Routine if asked.day.is_none() => Local::Routine(routines::Request::Speak),
        Kind::Project if is_bare => Local::Do(Action::Project(crate::projects::Ask::List)),
        Kind::Note if is_bare => Local::Do(Action::SpeakNotes),
        Kind::Timer if is_bare => Local::Do(Action::TimerStatus),
        Kind::Watch if is_bare => Local::Do(Action::SpeakWatches),
        _ => return None,
    })
}

/// Co udělat s žádostí o připomenutí.
fn on_reminder(request: Request, text: &str, now: Now) -> Local {
    match request {
        // „Dej mi vědět za deset minut“ je časovač, jde u něj zjistit, kolik zbývá.
        Request::Set {
            at,
            text: what,
            home: false,
            ..
        } if what.is_empty() && crate::guard::is_duration(text) && at - now.stamp() <= 86_400 => {
            Local::Do(Action::Timer {
                seconds: (at - now.stamp()).max(1) as u32,
                label: what,
            })
        }
        Request::Set {
            at,
            text,
            repeat,
            home,
        } => Local::Do(Action::Remind {
            at,
            text,
            repeat,
            home,
        }),
        // Bez textu i času: na dvě věci se ptá formulář.
        Request::AskWhen { question, sentence }
            if sentence.trim() == "připomeň mi" // jen česky: slova k rozpoznání
                && question == crate::reminders::WHEN.now() =>
        {
            Local::form(About::Reminder, question, sentence)
        }
        Request::AskWhen { question, sentence } => {
            as_task(question, &sentence, text, now).unwrap_or(Local::AskWhen { question, sentence })
        }
    }
}

/// „Převeď rutiny na úkoly“. Jen rozkaz, otázka, zápor ani připomínka nic nepřevedou.
fn converts_routines(text: &str) -> bool {
    let words = normalize(text);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    words.len() <= 8
        && words.iter().any(|w| w == "preved" || w == "prevedte")
        && !is_negated(text)
        && has(&["rutin"])
        // Po `normalize` je „návyk“ „navik“.
        && has(&["ukol", "navik"])
}

/// „Připomeň mi každý měsíc zaplatit nájem“: připomínka tohle opakování neumí, úkol ano.
fn as_task(question: &str, sentence: &str, text: &str, now: Now) -> Option<Local> {
    let said = question.strip_suffix(crate::reminders::WHEN_THEN.now())?;
    let what = sentence.strip_prefix("připomeň mi ")?; // jen česky: slova k rozpoznání
    let task = crate::tasks::with_date(what, text, now);
    let read = crate::tasks::read(&task, now);
    (!what.trim().is_empty() && read.every.is_some()).then(|| Local::Offer {
        said: said.into(),
        offer: Offer {
            question: say!(
                "Mám z toho udělat opakovaný úkol? Nebo řekněte, kdy se mám ozvat.",
                "Should I make it a repeating task? Or tell me when to remind you."
            ),
            yes: vec![Action::AddTask(task)],
            unfinished: Some(sentence.into()),
        },
    })
}

/// Jedna akce, nebo víc najednou.
fn all(mut actions: Vec<Action>) -> Option<Local> {
    match actions.len() {
        0 => None,
        1 => actions.pop().map(Local::Do),
        _ => Some(Local::All(actions)),
    }
}

fn only_action(local: Option<Local>) -> Option<Action> {
    match local? {
        Local::Do(action) => Some(action),
        _ => None,
    }
}

/// Kolik slov zbude bez zdvořilosti na konci: „prosím tě“, „díky moc“, „Luno“. Do názvu ani
/// do času nepatří. Poděkování bez čárky ale názvem být může: „napsat babičce díky“.
fn before_courtesy(raw: &[&str]) -> usize {
    const PARTICLES: &[&str] = &["te", "vas", "ti", "vam", "moc"];
    const THANKS: &[&str] = &["diki", "dik", "dekuju", "dekuji"];
    let plain: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let is = |at: usize, any: &[&str]| any.contains(&plain[at].as_str());
    let mut len = raw.len();
    loop {
        let mut at = len;
        while at > 0 && is(at - 1, PARTICLES) {
            at -= 1;
        }
        if at == 0 {
            return len;
        }
        at -= 1;
        if is(at, &["prosim", "luno", ""]) {
            len = at;
            continue;
        }
        if !is(at, THANKS) {
            return len;
        }
        // „Moc díky“
        while at > 0 && is(at - 1, &["moc"]) {
            at -= 1;
        }
        let apart =
            at == 0 || raw[at - 1].ends_with([',', '.', '!']) || is(at - 1, &["prosim", "luno"]);
        if !apart {
            return len;
        }
        len = at;
    }
}

/// Založí druh, který věta jmenuje. Rutinu pozná [`routines::request`].
fn create(text: &str, tools: &Tools, now: Now) -> Option<Local> {
    let mut raw: Vec<&str> = text.split_whitespace().collect();
    raw.truncate(before_courtesy(&raw));
    let text = raw.join(" ");
    let text = text.trim_end_matches(',');
    let new = wording::creating(text).filter(|new| new.is_clear)?;
    // Všechna slovesa přidání znamenají totéž, pravidla dál čekají „přidej“.
    let head = format!("přidej {}", raw[new.verb + 1..=new.kind_at].join(" ")); // jen česky: povel
    let rest = tidy(&raw[new.kind_at + 1..]);
    let lead = new.lead.join(" ");
    let ahead = !lead.is_empty();
    // Čas, který zazněl před slovesem, patří za název.
    let with_lead = |sentence: String, joint: &str| match ahead {
        true => format!("{sentence}{joint}{lead}"),
        false => sentence,
    };
    // „Dej mi připomínky na pátek“ a „dej mi úkoly na dnes“ chtějí výpis.
    let is_list = match new.kind {
        Kind::Reminder | Kind::Note => true,
        Kind::Alarm => false,
        _ => rest.is_empty() || crate::tasks::is_property(&rest, now),
    };
    if new.asks && is_list {
        return None;
    }
    // „Za hodinu přidej úkol“ je odklad.
    let is_later = ahead && crate::guard::is_duration(&lead);
    match new.kind {
        Kind::Event => {
            several_events(&head, &with_lead(rest.clone(), " "), &new, now).or_else(|| {
                agenda::agenda(with_lead(format!("{head} {rest}"), " ").trim(), tools, now)
            })
        }
        Kind::Reminder | Kind::Alarm => {
            let rest = with_lead(rest, " ");
            let start = match new.kind {
                Kind::Alarm => "nastav budík", // jen česky: povel
                _ => "přidej připomínku",      // jen česky: povel
            };
            let many = new.many || new.kind == Kind::Alarm;
            if many && let Some(local) = several_reminders(start, &rest, now) {
                return Some(local);
            }
            let read = |text: &str| reminders::request(text, tools.reminders.last(), now);
            if let Some(request) = read(text) {
                return Some(on_reminder(request, text, now));
            }
            // „Pravidelná“ bez opakování by zazněla jen jednou.
            let repeats = raw[new.verb..new.kind_at].iter().any(|w| {
                let word = normalize(w).concat();
                wording::is_repeating(&word)
            });
            let once = |r: &Request| matches!(r, Request::Set { repeat, .. } if *repeat == when::Repeat::Jednou);
            let text = format!("{start} {rest}");
            // „Přidej připomínky na pátek“ neříká, co připomenout.
            let is_empty = |r: &Request| match r {
                Request::Set { text, .. } => text.is_empty(),
                Request::AskWhen { sentence, .. } => sentence.trim() == "připomeň mi", // jen česky: povel
            };
            let request = read(&text).filter(|r| {
                !rest.is_empty() && !(repeats && once(r)) && !(new.many && is_empty(r))
            })?;
            Some(on_reminder(request, &text, now))
        }
        Kind::Timer if !ahead && !new.many => timer(text, &rest, now),
        // Založí ho rutina, viz [`routines::request`].
        Kind::Task if crate::tasks::has_more_days(text, now) => None,
        Kind::Task | Kind::Habit | Kind::Project if is_change(raw[new.verb], &rest) => None,
        Kind::Task if !ahead && !new.many && rest.is_empty() => {
            planning::empty_task(&raw[..new.kind_at])
        }
        Kind::Note | Kind::Task | Kind::Habit | Kind::Project if !is_later && !rest.is_empty() => {
            // „Mléko a chleba, nákupy“: za hotovým výčtem je i samotné slovo kategorie.
            let last = rest
                .rsplit_once(", ")
                .filter(|(list, _)| list.contains(" a "))
                .map(|(_, last)| last.to_string());
            let mut items = match new.many {
                true => wording::split_items(&rest),
                false => vec![rest],
            };
            // „Udělej mi poznámku z toho textu“ ji nejdřív musí vymyslet.
            let source = |item: &String| item.starts_with("z ") || item.starts_with("ze ");
            if items.first().is_some_and(source) {
                return None;
            }
            // „Mléko a chleba, důležité“ platí pro oba.
            let mut shared = String::new();
            if new.kind == Kind::Task && items.len() > 1 {
                items.retain(|item| {
                    let is_shared = crate::tasks::is_property(item, now)
                        || last.as_ref() == Some(item)
                            && crate::tasks::Said::default().property(item, now);
                    if is_shared {
                        shared += &format!(", {item}");
                    }
                    !is_shared
                });
            }
            let joint = match new.kind {
                Kind::Task => ", ",
                _ => " ",
            };
            let action = |item: &String| match new.kind {
                Kind::Note => note(&with_lead(item.clone(), joint)),
                _ => {
                    let sentence = format!("{head} {item}{shared}");
                    only_action(planning::planning(&with_lead(sentence, joint)))
                }
            };
            all(items.iter().map(action).collect::<Option<_>>()?)
        }
        _ => None,
    }
}

/// „Nastav úkol účetní jako hotový“ mění, co už je. Vlastnost nového úkolu je až za čárkou.
fn is_change(verb: &str, rest: &str) -> bool {
    const CUES: &[&str] = &[
        "jako",
        "termin",
        "priorita",
        "prioritu",
        "kategorie",
        "kategorii",
        "opakovani",
        "hotovi",
        "hotova",
        "hotove",
        "hotovo",
    ];
    let verb = normalize(verb).concat();
    let name = rest.split(", ").next().unwrap_or_default();
    ["nastav", "udelej"].iter().any(|v| verb.starts_with(v))
        && normalize(name).iter().any(|w| {
            let states = ["splnen", "dokoncen", "dulezit"];
            CUES.contains(&w.as_str()) || states.iter().any(|s| w.starts_with(s))
        })
}

/// „Že koupit žárovky“ → „koupit žárovky“
fn note(text: &str) -> Option<Action> {
    let small = |w: &&str| ["ze", ""].contains(&normalize(w).concat().as_str());
    let words: Vec<&str> = text.split_whitespace().skip_while(small).collect();
    (!words.is_empty()).then(|| Action::Note(words.join(" ")))
}

/// „Na deset minut na vajíčka“ → 600 vteřin a „vajíčka“. `text` je celá věta.
fn timer(text: &str, rest: &str, now: Now) -> Option<Local> {
    if crate::on_phone::is_named(text) {
        return None;
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    let leads = |i: usize| ["na", "za"].contains(&plain[i].as_str());
    let counts = |w: &&str| when::number(&normalize(w)).is_some() || crate::guard::is_duration(w);
    // Doba začíná hned, nebo za „na“. Před ní smí být jen název: z „dvě a půl hodiny“
    // by jinak zbylo půl hodiny a z „pět a na deset minut“ jen deset.
    let starts = |at: &usize| *at == 0 || leads(*at) && !words[..*at].iter().any(counts);
    (0..words.len()).filter(starts).find_map(|at| {
        let from = at + usize::from(leads(at));
        let length = format!("za {}", words.get(from..)?.join(" "));
        let found = when::details(&length, now, false);
        let when::Found::At(when) = found.found else {
            return None;
        };
        // Doba musí začínat hned za „na“, jinak „za“ zbude.
        let is_later = found.rest.first().is_some_and(|w| w == "za");
        if found.day.is_some() || !crate::guard::is_duration(&length) || is_later {
            return None;
        }
        // „Na hodinu a čtvrt“: přečetl se jen kus.
        let partly = found.rest.iter().any(|w| {
            let word = normalize(w);
            word.first().is_some_and(|w| w == "a")
                || when::number(&word).is_some()
                || crate::guard::is_duration(w)
        });
        if partly {
            return None;
        }
        let label = words[..at].iter().copied();
        let label = label.chain(found.rest.iter().map(String::as_str));
        let small =
            |w: &&str| ["na", "pro", "s", "za", "k"].contains(&normalize(w).concat().as_str());
        let label: Vec<&str> = label.skip_while(small).collect();
        Some(Local::Do(Action::Timer {
            seconds: u32::try_from(when.at - now.stamp()).ok()?,
            label: tidy(&label),
        }))
    })
}

/// Kolik budíků nebo událostí smí založit jedna věta.
const MOST_TIMES: usize = 5;

fn too_many() -> Option<Local> {
    let said = say!(
        "Najednou jich založím nejvýš {MOST_TIMES}.",
        "I can create at most {MOST_TIMES} of them at once."
    );
    Some(Local::Say(said))
}

/// Den nebo opakování v kusu věty, bez hodiny: „v pátek“, „každý den“. A kde končí.
fn day_in(piece: &str, now: Now) -> Option<(String, usize)> {
    let words: Vec<&str> = piece.split_whitespace().collect();
    (1..=words.len().min(5)).rev().find_map(|len| {
        (0..=words.len() - len).find_map(|from| {
            let said = words[from..from + len].join(" ");
            let found = when::details(&said, now, false);
            let repeats = match &found.found {
                when::Found::At(w) => w.repeat != when::Repeat::Jednou,
                when::Found::Unsupported => true,
                _ => false,
            };
            let is_day = !found.timed && found.rest.is_empty() && (found.day.is_some() || repeats);
            is_day.then_some((said, from + len))
        })
    })
}

/// Časy z výčtu. Kus bez dne ho má od předchozího, první kusy i ze samého konce věty.
fn times(rest: &str, now: Now) -> Vec<String> {
    let mut pieces = wording::split_names(rest);
    let days: Vec<_> = pieces.iter().map(|p| day_in(p, now)).collect();
    let mut day = match (days.first(), days.last(), pieces.last()) {
        (Some(None), Some(Some((day, end))), Some(last))
            if *end == last.split_whitespace().count() =>
        {
            Some(day.clone())
        }
        _ => None,
    };
    for (piece, own) in pieces.iter_mut().zip(days) {
        match (own, &day) {
            (Some((own, _)), _) => day = Some(own),
            (None, Some(day)) => *piece += &format!(" {day}"),
            (None, None) => {}
        }
    }
    pieces
}

/// „Nastav budík na sedm a na osm“. `None`, když věta nemá víc časů.
fn several_reminders(start: &str, rest: &str, now: Now) -> Option<Local> {
    let pieces = times(rest, now);
    let is_alarm = reminders::is_alarm(start);
    let timed = |piece: &String| when::details(piece, now, is_alarm).clock.is_some();
    if pieces.len() < 2 || !pieces.iter().all(timed) {
        return None;
    }
    if pieces.len() > MOST_TIMES {
        return too_many();
    }
    let mut actions = Vec::new();
    for piece in &pieces {
        let text = format!("{start} {piece}");
        match on_reminder(reminders::request(&text, None, now)?, &text, now) {
            Local::Do(action) => actions.push(action),
            // Jeden čas už minul nebo ho nejde opakovat. Bez něj se nezaloží ani ostatní.
            other => return Some(other),
        }
    }
    all(actions)
}

/// „Schůzku s Janem zítra v deset a v pátek v devět“
fn several_events(head: &str, rest: &str, new: &wording::Creating, now: Now) -> Option<Local> {
    let pieces = times(rest, now);
    let [first, others @ ..] = &pieces[..] else {
        return None;
    };
    let timing = |piece: &String| crate::agenda::timing(piece, now);
    let is_at = |piece: &String| matches!(timing(piece).0, crate::agenda::Timing::At(_));
    if others.is_empty() || !pieces.iter().all(is_at) {
        return None;
    }
    let one = match head.contains("sch") {
        true => "přidej schůzku",  // jen česky: povel
        false => "přidej událost", // jen česky: povel
    };
    let head = if new.many { one } else { head };
    // Další časy téže události, nebo další události.
    let same = others.iter().all(|piece| timing(piece).1.is_empty());
    if !same && !new.many {
        return None;
    }
    if pieces.len() > MOST_TIMES {
        return too_many();
    }
    let name = match same {
        true => timing(first).1.join(" "),
        false => String::new(),
    };
    let event = |(i, piece): (usize, &String)| {
        let name = if i == 0 { "" } else { &name };
        only_action(agenda::new_event(&format!("{head} {name} {piece}"), now))
    };
    all(pieces
        .iter()
        .enumerate()
        .map(event)
        .collect::<Option<_>>()?)
}

/// Opakování a infinitiv bez slovesa a druhu: „každý den v osm vzít léky“ se připomene,
/// „každé pondělí vynést koš“ hodinu nemá a je to úkol.
fn guessed(text: &str, tools: &Tools, now: Now) -> Option<Local> {
    const STATEMENT: &[&str] = &["je", "jsou", "neni", "by", "bych"];
    if crate::guard::is_question(text) || is_negated(text) {
        return None;
    }
    let polite = |w: &&str| {
        ["luno", "luna", "hej", "prosim", "a", "tak"].contains(&normalize(w).concat().as_str())
    };
    let words: Vec<&str> = text.split_whitespace().skip_while(polite).collect();
    let text = tidy(&words);
    let found = when::details(&text, now, false);
    let mut rest = found.rest.iter();
    // „Třikrát týdně“ umí jen návyk.
    let is_other = |w: &String| {
        let word = normalize(w).concat();
        STATEMENT.contains(&word.as_str()) || word.ends_with("krat")
    };
    if !wording::is_infinitive(rest.next()?) || rest.any(is_other) {
        return None;
    }
    match found.found {
        when::Found::At(w) if w.repeat == when::Repeat::Jednou => return None,
        when::Found::At(_) if found.timed => {
            let text = format!("připomeň mi {text}"); // jen česky: povel
            let request = reminders::request(&text, tools.reminders.last(), now)?;
            return Some(on_reminder(request, &text, now));
        }
        when::Found::At(_) | when::Found::Unsupported => {}
        _ => return None,
    }
    let is_repeated = crate::tasks::read(&text, now).every.is_some();
    is_repeated.then_some(Local::Do(Action::AddTask(text)))
}

/// Slova povelu bez zdvořilostí a vaty: „dobře, tak mi ho prosím otevři znovu“.
pub fn command_words(text: &str) -> Vec<String> {
    kept_words(text).into_iter().map(|(w, _)| w).collect()
}

/// Totéž i s pořadím slova v původní větě.
fn kept_words(text: &str) -> Vec<(String, usize)> {
    let mut words: Vec<(String, usize)> = text
        .split_whitespace()
        .enumerate()
        .flat_map(|(i, raw)| normalize(raw).into_iter().map(move |w| (w, i)))
        .collect();
    words.retain(|(w, _)| !["luno", "luna", "prosim", "te", "mi"].contains(&w.as_str()));
    let lead = words
        .iter()
        .take_while(|(w, _)| {
            [
                "dobre", "dobra", "tak", "hele", "no", "jo", "ano", "ok", "a", "jeste", "ted",
                "hned", "muzes", "muzete", "umis", "umite", "dokazes", "mohl", "mohla", "bis",
            ]
            .contains(&w.as_str())
        })
        .count();
    words.drain(..lead);
    while words.last().is_some_and(|(w, _)| {
        [
            "znovu", "opet", "zase", "hned", "ted", "jeste", "jednou", "uz",
        ]
        .contains(&w.as_str())
    }) {
        words.pop();
    }
    words
}

/// „Spáruj telefon“, „chci udělat propojení s telefonem“, „neobjevil se mi kód pro telefon“
fn is_pairing(text: &str) -> bool {
    let words = normalize(text);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    let phone = ["telefon", "mobil"];
    if !has(&phone) || words.len() > 14 || is_negated(text) {
        return false;
    }
    // „Přidej telefon do úkolů“ je něco jiného, u obecných sloves nesmí nic následovat.
    if matches!(
        &words.iter().map(String::as_str).collect::<Vec<_>>()[..],
        ["pripoj" | "pridej", rest @ ..]
            if rest.iter().all(|w| phone.contains(w) || ["muj", "novi"].contains(w))
    ) {
        return true;
    }
    // Propojení s telefonem je i program z Windows, telefon se páruje i s jinými přístroji.
    let elsewhere = [
        "otevri",
        "spust",
        "zapni",
        "zavri",
        "televi",
        "sluchat",
        "bluetooth",
        "reprodukt",
        "aut",
        "hodink",
        "tiskar",
        "uz",
        "rozpoj",
        "odpoj",
        "zrus",
    ];
    has(&["sparuj", "sparov", "propoj", "sparuv"]) && !has(&elsewhere)
        || has(&["kod"])
            && has(&["ukaz", "zobraz", "neobjev", "nevidim", "chci"])
            && !has(&elsewhere)
}

/// Slova za slovesem: „odinstaluj mi prosím hru“ → „hru“.
fn after_verb(text: &str, verbs: &[&str], skip: &[&str]) -> Option<String> {
    let words = command_words(text);
    let (verb, rest) = words.split_first()?;
    if !verbs.contains(&verb.as_str()) {
        return None;
    }
    let skipped = rest
        .iter()
        .take_while(|w| skip.contains(&w.as_str()))
        .count();
    Some(rest[skipped..].join(" "))
}

/// Slova pro hledání připomínky. „8:05“ a „24. 12.“ zůstanou, jak zazněly, jinak by to
/// nebyl čas a datum.
fn reminder_query(text: &str, words: &[(String, usize)]) -> Vec<String> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let mut query = Vec::new();
    for (n, (word, at)) in words.iter().enumerate() {
        let mut said = raw[*at].trim_matches(|c: char| !c.is_alphanumeric() && c != '.');
        let dotted = said.contains('.') && said.starts_with(|c: char| c.is_ascii_digit());
        if said.contains(':') {
            said = said.trim_end_matches('.');
        } else if !dotted {
            query.push(word.clone());
            continue;
        }
        if n == 0 || words[n - 1].1 != *at {
            query.push(said.into());
        }
    }
    query
}

/// „Smaž připomínky koš a léky“, „smaž druhou“, „odstraň projekt Dům“. Jedno jméno, které
/// umí starší pravidlo, mu nechá.
fn removal(text: &str, tools: &Tools, now: Now, is_chain: bool) -> Option<Local> {
    let words = kept_words(text);
    let ((verb, _), rest) = words.split_first()?;
    let from = rest.first()?.1;
    let negated = rest
        .iter()
        .any(|(w, _)| ["ne", "nechci", "nedelej"].contains(&w.as_str()));
    if !reminders::CANCEL.contains(&verb.as_str()) || negated || crate::guard::is_question(text) {
        return None;
    }
    let mut raw: Vec<&str> = text.split_whitespace().collect();
    // Zdvořilost na konci do názvu nepatří: „smaž úkol mléko, prosím.“
    raw.truncate(before_courtesy(&raw));
    let which = tidy(raw.get(from..).unwrap_or_default());
    let said: Vec<String> = which.split(' ').map(String::from).collect();
    let plain: Vec<String> = said.iter().map(|w| normalize(w).concat()).collect();
    if plain.iter().any(|w| w.starts_with("kalendar")) {
        return None;
    }
    // „Na 24. 12.“ a „v 8:00“ jsou čas, ne pořadí.
    let dated = said.iter().enumerate().any(|(i, w)| {
        let number = plain[i].starts_with(|c: char| c.is_ascii_digit());
        let after_time = i > 0 && ["na", "v", "ve", "za"].contains(&plain[i - 1].as_str());
        number && (after_time || w.contains(['.', ':']) && w.trim_end_matches('.') != plain[i])
    });
    let sel = Selection::read(&said, now);
    let remove = |kind| {
        Some(Local::Do(Action::RemoveItems {
            kind,
            which: which.clone(),
        }))
    };
    let Some(at) = plain.iter().position(|w| wording::kind_of(w).is_some()) else {
        // „Smaž druhou“ po výpisu. „Zruš tu druhou“ patří zazněvším připomínkám.
        let listed = tools.listed(None)?;
        let counts = !sel.order.is_empty()
            && sel.names.is_empty()
            && !dated
            && !["tu", "ji"].contains(&plain[0].as_str())
            && !matches!(listed.kind, Kind::Timer | Kind::Watch);
        return counts.then(|| remove(listed.kind)).flatten();
    };
    let (kind, _) = wording::kind_of(&plain[at])?;
    let selects = |w: &String| {
        let word = std::slice::from_ref(w);
        wording::is_small(w)
            || wording::is_repeating(w)
            || Selection::read(word, now).names.is_empty()
    };
    // „Zruš poradu a schůzku s Petrem“: před druhem smí být jen další událost.
    let listed_before = kind == Kind::Event && at > 0 && plain[at - 1] == "a";
    if matches!(kind, Kind::Timer | Kind::Watch)
        || !(plain[..at].iter().all(selects) || listed_before)
    {
        return None;
    }
    // „Smaž úkol mléko a zesil“ jsou dva povely, „zavřít okno a zamknout“ je název.
    let after = tidy(raw.get(from + at + 1..).unwrap_or_default());
    if is_chain {
        let all = tools.items(kind, now);
        let named = all
            .iter()
            .any(|i| normalize(&i.entry.name) == normalize(&after));
        return named.then(|| remove(kind)).flatten();
    }
    let (by_day, by_part) = sel.timed();
    let reminderish = matches!(kind, Kind::Reminder | Kind::Alarm);
    if dated && (reminderish || kind == Kind::Event) {
        return None;
    }
    let special = !sel.order.is_empty()
        || sel.names.len() > 1
        || sel.names.is_empty()
            && (sel.repeating || by_part || by_day && (!reminderish || sel.many));
    if special {
        return remove(kind);
    }
    let one = (!after.is_empty() && !sel.all).then_some(after);
    let action = match kind {
        Kind::Routine => return one.and_then(|_| remove(kind)),
        Kind::Note => return (!sel.names.is_empty()).then(|| remove(kind)).flatten(),
        Kind::Event => {
            let sentence = format!("zruš {which}"); // jen česky: povel
            return (!sel.names.is_empty())
                .then(|| agenda::agenda(&sentence, tools, now))
                .flatten();
        }
        Kind::Task => Action::EditTask {
            task: one?,
            change: "smazat".into(),
        },
        Kind::Habit => Action::Habit(crate::habits::Ask::Remove(one?)),
        Kind::Project => Action::Project(crate::projects::Ask::Remove(one?)),
        _ => return None,
    };
    Some(Local::Do(action))
}

/// „Zruš zítřejší připomínku na zubaře“, „smaž mi budík na sedm“
fn cancel_reminder(text: &str) -> Option<Local> {
    let words = kept_words(text);
    let ((verb, _), rest) = words.split_first()?;
    let has = |starts: &[&str]| {
        rest.iter()
            .any(|(w, _)| starts.iter().any(|s| w.starts_with(s)))
    };
    let negated = rest
        .iter()
        .any(|(w, _)| ["ne", "nechci", "nedelej"].contains(&w.as_str()));
    if !reminders::CANCEL.contains(&verb.as_str())
        || negated
        || crate::guard::is_question(text)
        || has(&["kalendar"])
    {
        return None;
    }
    let is_day = |w: &str| reminders::day_named(w).is_some();
    let lead = rest
        .iter()
        .take_while(|(w, _)| {
            ["tu", "tuhle", "tuto", "moji", "moje", "ti"].contains(&w.as_str()) || is_day(w)
        })
        .count();
    let (what, _) = rest.get(lead)?;
    let alarm = what == "budik";
    if !alarm && !["pripominku", "pripominki"].contains(&what.as_str())
        // Budík v hodinách telefonu není připomínka.
        || alarm && has(&["telefon", "mobil"])
    {
        return None;
    }
    if alarm && let (bare, Some(false)) = crate::on_phone::without_place(text) {
        return cancel_reminder(&bare);
    }
    let mut about = &rest[lead + 1..];
    if let [(first, _), more @ ..] = about
        && first == "na"
        && !alarm
    {
        about = more;
    }
    let days = rest[..lead].iter().filter(|(w, _)| is_day(w));
    let mut query: Vec<String> = days.map(|(w, _)| w.clone()).collect();
    query.extend(alarm.then(|| what.clone()));
    query.extend(reminder_query(text, about));
    Some(Local::Do(Action::CancelReminder(query.join(" "))))
}

/// „Zruš ji“, „zruš tu druhou“ nebo „smaž tu zítřejší“ hned po tom, co připomínky zazněly
fn cancel_mentioned(text: &str, tools: &Tools) -> Option<Local> {
    let ids = tools.mentioned_reminders();
    let mut words = kept_words(text);
    // Jen tady: jinde se „please“ píše do okna i do názvů.
    words.retain(|(w, _)| w != "please");
    let ((verb, _), rest) = words.split_first()?;
    if ids.is_empty()
        || !["zrus", "zruste", "smaz", "smazte", "cancel", "delete"].contains(&verb.as_str())
        || crate::guard::is_question(text)
    {
        return None;
    }
    let (lead, rest) = rest.split_first()?;
    let cancel = |query: String| Some(Local::Do(Action::CancelReminder(query)));
    match (lead.0.as_str(), rest) {
        // Víc připomínek najde i prázdný dotaz a Luna se zeptá.
        ("ji" | "it", []) if ids.iter().all(|id| *id == ids[0]) => cancel(ids[0].clone()),
        ("ji" | "it", []) => cancel(String::new()),
        ("tu", [_, ..]) => {
            if let [(word, _)] = rest
                && let Some(at) = reminders::position(word, ids.len())
            {
                return cancel(ids.get(at)?.clone());
            }
            let query = reminder_query(text, rest).join(" ");
            let now = Now::local();
            if !reminders::is_time(&query, now) {
                return None;
            }
            match tools.reminders.narrow(&query, &ids, now)[..] {
                [only] => cancel(ids[only].clone()),
                _ => cancel(query),
            }
        }
        _ => None,
    }
}

/// „Zruš časovač na těsto“, „vypni všechny časovače“
fn cancel_timer(text: &str, tools: &Tools) -> Option<Action> {
    let words = kept_words(text);
    let ((verb, _), rest) = words.split_first()?;
    if !(reminders::CANCEL.contains(&verb.as_str()) || verb == "vipni")
        || crate::guard::is_question(text)
        || crate::guard::split(text)
            .as_deref()
            .is_some_and(crate::guard::is_chain)
    {
        return None;
    }
    let is_order = |w: &str| w.starts_with("posledni") || reminders::position(w, 9).is_some();
    let lead = rest
        .iter()
        .take_while(|(w, _)| {
            ["ten", "tu", "ti", "muj", "moje", "moji", "uz"].contains(&w.as_str())
                || wording::is_all(w)
                || is_order(w)
        })
        .count();
    let (what, _) = rest.get(lead)?;
    let (Kind::Timer, many) = wording::kind_of(what)? else {
        return None;
    };
    let order = rest[..lead].iter().find(|(w, _)| is_order(w));
    let all = rest[..lead].iter().any(|(w, _)| wording::is_all(w));
    let mut after = &rest[lead + 1..];
    // Vedlejší věta k názvu nepatří: „…časovač, co běží“. Schovává-li název, větu neznáme.
    const CLAUSE: [&str; 6] = ["co", "kteri", "ktera", "kterej", "protoze", "kdiz"];
    if let Some(at) = after.iter().position(|(w, _)| CLAUSE.contains(&w.as_str())) {
        if after[at..].iter().any(|(w, _)| w == "na" || w == "pro") {
            return None;
        }
        after = &after[..at];
    }
    let polite = |w: &(String, usize)| is_courtesy(&w.0);
    after = &after[after.iter().take_while(|w| polite(w)).count()..];
    after = &after[..after.len() - after.iter().rev().take_while(|w| polite(w)).count()];
    let mut named = false;
    if let [(first, _), more @ ..] = after
        && (first == "na" || first == "pro")
    {
        after = &more[more.iter().take_while(|w| polite(w)).count()..];
        named = true;
    }
    // Časovač v telefonu se ruší v jeho Hodinách.
    let on_phone = |w: &str| w.starts_with("telefon") || w.starts_with("mobil");
    if after.len() > 4 || after.iter().any(|(w, _)| on_phone(w)) {
        return None;
    }
    if let Some((order, _)) = order {
        return after.is_empty().then(|| Action::CancelTimer(order.clone()));
    }
    if all || many {
        return after.is_empty().then_some(Action::CancelTimers);
    }
    let which = match (after.first(), after.last()) {
        (Some(&(_, from)), Some(&(_, to))) => {
            let raw: Vec<&str> = text.split_whitespace().collect();
            tidy(&raw[from..=to])
        }
        _ => String::new(),
    };
    // Bez „na“ je to název, jen když takový časovač běží. „Na vajíčka a těsto“ jsou dva
    // časovače, i to je jeden název, jen když takový běží.
    let joined = after.iter().any(|(w, _)| w == "a");
    let known = which.is_empty()
        || named && !joined
        || !tools.timers_called(&which, Now::local()).is_empty();
    known.then_some(Action::CancelTimer(which))
}

/// „Odinstaluj Spotify“
fn uninstall(text: &str) -> Option<Local> {
    let name = after_verb(
        text,
        &["odinstaluj", "odinstalovat", "odinstalujte"],
        &["program", "aplikaci", "hru"],
    )?;
    let words = name.split_whitespace().count();
    // Delší věta může obsahovat i něco dalšího.
    ((1..=5).contains(&words) && !is_negated(text) && !name.split(' ').any(|w| w == "a"))
        .then_some(Local::Do(Action::Uninstall(name)))
}

const OPEN: [&str; 8] = [
    "otevri", "otevrit", "spust", "spustit", "zapni", "zapnout", "pust", "pustit",
];
const CLOSE: [&str; 7] = [
    "zavri", "zavrit", "ukonci", "ukoncit", "vipni", "vipnout", "zabij",
];
const APP_WORDS: &[&str] = &["aplikaci", "program", "ten", "tu", "okno"];

/// Co z řečeného jména udělá název aplikace.
type Named<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Aplikace podle jména ve větě, nebo ta, o které byla řeč: „otevři ho“.
fn named_app(text: &str, name: &str, tools: &Tools) -> Option<String> {
    if ["ho", "ji", "jej"].contains(&name) {
        return known_app(tools);
    }
    tools.app_said(&said_name(text, name)?)
}

/// Aplikace, o které byla řeč. Tu uživatel nijak nejmenoval, takže odhad to není.
fn known_app(tools: &Tools) -> Option<String> {
    let app = tools.last_app()?;
    tools.app_said(&app);
    Some(app)
}

/// Jméno, jak ve větě zaznělo. `name` je bez diakritiky, viz [`command_words`]. `None`, když
/// to jméno aplikace být nemůže.
fn said_name(text: &str, name: &str) -> Option<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    // „Pusť to“ není aplikace Microsoft To Do.
    if !(1..=4).contains(&words.len()) || ["to", "tohle", "neco", "ho", "ji", "jej"].contains(&name)
    {
        return None;
    }
    let is_part = |raw: &&str| {
        let plain = normalize(raw);
        !plain.is_empty() && plain.iter().all(|w| words.contains(&w.as_str()))
    };
    let raw: Vec<&str> = text.split_whitespace().filter(is_part).collect();
    let said = tidy(&raw);
    // Slovo, které je ve větě víckrát, by se do jména připletlo.
    Some(match normalize(&said) == words {
        true => said,
        false => name.into(),
    })
}

/// Povel pro aplikaci nebo záložku, jejíž jméno pravidla neznají. Nese ho, jak zaznělo, a co
/// se mu podobá, řekne až [`Tools::resolve`].
pub fn nearly(text: &str, tools: &Tools) -> Option<Action> {
    if crate::guard::is_question(text) {
        return None;
    }
    let named = |name: &str| said_name(text, name);
    let local = app_volume(text, &named)
        .or_else(|| arrange(text, &named, tools))
        .or_else(|| open_app(text, &named))
        .or_else(|| close_app(text, &named, tools))?;
    let Local::Do(action) = local else {
        return None;
    };
    // „Zavři Word a ulož to“ je jeden povel, jinak by se druhý nebo odklad ztratil.
    let joined = crate::guard::is_risky(text) || crate::guard::split(text).is_some();
    if joined && !matches!(action, Action::CloseAnd { .. }) {
        return None;
    }
    // „Zavři Spotify v pět“: krátká slova by hledání jména přeskočilo a zavřelo by se hned.
    if crate::when::find(text, Now::local(), false).0 != crate::when::Found::Nothing {
        return None;
    }
    let Action::Window {
        app: Some(name),
        place: Place::Front,
    } = &action
    else {
        return Some(action);
    };
    // „Přepni na jutub“ může být i záložka.
    let page = Action::Tab(Tabs::Go(Which::Named(name.clone())));
    let is_page =
        tools.resolve(&action) == Resolved::Nothing && tools.resolve(&page) != Resolved::Nothing;
    Some(if is_page { page } else { action })
}

/// Jméno, které uživatel řekl za „otevři“ nebo „zavři“, ať už aplikace existuje, nebo ne.
pub fn said_app(text: &str) -> Option<String> {
    after_verb(text, &OPEN, APP_WORDS)
        .or_else(|| after_verb(text, &CLOSE, APP_WORDS))
        .filter(|name| !name.is_empty())
}

/// „Otevři Spotify“. Když aplikaci s jistotou nenajde, nechá větu na modelu.
fn open_app(text: &str, named: Named) -> Option<Local> {
    let name = after_verb(text, &OPEN, APP_WORDS)?;
    if is_negated(text) {
        return None;
    }
    Some(Local::Do(Action::OpenApp(named(&name)?)))
}

/// „Otevři Word a Excel“ jsou dva povely, když obě aplikace existují.
pub fn both_apps(text: &str, tools: &Tools) -> Option<Vec<String>> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let joint = words.iter().position(|w| normalize(w) == ["a"])?;
    let (first, second) = (words[..joint].join(" "), words[joint + 1..].join(" "));
    let verb = words[..joint]
        .iter()
        .find(|w| crate::guard::is_command(w))?;
    let second = format!("{verb} {second}");
    (find(&first, tools).is_some() && find(&second, tools).is_some()).then(|| vec![first, second])
}

/// „Dej ho doleva“ po „otevři Word“ → „dej Word doleva“. `None`, když věta neříká, koho.
///
/// Zájmeno se bere jen hned za slovesem. Dál ve větě patří k textu nebo k názvu úkolu.
pub fn with_thing(part: &str, thing: Option<&str>) -> Option<String> {
    let same = || Some(part.to_string());
    let words = kept_words(part);
    let Some(((verb, _), rest)) = words.split_first() else {
        return same();
    };
    let small = ["zvuk", "na", "v", "u", "hned", "ted", "jeste", "zase"];
    let next = rest
        .iter()
        .find(|(w, _)| !APP_WORDS.contains(&w.as_str()) && !small.contains(&w.as_str()));
    let Some((pronoun, at)) = next.filter(|(w, _)| ["ho", "ji", "jej", "to"].contains(&w.as_str()))
    else {
        return same();
    };
    let is_to = pronoun == "to";
    let has = |starts: &[&str]| starts.iter().any(|s| verb.starts_with(s));
    let other = [
        "uloz", "vloz", "kopiruj", "zkopiruj", "vijmi", "vrat", "ocisluj",
    ];
    if crate::guard::is_writing(part) || (is_to && has(&other)) {
        return same();
    }
    let Some(thing) = thing else {
        // Zavřít by se mohla aplikace z minulé řeči.
        let closes = has(&["zavr", "zavir", "ukonc", "vipn", "zabij"]);
        return (is_to && !closes).then(|| part.to_string());
    };
    // „Dej to hlasitěji“ a „sjeď to dolů“ nemluví o aplikaci.
    let other = [
        "hlasiteji",
        "tiseji",
        "potiseji",
        "nahlas",
        "potichu",
        "dolu",
        "nahoru",
        "niz",
        "nize",
        "vis",
        "vise",
        "dal",
    ];
    if is_to && rest.iter().any(|(w, _)| other.contains(&w.as_str())) {
        return same();
    }
    let mut said: Vec<&str> = part.split_whitespace().collect();
    said[*at] = thing;
    // „To okno“ je aplikace celé.
    let window = rest.iter().find(|(w, i)| *i == at + 1 && w == "okno");
    if let Some((_, window)) = window.filter(|_| is_to) {
        said.remove(*window);
    }
    Some(said.join(" "))
}

/// „Zapni anonymní režim“, „nic si neukládej“, „konec anonymního režimu“
///
/// Bere jen věty, ve kterých není nic jiného. „Anonymní režim v Chromu“ je o prohlížeči.
fn anonymous(text: &str, is_on: bool) -> Option<Local> {
    let words = normalize(text);
    let starts = |w: &str, parts: &[&str]| parts.iter().any(|p| w.starts_with(p));
    let has = |parts: &[&str]| words.iter().any(|w| starts(w, parts));
    const MODE: &[&str] = &["anonim", "inkognit", "soukrom", "privatni"];
    const STORE: &[&str] = &["uklad", "zapisov", "zapisuj", "zaznamenav"];
    const ON: &[&str] = &[
        "zapn", "zapin", "prejd", "prepn", "spust", "aktivuj", "chci", "bud", "dej", "nastav",
    ];
    const OFF: &[&str] = &[
        "vipn", "vipin", "konec", "konci", "ukonc", "zrus", "skonc", "opust", "deaktiv", "odejd",
    ];
    const ASK: &[&str] = &[
        "jsi", "jsme", "jsem", "je", "mas", "bezi", "co", "jak", "funguje",
    ];
    const REST: &[&str] = &[
        "rezim", "mod", "se", "do", "na", "v", "ve", "ted", "si", "mi", "to", "nam", "prosim", "z",
        "ze", "s", "a", "uz", "zase", "zpatk", "nic", "me", "co", "rikam", "reknu", "o", "tento",
        "ten", "tenhle", "chvil", "informac", "dal", "muzes", "te", "tebe", "zpet", "pri", "zadne",
        "nase", "rozhovor", "tohle", "ode", "od",
    ];
    let negated = |w: &str| {
        w.strip_prefix("ne")
            .is_some_and(|w| starts(w, STORE) || starts(w, &["zapis", "uloz", "zaznamen"]))
    };
    let known = |w: &str| {
        negated(w)
            || starts(w, MODE)
            || starts(w, STORE)
            || starts(w, ON)
            || starts(w, OFF)
            || ASK.contains(&w)
            || REST.iter().any(|r| {
                if r.len() > 3 {
                    w.starts_with(r)
                } else {
                    w == *r
                }
            })
            || starts(w, &["prestan"])
    };
    if words.len() > 10 || !words.iter().all(|w| known(w)) {
        return None;
    }
    if has(MODE) {
        // Samotné „soukromí“ nebo „soukromý rozhovor“ povelem není.
        let named = has(&["anonim", "inkognit"]) || has(&["rezim", "mod"]);
        if !named || (is_negated(text) && !has(ON)) {
            return None;
        }
        if has(OFF) {
            return Some(Local::Anonymous(false));
        }
        if !has(ON) && words.iter().any(|w| ASK.contains(&w.as_str())) {
            let state = match is_on {
                true => Text("zapnutý", "on"),
                false => Text("vypnutý", "off"),
            }
            .now();
            return Some(Local::Say(say!(
                "Anonymní režim je {state}. Když je zapnutý, neukládám, co říkáte, a neučím se z \
                 toho. Těžší otázky ale dál posílám Claudovi.",
                "Incognito mode is {state}. When it is on, I do not store what you say and I do not \
                 learn from it. I still send harder questions to Claude."
            )));
        }
        return (!is_negated(text)).then_some(Local::Anonymous(true));
    }
    // „Neukládej to“ může patřit k rozdělané práci, proto „nic“, „teď“ nebo „o mně“.
    let stop = words.iter().any(|w| negated(w)) && has(&["nic", "zadne", "informac", "ted"]);
    if stop || (has(&["prestan"]) && has(STORE)) {
        return Some(Local::Anonymous(true));
    }
    (is_on && has(&["zase", "uz", "muzes"]) && has(STORE) && !is_negated(text))
        .then_some(Local::Anonymous(false))
}

/// Pozdrav a poděkování. Malý model v nich dělal chyby a říkal pořád totéž.
fn courtesy(text: &str, tools: &Tools) -> Option<String> {
    let words = normalize(text);
    let words: Vec<_> = words
        .iter()
        .filter(|w| !["luno", "luna"].contains(&w.as_str()))
        .collect();
    let joined = words
        .iter()
        .map(|w| w.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let is = |list: &[&str]| list.contains(&joined.as_str());
    let settings = tools.db.store().get();
    let friend = settings.styl == Style::Kamarad;
    let now = Now::local();
    let pick = |list: &[Text]| {
        let at = now.stamp().unsigned_abs() as usize % list.len();
        list[at].now().to_string()
    };
    if is(&[
        "diki",
        "dik",
        "diki moc",
        "dekuji",
        "dekuji moc",
        "dekuju",
        "dekuju moc",
        "moc diki",
        "super diki",
        "skvele diki",
    ]) {
        return Some(pick(if friend {
            &[
                Text(
                    "Není zač, účet pošlu později.",
                    "No problem, I will send the bill later.",
                ),
                Text("Rádo se stalo.", "You are welcome."),
                Text(
                    "Od toho tu jsem. A od hlídání časovačů.",
                    "That is what I am here for. And for watching timers.",
                ),
                Text("Maličkost.", "It was nothing."),
            ]
        } else {
            &[
                Text("Rádo se stalo.", "You are welcome."),
                Text("Není zač.", "Not at all."),
                Text("K službám.", "At your service."),
                Text("Bylo mi potěšením.", "It was my pleasure."),
            ]
        }));
    }
    if is(&[
        "jak se mas",
        "jak se dneska mas",
        "jak se dnes mas",
        "ahoj jak se mas",
        "ahoj jak se dneska mas",
        "jak se vede",
        "jak to jde",
    ]) {
        return Some(pick(if friend {
            &[
                Text(
                    "Výborně, všechna jádra běží a nikdo mě zatím nerestartoval.",
                    "Great, all cores are running and nobody has restarted me yet.",
                ),
                Text(
                    "Skvěle. Teplota v normě, nálada taky.",
                    "Fine. Temperature is normal, and so is my mood.",
                ),
                Text(
                    "Nemůžu si stěžovat, tuhle funkci mi nikdo nenaprogramoval.",
                    "I cannot complain, nobody has programmed that feature into me.",
                ),
            ]
        } else {
            &[
                Text(
                    "Děkuji za optání, všechny systémy běží.",
                    "Thank you for asking, all systems are running.",
                ),
                Text(
                    "Výborně, děkuji. Co pro vás mohu udělat?",
                    "Very well, thank you. What can I do for you?",
                ),
                Text("Bez závad, děkuji.", "No faults, thank you."),
            ]
        }));
    }
    if is(&[
        "ahoj",
        "nazdar",
        "cau",
        "zdravim",
        "dobri den",
        "dobri vecer",
        "jsem zpatki",
        "uz jsem tu",
        "jsem tu",
    ]) {
        let hello = match now.hour {
            18.. | 0..=3 => Text("Dobrý večer", "Good evening"),
            4..=9 => Text("Dobré ráno", "Good morning"),
            _ => Text("Dobrý den", "Hello"),
        }
        .now();
        let name = settings.osloveni.trim();
        let name = if name.is_empty() {
            String::new()
        } else {
            format!(", {name}")
        };
        // Navázat na minule, když je na co.
        let last = tools.db.topics().ok().and_then(|t| t.into_iter().next());
        return Some(match last {
            Some(last) => {
                let topic = last.trim_end_matches(['.', '?', ' ']);
                say!(
                    "{hello}{name}. Naposledy jsme řešili: {topic}.",
                    "{hello}{name}. Last time we talked about: {topic}."
                )
            }
            None => format!("{hello}{name}."),
        });
    }
    None
}

/// „Odškrtni účetní“, „moje město je Brno“
fn errands(text: &str) -> Option<Local> {
    if is_negated(text) {
        return None;
    }
    if let Some(rest) = after_verb(
        text,
        &["odskrtni", "odskrtnout", "splneno", "splnil", "splnila"],
        &["jsem", "uz", "si"],
    ) && !["", "ukol"].contains(&rest.as_str())
    {
        return Some(Local::Do(Action::TaskDone(original(
            text,
            rest.split_whitespace().count(),
            false,
        ))));
    }
    let words = normalize(text);
    let raw: Vec<&str> = text.split_whitespace().collect();
    // Čísla a pomlčky by posunuly pořadí slov.
    if words.len() != raw.len() {
        return None;
    }
    let after = |start: &[&str]| {
        (words.len() > start.len() && start.iter().zip(&words).all(|(s, w)| s == w))
            .then(|| &raw[start.len()..])
    };
    if let Some(name) = after(&["oslovuj", "me"]).filter(|n| n.len() <= 3) {
        return Some(Local::Do(Action::SetAddress(tidy(name))));
    }
    // „Říkej mi vtipy“ není oslovení, jméno pozná velké písmeno.
    if let Some(name) = after(&["rikej", "mi"]).filter(|n| n.len() <= 2)
        && (name[0].starts_with(char::is_uppercase)
            || [
                "pane", "sefe", "mistre", "kapitane", "doktore", "pani", "slecno",
            ]
            .contains(&words[2].as_str()))
    {
        return Some(Local::Do(Action::SetAddress(tidy(name))));
    }
    let city = after(&["moje", "mesto", "je"]).filter(|c| c.len() <= 4)?;
    Some(Local::Do(Action::SetCity(tidy(city))))
}

/// Posledních `last` slov povelu v původním znění, s háčky, velkými písmeny i slovy, která
/// [`command_words`] vynechává: „přidej úkol koupit mi mléko“. `whole` = až do konce věty.
fn original(text: &str, last: usize, whole: bool) -> String {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let kept = kept_words(text);
    let Some(&(_, from)) = kept.get(kept.len().saturating_sub(last)) else {
        return String::new();
    };
    let to = match kept.last() {
        Some((_, end)) if !whole => end + 1,
        _ => raw.len(),
    };
    tidy(&raw[from..to])
}

fn tidy(words: &[&str]) -> String {
    words
        .join(" ")
        .trim_end_matches(['.', '!', '?', ',', ' '])
        .to_string()
}

/// „Přepni na další záložku“, „zavři tuhle kartu“, „jaké mám otevřené záložky“
fn tab(text: &str) -> Option<Local> {
    if is_negated(text) {
        return None;
    }
    let words = command_words(text);
    let is_tab = |w: &str| {
        w.starts_with("zalozk")
            || w == "zalozek"
            || [
                "karta", "kartu", "karti", "karte", "karet", "tab", "tabu", "tabi",
            ]
            .contains(&w)
    };
    let at = words.iter().position(|w| is_tab(w))?;
    let go = |step| Some(Local::Do(Action::Tab(step)));
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    // „Přidej do záložek“, „grafická karta“ a „platební karta“ jsou něco jiného.
    if words.len() > 12
        || has(&[
            "pridej", "uloz", "grafick", "platebn", "kreditn", "sim", "pamet", "zvukov",
        ])
        || words.iter().any(|w| ["pak", "potom"].contains(&w.as_str()))
    {
        return None;
    }
    let first = words[0].as_str();
    let open = has(&["otevren", "mam"]);
    if open
        && ([
            "jake", "ktere", "co", "kolik", "vipis", "vijmenuj", "rekni", "precti", "ukaz",
        ]
        .contains(&first))
        && (words[at].starts_with("zalozek")
            || words[at].starts_with("zalozki")
            || ["karti", "karet", "tabi"].contains(&words[at].as_str()))
        && words[at + 1..]
            .iter()
            .all(|w| ["mam", "otevrene", "jsou", "v", "prohlizeci", "ted"].contains(&w.as_str()))
    {
        return go(Tabs::List);
    }
    if (has(&["vrat", "obnov"]) || has(&["znovu"])) && has(&["zavren", "posledn"]) {
        return go(Tabs::Reopen);
    }
    let opens = [
        "otevri", "otevrit", "vitvor", "pridat", "nova", "novou", "dej",
    ];
    if opens.contains(&first) && has(&["nov"]) && at + 1 == words.len() {
        return go(Tabs::New);
    }
    // Pořadí stojí před slovem záložka i za ním: „třetí záložku“, „záložku číslo tři“
    let ordinal = |w: &str| {
        const ORDER: [&str; 10] = [
            "prvni", "druh", "treti", "ctvrt", "pat", "sest", "sedm", "osm", "devat", "desat",
        ];
        if let Ok(number @ 1..=99) = w.parse::<usize>() {
            return Some(Which::At(number - 1));
        }
        let named = ORDER
            .iter()
            .position(|o| w.starts_with(o) && w.len() <= o.len() + 2);
        match w {
            _ if named.is_some() => named.map(Which::At),
            _ if ["dalsi", "nasledujici", "vedlejsi"].contains(&w) => Some(Which::Next),
            _ if w.starts_with("predchozi") || w.starts_with("minul") => Some(Which::Previous),
            _ if w.starts_with("posledni") => Some(Which::Last),
            _ => None,
        }
    };
    let filler = [
        "s",
        "se",
        "kde",
        "je",
        "cislo",
        "prohlizece",
        "v",
        "prohlizeci",
        "na",
        "nazvem",
        "tu",
        "jmenem",
        "strankou",
        "od",
    ];
    let after: Vec<&str> = words[at + 1..].iter().map(String::as_str).collect();
    let skipped = after.iter().take_while(|w| filler.contains(w)).count();
    let named = after.len() - skipped;
    let which = words[..at]
        .iter()
        .find_map(|w| ordinal(w))
        .or_else(|| (named == 1).then(|| ordinal(after[skipped])).flatten())
        .or_else(|| {
            (1..=5)
                .contains(&named)
                .then(|| Which::Named(original(text, named, true)))
        });
    let closes = ["zavri", "zavrit", "zrus", "vipni"].contains(&first);
    // „Zavři poslední dvě záložky“. Číslovka přijde jako číslice, stejně jako „2.“, od
    // pořadí ji pozná množné číslo záložek.
    let many = words[..at]
        .iter()
        .find_map(|w| w.parse::<usize>().ok().filter(|n| (2..=9).contains(n)));
    let plural = ["zalozki", "zalozek", "karti", "karet", "tabi"].contains(&words[at].as_str());
    if closes
        && let Some(many) = many
        && (has(&["posledni"]) || plural)
    {
        // Za záložkami smí být jen zdvořilost, jinak věta říká ještě něco: „v prohlížeči“.
        if !after.iter().all(|w| is_courtesy(w)) {
            return None;
        }
        // „První dvě“ ani „druhé dvě“ poslední dvě nejsou a jiné zavřít neumí.
        let other = words[..at].iter().any(|w| {
            w.parse::<usize>().is_err()
                && !w.starts_with("posledni")
                && (ordinal(w).is_some() || w.starts_with("predposledni"))
        });
        if other {
            return None;
        }
        let one = Action::Tab(Tabs::Close(Some(Which::Last)));
        if has(&["posledni"]) {
            return Some(Local::All(vec![one; many]));
        }
        // Které dvě, uživatel neřekl, tak se Luna nejdřív zeptá.
        let spoken = match many {
            2 => Text("dvě záložky", "two tabs"),
            3 => Text("tři záložky", "three tabs"),
            4 => Text("čtyři záložky", "four tabs"),
            _ => Text("záložek", "tabs"),
        }
        .now();
        let question = match many {
            2..=4 => say!(
                "Mám zavřít poslední {spoken}?",
                "Should I close the last {spoken}?"
            ),
            n => say!(
                "Mám zavřít posledních {n} {spoken}?",
                "Should I close the last {n} {spoken}?"
            ),
        };
        return Some(Local::Offer {
            said: String::new(),
            offer: Offer {
                question,
                yes: vec![one; many],
                unfinished: None,
            },
        });
    }
    // „Zavři všechny záložky kromě téhle“ je na víc kroků.
    if has(&["vsechn", "ostatn", "krome", "obe"]) || after.contains(&"a") {
        return None;
    }
    if closes {
        return go(Tabs::Close(which));
    }
    let goes = [
        "prepni",
        "prepnout",
        "jdi",
        "prejdi",
        "skoc",
        "ukaz",
        "otevri",
        "bez",
        "dej",
        "prehod",
        "vrat",
        "dalsi",
        "predchozi",
        "najdi",
    ];
    if !goes.contains(&first) {
        return None;
    }
    if at == 0 || which.is_none() {
        return None;
    }
    go(Tabs::Go(which?))
}

/// Slova, která u „klikni na tlačítko …“ ke jménu nepatří.
const CLICK_SKIP: [&str; 18] = [
    "tam", "ze", "na", "tu", "ten", "to", "tlacitko", "odkaz", "polozku", "klavesu", "s",
    "strankou", "stranku", "okno", "o", "kousek", "trochu", "kus",
];
const PRESS: [&str; 9] = [
    "klikni",
    "kliknout",
    "klepni",
    "klepnout",
    "rozklikni",
    "odklikni",
    "zmackni",
    "stiskni",
    "zaskrtni",
];

/// Na co se má kliknout, když to uživatel jménem řekl. „Stiskni ctrl s“ není tlačítko
/// a „klikni na první výsledek“ potřebuje vidět souvislosti.
pub fn click_target(text: &str) -> Option<String> {
    let name = after_verb(text, &PRESS, &CLICK_SKIP)?;
    let hard = [
        "ctrl",
        "alt",
        "shift",
        "prvni",
        "druhi",
        "treti",
        "posledni",
        "nejlevnejsi",
        "nejlepsi",
        "nekter",
        "kazd",
        "vsechn",
        "a",
        "pak",
        "potom",
        "kde",
        "ktere",
        "ktera",
        "kteri",
    ];
    let count = name.split(' ').count();
    let is_hard = |w: &str| {
        hard.iter()
            .any(|h| w == *h || (h.len() > 4 && w.starts_with(h)))
    };
    if is_negated(text) || name.is_empty() || count > 6 || name.split(' ').any(is_hard) {
        return None;
    }
    // Levým tlačítkem by se kliklo jinam.
    if window::is_right_button(text) {
        return None;
    }
    Some(original(text, count, false))
}

/// „Klikni na Přihlásit“, „posuň dolů“, „napiš do vyhledávání levný stůl“, „přečti mi to“
fn on_screen(text: &str, tools: &Tools) -> Option<Local> {
    if is_negated(text) {
        return None;
    }
    let words = command_words(text);
    let joined = words.join(" ");
    let key = |k| Some(Local::Do(Action::PressKey(k)));
    for (key_name, phrases) in [
        (
            PageKey::Bottom,
            &["na konec stranki", "uplne dolu", "na spodek stranki"][..],
        ),
        (
            PageKey::Top,
            &["na zacatek stranki", "uplne nahoru", "na vrch stranki"],
        ),
        (
            PageKey::Back,
            &[
                "o stranku zpet",
                "zpet na predchozi stranku",
                "na predchozi stranku",
                "predchozi stranka",
            ],
        ),
        (
            PageKey::Reload,
            &[
                "obnov stranku",
                "nacti stranku znovu",
                "aktualizuj stranku",
                "nacti stranku",
            ],
        ),
    ] {
        // „Kurz spadl úplně dolů“ není povel k posunutí.
        let goes = words.first().is_some_and(|w| {
            [
                "jdi",
                "jed",
                "sjed",
                "vijed",
                "najed",
                "posun",
                "presun",
                "vrat",
                "prejdi",
                "skoc",
                "dej",
                "skroluj",
                "scrolluj",
                "roluj",
                "obnov",
                "nacti",
                "aktualizuj",
            ]
            .contains(&w.as_str())
        });
        if words.len() <= 6
            && phrases
                .iter()
                .any(|p| joined == *p || (goes && joined.ends_with(p)))
        {
            return key(key_name);
        }
    }
    let scroll = [
        "posun",
        "sjed",
        "vijed",
        "skroluj",
        "scrolluj",
        "roluj",
        "odskroluj",
        "sroluj",
    ];
    match after_verb(text, &scroll, &CLICK_SKIP).as_deref() {
        Some("dolu" | "niz" | "nize" | "dal") => return key(PageKey::Down),
        Some("nahoru" | "vis" | "vise") => return key(PageKey::Up),
        _ => {}
    }
    if let Some(name) = after_verb(text, &PRESS, &CLICK_SKIP) {
        match name.as_str() {
            "enter" => return key(PageKey::Enter),
            "escape" | "esc" => return key(PageKey::Escape),
            "tabulator" | "tab" => return key(PageKey::Tab),
            _ => {}
        }
        return Some(Local::Do(Action::Click(Target::Named(click_target(text)?))));
    }
    if [
        "precti stranku",
        "precti tuhle stranku",
        "precti tu stranku",
        "precti ten clanek",
        "precti clanek",
        "precti tenhle clanek",
        "precti co je na obrazovce",
        "precti obrazovku",
        "precti text na obrazovce",
    ]
    .contains(&joined.as_str())
    {
        return Some(Local::Do(Action::ReadAloud));
    }
    // „Napiš do vyhledávání levný stůl“, „napiš sem dobrý den“
    let rest = after_verb(text, &["napis", "napsat", "vepis", "vloz", "zadej"], &[])?;
    let mut rest: Vec<&str> = rest.split(' ').collect();
    let submit = rest.ends_with(&["a", "odesli"]) || rest.ends_with(&["a", "enter"]);
    let tail = if submit { 2 } else { 0 };
    let field = match *rest.first()? {
        "sem" => {
            rest.remove(0);
            None
        }
        "do" if rest.len() >= 3 => {
            rest.remove(0);
            const THIS: &[&str] = &[
                "toho", "tohohle", "tohodle", "tohoto", "te", "tehle", "teto",
            ];
            let this = THIS.contains(&rest[0]);
            if this {
                rest.remove(0);
            }
            let any = ["pole", "policka", "kolonki", "okenka"].contains(&rest[0]);
            if any {
                rest.remove(0);
            }
            // „Do toho políčka“ je to, ve kterém je kurzor. „Do políčka jméno“ má název.
            let name = match this && any {
                true => "textu",
                false if rest.is_empty() => return None,
                false => rest.remove(0),
            };
            // Do poznámek, kalendáře a jiných aplikací se píše jinak.
            let elsewhere = [
                "poznam", "kalendar", "zprav", "mail", "email", "denik", "seznam",
            ];
            if elsewhere.iter().any(|e| name.starts_with(e)) || tools.find_app(name).is_ok() {
                return None;
            }
            (!["okna", "okinka", "dokumentu", "textu"].contains(&name))
                .then(|| Target::Named(name.to_string()))
        }
        _ => return None,
    };
    // „Napiš do chatu, že jsem online“
    if rest.first() == Some(&"ze") {
        rest.remove(0);
    }
    if rest.len() <= tail {
        return None;
    }
    // „Napiš sem moje jméno“ chce jméno, ne tahle slova.
    if ["moje", "muj", "moji", "mou"].contains(&rest[0]) && rest.len() - tail <= 3 {
        return None;
    }
    let mut said = original(text, rest.len(), true);
    if submit {
        // Bez závěrečného „a odešli“.
        let end = original(text, tail, true);
        said = tidy(&[said.strip_suffix(&end).unwrap_or(&said)]);
    }
    Some(Local::Do(Action::Write {
        field,
        text: said,
        submit,
    }))
}

/// „Přepni na Word“, „minimalizuj okno“, „dej Discord doleva“
fn arrange(text: &str, named: Named, tools: &Tools) -> Option<Local> {
    if is_negated(text) {
        return None;
    }
    let skip = [
        "okno", "na", "to", "tohle", "aplikaci", "program", "se", "ten", "tu",
    ];
    let window = |name: &str, place| {
        let app = match name.trim() {
            "" | "okno" | "to" => None,
            name => match named(name) {
                Some(app) => Some(app),
                // „Přepni na YouTube“: aplikace to není, ale záložka ano.
                None if place == Place::Front && tools.has_tab(name) => {
                    let which = Which::Named(original(text, name.split(' ').count(), false));
                    return Some(Local::Do(Action::Tab(Tabs::Go(which))));
                }
                None => return None,
            },
        };
        Some(Local::Do(Action::Window { app, place }))
    };
    for (verbs, place) in [
        (&["prepni", "prepnout", "skoc"][..], Place::Front),
        (
            &["minimalizuj", "minimalizovat", "schovej", "skri"],
            Place::Minimized,
        ),
        (
            &["maximalizuj", "maximalizovat", "roztahni"],
            Place::Maximized,
        ),
    ] {
        if let Some(name) = after_verb(text, verbs, &skip) {
            // Bez jména není kam přepnout, „přepni to“ bývá skladba.
            return window(&name, place).filter(|_| place != Place::Front || !name.is_empty());
        }
    }
    let name = after_verb(text, &["dej", "hod", "posun", "presun", "prichit"], &skip)?;
    let (name, side) = name.rsplit_once(' ').unwrap_or(("", &name));
    let place = match side {
        "vlevo" | "doleva" | "nalevo" => Place::Left,
        "vpravo" | "doprava" | "napravo" => Place::Right,
        "dopredu" => Place::Front,
        _ => return None,
    };
    window(name, place)
}

/// „Otevři stránku seznam.cz“, „otevři youtube tečka com“. Adresu musí uživatel říct celou.
pub(crate) fn web_page(text: &str) -> Option<String> {
    let verbs = [
        "otevri", "otevrit", "ukaz", "jdi", "prejdi", "nacti", "spust",
    ];
    let skip = ["stranku", "stranki", "veb", "vebovou", "adresu", "na"];
    let named = after_verb(text, &verbs, &skip)?;
    let said = original(text, named.split(' ').count(), false).to_lowercase();
    let host = said
        .trim_start_matches("https://")
        .replace(" tečka ", ".") // jen česky: slovo k rozpoznání
        .replace(" pomlčka ", "-"); // jen česky: slovo k rozpoznání
    let mut parts: Vec<&str> = host.split(['.', ' ']).collect();
    let end = parts.pop()?;
    let known = [
        "cz", "sk", "com", "org", "net", "eu", "io", "tv", "info", "pl", "de",
    ];
    // „Otevři seznam cz“ ano, „otevři dopis pro firmu z eu“ ne.
    if !known.contains(&end) || !(1..=3).contains(&parts.len()) {
        return None;
    }
    if host.contains(' ') && parts.len() > 1 {
        return None;
    }
    // Bez háčků, ale s y a w.
    let plain = |part: &str| -> String {
        part.chars()
            .flat_map(|c| match c {
                '-' => vec!["-".to_string()],
                c => normalize(&c.to_string()),
            })
            .collect()
    };
    let parts: Vec<String> = parts.into_iter().map(plain).collect();
    parts
        .iter()
        .all(|p| !p.is_empty() && !p.starts_with('-') && !p.ends_with('-'))
        .then(|| format!("https://{}.{end}", parts.join(".")))
}

/// „Otevři stažené soubory“, „najdi na webu levný stůl“
fn places(text: &str, tools: &Tools) -> Option<Local> {
    if is_negated(text) {
        return None;
    }
    let open = ["otevri", "otevrit", "ukaz", "ukazat"];
    if let Some(name) = after_verb(text, &open, &["slozku", "slozka", "moje", "me", "s"])
        && let Some((title, _)) = crate::places::folder(&name)
        // „Otevři Dokumenty Google“ je aplikace.
        && tools.find_app(&name).is_err()
    {
        return Some(Local::Do(Action::OpenFolder(title.into())));
    }
    if let Some(url) = web_page(text)
        && open_app(text, &|name| named_app(text, name, tools)).is_none()
    {
        return Some(Local::Do(Action::OpenUrl(url)));
    }
    let search = [
        "najdi",
        "vihledej",
        "hledej",
        "vigoogluj",
        "vigugli",
        "zadej",
    ];
    if let Some(found) = after_verb(text, &search, &[]) {
        for place in [
            "na vebu ",
            "na internetu ",
            "na googlu ",
            "v googlu ",
            "v prohlizeci ",
        ] {
            if found.starts_with(place) {
                // Hledá se původní znění s háčky, ne zjednodušené.
                let words: Vec<&str> = text.split_whitespace().collect();
                let at = words.iter().position(|w| {
                    let w = normalize(w).concat();
                    place.trim_end().ends_with(&w) && w.len() > 2
                })?;
                let query = words[at + 1..].join(" ");
                let query = query.trim_end_matches(['.', '?', '!']).to_string();
                return (!query.is_empty()).then_some(Local::Do(Action::WebSearch(query)));
            }
        }
    }
    None
}

/// „Ztlum Spotify“
fn app_volume(text: &str, named: Named) -> Option<Local> {
    if is_negated(text) {
        return None;
    }
    let change = |verbs: &[&str], change| {
        let name = after_verb(text, verbs, &["zvuk", "v", "ve", "u", "aplikaci", "hudbu"])?;
        let app = named(&name)?;
        Some(Local::Do(Action::AppVolume { app, change }))
    };
    change(&["ztlum", "umlc", "ztlumit"], Volume::Mute)
        .or_else(|| change(&["odtlum", "odmlc", "odtlumit"], Volume::Unmute))
        .or_else(|| change(&["zesil", "zesilit", "pridej"], Volume::Up))
        .or_else(|| {
            change(
                &["ztis", "zeslab", "ztisit", "uber", "stahni"],
                Volume::Down,
            )
        })
}

/// „Vypni mi ten zvuk prosím“, „trochu to ztiš“. Celá věta smí být jen o hlasitosti.
fn loudness(text: &str) -> Option<Volume> {
    let words = normalize(text);
    let small = [
        "mi", "nam", "to", "ten", "ta", "tu", "prosim", "te", "luno", "luna", "hej", "uz", "ted",
        "hned", "zase", "zas", "trochu", "trosku", "radsi", "jeste", "uplne",
    ];
    let core: Vec<&str> = words.iter().map(String::as_str).collect();
    let core: Vec<&str> = core.into_iter().filter(|w| !small.contains(w)).collect();
    let is = |any: &[&str]| any.contains(&core.join(" ").as_str());
    if is(&[
        "vipni zvuk",
        "zvuk vipni",
        "ztlum zvuk",
        "umlc zvuk",
        "umlc pocitac",
        "ztlum hudbu",
    ]) || is(&["ztlum"]) && words.iter().any(|w| w == "uplne")
    {
        return Some(Volume::Mute);
    }
    if is(&["zapni zvuk", "zvuk zapni", "vrat zvuk", "zrus ztlumeni"]) {
        return Some(Volume::Unmute);
    }
    if is(&[
        "zesil",
        "zesil zvuk",
        "zesil hudbu",
        "dej hlasiteji",
        "hlasiteji",
        "pridej hlasitost",
        "zvis hlasitost",
    ]) {
        return Some(Volume::Up);
    }
    is(&[
        "zeslab",
        "zeslab zvuk",
        "zeslab hudbu",
        "dej tiseji",
        "tiseji",
        "uber hlasitost",
        "sniz hlasitost",
        "ztis",
        "ztis zvuk",
        "ztis hudbu",
    ])
    .then_some(Volume::Down)
}

/// „Zavři Discord“
fn close_app(text: &str, named: Named, tools: &Tools) -> Option<Local> {
    let name = after_verb(text, &CLOSE, APP_WORDS)?;
    let (name, reply) = dialog::split_reply(&name);
    // Tohle jsou jiné povely než zavření stejně pojmenované aplikace.
    let other = [
        "zvuk",
        "hudbu",
        "pocitac",
        "casovac",
        "obrazovku",
        "mikrofon",
    ];
    if (reply.is_none() && is_negated(text))
        || other.iter().any(|w| name.split(' ').any(|n| n == *w))
    {
        return None;
    }
    // „Zavři to“ hned po otevření aplikace.
    let name = if name == "to" {
        known_app(tools)?
    } else {
        named(&name)?
    };
    Some(Local::Do(Action::close(name, reply)))
}

/// „Zavři Word a smaž změny“ vypadá jako dva povely, ale je to jedno zavření.
fn close_and_reply(text: &str, parts: &[String], tools: &Tools) -> Option<Local> {
    let [_, second] = parts else { return None };
    let (name, reply) = dialog::split_reply(&format!("x a {}", normalize(second).join(" ")));
    (name == "x" && reply.is_some())
        .then(|| close_app(text, &|name| named_app(text, name, tools), tools))
        .flatten()
        .filter(|l| matches!(l, Local::Do(Action::CloseAnd { .. })))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{dialog::Reply, tools::tests::fake_tools};

    /// Příklady z návodu, které pravidla neznají a vyřídí je model.
    pub(crate) const FOR_MODEL: &[&str] = &[
        "zavři ho",
        "otevři ten excel s rozpočtem",
        "najdi na webu…",
        "shrň mi text ve schránce",
        "přepiš to slušněji",
        "oprav, co jsem napsal",
        "co jsme včera řešili",
        "kdy jsem naposledy otevřel Spotify",
        "napiš v Pythonu funkci, která…",
        "co dělá main.rs v projektu Luna",
        "navrhni aplikaci na výdaje",
    ];

    /// Věty z návodu, které neříká uživatel, ale Luna.
    pub(crate) const ANSWERS: &[&str] = &[
        "Opakovaný úkol: vynést koš, každé pondělí.",
        "Mám vás na to v 8:00 i upozornit?",
    ];

    /// Pozná větu některé pevné pravidlo, ať už povel, nebo čtení pošty, obrazovky a podobně?
    fn is_known(text: &str, tools: &Tools) -> bool {
        let found = |part: &str| find(part, tools).is_some();
        found(text)
            || crate::terminal::said(text).is_some()
            || crate::drawing::wanted(text).is_some()
            || crate::sight::inside(text).is_some()
            || crate::sight::wanted(text).is_some()
            || crate::mail::wanted(text).is_some()
            || crate::mail::planning::wanted(text, true).is_some()
            || crate::library::wanted(text).is_some()
            || crate::steps::is_for(text)
            || crate::numbers::said(text).is_some()
            || crate::on_phone::clock(text, false, Now::local()).is_some()
            || crate::assistant::is_reply(text)
            || crate::guard::split(text)
                .or_else(|| both_apps(text, tools))
                .is_some_and(|parts| {
                    let mut thing = None;
                    parts.iter().all(|part| {
                        let part = with_thing(part, thing.as_deref());
                        thing = part.as_deref().and_then(said_app).or(thing.take());
                        part.is_some_and(|p| found(&p))
                    })
                })
    }

    /// Příklady v uvozovkách z tabulky povelů a z kapitol, které slibují povely.
    fn manual_examples() -> Vec<String> {
        const CHAPTERS: [&str; 5] = [
            "## Povely",
            "### Úkoly, návyky, projekty a čas",
            "### Kalendář",
            "## Rutiny",
            "## Připomínky",
        ];
        let manual = include_str!("../docs/cs/pouzivani.md").replace('\r', "");
        let mut examples = Vec::new();
        for chapter in CHAPTERS {
            let start = manual.find(&format!("\n{chapter}\n")).expect(chapter);
            let text = &manual[start + chapter.len() + 2..];
            let text = &text[..text.find("\n#").unwrap_or(text.len())];
            // Z úvodní kapitoly jen tabulka, pod ní jsou pravidla psaná souvisle.
            let text = match chapter {
                "## Povely" => text.split("\n\n**Víc povelů").next().unwrap(),
                _ => text,
            };
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            for quoted in text.split('„').skip(1) {
                if let Some((example, _)) = quoted.split_once('“') {
                    examples.push(example.to_string());
                }
            }
        }
        examples
    }

    /// Co návod slibuje říct, to pravidla poznají, nebo je to v jednom ze dvou seznamů.
    #[test]
    fn manual_promises_only_what_works() {
        let tools = crate::tools::tests::probe("navod");
        crate::tools::tests::add_coming_dentist(&tools);
        let apps = [
            "Spotify",
            "Google Chrome",
            "Word",
            "Excel",
            "Skype",
            "Teams",
        ];
        let apps = apps.map(|n| crate::apps::App {
            name: n.into(),
            id: n.into(),
        });
        let tools = std::sync::Arc::into_inner(tools).unwrap();
        let tools = tools.with_apps(apps.to_vec());
        // „Zruš tu druhou“ platí hned po tom, co připomínky zazněly.
        tools.run(&Action::SpeakReminders).unwrap();
        let examples = manual_examples();
        let mut wrong = Vec::new();
        for example in &examples {
            let listed = [FOR_MODEL, ANSWERS].concat().contains(&example.as_str());
            if !listed && !is_known(example, &tools) {
                wrong.push(format!("neznámé: {example}"));
            }
        }
        for listed in FOR_MODEL.iter().chain(ANSWERS) {
            if !examples.iter().any(|e| e == listed) {
                wrong.push(format!("v návodu už není: {listed}"));
            } else if is_known(listed, &tools) {
                wrong.push(format!("pravidla ho umí: {listed}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// V návodech stojí v uvozovkách i to, co povel není: slova Luny, popisky a příklady slov.
    const NOT_COMMANDS: &[&str] = &[
        "Luno",
        "Luna",
        "hej Luno",
        "hey Luna",
        "Luničko",
        "lano",
        "vlna",
        "Poslouchám",
        "Přemýšlím",
        "Řekněte: souhlasím / ne",
        "hra",
        "místně",
        "Claude",
        "V popředí máte Edge. Dál běží Outlook, Teams a Spotify. Nejvíc počítač zatěžuje Teams, procesor 23 procent, paměť 18 z 32 gigabajtů.",
        "Na pravé obrazovce…",
        "Připomínku zalít kytky nemám, je to opakovaný úkol. Mám ho smazat?",
        "obrázek rocha",
        "hrocha",
        "rysa",
        "krysa",
        "Myslel jste Zavolat Hrochovi?",
        "Myslel jste Faktura leden, nebo Faktura únor?",
        "Je jich víc: zítra v 10:00 zubař; v pátek 25. prosince v 9:00 zubař. Kterou mám zrušit?",
        "Hroch",
        "hmotnost",
        "neověřeno",
        "nepovedlo se",
        "nahraď",
        "(povinné)",
        "od minula se změnil",
        "Claude ho nepřijme",
        "Mám kliknout sem?",
        "veřejná",
        "bez modelu",
        "(+ fotku)",
        "Luna: nová zpráva",
        "Anglicky",
        // Anglické příklady v kapitole „Celá věta anglicky“.
        "remind me tomorrow at nine to call the dentist",
        "call the dentist",
        "draw me a hippo with glasses",
        "yes",
        "sure",
        "go ahead",
        "I agree",
        "I confirm",
        "no",
        "cancel",
    ];

    /// Odstavce, odrážky a řádky tabulek návodu, každý na jednom řádku.
    fn blocks(manual: &str) -> Vec<String> {
        let mut blocks = vec![String::new()];
        for line in manual.lines() {
            let line = line.trim();
            let item = line.split_once(". ");
            let item = item.is_some_and(|(n, _)| n.parse::<u8>().is_ok());
            if line.is_empty() || item || line.starts_with("- ") || line.starts_with('|') {
                blocks.push(String::new());
            }
            let block = blocks.last_mut().unwrap();
            block.push(' ');
            block.push_str(line);
        }
        blocks
    }

    /// Každý povel v uvozovkách má v návodu u sebe anglickou podobu ze sady dvojic.
    #[test]
    fn manual_has_both_languages() {
        let mut english = std::collections::HashMap::<String, Vec<String>>::new();
        let pairs = include_str!("../mereni/dvojice.tsv");
        for line in pairs.lines().filter(|l| !l.starts_with('#')) {
            let mut cells = line.split('\t');
            if let (Some(czech), Some(said)) = (cells.next(), cells.next()) {
                let said = format!("*{}*", said.to_lowercase());
                english.entry(czech.to_lowercase()).or_default().push(said);
            }
        }
        // Název českého návodu, český a anglický text.
        let manuals = [
            (
                "pouzivani.md",
                include_str!("../docs/cs/pouzivani.md"),
                include_str!("../docs/using-luna.md"),
            ),
            (
                "obrazovka-a-terminal.md",
                include_str!("../docs/cs/obrazovka-a-terminal.md"),
                include_str!("../docs/screen-and-terminal.md"),
            ),
            (
                "telefon.md",
                include_str!("../docs/cs/telefon.md"),
                include_str!("../docs/phone.md"),
            ),
        ];
        let lower = |list: &[&str]| list.iter().map(|s| s.to_lowercase()).collect::<Vec<_>>();
        let (answers, others) = (lower(ANSWERS), lower(NOT_COMMANDS));
        let mut left = others.clone();
        let mut wrong = Vec::new();
        for (name, manual, guide) in manuals {
            let guide = guide.split_whitespace().collect::<Vec<_>>().join(" ");
            let guide = guide.to_lowercase();
            for block in blocks(manual) {
                let text = block.split_whitespace().collect::<Vec<_>>().join(" ");
                let small = text.to_lowercase();
                for quoted in small.split('„').skip(1) {
                    let Some((said, _)) = quoted.split_once('“') else {
                        continue;
                    };
                    left.retain(|o| o != said);
                    if answers.iter().chain(&others).any(|o| o == said) {
                        continue;
                    }
                    match english.get(said) {
                        None => wrong.push(format!("{name}: bez dvojice: {said}")),
                        Some(all) if !all.iter().any(|e| small.contains(e)) => {
                            wrong.push(format!("{name}: chybí anglicky: {said} {all:?}"));
                        }
                        Some(all) if !all.iter().any(|e| guide.contains(e.trim_matches('*'))) => {
                            wrong.push(format!("{name}: chybí v anglickém návodu: {said} {all:?}"));
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        wrong.extend(left.iter().map(|o| format!("v návodu už není: {o}")));
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn every_long_command_is_known() {
        let (tools, _) = fake_tools("cele-povely");
        for text in crate::tuning::LONG {
            assert!(find(text, &tools).is_some(), "{text}");
        }
    }

    #[test]
    fn rules_compare_commands_and_forget_nothing() {
        let (tools, _) = fake_tools("pravidla-doladeni");
        let shown = vec![Action::Screen(Screen::Desktop)];
        assert!(tools.learned.learn("pusť vlak", shown).unwrap());
        let tools = Arc::new(tools);
        let rules = rules(Arc::clone(&tools));
        assert_eq!(rules("Posuň dolů.", "Posuň dolů"), Some(true));
        assert_eq!(rules("Posuň nahoru.", "Posuň dolů"), Some(false));
        assert_eq!(rules("Posuň tolů.", "Posuň dolů"), None);
        // Zkomolená výtka by jinak smazala naposledy naučený povel.
        for text in ["To jsem nehtěl.", "To bylo spatmě."] {
            assert_eq!(rules(text, "Posuň dolů"), Some(false), "{text}");
        }
        assert!(tools.learned.forget_last().unwrap());
    }

    #[test]
    fn tabs_are_switched_by_voice() {
        let (tools, _) = fake_tools("zalozky");
        let last = || Action::Tab(Tabs::Close(Some(Which::Last)));
        assert_eq!(
            find("zavři poslední dvě záložky", &tools),
            Some(Local::All(vec![last(), last()]))
        );
        let named = |n: &str| Which::Named(n.into());
        for (text, step) in [
            ("přepni na další záložku", Tabs::Go(Which::Next)),
            ("Luno, další záložka.", Tabs::Go(Which::Next)),
            ("přepni na předchozí kartu", Tabs::Go(Which::Previous)),
            ("přepni na třetí záložku", Tabs::Go(Which::At(2))),
            ("jdi na záložku číslo dva", Tabs::Go(Which::At(1))),
            ("ukaž poslední záložku", Tabs::Go(Which::Last)),
            (
                "přepni na záložku Crunchyroll",
                Tabs::Go(named("Crunchyroll")),
            ),
            ("přepni se na kartu s YouTubem", Tabs::Go(named("YouTubem"))),
            (
                "Přepni na záložku, kde je Seznam Zprávy.",
                Tabs::Go(named("Seznam Zprávy")),
            ),
            ("přepni na YouTube", Tabs::Go(named("YouTube"))),
            ("zavři záložku", Tabs::Close(None)),
            ("zavři tuhle kartu", Tabs::Close(None)),
            ("zavři záložku Seznam", Tabs::Close(Some(named("Seznam")))),
            ("otevři novou záložku", Tabs::New),
            ("nová karta", Tabs::New),
            ("vrať zavřenou záložku", Tabs::Reopen),
            ("otevři znovu poslední zavřenou kartu", Tabs::Reopen),
            ("jaké mám otevřené záložky", Tabs::List),
            ("kolik mám otevřených karet", Tabs::List),
            ("co mám otevřené za záložky v prohlížeči", Tabs::List),
        ] {
            let expected = Some(Local::Do(Action::Tab(step)));
            assert_eq!(find(text, &tools), expected, "{text}");
        }
        for text in [
            "jakou mám grafickou kartu",
            "přidej tuhle stránku do záložek",
            "zavři všechny záložky kromě téhle",
            "co je to záložka",
            "nepřepínej na další záložku",
            "zablokuj platební kartu",
            "přepni na záložku se seriálem a pusť další díl",
        ] {
            let found = find(text, &tools);
            assert!(
                !matches!(found, Some(Local::Do(Action::Tab(_)))),
                "{text}: {found:?}"
            );
        }
    }

    #[test]
    fn browser_is_the_default_one() {
        let (tools, _) = fake_tools("prohlizec");
        let chrome = || "Google Chrome".to_string();
        for (text, action) in [
            ("otevři prohlížeč", Action::OpenApp(chrome())),
            ("otevři webový prohlížeč", Action::OpenApp(chrome())),
            ("zavři prohlížeč", Action::CloseApp(chrome())),
        ] {
            assert_eq!(find(text, &tools), Some(Local::Do(action)), "{text}");
        }
    }

    #[test]
    fn phone_is_paired_only_by_a_clear_command() {
        let (tools, _) = fake_tools("parovani");
        for text in [
            "Spáruj telefon.",
            "připoj můj mobil",
            "přidej nový telefon",
            "chci udělat propojení s telefonem",
            "Chci zkusit znovu propojit džise s telefonem.",
            "Chci udělat propojení s telefonem v rámci této aplikace.",
            "ukaž mi kód pro telefon",
        ] {
            assert_eq!(find(text, &tools), Some(Local::PairPhone), "{text}");
        }
        for text in [
            "připoj telefon k televizi",
            "propoj telefon se sluchátky",
            "otevři propojení s telefonem",
            "přidej telefon do úkolů",
            "kde mám telefon",
            "nespáruj telefon",
        ] {
            assert_ne!(find(text, &tools), Some(Local::PairPhone), "{text}");
        }
    }

    #[test]
    fn click_target_is_what_the_user_named() {
        for (text, target) in [
            ("Klikni na žlutý trojúhelník.", Some("žlutý trojúhelník")),
            ("klikni na tlačítko Přihlásit se", Some("Přihlásit se")),
            ("zmáčkni tam Souhlasím", Some("Souhlasím")),
            ("klikni na první výsledek", None),
            ("neklikej na nic", None),
            ("klikni na", None),
            ("stiskni ctrl s", None),
            ("klikni na Koš pravou", None),
            ("klikni na pravou šipku", Some("pravou šipku")),
        ] {
            assert_eq!(click_target(text).as_deref(), target, "{text}");
        }
    }

    #[test]
    fn screen_commands_keep_the_original_words() {
        let (tools, _) = fake_tools("obrazovka");
        let find = |t| match on_screen(t, &tools) {
            Some(Local::Do(action)) => format!("{action:?}"),
            other => format!("{other:?}"),
        };
        for (text, action) in [
            ("Klikni na Přihlásit se.", "Click(Named(\"Přihlásit se\"))"),
            (
                "Klikni prosím na tlačítko Odeslat",
                "Click(Named(\"Odeslat\"))",
            ),
            ("Posuň stránku dolů", "PressKey(Down)"),
            ("sjeď trochu dolů", "PressKey(Down)"),
            ("posuň tu stránku nahoru", "PressKey(Up)"),
            ("vrať se na předchozí stránku", "PressKey(Back)"),
            ("obnov stránku", "PressKey(Reload)"),
            ("můžeš kliknout na košík", "Click(Named(\"košík\"))"),
            ("Zmáčkni enter.", "PressKey(Enter)"),
            ("Jdi o stránku zpět", "PressKey(Back)"),
            ("Přečti mi tuhle stránku", "ReadAloud"),
            (
                "Napiš do vyhledávání levný psací stůl a odešli",
                "Named(\"vihledavani\")), text: \"levný psací stůl\", submit: true",
            ),
            (
                "Napiš sem: Dobrý den, přijdu později.",
                "field: None, text: \"Dobrý den, přijdu později\"",
            ),
        ] {
            assert!(find(text).contains(action), "{text}: {}", find(text));
        }
        for text in [
            "Klikni na první výsledek",
            "Neklikej na to",
            "Napiš mi báseň",
            "Napiš do poznámek koupit mléko",
            "Posuň schůzku na pátek",
            "Stiskni ctrl a s",
        ] {
            assert_eq!(find(text), "None", "{text}");
        }
    }

    #[test]
    fn the_day_is_planned_locally() {
        let (tools, fake) = fake_tools("den");
        let run = |t: &str| match find(t, &tools) {
            Some(Local::Do(action)) => tools.run(&action).unwrap(),
            Some(Local::Say(answer)) => answer,
            other => panic!("{t}: {other:?}"),
        };
        assert!(run("Jaké bude počasí?").contains("moje město je"));
        assert!(fake.0.lock().unwrap().is_empty());
        assert!(run("Moje město je Ústí nad Labem.").contains("Ústí nad Labem"));
        assert!(run("Jaké bude zítra počasí?").contains("Ústí nad Labem: zítra"));
        assert!(run("Přidej úkol zavolat účetní Janě.").contains("zavolat účetní Janě"));
        let day = run("Co mě dnes čeká?");
        assert!(
            day.contains("zavolat účetní Janě") && day.contains("zataženo"),
            "{day}"
        );
        assert!(run("Odškrtni účetní").contains("prázdný"));
        assert!(run("Kdo má dnes svátek?").starts_with("Dnes"));
        assert_eq!(run("Oslovuj mě šéfe."), "Dobře, šéfe.");
        run("Buď vtipnější.");
        run("Neupozorňuj mě.");
        let set = tools.db.store().get();
        assert_eq!(
            (set.osloveni.as_str(), set.styl, set.upozorneni),
            ("šéfe", Style::Kamarad, false)
        );
        run("Neoslovuj mě.");
        assert_eq!(tools.db.store().get().osloveni, "");
        for (text, url) in [
            ("Otevři stránku seznam cz", "https://seznam.cz"),
            (
                "Luno, otevři mi prosím www.zbozi.cz.",
                "https://www.zbozi.cz",
            ),
            ("Jdi na youtube tečka com", "https://youtube.com"),
            ("otevři web mapy.cz", "https://mapy.cz"),
            ("Otevři Alza.cz", "https://alza.cz"),
        ] {
            let open = Some(Local::Do(Action::OpenUrl(url.into())));
            assert_eq!(find(text, &tools), open, "{text}");
        }
        for text in [
            "Otevři dopis pro firmu z eu",
            "Neotvírej seznam.cz",
            "Otevři seznam",
            "Otevři evil.exe",
        ] {
            assert!(
                !matches!(find(text, &tools), Some(Local::Do(Action::OpenUrl(_)))),
                "{text}"
            );
        }
        // Slova „mi“, „hned“ a „prosím“ se z obsahu neztratí.
        assert!(run("Přidej úkol koupit mi mléko hned, prosím.").contains("koupit mi mléko hned."));
        let write = |text: &str, submit| {
            Some(Local::Do(Action::Write {
                field: None,
                text: text.into(),
                submit,
            }))
        };
        assert_eq!(
            find("Napiš do toho políčka dobrý den", &tools),
            write("dobrý den", false)
        );
        assert_eq!(
            find("Napiš sem, že jsem online", &tools),
            write("jsem online", false)
        );
        // Z čísel oddělených čárou nesmí být datum ani pád.
        assert_eq!(find("1500|1 500|1800|3000", &tools), None);
        assert_eq!(find("Napiš do toho políčka moje jméno", &tools), None);
        assert_eq!(find("Napiš sem moje telefonní číslo", &tools), None);
        assert_eq!(
            find("Napiš do políčka jméno Jan Novák", &tools),
            Some(Local::Do(Action::Write {
                field: Some(Target::Named("jmeno".into())),
                text: "Jan Novák".into(),
                submit: false,
            }))
        );
        assert_eq!(
            find("Napiš sem pošli mi tu fakturu ještě jednou.", &tools),
            write("pošli mi tu fakturu ještě jednou", false)
        );
        assert_eq!(
            find("Prosím napiš sem přijdu hned a odešli.", &tools),
            write("přijdu hned", true)
        );
        assert_eq!(
            find("Klikni na Odeslat, prosím.", &tools),
            Some(Local::Do(Action::Click(Target::Named("Odeslat".into()))))
        );
        assert_eq!(
            find("Říkej mi Honzo", &tools),
            Some(Local::Do(Action::SetAddress("Honzo".into())))
        );
        for text in [
            "Říkej mi vtipy",
            "Říkej mi, co děláš",
            "Kurz spadl úplně dolů",
            "Jaká byla předchozí stránka",
        ] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
        tools.memory.remember("Pes je Rex", &[]).unwrap();
        assert_eq!(
            find("To si nepamatuj.", &tools),
            Some(Local::Do(Action::Forget("Pes je Rex".into())))
        );
        assert!(run("Zlepšuješ se?").contains("týden"));
        assert!(!run("Díky moc, Luno.").is_empty() && !run("Jak se máš?").is_empty());
        assert!(run("Ahoj!").starts_with("Dobr"));
        assert_eq!(find("díky tomu to nefunguje", &tools), None);
    }

    #[test]
    fn anonymous_mode_is_recognized() {
        let on = Some(Local::Anonymous(true));
        for text in [
            "Zapni anonymní režim.",
            "Anonymní režim",
            "Přejdi do anonymního režimu, prosím.",
            "Přepni se na inkognito režim",
            "Teď si nic neukládej.",
            "Přestaň si to zapisovat",
        ] {
            assert_eq!(anonymous(text, false), on, "{text}");
        }
        for text in [
            "Vypni anonymní režim.",
            "Konec anonymního režimu",
            "Ukonči anonymní režim",
            "Už si to zase můžeš ukládat",
        ] {
            assert_eq!(
                anonymous(text, true),
                Some(Local::Anonymous(false)),
                "{text}"
            );
        }
        for text in ["Jsi v anonymním režimu?", "Co je anonymní režim?"] {
            assert!(
                matches!(anonymous(text, true), Some(Local::Say(_))),
                "{text}"
            );
        }
        for text in [
            "Otevři anonymní režim v Chromu",
            "Nezapínej anonymní režim",
            "Neukládej to",
            "Zapni hudbu",
            "Co je teď",
            "Máš se dobře?",
        ] {
            assert_eq!(anonymous(text, false), None, "{text}");
        }
    }

    #[test]
    fn finding_changes_nothing() {
        use crate::similar::Kind;
        let (tools, _) = fake_tools("hledani-nemaze");
        for fact in ["Pracuje v Brně", "Má rád kávu"] {
            assert!(tools.memory.remember_from_talk(fact).unwrap());
        }
        let shown = vec![Action::Screen(Screen::Desktop)];
        assert!(tools.learned.teach("jdeme pracovat", shown).unwrap());
        tools.learned.heard_as(Kind::App, "slek", "Slack").unwrap();
        let state = || {
            (
                tools.memory.facts().unwrap(),
                tools.learned.overview(),
                tools.learned.slips(),
                tools.learned.real_name("slek"),
            )
        };
        let before = state();
        for text in [
            "nepamatuj si to",
            "to si nepamatuj",
            "zapomeň povel jdeme pracovat",
            "to jsem nechtěl",
            "nepamatuju si heslo k wifi",
            "zapomeň naučené povely",
            "zapomeň přeslech slek",
        ] {
            let first = find(text, &tools);
            assert_eq!(find(text, &tools), first, "{text}");
            assert_eq!(state(), before, "{text}");
        }
    }

    #[test]
    fn only_an_order_forgets() {
        let (tools, _) = fake_tools("jen-prikaz");
        assert!(tools.memory.remember_from_talk("Pracuje v Brně").unwrap());
        let deletes = |found: &Option<Local>| {
            matches!(
                found,
                Some(Local::Do(Action::ForgetHeard | Action::Forget(_)))
            )
        };
        for text in [
            "nepamatuju si heslo k wifi",
            "nepamatuješ si kdy mám dovolenou",
            "to si nepamatuju",
            "nepamatuj",
        ] {
            let found = find(text, &tools);
            assert!(!deletes(&found), "{text}: {found:?}");
        }
        let task = find("přidej úkol najít heslo, nepamatuju si ho", &tools);
        assert!(
            matches!(task, Some(Local::Do(Action::AddTask(_)))),
            "{task:?}"
        );
        let text = "připomeň mi zítra v osm ověřit heslo, nepamatuju si ho";
        let reminder = find(text, &tools);
        assert!(
            matches!(reminder, Some(Local::Do(Action::Remind { .. }))),
            "{reminder:?}"
        );
        for text in [
            "to si nepamatuj",
            "tohle si nepamatuj",
            "nepamatuj si to",
            "Nepamatuj si tohle, prosím.",
        ] {
            let forget = Some(Local::Do(Action::ForgetHeard));
            assert_eq!(find(text, &tools), forget, "{text}");
        }
    }

    #[test]
    fn only_an_order_converts_routines() {
        let (tools, _) = fake_tools("prevod-povel");
        let convert = Some(Local::Do(Action::ConvertRoutines));
        for text in [
            "převeď rutiny na úkoly",
            "Převeďte prosím rutiny na návyky.",
        ] {
            assert_eq!(find(text, &tools), convert, "{text}");
        }
        for text in [
            "nechci, abys převedla rutiny na úkoly",
            "proč jsi převedla rutiny na úkoly?",
            "připomeň mi ať převedu rutiny na úkoly",
            "nechci, převeď rutiny na úkoly",
        ] {
            assert_ne!(find(text, &tools), convert, "{text}");
        }
    }

    #[test]
    fn misheard_name_can_be_forgotten() {
        use crate::similar::Kind;
        let (tools, _) = fake_tools("preslech-jmena");
        let learned = &tools.learned;
        learned
            .heard_as(Kind::Task, "prochovi", "Zavolat Hrochovi")
            .unwrap();
        learned.heard_as(Kind::App, "slek", "Slack").unwrap();
        for (text, reply) in [
            ("zapomeň přeslech Slack", "Přeslech „slack“ v paměti nemám."),
            (
                "zapomeň přeslech kedluben",
                "Přeslech „kedluben“ v paměti nemám.",
            ),
        ] {
            assert_eq!(find(text, &tools), Some(Local::Say(reply.into())));
        }
        assert_eq!(learned.real_name("slek").as_deref(), Some("Slack"));
        assert!(learned.name_for(Kind::Task, "prochovi").is_some());

        for (word, reply) in [
            ("prochovi", "Přeslech „prochovi“ je pryč."),
            ("slek", "Přeslech „slek“ je pryč."),
        ] {
            let action = Action::ForgetSlip(word.into());
            let text = format!("zapomeň přeslech {word}");
            assert_eq!(find(&text, &tools), Some(Local::Do(action.clone())));
            assert!(learned.has_slip(word), "{word}");
            assert_eq!(tools.run(&action).unwrap(), reply);
        }
        assert_eq!(learned.name_for(Kind::Task, "prochovi"), None);
        assert_eq!(learned.real_name("slek"), None);
    }

    #[test]
    fn dictation_starts_from_any_wording() {
        let (tools, _) = fake_tools("diktat");
        let start = |app: Option<&str>, text: Option<&str>| {
            Some(Local::Dictate {
                app: app.map(Into::into),
                text: text.map(Into::into),
            })
        };
        for (text, expected) in [
            ("Budu diktovat.", start(None, None)),
            ("Diktuj.", start(None, None)),
            ("Teď ti budu diktovat text.", start(None, None)),
            ("Chci diktovat do okna.", start(None, None)),
            ("Piš, co říkám.", start(None, None)),
            ("Přepisuj všechno, co budu říkat.", start(None, None)),
            ("Piš sem, co ti diktuju", start(None, None)),
            ("Budu diktovat do otevřeného okna", start(None, None)),
            ("Diktuj do Wordu", start(Some("Wordu"), None)),
            (
                "Budu ti diktovat do poznámkového bloku.",
                start(Some("poznámkového bloku"), None),
            ),
            (
                "Zapisuj do okna Discord, co říkám",
                start(Some("Discord"), None),
            ),
            ("Piš do Wordu, co říkám.", start(Some("Wordu"), None)),
            (
                "Diktuj do Wordu: Dobrý den, posílám fakturu.",
                start(Some("Wordu"), Some("Dobrý den, posílám fakturu.")),
            ),
            (
                "Budu diktovat. Vážený pane Nováku,",
                start(None, Some("Vážený pane Nováku,")),
            ),
            ("Konec diktování.", Some(Local::EndDictation)),
            ("Přestaň diktovat", Some(Local::EndDictation)),
        ] {
            assert_eq!(find(text, &tools), expected, "{text}");
        }
        for text in [
            "Jak se diktuje do Wordu?",
            "Nebudu diktovat",
            "Co je to diktát",
            "Kdo mi včera diktoval ten dopis",
            "Diktoval mi to šéf do telefonu",
            "Piš rychleji",
        ] {
            let found = find(text, &tools);
            assert!(!matches!(found, Some(Local::Dictate { .. })), "{text}");
        }
    }

    #[test]
    fn windows_folders_and_search_stay_local() {
        let (tools, _) = fake_tools("okna");
        let find = |t| match find(t, &tools) {
            Some(Local::Do(action)) => format!("{action:?}"),
            other => format!("{other:?}"),
        };
        let chrome = "Google Chrome";
        for (text, action) in [
            (
                "Přepni na Chrome.",
                format!("app: Some({chrome:?}), place: Front"),
            ),
            ("Minimalizuj to okno", "app: None, place: Minimized".into()),
            (
                "Dej Spotify doleva",
                "app: Some(\"Spotify\"), place: Left".into(),
            ),
            ("Ukaž plochu", "Screen(Desktop)".into()),
            (
                "Otevři stažené soubory.",
                "OpenFolder(\"Stažené soubory\")".into(),
            ),
            (
                "Najdi na internetu levný psací stůl.",
                "WebSearch(\"levný psací stůl\")".into(),
            ),
            (
                "Najdi na webu levný psací stůl.",
                "WebSearch(\"levný psací stůl\")".into(),
            ),
            ("Ztlum Spotify", "app: \"Spotify\", change: Mute".into()),
            ("Ztlum zvuk", "Volume(Mute)".into()),
        ] {
            assert!(find(text).contains(&action), "{text}: {}", find(text));
        }
        for text in [
            "Dej mi pokoj",
            "Přepni to",
            "Přepni na další skladbu",
            "Najdi mi dobrý film",
            "Hoď to do poznámek",
        ] {
            assert_eq!(find(text), "None", "{text}");
        }
        assert!(find("To si nepamatuj.").contains("nic nemám"));
    }

    #[test]
    fn apps_open_and_close_without_a_model() {
        let (tools, _) = fake_tools("aplikace");
        let find = |t| find(t, &tools);
        let open = |n: &str| Some(Local::Do(Action::OpenApp(n.into())));
        let close = |n: &str| Some(Local::Do(Action::CloseApp(n.into())));
        assert_eq!(find("Otevři ho."), None);
        tools.notice_app("Novinky z mého Spotify.");
        assert_eq!(find("Otevři ho znovu."), open("Spotify"));
        assert_eq!(find("Dobře, tak zavři Spotify."), close("Spotify"));
        assert_eq!(find("Můžeš zavřít ten Spotify?"), close("Spotify"));
        assert_eq!(find("Luno, ukonči prosím Chrome."), close("Google Chrome"));
        assert_eq!(find("Zavři to."), close("Spotify"));
        for (text, reply) in [
            ("Zavři Spotify a ulož to.", Reply::Save),
            ("Zavři Spotify bez uložení.", Reply::Discard),
            ("Zavři Chrome a neukládej to.", Reply::Discard),
            ("Ukonči Chrome natvrdo.", Reply::Force),
        ] {
            let app = if text.contains("Chrome") {
                "Google Chrome"
            } else {
                "Spotify"
            };
            let wanted = Action::close(app.into(), Some(reply));
            assert_eq!(find(text), Some(Local::Do(wanted)), "{text}");
        }
        let both = both_apps("Luno, otevři Spotify a Chrome.", &tools);
        assert_eq!(both.unwrap()[1], "otevři Chrome.");
        assert_eq!(both_apps("otevři Spotify a řekni vtip", &tools), None);
        assert_eq!(find("Můžeš mi otevřít Chrome?"), open("Google Chrome"));
        for text in [
            "nezavírej Spotify",
            "vypni hudbu",
            "zavři všechna okna",
            "zavři oči",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
    }

    #[test]
    fn bulk_needs_the_whole_sentence() {
        let (tools, _) = fake_tools("hromadne-cela-veta");
        for text in [
            "smaž všechny připomínky zítra",
            "zapomeň naučené povely Petra",
            "smaž záznam o tom co se dělo včera",
            "smaž první dvě rutiny",
            "zruš všechny časovače zítra",
        ] {
            let found = find(text, &tools);
            let bulk = matches!(
                found,
                Some(Local::Do(
                    Action::CancelReminders
                        | Action::CancelRoutines
                        | Action::ForgetLearned
                        | Action::ClearLog
                        | Action::CancelTimers
                ))
            );
            assert!(!bulk, "{text}: {found:?}");
        }
        assert_eq!(
            find("zruš všechny rutiny", &tools),
            Some(Local::Do(Action::CancelRoutines))
        );
        for sentence in ["ztlum zvuk", "zesil", "otevři Spotify"] {
            let plan = crate::routines::Plan {
                at: Now::local().stamp() + 3600,
                repeat: crate::when::Repeat::Denne,
                sentence: sentence.into(),
            };
            tools.routines.add(plan, Now::local()).unwrap();
        }
        let Some(Local::Do(action)) = find("smaž první dvě rutiny", &tools) else {
            panic!("není to akce");
        };
        for action in tools.settle(vec![action], Vec::new()).unwrap().0 {
            tools.run(&action).unwrap();
        }
        assert_eq!(tools.routines.all().len(), 1);
    }

    #[test]
    fn numbered_tabs_are_not_the_last() {
        let (tools, _) = fake_tools("prvni-dve-zalozky");
        for text in [
            "zavři první dvě záložky",
            "zavři druhé dvě záložky",
            "zavři prvních pět záložek",
            "zavři předposlední dvě záložky",
            "zavři dvě záložky v prohlížeči",
        ] {
            let found = find(text, &tools);
            let closes = matches!(
                found,
                Some(Local::Offer { .. } | Local::All(_) | Local::Do(Action::Tab(_)))
            );
            assert!(!closes, "{text}: {found:?}");
        }
        // Zdvořilost z dvou záložek druhou neudělá, dál se jen ptá.
        let found = find("zavři dvě záložky, díky", &tools);
        assert!(
            matches!(&found, Some(Local::Offer { offer, .. })
                if offer.question == "Mám zavřít poslední dvě záložky?" && offer.yes.len() == 2),
            "{found:?}"
        );
    }

    #[test]
    fn two_timers_in_one_sentence_are_not_one_name() {
        let (tools, _) = fake_tools("dva-v-jedne-vete");
        tools.timers.set(600, "vajíčka").unwrap();
        tools.timers.set(900, "těsto").unwrap();
        let text = "zruš časovač na vajíčka a těsto";
        let found = find(text, &tools);
        assert!(
            !matches!(found, Some(Local::Do(Action::CancelTimer(_)))),
            "{found:?}"
        );
        // Takhle pojmenovaný časovač se ale zruší.
        tools.timers.set(600, "vajíčka a těsto").unwrap();
        assert_eq!(
            find(text, &tools),
            Some(Local::Do(Action::CancelTimer("vajíčka a těsto".into())))
        );
    }

    #[test]
    fn courtesy_is_not_a_timer_name() {
        let (tools, _) = fake_tools("zdvorily-casovac");
        tools.timers.set(600, "vajíčka").unwrap();
        for (text, which) in [
            ("vypni časovač, díky", ""),
            ("zruš ten časovač co běží", ""),
            ("zruš časovač pro vajíčka", "vajíčka"),
            ("zruš časovač na vajíčka, díky moc", "vajíčka"),
            ("zruš časovač vajíčka", "vajíčka"),
        ] {
            assert_eq!(
                find(text, &tools),
                Some(Local::Do(Action::CancelTimer(which.into()))),
                "{text}"
            );
        }
        assert_eq!(
            find("zruš ty časovače", &tools),
            Some(Local::Do(Action::CancelTimers))
        );
        // Co názvem není, se jako název nebere.
        for text in [
            "zruš časovač, už ho nepotřebuju",
            "zruš časovač co je na těsto",
        ] {
            let found = find(text, &tools);
            assert!(
                !matches!(found, Some(Local::Do(Action::CancelTimer(_)))),
                "{text}: {found:?}"
            );
        }
    }

    #[test]
    fn watched_program_must_run() {
        let (tools, _) = fake_tools("hlidany-program");
        let said = "HandBrake teď neběží, hlídat ho nemůžu.";
        assert_eq!(
            find("upozorni mě, až skončí HandBrake", &tools),
            Some(Local::Say(said.into()))
        );
        // Nainstalovaný, ale vypnutý program ohlásí provedení.
        let Some(Local::Do(action)) = find("upozorni mě, až skončí Google Chrome", &tools)
        else {
            panic!("není to akce");
        };
        assert_eq!(
            tools.run(&action).unwrap(),
            "Google Chrome teď neběží, hlídat ho nemůžu."
        );
    }

    #[test]
    fn delete_words_are_the_same() {
        let (tools, _) = fake_tools("slova-mazani");
        for what in [
            "úkol účetní",
            "návyk běhat",
            "projekt Dům",
            "poznámku mléko",
            "schůzku s Petrem",
            "rutinu s počasím",
            "připomínku na zubaře",
            "budík na sedm",
            "časovač na těsto",
            "časovač",
            "všechny časovače",
        ] {
            let wanted = find(&format!("smaž {what}"), &tools);
            assert!(matches!(wanted, Some(Local::Do(_))), "{what}: {wanted:?}");
            for verb in ["zruš", "odstraň", "odeber", "vymaž"] {
                assert_eq!(
                    find(&format!("{verb} {what}"), &tools),
                    wanted,
                    "{verb} {what}"
                );
            }
        }
    }

    #[test]
    fn polite_ending_is_not_part_of_the_name() {
        let (tools, _) = fake_tools("zdvorile-mazani");
        for what in [
            "úkol mléko",
            "návyk číst",
            "projekt Dům",
            "poznámku mléko",
            "schůzku s Petrem",
            "rutinu s počasím",
            "připomínky koš a léky",
        ] {
            let wanted = find(&format!("smaž {what}"), &tools);
            for tail in [", prosím.", " prosím", ", Luno."] {
                let said = format!("smaž {what}{tail}");
                assert_eq!(find(&said, &tools), wanted, "{said}");
            }
        }
    }

    #[test]
    fn polite_ending_is_not_added_to_items() {
        let (tools, _) = fake_tools("zdvorile-zakladani");
        for (said, tail) in [
            ("nastav časovač na deset minut", ", prosím"),
            ("nastav budík na sedm a na osm", ", prosím"),
            ("přidej úkoly mléko a chleba", ", díky"),
            ("přidej úkoly mléko a chleba", ", prosím."),
            ("přidej úkol koupit mléko", ", děkuju moc"),
        ] {
            let wanted = find(said, &tools);
            assert!(wanted.is_some(), "{said}");
            let polite = format!("{said}{tail}");
            assert_eq!(find(&polite, &tools), wanted, "{polite}");
        }
        // Díky bez čárky patří do názvu.
        assert_eq!(
            find("přidej úkol napsat babičce díky", &tools),
            Some(Local::Do(Action::AddTask("napsat babičce díky".into())))
        );
    }

    #[test]
    fn polite_ending_does_not_spoil_postponing() {
        let tools = crate::tools::tests::probe("zdvorile-odlozeni");
        for (said, tail) in [
            ("odlož připomínku zubař na pátek", " prosím tě"),
            ("odlož úkol účetní o týden", ", děkuju"),
            ("posuň schůzku o hodinu", " prosím tě"),
        ] {
            let polite = format!("{said}{tail}");
            assert_eq!(find(&polite, &tools), find(said, &tools), "{polite}");
        }
    }

    #[test]
    fn postponing_a_task_to_an_hour_reminds_then() {
        let tools = crate::tools::tests::probe("odlozeni-ukolu-na-hodinu");
        let tomorrow = (Now::local().stamp().div_euclid(86400) + 1) * 86400;
        for (said, hour, day) in [
            ("odlož úkol účetní na devět", 9, None),
            ("odlož úkol účetní na zítra na sedm", 7, Some(tomorrow)),
        ] {
            let found = find(said, &tools);
            let Some(Local::Do(Action::Remind { at, text, .. })) = found else {
                panic!("{said}: {found:?}");
            };
            assert_eq!(text, "úkol účetní", "{said}");
            assert_eq!(at.rem_euclid(86400), hour * 3600, "{said}");
            assert!(at > Now::local().stamp(), "{said}");
            assert!(day.is_none_or(|day| at == day + hour * 3600), "{said}");
        }
    }

    #[test]
    fn postponing_by_a_qualifier_moves_that_one() {
        let tools = crate::tools::tests::probe("odlozeni-privlastkem");
        for (said, wanted) in [
            ("odlož zítřejší připomínku na pátek", "zitra"),
            ("odlož zítřejší připomínku o hodinu", "zitra"),
            ("odlož ranní budík na osm", "ranní budík"),
        ] {
            let found = find(said, &tools);
            assert!(
                matches!(
                    &found,
                    Some(Local::Do(Action::MoveReminder { which, .. })) if which == wanted
                ),
                "{said}: {found:?}"
            );
        }
    }

    #[test]
    fn nothing_ends_every_watch() {
        let (tools, _) = fake_tools("nic-nehlidej");
        for text in ["Už nic nehlídej.", "Nehlídej nic."] {
            let all = Some(Local::Do(Action::CancelWatches));
            assert_eq!(find(text, &tools), all, "{text}");
        }
    }

    #[test]
    fn rotation_example_in_the_manual_repeats() {
        let (tools, _) = fake_tools("strida-z-navodu");
        let examples = manual_examples();
        let example = examples.iter().find(|e| e.contains("střídavě"));
        let example = example.expect("návod o střídání mluví");
        let said = task(example, &tools);
        assert!(said.every.is_some(), "{example}: {}", said.text);
    }

    #[test]
    fn whole_sentence_rules_leave_the_rest() {
        let (tools, _) = fake_tools("cela-veta");
        let find = |t| find(t, &tools);
        for text in [
            "Dej Chrome doleva a obnov stránku",
            "odškrtni účetní a ztlum zvuk",
            "klikni na Další, ztlum zvuk",
            "otevři Dokumenty a zavři Spotify",
            "zavři záložku, ztlum zvuk",
            // „Ulož to“ patří jen k druhému zavření.
            "zavři Chrome a zavři Spotify a ulož to",
            "zavři Chrome, zavři Spotify a ulož to",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
        for (text, reply) in [
            ("zavři Spotify a ulož to", Reply::Save),
            ("zavři Spotify a smaž změny", Reply::Discard),
        ] {
            let app = "Spotify".into();
            let wanted = Some(Local::Do(Action::CloseAnd { app, reply }));
            assert_eq!(find(text), wanted, "{text}");
        }
        // Co se má napsat, zůstane celé, i když to zní jako další povel.
        for (verb, text) in [
            ("vepiš", "dej vědět a vypni zvuk"),
            ("vlož", "pošli mi to a zavolej"),
            ("zadej", "zavolej mi, dej vědět"),
            ("napsat", "zavolej mi a dej vědět"),
        ] {
            let wanted = Some(Local::Do(Action::Write {
                field: None,
                text: text.into(),
                submit: false,
            }));
            assert_eq!(super::find(&format!("{verb} sem {text}"), &tools), wanted);
        }
        let task = "koupit chleba a zavolat Petrovi";
        assert_eq!(
            find(&format!("odškrtni {task}")),
            Some(Local::Do(Action::TaskDone(task.into())))
        );
    }

    #[test]
    fn second_command_is_not_a_name() {
        let (tools, _) = fake_tools("druhy-povel");
        for text in [
            "přidej úkol koupit chleba a přidej úkol zavolat mámě",
            "smaž úkol mléko a zesil",
            "přidej úkol koupit mléko a otevři Spotify",
            "přidej do kalendáře zítra v devět poradu a otevři Teams",
            "přidej návyk číst a ztlum zvuk",
            "založ projekt Dům a otevři Spotify",
            "nastav budík na sedm a vypni bluetooth",
            "začni měřit čas na web a otevři Teams",
            "zruš schůzku s Petrem a otevři Teams",
            "připomeň mi zítra v osm mléko a ztlum zvuk",
            "smaž rutinu s počasím a zesil",
            // Infinitiv ještě patří k názvu, rozkaz za ním už ne.
            "přidej úkol koupit mléko a zavolat mámě a ztlum zvuk",
        ] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
    }

    #[test]
    fn name_with_an_and_stays_whole() {
        let (tools, _) = fake_tools("nazev-s-a");
        for (text, name) in [
            ("přidej úkol koupit chleba a mléko", "koupit chleba a mléko"),
            ("přidej úkol zavolat mámě a tátovi", "zavolat mámě a tátovi"),
            (
                "přidej úkol koupit chleba a zavolat Petrovi",
                "koupit chleba a zavolat Petrovi",
            ),
            // Podstatná jména, která bez háčků a čárek znějí jako rozkaz.
            (
                "přidej úkol koupit barvu a nápis na dveře",
                "koupit barvu a nápis na dveře",
            ),
            (
                "přidej úkol připravit přihlášku a výběr fotek",
                "připravit přihlášku a výběr fotek",
            ),
            // Název začal rozkazem, další rozkaz tedy patří k němu.
            (
                "přidej úkol vypni troubu a zavři okna",
                "vypni troubu a zavři okna",
            ),
        ] {
            let wanted = Some(Local::Do(Action::AddTask(name.into())));
            assert_eq!(find(text, &tools), wanted, "{text}");
        }
        let project = crate::projects::Ask::New("Dům a zahrada".into());
        assert_eq!(
            find("založ projekt Dům a zahrada", &tools),
            Some(Local::Do(Action::Project(project)))
        );
        for (text, what) in [
            (
                "připomeň mi zítra v osm vzít klíče a deštník",
                "vzít klíče a deštník",
            ),
            ("připomeň mi zítra v osm, vypni troubu", "vypni troubu"),
            ("upozorni mě zítra v osm, vypni troubu", "vypni troubu"),
        ] {
            assert_eq!(reminder(text, &tools).2, what, "{text}");
        }
    }

    /// Rutina smí mít povelů víc, čas platí pro všechny.
    #[test]
    fn routine_keeps_all_its_commands() {
        let (tools, _) = fake_tools("rutina-vic-povelu");
        let found = find("každý den v osm ztlum zvuk a otevři Spotify", &tools);
        let Some(Local::Routine(routines::Request::Add(plan))) = found else {
            panic!("{found:?}");
        };
        assert_eq!(plan.sentence, "ztlum zvuk a otevři Spotify");
    }

    #[test]
    fn pronoun_means_the_app_from_the_same_sentence() {
        let chrome = Some("Google Chrome");
        for (part, thing, wanted) in [
            ("dej ho doleva", chrome, Some("dej Google Chrome doleva")),
            ("zavři to", chrome, Some("zavři Google Chrome")),
            (
                "zavři prosím ji.",
                chrome,
                Some("zavři prosím Google Chrome"),
            ),
            (
                "zavři ho a ulož to",
                chrome,
                Some("zavři Google Chrome a ulož to"),
            ),
            ("ulož to", chrome, Some("ulož to")),
            (
                "dej to okno doleva",
                chrome,
                Some("dej Google Chrome doleva"),
            ),
            (
                "maximalizuj to okno",
                chrome,
                Some("maximalizuj Google Chrome"),
            ),
            ("zavři to okno", None, None),
            // Hlasitost ani posouvání stránky „to“ aplikací nedělají.
            ("dej to hlasitěji", chrome, Some("dej to hlasitěji")),
            ("dej to trochu tišeji", chrome, Some("dej to trochu tišeji")),
            ("sjeď to dolů", chrome, Some("sjeď to dolů")),
            ("dej ho doleva", None, None),
            ("zavři to", None, None),
            ("vypni to", None, None),
            ("dej to doleva", None, Some("dej to doleva")),
            ("ztlum zvuk", None, Some("ztlum zvuk")),
            // Zájmeno v textu nebo v názvu úkolu s oknem nesouvisí.
            ("napiš sem jak to jde", chrome, Some("napiš sem jak to jde")),
            ("přidej úkol odnést ho", None, Some("přidej úkol odnést ho")),
        ] {
            assert_eq!(with_thing(part, thing).as_deref(), wanted, "{part}");
        }
    }

    #[test]
    fn loudness_is_understood_with_small_words() {
        for (text, change) in [
            ("ztlum hudbu", Some(Volume::Mute)),
            ("zesil hudbu", Some(Volume::Up)),
            ("zeslab hudbu", Some(Volume::Down)),
            ("ztiš tu hudbu", Some(Volume::Down)),
            ("Vypni mi ten zvuk, prosím.", Some(Volume::Mute)),
            ("Ztlum to úplně", Some(Volume::Mute)),
            ("Trochu to ztiš", Some(Volume::Down)),
            ("Luno, ještě trošku zesil", Some(Volume::Up)),
            ("Zapni zase zvuk", Some(Volume::Unmute)),
            ("Zruš ztlumení", Some(Volume::Unmute)),
            // Řekne se za hodinu, ne hned, a „ztlum to“ může být i světlo.
            ("Za hodinu ztiš zvuk", None),
            ("Nevypínej zvuk", None),
            ("Vypni to", None),
            ("Ztlum to", None),
            ("Zesil zvuk na čtyřicet", None),
        ] {
            assert_eq!(loudness(text), change, "{text}");
        }
    }

    #[test]
    fn simple_requests_stay_local() {
        let (tools, _) = fake_tools("local");
        let find = |t| find(t, &tools);
        assert!(matches!(find("Luno, kolik je hodin?"), Some(Local::Say(_))));
        let now = Now::local();
        let later = |minutes: i64| Now::from_stamp(now.stamp() + minutes * 60).time();
        for (text, minutes) in [
            ("kolik bude za hodinu hodin", 60),
            ("Kolik bude hodin za dvě hodiny?", 120),
            ("a kolik bude za dvacet minut", 20),
        ] {
            let said = clock_later(text, now);
            assert_eq!(said, Some(format!("Bude {}.", later(minutes))), "{text}");
        }
        for text in [
            "kolik bude za hodinu stupňů",
            "za kolik hodin bude půlnoc",
            "za hodinu mi zavolej",
        ] {
            assert_eq!(clock_later(text, now), None, "{text}");
        }
        assert_eq!(find("Zesil."), Some(Local::Do(Action::Volume(Volume::Up))));
        assert_eq!(
            find("Wypnij zwuk."),
            Some(Local::Do(Action::Volume(Volume::Mute)))
        );
        assert_eq!(
            find("Zapnij zwuk."),
            Some(Local::Do(Action::Volume(Volume::Unmute)))
        );
        assert_eq!(
            find("Otevři mi prosím Spotify"),
            Some(Local::Do(Action::OpenApp("Spotify".into())))
        );
        assert_eq!(
            find("spusť chrome"),
            Some(Local::Do(Action::OpenApp("Google Chrome".into())))
        );
        assert_eq!(find("Ticho!"), Some(Local::Silence));
        assert_eq!(find("Děkuji, to je vše."), Some(Local::Silence));
        for (text, action) in [
            ("vypni počítač", Action::Power(Power::Shutdown)),
            ("restartuj počítač", Action::Power(Power::Restart)),
            (
                "odinstaluj program Stará hra",
                Action::Uninstall("stara hra".into()),
            ),
            (
                "zruš připomínku na zubaře",
                Action::CancelReminder("zubare".into()),
            ),
            ("zruš připomínku", Action::CancelReminder(String::new())),
            ("zruš všechny připomínky", Action::CancelReminders),
            ("jaké mám připomínky", Action::SpeakReminders),
        ] {
            assert_eq!(find(text), Some(Local::Do(action)), "{text}");
        }
        assert!(matches!(
            find("připomeň mi zítra v osm zavolat mámě"),
            Some(Local::Do(Action::Remind { text, .. })) if text == "zavolat mámě"
        ));
        for said in [
            "připomeň mi, až přijdu domů, vynést koš",
            "až budu doma, připomeň mi vynést koš",
            "dej mi vědět, až přijdu domů, vynést koš",
        ] {
            assert!(matches!(
                find(said),
                Some(Local::Do(Action::Remind { text, home: true, .. })) if text == "vynést koš"
            ));
        }
        assert!(matches!(
            find("připomeň mi koupit mléko"),
            Some(Local::AskWhen { .. })
        ));
    }

    /// Za kolik dní, v kolik minut po půlnoci a s jakým textem se připomene.
    fn reminder(said: &str, tools: &Tools) -> (i64, i64, String) {
        let today = Now::local().stamp().div_euclid(86400);
        match find(said, tools) {
            Some(Local::Do(Action::Remind { at, text, .. })) => (
                at.div_euclid(86400) - today,
                at.rem_euclid(86400) / 60,
                text,
            ),
            other => panic!("{said}: {other:?}"),
        }
    }

    #[test]
    fn czech_by_is_not_an_hour() {
        let (tools, _) = fake_tools("ceske-by");
        for (said, hour, content) in [
            (
                "připomeň mi zítra, že by 10 lístků stačilo",
                9,
                "10 lístků stačilo",
            ),
            (
                "zítra v osm mi připomeň, že by 5 lidí mělo přijít",
                8,
                "5 lidí mělo přijít",
            ),
            (
                "připomeň mi zítra, že by ten lístek stačil",
                9,
                "ten lístek stačil",
            ),
        ] {
            let (days, minutes, text) = reminder(said, &tools);
            assert_eq!((days, minutes), (1, hour * 60), "{said}");
            assert!(text.contains(content), "{said}: {text}");
        }
        let (days, minutes, text) = reminder("připomeň mi v pátek že by 3 dny stačily", &tools);
        // 1. 1. 1970 byl čtvrtek.
        let today = Now::local().stamp().div_euclid(86400);
        assert_eq!(((today + days).rem_euclid(7), minutes), (1, 9 * 60));
        assert!(text.contains("3 dny stačily"), "{text}");
    }

    #[test]
    fn english_time_still_works() {
        let (tools, _) = fake_tools("anglicky-cas");
        for (said, content) in [
            ("remind me tomorrow at nine to call zubař", "call zubař"),
            ("připomeň mi call mum tomorrow at nine", "call mum"),
        ] {
            let (days, minutes, text) = reminder(said, &tools);
            assert_eq!((days, minutes), (1, 9 * 60), "{said}");
            assert!(text.contains(content), "{said}: {text}");
        }
        let (days, minutes, text) = reminder("remindni mi zítra close ticketu", &tools);
        assert_eq!((days, minutes, text.as_str()), (1, 9 * 60, "close ticketu"));
        // Bez „am“ a „pm“ platí nejbližší desátá.
        let (_, minutes, text) = reminder("remind me by 10 to leave", &tools);
        assert_eq!(minutes % (12 * 60), 10 * 60);
        assert!(text.contains("leave"), "{text}");
    }

    #[test]
    fn week_sentences_make_no_routine() {
        let (tools, _) = fake_tools("tyden-neni-tydne");
        // Středa 23. prosince 2026
        let now = Now::parse("2026-12-23 10:00").unwrap();
        for (said, text, due) in [
            (
                "přidej úkol dokončit zprávu do konce týdne",
                "dokončit zprávu",
                "2026-12-27",
            ),
            (
                "přidej úkol odevzdat výkaz do týdne",
                "odevzdat výkaz",
                "2026-12-30",
            ),
            (
                "přidej úkol odevzdat výkaz do tydne",
                "odevzdat výkaz",
                "2026-12-30",
            ),
        ] {
            let Some(Local::Do(Action::AddTask(task))) = find(said, &tools) else {
                panic!("{said}: {:?}", find(said, &tools));
            };
            let task = crate::tasks::read(&task, now);
            let due = Now::parse(&format!("{due} 00:00")).unwrap().stamp() / crate::clock::DAY;
            assert_eq!((task.text.as_str(), task.due), (text, Some(due)), "{said}");
            assert_eq!(task.every, None, "{said}");
        }
        for text in [
            "otevři fakturu z minulého týdne",
            "ukaž mi úkoly z minulého týdne",
            "otevři Outlook do týdne",
        ] {
            let found = find(text, &tools);
            assert!(
                !matches!(found, Some(Local::Routine(_))),
                "{text}: {found:?}"
            );
        }
        for text in [
            "připomeň mi do týdne zaplatit nájem",
            "připomeň mi na konci týdne zaplatit nájem",
            "dej mi do kalendáře poradu během týdne",
        ] {
            let found = find(text, &tools);
            assert!(
                matches!(found, Some(Local::AskWhen { .. })),
                "{text}: {found:?}"
            );
        }
    }

    #[test]
    fn phrases_with_filler_words_work() {
        let (tools, _) = fake_tools("vata-ve-frazi");
        for (text, wanted) in [
            ("co si o mně pamatuješ", Action::SpeakFacts),
            ("nech si ty vtipy", Action::SetStyle(Style::Strucny)),
        ] {
            assert_eq!(find(text, &tools), Some(Local::Do(wanted)), "{text}");
        }
        assert_eq!(
            find("co tě zdržuje", &tools),
            find("jak rychle odpovídáš", &tools)
        );
        assert!(find("co tě zdržuje", &tools).is_some());
    }

    #[test]
    fn deleting_everything_needs_exact_words() {
        let (tools, _) = fake_tools("mazani-presne");
        let bulk = [
            Action::CancelReminders,
            Action::CancelTimers,
            Action::ForgetLearned,
            Action::ClearLog,
        ];
        let is_bulk = |found: &Option<Local>| match found {
            Some(Local::Do(action)) => bulk.contains(action),
            _ => false,
        };
        for text in [
            "smaž všechny připomínky zítra",
            "smaž připomínku",
            "zapomeň naučené povely zítra",
            "smaž záznam o tom co se dělo včera",
        ] {
            let found = find(text, &tools);
            assert!(!is_bulk(&found), "{text}: {found:?}");
        }
        for text in [
            "tak smaž všechny připomínky",
            "vypni časovače",
            "zapomeň, co ses naučila",
            "vymaž prosím historii",
        ] {
            let found = find(text, &tools);
            assert!(is_bulk(&found), "{text}: {found:?}");
        }
    }

    #[test]
    fn everything_else_goes_to_the_model() {
        let (tools, _) = fake_tools("model");
        for text in [
            "otevři okno",
            "neotvírej Spotify",
            "kolik je hodin v Tokiu",
            "co je to Spotify",
            "kolik je dvakrát osm",
            "otevři Spotify a pusť jazz na nízkou hlasitost",
            "",
            "zvuk",
            "proč je dnes ticho",
            "kolik jsem utratil za benzín",
            "nevypínej počítač",
            "vypni zvuk na počítači",
            "odinstaluj hru a smaž soubory",
            "jak odinstaluju hru",
        ] {
            assert_eq!(find(text, &tools), None, "„{text}“");
        }
    }

    #[test]
    fn numeric_date_of_a_reminder_is_not_an_hour() {
        let (tools, _) = fake_tools("pripominka-na-datum");
        let now = Now::parse("2026-12-23 10:00").unwrap();
        for (at, text) in [
            ("2026-12-24 09:00", "kapr"),
            ("2026-12-29 12:10", "banka"),
            ("2026-12-30 08:10", "léky"),
            ("2026-12-31 07:10", "budíček"),
            ("2027-10-12 09:00", "revize"),
        ] {
            let at = Now::parse(at).unwrap().stamp();
            let once = crate::when::Repeat::Jednou;
            tools.reminders.add(at, text, once, false, now).unwrap();
        }
        for (said, wanted) in [
            ("zruš připomínku na 24. 12.", "kapr"),
            ("Zruš připomínku na 24.12.", "kapr"),
            ("zruš připomínku na 24. 12. v devět", "kapr"),
            ("zruš připomínku na 12. 10.", "revize"),
            ("zruš připomínku na 12.10", "banka"),
            ("Zruš připomínku na 9.", "kapr, revize"),
            // Tečka za hodinou na konci věty z ní datum nedělá.
            ("Zruš připomínku v 8.10.", "léky"),
            ("Zruš budík na 7.10.", "budíček"),
        ] {
            let Some(Local::Do(Action::CancelReminder(query))) = find(said, &tools) else {
                panic!("{said}");
            };
            let found = tools.reminders.matching(&query, now).into_iter();
            let found: Vec<String> = found.map(|r| r.text).collect();
            assert_eq!(found.join(", "), wanted, "{said}: {query}");
        }
    }

    #[test]
    fn reminders_are_cancelled_however_it_is_said() {
        let (tools, _) = fake_tools("zruseni-pripominky");
        for (text, query) in [
            ("zruš mi připomínku", ""),
            ("zruš tu připomínku na zítra", "zitra"),
            ("zruš prosím zítřejší připomínku", "zitrejsi"),
            ("smaž mi tu připomínku na zítra v osm", "zitra v 8"),
            ("vymaž moji připomínku na zubaře", "zubare"),
            ("odeber tuhle připomínku", ""),
            ("odstraň připomínku na 8:05", "8:05"),
            ("Zrušte páteční připomínku na zubaře.", "patecni zubare"),
            ("zruš budík", "budik"),
            ("zruš mi budík na sedm", "budik na 7"),
            ("zruš budík v počítači", "budik"),
            ("zruš budík na počítači na sedm", "budik na 7"),
            // U připomínky může být počítač to, o čem je.
            ("zruš připomínku na počítač", "pocitac"),
            ("zruš připomínky na zítra", "zitra"),
            // Schůzka je tu v textu připomínky, kalendář se neptá.
            ("zruš připomínku na schůzku", "schuzku"),
        ] {
            let wanted = Some(Local::Do(Action::CancelReminder(query.into())));
            assert_eq!(find(text, &tools), wanted, "{text}");
        }
        for text in [
            "nezruš připomínku",
            "zruš budík v telefonu",
            "zruš připomínku?",
            "zruš připomínku a zesil",
            "zruš schůzku se zubařem",
            "zruš ji",
            "zruš tu druhou",
        ] {
            let found = find(text, &tools);
            let cancels = matches!(found, Some(Local::Do(Action::CancelReminder(_))));
            assert!(!cancels, "{text}: {found:?}");
        }
        assert_eq!(
            find("zruš všechny připomínky", &tools),
            Some(Local::Do(Action::CancelReminders))
        );
    }

    #[test]
    fn a_repeat_reminders_cannot_read_goes_to_the_model() {
        let (tools, _) = fake_tools("kazde-druhe");
        for said in [
            "remind me every other Monday at six to take out the trash",
            "remind me every other week on Friday at six to water the plants",
            "remind me every other Monday take out the trash",
            "remind me every second Monday at six to take out the trash",
            "remind me every two weeks on Friday at six to water the plants",
            "remind me every 3 days at six to water the plants",
            "připomeň mi every other Monday at six to take out the trash",
            "remind me to water the plants every other Monday at six",
            "remind me to water the plants every second Monday at six",
            "remind me about the trash every other Monday at six",
            "remind me to call mum every last Friday at six",
            "remind me to water the plants every third Monday at six",
            "remind me to water the plants every 2nd Monday at six",
        ] {
            assert_eq!(find(said, &tools), None, "{said}");
        }
        for said in [
            "remind me every other day at six to water the plants",
            "remind me every Monday at six to take out the trash",
            "remind me at six to check every other box",
        ] {
            assert!(find(said, &tools).is_some(), "{said}");
        }
    }

    #[test]
    fn a_repeat_tasks_and_events_cannot_read_is_not_saved_once() {
        let (tools, _) = fake_tools("kazde-druhe-ukol");
        for said in [
            "add a task to water the plants every other Monday at six",
            "add a task take out the trash every second Monday at eight",
            "add a meeting with Peter every other Monday at six",
            "schedule a meeting with Peter every other Monday at six",
            "add to my calendar yoga every other Monday at six",
            "add tasks buy milk, water the plants every other Monday at six",
        ] {
            let found = find(said, &tools);
            let saved = matches!(found, Some(Local::Do(_) | Local::All(_)));
            assert!(!saved, "{said}: {found:?}");
        }
        for (said, wanted) in [
            (
                "remind me to water the plants every Monday at six",
                "repeat: Tydne",
            ),
            (
                "remind me to check every other box at six",
                "repeat: Jednou",
            ),
            ("add a task to water the plants every Monday", "AddTask("),
            ("add a meeting with Peter on Monday at six", "Calendar(Add("),
        ] {
            let found = format!("{:?}", find(said, &tools));
            assert!(found.contains(wanted), "{said}: {found}");
        }
    }

    #[test]
    fn dictated_text_keeps_its_please() {
        let (tools, _) = fake_tools("nadiktovane-please");
        let czech = crate::mixed::to_czech("type here please find attached the invoice").unwrap();
        assert_eq!(
            find(&czech, &tools),
            Some(Local::Do(Action::Write {
                field: None,
                text: "please find attached the invoice".into(),
                submit: false,
            }))
        );
    }

    #[test]
    fn cancel_it_means_what_was_just_read() {
        let (tools, _) = fake_tools("zrus-it");
        let now = Now::local();
        let once = crate::when::Repeat::Jednou;
        let at = now.stamp() + 3600;
        tools.reminders.add(at, "zubař", once, false, now).unwrap();
        for text in ["cancel it", "delete it"] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
        let Some(Local::Do(list)) = find("jaké mám připomínky", &tools) else {
            panic!("list");
        };
        tools.run(&list).unwrap();
        let ids = tools.mentioned_reminders();
        let wanted = Some(Local::Do(Action::CancelReminder(ids[0].clone())));
        for text in ["cancel it", "delete it", "Please cancel it.", "zruš ji"] {
            assert_eq!(find(text, &tools), wanted, "{text}");
        }
    }

    fn is_routine(found: &Option<Local>) -> bool {
        matches!(found, Some(Local::Routine(_)))
    }

    /// Co věta udělá. `None` u všeho, co žádnou akci hned neprovede.
    fn actions(text: &str, tools: &Tools) -> Option<Vec<Action>> {
        match find(text, tools)? {
            Local::Do(action) => Some(vec![action]),
            Local::All(actions) => Some(actions),
            _ => None,
        }
    }

    fn task(text: &str, tools: &Tools) -> crate::tasks::Said {
        match find(text, tools) {
            Some(Local::Do(Action::AddTask(task))) => crate::tasks::read(&task, Now::local()),
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn named_kind_decides() {
        let (tools, _) = fake_tools("jmenovany-druh");
        for (text, name) in [
            ("přidej úkol vynést koš každé pondělí", "vynést koš"),
            ("každé pondělí přidej úkol vynést koš", "vynést koš"),
            ("Luno, každé pondělí přidej úkol vynést koš.", "vynést koš"),
            (
                "přidej pravidelný úkol zalít kytky každý den",
                "zalít kytky",
            ),
            (
                "vytvoř opakovaný úkol vynést koš každé pondělí",
                "vynést koš",
            ),
            (
                "přidej opakující se úkol vynést koš každé pondělí",
                "vynést koš",
            ),
            ("každý druhý týden přidej úkol vynést koš", "vynést koš"),
            // Druh dál ve větě patří k názvu.
            (
                "přidej úkol připravit schůzku a budík každé pondělí",
                "připravit schůzku a budík",
            ),
        ] {
            let task = task(text, &tools);
            assert_eq!(task.text, name, "{text}");
            assert!(task.every.is_some(), "{text}");
        }
        for (text, name) in [
            ("přidej návyk cvičit každý den", "cvičit každý den"),
            ("každý den přidej návyk cvičit", "cvičit každý den"),
            ("přidej návyk běhat třikrát týdně", "běhat třikrát týdně"),
        ] {
            let wanted = Action::Habit(crate::habits::Ask::New(name.into()));
            assert_eq!(find(text, &tools), Some(Local::Do(wanted)), "{text}");
        }
        // Bez opakování by z „pravidelného“ byl jednorázový. „Seznam úkolů“ úkol není.
        for text in [
            "přidej pravidelný úkol zalít kytky",
            "udělej seznam připomínek",
            "vytvoř tabulku úkolů",
            "dej mi poznámkový blok doleva",
            "dej mi úkoly na zítra",
            "udělej mi poznámky z toho textu",
            "udělej mi poznámku z toho textu",
            "udělej mi úkol z té schůzky",
            "Udělejte mi úkol ze včerejší schůzky.",
            // „Dej mi připomínky“ chce výpis, prázdná připomínka by se založila sama.
            "dej mi připomínky na pátek",
            "Dejte mi připomínky na zítra v osm.",
            "dej mi připomínky na dnes",
            "dej mi připomínky na zubaře",
            "dej mi poznámky o schůzce",
            "přidej připomínky na pátek",
        ] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
        assert!(matches!(
            find("přidej připomínku na schůzku zítra v osm", &tools),
            Some(Local::Do(Action::Remind { .. }))
        ));
    }

    #[test]
    fn kind_is_guessed_from_the_hour() {
        let (tools, _) = fake_tools("druh-podle-hodiny");
        let found = find("každý den v osm vzít léky", &tools);
        assert!(
            matches!(
                &found,
                Some(Local::Do(Action::Remind { at, text, repeat: crate::when::Repeat::Denne, .. }))
                    if text == "vzít léky" && at.rem_euclid(86400) == 8 * 3600
            ),
            "{found:?}"
        );
        assert_eq!(task("každé pondělí vynést koš", &tools).text, "vynést koš");
        assert_eq!(task("vynést koš každé pondělí", &tools).text, "vynést koš");
        let monthly = task("každý měsíc zaplatit nájem", &tools);
        assert_eq!(monthly.text, "zaplatit nájem");
        assert!(monthly.every.is_some());
        for text in [
            "každé pondělí je porada",
            "každý den jíst ovoce je zdravé",
            "každý den v osm účet",
            "vynést koš",
            // Kolikrát týdně umí jen návyk.
            "běhat třikrát týdně",
            "proč každý den vynést koš?",
        ] {
            let found = actions(text, &tools);
            assert_eq!(found, None, "{text}");
        }
    }

    #[test]
    fn kinds_stay_what_they_were() {
        let (tools, _) = fake_tools("druhy-jako-drive");
        for text in [
            "každé ráno otevři Outlook",
            "každý všední den v osm mi řekni počasí a úkoly",
        ] {
            assert!(is_routine(&find(text, &tools)), "{text}");
        }
        // „Dej mi úkoly“ chce výpis, nic nezakládá.
        for (text, sentence) in [
            ("každý den v osm dej mi úkoly", "dej mi úkoly"),
            ("dej mi úkoly každý den v osm", "dej mi úkoly"),
            ("každý den v osm dej mi úkoly na dnes", "dej mi úkoly"),
            ("každý den v osm dejte mi návyky", "dejte mi návyky"),
            ("každý den v osm dej mi projekty", "dej mi projekty"),
            ("každý den v osm dej mi události", "dej mi události"),
            (
                "každý den v osm dej mi poznámky o schůzce",
                "dej mi poznámky o schůzce",
            ),
        ] {
            let found = find(text, &tools);
            let Some(Local::Routine(routines::Request::Add(plan))) = found else {
                panic!("{text}: {found:?}");
            };
            assert_eq!(plan.sentence, sentence, "{text}");
            assert_eq!(plan.repeat, crate::when::Repeat::Denne, "{text}");
        }
        assert!(matches!(
            find("každý den v osm mi připomeň vzít léky", &tools),
            Some(Local::Do(Action::Remind { text, .. })) if text == "vzít léky"
        ));
        // Úkol se umí opakovat jen v jeden den v týdnu, ve víc dnech ho zakládá rutina.
        for (text, sentence) in [
            (
                "každé pondělí a středu přidej úkol vynést koš",
                "přidej úkol vynést koš",
            ),
            (
                "přidej úkol vynést koš každé pondělí a středu",
                "přidej úkol vynést koš",
            ),
            (
                "přidej úkoly mléko a chleba každé pondělí a středu",
                "přidej úkoly mléko a chleba",
            ),
        ] {
            let found = find(text, &tools);
            let Some(Local::Routine(routines::Request::Add(plan))) = found else {
                panic!("{text}: {found:?}");
            };
            assert_eq!(plan.sentence, sentence, "{text}");
            let days = crate::when::Repeat::Dny(0b1010);
            assert_eq!(plan.repeat, days, "{text}");
        }
        let rent = task("přidej úkol zaplatit nájem každý měsíc", &tools);
        assert_eq!(rent.text, "zaplatit nájem");
        assert!(rent.every.is_some());
    }

    #[test]
    fn several_items_are_several() {
        let (tools, _) = fake_tools("vic-polozek");
        let tasks = |names: &[&str]| -> Option<Vec<Action>> {
            Some(
                names
                    .iter()
                    .map(|n| Action::AddTask(n.to_string()))
                    .collect(),
            )
        };
        for (text, names) in [
            (
                "přidej úkoly koupit chleba a zaplatit nájem",
                &["koupit chleba", "zaplatit nájem"][..],
            ),
            (
                "přidej úkoly koupit chleba a mléko a zaplatit nájem",
                &["koupit chleba a mléko", "zaplatit nájem"],
            ),
            (
                "přidej úkoly chleba, mléko a máslo",
                &["chleba", "mléko", "máslo"],
            ),
            (
                "přidej úkol koupit chleba a mléko",
                &["koupit chleba a mléko"],
            ),
            (
                "přidej do úkolů koupit chleba a mléko",
                &["koupit chleba a mléko"],
            ),
            // Slovo, které je i kategorie, je název. Kategorie jen za hotovým výčtem.
            ("přidej úkol nákup", &["nákup"]),
            // „Sedačka“ není šedá priorita a „projekt Luna dokončit“ není nový projekt.
            ("přidej úkol sedačka", &["sedačka"]),
            (
                "přidej úkoly koupit stůl a sedačku",
                &["koupit stůl", "sedačku"],
            ),
            (
                "přidej úkoly chleba a mléko, sedačku",
                &["chleba", "mléko", "sedačku"],
            ),
            (
                "přidej úkol projekt Luna dokončit",
                &["projekt Luna dokončit"],
            ),
            ("přidej úkoly nákup a vynést koš", &["nákup", "vynést koš"]),
            (
                "přidej úkoly nákup, finance a úklid",
                &["nákup", "finance", "úklid"],
            ),
            (
                "přidej úkoly mléko a chleba, nákupy",
                &["mléko, nákupy", "chleba, nákupy"],
            ),
        ] {
            assert_eq!(actions(text, &tools), tasks(names), "{text}");
        }
        let shared = actions("přidej úkoly mléko a chleba, důležité", &tools).unwrap();
        assert_eq!(shared.len(), 2);
        for action in shared {
            let Action::AddTask(text) = action else {
                panic!("{action:?}")
            };
            let said = crate::tasks::read(&text, Now::local());
            assert_eq!(
                said.priority,
                Some(crate::tasks::Priority::Vysoka),
                "{text}"
            );
        }
        let habit = |name: &str| Action::Habit(crate::habits::Ask::New(name.into()));
        assert_eq!(
            actions("přidej návyky cvičit a meditovat", &tools),
            Some(vec![habit("cvičit"), habit("meditovat")])
        );

        let hours = |text: &str| -> Vec<(i64, i64)> {
            let today = Now::local().stamp().div_euclid(86400);
            let found = actions(text, &tools).unwrap_or_default();
            found
                .iter()
                .map(|action| match action {
                    Action::Remind { at, text, .. } => {
                        assert_eq!(text, "budíček");
                        (at.div_euclid(86400) - today, at.rem_euclid(86400) / 3600)
                    }
                    other => panic!("{text}: {other:?}"),
                })
                .collect()
        };
        let both = hours("nastav budík na sedm a na osm");
        assert_eq!(both.iter().map(|b| b.1).collect::<Vec<_>>(), [7, 8]);
        for text in [
            "nastav budík zítra na sedm a na osm",
            "nastav budík na sedm a na osm zítra",
            "zítra nastav budík na sedm a na osm",
        ] {
            assert_eq!(hours(text), [(1, 7), (1, 8)], "{text}");
        }
        assert_eq!(hours("nastav budík na sedm").len(), 1);
        assert!(matches!(
            find("nastav budík na 5, na 6, na 7, na 8, na 9 a na 10", &tools),
            Some(Local::Say(_))
        ));

        for text in [
            "přidej schůzku s Janem zítra v deset a v pátek v devět",
            "přidej schůzky s Janem zítra v deset a s Petrem v pátek v devět",
        ] {
            let found = actions(text, &tools).unwrap_or_default();
            let events: Vec<_> = found
                .iter()
                .map(|action| match action {
                    Action::Calendar(crate::agenda::Ask::Add(e)) => {
                        (e.nazev.as_str(), e.zacatek.rem_euclid(86400) / 3600)
                    }
                    other => panic!("{text}: {other:?}"),
                })
                .collect();
            let second = match text.contains("Petrem") {
                true => "Schůzka s Petrem",
                false => "Schůzka s Janem",
            };
            assert_eq!(events, [("Schůzka s Janem", 10), (second, 9)], "{text}");
        }
        let one = actions("přidej schůzku s Janem a Petrem zítra v deset", &tools);
        assert_eq!(one.map(|a| a.len()), Some(1));

        assert_eq!(
            find("začni měřit čas na web a na faktury", &tools),
            Some(Local::Say(
                "Měřit umím jen jednu věc najednou. Kterou?".into()
            ))
        );
        assert!(matches!(
            find("začni měřit čas na Dům a zahrada", &tools),
            Some(Local::Do(Action::Time(_)))
        ));
    }

    #[test]
    fn routine_is_added_not_listed() {
        let (tools, _) = fake_tools("nova-rutina");
        for text in [
            "přidej rutinu každý den v osm řekni počasí",
            "každý den v osm přidej rutinu řekni počasí",
        ] {
            let found = find(text, &tools);
            let Some(Local::Routine(routines::Request::Add(plan))) = found else {
                panic!("{text}: {found:?}");
            };
            assert_eq!(plan.sentence, "řekni počasí", "{text}");
        }
        assert_eq!(
            find("řekni mi rutiny", &tools),
            Some(Local::Routine(routines::Request::Speak))
        );
    }

    #[test]
    fn timers_and_notes_have_rules() {
        let (tools, _) = fake_tools("casovac-poznamka");
        for (text, seconds, label) in [
            ("nastav časovač na deset minut", 600, ""),
            ("dej mi timer na deset minut na vajíčka", 600, "vajíčka"),
            ("nastav časovač na vajíčka na deset minut", 600, "vajíčka"),
            ("nastav minutku na hodinu a půl", 5400, ""),
            (
                "nastav časovač na vajíčka a maso na deset minut",
                600,
                "vajíčka a maso",
            ),
        ] {
            let label = label.into();
            let wanted = Some(Local::Do(Action::Timer { seconds, label }));
            assert_eq!(find(text, &tools), wanted, "{text}");
        }
        for text in [
            "nastav časovač",
            "nastav časovač na dva dny",
            "nastav časovač na hodinu a čtvrt",
            "nastav časovač v telefonu na deset minut",
            "nastav časovače na pět a deset minut",
            "nastav časovač na 5 minut a na 10 minut",
            "nastav časovač na pět a na deset minut",
            // Čas přečtený až od prostředka je jiný, než zazněl.
            "nastav časovač na dvě a půl hodiny",
            "nastav časovač na 2 a půl hodiny",
            "nastav minutku na pět a půl minuty",
            "dej mi timer na tři a půl hodiny na maso",
            "nastav časovač na 1,5 hodiny",
            "nastav časovač na půl druhé hodiny",
            "nastav časovač na sto dvacet minut",
        ] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
        for text in [
            "zapiš poznámku koupit žárovky",
            "nová poznámka koupit žárovky",
            "zapiš si poznámku, že koupit žárovky.",
            "zapiš do poznámek koupit žárovky",
        ] {
            let wanted = Some(Local::Do(Action::Note("koupit žárovky".into())));
            assert_eq!(find(text, &tools), wanted, "{text}");
        }
        for text in ["zapiš si koupit žárovky", "vytvoř poznámku"] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
    }

    #[test]
    fn add_words_are_the_same() {
        let (tools, _) = fake_tools("slovesa-pridani");
        for (one, new, rest) in [
            ("úkol", "nový úkol", "vynést koš každé pondělí"),
            ("návyk", "nový návyk", "cvičit každý den"),
            ("projekt", "nový projekt", "Dům"),
            ("poznámku", "nová poznámka", "koupit žárovky"),
            ("schůzku", "nová schůzka", "s Janem zítra v deset"),
            ("událost", "nová událost", "oběd s Janou zítra ve dvě"),
            ("rutinu", "nová rutina", "každý den v osm řekni počasí"),
            ("připomínku", "nová připomínka", "zítra v osm zavolat mámě"),
            ("připomínku", "novou připomínku", "zítra v osm zavolat mámě"),
        ] {
            let wanted = find(&format!("přidej {one} {rest}"), &tools);
            assert!(
                matches!(
                    wanted,
                    Some(Local::Do(_) | Local::Routine(routines::Request::Add(_)))
                ),
                "{one}: {wanted:?}"
            );
            for verb in ["zapiš", "vytvoř", "založ", "nastav", "udělej", "zapište"] {
                let text = format!("{verb} {one} {rest}");
                assert_eq!(find(&text, &tools), wanted, "{text}");
            }
            let text = format!("{new} {rest}");
            assert_eq!(find(&text, &tools), wanted, "{text}");
        }
    }

    #[test]
    fn change_adds_nothing() {
        let (tools, _) = fake_tools("nastav-jako-hotovy");
        for text in [
            "nastav úkol účetní jako hotový",
            "udělej úkol účetní jako hotový",
            "Nastavte úkol účetní jako splněný.",
            "nastav úkol účetní na hotovo",
            "nastav úkol účetní termín na pátek",
            "nastav úkol účetní na vysokou prioritu",
            "nastav projekt Web jako hotový",
            // Bez toho, jak často, se nezaloží nic a starší úkol se nepřesune.
            "přidej opakovaný úkol zalít kytky do projektu Dům",
            // Den uprostřed věty rutinu nezakládá, ale starší úkol se taky nepřesune.
            "přidej úkol každé pondělí a středu zalít kytky do projektu Dům",
        ] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
        for name in [
            "vynést koš, termín pátek",
            "vybrat hotovost",
            "dokončit výkaz",
        ] {
            let wanted = Some(Local::Do(Action::AddTask(name.into())));
            assert_eq!(find(&format!("nastav úkol {name}"), &tools), wanted);
        }
    }

    #[test]
    fn repeating_task_can_be_changed() {
        let (tools, _) = fake_tools("zmena-opakovaneho");
        for (said, plain) in [
            (
                "nastav pravidelnému úkolu účetní termín na pátek",
                "nastav úkolu účetní termín na pátek",
            ),
            (
                "odlož opakovaný úkol účetní na pátek",
                "odlož úkol účetní na pátek",
            ),
            (
                "přiřaď opakující se úkol účetní do projektu Dům",
                "přiřaď úkol účetní do projektu Dům",
            ),
            ("smaž pravidelný úkol účetní", "smaž úkol účetní"),
        ] {
            let wanted = find(plain, &tools);
            assert!(
                matches!(&wanted, Some(Local::Do(Action::EditTask { task, .. })) if task == "účetní"),
                "{plain}: {wanted:?}"
            );
            assert_eq!(find(said, &tools), wanted, "{said}");
        }
    }

    /// Věty, kterými se dá říct o výpis.
    fn asking(many: &str, genitive: &str) -> [String; 8] {
        [
            format!("vypiš mi {many}"),
            format!("ukaž {many}"),
            format!("Řekni mi {many}."),
            format!("přečti všechny {many}"),
            format!("seznam {genitive}"),
            format!("vypiš mi seznam {genitive}"),
            format!("Jaké mám {many}?"),
            format!("jaké jsou moje {many}"),
        ]
    }

    #[test]
    fn every_kind_is_listed_the_same() {
        let tools = crate::tools::tests::probe("vypis-druhu");
        let on = |action| Some(Local::Do(action));
        for (many, genitive, wanted) in [
            ("připomínky", "připomínek", on(Action::SpeakReminders)),
            ("úkoly", "úkolů", on(Action::SpeakTasks)),
            (
                "návyky",
                "návyků",
                on(Action::Habit(crate::habits::Ask::List)),
            ),
            (
                "projekty",
                "projektů",
                on(Action::Project(crate::projects::Ask::List)),
            ),
            ("poznámky", "poznámek", on(Action::SpeakNotes)),
            (
                "rutiny",
                "rutin",
                Some(Local::Routine(routines::Request::Speak)),
            ),
            ("časovače", "časovačů", on(Action::TimerStatus)),
            (
                "budíky",
                "budíků",
                on(Action::ListReminders("budíky".into())),
            ),
        ] {
            for text in asking(many, genitive) {
                assert_eq!(find(&text, &tools), wanted, "{text}");
            }
        }
        for (many, genitive) in [("události", "událostí"), ("schůzky", "schůzek")] {
            for text in asking(many, genitive) {
                let found = find(&text, &tools);
                assert!(
                    matches!(found, Some(Local::Events { .. })),
                    "{text}: {found:?}"
                );
            }
        }
    }

    #[test]
    fn day_and_repeat_are_kept() {
        let tools = crate::tools::tests::probe("vypis-dne");
        for text in [
            "jaké mám dnes připomínky",
            "připomínky na zítra",
            "ukaž páteční připomínky",
            "jaké mám pravidelné připomínky",
            "vypiš mi budíky na zítra",
        ] {
            let wanted = Some(Local::Do(Action::ListReminders(text.into())));
            assert_eq!(find(text, &tools), wanted, "{text}");
        }
        for text in ["jaké mám pravidelné úkoly", "vypiš mi úkoly na zítra"] {
            let wanted = Some(Local::Do(Action::ListTasks(text.into())));
            assert_eq!(find(text, &tools), wanted, "{text}");
        }
        let said = |text: &str| match find(text, &tools) {
            Some(Local::Events { said, .. }) => said,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(
            said("jaké mám pravidelné schůzky"),
            "Pravidelné schůzky nemáte."
        );
        // Delší dobu než den čte kalendář.
        for text in [
            "jaké mám schůzky tento týden",
            "vypiš mi schůzky na tento týden",
        ] {
            let found = find(text, &tools);
            assert!(
                matches!(found, Some(Local::Events { .. })),
                "{text}: {found:?}"
            );
        }
        for text in ["Seznam Zprávy: hlavní události", "v poznámkách", "poznám"] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
        // Příští týden není den, jinak by zazněly i dnešní.
        for text in [
            "jaké mám připomínky na příští týden",
            "vypiš mi budíky na příští týden",
            "jaké mám úkoly příští týden",
        ] {
            assert_eq!(find(text, &tools), None, "{text}");
        }
        // Kalendář delší dobu umí.
        for text in [
            "jaké mám schůzky příští týden",
            "vypiš mi schůzky na příští týden",
        ] {
            let found = find(text, &tools);
            assert!(
                matches!(found, Some(Local::Events { .. })),
                "{text}: {found:?}"
            );
        }
        // Co výpis není, zůstane, čím bylo.
        for text in [
            "řekni mi připomínky v osm",
            "vypiš mi připomínky a počasí",
            "ukaž připomínky a úkoly",
            "každý den v osm mi řekni připomínky",
            "nečti připomínky",
            "to jsou moje připomínky",
            "k připomínkám",
            "v připomínkách",
        ] {
            let found = find(text, &tools);
            assert!(
                !matches!(
                    found,
                    Some(Local::Do(Action::SpeakReminders | Action::ListReminders(_)))
                ),
                "{text}: {found:?}"
            );
        }
    }

    #[test]
    fn moved_occurrence_stays_in_its_series() {
        let tools = crate::tools::tests::probe("presunuty-vyskyt");
        let start = (Now::local().stamp().div_euclid(86400) + 1) * 86400 + 9 * 3600;
        let series = crate::ics::Event {
            uid: "s@x".into(),
            nazev: "Porada".into(),
            zacatek: start,
            konec: start + 3600,
            opakovat: Some(crate::ics::Rule {
                jak: crate::ics::Freq::Tydne,
                kazdych: 1,
                krat: None,
                do_kdy: None,
                dny: Vec::new(),
                dny_mesice: Vec::new(),
            }),
            // Nejbližší výskyt někdo přesunul o hodinu, přijde zvlášť a bez pravidla.
            krome: vec![start],
            ..Default::default()
        };
        let moved = crate::ics::Event {
            zacatek: start + 3600,
            konec: start + 7200,
            opakovat: None,
            krome: Vec::new(),
            ..series.clone()
        };
        tools.agenda.set_foreign(vec![series, moved]).unwrap();
        for text in [
            "jaké mám pravidelné události",
            "jaké mám zítra pravidelné události",
        ] {
            let Some(Local::Events { said, items }) = find(text, &tools) else {
                panic!("{text}");
            };
            assert_eq!(said, "Pravidelné události: zítra v 10:00 Porada.", "{text}");
            assert_eq!(items.len(), 1, "{text}");
        }
    }

    #[test]
    fn repeating_events_are_listed() {
        let tools = crate::tools::tests::probe("pravidelne-udalosti");
        let start = (Now::local().stamp().div_euclid(86400) + 2) * 86400 + 9 * 3600;
        let event = crate::ics::Event {
            nazev: "Angličtina".into(),
            zacatek: start,
            konec: start + 3600,
            opakovat: Some(crate::ics::Rule {
                jak: crate::ics::Freq::Tydne,
                kazdych: 1,
                krat: None,
                do_kdy: None,
                dny: Vec::new(),
                dny_mesice: Vec::new(),
            }),
            ..Default::default()
        };
        let ask = crate::agenda::Ask::Add(event);
        tools.agenda.ask(&ask, Now::local()).unwrap();
        let listed = |text: &str| match find(text, &tools) {
            Some(Local::Events { said, items }) => (said, items),
            other => panic!("{text}: {other:?}"),
        };
        let (said, items) = listed("jaké mám pravidelné události");
        assert_eq!(said, "Pravidelné události: pozítří v 9:00 Angličtina.");
        assert_eq!(items.len(), 1);
        let (said, _) = listed("jaké mám zítra pravidelné události");
        assert_eq!(said, "Na zítra žádnou pravidelnou událost nemáte.");
    }

    #[test]
    fn postponing_belongs_to_the_named_kind() {
        use crate::agenda::Ask;
        use crate::reminders::Moved;
        let tools = crate::tools::tests::probe("odlozeni-druhu");
        let done = |said: &str| match find(said, &tools) {
            Some(Local::Do(action)) => action,
            other => panic!("{said}: {other:?}"),
        };
        for said in [
            "odlož úkol účetní na pátek",
            "odlož úkol účetní o týden",
            "odlož úkol mléko na zítra",
            "odlož termín úkolu účetní na pátek",
        ] {
            assert!(
                matches!(done(said), Action::EditTask { .. }),
                "{said}: {:?}",
                done(said)
            );
        }
        assert_eq!(
            done("odlož úkol účetní o týden"),
            Action::EditTask {
                task: "účetní".into(),
                change: "termín o 7 dní".into()
            }
        );
        assert!(matches!(
            done("odlož schůzku o hodinu"),
            Action::Calendar(Ask::Shift(_, 3600, _))
        ));
        assert!(matches!(
            done("odlož připomínku zubař na pátek"),
            Action::MoveReminder { which, to: Moved::Day(_) } if which == "zubař"
        ));
        let tomorrow = (Now::local().stamp().div_euclid(86400) + 1) * 86400;
        assert_eq!(
            done("odlož rutinu počasí na zítra v deset"),
            Action::MoveRoutine {
                which: "počasí".into(),
                to: Moved::At(tomorrow + 10 * 3600)
            }
        );
        assert!(matches!(
            find("odlož úkol mléko", &tools),
            Some(Local::AskWhen {
                question: "Na kdy to mám odložit?",
                ..
            })
        ));
        assert_eq!(find("odlož to o deset minut", &tools), None);
    }

    /// Co pravidla z věty udělají.
    fn postponing(said: &str) -> Option<Local> {
        find(said, &crate::tools::tests::probe("odlozeni-vety"))
    }

    #[test]
    fn postponing_until_a_day_keeps_do_out_of_the_name() {
        use crate::reminders::Moved;
        for said in [
            "odlož úkol účetní do pátku",
            "odlož úkol účetní do pondělí",
            "posuň úkol účetní do pondělí",
            "přesuň úkol účetní do pátku",
            "odlož úkol účetní do konce týdne",
        ] {
            let found = postponing(said);
            assert!(
                matches!(
                    &found,
                    Some(Local::Do(Action::EditTask { task, change }))
                        if task == "účetní" && change.starts_with("termín ")
                ),
                "{said}: {found:?}"
            );
        }
        for said in [
            "odlož připomínku zubař do pondělí",
            "odlož připomínku zubař do pátku",
        ] {
            let found = postponing(said);
            assert!(
                matches!(
                    &found,
                    Some(Local::Do(Action::MoveReminder { which, to: Moved::Day(_) }))
                        if which == "zubař"
                ),
                "{said}: {found:?}"
            );
        }
    }

    #[test]
    fn postponing_reads_day_and_hour_together() {
        use crate::reminders::Moved;
        let tomorrow = (Now::local().stamp().div_euclid(86400) + 1) * 86400;
        for (said, name, at) in [
            (
                "odlož připomínku zubař na zítra na devět",
                "zubař",
                9 * 3600,
            ),
            (
                "odlož připomínku zubař na zítra na 23:45",
                "zubař",
                23 * 3600 + 2700,
            ),
            (
                "odlož připomínku zubař na zítra na desátou",
                "zubař",
                10 * 3600,
            ),
            (
                "přesuň rutinu počasí na zítra na desátou",
                "počasí",
                10 * 3600,
            ),
            ("odlož připomínku zubař zítra na devět", "zubař", 9 * 3600),
            ("přesuň rutinu počasí zítra na desátou", "počasí", 10 * 3600),
        ] {
            let found = postponing(said);
            let (which, to) = match &found {
                Some(Local::Do(Action::MoveReminder { which, to }))
                | Some(Local::Do(Action::MoveRoutine { which, to })) => (which, to),
                _ => panic!("{said}: {found:?}"),
            };
            assert_eq!((&**which, *to), (name, Moved::At(tomorrow + at)), "{said}");
        }
        // Samotné „na devět“ je taky hodina, den zůstane.
        let found = postponing("odlož připomínku zubař na devět");
        assert!(
            matches!(
                &found,
                Some(Local::Do(Action::MoveReminder { which, to: Moved::Clock(32400) })) if which == "zubař"
            ),
            "{found:?}"
        );
    }

    /// Beze jména vybírá den, jinak by vedle budíku vznikl druhý.
    #[test]
    fn postponing_without_a_name_keeps_the_day_to_pick_by() {
        use crate::reminders::Moved;
        for (said, wanted, clock) in [
            ("odlož budík zítra na devět", "budík zítra", 9),
            ("odlož budík v pondělí na osm", "budík v pondělí", 8),
            (
                "odlož budík příští pondělí na osm",
                "budík příští pondělí",
                8,
            ),
            ("odlož připomínku v pátek na devět", "v pátek", 9),
            ("přesuň rutinu v pondělí na osm", "v pondělí", 8),
        ] {
            let found = postponing(said);
            let (which, to) = match &found {
                Some(Local::Do(Action::MoveReminder { which, to }))
                | Some(Local::Do(Action::MoveRoutine { which, to })) => (which, to),
                _ => panic!("{said}: {found:?}"),
            };
            assert_eq!(
                (&**which, *to),
                (wanted, Moved::Clock(clock * 3600)),
                "{said}"
            );
        }
        // U úkolu den nevybírá.
        assert_eq!(
            postponing("odlož úkol zítra na devět"),
            Some(Local::Say("Který úkol mám odložit?".into()))
        );
    }

    #[test]
    fn postponing_asks_when_the_date_is_not_understood() {
        use crate::agenda::Ask;
        for (said, sentence) in [
            (
                "odlož připomínku zubař na příští týden",
                "odlož připomínku zubař",
            ),
            ("odlož připomínku zubař na víkend", "odlož připomínku zubař"),
            ("odlož úkol účetní na příští týden", "odlož úkol účetní"),
            ("posuň úkol účetní na příští týden", "posuň úkol účetní"),
            ("odlož schůzku na příští týden", "odlož schůzku"),
        ] {
            assert_eq!(
                postponing(said),
                Some(Local::AskWhen {
                    question: "Na kdy to mám odložit?",
                    sentence: sentence.into()
                }),
                "{said}"
            );
        }
        // Do projektu se úkol nepřesouvá v čase a překlad není odložení.
        for said in [
            "přesuň úkol účetní do projektu Luna",
            "přesuň úkol účetní do práce",
            "přelož připomínku do angličtiny",
        ] {
            let found = postponing(said);
            assert!(
                !matches!(found, Some(Local::AskWhen { .. })),
                "{said}: {found:?}"
            );
        }
        // Událost, které datum rozumí jen kalendář, se přesune.
        let found = postponing("přesuň schůzku na pátek v deset s Petrem");
        assert!(
            matches!(found, Some(Local::Do(Action::Calendar(Ask::Move(..))))),
            "{found:?}"
        );
    }

    #[test]
    fn postponing_an_event_keeps_the_said_day_and_order() {
        use crate::agenda::Ask;
        let today = Now::local().stamp().div_euclid(86400);
        for (said, name, day) in [
            ("odlož schůzku o hodinu", "schůzku", None),
            (
                "odlož zítřejší schůzku o hodinu",
                "schůzku",
                Some(today + 1),
            ),
            ("odlož dnešní schůzku o hodinu", "schůzku", Some(today)),
            // Pořadí se nezahodí, událost se tak raději nenajde.
            ("odlož druhou schůzku o hodinu", "druhou schůzku", None),
        ] {
            let found = postponing(said);
            assert_eq!(
                found,
                Some(Local::Do(Action::Calendar(Ask::Shift(
                    name.into(),
                    3600,
                    day
                )))),
                "{said}"
            );
        }
    }

    #[test]
    fn postponing_to_the_past_asks_without_that_date() {
        assert_eq!(
            postponing("odlož připomínku zubař na dnes v 0:01"),
            Some(Local::AskWhen {
                question: "Ten čas už minul. Na kdy to má být?",
                sentence: "odlož připomínku zubař".into()
            })
        );
    }

    #[test]
    fn postponing_for_a_time_from_now() {
        use crate::agenda::Ask;
        use crate::reminders::Moved;
        let today = Now::local().stamp().div_euclid(86400);
        for (said, days) in [
            ("odlož připomínku zubař za dva dny v deset", 2),
            ("odlož připomínku zubař za týden v deset", 7),
        ] {
            assert_eq!(
                postponing(said),
                Some(Local::Do(Action::MoveReminder {
                    which: "zubař".into(),
                    to: Moved::At((today + days) * 86400 + 10 * 3600)
                })),
                "{said}"
            );
        }
        let found = postponing("přesuň schůzku za týden v deset");
        assert!(
            matches!(found, Some(Local::Do(Action::Calendar(Ask::Move(..))))),
            "{found:?}"
        );
        let day = Now::from_stamp((today + 7) * 86400);
        assert_eq!(
            postponing("odlož úkol účetní za týden"),
            Some(Local::Do(Action::EditTask {
                task: "účetní".into(),
                change: format!("termín {}. {}. {}", day.day, day.month, day.year)
            }))
        );
        // Délka s hodinou neříká, na kdy: zeptá se a hodina v názvu nezůstane.
        for (said, sentence) in [
            (
                "odlož připomínku zubař o dva dny v deset",
                "odlož připomínku zubař",
            ),
            (
                "odlož připomínku zubař o den na desátou",
                "odlož připomínku zubař",
            ),
            (
                "odlož připomínku zubař o týden večer",
                "odlož připomínku zubař",
            ),
            ("odlož rutinu počasí o týden večer", "odlož rutinu počasí"),
            ("odlož úkol účetní o den v deset", "odlož úkol účetní"),
            ("odlož schůzku o dva dny v deset", "odlož schůzku"),
            ("přesuň schůzku o den na desátou", "přesuň schůzku"),
        ] {
            assert_eq!(
                postponing(said),
                Some(Local::AskWhen {
                    question: "Na kdy to mám odložit?",
                    sentence: sentence.into()
                }),
                "{said}"
            );
        }
    }

    #[test]
    fn postponing_without_a_name_asks_which() {
        for (said, question) in [
            ("odlož úkol na pátek", "Který úkol mám odložit?"),
            ("odlož úkol o týden", "Který úkol mám odložit?"),
            ("odlož událost o hodinu", "Kterou událost mám odložit?"),
        ] {
            assert_eq!(
                postponing(said),
                Some(Local::Say(question.into())),
                "{said}"
            );
        }
    }

    #[test]
    fn postponing_an_event_drops_the_word_event() {
        use crate::agenda::Ask;
        assert_eq!(
            postponing("odlož událost porada o hodinu"),
            Some(Local::Do(Action::Calendar(Ask::Shift(
                "porada".into(),
                3600,
                None
            ))))
        );
    }

    #[test]
    fn postponing_asks_only_about_what_can_be_postponed() {
        for said in ["posuň poznámku dolů", "posuň projekt Luna"] {
            let found = postponing(said);
            assert!(
                !matches!(found, Some(Local::AskWhen { .. })),
                "{said}: {found:?}"
            );
        }
    }

    #[test]
    fn postponing_later_and_earlier() {
        use crate::reminders::Moved;
        for (said, by) in [
            ("posuň připomínku zubař o hodinu později", 3600),
            ("posuň připomínku zubař o hodinu dál", 3600),
            ("posuň připomínku zubař o hodinu dřív", -3600),
            ("posuň připomínku zubař o hodinu dříve", -3600),
        ] {
            assert_eq!(
                postponing(said),
                Some(Local::Do(Action::MoveReminder {
                    which: "zubař".into(),
                    to: Moved::By(by)
                })),
                "{said}"
            );
        }
        for (said, change) in [
            ("posuň úkol účetní o den později", "termín o 1 dní"),
            ("posuň úkol účetní o den dřív", "termín o 1 dní dřív"),
        ] {
            assert_eq!(
                postponing(said),
                Some(Local::Do(Action::EditTask {
                    task: "účetní".into(),
                    change: change.into()
                })),
                "{said}"
            );
        }
        // Úkol hodinu nemá a „o hodinu dřív“ se připomínkou nahradit nedá. Odpověď se
        // připojí za větu bez té délky.
        assert_eq!(
            postponing("posuň úkol účetní o hodinu dřív"),
            Some(Local::AskWhen {
                question: "Na kdy to mám odložit?",
                sentence: "posuň úkol účetní".into()
            })
        );
    }
}
