//! Jednoduché povely, které se vyřídí hned na tomto počítači bez modelu.

use crate::{
    clock::Now,
    matcher::{is_negated, normalize, says},
    reminders::{self, Request},
    tools::{Action, MediaKey, Power, Tools, Volume},
};

#[derive(Debug, PartialEq)]
pub enum Local {
    Say(String),
    Do(Action),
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
}

/// Slova za slovesem bez zdvořilostí: „odinstaluj mi prosím hru“ → „hru“.
fn after_verb(text: &str, verbs: &[&str], skip: &[&str]) -> Option<String> {
    let mut words = normalize(text);
    words.retain(|w| !["jarvisi", "jarvis", "prosim", "te", "mi"].contains(&w.as_str()));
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

/// „Otevři Spotify“. Když aplikaci s jistotou nenajde, nechá větu na modelu.
fn open_app(text: &str, tools: &Tools) -> Option<Local> {
    let mut words = normalize(text);
    words.retain(|w| {
        ![
            "jarvisi", "jarvis", "prosim", "te", "mi", "aplikaci", "program",
        ]
        .contains(&w.as_str())
    });
    let (verb, name) = words.split_first()?;
    if is_negated(text)
        || name.is_empty()
        || name.len() > 4
        || !["otevri", "spust", "zapni", "pust"].contains(&verb.as_str())
    {
        return None;
    }
    let app = tools.find_app(&name.join(" ")).ok()?;
    Some(Local::Do(Action::OpenApp(app.name.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::fake_tools;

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
