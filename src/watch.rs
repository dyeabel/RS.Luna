//! Hlídání na pozadí: „řekni mi, až se to stáhne“, „až doběhne příkaz v terminálu“, „až skončí
//! HandBrake“ nebo „až se v okně objeví hotovo“.
//!
//! Hlídá se jen čtením a jen v tomto počítači. Co Luna v okně přečte, nikam nezapisuje.
//! Po skončení se pouze ozve, nic dalšího sama neudělá. Restart Luny hlídání nepřežije.

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    device::Device,
    matcher::{is_negated, normalize},
    reply::{self, Lang, Text},
    say,
    screen::check_app,
    terminal,
    when::{self, Found},
};

const MAX: usize = 10;
/// Na co se tak dlouho nečeká, to už uživatele nezajímá.
const LONGEST: Duration = Duration::from_secs(12 * 60 * 60);
const EVERY: Duration = Duration::from_secs(3);
const NOTHING: Text = Text("Nic nehlídám.", "I am not watching anything.");
const DOWNLOADED: Text = Text(
    "Ozvu se, až se to stáhne.",
    "I will tell you when it is downloaded.",
);
const FINISHED: Text = Text(
    "Ozvu se, až to v terminálu doběhne.",
    "I will tell you when it finishes in the terminal.",
);

/// Co se má hlídat, jak to uživatel řekl.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Object {
    Download,
    Terminal,
    Program(String),
    /// Text, který se má objevit v okně vepředu.
    Text(String),
    /// „Až to doběhne“: co zrovna běží.
    Any,
}

#[derive(Debug, PartialEq)]
pub enum Request {
    Start(Object),
    Speak,
    /// Holé „zruš hlídání“ nebo „přestaň hlídat všechno“.
    Cancel,
    /// Jmenované: „přestaň hlídat stahování“, „zruš první hlídání“.
    CancelOne(String),
    /// „Až se to stáhne, vypni počítač.“ To Luna bez uživatele neudělá.
    Then,
}

/// Soubor ve složce stažených.
#[derive(Debug, Clone)]
pub struct Download {
    pub path: PathBuf,
    pub modified: SystemTime,
}

impl Download {
    fn is_partial(&self) -> bool {
        self.path.extension().is_some_and(|e| {
            ["crdownload", "part", "partial", "opdownload", "download"]
                .iter()
                .any(|p| e.eq_ignore_ascii_case(p))
        })
    }
}

#[derive(Debug, Clone)]
enum What {
    Download(Vec<PathBuf>),
    Terminal {
        window: isize,
        last: String,
    },
    Program(String),
    Text {
        window: isize,
        app: String,
        wanted: String,
    },
}

impl What {
    /// Jako [`Self::name`] v řeči odpovědi. `name` zůstává česky, slouží i jako číslo.
    fn watched(&self) -> String {
        match (reply::current(), self) {
            (Lang::Cs, _) => self.name(),
            (Lang::En, Self::Download(_)) => "the download".into(),
            (Lang::En, Self::Terminal { .. }) => "the terminal command".into(),
            (Lang::En, Self::Program(name)) => format!("the program {name}"),
            (Lang::En, Self::Text { app, wanted, .. }) => {
                format!("for the text “{wanted}” in the {app} window")
            }
        }
    }

    // jen česky: slouží i jako číslo hlídání, anglicky říká `watched`
    fn name(&self) -> String {
        match self {
            Self::Download(_) => "stahování".into(),
            Self::Terminal { .. } => "příkaz v terminálu".into(),
            Self::Program(name) => format!("program {name}"),
            Self::Text { app, wanted, .. } => format!("text „{wanted}“ v okně {app}"),
        }
    }
}

#[derive(Debug, Clone)]
struct Watch {
    id: u32,
    what: What,
    since: (Instant, SystemTime),
    /// Vzniklo v anonymním režimu, nesmí se nikam zapsat.
    hidden: bool,
    /// Řeč, ve které vzniklo, tou se i ozve.
    lang: Lang,
}

