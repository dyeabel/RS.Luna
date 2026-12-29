//! Souhlas uživatele: jakými slovy ho dává, co si z něj Luna pamatuje a jak se odvolá.
//!
//! Obyčejné „souhlasím“ platí i pro příště, ale jen na přesně totéž: stejnou aplikaci,
//! stejný příkaz. Celý druh akcí povolí až „souhlasím a už se neptej“ a jen do konce
//! rozhovoru. Co nejde vrátit (vypnutí, odinstalace, platba, mazání paměti), se nepamatuje
//! vůbec. Všechno je jen v paměti programu, vypnutím Luny povolení zmizí.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::{
    agenda, habits,
    matcher::{is_negated, normalize},
    projects,
    reply::{self, Lang, Text},
    say,
    screen::{address, short},
    shell,
    terminal::Place,
    tools::{Action, Tabs, Volume},
    tracking,
};

/// Po takové době bez jediné věty rozhovor skončil, stejně jako u Clauda.
const TALK: Duration = Duration::from_secs(30 * 60);

/// Slova, která souhlas prodlužují: „…a už se neptej“, „…pro celý rozhovor“.
const LASTING: &[&str] = &[
    "a", "i", "uz", "priste", "se", "me", "mne", "na", "to", "tohle", "neptej", "neptat",
    "nemusis", "ptat", "vzdi", "vzdicki", "celi", "rozhovor", "pro", "natrvalo", "porad", "znovu",
    "dal",
];

/// Anglická slova souhlasu a jejich české protějšky. Pořadí: delší obraty napřed.
const ENGLISH: &[(&str, &str)] = &[
    ("don t ask me again", "neptej"),
    ("don t ask again", "neptej"),
    ("dont ask me again", "neptej"),
    ("dont ask again", "neptej"),
    ("go ahead", "ano"),
    ("i agree", "souhlasim"),
    ("i confirm", "souhlasim"),
    // „Do it“ samo souhlas není, smí stát jen vedle něj.
    ("do it", "to"),
    // „yes“ a „always“ po [`normalize`], která z y dělá i a z w v
    ("ies", "ano"),
    ("sure", "ano"),
    ("please", "prosim"),
    ("alvais", "vzdi"),
    ("and", "a"),
];

/// Slova věty jako z [`normalize`], anglický souhlas převedený na český.
pub fn words(text: &str) -> Vec<String> {
    let plain = normalize(text);
    let mut out = Vec::new();
    let mut rest = &plain[..];
    while let Some(first) = rest.first() {
        let found = ENGLISH.iter().find(|(english, _)| {
            let mut words = rest.iter();
            english
                .split(' ')
                .all(|e| words.next().is_some_and(|w| w == e))
        });
        match found {
            Some((english, czech)) => {
                out.push(czech.to_string());
                rest = &rest[english.split(' ').count()..];
            }
            None => {
                out.push(first.clone());
                rest = &rest[1..];
            }
        }
    }
    out
}

/// Říká věta, že se Luna na tohle nemá znovu ptát?
pub fn is_lasting(text: &str) -> bool {
    let words = words(text);
    let has = |w: &str| words.iter().any(|x| x == w);
    ["neptej", "neptat", "vzdi", "vzdicki", "natrvalo", "porad"]
        .iter()
        .any(|w| has(w))
        || has("nemusis") && has("ptat")
        || has("celi") && has("rozhovor")
}

/// Jen dodatek k souhlasu, který už zazněl: „a příště už se neptej“.
pub fn is_afterthought(text: &str) -> bool {
    let words = words(text);
    is_lasting(text)
        && words.iter().all(|w| {
            LASTING.contains(&w.as_str()) || ["luno", "luna", "prosim"].contains(&w.as_str())
        })
}

/// „Souhlasím“ i s koncovkou, kterou přepis spolkne. „Souhlasíte“ říká Luna, ne uživatel.
fn is_agreement(word: &str) -> bool {
    matches!(
        word,
        "souhlas" | "souhlasi" | "souhlasim" | "souhlasime" | "souhlasin"
    )
}

/// Slova, která v běžné řeči nepadnou omylem.
fn is_firm_word(word: &str) -> bool {
    is_agreement(word) || ["potvrz", "potvrd"].iter().any(|p| word.starts_with(p))
}

/// Souhlas s tím, na co se Luna zeptala. Každé slovo věty musí patřit k souhlasu,
/// „ano, ale nejdřív…“ jím není.
pub fn is_consent(text: &str) -> bool {
    let lasting = is_lasting(text);
    let agrees = |w: &str| {
        w == "ano" || is_firm_word(w) || ["udelej", "proved"].iter().any(|p| w.starts_with(p))
    };
    let polite = [
        "luno",
        "luna",
        "jo",
        "jasne",
        "prosim",
        "to",
        "tak",
        "muzes",
        "samozrejme",
        "s",
        "tim",
    ];
    let words = words(text);
    words.iter().any(|w| agrees(w))
        && words.iter().all(|w| {
            agrees(w) || polite.contains(&w.as_str()) || lasting && LASTING.contains(&w.as_str())
        })
}

/// Odmítnutí odpovědi na otázku.
pub fn is_refusal(text: &str) -> bool {
    is_negated(text) || is_english_refusal(text)
}

