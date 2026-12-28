//! Přiřazení přepsané řeči k povelu z profilu.
//!
//! Přepis obsahuje chyby, takže se porovnává přibližně. Špatně stisknutá klávesa
//! je ale horší než žádná, proto platí tvrdá pravidla: první písmeno slova musí
//! sedět (zapnout/vypnout, aktivuj/deaktivuj), čísla i písmena musí sedět přesně
//! a musí zaznít všechna slova fráze (jinak by „podvozek“ spustil „podvozek ven“).

use crate::profile::Profile;

const ACCEPT: f64 = 0.80;
const SUGGEST: f64 = 0.50;
/// O kolik musí nejlepší povel porazit jiný povel.
const MARGIN: f64 = 0.08;
const WORD_SIMILARITY: f64 = 0.70;

pub(crate) const FILLER: &[&str] = &["luna", "luno", "si", "hej", "hei", "prosim", "te"];
/// Slova, která na významu povelu nic nemění. „Dnes“ mezi ně nepatří.
const HARMLESS: &[&str] = &[
    "a", "uz", "jeste", "teda", "tak", "hned", "ted", "honem", "mi",
];
const NEGATION: &[&str] = &[
    "ne",
    "nechci",
    "nedelej",
    "nic",
    "stop",
    "zrus",
    "nesouhlasim",
    "nesouhlasi",
];
const FORCE: &[&str] = &["znovu", "opet"];
/// Jednopísmenné předložky a spojky nejsou označení věci.
const ONE_LETTER_WORDS: &[&str] = &["a", "i", "k", "o", "s", "u", "v", "z"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Press,
    On,
    Off,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub action: usize,
    pub intent: Intent,
    pub phrase: String,
    pub score: f64,
}

#[derive(Debug, PartialEq)]
pub enum Match {
    Found {
        hit: Candidate,
        force: bool,
    },
    /// Něco podobného existuje, ale ne dost jistě na stisk.
    Unsure(Vec<Candidate>),
    Negated,
    None,
}

/// Malé písmeno bez háčku a čárky.
pub(crate) fn bare(c: char) -> char {
    match c {
        // Vícejazyčný model občas píše polsky (zasuń, wypnij, znowu).
        'á' | 'ä' | 'ą' => 'a',
        'č' | 'ć' => 'c',
        'ď' => 'd',
        'é' | 'ě' | 'ę' => 'e',
        'í' => 'i',
        'ý' => 'y',
        'ľ' | 'ĺ' | 'ł' => 'l',
        'ň' | 'ń' => 'n',
        'ó' | 'ô' | 'ö' => 'o',
        'ř' | 'ŕ' => 'r',
        'š' | 'ś' => 's',
        'ť' => 't',
        'ú' | 'ů' | 'ü' => 'u',
        'ž' | 'ź' | 'ż' => 'z',
        _ => c,
    }
}

