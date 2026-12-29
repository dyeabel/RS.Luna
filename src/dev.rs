//! Pomoc s vývojem aplikací: programátorská otázka jde modelu na vývoj i s kódem, o kterém je.
//!
//! Kód čte jen ze složky s projekty z nastavení, ze schránky a z označeného textu. Nic v ní
//! nemění, návrh ukáže v okně a uživatel si ho zkopíruje. Kód počítač neopustí, dokud si uživatel
//! nezapne [`crate::claude_code`].

use std::path::{Path, PathBuf};

use anyhow::{Result, bail, ensure};

use crate::{matcher::normalize, tools::Tools};

/// Kolik znaků kódu a předchozího rozhovoru dostane model. S rozmyšlením a odpovědí se to musí
/// vejít do jeho paměti, kód má asi tři znaky na token.
pub const MOST: usize = 12_000;
/// Větší soubor bývá vygenerovaný.
const LARGEST: u64 = 300 * 1024;
/// Kolik souborů projektu se nejvýš projde.
const FILES: usize = 4000;

/// Složky, ve kterých není kód uživatele.
const SKIPPED: &[&str] = &[
    "target",
    "node_modules",
    "build",
    "dist",
    "out",
    "bin",
    "obj",
    "venv",
    "__pycache__",
    "vendor",
    "packages",
];
/// Soubory, ve kterých bývají hesla a klíče.
pub(crate) const SECRET: &[&str] = &[
    "env", "pem", "key", "pfx", "p12", "jks", "keystore", "kdbx", "crt", "cer", "der",
];
/// Soubor jen s tímhle jménem nese hesla vždycky, i když je to kód.
pub(crate) const SECRET_NAMES: &[&str] = &[
    "secret",
    "secrets",
    "password",
    "passwords",
    "credential",
    "credentials",
    "token",
    "tokens",
    "hesla",
    "heslo",
    "appsettings",
    "google-services",
];
/// S tímhle kdekoli ve jménu nese hesla všechno kromě [`PROGRAMS`].
pub(crate) const SECRET_WORDS: &[&str] = &[
    "secret",
    "password",
    "heslo",
    "hesla",
    "credential",
    "token",
    "id_rsa",
    "id_ed25519",
];
/// Zdrojový kód, který o heslech jen mluví, třeba `token_count.rs`.
pub(crate) const PROGRAMS: &[&str] = &["rs", "py", "kt", "ts", "js", "cs", "java"];
pub(crate) const CODE: &[&str] = &[
    "rs", "py", "kt", "kts", "java", "js", "jsx", "ts", "tsx", "cs", "cpp", "cc", "c", "h", "hpp",
    "go", "php", "rb", "swift", "dart", "lua", "sql", "html", "css", "scss", "vue", "svelte", "sh",
    "ps1", "bat", "toml", "json", "yaml", "yml", "xml", "gradle", "md", "txt", "csproj", "sln",
];

const LANGUAGES: &[&str] = &[
    "rust",
    "rustu",
    "python",
    "pythonu",
    "kotlin",
    "kotlinu",
    "java",
    "javi",
    "javascript",
    "javascriptu",
    "typescript",
    "typescriptu",
    "csharp",
    "sql",
    "html",
    "css",
    "php",
    "golang",
    "flutter",
    "flutteru",
    "react",
    "reactu",
    "bash",
    "bashi",
    "powershellu",
    "cargo",
    "gradle",
    "docker",
    "dockeru",
    "regex",
    "json",
    "jsonu",
    "yaml",
    "compose",
];

