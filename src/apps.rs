//! Aplikace z nabídky Start a jejich hledání podle toho, co uživatel řekl.

use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::{
    matcher::{is_garbled, normalize, word_similarity},
    say,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct App {
    pub name: String,
    #[serde(rename = "AppID")]
    pub id: String,
}

/// Seznam dává Windows, takže Luna nikdy nespouští cestu vymyšlenou modelem.
pub fn installed() -> Result<Vec<App>> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg("[Console]::OutputEncoding=[Text.Encoding]::UTF8; ConvertTo-Json -Compress @(Get-StartApps)")
        .output()
        .context(say!("seznam aplikací", "the list of apps"))?;
    let apps: Vec<App> =
        serde_json::from_slice(&out.stdout).context(say!("seznam aplikací", "the list of apps"))?;
    Ok(apps.into_iter().filter(|a| !is_extra(&a.name)).collect())
}

/// Nainstalované programy. Místo ID nesou odinstalační příkaz z registru Windows.
pub fn programs() -> Result<Vec<App>> {
    const SCRIPT: &str = r"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$keys = 'HKLM:\Software','HKLM:\Software\WOW6432Node','HKCU:\Software' | % { $_ + '\Microsoft\Windows\CurrentVersion\Uninstall\*' }
$found = Get-ItemProperty $keys -ErrorAction SilentlyContinue |
  ? { $_.DisplayName -and $_.UninstallString -and $_.SystemComponent -ne 1 -and -not $_.ParentKeyName } |
  Sort-Object DisplayName -Unique |
  % { [pscustomobject]@{ Name = $_.DisplayName; AppID = $_.UninstallString } }
ConvertTo-Json -Compress @($found)";
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .output()
        .context(say!("seznam programů", "the list of programs"))?;
    serde_json::from_slice(&out.stdout).context(say!("seznam programů", "the list of programs"))
}

/// Nápovědy, weby a odinstalátory v nabídce Start nejsou aplikace, které by chtěl otevřít.
fn is_extra(name: &str) -> bool {
    const EXTRA: &[&str] = &[
        "uninstall",
        "odinstalovat",
        "help",
        "readme",
        "documentation",
        "website",
        "manual",
        "license",
        "release notes",
        "faq",
    ];
    let name = name.to_lowercase();
    EXTRA.iter().any(|e| name.contains(e))
}

/// České názvy programů, které anglické Windows znají jen anglicky.
// jen česky: slova k rozpoznání
const CZECH: &[(&str, &str)] = &[
    ("poznámkový blok", "Notepad"),
    ("malování", "Paint"),
    ("kalkulačka", "Calculator"),
    ("správce úloh", "Task Manager"),
    ("nastavení", "Settings"),
    ("průzkumník", "File Explorer"),
    ("průzkumník souborů", "File Explorer"),
    ("správce souborů", "File Explorer"),
    ("výstřižky", "Snipping Tool"),
    ("fotky", "Photos"),
    ("fotoaparát", "Camera"),
    ("kamera", "Camera"),
    ("hodiny", "Clock"),
    ("kalendář", "Calendar"),
    ("záznam zvuku", "Sound Recorder"),
    ("terminál", "Terminal"),
    ("příkazový řádek", "Command Prompt"),
    ("ovládací panely", "Control Panel"),
    ("editor registru", "Registry Editor"),
    ("přehrávač médií", "Media Player"),
    ("lupa", "Magnifier"),
    ("klávesnice na obrazovce", "On-Screen Keyboard"),
];

/// „Prohlížeč“, „webový prohlížeč“. Který to je, vědí Windows.
pub fn is_browser_word(name: &str) -> bool {
    let words = normalize(name);
    matches!(
        words.iter().map(String::as_str).collect::<Vec<_>>()[..],
        [w] | ["vebovi" | "vebovou" | "vebovem" | "internetovi" | "internetovem" | "muj", w]
            if w.starts_with("prohlizec") || w == "brovser"
    )
}

