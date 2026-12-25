//! Kreslení obrázků v počítači: stable-diffusion.cpp s modelem Z-Image-Turbo.
//!
//! S místním modelem se na kartu nevejdou oba. Běžný model proto nejdřív převede přání do
//! angličtiny, na dobu kreslení kartu uvolní a potom se načte zpátky.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};

use crate::{matcher::normalize, router::Router, settings::Settings};

const TIMEOUT: Duration = Duration::from_secs(420);

#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    /// Co nakreslit, tak jak to uživatel řekl. Prázdné: neřekl to.
    pub what: String,
    pub size: (u32, u32),
    /// „Nakresli ještě jeden“: totéž znovu a jinak.
    pub again: bool,
}

/// Rozměry podle toho, k čemu obrázek je.
pub fn size(text: &str) -> (u32, u32) {
    let said = normalize(text).join(" ");
    let has = |any: &[&str]| any.iter().any(|a| said.contains(a));
    if has(&[
        "na sirku",
        "sirokouhl",
        "tapet",
        "na plochu",
        "pozadi plochi",
    ]) {
        (1344, 768)
    } else if has(&["na visku", "na mobil", "na telefon", "plakat"]) {
        (832, 1216)
    } else {
        (1024, 1024)
    }
}

/// „Nakresli mi draka nad Prahou“, „vygeneruj obrázek kočky na výšku“.
pub fn wanted(text: &str) -> Option<Wish> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let is = |i: usize, any: &[&str]| words.get(i).is_some_and(|w| any.contains(&w.as_str()));
    const PICTURE: &[&str] = &[
        "obrazek",
        "obrazky",
        "obrazki",
        "ilustraci",
        "kresbu",
        "malbu",
    ];
    const KIND: &[&str] = &[
        "tapetu",
        "plakat",
        "logo",
        "ikonu",
        "pozadi",
        "fotku",
        "fotografii",
    ];
    const POLITE: &[&str] = &[
        "luno", "luna", "prosim", "muzes", "mi", "nam", "nejaky", "nejaki",
    ];
    let mut at = 0;
    while is(at, POLITE) {
        at += 1;
    }
    let draws = is(
        at,
        &[
            "nakresli", "nakreslit", "nakreslis", "namaluj", "namalovat", "namalujes", "vikresli",
        ],
    )
        // Přepis si poslední hlásku přidá: „Nakreslil mi kolibříka“, „Namalují sovu“.
        || is(
            at,
            &["nakreslil", "nakreslim", "namaluje", "namaluji", "namaluju"],
        ) && !text.trim_end().ends_with('?')
            && !words.iter().any(|w| ["jsem", "jsi", "sem", "si"].contains(&w.as_str()));
    let makes = is(
        at,
        &[
            "vigeneruj",
            "vigenerovat",
            "vigeneruje",
            "vigenerujte",
            "vigenerujme",
            "vigeneruji",
            "nageneruj",
            "generuj",
            "generujme",
        ],
    );
    let does = is(
        at,
        &[
            "vitvor", "vitvorit", "vitvori", "vitvorim", "udelej", "virob",
        ],
    );
    if !draws && !makes && !does {
        return wished(&raw, &words, at);
    }
    at += 1;
    while is(at, POLITE) {
        at += 1;
    }
    let again = |i: usize| {
        is(
            i,
            &[
                "dalsi", "jeste", "jeden", "znovu", "to", "jinak", "jini", "ho",
            ],
        )
    };
    let mut end = at;
    while again(end) {
        end += 1;
    }
    let repeats = end > at && (end == words.len() || end + 1 == words.len() && is(end, PICTURE));
    let picture = (at..words.len().min(at + 3)).find(|&i| is(i, PICTURE));
    let kind = (at..words.len().min(at + 3)).any(|i| is(i, KIND));
    // „Udělej fotku“ nebo „vytvoř plakát“ může být i jiná práce, „vygeneruj“ ne.
    if !(draws || picture.is_some() || makes && kind) {
        return None;
    }
    let from = picture.map_or(at, |i| i + 1);
    let what = if repeats {
        String::new()
    } else {
        raw[from..].join(" ")
    };
    Some(Wish {
        what: what.trim_end_matches(['.', '!', '?']).into(),
        size: size(text),
        again: repeats,
    })
}

