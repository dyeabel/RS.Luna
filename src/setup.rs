//! Instalace a průvodce celým nastavením. Okno k tomu je v [`crate::gui::wizard`].
//!
//! Instalační soubor je sama Luna: spuštěná mimo svou složku se nabídne k instalaci.

pub mod catalog;
pub mod download;
pub mod place;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{hex::Hex, pc, reply::Text, watchdog};
use catalog::{GB, Part};
use download::Progress;

/// Kde průvodce skončil. Leží vedle nastavení, aby šlo pokračovat i po restartu.
const FILE: &str = "pruvodce.toml";
/// Proměnná, podle které okno pozná, že už běží bez viditelné konzole.
pub const HIDDEN: &str = "LUNA_BEZ_KONZOLE"; // stejně: název proměnné
/// Model řeči, který umí česky a je dost rychlý.
pub const SPEECH_MODEL: &str = "parakeet_v3";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub hotovo: bool,
    pub krok: usize,
    pub slozka: String,
    pub casti: Vec<Part>,
}

impl Saved {
    pub fn load(data: &Path) -> Option<Self> {
        toml::from_str(&fs::read_to_string(data.join(FILE)).ok()?).ok()
    }

    pub fn save(&self, data: &Path) -> Result<()> {
        fs::create_dir_all(data)?;
        fs::write(data.join(FILE), toml::to_string(self)?)
            .context(Text("průběh nejde uložit", "the progress cannot be saved").now())
    }
}

/// Zůstal průvodce rozdělaný? Kdo ho nikdy neotevřel, toho se netýká.
pub fn is_unfinished(data: &Path) -> bool {
    Saved::load(data).is_some_and(|s| !s.hotovo)
}

/// Prošel uživatel průvodcem až do konce?
pub fn is_finished(data: &Path) -> bool {
    Saved::load(data).is_some_and(|s| s.hotovo)
}

/// Jmenuje se program jako instalace? Pak se nehledá Luna v okolí.
pub fn is_installer(program: &Path) -> bool {
    let name = program.file_stem().unwrap_or_default().to_string_lossy();
    name.to_lowercase().contains("instal") && !name.eq_ignore_ascii_case("luna-odinstalace")
}

/// Co se o počítači zjistí předem, aby průvodce vybral rozumně.
#[derive(Debug, Clone)]
pub struct Machine {
    pub card: Option<pc::Card>,
    pub ram: u64,
    pub disks: Vec<Drive>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    pub letter: char,
    pub free: u64,
    pub fast: Option<bool>,
}

impl Machine {
    pub fn look() -> Self {
        Self {
            card: pc::card(),
            ram: pc::ram(),
            disks: pc::disks()
                .into_iter()
                .map(|d| Drive {
                    letter: d.letter,
                    free: d.free,
                    fast: pc::is_fast(d.letter),
                })
                .collect(),
        }
    }

    pub fn card_memory(&self) -> u64 {
        self.card.as_ref().map_or(0, |c| c.memory)
    }

    pub fn recommended(&self) -> Vec<Part> {
        let card = self.card_memory();
        Part::ALL
            .into_iter()
            .filter(|p| p.is_recommended(card))
            .collect()
    }

    /// Kam s modely: na rychlý disk, na kterém zbude nejvíc místa. Pomalý jen z nouze.
    pub fn models_folder(&self) -> PathBuf {
        let best = self
            .disks
            .iter()
            .max_by_key(|d| (d.fast != Some(false) && d.free > 30 * GB, d.free));
        match best {
            // Do kořene systémového disku obyčejný uživatel psát nesmí.
            Some(d) if !is_system(d.letter) => PathBuf::from(format!(r"{}:\Luna-modely", d.letter)),
            _ => place::default_home().with_file_name("Luna-modely"), // stejně: název složky
        }
    }

    pub fn drive_of(&self, folder: &Path) -> Option<&Drive> {
        let letter = folder.to_str()?.chars().next()?.to_ascii_uppercase();
        self.disks.iter().find(|d| d.letter == letter)
    }
}

fn is_system(letter: char) -> bool {
    std::env::var("SystemDrive") // stejně: název proměnné
        .is_ok_and(|d| d.starts_with(letter))
}

/// V jakém stavu je přepis řeči.
#[derive(Debug, Clone, PartialEq)]
pub enum Speech {
    Missing,
    Off,
    NoModel,
    Ready,
    Problem(String),
}

pub fn speech() -> Speech {
    let hex = Hex::new(None);
    if !hex.is_installed() {
        return Speech::Missing;
    }
    if hex.is_off() {
        return Speech::Off;
    }
    match hex.has_model() {
        Ok(false) => Speech::NoModel,
        Err(e) => Speech::Problem(format!("{e:#}")),
        Ok(true) => match hex.check() {
            Ok(()) => Speech::Ready,
            Err(e) => Speech::Problem(format!("{e:#}")),
        },
    }
}

