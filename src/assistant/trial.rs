//! Společná zkouška hlasem. Luna ukáže větu, uživatel ji řekne, ona ji normálně vyřídí a
//! zapíše, co slyšela, co odpověděla a jak dlouho to trvalo.
//!
//! Větu, kterou má uživatel říct, sama nahlas neříká: mikrofon by ji slyšel od ní.

use super::*;
use crate::feed::Entry;
use crate::reply::{self, Text};

/// Kam se zapisuje, co vyšlo a co ne. Leží vedle nastavení.
const REPORT: &str = "zkouska.md";
/// Jak dlouho se čeká, než uživatel větu řekne.
const PATIENCE: Duration = Duration::from_secs(45);
/// Tak dlouho musí být po odpovědi klid, než přijde další věta.
const CALM: Duration = Duration::from_millis(1800);

struct Task {
    /// Co má uživatel říct. Víc vět jde po sobě.
    say: &'static [&'static str],
    /// Co přitom udělat jinak než obvykle.
    how: Text,
    /// Co musí zaznít v odpovědi, stačí jedno z nich. Prázdné: stačí jakákoli.
    answer: &'static [&'static str],
}

// jen česky: zkouška hlasem zkouší české věty, pokyny k nim jsou v obou řečech
const TASKS: &[Task] = &[
    Task {
        say: &["Luno, kolik je hodin?"],
        how: Text("", ""),
        answer: &["je "],
    },
    Task {
        say: &["Luno, kolikátého je dnes?"],
        how: Text(
            "Řekněte ji z větší dálky, třeba od dveří.",
            "Say it from further away, for example from the door.",
        ),
        answer: &["dnes je"],
    },
    Task {
        say: &["Luno, jaké bude zítra počasí?"],
        how: Text("", ""),
        answer: &["zítra", "stup"],
    },
    Task {
        say: &["A pozítří?"],
        how: Text(
            "Navažte hned, bez oslovení.",
            "Follow up right away, without my name.",
        ),
        answer: &[
            "pozítří",
            "stup",
            "pondělí",
            "úterý",
            "střed",
            "čtvrt",
            "pátek",
            "sobot",
            "neděl",
        ],
    },
    Task {
        say: &["Luno, kolik je sedm krát osm?"],
        how: Text(
            "Uprostřed věty se na dvě vteřiny odmlčte.",
            "Pause for two seconds in the middle of the sentence.",
        ),
        answer: &["56", "padesát šest"],
    },
    Task {
        say: &["Luno, otevři kalkulačku."],
        how: Text("", ""),
        answer: &["kalkula"],
    },
    Task {
        say: &["Zavři ji."],
        how: Text("Zase bez oslovení.", "Again without my name."),
        answer: &["zavř", "zavír", "kalkula"],
    },
    Task {
        say: &["Luno, nastav časovač na čtyřicet minut."],
        how: Text("", ""),
        answer: &["40", "čtyřicet"],
    },
    Task {
        say: &["Luno, zruš časovač."],
        how: Text("", ""),
        answer: &["zruš"],
    },
    Task {
        say: &["Luno, kolik váží hroch?"],
        how: Text("", ""),
        answer: &["kg", "kilogram", "tun"],
    },
    Task {
        say: &["Luno, kolik obyvatel má Brno?", "Ne Brno, Ostrava."],
        how: Text(
            "Druhou větu řekněte, až na první odpoví.",
            "Say the second sentence once I answer the first one.",
        ),
        answer: &["ostrav"],
    },
    Task {
        say: &["Luno, vyprávěj mi o Karlu Čapkovi.", "Luno, pšt."],
        how: Text(
            "Druhou větu řekněte, sotva začne vyprávět.",
            "Say the second sentence as soon as I start telling.",
        ),
        answer: &[],
    },
    Task {
        say: &["Luno, otevři editor registru.", "Ne."],
        how: Text(
            "Druhou větou odmítněte, až se zeptá.",
            "Refuse with the second sentence when I ask.",
        ),
        answer: &[],
    },
    Task {
        say: &["Luna, what time is it?"],
        how: Text("Anglicky.", "In English."),
        answer: &["it's", "it is"],
    },
    Task {
        say: &["Luno, vymysli jméno pro černého kocoura."],
        how: Text(
            "Rychle a trochu ledabyle.",
            "Quickly and a little carelessly.",
        ),
        answer: &[],
    },
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    Good,
    /// Přepis řeči zapsal něco jiného.
    Misheard,
    /// Slyšela dobře, ale odpověděla jinak.
    Odd,
    /// Oslovení ani větu nezachytila.
    Silent,
    Skipped,
    /// Řekl to uživatel.
    Wrong,
}

