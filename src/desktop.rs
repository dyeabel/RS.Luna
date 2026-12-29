//! Propojení s aplikací Claude Desktop.
//!
//! Claude Desktop spustí `luna mcp` a mluví s ním protokolem MCP. Ten proces sám nic
//! neumí, každé volání předá pojmenovanou rourou běžící Luně. Ta ho posoudí stejnými
//! pravidly jako vlastní povely a na citlivější akci se zeptá uživatele.
//!
//! Opačným směrem jde [`open`]: předvyplní v Claudovi nový rozhovor. Odešle ho až uživatel.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    sync::{mpsc, oneshot},
};

use crate::{
    assistant::Input,
    matcher::normalize,
    policy::Rule,
    settings::Store,
    tools::{self, Action, Tools},
};

/// Verze protokolu bez úvodního `initialize`, ty další ho ještě mají.
const NEW: &str = "2026-07-28";
pub(crate) const OLD: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Nejdelší volání. Úkol ani poznámka delší nebývá.
const LONGEST: u64 = 64 * 1024;
/// Kolik znaků se ještě vejde do odkazu, delší text jde přes schránku.
const LONGEST_LINK: usize = 6000;

/// Nástroje pro Claude Desktop. `true` = nic nemění.
///
/// Obrazovka, schránka, příkazy, vypnutí ani historie rozhovorů mezi nimi schválně nejsou.
const OFFERED: &[(&str, bool)] = &[
    ("list_tasks", true),
    ("add_task", false),
    ("change_task", false),
    ("task_done", false),
    ("planner", false),
    ("read_notes", true),
    ("add_note", false),
    ("list_reminders", true),
    ("set_reminder", false),
    ("cancel_reminder", false),
    ("set_timer", false),
    ("weather", true),
    ("system_status", true),
    ("open_app", false),
    ("open_url", false),
    ("open_folder", false),
    ("open_file", false),
    ("window", false),
    ("volume", false),
    ("media", false),
];

// jen česky: popis pro Claudovo okno
const ABOUT: &str = "Luna je česká hlasová asistentka na tomto počítači. Drží uživateli úkoly, \
    návyky, projekty, měření času, poznámky a připomínky a umí otevírat aplikace a soubory. \
    Zapisuj česky. Citlivější akci si Luna nechá potvrdit od uživatele sama.";

/// Zapisuje jen do plánu uživatele a jde to vrátit, takže stačí svolení v Claude Desktop.
/// Na zbytek se Luna ptá, jako by akci mohl podstrčit text z webu.
fn is_planning(action: &Action) -> bool {
    if let Action::EditTask { change, .. } = action {
        return !crate::tasks::loses(change);
    }
    matches!(
        action,
        Action::AddTask(_)
            | Action::TaskDone(_)
            | Action::Habit(_)
            | Action::Project(_)
            | Action::Time(_)
            | Action::Note(_)
            | Action::Remind { .. }
    )
}

#[derive(Serialize, Deserialize)]
struct Call {
    name: String,
    input: Value,
}

#[derive(Serialize, Deserialize)]
struct Answer {
    text: String,
    failed: bool,
}

/// Otázka na uživatele kvůli akci z Claude Desktop. Zahozená odpověď znamená ne.
pub struct Asking {
    pub question: String,
    pub note: String,
    pub firm: bool,
    pub answer: oneshot::Sender<bool>,
}

