//! Překlad malým modelem, který neumí nic jiného. Běžný model mu na chvíli uvolní kartu.

use crate::matcher::normalize;

/// Začátek slova v povelu a jméno jazyka, jak ho model zná.
const LANGUAGES: &[(&str, &str)] = &[
    ("cestin", "Czech"),
    ("cesk", "Czech"),
    ("anglictin", "English"),
    ("anglick", "English"),
    ("nemcin", "German"),
    ("nemeck", "German"),
    ("slovenstin", "Slovak"),
    ("slovensk", "Slovak"),
    ("polstin", "Polish"),
    ("polsk", "Polish"),
    ("francouzstin", "French"),
    ("francouzsk", "French"),
    ("spanelstin", "Spanish"),
    ("spanelsk", "Spanish"),
    ("italstin", "Italian"),
    ("italsk", "Italian"),
    ("ukrajinstin", "Ukrainian"),
    ("ukrajinsk", "Ukrainian"),
    ("rustin", "Russian"),
    ("rusk", "Russian"),
];

/// Kam překládat, když povel nechce nic než překlad: „přelož to do angličtiny“.
/// Bez jazyka se cizí text překládá do češtiny a český do angličtiny.
pub fn target(order: &str, text: &str) -> Option<&'static str> {
    let words = normalize(order);
    words
        .iter()
        .position(|w| w.starts_with("preloz") || w.starts_with("prelozi"))?;
    let known = [
        "luno", "luna", "prosim", "mi", "to", "ten", "tenhle", "tento", "text", "tohle", "muzes",
        "oznaceni", "oznacene", "ze", "z", "v", "ve", "schranky", "schrance", "do", "na", "co",
        "mam", "je", "a", "vloz", "ho", "zpatky", "tu", "vetu", "sken", "dokument", "fotku",
        "obrazek", "soubor", "clanek", "odstavec", "zpravu", "mail",
    ];
    let mut to = None;
    let mut from = false;
    for word in &words {
        let language = LANGUAGES.iter().find(|(start, _)| word.starts_with(start));
        if let Some((_, name)) = language {
            // „Z němčiny do češtiny“: platí ten druhý.
            if !std::mem::take(&mut from) {
                to = Some(*name);
            }
            continue;
        }
        from = matches!(word.as_str(), "z" | "ze");
        if !word.starts_with("preloz") && !known.contains(&word.as_str()) {
            return None;
        }
    }
    Some(to.unwrap_or(if is_czech(text) { "English" } else { "Czech" }))
}

fn is_czech(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let ours = text.to_lowercase();
    let ours = ours.chars().filter(|c| "ěščřžýůďťň".contains(*c)).count();
    ours * 60 >= letters.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_translation_is_recognised() {
        let (czech, english) = ("Příště přijďte dřív, děkuji.", "See you later.");
        for (order, text, to) in [
            ("Přelož to do angličtiny", czech, Some("English")),
            ("Luno, přelož mi ten text", english, Some("Czech")),
            ("Přelož to", czech, Some("English")),
            ("Přelož to z němčiny do češtiny", "Guten Tag", Some("Czech")),
            ("Přelož to z němčiny", "Guten Tag", Some("Czech")),
            ("Přelož označený text do němčiny", czech, Some("German")),
            ("Přelož to do angličtiny a zkrať", czech, None),
            ("Přelož to zdvořileji do angličtiny", czech, None),
            ("Oprav to", czech, None),
        ] {
            assert_eq!(target(order, text), to, "{order}");
        }
    }
}
