//! Kam se Luna nainstaluje a jak se zase odinstaluje. Všechno patří jednomu uživateli, takže
//! není potřeba správce počítače.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};

use super::download::{CHECKED, Checked};
use crate::{autostart, reply::Text, say, tray, watchdog};

pub const PROGRAM: &str = "luna.exe";
/// Minulá verze, kdyby nová zlobila.
const PREVIOUS: &str = "luna-predchozi.exe";
// stejně: klíč v registru
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Luna";
const EXAMPLE: &str = include_str!("../../profily/ukazka.toml");
/// Jméno odinstalace v dočasné složce. Podle něj se pozná, že už neběží z místa, které maže.
pub const REMOVER: &str = "luna-odinstalace.exe";

// stejně: složky Windows
pub fn default_home() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    local.join("Programs").join("Luna")
}

/// Kde už Luna nainstalovaná je.
pub fn installed() -> Option<PathBuf> {
    let home = PathBuf::from(autostart::read(ENTRY, "InstallLocation")?); // stejně: registr
    home.join(PROGRAM).is_file().then_some(home)
}

/// Dá se do složky instalovat? Vrátí důvod, proč ne.
pub fn refusal(home: &Path) -> Option<Text> {
    if !home.is_absolute() {
        return Some(Text(
            "Napište celou cestu, třeba D:\\Luna.",
            "Enter the full path, for example D:\\Luna.",
        ));
    }
    if home.parent().is_none() {
        return Some(Text(
            "Vyberte složku, ne celý disk.",
            "Choose a folder, not a whole drive.",
        ));
    }
    if home.is_file() {
        return Some(Text(
            "Tohle je soubor, ne složka.",
            "This is a file, not a folder.",
        ));
    }
    // Do cizí složky by se namíchaly naše soubory k jejím.
    let foreign = fs::read_dir(home).is_ok_and(|mut inside| inside.next().is_some())
        && !home.join(PROGRAM).exists()
        && !home.join("data/nastaveni.toml").exists();
    foreign.then_some(Text(
        "Ve složce už něco je. Vyberte prázdnou nebo novou.",
        "The folder already has something in it. Choose an empty or a new one.",
    ))
}

/// Zkopíruje program, založí složku her, zástupce v nabídce Start a záznam pro odinstalaci.
/// Data a nastavení nechá, jak jsou.
pub fn install(home: &Path) -> Result<()> {
    if let Some(why) = refusal(home) {
        anyhow::bail!(why.now());
    }
    let source = std::env::current_exe()?;
    copy_program(&source, home)?;
    shortcut(&start_menu()?, &home.join(PROGRAM))
        .context(Text("zástupce v nabídce Start", "the shortcut in the Start menu").now())?;
    register(ENTRY, home)
}

fn copy_program(source: &Path, home: &Path) -> Result<()> {
    fs::create_dir_all(home.join("data")).with_context(|| {
        say!(
            "složku {} nejde vytvořit",
            "the folder {} cannot be created",
            home.display()
        )
    })?;
    let target = home.join(PROGRAM);
    let same =
        fs::canonicalize(&target).is_ok_and(|t| fs::canonicalize(source).is_ok_and(|s| s == t));
    if !same {
        let new = home.join("luna-nova.exe");
        fs::copy(source, &new)
            .context(Text("program nejde zkopírovat", "the program cannot be copied").now())?;
        if target.exists() {
            let old = home.join(PREVIOUS);
            let _ = fs::remove_file(&old);
            fs::rename(&target, old).context(
                Text(
                    "běžící Lunu nejde vyměnit, ukončete ji",
                    "the running Luna cannot be replaced, quit her",
                )
                .now(),
            )?;
        }
        fs::rename(new, target)?;
    }
    let example = home.join("profily").join("ukazka.toml");
    if !example.exists() {
        fs::create_dir_all(home.join("profily"))?;
        fs::write(example, EXAMPLE)?;
    }
    Ok(())
}

fn start_menu() -> Result<PathBuf> {
    let roaming =
        std::env::var_os("APPDATA") // stejně: název proměnné
            .context(Text("chybí složka APPDATA", "the APPDATA folder is missing").now())?;
    Ok(PathBuf::from(roaming).join(r"Microsoft\Windows\Start Menu\Programs\Luna.lnk")) // stejně: cesta
}