/// Anglický název programu z Windows: „správce úloh“ → „Task Manager“.
pub fn english(name: &str) -> Option<&'static str> {
    let said = normalize(name);
    let same = |czech: &str| {
        let czech = normalize(czech);
        czech.len() == said.len()
            && czech
                .iter()
                .zip(&said)
                .all(|(a, b)| word_similarity(b, a) > 0.0)
    };
    let known = CZECH.iter().find(|(czech, _)| same(czech));
    known.map(|(_, english)| *english)
}

pub fn find<'a>(apps: &'a [App], query: &str) -> Result<&'a App> {
    find_exactly(apps, query).or_else(|e| {
        find_by_sound(apps, query)
            .or_else(|| find_garbled(apps, query))
            .or_else(|| find(apps, &without_kind(query)?).ok())
            .ok_or(e)
    })
}

/// Totéž bez odhadu podle zvuku a zkomoleného zápisu.
pub fn find_sure<'a>(apps: &'a [App], query: &str) -> Option<&'a App> {
    find_exactly(apps, query)
        .ok()
        .or_else(|| find_sure(apps, &without_kind(query)?))
}

/// Všechny aplikace, které mají řečená slova v názvu. Nejkratší název první.
pub fn find_all<'a>(apps: &'a [App], query: &str) -> Vec<&'a App> {
    let hits = named(apps, &normalize(query));
    hits.into_iter().map(|(_, app)| app).collect()
}

fn find_exactly<'a>(apps: &'a [App], query: &str) -> Result<&'a App> {
    // „Notepad plus plus“: znaky se při porovnávání slov ztrácejí.
    let signs = query.trim().to_lowercase().replace(" plus plus", "++");
    if signs.contains('+')
        && let Some(app) = apps.iter().find(|a| a.name.to_lowercase() == signs)
    {
        return Ok(app);
    }
    find_named(apps, query).or_else(|e| {
        english(query)
            .and_then(|name| find_named(apps, name).ok())
            .or_else(|| find_by_initials(apps, query))
            .ok_or(e)
    })
}

/// „VS Code“ i přepisové „VSK“ jsou Visual Studio Code.
fn find_by_initials<'a>(apps: &'a [App], query: &str) -> Option<&'a App> {
    let said = normalize(query);
    if said.is_empty() {
        return None;
    }
    let mut hits = apps.iter().filter(|app| {
        let name = normalize(&app.name);
        // První slovo jsou počáteční písmena, za ním můžou být zbylá slova názvu celá.
        let first = said[0].replace('k', "c");
        let short = first.len();
        let initials: String = name
            .iter()
            .take(short)
            .filter_map(|w| w.chars().next())
            .collect();
        let all = short + said.len() - 1;
        short >= 2
            && all >= 3
            && name.len() == all
            && initials.replace('k', "c") == first
            && name[short..]
                .iter()
                .zip(&said[1..])
                .all(|(a, b)| word_similarity(a, b) > 0.0)
    });
    hits.next().filter(|_| hits.next().is_none())
}

/// Název, jak zní česky: „Teams“ → „tims“, „Discord“ → „diskord“
pub(crate) fn sound(word: &str) -> String {
    let mut s = word.to_string();
    for (from, to) in [
        ("ph", "f"),
        ("vh", "v"),
        ("ch", "k"),
        ("ck", "k"),
        ("xc", "ks"),
        ("x", "ks"),
        ("ea", "i"),
        ("ee", "i"),
        ("oo", "u"),
        ("c", "k"),
        ("q", "k"),
        ("ej", "e"),
        ("aj", "i"),
    ] {
        s = s.replace(from, to);
    }
    s
}

