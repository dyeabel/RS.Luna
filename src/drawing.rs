//! Kreslení obrázků v počítači: stable-diffusion.cpp s modelem Z-Image-Turbo.
//!
//! S místním modelem se na kartu nevejdou oba. Běžný model proto nejdřív převede přání do
//! angličtiny, na dobu kreslení kartu uvolní a potom se načte zpátky. Hotový obrázek upravuje
//! druhý model, FLUX.2 klein: „přidej mu brýle“.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};

use tokio::io::AsyncReadExt;

use crate::{english, matcher::normalize, router::Router, settings::Settings};

const TIMEOUT: Duration = Duration::from_secs(420);
const SQUARE: (u32, u32) = (1024, 1024);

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
        "vallpaper", // „wallpaper“ po [`normalize`]
        "na plochu",
        "pozadi plochi",
    ]) {
        (1344, 768)
    } else if has(&["na visku", "na mobil", "na telefon", "plakat"]) {
        (832, 1216)
    } else {
        SQUARE
    }
}

/// „hrocha a ne prasete“: co na obrázku být nemá, kreslicí model jen splete.
fn without_refused(what: &str) -> &str {
    let lower = what.to_lowercase();
    for start in [" a ne ", ", ne ", " ale ne ", ", a ne ", ", ale ne "] {
        let Some(at) = lower.find(start).filter(|at| *at > 0) else {
            continue;
        };
        let rest = normalize(&lower[at + start.len()..]);
        let degree = ["moc", "prilis", "uplne", "jen", "tak", "vic"];
        let whole = lower.len() == what.len() && what.is_char_boundary(at);
        if whole && (1..=3).contains(&rest.len()) && !degree.contains(&rest[0].as_str()) {
            return &what[..at];
        }
    }
    what
}

/// „Pošli mi ten obrázek do telefonu“, hned po nakreslení i „pošli ho do mobilu“.
/// Věta o čemkoli dalším je jiné přání.
pub fn wants_on_phone(text: &str, just_drawn: bool) -> bool {
    crate::mixed::either(text, |said| sends(said, just_drawn).then_some(())).is_some()
}

fn sends(text: &str, just_drawn: bool) -> bool {
    let words = normalize(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    const SEND: &[&str] = &["posli", "poslat", "posles", "preposli", "hod", "dej"];
    const WHERE: &[&str] = &["telefonu", "telefon", "mobilu", "mobil"];
    const PICTURE: &[&str] = &["obrazek", "obraz", "kresbu"];
    const IT: &[&str] = &["ho", "to", "jej"];
    const SMALL: &[&str] = &[
        "a", "luno", "luna", "prosim", "te", "muzes", "mi", "nam", "ten", "tenhle", "tu", "tuhle",
        "posledni", "hotovi", "do", "na", "i", "taky", "jeste", "muj", "meho",
    ];
    has(SEND)
        && has(WHERE)
        && (has(PICTURE) || just_drawn && has(IT))
        && words.iter().all(|w| {
            [SEND, WHERE, PICTURE, IT, SMALL]
                .iter()
                .any(|l| l.contains(&w.as_str()))
        })
}

/// „Nakresli mi draka nad Prahou“, „vygeneruj obrázek kočky na výšku“.
pub fn wanted(text: &str) -> Option<Wish> {
    if let Some(what) = english::picture(text) {
        return Some(Wish {
            again: what.is_empty(),
            what,
            size: size(text),
        });
    }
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
    let what = what.trim_end_matches(['.', '!', '?']);
    Some(Wish {
        what: without_refused(what).into(),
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
        what: without_refused(what.trim_end_matches(['.', '!', '?'])).into(),
        again: false,
    })
}

/// Zadání pro kreslení: česky pro uživatele a anglicky pro model.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub czech: String,
    pub english: String,
    /// Anglicky hlavní věc na obrázku, možné významy. Prázdné: slovník ji nezná.
    pub main: Vec<String>,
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
            czech: line("česky:")?,      // jen česky: odpověď modelu
            english: line("anglicky:")?, // jen česky: odpověď modelu
            main: Vec::new(),
        })
    }

    /// Zadání k anglickému přání, viz `model/picture.txt`. Uživatel uvidí svoje slova.
    pub fn from_english(what: &str, text: &str) -> Option<Self> {
        let line = |start: &str| {
            let found = text.lines().find_map(|l| l.trim().strip_prefix(start))?;
            let found = found.trim().trim_end_matches('.');
            (!found.is_empty()).then(|| found.to_string())
        };
        Some(Self {
            czech: what.into(),
            english: line("prompt:")?,
            main: line("main:").into_iter().collect(),
        })
    }

    /// Bez místního modelu zůstane přání, jak je.
    pub fn plain(what: &str) -> Self {
        Self {
            czech: what.into(),
            english: what.into(),
            main: Vec::new(),
        }
    }
}

