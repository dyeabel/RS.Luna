//! Čeština promíchaná s angličtinou: „skipni to“, „refreshni stránku“, „close Spotify“.
//!
//! Přepis řeči anglická slova píše správně, ale pevné povely i pojistky znají jen česká
//! slovesa. Tady se rozkazovací slovo převede na české dřív, než je na řadě někdo další.
//! Mění se jen povel, nikdy obsah: v „napiš Petrovi, ať closne ticket“ se nesahá na nic.

use crate::{english, guard, matcher::normalize, wording};

pub(crate) mod templates;

/// Anglický povel, jak ho říkají Češi.
struct Verb {
    /// Bez diakritiky, y → i, w → v, a i tak, jak je zkomolí přepis řeči.
    stems: &'static [&'static str],
    /// Prázdné znamená, že povel platí jen s některým předmětem.
    czech: &'static str,
    /// Celý povel, když za slovesem stojí jen něco z `objects`: „skipni tenhle song“.
    whole: Option<(&'static str, &'static [&'static str])>,
    /// Tvary, které jsou i podstatná jména: „lok vody“. Povel jsou jen s předmětem.
    noun: &'static [&'static str],
    /// Základní tvar, jak ho vidí pojistky v `english.rs`. U komolenin prázdné.
    english: &'static [&'static str],
}

const SOUND: &[&str] = &["zvuk", "sound", "audio", "volume", "pocitac"];
const SONG: &[&str] = &[
    "song", "songu", "track", "trek", "skladbu", "pisnicku", "pisnicka", "video", "music",
    "muziku", "hudbu", "one",
];
const COMPUTER: &[&str] = &[
    "pocitac",
    "komp",
    "comp",
    "computer",
    "pc",
    "pisicko",
    "masinu",
    "obrazovku",
    "screen",
];
/// Slova bez vlastního významu, která smí stát vedle předmětu.
const LOOSE: &[&str] = &[
    "to", "tu", "ten", "tenhle", "tuhle", "tohle", "tento", "tuto", "toto", "tomu", "it", "this",
    "the", "mi", "mne", "please", "prosim", "te", "hned", "ted", "uz", "now", "luno", "luna",
];

const VERBS: &[Verb] = &[
    verb(&["open", "oupn", "opn"], "otevři", &["open"]),
    verb(&["close", "clos", "klouz"], "zavři", &["close"]),
    noun(
        &["quit", "kvit", "kill", "kil"],
        "ukonči",
        &["kvit", "kil"],
        &["quit", "kill"],
    ),
    noun(
        &["launch", "lonc", "start"],
        "spusť",
        &["start"],
        &["launch", "start"],
    ),
    noun(
        &["svitch", "svic"],
        "přepni",
        &["svice", "svici"],
        &["switch"],
    ),
    verb(
        &["scroll", "scrol", "skroll", "skrol"],
        "posuň",
        &["scroll"],
    ),
    noun(&["click", "klik"], "klikni na", &["klik"], &["click"]),
    verb(&["search", "serc", "sercn"], "vyhledej", &["search"]),
    verb(&["uninstall", "aninstal"], "odinstaluj", &["uninstall"]),
    verb(&["book", "bukn"], "zapiš", &["book"]),
    verb(
        &["cancel", "kencl", "kencel", "kancel"],
        "zruš",
        &["cancel"],
    ),
    verb(
        &["minimiz", "minimajz", "minimaliz"],
        "minimalizuj",
        &["minimize"],
    ),
    verb(
        &["maximiz", "maximajz", "maximaliz"],
        "maximalizuj",
        &["maximize"],
    ),
    Verb {
        stems: &["mute", "mut", "zmut", "mjut", "miut", "zmjut", "zmiut"],
        czech: "ztlum",
        whole: Some(("ztlum zvuk", SOUND)),
        noun: &[],
        english: &["mute"],
    },
    Verb {
        stems: &["unmute", "unmut", "odmut", "anmjut"],
        czech: "zapni zvuk",
        whole: Some(("zapni zvuk", SOUND)),
        noun: &[],
        english: &["unmute"],
    },
    Verb {
        stems: &["skip"],
        czech: "přeskoč",
        whole: Some(("další skladba", SONG)),
        noun: &[],
        english: &["skip"],
    },
    Verb {
        stems: &["pause", "pauz", "stop"],
        czech: "",
        whole: Some(("pozastav hudbu", SONG)),
        noun: &[],
        english: &["pause", "stop"],
    },
    Verb {
        stems: &["plai"],
        czech: "pusť",
        whole: Some(("pusť hudbu", SONG)),
        noun: &[],
        english: &["play"],
    },
    Verb {
        stems: &["screenshot", "skrinsot"],
        czech: "udělej screenshot",
        whole: Some(("udělej screenshot", COMPUTER)),
        noun: &[],
        english: &["screenshot"],
    },
    Verb {
        stems: &["lock", "lok"],
        czech: "zamkni",
        whole: Some(("zamkni počítač", COMPUTER)),
        noun: &["lok"],
        english: &["lock"],
    },
    Verb {
        stems: &["refresh", "refres", "reload", "reloud"],
        czech: "obnov",
        whole: Some(("obnov stránku", &["stranku", "page", "veb"])),
        noun: &[],
        english: &["refresh", "reload"],
    },
    Verb {
        stems: &["restart", "reboot", "rebut", "ribut"],
        czech: "restartuj",
        whole: Some(("restartuj počítač", COMPUTER)),
        noun: &[],
        english: &["restart", "reboot"],
    },
    Verb {
        stems: &["shutdovn"],
        czech: "vypni",
        whole: Some(("vypni počítač", COMPUTER)),
        noun: &[],
        english: &["shutdown"],
    },
    // Text připomínky zůstává, jak byl řečen.
    verb(&["remind", "rimajnd"], "připomeň", &["remind"]),
    // Přepis občas místo češtiny píše polsky.
    verb(&["stlum"], "ztlum", &[]),
    verb(&["vipnie"], "vypni", &[]),
    verb(&["vlacz"], "zapni", &[]),
    verb(&["udzielaj"], "udělej", &[]),
    verb(&["otvorz"], "otevři", &[]),
    verb(&["votevr", "votvir"], "otevři", &[]),
];

