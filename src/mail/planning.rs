//! „Udělej z toho mailu úkol“: název a termín navrhne místní model, zapíše se až po souhlasu.

use tokio::sync::mpsc;

use super::*;
use crate::{
    agenda::{Ask as Change, Slot, day_words},
    assistant::Chore,
    brain::Event,
    clock::{DAY, Now},
    local::Local,
    tools::Action,
};

/// Co ze zprávy udělat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Task,
    Event,
}

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub kind: Kind,
    pub from: Option<String>,
    /// „Udělej z toho úkol“ hned po přečtení zprávy.
    pub this: bool,
}

/// Co model ze zprávy vyčetl.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Read {
    #[serde(rename = "nazev")]
    name: String,
    #[serde(rename = "den")]
    day: String,
    #[serde(rename = "od")]
    from: String,
    #[serde(rename = "do")]
    to: String,
}

// jen česky: zadání modelu
pub const GRAMMAR: &str = r#"root ::= "{\"nazev\":\"" [A-ZÁČĎÉĚÍŇÓŘŠŤÚŮÝŽ] [^"\\\n<>{}@]{2,80} "\",\"den\":\"" day? "\",\"od\":\"" time? "\",\"do\":\"" time? "\"}"
day ::= "20" [0-9] [0-9] "-" [01] [0-9] "-" [0-3] [0-9]
time ::= [0-2] [0-9] ":" [0-5] [0-9]"#;

/// `recent`: Luna zprávu zrovna četla, takže „to“ může být ona.
pub fn wanted(text: &str, recent: bool) -> Option<Plan> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let make = [
        "udelej", "udelat", "vitvor", "zapis", "pridej", "dej", "naplanuj", "uloz", "zanes",
        "preved", "hod", "zaloz",
    ];
    if words.len() > 14 || !words.iter().any(|w| make.contains(&w.as_str())) {
        return None;
    }
    let kind = words.iter().find_map(|w| {
        let event = ["udalost", "schuzk", "kalendar"];
        if w.starts_with("ukol") {
            Some(Kind::Task)
        } else {
            event
                .iter()
                .any(|e| w.starts_with(e))
                .then_some(Kind::Event)
        }
    })?;
    // „z mailu“, „z toho posledního mailu“. „Přidej úkol odpovědět na mail“ je obyčejný úkol.
    let mail = words.iter().enumerate().any(|(i, w)| {
        let named = is_mail(w) || w.starts_with("zprav");
        named
            && words[i.saturating_sub(3)..i]
                .iter()
                .any(|w| w == "z" || w == "ze")
    });
    let short = words.len() <= 7;
    let this = recent
        && short
        && words
            .iter()
            .any(|w| ["toho", "to", "nej"].contains(&w.as_str()));
    if !(mail || this) {
        return None;
    }
    let from = words.iter().position(|w| w == "od").map(|i| {
        let end = [
            "do", "ukol", "udalost", "a", "dej", "udelej", "zapis", "jako", "v",
        ];
        let name = raw[i + 1..].iter().zip(&words[i + 1..]);
        let name = name.take_while(|(_, w)| !end.contains(&w.as_str())).take(3);
        let name: Vec<&str> = name
            .map(|(w, _)| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .collect();
        name.join(" ")
    });
    let from = from.filter(|name| !name.is_empty());
    let last = words
        .iter()
        .any(|w| w.starts_with("posledni") || w.starts_with("nejnov"));
    Some(Plan {
        kind,
        this: recent && from.is_none() && !last,
        from,
    })
}

/// [`wanted`] pro převod `czech` věty `said`. Anglický vzor mimo poštu nechává obsah anglicky
/// a jeho „to“ by se četlo jako české zájmeno: „add a task go to the bank“.
pub fn wanted_after(said: &str, czech: &str, recent: bool) -> Option<Plan> {
    // jen česky: převody vzorů o poště
    const STARTS: [&str; 2] = ["udělej z ", "dej schůzku z mailu "];
    // jen česky: převody vzorů o poště
    const ENDS: [&str; 2] = ["dej mi to do kalendáře", "dej to do kalendáře"];
    let other = crate::mixed::templates::find(said).is_some_and(|template| {
        !STARTS.iter().any(|start| template.starts_with(start))
            && !ENDS.iter().any(|end| template.ends_with(end))
    });
    (!other).then(|| wanted(czech, recent)).flatten()
}