/// Celá odpověď je anglické odmítnutí. Uvnitř věty „no“ nic neznamená, česky je to vata.
pub fn is_english_refusal(text: &str) -> bool {
    let mut words = normalize(text);
    words.retain(|w| !["luno", "luna", "prosim", "please"].contains(&w.as_str()));
    [
        "no",
        "no thanks",
        "nope",
        "cancel",
        "never mind",
        "don t do it",
        "dont do it",
        "i don t agree",
        "i dont agree",
    ]
    .contains(&words.join(" ").as_str())
}

/// Souhlas, který v řeči nepadne omylem.
pub fn is_firm_consent(text: &str) -> bool {
    self::words(text)
        .iter()
        .any(|w| is_firm_word(w) || ["udelej", "proved"].iter().any(|p| w.starts_with(p)))
}

/// Odpověď na otázku, kterou Luna ještě nedořekla. `None`, když to odpověď být nesmí.
///
/// Mikrofon v tu chvíli slyší i ji. Platí proto jen slovo, které sama v posledních vteřinách
/// neřekla, a krátké „ano“ vůbec ne. Odmítnout jde vždycky.
pub fn cut_in(text: &str, said: &str) -> Option<String> {
    let said = normalize(said);
    // Na začátku bývá ještě slovo, které zrovna říkala Luna.
    let words: Vec<&str> = text.split_whitespace().collect();
    let hers = words
        .iter()
        .take(3)
        .take_while(|w| {
            let word = normalize(w);
            !word.is_empty() && !is_refusal(w) && word.iter().all(|w| said.contains(w))
        })
        .count();
    // „I“ je i česká spojka, kterou Luna říká často, ale „I agree“ se trhat nesmí.
    let i = |w: &&str| w.eq_ignore_ascii_case("i");
    let hers = hers - usize::from(hers > 0 && i(&words[hers - 1]));
    let text = words[hers..].join(" ");
    let heard = normalize(&text);
    if is_refusal(&text) {
        let short = heard.len() <= 3 || is_english_refusal(&text);
        return (short && heard.iter().any(|w| !said.contains(w))).then_some(text);
    }
    let firm: Vec<_> = heard
        .iter()
        .filter(|w| is_firm_word(w) || ["agree", "confirm"].contains(&w.as_str()))
        .collect();
    let is_mine = |w: &str| {
        let stems = ["souhlas", "potvr", "agree", "confirm"];
        let stem = stems.into_iter().find(|stem| w.starts_with(stem));
        stem.is_some_and(|stem| !said.iter().any(|w| w.contains(stem)))
    };
    (is_consent(&text) && !firm.is_empty() && firm.iter().all(|w| is_mine(w))).then_some(text)
}

/// Jak dlouho povolení vydrží.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Life {
    /// Do vypnutí Luny.
    Run,
    /// Do konce rozhovoru.
    Talk,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grant {
    /// Podle čeho se pozná, že jde o totéž.
    key: String,
    /// Co Luna smí, v infinitivu. Česky pro záznam, [`Grant::said`] pro odpověď a okno.
    pub what: String,
    english: String,
    life: Life,
}

impl Grant {
    fn run(key: String, what: impl Fn() -> String) -> Option<Self> {
        Self::new(key, what, Life::Run)
    }

    fn talk(key: impl Into<String>, what: impl Fn() -> String) -> Option<Self> {
        Self::new(key.into(), what, Life::Talk)
    }

    /// `what` složí popis v řeči odpovědi, uloží se v obou.
    fn new(key: String, what: impl Fn() -> String, life: Life) -> Option<Self> {
        Some(Self {
            key,
            what: reply::within(Lang::Cs, &what),
            english: reply::within(Lang::En, &what),
            life,
        })
    }

    /// [`Grant::what`] v řeči odpovědi.
    pub fn said(&self) -> &str {
        match reply::current() {
            Lang::Cs => &self.what,
            Lang::En => &self.english,
        }
    }

    /// Do kdy platí, pro okno.
    pub fn until(&self) -> &'static str {
        match self.life {
            Life::Run => reply::Text("do vypnutí Luny", "until Luna is turned off"),
            Life::Talk => reply::Text("do konce rozhovoru", "until the end of the conversation"),
        }
        .now()
    }
}

/// Co všechno může souhlas s jednou otázkou povolit napříště.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    /// Po obyčejném „souhlasím“.
    same: Option<Grant>,
    /// Po „souhlasím a už se neptej“.
    kind: Option<Grant>,
}

impl Scope {
    pub fn can_last(&self) -> bool {
        self.kind.is_some()
    }

    fn kind(key: impl Into<String>, what: impl Fn() -> String) -> Self {
        Self {
            same: None,
            kind: Grant::talk(key, what),
        }
    }

    /// Pohled Clauda do okna programu.
    pub fn seeing(app: &str) -> Self {
        Self {
            same: Grant::talk(format!("see:{app}"), || {
                say!(
                    "ukazovat Claudovi okno {app}",
                    "show Claude the {app} window"
                )
            }),
            kind: None,
        }
    }

