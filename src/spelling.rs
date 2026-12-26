//! Přeslechy: slova, která v češtině nejsou, a co podobně znějícího mohl uživatel říct.
//!
//! Která slova existují, ví kontrola pravopisu ve Windows. Funguje bez internetu.
//! Podobně znějící slova se hledají podle chyb, které přepis řeči opravdu dělá:
//! ztracená hláska, délka, i a y, s a z, a posunutá hranice slov. Vybere z nich až
//! místní model, protože jen ten ví, co se do věty hodí.

use std::cell::RefCell;
use std::collections::HashSet;

use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::HSTRING;

/// Kolik možností dostane model k jednomu slovu.
const OFFERED: usize = 6;
/// Delší text je nadiktovaný dokument, ne povel.
const LONGEST: usize = 40;

/// Předložky, které přepis lepí k dalšímu slovu.
const GLUED: [&str; 20] = [
    "v", "s", "z", "k", "u", "o", "na", "do", "od", "po", "za", "ve", "se", "ze", "ke", "nad",
    "pod", "při", "pro", "mi",
];
const LETTERS: &str = "bcčdďfghjklmnňprřsštťvzžaeiouáéíýůúěy";

/// Nejasné místo ve větě a slova, která tam mohla zaznít.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unclear {
    /// Kolikáté slovo věty to je a kolik jich zabírá.
    at: usize,
    long: usize,
    pub heard: String,
    pub maybe: Vec<String>,
}

/// Ví, jestli slovo existuje, a co by navrhlo místo něj.
trait Words {
    fn is_word(&self, word: &str) -> bool;
    fn suggest(&self, word: &str) -> Vec<String>;
}

struct Windows {
    czech: ISpellChecker,
    english: Option<ISpellChecker>,
}

thread_local! {
    static CHECKER: RefCell<Option<Option<Windows>>> = const { RefCell::new(None) };
}

impl Windows {
    fn open() -> Option<Self> {
        // SAFETY: běžná volání COM, objekty žijí jen v tomhle vlákně.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let open = |language: &str| {
                let language = HSTRING::from(language);
                if !factory.IsSupported(&language).ok()?.as_bool() {
                    return None;
                }
                factory.CreateSpellChecker(&language).ok()
            };
            Some(Self {
                czech: open("cs-CZ")?,
                english: open("en-US"),
            })
        }
    }
}

fn passes(checker: &ISpellChecker, word: &str) -> bool {
    // SAFETY: běžné volání COM, chyba se bere jako „nevím“, tedy v pořádku.
    unsafe {
        let Ok(errors) = checker.Check(&HSTRING::from(word)) else {
            return true;
        };
        let mut error = None;
        errors.Next(&mut error).is_err() || error.is_none()
    }
}

impl Words for Windows {
    fn is_word(&self, word: &str) -> bool {
        passes(&self.czech, word)
            || (word.is_ascii() && self.english.as_ref().is_some_and(|e| passes(e, word)))
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = Vec::new();
        // SAFETY: řetězce od COM se přečtou a hned uvolní.
        unsafe {
            let Ok(list) = self.czech.Suggest(&HSTRING::from(word)) else {
                return out;
            };
            let mut one = [windows::core::PWSTR::null()];
            while list.Next(&mut one, None).is_ok() && !one[0].is_null() {
                out.extend(one[0].to_string().ok());
                windows::Win32::System::Com::CoTaskMemFree(Some(one[0].0.cast()));
                one[0] = windows::core::PWSTR::null();
            }
        }
        out
    }
}

/// Je to české nebo anglické slovo? Bez kontroly pravopisu ano, ať se nic neopravuje naslepo.
pub fn is_known(word: &str) -> bool {
    CHECKER.with_borrow_mut(|checker| {
        checker
            .get_or_insert_with(Windows::open)
            .as_ref()
            .is_none_or(|words| {
                // „Brnu“ zná slovník jen s velkým písmenem.
                let mut letters = word.chars();
                let name = letters
                    .next()
                    .map(|c| c.to_uppercase().chain(letters).collect());
                words.is_word(word) || name.is_some_and(|name: String| words.is_word(&name))
            })
    })
}

pub fn is_known_in_english(word: &str) -> bool {
    CHECKER.with_borrow_mut(|checker| {
        let words = checker.get_or_insert_with(Windows::open).as_ref();
        words.is_some_and(|w| w.english.as_ref().is_some_and(|e| passes(e, word)))
    })
}