/// Ptá se uživatel na programování? `history` rozhoduje jen o krátkém navázání.
pub fn is_about(text: &str, history: &[(String, String)]) -> bool {
    let words = normalize(text);
    // Porovnává se zápis po úpravě, ta třeba y mění na i.
    let plain =
        |any: &[&str]| -> Vec<String> { any.iter().map(|a| normalize(a).concat()).collect() };
    let is = |any: &[&str]| {
        let any = plain(any);
        words.iter().any(|w| any.contains(w))
    };
    let starts = |any: &[&str]| {
        let any = plain(any);
        words.iter().any(|w| any.iter().any(|a| w.starts_with(a)))
    };
    // Kód jako číslo k zadání, ne program: „kód od dveří“, „QR kód“.
    let other_code = starts(&[
        "qr",
        "carov",
        "dver",
        "slevov",
        "darkov",
        "psc",
        "pin",
        "overovac",
        "potvrzovac",
        "bank",
        "smerovac",
        "produkt",
    ]) || is(&[
        "door",
        "discount",
        "promo",
        "gift",
        "zip",
        "postal",
        "verification",
    ]);
    // Co je nového, ví internet, ne místní model.
    // „What's new“ je novinka, „what does the new function do“ ne.
    let said = format!(" {} ", words.join(" "));
    let new = ["what is new", "what s new", "whats new"]
        .iter()
        .any(|p| said.contains(&format!(" {} ", normalize(p).join(" "))));
    let news = starts(&["nejnovejs", "novink", "latest", "newest"])
        || new
        || is(&["news"]) && is(&["what"])
        || starts(&["verz"]) && is(&["jaka", "ktera", "kdi", "posledni", "aktualni"]);
    if other_code || news {
        return false;
    }
    // „Napiš Petrovi, že ten skript už běží“ je zpráva. Anglické „that“ bývá i „který“, zprávu
    // z něj dělá až „to“ nebo „email“ před ním.
    let addressed = plain(&["to", "message", "email", "mail"]);
    let that = words
        .iter()
        .enumerate()
        .position(|(i, w)| {
            w == "ze" || w == "that" && words[..i].iter().any(|w| addressed.contains(w))
        })
        .unwrap_or(0);
    let languages = plain(LANGUAGES);
    let technical = |w: &String| {
        languages.contains(w)
            || [
                "funkc", "skript", "kod", "test", "trid", "program", "dotaz", "function", "script",
                "code", "class", "queri", "method", "loop", "modul",
            ]
            .iter()
            .any(|t| w.starts_with(t))
    };
    let opening = plain(&["napis", "write"]);
    if words.first().is_some_and(|w| opening.contains(w))
        && that > 1
        && !words[..that].iter().any(technical)
    {
        return false;
    }
    let coding = history.last().is_some_and(|(_, a)| a.contains("```"));
    // „Pokračuj“ nebo „continue“ po odpovědi, na kterou nezbylo místo.
    if coding && words.len() <= 3 && starts(&["pokrac", "continue"]) {
        return true;
    }
    let strong = starts(&[
        "naprogramuj",
        "naprogramov",
        "refaktor",
        "zdrojak",
        "zkompil",
        "kompilat",
        "kompilac",
        "debug",
        "unittest",
        "regex",
        "backend",
        "frontend",
        "algoritm",
    ]);
    // „Otevři soubor main.rs“ je povel, tady se s kódem něco dělá.
    let work = starts(&[
        "napis",
        "vysvetli",
        "oprav",
        "navrhni",
        "poradi",
        "porad",
        "zkontroluj",
        "vylepsi",
        "zjednodus",
        "preved",
        "prepis",
        "uprav",
        "doplni",
        "dopln",
        "udelej",
        "vitvor",
        "projdi",
        "podivej",
    ]) || is(&[
        "jak", "proc", "co", "kdi", "jaki", "jaky", "jaka", "jake", "ktera", "ktery", "ci",
    ]);
    let work = work || starts(&["najdi"]) && starts(&["chib"]);
    // Anglická slova jen celá, „what“ je jako „co“ a „how“ jako „jak“.
    let english = is(&[
        "write", "explain", "fix", "review", "debug", "refactor", "improve", "simplify",
        "optimize", "rewrite", "convert", "check", "design", "how", "why", "what",
    ]) || is(&["find"]) && is(&["bug"]);
    let program = is(&["kod", "kodu", "kodem", "kodi", "kodech"]);
    let function = is(&["funkce", "funkci", "funkcim", "funkcich", "funkcemi"]);
    let subject = program
        || function
        || starts(&[
            "trid", "struktur", "metod", "skript", "promenn", "smyck", "knihovn", "databaz",
            "dotaz", "test", "chib", "vijimk", "vlakn", "modul", "program",
        ])
        || is(&[
            "code",
            "function",
            "method",
            "class",
            "script",
            "variable",
            "loop",
            "library",
            "database",
            "query",
            "bug",
            "exception",
            "thread",
            "module",
        ]);
    let app = starts(&["aplikac", "web", "hru", "bot"])
        && starts(&[
            "navrhni",
            "vivin",
            "architektur",
            "vitvorit",
            "udelat",
            "postav",
        ])
        && !is(&["otevri", "zavri", "spust"]);
    let language = is(LANGUAGES);
    // „How did people react“ nebo „where is my cargo“ o programu nejsou.
    let meant = LANGUAGES
        .iter()
        .filter(|l| !["react", "cargo", "compose"].contains(l));
    let english_language = is(&meant.copied().collect::<Vec<_>>());
    // „This code“ nebo „my script“; „the door code“ tak nezní.
    let pointing = plain(&["this", "that", "my"]);
    // „Class“ tu chybí, „what time is my class“ je vyučování.
    let pointable = plain(&["code", "function", "script", "method", "query", "module"]);
    let pointed = words
        .windows(2)
        .any(|w| pointing.contains(&w[0]) && pointable.contains(&w[1]));
    // „Write a function“, ale „add a task write tests“ je úkol.
    let first = |any: &[&str]| {
        let any = plain(any);
        words.iter().position(|w| any.contains(w))
    };
    // „Write a speech for my class“ programem není: slabá slova platí jen hned za „write“
    // nebo ve větě o kódu.
    let strong_code = plain(&["function", "script", "method", "query", "module"]);
    let weak_code = plain(&["class", "program", "test", "tests", "loop"]);
    let between = plain(&["a", "an", "the", "some", "me", "unit"]);
    let coded = words.iter().enumerate().position(|(i, w)| {
        let before = words[..i].iter().rev().find(|w| !between.contains(w));
        strong_code.contains(w)
            || weak_code.contains(w)
                && (is(&["code"]) || before.is_some_and(|b| opening.contains(b)))
    });
    // „Write an email about the test“ píše zprávu, „a function that validates an email“ program.
    let mailed = first(&["email", "mail", "message", "letter"]);
    let written = is(&["write"])
        && coded.is_some_and(|code| mailed.is_none_or(|mail| code < mail))
        && !is(&["task", "tasks", "reminder", "note", "calendar"])
        // „Write to Petr that the script runs“ je zpráva.
        && !words.windows(2).any(|w| w == plain(&["write", "to"]));
    let designed = is(&["design", "build", "develop"])
        && is(&["app", "application", "website", "web", "bot"])
        && !is(&["open", "close", "launch", "run"]);
    // „Co je v poznamky.txt“ o programu není.
    let file = text
        .split_whitespace()
        .filter_map(code_file)
        .any(|f| !f.ends_with(".txt") && !f.ends_with(".md"));
    if strong
        || work && (language || file)
        || app && work
        || english && (english_language || file || pointed)
        || written
        || designed
    {
        return true;
    }
    // Slovo „chyba“ nebo „test“ samo mluví i o něčem jiném.
    // Funkce má i telefon nebo prezident, tady ji někdo píše nebo na ni ukazuje.
    let function = function
        && (is(&["tahle", "tuhle", "tato", "tuto", "teto", "tehle"])
            || starts(&[
                "napis",
                "oprav",
                "uprav",
                "prepis",
                "dopln",
                "vitvor",
                "zjednodus",
                "vilepsi",
            ]));
    let code = program && !is(&["jaki", "jaka", "jake", "ktera", "kteri"])
        || function
        || starts(&["skript", "zdrojak"]);
    if work && code && subject && words.len() <= 40 {
        return true;
    }
    // „A v Pythonu?“, „přidej k tomu testy“ hned po odpovědi s kódem.
    coding && words.len() <= 14 && (language || subject || work && is(&["to", "tomu", "toho"]))
}

