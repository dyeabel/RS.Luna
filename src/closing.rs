//! Zavření aplikace podle názvu.
//!
//! Nejdřív se zavřou okna stejně jako křížkem, takže se aplikace může zeptat na uložení.
//! Otázku předá uživateli [`crate::dialog`] a jeho odpověď stiskne. Co zůstane běžet bez okna
//! (Discord a Steam se křížkem jen schovají k hodinám), se ukončí natvrdo. Zaseknutá okna až
//! po dalším souhlasu. Nikdy se neukončí části, na kterých stojí samotné Windows.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    System::Threading::{IsProcessCritical, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::{
        Input::KeyboardAndMouse::IsWindowEnabled,
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            EnumWindows, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW,
            GetWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId,
            IsHungAppWindow, IsIconic, IsWindowVisible, PostMessageW, SW_HIDE, WM_CLOSE,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    },
};

use crate::{
    dialog::{self, Dialog, Question, Reply},
    matcher::normalize,
    reply::Text,
    say, uia,
};

/// Jak dlouho mají aplikace na uklizení po zavření oken.
const PATIENCE: Duration = Duration::from_secs(4);

/// Uložení většího dokumentu chvíli trvá.
const SAVING: Duration = Duration::from_secs(12);
/// Jak dlouho smí po stisku tlačítka mizet dialog, než se bere jako nová otázka.
const FADING: Duration = Duration::from_millis(2500);

#[derive(Debug, Clone, PartialEq)]
pub enum Closed {
    Done,
    /// Aplikace se na něco ptá.
    Asking(Dialog),
    /// Uživatel si zavření rozmyslel.
    Kept,
    NotRunning,
}

struct Window {
    handle: HWND,
    pid: u32,
    title: String,
}

struct Process {
    pid: sysinfo::Pid,
    exe: PathBuf,
    /// Běží v relaci přihlášeného uživatele, není to služba.
    mine: bool,
}

/// Viditelná okna s názvem.
fn windows() -> Vec<Window> {
    let mut list = all_windows();
    list.retain(|w| !w.title.is_empty());
    list
}

/// Viditelná okna v pořadí, jak leží na sobě. Dialogy název mít nemusí.
fn all_windows() -> Vec<Window> {
    unsafe extern "system" fn add(handle: HWND, list: LPARAM) -> i32 {
        // SAFETY: `list` je ukazatel na vektor z volání níže, které na konec výčtu čeká.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(handle, &mut pid);
            // Vlastní okna se vynechají dřív, než se čte název: ten Windows berou zprávou oknu
            // a vlákno Luny může zrovna čekat na volajícího.
            if IsWindowVisible(handle) != 0 && pid != std::process::id() {
                let mut text = [0u16; 512];
                let length = GetWindowTextW(handle, text.as_mut_ptr(), text.len() as i32);
                (*(list as *mut Vec<Window>)).push(Window {
                    handle,
                    pid,
                    title: String::from_utf16_lossy(&text[..length.max(0) as usize]),
                });
            }
        }
        1
    }
    let mut list = Vec::new();
    // SAFETY: vektor žije po celou dobu výčtu, ten běží na tomto vlákně.
    unsafe { EnumWindows(Some(add), &raw mut list as LPARAM) };
    list
}

/// Okno přesně s tímhle názvem.
pub fn window_titled(title: &str) -> Option<isize> {
    let window = windows().into_iter().find(|w| w.title == title)?;
    Some(window.handle as isize)
}

fn processes() -> Result<Vec<Process>> {
    let mut system = System::new()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let session = |pid| system.process(pid).and_then(sysinfo::Process::session_id);
    let mine = session(sysinfo::Pid::from_u32(std::process::id()));
    Ok(system
        .processes()
        .iter()
        .filter(|(pid, _)| pid.as_u32() != std::process::id())
        .filter_map(|(pid, p)| {
            Some(Process {
                pid: *pid,
                exe: p.exe()?.to_path_buf(),
                mine: p.session_id() == mine,
            })
        })
        .collect())
}

fn is_cloaked(window: &Window) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: zapisuje se jedno u32 dané velikosti.
    unsafe {
        DwmGetWindowAttribute(
            window.handle,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
    };
    cloaked != 0
}