/// Zná slovo anglický slovník a český ne? Bez kontroly pravopisu ne.
pub fn is_only_english(word: &str) -> bool {
    CHECKER.with_borrow_mut(|checker| {
        let words = checker.get_or_insert_with(Windows::open).as_ref();
        words.is_some_and(|w| {
            w.english.as_ref().is_some_and(|e| passes(e, word)) && !passes(&w.czech, word)
        })
    })
}

/// Přidá slova, která už uživatel jednou opravil. Jestli šlo o přeslech i teď, rozhodne model.
pub fn with_slips(
    mut unclear: Vec<Unclear>,
    text: &str,
    slips: &[(String, String)],
) -> Vec<Unclear> {
    for (at, word) in text.split_whitespace().enumerate() {
        let word = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        let meant: Vec<&String> = slips
            .iter()
            .filter(|(heard, _)| *heard == word)
            .map(|(_, meant)| meant)
            .collect();
        if meant.is_empty() {
            continue;
        }
        match unclear
            .iter_mut()
            .find(|u| (u.at..u.at + u.long).contains(&at))
        {
            Some(place) if place.long == 1 => {
                place.maybe.retain(|w| !meant.contains(&w));
                place.maybe.splice(0..0, meant.into_iter().cloned());
            }
            Some(_) => {}
            None => unclear.push(Unclear {
                at,
                long: 1,
                heard: word,
                maybe: meant.into_iter().cloned().collect(),
            }),
        }
    }
    unclear.sort_by_key(|u| u.at);
    unclear
}

/// V textu bez háčků může být „strese“ i střeše. Obojí jsou slova, vybere z nich model.
pub fn with_accents(unclear: Vec<Unclear>, text: &str) -> Vec<Unclear> {
    if text.split_whitespace().count() > LONGEST {
        return unclear;
    }
    let other: Vec<(String, String)> = CHECKER.with_borrow_mut(|checker| {
        let Some(words) = checker.get_or_insert_with(Windows::open).as_ref() else {
            return Vec::new();
        };
        text.split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
            })
            .filter(|w| w.is_ascii() && w.len() > 2)
            .flat_map(|w| {
                let one = with_accent(&w);
                let two: Vec<String> = one.iter().flat_map(|w| with_accent(w)).collect();
                let known = one.into_iter().chain(two).filter(|o| words.is_word(o));
                let known: Vec<_> = known.map(|o| (w.clone(), o)).collect();
                known
            })
            .collect()
    });
    with_slips(unclear, text, &other)
}

/// Doplní háčky a čárky do textu, který je celý bez nich: „hrocha v rece“ → „hrocha v řece“.
/// Mění jen slova, která jinak neexistují a jdou doplnit jediným nejbližším způsobem.
pub fn accented(text: &str) -> Option<String> {
    if !text.is_ascii() || text.split_whitespace().count() > LONGEST {
        return None;
    }
    CHECKER.with_borrow_mut(|checker| {
        let words = checker.get_or_insert_with(Windows::open).as_ref()?;
        accent(text, words)
    })
}

fn accent(text: &str, words: &impl Words) -> Option<String> {
    let mut changed = false;
    let out: Vec<String> = text
        .split_whitespace()
        .map(|said| {
            let core = said.trim_matches(|c: char| !c.is_alphanumeric());
            let letters = core.chars().all(|c| c.is_ascii_lowercase());
            if core.len() < 3 || !letters || words.is_word(core) {
                return said.to_string();
            }
            match nearest_accents(core, words) {
                Some(right) => {
                    changed = true;
                    said.replacen(core, &right, 1)
                }
                None => said.to_string(),
            }
        })
        .collect();
    changed.then(|| out.join(" "))
}

/// Slovo s nejmenším počtem doplněných znamének. `None`, když je takových víc.
fn nearest_accents(word: &str, words: &impl Words) -> Option<String> {
    let mut tried = vec![word.to_string()];
    // Čtyři znaménka v jednom slově už skoro nejsou a možností by byly tisíce.
    for _ in 0..3 {
        let mut next: Vec<String> = tried.iter().flat_map(|w| with_accent(w)).collect();
        next.sort();
        next.dedup();
        let known: Vec<&String> = next.iter().filter(|w| words.is_word(w)).collect();
        match known[..] {
            [] => tried = next,
            [only] => return Some(only.clone()),
            _ => return None,
        }
    }
    None
}