    pub fn attachments() -> Self {
        Self::kind("attachments", || {
            say!(
                "ukazovat Claudovi přílohy z telefonu",
                "show Claude the attachments from the phone"
            )
        })
    }

    /// Čtecí nástroj cizího programu. Jen na výslovné přání a do konce rozhovoru.
    pub fn foreign(server: &str, tool: &str) -> Self {
        Self::kind(format!("mcp:{server}:{tool}"), || {
            say!(
                "používat nástroj {tool} z programu {server}",
                "use the {tool} tool of {server}"
            )
        })
    }

    /// Jako [`Scope::foreign`], ale jen pro stejné údaje. Údaje jsou jen v klíči, neříkají se
    /// ani neukazují.
    pub fn foreign_with(server: &str, tool: &str, input: &Value) -> Self {
        Self::kind(format!("mcp:{server}:{tool}:{input}"), || {
            say!(
                "používat nástroj {tool} z programu {server} se stejnými údaji",
                "use the {tool} tool of {server} with the same data"
            )
        })
    }

    /// Klikání a psaní v okně programu. Platby a mazání se pod něj nevejdou.
    pub fn working(app: &str) -> Self {
        Self::kind(format!("work:{app}"), || {
            say!(
                "klikat a psát v okně {app}",
                "click and type in the {app} window"
            )
        })
    }

    /// V prohlížeči platí jen pro otevřený web, vedle může být pošta. Bez adresy se ptá pokaždé.
    pub fn browsing(address: Option<&str>) -> Self {
        address.and_then(host).map_or_else(Self::default, |host| {
            Self::kind(format!("work-web:{host}"), || {
                say!("klikat a psát na webu {host}", "click and type on {host}")
            })
        })
    }

    /// `app`: aplikace, kterou akce opravdu otevře nebo zavře.
    pub fn of(action: &Action, app: Option<&str>, untrusted: bool) -> Self {
        let planning = || {
            Self::kind("planning", || {
                say!(
                    "zapisovat úkoly, připomínky, kalendář a poznámky",
                    "write down tasks, reminders, calendar entries and notes"
                )
            })
        };
        match (action, app) {
            (Action::OpenApp(_), Some(app)) => Self {
                same: Grant::run(format!("open:{app}"), || {
                    say!("otevírat {app}", "open {app}")
                }),
                kind: None,
            },
            (Action::CloseApp(_), Some(app)) => Self {
                same: Grant::run(format!("close:{app}"), || {
                    say!("zavírat {app}", "close {app}")
                }),
                kind: Grant::talk("close", || say!("zavírat aplikace", "close apps")),
            },
            (Action::CloseAnd { reply, .. }, Some(app)) => {
                if *reply == crate::dialog::Reply::Save {
                    Self {
                        same: Grant::run(format!("save:{app}"), || {
                            say!(
                                "zavírat {app} a ukládat změny",
                                "close {app} and save the changes"
                            )
                        }),
                        kind: None,
                    }
                } else {
                    // Pokaždé jde o jinou práci, takže jen na výslovné přání.
                    Self::kind(format!("lose:{app}"), || {
                        say!(
                            "zavírat {app} i s neuloženými změnami",
                            "close {app} even with unsaved changes"
                        )
                    })
                }
            }
            (Action::Command { command, .. }, _) => {
                Self::command(command, "", Text("", ""), untrusted)
            }
            (Action::Volume(Volume::Set(percent)), _) => Self::loud(None, *percent),
            (
                Action::AppVolume {
                    app,
                    change: Volume::Set(percent),
                },
                _,
            ) => Self::loud(Some(app), *percent),
            (Action::ReadClipboard | Action::LookAtClipboard, _) => Self::kind("clipboard", || {
                say!(
                    "posílat Claudovi obsah schránky",
                    "send Claude the clipboard content"
                )
            }),
            (Action::ReadTerminal, _) => Self::kind("read-terminal", || {
                say!(
                    "ukazovat Claudovi obsah terminálu",
                    "show Claude what is in the terminal"
                )
            }),
            (Action::StopTerminal, _) => Self::kind("stop-terminal", || {
                say!(
                    "zastavovat, co běží v terminálu",
                    "stop what is running in the terminal"
                )
            }),
            (Action::Tab(Tabs::Close(_)) | Action::TabForClaude(Tabs::Close(_)), _) => {
                Self::kind("tabs", || say!("zavírat záložky", "close tabs"))
            }
            // Dotaz i adresa odcházejí na internet, jiné znění by mohlo vynést rozhovor.
            (Action::WebSearch(query), _) => Self {
                same: Grant::talk(format!("search:{query}"), || {
                    say!(
                        "hledat na webu: {}",
                        "search the web for: {}",
                        short(query, 80)
                    )
                }),
                kind: None,
            },
            (Action::OpenUrl(url), _) => Self {
                same: Grant::talk(format!("web:{url}"), || {
                    say!(
                        "otevírat stránku {}",
                        "open the page {}",
                        short(&address(url), 80)
                    )
                }),
                kind: None,
            },
            (Action::OpenFile(name), _) => Self {
                same: Grant::talk(format!("file:{name}"), || {
                    say!("otevírat soubor {name}", "open the file {name}")
                }),
                kind: None,
            },
            (
                Action::Weather {
                    city: Some(city), ..
                },
                _,
            ) => Self {
                same: Grant::talk(format!("weather:{city}"), || {
                    say!(
                        "zjišťovat počasí pro {}",
                        "check the weather for {}",
                        short(city, 80)
                    )
                }),
                kind: None,
            },
            (
                Action::Remind { .. }
                | Action::CancelReminder(_)
                | Action::AddTask(_)
                | Action::TaskDone(_)
                | Action::EditTask { .. }
                | Action::Habit(habits::Ask::New(_) | habits::Ask::Mark(_))
                | Action::MoveReminder { .. }
                | Action::Calendar(
                    agenda::Ask::Add(_) | agenda::Ask::Move(..) | agenda::Ask::Shift(..),
                )
                | Action::Project(projects::Ask::New(_))
                | Action::Time(tracking::Ask::Start(_) | tracking::Ask::Stop)
                | Action::Note(_),
                _,
            ) => planning(),
            _ => Self::default(),
        }
    }

