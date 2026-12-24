//! Složky a soubory uživatele a hledání na webu.

use anyhow::{Context, Result, bail};

use crate::matcher::normalize;

/// Začátek slova, které složku pojmenuje, a její adresa ve Windows.
const FOLDERS: &[(&str, &str, &str)] = &[
    ("stazen", "Stažené soubory", "shell:Downloads"),
    ("download", "Stažené soubory", "shell:Downloads"),
    ("dokument", "Dokumenty", "shell:Personal"),
    ("obraz", "Obrázky", "shell:My Pictures"),
    ("fotk", "Obrázky", "shell:My Pictures"),
    ("fotek", "Obrázky", "shell:My Pictures"),
    ("hudb", "Hudba", "shell:My Music"),
    ("vide", "Videa", "shell:My Video"),
    ("ploch", "Plocha", "shell:Desktop"),
    ("kos", "Koš", "shell:RecycleBinFolder"),
    ("snim", "Snímky obrazovky", "shell:Screenshots"),
    ("screensh", "Snímky obrazovky", "shell:Screenshots"),
    ("pocitac", "Tento počítač", "shell:MyComputerFolder"),
];

/// Název a adresa složky podle toho, jak jí uživatel řekl.
pub fn folder(name: &str) -> Option<(&'static str, &'static str)> {
    let words = normalize(name);
    // „snímky obrazovky“ jsou snímky, ne obrázky.
    let first = words.iter().find_map(|w| {
        FOLDERS
            .iter()
            .find(|(start, ..)| w.starts_with(start))
            .map(|(_, title, target)| (*title, *target))
    });
    first.filter(|_| words.len() <= 4)
}

pub fn search_url(query: &str) -> String {
    let mut url = String::from("https://www.google.com/search?q=");
    for byte in query.trim().bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => url.push(byte as char),
            b' ' => url.push('+'),
            _ => url += &format!("%{byte:02X}"),
        }
    }
    url
}

/// Dokumenty, obrázky a média. Program ani skript se takhle nikdy nespustí.
const SAFE: &[&str] = &[
    "pdf", "txt", "md", "rtf", "doc", "docx", "odt", "xls", "xlsx", "ods", "csv", "ppt", "pptx",
    "odp", "jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "svg", "mp3", "flac", "wav", "m4a",
    "mp4", "mkv", "avi", "mov", "epub",
];

pub fn is_safe_file(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| SAFE.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Soubory ve složce stažených, i když si ji uživatel přesunul.
#[cfg(windows)]
pub fn downloads() -> Result<Vec<crate::watch::Download>> {
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
    };
    let mut path = std::ptr::null_mut();
    // SAFETY: funkce vrátí řetězec ukončený nulou, který se potom uvolní.
    let folder = unsafe {
        let code = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut path);
        if code < 0 {
            CoTaskMemFree(path.cast());
            bail!("složku stažených souborů nevidím");
        }
        let length = (0..).take_while(|i| *path.add(*i) != 0).count();
        let folder = std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, length));
        CoTaskMemFree(path.cast());
        folder
    };
    let files = std::fs::read_dir(folder).context("složku stažených souborů nejde přečíst")?;
    Ok(files
        .flatten()
        .filter_map(|f| {
            Some(crate::watch::Download {
                path: f.path(),
                modified: f.metadata().ok()?.modified().ok()?,
            })
        })
        .collect())
}

/// Najde soubor v rejstříku Windows podle slov v názvu, naposledy změněný první.
pub fn find_file(query: &str) -> Result<String> {
    // Jen písmena a číslice, takže se do dotazu nedá nic propašovat.
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        // Koncovka bývá skloňovaná: „fakturu“, „smlouvy“.
        .map(|w| match w.chars().count() {
            n @ 6.. => w.chars().take(n - 2).collect(),
            5 => w.chars().take(4).collect(),
            _ => w.to_string(),
        })
        .take(6)
        .collect();
    if words.is_empty() {
        bail!("chybí název souboru");
    }
    let names: Vec<_> = words
        .iter()
        .map(|w| format!("System.FileName LIKE '%{w}%'"))
        .collect();
    let kinds: Vec<_> = SAFE
        .iter()
        .map(|e| format!("System.FileExtension = '.{e}'"))
        .collect();
    let script = format!(
        r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$c = New-Object -ComObject ADODB.Connection
$c.Open("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';")
$r = $c.Execute("SELECT TOP 1 System.ItemPathDisplay FROM SYSTEMINDEX WHERE SCOPE='file:' AND {} AND ({}) ORDER BY System.DateModified DESC")
if (-not $r.EOF) {{ $r.Fields.Item(0).Value }}"#,
        names.join(" AND "),
        kinds.join(" OR ")
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .context("hledání souboru")?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() || !is_safe_file(&path) {
        bail!("soubor „{query}“ mezi dokumenty nevidím");
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_known_by_any_form() {
        for (said, title) in [
            ("stažené soubory", "Stažené soubory"),
            ("složku s dokumenty", "Dokumenty"),
            ("snímky obrazovky", "Snímky obrazovky"),
            ("koš", "Koš"),
        ] {
            assert_eq!(folder(said).map(|(t, _)| t), Some(title), "{said}");
        }
        assert_eq!(folder("spotify"), None);
    }

    #[test]
    fn search_is_encoded_and_programs_are_not_files() {
        assert!(search_url("levný stůl & židle").ends_with("levn%C3%BD+st%C5%AFl+%26+%C5%BEidle"));
        assert!(is_safe_file(r"C:\a\Smlouva.PDF"));
        for path in [
            r"C:\a\setup.exe",
            r"C:\a\x.pdf.js",
            r"C:\a\x.lnk",
            r"C:\a\x",
        ] {
            assert!(!is_safe_file(path), "{path}");
        }
        assert!(find_file("' ;").is_err());
        assert!(find_file("qzxwvy neexistuje").is_err());
    }
}
