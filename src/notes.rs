//! Poznámky: jeden řádek s datem na poznámku v obyčejném textovém souboru.

use std::{fs, io::Write, path::PathBuf};

use anyhow::{Context, Result, ensure};

use crate::{clock::Now, reply::Text, say, undo::Change};

const NOTES: Text = Text("poznámky", "notes");

pub struct Notes(PathBuf);

impl Notes {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn add(&self, text: &str) -> Result<()> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(
            !text.is_empty(),
            say!("poznámka je prázdná", "the note is empty")
        );
        ensure!(
            text.chars().count() <= 1000,
            say!("poznámka je příliš dlouhá", "the note is too long")
        );
        if let Some(dir) = self.0.parent() {
            fs::create_dir_all(dir)?;
        }
        let now = Now::local();
        let mut file = fs::File::options()
            .create(true)
            .append(true)
            .open(&self.0)
            .context(NOTES.now())?;
        writeln!(
            file,
            "{}-{:02}-{:02} {}\t{text}",
            now.year,
            now.month,
            now.day,
            now.time()
        )?;
        Ok(())
    }

    /// Smaže poslední poznámku, pokud je to pořád tahle.
    pub fn drop_last(&self, text: &str) -> Result<bool> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let all = fs::read_to_string(&self.0).context(NOTES.now())?;
        let kept = all.trim_end();
        let start = kept.rfind('\n').map_or(0, |at| at + 1);
        let is_same = kept[start..]
            .split_once('\t')
            .is_some_and(|(_, t)| t == text);
        if is_same {
            fs::write(&self.0, &all[..start]).context(NOTES.now())?;
        }
        Ok(is_same)
    }

    /// Smaže řádek, který je přesně tenhle.
    pub fn remove(&self, line: &str) -> Result<()> {
        let mut lines = self.last(usize::MAX)?;
        let at = lines.iter().position(|l| l == line);
        let gone = Text(
            "poznámka už v souboru není",
            "the note is no longer in the file",
        );
        lines.remove(at.context(gone.now())?);
        self.write(&lines)
    }

    pub fn put_back(&self, change: &Change<String>) -> Result<()> {
        self.write(&change.undone(&self.last(usize::MAX)?))
    }

    /// Přepíše soubor celý, přes dočasný, ať se při chybě neztratí.
    fn write(&self, lines: &[String]) -> Result<()> {
        let all: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let new = self.0.with_extension("tmp");
        fs::write(&new, all).context(NOTES.now())?;
        fs::rename(&new, &self.0).context(NOTES.now())
    }

    /// Posledních několik řádků, nejnovější na konci.
    pub fn last(&self, count: usize) -> Result<Vec<String>> {
        let text = match fs::read_to_string(&self.0) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).context(NOTES.now()),
        };
        let lines: Vec<_> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        Ok(lines[lines.len().saturating_sub(count)..]
            .iter()
            .map(|l| (*l).to_string())
            .collect())
    }

    /// Poslední tři poznámky k přečtení nahlas.
    pub fn spoken(&self) -> Result<String> {
        let notes = self.last(3)?;
        if notes.is_empty() {
            return Ok(say!("Žádné poznámky nemáte.", "You have no notes."));
        }
        let texts: Vec<_> = notes
            .iter()
            .map(|n| n.split_once('\t').map_or(n.as_str(), |(_, t)| t))
            .collect();
        let texts = texts.join("; ");
        Ok(say!(
            "Poslední poznámky: {texts}.",
            "Latest notes: {texts}."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_appended() {
        let dir = std::env::temp_dir().join(format!("luna-poznamky-{}", std::process::id()));
        let notes = Notes::new(dir.join("poznamky.txt"));
        assert!(notes.spoken().unwrap().contains("Žádné"));
        for text in ["jedna", "dva\ntři", "čtyři", "pět"] {
            notes.add(text).unwrap();
        }
        assert!(notes.add(" ").is_err());
        assert_eq!(notes.last(10).unwrap().len(), 4);
        assert_eq!(
            notes.spoken().unwrap(),
            "Poslední poznámky: dva tři; čtyři; pět."
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
