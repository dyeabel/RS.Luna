//! Čtení skenů a vyfocených papírů malým modelem, který umí jen přepisovat text.
//!
//! Běžný model čísla a jména ze skenu občas splete. Tenhle je přepíše přesně a běžný model pak
//! odpovídá podle textu.

use crate::{matcher::normalize, router::Router};

/// Ptá se věta na to, co je na papíře napsané?
pub fn wants_text(asked: &str) -> bool {
    normalize(asked).iter().any(|w| {
        [
            "prect", "prepis", "napsan", "text", "kolik", "castk", "cen", "celk", "faktur",
            "uctenk", "uctenc", "datum", "sken", "preloz", "smlouv", "dopis", "cisl", "splatn",
            "shrn", "dokument", "doklad", "formular", "vizitk",
        ]
        .iter()
        .any(|s| w.starts_with(s))
    })
}

/// „Přečti to“, „přepiš ten text“: stačí samotný přepis.
pub fn is_verbatim(asked: &str) -> bool {
    let words = normalize(asked);
    let known = [
        "precti", "precist", "prepis", "prepsat", "mi", "to", "text", "ten", "ho", "tu", "z",
        "toho", "obrazku", "fotky", "skenu", "prosim", "luno", "luna", "cely", "celi", "co", "je",
        "tam", "na", "tom", "napsane", "napsano", "tohle", "muzes", "dokument", "uctenku",
        "fakturu", "dopis", "sken",
    ];
    words.iter().any(|w| {
        ["prect", "prepis", "preps", "napsan"]
            .iter()
            .any(|s| w.starts_with(s))
    }) && words.iter().all(|w| known.contains(&w.as_str()))
}

/// Text ze stran, `None` bez modelu na čtení nebo když se nic nepřečetlo.
pub async fn read(router: &Router, pages: &[String]) -> Option<String> {
    match router.read_pages(pages).await {
        Ok(text) => text.filter(|t| !t.trim().is_empty()),
        Err(e) => {
            crate::problem!("čtení skenu: {e:#}"; "reading the scan: {e:#}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_about_the_paper_is_recognised() {
        for text in [
            "Kolik mám zaplatit?",
            "Přečti mi to",
            "Co je na té účtence?",
            "Přelož to do češtiny",
        ] {
            assert!(wants_text(text), "{text}");
        }
        for text in ["Co je to za kytku?", "Kdo je na té fotce?"] {
            assert!(!wants_text(text), "{text}");
        }
        assert!(is_verbatim("Přečti mi tu účtenku") && is_verbatim("Co je tam napsáno?"));
        assert!(is_verbatim("Co je na tom napsané?"));
        assert!(!is_verbatim("Přečti mi jen celkovou částku"));
    }
}
