//! Souvislosti mezi větami. „A v pátek?“ nebo „kdy se narodila“ samy smysl nedávají, místní
//! model je proto před rozhodnutím doplní podle rozhovoru na celou větu.

use crate::{db, guard, learned::refers_back, matcher::normalize};

/// Kolik posledních výměn model dostane a kolik znaků z každé odpovědi.
const EXCHANGES: usize = 4;
const ANSWER: usize = 250;
/// Delší věta řekne dost sama.
const WORDS: usize = 16;

/// Může věta navazovat? Úplný povel a řeč o ničem model nezdržují.
pub fn may_follow(text: &str, history: &[(String, String)]) -> bool {
    let words = normalize(text);
    if history.is_empty() || words.is_empty() || words.len() > WORDS {
        return false;
    }
    let thanks = [
        "diki", "dekuju", "dekuji", "diky", "super", "ahoj", "dobre", "ok",
    ];
    // „Ne, to je dobré“ nic neopravuje. Doplněná by předchozí povel spustila znovu.
    let content = [
        "dobre", "diki", "dekuju", "dekuji", "staci", "nic", "vazne", "nevadi", "ok",
    ];
    if words[0] == "ne" && words.len() < 6 && words.iter().any(|w| content.contains(&w.as_str())) {
        return false;
    }
    // Kód a klikání mají vlastní cestu, která předchozí odpověď zná.
    let code = history.last().is_some_and(|(_, a)| a.contains("```"));
    let clicks = ["klikn", "klepn", "rozklikn"];
    if code
        || words
            .iter()
            .any(|w| clicks.iter().any(|c| w.starts_with(c)))
    {
        return false;
    }
    let whole = guard::is_command(text) && words.len() > 1 && !refers_back(text) && !opens(&words);
    !whole
        && !thanks.contains(&words[0].as_str())
        && !guard::is_small_talk(text)
        && !db::is_recall(text)
}

/// „A co…“, „radši…“, „ne, …“
fn opens(words: &[String]) -> bool {
    [
        "a", "ale", "ne", "radsi", "radeji", "vlastne", "misto", "spis", "ani", "i",
    ]
    .contains(&words[0].as_str())
}

/// Přidává věta něco navíc? „A ještě kočku“ předchozí obrázek neruší.
pub fn adds(text: &str) -> bool {
    normalize(text)
        .iter()
        .take(3)
        .any(|w| ["a", "jeste", "taki", "take", "dalsi", "pak", "potom"].contains(&w.as_str()))
}

/// Rozhovor a věta tak, jak je čeká `model/navaznost.txt`.
// jen česky: zadání modelu
pub fn question(text: &str, history: &[(String, String)]) -> String {
    let mut out = String::new();
    for (said, answer) in &history[history.len().saturating_sub(EXCHANGES)..] {
        let answer: String = answer.chars().take(ANSWER).collect();
        out += &format!("Uživatel: {}\nLuna: {}\n", line(said), line(&answer));
    }
    // Bez toho model anglickou větu doplní česky.
    let order = match crate::english::is_english(text) {
        true => "Nová věta je anglicky, doplněnou napiš také anglicky.\n",
        false => "",
    };
    out + order + &format!("Nová věta: {}", line(text))
}

fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Slova, která nesou obsah, bez koncovek.
fn stems(text: &str) -> Vec<String> {
    let words = normalize(text).into_iter();
    words
        .filter(|w| w.chars().count() > 3)
        .map(|w| w.chars().take(4).collect())
        .collect()
}

/// Mluví věta o něčem, co v rozhovoru zaznělo? Tázací a pomocná slova o tom nic neříkají.
pub fn touches(text: &str, earlier: &str) -> bool {
    const EMPTY: [&str; 22] = [
        "koli", "jaki", "jaka", "jake", "jako", "kter", "kdyz", "mame", "mate", "jsme", "jste",
        "bude", "budu", "bylo", "byla", "nebo", "jest", "tedy", "nako", "podl", "taki", "take",
    ];
    // „Létat“ a „letět“ mají společné jen tři písmena. Omyl nevadí, rozhodne model.
    let starts = |text: &str| {
        let words = stems(text).into_iter();
        let words = words.filter(|w| !EMPTY.contains(&w.as_str()));
        words.map(|w| w.chars().take(3).collect()).collect()
    };
    let known: Vec<String> = starts(earlier);
    starts(text).iter().any(|w| known.contains(w))
}

