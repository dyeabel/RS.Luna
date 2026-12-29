//! Přejmenování, přesun a koš. Nic se přitom nepřepíše ani nesmaže natrvalo.

use std::{
    collections::HashSet,
    ffi::c_void,
    fmt,
    fs::{self, Metadata, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use windows::{
    Win32::{
        Foundation::{E_ABORT, E_NOINTERFACE, E_POINTER, S_OK},
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        },
        UI::Shell::{
            COPYENGINE_E_SHARING_VIOLATION_SRC, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI,
            FOF_SILENT, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
            IFileOperationProgressSink, IFileOperationProgressSink_Vtbl, IShellItem,
            SHCreateItemFromParsingName, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, PCWSTR},
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_HIDDEN, GetDiskFreeSpaceExW,
        GetFileInformationByHandle, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
        MOVEFILE_COPY_ALLOWED, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    },
    UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
        FOLDERID_Pictures, FOLDERID_Videos,
    },
};

use crate::{
    autostart,
    matcher::{normalize, same_word},
    places,
    reply::Text,
    say, tasks,
};

/// Déle se složky neprocházejí, uživatel čeká na odpověď.
const LIMIT: Duration = Duration::from_secs(10);

/// Složka, ve které smí Luna se soubory hýbat.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub title: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub path: PathBuf,
    /// Kde leží, k přečtení: „Dokumenty“ nebo „Dokumenty, Účty“.
    pub place: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recycled {
    pub from: PathBuf,
    pub bin: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    Exists,
    Busy,
    Gone,
    Outside,
    NoBin,
    Slow,
    /// Celá věta pro uživatele.
    Other(String),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let text = match self {
            Self::Exists => Text(
                "Soubor s tím jménem už tam je, nic jsem nezměnila.",
                "A file with that name is already there, I changed nothing.",
            ),
            Self::Busy => Text(
                "Soubor má otevřený jiný program. Zavřete ho a řekněte to znovu.",
                "Another program has the file open. Close it and say it again.",
            ),
            Self::Gone => Text(
                "Ten soubor už tam není, nic jsem nezměnila.",
                "That file is no longer there, I changed nothing.",
            ),
            Self::Outside => Text(
                "Tenhle soubor není ve vašich složkách, nechala jsem ho být.",
                "This file is not in your folders, I left it alone.",
            ),
            Self::NoBin => Text(
                "Tenhle soubor do koše dát nejde, nechala jsem ho být.",
                "This file cannot go to the Recycle Bin, I left it alone.",
            ),
            Self::Slow => Text(
                "Ve složkách je moc souborů, neprošla jsem je všechny. Nic jsem nezměnila.",
                "There are too many files in the folders, I did not go through all of them. \
                 I changed nothing.",
            ),
            Self::Other(text) => return f.write_str(text),
        };
        f.write_str(text.now())
    }
}

impl std::error::Error for Trouble {}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        match error.raw_os_error() {
            Some(80 | 183) => Self::Exists,
            Some(32 | 33) => Self::Busy,
            Some(2 | 3) => Self::Gone,
            _ => {
                crate::problem!("soubor: {error}"; "file: {error}");
                Self::Other(say!(
                    "Windows to nedovolily, nic jsem nezměnila.",
                    "Windows did not allow it, I changed nothing."
                ))
            }
        }
    }
}

/// Složky uživatele a k nim složka z nastavení, pokud nějaká je.
pub fn user_places(extra: &str) -> Vec<Place> {
    // jen česky: podle názvů se složky hledají, odpověď je překládá `places::spoken_title`
    let mut found: Vec<Place> = [
        ("Stažené soubory", FOLDERID_Downloads),
        ("Dokumenty", FOLDERID_Documents),
        ("Obrázky", FOLDERID_Pictures),
        ("Hudba", FOLDERID_Music),
        ("Videa", FOLDERID_Videos),
        ("Plocha", FOLDERID_Desktop),
    ]
    .into_iter()
    .filter_map(|(title, id)| {
        Some(Place {
            title: title.into(),
            path: places::known_folder(&id).ok()?,
        })
    })
    .collect();
    let extra = Path::new(extra.trim());
    if extra.is_absolute() && extra.is_dir() {
        let title = extra.file_name().unwrap_or(extra.as_os_str());
        found.push(Place {
            title: title.to_string_lossy().into_owned(),
            path: extra.into(),
        });
    }
    found
}

/// Skutečná složka místa. Prázdná cesta je začátkem každé cesty, takže neplatí nikdy.
fn root(place: &Place) -> Option<PathBuf> {
    if place.path.as_os_str().is_empty() {
        return None;
    }
    fs::canonicalize(&place.path).ok()
}

/// Cesta bez `\\?\`, kterou koš ani jiné programy neumějí, pokud vede na totéž místo.
fn plain(real: &Path) -> PathBuf {
    let short = real.to_str().and_then(|text| {
        let rest = text.strip_prefix(r"\\?\")?;
        Some(match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => rest.into(),
        })
    });
    short
        .map(PathBuf::from)
        .filter(|short| fs::canonicalize(short).is_ok_and(|path| path == real))
        .unwrap_or_else(|| real.into())
}

/// Obsah složky bez skrytých věcí a bez propojení, která mohou vést ven.
fn visible(folder: &Path) -> impl Iterator<Item = (PathBuf, String, Metadata)> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let data = entry.metadata().ok()?;
            let skip = name.starts_with('.')
                || data.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
                || data.file_type().is_symlink();
            (!skip).then(|| (entry.path(), name, data))
        })
}

