//! Spouštění po přihlášení do Windows. Zapíná se v okně Luny.

use std::{io, path::Path, ptr::null, ptr::null_mut};

use anyhow::{Result, ensure};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError},
    System::{
        Registry::{
            HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
        },
        Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    },
};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Luna";
/// Dřívější jméno programu. Pod ním může být spouštění zapnuté ještě od starší verze.
const OLD_NAME: &str = "Jarvis";
/// Jméno zůstává i po přejmenování, aby se nová verze nespustila vedle starší.
const RUNNING: &str = r"Local\JarvisAsistent";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Příkaz, kterým Windows Lunu spustí. Pracovní složku určit nejde, proto celé cesty.
pub fn command(data: &Path, profiles: &Path) -> io::Result<String> {
    command_of(&std::env::current_exe()?, data, profiles)
}

pub fn command_of(program: &Path, data: &Path, profiles: &Path) -> io::Result<String> {
    Ok(format!(
        "\"{}\" asistent --na-pozadi --data \"{}\" --profily \"{}\"",
        program.display(),
        std::path::absolute(data)?.display(),
        std::path::absolute(profiles)?.display()
    ))
}

pub fn is_on() -> bool {
    is_set(KEY, NAME) || is_set(KEY, OLD_NAME)
}

/// Čím se Luna po přihlášení spouští.
pub fn startup_command() -> Option<String> {
    read(KEY, NAME).or_else(|| read(KEY, OLD_NAME))
}

/// Text z registru přihlášeného uživatele.
pub fn read(key: &str, name: &str) -> Option<String> {
    let mut text = vec![0u16; 2048];
    let mut bytes = size_of_val(text.as_slice()) as u32;
    // SAFETY: názvy jsou ukončené nulou a zapíše se nejvýš velikost pole.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let length = (bytes as usize / 2).saturating_sub(1);
    (code == 0).then(|| String::from_utf16_lossy(&text[..length]))
}

/// Číslo z registru přihlášeného uživatele.
pub fn read_number(key: &str, name: &str) -> Option<u32> {
    let mut number = 0u32;
    let mut bytes = 4;
    // SAFETY: názvy jsou ukončené nulou a zapíšou se nejvýš čtyři bajty.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut number).cast(),
            &mut bytes,
        )
    };
    (code == 0).then_some(number)
}

pub fn write_number(key: &str, name: &str, number: u32) -> Result<()> {
    // SAFETY: názvy jsou ukončené nulou a délka dat odpovídá.
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            REG_DWORD,
            (&raw const number).cast(),
            4,
        )
    };
    done(code)
}

/// Smaže klíč i se vším, co v něm je.
pub fn remove_key(key: &str) -> Result<()> {
    // SAFETY: název je ukončený nulou.
    match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => done(code),
    }
}

fn done(code: u32) -> Result<()> {
    ensure!(
        code == 0,
        "registr: {}",
        io::Error::from_raw_os_error(code as i32)
    );
    Ok(())
}

fn is_set(key: &str, name: &str) -> bool {
    // SAFETY: názvy jsou ukončené nulou, data se nečtou.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}

/// Prohlížeč, ve kterém Windows otevírají odkazy, názvem z nabídky Start.
pub fn default_browser() -> Option<&'static str> {
    let key = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";
    let mut text = [0u16; 128];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: názvy jsou ukončené nulou a zapíše se nejvýš velikost pole.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide("ProgId").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let length = (bytes as usize / 2).saturating_sub(1);
    let id = String::from_utf16_lossy(text.get(..length).filter(|_| code == 0)?);
    [
        ("Brave", "Brave"),
        ("Chrome", "Google Chrome"),
        ("MSEdge", "Microsoft Edge"),
        ("Firefox", "Firefox"),
        ("Opera", "Opera"),
        ("Vivaldi", "Vivaldi"),
    ]
    .into_iter()
    .find(|(start, _)| id.starts_with(start))
    .map(|(_, name)| name)
}

pub fn set(command: Option<&str>) -> Result<()> {
    write(KEY, NAME, command)?;
    write(KEY, OLD_NAME, None)
}

/// Převezme spouštění zapnuté ještě pod dřívějším jménem.
pub fn take_over(command: &str) -> Result<()> {
    match is_set(KEY, OLD_NAME) {
        true => set(Some(command)),
        false => Ok(()),
    }
}

pub fn write(key: &str, name: &str, command: Option<&str>) -> Result<()> {
    let (key, name) = (wide(key), wide(name));
    // SAFETY: texty jsou ukončené nulou a délka dat odpovídá.
    let code = unsafe {
        match command {
            Some(command) => {
                let data = wide(command);
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    size_of_val(data.as_slice()) as u32,
                )
            }
            None => match RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) {
                ERROR_FILE_NOT_FOUND => 0,
                code => code,
            },
        }
    };
    done(code)
}

/// Běží už Luna? Na rozdíl od [`is_first`] její místo nezabere.
pub fn is_running() -> bool {
    // SAFETY: název je ukončený nulou a získaný handle se hned zavře.
    unsafe {
        let handle = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(RUNNING).as_ptr());
        !handle.is_null() && CloseHandle(handle) != 0
    }
}

/// Dvě Luny by poslouchali i odpovídali najednou. Vrátí `false`, když už jeden běží.
pub fn is_first() -> bool {
    // SAFETY: název je ukončený nulou. Handle zůstává otevřený do konce programu schválně.
    unsafe {
        let handle = CreateMutexW(null(), 0, wide(RUNNING).as_ptr());
        handle.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "vypíše výchozí prohlížeč tohoto počítače"]
    fn browser_is_known() {
        println!("prohlížeč: {:?}", default_browser().unwrap());
    }

    #[test]
    fn registry_round_trip() {
        const KEY: &str = r"Software\LunaTest";
        let name = format!("t{}", std::process::id());
        assert!(!is_set(KEY, &name));
        write(KEY, &name, Some("\"x y\" z")).unwrap();
        assert!(is_set(KEY, &name));
        write(KEY, &name, None).unwrap();
        write(KEY, &name, None).unwrap();
        assert!(!is_set(KEY, &name));
    }

    #[test]
    fn command_has_full_paths() {
        let text = command(Path::new("data"), Path::new("profily")).unwrap();
        assert!(
            text.starts_with('"') && text.ends_with("\\profily\""),
            "{text}"
        );
        assert_eq!(text.matches(":\\").count(), 3, "{text}");
    }
}