/// Uspaná aplikace z Microsoft Store má okno, které na obrazovce není.
fn is_ghost(window: &Window, exe: &Path) -> bool {
    is_named(exe, "applicationframehost") && is_cloaked(window)
}

fn class_of(window: HWND) -> String {
    let mut text = [0u16; 64];
    // SAFETY: funkce zapíše nejvýš délku pole.
    let length = unsafe { GetClassNameW(window, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

/// Plocha a hlavní panel. Zavření plochy by nabídlo vypnutí počítače.
fn is_desktop(window: &Window) -> bool {
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ]
    .contains(&class_of(window.handle).as_str())
}

/// Samostatný dialog: okno, které svému vlastníkovi nedovolí pracovat.
fn is_modal(window: HWND) -> bool {
    // SAFETY: funkce jen čtou, neplatné okno vrátí nulu.
    let blocks = unsafe {
        let owner = GetWindow(window, GW_OWNER);
        !owner.is_null() && IsWindowEnabled(owner) == 0
    };
    blocks || class_of(window) == "#32770"
}

fn is_named(exe: &Path, stem: &str) -> bool {
    exe.file_stem()
        .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(stem))
}

/// „Discord“ je Discord.exe, „Google Chrome“ chrome.exe, „Epic Games Launcher“
/// EpicGamesLauncher.exe.
fn is_program(name: &str, exe: &Path) -> bool {
    let Some(stem) = exe.file_stem() else {
        return false;
    };
    let (name, stem) = (normalize(name), normalize(&stem.to_string_lossy()).concat());
    stem.chars().count() >= 3 && (name.concat() == stem || name.contains(&stem))
}

/// Název aplikace bývá v titulku poslední: „#obecné | Parta - Discord“, „Dopis - Word“.
fn is_titled(name: &str, title: &str) -> bool {
    let start = [" - ", " – ", " — ", " | "]
        .iter()
        .filter_map(|s| title.rfind(s).map(|i| i + s.len()))
        .max()
        .unwrap_or(0);
    let (name, last) = (normalize(name), normalize(&title[start..]));
    !last.is_empty() && name.ends_with(&last)
}

/// Programy s oknem na obrazovce v pořadí, jak leží na sobě.
pub fn open_programs() -> Vec<String> {
    let Ok(processes) = processes() else {
        return Vec::new();
    };
    let mut programs: Vec<String> = Vec::new();
    for window in windows() {
        let Some(exe) = exe_of(window.pid, &processes) else {
            continue;
        };
        // Plocha, lišty a uspané aplikace nejsou nic otevřeného.
        let desktop = is_named(exe, "explorer") && window.title == "Program Manager";
        if desktop || is_cloaked(&window) || is_overlay(&window) {
            continue;
        }
        let stem = exe.file_stem().unwrap_or_default().to_string_lossy();
        // Aplikace z Microsoft Store mají společné hostitelské okno.
        let program = match stem.eq_ignore_ascii_case("applicationframehost") {
            true => window.title.clone(),
            false => program_name(&stem),
        };
        if !programs.contains(&program) {
            programs.push(program);
        }
    }
    programs
}

/// Jméno programu, jak se o něm mluví, podle jména souboru bez přípony.
pub fn program_name(stem: &str) -> String {
    match stem.to_lowercase().as_str() {
        "explorer" => Text("Průzkumník", "Explorer").now().into(),
        "systemsettings" => Text("Nastavení", "Settings").now().into(),
        "windowsterminal" => Text("Terminál", "Terminal").now().into(),
        "msedge" => "Edge".into(),
        "code" => "Visual Studio Code".into(),
        "winword" => "Word".into(),
        "powerpnt" => "PowerPoint".into(),
        _ => {
            let first = stem.chars().take(1).flat_map(char::to_uppercase);
            first.chain(stem.chars().skip(1)).collect()
        }
    }
}

/// Okno na hlavním panelu.
pub struct Shown {
    pub window: isize,
    /// Jméno programu bez přípony, malými písmeny.
    pub app: String,
    pub title: String,
    pub minimized: bool,
}

/// Okna z hlavního panelu v pořadí, jak leží na sobě.
pub fn on_taskbar() -> Vec<Shown> {
    let processes = processes().unwrap_or_default();
    windows()
        .into_iter()
        .filter(|w| !is_desktop(w) && !is_cloaked(w) && !is_overlay(w))
        .filter_map(|w| {
            let exe = exe_of(w.pid, &processes)?;
            Some(Shown {
                window: w.handle as isize,
                app: exe.file_stem()?.to_string_lossy().to_lowercase(),
                // SAFETY: neplatné okno vrátí nulu.
                minimized: unsafe { IsIconic(w.handle) } != 0,
                title: w.title,
            })
        })
        .collect()
}

/// Lišta nebo překrytí, které se neukazuje mezi okny na hlavním panelu.
fn is_overlay(window: &Window) -> bool {
    // SAFETY: jen čte styl okna, neplatné vrátí nulu.
    let style = unsafe { GetWindowLongPtrW(window.handle, GWL_EXSTYLE) } as u32;
    style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
}

/// Cesta k programu běžícího procesu.
pub fn exe_path(pid: u32) -> Option<PathBuf> {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    Some(system.process(pid)?.exe()?.to_path_buf())
}

fn exe_of(pid: u32, processes: &[Process]) -> Option<&Path> {
    processes
        .iter()
        .find(|p| p.pid.as_u32() == pid)
        .map(|p| p.exe.as_path())
}

fn matching(name: &str, processes: &[Process]) -> Vec<Window> {
    windows()
        .into_iter()
        .filter(|w| {
            let Some(exe) = exe_of(w.pid, processes) else {
                return false;
            };
            // Složka „Discord“ v Průzkumníku není Discord.
            let folder = is_named(exe, "explorer") && !w.title.contains(['–', '-']);
            !is_ghost(w, exe)
                && !is_desktop(w)
                && (is_program(name, exe) || (is_titled(name, &w.title) && !folder))
        })
        .collect()
}

/// Okno aplikace, které leží nejvýš.
pub fn find_window(name: &str) -> Option<HWND> {
    let processes = processes().ok()?;
    let found = matching(name, &processes);
    let shown = found.iter().find(|w| !is_overlay(w));
    shown.or(found.first()).map(|w| w.handle)
}

/// Čísla procesů aplikace, třeba kvůli její hlasitosti.
pub fn process_ids(name: &str) -> Vec<u32> {
    let processes = processes().unwrap_or_default();
    let mut ids: Vec<u32> = matching(name, &processes).iter().map(|w| w.pid).collect();
    // Prohlížeče hrají z jiného procesu, než který má okno, ale ze stejného programu.
    let programs: Vec<PathBuf> = ids
        .iter()
        .filter_map(|id| exe_of(*id, &processes))
        .map(Path::to_path_buf)
        .collect();
    ids.extend(
        processes
            .iter()
            .filter(|p| is_program(name, &p.exe) || programs.contains(&p.exe))
            .map(|p| p.pid.as_u32()),
    );
    ids
}

/// Části Windows, bez kterých zmizí plocha nebo spadne přihlášení. Služby běží v jiné relaci.
const SHELL: &[&str] = &[
    "explorer",
    "applicationframehost",
    "conhost",
    "csrss",
    "ctfmon",
    "dllhost",
    "dwm",
    "fontdrvhost",
    "lockapp",
    "logonui",
    "rundll32",
    "runtimebroker",
    "searchhost",
    "securityhealthsystray",
    "shellexperiencehost",
    "shellhost",
    "sihost",
    "smartscreen",
    "startmenuexperiencehost",
    "svchost",
    "systemsettingsadminflows",
    "taskhostw",
    "textinputhost",
    "winlogon",
];

fn is_shell(exe: &Path) -> bool {
    SHELL.iter().any(|s| is_named(exe, s))
}

/// Proces, jehož konec by shodil Windows. Co se nedá zjistit, bere se tak také.
fn is_critical(pid: u32) -> bool {
    // SAFETY: handle se zavře a výstup je platné číslo.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return true;
        }
        let mut critical = 0;
        let known = IsProcessCritical(process, &mut critical) != 0;
        CloseHandle(process);
        !known || critical != 0
    }
}

