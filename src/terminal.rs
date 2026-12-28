//! Příkazy ve viditelném okně terminálu.
//!
//! Spustí se jen to, co uživatel předem slyšel nebo viděl a potvrdil, viz [`crate::policy`].
//! Příkaz se napíše, na obrazovce se ověří, že na prázdném řádku stojí přesně on, a teprve
//! potom přijde Enter. Do terminálu, ve kterém běží sama Luna, se nepíše nikdy: jeho vstup
//! jsou povely a příkaz by si tam mohl odsouhlasit sám sebe.

use anyhow::{Result, ensure};

use crate::{matcher::normalize, reply::Text, say, screen, shell};

/// Kolik výstupu stačí vidět. Konec je důležitější než začátek.
const MAX_OUTPUT: usize = 6000;

/// Kam příkaz půjde.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// Terminál, který má uživatel vepředu.
    Front(isize),
    /// Okno, které Luna otevřela dřív.
    Own(isize),
    New,
}

impl Place {
    pub fn spoken(self) -> &'static str {
        match self {
            Self::Front(_) => Text(
                "v terminálu, který máte vepředu",
                "in the terminal you have in front",
            ),
            Self::Own(_) => Text("ve svém terminálu", "in my terminal"),
            Self::New => Text("v novém terminálu", "in a new terminal"),
        }
        .now()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub output: String,
    /// Terminál zase čeká na další příkaz.
    pub finished: bool,
}

/// Co uživatel chce s terminálem.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Run(String),
    /// Řekl jen, co se má stát. Příkaz k tomu připraví Claude.
    Prepare,
    Stop,
    /// „Co je v terminálu?“
    Look,
}

/// Programy, u kterých jde větu vzít doslova jako příkaz.
const KNOWN: &[&str] = &[
    "git",
    "gh",
    "cargo",
    "rustup",
    "rustc",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "node",
    "python",
    "pip",
    "docker",
    "kubectl",
    "dotnet",
    "go",
    "java",
    "mvn",
    "gradle",
    "make",
    "cmake",
    "ipconfig",
    "ping",
    "tracert",
    "nslookup",
    "netstat",
    "whoami",
    "hostname",
    "systeminfo",
    "tasklist",
    "dir",
    "ls",
    "cd",
    "pwd",
    "cls",
    "clear",
    "tree",
    "type",
    "cat",
    "echo",
    "winget",
    "ssh",
    "code",
    "claude",
    "ollama",
    "nvidia-smi",
    "ver",
    "date",
];

fn is_terminal_word(word: &str) -> bool {
    ["terminal", "konzol", "povershell"]
        .iter()
        .any(|p| word.starts_with(p))
}