/// Den, kdy zpráva přišla, a dny po něm. Data model sám počítat neumí.
// jen česky: zadání modelu
pub fn asked(sent: i64, letter: &str, text: &str) -> String {
    const NAMES: [&str; 7] = [
        "neděle",
        "pondělí",
        "úterý",
        "středa",
        "čtvrtek",
        "pátek",
        "sobota",
    ];
    let line = |day: i64| {
        let at = Now::from_stamp(day * DAY);
        let name = NAMES[usize::from(at.weekday) % 7];
        format!(
            "{name} {}. {}. = {:04}-{:02}-{:02}",
            at.day, at.month, at.year, at.month, at.day
        )
    };
    let days: Vec<String> = (1..=21).map(|n| line(sent + n)).collect();
    format!(
        "Zpráva přišla: {}\nDalší dny:\n{}\n\n<zprava>\n{letter}\n{text}\n</zprava>",
        line(sent),
        days.join("\n")
    )
}

impl Read {
    /// Den a hodiny v sekundách. Den v minulosti už termín není.
    fn slot(&self, now: Now) -> Option<Slot> {
        let mut date = self.day.split('-').map(|n| n.parse::<u32>());
        let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
        let days = Now::days(year.into(), month as _, day as _);
        let real = Now::from_stamp(days * DAY);
        if (u32::from(real.month), u32::from(real.day)) != (month, day)
            || days < now.stamp().div_euclid(DAY)
        {
            return None;
        }
        let clock = |time: &str| {
            let (h, m) = time.split_once(':')?;
            let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
            (h < 24 && m < 60).then_some(h * 3600 + m * 60)
        };
        let start = clock(&self.from);
        let length = start
            .zip(clock(&self.to))
            .map(|(a, b)| b - a)
            .filter(|l| *l > 0);
        Some(Slot {
            day: days,
            clock: start,
            length,
            repeat: None,
        })
    }

    /// Co se zapíše a jak se na to Luna zeptá.
    fn action(&self, kind: Kind, now: Now) -> (Action, String) {
        let name = crate::agenda::capital(self.name.trim().trim_end_matches('.'));
        match (kind, self.slot(now)) {
            (Kind::Event, Some(slot)) => {
                let when = day_words(slot.day, now);
                let time = slot.clock.map_or(String::new(), |c| {
                    crate::say!(
                        " v {}",
                        " at {}",
                        Now::from_stamp(slot.day * DAY + c).time()
                    )
                });
                let question = crate::say!(
                    "Mám zapsat do kalendáře {when}{time}: {name}?",
                    "Should I add to the calendar {when}{time}: {name}?"
                );
                (Action::Calendar(Change::Add(slot.event(&name))), question)
            }
            (Kind::Event, None) => (
                Action::AddTask(name.clone()),
                crate::say!(
                    "Žádný příští termín v mailu nevidím. Mám z něj zapsat aspoň úkol: {name}?",
                    "I see no upcoming date in the mail. Should I at least add a task from it: {name}?"
                ),
            ),
            (Kind::Task, Some(slot)) => {
                let at = Now::from_stamp(slot.day * DAY);
                let text = format!("{name}, {}. {}. {}", at.day, at.month, at.year);
                let when = day_words(slot.day, now);
                (
                    Action::AddTask(text),
                    crate::say!(
                        "Mám zapsat úkol: {name}, termín {when}?",
                        "Should I add a task: {name}, due {when}?"
                    ),
                )
            }
            (Kind::Task, None) => (
                Action::AddTask(name.clone()),
                crate::say!("Mám zapsat úkol: {name}?", "Should I add a task: {name}?"),
            ),
        }
    }
}