/// Programy, které jde ukončit natvrdo.
fn removable<'a>(name: &str, processes: &'a [Process]) -> Vec<&'a Process> {
    processes
        .iter()
        .filter(|p| p.mine && is_program(name, &p.exe) && !is_shell(&p.exe))
        .collect()
}

pub fn is_running(name: &str) -> bool {
    processes()
        .is_ok_and(|all| !matching(name, &all).is_empty() || !removable(name, &all).is_empty())
}

/// Okna aplikace i s dialogy, které k nim patří.
fn family(name: &str, processes: &[Process]) -> Vec<Window> {
    let own: HashSet<HWND> = matching(name, processes).iter().map(|w| w.handle).collect();
    let pids: HashSet<u32> = matching(name, processes)
        .iter()
        .map(|w| w.pid)
        .filter(|pid| exe_of(*pid, processes).is_some_and(|exe| !is_shell(exe)))
        .chain(removable(name, processes).iter().map(|p| p.pid.as_u32()))
        .collect();
    let mut all = all_windows();
    all.retain(|w| {
        // SAFETY: funkce jen čte, neplatné okno vrátí nulu.
        let root = unsafe { GetAncestor(w.handle, GA_ROOTOWNER) };
        !is_cloaked(w)
            && !is_desktop(w)
            && (own.contains(&w.handle) || own.contains(&root) || pids.contains(&w.pid))
    });
    all
}

