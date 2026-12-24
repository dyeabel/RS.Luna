//! Denní záloha paměti: zašifrovaná databáze, klíč, nastavení a poznámky.
//!
//! Klíč v záloze odemkne jen stejný účet Windows, jinde pomůže záchranný klíč.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};

use crate::{
    clock::Now,
    db::{self, Db},
    vault::{self, Key},
};

const DATABASE: &str = "jarvis.db";
/// Soubory vedle databáze, které se zálohují s ní. Spárování telefonu se obnoví novým kódem.
const OTHERS: [&str; 3] = [vault::FILE, "nastaveni.toml", "poznamky.txt"];
const PREFIX: &str = "jarvis-";
/// Odpojený disk se zkusí znovu za hodinu.
const RETRY: Duration = Duration::from_secs(60 * 60);

pub struct Backup {
    db: Db,
    state: Mutex<State>,
    /// Dvě zálohy najednou by si psaly do stejné složky.
    working: Mutex<()>,
}

#[derive(Default)]
struct State {
    tried: Option<Instant>,
    problem: Option<String>,
}

impl Backup {
    pub fn new(db: Db) -> Self {
        Self {
            db,
            state: Mutex::default(),
            working: Mutex::default(),
        }
    }

    fn data(&self) -> Option<PathBuf> {
        Some(self.db.store().path()?.parent()?.to_path_buf())
    }

    pub fn folder(&self) -> Option<PathBuf> {
        folder(&self.data()?, &self.db.store().get().zaloha_slozka)
    }

    /// Je čas na dnešní zálohu?
    pub fn is_due(&self, now: Now) -> bool {
        if self.db.store().get().zaloh == 0 || self.db.key().is_none() {
            return false;
        }
        let mut state = self.state.lock().unwrap();
        if state.tried.is_some_and(|at| at.elapsed() < RETRY) {
            return false;
        }
        state.tried = Some(Instant::now());
        drop(state);
        self.folder()
            .is_some_and(|f| all(&f).last().is_none_or(|(day, _)| *day != name(now)))
    }

    /// Zálohuje a smaže nejstarší zálohy nad povolený počet.
    pub fn make(&self, now: Now) -> Result<()> {
        let done = self.write(now);
        self.state.lock().unwrap().problem = done.as_ref().err().map(|e| format!("{e:#}"));
        done
    }

    fn write(&self, now: Now) -> Result<()> {
        let _working = self.working.lock().unwrap();
        let (data, folder) = self
            .data()
            .zip(self.folder())
            .context("není co zálohovat, data nejsou na disku")?;
        std::fs::create_dir_all(&folder)
            .with_context(|| format!("složka záloh {}", folder.display()))?;
        let new = folder.join("rozdelana");
        if new.exists() {
            remove(&new)?;
        }
        std::fs::create_dir(&new)?;
        self.db.copy_to(&new.join(DATABASE))?;
        for file in OTHERS {
            if data.join(file).exists() {
                std::fs::copy(data.join(file), new.join(file))
                    .with_context(|| format!("záloha {file}"))?;
            }
        }
        let done = folder.join(name(now));
        if done.exists() {
            remove(&done)?;
        }
        std::fs::rename(&new, &done)?;
        let keep = usize::from(self.db.store().get().zaloh.max(1));
        let kept = all(&folder);
        for (_, old) in &kept[..kept.len().saturating_sub(keep)] {
            remove(old)?;
        }
        Ok(())
    }

    /// Po smazání záznamu nesmí smazané věty zůstat ve starých zálohách.
    pub fn start_over(&self, now: Now) -> Result<()> {
        let Some(folder) = self.folder() else {
            return Ok(());
        };
        let old = all(&folder);
        if old.is_empty() {
            return Ok(());
        }
        self.make(now)?;
        let _working = self.working.lock().unwrap();
        for (day, dir) in old {
            if day != name(now) {
                remove(&dir)?;
            }
        }
        Ok(())
    }

    /// Stav pro okno: den poslední zálohy, nebo proč se nepovedla.
    pub fn status(&self) -> Result<String, String> {
        if let Some(problem) = &self.state.lock().unwrap().problem {
            return Err(problem.clone());
        }
        let kept = self.folder().map(|f| all(&f)).unwrap_or_default();
        Ok(match kept.last() {
            Some((day, _)) => {
                format!("Poslední {}, celkem {}.", spoken(day), kept.len())
            }
            None => "Zatím žádná.".into(),
        })
    }

    pub fn rescue_key(&self) -> Option<String> {
        self.db.key().map(Key::rescue)
    }
}

pub fn folder(data: &Path, set: &str) -> Option<PathBuf> {
    Some(match set.trim() {
        "" => data.join("zalohy"),
        set => PathBuf::from(set),
    })
}

fn name(now: Now) -> String {
    format!("{PREFIX}{:04}-{:02}-{:02}", now.year, now.month, now.day)
}

/// „jarvis-2026-12-24“ → „24. 12. 2026“
fn spoken(name: &str) -> String {
    let parts: Vec<u32> = name[PREFIX.len()..]
        .split('-')
        .filter_map(|p| p.parse().ok())
        .collect();
    match parts[..] {
        [year, month, day] => format!("{day}. {month}. {year}"),
        _ => name.into(),
    }
}