/// „Spusť v terminálu git status“, „zastav to v terminálu“, „co je v terminálu“
pub fn said(text: &str) -> Option<Said> {
    let plain = |w: &str| normalize(w).join("");
    let original: Vec<&str> = text.split_whitespace().collect();
    let mut words: Vec<(String, &str)> = original.iter().map(|w| (plain(w), *w)).collect();
    // „Do příkazové řádky“ jako jedno slovo.
    if let Some(i) = words.windows(2).position(|w| {
        w[0].0.starts_with("prikazov") && (w[1].0.starts_with("radk") || w[1].0.starts_with("rad"))
    }) {
        words.remove(i + 1);
        words[i].0 = "terminal".into();
    }
    let at = words.iter().position(|(w, _)| is_terminal_word(w))?;
    if words.len() > 40 || crate::matcher::is_negated(text) {
        return None;
    }
    let polite = [
        "prosim", "te", "vas", "luno", "tak", "a", "ted", "muzes", "mi",
    ];
    let first = words
        .iter()
        .position(|(w, _)| !polite.contains(&w.as_str()))?;
    let verb = words[first].0.as_str();
    let starts = |list: &[&str]| list.iter().any(|p| verb.starts_with(p));
    if starts(&["zastav", "prerus", "ukonci", "stopni"]) && words.len() <= 7 {
        // „Ukonči terminál“ zavírá okno, „ukonči příkaz v terminálu“ jen to, co v něm běží.
        let inside = at > 0 && ["v", "ve"].contains(&words[at - 1].0.as_str());
        return inside.then_some(Said::Stop);
    }
    if starts(&["spust", "pust", "zadej", "napis", "proved", "vikonej"]) {
        // „Spusť terminál“ jen otevírá program.
        let mut rest: Vec<(usize, &(String, &str))> =
            words.iter().enumerate().skip(first + 1).collect();
        let before = ["v", "ve", "do", "na"];
        rest.retain(|(i, (w, _))| {
            *i != at && !(i + 1 == at && before.contains(&w.as_str())) && *i != first
        });
        let filler = ["mi", "prosim", "prikaz", "tam", "tohle"];
        while rest
            .first()
            .is_some_and(|(_, (w, _))| filler.contains(&w.as_str()))
        {
            rest.remove(0);
        }
        let name = rest.first()?.1.0.clone();
        let command: Vec<&str> = rest.iter().map(|(_, (_, raw))| *raw).collect();
        let command = command.join(" ");
        // Přepis řeči končí tečkou, „cd ..“ ne.
        let command = match command.strip_suffix(['.', '!', '?']) {
            Some(cut) if !cut.ends_with(['.', ' ']) => cut,
            _ => &command,
        };
        let head = command.split(' ').next().unwrap_or_default().to_lowercase();
        if KNOWN.contains(&head.as_str()) && command.is_ascii() {
            return Some(Said::Run(format!("{head}{}", &command[head.len()..])));
        }
        return (!name.is_empty()).then_some(Said::Prepare);
    }
    let joined = format!(" {} ", normalize(text).join(" "));
    let asks = [
        "co je",
        "co pise",
        "co vip",
        "co se",
        "co tam",
        "jak dopad",
        "jak to dopad",
        "dobehl",
        "skoncil",
        "chib",
        "podivej",
        "mrkni",
        "vidis",
        "precti",
        "rekni",
    ];
    (words.len() <= 16 && asks.iter().any(|a| joined.contains(&format!(" {a}"))) && at > 0)
        .then_some(Said::Look)
}

/// Do terminálu smí jen příkaz na jednom řádku, který je celý vidět.
pub fn check(command: &str) -> Result<()> {
    shell::check(command)?;
    ensure!(
        command.lines().count() == 1 && command.trim() == command,
        say!(
            "do terminálu píšu jen jeden řádek, bez mezer kolem",
            "I type only a single line into the terminal, with no spaces around it"
        )
    );
    Ok(())
}

/// Poslední řádek, když terminál čeká na příkaz a nic v něm rozepsaného není.
///
/// Dvojtečka chybí schválně, tou končí dotazy na heslo.
pub fn prompt(text: &str) -> Option<&str> {
    let line = text.trim_end().lines().last()?.trim();
    line.ends_with(['>', '$', '#', '%', '❯', '➜', '»', 'λ'])
        .then_some(line)
}

fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Text za místem, kde za výzvou stojí příkaz. Dlouhý příkaz terminál láme na víc řádků.
fn after<'a>(text: &'a str, prompt: &str, command: &str) -> Option<&'a str> {
    let wanted = squeeze(prompt) + &squeeze(command);
    let end = squeeze(text).rfind(&wanted)? + wanted.len();
    let mut passed = 0;
    for (i, c) in text.char_indices() {
        if passed >= end {
            return Some(&text[i..]);
        }
        if !c.is_whitespace() {
            passed += c.len_utf8();
        }
    }
    (passed == end).then_some("")
}

/// Je na řádku napsaný právě tenhle příkaz? Za ním smí být jen našeptaný konec řádku.
pub fn is_typed(text: &str, prompt: &str, command: &str) -> bool {
    after(text.trim_end(), prompt, command)
        .is_some_and(|rest| rest.trim_end().lines().skip(1).all(|l| l.trim().is_empty()))
}

/// Co příkaz vypsal a jestli už doběhl.
pub fn result(text: &str, prompt_before: &str, command: &str) -> Done {
    let finished = prompt(text).is_some();
    // Po vyčištění obrazovky tam příkaz už není.
    let output = after(text, prompt_before, command)
        .unwrap_or_default()
        .trim_end();
    let output = match output.rfind('\n') {
        Some(last) if finished => &output[..last],
        None if finished => "",
        _ => output,
    };
    Done {
        output: tail(&mask(output), MAX_OUTPUT),
        finished,
    }
}

