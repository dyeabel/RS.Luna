//! Změny souborů uživatele: co se smí, na co se Luna ptá a provedení toho, k čemu dostala souhlas.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
};

use super::*;
use crate::{
    agenda,
    files::{self, File, Trouble},
    matcher::normalize,
    places, tasks,
};

/// Kolik posledních čísel souborů se pamatuje.
const MOST_NUMBERED: usize = 200;
/// Větší soubor se nečte.
const LARGEST_READ: u64 = 32 * 1024 * 1024;

#[derive(Default)]
pub(super) struct NumberedFiles {
    /// Poslední vydané číslo, žádné se nepoužije podruhé.
    last: usize,
    files: VecDeque<(usize, NumberedFile)>,
}

struct NumberedFile {
    path: PathBuf,
    place: String,
    binned: bool,
}

/// Složka souboru k přečtení, jako u [`files::all`].
fn place_of(places: &[files::Place], path: &Path) -> Option<String> {
    let folder = fs::canonicalize(path.parent()?).ok()?;
    places.iter().find_map(|place| {
        let inside = folder.strip_prefix(fs::canonicalize(&place.path).ok()?);
        let below = inside
            .ok()?
            .iter()
            .map(|p| p.to_string_lossy().into_owned());
        let names: Vec<String> = [place.title.clone()].into_iter().chain(below).collect();
        Some(names.join(", "))
    })
}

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
            Wanted::Said(name) => say!("soubor {name}", "the file {name}"),
            Wanted::Found { path, place } => {
                let (name, place) = (name_of(Path::new(path)), places::spoken_title(place));
                say!("{name} ze složky {place}", "{name} from the {place} folder")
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
    pub(crate) fn user_files(&self) -> Result<Vec<File>, Trouble> {
        files::all(&self.places())
    }

    /// Soubory podle slov z názvu jako očíslovaný seznam bez cest, od nejnovějšího.
    pub fn find_for_claude(&self, query: &str) -> Result<String> {
        let files = self.user_files().map_err(told)?;
        // Ne [`files::matching`]: přesné jméno by schovalo novější soubor, který slova také má.
        let wanted = normalize(query);
        let hits = files.iter().filter(|file| {
            !wanted.is_empty() && tasks::covers(&wanted, &normalize(&name_of(&file.path)))
        });
        let mut numbered = self.numbered_files.lock().unwrap();
        let mut lines = Vec::new();
        for file in hits.take(20) {
            numbered.last += 1;
            let number = numbered.last;
            let name = name_of(&file.path);
            lines.push(format!("{number}. {name} ({})", file.place));
            let kept = NumberedFile {
                path: file.path.clone(),
                place: file.place.clone(),
                binned: false,
            };
            numbered.files.push_back((number, kept));
        }
        while numbered.files.len() > MOST_NUMBERED {
            numbered.files.pop_front();
        }
        Ok(match lines.is_empty() {
            true => "Žádný takový soubor ve složkách uživatele není.".into(), // jen česky: pro Clauda
            false => lines.join("\n"),
        })
    }

    /// Soubor, který Claude zná pod číslem `file`.
    pub(super) fn numbered_file(&self, file: usize) -> Result<Wanted> {
        let numbered = self.numbered_files.lock().unwrap();
        let Some((_, known)) = numbered.files.iter().find(|(number, _)| *number == file) else {
            bail!(Told(say!(
                "Soubor s tímhle číslem jsem neukázala.",
                "I did not show a file with this number."
            )));
        };
        ensure!(
            !known.binned,
            Told(say!(
                "Ten soubor už je v koši.",
                "That file is already in the Recycle Bin."
            ))
        );
        Ok(Wanted::Found {
            path: known.path.to_string_lossy().into_owned(),
            place: known.place.clone(),
        })
    }

    /// Dnešní název a obsah souboru pod číslem `file`.
    pub fn shown_file_data(&self, file: usize) -> Result<(String, Vec<u8>)> {
        let Wanted::Found { path, .. } = self.numbered_file(file)? else {
            bail!("soubor bez cesty");
        };
        let path = files::check(&self.places(), Path::new(&path)).map_err(told)?;
        ensure!(
            fs::metadata(&path)?.len() <= LARGEST_READ,
            Told(say!(
                "Ten soubor je moc velký, čtu jen do 32 MB.",
                "That file is too big, I read only up to 32 MB."
            ))
        );
        Ok((name_of(&path), fs::read(&path)?))
    }

    /// Dřív vydaná čísla přestanou platit.
    pub fn forget_shown_files(&self) {
        self.numbered_files.lock().unwrap().files.clear();
    }

    /// Soubor je teď jinde, jeho čísla jdou s ním.
    fn file_moved(&self, from: &Path, to: &Path) {
        let place = place_of(&self.places(), to);
        let mut numbered = self.numbered_files.lock().unwrap();
        for (_, known) in &mut numbered.files {
            if !known.binned && known.path == from {
                known.path = to.to_path_buf();
                if let Some(place) = &place {
                    known.place = place.clone();
                }
            }
        }
    }

    /// Soubor šel do koše, nebo se z něj vrátil.
    fn file_binned(&self, path: &Path, binned: bool) {
        let mut numbered = self.numbered_files.lock().unwrap();
        for (_, known) in &mut numbered.files {
            if known.path == path {
                known.binned = binned;
            }
        }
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
                    _ => say!(
                        "Soubor {name} ve vašich složkách nevidím.",
                        "I don't see the file {name} in your folders."
                    ),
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
                let folder = files::target(&places, to).ok_or_else(|| {
                    let to = agenda::capital(to);
                    say!("Složku {to} nevidím.", "I don't see the folder {to}.")
                })?;
                (Some(folder.path.join(&file)), folder.title)
            }
            FileAsk::Open { .. } | FileAsk::Recycle { .. } => (None, String::new()),
        };
        if to.as_ref().is_some_and(|to| is_taken(&from, to)) {
            return Err(Trouble::Exists.to_string());
        }
        let (place, title) = (places::spoken_title(place), places::spoken_title(&title));
        let rule = policy::judge_file(ask, &file, &place, &title);
        Ok((FilePlan { from, to }, rule))
    }

    /// Provede přesně to, na co se [`Tools::weigh`] zeptal, a jen jednou.
    pub(super) fn change_file(&self, ask: &FileAsk) -> Result<String> {
        let plan = self.file_plan.lock().unwrap().take();
        let Some((_, plan)) = plan.filter(|(asked, _)| asked == ask) else {
            bail!(Told(say!(
                "Na tenhle soubor jsem se nezeptala, nechala jsem ho být.",
                "I did not ask about this file, so I left it alone."
            )));
        };
        let FilePlan { from, to } = plan.map_err(Told)?;
        let places = self.places();
        let (step, said) = match (ask, &to) {
            (FileAsk::Rename { .. }, Some(to)) => {
                let name = name_of(to);
                let moved = files::rename(&places, &from, &name).map_err(told)?;
                self.file_moved(&moved.from, &moved.to);
                let note = ask.note();
                let said = say!(
                    "Přejmenovala jsem {note} na {name}.",
                    "I renamed {note} to {name}."
                );
                (Step::Moved(moved), said)
            }
            (FileAsk::Move { to: said, .. }, Some(to)) => {
                let folder = to
                    .parent()
                    .context(say!("chybí složka", "the folder is missing"))?;
                let moved = files::move_to(&places, &from, folder).map_err(told)?;
                self.file_moved(&moved.from, &moved.to);
                let title = files::target(&places, said).map_or(said.clone(), |p| p.title);
                let (note, title) = (ask.note(), places::spoken_title(&title));
                let said = say!(
                    "Přesunula jsem {note} do složky {title}.",
                    "I moved {note} to the {title} folder."
                );
                (Step::Moved(moved), said)
            }
            _ => {
                let gone = self.device.recycle(&places, &from).map_err(told)?;
                self.file_binned(&gone.from, true);
                let note = ask.note();
                let said = say!(
                    "Dala jsem {note} do koše.",
                    "I moved {note} to the Recycle Bin."
                );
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
        Ok(say!("Otevírám {}.", "Opening {}.", name_of(&path)))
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
        } else if done.is_ok() {
            match &step {
                Step::Moved(moved) => self.file_moved(&moved.to, &moved.from),
                Step::Recycled(gone) => self.file_binned(&gone.from, false),
                _ => {}
            }
        }
        done.map_err(told)?;
        Ok(say!("Soubor je zpátky.", "The file is back."))
    }
}