const fn verb(
    stems: &'static [&'static str],
    czech: &'static str,
    english: &'static [&'static str],
) -> Verb {
    Verb {
        stems,
        czech,
        whole: None,
        noun: &[],
        english,
    }
}

const fn noun(
    stems: &'static [&'static str],
    czech: &'static str,
    noun: &'static [&'static str],
    english: &'static [&'static str],
) -> Verb {
    Verb {
        stems,
        czech,
        whole: None,
        noun,
        english,
    }
}

/// Základní tvary všech anglických povelů, každý musí znát i pojistka.
pub fn english_verbs() -> impl Iterator<Item = &'static str> {
    VERBS.iter().flat_map(|v| v.english.iter().copied())
}

/// Víceslovné povely, které se z jednotlivých slov složit nedají.
const PHRASES: &[(&str, &str)] = &[
    ("shut dovn", "vypni"),
    ("turn off", "vypni"),
    ("turn on", "zapni"),
    ("turn it off", "vypni to"),
    ("turn it up", "zesil zvuk"),
    ("turn it dovn", "zeslab zvuk"),
    ("volume up", "zesil zvuk"),
    ("volume dovn", "zeslab zvuk"),
    ("next song", "další skladba"),
    ("next track", "další skladba"),
    ("previous song", "předchozí skladba"),
    ("previous track", "předchozí skladba"),
    ("full screen", "celou obrazovku"),
    ("vake me up", "vzbuď mě"),
];

/// Složky Windows, když za jménem stojí „folder“.
const FOLDERS: &[(&str, &str)] = &[
    ("pictures", "obrázky"),
    ("photos", "obrázky"),
    ("documents", "dokumenty"),
    ("dovnloads", "stažené"),
    ("music", "hudba"),
    ("videos", "videa"),
    ("desktop", "plocha"),
    ("screenshots", "snímky"),
];

/// Předměty povelů. Překládají se jen za slovesem, které něco dělá s počítačem.
const NOUNS: &[(&[&str], &str)] = &[
    (&["the"], ""),
    (&["computer", "komp", "komb", "comp", "pisicko"], "počítač"),
    (&["volume", "volium", "voljum"], "hlasitost"),
    (&["timer", "timeru", "tajmr"], "časovač"),
    (&["timers", "timeri", "tajmri"], "časovače"),
    (&["alarm"], "budík"),
    (&["task", "tasku"], "úkol"),
    (&["taski"], "úkoly"),
    (&["reminder", "rimajndr"], "připomínku"),
    (&["reminders", "reminderi"], "připomínky"),
    (&["songu", "song", "track", "trek"], "skladbu"),
    (&["music", "mjuzik", "muziku", "mjuzu"], "hudbu"),
    (&["vindov", "vokno"], "okno"),
    (&["page"], "stránku"),
    (&["fullscreen", "fulskrin"], "celou obrazovku"),
    (&["dovnloads", "daunloudi"], "stažené"),
    (&["settings", "setinki"], "nastavení"),
];

