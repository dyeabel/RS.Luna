//! Úkoly: co je potřeba udělat, případně do kdy.

use std::sync::Mutex;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    matcher::{normalize, word_similarity},
    undo::Change,
};

const TABLE: &str = "ukoly";
const MAX: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub text: String,
    /// Den, kdy se zapsal, v sekundách místního času.
    od: i64,
}

pub struct Tasks {
    db: Db,
    list: Mutex<Vec<Task>>,
}

impl Tasks {
    pub fn open(db: Db) -> Result<Self> {
        Ok(Self {
            list: Mutex::new(db.load(TABLE)?),
            db,
        })
    }

    pub fn add(&self, text: &str) -> Result<String> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = text.trim_end_matches(['.', '!']).to_string();
        ensure!(!text.is_empty(), "úkol je prázdný");
        ensure!(text.chars().count() <= 300, "úkol je příliš dlouhý");
        let mut list = self.list.lock().unwrap();
        ensure!(list.len() < MAX, "úkolů je už příliš mnoho");
        if list.iter().any(|t| normalize(&t.text) == normalize(&text)) {
            return Ok(format!("Úkol „{text}“ už máte."));
        }
        let mut next = list.clone();
        next.push(Task {
            text: text.clone(),
            od: Now::local().stamp(),
        });
        self.db.save(TABLE, &next)?;
        *list = next;
        Ok(format!("Přidávám úkol: {text}."))
    }

    pub fn all(&self) -> Vec<Task> {
        self.list.lock().unwrap().clone()
    }

    /// Vrátí dřívější změnu.
    pub fn put_back(&self, change: &Change<Task>) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        let mut next = change.undone(&list);
        next.sort_by_key(|t| t.od);
        self.db.save(TABLE, &next)?;
        *list = next;
        Ok(())
    }

    pub fn count(&self) -> usize {
        self.list.lock().unwrap().len()
    }

    pub fn spoken(&self) -> String {
        let list = self.list.lock().unwrap();
        if list.is_empty() {
            return "Žádné úkoly nemáte.".into();
        }
        let texts: Vec<_> = list.iter().take(6).map(|t| t.text.as_str()).collect();
        let more = match list.len().saturating_sub(6) {
            0 => String::new(),
            n => format!(" A ještě další: {n}."),
        };
        format!("Úkoly: {}.{more}", texts.join("; "))
    }

    /// Odškrtne úkol podle slov z jeho textu.
    pub fn done(&self, query: &str) -> Result<String> {
        let mut list = self.list.lock().unwrap();
        if list.is_empty() {
            return Ok("Žádné úkoly nemáte.".into());
        }
        let wanted = normalize(query);
        let hits: Vec<usize> = (0..list.len())
            .filter(|i| {
                let text = normalize(&list[*i].text);
                wanted.iter().all(|w| {
                    text.iter().any(|t| {
                        word_similarity(w, t) > 0.0
                            || (w.len() >= 4 && t.len() >= 4 && w.get(..4) == t.get(..4))
                    })
                })
            })
            .collect();
        match hits.as_slice() {
            [] => Ok(format!("Úkol „{query}“ nemám.")),
            [one] => {
                let mut next = list.clone();
                let gone = next.remove(*one);
                self.db.save(TABLE, &next)?;
                *list = next;
                Ok(match list.len() {
                    0 => format!("Hotovo: {}. Tím je seznam prázdný.", gone.text),
                    n => format!("Hotovo: {}. Zbývá {n}.", gone.text),
                })
            }
            many => {
                let texts: Vec<_> = many
                    .iter()
                    .take(4)
                    .map(|i| list[*i].text.as_str())
                    .collect();
                Ok(format!("Je jich víc, řekněte který: {}.", texts.join("; ")))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn tasks_are_added_once_and_ticked_off() {
        let db = Db::in_memory(Store::in_memory());
        let tasks = Tasks::open(db.clone()).unwrap();
        assert!(
            tasks
                .add("Zavolat účetní.")
                .unwrap()
                .contains("Zavolat účetní")
        );
        assert!(tasks.add("zavolat účetní").unwrap().contains("už máte"));
        tasks.add("Zavolat do servisu").unwrap();
        assert!(tasks.done("zavolat").unwrap().contains("víc"));
        assert!(tasks.done("účetní").unwrap().contains("Zbývá 1"));
        assert!(tasks.done("auto").unwrap().contains("nemám"));
        // Přežije restart.
        assert!(Tasks::open(db).unwrap().spoken().contains("servisu"));
    }
}
