//! Jednoduché povely, které se vyřídí hned na tomto počítači bez modelu.

use crate::{
    clock::Now,
    matcher::{is_negated, normalize, says},
    tools::{Action, MediaKey, Tools, Volume},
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
}

pub fn find(text: &str, tools: &Tools) -> Option<Local> {
    let any = |phrases: &[&str]| phrases.iter().any(|p| says(text, p));
    let volume = |v| Some(Local::Do(Action::Volume(v)));
    let media = |k| Some(Local::Do(Action::Media(k)));

    if any(&["ticho", "dost", "stačí", "přestaň", "buď zticha", "mlč"]) {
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
    open_app(text, tools)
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
        ] {
            assert_eq!(find(text, &tools), None, "„{text}“");
        }
    }
}