/// Zástupce programu v nabídce Start.
fn shortcut(link: &Path, program: &Path) -> Result<()> {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistFile,
            },
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    let (link, program) = (link.to_path_buf(), program.to_path_buf());
    let about = Text("Hlasová asistentka", "Voice assistant").now();
    // Vlastní vlákno, ať se COM nepere s tím, jak ho používá okno.
    // bez odpovědi: instalace
    let made = std::thread::spawn(move || -> Result<()> {
        // SAFETY: COM je v tomto vlákně zapnutý po celou dobu, co objekt žije, a texty přežijí
        // volání.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let make = || -> Result<()> {
                let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                shell.SetPath(&HSTRING::from(program.as_path()))?;
                if let Some(home) = program.parent() {
                    shell.SetWorkingDirectory(&HSTRING::from(home))?;
                }
                shell.SetDescription(&HSTRING::from(about))?;
                let file: IPersistFile = shell.cast()?;
                file.Save(&HSTRING::from(link.as_path()), true)?;
                Ok(())
            };
            let made = make();
            CoUninitialize();
            made
        }
    });
    made.join().map_err(|_| {
        anyhow::anyhow!(
            Text(
                "zástupce se nepodařilo vytvořit",
                "the shortcut could not be created",
            )
            .now()
        )
    })?
}