/// Souhlásky, na kterých jméno stojí. Samohláska na začátku se počítá, ale je jedno která.
fn skeleton(sound: &str) -> String {
    let vowel = |c: char| "aeiou".contains(c);
    let mut out = String::new();
    for (i, c) in sound.chars().enumerate() {
        match c {
            c if vowel(c) && i == 0 => out.push('a'),
            c if vowel(c) || out.ends_with(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// Jak moc zní dvě slova stejně. `None`, když je to jiné slovo.
pub(crate) fn same_by_sound(a: &str, b: &str) -> Option<f64> {
    let (a, b) = (sound(a), sound(b));
    let bones = skeleton(&a);
    let alike = strsim::normalized_levenshtein(&a, &b);
    (bones.chars().count() >= 3 && bones == skeleton(&b) && alike >= 0.55).then_some(alike)
}

/// Zaznělo ze jména dost slov? „Skříň“ není klávesnice na obrazovce (On-Screen Keyboard).
pub(crate) fn says_enough(said: &[String], name: &[String]) -> bool {
    said.len() * 2 >= name.len()
}

/// Jméno, které přepis řeči napsal česky: „slek“, „týmsy“. Musí být jediné.
fn find_by_sound<'a>(apps: &'a [App], query: &str) -> Option<&'a App> {
    let said = normalize(query);
    let mut hits = apps.iter().filter(|app| {
        let name = normalize(&app.name);
        !said.is_empty()
            && says_enough(&said, &name)
            && said
                .iter()
                .all(|w| name.iter().any(|n| w == n || same_by_sound(w, n).is_some()))
    });
    hits.next().filter(|_| hits.next().is_none())
}

/// „Scrunchy Roll“ je Crunchyroll. Musí být jediné.
fn find_garbled<'a>(apps: &'a [App], query: &str) -> Option<&'a App> {
    let mut hits = apps.iter().filter(|a| is_garbled(query, &a.name));
    hits.next().filter(|_| hits.next().is_none())
}

/// „Claude Desktop“ i „aplikace Claude“ je v nabídce Start jen Claude.
fn without_kind(query: &str) -> Option<String> {
    let kind = |w: &&str| {
        let plain = normalize(w).concat();
        plain == "desktop" || plain == "app" || plain.starts_with("aplikac")
    };
    let words: Vec<&str> = query.split_whitespace().collect();
    let kept: Vec<&str> = words.iter().copied().filter(|w| !kind(w)).collect();
    (!kept.is_empty() && kept.len() < words.len()).then(|| kept.join(" "))
}

fn find_named<'a>(apps: &'a [App], query: &str) -> Result<&'a App> {
    let wanted = normalize(query);
    if wanted.is_empty() {
        bail!(say!("chybí název aplikace", "the app name is missing"));
    }
    if let Some(app) = apps.iter().find(|a| normalize(&a.name) == wanted) {
        return Ok(app);
    }
    match named(apps, &wanted).as_slice() {
        [] => bail!(say!(
            "aplikaci „{query}“ v nabídce Start nevidím",
            "I don't see the app “{query}” in the Start menu"
        )),
        [(_, app)] => Ok(app),
        // „chrome“ je spíš Google Chrome než Chrome Remote Desktop Host
        [(a, app), (b, _), ..] if a < b => Ok(app),
        many => {
            let names: Vec<_> = many.iter().take(6).map(|(_, a)| a.name.as_str()).collect();
            bail!(say!(
                "víc možností: {}",
                "several options: {}",
                names.join(", ")
            ))
        }
    }
}