/// Stáhne instalaci Hexu, ověří ji a spustí. Dál ji vede Hex sám ve svém okně.
pub async fn install_hex(folder: &Path, progress: &Progress) -> Result<()> {
    download::one(&catalog::HEX, folder, progress).await?;
    let installer = catalog::HEX.proof(folder);
    let done = crate::reply::spawn_blocking(move || {
        let status = Command::new(&installer).status().context(
            Text(
                "instalaci Hexu nejde spustit",
                "the Hex installer cannot be started",
            )
            .now(),
        );
        let _ = fs::remove_file(installer);
        status
    });
    let status = done.await??;
    ensure!(
        status.success() || Hex::new(None).is_installed(),
        Text(
            "instalace Hexu se nedokončila",
            "the Hex installation was not finished",
        )
        .now()
    );
    Ok(())
}

/// Příkaz na přihlášení ke Claudovi. Otevře vlastní okno a prohlížeč, heslo Luna nevidí.
pub async fn sign_in(folder: &Path, progress: &Progress) -> Result<()> {
    download::one(&catalog::ANT, folder, progress).await?;
    let mut command = Command::new(catalog::ANT.proof(folder));
    command.args(["auth", "login"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    }
    let status = crate::reply::spawn_blocking(move || command.status())
        .await?
        .context(Text("přihlášení nejde spustit", "the sign-in cannot be started").now())?;
    ensure!(
        status.success(),
        Text("přihlášení se nedokončilo", "the sign-in was not finished").now()
    );
    Ok(())
}

/// Je Claude připojený? Dotaz nic nestojí.
pub async fn claude(model: &str) -> Result<()> {
    let client = anthropic::Client::from_env().map_err(|e| anyhow::anyhow!("{e}"))?;
    let asked = crate::brain::check(&client, model);
    tokio::time::timeout(Duration::from_secs(20), asked)
        .await
        .context(Text("Claude neodpovídá", "Claude is not responding").now())?
}

/// Okno Windows na výběr složky. `None`, když ho uživatel zavře.
pub fn choose_folder() -> Result<Option<PathBuf>> {
    use windows::Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH},
    };
    // SAFETY: COM je zapnutý po celou dobu, co dialog žije, a text cesty se po přečtení uvolní.
    // Volá se z vlastního vlákna, které jinak COM nepoužívá.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let ask = || -> windows::core::Result<Option<PathBuf>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS)?;
            if dialog.Show(None).is_err() {
                return Ok(None);
            }
            let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let text = path.to_string();
            CoTaskMemFree(Some(path.as_ptr().cast()));
            Ok(text.ok().map(PathBuf::from))
        };
        let chosen = ask();
        CoUninitialize();
        Ok(chosen?)
    }
}

/// Otevře průvodce jako samostatný program. Běžící Luna si změny nastavení načte sama.
pub fn open_wizard(data: &Path) -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["pruvodce", "--data"])
        .arg(std::path::absolute(data)?)
        .env(HIDDEN, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    watchdog::without_console(&mut command).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(card: u64, disks: &[(char, u64, Option<bool>)]) -> Machine {
        Machine {
            card: (card > 0).then(|| pc::Card {
                name: "Karta".into(),
                memory: card * GB,
            }),
            ram: 32 * GB,
            disks: disks
                .iter()
                .map(|(letter, free, fast)| Drive {
                    letter: *letter,
                    free: free * GB,
                    fast: *fast,
                })
                .collect(),
        }
    }

    #[test]
    fn models_go_to_a_fast_disk_with_space() {
        let slow_big = machine(12, &[('E', 900, Some(false)), ('F', 200, Some(true))]);
        assert_eq!(slow_big.models_folder(), Path::new(r"F:\Luna-modely"));
        // Na rychlý se nevejdou.
        let full = machine(12, &[('E', 900, Some(false)), ('F', 5, Some(true))]);
        assert_eq!(full.models_folder(), Path::new(r"E:\Luna-modely"));
        let system = std::env::var("SystemDrive").unwrap().remove(0);
        let single = machine(12, &[(system, 500, Some(true))]);
        assert!(
            single
                .models_folder()
                .starts_with(place::default_home().parent().unwrap())
        );
        assert_eq!(slow_big.drive_of(Path::new(r"f:\x")).unwrap().letter, 'F');
    }

    #[test]
    fn progress_survives_a_restart() {
        let data = std::env::temp_dir().join(format!("luna-pruvodce-{}", std::process::id()));
        assert!(!is_unfinished(&data) && !is_finished(&data));
        let mut saved = Saved {
            krok: 3,
            slozka: r"F:\Luna".into(),
            casti: vec![Part::Hlas, Part::Kresleni],
            ..Saved::default()
        };
        saved.save(&data).unwrap();
        assert_eq!(Saved::load(&data), Some(saved.clone()));
        assert!(is_unfinished(&data));
        saved.hotovo = true;
        saved.save(&data).unwrap();
        assert!(is_finished(&data) && !is_unfinished(&data));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn installer_is_known_by_its_name() {
        for (name, is) in [
            ("Luna-instalace.exe", true),
            ("luna-instalace (1).exe", true),
            ("luna.exe", false),
            (place::REMOVER, false),
        ] {
            assert_eq!(is_installer(Path::new(name)), is, "{name}");
        }
    }

    #[test]
    #[ignore = "vypíše, co se zjistí o tomto počítači"]
    fn this_machine_is_known() {
        let machine = Machine::look();
        println!("{machine:#?}\n{:?}", machine.recommended());
        println!("{}\n{:?}", machine.models_folder().display(), speech());
        println!("nainstalovaná: {:?}", place::installed());
    }
}
