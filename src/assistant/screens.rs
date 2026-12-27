//! Snímky obrazovek do telefonu, jen na přání toho telefonu. Nikam se neukládají.

use std::sync::Arc;

use tiny_skia::Pixmap;

use super::*;
use crate::sight::{self, Which};

const LOCKED: &str = "Obrazovku teď vyfotit nejde, počítač je nejspíš zamčený.";

/// Které obrazovky chce věta poslat do telefonu. „Udělej screenshot“ jen ukládá.
pub fn wanted(text: &str) -> Option<Which> {
    let words = normalize(text);
    let starts = |w: &str, parts: &[&str]| parts.iter().any(|p| w.starts_with(p));
    let screen = |w: &String| {
        let nouns = ["obrazovk", "obrazovek", "obrazovce", "monitor", "displej"];
        starts(w, &nouns)
    };
    let at = words.iter().position(screen).or_else(|| {
        let shot = ["screenshot", "printscreen", "snimek", "snimk"];
        words.iter().position(|w| starts(w, &shot))
    })?;
    let sends = words
        .iter()
        .any(|w| starts(w, &["posli", "poslete", "zasli"]));
    let na = words[..at].iter().rposition(|w| w == "na");
    let asks = words.iter().any(|w| w == "co");
    // „Pošli to okno na druhý monitor“ monitorem jen určuje, kam.
    let sent = sends && (asks || na.is_none_or(|na| at - na > 2));
    let shown = words.iter().any(|w| starts(w, &["ukaz"])) && asks && na.is_some();
    if !sent && !shown {
        return None;
    }
    let before = at.checked_sub(1).map_or("", |i| words[i].as_str());
    let is = |parts: &[&str]| starts(before, parts);
    Some(match () {
        () if is(&["druh", "ostatn", "jin"]) => Which::Other,
        () if is(&["tenhle", "tuhle", "tento", "tuto"]) => Which::Front,
        () if is(&["prvn"]) => Which::Number(1),
        () if is(&["treti"]) => Which::Number(3),
        () if is(&["ctvrt"]) => Which::Number(4),
        () if is(&["lev"]) => Which::Side("levá"),
        () if is(&["prav"]) => Which::Side("pravá"),
        () if is(&["horn"]) => Which::Side("horní"),
        () if is(&["doln"]) => Which::Side("dolní"),
        () if is(&["prostredn"]) => Which::Side("prostřední"),
        () => Which::All,
    })
}

/// „Pošli to podrobněji.“
pub fn finer(text: &str) -> bool {
    guard::has(text, &["podrobnej", "detailnej"]) && guard::has(text, &["posli", "poslete", "ukaz"])
}

/// Jeden monitor, nebo jeho půlky, s popisky.
type Pictures = Vec<(String, Arc<Vec<u8>>)>;

/// Jednobarevný snímek dává zamčený počítač.
fn is_blank(png: &[u8]) -> bool {
    Pixmap::decode_png(png).map_or(true, |map| {
        let pixels = map.pixels();
        pixels.iter().all(|p| *p == pixels[0])
    })
}