#[derive(Default)]
pub struct Watches {
    list: Mutex<Vec<Watch>>,
    /// Hotová oznámení, která ještě nezazněla.
    done: Mutex<Vec<(String, bool, Lang)>>,
    checked: Mutex<Option<Instant>>,
    next: AtomicU32,
}

impl Watches {
    /// Začne hlídat a řekne co. Co neběží, hlídat nejde.
    pub fn start(&self, object: &Object, device: &dyn Device, hidden: bool) -> Result<String> {
        ensure!(
            self.list.lock().unwrap().len() < MAX,
            say!(
                "hlídám už příliš mnoho věcí",
                "I am watching too many things already"
            )
        );
        let (what, said) = match object {
            Object::Download => match downloading(device)? {
                Some(what) => (what, DOWNLOADED.now()),
                None => {
                    return Ok(say!(
                        "Teď nevidím nic, co by se stahovalo.",
                        "I do not see anything downloading right now."
                    ));
                }
            },
            Object::Terminal => match in_terminal(device) {
                Some(what) => (what, FINISHED.now()),
                None => {
                    return Ok(say!(
                        "V žádném terminálu teď nic neběží.",
                        "Nothing is running in any terminal right now."
                    ));
                }
            },
            Object::Any => {
                if let Some(what) = in_terminal(device) {
                    (what, FINISHED.now())
                } else if let Some(what) = downloading(device)? {
                    (what, DOWNLOADED.now())
                } else {
                    return Ok(say!(
                        "Nevidím příkaz v terminálu ani stahování. \
                         Řekněte mi název programu, který mám hlídat.",
                        "I see neither a command in a terminal nor a download. \
                         Tell me the name of the program to watch."
                    ));
                }
            }
            Object::Program(name) => {
                if !device.is_running(name) {
                    return Ok(not_running(name));
                }
                let said = Text("Ozvu se, až skončí.", "I will tell you when it ends.");
                (What::Program(name.clone()), said.now())
            }
            Object::Text(wanted) => {
                let (window, app) = device.front_window()?;
                if !terminal::is_terminal(&app) {
                    check_app(&app, false)?;
                }
                let seen = device.text_in(window)?.unwrap_or_default();
                if has(&seen, wanted) {
                    return Ok(say!(
                        "„{wanted}“ už v tom okně je.",
                        "“{wanted}” is already in that window."
                    ));
                }
                let wanted = wanted.clone();
                let what = What::Text {
                    window,
                    app,
                    wanted,
                };
                let said = Text(
                    "Ozvu se, až se to v tomhle okně objeví.",
                    "I will tell you when it appears in this window.",
                );
                (what, said.now())
            }
        };
        self.list.lock().unwrap().push(Watch {
            id: self.next.fetch_add(1, Ordering::Relaxed),
            what,
            since: (Instant::now(), SystemTime::now()),
            hidden,
            lang: reply::current(),
        });
        Ok(said.into())
    }

    /// Je čas se zase podívat?
    pub fn is_due(&self) -> bool {
        !self.list.lock().unwrap().is_empty()
            && self
                .checked
                .lock()
                .unwrap()
                .is_none_or(|at| at.elapsed() >= EVERY)
    }

    /// Podívá se na všechno, co hlídá. Čtení oken může trvat, seznam u toho zamčený není.
    pub fn check(&self, device: &dyn Device) {
        let list = self.list.lock().unwrap().clone();
        for mut watch in list {
            let said = reply::within(watch.lang, || match look(&mut watch, device) {
                Some(said) => Some(said),
                None if watch.since.0.elapsed() > LONGEST => Some(say!(
                    "Už dvanáct hodin hlídám {} a nic. Končím s tím.",
                    "I have been watching {} for twelve hours and nothing happened. I am stopping.",
                    watch.what.watched()
                )),
                None => None,
            });
            let mut list = self.list.lock().unwrap();
            // Uživatel mohl hlídání mezitím zrušit.
            let Some(at) = list.iter().position(|w| w.id == watch.id) else {
                continue;
            };
            match said {
                Some(said) => {
                    list.remove(at);
                    let done = (said, watch.hidden, watch.lang);
                    self.done.lock().unwrap().push(done);
                }
                None => list[at] = watch,
            }
        }
        *self.checked.lock().unwrap() = Some(Instant::now());
    }

