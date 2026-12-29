//! Stahování součástí: naváže tam, kde skončilo, a nic nepoužije bez správného součtu.

use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::catalog::{File, Unpack};
use crate::{
    reply::{self, Text},
    say,
};

/// Kolikrát se po výpadku zkusí navázat, než to uživatel dostane jako chybu.
const TRIES: u32 = 6;
/// Tolik místa zůstane na disku volného.
const SPARE: u64 = 2 << 30;
/// Seznam ověřených souborů ve složce s modely. Podle něj se i odinstalují.
pub const CHECKED: &str = "luna-stazeno.json";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// Co se zrovna dělá, např. „Stahuji“ nebo „Kontroluji“.
    pub doing: Text,
    pub file: String,
    pub done: u64,
    pub total: u64,
    /// Bajtů za sekundu.
    pub speed: f64,
    pub running: bool,
    pub problem: Option<String>,
}

impl State {
    pub fn left(&self) -> Option<Duration> {
        let bytes = self.total.saturating_sub(self.done) as f64;
        (self.speed > 1.0).then(|| Duration::from_secs_f64(bytes / self.speed))
    }
}

/// Průběh stahování, na který se dívá okno.
#[derive(Clone, Default)]
pub struct Progress(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    state: State,
    stopped: bool,
    /// Kolik hotového bylo na začátku měření rychlosti.
    since: Option<(Instant, u64)>,
}

impl Progress {
    pub fn get(&self) -> State {
        self.0.lock().unwrap().state.clone()
    }

    pub fn stop(&self) {
        self.0.lock().unwrap().stopped = true;
    }

    fn is_stopped(&self) -> bool {
        self.0.lock().unwrap().stopped
    }

    fn start(&self, total: u64) {
        *self.0.lock().unwrap() = Inner {
            state: State {
                running: true,
                total,
                ..State::default()
            },
            ..Inner::default()
        };
    }

    fn end(&self, done: &Result<()>) {
        let mut inner = self.0.lock().unwrap();
        inner.state.running = false;
        // Zastavil to uživatel, to není chyba.
        if let (Err(e), false) = (done, inner.stopped) {
            inner.state.problem = Some(format!("{e:#}"));
        }
    }

    fn doing(&self, what: Text, file: &File) {
        let mut inner = self.0.lock().unwrap();
        inner.state.doing = what;
        inner.state.file = name(file).into();
        inner.since = None;
    }

    /// Celkem hotovo i s rozdělaným souborem.
    fn at(&self, done: u64) {
        let mut inner = self.0.lock().unwrap();
        inner.state.done = done;
        let (since, before) = *inner.since.get_or_insert((Instant::now(), done));
        let took = since.elapsed().as_secs_f64();
        if took > 0.5 {
            inner.state.speed = done.saturating_sub(before) as f64 / took;
        }
        // Rychlost za poslední chvíli, ne od začátku.
        if took > 10.0 {
            inner.since = Some((Instant::now(), done));
        }
    }
}

fn name(file: &File) -> &'static str {
    file.url.rsplit('/').next().unwrap_or(file.to)
}

/// Co už prošlo kontrolou. Velký soubor by se jinak počítal při každém spuštění průvodce.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Checked(BTreeMap<String, Stamp>);

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Stamp {
    sha256: String,
    size: u64,
    changed: u64,
    /// Stáhla to Luna, nebo to ve složce už bylo?
    ours: bool,
}