/// Poslední obrázek. Podle něj jde nakreslit další, jiný nebo upravený.
#[derive(Debug, Clone)]
pub struct Drawn {
    pub prompt: Prompt,
    pub size: (u32, u32),
    /// PNG, jakmile je hotové. Zůstává jen v paměti, soubor může uživatel smazat.
    pub picture: Option<Arc<Vec<u8>>>,
}

/// Co má věta udělat s posledním obrázkem.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Obrázek zůstane, jen se na něm něco změní. Anglicky je příkaz pro model.
    Edit(Prompt),
    /// Na obrázku je něco jiného, než uživatel chtěl.
    Redraw(String),
}

impl Change {
    /// Tak, jak ji napsal místní model, viz `model/uprava.txt`.
    pub fn read(text: &str) -> Option<Self> {
        let line = |start: &str| {
            let found = text.lines().find_map(|l| l.trim().strip_prefix(start))?;
            let found = found.trim();
            (!found.is_empty()).then(|| found.to_string())
        };
        let czech = || line("česky:").map(|c| c.trim_end_matches('.').to_string()); // jen česky: odpověď modelu
        match text.lines().next()?.trim() {
            "úprava" => Some(Self::Edit(Prompt {
                czech: czech()?,
                english: line("anglicky:")?,
                main: Vec::new(),
            })),
            "znovu" => czech().map(Self::Redraw),
            _ => None,
        }
    }
}

/// Může věta mluvit o posledním obrázku? `just_drawn`: řeč o něm byla naposledy. Jestli
/// opravdu mluví, rozhodne místní model.
pub fn may_change(text: &str, just_drawn: bool) -> bool {
    let words = normalize(text);
    let starts = |any: &[&str]| words.iter().any(|w| any.iter().any(|s| w.starts_with(s)));
    if words.is_empty() || words.len() > 25 || text.trim_end().ends_with('?') {
        return false;
    }
    // Nové přání model nepotřebuje, „namaluj ho jako olejomalbu“ ano.
    let to_it = words
        .iter()
        .take(4)
        .any(|w| ["ho", "ji", "to", "je"].contains(&w.as_str()));
    let new = wanted(text).is_some_and(|w| w.again || !(just_drawn && to_it));
    if new {
        return false;
    }
    if just_drawn {
        return true;
    }
    starts(&["obraz", "kresb", "ilustrac"])
        && starts(&[
            "stejn", "uprav", "zmen", "predel", "pridej", "dokresl", "odstran", "odeber", "sundej",
            "smaz", "oprav", "tent", "posledn", "misto",
        ])
}

/// Jak daleko kreslení je. Kdo se ptá, čte to, co kreslení průběžně zapisuje.
#[derive(Debug, Clone, Default)]
pub struct Progress(Arc<Mutex<String>>);

impl Progress {
    pub fn set(&self, text: &str) {
        *self.0.lock().unwrap() = text.into();
    }

    pub fn get(&self) -> String {
        self.0.lock().unwrap().clone()
    }
}

/// Co říká řádek výpisu: „3/8 - 1.27s/it“ je krok kreslení, „35/69 - 19.14MB/s“ načítání.
/// Z pevného disku trvá i minuty a bez čísla by vypadalo jako zamrzlé.
fn stage(line: &str) -> Option<String> {
    let (counts, speed) = line.rsplit_once('|')?.1.split_once('-')?;
    let (done, all) = counts.trim().split_once('/')?;
    let (done, all): (u32, u32) = (done.parse().ok()?, all.parse().ok()?);
    if speed.contains("B/s") {
        return Some(crate::say!(
            "načítám model, {} %",
            "loading the model, {} %",
            done * 100 / all.max(1)
        ));
    }
    if !speed.contains("s/it") && !speed.contains("it/s") {
        return None;
    }
    Some(match done == all {
        true => crate::reply::Text("dokončuji", "finishing").now().into(),
        false => crate::say!("krok {done} z {all}", "step {done} of {all}"),
    })
}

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

fn inside(folder: &Path) -> Result<Vec<PathBuf>> {
    let files = std::fs::read_dir(folder).context(
        crate::reply::Text(
            "složku s modelem na obrázky nejde přečíst",
            "the folder with the image model cannot be read",
        )
        .now(),
    )?;
    Ok(files.flatten().map(|f| f.path()).collect())
}

/// Soubor, jehož jméno začíná na `part`.
fn find(files: &[PathBuf], part: &str) -> Option<PathBuf> {
    let named = |p: &&PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.to_lowercase().starts_with(part)
    };
    files.iter().find(named).cloned()
}