fn is_hung(window: &Window) -> bool {
    // SAFETY: funkce jen čte.
    unsafe { IsHungAppWindow(window.handle) != 0 }
}

/// Otázka, na které zavírání stojí. `modal`: hledat jen v samostatných dialozích.
fn question(name: &str, processes: &[Process], modal: bool) -> Option<Dialog> {
    family(name, processes).into_iter().find_map(|w| {
        let separate = is_modal(w.handle);
        if is_hung(&w) || (modal && !separate) {
            return None;
        }
        let found = dialog::read(&uia::dialog(w.handle as isize).ok()?, separate)?;
        // V nastavení zabezpečení a ve správcích hesel Luna jiná tlačítka nemačká.
        if matches!(found, Question::Choice(_)) {
            let app = uia::app_of(w.handle as isize).ok()?;
            crate::screen::check_app(&app, false).ok()?;
        }
        Some(Dialog {
            app: name.into(),
            question: found,
            window: w.handle as isize,
        })
    })
}

fn asking(name: &str, question: Question, window: Option<&Window>) -> Closed {
    Closed::Asking(Dialog {
        app: name.into(),
        question,
        window: window.map_or(0, |w| w.handle as isize),
    })
}

pub fn close(name: &str) -> Result<Closed> {
    close_within(name, PATIENCE)
}

fn close_within(name: &str, patience: Duration) -> Result<Closed> {
    let before = processes()?;
    let found = matching(name, &before);
    if found.is_empty() && removable(name, &before).is_empty() {
        return Ok(Closed::NotRunning);
    }
    // Zavření dialogu by odpovědělo „Zrušit“, nejdřív se na něj musí zeptat uživatele.
    if let Some(open) = question(name, &before, true) {
        return Ok(shown(open));
    }
    for window in &found {
        // SAFETY: neplatné okno funkce odmítne.
        let refused = unsafe {
            PostMessageW(window.handle, WM_CLOSE, 0, 0) == 0
                && GetLastError() == ERROR_ACCESS_DENIED
        };
        if refused {
            return Ok(asking(name, Question::Elevated, Some(window)));
        }
    }
    wait(
        name,
        if found.is_empty() {
            Duration::ZERO
        } else {
            patience
        },
    )
}

/// Dá dialog dopředu, ať uživatel vidí, na co odpovídá.
fn shown(dialog: Dialog) -> Closed {
    if let Err(e) = crate::window::bring(dialog.window as _) {
        crate::problem!("{e:#}");
    }
    Closed::Asking(dialog)
}

/// Počká, až se aplikace zavře, nebo na něco zeptá.
fn wait(name: &str, patience: Duration) -> Result<Closed> {
    let start = Instant::now();
    while start.elapsed() < patience {
        thread::sleep(Duration::from_millis(300));
        let now = processes()?;
        if matching(name, &now).is_empty() && removable(name, &now).is_empty() {
            return Ok(Closed::Done);
        }
        if let Some(asked) = question(name, &now, false) {
            return Ok(shown(asked));
        }
    }
    let after = processes()?;
    let left = family(name, &after);
    if let Some(window) = left.iter().find(|w| !w.title.is_empty() && !is_overlay(w)) {
        let hung = left.iter().any(is_hung);
        let question = if hung {
            Question::Hung
        } else {
            Question::Stuck
        };
        return Ok(asking(name, question, Some(window)));
    }
    kill(name)
}

