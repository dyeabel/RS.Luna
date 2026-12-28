//! Výstup zvuku, jas monitoru a Bluetooth: „zvuk do sluchátek“, „jas na 40 procent“,
//! „vypni bluetooth“.

use super::{command_words, said_name};
use crate::{
    clock::Now,
    guard::{self, is_form_of, is_order},
    matcher::{is_negated, normalize},
    tools::{Action, Brightness},
    when,
    windows_settings::{self, Form},
};

pub fn find(text: &str) -> Option<Action> {
    if guard::split(text).is_some() || guard::is_risky(text) || is_negated(text) {
        return None;
    }
    let mut words = command_words(text);
    words.retain(|w| !["ten", "tu", "to", "trochu", "trosku", "zase"].contains(&w.as_str()));
    bluetooth(&words)
        .or_else(|| brightness(&words))
        .or_else(|| output(text, &words))
}

fn bluetooth(words: &[String]) -> Option<Action> {
    let [verb, what] = words else { return None };
    if !["bluetooth", "blutut"].contains(&what.as_str()) {
        return None;
    }
    if is_form_of(&["zapni", "zapnout"], verb) {
        return Some(Action::Bluetooth(true));
    }
    is_form_of(&["vipni", "vipnout"], verb).then_some(Action::Bluetooth(false))
}

/// „Zesvětli obrazovku“, „sniž jas“, „nastav jas na čtyřicet“
fn brightness(words: &[String]) -> Option<Action> {
    let change = |change| Some(Action::Brightness(change));
    let (first, rest) = words.split_first()?;
    let screen = |w: &String| ["obrazovku", "monitor"].contains(&w.as_str());
    if matches!(rest, [what] if screen(what)) {
        if is_form_of(&["zesvetli", "zesvetlit"], first) {
            return change(Brightness::Up);
        }
        if is_form_of(&["ztmav", "ztmavit"], first) {
            return change(Brightness::Down);
        }
    }
    let up = is_form_of(&["zvis", "zvisit", "pridej"], first);
    let down = is_form_of(&["sniz", "snizit", "uber"], first);
    let sets = up || down || is_form_of(&["nastav", "nastavit", "dej"], first);
    let mut rest = if sets { rest } else { words };
    rest = rest.strip_prefix(&["jas".to_string()])?;
    if let [whose, more @ ..] = rest
        && ["obrazovki", "monitoru"].contains(&whose.as_str())
    {
        rest = more;
    }
    let [na, number @ ..] = rest else {
        return match (up, down) {
            (true, _) => change(Brightness::Up),
            (_, true) => change(Brightness::Down),
            _ => None,
        };
    };
    let (percent, used) = match number.first()?.as_str() {
        "sto" => (100, 1),
        _ => when::number(number)?,
    };
    let clear = na == "na" && number[used..].iter().all(|w| w.starts_with("procent"));
    clear
        .then(|| change(Brightness::Set(percent.min(100) as u8)))
        .flatten()
}

/// „Přepni zvuk na sluchátka“, „zvuk do reproduktorů“
fn output(text: &str, words: &[String]) -> Option<Action> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let name = match words[..] {
        ["zvuk", "do", ref name @ ..] => name,
        [verb, "zvuk", "na" | "do", ref name @ ..] if is_form_of(&["prepni", "prepnout"], verb) => {
            name
        }
        _ => return None,
    };
    // „Zvuk na čtyřicet“ je hlasitost.
    if when::number(&name.iter().map(|w| w.to_string()).collect::<Vec<_>>()).is_some() {
        return None;
    }
    if goes_on(text, name) {
        return None;
    }
    let name = said_name(text, &name.join(" "))?;
    Some(Action::Output(match windows_settings::form(&name) {
        Some(Form::Headphones) => "sluchátka".into(), // jen česky: jméno, podle kterého se hledá
        Some(Form::Speakers) => "reproduktory".into(),
        _ => name,
    }))
}

/// Je za jménem výstupu ještě čas nebo další povel? Se jménem by se ztratil a Luna by se ho
/// jako přeslech naučila.
fn goes_on(text: &str, name: &[&str]) -> bool {
    const JOINTS: &[&str] = &[
        "a", "i", "pak", "potom", "nasledne", "na", "do", "jas", "zvuk",
    ];
    let mut said = text
        .split_whitespace()
        .skip_while(|w| normalize(w).first().map(String::as_str) != name.first().copied());
    // Za čárkou nebo tečkou smí být už jen „prosím“.
    let ended = said.any(|w| w.ends_with([',', ';', '.', '!', '?']));
    let more = ended && !command_words(&said.collect::<Vec<_>>().join(" ")).is_empty();
    let timeless = when::details(text, Now::local(), false).rest.len();
    let timed = timeless < text.split_whitespace().count();
    more || timed || name.iter().any(|w| JOINTS.contains(w) || is_order(w))
}