/// Navrhne úkol nebo událost ze zprávy a po souhlasu ho zapíše.
pub async fn work(
    tools: &Arc<Tools>,
    router: &Router,
    plan: &Plan,
    events: &mpsc::UnboundedSender<Event>,
) -> Vec<Event> {
    let say = |said: String| vec![Event::Local(Local::Say(said))];
    let recent = tools.proton.recent().filter(|_| plan.this);
    let (letter, text) = match (recent, tools.proton.login()) {
        (Some(recent), _) => recent,
        (None, None) => return say(NOT_CONNECTED.now().into()),
        (None, Some(login)) => {
            let _ = events.send(Event::Long(
                Chore::Mail,
                crate::reply::Text("Dívám se do pošty", "Looking into your mail"),
            ));
            match newest(&login, plan.from.as_deref()).await {
                Ok((letter, print)) => {
                    tools.proton.trust(&login, &print);
                    match letter {
                        Some(found) => found,
                        None => {
                            return say(crate::reply::Text(
                                "Takový mail nevidím.",
                                "I see no such mail.",
                            )
                            .now()
                            .into());
                        }
                    }
                }
                Err(e) => {
                    return say(crate::say!(
                        "K poště se teď nedostanu: {e:#}.",
                        "I cannot get to the mail now: {e:#}."
                    ));
                }
            }
        }
    };
    let now = Now::local();
    let sent = letter.sent.unwrap_or(now.stamp().div_euclid(DAY));
    let asked = asked(sent, &letter.spoken(), &shortened(&text, FOR_MODEL));
    let Some(read) = router.plan_from_mail(&asked).await else {
        return say(crate::reply::Text(
            "Z toho mailu jsem to nevyčetla.",
            "I could not get that from the mail.",
        )
        .now()
        .into());
    };
    let (action, question) = read.action(plan.kind, now);
    // Název mohl podstrčit odesílatel, proto má být slyšet, kdo jím je.
    let question = crate::say!(
        "Mail, odesílatel {}. {question}",
        "Mail from {}. {question}",
        letter.from
    );
    let note = "(zeptala jsem se, jestli mám z mailu něco zapsat)".to_string(); // jen česky: poznámka pro Clauda
    if !crate::steps::agreed(events, &question, note, false, Vec::new()).await {
        return vec![Event::Local(Local::Silence)];
    }
    let tools = Arc::clone(tools);
    let done = crate::reply::spawn_blocking(move || {
        tools.undo.begin();
        tools.run(&action)
    });
    let said = match done.await {
        Ok(Ok(said)) => said,
        Ok(Err(e)) => crate::say!(
            "Nepovedlo se to zapsat: {e:#}.",
            "I could not save it: {e:#}."
        ),
        Err(_) => crate::reply::Text("Nepovedlo se to zapsat.", "I could not save it.")
            .now()
            .into(),
    };
    let note = "(zapsala jsem úkol nebo událost z mailu)".into(); // jen česky: poznámka pro Clauda
    vec![Event::Local(Local::Private {
        said,
        note,
        content: false,
    })]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::Store, when::tests::now};

    fn read(json: &str) -> Read {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn plans_from_mail_are_recognised() {
        let plan = |kind, from: Option<&str>, this| {
            Some(Plan {
                kind,
                from: from.map(String::from),
                this,
            })
        };
        let (tools, _) = crate::tools::tests::fake_tools("z-posty-vety");
        let letter = Letter {
            uid: 1,
            from: "Jana".into(),
            address: String::new(),
            subject: String::new(),
            sent: None,
        };
        tools.proton.remember(&letter, "");
        for (text, recent, expected) in [
            (
                "udělej z toho mailu úkol",
                false,
                plan(Kind::Task, None, false),
            ),
            (
                "Luno, udělej z posledního mailu úkol",
                true,
                plan(Kind::Task, None, false),
            ),
            (
                "udělej z mailu od paní Novákové úkol",
                false,
                plan(Kind::Task, Some("paní Novákové"), false),
            ),
            (
                "dej schůzku z mailu od Petra do kalendáře",
                false,
                plan(Kind::Event, Some("Petra"), false),
            ),
            ("udělej z toho úkol", true, plan(Kind::Task, None, true)),
            ("dej to do kalendáře", true, plan(Kind::Event, None, true)),
            ("udělej z toho úkol", false, None),
            ("přidej úkol odpovědět na mail od Petra", false, None),
            ("přidej úkol koupit mléko", true, None),
            ("naplánuj schůzku s Petrem zítra v deset", true, None),
            ("shrň mi mail od Petra", true, None),
        ] {
            assert_eq!(wanted(text, recent), expected, "{text}");
            if expected.is_some() {
                let sooner = crate::local::find(text, &tools);
                assert!(sooner.is_none(), "{text}: {sooner:?}");
            }
        }
    }

    #[test]
    fn dates_come_from_the_day_it_was_sent() {
        let today = now().stamp().div_euclid(DAY);
        let asked = asked(today, "Jana: Oběd", "Hodí se to v pátek?");
        assert!(
            asked.contains("Zpráva přišla: středa 23. 12. = 2026-12-23"),
            "{asked}"
        );
        assert!(asked.contains("pátek 1. 1. = 2027-01-01"), "{asked}");
    }

    #[test]
    fn reading_becomes_a_question_and_an_action() {
        let event =
            read(r#"{"nazev":"Schůzka s Janou","den":"2026-12-28","od":"14:00","do":"15:30"}"#);
        let (action, question) = event.action(Kind::Event, now());
        assert_eq!(
            question,
            "Mám zapsat do kalendáře v pondělí 28. prosince v 14:00: Schůzka s Janou?"
        );
        let Action::Calendar(Change::Add(event)) = action else {
            panic!()
        };
        assert_eq!(event.konec - event.zacatek, 5400);

        let bill = read(r#"{"nazev":"zaplatit fakturu","den":"2027-01-04","od":"","do":""}"#);
        let (action, question) = bill.action(Kind::Task, now());
        assert!(question.starts_with("Mám zapsat úkol: Zaplatit fakturu, termín"));
        let Action::AddTask(text) = action else {
            panic!()
        };
        let said = crate::tasks::read(&text, now());
        assert_eq!(said.text, "Zaplatit fakturu");
        assert_eq!(said.due, Some(Now::days(2027, 1, 4)));

        // Co už bylo nebo co v kalendáři není, termín není.
        for day in ["2026-12-01", "2027-02-31", ""] {
            let old = read(&format!(
                r#"{{"nazev":"Oběd","den":"{day}","od":"","do":""}}"#
            ));
            let (action, question) = old.action(Kind::Event, now());
            assert_eq!(action, Action::AddTask("Oběd".into()));
            assert!(question.starts_with("Žádný příští termín"));
        }
    }

    #[tokio::test]
    async fn nothing_is_written_without_consent() {
        for agrees in [false, true] {
            let (tools, _) = crate::tools::tests::fake_tools(&format!("z-posty-{agrees}"));
            let tools = Arc::new(tools);
            let letter = Letter {
                uid: 1,
                from: "Jana".into(),
                address: "jana@example.com".into(),
                subject: "Smlouva".into(),
                sent: None,
            };
            tools.proton.remember(&letter, "Pošli mi prosím smlouvu.");
            let answer = r#"{"nazev":"Poslat smlouvu Janě","den":"","od":"","do":""}"#;
            let port = crate::router::tests::fake_model_with(vec![answer]);
            let router = Router::connected(Store::in_memory(), port);
            let (events, mut seen) = mpsc::unbounded_channel();
            let reply = tokio::spawn(async move {
                while let Some(event) = seen.recv().await {
                    if let Event::Confirm {
                        question, answer, ..
                    } = event
                    {
                        let _ = answer.send(agrees);
                        return question;
                    }
                }
                String::new()
            });
            let plan = wanted("udělej z toho úkol", true).unwrap();
            let done = work(&tools, &router, &plan, &events).await;
            assert_eq!(
                reply.await.unwrap(),
                "Mail, odesílatel Jana. Mám zapsat úkol: Poslat smlouvu Janě?"
            );
            assert_eq!(tools.tasks.count(), usize::from(agrees));
            let silent = matches!(done[..], [Event::Local(Local::Silence)]);
            assert_eq!(silent, !agrees);
        }
    }
}