/// Ukončí aplikaci natvrdo, i s okny.
pub fn kill(name: &str) -> Result<Closed> {
    let before = processes()?;
    let mut doomed: HashSet<u32> = removable(name, &before)
        .iter()
        .map(|p| p.pid.as_u32())
        .collect();
    let windows = matching(name, &before);
    for window in &windows {
        let pid = uia::pid_of(window.handle as isize);
        if exe_of(pid, &before).is_some_and(|exe| !is_shell(exe)) {
            doomed.insert(pid);
        }
    }
    if doomed.is_empty() {
        if windows.is_empty() {
            return Ok(Closed::NotRunning);
        }
        bail!(say!(
            "{name} drží plochu Windows, natvrdo ho neukončím",
            "{name} runs the Windows desktop, I will not force it to close"
        ));
    }
    doomed.retain(|pid| !is_critical(*pid));
    if doomed.is_empty() {
        bail!(say!(
            "{name} patří k Windows a jeho konec by je shodil",
            "{name} is part of Windows and ending it would bring Windows down"
        ));
    }
    let mut system = System::new()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    for pid in &doomed {
        // Číslo procesu mohl mezitím dostat jiný program.
        if let Some(p) = system.process(sysinfo::Pid::from_u32(*pid))
            && p.exe() == exe_of(*pid, &before)
        {
            p.kill();
        }
    }
    let start = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(300));
        let now = processes()?;
        if !now.iter().any(|p| doomed.contains(&p.pid.as_u32())) {
            return Ok(Closed::Done);
        }
        if start.elapsed() > Duration::from_secs(3) {
            return Ok(asking(name, Question::Elevated, None));
        }
    }
}

/// Požádá Windows o povolení a zavře program, který běží jako správce.
fn close_elevated(name: &str) -> Result<Closed> {
    let before = processes()?;
    let mut pids: Vec<u32> = matching(name, &before).iter().map(|w| w.pid).collect();
    pids.extend(removable(name, &before).iter().map(|p| p.pid.as_u32()));
    pids.sort_unstable();
    pids.dedup();
    pids.retain(|pid| !is_critical(*pid) && exe_of(*pid, &before).is_none_or(|exe| !is_shell(exe)));
    if pids.is_empty() {
        return Ok(Closed::NotRunning);
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let file = wide(&format!(r"{system}\System32\taskkill.exe"));
    let args: Vec<String> = pids.iter().map(|pid| format!("/PID {pid}")).collect();
    let (verb, args) = (wide("runas"), wide(&args.join(" ")));
    // SAFETY: řetězce jsou ukončené nulou a žijí po celou dobu volání.
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_HIDE,
        )
    };
    if (code as isize) <= 32 {
        bail!(
            Text(
                "Windows povolení nedostaly",
                "Windows did not get the permission"
            )
            .now()
        );
    }
    let start = Instant::now();
    while start.elapsed() < SAVING {
        thread::sleep(Duration::from_millis(300));
        if !processes()?.iter().any(|p| pids.contains(&p.pid.as_u32())) {
            return Ok(Closed::Done);
        }
    }
    bail!(say!(
        "{name} se pořád nezavřel, jeho okno teď musíte zavřít sami",
        "{name} has still not closed, you have to close its window yourself now"
    ))
}

