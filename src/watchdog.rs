//! Hlídač: když Luna spadne, spustí ji znovu a poví proč.
//!
//! Běží jako druhý, malý proces a jen čeká na konec toho prvního. Když Lunu ukončí
//! uživatel, třeba i ze Správce úloh, zůstane vypnutý.

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;

use crate::clock::Now;

/// Konec, který ohlásil sama Luna, protože jí spadla nějaká důležitá část.
pub const BROKEN: i32 = 101;
/// Chyby běhu programu ve Windows, například přístup do cizí paměti.
const FAULTS: std::ops::RangeInclusive<u32> = 0xC000_0000..=0xCFFF_FFFF;
/// Ctrl+C a zavření okna konzole pád nejsou.
const CLOSED: u32 = 0xC000_013A;
/// Tolikrát během [`PERIOD`] se Luna spustí znovu, pak už by jen blikal.
const MOST: usize = 3;
const PERIOD: Duration = Duration::from_secs(10 * 60);
/// Zápis o pádech nesmí růst donekonečna.
const LONGEST: u64 = 100_000;

pub const LOG: &str = "luna.log";
const PREVIOUS: &str = "luna.minule.log";
const CRASHES: &str = "pady.log";

static WATCHED: AtomicBool = AtomicBool::new(false);

fn is_crash(code: Option<i32>) -> bool {
    code.is_some_and(|code| {
        let raw = code as u32;
        code == BROKEN || FAULTS.contains(&raw) && raw != CLOSED
    })
}

/// Proč program skončil: poslední hlášení o pádu ze zápisu chyb.
fn reason(log: &str, code: Option<i32>) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let panic = lines.iter().rposition(|l| l.contains("panicked at"));
    if let Some(at) = panic {
        let place = lines[at].split("panicked at ").nth(1).unwrap_or_default();
        let what = lines.get(at + 1).copied().unwrap_or_default();
        return format!("{what} ({})", place.trim_end_matches(':'));
    }
    format!("kód {:#X}", code.unwrap_or_default() as u32) // jen česky: důvod pádu, je v řeči, ve které vznikl
}

/// Spouští Lunu, dokud padá. `start` dostane důvod posledního pádu.
pub fn run(data: &Path, mut start: impl FnMut(Stdio, Option<&str>) -> Result<Child>) -> Result<()> {
    let mut crashes: Vec<Instant> = Vec::new();
    let mut why = None;
    loop {
        // Předchozí zápis zůstane, jinak by po pádu nezbyla stopa.
        let log = data.join(LOG);
        if fs::metadata(&log).is_ok_and(|m| m.len() > 0) {
            let _ = fs::rename(&log, data.join(PREVIOUS));
        }
        let status = start(fs::File::create(&log)?.into(), why.as_deref())?.wait()?;
        if !is_crash(status.code()) {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()).into_owned();
        let what = reason(&text, status.code());
        note(data, &what);
        crashes.retain(|at| at.elapsed() < PERIOD);
        crashes.push(Instant::now());
        if crashes.len() > MOST {
            note(data, "padá pořád dokola, znovu se nespustí"); // jen česky: zápis pádů a konec hlídače do logu
            anyhow::bail!("Luna několikrát po sobě spadla: {what}"); // jen česky: konec hlídače do logu
        }
        why = Some(what);
        thread::sleep(Duration::from_secs(2));
    }
}

fn note(data: &Path, what: &str) {
    let file = data.join(CRASHES);
    if fs::metadata(&file).is_ok_and(|m| m.len() > LONGEST) {
        let _ = fs::remove_file(&file);
    }
    let opened = fs::File::options().create(true).append(true).open(&file);
    if let Ok(mut file) = opened {
        let _ = writeln!(file, "{} {what}", Now::local().written());
    }
}

/// Tenhle proces má hlídače. Hlášení o pádu zůstane na disku, proto z něj zmizí texty,
/// se kterými program zrovna pracoval.
pub fn is_watched() {
    WATCHED.store(true, Ordering::Relaxed);
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let what = info.payload_as_str().unwrap_or("neznámá chyba"); // jen česky: log
        eprintln!("panicked at {place}:\n{}", without_content(what));
    }));
}

/// „byte index 4 is not a char boundary; it is inside 'á' of `celá věta`“ → bez věty.
fn without_content(what: &str) -> String {
    let what = what.lines().next().unwrap_or_default();
    let what = what.split(" of `").next().unwrap_or_default();
    let parts = what.split('"').enumerate();
    let kept = parts.map(|(i, part)| if i % 2 == 0 { part } else { "…" });
    kept.collect::<Vec<_>>()
        .join("\"")
        .chars()
        .take(200)
        .collect()
}

/// Vlákno, bez kterého Luna neposlouchá nebo nemluví. Když spadne, spustí se celý znovu,
/// jinak by zůstal běžet hluchý nebo němý.
pub fn vital(name: &'static str, work: impl FnOnce() + Send + 'static) {
    let run = move || {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        if done.is_err() {
            if WATCHED.load(Ordering::Relaxed) {
                std::process::exit(BROKEN);
            }
            crate::problem!(
                "{name} přestal fungovat, spusťte Lunu znovu";
                "{name} stopped working, start Luna again"
            );
        }
    };
    let _ = thread::Builder::new().name(name.into()).spawn(run);
}

/// Spustí program bez okna konzole.
pub fn without_console(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_crashes_start_luna_again() {
        for code in [101, 0xC000_0005_u32 as i32, 0xC000_0409_u32 as i32] {
            assert!(is_crash(Some(code)), "{code:#x}");
        }
        // Konec z nabídky, chyba při spuštění a Správce úloh, zavřená konzole.
        for code in [0, 1, 0xC000_013A_u32 as i32, 0x4001_0004] {
            assert!(!is_crash(Some(code)), "{code:#x}");
        }
    }

    #[test]
    fn reason_comes_from_the_log() {
        let log =
            "! něco\nthread 'poslech' (7) panicked at src\\wake.rs:10:5:\nindex mimo\nnote: x";
        assert_eq!(reason(log, Some(101)), "index mimo (src\\wake.rs:10:5)");
        assert_eq!(reason("", Some(0xC000_0005_u32 as i32)), "kód 0xC0000005");
    }

    #[test]
    fn report_does_not_quote_the_user() {
        let slice = "byte index 4 is not a char boundary; it is inside 'á' (bytes 3..5) of `moje`";
        assert!(!without_content(slice).contains("moje"));
        assert_eq!(
            without_content("chyba: Custom(\"moje věta\")\ndalší"),
            "chyba: Custom(\"…\")"
        );
    }

    #[cfg(windows)]
    #[test]
    fn luna_comes_back_until_he_ends_well() {
        let data = std::env::temp_dir().join(format!("luna-hlidac-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let mut seen = Vec::new();
        run(&data, |log, why| {
            seen.push(why.map(String::from));
            let code = if seen.len() == 1 { 101 } else { 0 };
            let shown = format!("echo x panicked at a.rs:1:2:>&2& echo proto>&2& exit {code}");
            let mut command = Command::new("cmd");
            command.args(["/c", &shown]).stderr(log);
            Ok(without_console(&mut command).spawn()?)
        })
        .unwrap();
        assert_eq!(seen, [None, Some("proto (a.rs:1:2)".into())]);
        assert!(
            fs::read_to_string(data.join(CRASHES))
                .unwrap()
                .contains("proto")
        );
        assert!(data.join(PREVIOUS).exists());
        fs::remove_dir_all(data).unwrap();
    }
}