/// „main.rs“ i s interpunkcí kolem.
fn code_file(word: &str) -> Option<&str> {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '.');
    let word = word.trim_end_matches('.');
    let (name, end) = word.rsplit_once('.')?;
    let known = CODE.contains(&end.to_lowercase().as_str());
    (known && !name.is_empty()).then_some(word)
}

/// Kód k otázce a odkud je.
#[derive(Debug, PartialEq)]
pub struct Material {
    pub from: String,
    pub text: String,
    /// Ze složky s projekty, ne ze schránky nebo z okna.
    pub in_project: bool,
}

/// Smí se soubor ukázat modelu?
pub(crate) fn is_open(path: &Path) -> bool {
    let name = path
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().to_lowercase());
    let end = name.rsplit('.').next().unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    let secret = SECRET.contains(&end)
        || name.starts_with(".env")
        || SECRET_NAMES.contains(&stem)
        || SECRET_WORDS.iter().any(|s| name.contains(s)) && !PROGRAMS.contains(&end);
    !secret && CODE.contains(&end)
}

/// Soubory projektu od kořene dolů.
fn files(root: &Path) -> Vec<PathBuf> {
    let (mut found, mut waiting) = (Vec::new(), std::collections::VecDeque::from([root.into()]));
    while let Some(dir) = waiting.pop_front() {
        let Ok(inside) = std::fs::read_dir::<&PathBuf>(&dir) else {
            continue;
        };
        let mut inside: Vec<_> = inside.flatten().collect();
        inside.sort_by_key(std::fs::DirEntry::file_name);
        for entry in inside {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            // Odkaz by mohl vést mimo projekt.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
                waiting.push_back(entry.path());
            } else if kind.is_file() && is_open(&entry.path()) {
                found.push(entry.path());
                if found.len() >= FILES {
                    return found;
                }
            }
        }
    }
    found
}