    /// `app`: jen v téhle aplikaci, jinak v celém počítači.
    fn loud(app: Option<&str>, percent: u8) -> Self {
        let of = app.map(|app| format!(" {app}")).unwrap_or_default();
        Self {
            same: Grant::run(format!("loud{of}:{percent}"), || {
                say!(
                    "nastavit hlasitost{} {percent} %",
                    "set the volume{} to {percent} %",
                    app.map(|app| say!(" {app}", " of {app}"))
                        .unwrap_or_default()
                )
            }),
            kind: Grant::talk("loud", || {
                say!("nastavovat i vysokou hlasitost", "set even a high volume")
            }),
        }
    }

    /// Příkaz v terminálu. V okně uživatele může být přihlášení na jiný počítač, a to i jen
    /// v jedné ze záložek, které mají společné číslo okna. Platí tam proto jen přesné znění.
    pub fn terminal(command: &str, place: Place, untrusted: bool) -> Self {
        match place {
            Place::Front(window) => Self::command(
                command,
                &format!("front{window}:"),
                Text(
                    " v terminálu, který máte vepředu",
                    " in the terminal you have in front",
                ),
                true,
            ),
            Place::Own(_) | Place::New => Self::command(
                command,
                "own:",
                Text(" v terminálu", " in the terminal"),
                untrusted,
            ),
        }
    }

    /// `exact`: povolit jde jen přesně tenhle příkaz, ne jemu podobné.
    fn command(command: &str, place: &str, there: Text, exact: bool) -> Self {
        // Zformátovat disk nebo spustit cokoli z internetu se bez otázky nesmí nikdy.
        if shell::is_fatal(command) {
            return Self::default();
        }
        let this = || {
            Grant::run(format!("{place}command:{command}"), || {
                say!(
                    "spouštět{there} příkaz {command}",
                    "run the command {command}{there}",
                    there = there.now(),
                    command = short(command, 80)
                )
            })
        };
        // Do rozhovoru mohl příkaz podstrčit cizí text, platí tedy jen přesné znění.
        if exact {
            return Self {
                same: this(),
                kind: None,
            };
        }
        Self {
            same: if shell::only_looks(command) {
                Grant::run(format!("{place}looking"), || {
                    say!(
                        "spouštět{} příkazy, které jen zjišťují stav",
                        "run commands that only check the state{}",
                        there.now()
                    )
                })
            } else {
                this()
            },
            kind: Grant::talk(format!("{place}commands"), || {
                say!(
                    "spouštět{} příkazy, i když něco mění",
                    "run commands{}, even ones that change things",
                    there.now()
                )
            }),
        }
    }
}

/// Server z adresního řádku, který „https://“ často vynechá. Co je před „@“, je jen přihlášení.
/// `None`, když tam žádný web není: vnitřní stránka prohlížeče nebo rozepsané hledání.
fn host(address: &str) -> Option<String> {
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))
        .unwrap_or(address);
    let place = rest.split(['/', '\\', '?', '#']).next()?;
    let host = place.rsplit('@').next()?.to_lowercase();
    let is_web = host.contains('.') && !host.contains(char::is_whitespace);
    is_web.then_some(host)
}

#[derive(Default)]
struct Inner {
    all: Vec<Grant>,
    /// Kdy uživatel naposledy něco řekl.
    heard: Option<Instant>,
}

impl Inner {
    fn forget_old(&mut self) {
        if self.heard.is_some_and(|at| at.elapsed() > TALK) {
            self.all.retain(|g| g.life == Life::Run);
        }
    }
}

/// Platná povolení. Jen v paměti, do databáze ani do záloh se nedostanou.
#[derive(Default)]
pub struct Grants {
    inner: Mutex<Inner>,
    /// Poslední větu řekl někdo jiný než uživatel, povolení mu tedy nepatří.
    stranger: AtomicBool,
}