/// „Chtěl bych obrázek hrocha.“ Obrázek od někoho nebo odněkud už existuje a patří hledání.
fn wished(raw: &[&str], words: &[String], mut at: usize) -> Option<Wish> {
    let is = |i: usize, any: &[&str]| words.get(i).is_some_and(|w| any.contains(&w.as_str()));
    if !is(
        at,
        &[
            "chci",
            "chtel",
            "chtela",
            "chteli",
            "potrebuju",
            "potrebuji",
        ],
    ) {
        return None;
    }
    at += 1;
    while is(
        at,
        &["bich", "bichom", "mi", "nejaki", "novi", "jeden", "jeste"],
    ) {
        at += 1;
    }
    let existing = [
        "z", "ze", "od", "co", "kteri", "na", "v", "ve", "do", "k", "pro", "o", "smazat",
        "otevrit", "poslat", "najit", "ulozit", "videt", "vlozit", "zmensit", "zvetsit",
    ];
    if !is(at, &["obrazek", "ilustraci", "kresbu"]) || at + 1 >= raw.len() || is(at + 1, &existing)
    {
        return None;
    }
    let what = raw[at + 1..].join(" ");
    Some(Wish {
        size: size(&what),
        what: what.trim_end_matches(['.', '!', '?']).into(),
        again: false,
    })
}

/// Zadání pro kreslení: česky pro uživatele a anglicky pro model.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub czech: String,
    pub english: String,
}

impl Prompt {
    /// Tak, jak ho napsal místní model, viz `model/obrazek.txt`.
    pub fn read(text: &str) -> Option<Self> {
        let line = |start: &str| {
            let found = text.lines().find_map(|l| l.trim().strip_prefix(start))?;
            let found = found.trim().trim_end_matches('.');
            (!found.is_empty()).then(|| found.to_string())
        };
        Some(Self {
            czech: line("česky:")?,
            english: line("anglicky:")?,
        })
    }

    /// Bez místního modelu zůstane přání, jak je.
    pub fn plain(what: &str) -> Self {
        Self {
            czech: what.into(),
            english: what.into(),
        }
    }
}

/// Poslední obrázek: přání, anglické zadání a rozměry. Podle nich jde nakreslit znovu a jinak.
pub type Drawn = (String, String, (u32, u32));

/// Soubory modelu ve složce z nastavení.
struct Files {
    program: PathBuf,
    model: PathBuf,
    text: PathBuf,
    vae: PathBuf,
}

pub fn is_on(settings: &Settings) -> bool {
    !settings.obrazky_program.is_empty() && !settings.obrazky_slozka.is_empty()
}

fn files(settings: &Settings) -> Result<Files> {
    ensure!(is_on(settings), "v nastavení chybí model na obrázky");
    let program = PathBuf::from(&settings.obrazky_program);
    ensure!(program.is_file(), "soubor {} neexistuje", program.display());
    let inside: Vec<PathBuf> = std::fs::read_dir(&settings.obrazky_slozka)
        .context("složku s modelem na obrázky nejde přečíst")?
        .flatten()
        .map(|f| f.path())
        .collect();
    let find = |part: &str, what: &str| {
        inside
            .iter()
            .find(|p| {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                name.to_lowercase().starts_with(part)
            })
            .cloned()
            .with_context(|| format!("ve složce s modelem na obrázky chybí {what}"))
    };
    Ok(Files {
        program,
        model: find("z_image", "z_image….gguf")?,
        text: find("qwen3", "Qwen3….gguf")?,
        vae: find("ae.", "ae.safetensors")?,
    })
}