/// Provede volání z Claude Desktop v běžící Luně.
async fn handle(call: Call, tools: &Arc<Tools>, inputs: &mpsc::UnboundedSender<Input>) -> Answer {
    let done = async {
        ensure!(
            OFFERED.iter().any(|(name, _)| *name == call.name),
            crate::reply::Text(
                "tenhle nástroj Claude Desktop použít nesmí",
                "Claude Desktop must not use this tool"
            )
            .now()
        );
        let action = Action::from_call(&call.name, &call.input)?;
        let (judge, judged) = (Arc::clone(tools), action.clone());
        // Na svolení se Luna ptá sama, jazykem aplikace.
        let lang = tools.db.store().get().jazyk;
        let rule = crate::reply::scope(lang, async move {
            crate::reply::spawn_blocking(move || judge.rule(&judged, !is_planning(&judged))).await
        })
        .await?;
        if let Rule::Ask(question) | Rule::Firm(question) = &rule {
            let (answer, reply) = oneshot::channel();
            let asking = Asking {
                question: crate::reply::within(lang, || {
                    crate::say!(
                        "Žádá o to Claude Desktop. {question}",
                        "Claude Desktop is asking for this. {question}"
                    )
                }),
                note: action.consent_note(question),
                firm: matches!(rule, Rule::Firm(_)),
                answer,
            };
            let _ = inputs.send(Input::Desktop(asking));
            ensure!(
                reply.await == Ok(true),
                crate::reply::Text(
                    "uživatel to nepovolil, nebo Luna právě dělala něco jiného",
                    "the user did not allow it, or Luna was doing something else"
                )
                .now()
            );
        }
        let tools = Arc::clone(tools);
        crate::reply::spawn_blocking(move || tools.run_for("Claude Desktop", &action)).await?
    };
    match done.await {
        Ok(text) => Answer {
            text,
            failed: false,
        },
        Err(e) => Answer {
            text: crate::say!("Nepovedlo se: {e:#}", "It failed: {e:#}"),
            failed: true,
        },
    }
}

/// Jedno volání na jedno spojení.
async fn talk(
    pipe: impl AsyncRead + AsyncWrite + Unpin,
    tools: Arc<Tools>,
    inputs: mpsc::UnboundedSender<Input>,
) -> Result<()> {
    let mut line = String::new();
    let mut pipe = BufReader::new(pipe);
    let mut start = (&mut pipe).take(LONGEST);
    tokio::time::timeout(Duration::from_secs(5), start.read_line(&mut line)).await??;
    let answer = match serde_json::from_str(&line) {
        Ok(call) => handle(call, &tools, &inputs).await,
        Err(e) => Answer {
            text: crate::say!("nesrozumitelné volání: {e}", "unintelligible call: {e}"),
            failed: true,
        },
    };
    let mut out = serde_json::to_string(&answer)?;
    out.push('\n');
    pipe.write_all(out.as_bytes()).await?;
    pipe.flush().await?;
    // Zavřená roura by nepřečtenou odpověď zahodila.
    let _ = tokio::time::timeout(Duration::from_secs(5), pipe.read_u8()).await;
    Ok(())
}

/// Každý uživatel Windows má svoji Lunu.
#[cfg(windows)]
fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\Luna-{user}")
}