impl Checked {
    pub fn load(folder: &Path) -> Self {
        let text = fs::read_to_string(folder.join(CHECKED)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn save(&self, folder: &Path) -> Result<()> {
        let path = folder.join(CHECKED);
        let new = path.with_extension("tmp");
        fs::write(&new, serde_json::to_string_pretty(self)?)?;
        Ok(fs::rename(new, path)?)
    }

    fn knows(&self, file: &File, folder: &Path) -> bool {
        let now = stamp(file, folder, true);
        let known = self.0.get(file.to);
        known.is_some_and(|k| {
            now.is_ok_and(|n| (&n.sha256, n.size, n.changed) == (&k.sha256, k.size, k.changed))
        })
    }

    fn is_ours(&self, file: &File) -> bool {
        self.0.get(file.to).is_some_and(|k| k.ours)
    }

    fn add(&mut self, file: &File, folder: &Path, ours: bool) -> Result<()> {
        // Mezitím mohl zapisovat i druhý průvodce.
        *self = Self::load(folder);
        // Co jednou stáhla Luna, je pořád její.
        let ours = ours || self.is_ours(file);
        self.0.insert(file.to.into(), stamp(file, folder, ours)?);
        self.save(folder)
    }

    pub fn size_of_ours(&self, folder: &Path) -> u64 {
        fn size(path: &Path) -> u64 {
            match fs::read_dir(path) {
                Ok(inside) => inside.flatten().map(|e| size(&e.path())).sum(),
                Err(_) => fs::metadata(path).map_or(0, |m| m.len()),
            }
        }
        self.ours().map(|path| size(&folder.join(path))).sum()
    }

    /// Cesty, které Luna stáhla sama. Nic jiného se při odinstalaci nemaže.
    pub fn ours(&self) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .filter(|(_, stamp)| stamp.ours)
            .map(|(path, _)| path.as_str())
    }
}

fn stamp(file: &File, folder: &Path, ours: bool) -> Result<Stamp> {
    let meta = fs::metadata(file.proof(folder))?;
    ensure!(
        file.unpack != Unpack::No || meta.len() == file.size,
        say!(
            "{} má jinou velikost, než má mít",
            "{} does not have the expected size",
            name(file)
        )
    );
    let changed = meta.modified()?.duration_since(SystemTime::UNIX_EPOCH)?;
    Ok(Stamp {
        sha256: file.sha256.into(),
        size: meta.len(),
        changed: changed.as_secs(),
        ours,
    })
}

/// Stáhne na pozadí, co chybí. Po každém souboru zavolá `ready`, ať se hned může začít používat.
pub fn start(
    files: Vec<File>,
    folder: PathBuf,
    progress: Progress,
    ready: impl Fn() + Send + 'static,
) {
    progress.start(files.iter().map(|f| f.size).sum());
    let lang = reply::current();
    let work = move || {
        let work = || -> Result<()> {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(all(&files, &folder, &progress, &ready))
        };
        let done = work();
        if let (Err(e), false) = (&done, progress.is_stopped()) {
            crate::problem!("stahování: {e:#}"; "download: {e:#}");
        }
        progress.end(&done);
        ready();
    };
    // bez odpovědi: jazyk okna si vlákno nese samo
    std::thread::spawn(move || reply::within(lang, work));
}

/// Jeden soubor, třeba instalaci Hexu.
pub async fn one(file: &File, folder: &Path, progress: &Progress) -> Result<()> {
    progress.start(file.size);
    let done = all(std::slice::from_ref(file), folder, progress, &|| ()).await;
    progress.end(&done);
    done
}

async fn all(files: &[File], folder: &Path, on: &Progress, ready: &dyn Fn()) -> Result<()> {
    fs::create_dir_all(folder).with_context(|| {
        say!(
            "složku {} nejde vytvořit",
            "the folder {} cannot be created",
            folder.display()
        )
    })?;
    let http = reqwest::Client::builder()
        .user_agent("Luna")
        .connect_timeout(Duration::from_secs(20))
        // Celý soubor smí trvat hodiny, jen nesmí přestat chodit.
        .read_timeout(Duration::from_secs(40))
        .build()?;
    let mut checked = Checked::load(folder);
    let mut before = 0;
    let mut missing = Vec::new();
    for file in files {
        if checked.knows(file, folder) {
            before += file.size;
            on.at(before);
        } else {
            missing.push(file);
        }
    }
    let needs: u64 = missing.iter().map(|f| needed(f, folder, &checked)).sum();
    if needs > 0 {
        let free = free(folder)?;
        ensure!(
            free >= needs + SPARE,
            say!(
                "na disku chybí místo: je potřeba {:.1} GB a volných je {:.1} GB",
                "not enough space on the drive: {:.1} GB is needed and {:.1} GB is free",
                gb(needs + SPARE),
                gb(free)
            )
        );
    }
    for file in missing {
        // Něco tu někdo nechal už dřív. Když to sedí, stahovat se nemusí.
        let fine = match file.unpack {
            Unpack::No => {
                file.is_there(folder) && {
                    on.doing(Text("Kontroluji", "Checking"), file);
                    hash(&file.proof(folder), on, before)?.1 == file.sha256
                }
            }
            _ => is_foreign(file, folder, &checked),
        };
        if !fine {
            fetch(&http, file, folder, on, before).await?;
        }
        checked.add(file, folder, !fine)?;
        before += file.size;
        on.at(before);
        ready();
    }
    Ok(())
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 30)
}

