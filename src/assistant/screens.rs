//! Snímky obrazovek do telefonu, jen na přání toho telefonu. Nikam se neukládají.

use std::sync::Arc;

use super::*;
use crate::sight::{self, Which};

const LOCKED: crate::reply::Text = crate::reply::Text(
    "Obrazovku teď vyfotit nejde, počítač je nejspíš zamčený.",
    "I cannot capture the screen now, the computer is probably locked.",
);

const SEND: &[&str] = &["posli", "poslete", "zasli", "zaslete"];
const SHOW: &[&str] = &["ukaz", "ukazte"];
const PHONE: &[&str] = &["telefonu", "telefon", "mobilu", "mobil"];
/// Slova, která smí být v žádosti o snímky navíc. S čímkoli dalším je to jiné přání.
/// Tvary po [`normalize`]: „y“ je „i“ a „dvě“ je „2“.
const SMALL: &[&str] = &[
    "a", "i", "luno", "luna", "prosim", "te", "mi", "nam", "ted", "hned", "jeste", "taki", "znovu",
    "muj", "meho", "mich", "udelej", "vifot", "to", "ho", "je", "ji", "ten", "tu", "ti", "tihle",
    "vsechni", "vsechno", "oba", "obe", "obou", "2", "co", "na", "do", "z", "pocitace", "jsou",
    "mam", "vidis", "se", "deje", "trochu",
];
/// Začátky slov, která znamenají obrazovku nebo její snímek.
const SCREEN: &[&str] = &["obrazovk", "obrazovek", "obrazovce", "monitor", "displej"];
const SHOT: &[&str] = &["screenshot", "printscreen", "snimek", "snimk"];
/// Slovo před obrazovkou, které říká, kterou z nich.
const WHICH: &[(&str, Which)] = &[
    ("druh", Which::Other),
    ("ostatn", Which::Other),
    ("jin", Which::Other),
    ("tenhle", Which::Front),
    ("tuhle", Which::Front),
    ("tento", Which::Front),
    ("tuto", Which::Front),
    ("prvn", Which::Number(1)),
    ("treti", Which::Number(3)),
    ("ctvrt", Which::Number(4)),
    ("lev", Which::Side("levá")),             // jen česky: jméno strany
    ("prav", Which::Side("pravá")),           // jen česky: jméno strany
    ("horn", Which::Side("horní")),           // jen česky: jméno strany
    ("doln", Which::Side("dolní")),           // jen česky: jméno strany
    ("prostredn", Which::Side("prostřední")), // jen česky: jméno strany
];

fn starts(word: &str, parts: &[&str]) -> bool {
    parts.iter().any(|p| word.starts_with(p))
}

fn has(words: &[String], any: &[&str]) -> bool {
    words.iter().any(|w| any.contains(&w.as_str()))
}

/// Které obrazovky chce věta poslat do telefonu. „Udělej screenshot“ jen ukládá.
pub fn wanted(text: &str) -> Option<Which> {
    crate::mixed::either(text, read)
}

fn read(text: &str) -> Option<Which> {
    let words = normalize(text);
    let find = |parts| words.iter().position(|w| starts(w, parts));
    let at = find(SCREEN).or_else(|| find(SHOT))?;
    let which = |i: usize| {
        let next = words.get(i + 1)?;
        let before_screen = starts(next, SCREEN) || starts(next, SHOT);
        let found = WHICH.iter().find(|(p, _)| words[i].starts_with(p));
        found.filter(|_| before_screen).map(|(_, which)| *which)
    };
    let known = |(i, w): (usize, &String)| {
        let w = w.as_str();
        [SEND, SHOW, PHONE, SMALL].iter().any(|l| l.contains(&w))
            || starts(w, SCREEN)
            || starts(w, SHOT)
            || which(i).is_some()
    };
    if !words.iter().enumerate().all(known) {
        return None;
    }
    let asks = has(&words, &["co"]);
    let na = words[..at].iter().rposition(|w| w == "na");
    // „Pošli to na ten druhý monitor“ monitorem jen určuje, kam.
    let to_screen = !asks && na.is_some_and(|na| !words[na..at].iter().any(|w| starts(w, PHONE)));
    let sent = has(&words, SEND) && !to_screen;
    let shown = has(&words, SHOW) && asks && na.is_some();
    if !sent && !shown {
        return None;
    }
    Some(at.checked_sub(1).and_then(which).unwrap_or(Which::All))
}

/// „Pošli to podrobněji.“ Nic dalšího, jinak jde o podrobnější odpověď na něco jiného.
pub fn finer(text: &str) -> bool {
    crate::mixed::either(text, |said| asks_finer(said).then_some(())).is_some()
}