/// Všechny dokumenty ve složkách, naposledy změněný první.
pub fn all(places: &[Place]) -> Result<Vec<File>, Trouble> {
    all_within(places, LIMIT)
}

fn all_within(places: &[Place], limit: Duration) -> Result<Vec<File>, Trouble> {
    let start = Instant::now();
    let slow = || start.elapsed() >= limit;
    let mut seen = HashSet::new();
    let mut found: Vec<(SystemTime, File)> = Vec::new();
    for place in places {
        let Some(root) = root(place) else { continue };
        let mut todo = vec![(plain(&root), place.title.clone())];
        while let Some((folder, title)) = todo.pop() {
            if slow() {
                return Err(Trouble::Slow);
            }
            // Složka z nastavení může ležet uvnitř jiné.
            if !seen.insert(folder.clone()) {
                continue;
            }
            for (path, name, data) in visible(&folder) {
                if slow() {
                    return Err(Trouble::Slow);
                }
                if data.is_dir() {
                    if name != "node_modules" {
                        todo.push((path, format!("{title}, {name}")));
                    }
                } else if places::is_safe_file(&name) {
                    let place = title.clone();
                    let when = data.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    found.push((when, File { path, place }));
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    Ok(found.into_iter().map(|(_, file)| file).collect())
}

/// Pořadí souborů, v jejichž jménu zazněla všechna slova. Přesné jméno vyhrává samo.
pub fn matching(files: &[File], said: &str) -> Vec<usize> {
    let wanted = normalize(said);
    if wanted.is_empty() {
        return Vec::new();
    }
    let hits = |fits: &dyn Fn(&Path) -> bool| -> Vec<usize> {
        (0..files.len()).filter(|i| fits(&files[*i].path)).collect()
    };
    let words =
        |name: Option<&std::ffi::OsStr>| normalize(&name.unwrap_or_default().to_string_lossy());
    let exact = hits(&|path| words(path.file_stem()) == wanted);
    if !exact.is_empty() {
        return exact;
    }
    hits(&|path| tasks::covers(&wanted, &words(path.file_name())))
}

/// Slova, která složku pojmenují, bez „do složky“ na začátku.
fn folder_words(said: &str) -> Vec<String> {
    // Celá slova, začátek „slož“ mají i „Složenky“.
    const SKIP: &[&str] = &[
        "do", "na", "v", "s", "moje", "mich", "slozka", "slozki", "slozce", "slozku", "slozkou",
        "slozek",
    ];
    normalize(said)
        .into_iter()
        .skip_while(|w| SKIP.contains(&w.as_str()))
        .collect()
}

/// Kam se má soubor přesunout: jedna ze složek, nebo podsložka přímo v ní.
pub fn target(places: &[Place], said: &str) -> Option<Place> {
    let wanted = folder_words(said);
    if wanted.is_empty() {
        return None;
    }
    // „Stažené soubory“ a „dokumenty“ jsou jen složka, „dokumenty z práce“ už něco jiného.
    let alone = wanted.iter().filter(|w| !w.starts_with("soubor")).count() == 1;
    let known = places::folder(&wanted.join(" ")).filter(|_| alone);
    let place = known.and_then(|(title, _)| places.iter().find(|p| p.title == title));
    // „Dokumentace“ jako Dokumenty jen začíná, taková podsložka má přednost.
    let named = known.is_some_and(|(title, _)| {
        let title = normalize(title);
        wanted.iter().any(|w| title.iter().any(|t| same_word(t, w)))
    });
    if named && place.is_some() {
        return place.cloned();
    }
    let inside: Vec<(Vec<String>, Place)> = places
        .iter()
        .filter_map(|place| Some((place, root(place)?)))
        .flat_map(|(place, root)| {
            visible(&plain(&root))
                .filter(|(.., data)| data.is_dir())
                .map(|(path, name, _)| {
                    let title = format!("{}, {name}", place.title);
                    (folder_words(&name), Place { title, path })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let exact = inside.iter().find(|(name, _)| *name == wanted);
    // „Do koše“ nesmí skončit v podsložce, která se jmenuje podobně.
    let hit = exact.or_else(|| {
        inside.iter().filter(|_| !named).find(|(name, _)| {
            name.len() == wanted.len()
                && name
                    .iter()
                    .zip(&wanted)
                    .all(|(a, b)| a == b || same_word(a, b))
        })
    });
    hit.map(|(_, place)| place).or(place).cloned()
}

/// Skutečná cesta, když leží v některé ze složek. Propojení i `..` se nejdřív rozvinou.
fn inside(places: &[Place], path: &Path) -> Result<PathBuf, Trouble> {
    let real = fs::canonicalize(path)?;
    if !places
        .iter()
        .filter_map(root)
        .any(|root| real.starts_with(root))
    {
        return Err(Trouble::Outside);
    }
    Ok(plain(&real))
}

/// Skutečná cesta souboru, který smí Luna otevřít nebo změnit.
pub fn check(places: &[Place], file: &Path) -> Result<PathBuf, Trouble> {
    let real = inside(places, file)?;
    if !places::is_safe_file(&real.to_string_lossy()) || !real.is_file() {
        return Err(Trouble::Other(say!(
            "S tímhle druhem souboru nepracuju, nechala jsem ho být.",
            "I don't work with this kind of file, I left it alone."
        )));
    }
    Ok(real)
}

/// Cesta po přejmenování: jméno se vyčistí a přípona zůstane. Na disku se nic nemění.
pub fn renamed_path(file: &Path, name: &str) -> PathBuf {
    let end = match file.extension() {
        Some(end) => format!(".{}", end.to_string_lossy()),
        None => String::new(),
    };
    let name = name.trim();
    // Příponu, kterou soubor už má, uživatel říct nemusí, ale může.
    let cut = name.len().saturating_sub(end.len());
    let stem = match name.get(cut..) {
        Some(said) if said.eq_ignore_ascii_case(&end) => &name[..cut],
        _ => name,
    };
    file.with_file_name(places::file_name(stem) + &end)
}

pub fn rename(places: &[Place], file: &Path, name: &str) -> Result<Moved, Trouble> {
    let from = check(places, file)?;
    let to = renamed_path(&from, name);
    move_file(&from, &to)?;
    Ok(Moved { from, to })
}

/// Přesune soubor do složky `to`.
pub fn move_to(places: &[Place], file: &Path, to: &Path) -> Result<Moved, Trouble> {
    let from = check(places, file)?;
    let to = inside(places, to)?.join(from.file_name().ok_or(Trouble::Outside)?);
    move_file(&from, &to)?;
    Ok(Moved { from, to })
}

pub fn back(moved: &Moved) -> Result<(), Trouble> {
    move_file(&moved.to, &moved.from)
}

/// Cesta pro Windows ukončená nulou, bez omezení délky.
fn wide(path: &Path) -> Result<Vec<u16>, Trouble> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Trouble::Outside);
    };
    let full = fs::canonicalize(folder)?.join(name);
    Ok(full.as_os_str().encode_wide().chain([0]).collect())
}

/// Přesun, který existující soubor nikdy nepřepíše, i kdyby vznikl v poslední chvíli.
fn move_file(from: &Path, to: &Path) -> Result<(), Trouble> {
    let before = identity(from)?;
    let (source, target) = (wide(from)?, wide(to)?);
    let flags = MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH;
    // SAFETY: obě cesty jsou ukončené nulou a volání přežijí.
    if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), flags) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    settle(before, from, to)
}

/// Disk a číslo souboru na něm. Jméno ani obsah na nich nic nemění.
type Identity = (u32, u32, u32);

fn identity(path: &Path) -> io::Result<Identity> {
    // Bez práva ke čtení jde otevřít i soubor, který drží jiný program.
    let file = OpenOptions::new().access_mode(0).open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: soubor je otevřený a struktura patří nám.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

/// Na jiný disk se kopíruje. Když původní soubor `before` nešel smazat, smaže se jen kopie.
fn settle(before: Identity, from: &Path, to: &Path) -> Result<(), Trouble> {
    let stayed = identity(from).is_ok_and(|id| id == before);
    // Po změně velikosti písmen vedou obě jména na tentýž soubor, ten se smazat nesmí.
    if !stayed || !identity(to).is_ok_and(|id| id != before) {
        return Ok(());
    }
    if let Err(error) = fs::remove_file(to) {
        crate::problem!("kopie souboru: {error}"; "file copy: {error}");
        return Err(Trouble::Other(say!(
            "Soubor zůstal na svém místě a jeho kopii v nové složce smazat nejde.",
            "The file stayed where it was and its copy in the new folder cannot be deleted."
        )));
    }
    Err(Trouble::Busy)
}

/// Vejde se soubor do koše svého disku? Větší Windows smažou natrvalo a hlídači to neřeknou.
fn fits_bin(file: &Path) -> Result<bool, Trouble> {
    let size = fs::metadata(file)?.len();
    let path = wide(file)?;
    let (mut root, mut volume) = (vec![0u16; path.len() + 1], [0u16; 64]);
    let mut disk = 0;
    // SAFETY: vstupy jsou ukončené nulou a zapíše se nejvýš délka polí.
    let known = unsafe {
        GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), root.len() as u32) != 0
            && GetVolumeNameForVolumeMountPointW(root.as_ptr(), volume.as_mut_ptr(), 64) != 0
            && GetDiskFreeSpaceExW(root.as_ptr(), null_mut(), &mut disk, null_mut()) != 0
    };
    // Síťový disk svazkem Windows není a koš nemá.
    let volume = String::from_utf16_lossy(&volume);
    let id = volume
        .trim_end_matches('\0')
        .strip_prefix(r"\\?\Volume")
        .map(|id| id.trim_end_matches('\\'));
    let Some(id) = id.filter(|_| known) else {
        return Ok(false);
    };
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{id}");
    let limit = autostart::read_number(&key, "MaxCapacity");
    let off = autostart::read_number(&key, "NukeOnDelete");
    Ok(bin_holds(size, limit, off, disk))
}

/// `limit` je velikost koše v MB. Bez ní Windows disku daly výchozí, nejmíň jeho dvacetinu.
fn bin_holds(size: u64, limit: Option<u32>, off: Option<u32>, disk: u64) -> bool {
    let limit = limit.map_or(disk / 20, |mb| u64::from(mb) << 20);
    off.unwrap_or(0) == 0 && size < limit
}

/// Dá soubor do koše. Kde koš není nebo je malý, nechá ho být.
pub fn recycle(places: &[Place], file: &Path) -> Result<Recycled, Trouble> {
    let from = check(places, file)?;
    if !fits_bin(&from)? {
        return Err(Trouble::NoBin);
    }
    let seen = Arc::new(Mutex::new(Seen::default()));
    let done = {
        let (path, seen) = (HSTRING::from(from.as_os_str()), seen.clone());
        // IFileOperation potřebuje vlákno s vlastní frontou zpráv, ostatní vlákna Luny ji nemají.
        // bez odpovědi: vlákno jen maže, větu skládá volající
        std::thread::spawn(move || delete(&path, seen)).join()
    };
    let seen = std::mem::take(&mut *seen.lock().unwrap_or_else(PoisonError::into_inner));
    if let Some(bin) = seen.bin {
        return Ok(Recycled { from, bin });
    }
    if !from.exists() {
        return Err(Trouble::Other(say!(
            "Soubor zmizel, ale v koši ho nevidím.",
            "The file disappeared, but I don't see it in the Recycle Bin."
        )));
    }
    let codes = [
        seen.failed,
        done.ok().and_then(|d| d.err()).map(|e| e.code()),
    ];
    let busy = [
        COPYENGINE_E_SHARING_VIOLATION_SRC,
        HRESULT::from_components(1, 7, 32),
        HRESULT::from_components(1, 7, 33),
    ];
    if codes.iter().flatten().any(|code| busy.contains(code)) {
        return Err(Trouble::Busy);
    }
    if !seen.refused {
        crate::problem!("koš: {codes:?}"; "recycle bin: {codes:?}");
    }
    Err(Trouble::NoBin)
}

fn delete(path: &HSTRING, seen: Arc<Mutex<Seen>>) -> windows::core::Result<()> {
    let run = || -> windows::core::Result<()> {
        // SAFETY: běžná COM volání na vlákně, které si COM samo připravilo.
        unsafe {
            let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            work.SetOperationFlags(
                FOFX_RECYCLEONDELETE
                    | FOF_ALLOWUNDO
                    | FOF_NOCONFIRMATION
                    | FOF_SILENT
                    | FOF_NOERRORUI
                    | FOFX_EARLYFAILURE,
            )?;
            let item: IShellItem = SHCreateItemFromParsingName(path, None)?;
            // Bez hlídače by Windows mohly soubor smazat natrvalo, chyba proto končí tady.
            work.DeleteItem(&item, &Sink::watching(seen))?;
            work.PerformOperations()
        }
    };
    // SAFETY: všechny objekty COM zaniknou v `run`, dřív než se COM ukončí.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let done = run();
        CoUninitialize();
        done
    }
}

/// Vrátí soubor z koše na původní místo.
pub fn restore(gone: &Recycled) -> Result<(), Trouble> {
    move_file(&gone.bin, &gone.from)?;
    // Vedle souboru `$R…` leží v koši jeho popis `$I…`, sám by v koši strašil.
    let name = gone.bin.file_name().unwrap_or_default().to_string_lossy();
    if let Some(rest) = name.strip_prefix("$R")
        && let Err(error) = fs::remove_file(gone.bin.with_file_name(format!("$I{rest}")))
    {
        crate::problem!(
            "popis souboru v koši: {error}";
            "description of the file in the recycle bin: {error}"
        );
    }
    Ok(())
}

/// Co hlídač při mazání viděl.
#[derive(Default)]
struct Seen {
    /// Soubor by se smazal natrvalo, tak se nesmazal vůbec.
    refused: bool,
    failed: Option<HRESULT>,
    bin: Option<PathBuf>,
}

/// Hlídač mazání. Tabulka funkcí je ruční, makro `implement` by chtělo další závislost.
#[repr(C)]
struct Sink {
    table: *const IFileOperationProgressSink_Vtbl,
    count: AtomicU32,
    seen: Arc<Mutex<Seen>>,
}

impl Sink {
    const TABLE: IFileOperationProgressSink_Vtbl = IFileOperationProgressSink_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query,
            AddRef: Self::add,
            Release: Self::release,
        },
        StartOperations: Self::nothing,
        FinishOperations: Self::finish,
        PreRenameItem: Self::pre_named,
        PostRenameItem: Self::post_rename,
        PreMoveItem: Self::pre_moved,
        PostMoveItem: Self::post_moved,
        PreCopyItem: Self::pre_moved,
        PostCopyItem: Self::post_moved,
        PreDeleteItem: Self::pre_delete,
        PostDeleteItem: Self::post_delete,
        PreNewItem: Self::pre_named,
        PostNewItem: Self::post_new,
        UpdateProgress: Self::progress,
        ResetTimer: Self::nothing,
        PauseTimer: Self::nothing,
        ResumeTimer: Self::nothing,
    };

    fn watching(seen: Arc<Mutex<Seen>>) -> IFileOperationProgressSink {
        let sink = Box::new(Self {
            table: &Self::TABLE,
            count: AtomicU32::new(1),
            seen,
        });
        // SAFETY: objekt začíná ukazatelem na tabulku a uvolní ho až poslední `release`.
        unsafe { IFileOperationProgressSink::from_raw(Box::into_raw(sink).cast()) }
    }

    /// # Safety
    /// `this` je ukazatel z [`Sink::watching`], na který ještě někdo drží odkaz.
    unsafe fn note(this: *mut c_void, write: impl FnOnce(&mut Seen)) {
        // SAFETY: viz výš.
        let sink = unsafe { &*this.cast::<Self>() };
        write(&mut sink.seen.lock().unwrap_or_else(PoisonError::into_inner));
    }

    unsafe extern "system" fn query(
        this: *mut c_void,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        if iid.is_null() || out.is_null() {
            return E_POINTER;
        }
        // SAFETY: ukazatele dodal volající podle pravidel COM.
        unsafe {
            if ![IUnknown::IID, IFileOperationProgressSink::IID].contains(&*iid) {
                *out = std::ptr::null_mut();
                return E_NOINTERFACE;
            }
            Self::add(this);
            *out = this;
        }
        S_OK
    }

    unsafe extern "system" fn add(this: *mut c_void) -> u32 {
        // SAFETY: volající drží odkaz, objekt tedy žije.
        unsafe { &*this.cast::<Self>() }
            .count
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: volající vrací svůj odkaz, s posledním se objekt uvolní.
        unsafe {
            let left = (*this.cast::<Self>()).count.fetch_sub(1, Ordering::AcqRel) - 1;
            if left == 0 {
                drop(Box::from_raw(this.cast::<Self>()));
            }
            left
        }
    }

    unsafe extern "system" fn pre_delete(this: *mut c_void, flags: u32, _: *mut c_void) -> HRESULT {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 {
            return S_OK;
        }
        // SAFETY: Windows volají hlídače, na kterého drží odkaz.
        unsafe { Self::note(this, |seen| seen.refused = true) };
        E_ABORT
    }

    unsafe extern "system" fn post_delete(
        this: *mut c_void,
        _: u32,
        _: *mut c_void,
        code: HRESULT,
        new: *mut c_void,
    ) -> HRESULT {
        // SAFETY: Windows volají hlídače, na kterého drží odkaz, a `new` platí po dobu volání.
        unsafe {
            let bin = IShellItem::from_raw_borrowed(&new).and_then(|item| {
                let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let path = raw.to_string().ok();
                CoTaskMemFree(Some(raw.0 as *const c_void));
                path
            });
            Self::note(this, |seen| {
                seen.failed = code.is_err().then_some(code);
                seen.bin = bin.filter(|_| code.is_ok()).map(PathBuf::from);
            });
        }
        S_OK
    }

    // Ostatní události se koše netýkají.

    unsafe extern "system" fn nothing(_: *mut c_void) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn finish(_: *mut c_void, _: HRESULT) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn progress(_: *mut c_void, _: u32, _: u32) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn pre_named(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: PCWSTR,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn post_rename(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: PCWSTR,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn pre_moved(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *mut c_void,
        _: PCWSTR,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn post_moved(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *mut c_void,
        _: PCWSTR,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn post_new(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: PCWSTR,
        _: PCWSTR,
        _: u32,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        S_OK
    }
}

#[cfg(test)]
pub mod tests {
    use std::{
        fs::{self, File as Disk, OpenOptions},
        os::windows::fs::OpenOptionsExt,
        path::{Path, PathBuf},
        time::{Duration, SystemTime},
    };

    use super::*;

    /// Vlastní složka zkoušky, po sobě se smaže.
    pub struct Trial(pub PathBuf);

    impl Trial {
        pub fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("luna-soubory-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            // Windows umí dočasnou složku podat i zkráceně („HROCH~1“).
            Self(plain(&fs::canonicalize(folder).unwrap()))
        }

        fn folder(&self, name: &str) -> PathBuf {
            let folder = self.0.join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        }

        /// Soubor starý `days` dní, obsahem je jeho jméno.
        pub fn file(&self, name: &str, days: u64) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, name).unwrap();
            let when = SystemTime::now() - Duration::from_secs(days * 86400);
            let file = OpenOptions::new().write(true).open(&path).unwrap();
            file.set_modified(when).unwrap();
            path
        }

        pub fn places(&self, names: &[(&str, &str)]) -> Vec<Place> {
            names
                .iter()
                .map(|(title, folder)| place(title, self.folder(folder)))
                .collect()
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn place(title: &str, path: PathBuf) -> Place {
        Place {
            title: title.into(),
            path,
        }
    }

    fn link(from: &Path, to: &Path) {
        let done = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            // Lomítko by `mklink` vzal jako přepínač.
            .args([from, to].map(|p| p.components().collect::<PathBuf>()))
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    }

    fn text(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    /// Soubor, který drží jiný program a s nikým se o něj nedělí.
    pub fn locked(path: &Path) -> Disk {
        let mut options = OpenOptions::new();
        options.read(true).share_mode(0).open(path).unwrap()
    }

    #[test]
    fn files_are_found_by_spoken_name() {
        let trial = Trial::new("hledani");
        let places = trial.places(&[("Dokumenty", "doc"), ("Uvnitř", "doc/Účty")]);
        trial.file("doc/Faktura 5.pdf", 3);
        trial.file("doc/Účty/2025/faktura_březen.pdf", 1);
        trial.file("doc/Smlouva.docx", 2);
        for skipped in [
            "doc/faktura.exe",
            "doc/faktura.lnk",
            "doc/Faktury/poznámka.txt",
            "doc/node_modules/faktura.txt",
            "doc/.tajne/faktura.txt",
            "venku/faktura venku.pdf",
        ] {
            trial.file(skipped, 0);
        }
        link(&trial.0.join("doc/odkaz"), &trial.0.join("venku"));

        let files = all(&places).unwrap();
        let found = |said: &str| -> Vec<(String, String)> {
            matching(&files, said)
                .into_iter()
                .map(|i| {
                    let name = files[i].path.file_name().unwrap().to_string_lossy();
                    (name.into_owned(), files[i].place.clone())
                })
                .collect()
        };
        let own = |list: &[(&str, &str)]| -> Vec<(String, String)> {
            list.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        assert_eq!(
            found("fakturu"),
            own(&[
                ("faktura_březen.pdf", "Dokumenty, Účty, 2025"),
                ("Faktura 5.pdf", "Dokumenty"),
            ])
        );
        assert_eq!(found("fakturu 5"), own(&[("Faktura 5.pdf", "Dokumenty")]));
        assert_eq!(found("fakturu 6"), []);
        assert_eq!(found("smlouvu"), own(&[("Smlouva.docx", "Dokumenty")]));
        assert_eq!(found(""), []);
        assert_eq!(files.len(), 4, "{files:?}");
    }

    #[test]
    fn exact_name_wins() {
        let files: Vec<File> = ["Faktura březen.pdf", "Faktura.pdf", "Faktura.docx"]
            .map(|name| File {
                path: Path::new(r"C:\a").join(name),
                place: "Dokumenty".into(),
            })
            .into();
        assert_eq!(matching(&files, "faktura"), [1, 2]);
        assert_eq!(matching(&files, "fakturu"), [0, 1, 2]);
    }

    #[test]
    fn long_search_gives_up() {
        let trial = Trial::new("dlouho");
        let places = trial.places(&[("Dokumenty", "doc")]);
        assert_eq!(all_within(&places, Duration::ZERO), Err(Trouble::Slow));
    }

    #[test]
    fn target_is_a_known_folder_or_one_inside_it() {
        let trial = Trial::new("cil");
        let places = trial.places(&[
            ("Stažené soubory", "down"),
            ("Dokumenty", "doc"),
            ("Obrázky", "pic"),
        ]);
        for folder in [
            "down/Dokumenty",
            "doc/Účty",
            "doc/Účty/Hluboko",
            "doc/Kosmetika",
            "pic/Fotky z dovolené",
            "venku/Tajné",
        ] {
            trial.folder(folder);
        }
        link(&trial.0.join("doc/Odkaz"), &trial.0.join("venku"));
        for (said, title, folder) in [
            ("do dokumentů", "Dokumenty", "doc"),
            ("do složky dokumenty", "Dokumenty", "doc"),
            ("do stažených souborů", "Stažené soubory", "down"),
            ("do složky účty", "Dokumenty, Účty", "doc/Účty"),
            ("do účtů", "Dokumenty, Účty", "doc/Účty"),
            (
                "do složky kosmetika",
                "Dokumenty, Kosmetika",
                "doc/Kosmetika",
            ),
            (
                "do složky fotky z dovolené",
                "Obrázky, Fotky z dovolené",
                "pic/Fotky z dovolené",
            ),
        ] {
            let folder = trial.0.join(folder.replace('/', r"\"));
            assert_eq!(target(&places, said), Some(place(title, folder)), "{said}");
        }
        for said in [
            "do účetnictví",
            "do koše",
            "do snímků",
            "do počítače",
            "do hudby",
            "do složky hluboko",
            "do složky odkaz",
            "do složky dokumenty z práce",
            "do složky",
            "",
        ] {
            assert_eq!(target(&places, said), None, "{said}");
        }
    }

    #[test]
    fn folder_may_start_like_the_word_folder() {
        let trial = Trial::new("slozenky");
        let places = trial.places(&[("Stažené soubory", "down"), ("Dokumenty", "doc")]);
        for folder in ["down/2025", "doc/Složenky", "doc/Složenky 2025"] {
            trial.folder(folder);
        }
        for (said, name) in [
            ("do složky složenky", "Složenky"),
            ("do složky složenky 2025", "Složenky 2025"),
        ] {
            let wanted = place(
                &format!("Dokumenty, {name}"),
                trial.0.join("doc").join(name),
            );
            assert_eq!(target(&places, said), Some(wanted), "{said}");
        }
        // Radši nic než cizí složka „2025“.
        for said in ["do složenek 2025", "do složky", "ve složce", "do složek"] {
            assert_eq!(target(&places, said), None, "{said}");
        }
    }

    #[test]
    fn folder_inside_beats_a_similar_known_one() {
        let trial = Trial::new("podobne");
        let places = trial.places(&[("Dokumenty", "doc"), ("Obrázky", "pic"), ("Videa", "vid")]);
        // Bez takové podsložky zůstává složka, kterou začátek slova znamená.
        for (said, title, folder) in [
            ("do složky dokumentace", "Dokumenty", "doc"),
            ("do fotek", "Obrázky", "pic"),
        ] {
            let wanted = place(title, trial.0.join(folder));
            assert_eq!(target(&places, said), Some(wanted), "{said}");
        }
        for folder in [
            "doc/Dokumentace",
            "doc/Dokument",
            "doc/Obrazy",
            "vid/Videokurzy",
        ] {
            trial.folder(folder);
        }
        for (said, title, folder) in [
            (
                "do složky dokumentace",
                "Dokumenty, Dokumentace",
                "doc/Dokumentace",
            ),
            ("do videokurzů", "Videa, Videokurzy", "vid/Videokurzy"),
            ("do obrazů", "Dokumenty, Obrazy", "doc/Obrazy"),
            ("do dokumentů", "Dokumenty", "doc"),
            ("do obrázků", "Obrázky", "pic"),
            ("do videí", "Videa", "vid"),
        ] {
            let wanted = place(title, trial.0.join(folder.replace('/', r"\")));
            assert_eq!(target(&places, said), Some(wanted), "{said}");
        }
    }

    #[test]
    fn empty_setting_adds_no_place() {
        let base = user_places("");
        for extra in ["  ", r"C:\tohle\neexistuje", "src", r"C:\Windows\win.ini"] {
            assert_eq!(user_places(extra), base, "{extra}");
        }
        assert!(base.iter().all(|p| p.path.is_absolute()), "{base:?}");
        let ini = Path::new(r"C:\Windows\win.ini");
        assert_eq!(check(&base, ini), Err(Trouble::Outside));

        let trial = Trial::new("prazdna");
        let file = trial.file("a.txt", 0);
        let nowhere = [place("Nic", PathBuf::new())];
        assert_eq!(check(&nowhere, &file), Err(Trouble::Outside));
        assert_eq!(all(&nowhere), Ok(Vec::new()));
        assert_eq!(target(&nowhere, "do složky src"), None);

        let own = trial.folder("Moje věci");
        let extra = user_places(&format!(" {} ", own.display()));
        assert_eq!(extra.last(), Some(&place("Moje věci", own)));
        assert_eq!(extra.len(), base.len() + 1);
    }

    #[test]
    fn only_documents_inside_places_pass() {
        let trial = Trial::new("hranice");
        let places = trial.places(&[("Dokumenty", "doc")]);
        let file = trial.file("doc/a.txt", 0);
        let outside = trial.file("doc2/a.txt", 0);
        let program = trial.file("doc/a.exe", 0);
        trial.folder("doc/slozka.txt");
        link(&trial.0.join("doc/odkaz"), &trial.0.join("doc2"));
        assert_eq!(check(&places, &file), Ok(file.clone()));
        for path in [
            outside,
            trial.0.join(r"doc\..\doc2\a.txt"),
            trial.0.join(r"doc\odkaz\a.txt"),
        ] {
            assert_eq!(check(&places, &path), Err(Trouble::Outside), "{path:?}");
        }
        for path in [program, trial.0.join(r"doc\slozka.txt")] {
            let refused = check(&places, &path);
            assert!(matches!(refused, Err(Trouble::Other(_))), "{path:?}");
        }
        let missing = trial.0.join(r"doc\b.txt");
        assert_eq!(check(&places, &missing), Err(Trouble::Gone));
    }

    #[test]
    fn rename_keeps_the_ending() {
        let trial = Trial::new("jmeno");
        let places = trial.places(&[("Dokumenty", "doc")]);
        for (name, wanted) in [
            ("faktura březen", "faktura březen.pdf"),
            ("faktura březen.txt", "faktura březen.txt.pdf"),
            ("faktura březen.PDF", "faktura březen.pdf"),
            ("faktura.exe", "faktura.exe.pdf"),
            ("a/b", "b.pdf"),
            (r"..\..\c", "c.pdf"),
            ("con", "_con.pdf"),
            ("", "soubor.pdf"),
            (".pdf", "soubor.pdf"),
            ("tečka. ", "tečka.pdf"),
            ("STARÝ", "STARÝ.pdf"),
        ] {
            let file = trial.file("doc/starý.pdf", 0);
            let to = trial.0.join("doc").join(wanted);
            assert_eq!(renamed_path(&file, name), to, "{name}");
            assert_eq!(text(&file), "doc/starý.pdf");
            let moved = rename(&places, &file, name).unwrap();
            assert_eq!(moved, Moved { from: file, to });
            // Jen seznam složky řekne, jak velkými písmeny je jméno opravdu.
            let names: Vec<_> = fs::read_dir(trial.0.join("doc"))
                .unwrap()
                .map(|f| f.unwrap().file_name().into_string().unwrap())
                .collect();
            assert_eq!(names, [wanted], "{name}");
            back(&moved).unwrap();
            assert_eq!(text(&moved.from), "doc/starý.pdf");
            fs::remove_file(&moved.from).unwrap();
        }
    }

    #[test]
    fn nothing_is_overwritten() {
        let trial = Trial::new("obsazeno");
        let places = trial.places(&[("Dokumenty", "doc"), ("Hudba", "hudba")]);
        let file = trial.file("doc/a.txt", 0);
        let taken = trial.file("doc/b.txt", 0);
        let there = trial.file("hudba/a.txt", 0);
        assert_eq!(rename(&places, &file, "b"), Err(Trouble::Exists));
        let music = trial.0.join("hudba");
        assert_eq!(move_to(&places, &file, &music), Err(Trouble::Exists));
        // Cíl vznikl až po všech kontrolách, těsně před přesunem.
        assert_eq!(move_file(&file, &taken), Err(Trouble::Exists));
        assert_eq!(text(&file), "doc/a.txt");
        assert_eq!(text(&taken), "doc/b.txt");
        assert_eq!(text(&there), "hudba/a.txt");
    }

    #[test]
    fn move_goes_there_and_back() {
        let trial = Trial::new("presun");
        let places = trial.places(&[("Dokumenty", "doc"), ("Hudba", "hudba")]);
        let file = trial.file("doc/a.txt", 0);
        let music = trial.0.join("hudba");
        let moved = move_to(&places, &file, &music).unwrap();
        assert_eq!(moved.to, music.join("a.txt"));
        assert_eq!(text(&moved.to), "doc/a.txt");
        assert!(!file.exists());

        fs::write(&file, "nový").unwrap();
        assert_eq!(back(&moved), Err(Trouble::Exists));
        assert_eq!(text(&file), "nový");
        assert_eq!(text(&moved.to), "doc/a.txt");
        fs::remove_file(&file).unwrap();
        back(&moved).unwrap();
        assert_eq!(text(&file), "doc/a.txt");
        assert!(!moved.to.exists());
        assert_eq!(back(&moved), Err(Trouble::Gone));
    }

    #[test]
    fn trouble_changes_nothing() {
        let trial = Trial::new("potiz");
        let places = trial.places(&[("Dokumenty", "doc"), ("Hudba", "hudba")]);
        let file = trial.file("doc/a.txt", 0);
        let outside = trial.file("venku/a.txt", 0);
        let music = trial.0.join("hudba");
        {
            let _held = locked(&file);
            assert_eq!(rename(&places, &file, "b"), Err(Trouble::Busy));
            assert_eq!(move_to(&places, &file, &music), Err(Trouble::Busy));
        }
        let away = trial.0.join("venku");
        let sneaky = trial.0.join(r"doc\..\venku");
        for folder in [&away, &sneaky] {
            assert_eq!(move_to(&places, &file, folder), Err(Trouble::Outside));
        }
        let missing = trial.0.join(r"hudba\nic");
        assert_eq!(move_to(&places, &file, &missing), Err(Trouble::Gone));
        for from in [outside.clone(), sneaky.join("a.txt")] {
            assert_eq!(rename(&places, &from, "b"), Err(Trouble::Outside));
            assert_eq!(move_to(&places, &from, &music), Err(Trouble::Outside));
            assert_eq!(recycle(&places, &from), Err(Trouble::Outside));
        }
        assert_eq!(text(&file), "doc/a.txt");
        assert_eq!(text(&outside), "venku/a.txt");
        fs::remove_file(&file).unwrap();
        assert_eq!(rename(&places, &file, "b"), Err(Trouble::Gone));
        assert_eq!(recycle(&places, &file), Err(Trouble::Gone));
    }

    /// Přesun na jiný disk kopíruje a původní soubor pak nemusí jít smazat.
    #[test]
    fn half_done_move_removes_only_the_copy() {
        let trial = Trial::new("kopie");
        let file = trial.file("a.txt", 0);
        let before = identity(&file).unwrap();
        let copy = trial.0.join("b.txt");
        fs::copy(&file, &copy).unwrap();
        assert_eq!(settle(before, &file, &copy), Err(Trouble::Busy));
        assert_eq!(text(&file), "a.txt");
        assert!(!copy.exists());

        // Na původním místě mezitím vznikl cizí soubor, přesunutý se smazat nesmí.
        fs::rename(&file, &copy).unwrap();
        fs::write(&file, "cizí").unwrap();
        assert_eq!(settle(before, &file, &copy), Ok(()));
        assert_eq!(text(&copy), "a.txt");
        assert_eq!(text(&file), "cizí");
    }

    #[test]
    fn recycled_file_comes_back() {
        let trial = Trial::new("kos");
        let places = trial.places(&[("Dokumenty", "doc")]);
        let file = trial.file("doc/luna zkouška koše.txt", 0);
        {
            let _held = locked(&file);
            assert_eq!(recycle(&places, &file), Err(Trouble::Busy));
        }
        assert!(file.exists());

        let gone = recycle(&places, &file).unwrap();
        assert_eq!(gone.from, file);
        assert!(!file.exists());
        assert!(gone.bin.exists(), "{gone:?}");
        let name = gone.bin.file_name().unwrap().to_str().unwrap();
        let note = gone.bin.with_file_name(name.replacen("$R", "$I", 1));
        assert!(note != gone.bin && note.exists(), "{note:?}");

        fs::write(&file, "nový").unwrap();
        let taken = restore(&gone);
        let kept = gone.bin.exists() && note.exists();
        let new = text(&file);
        fs::remove_file(&file).unwrap();
        // Nejdřív obnovit, ať po zkoušce v koši nic nezbude, ani když neprojde.
        restore(&gone).unwrap();
        assert_eq!(taken, Err(Trouble::Exists));
        assert!(kept);
        assert_eq!(new, "nový");
        assert_eq!(text(&file), "doc/luna zkouška koše.txt");
        assert!(!gone.bin.exists() && !note.exists());
        assert_eq!(restore(&gone), Err(Trouble::Gone));
    }

    /// Co se do koše nevejde, smažou Windows natrvalo a hlídači přitom hlásí koš.
    #[test]
    fn file_too_big_for_the_bin_stays() {
        let trial = Trial::new("velky");
        let places = trial.places(&[("Videa", "vid")]);
        let file = trial.file("vid/film.mkv", 0);
        let sparse = std::process::Command::new("fsutil")
            .args(["sparse", "setflag"])
            .arg(&file)
            .output()
            .unwrap();
        assert!(sparse.status.success(), "{sparse:?}");
        // Řídký soubor na disku místo nezabere, a větší koš žádný disk nemá.
        let disk = OpenOptions::new().write(true).open(&file).unwrap();
        disk.set_len(8 << 40).unwrap();
        drop(disk);
        assert_eq!(recycle(&places, &file), Err(Trouble::NoBin));
        assert!(file.exists());
    }

    #[test]
    fn bin_holds_only_what_fits() {
        const MB: u64 = 1 << 20;
        for (size, limit, off, disk, holds) in [
            (0, Some(100), Some(0), 1000 * MB, true),
            (99 * MB, Some(100), Some(0), 1000 * MB, true),
            (100 * MB, Some(100), Some(0), 1000 * MB, false),
            (5000 * MB, Some(100), Some(0), 1000 * MB, false),
            // Koš je pro tenhle disk vypnutý.
            (1, Some(100), Some(1), 1000 * MB, false),
            // Windows koš disku ještě nenastavily, sami mu dají aspoň dvacetinu.
            (49 * MB, None, None, 1000 * MB, true),
            (50 * MB, None, None, 1000 * MB, false),
        ] {
            assert_eq!(
                bin_holds(size, limit, off, disk),
                holds,
                "{size} {limit:?} {off:?}"
            );
        }
    }

    /// Windows by soubor smazaly natrvalo (síťový disk, vypnutý koš): hlídač to zastaví.
    #[test]
    fn watcher_stops_a_permanent_delete() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let sink = Sink::watching(seen.clone());
        // SAFETY: hlídač nesahá na soubor, dostane jen příznaky.
        unsafe {
            let bin = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;
            assert!(sink.PreDeleteItem(bin, None).is_ok());
            assert!(!seen.lock().unwrap().refused);
            let refused = sink.PreDeleteItem(0, None);
            assert_eq!(refused.unwrap_err().code(), E_ABORT);
        }
        assert!(seen.lock().unwrap().refused);

        let same: IUnknown = sink.cast().unwrap();
        assert!(sink.cast::<IShellItem>().is_err());
        drop(sink);
        assert_eq!(Arc::strong_count(&seen), 2);
        drop(same);
        assert_eq!(Arc::strong_count(&seen), 1);
    }
}
