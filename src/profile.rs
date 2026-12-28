//! Profil hry: jaké povely existují a co mají stisknout.

use std::{collections::HashMap, path::Path};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::{
    keys::{Key, parse_chord},
    matcher::{Intent, is_label, normalize},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    hra: RawGame,
    akce: Vec<RawAction>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGame {
    nazev: String,
    procesy: Vec<String>,
    #[serde(default = "default_hold")]
    drzet_ms: u64,
}

fn default_hold() -> u64 {
    50
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAction {
    id: String,
    popis: Option<String>,
    klavesy: String,
    #[serde(default)]
    typ: RawKind,
    #[serde(default)]
    fraze: Vec<String>,
    #[serde(default)]
    zapnout: Vec<String>,
    #[serde(default)]
    vypnout: Vec<String>,
    #[serde(default)]
    zapnuto_na_zacatku: bool,
    #[serde(default)]
    potvrdit: bool,
    drzet_ms: Option<u64>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawKind {
    #[default]
    Stisk,
    Prepinac,
}

#[derive(Debug)]
pub struct Profile {
    pub name: String,
    /// Názvy procesů malými písmeny. Klávesy se posílají jen do nich.
    pub processes: Vec<String>,
    pub actions: Vec<Action>,
}

#[derive(Debug)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub keys_text: String,
    pub keys: Vec<Key>,
    pub hold_ms: u64,
    /// `Some(výchozí stav)` u přepínače, `None` u obyčejného stisku.
    pub toggle: Option<bool>,
    pub confirm: bool,
    pub phrases: Vec<Phrase>,
}

#[derive(Debug)]
pub struct Phrase {
    pub text: String,
    pub tokens: Vec<String>,
    pub intent: Intent,
}

impl Profile {
    /// Výrazy, které mají pomoct přepisu řeči: všechny fráze a k nim názvy
    /// s číslem nebo písmenem („senzor X“), které přepis nejčastěji zkomolí.
    pub fn vocabulary(&self) -> Vec<String> {
        let mut terms: Vec<String> = Vec::new();
        let mut add = |term: String| {
            if !terms
                .iter()
                .any(|t| t.to_lowercase() == term.to_lowercase())
            {
                terms.push(term);
            }
        };
        for phrase in self.actions.iter().flat_map(|a| &a.phrases) {
            let words: Vec<&str> = phrase.text.split_whitespace().collect();
            if let [.., noun, label] = words[..]
                && normalize(label).iter().all(|t| is_label(t))
            {
                add(format!("{noun} {label}"));
            }
            add(phrase.text.clone());
        }
        terms
    }

    /// Profil bez povelů, zastupuje soubor s chybou.
    pub(crate) fn empty() -> Self {
        Self {
            name: String::new(),
            processes: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| {
            crate::say!(
                "nejde přečíst profil {}",
                "the profile {} cannot be read",
                path.display()
            )
        })?;
        Self::parse(&text).with_context(|| {
            crate::say!(
                "chyba v profilu {}",
                "error in the profile {}",
                path.display()
            )
        })
    }

    pub fn parse(text: &str) -> Result<Self> {
        let raw: RawProfile = toml::from_str(text)?;
        ensure!(
            !raw.hra.procesy.is_empty(),
            crate::say!(
                "hra.procesy nesmí být prázdné",
                "hra.procesy must not be empty"
            )
        );
        ensure!(
            !raw.akce.is_empty(),
            crate::say!("profil nemá žádnou akci", "the profile has no action")
        );

        let mut actions: Vec<Action> = Vec::new();
        // Stejná fráze u dvou povelů by znamenala hádání, který se má provést.
        let mut seen: HashMap<Vec<String>, String> = HashMap::new();

        for a in raw.akce {
            ensure!(
                actions.iter().all(|b| b.id != a.id),
                crate::say!(
                    "akce „{}“ je tu dvakrát",
                    "the action “{}” is here twice",
                    a.id
                )
            );
            let keys = parse_chord(&a.klavesy).with_context(|| format!("akce „{}“", a.id))?;
            let is_toggle = a.typ == RawKind::Prepinac;
            if !is_toggle && !(a.zapnout.is_empty() && a.vypnout.is_empty()) {
                bail!(crate::say!(
                    "akce „{}“: zapnout/vypnout patří jen k typ = \"prepinac\"",
                    "the action “{}”: zapnout/vypnout belong only to typ = \"prepinac\"",
                    a.id
                ));
            }

            let mut phrases = Vec::new();
            for (list, intent) in [
                (a.fraze, Intent::Press),
                (a.zapnout, Intent::On),
                (a.vypnout, Intent::Off),
            ] {
                for text in list {
                    let tokens = normalize(&text);
                    ensure!(
                        !tokens.is_empty(),
                        crate::say!(
                            "akce „{}“: prázdná fráze „{text}“",
                            "the action “{}”: empty phrase “{text}”",
                            a.id
                        )
                    );
                    if let Some(other) = seen.insert(tokens.clone(), a.id.clone()) {
                        bail!(crate::say!(
                            "fráze „{text}“ je u akce „{}“ i „{other}“",
                            "the phrase “{text}” belongs to both action “{}” and “{other}”",
                            a.id
                        ));
                    }
                    phrases.push(Phrase {
                        text,
                        tokens,
                        intent,
                    });
                }
            }
            ensure!(
                !phrases.is_empty(),
                crate::say!(
                    "akce „{}“ nemá žádnou frázi",
                    "the action “{}” has no phrase",
                    a.id
                )
            );

            actions.push(Action {
                label: a.popis.unwrap_or_else(|| a.id.clone()),
                id: a.id,
                keys_text: a.klavesy,
                keys,
                hold_ms: a.drzet_ms.unwrap_or(raw.hra.drzet_ms),
                toggle: is_toggle.then_some(a.zapnuto_na_zacatku),
                confirm: a.potvrdit,
                phrases,
            });
        }

        Ok(Self {
            name: raw.hra.nazev,
            processes: raw.hra.procesy.iter().map(|p| p.to_lowercase()).collect(),
            actions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_actions(actions: &str) -> Result<Profile> {
        Profile::parse(&format!("[hra]\nnazev='T'\nprocesy=['T.exe']\n{actions}"))
    }

    #[test]
    fn bundled_profiles_are_valid() {
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/profily")).unwrap() {
            Profile::load(&entry.unwrap().path()).unwrap();
        }
    }

    #[test]
    fn vocabulary_has_phrases_and_labelled_names() {
        let p = with_actions(
            "[[akce]]\nid='a'\nklavesy='A'\nfraze=['zapni senzor X', 'přepni senzor X', 'mapa']",
        )
        .unwrap();
        assert_eq!(
            p.vocabulary(),
            ["senzor X", "zapni senzor X", "přepni senzor X", "mapa"]
        );
    }

    #[test]
    fn rejects_ambiguous_or_broken_profiles() {
        let a = "[[akce]]\nid='a'\nklavesy='A'\nfraze=['světla']\n";
        assert!(with_actions(a).is_ok());
        // liší se jen diakritikou a velikostí, takže by šlo o stejný povel
        assert!(
            with_actions(&format!(
                "{a}[[akce]]\nid='b'\nklavesy='B'\nfraze=['Svetla']"
            ))
            .is_err()
        );
        assert!(with_actions("[[akce]]\nid='a'\nklavesy='A'\nzapnout=['x']").is_err());
        assert!(with_actions("[[akce]]\nid='a'\nklavesy='Blb'\nfraze=['x']").is_err());
        assert!(with_actions("[[akce]]\nid='a'\nklavesy='A'\nfraze=[]").is_err());
        assert!(with_actions("[[akce]]\nid='a'\nklavesy='A'\nfraze=['x']\nprekl=1").is_err());
    }
}