/// Vyfotí vybrané monitory. Co nejde, vrátí jako věty.
fn capture(tools: &Tools, which: Which, halves: bool) -> (Pictures, Vec<String>) {
    let locked = || (Vec::new(), vec![LOCKED.to_string()]);
    if tools.is_locked() {
        return locked();
    }
    let monitors = match tools.monitors() {
        Ok(monitors) => monitors,
        Err(e) => return (Vec::new(), vec![format!("Nejde to: {e:#}.")]),
    };
    let picked = match which.pick(&monitors) {
        Ok(picked) => picked,
        Err(e) => return (Vec::new(), vec![e.to_string()]),
    };
    let places = sight::places(&monitors);
    let time = Now::local().time();
    let (mut pictures, mut missing, mut blank) = (Pictures::new(), Vec::new(), 0);
    // shortcut: telefon si počká jen na 12 obrázků, u sedmi a víc monitorů v půlkách
    // první vypadnou. Až takový počítač bude, posílat po dávkách.
    for &i in &picked {
        let place = places[i];
        let (name, this) = match place {
            "" => ("Obrazovka".to_string(), "Obrazovku".to_string()),
            "levá" => ("Levá obrazovka".into(), "Levou obrazovku".into()),
            "pravá" => ("Pravá obrazovka".into(), "Pravou obrazovku".into()),
            other => {
                let mut name = other.to_string();
                if let Some(first) = name.chars().next() {
                    name.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
                }
                (format!("{name} obrazovka"), format!("{name} obrazovku"))
            }
        };
        let shot = match tools.monitor_shot(monitors[i].area) {
            Ok(shot) if !is_blank(&shot.picture.png) => shot,
            Ok(_) => {
                blank += 1;
                missing.push(format!("{this} teď vyfotit nejde."));
                continue;
            }
            Err(e) => {
                crate::problem!("snímek monitoru: {e:#}");
                missing.push(format!("{this} teď vyfotit nejde."));
                continue;
            }
        };
        if halves {
            for (half, shot) in ["levá", "pravá"].into_iter().zip(shot.halves()) {
                let what = format!("{name}, {half} půlka, {time}");
                pictures.push((what, Arc::new(shot.picture.png)));
            }
        } else {
            let what = format!("{name}, {time}");
            pictures.push((what, Arc::new(shot.picture.png)));
        }
    }
    if blank == picked.len() {
        return locked();
    }
    (pictures, missing)
}

impl Assistant {
    /// Věta, která chce snímky do telefonu. U počítače se odmítá jen výslovné poslání.
    pub(super) fn screens_to_phone(&mut self, text: &str) -> bool {
        let again = self
            .shared_screens
            .filter(|(_, at)| finer(text) && at.elapsed() < attached::REMEMBERED)
            .filter(|_| self.phone.is_some())
            .map(|(which, _)| (which, true));
        let Some((which, halves)) = again.or_else(|| Some((wanted(text)?, false))) else {
            return false;
        };
        // „Ukaž mi, co je na monitorech“ u počítače je dál popis obrazovek.
        if self.phone.is_none() && !guard::has(text, &["posli", "poslete", "zasli"]) {
            return false;
        }
        self.asked = text.to_string();
        self.hud.source("místně");
        self.router.count(false);
        self.send_screens(which, halves);
        true
    }

    /// Nabídka po přehledu i věta samotná končí tady.
    pub(super) fn send_screens(&mut self, which: Which, halves: bool) {
        let Some(line) = self.phone.clone() else {
            return self.finish(crate::tools::SCREENS_FROM_PHONE);
        };
        if !self.store.get().telefon_snimky {
            return self.finish(
                "Snímky do telefonu jsou vypnuté. Zapnete je u počítače v Nastavení, \
                 v kartě Telefon.",
            );
        }
        if !line.shows_pictures() {
            return self.finish("Tahle verze aplikace obrázky neukáže.");
        }
        self.shared_screens = Some((which, Instant::now()));
        let (events, answers) = mpsc::unbounded_channel();
        self.answers = answers;
        self.said.clear();
        self.hud.set(State::Working, "Fotím obrazovky");
        let tools = Arc::clone(&self.tools);
        self.turn = Some(tokio::spawn(async move {
            let taken = tokio::task::spawn_blocking(move || capture(&tools, which, halves));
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
        let what = aside::plural(count as u64, "snímek", "snímky", "snímků");
        let note = format!("Poslala jsem do telefonu {count} {what} obrazovky.");
        self.tools.db.record("Luna", &note);
        let mut said = vec!["Snímek obrazovky odešel do telefonu".to_string()];
        if !missing.is_empty() {
            said[0].push('.');
            said.extend(missing);
        }
        self.announce_as(&said.join(" "), note);
    }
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
        ] {
            assert_eq!(wanted(text), None, "{text}");
        }
        assert!(finer("pošli to podrobněji"));
        assert!(!finer("řekni to podrobněji"));
    }
}