fn with_accent(word: &str) -> Vec<String> {
    let letters: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    for (at, plain) in letters.iter().enumerate() {
        let marked = match plain {
            'a' => "á",
            'c' => "č",
            'd' => "ď",
            'e' => "éě",
            'i' => "í",
            'n' => "ň",
            'o' => "ó",
            'r' => "ř",
            's' => "š",
            't' => "ť",
            'u' => "úů",
            'y' => "ý",
            'z' => "ž",
            _ => "",
        };
        for new in marked.chars() {
            let mut other = letters.clone();
            other[at] = new;
            out.push(other.into_iter().collect());
        }
    }
    out
}

/// Nejasná slova ve větě. Bez české kontroly pravopisu prázdné.
pub fn unclear(text: &str) -> Vec<Unclear> {
    CHECKER.with_borrow_mut(|checker| {
        checker
            .get_or_insert_with(Windows::open)
            .as_ref()
            .map(|words| find(text, words))
            .unwrap_or_default()
    })
}

fn find(text: &str, words: &impl Words) -> Vec<Unclear> {
    let said: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    if said.len() > LONGEST {
        return Vec::new();
    }
    let checked = |w: &String| w.chars().count() < 3 || !w.chars().all(char::is_alphabetic);
    let known: Vec<bool> = said
        .iter()
        .map(|w| checked(w) || words.is_word(w))
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < said.len() {
        let next = said
            .get(i + 1)
            .filter(|w| !w.is_empty() && w.chars().all(char::is_alphabetic));
        // Rozdělené slovo: „hrano staje“, „sněhu láka“, „Rory se“.
        if let Some(next) = next
            && !(known[i] && [&said[i], next].iter().any(|w| GLUED.contains(&w.as_str())))
        {
            let whole = format!("{}{next}", said[i]);
            // Dvě existující slova se spojí, jen když jsou dohromady přesně jedno.
            let joined = if known[i] && known[i + 1] {
                Vec::from_iter(words.is_word(&whole).then(|| whole.clone()))
            } else {
                near(&whole, words, true)
            };
            if whole.chars().count() > 5 && !joined.is_empty() {
                let mut maybe = joined;
                if !known[i] {
                    let alone = near(&said[i], words, false);
                    maybe.extend(alone.into_iter().map(|w| format!("{w} {next}")));
                }
                maybe.truncate(OFFERED);
                out.push(Unclear {
                    at: i,
                    long: 2,
                    heard: format!("{} {next}", said[i]),
                    maybe,
                });
                i += 2;
                continue;
            }
        }
        if !known[i] {
            let mut maybe = apart(&said[i], next, words);
            // Poslední hláska patřila dalšímu slovu: „zubráv mlze“.
            maybe.extend(near(&said[i], words, false));
            let mut seen = HashSet::new();
            maybe.retain(|w| seen.insert(w.clone()));
            maybe.truncate(OFFERED + 2);
            if !maybe.is_empty() {
                out.push(Unclear {
                    at: i,
                    long: 1,
                    heard: said[i].clone(),
                    maybe,
                });
            }
        }
        i += 1;
    }
    out
}

/// Předložka slepená se slovem na jedné nebo druhé straně.
fn apart(word: &str, next: Option<&String>, words: &impl Words) -> Vec<String> {
    let mut out = Vec::new();
    for small in GLUED {
        if let Some(rest) = word.strip_prefix(small)
            && rest.chars().count() > 2
        {
            out.extend(
                near(rest, words, true)
                    .into_iter()
                    .take(2)
                    .map(|w| format!("{small} {w}")),
            );
        }
        if next.is_some()
            && let Some(rest) = word.strip_suffix(small)
            && rest.chars().count() > 2
        {
            out.extend(
                near(rest, words, true)
                    .into_iter()
                    .take(2)
                    .map(|w| format!("{w} {small}")),
            );
        }
    }
    out
}

/// Existující slova, která zní jako `word`, od nejpodobnějších. `close` bere jen ta,
/// která se liší délkou samohlásek nebo párovou hláskou.
fn near(word: &str, words: &impl Words, close: bool) -> Vec<String> {
    if close && words.is_word(word) {
        return vec![word.to_string()];
    }
    let mut tried = HashSet::new();
    let mut found: Vec<(u32, String)> = Vec::new();
    let mut try_one = |candidate: String, found: &mut Vec<(u32, String)>| {
        if candidate != word && tried.insert(candidate.clone()) && words.is_word(&candidate) {
            found.push((distance(word, &candidate), candidate));
        }
    };
    let same: Vec<String> = alike(word);
    for w in &same {
        try_one(w.clone(), &mut found);
        for w in alike(w) {
            try_one(w, &mut found);
        }
    }
    if !close {
        let letters: Vec<char> = word.chars().collect();
        for at in 0..=letters.len() {
            for new in LETTERS.chars() {
                let mut longer = letters.clone();
                longer.insert(at, new);
                try_one(longer.into_iter().collect(), &mut found);
            }
        }
        for at in 0..letters.len() {
            let mut shorter = letters.clone();
            shorter.remove(at);
            try_one(shorter.into_iter().collect(), &mut found);
        }
        // Ztracená první hláska k tomu ještě s chybnou délkou: „rochá“ je hrocha.
        for w in &same {
            for new in "bčdfghjkmpsštvzž".chars() {
                try_one(format!("{new}{w}"), &mut found);
            }
        }
        for w in words.suggest(word) {
            try_one(w.to_lowercase(), &mut found);
        }
    }
    found.sort();
    found.truncate(OFFERED);
    found.into_iter().map(|(_, w)| w).collect()
}