/// Záznam pro Nastavení Windows → Aplikace.
fn register(key: &str, home: &Path) -> Result<()> {
    let program = home.join(PROGRAM).display().to_string();
    // stejně: názvy hodnot v registru
    for (name, value) in [
        ("DisplayName", "Luna".into()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
        ("Publisher", "Luna".into()),
        ("DisplayIcon", program.clone()),
        ("InstallLocation", home.display().to_string()),
        ("UninstallString", format!("\"{program}\" odinstaluj")),
        ("ModifyPath", format!("\"{program}\" pruvodce")),
    ] {
        autostart::write(key, name, Some(&value))?;
    }
    autostart::write_number(key, "NoRepair", 1) // stejně: název hodnoty v registru
}

/// Příkaz, kterým se Luna spouští po přihlášení. Program leží u svých dat, jen při vývoji jinde.
pub fn startup(home: &Path) -> std::io::Result<String> {
    let program = home.join(PROGRAM);
    let program = match program.is_file() {
        true => program,
        false => std::env::current_exe()?,
    };
    autostart::command_of(&program, &home.join("data"), &home.join("profily"))
}

/// Spustí nainstalovanou Lunu. Sama si řekne o konzoli nebo o život na pozadí.
pub fn launch(home: &Path) -> Result<()> {
    let mut command = Command::new(home.join(PROGRAM));
    command.current_dir(home);
    watchdog::without_console(&mut command)
        .spawn()
        .context(Text("Lunu nejde spustit", "Luna cannot be started").now())?;
    Ok(())
}

/// Požádá běžící Lunu, ať skončí, a počká na ni. Starší verze o žádosti neví.
pub fn quit_running(patience: Duration) -> bool {
    let start = Instant::now();
    if autostart::is_running() {
        tray::quit_running();
    }
    while autostart::is_running() {
        if start.elapsed() > patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Běží program právě z téhle složky? Windows ho pak nedovolí přepsat.
pub fn is_in_use(home: &Path) -> bool {
    let program = home.join(PROGRAM);
    program.exists() && fs::OpenOptions::new().append(true).open(program).is_err()
}

/// Co se má při odinstalaci smazat kromě programu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remove {
    /// Rozhovory, paměť, úkoly a nastavení.
    pub data: bool,
    /// Modely, které Luna sama stáhla.
    pub models: bool,
}

/// Odinstaluje Lunu. Maže jen to, co sama vytvořila, cizí soubory ve složkách zůstanou.
pub fn uninstall(home: &Path, models: Option<&Path>, what: Remove) -> Result<()> {
    ensure!(
        home.join(PROGRAM).is_file(),
        say!(
            "ve složce {} Luna není",
            "Luna is not in the folder {}",
            home.display()
        )
    );
    remove_files(home, models, what)?;
    let ours = |name: &str| {
        autostart::startup_command()
            .is_some_and(|c| c.to_lowercase().contains(&name.to_lowercase()))
    };
    // Spouštění může patřit jiné Luně, třeba té, na které se vyvíjí.
    if ours(&home.join(PROGRAM).display().to_string()) {
        autostart::set(None)?;
    }
    if installed().is_none() {
        let _ = fs::remove_file(start_menu()?);
        autostart::remove_key(ENTRY)?;
    }
    Ok(())
}

fn remove_files(home: &Path, models: Option<&Path>, what: Remove) -> Result<()> {
    if let Some(folder) = models.filter(|_| what.models) {
        let checked = Checked::load(folder);
        for path in checked.ours() {
            let path = folder.join(path);
            // Rozbalené programy mají vlastní složku, do které nic jiného nepatří.
            let gone = match path.is_dir() {
                true => fs::remove_dir_all(&path),
                false => fs::remove_file(&path),
            };
            // Seznam i program zůstanou, takže to půjde zkusit znovu.
            gone.or_else(|e| if path.exists() { Err(e) } else { Ok(()) })
                .with_context(|| {
                    say!(
                        "{} nejde smazat, něco ho používá",
                        "{} cannot be deleted, something is using it",
                        path.display()
                    )
                })?;
            remove_empty(path.parent(), folder);
        }
        let _ = fs::remove_file(folder.join(CHECKED));
        let _ = fs::remove_dir(folder);
    }
    if what.data {
        let data = home.join("data");
        if data.exists() {
            fs::remove_dir_all(&data)
                .context(Text("data nejde smazat", "the data cannot be deleted").now())?;
        }
    }
    let example = home.join("profily").join("ukazka.toml");
    if fs::read_to_string(&example).is_ok_and(|text| text == EXAMPLE) {
        let _ = fs::remove_file(example);
        let _ = fs::remove_dir(home.join("profily"));
    }
    let _ = fs::remove_file(home.join(PREVIOUS));
    fs::remove_file(home.join(PROGRAM)).context(
        Text(
            "program nejde smazat, asi ještě běží",
            "the program cannot be deleted, it is probably still running",
        )
        .now(),
    )?;
    let _ = fs::remove_dir(home);
    Ok(())
}

/// Smaže prázdné složky od `from` nahoru, ale nejvýš po `top`.
fn remove_empty(from: Option<&Path>, top: &Path) {
    let mut at = from;
    while let Some(dir) = at.filter(|d| *d != top && d.starts_with(top)) {
        if fs::remove_dir(dir).is_err() {
            return;
        }
        at = dir.parent();
    }
}

/// Program nemůže smazat sám sebe, odinstalace proto poběží z kopie v dočasné složce.
pub fn move_out(home: &Path) -> Result<bool> {
    let me = std::env::current_exe()?;
    if me.file_name().is_some_and(|n| n == REMOVER) {
        return Ok(false);
    }
    let copy = std::env::temp_dir().join(REMOVER);
    fs::copy(&me, &copy).context(
        Text(
            "odinstalaci nejde připravit",
            "the uninstall cannot be prepared",
        )
        .now(),
    )?;
    let mut command = Command::new(copy);
    command.args(["odinstaluj", "--odkud"]).arg(home);
    command.current_dir(std::env::temp_dir());
    watchdog::without_console(&mut command).spawn()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_leads_to_a_program_that_exists() {
        let home = std::env::temp_dir().join(format!("luna-startup-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let here = std::env::current_exe().unwrap();
        let command = startup(&home).unwrap();
        assert!(command.contains(here.to_str().unwrap()), "{command}");
        fs::write(home.join(PROGRAM), "").unwrap();
        let command = startup(&home).unwrap();
        assert!(!command.contains(here.to_str().unwrap()), "{command}");
        assert!(command.contains(home.join(PROGRAM).to_str().unwrap()));
        fs::remove_dir_all(home).unwrap();
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("luna-misto-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn update_keeps_data_and_the_previous_program() {
        let dir = folder("aktualizace");
        let (home, source) = (dir.join("Luna"), dir.join("instalace.exe"));
        write(source.clone(), "verze 1");
        copy_program(&source, &home).unwrap();
        write(home.join("data/nastaveni.toml"), "moje");
        write(home.join("profily/ukazka.toml"), "upravená");
        write(source.clone(), "verze 2");
        copy_program(&source, &home).unwrap();
        let read = |name: &str| fs::read_to_string(home.join(name)).unwrap();
        assert_eq!(
            (read(PROGRAM), read(PREVIOUS)),
            ("verze 2".into(), "verze 1".into())
        );
        assert_eq!(read("data/nastaveni.toml"), "moje");
        assert_eq!(read("profily/ukazka.toml"), "upravená");
        // Instalace sama ze sebe program nezničí.
        copy_program(&home.join(PROGRAM), &home).unwrap();
        assert_eq!(read(PROGRAM), "verze 2");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn foreign_folder_is_refused() {
        let dir = folder("cizi");
        assert_eq!(refusal(&dir), None);
        write(dir.join("dopis.txt"), "můj");
        assert!(refusal(&dir).is_some());
        assert!(refusal(Path::new("Luna")).is_some());
        assert!(refusal(Path::new("C:\\")).is_some());
        write(dir.join("data/nastaveni.toml"), "");
        assert_eq!(refusal(&dir), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn uninstall_touches_only_our_files() {
        let dir = folder("odinstalace");
        let (home, models) = (dir.join("Luna"), dir.join("modely"));
        let source = dir.join("instalace.exe");
        write(source.clone(), "program");
        copy_program(&source, &home).unwrap();
        write(home.join("data/jarvis.db"), "paměť");
        write(models.join("modely/nas.gguf"), "model");
        write(models.join("modely/cizi.gguf"), "model");
        write(models.join("programy/llama/llama-server.exe"), "program");
        write(
            models.join(CHECKED),
            r#"{"modely/nas.gguf":{"sha256":"","size":1,"changed":1,"ours":true},
                "programy/llama":{"sha256":"","size":1,"changed":1,"ours":true},
                "modely/cizi.gguf":{"sha256":"","size":1,"changed":1,"ours":false}}"#,
        );
        let what = Remove {
            data: false,
            models: true,
        };
        remove_files(&home, Some(&models), what).unwrap();
        assert!(home.join("data/jarvis.db").exists());
        assert!(!home.join(PROGRAM).exists() && !home.join("profily").exists());
        assert!(!models.join("modely/nas.gguf").exists());
        assert!(models.join("modely/cizi.gguf").exists());
        assert!(!models.join("programy").exists());
        // Podruhé i s daty, pak po Luně nic nezůstane.
        copy_program(&source, &home).unwrap();
        let what = Remove { data: true, ..what };
        remove_files(&home, None, what).unwrap();
        assert!(!home.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shortcut_is_described_in_the_application_language() {
        use crate::reply::{Lang, within};
        let dir = folder("popis");
        write(dir.join(PROGRAM), "program");
        let link = dir.join("Luna.lnk");
        for (lang, about) in [
            (Lang::Cs, "Hlasová asistentka"),
            (Lang::En, "Voice assistant"),
        ] {
            within(lang, || shortcut(&link, &dir.join(PROGRAM))).unwrap();
            let about: Vec<u8> = about.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let made = fs::read(&link).unwrap();
            assert!(made.windows(about.len()).any(|w| w == about), "{lang:?}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shortcut_and_registry_entry_are_made() {
        let dir = folder("zastupce");
        write(dir.join(PROGRAM), "program");
        let link = dir.join("Luna.lnk");
        shortcut(&link, &dir.join(PROGRAM)).unwrap();
        assert!(fs::metadata(&link).unwrap().len() > 100);
        let key = format!(r"Software\LunaZkouska{}", std::process::id());
        register(&key, &dir).unwrap();
        let read = autostart::read(&key, "InstallLocation");
        assert_eq!(read, Some(dir.display().to_string()));
        autostart::remove_key(&key).unwrap();
        assert_eq!(autostart::read(&key, "InstallLocation"), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