/// Projekt ze složky `home`, který uživatel jmenoval. Vyhraje nejdelší název.
fn project(home: &Path, text: &str) -> Option<PathBuf> {
    let said = format!(" {} ", normalize(text).join(" "));
    let dirs = std::fs::read_dir(home).ok()?.flatten();
    dirs.filter(|d| d.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|d| {
            let name = d.file_name().to_string_lossy().into_owned();
            let words = normalize(&name.replace(['.', '-', '_'], " ")).join(" ");
            // „RS.Luna“ se řekne i jen „Luna“.
            let short = words.split_once(' ').filter(|(first, _)| first.len() <= 2);
            let named = [Some(words.as_str()), short.map(|(_, rest)| rest)]
                .into_iter()
                .flatten()
                .any(|n| n.len() >= 3 && said.contains(&format!(" {n} ")));
            named.then_some((words.len(), d.path()))
        })
        .max()
        .map(|(_, path)| path)
}

fn cut(text: &str, most: usize) -> String {
    let mut out: String = text.chars().take(most).collect();
    if out.len() < text.len() {
        out += "\n… (dál zkráceno)"; // jen česky: zadání modelu a poznámka do záznamu
    }
    out
}

/// Soubor nebo přehled projektu, o kterém věta mluví.
fn from_project(home: &Path, text: &str) -> Result<Option<Material>> {
    let wanted = text.split_whitespace().find_map(code_file);
    let project = project(home, text);
    let Some(root) = project
        .clone()
        .or_else(|| wanted.map(|_| home.to_path_buf()))
    else {
        return Ok(None);
    };
    let all = files(&root);
    let name = |p: &Path| {
        let short = p.strip_prefix(home).unwrap_or(p);
        short.to_string_lossy().replace('\\', "/")
    };
    if let Some(wanted) = wanted {
        let low = wanted.to_lowercase();
        let same = |p: &&PathBuf| {
            let name = p.file_name().unwrap_or_default();
            name.to_string_lossy().to_lowercase() == low
        };
        let found: Vec<_> = all.iter().filter(same).collect();
        // „Jak v Cargo.toml přidám závislost?“ se na žádný soubor na disku neptá.
        let about = normalize(text).iter().any(|w| {
            [
                "dela",
                "visvetl",
                "oprav",
                "podivej",
                "zkontroluj",
                "projdi",
                "refaktor",
                "does",
                "explain",
                "fix",
                "review",
                "look",
                "check",
                "refactor",
                "crash",
            ]
            .iter()
            .any(|a| w.starts_with(a))
        });
        let file = match found[..] {
            [file] => file,
            [file, ..] if project.is_some() => file,
            _ if project.is_none() && !about => return Ok(None),
            [] => bail!(crate::say!(
                "soubor {wanted} v projektech nevidím",
                "I cannot find the file {wanted} in the projects"
            )),
            _ => bail!(crate::say!(
                "souborů {wanted} je víc, řekněte i název projektu",
                "there are several files {wanted}, say the project name too"
            )),
        };
        ensure!(
            file.metadata()?.len() <= LARGEST,
            crate::say!(
                "soubor {wanted} je moc velký",
                "the file {wanted} is too big"
            )
        );
        let code = String::from_utf8_lossy(&std::fs::read(file)?).into_owned();
        return Ok(Some(Material {
            from: name(file),
            text: cut(&code, MOST),
            in_project: true,
        }));
    }
    // Přehled: co je v projektu za soubory, popis a závislosti.
    let mut out = String::from("Soubory:\n");
    for file in all.iter().take(150) {
        out += &format!("{}\n", name(file));
    }
    for file in [
        "README.md",
        "Cargo.toml",
        "package.json",
        "build.gradle.kts",
        "pyproject.toml",
    ] {
        if let Ok(text) = std::fs::read_to_string(root.join(file)) {
            out += &format!("\n=== {file}\n{}\n", cut(&text, 3000));
        }
    }
    Ok(Some(Material {
        from: format!("přehled projektu {}", name(&root)), // jen česky: zadání modelu a poznámka do záznamu
        text: cut(&out, MOST),
        in_project: true,
    }))
}