/// Čeká na Claude Desktop, dokud je propojení v nastavení zapnuté.
#[cfg(windows)]
pub async fn listen(store: Store, tools: Arc<Tools>, inputs: mpsc::UnboundedSender<Input>) {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = pipe_name();
    let mut waiting = None;
    let mut failed = false;
    loop {
        if !store.get().claude_desktop {
            waiting = None;
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        }
        let pipe = match waiting.take() {
            Some(pipe) => pipe,
            None => match ServerOptions::new()
                .reject_remote_clients(true)
                .first_pipe_instance(true)
                .create(&name)
            {
                Ok(pipe) => pipe,
                Err(e) => {
                    if !failed {
                        crate::problem!(
                            "propojení s Claude Desktop: {e}";
                            "connection to Claude Desktop: {e}"
                        );
                    }
                    failed = true;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            },
        };
        failed = false;
        // Občas se podívá, jestli uživatel propojení nevypnul.
        match tokio::time::timeout(Duration::from_millis(500), pipe.connect()).await {
            Err(_) => waiting = Some(pipe),
            Ok(Err(_)) => {}
            Ok(Ok(())) => {
                // Další roura vznikne dřív, než se tahle obslouží, jinak by jméno zmizelo.
                waiting = ServerOptions::new()
                    .reject_remote_clients(true)
                    .create(&name)
                    .ok();
                let (tools, inputs) = (Arc::clone(&tools), inputs.clone());
                // bez odpovědi: server pro Claude Desktop
                tokio::spawn(async move {
                    if let Err(e) = talk(pipe, tools, inputs).await {
                        crate::problem!(
                            "volání z Claude Desktop: {e:#}";
                            "call from Claude Desktop: {e:#}"
                        );
                    }
                });
            }
        }
    }
}

/// Předá volání běžící Luně.
#[cfg(windows)]
async fn pass_on(call: Call) -> Result<Answer> {
    use tokio::net::windows::named_pipe::ClientOptions;
    /// Všechny roury jsou zrovna obsazené.
    const BUSY: i32 = 231;
    let name = pipe_name();
    let mut tries = 0;
    let pipe = loop {
        match ClientOptions::new().open(&name) {
            Ok(pipe) => break pipe,
            Err(e) if e.raw_os_error() == Some(BUSY) && tries < 20 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(_) => anyhow::bail!(
                crate::reply::Text(
                    "Luna neběží, nebo má propojení s Claude Desktop vypnuté. Zapíná se v okně \
                     Luny, záložka Přehled.",
                    "Luna is not running, or its connection with Claude Desktop is off. Turn it on \
                     in Luna's window, on the Overview tab."
                )
                .now()
            ),
        }
    };
    let mut pipe = BufReader::new(pipe);
    let mut line = serde_json::to_string(&call)?;
    line.push('\n');
    pipe.write_all(line.as_bytes()).await?;
    let mut answer = String::new();
    pipe.read_line(&mut answer).await?;
    serde_json::from_str(&answer)
        .context(crate::reply::Text("Luna neodpověděla", "Luna did not answer").now())
}

/// Nástroje ve tvaru MCP.
fn offered() -> Vec<Value> {
    let all: Vec<Value> = tools::definitions().iter().map(|t| json!(t)).collect();
    let one = |(name, reads): &(&str, bool)| {
        let tool = all.iter().find(|t| t["name"] == *name)?;
        Some(json!({
            "name": name,
            "description": tool["description"],
            "inputSchema": tool["input_schema"],
            "annotations": {"readOnlyHint": reads},
        }))
    };
    OFFERED.iter().filter_map(one).collect()
}

/// Odpoví na jednu zprávu protokolu. `None` = oznámení, odpověď nečeká.
async fn respond<F: Future<Output = Result<Answer>>>(
    message: &Value,
    pass_on: impl FnOnce(Call) -> F,
) -> Option<Value> {
    let id = message.get("id").filter(|id| !id.is_null())?;
    let error = |code: i32, text: &str, data: Value| {
        let mut error = json!({"code": code, "message": text});
        if !data.is_null() {
            error["data"] = data;
        }
        Some(json!({"jsonrpc": "2.0", "id": id, "error": error}))
    };
    // Odpověď na něco, co jsme neposlali.
    let method = message["method"].as_str()?;
    let params = &message["params"];
    let version = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    if let Some(asked) = version
        && asked != NEW
    {
        let data = json!({"supported": [NEW], "requested": asked});
        return error(-32022, "Unsupported protocol version", data);
    }
    let server = json!({"name": "Luna", "version": env!("CARGO_PKG_VERSION")});
    let mut result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = OLD.iter().find(|v| **v == asked).unwrap_or(&OLD[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": server,
                "instructions": ABOUT,
            })
        }
        "server/discover" => json!({
            "supportedVersions": [NEW],
            "capabilities": {"tools": {}},
            "instructions": ABOUT,
            "ttlMs": 3_600_000,
            "cacheScope": "private",
        }),
        "ping" => json!({}),
        "tools/list" => json!({
            "tools": offered(),
            "ttlMs": 3_600_000,
            "cacheScope": "private",
        }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            if !OFFERED.iter().any(|(n, _)| *n == name) {
                return error(-32602, &format!("Unknown tool: {name}"), Value::Null);
            }
            let input = match &params["arguments"] {
                Value::Null => json!({}),
                input => input.clone(),
            };
            let call = Call {
                name: name.into(),
                input,
            };
            let answer = pass_on(call).await.unwrap_or_else(|e| Answer {
                text: format!("{e:#}"),
                failed: true,
            });
            json!({
                "content": [{"type": "text", "text": answer.text}],
                "isError": answer.failed,
            })
        }
        _ => return error(-32601, "Method not found", Value::Null),
    };
    if method != "initialize" {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server});
    }
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// `luna mcp`: na výstup smí jen zprávy protokolu, každá na svém řádku.
#[cfg(windows)]
pub async fn serve() -> Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let (answers, mut ready) = mpsc::unbounded_channel::<Value>();
    // bez odpovědi: jen zapisuje odpovědi protokolu
    let writer = tokio::spawn(async move {
        let mut out = tokio::io::stdout();
        while let Some(answer) = ready.recv().await {
            out.write_all(format!("{answer}\n").as_bytes()).await?;
            out.flush().await?;
        }
        anyhow::Ok(())
    });
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let answers = answers.clone();
        // Čekání na souhlas nesmí zdržet další zprávy.
        // bez odpovědi: požadavky od Claude Desktop, rozhovor to není
        tokio::spawn(async move {
            let answer = match serde_json::from_str(&line) {
                Ok(message) => respond(&message, pass_on).await,
                Err(_) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {"code": -32700, "message": "Parse error"},
                })),
            };
            if let Some(answer) = answer {
                let _ = answers.send(answer);
            }
        });
    }
    drop(answers);
    // Kdo už neposlouchá, tomu se nedopovídá.
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
    Ok(())
}

