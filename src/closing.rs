//! Zavření aplikace podle názvu.
//!
//! Nejdřív se zavřou okna stejně jako křížkem, takže se aplikace může zeptat na uložení.
//! Teprve co zůstane běžet bez okna (Discord a Steam se křížkem jen schovají k hodinám),
//! se ukončí natvrdo. Programy z Windows a ty s otevřeným oknem nikdy.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible, PostMessageW, WM_CLOSE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    },
};

use crate::matcher::normalize;

/// Jak dlouho mají aplikace na uklizení po zavření oken.
const PATIENCE: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Closed {
    Done,
    /// Okno zůstalo, aplikace se nejspíš ptá na uložení.
    Asking,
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
}

/// Viditelná okna s názvem.
fn windows() -> Vec<Window> {
    unsafe extern "system" fn add(handle: HWND, list: LPARAM) -> i32 {
        // SAFETY: `list` je ukazatel na vektor z volání níže, které na konec výčtu čeká.
        unsafe {
            if IsWindowVisible(handle) != 0 {
                let mut text = [0u16; 512];
                let length = GetWindowTextW(handle, text.as_mut_ptr(), text.len() as i32);
                let mut pid = 0;
                GetWindowThreadProcessId(handle, &mut pid);
                if length > 0 && pid != std::process::id() {
                    (*(list as *mut Vec<Window>)).push(Window {
                        handle,
                        pid,
                        title: String::from_utf16_lossy(&text[..length as usize]),
                    });
                }
            }
        }
        1
    }
    let mut list = Vec::new();
    // SAFETY: vektor žije po celou dobu výčtu, ten běží na tomto vlákně.
    unsafe { EnumWindows(Some(add), &raw mut list as LPARAM) };
    list
}

fn processes() -> Result<Vec<Process>> {
    let mut system = System::new()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    Ok(system
        .processes()
        .iter()
        .filter(|(pid, _)| pid.as_u32() != std::process::id())
        .filter_map(|(pid, p)| {
            Some(Process {
                pid: *pid,
                exe: p.exe()?.to_path_buf(),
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
        let program = match stem.to_lowercase().as_str() {
            // Aplikace z Microsoft Store mají společné hostitelské okno.
            "applicationframehost" => window.title.clone(),
            "explorer" => "Průzkumník".into(),
            "systemsettings" => "Nastavení".into(),
            "windowsterminal" => "Terminál".into(),
            "msedge" => "Edge".into(),
            "code" => "Visual Studio Code".into(),
            "winword" => "Word".into(),
            "powerpnt" => "PowerPoint".into(),
            _ => {
                let first = stem.chars().take(1).flat_map(char::to_uppercase);
                first.chain(stem.chars().skip(1)).collect()
            }
        };
        if !programs.contains(&program) {
            programs.push(program);
        }
    }
    programs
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
            !is_ghost(w, exe) && (is_program(name, exe) || (is_titled(name, &w.title) && !folder))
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

/// Programy, které jde ukončit natvrdo.
fn removable<'a>(name: &str, processes: &'a [Process]) -> Vec<&'a Process> {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let system = system.to_lowercase();
    processes
        .iter()
        .filter(|p| is_program(name, &p.exe))
        .filter(|p| {
            !p.exe
                .to_string_lossy()
                .to_lowercase()
                .starts_with(&format!("{system}\\"))
        })
        .collect()
}

pub fn is_running(name: &str) -> bool {
    processes()
        .is_ok_and(|all| !matching(name, &all).is_empty() || !removable(name, &all).is_empty())
}

pub fn close(name: &str) -> Result<Closed> {
    let before = processes()?;
    let found = matching(name, &before);
    if found.is_empty() && removable(name, &before).is_empty() {
        return Ok(Closed::NotRunning);
    }
    for window in &found {
        // SAFETY: neplatné okno funkce odmítne.
        unsafe { PostMessageW(window.handle, WM_CLOSE, 0, 0) };
    }
    let start = Instant::now();
    while !found.is_empty() && start.elapsed() < PATIENCE {
        thread::sleep(Duration::from_millis(250));
        let now = processes()?;
        if matching(name, &now).is_empty() && removable(name, &now).is_empty() {
            return Ok(Closed::Done);
        }
    }
    let after = processes()?;
    if !matching(name, &after).is_empty() {
        return Ok(Closed::Asking);
    }
    // Okno jiného názvu (třeba dialog) patří stejnému programu, na něj se nesahá.
    let busy: HashSet<u32> = windows().iter().map(|w| w.pid).collect();
    let rest = removable(name, &after);
    if rest.iter().any(|p| busy.contains(&p.pid.as_u32())) {
        return Ok(Closed::Asking);
    }
    let mut system = System::new()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    for process in &rest {
        // Číslo procesu mohl mezitím dostat jiný program.
        if let Some(p) = system.process(process.pid)
            && p.exe() == Some(process.exe.as_path())
        {
            p.kill();
        }
    }
    thread::sleep(Duration::from_millis(300));
    if !removable(name, &processes()?).is_empty() {
        bail!("{name} nejde ukončit, možná běží jako správce");
    }
    Ok(Closed::Done)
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

    #[test]
    fn what_does_not_run_is_not_closed() {
        assert!(!is_running("Neexistující aplikace"));
        assert_eq!(close("Neexistující aplikace").unwrap(), Closed::NotRunning);
        // Windows samotné se natvrdo ukončit nedají.
        assert!(removable("explorer", &processes().unwrap()).is_empty());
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
}