/// Složka projektu, který uživatel jmenoval, nebo ve kterém je jmenovaný soubor.
pub fn folder(home: &str, text: &str) -> Option<PathBuf> {
    let home = Path::new(home.trim());
    if home.as_os_str().is_empty() {
        return None;
    }
    if let Some(project) = project(home, text) {
        return Some(project);
    }
    let wanted = text.split_whitespace().find_map(code_file)?.to_lowercase();
    let all = files(home);
    let mut same = all.iter().filter(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase() == wanted)
    });
    let file = same.next()?;
    if same.next().is_some() {
        return None;
    }
    let inside = file.strip_prefix(home).ok()?;
    let project = home.join(inside.components().next()?);
    project.is_dir().then_some(project)
}

/// Kód ze složky s projekty, pokud ji uživatel nastavil.
pub fn from_projects(home: &str, text: &str) -> Result<Option<Material>> {
    match home.trim() {
        "" => Ok(None),
        home => from_project(Path::new(home), text),
    }
}

/// Najde kód, o kterém věta mluví. Bez něj se odpovídá jen na otázku.
pub fn material(tools: &Tools, text: &str) -> Result<Option<Material>> {
    let home = tools.db.store().get().vyvoj_slozka;
    if let Some(found) = from_projects(&home, text)? {
        return Ok(Some(found));
    }
    let words = normalize(text);
    let is = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let here = is(&[
        "tenhle",
        "tahle",
        "tuhle",
        "tohle",
        "tento",
        "tuto",
        "tomhle",
        "teto",
        "oznacen",
        "oznaceni",
        "oznacene",
        "schrance",
        "schranki",
        "zkopirovane",
        "zkopirovani",
        "this",
        "selected",
        "clipboard",
        "copied",
    ]);
    if !here {
        return Ok(None);
    }
    let marked = tools.selected(false).ok().flatten().map(|s| s.text);
    let (from, text) = match marked.filter(|t| !t.trim().is_empty()) {
        Some(text) => ("označený text", text), // jen česky: zadání modelu a poznámka do záznamu
        None => ("schránka", tools.copied(false)?), // jen česky: zadání modelu a poznámka do záznamu
    };
    Ok((!text.trim().is_empty()).then(|| Material {
        from: from.into(),
        text: cut(&text, MOST),
        in_project: false,
    }))
}

