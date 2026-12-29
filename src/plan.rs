//! Úkol na víc kroků: plán, meze, pauza a ověření.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Result, ensure};
use tokio::sync::watch;

use crate::{guard::is_form_of, matcher::normalize, reminders::position};

pub const MOST_STEPS: usize = 10;
pub const MOST_ASKS: u32 = 40;
/// Čistá doba práce, bez čekání na uživatele.
pub const WORK: Duration = Duration::from_secs(15 * 60);
pub const MOST_DOLLARS: f64 = 1.0;
pub const PAUSED: Duration = Duration::from_secs(30 * 60);
/// Jak dlouho platí nabídnutý plán.
pub const OFFER: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub what: String,
    pub tool: String,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Waiting,
    Running,
    Done,
    Unverified,
    /// S důvodem.
    Failed(String),
}

/// Co ukázal pohled na skutečnost po provedené akci.
#[derive(Debug, Clone, PartialEq)]
pub enum Check {
    Fits,
    Differs(String),
    /// Ověřit to neumím.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub id: u64,
    pub asked: String,
    /// Co uživatel k úkolu dořekl nebo vyplnil.
    pub given: Vec<String>,
    /// Vyplněné údaje i s názvy polí. Názvy uživatel neřekl, takže jen pro zadání úkolu.
    pub named: Vec<String>,
    pub steps: Vec<Step>,
    /// Věta o části přání, kterou Luna neumí.
    pub left_out: Option<&'static str>,
}

fn trimmed(text: &str) -> &str {
    text.trim().trim_end_matches('.')
}

/// Různé i po novém spuštění, ať se nepotkají kroky dvou úkolů.
fn new_id() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let next = |last: u64| now.max(last + 1);
    let last = LAST.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |l| Some(next(l)));
    next(last.unwrap_or_default())
}

impl Plan {
    /// `steps` jsou dvojice popisu a nástroje.
    pub fn new(asked: &str, steps: Vec<(String, String)>) -> Result<Plan> {
        ensure!(
            (1..=MOST_STEPS).contains(&steps.len()),
            crate::say!(
                "úkol musí mít 1 až {MOST_STEPS} kroků",
                "a task must have 1 to {MOST_STEPS} steps"
            )
        );
        let step = |(what, tool)| Step {
            what,
            tool,
            state: State::Waiting,
        };
        Ok(Plan {
            id: new_id(),
            asked: asked.into(),
            given: Vec::new(),
            named: Vec::new(),
            steps: steps.into_iter().map(step).collect(),
            left_out: None,
        })
    }

    pub fn offer(&self) -> String {
        let count = self.steps.len();
        let form = match count {
            1 => "krok",
            2..=4 => "kroky",
            _ => "kroků", // jen česky: český tvar
        };
        let steps = crate::reply::count(count, "step", "steps");
        let first = self.steps.first().map_or("", |s| trimmed(&s.what));
        let left = self.left_out.map_or(String::new(), |l| format!("{l} "));
        // jiné údaje: český tvar
        crate::say!(
            "Mám to na {count} {form}. První: {first}. {left}Mám začít?",
            "I have {steps} for this. First: {first}. {left}Should I start?"
        )
    }

