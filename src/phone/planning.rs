//! Plán v telefonu: dnešní úkoly, návyky, projekty a měření času.

use anyhow::{Result, bail, ensure};
use axum::{
    Json,
    extract::State as Shared,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{LONGEST_TEXT, Paired, Server, refuse};
use crate::{
    agenda::{Form, capital, day_words},
    clock::Now,
    projects,
    tasks::{Filter, today},
    tools::Tools,
    tracking::{Ask, Range, short_length},
};

/// Na kolik dní dopředu telefon kalendář ukáže.
const DAYS: i64 = 14;

/// Co jde v telefonu změnit. Najednou jedna věc.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Change {
    /// Úkol s tímhle termínem je hotový. Opakovaný úkol by druhé ťuknutí posunulo znovu.
    Hotovo {
        id: i64,
        den: Option<i64>,
    },
    Pridej(String),
    /// Dnešek u návyku, podruhé ho zase zruší.
    Navyk(i64),
    /// Nová událost v kalendáři, nebo změna té s označením.
    Udalost(Form),
    /// Smaže událost, `vse` celou řadu, jinak z ní jen den se začátkem `bylo`.
    Zrus {
        uid: String,
        bylo: i64,
        vse: bool,
    },
    /// Začne měřit čas, prázdné ho zastaví.
    Mer(String),
}

pub fn overview(tools: &Tools, now: Now) -> Value {
    let day = today(now);
    let tasks = tools.tasks.filtered(&Filter::default(), now);
    let tasks = tasks.iter().map(|t| {
        json!({
            "id": t.od, "den": t.termin, "text": t.title(), "termin": t.due_words(day), "pozde": t.is_late(day),
            "dnes": t.termin.is_some_and(|d| d <= day), "priorita": t.priorita,
            "kategorie": t.kategorie.name(), "projekt": t.projekt, "priloh": t.prilohy.len(),
        })
    });
    let habits = tools.habits.all();
    let habits = habits.iter().map(|h| {
        json!({
            "id": h.od, "nazev": h.nazev, "dnes": h.is_done(day),
            "jak": h.how_often(), "serie": h.streak_words(day),
        })
    });
    let boards = tools.projects.boards(&tools.tasks, &tools.tracking, now);
    let boards = boards.iter().filter(|b| b.project.hotovo.is_none());
    let boards = boards.map(|b: &projects::Board| {
        json!({
            "nazev": b.project.nazev, "cast": b.part(), "termin": b.deadline(now),
            "hotovo": b.done, "zbyva": b.open.len(),
        })
    });
    let from = Range::Dnes.start(now);
    let times = tools.tracking.totals(from, now);
    let events = tools.agenda.on(day, day + DAYS - 1).into_iter().map(|e| {
        let mut event = json!({
            "den": capital(&day_words(e.day().max(day), now)), "cas": e.hours(),
            "nazev": e.title(), "misto": e.place,
        });
        // Událost z Protonu Luna měnit neumí, telefon ji pozná podle chybějícího označení.
        if !e.foreign {
            event["uid"] = e.uid.into();
            event["zacatek"] = e.start.into();
            event["konec"] = e.end.into();
            event["cely_den"] = e.all_day.into();
            event["opakuje"] = e.repeats.into();
        }
        event
    });
    json!({
        "dnes": day,
        "kalendar": events.collect::<Vec<_>>(),
        "ukoly": tasks.collect::<Vec<_>>(),
        "navyky": habits.collect::<Vec<_>>(),
        "projekty": boards.collect::<Vec<_>>(),
        "meri": tools.tracking.running().map(|s| s.co),
        "cas": times.iter().map(|(co, s)| json!({ "co": co, "delka": short_length(*s) }))
            .collect::<Vec<_>>(),
    })
}

pub fn change(tools: &Tools, change: Change, now: Now) -> Result<String> {
    tools.by_hand(|tools| match change {
        Change::Hotovo { id, den } => {
            let all = tools.tasks.filtered(&Filter::default(), now);
            let same = all.iter().any(|t| t.od == id && t.termin == den);
            ensure!(
                same,
                crate::say!("úkol se mezitím změnil", "the task changed in the meantime")
            );
            tools.tasks.finish(id, now)
        }
        Change::Navyk(id) => {
            tools.habits.toggle(id, today(now))?;
            Ok(String::new())
        }
        Change::Udalost(form) => tools.agenda.fill(&form, now),
        Change::Zrus { uid, bylo, vse } => tools.agenda.cancel(&uid, bylo, vse),
        Change::Pridej(text) => {
            ensure!(
                text.chars().count() <= LONGEST_TEXT,
                crate::say!("úkol je příliš dlouhý", "the task is too long")
            );
            let text = text.trim();
            // „By Friday“ české čtení termínu nepozná. Anglické čtení se použije, jen když ho dá.
            let dated = |t: &str| crate::tasks::read(t, now).due.is_some();
            let english = crate::english::time(text).filter(|t| !dated(text) && dated(&t.text));
            tools.tasks.add(english.as_ref().map_or(text, |t| &t.text))
        }
        Change::Mer(what) if what.trim().is_empty() => {
            if tools.tracking.running().is_none() {
                bail!(crate::say!(
                    "teď se nic neměří",
                    "nothing is being timed now"
                ));
            }
            tools.tracking.ask(&Ask::Stop, now)
        }
        Change::Mer(what) => tools.tracking.ask(&Ask::Start(what.trim().into()), now),
    })
}