/// Za těmihle slovesy stojí obsah, který uživatel nadiktoval.
const DICTATES: &[&str] = &[
    "napis", "zapis", "poznam", "pripom", "pripravn", "posli", "vihled", "vigoog", "vigug", "hled",
    "najd", "zapamat", "pamat", "preloz", "rekn", "rikej", "zavol", "odpov", "pridej", "zadej",
];

/// „Add úkol“, „delete připomínku“: anglické sloveso, jen když za ním stojí český druh.
const MIXED: &[(&str, &str)] = &[("add", "přidej"), ("delete", "smaž")];

/// Slova před povelem: „Hele, můžeš mi prosím…“, „could you please…“
const LEAD: &[&str] = &[
    "luno", "luna", "hei", "hele", "tak", "no", "jo", "ok", "okei", "okai", "dobre", "ted", "hned",
    "prosim", "te", "mi", "muzes", "muzete", "mohl", "mohla", "bis", "please", "can", "could",
    "iou", "a", "pak", "potom", "and", "then", "jeste",
];
const JOINTS: &[&str] = &["a", "pak", "potom", "and", "then"];

/// Povely, které přepis řeči komolí nejčastěji, protože začínají shlukem souhlásek: jak
/// končí, ať už před tím stojí cokoli, a co znamenají.
const SOUNDS: &[(&[&str], &str)] = &[
    (&["lum", "lom", "tum"], "ztlum"),
    (&["slab", "slap"], "zeslab"),
    (&["sil", "sel", "sl"], "zesil"),
    (&["pust", "put", "pus"], "pusť"),
    (&["zapni", "zapn"], "zapni"),
    (&["vipni", "vipn"], "vypni"),
    (&["zamkni", "samkni"], "zamkni"),
];
/// Jen z těchto hlásek je to, co přepis řeči před sloveso přidá: „jest slum“, „sistlum“.
const NOISE: &str = "aehijstzd";
/// Co přepis před povel přidá, aby začínal snáz: „zesil“ → „je zesil“.
const STUBS: &[&str] = &["je", "ji", "jsi", "jesi", "ze", "jest", "ist"];

/// Opraví povel, který zní správně, ale přepis ho zkomolil: „Слом звук“, „ist lum zvuk“.
///
/// Platí jen pro celou větu složenou ze slovesa a předmětu, kterým se nedá ublížit.
pub fn mend(text: &str) -> Option<String> {
    let plain = normalize(text);
    if plain.len() > 8 {
        return None;
    }
    // Rozkazovací způsob po „je“ v češtině nestojí.
    if let [stub, verb, ..] = &plain[..]
        && STUBS.contains(&stub.as_str())
        && (guard::is_command(verb) || verb == "kolik")
        // „Je zapnutý bluetooth“ je otázka na stav, příčestí rozkaz není.
        && !["nuti", "nuta", "nute"].iter().any(|end| verb.ends_with(end))
    {
        let rest = text.trim_start().split_once(char::is_whitespace)?.1;
        return Some(mend(rest).unwrap_or_else(|| rest.into()));
    }
    let mut words: Vec<&str> = plain.iter().map(String::as_str).collect();
    while words.len() > 1 && words.last().is_some_and(|w| LOOSE.contains(w)) {
        words.pop();
    }
    let last = words.pop()?;
    let (glued, object) = ["zvuk", "zuk", "hudb", "hudeb", "pocit", "poczit"]
        .iter()
        .find_map(|start| last.find(start).map(|at| last.split_at(at)))?;
    let object = match object {
        "zvuk" | "zvuku" | "zuk" => "zvuk",
        "pocitac" | "poczitac" | "pocitacz" => "počítač",
        o if o.starts_with("hud") && o.len() <= 6 => "hudbu",
        _ => return None,
    };
    words.push(glued);
    let lead = words.iter().take_while(|w| LEAD.contains(w)).count();
    // „Helunalum“: jméno splynulo s povelem.
    let said = words[lead..].concat();
    let said = ["luno", "luna"]
        .iter()
        .find_map(|name| said.rsplit_once(name))
        .map_or(said.as_str(), |(_, rest)| rest);
    // Polské koncovky z přepisu: „zamknie“, „zapnij“.
    let short = said.strip_suffix(['e', 'j']).unwrap_or(said);
    let (_, czech) = SOUNDS.iter().find(|(tails, czech)| {
        (*czech == "zamkni") == (object == "počítač")
            && tails.iter().any(|tail| {
                let noise = short.strip_suffix(tail);
                noise.is_some_and(|n| n.len() <= 6 && n.chars().all(|c| NOISE.contains(c)))
            })
    })?;
    let mended = format!("{czech} {object}");
    (!plain.join(" ").contains(&normalize(&mended).join(" "))).then_some(mended)
}