/// Co z dlouhé odpovědi přečíst nahlas: první věty, zbytek je v okně.
pub fn aloud(answer: &str) -> String {
    const ENOUGH: usize = 260;
    let first = answer.split("```").next().unwrap_or_default();
    let first = crate::markdown::spoken(first);
    let mut said = String::new();
    for sentence in first.split_inclusive(['.', '!', '?']) {
        if !said.is_empty() && said.chars().count() + sentence.chars().count() > ENOUGH {
            break;
        }
        said += sentence;
    }
    let mut said: String = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if said.chars().count() > ENOUGH * 2 {
        said = said.chars().take(ENOUGH).collect::<String>() + "…";
    }
    let whole = crate::markdown::spoken(answer);
    let rest = whole.chars().count() > said.chars().count() + 5 || answer.contains("```");
    match (said.is_empty(), rest) {
        (true, _) => crate::reply::Text("Máte to napsané.", "I have written it for you.")
            .now()
            .into(),
        (false, true) => {
            said + crate::reply::Text(" Zbytek máte napsaný.", " The rest is written out.").now()
        }
        (false, false) => said,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programming_is_recognised() {
        let none: &[(String, String)] = &[];
        for text in [
            "Napiš mi v Pythonu funkci, která seřadí soubory podle data",
            "Jak v Rustu přečtu soubor po řádcích?",
            "Vysvětli mi tenhle kód",
            "Co dělá soubor main.rs v projektu Luna?",
            "Navrhni mi aplikaci na sledování výdajů",
            "Refaktoruj to",
            "Naprogramuj mi kalkulačku",
            "Oprav tu funkci ve schránce",
            "Proč se nepřeloží ten kód v Kotlinu?",
            "Najdi chybu v tom kódu",
            "Napiš funkci, která řekne, že je číslo sudé",
        ] {
            assert!(is_about(text, none), "{text}");
        }
        for text in [
            "Jaký je kód od dveří?",
            "Přečti QR kód",
            "Otevři Visual Studio Code",
            "Oprav, co jsem napsal",
            "Jaké bude počasí?",
            "Přidej úkol napsat testy",
            "Spusť web Seznam",
            "Co je to za chybu?",
            "Kdy vyjde nová verze Kotlinu?",
            "Co je nového v Rustu? Přečti mi novinky",
            "Otevři aplikaci Spotify",
            "Jak se dělá svíčková?",
            "Napiš do vyhledávání levný stůl",
            "Jaké bude počasí v Kodani?",
            "Co vidět v Kodani?",
            "Jaké máš funkce?",
            "Kdy končí prezidentovi funkční období?",
            "Jaký je kód banky Fio?",
            "Najdi soubor faktura.txt",
            "Napiš Petrovi do Teams, že ten skript už běží",
            "Pokračuj",
        ] {
            assert!(!is_about(text, none), "{text}");
        }
        let code = vec![(
            "x".to_string(),
            "Tady je:\n```python\nx = 1\n```".to_string(),
        )];
        assert!(is_about("A v Rustu?", &code));
        assert!(is_about("Přidej k tomu testy", &code));
        assert!(is_about("Pokračuj", &code));
        assert!(is_about("continue", &code));
        assert!(!is_about("Ztlum hudbu", &code));
        assert!(!is_about("Děkuju", &code));
    }

    /// Povely a otázky z měření nesmí skončit u vývojářky.
    #[test]
    fn ordinary_sentences_stay_ordinary() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("mereni");
        let mut wrong = Vec::new();
        for file in std::fs::read_dir(dir).unwrap().flatten() {
            if file.path().extension().is_some_and(|e| e == "tsv") {
                let text = std::fs::read_to_string(file.path()).unwrap();
                // „vývoj“ v `dvojice.tsv` jsou povely z návodu, které k programování patří.
                let said = text.lines().filter(|l| !l.ends_with("\tvývoj"));
                let said = said.filter_map(|l| l.split('\t').next());
                wrong.extend(said.filter(|s| is_about(s, &[])).map(String::from));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn programming_is_recognised_in_english() {
        let code = vec![(
            "x".to_string(),
            "Tady je:\n```python\nx = 1\n```".to_string(),
        )];
        let set = include_str!("../mereni/dvojice.tsv");
        let mut wrong = Vec::new();
        for line in set.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let cells: Vec<&str> = line.split('\t').collect();
            let (czech, english) = (cells[0], cells[1]);
            // U povelů z návodu k programování platí totéž co česky, ostatní sem nepatří.
            if cells.get(2) == Some(&"vývoj") {
                for history in [&[][..], &code] {
                    if is_about(czech, history) != is_about(english, history) {
                        wrong.push(english);
                    }
                }
            } else if is_about(english, &[]) {
                wrong.push(english);
            }
        }
        for text in [
            "find the bug in this code",
            "fix my script",
            "write a function which says whether a number is even",
            "why does main.rs crash",
            "write a method that reverses a string in Java",
            "write a regex that matches dates",
            "write a loop that prints ten numbers",
            "write a Python decorator that logs calls",
            "write a function that validates an email",
            "write a method to sort a list that contains nulls",
            "write a loop to go over the files that changed",
            "what does the new function in main.rs do",
            "what does new do in Java",
            "write unit tests for the parser",
            "write me a program that counts words",
            "write the code for a class with a loop",
        ] {
            if !is_about(text, &[]) {
                wrong.push(text);
            }
        }
        for text in [
            "what is the door code",
            "what's the discount code",
            "read the QR code",
            "open Visual Studio Code",
            "write to Petr in Teams that the script is already running",
            "add a task write tests",
            "what's new in Rust",
            "how did people react",
            "find the file invoice.txt",
            "write an email to my boss about the test on Monday",
            "write a message to Petr that the script is already running",
            "what time is my class",
            "what is new in Rust",
            "write a speech for my class",
            "write a training program for next week",
            "write down that I have a test on Monday",
            "write a poem about a test",
        ] {
            if is_about(text, &[]) {
                wrong.push(text);
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn files_with_secrets_stay_closed() {
        for name in [
            "secrets.py",
            "credentials.ts",
            "hesla.txt",
            ".env.local",
            "server.key",
        ] {
            assert!(!is_open(Path::new(name)), "{name}");
        }
        for name in ["main.rs", "token_count.rs", "password_field.kt"] {
            assert!(is_open(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn project_files_are_found_and_secrets_are_not() {
        let home = std::env::temp_dir().join(format!("luna-vyvoj-{}", std::process::id()));
        let src = home.join("RS.Vydaje/src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(home.join("RS.Vydaje/target")).unwrap();
        std::fs::write(src.join("main.rs"), "fn main() {}").unwrap();
        std::fs::write(home.join("RS.Vydaje/Cargo.toml"), "[package]").unwrap();
        std::fs::write(home.join("RS.Vydaje/.env"), "HESLO=1").unwrap();
        std::fs::write(home.join("RS.Vydaje/hesla.txt"), "tajne").unwrap();
        std::fs::write(home.join("RS.Vydaje/target/x.rs"), "x").unwrap();
        let find = |text: &str| from_project(&home, text);
        // Chybějící soubor se hlásí jen u věty, která se na něj ptá.
        for said in [
            "what does nikde.rs do",
            "explain nikde.rs",
            "why does nikde.rs crash",
        ] {
            assert!(find(said).is_err(), "{said}");
        }
        assert!(find("how do I name a file nikde.rs").unwrap().is_none());
        let file = find("Co dělá main.rs v projektu Vydaje?").unwrap().unwrap();
        assert_eq!(file.from, "RS.Vydaje/src/main.rs");
        assert_eq!(file.text, "fn main() {}");
        let all = find("Podívej se na projekt Vydaje").unwrap().unwrap();
        assert!(all.text.contains("src/main.rs") && all.text.contains("[package]"));
        for hidden in ["env", "hesla", "tajne", "target/"] {
            assert!(!all.text.contains(hidden), "{hidden}: {}", all.text);
        }
        assert!(find("Co dělá neni.rs?").is_err());
        assert_eq!(find("Jak v neni.toml přidám závislost?").unwrap(), None);
        // Stejný soubor ve dvou projektech
        std::fs::create_dir_all(home.join("Web/src")).unwrap();
        std::fs::write(home.join("Web/src/main.rs"), "web").unwrap();
        assert!(find("Co dělá main.rs?").is_err());
        assert_eq!(
            find("Co dělá main.rs v projektu Web?")
                .unwrap()
                .unwrap()
                .text,
            "web"
        );
        assert_eq!(find("Jak v Rustu přečtu soubor?").unwrap(), None);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn only_the_beginning_is_read_aloud() {
        assert_eq!(aloud("Stačí `sort`."), "Stačí sort.");
        let long = "Použijte frontu.\n\n```rust\nlet x = 1;\n```\n\nPak ještě tohle.";
        assert_eq!(aloud(long), "Použijte frontu. Zbytek máte napsaný.");
        assert_eq!(aloud("```py\nx\n```"), "Máte to napsané.");
    }
}