/// Malá písmena bez diakritiky a interpunkce, `y` jako `i`, číslovky jako číslice.
pub fn normalize(text: &str) -> Vec<String> {
    let cleaned: String = text
        .to_lowercase()
        .chars()
        .map(|c| match bare(c) {
            'а'..='я' | 'є' | 'і' | 'ї' | 'ґ' => from_cyrillic(c),
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .filter(|c| *c != '-')
        .collect();
    cleaned
        .split_whitespace()
        .map(|t| {
            // Samotné Y a W jsou označení (senzor Y), ne spojka „i“ a předložka „v“.
            let folded = if t.len() == 1 {
                t.to_string()
            } else {
                t.replace('y', "i").replace('w', "v")
            };
            match folded.as_str() {
                "nula" => "0",
                "jedna" | "jednicka" | "jednicku" => "1",
                "dva" | "dve" | "dvojka" | "dvojku" => "2",
                "tri" | "trojka" | "trojku" => "3",
                "ctiri" | "ctirka" | "ctirku" => "4",
                "pet" | "petka" | "petku" => "5",
                "sest" | "sestka" | "sestku" => "6",
                "sedm" | "sedmicka" | "sedmicku" => "7",
                "osm" | "osmicka" | "osmicku" => "8",
                "devet" | "devitka" | "devitku" => "9",
                // Hovorové tvary, na kterých záleží čas a záměr.
                "hodka" => "hodina",
                "hodku" => "hodinu",
                "hodki" => "hodini",
                "pulhodku" => "pulhodinu",
                "zejtra" => "zitra",
                "jakej" => "jaki",
                // Zdrobněliny jména platí všude stejně jako „Luno“.
                "lunko" | "lunicko" | "lunecko" => "luno",
                "kerej" | "kterej" => "kteri",
                // „Hlasitějc“, „rychlejc“
                w if w.len() > 6 && w.ends_with("ejc") => return format!("{}i", &w[..w.len() - 1]),
                "iks" => "x",
                "ipsilon" => "y",
                other => other,
            }
            .to_string()
        })
        .collect()
}

/// Přepis řeči občas české nebo anglické slovo napíše azbukou: „квітни“ je „quitni“.
fn from_cyrillic(c: char) -> char {
    // Pomlčka stojí za znaky, které se nečtou.
    const LATIN: &str = "abvhdezzijklmnoprstufcccss-i-eua";
    match c {
        'є' => 'e',
        'і' | 'ї' => 'i',
        'ґ' => 'g',
        c => LATIN.chars().nth(c as usize - 'а' as usize).unwrap_or(c),
    }
}

pub(crate) fn is_label(token: &str) -> bool {
    token.chars().any(|c| c.is_ascii_digit()) || token.chars().count() == 1
}

/// Totéž slovo v jiném pádě: „Petrem“ a „Petrovi“, „Jana“ a „Janou“. Slova bez diakritiky.
pub(crate) fn same_word(a: &str, b: &str) -> bool {
    const ENDINGS: &[&str] = &[
        "", "a", "e", "i", "o", "u", "em", "om", "um", "im", "am", "ou", "ovi", "ove", "eho",
        "emu", "iho", "imu", "imi", "ami", "ech", "ich", "ach",
    ];
    let same = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
    // „Hana“ a „hanami“ se smějí lišit jen koncovkou, delší společný začátek ji může obsahovat.
    (3..=same).rev().any(|n| {
        a.get(n..)
            .zip(b.get(n..))
            .is_some_and(|(a, b)| ENDINGS.contains(&a) && ENDINGS.contains(&b))
    })
}

pub(crate) fn word_similarity(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let short = a.chars().count().min(b.chars().count()) <= 3;
    if short || is_label(a) || is_label(b) || a.chars().next() != b.chars().next() {
        return 0.0;
    }
    let s = strsim::normalized_levenshtein(a, b);
    if s >= WORD_SIMILARITY { s } else { 0.0 }
}

/// Přepis někdy slova spojí nebo rozdělí („katapultuise“). Povolená je jen jedna
/// chyba ve znaku: „zapni“ a „vypni“ se liší o dvě, takže se zaměnit nemohou.
fn same_without_spaces(heard: &[String], phrase: &[String]) -> bool {
    let labels = |t: &[String]| {
        t.iter()
            .filter(|t| is_label(t))
            .cloned()
            .collect::<Vec<_>>()
    };
    let phrase_text = phrase.concat();
    heard.len() != phrase.len()
        && phrase_text.chars().count() >= 8
        && labels(heard) == labels(phrase)
        && strsim::levenshtein(&heard.concat(), &phrase_text) <= 1
}

fn score(heard: &[String], phrase: &[String]) -> f64 {
    compare(heard, phrase).0
}

/// Podobnost a slova, která ve frázi nejsou.
fn compare<'a>(heard: &'a [String], phrase: &[String]) -> (f64, Vec<&'a str>) {
    if same_without_spaces(heard, phrase) {
        return (0.95, Vec::new());
    }
    let weight = |t: &String| t.chars().count().max(3) as f64;
    let mut used = vec![false; heard.len()];
    let mut matched = 0.0;
    let mut incomplete = false;

    for p in phrase {
        let best = heard
            .iter()
            .enumerate()
            .filter(|(i, _)| !used[*i])
            .map(|(i, h)| (i, word_similarity(h, p)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((i, s)) if s > 0.0 => {
                used[i] = true;
                matched += s * (weight(p) + weight(&heard[i]));
            }
            _ if is_label(p) => return (0.0, Vec::new()),
            _ => incomplete = true,
        }
    }
    // „zapni senzor 2“ nesmí spustit „zapni senzor“.
    let left: Vec<&str> = heard
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|(h, _)| h.as_str())
        .collect();
    if left
        .iter()
        .any(|h| is_label(h) && !ONE_LETTER_WORDS.contains(h))
    {
        return (0.0, left);
    }
    let score = matched / heard.iter().chain(phrase).map(weight).sum::<f64>();
    let score = if incomplete {
        score.min(ACCEPT - 0.01)
    } else {
        score
    };
    (score, left)
}

/// Odpovídá věta dost přesně frázi? Pro pevné povely mimo herní profil. Slovo navíc
/// („zítra“, „Petra“) z ní dělá jinou větu, projde jen neškodné.
pub fn says(text: &str, phrase: &str) -> bool {
    let words = |text: &str| {
        let mut words = normalize(text);
        words.retain(|t| !FILLER.contains(&t.as_str()));
        words
    };
    let (heard, phrase) = (words(text), words(phrase));
    if heard == phrase {
        return true;
    }
    // Zdvořilost a oslovení povel nemění, „znovu“ nebo „dnes“ ano.
    const POLITE: &[&str] = &[
        "diki", "dik", "dekuju", "dekuji", "vas", "vam", "moc", "dobre", "no", "hele",
    ];
    let tolerated = |w: &str| is_harmless(w) || POLITE.contains(&w);
    let (score, left) = compare(&heard, &phrase);
    !is_negated(text) && score >= 0.88 && left.into_iter().all(tolerated)
}

/// Zazněla celá fráze a kromě ní jen neškodná slova? Pro povely, které mažou.
///
/// Slova musí sedět přesně, „smaž připomínku“ není „smaž připomínky“.
pub fn says_whole(text: &str, phrase: &str) -> bool {
    let words = |text: &str| {
        let mut words = normalize(text);
        words.retain(|t| !is_harmless(t));
        words.sort_unstable();
        words
    };
    words(text) == words(phrase)
}

/// Slovo, které na významu povelu nic nemění.
pub(crate) fn is_harmless(word: &str) -> bool {
    FILLER.contains(&word) || HARMLESS.contains(&word)
}

/// Zdvořilost a vata kolem povelu, ze které se nesmí stát název: „prosím tě“, „díky moc“.
pub(crate) fn is_courtesy(word: &str) -> bool {
    const POLITE: &[&str] = &[
        "dobre", "dobra", "hele", "no", "jo", "ano", "ok", "muzes", "muzete", "umis", "umite",
        "dokazes", "mohl", "mohla", "bis", "znovu", "opet", "zase", "jednou", "moje", "muj", "ti",
        "vas", "vam", "diki", "dekuju", "dekuji", "moc",
    ];
    is_harmless(word) || POLITE.contains(&word)
}

pub fn is_negated(text: &str) -> bool {
    normalize(text)
        .iter()
        .any(|t| NEGATION.contains(&t.as_str()))
}

pub fn find(profile: &Profile, text: &str) -> Match {
    let mut heard = normalize(text);
    heard.retain(|t| !FILLER.contains(&t.as_str()));
    if heard.is_empty() {
        return Match::None;
    }

    // Přesná fráze má přednost, i kdyby obsahovala „stop“ nebo „znovu“.
    let exact = profile.actions.iter().enumerate().find_map(|(action, a)| {
        a.phrases
            .iter()
            .find(|p| p.tokens == heard)
            .map(|p| Candidate {
                action,
                intent: p.intent,
                phrase: p.text.clone(),
                score: 1.0,
            })
    });
    if let Some(hit) = exact {
        return Match::Found { hit, force: false };
    }
    if heard.iter().any(|t| NEGATION.contains(&t.as_str())) {
        return Match::Negated;
    }
    let before = heard.len();
    heard.retain(|t| !FORCE.contains(&t.as_str()));
    let force = heard.len() != before;

    // Nejlepší fráze pro každý povel (akce + směr).
    let mut found: Vec<Candidate> = Vec::new();
    for (action, a) in profile.actions.iter().enumerate() {
        for p in &a.phrases {
            let score = score(&heard, &p.tokens);
            match found
                .iter_mut()
                .find(|c| c.action == action && c.intent == p.intent)
            {
                Some(c) if c.score >= score => {}
                Some(c) => (c.score, c.phrase) = (score, p.text.clone()),
                None => found.push(Candidate {
                    action,
                    intent: p.intent,
                    phrase: p.text.clone(),
                    score,
                }),
            }
        }
    }
    found.retain(|c| c.score >= SUGGEST);
    found.sort_by(|a, b| b.score.total_cmp(&a.score));

    match found.as_slice() {
        [] => Match::None,
        [first, rest @ ..]
            if first.score >= ACCEPT
                && rest
                    .first()
                    .is_none_or(|second| first.score - second.score >= MARGIN) =>
        {
            Match::Found {
                hit: first.clone(),
                force,
            }
        }
        _ => {
            found.truncate(3);
            Match::Unsure(found)
        }
    }
}

/// Je `name` totéž jméno, které přepis řeči jen jinak rozdělil nebo o písmeno zkomolil?
/// „Scrunchy Roll“ je Crunchyroll. Krátká jména by se pletla, ta musí sedět po slovech.
pub fn is_garbled(said: &str, name: &str) -> bool {
    let said = normalize(said).concat();
    let words = normalize(name);
    let size = said.chars().count();
    size >= 7
        && (0..words.len()).any(|from| {
            (from + 1..=words.len().min(from + 4)).any(|to| {
                let name = words[from..to].concat();
                name.chars().count() >= 7 && strsim::normalized_levenshtein(&said, &name) >= 0.8
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Profile {
        Profile::parse(
            r#"
            [hra]
            nazev = "Test"
            procesy = ["test.exe"]
            [[akce]]
            id = "senzor_x"
            klavesy = "LCtrl+S"
            typ = "prepinac"
            fraze = ["přepni senzor X"]
            zapnout = ["zapni senzor X", "zapnout senzor X", "aktivuj senzor X"]
            vypnout = ["vypni senzor X", "vypnout senzor X", "deaktivuj senzor X"]
            [[akce]]
            id = "senzor_1"
            klavesy = "1"
            fraze = ["zapni senzor 1"]
            [[akce]]
            id = "senzor_2"
            klavesy = "2"
            fraze = ["zapni senzor 2"]
            [[akce]]
            id = "podvozek"
            klavesy = "G"
            typ = "prepinac"
            zapnout = ["vysuň podvozek", "podvozek ven"]
            vypnout = ["zasuň podvozek"]
            [[akce]]
            id = "svetla"
            klavesy = "L"
            fraze = ["světla", "rozsviť světla"]
            [[akce]]
            id = "motory"
            klavesy = "M"
            fraze = ["zastav motory", "stop motory"]
            "#,
        )
        .unwrap()
    }

    fn hit(text: &str) -> Option<(String, Intent)> {
        let p = profile();
        match find(&p, text) {
            Match::Found { hit, .. } => Some((p.actions[hit.action].id.clone(), hit.intent)),
            _ => None,
        }
    }

    #[track_caller]
    fn expect(text: &str, id: &str, intent: Intent) {
        assert_eq!(hit(text), Some((id.to_string(), intent)), "„{text}“");
    }

    #[test]
    fn cases_of_a_word_are_the_same_word() {
        for (a, b, same) in [
            ("petrem", "petrovi", true),
            ("jana", "janou", true),
            ("servis", "servisu", true),
            ("novakovou", "novakova", true),
            ("brno", "brna", true),
            ("petr", "petarda", false),
            ("jan", "janosik", false),
            ("auto", "autor", false),
            ("byt", "bytost", false),
        ] {
            assert_eq!(same_word(a, b), same, "{a} {b}");
        }
    }

    #[test]
    fn tolerates_transcription_noise() {
        expect("Zapni senzor X.", "senzor_x", Intent::On);
        expect("zapny senzor iks", "senzor_x", Intent::On);
        expect("Luno, prosím tě, zapni senzory X!", "senzor_x", Intent::On);
        expect("zapni ten senzor X", "senzor_x", Intent::On);
        // skutečné výstupy modelu Parakeet v3
        expect("Aktywuj senzor X.", "senzor_x", Intent::On);
        expect("Deactivui senzor X.", "senzor_x", Intent::Off);
        expect("Przepnij senzor X.", "senzor_x", Intent::Press);
        expect("Wypnij senzor X.", "senzor_x", Intent::Off);
        expect("Zapni senzor jedna", "senzor_1", Intent::Press);
        expect("vysun podvozek", "podvozek", Intent::On);
        expect("rozsvit svetlo", "svetla", Intent::Press);
    }

    #[test]
    fn never_swaps_opposites() {
        for (text, intent) in [
            ("vypni senzor X", Intent::Off),
            ("vypnout senzory X", Intent::Off),
            ("zapnout senzory X", Intent::On),
            ("deaktivuj senzory X", Intent::Off),
            ("aktivuj senzory X", Intent::On),
        ] {
            expect(text, "senzor_x", intent);
        }
        expect("zasun podvozky", "podvozek", Intent::Off);
    }

    #[test]
    fn labels_must_match_exactly() {
        expect("zapni senzor dva", "senzor_2", Intent::Press);
        assert_eq!(hit("zapni senzor 3"), None);
        assert_eq!(hit("zapni senzor X Y"), None);
        assert_eq!(hit("zapni senzor ypsilon"), None);
        assert_eq!(hit("zapni senzor W"), None);
        assert_eq!(hit("zapni senzor"), None);
        assert_eq!(hit("rozsviť světla 2"), None);
    }

    #[test]
    fn joined_or_split_words() {
        expect("vysunpodvozek", "podvozek", Intent::On);
        expect("zasuń pod vozek", "podvozek", Intent::Off);
        expect(
            "Hej Luno, prosím tě, zapni senzor x",
            "senzor_x",
            Intent::On,
        );
        for text in ["zapnisenzor 3", "vypnisenzor 1", "nevysunpodvozek"] {
            assert_eq!(hit(text), None, "„{text}“");
        }
    }

    #[test]
    fn missing_word_is_never_guessed() {
        assert!(matches!(find(&profile(), "podvozek"), Match::Unsure(_)));
        assert!(matches!(
            find(&profile(), "motory"),
            Match::Unsure(_) | Match::None
        ));
        expect("podvozek ven", "podvozek", Intent::On);
    }

    #[test]
    fn does_nothing_on_negation_or_chatter() {
        assert_eq!(find(&profile(), "nezapínej senzor X, ne"), Match::Negated);
        for text in [
            "nezapínej senzor X",
            "nezapni senzor X",
            "",
            "ahoj, jak se máš",
            "včera jsem si koupil nová světla do auta",
            "podvozek",
            "Titulky vytvořil JohnyX",
        ] {
            assert_eq!(hit(text), None, "„{text}“");
        }
        // „stop“ je součást skutečné fráze
        expect("stop motory", "motory", Intent::Press);
    }

    #[test]
    fn again_forces_a_toggle() {
        assert!(matches!(
            find(&profile(), "zapni znovu senzor X"),
            Match::Found { force: true, .. }
        ));
        assert!(matches!(
            find(&profile(), "Zapnij znowu senzor X."),
            Match::Found { force: true, .. }
        ));
    }

    #[test]
    fn leftover_word_is_another_sentence() {
        for (text, phrase, same) in [
            ("jaké mám připomínky dnes", "jaké mám připomínky", false),
            (
                "kolik je venku stupňů zítra",
                "kolik je venku stupňů",
                false,
            ),
            ("restartuj počítač dnes", "restartuj počítač", false),
            ("restartuj prosím počítač", "restartuj počítač", true),
            ("tak přečti připomínky", "přečti připomínky", true),
            ("a jaké mám připomínky", "jaké mám připomínky", true),
            ("co tě zdržuje", "co tě zdržuje", true),
            ("restartuj počítač díky", "restartuj počítač", true),
            ("restartuj počítač prosím vás", "restartuj počítač", true),
            ("co mám otevřené prosím vás", "co mám otevřené", true),
            ("no co mám otevřené", "co mám otevřené", true),
        ] {
            assert_eq!(says(text, phrase), same, "„{text}“");
        }
    }

    #[test]
    fn destructive_phrase_needs_every_word() {
        for (text, phrase, same) in [
            (
                "smaž všechny připomínky zítra",
                "smaž všechny připomínky",
                false,
            ),
            (
                "smaž všechny připomínky Petra",
                "smaž všechny připomínky",
                false,
            ),
            ("smaž připomínku", "smaž připomínky", false),
            (
                "zapomeň naučené povely zítra",
                "zapomeň naučené povely",
                false,
            ),
            (
                "smaž záznam o tom co se dělo včera",
                "smaž záznam o tom co se dělo",
                false,
            ),
            (
                "tak smaž všechny připomínky",
                "smaž všechny připomínky",
                true,
            ),
            ("Zruš teď prosím připomínky!", "zruš připomínky", true),
            ("všechny připomínky smaž", "smaž všechny připomínky", true),
        ] {
            assert_eq!(says_whole(text, phrase), same, "„{text}“");
        }
    }

    #[test]
    fn garbled_names_are_recognised() {
        for (said, name) in [
            ("Scrunchy Roll", "Pavouk 15. díl - Crunchyroll"),
            ("Crunchy roll", "Crunchyroll"),
            ("vocap", "WhatsApp"),
        ] {
            assert_eq!(is_garbled(said, name), said != "vocap", "{said}");
        }
        for (said, name) in [
            ("Facebook", "Facelift knihy"),
            ("nastavení", "nastal den"),
            ("Outlook", "Outline"),
            ("Word", "World"),
        ] {
            assert!(!is_garbled(said, name), "{said}");
        }
    }
}
