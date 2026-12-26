//! Doladění poslechu na hlas uživatele.
//!
//! Uživatel v okně několikrát řekne oslovení a slova, kterými rozhovor končí. Zvuk se hned
//! zahodí, zapamatuje se jen to, jak která slova přepsal Hex.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use crate::{
    matcher::normalize,
    settings::Settings,
    wake::{addressed, fold, is_goodbye, is_hiss},
};

const NAME: &str = "Luno";
/// Povely, které přepis nejčastěji komolí. Smí tu být jen takové, které nic nepokazí, když se
/// naučí špatně. Souhlas nikdy.
const COMMANDS: &[&str] = &[
    "Ztlum zvuk",
    "Zeslab zvuk",
    "Zesil zvuk",
    "Zastav hudbu",
    "Další písničku",
];
/// Co má uživatel říct a kolikrát.
const STEPS: &[(&str, usize)] = &[
    (NAME, 3),
    ("Luna", 2),
    ("Hej Luno", 2),
    ("Luno, kolik je hodin?", 2),
    ("Ztlum zvuk", 2),
    ("Zeslab zvuk", 1),
    ("Zesil zvuk", 1),
    ("Zastav hudbu", 1),
    ("Další písničku", 1),
    ("Stačí", 2),
    ("Dost", 2),
    ("Už nic", 2),
    ("To je všechno", 1),
    ("Pšt", 3),
];
/// Po takové době bez jediného slova doladění skončí samo.
const LIMIT: Duration = Duration::from_secs(60);
/// Slova, která jménu nebo konci rozhovoru zní podobně, ale znamenají něco jiného.
const ORDINARY: &[&str] = &[
    "ano",
    "ne",
    "souhlasim",
    "lano",
    "lana",
    "lunu",
    "luni",
    "lune",
    "lino",
    "lina",
    "lupa",
    "lupu",
    "luka",
    "louka",
    "louna",
    "louno",
    "louni",
    "launa",
    "duna",
    "duno",
    "guma",
    "runa",
    "runo",
    "tuna",
    "kuna",
    "suna",
    "uno",
    "una",
    "plno",
    "plna",
    "vlna",
    "vlno",
    "brno",
    "juno",
    "bluma",
    "huno",
    "lumo",
    "lula",
    "lunapark",
    "jasne",
    "jeste",
    "zavri",
    "zapni",
    "stari",
    "stara",
    "stare",
    "stavi",
    "stav",
    "stat",
    "stati",
    "start",
    "most",
    "host",
    "post",
    "kost",
    "jest",
    "dort",
    "dopis",
    "dobre",
    "hudba",
    "nikdi",
    "neco",
    "nech",
    "noc",
    "pet",
    "vsechni",
    "pes",
    "past",
    "rost",
    "jist",
];

/// Co se Luna o hlasu uživatele naučila.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mine {
    /// Zkomolený přepis a co opravdu zaznělo.
    words: BTreeMap<String, String>,
    /// „Pšt“ zní níž nebo výš, než je obvyklé.
    pub wide_hiss: bool,
}

impl Mine {
    pub fn of(s: &Settings) -> Self {
        Self {
            // Z ručně upraveného souboru se nesmí stát souhlas ani povel.
            words: s
                .muj_hlas
                .iter()
                .filter(|(_, meant)| STEPS.iter().any(|(say, _)| say == meant))
                .map(|(heard, meant)| (heard.clone(), meant.clone()))
                .collect(),
            wide_hiss: s.pst_sirsi,
        }
    }

    pub fn save(self, s: &mut Settings) {
        s.muj_hlas = self.words;
        s.pst_sirsi = self.wide_hiss;
    }