/// Konec textu, začátek dlouhého výpisu se vynechá.
pub fn tail(text: &str, most: usize) -> String {
    let text = text.trim();
    let length = text.chars().count();
    if length <= most {
        return text.into();
    }
    let end: String = text.chars().skip(length - most).collect();
    say!("… začátek vynechán\n{end}", "… beginning left out\n{end}")
}

/// Začerní klíče a hesla, které příkazy běžně vypisují.
pub fn mask(text: &str) -> String {
    const HIDDEN: &str = "•••";
    const KEYS: &[&str] = &[
        "sk-",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "ASIA",
        "AIza",
        "eyJ",
        "npm_",
        "hf_",
    ];
    const NAMES: &[&str] = &[
        "passw",
        "token",
        "secret",
        "api_key",
        "apikey",
        "api-key",
        "access_key",
        "accesskey",
        "private_key",
        "heslo",
        "credential",
        "connectionstring",
        "authorization",
    ];
    let mut inside_key = false;
    let line = |line: &str| -> String {
        if line.contains("-----BEGIN") && line.contains("KEY") {
            inside_key = true;
        }
        if inside_key {
            inside_key = !line.contains("-----END");
            return HIDDEN.into();
        }
        // „NAZEV_TOKENU = hodnota“, „heslo: hodnota“ i dva sloupce tabulky
        let lower = line.to_ascii_lowercase();
        if let Some(name) = NAMES.iter().filter_map(|n| lower.find(n)).min() {
            let rest = &line[name..];
            let value = rest
                .find(['=', ':'])
                .map(|i| i + 1)
                .or_else(|| rest.find("  "));
            if let Some(value) = value
                && !rest[value..].trim().is_empty()
            {
                return format!("{} {HIDDEN}", line[..name + value].trim_end());
            }
        }
        let mut out = String::with_capacity(line.len());
        for part in line.split_inclusive(|c: char| c.is_whitespace() || "\"'=,;()".contains(c)) {
            let key = KEYS.iter().any(|k| part.starts_with(k)) && part.trim().len() >= 16;
            if key {
                out += HIDDEN;
                out.extend(part.chars().last().filter(|c| c.is_whitespace()));
            } else {
                out += part;
            }
        }
        out
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// Programy s příkazovou řádkou, do kterých jde psát.
pub fn is_terminal(app: &str) -> bool {
    [
        "windowsterminal",
        "openconsole",
        "conhost",
        "cmd",
        "powershell",
        "pwsh",
        "mintty",
        "wezterm-gui",
        "alacritty",
    ]
    .contains(&app)
}

/// Otázka na svolení. `purpose` má jen příkaz od Clauda, ten také uvidí výsledek.
pub fn consent(
    command: &str,
    purpose: Option<&str>,
    place: Place,
    untrusted: bool,
) -> crate::policy::Rule {
    use crate::policy::Rule;
    let place = place.spoken();
    let mut question = match purpose {
        None => say!(
            "Mám spustit příkaz {} {place}?",
            "Should I run the command {} {place}?",
            screen::short(command, 200)
        ),
        Some(purpose) => say!(
            "{purpose} Spustím to {place}, výsledek uvidí Claude. Můžu?",
            "{purpose} I will run it {place}, Claude will see the result. May I?"
        ),
    };
    if untrusted || shell::is_destructive(command) {
        let web = if untrusted {
            Text(
                " V rozhovoru je cizí text, který mohl příkaz podstrčit.",
                " The conversation contains outside text that may have planted the command.",
            )
            .now()
        } else {
            ""
        };
        question = say!(
            "Pozor, příkaz může něco změnit nebo smazat.{web} {question}",
            "Careful, the command may change or delete something.{web} {question}"
        );
        return Rule::Firm(question);
    }
    Rule::Ask(question)
}

#[cfg(windows)]
pub use win::{all, place, read, run, step_aside, stop};

#[cfg(windows)]
mod win {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        sync::Mutex,
        thread::sleep,
        time::{Duration, Instant},
    };

    use anyhow::{Context, Result, bail, ensure};
    use windows_sys::Win32::{
        System::{
            Console::{GetConsoleTitleW, GetConsoleWindow},
            Threading::CREATE_NO_WINDOW,
        },
        UI::{
            Input::KeyboardAndMouse::{VK_BACK, VK_CONTROL, VK_RETURN},
            WindowsAndMessaging::{
                GA_ROOTOWNER, GetAncestor, GetForegroundWindow, IsWindow, IsWindowVisible,
            },
        },
    };

    use super::{Done, Place, check, is_terminal, is_typed, mask, prompt, result, tail};
    use crate::{closing, say, uia, window};

    /// Jak dlouho se čeká na výsledek. Delší příkaz běží dál a výsledek je v okně.
    const PATIENCE: Duration = Duration::from_secs(20);

    /// Okno, které otevřela Luna.
    static OWN: Mutex<Option<isize>> = Mutex::new(None);

    /// Běží v tom okně sama Luna?
    fn is_ours(terminal: isize, app: &str) -> bool {
        // SAFETY: funkce jen čtou.
        unsafe {
            let console = GetConsoleWindow();
            if console.is_null() {
                return false;
            }
            let owner = GetAncestor(console, GA_ROOTOWNER);
            // Windows Terminal dává konzoli jen neviditelné okno. Když se k němu nehlásí,
            // nejde poznat, které je to pravé.
            let unknown = owner == console && IsWindowVisible(console) == 0;
            owner as isize == terminal
                || (unknown && ["windowsterminal", "openconsole"].contains(&app))
        }
    }

    /// Otevřené terminály kromě toho s Lunou a co v nich je, vrchní první.
    pub fn all() -> Vec<(isize, String)> {
        closing::on_taskbar()
            .into_iter()
            .filter(|w| is_terminal(&w.app) && !is_ours(w.window, &w.app))
            .filter_map(|w| Some((w.window, uia::terminal_text(w.window).ok()?)))
            .collect()
    }

    /// Když je vepředu okno, ve kterém Luna běží, dá dopředu to pod ním. „Podívej se“
    /// nikdy neznamená Lunin vlastní výpis.
    pub fn step_aside() -> Result<()> {
        let (front, app) = uia::front()?;
        if !is_terminal(&app) || !is_ours(front, &app) {
            return Ok(());
        }
        let shown = closing::on_taskbar();
        let mut title = [0u16; 512];
        // SAFETY: funkce zapíše nejvýš délku pole.
        let length = unsafe { GetConsoleTitleW(title.as_mut_ptr(), title.len() as u32) };
        let title = String::from_utf16_lossy(&title[..(length as usize).min(title.len())]);
        // Windows Terminal může mít vepředu i cizí kartu. Ta se jmenuje jinak.
        if shown
            .iter()
            .any(|w| w.window == front && w.title.trim() != title.trim())
        {
            return Ok(());
        }
        let next = shown
            .iter()
            .find(|w| w.window != front && !w.minimized)
            .with_context(|| {
                say!(
                    "vepředu je jen moje vlastní okno",
                    "only my own window is in front"
                )
            })?;
        window::bring(next.window as _)?;
        sleep(Duration::from_millis(300));
        Ok(())
    }

    pub fn place() -> Place {
        if let Ok((front, app)) = uia::front()
            && is_terminal(&app)
            && !is_ours(front, &app)
        {
            return Place::Front(front);
        }
        let own = *OWN.lock().unwrap();
        match own {
            // Číslo okna mohl mezitím dostat jiný program.
            Some(window)
                // SAFETY: neplatné okno vrátí nulu.
                if unsafe { IsWindow(window as _) } != 0
                    && uia::app_of(window).is_ok_and(|a| is_terminal(&a)) =>
            {
                Place::Own(window)
            }
            _ => Place::New,
        }
    }

    /// Vlastní okno PowerShellu v klasické konzoli, ať je jisté, které to je.
    fn open() -> Result<isize> {
        let start = Instant::now();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let title = format!("Luna terminala {}", now.as_millis() % 1_000_000);
        // Přes `start` dostane PowerShell vlastní vstup, jinak by hned skončil.
        let line = format!(
            "/d /c start \"\" conhost.exe powershell.exe -NoLogo -NoProfile -NoExit \
             -Command \"$Host.UI.RawUI.WindowTitle='{title}'\""
        );
        let mut shell = Command::new("cmd.exe");
        shell
            .raw_arg(line)
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(home) = std::env::home_dir() {
            shell.current_dir(home);
        }
        let status = shell
            .status()
            .with_context(|| say!("terminál nejde otevřít", "the terminal can’t be opened"))?;
        ensure!(
            status.success(),
            say!("terminál nejde otevřít", "the terminal can’t be opened")
        );
        while start.elapsed() < Duration::from_secs(15) {
            sleep(Duration::from_millis(250));
            if let Some(window) = closing::window_titled(&title)
                && uia::app_of(window).is_ok_and(|a| is_terminal(&a))
                && uia::terminal_text(window).is_ok_and(|t| prompt(&t).is_some())
            {
                *OWN.lock().unwrap() = Some(window);
                return Ok(window);
            }
        }
        bail!(say!("terminál se neotevřel", "the terminal did not open"));
    }

    fn is_front(window: isize) -> bool {
        // SAFETY: bez parametrů.
        unsafe { GetForegroundWindow() as isize == window }
    }

    /// Napíše příkaz tam, kam uživatel svolil, a počká na výsledek.
    pub fn run(asked: Place, command: &str) -> Result<Done> {
        check(command)?;
        ensure!(
            place() == asked,
            say!(
                "vepředu je mezitím jiné okno, příkaz jsem nespustila",
                "another window is in front now, I did not run the command"
            )
        );
        let window = match asked {
            Place::Front(window) | Place::Own(window) => window,
            Place::New => open()?,
        };
        if window::bring(window as _)? {
            sleep(Duration::from_millis(300));
        }
        let before = uia::terminal_text(window)?;
        let ready = prompt(&before).with_context(|| {
            say!(
                "terminál teď nečeká na příkaz, nebo je v něm něco rozepsaného",
                "the terminal is not waiting for a command, or something is half typed in it"
            )
        })?;
        uia::type_into(window, command)?;
        // Heslo ani program, který klávesy polyká, by příkaz neukázaly.
        let start = Instant::now();
        while !is_typed(&uia::terminal_text(window)?, ready, command) {
            if start.elapsed() > Duration::from_secs(3) {
                for _ in 0..command.encode_utf16().count() {
                    if is_front(window) {
                        window::press(&[VK_BACK]);
                    }
                }
                bail!(say!(
                    "příkaz se v terminálu neukázal celý, tak jsem ho nespustila",
                    "the command did not show up whole in the terminal, so I did not run it"
                ));
            }
            sleep(Duration::from_millis(150));
        }
        ensure!(
            is_front(window),
            say!(
                "vepředu je mezitím jiné okno, příkaz jsem nespustila",
                "another window is in front now, I did not run the command"
            )
        );
        window::press(&[VK_RETURN]);

        let (start, mut last, mut still) = (Instant::now(), String::new(), 0);
        loop {
            sleep(Duration::from_millis(300));
            let now = uia::terminal_text(window)?;
            still = if now == last { still + 1 } else { 0 };
            let done = result(&now, ready, command);
            if (done.finished && still >= 2) || start.elapsed() > PATIENCE {
                return Ok(done);
            }
            last = now;
        }
    }

    fn existing() -> Result<isize> {
        match place() {
            Place::Front(window) | Place::Own(window) => Ok(window),
            Place::New => bail!(say!(
                "vepředu žádný terminál není",
                "there is no terminal in front"
            )),
        }
    }

    /// Konec textu v terminálu, bez hesel a klíčů.
    pub fn read(most: usize) -> Result<String> {
        Ok(tail(&mask(&uia::terminal_text(existing()?)?), most))
    }

    /// Ctrl+C v terminálu.
    pub fn stop(asked: Place) -> Result<()> {
        let window = existing()?;
        ensure!(
            place() == asked,
            say!(
                "vepředu je mezitím jiné okno",
                "another window is in front now"
            )
        );
        if window::bring(window as _)? {
            sleep(Duration::from_millis(300));
        }
        ensure!(
            is_front(window),
            say!(
                "terminál se nepodařilo dát dopředu",
                "the terminal could not be brought to the front"
            )
        );
        window::press(&[VK_CONTROL, u16::from(b'C')]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Rule;

    #[test]
    fn what_to_do_is_recognised() {
        let run = |c: &str| Some(Said::Run(c.into()));
        for (text, expected) in [
            ("Spusť v terminálu git status.", run("git status")),
            (
                "Zadej do příkazové řádky ipconfig /all",
                run("ipconfig /all"),
            ),
            (
                "Prosím tě, napiš do terminálu Cargo build --release.",
                run("cargo build --release"),
            ),
            (
                "Spusť git log --oneline v PowerShellu.",
                run("git log --oneline"),
            ),
            ("Spusť v terminálu příkaz cd ..", run("cd ..")),
            ("Spusť v terminálu testy projektu.", Some(Said::Prepare)),
            (
                "Zadej do terminálu výpis velkých souborů.",
                Some(Said::Prepare),
            ),
            ("Zastav to v terminálu.", Some(Said::Stop)),
            ("Přeruš příkaz v příkazové řádce.", Some(Said::Stop)),
            ("Co je v terminálu?", Some(Said::Look)),
            ("Jak to dopadlo v terminálu?", Some(Said::Look)),
            ("Co je to za chybu v konzoli?", Some(Said::Look)),
            ("Otevři terminál.", None),
            ("Spusť terminál.", None),
            ("Zavři terminál.", None),
            ("Ukonči terminál.", None),
            ("Nespouštěj v terminálu nic.", None),
            ("Spusť Spotify.", None),
            ("Co je to fotosyntéza?", None),
        ] {
            assert_eq!(said(text), expected, "{text}");
        }
    }

    #[test]
    fn only_an_empty_line_takes_a_command() {
        assert_eq!(prompt("a\nPS C:\\x> \n\n"), Some("PS C:\\x>"));
        assert_eq!(prompt("jiri@pc:~$ "), Some("jiri@pc:~$"));
        for text in [
            "",
            "Password: ",
            "PS C:\\x> git",
            "Pokračovat? [y/N]",
            "Building...",
        ] {
            assert_eq!(prompt(text), None, "{text}");
        }
        let ready = "PS C:\\x>";
        assert!(is_typed("x\nPS C:\\x> git status  \n", ready, "git status"));
        // Zalomený dlouhý příkaz a našeptaný konec.
        assert!(is_typed("PS C:\\x> git sta\ntus", ready, "git status"));
        assert!(is_typed(
            "PS C:\\x> git status --short",
            ready,
            "git status"
        ));
        assert!(!is_typed("PS C:\\x> rm x; git status", ready, "git status"));
        assert!(!is_typed(
            "PS C:\\x> git status\nhotovo\nPS C:\\x>",
            ready,
            "git status"
        ));
        assert!(!is_typed("PS C:\\x>", ready, "git status"));
        assert!(check("git status").is_ok());
        assert!(check("git status\ndel x").is_err() && check(" git").is_err());
    }

    #[test]
    fn output_is_separated() {
        let ready = "PS C:\\x>";
        let text = "PS C:\\x> dir\nstaré\nPS C:\\x> dir\n\na.txt\nž.txt\n\nPS C:\\x>\n\n";
        let done = result(text, ready, "dir");
        assert_eq!(
            (done.output.as_str(), done.finished),
            ("a.txt\nž.txt", true)
        );
        let done = result(
            "PS C:\\x> ping x -t\nodpověď 1\nodpověď 2",
            ready,
            "ping x -t",
        );
        assert_eq!(
            (done.output.as_str(), done.finished),
            ("odpověď 1\nodpověď 2", false)
        );
        assert_eq!(result("PS C:\\x>", ready, "cls").output, "");
        assert_eq!(
            result("PS C:\\x> cd ..\nPS C:\\>", ready, "cd ..").output,
            ""
        );
        assert!(tail(&"a".repeat(50), 10).ends_with("\naaaaaaaaaa"));
    }

    #[test]
    fn secrets_are_masked() {
        let text = "PATH=C:\\x\nGITHUB_TOKEN=abc123\nheslo: tajne slovo\nDB_PASSWORD   hunter2\n\
                    klic sk-ant-abcdefghijklmnop konec\n-----BEGIN PRIVATE KEY-----\nabcd\n\
                    -----END PRIVATE KEY-----\ntoken count is 5";
        let safe = mask(text);
        for secret in ["abc123", "tajne", "hunter2", "abcdefgh", "abcd"] {
            assert!(!safe.contains(secret), "{safe}");
        }
        for kept in ["PATH=C:\\x", "konec", "token count is 5"] {
            assert!(safe.contains(kept), "{safe}");
        }
    }

    #[test]
    fn every_command_needs_consent() {
        let front = Place::Front(1);
        let ask = |c, p, untrusted| consent(c, p, front, untrusted);
        assert!(matches!(ask("git status", None, false), Rule::Ask(q) if q.contains("git status")));
        assert!(
            matches!(ask("git status", Some("Ukážu změny."), false), Rule::Ask(q) if q.contains("Claude"))
        );
        assert!(matches!(
            ask("git status", Some("Ukážu změny."), true),
            Rule::Firm(_)
        ));
        for command in [
            "del x",
            "git push --force",
            "sudo ls",
            "docker system prune",
        ] {
            assert!(
                matches!(ask(command, None, false), Rule::Firm(_)),
                "{command}"
            );
        }
    }

    /// Otevře vlastní okno, spustí v něm neškodné příkazy a zavře ho.
    #[cfg(windows)]
    #[test]
    #[ignore = "ukáže okno a píše do něj"]
    fn own_terminal_runs_commands() {
        assert_eq!(place(), Place::New, "vepředu je cizí terminál");
        let done = run(Place::New, "echo 'žluťoučký kůň'; $x=1").unwrap();
        assert_eq!(
            (done.output.as_str(), done.finished),
            ("žluťoučký kůň", true)
        );
        let own = place();
        assert!(matches!(own, Place::Front(_) | Place::Own(_)), "{own:?}");
        // Svolení platí jen pro okno z otázky.
        assert!(run(Place::New, "echo ne").is_err());
        // Dlouhý příkaz se zalomí, stejná písmena za sebou konzole ráda slučuje.
        let text = "aabbbcddee".repeat(20);
        let done = run(place(), &format!("echo {text}")).unwrap();
        assert_eq!(done.output.split_whitespace().collect::<String>(), text);
        assert!(read(3000).unwrap().contains("žluťoučký"));
        // Dotaz na heslo příkaz nedostane.
        run(
            place(),
            "function p { Read-Host -AsSecureString 'Password' }",
        )
        .unwrap();
        crate::uia::type_into(window_of(place()), "p").unwrap();
        crate::window::press(&[13]);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(run(place(), "echo tajne").is_err());
        assert!(!read(3000).unwrap().contains("***"));
        stop(place()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        crate::uia::type_into(window_of(place()), "exit").unwrap();
        crate::window::press(&[13]);
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert_eq!(place(), Place::New);
    }

    /// Spouští se s oknem Windows Terminalu vepředu, které patří testu.
    #[cfg(windows)]
    #[test]
    #[ignore = "píše do okna vepředu"]
    fn front_terminal_runs_commands() {
        let (_, app) = crate::uia::front().unwrap();
        assert_eq!(app, "windowsterminal");
        assert!(read(3000).unwrap().contains("zkouska luna"), "cizí okno");
        let front = place();
        assert!(matches!(front, Place::Front(_)));
        let done = run(front, "echo 'žluťoučký \"kůň\" @ 100 %'").unwrap();
        assert_eq!(done.output, "žluťoučký \"kůň\" @ 100 %");
    }

    /// Spouští se uvnitř terminálu: do vlastního okna se psát nesmí.
    #[cfg(windows)]
    #[test]
    #[ignore = "potřebuje běžet v terminálu vepředu"]
    fn own_console_is_never_used() {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let (_, app) = crate::uia::front().unwrap();
        assert!(is_terminal(&app), "{app}");
        assert_eq!(place(), Place::New);
    }

    #[cfg(windows)]
    fn window_of(place: Place) -> isize {
        match place {
            Place::Front(w) | Place::Own(w) => w,
            Place::New => panic!("okno není"),
        }
    }
}