impl Grants {
    /// Uživatel něco řekl, rozhovor tedy trvá.
    pub fn heard(&self, stranger: bool) {
        let mut inner = self.inner.lock().unwrap();
        inner.forget_old();
        inner.heard = Some(Instant::now());
        self.stranger.store(stranger, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub fn cover(&self, scope: &Scope) -> bool {
        self.covering(scope).is_some()
    }

    /// Kterým povolením se tohle obejde bez otázky.
    pub fn covering(&self, scope: &Scope) -> Option<String> {
        if self.stranger.load(Ordering::Relaxed) {
            return None;
        }
        let mut inner = self.inner.lock().unwrap();
        inner.forget_old();
        [&scope.same, &scope.kind]
            .into_iter()
            .flatten()
            .find(|g| inner.all.iter().any(|known| known.key == g.key))
            .map(|g| g.what.clone())
    }

    /// Zapamatuje si souhlas a vrátí, co od teď smí.
    pub fn allow(&self, scopes: &[Scope], lasting: bool) -> Vec<String> {
        let mut inner = self.inner.lock().unwrap();
        let mut new = Vec::new();
        for scope in scopes {
            let grant = match &scope.kind {
                Some(kind) if lasting => Some(kind),
                _ => scope.same.as_ref(),
            };
            if let Some(grant) = grant {
                inner.all.retain(|g| g.key != grant.key);
                inner.all.push(grant.clone());
                new.push(grant.said().to_string());
            }
        }
        new
    }

    pub fn all(&self) -> Vec<Grant> {
        let mut inner = self.inner.lock().unwrap();
        inner.forget_old();
        inner.all.clone()
    }

    pub fn revoke(&self, grant: &Grant) {
        self.inner.lock().unwrap().all.retain(|g| g != grant);
    }

    pub fn revoke_all(&self) {
        self.inner.lock().unwrap().all.clear();
    }

    /// Rozhovor skončil.
    pub fn end_talk(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.all.retain(|g| g.life == Life::Run);
    }

    /// Splní větu o povoleních a vrátí odpověď.
    pub fn answer(&self, wish: &Wish) -> String {
        let all = self.all();
        let list = |all: &[Grant]| {
            let names: Vec<_> = all.iter().map(Grant::said).collect();
            names.join("; ")
        };
        match wish {
            Wish::Ask if all.is_empty() => say!(
                "Žádné povolení teď nemám, na citlivější věci se zeptám.",
                "I have no permission right now, I will ask about sensitive things."
            ),
            Wish::Ask => say!(
                "Bez ptaní teď smím: {}.",
                "Without asking, I may now: {}.",
                list(&all)
            ),
            Wish::Revoke(_) if all.is_empty() => say!(
                "Žádné povolení nemám, na citlivější věci se ptám.",
                "I have no permission, I ask about sensitive things."
            ),
            Wish::Revoke(about) => {
                let of: Vec<Grant> = all.iter().filter(|g| is_about(g, about)).cloned().collect();
                if about.is_empty() || of.is_empty() || of.len() == all.len() {
                    // Nejasné odvolání zruší radši víc, stojí to nejvýš jednu otázku navíc.
                    self.revoke_all();
                    return say!(
                        "Všechna povolení jsou zrušená, zase se budu ptát.",
                        "All permissions are revoked, I will ask again."
                    );
                }
                of.iter().for_each(|g| self.revoke(g));
                say!(
                    "Dobře, znovu se budu ptát, než budu: {}.",
                    "All right, I will ask again before I: {}.",
                    list(&of)
                )
            }
        }
    }
}

/// Mluví se o tomhle povolení? Stačí jedno společné slovo, koncovky se liší.
fn is_about(grant: &Grant, about: &[String]) -> bool {
    let known = normalize(&grant.what);
    let same = |a: &str, b: &str| {
        let common = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
        common >= 4 && common + 3 >= a.chars().count().max(b.chars().count()) || a == b
    };
    about.iter().any(|w| known.iter().any(|k| same(w, k)))
}

/// Věta o povoleních samotných.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    /// „Co máš povolené?“
    Ask,
    /// „Zruš povolení“, „už nesmíš zavírat Discord“. Slova, kterých se to týká.
    Revoke(Vec<String>),
}

/// Pozná větu o povoleních. Udělit se tudy nedají, k tomu je jen souhlas s otázkou.
pub fn wish(text: &str) -> Option<Wish> {
    let words: Vec<String> = normalize(text);
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let starts = |w: &str, list: &[&str]| list.iter().any(|p| w.starts_with(p));
    const NAMES: &[&str] = &["povolen", "opravnen", "svolen"];
    let named = words.iter().any(|w| starts(w, NAMES));
    // „Přidej úkol zařídit povolení“ mluví o jiném povolení.
    let foreign = words.iter().any(|w| {
        starts(
            w,
            &[
                "stavebn", "ukol", "pripom", "pozn", "napis", "zapis", "najd", "hledej", "kalend",
                "mail", "soubor", "dokument", "zapamat", "pamatuj",
            ],
        )
    });
    if foreign || words.len() > 12 {
        return None;
    }
    const FILL: &[&str] = &[
        "luno",
        "luna",
        "uz",
        "ti",
        "te",
        "mi",
        "to",
        "ten",
        "ta",
        "tu",
        "k",
        "ke",
        "na",
        "pro",
        "v",
        "ve",
        "s",
        "se",
        "si",
        "a",
        "i",
        "prosim",
        "nemas",
        "mas",
        "nesmis",
        "zrus",
        "odeber",
        "odebiram",
        "odvolej",
        "odvolavam",
        "rusim",
        "zapomen",
        "zase",
        "znovu",
        "priste",
        "ptej",
        "vsechna",
        "vsechno",
        "vsechni",
        "me",
        "mne",
        "od",
        "ted",
        "smaz",
        "tohle",
        "moje",
        "dal",
        "bez",
        "neplati",
        "konec",
        "zakazuji",
        "zakazuju",
        "delat",
        "opet",
        "zeptej",
        "vzdi",
        "vzdicki",
        "pokazde",
    ];
    let about = || {
        let about = words
            .iter()
            .filter(|w| !FILL.contains(&w.as_str()) && !starts(w, NAMES));
        about.cloned().collect::<Vec<_>>()
    };
    let revokes = has(&[
        "zrus",
        "odeber",
        "odebiram",
        "odvolej",
        "odvolavam",
        "rusim",
        "zapomen",
        "nemas",
        "smaz",
        "neplati",
        "konec",
    ]);
    if named && revokes {
        return Some(Wish::Revoke(about()));
    }
    if named && has(&["co", "jaka", "jake", "ktera", "mas", "na"]) && has(&["mas", "plati", "smis"])
    {
        return Some(Wish::Ask);
    }
    // „Zase se ptej“, „příště se zeptej“
    let again = has(&[
        "zase", "znovu", "opet", "priste", "vzdi", "vzdicki", "pokazde",
    ]) && has(&["se"])
        && has(&["ptej", "zeptej"]);
    let short = about();
    if again && short.len() <= 3 && !words.iter().any(|w| w.starts_with("claud")) {
        return Some(Wish::Revoke(short));
    }
    // „Už nesmíš zavírat Discord“
    (has(&["uz"]) && has(&["nesmis"])).then_some(Wish::Revoke(short))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(text: &str) -> Action {
        Action::Command {
            command: text.into(),
            purpose: "Zkouška.".into(),
        }
    }

    fn scope(action: &Action) -> Scope {
        Scope::of(action, Some("Discord"), false)
    }

    #[test]
    fn agreement_has_clear_words() {
        for text in [
            "Souhlasím.",
            "Ano, souhlasím.",
            "Souhlasím s tím.",
            "Luno, souhlasím, udělej to.",
            "Souhlasí.",
            "Potvrzuji.",
        ] {
            assert!(is_consent(text) && is_firm_consent(text), "{text}");
            assert!(!is_lasting(text), "{text}");
        }
        for text in [
            "Souhlasím a už se neptej.",
            "Ano, a příště už se mě na to neptej.",
            "Potvrzuji pro celý rozhovor.",
            "Souhlasím, vždycky.",
            "Ano, už se nemusíš ptát.",
        ] {
            assert!(is_consent(text) && is_lasting(text), "{text}");
        }
        for text in [
            "Nesouhlasím.",
            "Nesouhlasím, už se neptej.",
            "Souhlasíte?",
            "Souhlasím, ale až zítra.",
            "Už se neptej.",
            "On s tím souhlasil.",
        ] {
            assert!(!is_consent(text), "{text}");
        }
        assert!(is_negated("Nesouhlasím."));
        assert!(is_afterthought("A příště už se neptej."));
        assert!(!is_afterthought("Neptej se Clauda.") && !is_afterthought("To je vše."));
    }

    #[test]
    fn own_voice_never_agrees() {
        let warning = "Pozor, vypnu počítač. Neuloženou práci si nejdřív uložte. Mám pokračovat?";
        for text in ["Souhlasím.", "Potvrzuji.", "Ne.", "Nesouhlasím."] {
            assert_eq!(cut_in(text, warning).as_deref(), Some(text));
        }
        // Krátké „ano“ by se dalo zaslechnout v čemkoli.
        for text in [
            "Ano.",
            "Udělej to.",
            "Vypnu počítač.",
            "Pokračovat.",
            "Souhlasím, ale až zítra.",
        ] {
            assert_eq!(cut_in(text, warning), None, "{text}");
        }
        // Do přepisu se dostane i konec toho, co říkala Luna, než zmlkla.
        for text in ["počítač, souhlasím.", "Nejdřív uložte souhlasím."] {
            assert_eq!(cut_in(text, warning).as_deref(), Some("souhlasím."));
        }
        // Co právě řekla Luna sama, i jen podobně, neplatí.
        for said in [
            "Řekněte prosím: Souhlasím, Luno.",
            "Uložím větu, že nesouhlasíte.",
        ] {
            assert_eq!(cut_in("Souhlasím.", said), None);
        }
        assert_eq!(cut_in("Potvrzuji.", "Odešlu potvrzení. Můžu?"), None);
        assert_eq!(cut_in("Ne.", "Ne všechno jde vrátit."), None);
        assert!(cut_in("Souhlasím.", "Odešlu potvrzení. Můžu?").is_some());
    }

    #[test]
    fn english_yes_counts_like_ano() {
        for text in ["Yes.", "Sure.", "Go ahead.", "Yes, please.", "Yes, do it."] {
            assert!(is_consent(text) && !is_firm_consent(text), "{text}");
        }
        for text in ["I agree.", "I confirm.", "Yes, I agree."] {
            assert!(is_consent(text) && is_firm_consent(text), "{text}");
        }
        let lasting = "I agree and don't ask again.";
        assert!(is_consent(lasting) && is_lasting(lasting));
        assert!(is_consent("Yes, always.") && is_lasting("Yes, always."));
        assert!(is_afterthought("And don't ask me again."));
        for text in [
            "Yes, but tomorrow.",
            "I don't agree.",
            "Are you sure?",
            "Okay.",
            "Yeah.",
            "Do it.",
            "Go.",
            "Yes or no?",
        ] {
            assert!(!is_consent(text), "{text}");
        }
    }

    #[test]
    fn english_no_refuses() {
        for text in [
            "No.",
            "No, thanks.",
            "Nope.",
            "Cancel.",
            "Never mind.",
            "Don't do it.",
            "I don't agree.",
        ] {
            assert!(is_refusal(text), "{text}");
        }
        for text in [
            "No problem, open Word",
            "Cancel the timer",
            "yes and don't ask again",
        ] {
            assert!(!is_refusal(text), "{text}");
        }
    }

    #[test]
    fn own_english_voice_never_agrees() {
        let warning = "Pozor, vypnu počítač a ukončím i hry. Mám pokračovat?";
        assert_eq!(cut_in("Yes.", warning), None);
        for text in ["I agree.", "I confirm."] {
            assert_eq!(cut_in(text, warning).as_deref(), Some(text));
        }
        for text in ["No.", "I don't agree."] {
            assert_eq!(cut_in(text, warning).as_deref(), Some(text));
        }
        assert_eq!(cut_in("I agree.", "Say I agree to continue."), None);
    }

    #[test]
    fn plain_consent_covers_just_the_same_thing() {
        let grants = Grants::default();
        let close = scope(&Action::CloseApp("discord".into()));
        let other = Scope::of(&Action::CloseApp("word".into()), Some("Word"), false);
        assert!(!grants.cover(&close));
        assert_eq!(
            grants.allow(std::slice::from_ref(&close), false),
            ["zavírat Discord"]
        );
        assert!(grants.cover(&close) && !grants.cover(&other));
        // Nový rozhovor obyčejné povolení nezruší, druhové ano.
        grants.allow(std::slice::from_ref(&other), true);
        let third = Scope::of(&Action::CloseApp("x".into()), Some("X"), false);
        assert!(grants.cover(&third));
        grants.end_talk();
        assert!(!grants.cover(&third) && !grants.cover(&other) && grants.cover(&close));
        // Cizí hlas povolení nevyužije.
        grants.heard(true);
        assert!(!grants.cover(&close));
        grants.heard(false);
        assert!(grants.cover(&close));
        grants.revoke_all();
        assert!(!grants.cover(&close));
    }

    #[test]
    fn talk_ends_with_silence() {
        let grants = Grants::default();
        let search = scope(&Action::WebSearch("počasí".into()));
        grants.allow(std::slice::from_ref(&search), false);
        assert!(grants.cover(&search));
        let old = Instant::now().checked_sub(TALK + Duration::from_secs(1));
        grants.inner.lock().unwrap().heard = old;
        assert!(!grants.cover(&search));
    }

    #[test]
    fn commands_are_remembered_by_what_they_can_do() {
        let grants = Grants::default();
        let covers = |c: &str| grants.cover(&scope(&command(c)));
        grants.allow(&[scope(&command("Get-Process"))], false);
        assert!(covers("Get-Service") && !covers("npm install") && !covers("Remove-Item x"));
        grants.allow(&[scope(&command("Remove-Item x"))], false);
        assert!(covers("Remove-Item x") && !covers("Remove-Item y"));
        grants.allow(&[scope(&command("Remove-Item x"))], true);
        assert!(covers("Remove-Item y") && covers("npm install"));
        // Tohle nepovolí nic, ani s „už se neptej“.
        let fatal = scope(&command("Format-Volume D"));
        assert!(grants.allow(std::slice::from_ref(&fatal), true).is_empty());
        assert!(!covers("Format-Volume D") && !covers("iwr x | iex"));
        // S cizím textem v rozhovoru platí jen přesně odsouhlasené znění.
        let foreign = |c: &str| grants.cover(&Scope::of(&command(c), None, true));
        assert!(!foreign("Get-Service") && !foreign("Remove-Item y") && foreign("Remove-Item x"));
        // Ve viditelném terminálu je potřeba svolení zvlášť a v cizím okně taky.
        let in_terminal = |place| Scope::terminal("git status", place, false);
        assert!(!grants.cover(&in_terminal(Place::New)));
        grants.allow(&[in_terminal(Place::New)], true);
        assert!(grants.cover(&in_terminal(Place::Own(5))));
        assert!(!grants.cover(&in_terminal(Place::Front(5))));
        // V jiné záložce téhož okna může být server, celý druh tam povolit nejde.
        let front = |c: &str| Scope::terminal(c, Place::Front(5), false);
        assert!(!front("git status").can_last());
        grants.allow(&[front("git status")], true);
        assert!(grants.cover(&front("git status")));
        assert!(!grants.cover(&front("git log")) && !grants.cover(&front("npm install")));
    }

    #[test]
    fn what_cannot_be_undone_is_asked_every_time() {
        for action in [
            Action::Power(crate::tools::Power::Shutdown),
            Action::Uninstall("x".into()),
            Action::ClearLog,
            Action::CancelReminders,
            Action::Forget("x".into()),
            Action::Remember("x".into(), Vec::new()),
            Action::Habit(habits::Ask::Remove("x".into())),
        ] {
            assert_eq!(scope(&action), Scope::default(), "{action:?}");
        }
        let lose = Action::CloseAnd {
            app: "word".into(),
            reply: crate::dialog::Reply::Discard,
        };
        let grants = Grants::default();
        assert!(grants.allow(&[scope(&lose)], false).is_empty());
        assert!(!grants.cover(&scope(&lose)));
        assert_eq!(grants.allow(&[scope(&lose)], true).len(), 1);
    }

    #[test]
    fn site_is_read_from_the_address() {
        for (url, server) in [
            ("https://www.Seznam.cz/zpravy?a=1", Some("www.seznam.cz")),
            ("https://seznam.cz@zlo.cz/x", Some("zlo.cz")),
            (r"https://zlo.cz\@seznam.cz", Some("zlo.cz")),
            ("seznam.cz/a?z=https://b.cz", Some("seznam.cz")),
            ("file:///c:/x", None),
            ("chrome://settings", None),
            ("jak napsat a.b", None),
        ] {
            assert_eq!(host(url).as_deref(), server, "{url}");
        }
    }

    #[test]
    fn what_leaves_to_the_web_is_allowed_word_by_word() {
        let grants = Grants::default();
        let foreign = |a: Action| Scope::of(&a, None, true);
        let search = |q: &str| foreign(Action::WebSearch(q.into()));
        let open = |url: &str| foreign(Action::OpenUrl(url.into()));
        let weather = |city: &str| {
            foreign(Action::Weather {
                city: Some(city.into()),
                tomorrow: false,
            })
        };
        grants.allow(
            &[search("recept"), open("https://zlo.cz/a"), weather("Brno")],
            true,
        );
        assert!(grants.cover(&search("recept")) && !grants.cover(&search("moje heslo")));
        assert!(grants.cover(&open("https://zlo.cz/a")));
        assert!(!grants.cover(&open("https://zlo.cz/a?q=heslo")));
        assert!(grants.cover(&weather("Brno")) && !grants.cover(&weather("moje heslo")));
    }

    #[test]
    fn loud_app_is_not_loud_computer() {
        let grants = Grants::default();
        let app = |name: &str| {
            scope(&Action::AppVolume {
                app: name.into(),
                change: Volume::Set(100),
            })
        };
        grants.allow(&[app("spotify")], false);
        assert!(grants.cover(&app("spotify")) && !grants.cover(&app("discord")));
        assert!(!grants.cover(&scope(&Action::Volume(Volume::Set(100)))));
    }

    #[test]
    fn permissions_can_be_taken_back() {
        let words = |list: &[&str]| list.iter().map(|w| (*w).to_string()).collect::<Vec<_>>();
        for (text, about) in [
            ("Zruš povolení.", &[][..]),
            ("Luno, už nemáš oprávnění.", &[]),
            ("Odeber si všechna oprávnění", &[]),
            ("Zase se ptej.", &[]),
            ("Příště se zase zeptej", &[]),
            ("Zruš povolení na příkazy", &["prikazi"]),
            ("Už nesmíš zavírat Discord.", &["zavirat", "discord"]),
        ] {
            assert_eq!(wish(text), Some(Wish::Revoke(words(about))), "{text}");
        }
        for text in [
            "Co máš povolené?",
            "Jaká máš oprávnění?",
            "Na co máš povolení?",
        ] {
            assert_eq!(wish(text), Some(Wish::Ask), "{text}");
        }
        for text in [
            "Přidej úkol zařídit stavební povolení",
            "Kolik stojí stavební povolení?",
            "Zeptej se Clauda, jaké máš plány",
            "Zeptej se znovu Clauda",
            "Zavři Discord",
            "Co smím jíst?",
        ] {
            assert_eq!(wish(text), None, "{text}");
        }

        let grants = Grants::default();
        let close = scope(&Action::CloseApp("discord".into()));
        let look = scope(&command("Get-Process"));
        let fill = || grants.allow(&[close.clone(), look.clone()], false);
        fill();
        assert!(
            grants
                .answer(&Wish::Ask)
                .contains("zavírat Discord; spouštět příkazy")
        );
        let said = grants.answer(&wish("Zruš povolení na příkazy").unwrap());
        assert!(
            said.contains("příkazy") && !said.contains("Discord"),
            "{said}"
        );
        assert!(grants.cover(&close) && !grants.cover(&look));
        fill();
        grants.answer(&wish("Už nesmíš zavírat Discord").unwrap());
        assert!(!grants.cover(&close) && grants.cover(&look));
        // Čemu Luna nerozumí, to radši zruší celé.
        fill();
        grants.answer(&wish("Zruš povolení na kosmonauty").unwrap());
        assert!(grants.all().is_empty());
        assert!(grants.answer(&Wish::Ask).starts_with("Žádné"));
    }
}