/// Aplikace se všemi hledanými slovy v názvu a kolik má název slov, od nejkratšího.
fn named<'a>(apps: &'a [App], wanted: &[String]) -> Vec<(usize, &'a App)> {
    let mut hits: Vec<(usize, &App)> = Vec::new();
    if wanted.is_empty() {
        return hits;
    }
    for app in apps {
        let name = normalize(&app.name);
        let all_words = wanted
            .iter()
            .all(|w| name.iter().any(|n| word_similarity(w, n) > 0.0));
        if all_words || (wanted.len() > 1 && wanted.concat() == name.concat()) {
            hits.push((name.len(), app));
        }
    }
    hits.sort_by_key(|(words, _)| *words);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<App> {
        [
            "Google Chrome",
            "Chrome Remote Desktop Host",
            "Kalkulačka",
            "Spotify",
            "Word",
            "WordPad",
            "Steam",
            "Visual Studio Code",
            "Visual Studio 2022",
            "Notepad++",
        ]
        .map(|n| App {
            name: n.into(),
            id: n.into(),
        })
        .to_vec()
    }

    #[test]
    fn finds_what_was_meant() {
        let apps = apps();
        for (query, name) in [
            ("chrome", "Google Chrome"),
            ("kalkulačku", "Kalkulačka"),
            ("spotifaj", "Spotify"),
            ("Spotify.", "Spotify"),
            ("word", "Word"),
            ("visual studio code", "Visual Studio Code"),
            ("note pad", "Notepad++"),
            ("okno", ""),
            ("", ""),
        ] {
            let found = find(&apps, query)
                .map(|a| a.name.clone())
                .unwrap_or_default();
            assert_eq!(found, name, "„{query}“");
        }
    }

    #[test]
    fn names_are_found_by_initials_and_sound() {
        let apps = [
            "Visual Studio Code",
            "Visual Studio 2022",
            "Microsoft Teams",
            "Discord",
            "Slack",
            "Steam",
            "Google Chrome",
            "Microsoft To Do",
            "Docker Desktop",
            "Notepad",
            "Notepad++",
            "Outlook",
            "Excel",
        ]
        .map(|n| App {
            name: n.into(),
            id: n.into(),
        });
        for (query, name) in [
            ("VS Code", "Visual Studio Code"),
            ("VSK.", "Visual Studio Code"),
            ("týmsy", "Microsoft Teams"),
            ("dyskord", "Discord"),
            ("slek", "Slack"),
            ("stým", "Steam"),
            ("krom", "Google Chrome"),
            ("dokr", "Docker Desktop"),
            ("autluk", "Outlook"),
            ("eksel", "Excel"),
            ("notepad plus plus", "Notepad++"),
            ("Notepad", "Notepad"),
            ("VS", ""),
            ("okno", ""),
            ("hudbu", ""),
            ("stránku", ""),
            ("tam", ""),
            ("dveře", ""),
        ] {
            let found = find(&apps, query).map(|a| a.name.as_str());
            assert_eq!(found.unwrap_or_default(), name, "{query}");
        }
    }

    #[test]
    fn windows_programs_have_czech_names() {
        let apps = ["Task Manager", "Notepad", "File Explorer", "Spotify"].map(|n| App {
            name: n.into(),
            id: n.into(),
        });
        for (query, name) in [
            ("správce úloh", "Task Manager"),
            ("poznámkový blok", "Notepad"),
            ("průzkumníka", "File Explorer"),
            ("spotify", "Spotify"),
        ] {
            assert_eq!(find(&apps, query).unwrap().name, name, "{query}");
        }
        assert!(find(&apps, "správce hesel").is_err());
    }

    #[test]
    fn guess_by_sound_is_not_sure() {
        let apps = apps();
        for (query, sure, found) in [
            ("chrome", Some("Google Chrome"), "Google Chrome"),
            ("aplikaci Spotify", Some("Spotify"), "Spotify"),
            ("VS Code", Some("Visual Studio Code"), "Visual Studio Code"),
            ("spatyfaj", None, "Spotify"),
            ("aplikaci spatyfaj", None, "Spotify"),
            ("kalkulcka", Some("Kalkulačka"), "Kalkulačka"),
        ] {
            let named = find_sure(&apps, query).map(|a| a.name.as_str());
            assert_eq!(named, sure, "{query}");
            assert_eq!(find(&apps, query).unwrap().name, found, "{query}");
        }
        let all = |query| find_all(&apps, query).len();
        assert_eq!([all("visual studio"), all("chrome"), all("")], [2, 2, 0]);
    }

    #[test]
    fn ambiguity_is_reported() {
        let mut apps = apps();
        apps.push(App {
            name: "Visual Studio Tools".into(),
            id: "x".into(),
        });
        assert!(
            find(&apps, "visual studio")
                .unwrap_err()
                .to_string()
                .contains("víc možností")
        );
        assert!(is_extra("7-Zip Help"));
    }
}
