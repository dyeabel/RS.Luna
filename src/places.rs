//! Složky a soubory uživatele a hledání na webu.

use anyhow::{Context, Result, bail};

use crate::{
    matcher::normalize,
    reply::{self, Lang},
    say,
};

/// Začátek slova, které složku pojmenuje, a její adresa ve Windows.
// jen česky: podle názvů se složky hledají, odpověď je překládá [`spoken_title`]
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

/// Název známé složky v řeči odpovědi. Vlastní složky a podsložky jsou jména beze změny.
pub fn spoken_title(title: &str) -> String {
    let (first, rest) = title.split_at(title.find(", ").unwrap_or(title.len()));
    // jen česky: podle českého názvu se hledá anglický
    let english = match first {
        "Stažené soubory" => "Downloads",
        "Dokumenty" => "Documents",
        "Obrázky" => "Pictures",
        "Hudba" => "Music",
        "Videa" => "Videos",
        "Plocha" => "Desktop",
        "Koš" => "Recycle Bin",
        "Snímky obrazovky" => "Screenshots",
        "Tento počítač" => "This PC",
        _ => return title.into(),
    };
    match reply::current() {
        Lang::Cs => title.into(),
        Lang::En => format!("{english}{rest}"),
    }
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

pub fn is_picture(path: &str) -> bool {
    let end = path.rsplit('.').next().unwrap_or_default().to_lowercase();
    ["jpg", "jpeg", "png", "gif", "webp", "heic", "bmp"].contains(&end.as_str())
}

/// Jméno, které v žádné složce nic nepřepíše ani neodkáže jinam.
pub fn file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        // Obrácený směr písma umí z „exe“ udělat na pohled „txt“.
        .filter(|c| !c.is_control() && !matches!(c, '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if r#"<>:"|?*"#.contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    let (stem, end) = match clean.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && end.chars().count() <= 10 => {
            (stem, format!(".{end}"))
        }
        _ => (clean, String::new()),
    };
    let stem: String = stem.chars().take(100).collect();
    // „con.txt“ by Windows vzaly jako zařízení.
    let first = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let device = ["con", "prn", "aux", "nul"].contains(&first.as_str())
        || ["com", "lpt"].iter().any(|d| {
            first
                .strip_prefix(d)
                .is_some_and(|n| n.chars().count() == 1)
        });
    match stem.as_str() {
        "" => format!("soubor{end}"),
        stem if device => format!("_{stem}{end}"),
        stem => format!("{stem}{end}"),
    }
}

/// Uloží soubor do složky a nikdy přitom nepřepíše jiný. Vrátí celou cestu.
pub fn save(folder: &std::path::Path, name: &str, data: &[u8]) -> Result<std::path::PathBuf> {
    use std::io::Write;
    let name = file_name(name);
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) => (stem, format!(".{end}")),
        None => (name.as_str(), String::new()),
    };
    for number in 1..1000 {
        let path = folder.join(match number {
            1 => name.clone(),
            _ => format!("{stem} ({number}){end}"),
        });
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(data)?;
                // Stejná značka jako u souborů z internetu, Windows a Office jsou pak opatrnější.
                #[cfg(windows)]
                {
                    let mut mark = path.clone().into_os_string();
                    mark.push(":Zone.Identifier");
                    let _ = std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(e).context(say!("soubor nejde uložit", "the file cannot be saved"));
            }
        }
    }
    bail!(say!(
        "souborů s tím jménem je tam už moc",
        "there are already too many files with that name"
    ))
}

/// Složka stažených souborů, i když si ji uživatel přesunul.
#[cfg(windows)]
pub fn downloads_folder() -> Result<std::path::PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads).context(say!(
        "složku stažených souborů nevidím",
        "I don't see the downloads folder"
    ))
}

/// Složka, kterou Windows znají podle čísla, tam, kam si ji uživatel přesunul.
#[cfg(windows)]
pub(crate) fn known_folder(id: &windows_sys::core::GUID) -> Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHGetKnownFolderPath};
    let mut path = std::ptr::null_mut();
    // SAFETY: funkce vrátí řetězec ukončený nulou, který se potom uvolní.
    unsafe {
        let code = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path);
        if code < 0 {
            CoTaskMemFree(path.cast());
            bail!(say!(
                "Windows složku neznají ({code:#x})",
                "Windows does not know the folder ({code:#x})"
            ));
        }
        let length = (0..).take_while(|i| *path.add(*i) != 0).count();
        let folder = std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, length));
        CoTaskMemFree(path.cast());
        Ok(folder.into())
    }
}

#[cfg(windows)]
pub fn downloads() -> Result<Vec<crate::watch::Download>> {
    let files = std::fs::read_dir(downloads_folder()?).context(say!(
        "složku stažených souborů nejde přečíst",
        "the downloads folder cannot be read"
    ))?;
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
        bail!(say!("chybí název souboru", "the file name is missing"));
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
        .context(say!("hledání souboru", "searching for the file"))?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() || !is_safe_file(&path) {
        bail!(say!(
            "soubor „{query}“ mezi dokumenty nevidím",
            "I don't see the file “{query}” among your documents"
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_file_stays_in_its_folder() {
        for (name, clean) in [
            ("Faktura č. 5.pdf", "Faktura č. 5.pdf"),
            ("../../Startup/a.lnk", "a.lnk"),
            (r"C:\Windows\a.txt", "a.txt"),
            ("a.txt:skryte", "a.txt_skryte"),
            ("con.txt", "_con.txt"),
            ("COM1", "_COM1"),
            ("smlouva\u{202e}fdp.exe", "smlouvafdp.exe"),
            ("..", "soubor"),
            ("", "soubor"),
            (" a. ", "a"),
        ] {
            assert_eq!(file_name(name), clean, "{name}");
        }
        assert!(file_name(&format!("{}.pdf", "ř".repeat(500))).ends_with("ř.pdf"));
        let folder = std::env::temp_dir().join(format!("luna-ulozeni-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = save(&folder, "a.txt", b"1").unwrap();
        let second = save(&folder, "a.txt", b"2").unwrap();
        assert_eq!(std::fs::read(&first).unwrap(), b"1");
        assert_eq!(second, folder.join("a (2).txt"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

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