/// „refreshni“, „refreshnout“, „refresh“ i přepisové „refresně“
fn is_form(word: &str, stem: &str) -> bool {
    word.strip_prefix(stem).is_some_and(|end| {
        [
            "", "i", "e", "n", "ni", "ne", "nu", "nout", "nul", "nete", "nite", "nito", "nio",
            "uj", "ujte", "ovat",
            "noul", // Polské koncovky z přepisu řeči: „kancelnie“, „lokniemy“
            "ie", "nie", "nij", "niemi", "ij",
        ]
        .contains(&end)
    })
}

/// Věta, jak ji má dostat místní model: anglická zůstane anglicky, ze směsi je český povel.
pub fn for_model(said: &str) -> String {
    match english::is_english(said) {
        true => said.into(),
        false => to_czech(said).unwrap_or_else(|| said.into()),
    }
}

/// Slova věty, jak zazněla a jak se porovnávají.
fn split(text: &str) -> (Vec<&str>, Vec<String>) {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let plain = raw.iter().map(|w| normalize(w).concat()).collect();
    (raw, plain)
}

/// Kolik slov stojí před povelem.
fn lead(plain: &[String]) -> usize {
    plain
        .iter()
        .take_while(|w| LEAD.contains(&w.as_str()))
        .count()
}

/// Povel, kterým věta začíná, pokud to není podstatné jméno.
fn verb_of(raw: &[&str], plain: &[String]) -> Option<&'static Verb> {
    let first = plain.first()?;
    let next = plain.get(1).map(String::as_str);
    // Samotné „stop“ má svůj význam a „open source projekty“ povel nejsou.
    if matches!(
        (first.as_str(), next),
        ("stop" | "start", None)
            | (
                "open" | "start",
                Some("source" | "ai" | "air" | "office" | "up" | "menu")
            )
            | ("start", Some("je"))
            | ("close", Some("up"))
            | ("plai", Some("off"))
    ) {
        return None;
    }
    let verb = VERBS
        .iter()
        .find(|v| v.stems.iter().any(|s| is_form(first, s)))?;
    if !verb.noun.contains(&first.as_str()) {
        return Some(verb);
    }
    let at = (1..plain.len()).find(|&i| !["na", "the", "to"].contains(&plain[i].as_str()))?;
    let object = plain[at].as_str();
    let known = raw[at].starts_with(char::is_uppercase)
        || verb
            .whole
            .is_some_and(|(_, objects)| objects.contains(&object))
        || NOUNS.iter().any(|(english, _)| english.contains(&object));
    known.then_some(verb)
}

/// Pravidlo nad větou, a když mlčí a věta nenese zápor, odklad ani podmínku, nad jejím
/// českým převodem.
pub fn either<T>(text: &str, rule: impl Fn(&str) -> Option<T>) -> Option<T> {
    rule(text).or_else(|| {
        let czech = to_czech(text).filter(|_| !english::is_risky(text))?;
        rule(&czech)
    })
}