    #[cfg(test)]
    pub fn take_done(&self) -> Vec<(String, bool)> {
        let done = self.take_done_in().into_iter();
        done.map(|(said, hidden, _)| (said, hidden)).collect()
    }

    /// Jako `take_done`, a u každého řeč, ve které zazní.
    pub fn take_done_in(&self) -> Vec<(String, bool, Lang)> {
        std::mem::take(&mut self.done.lock().unwrap())
    }

    pub fn names(&self) -> Vec<String> {
        self.named().into_iter().map(|(key, _)| key).collect()
    }

    /// Klíč pro [`Self::cancel_one`] a název v řeči odpovědi.
    pub fn named(&self) -> Vec<(String, String)> {
        let list = self.list.lock().unwrap();
        list.iter()
            .map(|w| (w.what.name(), w.what.watched()))
            .collect()
    }

    pub fn spoken(&self) -> String {
        let list = self.list.lock().unwrap();
        let names: Vec<_> = list.iter().map(|w| w.what.watched()).collect();
        if names.is_empty() {
            return NOTHING.now().into();
        }
        say!("Hlídám {}.", "I am watching {}.", names.join(", "))
    }

    /// Skončí jedno hlídání podle názvu z [`Self::names`].
    pub fn cancel_one(&self, id: &str) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        let at = list.iter().position(|w| w.what.name() == id);
        list.remove(at.context(say!("to nehlídám", "I am not watching that"))?);
        Ok(())
    }

    pub fn cancel(&self) -> String {
        let mut list = self.list.lock().unwrap();
        if list.is_empty() {
            return NOTHING.now().into();
        }
        list.clear();
        say!(
            "Dobře, už nic nehlídám.",
            "Okay, I am not watching anything anymore."
        )
    }
}

pub(crate) fn not_running(name: &str) -> String {
    say!(
        "{name} teď neběží, hlídat ho nemůžu.",
        "{name} is not running right now, I cannot watch it."
    )
}

fn downloading(device: &dyn Device) -> Result<Option<What>> {
    let mut files = device.downloads()?;
    files.retain(Download::is_partial);
    // Zbytek po dávno přerušeném stahování už se nedokončí.
    files.retain(|f| {
        f.modified.elapsed().is_ok_and(|e| e < LONGEST) || f.modified.elapsed().is_err()
    });
    let files: Vec<_> = files.into_iter().map(|f| f.path).collect();
    Ok((!files.is_empty()).then_some(What::Download(files)))
}

fn in_terminal(device: &dyn Device) -> Option<What> {
    device
        .terminals()
        .into_iter()
        .find(|(_, text)| !text.trim().is_empty() && !is_waiting(text))
        .map(|(window, last)| What::Terminal { window, last })
}