/// Hotové zálohy od nejstarší. Cizí soubory ve složce nechává být.
pub fn all(folder: &Path) -> Vec<(String, PathBuf)> {
    let is_ours = |name: &str| {
        name.strip_prefix(PREFIX).is_some_and(|day| {
            day.len() == 10
                && day.char_indices().all(|(i, c)| match i {
                    4 | 7 => c == '-',
                    _ => c.is_ascii_digit(),
                })
        })
    };
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .filter(|(name, path)| is_ours(name) && path.join(DATABASE).is_file())
        .collect();
    found.sort();
    found
}

/// Smaže zálohu. Jen soubory, které do ní patří, cizí v ní nechá.
fn remove(dir: &Path) -> Result<()> {
    for file in std::iter::once(DATABASE).chain(OTHERS) {
        match std::fs::remove_file(dir.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("stará záloha {}", dir.display()));
            }
            _ => {}
        }
    }
    std::fs::remove_dir(dir).with_context(|| format!("stará záloha {}", dir.display()))
}

/// Vrátí databázi ze zálohy. Dosavadní soubory nesmaže, odloží je do složky, kterou vrátí.
/// `ask` se zeptá na záchranný klíč, když ten v záloze patří jinému účtu Windows.
pub fn restore(
    data: &Path,
    from: &Path,
    now: Now,
    ask: impl FnOnce() -> Result<String>,
) -> Result<PathBuf> {
    let copy = from.join(DATABASE);
    ensure!(copy.is_file(), "v {} záloha není", from.display());
    let key = match Key::load(&from.join(vault::FILE)) {
        Ok(Some(key)) => key,
        _ => Key::parse(&ask()?)?,
    };
    db::check(&copy, &key)?;
    let aside = data.join(format!("pred-obnovou-{}", now.stamp()));
    std::fs::create_dir_all(&aside)?;
    for file in [DATABASE, "jarvis.db-wal", "jarvis.db-shm", vault::FILE] {
        if data.join(file).exists() {
            std::fs::rename(data.join(file), aside.join(file))
                .with_context(|| format!("{file} používá jiný program, ukončete Jarvise"))?;
        }
    }
    std::fs::copy(&copy, data.join(DATABASE))?;
    key.save(&data.join(vault::FILE))?;
    // Nastavení a poznámky se vrátí, jen když chybí. Jinak bývají novější než záloha.
    for file in OTHERS {
        if from.join(file).exists() && !data.join(file).exists() {
            std::fs::copy(from.join(file), data.join(file))?;
        }
    }
    Ok(aside)
}

/// Uloží záchranný klíč k databázi, jejíž klíč patří jinému účtu Windows.
pub fn replace_key(data: &Path, typed: &str) -> Result<()> {
    let key = Key::parse(typed)?;
    let database = data.join(DATABASE);
    if !database.exists() {
        bail!("databáze {} neexistuje", database.display());
    }
    db::unlock(&database, &key).context("tento klíč k databázi nepatří")?;
    key.save(&data.join(vault::FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::DAY, settings::Store};

    #[test]
    fn backups_rotate_and_bring_the_memory_back() {
        let data = std::env::temp_dir().join(format!("jarvis-zaloha-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let store = Store::open(&data.join("nastaveni.toml")).unwrap();
        store.change(|s| s.zaloh = 2).unwrap();
        let open = || Db::open(&data.join(DATABASE), store.clone()).unwrap();
        let backup = Backup::new(open());
        let today = Now::local();
        let day = |n: i64| Now::from_stamp(today.stamp() + n * DAY);
        assert!(backup.is_due(today));
        assert!(!backup.is_due(today), "další pokus až za hodinu");
        backup.db.save("seznam", &["důležité"]).unwrap();
        for n in 0..3 {
            backup.make(day(n)).unwrap();
        }
        // Dnešní podruhé: přepíše se, nepřibude.
        backup.make(day(2)).unwrap();
        let folder = data.join("zalohy");
        std::fs::create_dir(folder.join("moje")).unwrap();
        let kept = all(&folder);
        assert_eq!(
            kept.iter().map(|(d, _)| d.clone()).collect::<Vec<_>>(),
            [name(day(1)), name(day(2))]
        );
        assert!(backup.status().unwrap().contains("celkem 2"));

        // Co uživatel smazal, nezůstane ani ve starší záloze.
        backup.start_over(day(2)).unwrap();
        assert_eq!(all(&folder).len(), 1);
        assert!(folder.join("moje").exists());

        let rescue = backup.rescue_key().unwrap();
        drop(backup);
        std::fs::write(
            data.join(DATABASE),
            "poškozená databáze, ze které nic nepřečtu",
        )
        .unwrap();
        assert!(Db::open(&data.join(DATABASE), store.clone()).is_err());
        // Klíč v záloze patří jinému účtu, uživatel opíše záchranný.
        std::fs::write(kept[1].1.join(vault::FILE), "cizí").unwrap();
        assert!(restore(&data, &kept[1].1, today, || Ok("12".into())).is_err());
        let aside = restore(&data, &kept[1].1, today, || Ok(rescue.clone())).unwrap();
        assert!(aside.join(DATABASE).exists());
        assert_eq!(open().load::<String>("seznam").unwrap(), ["důležité"]);

        std::fs::write(data.join(vault::FILE), "cizí").unwrap();
        assert!(replace_key(&data, &Key::random().unwrap().rescue()).is_err());
        replace_key(&data, &rescue).unwrap();
        assert_eq!(open().load::<String>("seznam").unwrap(), ["důležité"]);
        std::fs::remove_dir_all(data).unwrap();
    }
}