/// Rozbalený program, který tu nechal někdo jiný. Součet nemá, takže se jen nechá být.
fn is_foreign(file: &File, folder: &Path, checked: &Checked) -> bool {
    file.unpack != Unpack::No && file.is_there(folder) && !checked.is_ours(file)
}

/// Kolik místa ještě soubor zabere.
fn needed(file: &File, folder: &Path, checked: &Checked) -> u64 {
    if file.is_there(folder) && file.unpack == Unpack::No || is_foreign(file, folder, checked) {
        return 0;
    }
    let started = fs::metadata(partial(file, folder)).map_or(0, |m| m.len());
    let rest = file.size.saturating_sub(started);
    // Archiv je na disku chvíli i s tím, co se z něj rozbalí.
    match file.unpack {
        Unpack::No => rest,
        _ => rest + file.size * 3,
    }
}

#[cfg(windows)]
fn free(folder: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: cesta končí nulou a výstup má správný typ, ostatní výstupy jsou nepovinné.
    let done = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    ensure!(
        done != 0,
        Text(
            "nejde zjistit volné místo na disku",
            "the free space on the drive cannot be read",
        )
        .now()
    );
    Ok(free)
}

#[cfg(not(windows))]
fn free(_: &Path) -> Result<u64> {
    Ok(u64::MAX / 2)
}

/// Rozdělaný soubor leží vedle a má v názvu součet, ať se nenaváže na jinou verzi.
fn partial(file: &File, folder: &Path) -> PathBuf {
    let to = folder.join(file.to);
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.stahuje-se", &file.sha256[..8]));
    to.with_file_name(name)
}

/// Součet souboru a rozpočítaný výpočet, na který jde navázat.
fn hash(path: &Path, on: &Progress, before: u64) -> Result<(Sha256, String)> {
    let mut sum = Sha256::new();
    let mut source = fs::File::open(path)?;
    let mut block = vec![0; 4 << 20];
    let mut read = 0;
    loop {
        ensure!(!on.is_stopped(), Text("zastaveno", "stopped").now());
        let got = source.read(&mut block)?;
        if got == 0 {
            let whole = hex(sum.clone());
            return Ok((sum, whole));
        }
        sum.update(&block[..got]);
        read += got as u64;
        on.at(before + read);
    }
}