    pub fn len(&self) -> usize {
        self.words.len() + usize::from(self.wide_hiss)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn words(&self) -> impl Iterator<Item = (&str, &str)> {
        self.words.iter().map(|(h, m)| (h.as_str(), m.as_str()))
    }

    pub fn forget(&mut self, heard: &str) {
        self.words.remove(heard);
    }

    /// Opraví přepis, který u tohohle hlasu znamená něco jiného.
    pub fn fix(&self, text: String) -> String {
        if self.words.is_empty() {
            return text;
        }
        if let Some(meant) = self.words.get(&key(&text)) {
            return meant.clone();
        }
        // „Luno, slun zvuk“
        if let Some(rest) = addressed(&text).filter(|r| !r.is_empty())
            && let Some(meant) = self.words.get(&key(&rest))
            && COMMANDS.contains(&meant.as_str())
        {
            return format!("{NAME}, {meant}");
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        for n in (1..=3.min(words.len().saturating_sub(1))).rev() {
            let known = self.words.get(&key(&words[..n].concat()));
            if known.is_some_and(|w| w == NAME) && addressed(&text).is_none() {
                return format!("{NAME}, {}", words[n..].join(" "));
            }
        }
        text
    }
}

fn key(text: &str) -> String {
    fold(&normalize(text).concat())
}

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// Luna by to poznala i bez doladění.
    Known,
    /// Přepis byl jiný, ale příště ho pozná.
    Learned(String),
    /// Přepis je moc jiný nebo znamená něco jiného. Prázdný, když Hex nic neslyšel.
    Missed(String),
}

/// Průběh doladění.
#[derive(Clone)]
pub struct Tuning {
    pub results: Vec<(&'static str, Heard)>,
    mine: Mine,
    skipped: usize,
    active: Instant,
    stopped: bool,
}

impl Tuning {
    pub fn new(mine: Mine, now: Instant) -> Self {
        Self {
            results: Vec::new(),
            mine,
            skipped: 0,
            active: now,
            stopped: false,
        }
    }

    pub fn total() -> usize {
        STEPS.iter().map(|s| s.1).sum()
    }

    /// Kolikáté slovo je na řadě, od nuly.
    pub fn at(&self) -> usize {
        self.results.len() + self.skipped
    }

    /// Co má uživatel říct teď. `None`, když je hotovo.
    pub fn wanted(&self) -> Option<&'static str> {
        if self.stopped {
            return None;
        }
        let mut all = STEPS
            .iter()
            .flat_map(|(say, n)| std::iter::repeat_n(*say, *n));
        all.nth(self.at())
    }

    /// Jak dlouho už nic nezaznělo.
    pub fn silent(&self) -> Duration {
        self.active.elapsed()
    }

    pub fn skip(&mut self) {
        self.skipped += 1;
        self.active = Instant::now();
    }

    pub fn stop(&mut self) {
        self.stopped = true;
    }

    /// Hotové doladění vrátí, co se naučilo.
    pub fn learned(&self) -> Option<Mine> {
        self.wanted().is_none().then(|| self.mine.clone())
    }

    pub fn expire(&mut self, now: Instant) {
        self.stopped |= now.saturating_duration_since(self.active) > LIMIT;
    }

    pub fn hear(&mut self, speech: &[f32], rate: u32, text: Option<String>, now: Instant) {
        let Some(wanted) = self.wanted() else { return };
        self.active = now;
        let heard = if wanted == "Pšt" {
            if is_hiss(speech, rate, false) {
                Heard::Known
            } else if is_hiss(speech, rate, true) {
                self.mine.wide_hiss = true;
                Heard::Learned("syčení".into())
            } else {
                self.learn(wanted, text)
            }
        } else {
            self.learn(wanted, text)
        };
        self.results.push((wanted, heard));
    }

