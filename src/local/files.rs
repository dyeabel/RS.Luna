//! Přejmenování, přesun a koš: „přejmenuj fakturu na faktura březen“, „přesuň fakturu do
//! dokumentů“, „smaž soubor faktura“.

use super::{kept_words, tidy};
use crate::{
    guard::{self, is_form_of},
    matcher::{is_negated, normalize},
    places,
    tools::{Action, FileAsk, Wanted},
};

/// Slova, po kterých je jasné, že jde o soubor. Bez nich je „smaž fakturu“ cokoli.
const KINDS: &[&str] = &[
    "soubor",
    "dokument",
    "obrazek",
    "fotku",
    "fotografii",
    "tabulku",
    "prezentaci",
    "pdf",
    "video",
];
/// Ukazují na něco, co věta nejmenuje.
const POINTING: &[&str] = &[
    "ten", "tu", "to", "tenhle", "tuhle", "tohle", "tento", "tuto", "toto", "ho", "ji", "jej",
    "muj", "moji", "moje",
];
/// Mezi druhem a názvem: „fotku z výletu“, „soubor s názvem faktura“
const BETWEEN: &[&str] = &["s", "se", "z", "ze", "o", "nazvem", "jmenem"];
/// Začátky slov pro to, co se taky přejmenovává, přesouvá a zahazuje, ale soubor to není.
const OTHERS: &[&str] = &[
    "ukol",
    "navik",
    "projekt",
    "pripomink",
    "udalost",
    "schuzk",
    "porad",
    "poznamk",
    "zalozk",
    "kart",
    "okn",
    "slozk",
    "adresar",
    "rutin",
    "povel",
    "aplikac",
    "program",
    "budik",
    "casovac",
];

pub fn find(text: &str) -> Option<Action> {
    if guard::split(text).is_some() || guard::is_risky(text) || is_negated(text) {
        return None;
    }
    let words = kept_words(text);
    let raw: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<&str> = words.iter().map(|(w, _)| w.as_str()).collect();
    let (verb, rest) = plain.split_first()?;
    if holds_command(&raw[words[0].1..]) {
        return None;
    }
    let skipped = |from: usize, list: &[&str]| {
        let skipped = plain[from..].iter().take_while(|w| list.contains(w));
        from + skipped.count()
    };
    // Původní znění slov od `from` po `to`.
    let said = |from: usize, to: usize| {
        let part = words.get(from..to).filter(|part| !part.is_empty())?;
        let said = tidy(&raw[part[0].1..=part[part.len() - 1].1]);
        let said = said.trim_matches(['„', '“', '"', ' ']);
        (!said.is_empty()).then(|| said.to_string())
    };
    let mut from = skipped(1, POINTING);
    let is_file = plain.get(from).is_some_and(|w| KINDS.contains(w));
    if is_file {
        from = skipped(from + 1, BETWEEN);
    }
    let first = plain.get(from)?;
    // „Soubor, který jsem včera stáhl“ jméno neříká.
    if first.starts_with("kter") || !is_file && OTHERS.iter().any(|o| first.starts_with(o)) {
        return None;
    }
    let file = |to: usize| said(from, to).map(Wanted::Said);
    let ask = if is_form_of(&["prejmenuj"], verb) {
        let at = (from..plain.len()).find(|i| plain[*i] == "na")?;
        FileAsk::Rename {
            file: file(at)?,
            name: said(at + 1, plain.len())?,
        }
    } else if rest.ends_with(&["do", "kose"]) && is_form_of(&["dej", "hod", "presun"], verb) {
        FileAsk::Recycle {
            file: file(plain.len() - 2)?,
        }
    } else if is_form_of(&["presun"], verb) {
        let at = match plain[..] {
            [.., "na", "plochu"] => plain.len() - 2,
            _ => plain.iter().rposition(|w| *w == "do")?,
        };
        let named = plain.get(at + 1) == Some(&"slozki");
        let to = said(at + 1 + usize::from(named), plain.len())?;
        // „Přesuň Word do popředí“ mluví o okně.
        if !is_file && !named && places::folder(&to).is_none() {
            return None;
        }
        FileAsk::Move {
            file: file(at)?,
            to,
        }
    } else if is_file && is_form_of(&["smaz"], verb) {
        FileAsk::Recycle {
            file: file(plain.len())?,
        }
    } else {
        return None;
    };
    Some(Action::File(ask))
}

/// Je za spojkou nebo čárkou další povel? [`guard::split`] dělí jen před slovesy, která zná.
fn holds_command(raw: &[&str]) -> bool {
    (1..raw.len()).any(|at| {
        let before = raw[at - 1];
        let joint = ["a", "pak", "potom", "nasledne"].contains(&&*normalize(before).concat());
        (joint || before.ends_with(',')) && guard::is_command(&raw[at..].join(" "))
    })
}