/// Hotové oznámení, nebo `None`, když se čeká dál.
fn look(watch: &mut Watch, device: &dyn Device) -> Option<String> {
    match &mut watch.what {
        What::Download(files) => {
            let all = device.downloads().ok()?;
            if all.iter().any(|f| files.contains(&f.path)) {
                return None;
            }
            // Prohlížeč soubor po stažení přejmenuje, nový je ten s nejmladším časem.
            let newest = all
                .iter()
                .filter(|f| !f.is_partial() && f.modified >= watch.since.1)
                .max_by_key(|f| f.modified)
                .and_then(|f| f.path.file_name());
            Some(match newest {
                Some(name) => say!(
                    "Stahování skončilo: {}.",
                    "The download has finished: {}.",
                    name.to_string_lossy()
                ),
                None => say!(
                    "Stahování skončilo, ale nový soubor nevidím. Možná se přerušilo.",
                    "The download has ended, but I do not see a new file. It may have been interrupted."
                ),
            })
        }
        What::Terminal { window, last } => {
            let text = match device.text_in(*window) {
                Ok(Some(text)) => text,
                Ok(None) => {
                    return Some(say!(
                        "Hlídaný terminál se zavřel.",
                        "The watched terminal was closed."
                    ));
                }
                Err(_) => return None,
            };
            // Výzva se poprvé objeví i na okamžik mezi dvěma příkazy.
            let done = is_waiting(&text) && *last == text;
            let failed = done && has_error(&text);
            *last = text;
            done.then(|| {
                if failed {
                    say!(
                        "Příkaz v terminálu skončil a na konci výpisu vidím chybu.",
                        "The terminal command finished and I see an error at the end of the output."
                    )
                } else {
                    say!(
                        "Příkaz v terminálu doběhl.",
                        "The terminal command has finished."
                    )
                }
            })
        }
        What::Program(name) => {
            (!device.is_running(name)).then(|| say!("{name} už skončil.", "{name} has finished."))
        }
        What::Text {
            window,
            app,
            wanted,
        } => match device.text_in(*window) {
            Ok(Some(text)) => has(&text, wanted).then(|| {
                say!(
                    "V okně {app} se objevilo „{wanted}“.",
                    "“{wanted}” has appeared in the {app} window."
                )
            }),
            Ok(None) => Some(say!(
                "Hlídané okno {app} se zavřelo.",
                "The watched {app} window was closed."
            )),
            Err(_) => None,
        },
    }
}

fn has(text: &str, wanted: &str) -> bool {
    let (text, wanted) = (normalize(text), normalize(wanted));
    !wanted.is_empty() && text.windows(wanted.len()).any(|w| w == wanted)
}

/// Čeká terminál na příkaz? „45%“ na konci řádku je ukazatel průběhu.
fn is_waiting(text: &str) -> bool {
    terminal::prompt(text).is_some_and(|line| {
        !line
            .strip_suffix('%')
            .is_some_and(|rest| rest.trim_end().ends_with(|c: char| c.is_ascii_digit()))
    })
}

/// Je v posledních řádcích výpisu chyba? „0 failed“ není.
fn has_error(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    // Poslední řádek je výzva.
    let end = lines.len().saturating_sub(1);
    lines[end.saturating_sub(12)..end].iter().any(|line| {
        let words = normalize(line);
        words.iter().enumerate().any(|(i, w)| {
            let bad = [
                "error", "errors", "failed", "failure", "fatal", "panicked", "chiba",
            ]
            .contains(&w.as_str())
                || w.starts_with("error[");
            bad && (i == 0 || !matches!(words[i - 1].as_str(), "0" | "no" | "bez"))
        })
    })
}

/// Slova, kterými něco končí.
const EVENTS: &[&str] = &[
    "dobeh", "dojed", "dokonc", "skonci", "stahn", "stahov", "stazen", "hotov", "zavre", "ukonci",
    "sestav", "zkompil", "probehn", "projd", "prestan",
];
/// Z „w“ dělá `normalize` „v“.
const DOWNLOAD: &[&str] = &["stah", "stazen", "dovnload"];
const TERMINAL: &[&str] = &[
    "terminal", "prikaz", "skript", "build", "sestav", "kompil", "zkompil", "test", "konzol",
    "pover",
];
/// Co by se mělo stát potom. To Luna sama nedělá.
const ORDERS: &[&str] = &[
    "vipni",
    "uspi",
    "restartuj",
    "zavri",
    "spust",
    "otevri",
    "zamkni",
];