#[cfg(test)]
mod tests {
    use crate::{
        local::{self, Local},
        tools::{Action, Brightness, Place, Volume, tests::fake_tools},
    };

    #[test]
    fn windows_settings_commands() {
        let (tools, _) = fake_tools("nastaveni-povely");
        let output = |name: &str| Action::Output(name.into());
        let set = |percent| Action::Brightness(Brightness::Set(percent));
        let (up, down) = (
            Action::Brightness(Brightness::Up),
            Action::Brightness(Brightness::Down),
        );
        for (text, wanted) in [
            ("přepni zvuk na sluchátka", output("sluchátka")),
            ("zvuk do sluchátek", output("sluchátka")),
            (
                "Luno, přepni prosím zvuk do sluchátek.",
                output("sluchátka"),
            ),
            ("zvuk do reproduktorů", output("reproduktory")),
            ("přepni zvuk na Arctis", output("Arctis")),
            ("teď hned přepni zvuk na sluchátka", output("sluchátka")),
            ("přepni zvuk na Arctis Nova 7", output("Arctis Nova 7")),
            (
                "Přepni zvuk, prosím, na sluchátka, prosím tě.",
                output("sluchátka"),
            ),
            (
                "přepni zvuk na reproduktory v obýváku",
                output("reproduktory v obýváku"),
            ),
            ("jas na 40 procent", set(40)),
            ("nastav jas na čtyřicet", set(40)),
            ("Nastavte jas obrazovky na 40 %.", set(40)),
            ("jas na 150 procent", set(100)),
            ("jas na 300", set(100)),
            ("jas na sto procent", set(100)),
            ("zesvětli obrazovku", up.clone()),
            ("zvyš jas", up.clone()),
            ("můžeš trochu zvýšit jas", up),
            ("ztmav obrazovku", down.clone()),
            ("ztmavte obrazovku", down.clone()),
            ("sniž jas", down),
            ("zapni bluetooth", Action::Bluetooth(true)),
            ("vypni bluetooth", Action::Bluetooth(false)),
            ("Vypněte mi prosím Bluetooth.", Action::Bluetooth(false)),
        ] {
            assert_eq!(local::find(text, &tools), Some(Local::Do(wanted)), "{text}");
        }
    }

    /// Odklad, zápor ani zbytek, kterému pravidlo nerozumí, se nesmí ztratit.
    #[test]
    fn unclear_settings_are_left_alone() {
        for text in [
            "nevypínej bluetooth",
            "za hodinu vypni bluetooth",
            "až dohraje film, zvyš jas",
            "vypni bluetooth v osm",
            "zapni bluetooth sluchátka",
            "jas na 40 v osm",
            "zvuk do 40",
            "přepni zvuk na 40 procent",
            "přepni zvuk",
            "zvuk do",
            "přepni zvuk na sluchátka v osm",
            "zvuk do sluchátek večer",
            "přepni zvuk na sluchátka 7:30",
            "přepni zvuk na sluchátka zítra",
            "přepni zvuk na sluchátka, jas na 40",
            "přepni zvuk na sluchátka, jas na maximum",
            "přepni zvuk na sluchátka jas na 40",
            "přepni zvuk na sluchátka. Hudbu potichu.",
            "přepni zvuk na sluchátka a světlo",
            "přepni zvuk na sluchátka zesil hudbu",
            "jas",
            "zesvětli obrázek",
        ] {
            assert_eq!(super::find(text), None, "{text}");
        }
    }

    #[test]
    fn older_settings_commands_stay() {
        let (tools, _) = fake_tools("nastaveni-stare");
        let front = Action::Window {
            app: Some("Spotify".into()),
            place: Place::Front,
        };
        for (text, wanted) in [
            ("vypni wifi", None),
            ("ztlum zvuk", Some(Action::Volume(Volume::Mute))),
            ("přepni na Spotify", Some(front)),
            ("vypni zvuk", Some(Action::Volume(Volume::Mute))),
            ("zvyš hlasitost", Some(Action::Volume(Volume::Up))),
            ("propoj telefon se sluchátky", None),
        ] {
            assert_eq!(local::find(text, &tools), wanted.map(Local::Do), "{text}");
        }
    }
}
