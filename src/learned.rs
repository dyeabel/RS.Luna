//! Čemu se Luna naučila o povelech: věty a jejich akce, přezdívky aplikací a otázky,
//! na které místní model nestačil.
//!
//! Učí ho uživatel („když řeknu…, udělej…“, „ne, myslel jsem…“) i Claude tím, které akce
//! zvolil. Učí se jen data: naučená akce pořád prochází pravidly v [`crate::policy`]
//! a uložit jdou jen akce, které pokaždé znamenají totéž.

use std::{
    collections::BTreeSet,
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    db::Db,
    guard,
    local::command_words,
    matcher::{normalize, word_similarity},
    misheard::Slip,
    similar::Kind,
    tools::{Action, MediaKey, Topic, Volume},
};

const LESSONS: &str = "naucene";
const NICKNAMES: &str = "prezdivky";
const SLIPS: &str = "preslechy";
const NAME_SLIPS: &str = "preslechy_jmen";
/// Starší přeslechy ustoupí novějším.
const MAX_SLIPS: usize = 200;
const MAX: usize = 400;
/// Jak dlouho „to jsem nechtěl“ patří k naposledy naučené nebo použité větě.
const REGRET: Duration = Duration::from_secs(2 * 60);
/// Od jaké podobnosti stojí naučená věta za ukázání místnímu modelu a kolik jich dostane.
const SIMILAR: f64 = 0.4;
const EXAMPLES: usize = 3;

#[derive(Clone, Serialize, Deserialize)]
struct Lesson {
    veta: String,
    /// Jak to uživatel řekl, s háčky.
    zneni: String,
    /// Prázdné znamená, že větu má rovnou dostat Claude.
    akce: Vec<Action>,
    /// Naučil ji uživatel sám, ne Claude.
    vlastni: bool,
}

/// Jméno, které přepis řeči napsal jinak. Platí jen pro svůj druh věci.
#[derive(Clone, Serialize, Deserialize)]
struct NameSlip {
    druh: Kind,
    slyseno: String,
    jmeno: String,
}

pub struct Learned {
    db: Db,
    lessons: Mutex<Vec<Lesson>>,
    /// Přezdívka a skutečný název aplikace.
    nicknames: Mutex<Vec<(String, String)>>,
    /// Slyšené slovo a co jím uživatel myslel, viz [`crate::misheard`].
    slips: Mutex<Vec<Slip>>,
    name_slips: Mutex<Vec<NameSlip>>,
    last: Mutex<Option<(String, Instant)>>,
}

/// Co s naučenou větou.
#[derive(Debug, PartialEq)]
pub enum Known {
    Do(Vec<Action>),
    AskClaude,
}

fn key(text: &str) -> String {
    command_words(text).join(" ")
}

/// Začátky slov, aby na koncovce nezáleželo.
fn stems(text: &str) -> BTreeSet<String> {
    command_words(text)
        .iter()
        .map(|w| w.chars().take(5).collect())
        .collect()
}

impl Learned {
    pub fn open(db: Db) -> Result<Self> {
        // Druh, který tahle verze nezná, nesmí shodit ostatní.
        let name_slips = db.load::<Value>(NAME_SLIPS)?.into_iter();
        let name_slips = name_slips.filter_map(|v| serde_json::from_value(v).ok());
        Ok(Self {
            name_slips: Mutex::new(name_slips.collect()),
            lessons: Mutex::new(db.load(LESSONS)?),
            nicknames: Mutex::new(db.load(NICKNAMES)?),
            slips: Mutex::new(db.load(SLIPS)?),
            db,
            last: Mutex::default(),
        })
    }

    /// Věta, kterou rozluštil Claude. Uloží se, jen když dává smysl i sama.
    pub fn learn(&self, text: &str, actions: Vec<Action>) -> Result<bool> {
        let words = command_words(text).len();
        if actions.is_empty() || !(2..=12).contains(&words) || refers_back(text) {
            return Ok(false);
        }
        // Co uživatel naučil sám, Claude nepřepíše.
        if self.own(text).is_some() {
            return Ok(false);
        }
        self.save(text, actions, false)
    }

