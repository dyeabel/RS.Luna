//! Změny souborů uživatele: co se smí, na co se Luna ptá a provedení toho, k čemu dostala souhlas.

use std::{fs, path::Path};

use super::*;
use crate::{
    agenda,
    files::{self, File, Trouble},
};

fn told(trouble: Trouble) -> anyhow::Error {
    Told(trouble.to_string()).into()
}

pub(super) fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Leží na nové cestě jiný soubor, nebo tentýž pod stejným jménem?
fn is_taken(from: &Path, to: &Path) -> bool {
    // Jen jiná velikost písmen vede na tentýž soubor, a ta se změnit smí.
    fs::canonicalize(to).is_ok_and(|there| {
        !fs::canonicalize(from).is_ok_and(|here| here == there)
            || from.file_name() == to.file_name()
    })
}

impl FileAsk {
    fn file(&self) -> &Wanted {
        match self {
            Self::Open { file }
            | Self::Rename { file, .. }
            | Self::Move { file, .. }
            | Self::Recycle { file } => file,
        }
    }

    pub(super) fn file_mut(&mut self) -> &mut Wanted {
        match self {
            Self::Open { file }
            | Self::Rename { file, .. }
            | Self::Move { file, .. }
            | Self::Recycle { file } => file,
        }
    }

    /// Soubor do záznamu. Celá cesta tam nepatří.
    pub(super) fn note(&self) -> String {
        match self.file() {
            Wanted::Said(name) => format!("soubor {name}"),
            Wanted::Found { path, place } => {
                format!("{} ze složky {place}", name_of(Path::new(path)))
            }
        }
    }
}

impl Tools {
    fn places(&self) -> Vec<files::Place> {
        let extra = self.db.store().get().dokumenty_slozka;
        self.device.user_places(&extra)
    }

    /// Dokumenty ve složkách uživatele, naposledy změněný první.
    pub(super) fn user_files(&self) -> Result<Vec<File>, Trouble> {
        files::all(&self.places())
    }

    /// Co se se souborem stane a jak se na to zeptat. Chyba je věta, proč to nejde.
    pub(super) fn plan_file(&self, ask: &FileAsk) -> Result<(FilePlan, Rule), String> {
        let (path, place) = match ask.file() {
            Wanted::Found { path, place } => (path, place),
            Wanted::Said(name) => {
                // Když se složky nedaly projít celé, ví to už [`Tools::resolve`].
                let before = self.file_plan.lock().unwrap().take();
                return Err(match before {
                    Some((asked, Err(told))) if asked == *ask => told,
                    _ => format!("Soubor {name} ve vašich složkách nevidím."),
                });
            }
        };
        let places = self.places();
        let from = files::check(&places, Path::new(path)).map_err(|t| t.to_string())?;
        let file = name_of(&from);
        let (to, title) = match ask {
            FileAsk::Rename { name, .. } => {
                let to = files::renamed_path(&from, name);
                let title = name_of(&to);
                (Some(to), title)
            }
            FileAsk::Move { to, .. } => {
                let folder = files::target(&places, to)
                    .ok_or_else(|| format!("Složku {} nevidím.", agenda::capital(to)))?;
                (Some(folder.path.join(&file)), folder.title)
            }
            FileAsk::Open { .. } | FileAsk::Recycle { .. } => (None, String::new()),
        };
        if to.as_ref().is_some_and(|to| is_taken(&from, to)) {
            return Err(Trouble::Exists.to_string());
        }
        let rule = policy::judge_file(ask, &file, place, &title);
        Ok((FilePlan { from, to }, rule))
    }

    /// Provede přesně to, na co se [`Tools::weigh`] zeptal, a jen jednou.
    pub(super) fn change_file(&self, ask: &FileAsk) -> Result<String> {
        let plan = self.file_plan.lock().unwrap().take();
        let Some((_, plan)) = plan.filter(|(asked, _)| asked == ask) else {
            bail!(Told(
                "Na tenhle soubor jsem se nezeptala, nechala jsem ho být.".into()
            ));
        };
        let FilePlan { from, to } = plan.map_err(Told)?;
        let places = self.places();
        let (step, said) = match (ask, &to) {
            (FileAsk::Rename { .. }, Some(to)) => {
                let name = name_of(to);
                let moved = files::rename(&places, &from, &name).map_err(told)?;
                let said = format!("Přejmenovala jsem {} na {name}.", ask.note());
                (Step::Moved(moved), said)
            }
            (FileAsk::Move { to: said, .. }, Some(to)) => {
                let folder = to.parent().context("chybí složka")?;
                let moved = files::move_to(&places, &from, folder).map_err(told)?;
                let title = files::target(&places, said).map_or(said.clone(), |p| p.title);
                let said = format!("Přesunula jsem {} do složky {title}.", ask.note());
                (Step::Moved(moved), said)
            }
            _ => {
                let gone = self.device.recycle(&places, &from).map_err(told)?;
                let said = format!("Dala jsem {} do koše.", ask.note());
                (Step::Recycled(gone), said)
            }
        };
        self.undo.push(step);
        Ok(said)
    }

    /// Otevře dokument, který podle podobného názvu našla [`Tools::resolve`].
    pub(super) fn open_found(&self, file: &Wanted) -> Result<String> {
        let path = match file {
            Wanted::Found { path, .. } => Path::new(path),
            Wanted::Said(name) => return self.perform(&Action::OpenFile(name.clone())),
        };
        let path = files::check(&self.places(), path).map_err(told)?;
        self.device.open_place(&path.to_string_lossy())?;
        Ok(format!("Otevírám {}.", name_of(&path)))
    }

    /// Jak dopadlo vrácení souboru. Otevřený soubor a obsazené místo uživatel uvolní
    /// a řekne si znovu, krok proto zůstane v `again`.
    pub(super) fn file_back(
        &self,
        done: Result<(), Trouble>,
        step: Step,
        again: &mut Vec<Step>,
    ) -> Result<String> {
        if matches!(done, Err(Trouble::Busy | Trouble::Exists)) {
            again.push(step);
        }
        done.map_err(told)?;
        Ok("Soubor je zpátky.".into())
    }
}