/// Co vložit do nastavení Claude Desktop.
pub fn config() -> Result<String> {
    let program = std::env::current_exe()?;
    let server = json!({"command": program, "args": ["mcp"]});
    Ok(serde_json::to_string_pretty(
        &json!({"mcpServers": {"luna": server}}),
    )?)
}

/// Odkaz, který v Claude Desktop otevře nový rozhovor s rozepsanou zprávou.
fn link(text: &str) -> String {
    let mut out = String::from("claude://claude.ai/new?q=");
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte.into());
            }
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

/// Připraví text v aplikaci Claude. Nic se neodešle, dokud to neudělá uživatel.
pub fn open(tools: &Tools, text: &str) -> Result<String> {
    let link = link(text);
    if link.len() <= LONGEST_LINK {
        tools.open_link(&link)?;
        return Ok(crate::reply::Text(
            "Máte to připravené v Claudovi, stačí odeslat.",
            "It is ready for you in Claude, just send it.",
        )
        .now()
        .into());
    }
    tools.run(&Action::Copy(text.into()))?;
    tools.open_link("claude://claude.ai/new")?;
    Ok(crate::reply::Text(
        "Je to dlouhé, tak je to ve schránce. V Claudovi to vložte.",
        "It is long, so it is in the clipboard. Paste it into Claude.",
    )
    .now()
    .into())
}