    /// Povel, který uživatel výslovně naučil.
    pub fn teach(&self, text: &str, actions: Vec<Action>) -> Result<bool> {
        if actions.is_empty() || key(text).is_empty() || is_reserved(text) {
            return Ok(false);
        }
        self.save(text, actions, true)
    }

    /// Na tuhle otázku místní model odpověděl špatně, příště ji dostane rovnou Claude.
    pub fn doubt(&self, text: &str) -> Result<bool> {
        if key(text).is_empty() || refers_back(text) {
            return Ok(false);
        }
        self.save(text, Vec::new(), false)
    }

    fn save(&self, text: &str, actions: Vec<Action>, own: bool) -> Result<bool> {
        if self.db.is_anonymous() || !actions.iter().all(Action::is_repeatable) {
            return Ok(false);
        }
        let veta = key(text);
        let mut lessons = self.lessons.lock().unwrap();
        let mut changed = lessons.clone();
        changed.retain(|l| l.veta != veta);
        if changed.len() >= MAX {
            // Vlastní povely se nezahazují, dokud je co jiného.
            let oldest = changed.iter().position(|l| !l.vlastni).unwrap_or(0);
            changed.remove(oldest);
        }
        changed.push(Lesson {
            veta: veta.clone(),
            zneni: text.trim().trim_end_matches(['.', '!', '?']).to_string(),
            akce: actions,
            vlastni: own,
        });
        self.db.save(LESSONS, &changed)?;
        *lessons = changed;
        *self.last.lock().unwrap() = Some((veta, Instant::now()));
        Ok(true)
    }

    /// Povel naučený uživatelem má přednost i před pevnými povely.
    pub fn own(&self, text: &str) -> Option<Vec<Action>> {
        let veta = key(text);
        let lessons = self.lessons.lock().unwrap();
        let lesson = lessons.iter().find(|l| l.vlastni && l.veta == veta)?;
        Some(lesson.akce.clone())
    }

    /// Zná Luna větu doslova? Na rozdíl od [`Self::find`] ji nebere jako použitou.
    pub fn knows(&self, text: &str) -> bool {
        let veta = key(text);
        self.lessons.lock().unwrap().iter().any(|l| l.veta == veta)
    }

    pub fn find(&self, text: &str) -> Option<Known> {
        let veta = key(text);
        let lessons = self.lessons.lock().unwrap();
        let lesson = lessons.iter().find(|l| l.veta == veta)?;
        if lesson.akce.is_empty() {
            return Some(Known::AskClaude);
        }
        *self.last.lock().unwrap() = Some((veta, Instant::now()));
        Some(Known::Do(lesson.akce.clone()))
    }

    /// Podobné naučené věty a jejich vyřízení v zápisu místního modelu, nejbližší první.
    pub fn similar(&self, text: &str) -> Vec<(String, String)> {
        let words = stems(text);
        let lessons = self.lessons.lock().unwrap();
        let mut close: Vec<(f64, &Lesson)> = lessons
            .iter()
            .map(|l| {
                let other = stems(&l.veta);
                let common = words.intersection(&other).count() as f64;
                (common / words.union(&other).count().max(1) as f64, l)
            })
            .filter(|(score, _)| *score >= SIMILAR)
            .collect();
        close.sort_by(|a, b| b.0.total_cmp(&a.0));
        close
            .into_iter()
            .filter_map(|(_, l)| Some((l.zneni.clone(), example(&l.akce)?.to_string())))
            .take(EXAMPLES)
            .collect()
    }

    /// Je co vzít zpátky slovy „to jsem nechtěl“? Jen čte.
    pub fn has_fresh(&self) -> bool {
        let last = self.last.lock().unwrap().clone();
        last.is_some_and(|(veta, at)| {
            at.elapsed() < REGRET && self.lessons.lock().unwrap().iter().any(|l| l.veta == veta)
        })
    }