    /// Co se povedlo a co ne. `why` říká, proč úkol skončil dřív.
    pub fn report(&self, why: Option<&str>) -> String {
        let list = |wanted: &[State]| {
            let steps = self.steps.iter().filter(|s| wanted.contains(&s.state));
            steps.map(|s| trimmed(&s.what)).collect::<Vec<_>>()
        };
        let part = |lead: &str, steps: Vec<&str>| {
            (!steps.is_empty()).then(|| format!("{lead}: {}.", steps.join("; ")))
        };
        let failed: Vec<String> = self
            .steps
            .iter()
            .filter_map(|s| match &s.state {
                State::Failed(why) => Some(crate::say!(
                    "{}, protože {}",
                    "{}, because {}",
                    trimmed(&s.what),
                    trimmed(why)
                )),
                _ => None,
            })
            .collect();
        [
            why.map(|why| crate::say!("Končím, {}.", "I am stopping, {}.", trimmed(why))),
            part(
                crate::reply::Text("Hotovo", "Done").now(),
                list(&[State::Done]),
            ),
            // Přerušený krok mohl něco udělat.
            part(
                crate::reply::Text("Neověřeno", "Not verified").now(),
                list(&[State::Running, State::Unverified]),
            ),
            part(
                crate::reply::Text("Nepovedlo se", "Failed").now(),
                failed.iter().map(String::as_str).collect(),
            ),
            part(
                crate::reply::Text("Neudělala jsem", "Not done").now(),
                list(&[State::Waiting]),
            ),
            self.left_out.map(String::from),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
    }

    /// „Vynech ten druhý“, „jen první dva“. `None`, když věta plán neupravuje.
    pub fn edit(&mut self, text: &str) -> Option<String> {
        const AROUND: &[&str] = &[
            "ten", "ta", "to", "te", "krok", "kroki", "kroku", "prosim", "udelej",
        ];
        const AND: &[&str] = &["a", "i"];
        let czech = crate::mixed::to_czech(text);
        let words = normalize(czech.as_deref().unwrap_or(text));
        let mut words = words
            .iter()
            .map(String::as_str)
            .filter(|w| !AROUND.contains(w))
            .skip_while(|w| AND.contains(w));
        let keep = match words.next()? {
            "jen" | "jenom" | "pouze" => true,
            "vinech" | "vinechej" | "vipust" | "preskoc" | "skrtni" | "bez" => false,
            _ => return None,
        };
        let rest: Vec<&str> = words.collect();
        let count = self.steps.len();
        let number = |w: &str| w.parse::<usize>().ok();
        // „První dva“ i „dva poslední“ jsou počet kroků od kraje.
        let range = match rest[..] {
            [end @ ("prvni" | "prvnich" | "posledni" | "poslednich"), n]
            | [n, end @ ("prvni" | "prvnich" | "posledni" | "poslednich")] => {
                number(n).map(|n| match end.starts_with("prvni") {
                    true => 0..n.min(count),
                    false => count.saturating_sub(n)..count,
                })
            }
            _ => None,
        };
        let picked: Vec<usize> = match range {
            Some(range) => range.collect(),
            None => {
                let from_end = |w: &&str| w.starts_with("prvni") || w.starts_with("posledni");
                // Jinde vedle „poslední“ číslo může být počet i pořadí.
                if rest.iter().any(from_end) && rest.iter().any(|w| number(w).is_some()) {
                    return None;
                }
                rest.iter()
                    .filter(|w| !AND.contains(w))
                    .map(|w| {
                        let at = || number(w)?.checked_sub(1);
                        position(w, count).or_else(at).filter(|i| *i < count)
                    })
                    .collect::<Option<_>>()?
            }
        };
        if picked.is_empty() {
            return None;
        }
        let mut at = 0;
        self.steps.retain(|_| {
            let stays = picked.contains(&at) == keep;
            at += 1;
            stays
        });
        Some(if self.steps.is_empty() {
            crate::reply::Text(
                "Pak už nezbyl žádný krok, nechám to být.",
                "No step was left after that, I will leave it.",
            )
            .now()
            .into()
        } else {
            self.offer()
        })
    }
}

/// Chce uživatel práci po krocích, kterou naplánuje Claude?
pub fn is_wanted(text: &str) -> bool {
    // Anglickou prosbu pravidlo přečte až v českém znění, i s „and rename it“.
    asks_for_steps(text) || crate::mixed::to_czech(text).is_some_and(|czech| asks_for_steps(&czech))
}

fn asks_for_steps(text: &str) -> bool {
    const SEPARATORS: &[&str] = &["a", "i", "pak", "potom", "nasledne"];
    const SEARCH: &[&str] = &["najdi", "vihledej", "hledej"];
    const NEXT: &[&str] = &[
        "prejmenuj",
        "presun",
        "smaz",
        "vihod",
        "priprav",
        "uloz",
        "posli",
        "zkopiruj",
    ];
    let words = normalize(text);
    let do_it = |w: &str| is_form_of(&["udelej"], w);
    let asked = words.windows(3).any(|w| {
        do_it(&w[0]) && w[1] == "to" && w[2] == "postupne"
            || is_form_of(&["naplanuj"], &w[0]) && w[1] == "a" && do_it(&w[2])
    });
    if asked {
        return true;
    }
    let mut parts: Vec<Vec<String>> = vec![Vec::new()];
    for piece in text.split(',') {
        for word in normalize(piece) {
            match SEPARATORS.contains(&word.as_str()) {
                true => parts.push(Vec::new()),
                false => parts
                    .last_mut()
                    .into_iter()
                    .for_each(|p| p.push(word.clone())),
            }
        }
        parts.push(Vec::new());
    }
    parts.retain(|p| !p.is_empty());
    let Some((first, rest)) = parts.split_first() else {
        return false;
    };
    let mut start = first
        .iter()
        .skip_while(|w| ["luno", "luna", "prosim"].contains(&w.as_str()));
    start.next().is_some_and(|w| is_form_of(SEARCH, w))
        && first.iter().any(|w| is_file_word(w))
        && rest.iter().any(|p| is_form_of(NEXT, &p[0]))
}

fn is_file_word(word: &str) -> bool {
    const STEMS: &[&str] = &[
        "soubor",
        "dokument",
        "faktur",
        "smlouv",
        "uctenk",
        "priloh",
        "slozk",
        "pdf",
        "stazen",
        "koncept",
        "mail", // a totéž anglicky, „download“ po úpravě s „v“
        "file",
        "document",
        "invoice",
        "contract",
        "receipt",
        "attachment",
        "folder",
        "dovnload",
        "draft",
    ];
    STEMS.iter().any(|stem| word.starts_with(stem))
}

/// Mluví věta o souborech uživatele?
pub fn is_about_files(text: &str) -> bool {
    normalize(text).iter().any(|w| is_file_word(w))
}

/// Chce přání i připravit nebo poslat mail?
pub fn wants_mail(text: &str) -> bool {
    let words = normalize(text);
    let verb = |w: &String| is_form_of(&["priprav", "napis", "posli", "uloz"], w);
    let thing = |w: &String| {
        ["mail", "email", "koncept"]
            .iter()
            .any(|stem| w.starts_with(stem))
    };
    words.iter().any(verb) && words.iter().any(thing)
}

/// Kolik úkol spotřeboval z mezí.
pub struct Budget {
    asks: u32,
    dollars: f64,
    worked: Duration,
    /// Odkdy se pracuje, prázdné při čekání.
    since: Option<Instant>,
}

impl Budget {
    pub fn new(now: Instant) -> Self {
        Self {
            asks: 0,
            dollars: 0.0,
            worked: Duration::ZERO,
            since: Some(now),
        }
    }