#[cfg(test)]
mod tests {
    use super::find;
    use crate::{
        guard,
        local::{self, Local},
        tools::{Action, FileAsk, Wanted, tests::fake_tools},
    };

    fn said(name: &str) -> Wanted {
        Wanted::Said(name.into())
    }

    fn rename(file: &str, name: &str) -> Action {
        Action::File(FileAsk::Rename {
            file: said(file),
            name: name.into(),
        })
    }

    fn move_to(file: &str, to: &str) -> Action {
        Action::File(FileAsk::Move {
            file: said(file),
            to: to.into(),
        })
    }

    fn recycle(file: &str) -> Action {
        Action::File(FileAsk::Recycle { file: said(file) })
    }

    #[test]
    fn file_commands() {
        let (tools, _) = fake_tools("soubory-povely");
        for (text, wanted) in [
            (
                "přejmenuj fakturu na faktura březen",
                rename("fakturu", "faktura březen"),
            ),
            (
                "Luno, přejmenujte prosím soubor faktura na Faktura na plyn.",
                rename("faktura", "Faktura na plyn"),
            ),
            ("přejmenuj fakturu na x.pdf", rename("fakturu", "x.pdf")),
            (
                "přesuň fakturu do dokumentů",
                move_to("fakturu", "dokumentů"),
            ),
            (
                "Luno, přesuň, prosím, fakturu do dokumentů.",
                move_to("fakturu", "dokumentů"),
            ),
            ("přesuň fakturu na plochu", move_to("fakturu", "plochu")),
            (
                "přesuň soubor faktura do složky účty",
                move_to("faktura", "účty"),
            ),
            (
                "přesuň soubor faktura do účetnictví",
                move_to("faktura", "účetnictví"),
            ),
            ("smaž soubor faktura", recycle("faktura")),
            ("smaž ten soubor faktura", recycle("faktura")),
            ("smaž soubor s názvem faktura", recycle("faktura")),
            ("smaž dokument smlouva", recycle("smlouva")),
            ("smaž obrázek hrad", recycle("hrad")),
            ("smaž fotku z výletu", recycle("výletu")),
            ("smaž tabulku rozpočet", recycle("rozpočet")),
            ("smaž PDF návod", recycle("návod")),
            ("dej fakturu do koše", recycle("fakturu")),
            ("přesuň fakturu do koše", recycle("fakturu")),
            ("hoď tabulku rozpočet do koše", recycle("rozpočet")),
        ] {
            assert_eq!(local::find(text, &tools), Some(Local::Do(wanted)), "{text}");
        }
        // Co už dělalo něco jiného, dělá dál, a bez názvu není co hledat.
        for text in [
            "smaž úkol účetní",
            "smaž poznámku",
            "zruš připomínku na zubaře",
            "smaž fakturu",
            "přejmenuj úkol účetní na daně",
            "dej úkol účetní do koše",
            "přesuň úkol účetní do dokumentů",
            "přesuň poradu na středu",
            "přesuň Word doleva",
            "přesuň Word do popředí",
            "otevři koš",
            "přejmenuj ten soubor na faktura",
            "přejmenuj to na faktura",
            "přejmenuj složku účty na daně",
            "přejmenuj fakturu",
            "přejmenuj fakturu na",
            "smaž soubor",
            "smaž ten soubor",
            "smaž soubor, který jsem včera stáhl",
            "smaž všechno ve stažených",
            "dej to do koše",
            "přesuň soubor faktura do složky",
            "nemaž soubor faktura",
            "nepřejmenuj fakturu na x",
        ] {
            let found = local::find(text, &tools);
            assert!(
                !matches!(found, Some(Local::Do(Action::File(_)))),
                "{text}: {found:?}"
            );
        }
    }

    #[test]
    fn file_name_does_not_swallow_a_command() {
        for text in [
            "přejmenuj fakturu na x a ztlum zvuk",
            "smaž soubor faktura a ztlum zvuk",
            "ztlum zvuk a přejmenuj fakturu na x",
        ] {
            assert_eq!(guard::split(text).map(|p| p.len()), Some(2), "{text}");
            assert_eq!(find(text), None, "{text}");
        }
        for text in [
            "smaž soubor faktura a za hodinu ztlum zvuk",
            "za hodinu přejmenuj fakturu na x",
            "až přijde Petr, přejmenuj fakturu na x",
            // Tahle slovesa větu nedělí, i tak za nimi je druhý povel.
            "přejmenuj fakturu na x a zavolej Petrovi",
            "přesuň fakturu do dokumentů, potom zavolej Petrovi",
            "přejmenuj fakturu na x, zavolej Petrovi",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
        // „A“ smí být i ve jménu.
        assert_eq!(
            find("přejmenuj fakturu na příjmy a výdaje"),
            Some(rename("fakturu", "příjmy a výdaje"))
        );
    }
}