/// „Až to v terminálu skončí“: může jít o hlídání, i když to pevná pravidla nepoznala.
pub fn is_until(text: &str) -> bool {
    let words = normalize(text);
    words
        .iter()
        .position(|w| w == "az" || w == "jakmile")
        .is_some_and(|at| {
            words[at..]
                .iter()
                .any(|w| EVENTS.iter().any(|e| w.starts_with(e)))
        })
}

/// Pozná prosbu o hlídání i povely o něm.
pub fn request(text: &str, now: Now) -> Option<Request> {
    let words: Vec<(&str, String)> = text
        .split_whitespace()
        .map(|w| (w, normalize(w).concat()))
        .filter(|(_, n)| !n.is_empty())
        .collect();
    let starts = |w: &str, list: &[&str]| list.iter().any(|s| w.starts_with(s));
    let has = |list: &[&str]| words.iter().any(|(_, w)| starts(w, list));
    if words.len() <= 6 {
        if has(&["hlidas"]) && has(&["co", "neco"]) {
            return Some(Request::Speak);
        }
        let stop = has(&["zrus", "prestan", "ukonci", "vipni"]) && has(&["hlida"]);
        if stop || has(&["nehlidej"]) {
            let which = named_watch(&words)?;
            return Some(match which.is_empty() {
                true => Request::Cancel,
                false => Request::CancelOne(which),
            });
        }
    }
    if is_negated(text) || words.len() > 20 {
        return None;
    }
    const WATCH: &[&str] = &["hlidej", "pohlidej", "ohlidej", "sleduj"];
    const ASK: &[&str] = &[
        "rekni", "reknes", "reknete", "upozorni", "ohlas", "pipni", "vedet", "ozvi", "pripomen",
        "hlidej", "pohlidej", "ohlidej", "sleduj",
    ];
    let until = words
        .iter()
        .position(|(_, w)| ["az", "jakmile"].contains(&w.as_str()));
    let ask = words.iter().position(|(_, w)| starts(w, ASK));
    let clause = match (until, ask) {
        // „Řekni mi, až…“ i „až…, řekni mi“
        (Some(until), Some(ask)) if ask > until => &words[until + 1..ask],
        (Some(until), _) => &words[until + 1..],
        (None, Some(ask)) if starts(&words[ask].1, WATCH) => &words[ask + 1..],
        _ => return None,
    };
    if when::find(text, now, false).0 != Found::Nothing {
        return None;
    }
    // „Koukni na ten download a pípni, až bude hotový“
    let object = match object(clause, until.is_some())? {
        Object::Any if has(DOWNLOAD) => Object::Download,
        Object::Any if has(TERMINAL) => Object::Terminal,
        object => object,
    };
    if ask.is_some() {
        return Some(Request::Start(object));
    }
    (has(ORDERS) && matches!(object, Object::Download | Object::Terminal)).then_some(Request::Then)
}

/// „Všechno“, u hlídání i „nic“: „už nic nehlídej“.
pub(crate) fn is_every(word: &str) -> bool {
    crate::wording::is_all(word) || word == "nic"
}