    fn learn(&mut self, wanted: &str, text: Option<String>) -> Heard {
        let text = text.unwrap_or_default();
        let is_name = [NAME, "Luna", "Hej Luno"].contains(&wanted);
        let sentence = wanted.ends_with('?');
        let command = COMMANDS.contains(&wanted);
        let written = crate::mixed::to_czech(&text).unwrap_or_else(|| text.clone());
        let known = match addressed(&text) {
            Some(rest) if sentence => !rest.is_empty(),
            Some(rest) if is_name => rest.is_empty(),
            _ if command => normalize(&written) == normalize(wanted),
            _ => !is_name && !sentence && is_goodbye(&text),
        };
        if known {
            return Heard::Known;
        }
        let (heard, target) = (key(&text), key(wanted));
        let length = heard.chars().count();
        let far = |word: &str| strsim::osa_distance(&heard, word);
        // Oslovení se hledá ve všem, co v místnosti zazní, musí tedy být podobnější.
        let is_close = if is_name {
            let short = ["luno", "luna"].iter().any(|n| far(n) <= 1);
            length >= 4 && short || far("hijluno") <= 2
        } else {
            far(&target) <= (target.chars().count() + 1) / 3
        };
        let is_ordinary = ORDINARY.iter().any(|w| fold(w) == heard)
            || crate::guard::is_command(&text)
            || crate::guard::is_question(&text);
        let fits = is_close
            && (3..=if command { 16 } else { 12 }).contains(&length)
            && text.split_whitespace().count() <= 3;
        // Celá věta se učit nedá a přepis se dvěma významy by škodil.
        let meant = if is_name { NAME } else { wanted };
        let taken = self.mine.words.get(&heard).is_some_and(|m| m != meant);
        if sentence || !fits || is_ordinary || taken {
            return Heard::Missed(text);
        }
        self.mine.words.insert(heard, meant.into());
        Heard::Learned(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(tuning: &mut Tuning, text: &str) -> Heard {
        let text = (!text.is_empty()).then(|| text.to_string());
        tuning.hear(&[], 16000, text, Instant::now());
        tuning.results.last().unwrap().1.clone()
    }

    #[test]
    fn garbled_words_are_learned() {
        let mut t = Tuning::new(Mine::default(), Instant::now());
        assert_eq!(t.wanted(), Some("Luno"));
        assert_eq!(say(&mut t, "Pluno."), Heard::Known);
        assert_eq!(say(&mut t, "Vuno."), Heard::Learned("Vuno.".into()));
        // Obyčejné slovo se jménem stát nesmí, ani když se ozve místo něj.
        assert_eq!(say(&mut t, "Lano."), Heard::Missed("Lano.".into()));
        assert_eq!(t.wanted(), Some("Luna"));
        assert_eq!(say(&mut t, "Луна."), Heard::Known);
        assert_eq!(say(&mut t, ""), Heard::Missed(String::new()));
        assert_eq!(t.wanted(), Some("Hej Luno"));
        t.skip();
        t.skip();
        assert_eq!(t.wanted(), Some("Luno, kolik je hodin?"));
        assert_eq!(say(&mut t, "Luno, kolik je hodin?"), Heard::Known);
        assert!(matches!(say(&mut t, "Kolik je hodin?"), Heard::Missed(_)));
        assert_eq!(say(&mut t, "Слом звук."), Heard::Known);
        assert!(matches!(say(&mut t, "Stlun svuk."), Heard::Learned(_)));
        // Jiný povel se za tenhle nevydává.
        assert!(matches!(say(&mut t, "Zesil zvuk."), Heard::Missed(_)));
        assert_eq!(say(&mut t, "Zesil zvuk."), Heard::Known);
        assert!(matches!(say(&mut t, "Ano."), Heard::Missed(_)));
        t.skip();
        assert_eq!(say(&mut t, "Сточи."), Heard::Known);
        assert!(matches!(say(&mut t, "Ztočí."), Heard::Learned(_)));
        assert_eq!(t.learned(), None);
        t.stop();
        let mine = t.learned().unwrap();
        assert_eq!(mine.len(), 3);
        for (heard, meant) in [
            ("Vuno!", "Luno"),
            ("Vuno, ztlum zvuk.", "Luno, ztlum zvuk."),
            ("Ztočí", "Stačí"),
            ("Stlun svuk", "Ztlum zvuk"),
            ("Hej Luno, stlun svuk.", "Luno, Ztlum zvuk"),
            ("Ztočí se to samo.", "Ztočí se to samo."),
            ("Kolik je hodin?", "Kolik je hodin?"),
        ] {
            assert_eq!(mine.fix(heard.into()), meant);
        }

        // Nastavení to unese i po uložení do souboru.
        let store = crate::settings::Store::in_memory();
        store.change(|s| mine.clone().save(s)).unwrap();
        assert_eq!(Mine::of(&store.get()), mine);
    }

    #[test]
    fn tuning_ends() {
        let start = Instant::now();
        let mut t = Tuning::new(Mine::default(), start);
        t.expire(start + Duration::from_secs(30));
        assert!(t.wanted().is_some());
        for _ in 0..Tuning::total() {
            t.skip();
        }
        assert_eq!((t.wanted(), t.learned()), (None, Some(Mine::default())));
        let mut t = Tuning::new(Mine::default(), start);
        t.expire(start + Duration::from_secs(70));
        assert_eq!(t.wanted(), None);
    }
}