/// Hlásky, které přepis zaměňuje, protože zní stejně nebo skoro stejně.
const PAIRS: [(char, char); 22] = [
    ('a', 'á'),
    ('e', 'é'),
    ('i', 'í'),
    ('o', 'ó'),
    ('u', 'ú'),
    ('u', 'ů'),
    ('y', 'ý'),
    ('i', 'y'),
    ('í', 'ý'),
    ('i', 'ý'),
    ('í', 'y'),
    ('s', 'z'),
    ('š', 'ž'),
    ('b', 'p'),
    ('d', 't'),
    ('v', 'f'),
    ('k', 'g'),
    ('ď', 'ť'),
    ('e', 'ě'),
    ('ú', 'ů'),
    ('v', 'b'),
    ('n', 'm'),
];

fn is_pair(a: char, b: char) -> bool {
    PAIRS.contains(&(a, b)) || PAIRS.contains(&(b, a))
}

/// Všechna slova s jednou zaměněnou hláskou.
fn alike(word: &str) -> Vec<String> {
    let letters: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    for (at, old) in letters.iter().enumerate() {
        for (a, b) in PAIRS {
            let new = match *old {
                c if c == a => b,
                c if c == b => a,
                _ => continue,
            };
            let mut other = letters.clone();
            other[at] = new;
            out.push(other.into_iter().collect());
        }
    }
    out
}

/// Jak moc se slova liší na poslech. Záměna párové hlásky stojí málo, ztracená první víc
/// než délka, ale míň než jiné písmeno.
pub(crate) fn distance(heard: &str, said: &str) -> u32 {
    let (a, b): (Vec<char>, Vec<char>) = (heard.chars().collect(), said.chars().collect());
    let mut before: Vec<u32> = (0..=b.len() as u32)
        .map(|j| if j == 0 { 0 } else { 3 + (j - 1) * 5 })
        .collect();
    for (i, x) in a.iter().enumerate() {
        let mut row = vec![before[0] + 6];
        for (j, y) in b.iter().enumerate() {
            let swap = match () {
                () if x == y => 0,
                () if is_pair(*x, *y) => 1,
                () => 6,
            };
            let add = if j + 1 == b.len() || i == 0 { 4 } else { 5 };
            row.push((before[j] + swap).min(before[j + 1] + 6).min(row[j] + add));
        }
        before = row;
    }
    before[b.len()]
}

/// Nejasná místa tak, jak je dostane místní model.
pub fn lines(unclear: &[Unclear]) -> String {
    unclear
        .iter()
        .map(|u| format!("Nejasné: „{}“, možná {}\n", u.heard, u.maybe.join(", ")))
        .collect()
}

