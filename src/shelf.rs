//! Seznam, který je v paměti i v databázi. Společný základ úkolů, návyků, projektů a měření času.

use std::sync::Mutex;

use anyhow::Result;
use serde::{Serialize, de::DeserializeOwned};

use crate::{db::Db, undo::Change};

/// Číslo nové položky: čas zápisu, ale nikdy stejné jako u jiné.
pub fn new_id(now: i64, used: impl Iterator<Item = i64>) -> i64 {
    used.max().map_or(now, |last| now.max(last + 1))
}

pub struct Shelf<T> {
    db: Db,
    name: &'static str,
    list: Mutex<Vec<T>>,
}

impl<T: Clone + PartialEq + Serialize + DeserializeOwned> Shelf<T> {
    pub fn open(db: Db, name: &'static str) -> Result<Self> {
        Ok(Self {
            list: Mutex::new(db.load(name)?),
            db,
            name,
        })
    }

    pub fn all(&self) -> Vec<T> {
        self.list.lock().unwrap().clone()
    }

    pub fn count(&self) -> usize {
        self.list.lock().unwrap().len()
    }

    /// Upraví seznam. Platí to, až když se uloží.
    pub fn change<R>(&self, work: impl FnOnce(&mut Vec<T>) -> Result<R>) -> Result<R> {
        let mut list = self.list.lock().unwrap();
        let mut next = list.clone();
        let done = work(&mut next)?;
        if next != *list {
            self.db.save(self.name, &next)?;
            *list = next;
        }
        Ok(done)
    }

    pub fn put_back(&self, change: &Change<T>) -> Result<()> {
        self.change(|list| {
            *list = change.undone(list);
            Ok(())
        })
    }
}