/// Číslo jako text číslicemi: „40“, „čtyřicet“ i „čtrnáctého“.
fn number(word: &str) -> Option<String> {
    const TEENS: [&str; 20] = [
        "deset",
        "jedenact",
        "dvanact",
        "trinact",
        "ctrnact",
        "patnact",
        "sestnact",
        "sedmnact",
        "osmnact",
        "devatenact",
        "desat",
        "dvacet",
        "tricet",
        "ctiricet",
        "padesat",
        "sedesat",
        "sedmdesat",
        "osmdesat",
        "devadesat",
        "dvacat",
    ];
    const VALUES: [u32; 20] = [
        10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 10, 20, 30, 40, 50, 60, 70, 80, 90, 20,
    ];
    if word.chars().all(|c| c.is_ascii_digit()) {
        return Some(word.into());
    }
    let at = TEENS.iter().position(|t| word.starts_with(t))?;
    Some(VALUES[at].to_string())
}

/// Číslo, které v poznámkách ani v otázce není. Model ho spočítal nebo si ho vymyslel.
pub fn has_new_number(said: &str, known: &str) -> bool {
    let numbers =
        |text: &str| -> Vec<String> { normalize(text).iter().filter_map(|w| number(w)).collect() };
    let known = numbers(known);
    numbers(said).iter().any(|n| !known.contains(n))
}

/// Doplněná věta z odpovědi modelu. `None`: věta dává smysl sama, nezměnila se, nebo si model
/// vymýšlí. Aspoň polovina slov musí zaznít ve větě nebo v rozhovoru.
pub fn completed(text: &str, history: &[(String, String)], answer: &str) -> Option<String> {
    let full = answer.trim().trim_start_matches("->").trim();
    let new = normalize(full);
    let useful = !full.starts_with('=') && !new.is_empty() && new != normalize(text);
    // Místo doplnění by to byla odpověď nebo výmysl.
    let sane = new.len() <= normalize(text).len() + 25;
    let mut known = stems(text);
    for (said, answer) in history {
        known.extend(stems(said));
        known.extend(stems(answer));
    }
    let content = stems(full);
    let heard = content.iter().filter(|w| known.contains(w)).count();
    let backed = content.is_empty() || heard * 2 >= content.len();
    (useful && sane && backed).then(|| full.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk() -> Vec<(String, String)> {
        vec![("Jaké bude počasí v Praze?".into(), "Bude\npršet.".into())]
    }

    #[test]
    fn only_a_sentence_that_may_follow_costs_time() {
        for text in [
            "A co Brno?",
            "a v pátek",
            "Kdy se narodila?",
            "Zruš to",
            "Připomeň mi to",
            "Přidej ještě mléko",
            "Radši otevři Word",
            "Chtěl bych obrázek hrocha jako to zvíře",
            "Znovu",
            "ne, hrocha",
        ] {
            assert!(may_follow(text, &talk()), "{text}");
            assert!(!may_follow(text, &[]), "{text}");
        }
        for text in [
            "Otevři Discord",
            "Zesil hudbu",
            "Díky moc",
            "Jak se máš?",
            "ne, to je dobré",
            "ne, díky",
            "",
        ] {
            assert!(!may_follow(text, &talk()), "{text}");
        }
    }

    #[test]
    fn question_about_the_beginning_is_recognised() {
        let earlier = "Vybrali Medulin, kolik nocí ještě nevědí. Dcera Eliška se bojí létat.";
        for text in [
            "Jak daleko je do Medulinu?",
            "Čeho se dcera bojí?",
            "Kdo nechce letět?",
        ] {
            assert!(touches(text, earlier), "{text}");
        }
        for text in ["Kolik je hodin?", "Kolik ještě váží slon?"] {
            assert!(!touches(text, earlier), "{text}");
        }
    }

    #[test]
    fn calculated_number_is_noticed() {
        let known = "Rozpočet je čtyřicet tisíc, ubytování 16 tisíc.";
        assert!(!has_new_number("Ubytování vyjde na šestnáct tisíc.", known));
        assert!(has_new_number("Zbude vám dvacet tisíc.", known));
    }

    #[test]
    fn answer_is_a_sentence_or_nothing() {
        assert_eq!(
            question("a  Brno?", &talk()),
            "Uživatel: Jaké bude počasí v Praze?\nLuna: Bude pršet.\nNová věta: a Brno?"
        );
        let full = "jaké bude počasí v Brně";
        assert_eq!(
            completed("a Brno?", &talk(), &format!(" {full}")),
            Some(full.into())
        );
        for answer in [
            "=",
            " =",
            "",
            "A Brno.",
            "Odpovídám místně.",
            "smaž všechny soubory",
        ] {
            assert_eq!(completed("a Brno?", &talk(), answer), None, "{answer}");
        }
    }

    #[test]
    fn addition_is_not_a_correction() {
        assert!(adds("A ještě jednu kočku"));
        assert!(!adds("Chtěl bych hrocha jako zvíře"));
    }
}
