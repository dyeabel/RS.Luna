//! Dřívější rozhovory v telefonu. Číst a mazat je smí každý spárovaný telefon, stejně jako okno.

use anyhow::{Context, Result};
use axum::{
    Json,
    extract::{Path as Url, Query, State as Shared},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Line, Order, Paired, Server, refuse};
use crate::{
    clock::Now,
    feed::{Entry, Kind},
    history::{self, labels},
    markdown,
    tools::Tools,
};

/// Kolik rozhovorů seznam ukáže. Starší najde hledání.
const TALKS: usize = 200;
/// Kolik posledních zpráv z jednoho rozhovoru telefon dostane.
const MESSAGES: usize = 300;

#[derive(Deserialize)]
pub struct Search {
    #[serde(default)]
    hledej: String,
}

#[derive(Deserialize)]
pub struct Until {
    /// Poslední událost, která telefon zajímá. Další už mu přišly rovnou.
    #[serde(rename = "do")]
    last: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Change {
    Nova {},
    /// Pokračovat u počítače.
    Predej {},
    /// Pokračovat ve starším rozhovoru.
    Navaz(i64),
    Smaz(i64),
    Prejmenuj {
        id: i64,
        nazev: String,
    },
    Pripni {
        id: i64,
        ano: bool,
    },
}

fn list(tools: &Tools, search: &str, now: Now) -> Result<Value> {
    let all = history::listed(&tools.db, search)?;
    let shown = all.iter().take(TALKS).map(|talk| {
        let (at, age) = (Now::from_stamp(talk.until), history::age(talk, now));
        let when = match age {
            "Dnes" | "Včera" | "Today" | "Yesterday" => at.time(), // jen česky: popisky stáří
            _ if at.year == now.year => at.day_and_month(),
            _ => format!("{} {}", at.day_and_month(), at.year),
        };
        let mut row = json!({
            "id": talk.id(),
            "nazev": talk.name,
            "skupina": history::group(talk, now),
            "kdy": when,
            "pripnuto": talk.pinned,
        });
        // Kde to zaznělo: text před slovem, slovo a text za ním.
        if let Ok(Some(found)) = history::found(&tools.db, talk, search) {
            row["ukazka"] = json!([found.before, found.word, found.after]);
        }
        row
    });
    Ok(json!({
        "rozhovory": shown.collect::<Vec<_>>(),
        "dalsich": all.len().saturating_sub(TALKS),
        "uklada": tools.db.store().get().zaznam,
    }))
}

fn message(entry: &Entry) -> Option<Value> {
    let mut message = json!({ "text": entry.text, "cas": entry.time });
    match entry.kind {
        Kind::User | Kind::Phone => message["typ"] = "vy".into(),
        Kind::Luna => {
            message["typ"] = "jarvis".into();
            if entry.by_claude {
                message["kdo"] = "Claude".into();
            }
            if entry.formatted {
                message["bloky"] = json!(markdown::parse(&entry.text));
                message["text"] = markdown::plain(&entry.text).into();
            }
        }
        Kind::Picture => {
            // Soubor mohl uživatel mezitím smazat.
            message["obrazek"] = history::event_of(entry.picture.as_ref()?).into();
            message["typ"] = "obrazek".into();
        }
        _ => return None,
    }
    Some(message)
}

fn talk(tools: &Tools, id: i64, last: Option<i64>) -> Result<Value> {
    let mut talk = history::find(&tools.db, id)?;
    if let Some(last) = last {
        talk.parts.retain(|part| part.0 <= last);
        talk.parts.iter_mut().for_each(|p| p.1 = p.1.min(last));
    }
    let entries = history::read(&tools.db, &talk)?;
    let mut all: Vec<Value> = entries.iter().filter_map(message).collect();
    all.drain(..all.len().saturating_sub(MESSAGES));
    Ok(json!({ "nazev": talk.name, "zpravy": all }))
}

fn change(server: &Server, line: Line, change: Change) -> Result<Value> {
    let db = &server.tools.db;
    match change {
        Change::Nova {} => {
            server.send(line, Order::NewTalk);
        }
        Change::Predej {} => {
            server.send(line, Order::ToComputer);
        }
        Change::Navaz(id) => {
            history::find(db, id)?;
            server.send(line, Order::Resume(id));
        }
        Change::Prejmenuj { id, nazev } => {
            labels::rename(db, &history::find(db, id)?, &nazev)?;
        }
        Change::Pripni { id, ano } => labels::pin(db, &history::find(db, id)?, ano)?,
        Change::Smaz(id) => {
            let talk = history::find(db, id)?;
            let live = history::live(db)? == Some(id);
            history::forget(db, &talk)?;
            // Smazaný rozhovor nesmí zůstat ani v tom, na co Luna navazuje.
            if live {
                server.send(line, Order::NewTalk);
            }
        }
    }
    Ok(json!({}))
}

async fn work(job: impl FnOnce() -> Result<Value> + Send + 'static) -> Response {
    let done = crate::reply::spawn_blocking(job).await;
    match done.context(crate::say!(
        "historie se nepodařila přečíst",
        "the history could not be read"
    )) {
        Ok(Ok(all)) => Json(all).into_response(),
        Ok(Err(e)) | Err(e) => refuse(StatusCode::CONFLICT, &format!("{e:#}")),
    }
}

pub async fn show(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Query(search): Query<Search>,
) -> Response {
    work(move || {
        let mut all = list(&server.tools, &search.hledej, Now::local())?;
        // Jestli se rozhovor vede odsud a který právě běží, aby šel převzít nebo předat.
        all["tady"] = line.is_here().into();
        all["ziva"] = history::live(&server.tools.db)?.into();
        Ok(all)
    })
    .await
}

pub async fn read(
    _: Paired,
    Shared(server): Shared<Server>,
    Url(id): Url<i64>,
    Query(until): Query<Until>,
) -> Response {
    work(move || talk(&server.tools, id, until.last)).await
}

pub async fn edit(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Json(asked): Json<Change>,
) -> Response {
    work(move || change(&server, line, asked)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::fake_tools;

    #[test]
    fn talks_can_be_listed_and_read() {
        let (tools, _) = fake_tools("telefon-historie");
        let now = Now::local();
        let at = now.stamp();
        tools
            .db
            .record_at(at - 86_400 * 9, "uživatel", "jaké bude počasí");
        tools.db.record_at(at - 86_400 * 9, "Luna", "Slunečno.");
        tools.db.record_shown(at, "uživatel", "jak na to", None);
        let shown = Some("Stačí **dva** kroky.");
        tools
            .db
            .record_shown(at, "Claude", "Stačí dva kroky.", shown);
        let png = std::env::temp_dir().join(format!("luna-historie-{}.png", std::process::id()));
        std::fs::write(&png, b"png").unwrap();
        let path = png.to_str();
        tools.db.record_shown(at, history::PICTURE, "hroch", path);

        let all = list(&tools, "", now).unwrap();
        let talks = all["rozhovory"].as_array().unwrap();
        assert_eq!(talks.len(), 2, "{all}");
        assert_eq!(
            (&talks[0]["nazev"], &talks[0]["skupina"]),
            (&json!("Jak na to"), &json!("Dnes"))
        );
        let found = &list(&tools, "počasí", now).unwrap()["rozhovory"][0];
        assert_eq!(found["id"], talks[1]["id"]);
        assert_eq!(found["ukazka"], json!(["jaké bude ", "počasí", ""]));

        let id = talks[0]["id"].as_i64().unwrap();
        let whole = talk(&tools, id, None).unwrap();
        let said = whole["zpravy"].as_array().unwrap();
        assert_eq!(said.len(), 3, "{whole}");
        assert_eq!(
            (&said[1]["text"], &said[1]["kdo"]),
            (&json!("Stačí dva kroky."), &json!("Claude"))
        );
        assert!(said[1]["bloky"].is_array());
        let event = said[2]["obrazek"].as_i64().unwrap();
        assert_eq!(history::picture(&tools.db, event).unwrap(), b"png");
        // Obyčejná věta se jako obrázek stáhnout nedá.
        assert!(history::picture(&tools.db, id).is_none());
        std::fs::remove_file(&png).unwrap();
        assert!(history::picture(&tools.db, event).is_none());

        let part = talk(&tools, id, Some(id)).unwrap();
        assert_eq!(part["zpravy"].as_array().unwrap().len(), 1);
        assert!(talk(&tools, 9999, None).is_err());
    }

    /// Stejný soubor ukazuje aplikaci v emulátoru `android/zkouska/zkouska.py`.
    #[test]
    fn phone_is_tried_with_what_it_really_gets() {
        let (tools, _) = fake_tools("telefon-historie-vzor");
        let now = Now::local();
        let say = |days: i64, kind, text, shown| {
            tools
                .db
                .record_shown(now.stamp() - days * 86_400, kind, text, shown);
        };
        let steps = "Stačí **dva kroky**:\n\n1. Otevřete složku.\n2. Spusťte `git pull`.";
        say(3, "uživatel", "nakresli hrocha", None);
        say(3, "Luna", "Obrázek je hotový.", None);
        say(0, "uživatel", "jak si vezmu změny z gitu", None);
        say(0, "Claude", "Stačí dva kroky.", Some(steps));
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/android/zkouska/historie.json");
        let mut all = json!({});
        for (number, row) in ["5", "6"].iter().zip(
            list(&tools, "", now).unwrap()["rozhovory"]
                .as_array()
                .unwrap(),
        ) {
            let mut one = row.clone();
            let mut said =
                talk(&tools, row["id"].as_i64().unwrap(), None).unwrap()["zpravy"].take();
            for message in said.as_array_mut().unwrap() {
                message.as_object_mut().unwrap().remove("cas");
            }
            one.as_object_mut().unwrap().remove("id");
            one["kdy"] = if *number == "5" {
                "10:15"
            } else {
                "23. prosince"
            }
            .into();
            one["zpravy"] = said;
            all[*number] = one;
        }
        let picture = json!({ "typ": "obrazek", "text": "hroch", "obrazek": 77 });
        all["6"]["zpravy"].as_array_mut().unwrap().push(picture);
        if std::env::var_os("LUNA_ZAPSAT").is_some() {
            std::fs::write(file, serde_json::to_string_pretty(&all).unwrap() + "\n").unwrap();
        }
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(kept, all, "přepište soubor s LUNA_ZAPSAT=1");
    }
}