    /// „To jsem nechtěl“: zapomene naposledy použitou větu.
    pub fn forget_last(&self) -> Result<bool> {
        match self.last.lock().unwrap().take() {
            Some((veta, at)) if at.elapsed() < REGRET => self.forget(&veta),
            _ => Ok(false),
        }
    }

    pub fn forget(&self, text: &str) -> Result<bool> {
        let veta = key(text);
        let mut lessons = self.lessons.lock().unwrap();
        let mut rest = lessons.clone();
        rest.retain(|l| l.veta != veta);
        let found = rest.len() < lessons.len();
        self.db.save(LESSONS, &rest)?;
        *lessons = rest;
        Ok(found)
    }

    /// „Kompik je Discord“
    pub fn nickname(&self, nickname: &str, app: &str) -> Result<()> {
        if self.db.is_anonymous() {
            return Ok(());
        }
        let nickname = normalize(nickname).join(" ");
        let mut list = self.nicknames.lock().unwrap();
        let mut changed = list.clone();
        changed.retain(|(n, _)| *n != nickname);
        changed.push((nickname, app.into()));
        self.db.save(NICKNAMES, &changed)?;
        *list = changed;
        Ok(())
    }

    pub fn slips(&self) -> Vec<Slip> {
        self.slips.lock().unwrap().clone()
    }

    /// Zapamatuje si přeslech, který uživatel opravil.
    pub fn misheard(&self, slip: Slip) -> Result<()> {
        if self.db.is_anonymous() {
            return Ok(());
        }
        let mut list = self.slips.lock().unwrap();
        let mut changed = list.clone();
        // Oprava opravy: když „hrocha“ bylo ve skutečnosti něco jiného, platí to poslední.
        changed.retain(|(heard, _)| *heard != slip.0);
        changed.push(slip);
        let old = changed.len().saturating_sub(MAX_SLIPS);
        changed.drain(..old);
        self.db.save(SLIPS, &changed)?;
        *list = changed;
        Ok(())
    }

    /// Má [`Self::forget_slip`] co zapomenout? Jen čte.
    pub fn has_slip(&self, word: &str) -> bool {
        let key = normalize(word).join(" ");
        let word = word.trim().to_lowercase();
        let slips = self.slips.lock().unwrap();
        slips
            .iter()
            .any(|(heard, meant)| *heard == word || *meant == word)
            || self
                .name_slips
                .lock()
                .unwrap()
                .iter()
                .any(|s| s.slyseno == key)
            || self
                .nicknames
                .lock()
                .unwrap()
                .iter()
                .any(|(n, _)| *n == key)
    }

    /// Zapomene přeslech ve větě, přeslechnuté jméno i přezdívku aplikace.
    pub fn forget_slip(&self, word: &str) -> Result<bool> {
        let key = normalize(word).join(" ");
        let word = word.trim().to_lowercase();
        let slips = self.drop_from(SLIPS, &self.slips, |(heard, meant)| {
            *heard == word || *meant == word
        })?;
        let names = self.drop_from(NAME_SLIPS, &self.name_slips, |s| s.slyseno == key)?;
        let nicknames = self.drop_from(NICKNAMES, &self.nicknames, |(n, _)| *n == key)?;
        Ok(slips || names || nicknames)
    }

    fn drop_from<T: Clone + Serialize>(
        &self,
        table: &str,
        list: &Mutex<Vec<T>>,
        gone: impl Fn(&T) -> bool,
    ) -> Result<bool> {
        let mut list = list.lock().unwrap();
        let mut rest = list.clone();
        rest.retain(|item| !gone(item));
        let found = rest.len() < list.len();
        if found {
            self.db.save(table, &rest)?;
            *list = rest;
        }
        Ok(found)
    }

    pub fn real_name(&self, name: &str) -> Option<String> {
        let name = normalize(name);
        let same = |nickname: &str| {
            let words: Vec<&str> = nickname.split(' ').collect();
            words.len() == name.len()
                && words
                    .iter()
                    .zip(&name)
                    .all(|(a, b)| word_similarity(a, b) > 0.0)
        };
        let list = self.nicknames.lock().unwrap();
        Some(list.iter().find(|(n, _)| same(n))?.1.clone())
    }