fn asks_finer(text: &str) -> bool {
    const MORE: &[&str] = &["podrobnej", "detailnej"];
    let words = normalize(text);
    let known = |w: &String| {
        let lists = [SEND, SHOW, PHONE, SMALL];
        lists.iter().any(|l| l.contains(&w.as_str()))
            || [MORE, SCREEN, SHOT].iter().any(|parts| starts(w, parts))
    };
    words.iter().any(|w| starts(w, MORE))
        && (has(&words, SEND) || has(&words, SHOW))
        && words.iter().all(known)
}

/// Komu se snímky posílaly, které obrazovky a kdy.
pub(super) type Shared = (Line, Which, Instant);

/// Jeden monitor, nebo jeho půlky, s popisky.
type Pictures = Vec<(String, Arc<Vec<u8>>)>;

/// Vyfotí vybrané monitory. Co nejde, vrátí jako věty.
fn capture(tools: &Tools, which: Which, halves: bool) -> (Pictures, Vec<String>) {
    let locked = || (Vec::new(), vec![LOCKED.now().to_string()]);
    if tools.is_locked() {
        return locked();
    }
    let monitors = match tools.monitors_unmoved() {
        Ok(monitors) => monitors,
        Err(e) => {
            return (
                Vec::new(),
                vec![say!("Nejde to: {e:#}.", "That does not work: {e:#}.")],
            );
        }
    };
    let picked = match which.pick(&monitors) {
        Ok(picked) => picked,
        Err(e) => return (Vec::new(), vec![e.to_string()]),
    };
    let places = sight::places(&monitors);
    let time = Now::local().time();
    let (mut pictures, mut missing) = (Pictures::new(), Vec::new());
    // shortcut: telefon si počká jen na 12 obrázků, u sedmi a víc monitorů v půlkách
    // první vypadnou. Až takový počítač bude, posílat po dávkách.
    for i in picked {
        let place = places[i];
        let name = screen_name(place);
        let shot = match tools.monitor_shot(monitors[i].area) {
            Ok(shot) => shot,
            Err(e) => {
                crate::problem!("snímek monitoru: {e:#}"; "monitor screenshot: {e:#}");
                missing.push(cannot_capture(place));
                continue;
            }
        };
        if halves {
            let halves = [
                say!("levá půlka", "left half"),
                say!("pravá půlka", "right half"),
            ];
            for (half, shot) in halves.into_iter().zip(shot.halves()) {
                let what = format!("{name}, {half}, {time}");
                pictures.push((what, Arc::new(shot.picture.png)));
            }
        } else {
            let what = format!("{name}, {time}");
            pictures.push((what, Arc::new(shot.picture.png)));
        }
    }
    // Jednobarevný snímek zamčeného počítače odmítne už focení. Nejde-li žádný, je to nejspíš on.
    if pictures.is_empty() {
        return locked();
    }
    (pictures, missing)
}

impl Assistant {
    /// Věta, která chce snímky do telefonu. Kam poslat nejdou, odmítá se jen výslovné poslání.
    ///
    /// `shared`: co šlo minulou větou do telefonu. Po půlkách to chce jen on a hned potom.
    pub(super) fn screens_to_phone(&mut self, text: &str, shared: Option<Shared>) -> bool {
        let again = shared
            .filter(|(line, _, at)| {
                self.phone.as_ref() == Some(line) && at.elapsed() < attached::REMEMBERED
            })
            .filter(|_| finer(text))
            .map(|(_, which, _)| (which, true));
        let Some((which, halves)) = again.or_else(|| Some((wanted(text)?, false))) else {
            return false;
        };
        // „Ukaž mi, co je na monitorech“ je dál popis obrazovek, dokud snímek poslat nejde.
        let can_go = self.store.get().telefon_snimky
            && self.phone.as_ref().is_some_and(Line::shows_pictures);
        let send = |said: &str| has(&normalize(said), SEND).then_some(());
        if !can_go && crate::mixed::either(text, send).is_none() {
            return false;
        }
        self.asked = text.to_string();
        self.hud.source(LOCALLY);
        self.router.count(false);
        self.send_screens(which, halves);
        true
    }

    /// Nabídka po přehledu i věta samotná končí tady.
    pub(super) fn send_screens(&mut self, which: Which, halves: bool) {
        let Some(line) = self.phone.clone() else {
            return self.finish(crate::tools::SCREENS_FROM_PHONE.now());
        };
        if !self.store.get().telefon_snimky {
            return self.finish(&say!(
                "Snímky do telefonu jsou vypnuté. Zapnete je u počítače v Nastavení, \
                 v kartě Telefon.",
                "Screenshots to the phone are off. Turn them on at the computer in Settings, \
                 on the Phone tab."
            ));
        }
        if !line.shows_pictures() {
            return self.finish(&say!(
                "Tahle verze aplikace obrázky neukáže.",
                "This version of the app cannot show pictures."
            ));
        }
        self.shared_screens = Some((line.clone(), which, Instant::now()));
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        self.hud.set(
            State::Working,
            &say!("Fotím obrazovky", "Capturing the screens"),
        );
        let tools = Arc::clone(&self.tools);
        self.turn = Some(crate::reply::spawn(async move {
            let taken = crate::reply::spawn_blocking(move || capture(&tools, which, halves));
            let (pictures, missing) = taken.await?;
            let _ = events.send(Event::Screens {
                line,
                pictures,
                missing,
            });
            Ok(())
        }));
    }

