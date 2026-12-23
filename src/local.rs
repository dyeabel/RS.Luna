//! Jednoduché povely, které se vyřídí hned na tomto počítači bez modelu.

use crate::{
    clock::Now,
    matcher::{is_negated, normalize, says},
    reminders::{self, Request},
    tools::{Action, MediaKey, Power, Tools, Topic, Volume},
};

#[derive(Debug, PartialEq)]
pub enum Local {
    Say(String),
    Do(Action),
    /// Víc akcí za sebou. Svolení se dává ke všem najednou.
    All(Vec<Action>),
    /// Uživatel naučil vlastní povel.
    Teach {
        phrase: String,
        actions: Vec<Action>,
    },
    Silence,
    NewConversation,
    Spending,
    /// Položit Claudovi znovu předchozí otázku.
    AskClaude,
    /// Připomínka bez času. Odpověď se připojí za `sentence`.
    AskWhen {
        question: &'static str,
        sentence: String,
    },
}

pub fn find(text: &str, tools: &Tools) -> Option<Local> {
    let any = |phrases: &[&str]| phrases.iter().any(|p| says(text, p));
    let volume = |v| Some(Local::Do(Action::Volume(v)));
    let media = |k| Some(Local::Do(Action::Media(k)));

    if any(&["ticho", "přestaň", "buď zticha", "mlč"]) || crate::wake::is_goodbye(text) {
        return Some(Local::Silence);
    }
    if any(&["to není pravda zeptej se clauda"])
        || crate::guard::for_claude(text).is_some_and(|q| q.is_empty())
    {
        return Some(Local::AskClaude);
    }
    if any(&["nová konverzace", "nový rozhovor", "začni znovu"]) {
        return Some(Local::NewConversation);
    }
    if any(&[
        "kolik jsem utratil",
        "kolik jsi utratil",
        "kolik stojí claude",
        "jaká je útrata",
        "útrata",
    ]) {
        return Some(Local::Spending);
    }
    if any(&[
        "co šlo přes clauda",
        "co šlo do clauda",
        "co dělal claude",
        "kdy jsi potřeboval clauda",
        "proč jsi se ptal clauda",
        "proč ses ptal clauda",
        "co ti nejde",
        "co ti moc nejde",
        "co neumíš",
    ]) {
        return Some(Local::Do(Action::SpeakHandoffs));
    }
    if any(&[
        "zruš časovač",
        "zruš časovače",
        "zruš všechny časovače",
        "vypni časovač",
    ]) {
        return Some(Local::Do(Action::CancelTimers));
    }
    if any(&[
        "zruš všechny připomínky",
        "smaž všechny připomínky",
        "zruš připomínky",
        "smaž připomínky",
    ]) {
        return Some(Local::Do(Action::CancelReminders));
    }
    for (topic, phrases) in [
        (
            Topic::Disks,
            &[
                "kolik mám místa na disku",
                "kolik je místa na disku",
                "místo na disku",
            ][..],
        ),
        (
            Topic::Windows,
            &[
                "co mám otevřené",
                "co mám spuštěné",
                "jaká okna mám otevřená",
                "co všechno běží",
            ],
        ),
        (
            Topic::Hardware,
            &[
                "co mám za počítač",
                "jaký mám počítač",
                "co mám za grafiku",
                "jaký mám procesor",
            ],
        ),
        (
            Topic::Habits,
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
    if any(&[
        "co ses naučil",
        "co ses naučila",
        "co jsi se naučil",
        "co všechno ses naučil",
        "jaké znáš moje povely",
    ]) {
        return Some(Local::Do(Action::SpeakLearned));
    }
    if any(&[
        "co o mně víš",
        "co všechno o mně víš",
        "co si o mně pamatuješ",
        "co víš o mně",
    ]) {
        return Some(Local::Do(Action::SpeakFacts));
    }
    if any(&["to si nepamatuj", "to o mně zapomeň", "tohle si nepamatuj"]) {
        return Some(Local::Say(match tools.memory.forget_last_from_talk() {
            Ok(Some(fact)) => format!("Zapomenuto: {}.", fact.trim_end_matches('.')),
            _ => "Nic takového jsem si z rozhovoru neuložil.".into(),
        }));
    }
    if let Some(phrase) = after_verb(text, &["zapomen", "smaz", "zrus"], &["muj", "naucenou"])
        && let Some(phrase) = phrase
            .strip_prefix("povel ")
            .or_else(|| phrase.strip_prefix("vetu "))
    {
        let done = tools.learned.forget(phrase).unwrap_or(false);
        return Some(Local::Say(if done {
            format!("Povel „{phrase}“ je pryč.")
        } else {
            format!("Povel „{phrase}“ neznám.")
        }));
    }
    if any(&["zapomeň naučené povely", "zapomeň co ses naučil"]) {
        return Some(Local::Do(Action::ForgetLearned));
    }
    if any(&["to jsem nechtěl", "to jsem nechtěla", "to bylo špatně"])
        && tools.learned.forget_last().unwrap_or(false)
    {
        return Some(Local::Say(
            "Omlouvám se. Příště to tak dělat nebudu.".into(),
        ));
    }
    if any(&[
        "smaž záznam",
        "vymaž záznam",
        "smaž historii",
        "vymaž historii",
        "smaž záznam o tom co se dělo",
    ]) {
        return Some(Local::Do(Action::ClearLog));
    }
    if any(&[
        "jaké mám připomínky",
        "přečti připomínky",
        "přečti mi připomínky",
        "připomínky",
        "co mám v plánu",
        "co mám naplánováno",
    ]) {
        return Some(Local::Do(Action::SpeakReminders));
    }
    if any(&[
        "vypni počítač",
        "vypni pc",
        "vypni windows",
        "vypni celý počítač",
    ]) {
        return Some(Local::Do(Action::Power(Power::Shutdown)));
    }
    if any(&["restartuj počítač", "restartuj pc", "restartuj windows"]) {
        return Some(Local::Do(Action::Power(Power::Restart)));
    }
    if any(&["zruš vypnutí", "zruš vypínání", "zruš restart"]) {
        return Some(Local::Say("Žádné vypnutí neběží.".into()));
    }
    match reminders::request(text, tools.reminders.last(), Now::local()) {
        // „Dej mi vědět za deset minut“ je časovač, jde u něj zjistit, kolik zbývá.
        Some(Request::Set { at, text: what, .. })
            if what.is_empty()
                && crate::guard::is_duration(text)
                && at - Now::local().stamp() <= 86_400 =>
        {
            let seconds = (at - Now::local().stamp()).max(1);
            return Some(Local::Do(Action::Timer {
                seconds: seconds as u32,
                label: what,
            }));
        }
        Some(Request::Set { at, text, repeat }) => {
            return Some(Local::Do(Action::Remind { at, text, repeat }));
        }
        Some(Request::AskWhen { question, sentence }) => {
            return Some(Local::AskWhen { question, sentence });
        }
        None => {}
    }
    if any(&["kolik zbývá", "kolik zbývá času", "kolik zbývá na časovači"]) {
        return Some(Local::Do(Action::TimerStatus));
    }
    if any(&["přečti poznámky", "přečti mi poznámky", "jaké mám poznámky"]) {
        return Some(Local::Do(Action::SpeakNotes));
    }
    if any(&[
        "kolik je hodin",
        "kolik je",
        "kolik máme hodin",
        "řekni mi čas",
    ]) {
        return Some(Local::Say(format!("Je {}.", Now::local().time())));
    }
    if any(&[
        "jaké je dnes datum",
        "kolikátého je",
        "kolikátého je dnes",
        "co je dnes za den",
        "jaký je dnes den",
    ]) {
        return Some(Local::Say(format!("Dnes je {}.", Now::local().date())));
    }
    if any(&["zesil", "zesil zvuk", "přidej hlasitost", "zvyš hlasitost"]) {
        return volume(Volume::Up);
    }
    if any(&[
        "zeslab",
        "zeslab zvuk",
        "uber hlasitost",
        "sniž hlasitost",
        "ztiš zvuk",
    ]) {
        return volume(Volume::Down);
    }
    if any(&["vypni zvuk", "ztlum zvuk"]) {
        return volume(Volume::Mute);
    }
    if any(&["zapni zvuk"]) {
        return volume(Volume::Unmute);
    }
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
    if any(&["další skladba", "další písnička", "přeskoč skladbu"]) {
        return media(MediaKey::Next);
    }
    if any(&["předchozí skladba", "předchozí písnička"]) {
        return media(MediaKey::Previous);
    }
    if any(&["stav systému", "jak je na tom počítač", "stav počítače"]) {
        return Some(Local::Do(Action::SystemStatus));
    }
    cancel_reminder(text)
        .or_else(|| uninstall(text))
        .or_else(|| open_app(text, tools))
        .or_else(|| close_app(text, tools))
}

/// Slova povelu bez zdvořilostí a vaty: „dobře, tak mi ho prosím otevři znovu“.
pub fn command_words(text: &str) -> Vec<String> {
    let mut words = normalize(text);
    words.retain(|w| !["jarvisi", "jarvis", "prosim", "te", "mi"].contains(&w.as_str()));
    let lead = words
        .iter()
        .take_while(|w| {
            [
                "dobre", "dobra", "tak", "hele", "no", "jo", "ano", "ok", "a", "jeste", "ted",
                "hned", "muzes", "muzete", "mohl", "mohla", "bis",
            ]
            .contains(&w.as_str())
        })
        .count();
    words.drain(..lead);
    while words.last().is_some_and(|w| {
        [
            "znovu", "opet", "zase", "hned", "ted", "jeste", "jednou", "uz",
        ]
        .contains(&w.as_str())
    }) {
        words.pop();
    }
    words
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

/// „Zruš připomínku na zubaře“
fn cancel_reminder(text: &str) -> Option<Local> {
    let rest = after_verb(text, &["zrus", "smaz", "vimaz"], &[])?;
    let what = rest.strip_prefix("pripominku")?.trim();
    let what = what.strip_prefix("na ").unwrap_or(what);
    Some(Local::Do(Action::CancelReminder(what.into())))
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

/// Aplikace podle jména, nebo ta, o které byla řeč: „otevři ho“.
fn named_app(name: &str, tools: &Tools) -> Option<String> {
    if ["ho", "ji", "jej"].contains(&name) {
        return tools.last_app();
    }
    let words = name.split_whitespace().count();
    if !(1..=4).contains(&words) {
        return None;
    }
    Some(tools.find_app(name).ok()?.name.clone())
}

/// Jméno, které uživatel řekl za „otevři“ nebo „zavři“, ať už aplikace existuje, nebo ne.
pub fn said_app(text: &str) -> Option<String> {
    after_verb(text, &OPEN, APP_WORDS)
        .or_else(|| after_verb(text, &CLOSE, APP_WORDS))
        .filter(|name| !name.is_empty())
}

/// „Otevři Spotify“. Když aplikaci s jistotou nenajde, nechá větu na modelu.
fn open_app(text: &str, tools: &Tools) -> Option<Local> {
    let name = after_verb(text, &OPEN, APP_WORDS)?;
    if is_negated(text) {
        return None;
    }
    Some(Local::Do(Action::OpenApp(named_app(&name, tools)?)))
}

/// „Otevři Word a Excel“ jsou dva povely, když obě aplikace existují.
pub fn both_apps(text: &str, tools: &Tools) -> Option<[String; 2]> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let joint = words.iter().position(|w| normalize(w) == ["a"])?;
    let (first, second) = (words[..joint].join(" "), words[joint + 1..].join(" "));
    let verb = words[..joint]
        .iter()
        .find(|w| crate::guard::is_command(w))?;
    let second = format!("{verb} {second}");
    (find(&first, tools).is_some() && find(&second, tools).is_some()).then_some([first, second])
}

/// „Zavři Discord“
fn close_app(text: &str, tools: &Tools) -> Option<Local> {
    let name = after_verb(text, &CLOSE, APP_WORDS)?;
    // Tohle jsou jiné povely než zavření stejně pojmenované aplikace.
    let other = [
        "zvuk",
        "hudbu",
        "pocitac",
        "casovac",
        "obrazovku",
        "mikrofon",
    ];
    if is_negated(text) || other.iter().any(|w| name.split(' ').any(|n| n == *w)) {
        return None;
    }
    // „Zavři to“ hned po otevření aplikace.
    let name = if name == "to" {
        tools.last_app()?
    } else {
        named_app(&name, tools)?
    };
    Some(Local::Do(Action::CloseApp(name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::fake_tools;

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
        assert_eq!(
            find("Jarvisi, ukonči prosím Chrome."),
            close("Google Chrome")
        );
        assert_eq!(find("Zavři to."), close("Spotify"));
        let both = both_apps("Jarvisi, otevři Spotify a Chrome.", &tools);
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
    fn simple_requests_stay_local() {
        let (tools, _) = fake_tools("local");
        let find = |t| find(t, &tools);
        assert!(matches!(
            find("Jarvisi, kolik je hodin?"),
            Some(Local::Say(_))
        ));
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
        assert!(matches!(
            find("připomeň mi koupit mléko"),
            Some(Local::AskWhen { .. })
        ));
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
}