impl Mark {
    fn name(self) -> Text {
        match self {
            Self::Good => Text("v pořádku", "fine"),
            Self::Misheard => Text("přeslech", "misheard"),
            Self::Odd => Text("jiná odpověď", "a different answer"),
            Self::Silent => Text("neslyšela jsem", "I did not hear it"),
            Self::Skipped => Text("přeskočeno", "skipped"),
            Self::Wrong => Text("podle vás špatně", "wrong according to you"),
        }
    }
}

struct Outcome {
    task: usize,
    mark: Mark,
    heard: Vec<String>,
    answered: String,
    seconds: Option<f32>,
}

/// Rozdělaná zkouška.
pub(super) struct Trial {
    /// Řeč věty, která zkoušku začala. Zkoušené věty ji na pokynech nemění.
    lang: Lang,
    at: usize,
    done: Vec<Outcome>,
    heard: Vec<String>,
    /// Od kterého záznamu v okně běží tahle věta.
    mark: usize,
    /// Kdy zazněla poslední věta a za jak dlouho přišla první odpověď.
    said_at: Option<Instant>,
    seconds: Option<f32>,
    asked_at: Instant,
    calm_since: Option<Instant>,
}

#[derive(Debug, PartialEq)]
enum Control {
    Next,
    Again,
    Wrong,
    End,
}

fn control(text: &str) -> Option<Control> {
    let said = wake::addressed(text).unwrap_or_else(|| text.to_string());
    Some(match normalize(&said).join(" ").as_str() {
        "dal" | "dalsi" | "dalsi veta" | "preskoc" | "preskoc to" | "next" => Control::Next,
        "znovu" | "jeste jednou" | "zopakuj" | "zopakuj to" | "again" => Control::Again,
        // „Wrong“ po [`normalize`] je „vrong“.
        "spatne" | "to bilo spatne" | "to je spatne" | "that vas vrong" => Control::Wrong,
        "konec zkouski" | "ukonci zkousku" | "zastav zkousku" | "konec" | "end the test"
        | "end test" => Control::End,
        _ => return None,
    })
}

/// Řeč zkoušky podle zadání, které ji začalo. [`reply::language`] „start a voice test“ za
/// angličtinu nepovažuje.
fn started_in(text: &str) -> Lang {
    // Anglicky jen celá věta: „udělej test“ zkoušku nezačíná.
    const ENGLISH: &[&str] = &[
        "start a voice test",
        "start the voice test",
        "start voice test",
    ];
    match ENGLISH.contains(&normalize(text).join(" ").as_str()) {
        true => Lang::En,
        false => Lang::Cs,
    }
}