fn files(settings: &Settings) -> Result<Files> {
    ensure!(
        is_on(settings),
        crate::reply::Text(
            "v nastavení chybí model na obrázky",
            "no image model is set in the settings"
        )
        .now()
    );
    let program = PathBuf::from(&settings.obrazky_program);
    ensure!(
        program.is_file(),
        crate::say!(
            "soubor {} neexistuje",
            "the file {} does not exist",
            program.display()
        )
    );
    let inside = inside(Path::new(&settings.obrazky_slozka))?;
    let find = |part: &str, what: &str| {
        find(&inside, part).with_context(|| {
            crate::say!(
                "ve složce s modelem na obrázky chybí {what}",
                "{what} is missing in the folder with the image model"
            )
        })
    };
    Ok(Files {
        program,
        model: find("z_image", "z_image….gguf")?,
        text: find("qwen3", "Qwen3….gguf")?,
        vae: find("ae.", "ae.safetensors")?,
    })
}

/// Umí Luna hotový obrázek upravit, nebo ho jen nakreslí znovu?
pub fn can_edit(settings: &Settings) -> bool {
    is_on(settings) && !settings.obrazky_upravy.is_empty()
}

/// Nakreslí obrázek a vrátí ho jako PNG. Zahození budoucnosti kreslení zastaví.
pub async fn draw(
    router: &Router,
    settings: &Settings,
    prompt: &str,
    (width, height): (u32, u32),
    seed: u32,
    progress: &Progress,
) -> Result<Vec<u8>> {
    let files = files(settings)?;
    let mut command = std::process::Command::new(&files.program);
    command
        .arg("--diffusion-model")
        .arg(&files.model)
        .arg("--vae")
        .arg(&files.vae)
        .args(["--steps", "8"]);
    run(
        router,
        command,
        &files,
        prompt,
        (width, height),
        seed,
        progress,
    )
    .await
}

/// Upraví hotový obrázek podle anglického příkazu: „Add round glasses to the hippo.“
pub async fn edit(
    router: &Router,
    settings: &Settings,
    picture: &[u8],
    order: &str,
    size: (u32, u32),
    seed: u32,
    progress: &Progress,
) -> Result<Vec<u8>> {
    let files = files(settings)?;
    let folder = Path::new(&settings.obrazky_upravy);
    let model = inside(folder)?;
    let model = |part: &str| {
        find(&model, part).with_context(|| {
            crate::say!(
                "ve složce s modelem na úpravy chybí {part}",
                "{part} is missing in the folder with the editing model"
            )
        })
    };
    let base = Picture(std::env::temp_dir().join(format!("luna-predloha-{seed}.png")));
    std::fs::write(&base.0, picture).context(
        crate::reply::Text(
            "předlohu nejde uložit",
            "the source picture cannot be saved",
        )
        .now(),
    )?;
    let mut command = std::process::Command::new(&files.program);
    command
        .arg("--diffusion-model")
        .arg(model("flux")?)
        .arg("--vae")
        .arg(model("vae")?)
        .arg("-r")
        .arg(&base.0)
        .args(["--steps", "4"]);
    run(router, command, &files, order, size, seed, progress).await
}

