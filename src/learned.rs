//! Věty, které musel rozluštit Claude. Příště je program vyřídí sám.
//!
//! Ukládá se, které nástroje Claude zavolal, takže to platí pro všechny opakovatelné akce.
//! Naučená akce pořád prochází pravidly v [`crate::policy`].

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{db::Db, local::command_words, tools::Action};

const TABLE: &str = "naucene";
const MAX: usize = 300;
/// Jak dlouho „to jsem nechtěl“ patří k naposledy naučené nebo použité větě.
const REGRET: Duration = Duration::from_secs(2 * 60);

#[derive(Clone, Serialize, Deserialize)]
struct Lesson {
    veta: String,
    /// Název nástroje a jeho vstup.
    volani: Vec<(String, Value)>,
}

pub struct Learned {
    db: Db,
    list: Mutex<Vec<Lesson>>,
    last: Mutex<Option<(String, Instant)>>,
}

impl Learned {
    pub fn open(db: Db) -> Result<Self> {
        Ok(Self {
            list: Mutex::new(db.load(TABLE)?),
            db,
            last: Mutex::default(),
        })
    }

    /// Zapamatuje si větu, pokud dává smysl i sama a její akce jde kdykoli zopakovat.
    pub fn learn(&self, text: &str, calls: Vec<(String, Value)>) -> Result<bool> {
        let words = command_words(text);
        let repeatable = !calls.is_empty()
            && calls.iter().all(|(name, input)| {
                Action::from_call(name, input).is_ok_and(|a| a.is_repeatable())
            });
        if !repeatable || !(2..=12).contains(&words.len()) || refers_back(text) {
            return Ok(false);
        }
        let veta = words.join(" ");
        let mut list = self.list.lock().unwrap();
        list.retain(|l| l.veta != veta);
        if list.len() >= MAX {
            list.remove(0);
        }
        list.push(Lesson {
            veta: veta.clone(),
            volani: calls,
        });
        self.db.save(TABLE, &list)?;
        *self.last.lock().unwrap() = Some((veta, Instant::now()));
        Ok(true)
    }

    /// Akce pro naučenou větu.
    pub fn find(&self, text: &str) -> Option<Vec<Action>> {
        let veta = command_words(text).join(" ");
        let list = self.list.lock().unwrap();
        let lesson = list.iter().find(|l| l.veta == veta)?;
        let actions = lesson
            .volani
            .iter()
            .map(|(name, input)| Action::from_call(name, input).ok())
            .collect();
        *self.last.lock().unwrap() = Some((veta, Instant::now()));
        actions
    }

    /// „To jsem nechtěl“: zapomene naposledy použitou větu.
    pub fn forget_last(&self) -> Result<bool> {
        let Some((veta, at)) = self.last.lock().unwrap().take() else {
            return Ok(false);
        };
        let mut list = self.list.lock().unwrap();
        let before = list.len();
        if at.elapsed() < REGRET {
            list.retain(|l| l.veta != veta);
            self.db.save(TABLE, &list)?;
        }
        Ok(list.len() < before)
    }

    pub fn clear(&self) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        self.db.save::<Lesson>(TABLE, &[])?;
        list.clear();
        Ok(())
    }
}

/// Odkazuje věta na něco, co zaznělo předtím? Bez toho by nedávala smysl.
pub fn refers_back(text: &str) -> bool {
    crate::matcher::normalize(text).iter().any(|w| {
        [
            "ho", "ji", "jej", "jim", "to", "toho", "tomu", "tim", "tam", "tu", "ten", "ta",
            "tohle", "tuhle", "tenhle", "tamto", "znovu", "opet", "jeste", "taki", "zase",
            "stejne", "druhi", "druhou", "dalsi", "vic",
        ]
        .contains(&w.as_str())
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::settings::Store;

    #[test]
    fn repeatable_sentences_are_learned_and_can_be_forgotten() {
        let db = Db::in_memory(Store::in_memory());
        let learned = Learned::open(db.clone()).unwrap();
        let open = |n: &str| vec![("open_app".to_string(), json!({ "name": n }))];
        assert!(
            learned
                .learn("Nahoď mi komunikátor.", open("Discord"))
                .unwrap()
        );
        // Odkaz na předchozí větu ani jednorázová akce se nenaučí.
        assert!(!learned.learn("Nahoď ho.", open("Discord")).unwrap());
        let timer = vec![("set_timer".to_string(), json!({"seconds": 60, "label": ""}))];
        assert!(!learned.learn("Odpočítej mi čaj.", timer).unwrap());

        let learned = Learned::open(db.clone()).unwrap();
        let expected = Some(vec![Action::OpenApp("Discord".into())]);
        assert_eq!(
            learned.find("Jarvisi, nahoď mi prosím komunikátor"),
            expected
        );
        assert_eq!(learned.find("nahoď prohlížeč"), None);
        assert!(learned.forget_last().unwrap());
        assert!(!learned.forget_last().unwrap());
        assert_eq!(Learned::open(db).unwrap().find("nahoď komunikátor"), None);
    }
}