/// „Pošli to do Clauda“, „otevři to v Claude Desktop“ = `Some(None)`, poslední odpověď.
/// „Napiš do Clauda, ať…“ = `Some(Some(text))`.
pub fn wanted(text: &str) -> Option<Option<String>> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let is = |w: &String, any: &[&str]| any.contains(&w.as_str());
    let name = words.iter().take(8).position(|w| {
        ["claud", "klaud", "klod", "cloud", "kloud"]
            .iter()
            .any(|n| w.starts_with(n))
    })?;
    // „Zeptej se Clauda“ vyřizuje Luna sama, tady jde o místo: „do Clauda“, „v Claudovi“.
    let mut before = name;
    if before > 0 && words[before - 1].starts_with("aplikac") {
        before -= 1;
    }
    if before == 0 || !is(&words[before - 1], &["do", "v", "ve"]) {
        return None;
    }
    let lead = &words[..before - 1];
    let send = [
        "posli",
        "poslat",
        "presun",
        "predej",
        "prenes",
        "hod",
        "dej",
        "otevri",
        "otevrit",
        "napis",
        "napsat",
        "vloz",
        "pokracuj",
        "pokracovat",
        "pokracujme",
    ];
    if !lead.iter().any(|w| is(w, &send)) {
        return None;
    }
    let mut after = name + 1;
    while words
        .get(after)
        .is_some_and(|w| is(w, &["desktop", "prosim"]))
    {
        after += 1;
    }
    let rest = raw[after..].join(" ");
    if !rest.is_empty() {
        return Some(Some(rest));
    }
    // „Pošli do Clauda soubor“ a podobně by poslalo něco jiného, než uživatel myslel.
    let known = [
        "to",
        "tohle",
        "toto",
        "tuhle",
        "odpoved",
        "rozhovor",
        "s",
        "tim",
        "v",
        "tom",
        "mi",
        "luno",
        "luna",
        "prosim",
        "muzes",
        "teda",
        "tak",
        "a",
        "ted",
        "konverzaci",
        "nas",
    ];
    lead.iter()
        .all(|w| is(w, &send) || is(w, &known))
        .then_some(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::fake_tools;

    async fn answer(message: Value) -> Option<Value> {
        respond(&message, |call| async move {
            Ok(Answer {
                text: format!("{} {}", call.name, call.input),
                failed: false,
            })
        })
        .await
    }

    #[tokio::test]
    async fn both_protocol_versions_work() {
        let old = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {}}});
        let old = answer(old).await.unwrap();
        assert_eq!(old["result"]["protocolVersion"], "2025-06-18");
        let meta = |v: &str| json!({"io.modelcontextprotocol/protocolVersion": v});
        let new = json!({"jsonrpc": "2.0", "id": "a", "method": "server/discover",
            "params": {"_meta": meta(NEW)}});
        let new = answer(new).await.unwrap();
        assert_eq!(new["id"], "a");
        assert_eq!(new["result"]["supportedVersions"], json!([NEW]));
        assert_eq!(new["result"]["resultType"], "complete");
        let odd = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list",
            "params": {"_meta": meta("1900-01-01")}});
        assert_eq!(answer(odd).await.unwrap()["error"]["code"], -32022);
        let unknown = json!({"jsonrpc": "2.0", "id": 1, "method": "prompts/list"});
        assert_eq!(answer(unknown).await.unwrap()["error"]["code"], -32601);
        let notice = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert_eq!(answer(notice).await, None);
    }

    #[tokio::test]
    async fn only_offered_tools_are_listed_and_called() {
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        let list = answer(list).await.unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), OFFERED.len());
        for tool in tools {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
            assert!(tool["description"].is_string());
        }
        let call = |name: &str| {
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": name, "arguments": {"text": "x"}}})
        };
        let done = answer(call("add_task")).await.unwrap();
        assert_eq!(
            done["result"]["content"][0]["text"],
            r#"add_task {"text":"x"}"#
        );
        for name in ["run_command", "read_clipboard", "search_history", "power"] {
            assert_eq!(
                answer(call(name)).await.unwrap()["error"]["code"],
                -32602,
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn plan_is_written_at_once_but_the_rest_needs_consent() {
        let (tools, fake) = fake_tools("claude-desktop");
        let tools = Arc::new(tools);
        let (inputs, mut asked) = mpsc::unbounded_channel();
        let call = |name: &str, input: Value| Call {
            name: name.into(),
            input,
        };
        let done = handle(
            call("add_task", json!({"text": "zavolat účetní do pátku"})),
            &tools,
            &inputs,
        )
        .await;
        assert!(!done.failed, "{}", done.text);
        assert_eq!(tools.tasks.count(), 1);
        for consent in [false, true] {
            let answers = async {
                let Some(Input::Desktop(asking)) = asked.recv().await else {
                    panic!("nezeptala se");
                };
                assert!(
                    asking.question.contains("Claude Desktop"),
                    "{}",
                    asking.question
                );
                let _ = asking.answer.send(consent);
            };
            let page = call("open_url", json!({"url": "https://example.com"}));
            let (done, ()) = tokio::join!(handle(page, &tools, &inputs), answers);
            assert_eq!(done.failed, !consent, "{}", done.text);
            assert_eq!(fake.0.lock().unwrap().is_empty(), !consent);
        }
        // Smazání a přejmenování úkolu si nechá potvrdit, důležitost ne.
        let change = |to: &str| call("change_task", json!({"task": "účetní", "change": to}));
        let done = handle(change("důležité"), &tools, &inputs).await;
        assert!(!done.failed, "{}", done.text);
        for to in ["smazat", "důležité, přejmenuj na nic"] {
            let refuse = async {
                let Some(Input::Desktop(asking)) = asked.recv().await else {
                    panic!("nezeptala se");
                };
                let _ = asking.answer.send(false);
            };
            let (done, ()) = tokio::join!(handle(change(to), &tools, &inputs), refuse);
            assert!(done.failed && tools.tasks.count() == 1, "{to}");
        }
        // Ani upravený klient se k ostatním nástrojům nedostane.
        let command = json!({"command": "dir", "purpose": "x"});
        let done = handle(call("run_command", command), &tools, &inputs).await;
        assert!(done.failed);
    }

    #[test]
    fn sentences_for_the_claude_app() {
        for text in [
            "Pošli to do Clauda",
            "Luno, otevři to v Claude Desktop",
            "Pokračuj v tom v aplikaci Claude",
            "Přenes tuhle odpověď do Clauda prosím",
        ] {
            assert_eq!(wanted(text), Some(None), "{text}");
        }
        assert_eq!(
            wanted("Napiš do Clauda, ať mi vysvětlí monády"),
            Some(Some("ať mi vysvětlí monády".into()))
        );
        for text in [
            "Zeptej se Clauda na počasí",
            "Otevři Claude",
            "Zavři Clauda",
            "Co je v Claudovi nového?",
            "Pošli do Clauda",
            "Nahraj to do cloudu",
        ] {
            let empty = text == "Pošli do Clauda";
            assert_eq!(wanted(text), empty.then_some(None), "{text}");
        }
    }

    #[test]
    fn link_carries_any_text() {
        assert_eq!(
            link("Ahoj, č&?"),
            "claude://claude.ai/new?q=Ahoj%2C%20%C4%8D%26%3F"
        );
    }

    /// Celá cesta přes rouru, tak jak ji použije Claude Desktop.
    #[cfg(windows)]
    #[tokio::test]
    async fn pipe_carries_a_call() {
        use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
        let name = format!(r"\\.\pipe\LunaTest-{}", std::process::id());
        let server = ServerOptions::new().create(&name).unwrap();
        let client = ClientOptions::new().open(&name).unwrap();
        let (tools, _) = fake_tools("claude-desktop-roura");
        let (inputs, _asked) = mpsc::unbounded_channel();
        server.connect().await.unwrap();
        // bez odpovědi: zkušební
        let serving = tokio::spawn(talk(server, Arc::new(tools), inputs));
        let mut client = BufReader::new(client);
        client
            .write_all(b"{\"name\":\"add_task\",\"input\":{\"text\":\"koupit chleba\"}}\n")
            .await
            .unwrap();
        let mut line = String::new();
        client.read_line(&mut line).await.unwrap();
        let answer: Answer = serde_json::from_str(&line).unwrap();
        assert!(
            !answer.failed && answer.text.contains("chleba"),
            "{}",
            answer.text
        );
        drop(client);
        serving.await.unwrap().unwrap();
    }
}