    /// Zapamatuje si, které jméno uživatel myslel. U aplikace je to přezdívka.
    pub fn heard_as(&self, kind: Kind, heard: &str, name: &str) -> Result<()> {
        let slyseno = normalize(heard).join(" ");
        if self.db.is_anonymous() || slyseno.is_empty() {
            return Ok(());
        }
        if kind == Kind::App {
            return self.nickname(heard, name);
        }
        let mut list = self.name_slips.lock().unwrap();
        let mut changed = list.clone();
        changed.retain(|s| s.druh != kind || s.slyseno != slyseno);
        changed.push(NameSlip {
            druh: kind,
            slyseno,
            jmeno: name.into(),
        });
        let old = changed.len().saturating_sub(MAX_SLIPS);
        changed.drain(..old);
        self.db.save(NAME_SLIPS, &changed)?;
        *list = changed;
        Ok(())
    }

    pub fn name_for(&self, kind: Kind, heard: &str) -> Option<String> {
        if kind == Kind::App {
            return self.real_name(heard);
        }
        let heard = normalize(heard).join(" ");
        let list = self.name_slips.lock().unwrap();
        let slip = list.iter().find(|s| s.druh == kind && s.slyseno == heard)?;
        Some(slip.jmeno.clone())
    }

    /// Kolik toho [`Self::clear`] zapomene.
    pub fn count(&self) -> usize {
        self.lessons.lock().unwrap().len()
            + self.nicknames.lock().unwrap().len()
            + self.slips.lock().unwrap().len()
            + self.name_slips.lock().unwrap().len()
    }

    pub fn clear(&self) -> Result<()> {
        self.db.save::<Lesson>(LESSONS, &[])?;
        self.db.save::<(String, String)>(NICKNAMES, &[])?;
        self.db.save::<Slip>(SLIPS, &[])?;
        self.db.save::<NameSlip>(NAME_SLIPS, &[])?;
        self.slips.lock().unwrap().clear();
        self.name_slips.lock().unwrap().clear();
        self.lessons.lock().unwrap().clear();
        self.nicknames.lock().unwrap().clear();
        Ok(())
    }