/// „Začni zkoušku“, „pojďme na společnou zkoušku“.
pub(super) fn wanted(text: &str) -> bool {
    if started_in(text) == Lang::En {
        return true;
    }
    let words = normalize(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    const TRIAL: &[&str] = &["zkousku", "zkouska", "zkouseni"];
    const GO: &[&str] = &[
        "zacni",
        "zacneme",
        "zacnem",
        "zacit",
        "spust",
        "spustme",
        "pojd",
        "pojdme",
        "udelej",
        "udelejme",
        "spolecnou",
        "spolecna",
    ];
    const SMALL: &[&str] = &[
        "luno", "luna", "prosim", "te", "tu", "na", "se", "mnou", "hlasem", "hlasu", "naostro",
        "ted", "tak", "me", "hlasovou", "hlasova",
    ];
    has(TRIAL)
        && has(GO)
        && words
            .iter()
            .all(|w| [TRIAL, GO, SMALL].iter().any(|l| l.contains(&w.as_str())))
}

/// Rozumí si přepis se zadáním? Na velikosti písmen, znaménkách ani oslovení nezáleží.
fn is_same(said: &str, heard: &str) -> bool {
    let bare = |text: &str| {
        let text = wake::addressed(text).unwrap_or_else(|| text.to_string());
        normalize(&text).concat()
    };
    bare(said) == bare(heard)
}

fn judge(task: &Task, heard: &[String], answered: &str, failed: bool) -> Mark {
    if heard.is_empty() {
        return Mark::Silent;
    }
    let same = heard.len() >= task.say.len()
        && task.say.iter().all(|s| heard.iter().any(|h| is_same(s, h)));
    let low = answered.to_lowercase();
    let fits = !failed && (task.answer.is_empty() || task.answer.iter().any(|a| low.contains(a)));
    match (same, fits) {
        (true, true) => Mark::Good,
        (false, _) => Mark::Misheard,
        (true, false) => Mark::Odd,
    }
}

/// Zápis pro toho, kdo bude chyby opravovat.
// jen česky: zápis pro opravu chyb
fn report(done: &[Outcome], when: &str) -> String {
    let good = done.iter().filter(|o| o.mark == Mark::Good).count();
    let mut all = format!(
        "# Společná zkouška {when}\n\nV pořádku {good} z {}.\n",
        done.len()
    );
    for o in done {
        let said = TASKS[o.task].say.join(" / ");
        all += &format!("\n## {}. {said} – {}\n\n", o.task + 1, o.mark.name().0);
        if !o.heard.is_empty() {
            all += &format!("- slyšela: {}\n", o.heard.join(" / "));
        }
        if !o.answered.is_empty() {
            all += &format!("- odpověděla: {}\n", o.answered.replace('\n', " "));
        }
        if let Some(s) = o.seconds {
            all += &format!("- první slovo za {}\n", crate::pace::seconds(s));
        }
    }
    all
}

impl Assistant {
    /// Věta během zkoušky. `true`: byla o zkoušce samotné a dál se nevyřizuje.
    pub(super) async fn trial_hears(&mut self, text: &str) -> bool {
        if self.trial.is_none() {
            if !wanted(text) {
                return false;
            }
            self.start_trial(started_in(text)).await;
            return true;
        }
        match control(text) {
            // „Dál“ po odpovědi jen nečeká na klid, nic se nepřeskakuje.
            Some(Control::Next) => {
                let skipped = self.trial.as_ref().is_some_and(|t| t.heard.is_empty());
                self.close_task(skipped.then_some(Mark::Skipped)).await;
            }
            Some(Control::Again) => {
                // Po odpovědi už běží další věta, vrací se k té minulé.
                if let Some(trial) = &mut self.trial
                    && trial.heard.is_empty()
                    && trial.done.pop().is_some()
                {
                    trial.at -= 1;
                }
                self.next_task().await;
            }
            Some(Control::Wrong) => {
                let trial = self.trial.as_mut().expect("zkouška běží"); // jen česky: zpráva paniky
                if !trial.heard.is_empty() {
                    self.close_task(Some(Mark::Wrong)).await;
                } else if let Some(last) = trial.done.last_mut() {
                    last.mark = Mark::Wrong;
                    self.next_task().await;
                }
            }
            Some(Control::End) => self.end_trial().await,
            None => {
                let trial = self.trial.as_mut().expect("zkouška běží"); // jen česky: zpráva paniky
                trial.heard.push(text.trim().to_string());
                trial.said_at = Some(Instant::now());
                trial.calm_since = None;
                return false;
            }
        }
        true
    }

    async fn start_trial(&mut self, lang: Lang) {
        // Vlastní rozhovor, aby se zkouška nepletla do toho, o čem byla řeč.
        self.begin_again().await;
        self.feed.clear();
        if let Some(show) = &self.show_window {
            show();
        }
        self.trial = Some(Trial {
            lang,
            at: 0,
            done: Vec::new(),
            heard: Vec::new(),
            mark: 0,
            said_at: None,
            seconds: None,
            asked_at: Instant::now(),
            calm_since: None,
        });
        reply::within(lang, || {
            self.tell(&say!(
                "Začínáme. Větu vždycky najdete v okně, řekněte ji nahlas. Pomůže i dál, znovu, \
                 to bylo špatně nebo konec zkoušky.",
                "Let's start. You will always find the sentence in the window, say it aloud. \
                 You can also say next, again, that was wrong or end the test."
            ));
        });
        self.next_task().await;
    }

    /// Slovo o zkoušce. Do rozhovoru ani do paměti nepatří.
    fn tell(&self, text: &str) {
        println!("Luna: {text}");
        self.feed.answer(text, false, false);
        self.speak_here(text);
    }

    /// Ukáže další větu, nebo zkoušku uzavře.
    async fn next_task(&mut self) {
        self.make_way().await;
        let Some(trial) = &self.trial else { return };
        if trial.at >= TASKS.len() {
            return self.end_trial().await;
        }
        reply::within(trial.lang, || self.show_task());
    }

    fn show_task(&mut self) {
        let Some(trial) = &mut self.trial else { return };
        let task = &TASKS[trial.at];
        let count = TASKS.len();
        let shown = say!(
            "{} z {count}: {}{}",
            "{} of {count}: {}{}",
            trial.at + 1,
            task.say
                .iter()
                .map(|s| format!("„{s}“"))
                .collect::<Vec<_>>()
                .join(&say!(" a potom ", " and then ")),
            if task.how.now().is_empty() {
                String::new()
            } else {
                format!("\n{}", task.how.now())
            }
        );
        trial.heard.clear();
        trial.said_at = None;
        trial.seconds = None;
        trial.calm_since = None;
        trial.asked_at = Instant::now();
        let aloud = say!(
            "Věta {}. {}",
            "Sentence {}. {}",
            trial.at + 1,
            task.how.now()
        );
        println!("Zkouška {shown}");
        // Poznámku by okno na začátku schovalo pod uvítání.
        self.feed.answer(&shown, false, false);
        self.speak_here(aloud.trim());
        self.hud
            .set(State::Done, &say!("Řekněte {}", "Say {}", task.say[0]));
        if let Some(trial) = &mut self.trial {
            trial.mark = self.feed.mark();
        }
    }

    async fn close_task(&mut self, mark: Option<Mark>) {
        let Some(trial) = &mut self.trial else { return };
        let new: Vec<Entry> = self.feed.since(trial.mark);
        let failed = new.iter().any(|e| e.kind == Kind::Problem);
        let answers = new
            .iter()
            .filter(|e| matches!(e.kind, Kind::Luna | Kind::Problem));
        let answered = answers
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        let heard = std::mem::take(&mut trial.heard);
        trial.done.push(Outcome {
            task: trial.at,
            mark: mark.unwrap_or_else(|| judge(&TASKS[trial.at], &heard, &answered, failed)),
            heard,
            answered,
            seconds: trial.seconds,
        });
        trial.at += 1;
        self.next_task().await;
    }

    /// Hlídá, jestli je věta vyřízená, nebo jestli ji Luna vůbec zaslechla.
    pub(super) async fn watch_trial(&mut self) {
        let Some(trial) = &self.trial else { return };
        let speaking = self.speaker.as_ref().is_some_and(Speaker::is_busy);
        let busy = self.turn.is_some()
            || self.waiting.is_some()
            || !self.asides.is_empty()
            || self.ear.is_user_talking()
            || matches!(self.hud.state(), State::Listening | State::Working)
            || speaking;
        let answered = trial
            .said_at
            .filter(|_| trial.seconds.is_none())
            .filter(|_| {
                let new = self.feed.since(trial.mark);
                new.iter().any(|e| e.kind == Kind::Luna)
            });
        let wants = TASKS[trial.at].say.len();
        let trial = self.trial.as_mut().expect("zkouška běží"); // jen česky: zpráva paniky
        if let Some(said) = answered {
            trial.seconds = Some(said.elapsed().as_secs_f32());
        }
        if busy {
            trial.calm_since = None;
            if speaking && trial.heard.is_empty() {
                trial.asked_at = Instant::now();
            }
            return;
        }
        let calm = trial.calm_since.get_or_insert_with(Instant::now).elapsed();
        let whole = trial.heard.len() >= wants;
        if whole && calm > CALM
            || !trial.heard.is_empty() && calm > PATIENCE / 3
            || trial.heard.is_empty() && trial.asked_at.elapsed() > PATIENCE
        {
            self.close_task(None).await;
        }
    }

    pub(super) async fn end_trial(&mut self) {
        let Some(trial) = self.trial.take() else {
            return;
        };
        self.make_way().await;
        reply::within(trial.lang, || self.sum_up(&trial));
    }

    /// Uloží zápis a řekne, jak zkouška dopadla.
    fn sum_up(&mut self, trial: &Trial) {
        let good = trial.done.iter().filter(|o| o.mark == Mark::Good).count();
        let now = Now::local();
        // Zápis je česky, ať se o zkoušku řeklo jakkoli.
        let text = reply::within(Lang::Cs, || {
            report(
                &trial.done,
                &format!("{} {}", now.day_and_month(), now.time()),
            )
        });
        // V anonymním režimu se nezapisuje nic.
        let path = self.store.path().filter(|_| !self.store.is_anonymous());
        let path = path.map(|p| p.with_file_name(REPORT));
        let kept = path.is_some_and(|p| match std::fs::write(&p, &text) {
            Ok(()) => true,
            Err(e) => {
                self.fail(&say!("zápis zkoušky: {e}", "test record: {e}"));
                false
            }
        });
        let bad = trial.done.iter().filter(|o| o.mark != Mark::Good);
        for o in bad {
            let said = TASKS[o.task].say.join(" / ");
            let heard = o.heard.join(" / ");
            let heard = match heard.is_empty() {
                true => say!("nic", "nothing"),
                false => heard,
            };
            let line = say!(
                "{said}\n{}, slyšela jsem: {heard}",
                "{said}\n{}, I heard: {heard}",
                o.mark.name().now()
            );
            self.feed.answer(&line, false, false);
        }
        let mut last = say!(
            "Konec zkoušky. V pořádku {good} z {}.",
            "The test is over. Fine: {good} of {}.",
            trial.done.len()
        );
        if kept {
            last += &say!(" Zápis jsem uložila.", " I saved the record.");
        }
        self.tell(&last);
        self.hud.set(State::Done, &last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trial_starts_only_when_asked() {
        for text in [
            "Luno, začni zkoušku",
            "Pojďme na společnou zkoušku",
            "spusť zkoušku hlasem",
        ] {
            assert!(wanted(text), "{text}");
        }
        for text in [
            "Zítra mám zkoušku",
            "Připomeň mi zkoušku v pátek",
            "Udělej ze mě zkoušku z chemie",
        ] {
            assert!(!wanted(text), "{text}");
        }
        assert_eq!(control("Luno, dál."), Some(Control::Next));
        assert_eq!(control("To bylo špatně."), Some(Control::Wrong));
        assert_eq!(control("Zavři ji."), None);
    }

    #[test]
    fn mistakes_are_told_apart() {
        let task = &TASKS[0];
        let heard = |t: &str| vec![t.to_string()];
        assert_eq!(
            judge(task, &heard("Luno, kolik je hodin?"), "Je 9:15.", false),
            Mark::Good
        );
        assert_eq!(
            judge(task, &heard("kolik je hodin"), "Je 9:15.", false),
            Mark::Good
        );
        assert_eq!(
            judge(task, &heard("Kolik je hodím"), "Je 9:15.", false),
            Mark::Misheard
        );
        assert_eq!(
            judge(task, &heard("kolik je hodin"), "Nevím.", false),
            Mark::Odd
        );
        assert_eq!(judge(task, &[], "", false), Mark::Silent);
        // Zkouška sama nic nerozbije: každá věta má co hodnotit.
        assert!(TASKS.iter().all(|t| !t.say.is_empty()));
    }

    #[test]
    fn trial_is_led_in_english() {
        assert!(wanted("Start a voice test."));
        for (text, expected) in [
            ("end the test", Control::End),
            ("Next.", Control::Next),
            ("again", Control::Again),
            ("that was wrong", Control::Wrong),
        ] {
            assert_eq!(control(text), Some(expected), "{text}");
        }
        for text in ["next", "again", "make a test"] {
            assert!(!wanted(text), "{text}");
        }
    }
}
