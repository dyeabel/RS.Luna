//! Přeslechy, které uživatel sám opravil: „ne, hrocha“ po „nakresli prochá“.
//!
//! Pamatuje se jen dvojice, která opravdu podobně zní. „Ne prase, hrocha“ je jiné přání,
//! ne přeslech, a příště by oprava škodila.

use crate::spelling;

/// Slyšené slovo a co jím uživatel myslel.
pub type Slip = (String, String);

/// Opravuje věta to, co Luna slyšela? „Ne, hrocha“, „hrocha, ne prase“, „řekl jsem Brno“.
pub fn is_correction(text: &str) -> bool {
    let words = words(text);
    if words.is_empty() || words.len() > 12 || crate::guard::is_question(text) {
        return false;
    }
    let said = |w: &str| ["myslel", "myslela", "řekl", "řekla", "říkal", "říkala"].contains(&w);
    let first = ["ne", "nikoli", "nikoliv"].contains(&words[0].as_str());
    let i_said = words
        .windows(2)
        .any(|w| said(&w[0]) && w[1] == "jsem" || w[0] == "jsem" && said(&w[1]));
    let not_that = words[1..].iter().any(|w| w == "ne");
    (first && words.len() > 1) || i_said || not_that
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Najde přeslech: co bylo v předchozí větě `before` místo slova, které uživatel zopakoval
/// v opravě `said` a které je v opravené větě `after`.
pub fn slip(before: &str, said: &str, after: &str) -> Option<Slip> {
    let (before, said, after) = (words(before), words(said), words(after));
    let sayable = |w: &String| w.chars().count() > 2 && w.chars().all(char::is_alphabetic);
    let gone = |w: &String| !after.contains(w) && !said.contains(w);
    let mut heard: Vec<String> = before
        .iter()
        .filter(|w| gone(w) && sayable(w))
        .cloned()
        .collect();
    // Přepis slovo občas rozdělí: „hrano staje“.
    heard.extend(
        before
            .windows(2)
            .filter(|w| w.iter().all(gone))
            .map(|w| w.join(" ")),
    );
    let meant = after
        .iter()
        .filter(|w| said.contains(w) && !before.contains(w) && sayable(w));
    meant
        .filter(|m| spelling::is_known(m))
        .flat_map(|m| heard.iter().map(move |h| (h, m)))
        .filter(|(h, m)| !is_other_form(h, m))
        .map(|(h, m)| (spelling::distance(&h.replace(' ', ""), m), h, m))
        .filter(|(far, _, m)| *far <= 12 && *far <= m.chars().count() as u32 * 2)
        .min()
        .map(|(_, h, m)| (h.clone(), m.clone()))
}

/// „Loďka“ a „loďku“ je jedno slovo, ne přeslech.
fn is_other_form(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    same >= 3 && same + 2 >= a.len().max(b.len())
}

/// Nahradí přeslechy, které v češtině nejsou žádné slovo. Skutečné slovo mohl uživatel
/// tentokrát říct doopravdy, to se jen nabídne modelu, viz [`spelling::with_slips`].
pub fn fixed(text: &str, slips: &[Slip]) -> Option<String> {
    let mut out: Vec<String> = text.split_whitespace().map(String::from).collect();
    let mut changed = false;
    for (heard, meant) in slips {
        if heard.split(' ').all(spelling::is_known) {
            continue;
        }
        let long = heard.split(' ').count();
        let mut at = 0;
        while at + long <= out.len() {
            if words(&out[at..at + long].join(" ")).join(" ") == *heard {
                let last = &out[at + long - 1];
                let core = last.trim_end_matches(|c: char| !c.is_alphanumeric());
                let end = last[core.len()..].to_string();
                out.splice(at..at + long, [format!("{meant}{end}")]);
                changed = true;
            }
            at += 1;
        }
    }
    changed.then(|| out.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(before: &str, said: &str, after: &str) -> Option<(String, String)> {
        slip(before, said, after)
    }

    #[test]
    fn corrections_are_recognised() {
        for text in [
            "ne, hrocha",
            "Hrocha, ne prase.",
            "myslel jsem Brno",
            "já jsem řekl hrocha",
            "ne prase, hrocha",
        ] {
            assert!(is_correction(text), "{text}");
        }
        for text in [
            "ne",
            "nakresli hrocha",
            "jaké bude počasí",
            "nevím",
            "co jsem řekl",
        ] {
            assert!(!is_correction(text), "{text}");
        }
    }

    #[test]
    fn only_words_that_sound_alike_are_learned() {
        let hippo = pair(
            "Nakresli obrázek prochá v zimě",
            "ne, hrocha",
            "Nakresli obrázek: hrocha v zimě",
        );
        assert_eq!(hippo, Some(("prochá".into(), "hrocha".into())));
        assert_eq!(
            pair(
                "jaké je počasí v prnu",
                "myslel jsem v Brnu",
                "jaké je počasí v Brnu"
            ),
            Some(("prnu".into(), "brnu".into()))
        );
        // Jiné přání, ne přeslech.
        assert_eq!(
            pair("nakresli prase", "ne, hrocha", "nakresli hrocha"),
            None
        );
        assert_eq!(pair("nakresli loďka", "ne, loďku", "nakresli loďku"), None);
        assert_eq!(
            pair(
                "připomeň to v úterý",
                "ne, ve středu",
                "připomeň to ve středu"
            ),
            None
        );
    }

    #[test]
    fn known_words_are_left_alone() {
        let slips = vec![
            ("prochá".to_string(), "hrocha".to_string()),
            ("láska".to_string(), "loďka".to_string()),
        ];
        assert_eq!(
            fixed("Nakresli prochá, prosím", &slips).as_deref(),
            Some("Nakresli hrocha, prosím")
        );
        assert_eq!(fixed("co je láska", &slips), None);
    }
}