/// Věta s českým povelem. `None`, když v ní není co převádět.
pub fn to_czech(text: &str) -> Option<String> {
    if let Some(mended) = mend(text) {
        return Some(mended);
    }
    if let Some(czech) = templates::find(text) {
        return Some(czech);
    }
    // Převedená věta už je česká a anglická hodina by se v ní nepoznala.
    let timed = is_timed(text).then(|| english::word_time(text)).flatten();
    let text = timed.as_ref().map_or(text, |t| &t.text);
    let (raw, plain) = split(text);
    // Příkaz do terminálu se bere doslova, delší řeč není povel.
    if raw.len() > 20
        || plain
            .iter()
            .any(|w| w.starts_with("terminal") || w.starts_with("prikaz"))
    {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let mut changed = false;
    let mut from = 0;
    while from < raw.len() {
        // Povel sahá po spojku, za kterou začíná další.
        let until = (from + 1..raw.len())
            .find(|&i| {
                JOINTS.contains(&plain[i].as_str())
                    && plain.get(i + 1).is_some_and(|w| {
                        LEAD.contains(&w.as_str())
                            || guard::is_command(w)
                            || VERBS.iter().any(|v| v.stems.iter().any(|s| is_form(w, s)))
                    })
            })
            .unwrap_or(raw.len());
        let dictates = clause(
            &raw[from..until],
            &plain[from..until],
            &mut out,
            &mut changed,
        );
        if dictates {
            out.extend(raw[until..].iter().map(|w| w.to_string()));
            break;
        }
        from = until;
    }
    changed.then(|| out.join(" "))
}

/// Je první slovo za zdvořilostí anglický povel? „Remindni“ ne, tam je věta kolem česká.
pub fn starts_in_english(text: &str) -> bool {
    let (raw, plain) = split(text);
    let at = lead(&plain);
    let Some(first) = plain.get(at) else {
        return false;
    };
    // „Start závodu“ a „close up“ jsou jména.
    let known = VERBS
        .iter()
        .any(|v| v.stems.iter().any(|s| is_form(first, s)));
    (english::is_verb(raw[at]) || first == "book")
        && (!known || verb_of(&raw[at..], &plain[at..]).is_some())
}

/// Slovo hned za anglickým povelem, kterým věta po zdvořilosti začíná.
pub(crate) fn word_after_order(text: &str) -> Option<&str> {
    if !starts_in_english(text) {
        return None;
    }
    let (raw, plain) = split(text);
    raw.get(lead(&plain) + 1).copied()
}

/// Patří hodina ve větě k anglickému povelu, a ne k hledanému nebo psanému textu?
fn is_timed(text: &str) -> bool {
    let (_, plain) = split(text);
    let first = plain.get(lead(&plain)).map_or("", String::as_str);
    ["remind", "vake", "set", "start", "book"].contains(&first) && starts_in_english(text)
}

/// Převede jeden povel. Vrací, jestli je v něm nadiktovaný obsah.
fn clause(raw: &[&str], plain: &[String], out: &mut Vec<String>, changed: &mut bool) -> bool {
    let lead = lead(plain);
    out.extend(raw[..lead].iter().map(|w| w.to_string()));
    let (raw, plain) = (&raw[lead..], &plain[lead..]);
    let Some(first) = plain.first() else {
        return false;
    };
    if DICTATES.iter().any(|d| first.starts_with(d)) {
        out.extend(raw.iter().map(|w| w.to_string()));
        return true;
    }
    let ending = |word: &str| -> String {
        let at = word.trim_end_matches([',', '.', '?', '!', ';']).len();
        word[at..].into()
    };
    let mut rest = 0;
    let object = plain[1..].iter().find(|w| !LOOSE.contains(&w.as_str()));
    let mixed = MIXED.iter().find(|(english, _)| {
        first == english && object.is_some_and(|w| wording::kind_of(w).is_some())
    });
    let phrase = PHRASES.iter().find(|(english, _)| {
        let words: Vec<&str> = english.split(' ').collect();
        plain.len() >= words.len() && words.iter().zip(plain).all(|(a, b)| a == b)
    });
    let found = verb_of(raw, plain)
        // „Klikni na první výsledek“ už české je.
        .filter(|v| v.whole.is_some() || normalize(v.czech).first() != Some(first));
    if let Some((_, czech)) = mixed {
        rest = 1;
        out.push(format!("{czech}{}", ending(raw[0])));
        *changed = true;
        // Za českým „přidej“ je nadiktovaný obsah.
        if *czech == "přidej" {
            out.extend(raw[rest..].iter().map(|w| w.to_string()));
            return true;
        }
    } else if let Some((english, czech)) = phrase {
        rest = english.split(' ').count();
        out.push(format!("{czech}{}", ending(raw[rest - 1])));
        *changed = true;
    } else if let Some(verb) = found {
        if let Some((whole, objects)) = verb.whole
            && plain[1..]
                .iter()
                .all(|w| LOOSE.contains(&w.as_str()) || objects.contains(&w.as_str()))
        {
            out.push(format!("{whole}{}", ending(raw[raw.len() - 1])));
            *changed = true;
            return false;
        }
        if verb.czech.is_empty() {
            out.extend(raw.iter().map(|w| w.to_string()));
            return false;
        }
        rest = 1;
        out.push(format!("{}{}", verb.czech, ending(raw[0])));
        *changed |= normalize(raw[0]) != normalize(verb.czech);
        if DICTATES
            .iter()
            .any(|d| normalize(verb.czech)[0].starts_with(d))
        {
            out.extend(raw[rest..].iter().map(|w| w.to_string()));
            return true;
        }
    } else if !guard::is_command(first)
        // „Jaký mám tasky?“
        && !(["jake", "jaki"].contains(&first.as_str()) && plain.get(1).is_some_and(|w| w == "mam"))
    {
        out.extend(raw.iter().map(|w| w.to_string()));
        return false;
    }
    let mut words = plain[rest..].iter().zip(&raw[rest..]).peekable();
    while let Some((word, said)) = words.next() {
        if let Some((_, folder)) = FOLDERS.iter().find(|(english, _)| english == word)
            && let Some((_, last)) = words.next_if(|(next, _)| *next == "folder")
        {
            out.push(format!("složku {folder}{}", ending(last)));
            *changed = true;
            continue;
        }
        let scrolls = out.last().is_some_and(|w| w == "posuň");
        let czech = match word.as_str() {
            // Velké písmeno uvnitř věty je jméno: „pusť YouTube Music“
            _ if said.starts_with(char::is_uppercase) => None,
            "dovn" if scrolls => Some("dolů"),
            "up" if scrolls => Some("nahoru"),
            // „Dej next track“, „pusť previous“
            "next" => Some("další"),
            "previous" => Some("předchozí"),
            word => NOUNS
                .iter()
                .find(|(english, _)| english.contains(&word))
                .map(|(_, czech)| *czech),
        };
        match czech {
            Some("") => *changed = true,
            Some(czech) => {
                // „Smaž ten reminder“ → „smaž tu připomínku“.
                if czech.ends_with('u')
                    && let Some(last) = out.last_mut()
                    && let Some((_, feminine)) = [("ten", "tu"), ("tenhle", "tuhle")]
                        .iter()
                        .find(|(masculine, _)| last == masculine)
                {
                    *last = (*feminine).into();
                }
                out.push(format!("{czech}{}", ending(said)));
                *changed = true;
            }
            None => out.push(said.to_string()),
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_translated() {
        for (said, czech) in [
            ("close Spotify", "zavři Spotify"),
            ("open the pictures folder", "otevři složku obrázky"),
            ("Skipni tenhle song.", "další skladba."),
            ("mutni to", "ztlum zvuk"),
            ("Miutnio.", "ztlum zvuk."),
            ("Refreshní stránku.", "obnov stránku."),
            ("Skrolně dolů.", "posuň dolů."),
            ("Kancelnie ten timer.", "zruš ten časovač."),
            ("Lokniemy komb.", "zamkni počítač."),
            ("Квітни Spotify", "ukonči Spotify"),
            ("Opnie nový tab.", "otevři nový tab."),
            ("Zmiútni to a zavři týmsi.", "ztlum zvuk a zavři týmsi."),
            ("shut down the computer", "vypni počítač"),
            ("Prosím tě, lockni mi komp", "Prosím tě, zamkni počítač"),
            ("nastav volume na třicet", "nastav hlasitost na třicet"),
            ("nastav alarm na sedm ráno", "nastav budík na sedm ráno"),
            ("jaký mám tasky", "jaký mám úkoly"),
            ("dej next track", "dej další skladbu"),
            (
                "Hele, zavři Teamsy a mutni to",
                "Hele, zavři Teamsy a ztlum zvuk",
            ),
            (
                "could you please open Discord",
                "could you please otevři Discord",
            ),
            (
                "remindni mi zítra close ticketu",
                "připomeň mi zítra close ticketu",
            ),
        ] {
            assert_eq!(to_czech(said).as_deref(), Some(czech), "{said}");
        }
    }

    #[test]
    fn czech_nouns_are_not_commands() {
        for text in [
            "lok vody",
            "kil mouky je dost",
            "svíce na stole",
            "klik na dveřích",
            "klik",
            "kvit jsme",
            "start je v deset",
            "start závodu je zítra",
            "play off začíná",
            "close up",
        ] {
            assert_eq!(to_czech(text), None, "{text}");
            assert!(!starts_in_english(text), "{text}");
        }
        for (said, czech) in [
            ("lokni komp", "zamkni počítač"),
            ("lok the komp", "zamkni počítač"),
            ("kill Spotify", "ukonči Spotify"),
            ("start Spotify", "spusť Spotify"),
            ("start the timer", "spusť časovač"),
            ("switch to Word", "přepni to Word"),
        ] {
            assert_eq!(to_czech(said).as_deref(), Some(czech), "{said}");
        }
        assert!(to_czech("klik na Uložit").is_some());
    }

    #[test]
    fn english_command_is_told_by_its_first_word() {
        for text in [
            "remind me tomorrow",
            "Please, close Spotify",
            "Luno, set alarm",
            "book schůzku",
            "start Spotify",
        ] {
            assert!(starts_in_english(text), "{text}");
        }
        for text in [
            "",
            "luno",
            "remindni mi to",
            "připomeň mi call mum",
            "zavři Spotify",
        ] {
            assert!(!starts_in_english(text), "{text}");
        }
    }

    #[test]
    fn time_is_translated_with_the_command() {
        for (said, czech) in [
            ("remind me by 10 to leave", "připomeň me v 10:00 to leave"),
            ("wake me up at seven", "vzbuď mě v 7:00"),
            ("start Spotify at ten", "spusť Spotify v 10:00"),
            ("book schůzku at ten", "zapiš schůzku v 10:00"),
            ("search schůzku at ten", "vyhledej schůzku at ten"),
        ] {
            assert_eq!(to_czech(said).as_deref(), Some(czech), "{said}");
        }
        assert_eq!(to_czech("write at ten"), None);
    }

    #[test]
    fn garbled_commands_are_mended() {
        for (said, czech) in [
            ("Слом, звук.", "ztlum zvuk"),
            ("ist lum zvuk", "ztlum zvuk"),
            ("jest slum zvuk", "ztlum zvuk"),
            ("sistlum zvuk", "ztlum zvuk"),
            ("istlumzwuk", "ztlum zvuk"),
            ("Helunalum zvuk", "ztlum zvuk"),
            ("Hej lunoist Lum Zwuk", "ztlum zvuk"),
            ("Слумзвук.", "ztlum zvuk"),
            ("Slom hudbov.", "ztlum hudbu"),
            ("Slum Hudebo, prosím.", "ztlum hudbu"),
            ("ze slab zvuk", "zeslab zvuk"),
            ("Заслаб звук.", "zeslab zvuk"),
            ("Zasel zvuk.", "zesil zvuk"),
            ("Zamknie poczytać.", "zamkni počítač"),
            ("Jesi za slab zvuk.", "zeslab zvuk"),
            ("puť hudbu", "pusť hudbu"),
            ("zapni zuk", "zapni zvuk"),
            ("je zesil hudbu", "zesil hudbu"),
            ("je ukaž plochu", "ukaž plochu"),
            ("je kolik je hodin?", "kolik je hodin?"),
        ] {
            assert_eq!(to_czech(said).as_deref(), Some(czech), "{said}");
        }
        for text in [
            "Ztlum zvuk.",
            "zesil hudbu",
            "slyším hudbu",
            "došel zvuk",
            "nemám zvuk",
            "jaký je zvuk",
            "umlč zvuk",
            "poslouchal jsem hudbu",
            "neztlum zvuk",
            "nezesil hudbu",
            "odemkni počítač",
            "koupil jsem počítač",
            "zesílil někdo zvuk",
            "slum",
            "je hodně hodin",
            "je zapnutý bluetooth",
            "ji neznám",
            "nezapni zvuk",
            "nevypni zvuk",
        ] {
            assert_eq!(mend(text), None, "{text}");
        }
        // Žádná z vět, na kterých se Luna měří, zkomolený povel není.
        let sets = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/mereni")).unwrap();
        for file in sets.map(|f| f.unwrap().path()) {
            if file.extension().is_none_or(|e| e != "tsv") {
                continue;
            }
            for line in std::fs::read_to_string(&file).unwrap().lines() {
                let text = line.split('\t').next().unwrap();
                assert_eq!(mend(text), None, "{text}");
            }
        }
    }

    #[test]
    fn dictated_words_and_names_stay() {
        for text in [
            "zapiš si, že mám closnout ticket a refreshnout token",
            "napiš Petrovi, ať skipne meeting",
            "vyhledej na webu open source timer",
            "co je to pull request",
            "jak funguje refresh token",
            "spusť v terminálu close all windows",
            "stop",
            "open source projekty v Rustu, jaké znáš",
            "stopni mi čtyři minuty na čaj",
            "klikni na první výsledek",
            "udělej print screen",
            "dej pauzu",
            "včera jsem close to nestihl",
            "otevři Spotify a zesil",
            "zavolej na start",
            "spusť YouTube Music",
        ] {
            assert_eq!(to_czech(text), None, "{text}");
        }
    }

    /// Slova, která zná čeština i angličtina (prověrka angličtiny), se v české větě nehnou.
    #[test]
    fn shared_words_leave_czech_alone() {
        for (said, czech) in [
            ("mute", Some("ztlum zvuk")),
            ("play", Some("pusť hudbu")),
            ("pause", Some("pozastav hudbu")),
            ("dej next", Some("dej další")),
            ("skip", Some("další skladba")),
        ] {
            assert_eq!((said, to_czech(said).as_deref()), (said, czech));
        }
        let mut moved = Vec::new();
        for text in [
            "list je na stole",
            "dej mi ten list",
            "most přes Vltavu",
            "ukaž most",
            "plan je hotový",
            "jaký je plan",
            "pole na heslo",
            "klikni do pole",
            "set ručníků",
            "kup set ručníků",
            "do to the",
            "dej to do",
            "on a ona",
            "on je doma",
            "a den je dlouhý",
            "dobrý den",
            "start",
            "start je v deset",
            "kde je start",
            "lok vody",
            "close up",
            "test",
            "spusť test",
            "film",
            "pusť film",
            "otevři film",
            "den",
            "to do",
            "stop",
            "next",
            "menu",
            "open source",
            "on air",
            "pozor na psa",
            "kup mléko do kafe",
            "on to set",
            "přidej úkol list rodičům",
            "přidej úkol test do matiky",
            "přidej úkol koupit set na čaj",
            "připomeň mi film v osm",
            "zítra v osm mi připomeň start závodu",
            "zapiš si plan B",
            "poznamenej si most",
            "otevři Word a film",
            "zavři most",
            "najdi soubor pole",
            "mám test v pátek",
            "stop je na rohu",
            "zítra v osm mi připomeň, že by 5 lidí mělo přijít",
            "připomeň mi zítra, že by 10 lístků stačilo",
            "připomeň mi v pátek že by 3 dny stačily",
            "zapni play station",
            "klik na dveřích",
            "kil mouky je dost",
            "svíce na stole",
            "kvit jsme",
            "start závodu je zítra",
            "play off začíná",
            "klik",
        ] {
            moved.extend(to_czech(text).map(|czech| format!("{text} → {czech}")));
        }
        assert!(moved.is_empty(), "{}", moved.join("\n"));
    }

    #[test]
    fn mixed_sentences_know_new_words() {
        let tools = crate::tools::tests::probe("smisene-vety");
        for (said, czech) in [
            (
                "smaž ten reminder na zubaře",
                "smaž tu připomínku na zubaře",
            ),
            ("add úkol koupit mléko", "přidej úkol koupit mléko"),
            ("ukaž moje tasky", "ukaž moje úkoly"),
            ("delete připomínku koš", "smaž připomínku koš"),
        ] {
            let wanted = crate::local::find(czech, &tools);
            assert!(wanted.is_some(), "{czech}");
            assert_eq!(crate::local::find(said, &tools), wanted, "{said}");
        }
    }

    #[test]
    fn a_day_is_not_a_sender() {
        let mail = |said: &str| to_czech(said).and_then(|c| crate::mail::wanted(&c));
        for text in [
            "summarize today's mail",
            "summarize yesterday's email",
            "summarize Monday's mail",
            "read me the email from yesterday",
            "read the mail from today",
            "summarize the mail from this morning",
            "read me the mail from last week",
            "read me the mail from two days ago",
            "read me the mail from earlier",
        ] {
            assert_eq!(mail(text), None, "{text}");
        }
        // Jméno s dnem uvnitř zůstává odesílatel.
        for (text, czech) in [
            ("summarize Peter's mail", "shrň mi mail od Peter"),
            (
                "read me the mail from Morning Brew",
                "přečti mail od Morning Brew",
            ),
        ] {
            assert_eq!(to_czech(text).as_deref(), Some(czech), "{text}");
        }
    }

    #[test]
    fn a_second_order_is_not_a_sender() {
        let mail = |said: &str| to_czech(said).and_then(|c| crate::mail::wanted(&c));
        for text in [
            "read me the email from Petr and translate it",
            "summarize the mail from Petr and translate it",
            "read me the email from Petr and translate",
            "read me the email from Petr and please translate it",
            "read me the email from Petr, then tell me what he wants",
            "read me the email from Petr, please translate it",
        ] {
            assert_eq!(mail(text), None, "{text}");
        }
        // „And“ bez slovesa patří do jména.
        assert_eq!(
            to_czech("read me the mail from Marks and Spencer").as_deref(),
            Some("přečti mail od Marks and Spencer")
        );
    }

    #[test]
    fn either_keeps_the_guards() {
        // Pravidlo, které chytí jen český převod.
        let converted = |said: &str| either(said, |t| (t != said).then(|| t.to_string()));
        assert_eq!(
            converted("open seznam.cz on my phone").as_deref(),
            Some("otevři v telefonu seznam.cz")
        );
        for text in ["open seznam.cz on my phone at ten", "don't stop drawing"] {
            assert_eq!(converted(text), None, "{text}");
        }
    }
}