/// Odpoví na otázku a počká, co bude dál. Může přijít další.
pub fn answer(asked: &Dialog, reply: &Reply) -> Result<Closed> {
    let name = &asked.app;
    match (&asked.question, reply) {
        (Question::Elevated, Reply::Force) => return close_elevated(name),
        (_, Reply::Force) => return kill(name),
        (Question::Stuck | Question::Hung | Question::Elevated, _) => return Ok(Closed::Kept),
        _ => {}
    }
    let choose = |elements: &[crate::screen::Element]| {
        let same =
            dialog::read(elements, is_modal(asked.window as _)) == Some(asked.question.clone());
        same.then(|| dialog::press(elements, &asked.question, reply))?
    };
    let file = match reply {
        Reply::Name(name) => Some(name.as_str()),
        _ => None,
    };
    match uia::answer(asked.window, file, choose) {
        // Dialog bez tlačítka „Zrušit“ zůstane, jak je.
        Err(_) if *reply == Reply::Cancel => return Ok(Closed::Kept),
        done => done?,
    }
    let start = Instant::now();
    while start.elapsed() < FADING {
        thread::sleep(Duration::from_millis(200));
        let now = question(name, &processes()?, false);
        if now.is_none_or(|q| q != *asked) {
            break;
        }
    }
    match reply {
        Reply::Cancel => Ok(Closed::Kept),
        // Po „Ne“ nebo „Zrušit“ má okno zůstat, znovu se nezavírá.
        Reply::Button(_) => Ok(match wait(name, PATIENCE)? {
            Closed::Asking(d) if matches!(d.question, Question::Stuck) => Closed::Kept,
            other => other,
        }),
        // Další okna aplikace mohl dialog blokovat, takže o zavření ještě nevědí.
        _ => Ok(match close_within(name, SAVING)? {
            Closed::NotRunning => Closed::Done,
            other => other,
        }),
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic};

    use super::*;
    use crate::tools::Place;

    #[test]
    fn programs_and_titles_are_recognised() {
        for (name, exe) in [
            ("Discord", r"C:\x\Discord.exe"),
            ("Google Chrome", r"C:\x\chrome.exe"),
            ("Visual Studio Code", r"C:\x\Code.exe"),
            ("Epic Games Launcher", r"C:\x\EpicGamesLauncher.exe"),
        ] {
            assert!(is_program(name, Path::new(exe)), "{name}");
        }
        assert!(!is_program("Word", Path::new(r"C:\x\WordPad.exe")));
        for (name, title) in [
            ("Discord", "#obecné | Parta - Discord"),
            ("Microsoft Word", "Dopis.docx - Word"),
            ("Kalkulačka", "Kalkulačka"),
        ] {
            assert!(is_titled(name, title), "{title}");
        }
        assert!(!is_titled("Discord", "Discord - Google Chrome"));
        assert!(!is_titled("Discord", "Discord – návod.txt"));
    }

    /// Text vlastního okna si Windows berou zprávou jeho vláknu. Když to zrovna na něco čeká,
    /// výčet oken nesmí zamrznout s ním.
    #[test]
    fn busy_own_window_does_not_block_the_list() {
        use std::{ptr, sync::mpsc};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_POPUP, WS_VISIBLE,
        };

        let (created, ready) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let owner = thread::spawn(move || {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: názvy končí nulou a okno ruší vlákno, které ho vytvořilo.
            let window = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_POPUP | WS_VISIBLE,
                    -32000,
                    -32000,
                    1,
                    1,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                )
            };
            created.send(!window.is_null()).unwrap();
            // Zprávy schválně nikdo nevybírá.
            let _ = ended.recv();
            // SAFETY: okno z tohohle vlákna.
            unsafe { DestroyWindow(window) };
        });
        assert!(ready.recv().unwrap(), "okno se nevytvořilo");
        let (listed, list) = mpsc::channel();
        thread::spawn(move || listed.send(all_windows().len()));
        let got = list.recv_timeout(Duration::from_secs(5));
        end.send(()).unwrap();
        owner.join().unwrap();
        assert!(got.is_ok(), "výčet oken čeká na vlastní okno");
    }

    #[test]
    fn what_does_not_run_is_not_closed() {
        assert!(!is_running("Neexistující aplikace"));
        assert_eq!(close("Neexistující aplikace").unwrap(), Closed::NotRunning);
        // Windows samotné se natvrdo ukončit nedají.
        let all = processes().unwrap();
        for name in ["explorer", "File Explorer", "winlogon", "svchost", "sihost"] {
            assert!(removable(name, &all).is_empty(), "{name}");
        }
        assert!(all.iter().any(|p| p.mine) && all.iter().any(|p| !p.mine));
        assert!(!is_critical(std::process::id()));
        // Okno plochy k Průzkumníku nepatří, jeho zavření by nabídlo vypnutí počítače.
        let desktop = |w: &Window| w.title == "Program Manager";
        assert!(!matching("File Explorer", &all).iter().any(desktop));
    }

    /// Otevře testovací okno z `examples/key_probe.rs` a zavře ho.
    #[test]
    #[ignore = "ukáže okno na obrazovce"]
    fn window_is_closed() {
        let test = std::env::current_exe().unwrap();
        let folder = test.ancestors().nth(2).unwrap();
        let mut probe = std::process::Command::new(folder.join("examples/key_probe.exe"))
            .spawn()
            .unwrap();
        thread::sleep(Duration::from_secs(1));
        assert!(is_running("key probe"));
        let side = |place| {
            crate::window::arrange(Some("key probe"), place).unwrap();
            thread::sleep(Duration::from_millis(300));
            let window = find_window("key probe").unwrap();
            // SAFETY: okno patří testu, výstup je platná struktura.
            unsafe {
                let mut area = std::mem::zeroed();
                GetWindowRect(window, &mut area);
                (area.left, IsIconic(window) != 0)
            }
        };
        let (left, right) = (side(Place::Left), side(Place::Right));
        assert!(left.0 < right.0, "{left:?} {right:?}");
        assert!(side(Place::Minimized).1 && !side(Place::Front).1);
        assert_eq!(close("key probe").unwrap(), Closed::Done);
        assert!(!is_running("key probe"));
        let _ = probe.wait();
    }

    /// Odpoví na skutečné dialogy okna z `examples/dialog_probe.ps1`.
    #[test]
    #[ignore = "ukáže okna na obrazovce"]
    fn dialogs_are_answered() {
        const NAME: &str = "Luna probe";
        let folder = std::env::temp_dir().join(format!("luna-dialog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let open = |mode: &str| {
            let probe = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/dialog_probe.ps1"))
                .arg(mode)
                .arg(folder.join("x"))
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let start = Instant::now();
            while !is_running(NAME) {
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "okno se neukázalo"
                );
                thread::sleep(Duration::from_millis(200));
            }
            probe
        };
        let asked = |closed: Closed, question: Question| match closed {
            Closed::Asking(d) if d.question == question => d,
            other => panic!("čekal jsem {question:?}, přišlo {other:?}"),
        };
        let named = |n: &str| Reply::Name(n.into());

        let mut probe = open("ulozit");
        let save = asked(close(NAME).unwrap(), Question::Save);
        assert_eq!(answer(&save, &Reply::Cancel).unwrap(), Closed::Kept);
        assert!(is_running(NAME));
        // Otázka, která už na obrazovce není, nesmí nic zmáčknout.
        assert!(answer(&save, &Reply::Discard).is_err());
        let save = asked(close(NAME).unwrap(), Question::Save);
        assert_eq!(answer(&save, &Reply::Discard).unwrap(), Closed::Done);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        let _ = probe.wait();

        probe = open("ulozit");
        let save = asked(close(NAME).unwrap(), Question::Save);
        let name = asked(answer(&save, &Reply::Save).unwrap(), Question::Name);
        assert_eq!(
            answer(&name, &named("nákupní seznam")).unwrap(),
            Closed::Done
        );
        assert!(folder.join("nákupní seznam.txt").exists());
        let _ = probe.wait();

        // Stejné jméno: na přepsání se ptá zvlášť.
        probe = open("ulozit");
        let save = asked(close(NAME).unwrap(), Question::Save);
        let name = asked(answer(&save, &Reply::Save).unwrap(), Question::Name);
        let again = answer(&name, &named("nákupní seznam")).unwrap();
        let again = asked(again, Question::Overwrite);
        let no = Reply::Button("No".into());
        let name = asked(answer(&again, &no).unwrap(), Question::Name);
        assert_eq!(answer(&name, &named("druhý")).unwrap(), Closed::Done);
        assert!(folder.join("druhý.txt").exists());
        let _ = probe.wait();

        for (mode, question) in [("drzi", Question::Stuck), ("visi", Question::Hung)] {
            probe = open(mode);
            thread::sleep(Duration::from_secs(if mode == "visi" { 6 } else { 0 }));
            let stuck = asked(close(NAME).unwrap(), question);
            assert_eq!(answer(&stuck, &Reply::Force).unwrap(), Closed::Done);
            let _ = probe.wait();
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
