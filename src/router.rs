//! Místní model (llama.cpp), který z volně řečené věty vybere jednu akci.
//!
//! Model jen vybírá. Co si není jisté, co má pojistka v [`guard`] za rizikové
//! nebo co na počítači nejde provést, dostane Claude.
//! V paměti karty je jen při používání: načte se při stisku klávesy a po
//! nastavené době nečinnosti se uvolní.

use std::{
    net::TcpListener,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{
    clock::Now,
    guard,
    local::Local,
    settings::{Settings, Store},
    tools::{Action, MediaKey, Volume},
};

const PROMPT: &str = include_str!("../model/zadani.txt");
const GRAMMAR: &str = include_str!("../model/gramatika.gbnf");
const LOAD_TIMEOUT: Duration = Duration::from_secs(90);
/// Déle se na načítání nečeká a větu dostane Claude.
const WAIT_FOR_LOAD: Duration = Duration::from_secs(8);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(4);
const RETRY_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// Není v paměti.
    Off,
    Loading,
    Ready,
    Failed,
}

struct Server {
    child: Option<Child>,
    port: u16,
    #[cfg(windows)]
    _job: Option<job::Job>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Inner {
    store: Store,
    http: reqwest::Client,
    phase: watch::Sender<Phase>,
    server: Mutex<Option<Server>>,
    last_used: Mutex<Instant>,
    failed_at: Mutex<Option<Instant>>,
    /// Běží hra, která potřebuje paměť karty víc?
    game: Box<dyn Fn() -> bool + Send + Sync>,
}

#[derive(Clone)]
pub struct Router(Arc<Inner>);

impl Router {
    pub fn new(store: Store, game: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner {
            store,
            // Místní spojení nesmí jít přes firemní proxy.
            http: reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("HTTP klient"),
            phase: watch::Sender::new(Phase::Off),
            server: Mutex::new(None),
            last_used: Mutex::new(Instant::now()),
            failed_at: Mutex::new(None),
            game: Box::new(game),
        }))
    }

    /// Připojí se k už běžícímu serveru. Pro testy.
    pub fn connected(store: Store, port: u16) -> Self {
        let router = Self::new(store, || false);
        *router.0.server.lock().unwrap() = Some(Server {
            child: None,
            port,
            #[cfg(windows)]
            _job: None,
        });
        router.0.phase.send_replace(Phase::Ready);
        router
    }

    pub fn phase(&self) -> Phase {
        *self.0.phase.borrow()
    }

    fn enabled(settings: &Settings) -> bool {
        settings.mistni_model
            && !settings.mistni_model_server.is_empty()
            && !settings.mistni_model_soubor.is_empty()
    }

    /// Začne načítat model na pozadí, pokud v paměti není.
    pub fn wake(&self) {
        *self.0.last_used.lock().unwrap() = Instant::now();
        let settings = self.0.store.get();
        if !settings.mistni_model_ve_hre && (self.0.game)() {
            return;
        }
        let recently_failed = self
            .0
            .failed_at
            .lock()
            .unwrap()
            .is_some_and(|at| at.elapsed() < RETRY_AFTER);
        if !Self::enabled(&settings) || recently_failed {
            return;
        }
        let starts = self.0.phase.send_if_modified(|p| {
            let starts = matches!(p, Phase::Off | Phase::Failed);
            if starts {
                *p = Phase::Loading;
            }
            starts
        });
        if starts {
            let router = self.clone();
            tokio::spawn(async move {
                if let Err(e) = router.load(&settings).await {
                    // Zastavení během načítání není chyba.
                    if router.phase() == Phase::Loading {
                        eprintln!("! místní model: {e:#}");
                        router.fail();
                    }
                }
            });
        }
    }

    async fn load(&self, settings: &Settings) -> Result<()> {
        let server = start(settings)?;
        let port = server.port;
        *self.0.server.lock().unwrap() = Some(server);
        let started = Instant::now();
        loop {
            {
                let mut server = self.0.server.lock().unwrap();
                let child = server
                    .as_mut()
                    .and_then(|s| s.child.as_mut())
                    .context("zastaveno")?;
                if let Some(status) = child.try_wait()? {
                    bail!(
                        "llama-server skončil ({status}), asi chybí paměť karty nebo nesedí cesta"
                    );
                }
            }
            let health = self
                .0
                .http
                .get(format!("http://127.0.0.1:{port}/health"))
                .timeout(Duration::from_secs(2))
                .send()
                .await;
            if health.is_ok_and(|r| r.status().is_success()) {
                break;
            }
            ensure!(
                started.elapsed() < LOAD_TIMEOUT,
                "načítání trvá příliš dlouho"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // První dotaz zpracuje celé zadání, další už ho mají v mezipaměti.
        self.request(port, "ahoj", LOAD_TIMEOUT).await?;
        self.0.phase.send_if_modified(|p| {
            let ready = *p == Phase::Loading;
            if ready {
                *p = Phase::Ready;
            }
            ready
        });
        Ok(())
    }

    fn fail(&self) {
        *self.0.failed_at.lock().unwrap() = Some(Instant::now());
        *self.0.server.lock().unwrap() = None;
        self.0.phase.send_replace(Phase::Failed);
    }

    /// Uvolní paměť karty.
    pub fn stop(&self) {
        self.0.phase.send_replace(Phase::Off);
        *self.0.server.lock().unwrap() = None;
    }

    /// Pravidelná údržba: vypnutí v nastavení a uvolnění po nečinnosti.
    pub fn tick(&self) {
        if !matches!(self.phase(), Phase::Loading | Phase::Ready) {
            return;
        }
        let settings = self.0.store.get();
        let idle = Duration::from_secs(60 * u64::from(settings.mistni_model_uvolnit_po));
        let unused = !idle.is_zero() && self.0.last_used.lock().unwrap().elapsed() > idle;
        let game = !settings.mistni_model_ve_hre && (self.0.game)();
        if !settings.mistni_model || game || (unused && self.phase() == Phase::Ready) {
            self.stop();
        }
    }

    /// Vybere místní akci. `None` znamená, že větu má dostat Claude.
    pub async fn choose(&self, text: &str) -> Option<Local> {
        // Rizikové věty nemá smysl modelu ani ukazovat.
        if guard::is_risky(text) {
            return None;
        }
        self.wake();
        let port = self.ready_port().await?;
        match self.request(port, text, ANSWER_TIMEOUT).await {
            Ok(choice) => {
                *self.0.last_used.lock().unwrap() = Instant::now();
                choice.into_local(text)
            }
            Err(e) => {
                eprintln!("! místní model: {e:#}");
                self.fail();
                None
            }
        }
    }

    async fn ready_port(&self) -> Option<u16> {
        let mut phase = self.0.phase.subscribe();
        let settled = phase.wait_for(|p| *p != Phase::Loading);
        let phase = *tokio::time::timeout(WAIT_FOR_LOAD, settled)
            .await
            .ok()?
            .ok()?;
        let server = self.0.server.lock().unwrap();
        (phase == Phase::Ready).then_some(server.as_ref()?.port)
    }

    async fn request(&self, port: u16, text: &str, timeout: Duration) -> Result<Choice> {
        let body = json!({
            "messages": [
                { "role": "system", "content": PROMPT },
                { "role": "user", "content": format!("„{text}“") },
            ],
            "temperature": 0,
            "max_tokens": 120,
            "cache_prompt": true,
            "grammar": GRAMMAR,
        });
        let answer: Value = self
            .0
            .http
            .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .timeout(timeout)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let content = answer["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default();
        serde_json::from_str(content).with_context(|| format!("nečekaná odpověď „{content}“"))
    }
}

fn start(settings: &Settings) -> Result<Server> {
    for path in [&settings.mistni_model_server, &settings.mistni_model_soubor] {
        ensure!(Path::new(path).is_file(), "soubor {path} neexistuje");
    }
    // Systém přidělí volný port, server ho hned převezme.
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let mut command = Command::new(&settings.mistni_model_server);
    command
        .args([
            "-m",
            &settings.mistni_model_soubor,
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ])
        .args(["-ngl", "all", "-c", "4096", "-np", "1", "--offline"])
        .args(["--reasoning", "off", "--reasoning-budget", "0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let child = command.spawn().context("llama-server nejde spustit")?;
    #[cfg(windows)]
    let job = job::Job::with(&child)
        .inspect_err(|e| eprintln!("! místní model po pádu Jarvise zůstane běžet: {e}"))
        .ok();
    Ok(Server {
        child: Some(child),
        port,
        #[cfg(windows)]
        _job: job,
    })
}

#[derive(Debug, Deserialize)]
struct Choice {
    akce: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    cislo: u32,
    #[serde(default)]
    jednotka: String,
}

impl Choice {
    fn into_local(self, heard: &str) -> Option<Local> {
        let action = match self.akce.as_str() {
            "otevri" => Action::OpenApp(self.text),
            "hlasitost_nahoru" | "hlasitost_dolu" => {
                let up = guard::louder(heard).unwrap_or(self.akce == "hlasitost_nahoru");
                Action::Volume(if up { Volume::Up } else { Volume::Down })
            }
            "hlasitost_nastav" => Action::Volume(Volume::Set(
                u8::try_from(self.cislo).ok().filter(|p| *p <= 100)?,
            )),
            "zvuk_vypnout" => Action::Volume(Volume::Mute),
            "zvuk_zapnout" => Action::Volume(Volume::Unmute),
            "prehravani" => Action::Media(MediaKey::PlayPause),
            "dalsi" => Action::Media(MediaKey::Next),
            "predchozi" => Action::Media(MediaKey::Previous),
            "stav_pocitace" => Action::SystemStatus,
            "casovac" if guard::is_duration(heard) => {
                let unit = match self.jednotka.as_str() {
                    "s" => 1,
                    "min" => 60,
                    "h" => 3600,
                    _ => return None,
                };
                Action::Timer {
                    seconds: self.cislo.checked_mul(unit)?,
                    label: heard.into(),
                }
            }
            "poznamka" => Action::Note(self.text),
            "vypocet" => return crate::calc::answer(&self.text).map(Local::Say),
            "cas" => return Some(Local::Say(format!("Je {}.", Now::local().time()))),
            "datum" => return Some(Local::Say(format!("Dnes je {}.", Now::local().date()))),
            _ => return None,
        };
        Some(Local::Do(action))
    }
}

/// Zajistí, že server skončí spolu s Jarvisem, i když Jarvise někdo zabije.
#[cfg(windows)]
mod job {
    use std::{io, os::windows::io::AsRawHandle, process::Child, ptr::null};

    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
    };

    pub struct Job(HANDLE);

    // SAFETY: handle úlohy není vázaný na vlákno.
    unsafe impl Send for Job {}

    impl Job {
        pub fn with(child: &Child) -> io::Result<Self> {
            // SAFETY: handle se kontroluje a struktura má správnou velikost.
            unsafe {
                let job = Self(CreateJobObjectW(null(), null()));
                if job.0.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                );
                if set == 0 || AssignProcessToJobObject(job.0, child.as_raw_handle()) == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(job)
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: handle patří jen této struktuře.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::io::{Read, Write};

    use super::*;

    /// Falešný llama-server, který na každý dotaz vrátí totéž.
    pub fn fake_model(answer: &str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = json!({"choices": [{"message": {"content": answer}}]}).to_string();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let (mut data, mut part) = (Vec::new(), [0; 4096]);
                loop {
                    let n = stream.read(&mut part).unwrap_or(0);
                    data.extend_from_slice(&part[..n]);
                    let text = String::from_utf8_lossy(&data).to_lowercase();
                    let length = text
                        .split("content-length: ")
                        .nth(1)
                        .and_then(|t| t.split("\r\n").next()?.parse::<usize>().ok());
                    let head = data.windows(4).position(|w| w == b"\r\n\r\n");
                    if n == 0
                        || matches!((head, length), (Some(h), Some(l)) if data.len() >= h + 4 + l)
                    {
                        break;
                    }
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        port
    }

    async fn choose(answer: &str, text: &str) -> Option<Local> {
        Router::connected(Store::in_memory(), fake_model(answer))
            .choose(text)
            .await
    }

    #[tokio::test]
    async fn choice_becomes_action() {
        assert_eq!(
            choose(
                r#"{"akce":"hlasitost_nastav","cislo":30}"#,
                "dej to na třicet"
            )
            .await,
            Some(Local::Do(Action::Volume(Volume::Set(30))))
        );
        assert_eq!(
            choose(
                r#"{"akce":"casovac","cislo":2,"jednotka":"h"}"#,
                "za dvě hodiny mi dej vědět"
            )
            .await,
            Some(Local::Do(Action::Timer {
                seconds: 7200,
                label: "za dvě hodiny mi dej vědět".into()
            }))
        );
        assert_eq!(
            choose(r#"{"akce":"claude"}"#, "kdo byl Karel čtvrtý").await,
            None
        );
        // Nesmyslná odpověď se neprovede.
        assert_eq!(
            choose(r#"{"akce":"hlasitost_nastav","cislo":300}"#, "x").await,
            None
        );
        assert_eq!(choose("nic", "zesil to").await, None);
    }

    #[tokio::test]
    async fn risky_sentence_never_reaches_the_model() {
        let up = r#"{"akce":"hlasitost_nahoru"}"#;
        assert!(choose(up, "přidej zvuk trochu").await.is_some());
        assert_eq!(choose(up, "nezesiluj to").await, None);
        assert_eq!(choose(up, "zesil a přepni na další").await, None);
    }

    #[tokio::test]
    async fn missing_files_do_not_block() {
        let store = Store::in_memory();
        store
            .change(|s| {
                s.mistni_model_server = "Z:/neni.exe".into();
                s.mistni_model_soubor = "Z:/neni.gguf".into();
            })
            .unwrap();
        let router = Router::new(store, || false);
        let start = Instant::now();
        assert_eq!(router.choose("zesil trochu").await, None);
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!(router.phase(), Phase::Failed);
    }

    #[tokio::test]
    async fn memory_is_released() {
        let store = Store::in_memory();
        let router = Router::connected(store.clone(), 1);
        router.tick();
        assert_eq!(router.phase(), Phase::Ready);
        *router.0.last_used.lock().unwrap() = Instant::now() - Duration::from_secs(11 * 60);
        router.tick();
        assert_eq!(router.phase(), Phase::Off);

        let mut router = Router::connected(store.clone(), 1);
        Arc::get_mut(&mut router.0).unwrap().game = Box::new(|| true);
        router.tick();
        assert_eq!(router.phase(), Phase::Off);
        router.wake();
        assert_eq!(router.phase(), Phase::Off);

        let router = Router::connected(store.clone(), 1);
        store.change(|s| s.mistni_model = false).unwrap();
        router.tick();
        assert_eq!(router.phase(), Phase::Off);
    }
}