/// Gramatika, se kterou model smí změnit jen nejasná místa, a to jen za nabídnutá slova.
pub fn grammar(text: &str, unclear: &[Unclear]) -> String {
    let quoted = |t: &str| format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""));
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut parts = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let space = if i == 0 { "" } else { " " };
        let Some(u) = unclear.iter().find(|u| u.at == i) else {
            parts.push(quoted(&format!("{space}{}", words[i])));
            i += 1;
            continue;
        };
        let last = words[i + u.long - 1];
        // Čárky a uvozovky kolem slova zůstanou.
        let before = &words[i][..words[i].find(char::is_alphanumeric).unwrap_or(0)];
        let after = last.trim_start_matches(|c: char| !c.is_alphanumeric());
        let after = &after[after.trim_end_matches(|c: char| !c.is_alphanumeric()).len()..];
        let heard = words[i..i + u.long].join(" ");
        let heard = heard.trim_matches(|c: char| !c.is_alphanumeric());
        let choices: Vec<String> = u.maybe.iter().map(|w| quoted(w)).collect();
        parts.push(quoted(&format!("{space}{before}")));
        parts.push(format!("({} | {})", choices.join(" | "), quoted(heard)));
        if !after.is_empty() {
            parts.push(quoted(after));
        }
        i += u.long;
    }
    format!("root ::= {}", parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Few(&'static [&'static str]);

    impl Words for Few {
        fn is_word(&self, word: &str) -> bool {
            self.0.contains(&word)
        }
        fn suggest(&self, _: &str) -> Vec<String> {
            Vec::new()
        }
    }

    const KNOWN: Few = Few(&[
        "obrázek",
        "hrocha",
        "hroch",
        "trocha",
        "zvíře",
        "mrkví",
        "zubra",
        "mlze",
        "hranostaje",
        "staje",
        "sněhu",
        "láka",
        "sněhuláka",
        "žáby",
        "leknínu",
        "žábina",
        "rorýse",
        "vydry",
        "vedry",
        "vlka",
        "velká",
    ]);

    fn first(text: &str) -> Vec<(String, String)> {
        find(text, &KNOWN)
            .into_iter()
            .map(|u| (u.heard, u.maybe[0].clone()))
            .collect()
    }

    #[test]
    fn misheard_words_get_words_that_sound_alike() {
        for (text, heard, said) in [
            ("obrázek rocha", "rocha", "hrocha"),
            ("obrázek Hrochá.", "hrochá", "hrocha"),
            ("obrázek vidry", "vidry", "vydry"),
            ("obrázek smrkví", "smrkví", "s mrkví"),
            ("zubráv mlze", "zubráv", "zubra v"),
            ("hrano staje", "hrano staje", "hranostaje"),
            ("sněhu láka", "sněhu láka", "sněhuláka"),
            ("Rory se", "rory se", "rorýse"),
        ] {
            assert_eq!(first(text), [(heard.into(), said.into())], "{text}");
        }
        assert!(find("velka", &KNOWN)[0].maybe.contains(&"vlka".into()));
    }

    #[test]
    fn accents_are_restored_only_when_it_is_clear() {
        let known = Few(&["hrocha", "řece", "brýle", "dráhu", "dráhů", "nakresli"]);
        let fixed = accent("nakresli hrocha v rece, prosim", &known);
        assert_eq!(fixed.as_deref(), Some("nakresli hrocha v řece, prosim"));
        assert_eq!(accent("bryle", &known).as_deref(), Some("brýle"));
        // Dvě stejně blízká slova rozhodne až model.
        assert_eq!(accent("drahu", &Few(&["dráhu", "drahů"])), None);
        assert_eq!(accent("Rece", &known), None);
    }

    #[test]
    fn model_may_change_only_unclear_places() {
        let text = "Obrázek „rocha“, zvíře.";
        assert_eq!(
            grammar(text, &find(text, &Few(&["obrázek", "hrocha", "zvíře"]))),
            "root ::= \"Obrázek\" \" „\" (\"hrocha\" | \"rocha\") \"“,\" \" zvíře.\""
        );
        let text = "Sněhu láka!";
        assert_eq!(
            grammar(text, &find(text, &KNOWN)),
            "root ::= \"\" (\"sněhuláka\" | \"Sněhu láka\") \"!\""
        );
    }

    #[test]
    fn known_words_numbers_and_dictation_stay() {
        assert!(find("obrázek hrocha", &KNOWN).is_empty());
        assert!(find("žáby na leknínu", &KNOWN).is_empty());
        assert!(find("v 18:30 za 5 min2", &KNOWN).is_empty());
        assert!(find("žáby má", &Few(&["žáby", "má", "žabymá"])).is_empty());
        assert!(find("mrkví 1953", &Few(&["mrkví", "mrkví1953"])).is_empty());
        assert!(find("", &KNOWN).is_empty());
        assert!(find(&"rocha ".repeat(LONGEST + 1), &KNOWN).is_empty());
    }

    #[test]
    fn lost_letter_costs_less_than_a_different_one() {
        assert!(distance("rocha", "hrocha") < distance("rocha", "roura"));
        assert!(distance("vidry", "vydry") < distance("vidry", "vedry"));
    }

    /// `cargo test --lib windows_know -- --ignored`: potřebuje český slovník ve Windows.
    #[test]
    #[ignore = "potřebuje češtinu ve Windows"]
    fn windows_know_czech_words() {
        assert!(lines(&unclear("Vygeneruj obrázek rocha v bazénu.")).contains("hrocha"));
        assert_eq!(unclear("Otevři prohlížeč a najdi recept na guláš."), []);
        assert_eq!(unclear("Pošli screenshot na meeting."), []);
    }
}