    /// Pošle snímky jen telefonu, který si o ně řekl. Do záznamu jde jen jejich počet.
    pub(super) fn deliver_screens(
        &mut self,
        line: &Line,
        pictures: Pictures,
        missing: Vec<String>,
    ) {
        if pictures.is_empty() {
            return self.finish(&missing.join(" "));
        }
        for (what, data) in &pictures {
            line.picture(what, data);
        }
        let count = pictures.len();
        let what = aside::plural(count as u64, "snímek", "snímky", "snímků"); // jen česky: tvary k poznámce do záznamu
        // jen česky: poznámka do záznamu
        const NOTE: &str = "Poslala jsem do telefonu";
        let note = format!("{NOTE} {count} {what} obrazovky.");
        self.tools.db.record("Luna", &note);
        let mut said = vec![say!(
            "Snímek obrazovky odešel do telefonu",
            "The screenshot went to the phone"
        )];
        if !missing.is_empty() {
            said[0].push('.');
            said.extend(missing);
        }
        self.announce_as(&said.join(" "), note);
    }
}

/// „Levá obrazovka“ z české strany od [`sight::places`].
fn screen_name(place: &str) -> String {
    match place {
        "" => say!("Obrazovka", "Screen"),
        "levá" => say!("Levá obrazovka", "Left screen"), // jen česky: jméno strany
        "pravá" => say!("Pravá obrazovka", "Right screen"), // jen česky: jméno strany
        "horní" => say!("Horní obrazovka", "Top screen"), // jen česky: jméno strany
        "dolní" => say!("Dolní obrazovka", "Bottom screen"), // jen česky: jméno strany
        _ => say!("Prostřední obrazovka", "Middle screen"),
    }
}

/// „Levou obrazovku teď vyfotit nejde.“
pub(super) fn cannot_capture(place: &str) -> String {
    let this = match place {
        "" => say!("Obrazovku", "the screen"),
        "levá" => say!("Levou obrazovku", "the left screen"), // jen česky: jméno strany
        "pravá" => say!("Pravou obrazovku", "the right screen"), // jen česky: jméno strany
        "horní" => say!("Horní obrazovku", "the top screen"), // jen česky: jméno strany
        "dolní" => say!("Dolní obrazovku", "the bottom screen"), // jen česky: jméno strany
        _ => say!("Prostřední obrazovku", "the middle screen"),
    };
    say!("{this} teď vyfotit nejde.", "I cannot capture {this} now.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_are_asked_for() {
        for text in [
            "pošli mi snímky obrazovek",
            "Luno, pošli mi screenshot.",
            "ukaž mi, co je na monitorech",
            "pošli mi snímek obrazovky do telefonu",
            "pošli na telefon screenshot",
            "pošli mi na mobil snímek obrazovky",
            "udělej screenshot a pošli mi ho",
            "vyfoť obrazovku a pošli mi ji",
            "Pošli mi, prosím, co je teď na obou monitorech.",
        ] {
            assert_eq!(wanted(text), Some(Which::All), "{text}");
        }
        assert_eq!(wanted("pošli mi druhou obrazovku"), Some(Which::Other));
        assert_eq!(wanted("pošli mi levý monitor"), Some(Which::Side("levá")));
        for text in [
            "udělej screenshot",
            "pošli ten obrázek do telefonu",
            "pošli to okno na druhý monitor",
            "ukaž mi nastavení obrazovky",
            "co je na monitorech",
            "pošli to na ten druhý monitor",
            "pošli Discord na ten levý monitor",
            "pošli tohle okno na ten pravý velký monitor",
            "napiš sem pošli mi screenshot",
            "napiš mu pošli mi screenshot",
            "připomeň mi v pět pošli screenshot účetní",
            "když řeknu snímky, pošli mi screenshot",
            "pošli Petrovi screenshot",
            "pošli mi screenshot a ztlum zvuk",
            "zeptej se Clauda, jaký monitor koupit, a pošli mi odkaz",
            "nakresli monitor a pošli mi ho do telefonu",
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
        for text in [
            "pošli to podrobněji",
            "ukaž mi to podrobněji",
            "Pošli mi obrazovky trochu podrobněji.",
        ] {
            assert!(finer(text), "{text}");
        }
        for text in [
            "řekni to podrobněji",
            "ukaž mi podrobnější předpověď",
            "pošli mi podrobnější souhrn týdne",
        ] {
            assert!(!finer(text), "{text}");
        }
    }
}