fn hex(sum: Sha256) -> String {
    sum.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

async fn fetch(
    http: &reqwest::Client,
    file: &File,
    folder: &Path,
    on: &Progress,
    before: u64,
) -> Result<()> {
    let part = partial(file, folder);
    if let Some(dir) = part.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut spoiled = false;
    let mut failed = 0;
    loop {
        let size = fs::metadata(&part).map_or(0, |m| m.len());
        match attempt(http, file, &part, on, before).await {
            Ok(sum) if sum == file.sha256 => break,
            Ok(_) => {
                fs::remove_file(&part)?;
                // Poprvé za to může i přerušené spojení, podruhé už soubor není ten pravý.
                ensure!(
                    !std::mem::replace(&mut spoiled, true),
                    say!(
                        "{} nesouhlasí s kontrolním součtem, proto jsem ho nepoužila",
                        "{} does not match its checksum, so I did not use it",
                        name(file)
                    )
                );
            }
            Err(e) => {
                ensure!(!on.is_stopped(), Text("zastaveno", "stopped").now());
                // Dokud něco přibývá, výpadky se nepočítají.
                let grew = fs::metadata(&part).map_or(0, |m| m.len()) > size;
                failed = if grew { 1 } else { failed + 1 };
                if failed >= TRIES || e.is::<Final>() {
                    return Err(e.context(say!(
                        "{} se nepodařilo stáhnout",
                        "{} could not be downloaded",
                        name(file)
                    )));
                }
                on.doing(Text("Čekám na spojení", "Waiting for a connection"), file);
                tokio::time::sleep(Duration::from_secs(1 << failed.min(4))).await;
            }
        }
    }
    let to = folder.join(file.to);
    match file.unpack {
        Unpack::No => fs::rename(&part, &to)?,
        Unpack::All(_) => {
            on.doing(Text("Rozbaluji", "Unpacking"), file);
            unpack(&part, &to, None, &file.proof(folder))?;
            fs::remove_file(&part)?;
        }
        Unpack::One(wanted) => {
            on.doing(Text("Rozbaluji", "Unpacking"), file);
            unpack(&part, &to, Some(wanted), &file.proof(folder))?;
            fs::remove_file(&part)?;
        }
    }
    let proof = file.proof(folder);
    ensure!(
        proof.is_file(),
        say!(
            "v archivu {} chybí program",
            "the program is missing from the archive {}",
            name(file)
        )
    );
    Ok(())
}

/// Chyba, u které další pokus nepomůže.
#[derive(Debug)]
struct Final(String);

impl std::fmt::Display for Final {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Final {}

/// Otevře rozdělaný soubor tak, aby do něj nikdo další psát nemohl.
fn alone(part: &Path, append: bool) -> Result<fs::File> {
    let mut how = fs::OpenOptions::new();
    how.create(true)
        .write(true)
        .append(append)
        .truncate(!append);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        how.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    match how.open(part) {
        // Sdílení odepřel jiný program.
        Err(e) if e.raw_os_error() == Some(32) => bail!(Final(
            Text(
                "už ho stahuje jiné okno průvodce, nechte otevřené jen jedno",
                "another guide window is already downloading it, keep only one open",
            )
            .now()
            .into()
        )),
        opened => Ok(opened?),
    }
}

/// Dostahuje soubor do konce a vrátí jeho součet.
async fn attempt(
    http: &reqwest::Client,
    file: &File,
    part: &Path,
    on: &Progress,
    before: u64,
) -> Result<String> {
    let mut have = fs::metadata(part).map_or(0, |m| m.len());
    if have > file.size {
        fs::remove_file(part)?;
        have = 0;
    }
    let mut sum = Sha256::new();
    if have > 0 {
        on.doing(Text("Navazuji", "Resuming"), file);
        sum = hash(part, on, before)?.0;
    }
    if have == file.size {
        return Ok(hex(sum));
    }
    on.doing(Text("Stahuji", "Downloading"), file);
    let mut asked = http.get(file.url);
    if have > 0 {
        asked = asked.header(header::RANGE, format!("bytes={have}-"));
    }
    let mut answer = asked
        .send()
        .await
        .context(Text("server neodpovídá", "the server is not responding").now())?;
    match answer.status() {
        StatusCode::PARTIAL_CONTENT if have > 0 => {}
        // Server navazovat neumí, začne se znovu.
        StatusCode::OK => (have, sum) = (0, Sha256::new()),
        code if code.is_server_error() || code == StatusCode::TOO_MANY_REQUESTS => {
            bail!(say!(
                "server odpověděl {code}",
                "the server answered {code}"
            ))
        }
        code => bail!(Final(say!(
            "server odpověděl {code}",
            "the server answered {code}"
        ))),
    }
    let mut out = alone(part, have > 0)?;
    // Mezi součtem a otevřením mohl připsat druhý průvodce.
    ensure!(
        out.metadata()?.len() == have,
        Text(
            "soubor se mezitím změnil",
            "the file changed in the meantime"
        )
        .now()
    );
    while let Some(piece) = answer
        .chunk()
        .await
        .context(Text("spojení se přerušilo", "the connection was lost").now())?
    {
        ensure!(!on.is_stopped(), Text("zastaveno", "stopped").now());
        have += piece.len() as u64;
        if have > file.size {
            // Víc než slíbená velikost by jinak mohlo zaplnit disk.
            drop(out);
            fs::remove_file(part)?;
            bail!(Final(
                Text(
                    "soubor je větší, než má být",
                    "the file is larger than it should be",
                )
                .now()
                .into()
            ));
        }
        out.write_all(&piece)
            .context(Text("na disk nejde zapsat", "the drive cannot be written to").now())?;
        sum.update(&piece);
        on.at(before + have);
    }
    ensure!(
        have == file.size,
        Text("spojení se přerušilo", "the connection was lost").now()
    );
    out.sync_all()?;
    Ok(hex(sum))
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(end);
    path.with_file_name(name)
}

/// Dá nový soubor na místo starého. Běžící program přepsat nejde, přejmenovat ano.
fn put(new: &Path, target: &Path) -> std::io::Result<()> {
    if fs::rename(new, target).is_ok() {
        return Ok(());
    }
    // shortcut: odložený běžící soubor tu zůstane do dalšího rozbalení, uklízet ho hned, až bude vadit.
    let old = beside(target, ".stary");
    let _ = fs::remove_file(&old);
    fs::rename(target, &old)?;
    fs::rename(new, target).inspect_err(|_| {
        let _ = fs::rename(&old, target);
    })?;
    let _ = fs::remove_file(&old);
    Ok(())
}

/// Rozbalí celý archiv do složky, nebo jen soubor, jehož cesta končí na `wanted`. Na své místo
/// jdou soubory až nakonec a `proof` poslední, takže přerušené rozbalení nevypadá jako hotové.
fn unpack(archive: &Path, to: &Path, wanted: Option<&str>, proof: &Path) -> Result<()> {
    let fresh = beside(to, ".rozbaluje-se");
    if fresh.exists() {
        fs::remove_dir_all(&fresh)?;
    }
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        // Cesta ven ze složky se přeskočí.
        let Some(inside) = entry.enclosed_name().filter(|_| entry.is_file()) else {
            continue;
        };
        let new = fresh.join(&inside);
        let target = match wanted {
            None => to.join(inside),
            Some(end) => {
                let path = inside.to_string_lossy().replace('\\', "/");
                if path != end && !path.ends_with(&format!("/{end}")) {
                    continue;
                }
                to.to_path_buf()
            }
        };
        if let Some(dir) = new.parent() {
            fs::create_dir_all(dir)?;
        }
        std::io::copy(&mut entry, &mut fs::File::create(&new)?)?;
        done.push((new, target));
    }
    done.sort_by_key(|(_, target)| target == proof);
    for (new, target) in &done {
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)?;
        }
        put(new, target).with_context(|| {
            say!(
                "soubor {} nejde přepsat",
                "the file {} cannot be overwritten",
                target.display()
            )
        })?;
    }
    if fresh.exists() {
        fs::remove_dir_all(&fresh)?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::reply::{Lang, within};
    use std::io::Cursor;

    /// Průběh v daném stavu, jak by ho okno vidělo při stahování.
    pub(crate) fn showing(state: State) -> Progress {
        Progress(Arc::new(Mutex::new(Inner {
            state,
            ..Inner::default()
        })))
    }

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("luna-stahovani-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sha(data: &[u8]) -> &'static str {
        let mut sum = Sha256::new();
        sum.update(data);
        hex(sum).leak()
    }

    /// Server, který první odpovědi utne po `cut` bajtech. Vrátí i to, na co se ho kdo ptal.
    fn server(data: Vec<u8>, cut: usize, times: usize) -> (&'static str, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/soubor.bin", listener.local_addr().unwrap()).leak();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        // bez odpovědi: průvodce
        std::thread::spawn(move || {
            for (i, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let from: usize = head
                    .split("range: bytes=")
                    .nth(1)
                    .and_then(|r| r.split('-').next()?.parse().ok())
                    .unwrap_or(0);
                seen.lock().unwrap().push(format!("od {from}"));
                let rest = &data[from..];
                let code = if from > 0 { "206 Partial" } else { "200 OK" };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {code}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    rest.len()
                );
                let end = if i < times {
                    cut.min(rest.len())
                } else {
                    rest.len()
                };
                let _ = stream.write_all(&rest[..end]);
            }
        });
        (url, asked)
    }

    fn file(url: &'static str, data: &[u8], unpack: Unpack) -> File {
        File {
            url,
            to: "modely/pokus.bin",
            size: data.len() as u64,
            sha256: sha(data),
            unpack,
        }
    }

    #[tokio::test]
    async fn broken_download_continues() {
        let dir = folder("navazani");
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let (url, asked) = server(data.clone(), 100_000, 1);
        let wanted = file(url, &data, Unpack::No);
        let progress = Progress::default();
        one(&wanted, &dir, &progress).await.unwrap();
        assert_eq!(fs::read(dir.join(wanted.to)).unwrap(), data);
        let asked = asked.lock().unwrap().clone();
        assert_eq!(asked[0], "od 0");
        assert!(asked.len() == 2 && asked[1] != "od 0", "{asked:?}");
        let state = progress.get();
        assert_eq!((state.done, state.total), (300_000, 300_000));
        assert!(!state.running && state.problem.is_none());
        // Podruhé se už nikoho neptá.
        one(&wanted, &dir, &Progress::default()).await.unwrap();
        assert_eq!(asked.len(), 2);
        assert_eq!(Checked::load(&dir).ours().collect::<Vec<_>>(), [wanted.to]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn wrong_file_is_never_used() {
        let dir = folder("soucet");
        let (url, asked) = server(b"podvrh".to_vec(), 0, 0);
        let wanted = file(url, b"pravda", Unpack::No);
        let progress = Progress::default();
        let error = one(&wanted, &dir, &progress).await.unwrap_err();
        assert!(format!("{error:#}").contains("kontrolním součtem"));
        assert_eq!(asked.lock().unwrap().len(), 2);
        assert!(!dir.join(wanted.to).exists());
        assert!(progress.get().problem.is_some());
        // Větší soubor, než je v seznamu, se ani nedostahuje.
        let (url, _) = server(vec![7; 5000], 0, 0);
        let error = one(&file(url, b"kratky", Unpack::No), &dir, &progress).await;
        assert!(format!("{:#}", error.unwrap_err()).contains("větší"));
        fs::remove_dir_all(dir).unwrap();
    }

    /// Vlákno na pozadí mluví jazykem okna, které stahování spustilo.
    #[test]
    fn background_problem_keeps_the_language() {
        for (lang, name, part) in [
            (Lang::Cs, "chyba-cesky", "kontrolním součtem"),
            (Lang::En, "chyba-anglicky", "does not match its checksum"),
        ] {
            let dir = folder(name);
            let (url, _) = server(b"podvrh".to_vec(), 0, 0);
            let files = vec![file(url, b"pravda", Unpack::No)];
            let progress = Progress::default();
            within(lang, || {
                start(files, dir.clone(), progress.clone(), || ());
            });
            let since = Instant::now();
            while progress.get().running {
                assert!(since.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(10));
            }
            let problem = progress.get().problem.unwrap();
            assert!(problem.contains(part), "{problem}");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[tokio::test]
    async fn file_from_before_is_checked_and_not_owned() {
        let dir = folder("drivejsi");
        let (url, asked) = server(b"novy".to_vec(), 0, 0);
        let wanted = file(url, b"novy", Unpack::No);
        fs::create_dir_all(dir.join("modely")).unwrap();
        fs::write(dir.join(wanted.to), b"novy").unwrap();
        one(&wanted, &dir, &Progress::default()).await.unwrap();
        assert!(asked.lock().unwrap().is_empty());
        assert_eq!(Checked::load(&dir).ours().count(), 0);
        // Stejně velký, ale jiný soubor se stáhne znovu.
        fs::write(dir.join(wanted.to), b"star").unwrap();
        fs::write(dir.join(CHECKED), "{}").unwrap();
        one(&wanted, &dir, &Progress::default()).await.unwrap();
        assert_eq!(fs::read(dir.join(wanted.to)).unwrap(), b"novy");
        fs::remove_dir_all(dir).unwrap();
    }

    fn archive() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            ("balik/lib/knihovna.dll", "knihovna"),
            ("balik/jina-knihovna.dll", "jina"),
            ("program.exe", "program"),
            ("../venku.txt", "ven"),
        ] {
            zip.start_file(name, plain).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[tokio::test]
    async fn archives_are_unpacked_inside_only() {
        let dir = folder("archiv");
        let data = archive();
        let (url, _) = server(data.clone(), 0, 0);
        let whole = File {
            to: "programy/pokus",
            ..file(url, &data, Unpack::All("program.exe"))
        };
        one(&whole, &dir, &Progress::default()).await.unwrap();
        assert!(dir.join("programy/pokus/program.exe").is_file());
        assert!(!dir.join("programy/venku.txt").exists());
        let single = File {
            to: "hlasy/knihovna.dll",
            ..file(url, &data, Unpack::One("knihovna.dll"))
        };
        one(&single, &dir, &Progress::default()).await.unwrap();
        let read = fs::read_to_string(dir.join("hlasy/knihovna.dll")).unwrap();
        assert_eq!(read, "knihovna");
        // Žádný rozdělaný soubor nezůstal.
        let left = fs::read_dir(dir.join("programy")).unwrap().count();
        assert_eq!(left, 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn unpacked_program_of_someone_else_is_left_alone() {
        let dir = folder("cizi-program");
        let data = archive();
        let (url, asked) = server(data.clone(), 0, 0);
        let whole = File {
            to: "programy/pokus",
            ..file(url, &data, Unpack::All("program.exe"))
        };
        fs::create_dir_all(dir.join(whole.to)).unwrap();
        fs::write(whole.proof(&dir), "vlastní").unwrap();
        one(&whole, &dir, &Progress::default()).await.unwrap();
        assert!(asked.lock().unwrap().is_empty());
        assert_eq!(fs::read_to_string(whole.proof(&dir)).unwrap(), "vlastní");
        assert_eq!(Checked::load(&dir).ours().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    /// Přerušené rozbalení nevypadá jako hotové: program jde na místo až poslední.
    #[cfg(windows)]
    #[tokio::test]
    async fn interrupted_unpacking_does_not_look_finished() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("zpola");
        let data = archive();
        let (url, asked) = server(data.clone(), 0, 0);
        let whole = File {
            to: "programy/pokus",
            ..file(url, &data, Unpack::All("program.exe"))
        };
        let library = dir.join("programy/pokus/balik/lib/knihovna.dll");
        fs::create_dir_all(library.parent().unwrap()).unwrap();
        let mut only_me = fs::OpenOptions::new();
        only_me
            .create(true)
            .write(true)
            .truncate(true)
            .share_mode(0);
        let used = only_me.open(&library).unwrap();
        let error = one(&whole, &dir, &Progress::default()).await.unwrap_err();
        assert!(format!("{error:#}").contains("nejde přepsat"), "{error:#}");
        assert!(!whole.is_there(&dir));
        drop(used);
        // Stažený archiv zůstal, podruhé se jen rozbalí.
        one(&whole, &dir, &Progress::default()).await.unwrap();
        assert!(whole.is_there(&dir));
        assert_eq!(asked.lock().unwrap().len(), 1);
        assert_eq!(fs::read_dir(dir.join("programy")).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    /// Běžící program nejde přepsat, aktualizace ho proto odloží.
    #[cfg(windows)]
    #[test]
    fn running_program_is_replaced() {
        let dir = folder("bezici");
        fs::create_dir_all(&dir).unwrap();
        let (program, new) = (dir.join("program.exe"), dir.join("novy.exe"));
        let ping = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32/ping.exe");
        fs::copy(ping, &program).unwrap();
        fs::write(&new, "nový").unwrap();
        let mut runs = std::process::Command::new(&program)
            .args(["-n", "20", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert!(fs::File::create(&program).is_err(), "přepsat nejde");
        let done = put(&new, &program);
        runs.kill().unwrap();
        runs.wait().unwrap();
        done.unwrap();
        assert_eq!(fs::read_to_string(&program).unwrap(), "nový");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn two_wizards_do_not_write_into_one_file() {
        let dir = folder("dva-pruvodci");
        let data = vec![1; 5000];
        let (url, _) = server(data.clone(), 0, 0);
        let wanted = file(url, &data, Unpack::No);
        let part = partial(&wanted, &dir);
        fs::create_dir_all(part.parent().unwrap()).unwrap();
        let first = alone(&part, false).unwrap();
        let error = one(&wanted, &dir, &Progress::default()).await.unwrap_err();
        assert!(format!("{error:#}").contains("jiné okno"), "{error:#}");
        drop(first);
        one(&wanted, &dir, &Progress::default()).await.unwrap();
        // Soubor jiné velikosti neprojde, ani kdyby ho seznam znal.
        fs::write(dir.join(wanted.to), "zkrácený").unwrap();
        let mut checked = Checked::load(&dir);
        assert!(!checked.knows(&wanted, &dir));
        assert!(checked.add(&wanted, &dir, true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Opravdu stáhne součásti `LUNA_CASTI` (např. „hlas majitel“) do složky `LUNA_KAM`.
    #[test]
    #[ignore = "stahuje z internetu"]
    fn real_parts_are_downloaded() {
        use crate::{settings::Settings, setup::catalog};
        let to = PathBuf::from(std::env::var("LUNA_KAM").unwrap());
        let names = std::env::var("LUNA_CASTI").unwrap();
        let chosen: Vec<catalog::Part> = names
            .split_whitespace()
            .map(|n| serde_json::from_value(n.into()).unwrap())
            .collect();
        let mut s = Settings::default();
        let files = catalog::files(&chosen, &s);
        let progress = Progress::default();
        start(
            files.into_iter().copied().collect(),
            to.clone(),
            progress.clone(),
            || (),
        );
        while progress.get().running {
            std::thread::sleep(Duration::from_secs(5));
            println!("{:?} zbývá {:?}", progress.get(), progress.get().left());
        }
        assert_eq!(progress.get().problem, None);
        catalog::apply(&mut s, &chosen, &to);
        println!(
            "{} | {} | {}",
            s.hlas_slozka, s.mistni_model_server, s.poznat_hlas_model
        );
        assert!(chosen.iter().all(|p| p.is_there(&to, &s)));
    }

    #[tokio::test]
    async fn stop_is_not_a_problem_and_keeps_the_part() {
        let dir = folder("stop");
        let data = vec![1; 200_000];
        let (url, _) = server(data.clone(), 50_000, 100);
        let wanted = file(url, &data, Unpack::No);
        let progress = Progress::default();
        let (watched, there) = (progress.clone(), partial(&wanted, &dir));
        // bez odpovědi: průvodce
        std::thread::spawn(move || {
            while fs::metadata(&there).map_or(0, |m| m.len()) == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
            watched.stop();
        });
        assert!(one(&wanted, &dir, &progress).await.is_err());
        assert_eq!(progress.get().problem, None);
        assert!(partial(&wanted, &dir).exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