pub async fn show(_: Paired, Shared(server): Shared<Server>) -> Response {
    answer(server, None).await
}

/// Vrátí rovnou i nový stav, telefon se nemusí ptát podruhé.
pub async fn edit(
    _: Paired,
    Shared(server): Shared<Server>,
    Json(asked): Json<Change>,
) -> Response {
    answer(server, Some(asked)).await
}

async fn answer(server: Server, asked: Option<Change>) -> Response {
    let work = move || -> Result<Value> {
        let now = Now::local();
        let said = match asked {
            Some(asked) => change(&server.tools, asked, now)?,
            None => String::new(),
        };
        let mut all = overview(&server.tools, now);
        all["zprava"] = said.into();
        Ok(all)
    };
    match crate::reply::spawn_blocking(work).await {
        Ok(Ok(all)) => Json(all).into_response(),
        Ok(Err(e)) => refuse(StatusCode::CONFLICT, &format!("{e:#}")),
        Err(_) => refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::reply::Text("plán se nepodařilo přečíst", "the plan could not be read").now(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{habits, tools::tests::fake_tools};

    #[test]
    fn an_english_deadline_typed_into_the_plan_is_read() {
        let (tools, _) = fake_tools("telefon-plan-anglicky");
        let now = Now::parse("2026-12-23 10:00:00").unwrap();
        for text in ["call the accountant by Friday", "koupit mléko do pátku"] {
            change(&tools, Change::Pridej(text.into()), now).unwrap();
        }
        // Bez termínu zůstane věta, jak zazněla.
        change(&tools, Change::Pridej("buy the Today paper".into()), now).unwrap();
        let all = overview(&tools, now);
        let tasks = all["ukoly"].as_array().unwrap();
        let task = |title: &str| {
            let found = tasks.iter().find(|t| t["text"] == title);
            found.unwrap_or_else(|| panic!("{title}: {tasks:?}"))
        };
        assert_eq!(
            task("call the accountant")["termin"],
            task("koupit mléko")["termin"]
        );
    }

    #[test]
    fn plan_can_be_seen_and_changed() {
        let (tools, _) = fake_tools("telefon-plan");
        let now = Now::local();
        let act = |body: &str| change(&tools, serde_json::from_str(body).unwrap(), now);
        let said = act(r#"{"pridej":"důležitý úkol: zavolat účetní do zítřka, projekt Daně"}"#);
        assert!(said.unwrap().contains("Přidávám úkol"));
        act(r#"{"pridej":"koupit mléko"}"#).unwrap();
        let new = habits::Ask::New("běhat".into());
        tools.habits.ask(&new, now).unwrap();
        act(r#"{"mer":"faktury"}"#).unwrap();

        let all = overview(&tools, now);
        assert_eq!(all["ukoly"].as_array().unwrap().len(), 2);
        assert_eq!(all["ukoly"][0]["termin"], "zítra");
        assert_eq!(all["ukoly"][0]["projekt"], "Daně");
        assert_eq!(all["meri"], "faktury");
        assert_eq!(all["navyky"][0]["dnes"], false);

        let (id, day) = (&all["ukoly"][0]["id"], &all["ukoly"][0]["den"]);
        let tick = |day: &str| act(&format!(r#"{{"hotovo":{{"id":{id},"den":{day}}}}}"#));
        assert!(tick("1").is_err());
        tick(&day.to_string()).unwrap();
        act(&format!(r#"{{"navyk":{}}}"#, all["navyky"][0]["id"])).unwrap();
        act(r#"{"mer":""}"#).unwrap();
        let all = overview(&tools, now);
        assert_eq!(all["ukoly"].as_array().unwrap().len(), 1);
        assert_eq!(all["navyky"][0]["dnes"], true);
        assert_eq!(all["meri"], Value::Null);
        assert!(act(r#"{"mer":""}"#).is_err());
        assert!(act(r#"{"hotovo":{"id":1,"den":null}}"#).is_err());
        assert!(serde_json::from_str::<Change>(r#"{"smaz":1}"#).is_err());

        let at = (today(now) + 1) * 86400 + 10 * 3600;
        let new = format!(
            r#"{{"udalost":{{"nazev":"Zubař","misto":"","zacatek":{at},"konec":{},"cely_den":false,"opakovat":"tydne"}}}}"#,
            at + 3600
        );
        assert!(act(&new).unwrap().contains("Zubař"));
        let all = overview(&tools, now);
        let event = &all["kalendar"][0];
        assert_eq!(
            (&event["zacatek"], &event["opakuje"]),
            (&at.into(), &true.into())
        );
        assert_eq!(all["kalendar"].as_array().unwrap().len(), 2);
        let cancel = |whole: bool| {
            act(&format!(
                r#"{{"zrus":{{"uid":{},"bylo":{at},"vse":{whole}}}}}"#,
                event["uid"]
            ))
        };
        cancel(false).unwrap();
        assert_eq!(
            overview(&tools, now)["kalendar"].as_array().unwrap().len(),
            1
        );
        assert!(cancel(true).is_err(), "tenhle den už v kalendáři není");
        // Změna z telefonu jde vrátit hlasem.
        tools.run(&crate::tools::Action::Undo).unwrap();
        cancel(true).unwrap();
        assert!(
            overview(&tools, now)["kalendar"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