/// Nakreslí obrázek a vrátí ho jako PNG. Zahození budoucnosti kreslení zastaví.
pub async fn draw(
    router: &Router,
    settings: &Settings,
    prompt: &str,
    (width, height): (u32, u32),
    seed: u32,
) -> Result<Vec<u8>> {
    let files = files(settings)?;
    let _card = router.lend_card().await?;
    let out = Picture(std::env::temp_dir().join(format!("luna-obrazek-{seed}.png")));
    let mut command = std::process::Command::new(&files.program);
    command
        .arg("--diffusion-model")
        .arg(&files.model)
        .arg("--llm")
        .arg(&files.text)
        .arg("--vae")
        .arg(&files.vae)
        .args(["-p", prompt])
        .args(["-W", &width.to_string(), "-H", &height.to_string()])
        .args(["--steps", "8", "--cfg-scale", "1", "-s", &seed.to_string()])
        // Bez obojího se model na 12GB kartu nevejde celý a kreslí desetkrát pomaleji.
        .args(["--attn-type", "off,diffusion=flash"])
        .env("GGML_VK_DISABLE_HOST_VISIBLE_VIDMEM", "1")
        .arg("-o")
        .arg(&out.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .context("program na obrázky nejde spustit")?;
    let done = tokio::time::timeout(TIMEOUT, child.wait())
        .await
        .context("kreslení trvá moc dlouho")??;
    if !done.success() {
        bail!("program na obrázky skončil chybou, asi chybí paměť karty");
    }
    std::fs::read(&out.0).context("obrázek se neuložil")
}

/// Rozdělaný obrázek, který v dočasné složce nesmí zůstat.
struct Picture(PathBuf);

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Jméno souboru z přání: „drak nad Prahou.png“.
pub fn name(what: &str) -> String {
    let clean: String = what
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut short = String::new();
    for word in clean.split_whitespace().take(6) {
        let word: String = word.chars().take(30).collect();
        short = format!("{short} {word}").trim().into();
    }
    let short = if short.is_empty() { "obrázek" } else { &short };
    debug_assert!(Path::new(short).components().count() == 1);
    format!("Luna {short}.png")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_keeps_both_languages() {
        let read = Prompt::read("česky: hroch v čepici.\nanglicky: A hippo in a hat.").unwrap();
        assert_eq!(read.czech, "hroch v čepici");
        assert_eq!(read.english, "A hippo in a hat");
        assert_eq!(Prompt::read("A hippo"), None);
    }

    #[test]
    fn what_to_draw_is_recognised() {
        let square = (1024, 1024);
        for (text, what, size, again) in [
            (
                "Nakresli mi draka nad Prahou.",
                "draka nad Prahou",
                square,
                false,
            ),
            (
                "Luno, vygeneruj obrázek kočky v kosmu",
                "kočky v kosmu",
                square,
                false,
            ),
            (
                "Můžeš mi vytvořit obrázek lesa na šířku?",
                "lesa na šířku",
                (1344, 768),
                false,
            ),
            (
                "Vygeneruj tapetu s horami",
                "tapetu s horami",
                (1344, 768),
                false,
            ),
            ("Namaluj hrad na výšku", "hrad na výšku", (832, 1216), false),
            ("Nakresli ještě jeden.", "", square, true),
            ("Udělej další obrázek", "", square, true),
            ("Nakresli obrázek", "", square, false),
        ] {
            let wish = Wish {
                what: what.into(),
                size,
                again,
            };
            assert_eq!(wanted(text), Some(wish), "{text}");
        }
        for text in [
            "Udělej snímek obrazovky",
            "Udělej fotku",
            "Vytvoř úkol nakreslit plánek",
            "Co je na tom obrázku?",
            "Vytvoř plakát do projektu",
            "Vygeneruj heslo",
            "Ukaž mi obrázky",
            "Nakreslil jsem dneska obrázek",
            "Nakreslil to Picasso?",
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
        for (text, what) in [
            (
                "Chtěl bych obrázek hrocha jako to zvíře.",
                "hrocha jako to zvíře",
            ),
            ("Vygenerujme obrázek rocha", "rocha"),
            ("Nakreslil mi kolebříka u květiny.", "kolebříka u květiny"),
            ("Namalují sovu v noci.", "sovu v noci"),
        ] {
            assert_eq!(wanted(text).unwrap().what, what);
        }
        for text in [
            "Chtěl bych obrázek z dovolené",
            "Chci obrázek smazat",
            "Potřebuju obrázek otevřít",
            "Chtěl bych vědět, kolik je hodin",
        ] {
            assert_eq!(wanted(text).map(|w| w.what), None, "{text}");
        }
        assert_eq!(name("drak: nad/Prahou?"), "Luna drak nad Prahou.png");
        assert_eq!(name("../.."), "Luna obrázek.png");
        assert_eq!(
            name("zrzavou kočku, jak spí na knihách u okna"),
            "Luna zrzavou kočku jak spí na knihách.png"
        );
    }
}