    pub fn asked(&mut self) {
        self.asks += 1;
    }

    pub fn spent(&mut self, dollars: f64) {
        self.dollars += dollars;
    }

    pub fn rest(&mut self, now: Instant) {
        if let Some(since) = self.since.take() {
            self.worked += now.saturating_duration_since(since);
        }
    }

    pub fn work(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    /// Která mez je vyčerpaná.
    pub fn over(&self, now: Instant) -> Option<&'static str> {
        let running = self
            .since
            .map_or(Duration::ZERO, |s| now.saturating_duration_since(s));
        if self.asks >= MOST_ASKS {
            Some(
                crate::reply::Text(
                    "došly mi dotazy na Clauda",
                    "I have run out of questions for Claude",
                )
                .now(),
            )
        } else if self.worked + running >= WORK {
            Some(crate::reply::Text("trvá to přes 15 minut", "it has taken over 15 minutes").now())
        } else if self.dollars >= MOST_DOLLARS {
            Some(
                crate::reply::Text("úkol už stál dolar", "the task has already cost a dollar")
                    .now(),
            )
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Run,
    Paused,
    Ended,
}

#[derive(Clone, Copy)]
enum At {
    Run,
    Paused(tokio::time::Instant),
    Ended,
}

/// Pauza a konec úkolu. Kopie ovládají tentýž úkol.
#[derive(Clone)]
pub struct Gate(Arc<watch::Sender<At>>);

impl Default for Gate {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(At::Run)))
    }
}

impl Gate {
    pub fn pause(&self) {
        self.0.send_if_modified(|at| {
            let runs = matches!(at, At::Run);
            if runs {
                *at = At::Paused(tokio::time::Instant::now());
            }
            runs
        });
    }