    /// Co umí navíc, po větách.
    pub fn overview(&self) -> Vec<String> {
        let lessons = self.lessons.lock().unwrap();
        let named = |own: bool| -> Vec<String> {
            let chosen = lessons
                .iter()
                .rev()
                .filter(|l| l.vlastni == own && !l.akce.is_empty());
            chosen.map(|l| format!("„{}“", l.zneni)).collect()
        };
        let list = |all: Vec<String>, what: &str| {
            (!all.is_empty()).then(|| {
                let shown = all[..all.len().min(3)].join(", ");
                crate::say!(
                    "{what}: {}, třeba {shown}.",
                    "{what}: {}, for example {shown}.",
                    all.len()
                )
            })
        };
        let nicknames: Vec<_> = {
            let list = self.nicknames.lock().unwrap();
            list.iter()
                .map(|(n, app)| crate::say!("„{n}“ je {app}", "“{n}” is {app}"))
                .collect()
        };
        let slips: Vec<_> = {
            let list = self.slips.lock().unwrap();
            let newest = list.iter().rev();
            newest
                .map(|(heard, meant)| crate::say!("„{heard}“ je {meant}", "“{heard}” is {meant}"))
                .collect()
        };
        let name_slips: Vec<_> = {
            let list = self.name_slips.lock().unwrap();
            let newest = list.iter().rev();
            newest
                .map(|s| crate::say!("„{}“ je {}", "“{}” is {}", s.slyseno, s.jmeno))
                .collect()
        };
        [
            list(
                slips,
                crate::reply::Text("Opravené přeslechy", "Corrected mishearings").now(),
            ),
            list(
                name_slips,
                crate::reply::Text("Přeslechnutá jména", "Misheard names").now(),
            ),
            list(
                named(true),
                crate::reply::Text("Povely od vás", "Commands from you").now(),
            ),
            list(
                named(false),
                crate::reply::Text("Věty odkoukané od Clauda", "Sentences learned from Claude")
                    .now(),
            ),
            list(
                nicknames,
                crate::reply::Text("Přezdívky aplikací", "App nicknames").now(),
            ),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// Slova, kterými se Luna ovládá a potvrzuje, nesmí znamenat nic jiného.
fn is_reserved(text: &str) -> bool {
    let words = normalize(text);
    // Anglické odpovědi na otázku a slovesa mazání a zavírání.
    crate::consent::is_consent(text)
        || crate::consent::is_english_refusal(text)
        || words.iter().all(|w| {
            [
                "ano",
                "ne",
                "jo",
                "ticho",
                "stop",
                "dost",
                "staci",
                "luno",
                "luna",
                "potvrzuji",
                "potvrdit",
                "souhlasim",
                "nesouhlasim",
                "udelej",
                "proved",
                "to",
                "zrus",
                "delete",
                "remove",
                "uninstall",
                "close",
                "quit",
                "kill",
                "it",
            ]
            .contains(&w.as_str())
        })
}

/// Akce tak, jak by ji zapsal místní model podle `model/gramatika.gbnf`.
fn example(actions: &[Action]) -> Option<Value> {
    let name = |akce: &str| json!({ "akce": akce });
    Some(match actions {
        [] => name("claude"),
        [Action::OpenApp(app)] => json!({ "akce": "otevri", "text": app }),
        [Action::CloseApp(app)] => json!({ "akce": "zavri", "text": app }),
        [Action::Volume(Volume::Up)] => name("hlasitost_nahoru"),
        [Action::Volume(Volume::Down)] => name("hlasitost_dolu"),
        [Action::Volume(Volume::Mute)] => name("zvuk_vypnout"),
        [Action::Volume(Volume::Unmute)] => name("zvuk_zapnout"),
        [Action::Volume(Volume::Set(n))] => json!({ "akce": "hlasitost_nastav", "cislo": n }),
        [Action::Media(MediaKey::PlayPause)] => name("prehravani"),
        [Action::Media(MediaKey::Next)] => name("dalsi"),
        [Action::Media(MediaKey::Previous)] => name("predchozi"),
        [Action::SystemStatus] => name("stav_pocitace"),
        [Action::Computer(Topic::Disks)] => name("misto_na_disku"),
        [Action::Computer(Topic::Windows)] => name("otevrena_okna"),
        [Action::Computer(Topic::Hardware)] => name("vybaveni_pocitace"),
        [Action::SpeakNotes] => name("poznamky_precti"),
        [Action::SpeakReminders] => name("pripominky_precti"),
        [Action::TimerStatus] => name("casovac_stav"),
        [Action::CancelTimers] => name("casovac_zrus"),
        _ => return None,
    })
}

/// Odkazuje věta na něco, co zaznělo předtím? Bez toho by nedávala smysl.
pub fn refers_back(text: &str) -> bool {
    normalize(text).iter().any(|w| {
        [
            "ho", "ji", "jej", "jim", "to", "toho", "tomu", "tim", "tam", "tu", "ten", "ta",
            "tohle", "tuhle", "tenhle", "tamto", "znovu", "opet", "jeste", "taki", "zase",
            "stejne", "druhi", "druhou", "dalsi", "vic",
        ]
        .contains(&w.as_str())
    })
}

/// „Když řeknu pracovní režim, otevři Outlook a ztlum zvuk“ → fráze a povely.
/// Druhá část může být i „myslím tím Discord“, viz [`meaning`].
pub fn lesson(text: &str) -> Option<(String, String)> {
    crate::mixed::either(text, read_lesson)
}

fn read_lesson(text: &str) -> Option<(String, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    let start = plain
        .iter()
        .take(5)
        .position(|w| ["reknu", "zavelim", "rikam"].contains(&w.as_str()))?;
    if !plain[..start]
        .iter()
        .any(|w| ["kdiz", "az", "jakmile", "kdikoli", "pokazde"].contains(&w.as_str()))
    {
        return None;
    }
    let rest = &words[start + 1..];
    // Přepis řeči čárky většinou píše. Když ne, začíná druhá část slovesem nebo „tak“.
    let split = rest
        .iter()
        .position(|w| w.ends_with([',', ':', '“', '"']))
        .map(|i| i + 1)
        .or_else(|| {
            (1..rest.len()).find(|&i| {
                let w = &plain[start + 1 + i];
                ["tak", "mislim", "znamena"].contains(&w.as_str()) || guard::is_command(rest[i])
            })
        })?;
    let clean = |words: &[&str]| {
        let text = words.join(" ");
        text.trim_matches(|c: char| !c.is_alphanumeric())
            .to_string()
    };
    let what = rest[split..]
        .iter()
        .position(|w| !["tak", "pak", "potom"].contains(&normalize(w).concat().as_str()))?;
    let (phrase, orders) = (clean(&rest[..split]), clean(&rest[split + what..]));
    (!phrase.is_empty() && !orders.is_empty()).then_some((phrase, orders))
}

/// „myslím tím Discord“, „znamená to Discord“ → „Discord“
pub fn meaning(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    if !["mislim", "znamena", "chci"].contains(&plain.first()?.as_str()) {
        return None;
    }
    let skip = plain.iter().take_while(|w| {
        [
            "mislim", "znamena", "tim", "to", "tu", "aplikaci", "program",
        ]
        .contains(&w.as_str())
    });
    let rest = words[skip.count()..].join(" ");
    let rest = rest.trim_matches(|c: char| !c.is_alphanumeric());
    (!rest.is_empty()).then(|| rest.to_string())
}

/// „Otevři Outlook a Teams, ztlum zvuk“ → jednotlivé povely, každý se slovesem.
pub fn orders(text: &str) -> Vec<String> {
    let mut parts: Vec<Vec<&str>> = vec![Vec::new()];
    for word in text.split_whitespace() {
        let joint = ["a", "pak", "potom", "nakonec"].contains(&normalize(word).concat().as_str());
        if !joint {
            parts
                .last_mut()
                .unwrap()
                .push(word.trim_end_matches([',', '.', ';']));
        }
        if joint || word.ends_with([',', '.', ';']) {
            parts.push(Vec::new());
        }
    }
    let mut verb = "";
    let mut orders = Vec::new();
    for part in parts.into_iter().filter(|p| !p.is_empty()) {
        match part.iter().find(|w| guard::is_command(w)) {
            Some(found) => {
                verb = found;
                orders.push(part.join(" "));
            }
            None => orders.push(format!("{verb} {}", part.join(" ")).trim().to_string()),
        }
    }
    orders
}

/// „Ne, myslel jsem Discord“, „chtěl jsem otevřít Word“ → co mělo být místo toho.
pub fn correction(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    let verb = plain
        .iter()
        .take(4)
        .position(|w| ["mislel", "mislela", "chtel", "chtela"].contains(&w.as_str()))?;
    // „Chtěl jsem se zeptat“ a „chtěl bych“ nic neopravuje.
    let opening = plain[..verb]
        .iter()
        .all(|w| ["ne", "tim", "to", "jsem", "ale", "luno", "spatne"].contains(&w.as_str()));
    let past = plain[..words.len().min(verb + 3)]
        .iter()
        .any(|w| w == "jsem");
    let refused = plain[..verb]
        .iter()
        .any(|w| ["ne", "spatne", "tim"].contains(&w.as_str()));
    if !opening || !past || !(refused || plain[verb].starts_with("mislel")) {
        return None;
    }
    let rest = verb
        + 1
        + plain[verb + 1..]
            .iter()
            .take_while(|w| ["jsem", "tim", "abis", "at", "to", "aplikaci"].contains(&w.as_str()))
            .count();
    let rest = words[rest..].join(" ");
    (!rest.is_empty()).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_answers_are_never_taught() {
        for text in [
            "yes",
            "go ahead",
            "I agree",
            "no thanks",
            "never mind",
            "delete it",
        ] {
            assert!(is_reserved(text), "{text}");
        }
        assert!(!is_reserved("close Spotify"));
    }
    use crate::settings::Store;

    fn learned() -> (Db, Learned) {
        let db = Db::in_memory(Store::in_memory());
        (db.clone(), Learned::open(db).unwrap())
    }

    fn open(app: &str) -> Vec<Action> {
        vec![Action::OpenApp(app.into())]
    }

    #[test]
    fn repeatable_sentences_are_learned_and_can_be_forgotten() {
        let (db, l) = learned();
        assert!(l.learn("Nahoď mi komunikátor.", open("Discord")).unwrap());
        // Odkaz na předchozí větu ani jednorázová akce se nenaučí.
        assert!(!l.learn("Nahoď ho.", open("Discord")).unwrap());
        let timer = Action::Timer {
            seconds: 60,
            label: String::new(),
        };
        assert!(!l.learn("Odpočítej mi čaj.", vec![timer]).unwrap());

        let l = Learned::open(db.clone()).unwrap();
        let known = l.find("Luno, nahoď mi prosím komunikátor");
        assert_eq!(known, Some(Known::Do(open("Discord"))));
        assert_eq!(l.find("nahoď prohlížeč"), None);
        // Podobná věta poslouží jako příklad.
        let similar = l.similar("tak mi nahoď ten komunikátor");
        assert_eq!(similar[0].1, r#"{"akce":"otevri","text":"Discord"}"#);
        assert!(l.similar("jak bude zítra venku").is_empty());
        assert!(l.forget_last().unwrap());
        assert!(!l.forget_last().unwrap());
        assert_eq!(Learned::open(db).unwrap().find("nahoď komunikátor"), None);
    }

    #[test]
    fn user_teaches_commands_and_nicknames() {
        let (db, l) = learned();
        assert!(l.teach("dobrou noc", open("Spotify")).unwrap());
        // Claude vlastní povel nepřepíše a souhlas nejde předefinovat.
        assert!(!l.learn("dobrou noc", open("Word")).unwrap());
        assert!(!l.teach("ano", open("Word")).unwrap());
        assert_eq!(l.own("Dobrou noc."), Some(open("Spotify")));
        l.nickname("kompík", "Discord").unwrap();
        let l = Learned::open(db).unwrap();
        assert_eq!(l.real_name("Kompíka").as_deref(), Some("Discord"));
        let said = l.overview().join(" ");
        assert!(
            said.contains("dobrou noc") && said.contains("Discord"),
            "{said}"
        );
        assert!(l.doubt("kdo postavil Karlštejn").unwrap());
        assert_eq!(l.find("Kdo postavil Karlštejn?"), Some(Known::AskClaude));
        l.clear().unwrap();
        assert!(l.overview().is_empty() && l.real_name("kompík").is_none());
    }

    #[test]
    fn misheard_names_stay_with_their_kind() {
        let (db, l) = learned();
        l.heard_as(Kind::Task, "prochovi", "Zavolat Hrochovi")
            .unwrap();
        l.heard_as(Kind::App, "slek", "Slack").unwrap();
        let l = Learned::open(db.clone()).unwrap();
        assert_eq!(
            l.name_for(Kind::Task, "Prochovi").as_deref(),
            Some("Zavolat Hrochovi")
        );
        assert_eq!(l.name_for(Kind::Habit, "prochovi"), None);
        assert!(l.slips().is_empty());
        assert_eq!(l.real_name("slek").as_deref(), Some("Slack"));
        assert_eq!(l.name_for(Kind::App, "slek").as_deref(), Some("Slack"));
        let said = l.overview().join(" ");
        assert!(
            said.contains("Přeslechnutá jména") && said.contains("Zavolat Hrochovi"),
            "{said}"
        );

        // Platí poslední oprava a jiný druh nechá být.
        l.heard_as(Kind::Habit, "prochovi", "Procházka").unwrap();
        l.heard_as(Kind::Task, "Prochovi", "Napsat Hrochovi")
            .unwrap();
        assert_eq!(
            l.name_for(Kind::Task, "prochovi").as_deref(),
            Some("Napsat Hrochovi")
        );
        assert_eq!(
            l.name_for(Kind::Habit, "prochovi").as_deref(),
            Some("Procházka")
        );

        db.store().set_anonymous(true);
        l.heard_as(Kind::Task, "ucetny", "Zavolat účetní").unwrap();
        l.heard_as(Kind::App, "diskort", "Discord").unwrap();
        assert_eq!(l.name_for(Kind::Task, "ucetny"), None);
        assert_eq!(l.real_name("diskort"), None);
        db.store().set_anonymous(false);

        l.clear().unwrap();
        assert_eq!(l.name_for(Kind::Task, "prochovi"), None);
        assert!(l.overview().is_empty());
        let l = Learned::open(db).unwrap();
        assert_eq!(l.name_for(Kind::Task, "prochovi"), None);
    }

    #[test]
    fn old_misheard_names_make_room() {
        let (_, l) = learned();
        for i in 0..=MAX_SLIPS {
            l.heard_as(Kind::Task, &format!("slovo {i}"), "Úkol")
                .unwrap();
        }
        assert_eq!(l.name_for(Kind::Task, "slovo 0"), None);
        assert!(l.name_for(Kind::Task, "slovo 1").is_some());
    }

    #[test]
    fn unknown_kind_is_skipped() {
        let (db, _) = learned();
        let saved = [
            json!({ "druh": "Hologram", "slyseno": "neco", "jmeno": "Něco" }),
            json!({ "druh": "Task", "slyseno": "prochovi", "jmeno": "Zavolat Hrochovi" }),
        ];
        db.save("preslechy_jmen", &saved).unwrap();
        let l = Learned::open(db).unwrap();
        assert_eq!(
            l.name_for(Kind::Task, "prochovi").as_deref(),
            Some("Zavolat Hrochovi")
        );
    }

    #[test]
    fn lessons_are_understood() {
        for (text, phrase, orders) in [
            (
                "Když řeknu pracovní režim, otevři Outlook a Teams a ztlum zvuk.",
                "pracovní režim",
                &["otevři Outlook", "otevři Teams", "ztlum zvuk"][..],
            ),
            (
                "Luno, až řeknu „jdu spát“, tak vypni počítač",
                "jdu spát",
                &["vypni počítač"],
            ),
            (
                "když řeknu kafe otevři Spotify",
                "kafe",
                &["otevři Spotify"],
            ),
        ] {
            let (heard, rest) = lesson(text).unwrap();
            assert_eq!(heard, phrase);
            assert_eq!(super::orders(&rest), orders);
        }
        let (phrase, rest) = lesson("když řeknu kompík, myslím tím Discord").unwrap();
        assert_eq!(
            (phrase.as_str(), meaning(&rest).as_deref()),
            ("kompík", Some("Discord"))
        );
        let (phrase, rest) = lesson("When I say browser, I mean Chrome").unwrap();
        assert_eq!(
            (phrase.as_str(), meaning(&rest).as_deref()),
            ("browser", Some("Chrome"))
        );
        for text in [
            "když prší, otevři Spotify",
            "řeknu ti to zítra",
            "otevři Word",
        ] {
            assert_eq!(lesson(text), None, "{text}");
        }
    }

    #[test]
    fn corrections_are_understood() {
        for (text, meant) in [
            ("Ne, myslel jsem Discord.", "Discord."),
            ("Ne, chtěl jsem otevřít Word", "otevřít Word"),
            ("Tím jsem myslel, abys ztlumil zvuk", "ztlumil zvuk"),
        ] {
            assert_eq!(correction(text).as_deref(), Some(meant));
        }
        for text in [
            "Chtěl bych kávu.",
            "Chtěl jsem se zeptat na počasí.",
            "Ne.",
            "Myslím, že ne.",
        ] {
            assert_eq!(correction(text), None, "{text}");
        }
    }
}
