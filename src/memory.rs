//! Trvalá paměť: jeden fakt na řádek v obyčejném textovém souboru.

use std::{fs, path::PathBuf, sync::Mutex};

use anyhow::{Context, Result, ensure};

const MAX_FACTS: usize = 200;
const MAX_LENGTH: usize = 300;

pub struct Memory {
    path: PathBuf,
    facts: Mutex<Vec<String>>,
}

impl Memory {
    pub fn open(path: PathBuf) -> Result<Self> {
        let facts = match fs::read_to_string(&path) {
            Ok(text) => text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(Into::into)
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).with_context(|| format!("paměť {}", path.display())),
        };
        Ok(Self {
            path,
            facts: Mutex::new(facts),
        })
    }

    pub fn facts(&self) -> Vec<String> {
        self.facts.lock().unwrap().clone()
    }

    pub fn remember(&self, fact: &str) -> Result<()> {
        // Nový řádek by z jednoho faktu udělal dva.
        let fact = fact.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!fact.is_empty(), "není co si pamatovat");
        ensure!(
            fact.chars().count() <= MAX_LENGTH,
            "příliš dlouhé, nejvýš {MAX_LENGTH} znaků"
        );
        let mut facts = self.facts.lock().unwrap();
        if facts.contains(&fact) {
            return Ok(());
        }
        ensure!(facts.len() < MAX_FACTS, "paměť je plná");
        let mut next = facts.clone();
        next.push(fact);
        self.save(&next)?;
        *facts = next;
        Ok(())
    }

    /// Smaže fakt podle přesného znění.
    pub fn forget(&self, fact: &str) -> Result<()> {
        let mut facts = self.facts.lock().unwrap();
        let next: Vec<_> = facts
            .iter()
            .filter(|f| f.as_str() != fact.trim())
            .cloned()
            .collect();
        ensure!(next.len() < facts.len(), "takový fakt v paměti není");
        self.save(&next)?;
        *facts = next;
        Ok(())
    }

    /// Zápis přes dočasný soubor, aby pád uprostřed paměť nepoškodil.
    fn save(&self, facts: &[String]) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, facts.join("\n") + "\n")?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_restart() {
        let dir = std::env::temp_dir().join(format!("jarvis-pamet-{}", std::process::id()));
        let path = dir.join("pamet.txt");
        let m = Memory::open(path.clone()).unwrap();
        m.remember("Kávu piju\n bez cukru").unwrap();
        m.remember("Kávu piju bez cukru").unwrap();
        m.remember("Pes se jmenuje Rex").unwrap();
        assert!(m.remember("  ").is_err());

        let m = Memory::open(path).unwrap();
        assert_eq!(m.facts(), ["Kávu piju bez cukru", "Pes se jmenuje Rex"]);
        m.forget("Pes se jmenuje Rex").unwrap();
        assert!(m.forget("Pes se jmenuje Rex").is_err());
        assert_eq!(m.facts().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