    /// Po dlouhé pauze už úkol nepokračuje, ale skončí.
    pub fn go(&self) {
        self.0.send_if_modified(|at| {
            let At::Paused(since) = *at else { return false };
            *at = if since.elapsed() >= PAUSED {
                At::Ended
            } else {
                At::Run
            };
            true
        });
    }

    pub fn end(&self) {
        self.0.send_replace(At::Ended);
    }

    pub fn phase(&self) -> Phase {
        match *self.0.borrow() {
            At::Run => Phase::Run,
            At::Paused(since) if since.elapsed() < PAUSED => Phase::Paused,
            At::Paused(_) | At::Ended => Phase::Ended,
        }
    }

    /// Počká, až úkol bude stát pauzou.
    pub async fn paused(&self) {
        let mut seen = self.0.subscribe();
        // Odesílatel žije v `self`, čekání chybou neskončí.
        let _ = seen.wait_for(|at| matches!(at, At::Paused(_))).await;
    }

    /// Počká přes pauzu. `false`, když úkol skončil.
    pub async fn pass(&self) -> bool {
        let mut seen = self.0.subscribe();
        loop {
            let at = *seen.borrow_and_update();
            match at {
                At::Run => return true,
                At::Ended => return false,
                At::Paused(since) => {
                    let changed = tokio::time::timeout_at(since + PAUSED, seen.changed());
                    if changed.await.is_err() {
                        // Po lhůtě tím úkol skončí.
                        self.go();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "najít poslední fakturu od elektrárny";

    fn plan(count: usize) -> Result<Plan> {
        let step = |i| match i {
            0 => (FIRST.into(), "find_files".into()),
            _ => (format!("krok číslo {i}"), "note".into()),
        };
        Plan::new("srovnej faktury", (0..count).map(step).collect())
    }

    fn whats(plan: &Plan) -> Vec<&str> {
        plan.steps.iter().map(|s| s.what.as_str()).collect()
    }

    #[test]
    fn plan_is_offered_edited_and_reported() {
        assert!(plan(0).is_err() && plan(MOST_STEPS + 1).is_err());
        assert_ne!(plan(1).unwrap().id, plan(1).unwrap().id);
        for (count, said) in [
            (1, "1 krok."),
            (4, "4 kroky."),
            (5, "5 kroků."),
            (10, "10 kroků."),
        ] {
            let offer = plan(count).unwrap().offer();
            assert!(offer.starts_with(&format!("Mám to na {said}")), "{offer}");
        }

        let mut three = plan(3).unwrap();
        assert_eq!(
            three.offer(),
            format!("Mám to na 3 kroky. První: {FIRST}. Mám začít?")
        );
        assert_eq!(three.edit("kolik je hodin"), None);
        assert_eq!(three.edit("jen tak"), None);
        assert_eq!(three.edit("vynech pátý"), None);
        assert_eq!(three.steps.len(), 3);
        assert_eq!(
            three.edit("vynech ten druhý"),
            Some(format!("Mám to na 2 kroky. První: {FIRST}. Mám začít?"))
        );
        assert_eq!(whats(&three), [FIRST, "krok číslo 2"]);

        let mut two = plan(3).unwrap();
        assert!(two.edit("Jen první dva.").is_some());
        assert_eq!(whats(&two), [FIRST, "krok číslo 1"]);

        for (said, left) in [
            ("skip the second one", [FIRST, "krok číslo 2"]),
            ("only the first two", [FIRST, "krok číslo 1"]),
        ] {
            let mut english = plan(3).unwrap();
            assert!(english.edit(said).is_some(), "{said}");
            assert_eq!(whats(&english), left, "{said}");
        }

        // „Poslední dva“ jsou dva kroky od konce, ne poslední a druhý.
        const OTHERS: [&str; 4] = [
            "krok číslo 1",
            "krok číslo 2",
            "krok číslo 3",
            "krok číslo 4",
        ];
        let start = [FIRST, OTHERS[0], OTHERS[1]];
        for (said, left) in [
            ("vynech poslední dva", &start[..]),
            ("vynech dva poslední", &start[..]),
            ("jen posledních dva kroky", &OTHERS[2..]),
            ("jen dva poslední", &OTHERS[2..]),
            ("vynech tři první", &OTHERS[2..]),
        ] {
            let mut five = plan(5).unwrap();
            assert!(five.edit(said).is_some(), "{said}");
            assert_eq!(whats(&five), left, "{said}");
        }
        // Číslo, o kterém není jasné, jestli je to počet, nebo pořadí.
        for said in [
            "vynech poslední dva a první",
            "vynech dva a poslední",
            "jen první a 3",
        ] {
            let mut five = plan(5).unwrap();
            assert_eq!(five.edit(said), None, "{said}");
            assert_eq!(five.steps.len(), 5, "{said}");
        }

        let mut one = plan(1).unwrap();
        assert_eq!(
            one.edit("vynech první").as_deref(),
            Some("Pak už nezbyl žádný krok, nechám to být.")
        );

        let mut done = plan(5).unwrap();
        done.left_out = Some("Mail připravit zatím neumím.");
        assert_eq!(
            done.offer(),
            format!("Mám to na 5 kroků. První: {FIRST}. Mail připravit zatím neumím. Mám začít?")
        );
        done.steps[0].state = State::Done;
        done.steps[1].state = State::Unverified;
        done.steps[2].state = State::Failed("soubor na novém místě není".into());
        done.steps[3].state = State::Done;
        assert_eq!(
            done.report(None),
            format!(
                "Hotovo: {FIRST}; krok číslo 3. Neověřeno: krok číslo 1. Nepovedlo se: krok číslo 2, \
                 protože soubor na novém místě není. Neudělala jsem: krok číslo 4. \
                 Mail připravit zatím neumím."
            )
        );
        let mut stopped = plan(1).unwrap();
        assert_eq!(
            stopped.report(Some("úkol už stál dolar")),
            format!("Končím, úkol už stál dolar. Neudělala jsem: {FIRST}.")
        );
        // Přerušený krok mohl něco udělat.
        stopped.steps[0].state = State::Running;
        assert_eq!(stopped.report(None), format!("Neověřeno: {FIRST}."));
    }

    #[test]
    fn limits_come_first_by_any_measure() {
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);

        let mut asks = Budget::new(start);
        (1..MOST_ASKS).for_each(|_| asks.asked());
        assert_eq!(asks.over(start), None);
        asks.asked();
        assert_eq!(asks.over(start), Some("došly mi dotazy na Clauda"));

        let mut time = Budget::new(start);
        assert_eq!(time.over(at(14)), None);
        assert_eq!(time.over(at(15)), Some("trvá to přes 15 minut"));
        time.rest(at(5));
        time.rest(at(6));
        assert_eq!(time.over(at(60)), None);
        time.work(at(60));
        time.work(at(65));
        assert_eq!(time.over(at(69)), None);
        assert_eq!(time.over(at(70)), Some("trvá to přes 15 minut"));

        let mut money = Budget::new(start);
        money.spent(0.5);
        assert_eq!(money.over(start), None);
        money.spent(0.5);
        assert_eq!(money.over(start), Some("úkol už stál dolar"));
    }

    #[tokio::test(start_paused = true)]
    async fn pause_ends_after_half_an_hour() {
        let gate = Gate::default();
        assert!(gate.pass().await);
        gate.pause();
        assert_eq!(gate.phase(), Phase::Paused);
        let other = gate.clone();
        let waiting = tokio::spawn(async move { other.pass().await });
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert!(!waiting.is_finished());
        gate.go();
        assert!(waiting.await.unwrap());

        gate.pause();
        let paused = tokio::time::Instant::now();
        assert!(!gate.pass().await);
        assert!(paused.elapsed() >= PAUSED && paused.elapsed() < PAUSED + Duration::from_secs(1));
        gate.go();
        assert_eq!(gate.phase(), Phase::Ended);

        // Pozdní „pokračuj“ úkol neoživí, ani když na něj nikdo nečekal.
        let late = Gate::default();
        late.pause();
        tokio::time::sleep(PAUSED).await;
        late.go();
        assert!(!late.pass().await);

        let ended = Gate::default();
        ended.end();
        ended.pause();
        assert!(!ended.pass().await);
    }
}