/// Co mají kreslení i úpravy společné.
async fn run(
    router: &Router,
    mut command: std::process::Command,
    files: &Files,
    prompt: &str,
    (width, height): (u32, u32),
    seed: u32,
    progress: &Progress,
) -> Result<Vec<u8>> {
    progress
        .set(crate::reply::Text("čekám na grafickou kartu", "waiting for the graphics card").now());
    let _card = router.lend_card().await?;
    progress.set(crate::reply::Text("načítám model", "loading the model").now());
    let out = Picture(std::env::temp_dir().join(format!("luna-obrazek-{seed}.png")));
    command
        .arg("--llm")
        .arg(&files.text)
        .args(["-p", prompt])
        .args(["-W", &width.to_string(), "-H", &height.to_string()])
        .args(["--cfg-scale", "1", "-s", &seed.to_string()])
        // Bez obojího se model na 12GB kartu nevejde celý a kreslí desetkrát pomaleji.
        .args(["--attn-type", "off,diffusion=flash"])
        .env("GGML_VK_DISABLE_HOST_VISIBLE_VIDMEM", "1")
        .arg("-o")
        .arg(&out.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .context(
            crate::reply::Text(
                "program na obrázky nejde spustit",
                "the image program cannot be started",
            )
            .now(),
        )?;
    let mut said = child.stdout.take();
    let drawing = async {
        // Výpis se musí číst až do konce, jinak by se program o plnou rouru zastavil.
        let (mut line, mut chunk) = (String::new(), [0u8; 1024]);
        while let Some(said) = &mut said {
            let read = said.read(&mut chunk).await?;
            if read == 0 {
                break;
            }
            for c in String::from_utf8_lossy(&chunk[..read]).chars() {
                if c != '\r' && c != '\n' {
                    line.push(c);
                    continue;
                }
                if let Some(now) = stage(&line) {
                    progress.set(&now);
                }
                line.clear();
            }
        }
        child.wait().await
    };
    let done = tokio::time::timeout(TIMEOUT, drawing).await.context(
        crate::reply::Text("kreslení trvá moc dlouho", "drawing takes too long").now(),
    )??;
    if !done.success() {
        bail!(
            crate::reply::Text(
                "program na obrázky skončil chybou, asi chybí paměť karty",
                "the image program failed, the card is probably out of memory"
            )
            .now()
        );
    }
    std::fs::read(&out.0)
        .context(crate::reply::Text("obrázek se neuložil", "the picture was not saved").now())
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
    let mut words: Vec<String> = clean
        .split_whitespace()
        .take(10)
        .map(|word| word.chars().take(30).collect())
        .collect();
    // Useknuté jméno nesmí končit předložkou: „hroch s brýlemi v“.
    let cut = words.len() == 10;
    while cut && words.last().is_some_and(|w| w.chars().count() < 3) {
        words.pop();
    }
    let short = words.join(" ");
    let short = if short.is_empty() {
        crate::reply::Text("obrázek", "picture").now()
    } else {
        &short
    };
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
    fn progress_is_read_from_the_program() {
        let line = "  |============>                         | 3/8 -   1.27s/it\u{1b}[K";
        assert_eq!(stage(line).as_deref(), Some("krok 3 z 8"));
        assert_eq!(stage("| 8/8 - 1.27s/it").as_deref(), Some("dokončuji"));
        let loading = stage("  |####      | 35/69 -  19.14MB/s");
        assert_eq!(loading.as_deref(), Some("načítám model, 50 %"));
        assert_eq!(stage("[I] sampling started: method=euler, steps=4"), None);
    }

    #[test]
    fn change_is_read_or_ignored() {
        let edit =
            "úprava\nčesky: hroch v noci\nanglicky: Make it night. Keep everything else the same.";
        assert_eq!(
            Change::read(edit),
            Some(Change::Edit(Prompt {
                czech: "hroch v noci".into(),
                english: "Make it night. Keep everything else the same.".into(),
                main: Vec::new(),
            }))
        );
        let again = Change::read("znovu\nčesky: hrocha v lese");
        assert_eq!(again, Some(Change::Redraw("hrocha v lese".into())));
        assert_eq!(Change::read("nic"), None);
        assert_eq!(Change::read("úprava\nčesky: hroch"), None);
    }

    #[test]
    fn picture_is_sent_to_the_phone_only_when_asked() {
        for text in [
            "Pošli mi ten obrázek do telefonu",
            "Luno, hoď poslední obrázek na mobil, prosím.",
        ] {
            assert!(wants_on_phone(text, false), "{text}");
        }
        assert!(wants_on_phone("pošli ho do mobilu", true));
        for text in [
            "pošli ho do mobilu",
            "pošli mi do telefonu obrázek kočky",
            "pošli Petrovi ten obrázek",
            "ukaž mi telefon",
        ] {
            assert!(!wants_on_phone(text, false), "{text}");
        }
    }

    #[test]
    fn talk_about_the_last_picture_is_noticed() {
        for text in [
            "Přidej mu brýle",
            "Ne, hrocha",
            "Stejný obrázek, ale v noci",
            "Namaluj ho jako olejomalbu",
        ] {
            assert!(may_change(text, true), "{text}");
        }
        assert!(may_change("Uprav ten obrázek, ať je v noci", false));
        assert!(may_change("Stejný obrázek, ale v noci", false));
        for text in [
            "Přidej mléko do nákupu",
            "Otevři obrázky",
            "Nakresli kočku",
            "Co je na tom obrázku?",
        ] {
            assert!(!may_change(text, false), "{text}");
        }
        assert!(!may_change("Nakresli kočku", true));
        assert!(!may_change("Nakresli ještě jeden", true));
    }

    #[test]
    fn refused_thing_is_not_drawn() {
        for (text, what) in [
            ("Vygeneruj obrázek hrocha a ne prasete.", "hrocha"),
            ("Nakresli hrocha, ne prase", "hrocha"),
            (
                "Nakresli psa, ale ne moc velkého",
                "psa, ale ne moc velkého",
            ),
            ("Nakresli kočku a neděli", "kočku a neděli"),
        ] {
            assert_eq!(wanted(text).unwrap().what, what, "{text}");
        }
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
            "Luna zrzavou kočku jak spí na knihách u okna.png"
        );
        assert_eq!(
            name("velký hroch v široké řece s kulatými brýlemi a v noci"),
            "Luna velký hroch v široké řece s kulatými brýlemi.png"
        );
    }
}