/// Co kromě povelu ve větě o rušení hlídání zbylo, tedy které hlídání. „Všechno“ je všechno.
/// `None`: „všechno“ s výjimkou, to pravidla nerozhodnou.
fn named_watch(words: &[(&str, String)]) -> Option<String> {
    const COMMAND: &[&str] = &["zrus", "prestan", "ukonci", "vipni", "hlida", "nehlid"];
    const SMALL: &[&str] = &[
        "to", "ten", "ta", "tu", "toho", "tom", "tim", "tohle", "na", "v", "ve", "se", "me", "dal",
        "s", "z", "k", "o", "u",
    ];
    let every = words.iter().any(|(_, w)| is_every(w));
    let rest: Vec<&str> = words
        .iter()
        .filter(|(_, w)| {
            !COMMAND.iter().any(|c| w.starts_with(c))
                && !(every && (is_every(w) || ["uz", "moje", "ti"].contains(&w.as_str())))
                && !SMALL.contains(&w.as_str())
                && !crate::matcher::is_courtesy(w)
        })
        .map(|(word, _)| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    (!every || rest.is_empty()).then(|| rest.join(" "))
}

/// Co chce uživatel hlídat podle místního modelu. Bez „až“ nebo „hlídej“ se splete snadno.
pub fn named(text: &str, heard: &str) -> Option<Object> {
    let heard_words = normalize(heard);
    let ordered = heard_words
        .iter()
        .any(|w| ORDERS.iter().any(|o| w.starts_with(o)));
    let about = heard_words.iter().any(|w| {
        ["az", "jakmile"].contains(&w.as_str())
            || ["hlid", "pohlid", "ohlid", "sleduj"]
                .iter()
                .any(|s| w.starts_with(s))
    });
    if !about
        || ordered
        || is_negated(heard)
        || when::find(heard, Now::local(), false).0 != Found::Nothing
    {
        return None;
    }
    let words: Vec<(&str, String)> = text
        .split_whitespace()
        .map(|w| (w, normalize(w).concat()))
        .collect();
    object(&words, false)
}

/// `event`: v části věty musí být i to, co se má stát.
fn object(clause: &[(&str, String)], event: bool) -> Option<Object> {
    let starts = |w: &str, list: &[&str]| list.iter().any(|s| w.starts_with(s));
    let has = |list: &[&str]| clause.iter().any(|(_, w)| starts(w, list));
    let shown = clause
        .iter()
        .position(|(_, w)| starts(w, &["objevi", "ukaze", "napsan"]));
    if let Some(at) = shown {
        let place = ["obrazov", "okn", "stran", "monitor"];
        let mut wanted: Vec<&str> = Vec::new();
        for (i, (word, plain)) in clause.iter().enumerate() {
            let before = matches!(
                plain.as_str(),
                "se" | "v"
                    | "ve"
                    | "na"
                    | "tam"
                    | "bude"
                    | "mi"
                    | "to"
                    | "tom"
                    | "tu"
                    | "te"
                    | "tomhle"
                    | "teto"
            );
            // „V okně“ patří k místu, „v pořádku“ k textu.
            let belongs = clause
                .get(i + 1)
                .is_some_and(|(_, next)| starts(next, &place))
                || i < at
                || wanted.is_empty();
            if i == at
                || starts(plain, &place)
                || (before && belongs)
                || (wanted.is_empty()
                    && matches!(
                        plain.as_str(),
                        "text" | "slovo" | "napis" | "hlaska" | "neco"
                    ))
            {
                continue;
            }
            wanted.push(word);
        }
        let wanted = wanted.join(" ");
        let wanted = wanted.trim_matches(|c: char| !c.is_alphanumeric());
        return (!wanted.is_empty()).then(|| Object::Text(wanted.into()));
    }
    if event && !has(EVENTS) {
        return None;
    }
    if has(DOWNLOAD) {
        return Some(Object::Download);
    }
    if has(TERMINAL) {
        return Some(Object::Terminal);
    }
    let rest: Vec<&str> = clause
        .iter()
        .filter(|(_, w)| {
            !starts(w, EVENTS)
                && !starts(w, &["program", "aplikac", "proces", "prosim", "cel"])
                && ![
                    "se", "si", "to", "ten", "ta", "ti", "tu", "tento", "tohle", "mi", "uz",
                    "bude", "budou", "je", "a", "tam", "mne", "me", "tak", "pak", "potom", "hned",
                ]
                .contains(&w.as_str())
        })
        .map(|(word, _)| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    Some(match rest.len() {
        0 => Object::Any,
        1..=4 => Object::Program(rest.join(" ")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::Fake;

    #[test]
    fn requests_are_recognised() {
        let program = |n: &str| Some(Request::Start(Object::Program(n.into())));
        let text = |n: &str| Some(Request::Start(Object::Text(n.into())));
        for (said, expected) in [
            (
                "Řekni mi, až doběhne sestavení.",
                Some(Request::Start(Object::Terminal)),
            ),
            (
                "Dej mi vědět, až se stáhne ten soubor.",
                Some(Request::Start(Object::Download)),
            ),
            (
                "Až se to stáhne, tak mi dej vědět.",
                Some(Request::Start(Object::Download)),
            ),
            ("Hlídej stahování.", Some(Request::Start(Object::Download))),
            (
                "Ozvi se, až bude ta hra stažená.",
                Some(Request::Start(Object::Download)),
            ),
            (
                "Až to doběhne, tak mi řekni.",
                Some(Request::Start(Object::Any)),
            ),
            (
                "Koukni na ten download a pípni, až bude hotový.",
                Some(Request::Start(Object::Download)),
            ),
            (
                "Jakmile doběhnou testy, upozorni mě.",
                Some(Request::Start(Object::Terminal)),
            ),
            (
                "Řekni mi, až to bude hotové.",
                Some(Request::Start(Object::Any)),
            ),
            (
                "Pohlídej to a řekni mi, až to doběhne.",
                Some(Request::Start(Object::Any)),
            ),
            ("Řekni mi, až skončí HandBrake.", program("HandBrake")),
            (
                "Dej vědět, až se zavře Google Chrome.",
                program("Google Chrome"),
            ),
            (
                "Upozorni mě, až se v okně objeví instalace dokončena.",
                text("instalace dokončena"),
            ),
            (
                "Řekni mi, až tam bude napsáno vše v pořádku.",
                text("vše v pořádku"),
            ),
            ("Co hlídáš?", Some(Request::Speak)),
            ("Zruš hlídání.", Some(Request::Cancel)),
            ("Už to nehlídej.", Some(Request::Cancel)),
            ("Už nic nehlídej.", Some(Request::Cancel)),
            ("Nehlídej nic.", Some(Request::Cancel)),
            ("Přestaň s tím hlídáním.", Some(Request::Cancel)),
            ("Zruš hlídání prosím tě.", Some(Request::Cancel)),
            ("Zruš hlídání prosím vás.", Some(Request::Cancel)),
            ("Zruš hlídání, děkuju vám.", Some(Request::Cancel)),
            ("Můžeš zrušit hlídání?", Some(Request::Cancel)),
            ("Zruš moje hlídání, díky moc.", Some(Request::Cancel)),
            ("Až se to stáhne, vypni počítač.", Some(Request::Then)),
            // Čas patří připomínkám, zbytek jinam.
            ("Řekni mi, až bude pět hodin.", None),
            ("Připomeň mi zítra v osm, až skončí škola, nákup.", None),
            ("Řekni mi vtip.", None),
            ("Neříkej mi, až se to stáhne.", None),
            ("Co je to sestavení?", None),
            ("Až budu doma, zavolám.", None),
        ] {
            assert_eq!(request(said, Now::local()), expected, "{said}");
        }
    }

    #[test]
    fn model_does_not_promise_what_comes_after() {
        let heard = "Hoď na mě bobříka, až to v terminálu skončí.";
        assert!(is_until(heard));
        assert_eq!(named("terminál", heard), Some(Object::Terminal));
        assert_eq!(named("to", "Až to skončí, vypni počítač."), None);
        assert_eq!(named("terminál", "Otevři terminál."), None);
        assert!(!is_until("Otevři terminál a ukonči Discord."));
    }

    fn file(name: &str) -> Download {
        Download {
            path: name.into(),
            modified: SystemTime::now(),
        }
    }

    #[test]
    fn finished_download_is_announced_by_name() {
        let (watches, fake) = (Watches::default(), Fake::default());
        let start = || watches.start(&Object::Download, &fake, false).unwrap();
        assert!(start().contains("nevidím"));
        *fake.5.lock().unwrap() = vec![file("Nepotvrzeno 1.crdownload"), file("stary.txt")];
        assert!(start().contains("Ozvu se"));
        watches.check(&fake);
        assert!(watches.take_done().is_empty());
        *fake.5.lock().unwrap() = vec![file("hra.zip")];
        watches.check(&fake);
        let done = watches.take_done();
        assert_eq!(done, [("Stahování skončilo: hra.zip.".into(), false)]);
        assert_eq!(watches.spoken(), "Nic nehlídám.");
    }

    #[test]
    fn terminal_is_done_only_when_the_prompt_stays() {
        let (watches, fake) = (Watches::default(), Fake::default());
        let show = |text: &str| *fake.6.lock().unwrap() = Some(text.into());
        show("PS C:\\> ");
        assert!(
            watches
                .start(&Object::Terminal, &fake, false)
                .unwrap()
                .contains("nic neběží")
        );
        show("PS C:\\> cargo build\nstahuji 45%");
        watches.start(&Object::Any, &fake, true).unwrap();
        for _ in 0..3 {
            watches.check(&fake);
        }
        assert!(watches.take_done().is_empty());
        show("PS C:\\> cargo build\nerror: nejde to\nPS C:\\>");
        watches.check(&fake);
        assert!(watches.take_done().is_empty());
        watches.check(&fake);
        let done = watches.take_done();
        assert!(done[0].0.contains("chybu") && done[0].1, "{done:?}");
    }

    #[test]
    fn only_real_errors_count() {
        assert!(!has_error("test result: ok. 5 passed; 0 failed\nPS C:\\>"));
        assert!(!has_error("build finished with no errors\n$"));
        assert!(has_error(
            "test result: FAILED. 4 passed; 1 failed\nPS C:\\>"
        ));
    }

    #[test]
    fn text_and_closed_window_are_noticed() {
        let (watches, fake) = (Watches::default(), Fake::default());
        fake.1.lock().unwrap().app = "setup".into();
        *fake.6.lock().unwrap() = Some("Kopíruji soubory".into());
        let wanted = Object::Text("dokončeno".into());
        watches.start(&wanted, &fake, false).unwrap();
        watches.check(&fake);
        assert!(watches.take_done().is_empty());
        *fake.6.lock().unwrap() = Some("Instalace byla dokončeno.".into());
        assert!(
            watches
                .start(&wanted, &fake, false)
                .unwrap()
                .contains("už v tom okně je")
        );
        watches.check(&fake);
        assert_eq!(watches.take_done().len(), 1);
        *fake.6.lock().unwrap() = Some("nic".into());
        watches.start(&wanted, &fake, false).unwrap();
        *fake.6.lock().unwrap() = None;
        watches.check(&fake);
        assert!(watches.take_done()[0].0.contains("zavřelo"));
        // Do správce hesel se nekouká.
        fake.1.lock().unwrap().app = "1password".into();
        assert!(watches.start(&wanted, &fake, false).is_err());
    }

    /// Čeká, až ve zkušebním terminálu doběhne příkaz spuštěný předem.
    #[cfg(windows)]
    #[test]
    #[ignore = "potřebuje terminál se spuštěným příkazem"]
    fn real_terminal_is_watched() {
        let device = crate::device::Windows;
        println!("stažených souborů: {}", device.downloads().unwrap().len());
        let watches = Watches::default();
        let said = watches.start(&Object::Terminal, &device, false).unwrap();
        assert!(said.contains("Ozvu se"), "{said}");
        let start = Instant::now();
        while start.elapsed().as_secs() < 40 {
            watches.check(&device);
            if let Some((said, _)) = watches.take_done().pop() {
                println!("po {} s: {said}", start.elapsed().as_secs());
                assert!(said.contains("doběhl") && start.elapsed().as_secs() > 3);
                return;
            }
            std::thread::sleep(EVERY);
        }
        panic!("konec příkazu nepoznal");
    }
}
