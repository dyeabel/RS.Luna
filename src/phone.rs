//! Telefon v domácí síti. Server běží, jen když ho uživatel zapne, a mluví jen se
//! spárovanými telefony.
//!
//! Spojení šifruje vlastní certifikát. Jeho otisk i jednorázový kód dostane telefon z QR
//! kódu na obrazovce, takže se za Lunu nemůže vydávat jiné zařízení v síti. Telefon pak
//! používá vlastní klíč, ze kterého je na disku jen otisk.

use std::{
    collections::{HashMap, VecDeque},
    convert::Infallible,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        ConnectInfo, DefaultBodyLimit, FromRequestParts, Path as Url, Query, Request,
        State as Shared,
    },
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header, request::Parts},
    middleware::{Next, from_fn_with_state},
    response::{
        IntoResponse, Response,
        sse::{Event as Sent, KeepAlive, Sse},
    },
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{broadcast, mpsc, oneshot},
    task::JoinHandle,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        crypto::aws_lc_rs,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    },
    server::TlsStream,
};

use visitor::{Brake, Door, Seat, Visitor};

use crate::{
    assistant::Input,
    attached::{self, Attached},
    clock::Now,
    hex::Hex,
    hud::{Hud, State},
    markdown,
    on_phone::Open,
    reply::{self, Lang, Later},
    settings::Store,
    speech::Narrator,
    tools::Tools,
    tunnel, vpn,
};

mod past;
mod planning;
mod visitor;

/// Jak často se zkouší spojení, které nešlo zapnout.
const RETRY: Duration = Duration::from_secs(30);
/// Jak dlouho platí QR kód a kolik špatných pokusů vydrží.
const PAIRING: Duration = Duration::from_secs(5 * 60);
const TRIES: u8 = 10;
/// Kolik zpráv si Luna drží v paměti pro telefon, který byl chvíli mimo dosah.
const KEPT: usize = 50;
/// Dvě minuty zvuku, 16 kHz a 16 bitů.
const LONGEST_RECORDING: usize = 4 * 1024 * 1024;
const LONGEST_TEXT: usize = 2000;
/// Proč telefon něco neudělal.
const LONGEST_REASON: usize = 200;
/// Soubory mají v telefonu nejvýš 20 MB, zapsané jako text o třetinu víc.
const LARGEST_ATTACHMENT: usize = 32 * 1024 * 1024;
/// Hlavička s adresou počítače ve vlastní VPN uživatele.
const AWAY: &str = "x-venku";
/// Hlavička se jménem a portem, na kterých je počítač vidět z internetu.
const TUNNEL: &str = "x-tunel";
/// Telefon chce odkazy a hudbu otevírat sám, i když to uživatel neřekne.
const OPENS_HERE: &str = "x-otevirat";
/// Co telefon umí navíc. Starší aplikace hlavičku neposílá.
const CAN: &str = "x-umi";
/// Aplikace drží spojení, i když není vidět. Posílá se jen se zprávami.
const BACKGROUND: &str = "x-pozadi";
/// Jazyk aplikace v telefonu, `cs` nebo `en`. Starší aplikace hlavičku neposílá a je česky.
const LANGUAGE: &str = "x-jazyk";
/// Kolik obrázků počká, až si je telefon stáhne.
const PICTURES: usize = 12;

/// Co telefon poslal.
#[derive(Debug, PartialEq)]
pub enum Order {
    Text(String),
    /// Věta s fotkami, textem nebo odkazem.
    With(String, Attached),
    /// Odpověď tlačítkem na otázku s tímto číslem.
    Answer {
        question: u64,
        yes: bool,
    },
    Stop,
    /// Zastavit jednu dlouhou práci.
    StopWork(u64),
    NewTalk,
    /// Navázat na rozhovor z historie.
    Resume(i64),
    /// Pokračovat u počítače.
    ToComputer,
}

/// Jak dopadlo, co měl telefon udělat.
#[derive(Debug, PartialEq)]
pub enum Opened {
    Done,
    /// Aplikace je na pozadí, přání v telefonu čeká na ťuknutí.
    Waiting,
    /// Důvod slovy telefonu.
    Failed(String),
}

/// Čísla zpráv rostou i přes restart Luny, telefon podle nich pozná, co už má.
fn next_id() -> u64 {
    static LAST: LazyLock<AtomicU64> = LazyLock::new(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        AtomicU64::new(now.map_or(1, |t| t.as_millis() as u64))
    });
    LAST.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, PartialEq)]
struct Asked {
    lang: Lang,
    id: u64,
    firm: bool,
    message: Value,
}

struct Wire {
    device: String,
    /// `None` spojení ukončí.
    events: broadcast::Sender<Option<Value>>,
    /// Číslo zprávy, zpráva a řeč, ve které se přečte; věta modelu ji nemá.
    kept: Mutex<VecDeque<(u64, Value, Option<Lang>)>>,
    state: Mutex<Value>,
    question: Mutex<Option<Asked>>,
    plan: Mutex<Option<Value>>,
    /// Poslední spojení se zprávami drží aplikace, která není vidět.
    background: AtomicBool,
    opens_here: AtomicBool,
    shows_pictures: AtomicBool,
    sets_alarms: AtomicBool,
    /// Přání, na jejichž potvrzení se čeká, podle čísla zprávy.
    wishes: Mutex<HashMap<u64, oneshot::Sender<Opened>>>,
    pictures: Mutex<VecDeque<(u64, Arc<Vec<u8>>)>>,
    works: Mutex<Value>,
    /// Vede se teď rozhovor odsud?
    here: AtomicBool,
    /// Kdy se telefon naposledy ozval.
    heard_at: Mutex<Option<Instant>>,
}

/// Spojení s jedním telefonem. Zprávy počkají, i když zrovna není v dosahu.
#[derive(Clone)]
pub struct Line(Arc<Wire>);

impl PartialEq for Line {
    fn eq(&self, other: &Self) -> bool {
        self.0.device == other.0.device
    }
}

impl Line {
    fn new(device: &str) -> Self {
        Self(Arc::new(Wire {
            device: device.into(),
            events: broadcast::Sender::new(64),
            kept: Mutex::default(),
            state: Mutex::new(state_message(State::Idle, "")),
            question: Mutex::default(),
            plan: Mutex::default(),
            background: AtomicBool::new(false),
            opens_here: AtomicBool::new(false),
            shows_pictures: AtomicBool::new(false),
            sets_alarms: AtomicBool::new(false),
            wishes: Mutex::default(),
            pictures: Mutex::default(),
            works: Mutex::new(works_message(&[])),
            here: AtomicBool::new(false),
            heard_at: Mutex::default(),
        }))
    }

    #[cfg(test)]
    pub fn set_opens_here(&self) {
        self.0.opens_here.store(true, Ordering::Relaxed);
    }

    /// Je telefon ve spojení, třeba i s aplikací na pozadí?
    pub fn is_connected(&self) -> bool {
        self.0.events.receiver_count() > 0
    }

    /// Má telefon Lunu právě otevřenou?
    pub fn is_open(&self) -> bool {
        self.is_connected() && !self.0.background.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn set_background(&self, background: bool) {
        self.0.background.store(background, Ordering::Relaxed);
    }

    pub fn set_here(&self, here: bool) {
        self.0.here.store(here, Ordering::Relaxed);
    }

    fn is_here(&self) -> bool {
        self.0.here.load(Ordering::Relaxed)
    }

    pub fn opens_here(&self) -> bool {
        self.0.opens_here.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn set_shows_pictures(&self) {
        self.0.shows_pictures.store(true, Ordering::Relaxed);
    }

    /// Umí aplikace v telefonu ukázat obrázek?
    pub fn shows_pictures(&self) -> bool {
        self.0.shows_pictures.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn set_sets_alarms(&self) {
        self.0.sets_alarms.store(true, Ordering::Relaxed);
    }

    /// Umí aplikace v telefonu nastavit budík a časovač a potvrdit to?
    pub fn sets_alarms(&self) -> bool {
        self.0.sets_alarms.load(Ordering::Relaxed)
    }

    /// Obrázek do rozhovoru. Zpráva nese jen jeho číslo, data si telefon stáhne zvlášť.
    pub fn picture(&self, what: &str, data: &Arc<Vec<u8>>) {
        let number = next_id();
        let mut pictures = self.0.pictures.lock().unwrap();
        pictures.push_back((number, Arc::clone(data)));
        if pictures.len() > PICTURES {
            pictures.pop_front();
        }
        drop(pictures);
        let message = json!({ "typ": "obrazek", "text": what, "obrazek": number });
        self.keep_message(message, Some(reply::current()));
    }

    /// Začíná nová konverzace, nebo se navazuje na rozhovor `older` s událostmi do `last`.
    /// Co bylo na obrazovce, zmizí. Starší rozhovor si telefon stáhne zvlášť.
    pub fn begin(&self, older: Option<(i64, i64)>) {
        self.0.kept.lock().unwrap().clear();
        let message = json!({
            "typ": "rozhovor", "text": "",
            "rozhovor": older.map(|o| o.0), "do": older.map(|o| o.1),
        });
        self.keep_message(message, None);
    }

    /// Dlouhé práce, o které si řekl tenhle telefon.
    pub fn works(&self, works: &[crate::feed::Work]) {
        let message = works_message(works);
        let mut last = self.0.works.lock().unwrap();
        if *last != message {
            *last = message.clone();
            let _ = self.0.events.send(Some(message));
        }
    }

    /// Řekne telefonu, ať něco otevře. Nečeká se, až se připojí, za chvíli už by to nikdo
    /// nečekal. `false`, když zrovna připojený není.
    pub fn open(&self, what: &Open) -> bool {
        self.0.events.send(Some(what.message())).is_ok()
    }

    /// Jako [`Self::open`], ale telefon odpoví, jak to dopadlo. Nic, když připojený není.
    pub fn order(&self, what: &Open) -> Option<oneshot::Receiver<Opened>> {
        let id = next_id();
        let mut message = what.message();
        message["id"] = id.into();
        let (answer, opened) = oneshot::channel();
        let mut wishes = self.0.wishes.lock().unwrap();
        // Na co se už nečeká, to nemá kdo potvrdit.
        wishes.retain(|_, w| !w.is_closed());
        self.0.events.send(Some(message)).ok()?;
        wishes.insert(id, answer);
        Some(opened)
    }

    /// Telefon odpověděl na přání z [`Self::order`]. Neznámé nebo propadlé číslo nic nedělá.
    pub fn opened(&self, id: u64, how: Opened) {
        if let Some(answer) = self.0.wishes.lock().unwrap().remove(&id) {
            let _ = answer.send(how);
        }
    }

    /// Připomínky a časovače, které má telefon ohlásit, i když zrovna nebude ve spojení.
    fn plan(&self, plan: &Value) {
        let mut last = self.0.plan.lock().unwrap();
        if last.as_ref() != Some(plan) {
            *last = Some(plan.clone());
            let _ = self.0.events.send(Some(plan.clone()));
        }
    }

    fn keep(&self, kind: &str, text: &str, lang: Option<Lang>) {
        self.keep_message(json!({ "typ": kind, "text": text }), lang);
    }

    fn keep_message(&self, mut message: Value, lang: Option<Lang>) {
        let id = next_id();
        message["id"] = id.into();
        let mut kept = self.0.kept.lock().unwrap();
        kept.push_back((id, message.clone(), lang));
        if kept.len() > KEPT {
            kept.pop_front();
        }
        let _ = self.0.events.send(Some(message));
    }

    /// Co řekl uživatel. Telefon to ukáže, až když to Luna opravdu dostala.
    pub fn heard(&self, text: &str) {
        self.keep("vy", text, None);
    }

    /// Věta s přílohou. Fotky má telefon sám, z textu stačí začátek.
    pub fn heard_with(&self, text: &str, attached: &Attached) {
        let begin: String = attached.text.trim().chars().take(300).collect();
        let message = json!({
            "typ": "vy", "text": text, "fotek": attached.photos.len(), "vlozeno": begin,
            "soubory": attached.files.iter().map(|f| &f.name).collect::<Vec<_>>(),
        });
        self.keep_message(message, None);
    }

    /// Věta programu, přečte se řečí rozhovoru.
    pub fn say(&self, text: &str) {
        self.keep("jarvis", text, Some(reply::current()));
    }

    /// Dřívější odpověď při přenesení rozhovoru, její řeč se pozná z textu.
    pub fn replay(&self, text: &str) {
        self.keep("jarvis", text, None);
    }

    /// Odpověď i s tím, který model ji zpracoval.
    pub fn say_as(&self, text: &str, who: &str) {
        self.answer_in(text, who, Some(reply::current()));
    }

    /// Jako [`Self::say_as`] pro obsah, jehož řeč se pozná z textu.
    pub fn read_as(&self, text: &str, who: &str) {
        self.answer_in(text, who, None);
    }

    fn answer_in(&self, text: &str, who: &str, lang: Option<Lang>) {
        let message = json!({ "typ": "jarvis", "text": text, "kdo": who });
        self.keep_message(message, lang);
    }

    /// Kus formátované odpovědi. `text` je pro starší aplikaci, `cist` pro hlas a `follows`
    /// znamená, že pokračuje předchozí zprávu.
    pub fn reply(&self, piece: &str, who: &str, follows: bool) {
        self.reply_reading(piece, &markdown::spoken(piece), who, follows);
    }

    /// Jako [`Self::reply`] pro větu programu, hlas ji čte v řeči rozhovoru.
    pub fn reply_here(&self, piece: &str, who: &str, follows: bool) {
        let read = markdown::spoken(piece);
        self.reply_in(piece, &read, who, follows, Some(reply::current()));
    }

    /// Jako [`Self::reply`], ale nahlas zazní jen `read`.
    pub fn reply_reading(&self, piece: &str, read: &str, who: &str, follows: bool) {
        self.reply_in(piece, read, who, follows, None);
    }

    fn reply_in(&self, piece: &str, read: &str, who: &str, follows: bool, lang: Option<Lang>) {
        let breaks = piece.len() - piece.trim_start_matches('\n').len();
        let message = json!({
            "typ": "jarvis", "text": markdown::plain(piece), "cist": read,
            "kdo": who, "dal": follows, "novy": breaks, "bloky": markdown::parse(piece),
        });
        self.keep_message(message, lang);
    }

    /// Připomínka nebo časovač.
    pub fn notice(&self, text: &str) {
        self.keep("oznameni", text, Some(reply::current()));
    }

    /// Otázka na svolení. `detail` je přesné znění příkazu.
    pub fn ask(&self, question: &str, detail: Option<&str>, firm: bool) {
        let id = next_id();
        let message = json!({
            "typ": "otazka", "id": id, "text": question, "detail": detail, "pevne": firm,
        });
        *self.0.question.lock().unwrap() = Some(Asked {
            id,
            lang: reply::current(),
            firm,
            message: message.clone(),
        });
        let _ = self.0.events.send(Some(message));
    }

    /// Číslo čekající otázky a jestli na ni nestačí „ano“.
    pub fn question(&self) -> Option<(u64, bool)> {
        let question = self.0.question.lock().unwrap();
        question.as_ref().map(|q| (q.id, q.firm))
    }

    /// Otázka už neplatí, ať na ni telefon nenabízí tlačítka.
    pub fn settled(&self) {
        if let Some(asked) = self.0.question.lock().unwrap().take() {
            let _ = self
                .0
                .events
                .send(Some(json!({ "typ": "vyrizeno", "id": asked.id })));
        }
    }

    /// `who` je model, který na větě pracuje, nebo nic.
    pub fn state(&self, state: State, text: &str, who: &str) {
        let mut message = state_message(state, text);
        if state == State::Working && !who.is_empty() {
            message["kdo"] = who.into();
        }
        let mut last = self.0.state.lock().unwrap();
        if *last != message {
            *last = message.clone();
            let _ = self.0.events.send(Some(message));
        }
    }

    /// Všechno, co telefon od zprávy `after` zmeškal, a pak nové zprávy.
    fn follow(&self, after: u64) -> mpsc::Receiver<Value> {
        let mut events = self.0.events.subscribe();
        let missed: Vec<Value> = {
            let kept = self.0.kept.lock().unwrap();
            let question = self.0.question.lock().unwrap();
            kept.iter()
                .filter(|(id, ..)| *id > after)
                .map(|(_, m, _)| m.clone())
                .chain(self.0.plan.lock().unwrap().clone())
                .chain(question.as_ref().map(|q| q.message.clone()))
                .chain([self.0.works.lock().unwrap().clone()])
                .chain([self.0.state.lock().unwrap().clone()])
                .collect()
        };
        let (out, stream) = mpsc::channel(64);
        // bez odpovědi: posílá telefonu uložené zprávy
        tokio::spawn(async move {
            for message in missed {
                if out.send(message).await.is_err() {
                    return;
                }
            }
            loop {
                tokio::select! {
                    () = out.closed() => return,
                    event = events.recv() => match event {
                        Ok(Some(message)) => {
                            if out.send(message).await.is_err() {
                                return;
                            }
                        }
                        // Pomalý telefon se připojí znovu a zmeškané si vyžádá.
                        Ok(None) | Err(_) => return,
                    },
                }
            }
        });
        stream
    }

    pub(crate) fn text_of(&self, id: u64) -> Option<(String, Option<Lang>)> {
        if let Some(asked) = self.0.question.lock().unwrap().as_ref()
            && asked.id == id
        {
            return Some((asked.message["text"].as_str()?.into(), Some(asked.lang)));
        }
        let kept = self.0.kept.lock().unwrap();
        let (_, message, lang) = kept.iter().find(|(i, ..)| *i == id)?;
        let read = message.get("cist").unwrap_or(&message["text"]);
        Some((read.as_str()?.into(), *lang))
    }

    fn close(&self) {
        let _ = self.0.events.send(None);
    }
}

fn works_message(works: &[crate::feed::Work]) -> Value {
    let works: Vec<Value> = works
        .iter()
        .map(|w| json!({ "id": w.id, "text": w.label, "postup": w.progress }))
        .collect();
    json!({ "typ": "prace", "prace": works })
}

fn state_message(state: State, text: &str) -> Value {
    let name = match state {
        State::Idle | State::Open | State::Listening | State::Speaking => "klid",
        State::Working => "pracuji",
        State::Confirm => "ceka",
        State::Done => "hotovo",
        State::Error => "chyba",
    };
    let text = if name == "klid" { "" } else { text };
    json!({ "typ": "stav", "stav": name, "text": text })
}

#[derive(Clone, Serialize, Deserialize)]
struct Device {
    id: String,
    jmeno: String,
    /// Otisk klíče, klíč sám zná jen telefon.
    klic: String,
}

struct Pairing {
    code: String,
    until: Instant,
    tries: u8,
}

struct Inner {
    dir: Option<PathBuf>,
    known: Mutex<Vec<Device>>,
    pairing: Mutex<Option<Pairing>>,
    lines: Mutex<HashMap<String, Line>>,
    /// Proč spojení nejde zapnout.
    problem: Mutex<Option<Later>>,
    tunnel: Mutex<tunnel::State>,
    brake: Brake,
}

/// Čas je místní. Telefon ho bere podle svých hodin, takže sedí i po změně letního času.
fn plan_message(upcoming: &[(i64, String)], home: bool) -> Value {
    let item =
        |(at, text): &(i64, String)| json!({ "kdy": Now::from_stamp(*at).written(), "text": text });
    let items = upcoming.iter().map(item).collect::<Vec<_>>();
    json!({ "typ": "plan", "polozky": items, "doma": home })
}

/// Spárované telefony.
#[derive(Clone)]
pub struct Phones(Arc<Inner>);

impl Default for Phones {
    /// Bez disku a bez telefonů.
    fn default() -> Self {
        Self(Arc::new(Inner {
            dir: None,
            known: Mutex::default(),
            pairing: Mutex::default(),
            lines: Mutex::default(),
            problem: Mutex::default(),
            tunnel: Mutex::default(),
            brake: Brake::default(),
        }))
    }
}

impl Phones {
    /// `dir` je složka s daty Luny.
    pub fn open(dir: &Path) -> Result<Self> {
        let dir = dir.join("telefon");
        let known = match std::fs::read(dir.join("telefony.json")) {
            Ok(data) => serde_json::from_slice(&data).context(
                crate::reply::Text(
                    "seznam telefonů telefony.json je poškozený",
                    "the phone list telefony.json is damaged",
                )
                .now(),
            )?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                return Err(e).context(
                    crate::reply::Text(
                        "seznam telefonů nejde přečíst",
                        "the phone list cannot be read",
                    )
                    .now(),
                );
            }
        };
        Ok(Self(Arc::new(Inner {
            dir: Some(dir),
            known: Mutex::new(known),
            pairing: Mutex::default(),
            lines: Mutex::default(),
            problem: Mutex::default(),
            tunnel: Mutex::default(),
            brake: Brake::default(),
        })))
    }

    fn save(&self, known: &[Device]) -> Result<()> {
        let Some(dir) = &self.0.dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let (file, new) = (dir.join("telefony.json"), dir.join("telefony.tmp"));
        std::fs::write(&new, serde_json::to_vec_pretty(known)?)?;
        std::fs::rename(&new, &file).context(
            crate::reply::Text(
                "seznam telefonů nejde uložit",
                "the phone list cannot be saved",
            )
            .now(),
        )
    }

    pub fn problem(&self) -> Option<String> {
        let problem = self.0.problem.lock().unwrap();
        problem.as_ref().map(|p| p.now().into())
    }

    /// Jak je na tom spojení z internetu.
    pub fn tunnel(&self) -> tunnel::State {
        self.0.tunnel.lock().unwrap().clone()
    }

    fn set_tunnel(&self, state: tunnel::State) {
        *self.0.tunnel.lock().unwrap() = state;
    }

    /// Číslo a jméno každého telefonu.
    pub fn list(&self) -> Vec<(String, String)> {
        let known = self.0.known.lock().unwrap();
        known
            .iter()
            .map(|d| (d.id.clone(), d.jmeno.clone()))
            .collect()
    }

    /// Telefon přijde o přístup hned, i když je zrovna připojený.
    pub fn remove(&self, id: &str) -> Result<()> {
        let mut known = self.0.known.lock().unwrap();
        known.retain(|d| d.id != id);
        if let Some(line) = self.0.lines.lock().unwrap().remove(id) {
            line.close();
        }
        self.save(&known)
    }

    /// Pošle telefonům nový plán, když se od minula změnil. S `home` čeká něco na příchod domů.
    pub fn plan(&self, upcoming: &[(i64, String)], home: bool) {
        let phones = self.list();
        if phones.is_empty() {
            return;
        }
        let plan = plan_message(upcoming, home);
        for (id, _) in phones {
            self.line(&id).plan(&plan);
        }
    }

    /// Pošle obrázek telefonům, které ho umí ukázat. `false`: žádný takový se od spuštění
    /// Luny neozval.
    pub fn picture(&self, what: &str, data: &Arc<Vec<u8>>) -> bool {
        let lines: Vec<Line> = self.list().iter().map(|(id, _)| self.line(id)).collect();
        let able = lines.iter().filter(|l| l.shows_pictures());
        able.map(|l| l.picture(what, data)).count() > 0
    }

    /// Telefon, do kterého má rozhovor přejít: ten s otevřenou aplikací, pak připojený na
    /// pozadí, jinak poslední použitý.
    pub fn nearest(&self) -> Option<Line> {
        let lines = self.list().into_iter().map(|(id, _)| self.line(&id));
        lines.max_by_key(|l| {
            let heard_at = *l.0.heard_at.lock().unwrap();
            (l.is_open(), l.is_connected(), heard_at)
        })
    }

    #[cfg(test)]
    pub fn add(&self, line: &Line) {
        let id = line.0.device.clone();
        self.0.known.lock().unwrap().push(Device {
            id: id.clone(),
            jmeno: id.clone(),
            klic: String::new(),
        });
        self.0.lines.lock().unwrap().insert(id, line.clone());
    }

    pub fn notice(&self, text: &str) {
        for (id, _) in self.list() {
            self.line(&id).notice(text);
        }
    }

    fn line(&self, id: &str) -> Line {
        let mut lines = self.0.lines.lock().unwrap();
        lines
            .entry(id.into())
            .or_insert_with(|| Line::new(id))
            .clone()
    }

    fn close_all(&self) {
        for line in self.0.lines.lock().unwrap().values() {
            line.close();
        }
    }

    /// Nový jednorázový kód. Předchozí tím přestane platit.
    fn start_pairing(&self) -> Result<String> {
        let code = secret::<16>()?;
        *self.0.pairing.lock().unwrap() = Some(Pairing {
            code: digest(code.as_bytes()),
            until: Instant::now() + PAIRING,
            tries: 0,
        });
        Ok(code)
    }

    fn is_pairing(&self, code: &str) -> bool {
        let pairing = self.0.pairing.lock().unwrap();
        pairing
            .as_ref()
            .is_some_and(|p| p.code == digest(code.as_bytes()) && p.until > Instant::now())
    }

    /// Za správný kód dá telefonu jeho klíč. Kód platí jednou.
    fn pair(&self, code: &str, name: &str) -> Result<Option<(String, String)>> {
        {
            let mut pairing = self.0.pairing.lock().unwrap();
            let Some(open) = pairing.as_mut() else {
                return Ok(None);
            };
            if open.until < Instant::now() || open.tries >= TRIES {
                *pairing = None;
                return Ok(None);
            }
            if open.code != digest(code.as_bytes()) {
                open.tries += 1;
                return Ok(None);
            }
            *pairing = None;
        }
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        let name = match name.trim() {
            "" => "Telefon".to_string(),
            name => name.to_string(),
        };
        let key = secret::<32>()?;
        let mut known = self.0.known.lock().unwrap();
        known.push(Device {
            id: secret::<8>()?,
            jmeno: name.clone(),
            klic: digest(key.as_bytes()),
        });
        self.save(&known)?;
        Ok(Some((key, name)))
    }

    fn by_key(&self, key: &str) -> Option<Line> {
        let digest = digest(key.as_bytes());
        let id = {
            let known = self.0.known.lock().unwrap();
            known.iter().find(|d| d.klic == digest)?.id.clone()
        };
        let line = self.line(&id);
        *line.0.heard_at.lock().unwrap() = Some(Instant::now());
        Some(line)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

fn secret<const N: usize>() -> Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| {
        anyhow!(crate::say!(
            "systém nedal náhodná čísla: {e}",
            "the system gave no random numbers: {e}"
        ))
    })?;
    Ok(hex(&bytes))
}

/// Certifikát a klíč Luny. Vzniknou při prvním zapnutí a dál zůstávají stejné.
fn identity(dir: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    let (cert, key) = (dir.join("jarvis.cer"), dir.join("jarvis.key"));
    if let (Ok(cert), Ok(key)) = (std::fs::read(&cert), std::fs::read(&key)) {
        return Ok((cert, key));
    }
    let mut about = rcgen::CertificateParams::new(vec!["jarvis.local".to_string()])?;
    about
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Luna");
    about.not_before = rcgen::date_time_ymd(2026, 1, 1);
    about.not_after = rcgen::date_time_ymd(2056, 1, 1);
    let pair = rcgen::KeyPair::generate()?;
    let made = (
        about.self_signed(&pair)?.der().to_vec(),
        pair.serialize_der(),
    );
    std::fs::create_dir_all(dir)?;
    std::fs::write(&key, &made.1)?;
    std::fs::write(&cert, &made.0)?;
    Ok(made)
}

/// Adresa počítače v domácí síti. Nic se neposílá, systém jen vybere síťovou kartu.
fn own_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if is_home(ip) => Some(ip),
        _ => None,
    }
}

/// Je to adresa z domácí sítě, ne z internetu?
fn is_home(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local()
}

/// Smí se odtud připojit? `to` je adresa počítače, na kterou spojení přišlo, a `vpn` jeho
/// adresa ve vlastní síti uživatele. Tou se smí, jen když to zapnul.
fn is_let_in(from: Ipv4Addr, to: Ipv4Addr, vpn: Option<Ipv4Addr>, away: bool) -> bool {
    match vpn {
        Some(vpn) if vpn == to => away && (is_home(from) || vpn::is_shared(from)),
        _ => is_home(from),
    }
}

/// Adresa ve vlastní síti uživatele, když ji telefon smí používat.
fn away_address(store: &Store) -> Option<Ipv4Addr> {
    let on = store.get().telefon_mimo_domov;
    on.then(vpn::find).flatten().map(|card| card.address)
}

/// Adresa a port, na kterých Luna čeká.
type Place = (Ipv4Addr, u16);
type Tasks = [JoinHandle<()>; 2];

/// Server, který skončí, když na něj nikdo nečeká.
struct Serving(Tasks);

impl Drop for Serving {
    fn drop(&mut self) {
        self.0.iter().for_each(JoinHandle::abort);
    }
}

#[derive(Clone)]
pub struct Server {
    pub phones: Phones,
    pub store: Store,
    pub inputs: mpsc::UnboundedSender<Input>,
    pub hud: Hud,
    pub hex: Arc<Hex>,
    pub tools: Arc<Tools>,
    /// Hlas pro telefon. Bez něj odpovídá jen textem.
    pub voice: Option<Narrator>,
}

impl Server {
    /// Sleduje nastavení a podle něj server zapíná a vypíná.
    pub async fn run(self) {
        tokio::join!(self.at_home(), self.keep_tunnel());
    }

    async fn at_home(&self) {
        let mut running: Option<(Place, Tasks)> = None;
        let mut failed: Option<(Place, Instant)> = None;
        loop {
            let settings = self.store.get();
            let place = (settings.telefon_adresa, settings.telefon_port);
            let wanted = settings.telefon.then_some(place);
            if running.as_ref().map(|(place, _)| *place) != wanted {
                if let Some((_, tasks)) = running.take() {
                    tasks.iter().for_each(JoinHandle::abort);
                    self.phones.close_all();
                }
                // Síť se po startu počítače může objevit až za chvíli.
                let known = failed.is_some_and(|(place, _)| Some(place) == wanted);
                let waits = known && failed.is_some_and(|(_, at)| at.elapsed() < RETRY);
                if let Some(place) = wanted
                    && !waits
                {
                    match self.listen(place).await {
                        Ok(tasks) => {
                            running = Some((place, tasks));
                            failed = None;
                            *self.phones.0.problem.lock().unwrap() = None;
                        }
                        Err(e) => {
                            failed = Some((place, Instant::now()));
                            let why = Later::new(|| format!("{e:#}"));
                            *self.phones.0.problem.lock().unwrap() = Some(why);
                            if !known {
                                crate::problem!(
                                    "spojení s telefonem: {e:#}";
                                    "connection to the phone: {e:#}"
                                );
                                let said = crate::reply::Text(
                                    "Spojení s telefonem nejde zapnout",
                                    "The phone connection cannot be turned on",
                                );
                                let lang = self.store.get().jazyk;
                                self.hud
                                    .set(State::Error, reply::within(lang, || said.now()));
                            }
                        }
                    }
                }
                if wanted.is_none() {
                    failed = None;
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn listen(&self, place: Place) -> Result<Tasks> {
        let listener = TcpListener::bind(place).await.with_context(|| {
            Later::new(|| {
                crate::say!(
                    "na {}:{} nejde čekat",
                    "cannot listen on {}:{}",
                    place.0,
                    place.1
                )
            })
        })?;
        self.serve(listener, false)
    }

    /// Drží tunel otevřený, dokud ho uživatel chce.
    async fn keep_tunnel(&self) {
        let wanted = || {
            let s = self.store.get();
            s.telefon && s.telefon_tunel
        };
        let changed = async |to: bool| {
            while wanted() != to {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        };
        let mut known = None;
        loop {
            if !wanted() {
                self.phones.set_tunnel(tunnel::State::Off);
                known = None;
                changed(true).await;
            }
            if known.is_none() {
                self.phones.set_tunnel(tunnel::State::Opening);
            }
            let failed = tokio::select! {
                Err(e) = self.through_tunnel() => Later::new(|| format!("{e:#}")),
                () = changed(false) => continue,
            };
            // Tailscale se po startu počítače přihlásí až za chvíli, proto se zkouší dál.
            if Some(&failed) != known.as_ref() {
                crate::problem!(
                    "spojení z internetu: {failed}";
                    "connection from the internet: {failed}"
                );
            }
            self.phones
                .set_tunnel(tunnel::State::Failed(failed.clone()));
            known = Some(failed);
            tokio::select! {
                () = tokio::time::sleep(RETRY) => {}
                () = changed(false) => {}
            }
        }
    }

    /// Tunel má vlastní dveře, na které se z domácí sítě nedostane nikdo.
    async fn through_tunnel(&self) -> Result<Infallible> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let _serving = Serving(self.serve(listener, true)?);
        tunnel::open(port, |state| {
            let opened = matches!(state, tunnel::State::Open(_));
            self.phones.set_tunnel(state);
            // Připojený telefon se o adrese dozví, až když se připojí znovu.
            if opened {
                self.phones.close_all();
            }
        })
        .await
    }

    /// `away` jsou dveře pro tunel, jinak se čeká na domácí síť.
    fn serve(&self, listener: TcpListener, away: bool) -> Result<Tasks> {
        let dir = self.phones.0.dir.as_deref().context(
            crate::reply::Text("chybí složka s daty", "the data folder is missing").now(),
        )?;
        let (cert, key) = identity(dir)?;
        let mut tls = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert)],
                PrivatePkcs8KeyDer::from(key).into(),
            )
            .context(
                crate::reply::Text(
                    "certifikát ve složce data/telefon je poškozený",
                    "the certificate in data/telefon is damaged",
                )
                .now(),
            )?;
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        let (ready, accepted) = mpsc::channel(8);
        let tls = TlsAcceptor::from(Arc::new(tls));
        let doorman = if away {
            // bez odpovědi: server pro telefon
            tokio::spawn(accept_away(listener, tls, ready, self.phones.clone()))
        } else {
            // bez odpovědi: server pro telefon
            tokio::spawn(accept(listener, tls, ready, self.store.clone()))
        };
        let app = self
            .clone()
            .routes()
            .into_make_service_with_connect_info::<Visitor>();
        // bez odpovědi: server pro telefon
        let server = tokio::spawn(async move {
            let _ = axum::serve(Accepted(accepted), app).await;
        });
        Ok([doorman, server])
    }

    fn routes(self) -> Router {
        let recording = post(recording).layer(DefaultBodyLimit::max(LONGEST_RECORDING));
        let transcript = post(transcript).layer(DefaultBodyLimit::max(LONGEST_RECORDING));
        let attachment = post(attachment).layer(DefaultBodyLimit::max(LARGEST_ATTACHMENT));
        Router::new()
            .route("/sparovat", post(pair))
            .route("/zpravy", get(messages))
            .route("/plan", get(plan))
            .route("/doma", post(came_home))
            .route("/ukoly", get(planning::show).post(planning::edit))
            .route("/historie", get(past::show).post(past::edit))
            .route("/historie/{id}", get(past::read))
            .route("/rekni", post(say))
            .route("/odpovez", post(answer))
            .route("/ticho", post(quiet))
            .route("/zastav", post(stop_work))
            .route("/otevreno", post(opened))
            .route("/obrazek/{id}", get(picture))
            .route("/zvuk/{id}", get(sound))
            .route("/zvuk/{id}/{part}", get(sentence))
            .layer(DefaultBodyLimit::max(16 * 1024))
            .route("/nahravka", recording)
            .route("/prepis", transcript)
            .route("/prilohy", attachment)
            .layer(from_fn_with_state(self.clone(), guard))
            .with_state(self)
    }

    /// Ukáže na obrazovce QR kód. Zmizí po spárování, kliknutí nebo vypršení.
    pub fn show_code(&self) -> Result<()> {
        let dir = self.phones.0.dir.as_deref().context(
            crate::reply::Text("chybí složka s daty", "the data folder is missing").now(),
        )?;
        let ip = match self.store.get().telefon_adresa {
            Ipv4Addr::UNSPECIFIED => own_address().context(
                crate::reply::Text(
                    "počítač není v domácí síti",
                    "the computer is not on the home network",
                )
                .now(),
            )?,
            chosen => chosen,
        };
        let (cert, _) = identity(dir)?;
        self.store.change(|s| s.telefon = true)?;
        let code = self.phones.start_pairing()?;
        let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "jarvis".into());
        let away = away_address(&self.store);
        let port = self.store.get().telefon_port;
        let tunnel = self.phones.tunnel().address();
        let link = invitation(&name, ip, away, tunnel, port, &cert, &code);
        // Zkouška s virtuálním telefonem okno s kódem nepřečte. V ostrém sestavení tohle není.
        #[cfg(debug_assertions)]
        if let Some(file) = std::env::var_os("LUNA_KOD_DO_SOUBORU") {
            return Ok(std::fs::write(file, link)?);
        }
        let qr = qrcode::QrCode::new(link.as_bytes())
            .map_err(|e| anyhow!(crate::say!("QR kód: {e}", "QR code: {e}")))?;
        let modules = qr
            .to_colors()
            .iter()
            .map(|c| *c == qrcode::Color::Dark)
            .collect();
        let phones = self.phones.clone();
        crate::reply::within(self.store.get().jazyk, || {
            crate::hud::show_code(modules, qr.width(), move || phones.is_pairing(&code));
        });
        Ok(())
    }

    fn send(&self, line: Line, order: Order) -> StatusCode {
        match self.inputs.send(Input::Phone(line, order)) {
            Ok(()) => StatusCode::ACCEPTED,
            Err(_) => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

/// Obsah QR kódu. Jméno počítače pomůže, když router později přidělí jinou adresu.
fn invitation(
    name: &str,
    ip: Ipv4Addr,
    away: Option<Ipv4Addr>,
    tunnel: Option<String>,
    port: u16,
    cert: &[u8],
    code: &str,
) -> String {
    let safe = |c: &char| c.is_ascii_alphanumeric() || *c == '-';
    let name: String = name.chars().filter(safe).collect::<String>().to_lowercase();
    let print = digest(cert);
    let away = away.map(|ip| format!("&m={ip}")).unwrap_or_default();
    let tunnel = tunnel.map(|t| format!("&t={t}")).unwrap_or_default();
    format!("jarvis://sparovat?v=1&a={ip}&n={name}&p={port}{away}{tunnel}&o={print}&k={code}")
}

type Connection = (Door<TlsStream<TcpStream>>, Visitor);

/// Přijímá spojení jen z domácí sítě a z vlastní VPN uživatele. Každé se domlouvá zvlášť, takže pomalé nezdrží ostatní.
async fn accept(
    listener: TcpListener,
    tls: TlsAcceptor,
    ready: mpsc::Sender<Connection>,
    store: Store,
) {
    let waiting = Arc::new(tokio::sync::Semaphore::new(32));
    loop {
        let Ok((stream, from)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let (IpAddr::V4(ip), Ok(SocketAddr::V4(to))) = (from.ip(), stream.local_addr()) else {
            continue;
        };
        let known = is_home(ip) || vpn::is_shared(ip);
        let vpn = known.then(vpn::find).flatten().map(|card| card.address);
        if !is_let_in(ip, *to.ip(), vpn, store.get().telefon_mimo_domov) {
            continue;
        }
        let Ok(place) = Arc::clone(&waiting).try_acquire_owned() else {
            continue;
        };
        let (tls, ready) = (tls.clone(), ready.clone());
        // bez odpovědi: spojení s telefonem
        tokio::spawn(async move {
            let _ = stream.set_nodelay(true);
            let shake = tokio::time::timeout(Duration::from_secs(10), tls.accept(stream));
            if let Ok(Ok(stream)) = shake.await {
                let _ = ready.send((Door::home(stream), Visitor::home())).await;
            }
            drop(place);
        });
    }
}

/// Přijímá spojení z tunelu. Na internetu zkouší kliky kdekdo, proto má vlastní omezení a
/// domácím telefonům místo nezabere.
async fn accept_away(
    listener: TcpListener,
    tls: TlsAcceptor,
    ready: mpsc::Sender<Connection>,
    phones: Phones,
) {
    let room = Arc::new(tokio::sync::Semaphore::new(64));
    loop {
        let Ok((mut stream, from)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let place = Arc::clone(&room).try_acquire_owned();
        let (true, Ok(place)) = (from.ip().is_loopback(), place) else {
            continue;
        };
        let (tls, ready, phones) = (tls.clone(), ready.clone(), phones.clone());
        // bez odpovědi: spojení s telefonem
        tokio::spawn(async move {
            let _ = stream.set_nodelay(true);
            let patience = Duration::from_secs(10);
            let source = tokio::time::timeout(patience, visitor::source(&mut stream));
            let Ok(Some(ip)) = source.await else {
                return;
            };
            if phones.0.brake.is_blocked(ip) {
                return;
            }
            let Some(seat) = Seat::take(&phones, ip) else {
                return;
            };
            // Kdo šifrování nedomluví, jen zabírá místo.
            let shake = tokio::time::timeout(patience, tls.accept(stream));
            let Ok(Ok(stream)) = shake.await else {
                return phones.0.brake.count(ip);
            };
            let visitor = Visitor::away(ip, phones);
            let door = Door::away(stream, &visitor, (place, seat));
            let _ = ready.send((door, visitor)).await;
        });
    }
}

struct Accepted(mpsc::Receiver<Connection>);

impl axum::serve::Listener for Accepted {
    type Io = Door<TlsStream<TcpStream>>;
    type Addr = Visitor;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.0.recv().await {
            Some(connection) => connection,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        // Adresa serveru se ptá jen na sebe, návštěva v ní žádná není.
        Ok(Visitor::home())
    }
}

fn refuse(status: StatusCode, why: &str) -> Response {
    (status, Json(json!({ "chyba": why }))).into_response()
}

/// Celý požadavek se vyřídí v jazyce telefonu, i odmítnutí.
async fn guard(
    ConnectInfo(visitor): ConnectInfo<Visitor>,
    Shared(server): Shared<Server>,
    request: Request,
    next: Next,
) -> Response {
    let lang = match request.headers().get(LANGUAGE) {
        Some(asked) if asked == "en" => Lang::En,
        _ => Lang::Cs,
    };
    reply::scope(lang, let_in(visitor, server, request, next)).await
}

/// Z internetu se bez klíče nikdo nedozví ani to, které cesty Luna zná. Po prvním špatném
/// pokusu se spojení zavře.
async fn let_in(visitor: Visitor, server: Server, request: Request, next: Next) -> Response {
    if !visitor.is_away() {
        return next.run(request).await;
    }
    let (mut parts, body) = request.into_parts();
    let known = Paired::from_request_parts(&mut parts, &server).await;
    match known {
        Ok(_) => {
            visitor.showed_key(true);
            next.run(Request::from_parts(parts, body)).await
        }
        Err(refusal) => {
            visitor.showed_key(false);
            ([(header::CONNECTION, "close")], refusal).into_response()
        }
    }
}

/// Požadavek od spárovaného telefonu. Bez platného klíče se tělo ani nečte.
struct Paired(Line);

impl FromRequestParts<Server> for Paired {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, server: &Server) -> Result<Self, Response> {
        // Už navázané spojení vypnutí serveru přežije.
        if !server.store.get().telefon {
            return Err(refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                crate::reply::Text("spojení je vypnuté", "the connection is off").now(),
            ));
        }
        let line = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "))
            .and_then(|key| server.phones.by_key(key))
            .ok_or_else(|| {
                refuse(
                    StatusCode::UNAUTHORIZED,
                    crate::reply::Text("telefon není spárovaný", "the phone is not paired").now(),
                )
            })?;
        let here = parts
            .headers
            .get(OPENS_HERE)
            .is_some_and(|v| v == "telefon");
        line.0.opens_here.store(here, Ordering::Relaxed);
        let can = parts.headers.get(CAN).and_then(|v| v.to_str().ok());
        let can = |what| can.is_some_and(|c| c.split(',').any(|c| c.trim() == what));
        let (pictures, alarms) = (can("obrazky"), can("budik"));
        line.0.shows_pictures.store(pictures, Ordering::Relaxed);
        line.0.sets_alarms.store(alarms, Ordering::Relaxed);
        Ok(Self(line))
    }
}

#[derive(Deserialize)]
struct Pair {
    kod: String,
    jmeno: String,
}

async fn pair(
    ConnectInfo(visitor): ConnectInfo<Visitor>,
    Shared(server): Shared<Server>,
    Json(asked): Json<Pair>,
) -> Response {
    if visitor.is_away() {
        return refuse(
            StatusCode::FORBIDDEN,
            crate::reply::Text("párovat jde jen doma", "pairing works only at home").now(),
        );
    }
    if !server.store.get().telefon {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::reply::Text("spojení je vypnuté", "the connection is off").now(),
        );
    }
    match server.phones.pair(&asked.kod, &asked.jmeno) {
        Ok(Some((key, name))) => {
            // Tohle se ukáže u počítače, jazyk telefonu tu neplatí.
            reply::within(server.store.get().jazyk, || {
                server.hud.set(
                    State::Done,
                    &crate::say!("Spárován telefon {name}", "Phone {name} is paired"),
                );
            });
            #[cfg(all(windows, not(test)))]
            crate::tray::notify(&crate::reply::within(server.store.get().jazyk, || {
                crate::say!(
                    "Spárován telefon {name}. Odebrat ho můžete v okně Luny.",
                    "Phone {name} is paired. You can remove it in Luna's window."
                )
            }));
            Json(json!({ "klic": key })).into_response()
        }
        Ok(None) => refuse(
            StatusCode::FORBIDDEN,
            crate::reply::Text(
                "kód neplatí, ukažte si nový",
                "the code is not valid, show a new one",
            )
            .now(),
        ),
        Err(e) => {
            crate::problem!("párování telefonu: {e:#}"; "pairing the phone: {e:#}");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::reply::Text(
                    "telefon se nepodařilo uložit",
                    "the phone could not be saved",
                )
                .now(),
            )
        }
    }
}

#[derive(Deserialize)]
struct After {
    #[serde(default)]
    od: u64,
}

struct Messages(mpsc::Receiver<Value>);

impl futures_core::Stream for Messages {
    type Item = Result<Sent, axum::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0
            .poll_recv(cx)
            .map(|message| message.map(|m| Sent::default().json_data(m)))
    }
}

/// V hlavičkách jdou i adresy pro cesty mimo domov, ať se telefon nemusí párovat znovu.
/// Prázdná znamená, že to uživatel vypnul. Když cesta jen zrovna neběží, hlavička chybí a
/// telefon si nechá, co ví.
async fn messages(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Query(after): Query<After>,
    asked: HeaderMap,
) -> Response {
    let background = asked.get(BACKGROUND).is_some_and(|v| v == "ano");
    line.0.background.store(background, Ordering::Relaxed);
    let s = server.store.get();
    let mut headers = HeaderMap::new();
    for (name, on, address) in [
        (
            AWAY,
            s.telefon_mimo_domov,
            away_address(&server.store).map(|ip| ip.to_string()),
        ),
        (TUNNEL, s.telefon_tunel, server.phones.tunnel().address()),
    ] {
        let value = if on { address } else { Some(String::new()) };
        if let Some(value) = value.and_then(|v| HeaderValue::try_from(v).ok()) {
            headers.insert(name, value);
        }
    }
    let sent = Sse::new(Messages(line.follow(after.od)))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)));
    (headers, sent).into_response()
}

/// Plán připomínek pro telefon, který se probudil jen na chvíli a zprávy nečeká.
async fn plan(Paired(line): Paired) -> Response {
    match line.0.plan.lock().unwrap().clone() {
        Some(plan) => Json(plan).into_response(),
        None => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::reply::Text("plán ještě není", "there is no plan yet").now(),
        ),
    }
}

/// Telefon se vrátil domů. Vrátí, co má připomenout, a u počítače to Luna řekne sama.
async fn came_home(
    ConnectInfo(visitor): ConnectInfo<Visitor>,
    _: Paired,
    Shared(server): Shared<Server>,
) -> Response {
    if visitor.is_away() {
        return refuse(
            StatusCode::FORBIDDEN,
            crate::reply::Text(
                "z internetu nikdo domů nepřišel",
                "nobody comes home over the internet",
            )
            .now(),
        );
    }
    match server.tools.reminders.came_home(Now::local()) {
        Ok(said) => Json(json!({ "pripominky": said })).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
    }
}

#[derive(Deserialize)]
struct Say {
    text: String,
}

async fn say(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Json(said): Json<Say>,
) -> Response {
    let text = said.text.trim();
    if text.is_empty() || text.chars().count() > LONGEST_TEXT {
        return refuse(
            StatusCode::BAD_REQUEST,
            crate::reply::Text(
                "text je prázdný nebo moc dlouhý",
                "the text is empty or too long",
            )
            .now(),
        );
    }
    server.send(line, Order::Text(text.into())).into_response()
}

#[derive(Deserialize)]
struct Answer {
    id: u64,
    ano: bool,
}

async fn answer(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Json(said): Json<Answer>,
) -> Response {
    let order = Order::Answer {
        question: said.id,
        yes: said.ano,
    };
    server.send(line, order).into_response()
}

async fn quiet(Paired(line): Paired, Shared(server): Shared<Server>) -> StatusCode {
    server.send(line, Order::Stop)
}

#[derive(Deserialize)]
struct StopWork {
    id: u64,
}

async fn stop_work(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Json(work): Json<StopWork>,
) -> StatusCode {
    server.send(line, Order::StopWork(work.id))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum How {
    Hotovo,
    Ceka,
    Chyba,
}

#[derive(Deserialize)]
struct Told {
    id: u64,
    stav: How,
    #[serde(default)]
    text: String,
}

async fn opened(Paired(line): Paired, Json(told): Json<Told>) -> StatusCode {
    let how = match told.stav {
        How::Hotovo => Opened::Done,
        How::Ceka => Opened::Waiting,
        // Důvod zazní nahlas.
        How::Chyba => Opened::Failed(told.text.chars().take(LONGEST_REASON).collect()),
    };
    line.opened(told.id, how);
    StatusCode::ACCEPTED
}

/// Nakreslený obrázek. Nový dostane jen telefon, který si o něj řekl, číslo události patří
/// obrázku z historie. Splést se nemůžou, nová čísla začínají časem v milisekundách.
async fn picture(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Url(id): Url<u64>,
) -> Response {
    let new = {
        let pictures = line.0.pictures.lock().unwrap();
        let found = pictures.iter().find(|(number, _)| *number == id);
        found.map(|(_, data)| data.as_ref().clone())
    };
    let old = || crate::history::picture(&server.tools.db, i64::try_from(id).ok()?);
    match new.or_else(old) {
        Some(data) => ([(header::CONTENT_TYPE, "image/png")], data).into_response(),
        None => refuse(
            StatusCode::NOT_FOUND,
            crate::reply::Text("obrázek už nemám", "I no longer have the picture").now(),
        ),
    }
}

#[derive(Deserialize)]
struct With {
    text: String,
    #[serde(default)]
    fotky: Vec<String>,
    #[serde(default)]
    vlozeno: String,
    #[serde(default)]
    soubory: Vec<SentFile>,
}

#[derive(Deserialize)]
struct SentFile {
    jmeno: String,
    data: String,
}

/// Fotky, soubory, text nebo odkaz. Bez věty se udělá to, co je z přílohy nejspíš jasné.
async fn attachment(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Json(sent): Json<With>,
) -> Response {
    let photos = match attached::photos(&sent.fotky) {
        Ok(photos) => photos,
        Err(e) => return refuse(StatusCode::BAD_REQUEST, &format!("{e:#}")),
    };
    if sent.soubory.len() > attached::MOST_FILES {
        return refuse(
            StatusCode::BAD_REQUEST,
            crate::reply::Text("souborů je moc najednou", "too many files at once").now(),
        );
    }
    let files = sent.soubory.iter();
    let files = match files.map(|f| attached::file(&f.jmeno, &f.data)).collect() {
        Ok(files) => files,
        Err(e) => return refuse(StatusCode::BAD_REQUEST, &format!("{e:#}")),
    };
    let attached = Attached {
        files,
        photos,
        text: sent.vlozeno.trim().into(),
        ..Attached::default()
    };
    let text = sent.text.trim();
    let long = |text: &str, most| text.chars().count() > most;
    if long(text, LONGEST_TEXT) || long(&attached.text, attached::LONGEST_TEXT) {
        return refuse(
            StatusCode::BAD_REQUEST,
            crate::reply::Text("text je moc dlouhý", "the text is too long").now(),
        );
    }
    if attached == Attached::default() {
        return refuse(
            StatusCode::BAD_REQUEST,
            crate::reply::Text("příloha je prázdná", "the attachment is empty").now(),
        );
    }
    // Bez slov zůstane věta prázdná, doplní ji Luna a řeč rozhovoru nezmění.
    server
        .send(line, Order::With(text.into(), attached))
        .into_response()
}

/// Konec nepřetržitého rozhovoru. Telefon posílá přepis, jak zazněl, i anglický.
fn ends_talk(text: &str) -> bool {
    crate::mixed::either(text, |said| crate::wake::is_goodbye(said).then_some(())).is_some()
}

/// Přepíše nahrávku a rovnou ji vyřídí jako větu.
async fn recording(Paired(line): Paired, Shared(server): Shared<Server>, wav: Bytes) -> Response {
    match transcribe(&line, &server, wav).await {
        Ok(text) => {
            if let Some(text) = &text {
                server.send(line, Order::Text(text.clone()));
            }
            let end = text.as_deref().is_some_and(ends_talk);
            Json(json!({ "text": text, "konec": end })).into_response()
        }
        Err(refusal) => refusal,
    }
}

/// Jen přepíše nahrávku. Větu pak pošle telefon sám i s fotkami.
async fn transcript(Paired(line): Paired, Shared(server): Shared<Server>, wav: Bytes) -> Response {
    match transcribe(&line, &server, wav).await {
        Ok(text) => {
            line.state(State::Idle, "", "");
            Json(json!({ "text": text })).into_response()
        }
        Err(refusal) => refusal,
    }
}

async fn transcribe(line: &Line, server: &Server, wav: Bytes) -> Result<Option<String>, Response> {
    if wav.get(..4) != Some(b"RIFF") || wav.get(8..12) != Some(b"WAVE") {
        return Err(refuse(
            StatusCode::BAD_REQUEST,
            crate::reply::Text("nahrávka není WAV", "the recording is not a WAV").now(),
        ));
    }
    line.state(
        State::Working,
        crate::reply::Text("Přepisuji", "Transcribing").now(),
        "",
    );
    let hex = Arc::clone(&server.hex);
    let heard = crate::reply::spawn_blocking(move || crate::wake::transcribe_wav(&hex, &wav)).await;
    match heard {
        Ok(Ok(Some(text))) => Ok(Some(text)),
        Ok(Ok(None)) => {
            line.state(State::Idle, "", "");
            Ok(None)
        }
        Ok(Err(e)) => {
            line.state(
                State::Error,
                crate::reply::Text(
                    "Přepis řeči nefunguje",
                    "Speech transcription does not work",
                )
                .now(),
                "",
            );
            Err(refuse(StatusCode::SERVICE_UNAVAILABLE, &format!("{e:#}")))
        }
        Err(_) => Err(refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::reply::Text("vnitřní chyba", "internal error").now(),
        )),
    }
}

/// Namluví zprávu stejným hlasem, jaký má Luna u počítače.
async fn sound(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Url(id): Url<u64>,
) -> Response {
    let Some((text, lang)) = line.text_of(id) else {
        return refuse(
            StatusCode::NOT_FOUND,
            crate::reply::Text("zprávu už nemám", "I no longer have the message").now(),
        );
    };
    let Some(voice) = &server.voice else {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::reply::Text("hlas je vypnutý", "the voice is off").now(),
        );
    };
    record(voice, &text, lang, 1).await
}

/// Namluví jednu větu zprávy. Telefon ji přehrává, zatímco se další teprve namlouvají.
async fn sentence(
    Paired(line): Paired,
    Shared(server): Shared<Server>,
    Url((id, part)): Url<(u64, usize)>,
) -> Response {
    let parts = line
        .text_of(id)
        .map(|(text, lang)| (markdown::pieces(&text), lang));
    let Some((parts, text, lang)) =
        parts.and_then(|(p, lang)| Some((p.len(), p.into_iter().nth(part)?, lang)))
    else {
        return refuse(
            StatusCode::NOT_FOUND,
            crate::reply::Text("zprávu už nemám", "I no longer have the message").now(),
        );
    };
    let Some(voice) = &server.voice else {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::reply::Text("hlas je vypnutý", "the voice is off").now(),
        );
    };
    record(voice, &text, lang, parts).await
}

/// Zvuk a z kolika takových se zpráva skládá.
async fn record(voice: &Narrator, text: &str, lang: Option<Lang>, parts: usize) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "audio/wav".to_string()),
        (HeaderName::from_static("x-casti"), parts.to_string()),
    ];
    match voice.record(text, lang).await {
        Some(wav) => (headers, wav).into_response(),
        None => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::reply::Text("hlas nefunguje", "the voice does not work").now(),
        ),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn talk_is_ended_in_english_too() {
        for said in ["that's all", "that's enough", "enough", "to je vše"] {
            assert!(ends_talk(said), "{said}");
        }
        for said in ["that's all I need to buy", "don't stop", "what time is it"] {
            assert!(!ends_talk(said), "{said}");
        }
    }

    /// Telefon a zprávy, které mu Luna pošle.
    pub fn fake_phone(name: &str) -> (Line, broadcast::Receiver<Option<Value>>) {
        let line = Line::new(name);
        let events = line.0.events.subscribe();
        (line, events)
    }

    /// Co aplikace dostane, zkouší v emulátoru `android/zkouska/zkouska.py` na stejném souboru.
    #[tokio::test]
    async fn formatted_answer_matches_what_the_app_is_tested_with() {
        let answer = "Stačí **dva kroky**, víc je v [návodu](https://git-scm.com/docs). Trvá to *chvilku*.\n\n\
            ## Postup\n1. Otevřete složku projektu. Musí být čistá.\n2. Spusťte `git pull`\n   - i s větvemi\n\n\
            ```powershell\ncd Z:\\Projekt\ngit pull\n```\n\n\
            | Příkaz | Co udělá |\n|---|---|\n| fetch | jen stáhne |\n| pull | stáhne a *sloučí* |\n\n\
            > Rozdělanou práci nejdřív uložte.";
        let line = Line::new("a");
        for (i, piece) in markdown::pieces(answer).iter().enumerate() {
            line.reply(piece, "Claude Sonnet 5.6", i > 0);
        }
        let kept: Vec<Value> = line
            .0
            .kept
            .lock()
            .unwrap()
            .iter()
            .map(|(_, m, _)| m.clone())
            .collect();
        let shown: Vec<Value> = kept
            .iter()
            .cloned()
            .map(|mut m| {
                m.as_object_mut().unwrap().remove("id");
                m
            })
            .collect();
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/android/zkouska/odpoved.json");
        if std::env::var_os("LUNA_ZAPSAT").is_some() {
            std::fs::write(file, serde_json::to_string_pretty(&shown).unwrap() + "\n").unwrap();
        }
        let expected: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(shown, expected, "po změně spusťte s LUNA_ZAPSAT=1");
        // Hlas dostane slova, kód ne.
        let last = kept
            .iter()
            .find(|m| m["bloky"][0]["druh"] == "kod")
            .unwrap();
        let id = last["id"].as_u64().unwrap();
        assert_eq!(line.text_of(id).unwrap().0, "Kód vidíte v rozhovoru.");
    }

    #[test]
    fn code_pairs_one_phone_and_only_once() {
        let phones = Phones::default();
        assert!(phones.pair("cokoli", "X").unwrap().is_none());
        let code = phones.start_pairing().unwrap();
        assert_eq!(code.len(), 32);
        assert!(phones.is_pairing(&code) && !phones.is_pairing("jiný"));
        assert!(phones.pair("jiný", "X").unwrap().is_none());
        let (key, name) = phones.pair(&code, "Pixel\n 8 ").unwrap().unwrap();
        assert_eq!(name, "Pixel 8");
        assert!(phones.pair(&code, "Druhý").unwrap().is_none());
        assert!(!phones.is_pairing(&code));
        assert!(phones.by_key(&key).is_some());
        assert!(phones.by_key("").is_none() && phones.by_key(&code).is_none());
        let id = phones.list()[0].0.clone();
        phones.remove(&id).unwrap();
        assert!(phones.by_key(&key).is_none() && phones.list().is_empty());
    }

    #[test]
    fn guessing_cancels_the_code() {
        let phones = Phones::default();
        let code = phones.start_pairing().unwrap();
        for _ in 0..TRIES {
            assert!(phones.pair("špatně", "X").unwrap().is_none());
        }
        assert!(phones.pair(&code, "X").unwrap().is_none());
    }

    #[test]
    fn picture_goes_only_to_phones_that_can_show_it() {
        let phones = Phones::default();
        for name in ["Nový", "Starý"] {
            let code = phones.start_pairing().unwrap();
            phones.pair(&code, name).unwrap().unwrap();
        }
        let lines: Vec<Line> = phones
            .list()
            .iter()
            .map(|(id, _)| phones.line(id))
            .collect();
        let picture = Arc::new(vec![1, 2, 3]);
        assert!(!phones.picture("hroch", &picture));
        lines[0].set_shows_pictures();
        assert!(phones.picture("hroch", &picture));
        let kept = |l: &Line| l.0.kept.lock().unwrap().len();
        assert_eq!((kept(&lines[0]), kept(&lines[1])), (1, 0));
    }

    #[test]
    fn phones_survive_a_restart_without_their_keys() {
        let dir = std::env::temp_dir().join(format!("luna-telefon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phones = Phones::open(&dir).unwrap();
        let code = phones.start_pairing().unwrap();
        let (key, _) = phones.pair(&code, "Pixel").unwrap().unwrap();
        let stored = std::fs::read_to_string(dir.join("telefon/telefony.json")).unwrap();
        assert!(stored.contains("Pixel") && !stored.contains(&key));
        assert!(Phones::open(&dir).unwrap().by_key(&key).is_some());
        // Poškozený seznam se nesmí tiše zahodit.
        std::fs::write(dir.join("telefon/telefony.json"), "{").unwrap();
        assert!(Phones::open(&dir).is_err());
        let first = identity(&dir).unwrap();
        assert_eq!(first, identity(&dir).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_home_addresses_are_let_in() {
        for ip in ["192.168.1.7", "10.0.0.3", "172.20.1.1", "127.0.0.1"] {
            assert!(is_home(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "100.64.0.1", "0.0.0.0"] {
            assert!(!is_home(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn own_vpn_is_let_in_only_when_allowed() {
        let ip = |text: &str| text.parse::<Ipv4Addr>().unwrap();
        let (home, mine) = (ip("192.168.1.5"), ip("100.101.7.8"));
        let away = |from: &str, to, on| is_let_in(ip(from), to, Some(mine), on);
        assert!(away("100.90.1.2", mine, true) && !away("100.90.1.2", mine, false));
        // Stejný rozsah používají i mobilní operátoři, odjinud než z VPN se proto nebere.
        assert!(!away("100.90.1.2", home, true) && !away("8.8.8.8", mine, true));
        assert!(away("192.168.1.9", home, false) && !away("10.8.0.3", mine, false));
        assert!(!is_let_in(ip("100.90.1.2"), mine, None, true));
        assert!(is_let_in(ip("192.168.1.9"), home, None, false));
    }

    #[tokio::test]
    async fn phone_gets_what_it_missed() {
        let line = Line::new("a");
        line.say("první");
        let first = line.0.kept.lock().unwrap()[0].0;
        line.say("druhá");
        line.ask("Mám?", Some("git push"), true);
        let mut stream = line.follow(first);
        let mut kinds = Vec::new();
        for _ in 0..4 {
            let message = stream.recv().await.unwrap();
            kinds.push(message["typ"].as_str().unwrap().to_string());
            assert_ne!(message["text"], "první");
        }
        assert_eq!(kinds, ["jarvis", "otazka", "prace", "stav"]);
        assert_eq!(line.text_of(line.question().unwrap().0).unwrap().0, "Mám?");
        assert_eq!(line.text_of(first).unwrap().0, "první");
        line.settled();
        assert_eq!(stream.recv().await.unwrap()["typ"], "vyrizeno");
        // Plán přijde, jen když se změní. Kdo se připojí později, dostane ho taky.
        let plan = |at| plan_message(&[(at, "Připomínka: zubař.".into())], false);
        line.plan(&plan(1));
        line.plan(&plan(1));
        line.plan(&plan(2));
        for expected in ["1970-01-01 00:00:01", "1970-01-01 00:00:02"] {
            let message = stream.recv().await.unwrap();
            assert_eq!(message["polozky"][0]["kdy"], expected);
        }
        assert_eq!(line.follow(u64::MAX).recv().await.unwrap()["typ"], "plan");
        line.close();
        assert!(stream.recv().await.is_none());
    }

    /// Jeden požadavek přes skutečné šifrované spojení. Vrátí stav a tělo.
    async fn call(port: u16, cert: &[u8], key: &str, what: &str, body: &str) -> (u16, String) {
        let answer = request(port, cert, key, what, body);
        let answer = tokio::time::timeout(Duration::from_secs(10), answer).await;
        answer.unwrap_or_else(|_| panic!("server neodpověděl na {what}"))
    }

    async fn request(port: u16, cert: &[u8], key: &str, what: &str, body: &str) -> (u16, String) {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        exchange(stream, cert, key, what, body).await.unwrap()
    }

    /// Nic, když druhá strana zavřela dřív, než odpověděla.
    async fn exchange(
        stream: TcpStream,
        cert: &[u8],
        key: &str,
        what: &str,
        body: &str,
    ) -> Option<(u16, String)> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio_rustls::{TlsConnector, rustls};
        let mut roots = rustls::RootCertStore::empty();
        roots.add(CertificateDer::from(cert.to_vec())).unwrap();
        let config =
            rustls::ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth();
        let name = "jarvis.local".try_into().unwrap();
        let mut stream = TlsConnector::from(Arc::new(config))
            .connect(name, stream)
            .await
            .ok()?;
        let request = format!(
            "{what} HTTP/1.1\r\nHost: jarvis.local\r\nAuthorization: Bearer {key}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        // Bez toho zůstane konec velkého požadavku viset v šifrování.
        stream.flush().await.unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer).await;
        let answer = String::from_utf8_lossy(&answer).to_string();
        let (head, body) = answer.split_once("\r\n\r\n")?;
        Some((head[9..12].parse().unwrap(), body.into()))
    }

    #[tokio::test]
    async fn server_talks_only_to_paired_phones() {
        let dir = std::env::temp_dir().join(format!("luna-server-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phones = Phones::open(&dir).unwrap();
        let (server, mut received) = bare_server(phones.clone(), "telefon-server");
        let store = server.store.clone();
        let tools = Arc::clone(&server.tools);
        // Uvolněný a znovu otevřený port by mezitím mohl dostat jiný test.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let tasks = server.serve(listener, false).unwrap();
        let (cert, _) = identity(&dir.join("telefon")).unwrap();
        let hello = r#"{"text":"kolik je hodin"}"#;
        for path in [
            "/rekni",
            "/odpovez",
            "/ticho",
            "/nahravka",
            "/prepis",
            "/prilohy",
            "/sparovat",
            "/ukoly",
            "/historie",
            "/otevreno",
        ] {
            let (status, _) = call(port, &cert, "x", &format!("POST {path}"), hello).await;
            assert!([401, 422].contains(&status), "{path}: {status}");
        }
        for path in [
            "/zpravy",
            "/zvuk/1",
            "/zvuk/1/0",
            "/plan",
            "/ukoly",
            "/historie",
            "/historie/1",
            "/obrazek/1",
        ] {
            assert_eq!(
                call(port, &cert, "", &format!("GET {path}"), "").await.0,
                401
            );
        }
        let wrong = r#"{"kod":"x","jmeno":"Cizí"}"#;
        assert_eq!(call(port, &cert, "", "POST /sparovat", wrong).await.0, 403);
        assert!(received.try_recv().is_err());

        let code = phones.start_pairing().unwrap();
        let pair = json!({ "kod": code, "jmeno": "Pixel" }).to_string();
        let (status, body) = call(port, &cert, "", "POST /sparovat", &pair).await;
        assert_eq!(status, 200, "{body}");
        let key = serde_json::from_str::<Value>(&body).unwrap()["klic"].clone();
        let key = key.as_str().unwrap();
        assert_eq!(call(port, &cert, key, "POST /rekni", hello).await.0, 202);
        let Some(Input::Phone(_, order)) = received.recv().await else {
            panic!("povel nedorazil");
        };
        assert_eq!(order, Order::Text("kolik je hodin".into()));
        for (path, body, expected) in [
            ("POST /rekni", r#"{"text":" "}"#, 400),
            ("POST /nahravka", "tohle není zvuk", 400),
            ("POST /prepis", "tohle není zvuk", 400),
            ("POST /prilohy", r#"{"text":"co to je"}"#, 400),
            ("POST /prilohy", r#"{"text":"","fotky":["aaaa"]}"#, 400),
            (
                "POST /prilohy",
                r#"{"text":"","soubory":[{"jmeno":"a.txt","data":"?"}]}"#,
                400,
            ),
            ("GET /zvuk/1", "", 404),
            ("GET /zvuk/1/0", "", 404),
        ] {
            assert_eq!(
                call(port, &cert, key, path, body).await.0,
                expected,
                "{path}"
            );
        }
        // Fotka smí být větší než obyčejná věta a otázku k ní uživatel psát nemusí.
        let photo = format!("/9j/{}", "A".repeat(400_000));
        let body = json!({ "text": "", "fotky": [photo] }).to_string();
        assert_eq!(call(port, &cert, key, "POST /prilohy", &body).await.0, 202);
        let Some(Input::Phone(_, Order::With(text, attached))) = received.recv().await else {
            panic!("fotka nedorazila");
        };
        assert_eq!((text.as_str(), attached.photos.len()), ("", 1));
        let add = r#"{"pridej":"zalít kytky"}"#;
        let (status, body) = call(port, &cert, key, "POST /ukoly", add).await;
        assert!(status == 200 && body.contains("zalít kytky"), "{body}");
        let (status, body) = call(port, &cert, key, "GET /ukoly", "").await;
        assert!(status == 200 && body.contains("zalít kytky"), "{body}");
        let (status, body) = call(
            port,
            &cert,
            key,
            "POST /ukoly",
            r#"{"hotovo":{"id":1,"den":null}}"#,
        )
        .await;
        assert!(status == 409 && body.contains("chyba"), "{body}");
        // Historie: hledání, navázání a smazání.
        let at = Now::local().stamp();
        tools.db.record_at(at, "uživatel", "kolik váží hroch");
        tools.db.record_at(at, "Luna", "Tři tuny.");
        let (status, body) = call(
            port,
            &cert,
            key,
            "GET /historie?hledej=v%C3%A1%C5%BE%C3%AD",
            "",
        )
        .await;
        assert!(status == 200 && body.contains("Kolik váží hroch"), "{body}");
        let list = serde_json::from_str::<Value>(&body).unwrap();
        let id = list["rozhovory"][0]["id"].as_i64().unwrap();
        let (status, body) = call(port, &cert, key, &format!("GET /historie/{id}"), "").await;
        assert!(status == 200 && body.contains("Tři tuny."), "{body}");
        for (body, expected) in [
            (r#"{"nova":{}}"#.into(), Order::NewTalk),
            (format!(r#"{{"navaz":{id}}}"#), Order::Resume(id)),
            // Běžící rozhovor po smazání skončí.
            (format!(r#"{{"smaz":{id}}}"#), Order::NewTalk),
        ] {
            assert_eq!(call(port, &cert, key, "POST /historie", &body).await.0, 200);
            let Some(Input::Phone(_, order)) = received.recv().await else {
                panic!("povel nedorazil");
            };
            assert_eq!(order, expected);
        }
        let gone = format!(r#"{{"navaz":{id}}}"#);
        assert_eq!(call(port, &cert, key, "POST /historie", &gone).await.0, 409);
        assert_eq!(call(port, &cert, key, "GET /plan", "").await.0, 503);
        phones.plan(&[(0, "Připomínka: zubař.".into())], false);
        let (status, body) = call(port, &cert, key, "GET /plan", "").await;
        assert_eq!(status, 200);
        let plan = serde_json::from_str::<Value>(&body).unwrap();
        let item = json!({ "kdy": "1970-01-01 00:00:00", "text": "Připomínka: zubař." });
        assert_eq!(plan["polozky"], json!([item]));
        // Příchod domů: poprvé se připomene, podruhé už není co.
        let now = Now::local();
        let add = |text| {
            tools
                .reminders
                .add(now.stamp(), text, crate::when::Repeat::Jednou, true, now)
        };
        add("koš").unwrap();
        for expected in [
            r#"{"pripominky":["Připomínka: koš."]}"#,
            r#"{"pripominky":[]}"#,
        ] {
            let (status, body) = call(port, &cert, key, "POST /doma", "{}").await;
            assert_eq!((status, body.as_str()), (200, expected));
        }
        // Odebraný telefon i vypnuté spojení: konec hned.
        store.change(|s| s.telefon = false).unwrap();
        assert_eq!(call(port, &cert, key, "POST /rekni", hello).await.0, 503);
        store.change(|s| s.telefon = true).unwrap();
        phones.remove(&phones.list()[0].0).unwrap();
        assert_eq!(call(port, &cert, key, "POST /rekni", hello).await.0, 401);
        tasks.iter().for_each(JoinHandle::abort);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Telefon připomínku a časovač pozná jen podle slov, která tu Luna skutečně řekne.
    #[test]
    fn phone_knows_reminders_in_both_languages() {
        use crate::when::Repeat;
        let app = concat!(
            include_str!("../android/app/src/main/java/io/github/dyeabel/jarvis/Pozadi.kt"),
            include_str!("../android/app/src/main/java/io/github/dyeabel/jarvis/Upozorneni.kt"),
        );
        let known: Vec<Vec<&str>> = app
            .lines()
            .filter(|line| line.trim_end().ends_with("// protokol"))
            .map(|line| line.split('"').skip(1).step_by(2).collect())
            .collect();
        assert_eq!(known.len(), 2, "{known:?}");
        let now = Now::parse("2026-12-23 10:00:00").unwrap();
        for (lang, words) in [Lang::Cs, Lang::En].into_iter().zip(&known) {
            let [reminder, missed, timer, ended, late] = words[..] else {
                panic!("{words:?}");
            };
            reply::within(lang, || {
                let (tools, _) = crate::tools::tests::fake_tools(&format!("telefon-vety-{lang:?}"));
                let at = now.stamp() + 60;
                let add = |text| tools.reminders.add(at, text, Repeat::Jednou, false, now);
                add("léky").unwrap();
                let said = tools.reminders.upcoming(now, 1).remove(0).1;
                assert_eq!(said, format!("{reminder}léky."));
                let said = tools
                    .reminders
                    .due(Now::from_stamp(at + 5 * 3600))
                    .remove(0);
                assert!(said.starts_with(missed), "{said}");
                assert_eq!(said.split_once(": ").unwrap().1, "léky.");
                for (seconds, label) in [(600, ""), (3725, "vajíčka")] {
                    tools.timers.set(seconds, label).unwrap();
                    let set = tools.timers.all().pop().unwrap();
                    let (said, said_late) = (set.announced(false), set.announced(true));
                    assert!(said.starts_with(timer) && said.contains(ended), "{said}");
                    assert_eq!(said_late.replacen(late, ended, 1), said);
                    assert_ne!(said_late, said);
                }
            });
        }
    }

    #[tokio::test]
    async fn request_answers_in_the_language_of_the_phone() {
        let dir = std::env::temp_dir().join(format!("luna-jazyk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phones = Phones::open(&dir).unwrap();
        let (server, mut received) = bare_server(phones.clone(), "telefon-jazyk");
        let tools = Arc::clone(&server.tools);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let tasks = server.serve(listener, false).unwrap();
        let (cert, _) = identity(&dir.join("telefon")).unwrap();
        let code = phones.start_pairing().unwrap();
        let key = phones.pair(&code, "Pixel").unwrap().unwrap().0;
        tools.tasks.add("zavolat účetní do zítřka").unwrap();
        // Další hlavička se veze za klíčem.
        let with = |key: &str, lang: &str| format!("{key}\r\nX-Jazyk: {lang}");
        for (lang, due, refused, wrong) in [
            (
                "en",
                "tomorrow",
                "the phone is not paired",
                "the code is not valid",
            ),
            ("cs", "zítra", "telefon není spárovaný", "kód neplatí"),
            ("de", "zítra", "telefon není spárovaný", "kód neplatí"),
            ("", "zítra", "telefon není spárovaný", "kód neplatí"),
        ] {
            let (known, unknown) = match lang {
                "" => (key.clone(), "x".into()),
                lang => (with(&key, lang), with("x", lang)),
            };
            let (status, body) = call(port, &cert, &known, "GET /ukoly", "").await;
            assert_eq!(status, 200, "{body}");
            let all = serde_json::from_str::<Value>(&body).unwrap();
            assert_eq!(all["ukoly"][0]["termin"], due, "{lang}");
            let (status, body) = call(port, &cert, &unknown, "GET /ukoly", "").await;
            assert_eq!(status, 401);
            assert!(body.contains(refused), "{lang}: {body}");
            let pair = r#"{"kod":"x","jmeno":"Cizí"}"#;
            let (_, body) = call(port, &cert, &unknown, "POST /sparovat", pair).await;
            assert!(body.contains(wrong), "{lang}: {body}");
        }
        // Rozhovor má řeč podle věty a připomínka tu, ve které vznikla.
        let english = with(&key, "en");
        phones.line(&phones.list()[0].0).say("Je poledne.");
        let hello = r#"{"text":"kolik je hodin"}"#;
        assert_eq!(
            call(port, &cert, &english, "POST /rekni", hello).await.0,
            202
        );
        let Some(Input::Phone(line, Order::Text(text))) = received.recv().await else {
            panic!("povel nedorazil");
        };
        assert_eq!(text, "kolik je hodin");
        let id = line.0.kept.lock().unwrap()[0].0;
        assert_eq!(
            line.text_of(id).unwrap(),
            ("Je poledne.".into(), Some(Lang::Cs))
        );
        let now = Now::local();
        tools
            .reminders
            .add(now.stamp(), "koš", crate::when::Repeat::Jednou, true, now)
            .unwrap();
        let (_, body) = call(port, &cert, &english, "POST /doma", "{}").await;
        assert_eq!(body, r#"{"pripominky":["Připomínka: koš."]}"#);
        tasks.iter().for_each(JoinHandle::abort);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn opened_is_told_only_to_the_same_phone() {
        let dir = std::env::temp_dir().join(format!("luna-otevreno-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phones = Phones::open(&dir).unwrap();
        let pair = |name: &str| {
            let code = phones.start_pairing().unwrap();
            phones.pair(&code, name).unwrap().unwrap().0
        };
        let (mine, other) = (pair("Můj"), pair("Jiný"));
        let (server, _received) = bare_server(phones.clone(), "telefon-otevreno");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let tasks = server.serve(listener, false).unwrap();
        let (cert, _) = identity(&dir.join("telefon")).unwrap();
        let line = phones.by_key(&mine).unwrap();
        let alarm = Open::Alarm {
            hour: 7,
            minute: 0,
            days: 0,
            label: "budíček".into(),
        };
        assert!(line.order(&alarm).is_none(), "bez spojení není komu");

        let mut events = line.0.events.subscribe();
        let mut done = line.order(&alarm).unwrap();
        let sent = events.recv().await.unwrap().unwrap();
        let id = sent["id"].as_u64().unwrap();
        assert_eq!(
            sent,
            json!({ "typ": "otevri", "co": "budik", "hodina": 7, "minuta": 0, "dny": [],
                    "text": "budíček", "id": id })
        );
        let told = |id: u64, how: &str, why: &str| {
            json!({ "id": id, "stav": how, "text": why }).to_string()
        };
        let send = |key: &str, body: String| {
            let (key, cert) = (key.to_string(), cert.clone());
            async move { call(port, &cert, &key, "POST /otevreno", &body).await.0 }
        };
        assert_eq!(send("cizí", told(id, "hotovo", "")).await, 401);
        assert_eq!(send(&mine, told(id + 1, "hotovo", "")).await, 202);
        assert_eq!(send(&other, told(id, "hotovo", "")).await, 202);
        assert_eq!(send(&mine, told(id, "možná", "")).await, 422);
        assert!(done.try_recv().is_err(), "potvrdilo to něco cizího");
        assert_eq!(send(&mine, told(id, "hotovo", "")).await, 202);
        assert_eq!(done.await.unwrap(), Opened::Done);

        let failed = line.order(&alarm).unwrap();
        let id = events.recv().await.unwrap().unwrap()["id"]
            .as_u64()
            .unwrap();
        assert_eq!(send(&mine, told(id, "chyba", "nejde")).await, 202);
        assert_eq!(failed.await.unwrap(), Opened::Failed("nejde".into()));

        let waits = line.order(&alarm).unwrap();
        let id = events.recv().await.unwrap().unwrap()["id"]
            .as_u64()
            .unwrap();
        assert_eq!(send(&mine, told(id, "ceka", "")).await, 202);
        assert_eq!(waits.await.unwrap(), Opened::Waiting);

        for (can, sets, shows) in [("obrazky,budik", true, true), ("obrazky", false, true)] {
            let key = format!("{mine}\r\nX-Umi: {can}");
            assert_eq!(send(&key, told(0, "hotovo", "")).await, 202);
            assert_eq!((line.sets_alarms(), line.shows_pictures()), (sets, shows));
        }
        tasks.iter().for_each(JoinHandle::abort);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn phone_in_the_background_is_not_open() {
        let dir = std::env::temp_dir().join(format!("luna-pozadi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phones = Phones::open(&dir).unwrap();
        let pair = |name: &str| {
            let code = phones.start_pairing().unwrap();
            phones.pair(&code, name).unwrap().unwrap().0
        };
        let (key, other) = (pair("Můj"), pair("Jiný"));
        let (server, _received) = bare_server(phones.clone(), "telefon-pozadi");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let _running = Serving(server.serve(listener, false).unwrap());
        let (cert, _) = identity(&dir.join("telefon")).unwrap();
        // Spojení se zprávami trvá, dokud ho někdo nezavře.
        let listen = |key: &str, headers: &str| {
            let (key, cert) = (format!("{key}{headers}"), cert.clone());
            tokio::spawn(async move { request(port, &cert, &key, "GET /zpravy?od=0", "").await })
        };
        let until = async |what: &str, is: &dyn Fn() -> bool| {
            for _ in 0..200 {
                if is() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("nestalo se: {what}");
        };
        let line = phones.by_key(&key).unwrap();
        assert!(!line.is_connected() && !line.is_open());

        let hidden = listen(&key, "\r\nX-Pozadi: ano");
        until("spojení na pozadí", &|| line.is_connected()).await;
        assert!(!line.is_open());
        let shown = listen(&key, "");
        until("otevřená aplikace", &|| line.is_open()).await;
        hidden.abort();
        shown.abort();
        until("odpojení", &|| !line.is_connected()).await;
        assert!(!line.is_open());

        let _hidden = listen(&key, "\r\nX-Pozadi: ano");
        until("zpátky na pozadí", &|| line.is_connected()).await;
        call(port, &cert, &key, "GET /plan", "").await;
        assert!(!line.is_open(), "jiná trasa o viditelnosti nerozhoduje");

        // Poslední se ozval druhý telefon, připojený má ale přednost a otevřený ještě větší.
        call(port, &cert, &other, "GET /plan", "").await;
        assert!(phones.nearest() == Some(line.clone()));
        let second = phones.by_key(&other).unwrap();
        let shown = listen(&other, "");
        until("druhý otevřený", &|| second.is_open()).await;
        call(port, &cert, &key, "GET /plan", "").await;
        assert!(phones.nearest() == Some(second.clone()));
        shown.abort();
        until("druhý odpojený", &|| !second.is_connected()).await;
        assert!(phones.nearest() == Some(line));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Dveře pro tunel: jeden požadavek na spojení, před ním řádek se skutečnou adresou.
    async fn from_net(port: u16, cert: &[u8], ip: &str, key: &str, what: &str, body: &str) -> u16 {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let line = format!("PROXY TCP4 {ip} 100.97.41.120 5000 443\r\n");
        tokio::io::AsyncWriteExt::write_all(&mut stream, line.as_bytes())
            .await
            .unwrap();
        let answer = exchange(stream, cert, key, what, body);
        let answer = tokio::time::timeout(Duration::from_secs(10), answer).await;
        answer.unwrap().map_or(0, |(status, _)| status)
    }

    #[tokio::test]
    async fn internet_gets_in_only_with_a_key() {
        let dir = std::env::temp_dir().join(format!("luna-tunel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phones = Phones::open(&dir).unwrap();
        let (server, mut received) = bare_server(phones.clone(), "telefon-tunel");
        let home = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let net = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let [near, far] = [&home, &net].map(|l| l.local_addr().unwrap().port());
        let _running = [
            Serving(server.serve(home, false).unwrap()),
            Serving(server.serve(net, true).unwrap()),
        ];
        let (cert, _) = identity(&dir.join("telefon")).unwrap();
        let hello = r#"{"text":"kolik je hodin"}"#;
        let [me, stranger] = ["203.0.113.5", "203.0.113.9"];

        // Ani se správným kódem se z internetu nespáruje a kód zůstane platit doma.
        let code = phones.start_pairing().unwrap();
        let pair = json!({ "kod": code, "jmeno": "Pixel" }).to_string();
        let refused = from_net(far, &cert, me, "", "POST /sparovat", &pair).await;
        assert_eq!((refused, phones.list().len()), (401, 0));
        let (_, body) = call(near, &cert, "", "POST /sparovat", &pair).await;
        let key = serde_json::from_str::<Value>(&body).unwrap()["klic"].clone();
        let key = key.as_str().unwrap();

        // Po pěti špatných pokusech se s cizím ani nemluví, telefonu to nevadí.
        for turn in 0..7 {
            let status = from_net(far, &cert, stranger, "x", "POST /rekni", hello).await;
            assert_eq!(status, if turn < 5 { 401 } else { 0 }, "{turn}");
        }
        assert_eq!(
            from_net(far, &cert, me, key, "POST /rekni", hello).await,
            202
        );
        assert!(received.recv().await.is_some() && received.try_recv().is_err());
        // Doma se pokusy nepočítají.
        for _ in 0..7 {
            assert_eq!(call(near, &cert, "x", "POST /rekni", hello).await.0, 401);
        }
        // Bez řádku od Tailscale se dál nejde.
        let plain = TcpStream::connect(("127.0.0.1", far)).await.unwrap();
        let answer = exchange(plain, &cert, key, "POST /rekni", hello);
        let answer = tokio::time::timeout(Duration::from_secs(10), answer).await;
        assert!(answer.unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Co na veřejný port posílají cizí programy. Nic z toho nesmí projít ani Lunu shodit.
    #[tokio::test]
    async fn rubbish_from_internet_does_no_harm() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = std::env::temp_dir().join(format!("luna-smeti-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phones = Phones::open(&dir).unwrap();
        let (server, mut received) = bare_server(phones.clone(), "telefon-smeti");
        let net = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let far = net.local_addr().unwrap().port();
        let _running = Serving(server.serve(net, true).unwrap());
        let (cert, _) = identity(&dir.join("telefon")).unwrap();
        let code = phones.start_pairing().unwrap();
        let (key, _) = phones.pair(&code, "Pixel").unwrap().unwrap();

        // Před šifrováním: poškozený řádek, holé HTTP, cizí protokoly, dlouhý šum.
        let noise: Vec<u8> = (0..200_000u32).map(|i| (i * 7919 % 251) as u8).collect();
        for raw in [
            &b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"[..],
            b"PROXY TCP4 203.0.113.1 1.1.1.1 1 2\r\nGET / HTTP/1.1\r\n\r\n",
            b"PROXY TCP4 203.0.113.1 1.1.1.1 1 2\r\n\x16\x03\x01\xff\xff\x01",
            b"PROXY TCP4 999.0.113.1 1.1.1.1 1 2\r\n",
            b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03",
            b"SSH-2.0-x\r\n",
            b"\0\0\0\0",
            &noise,
        ] {
            let mut stream = TcpStream::connect(("127.0.0.1", far)).await.unwrap();
            let _ = stream.write_all(raw).await;
            let _ = stream.shutdown().await;
            let mut answer = Vec::new();
            let read = stream.read_to_end(&mut answer);
            let _ = tokio::time::timeout(Duration::from_secs(5), read).await;
            assert!(!answer.starts_with(b"HTTP/1.1 2"), "{raw:?}");
        }

        // V šifrovaném spojení, každý pokus z jiné adresy. Klíče jsou skoro správné.
        let short = &key[..63];
        let longer = format!("{key}0");
        let upper = key.to_uppercase();
        let keys = ["", short, &longer, &upper, "\t", "null", "%00", "' OR 1=1"];
        let paths = [
            "GET /",
            "GET /zpravy?od=-1",
            "GET /..%2f..%2fdata/jarvis.db",
            "GET /zvuk/18446744073709551616",
            "POST /rekni",
            "POST /sparovat",
            "OPTIONS *",
            "CONNECT 127.0.0.1:80",
            "PUT /ukoly",
        ];
        let mut from = 0;
        for key in keys {
            for path in paths {
                from += 1;
                let ip = format!("203.0.113.{from}");
                let status = from_net(far, &cert, &ip, key, path, "{").await;
                assert!([0, 400, 401].contains(&status), "{path} „{key}“: {status}");
            }
        }
        // Druhý požadavek v tomtéž spojení a dvě různé délky těla.
        let two = "POST /ticho HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer x\r\nContent-Length: 0\r\n\r\n";
        for (i, body) in [two.repeat(50), format!("0\r\n\r\n{two}")]
            .iter()
            .enumerate()
        {
            let ip = format!("198.51.100.{i}");
            assert_eq!(
                from_net(far, &cert, &ip, "x", "POST /ticho", body).await,
                401
            );
        }
        assert!(received.try_recv().is_err());

        // Se správným klíčem se hodnoty mimo meze jen odmítnou.
        let me = "203.0.113.250";
        for (path, body) in [
            ("GET /zvuk/18446744073709551615/18446744073709551615", ""),
            ("GET /zpravy?od=x", ""),
            ("POST /doma", "{}"),
            ("GET /..%2f..%2fdata/jarvis.db", ""),
            ("POST /rekni", r#"{"text":5}"#),
            ("POST /ukoly", r#"{"hotovo":{"id":-1,"den":99999999999}}"#),
            (
                "POST /ukoly",
                r#"{"udalost":{"nazev":"x","zacatek":9223372036854775807,"konec":-9223372036854775808}}"#,
            ),
            (
                "POST /ukoly",
                r#"{"zrus":{"uid":"' OR 1=1","den":9223372036854775807}}"#,
            ),
            (
                "POST /prilohy",
                r#"{"text":"","soubory":[{"jmeno":"..\\..\\a.exe","data":""}]}"#,
            ),
            ("POST /nahravka", "RIFF\u{1}\u{1}\u{1}\u{1}WAVEfmt "),
        ] {
            let status = from_net(far, &cert, me, &key, path, body).await;
            assert!((400..=503).contains(&status), "{path} {body}: {status}");
        }
        let hello = r#"{"text":"kolik je hodin"}"#;
        assert_eq!(
            from_net(far, &cert, me, &key, "POST /rekni", hello).await,
            202
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Server bez hlasu a s nástroji naprázdno.
    fn bare_server(phones: Phones, name: &str) -> (Server, mpsc::UnboundedReceiver<Input>) {
        let store = Store::in_memory();
        store.change(|s| s.telefon = true).unwrap();
        let (inputs, received) = mpsc::unbounded_channel();
        let server = Server {
            phones,
            store,
            inputs,
            hud: Hud::off(),
            hex: Arc::new(Hex::new(Some("neni".into()))),
            tools: Arc::new(crate::tools::tests::fake_tools(name).0),
            voice: None,
        };
        (server, received)
    }

    /// Skutečná cesta z internetu, nástroje jsou falešné. `LUNA_TUNEL` je soubor, kam přijde
    /// odkaz na spárování. Po prvním povelu se domácí port změní, takže telefonu zbude jen
    /// tunel. Končí smazáním souboru nebo po deseti minutách.
    #[tokio::test]
    #[ignore = "potřebuje Tailscale a otevírá port do internetu"]
    async fn real_tunnel_leads_to_luna() {
        let file = PathBuf::from(std::env::var("LUNA_TUNEL").unwrap());
        let dir = std::env::temp_dir().join(format!("luna-ostry-{}", std::process::id()));
        let phones = Phones::open(&dir).unwrap();
        let store = Store::in_memory();
        store
            .change(|s| {
                (s.telefon, s.telefon_tunel) = (true, true);
                (s.telefon_adresa, s.telefon_port) = (Ipv4Addr::LOCALHOST, 47911);
            })
            .unwrap();
        let (inputs, mut received) = mpsc::unbounded_channel();
        let server = Server {
            phones: phones.clone(),
            store: store.clone(),
            inputs,
            hud: Hud::off(),
            hex: Arc::new(Hex::new(Some("neni".into()))),
            tools: Arc::new(crate::tools::tests::fake_tools("telefon-ostry").0),
            voice: None,
        };
        let running = tokio::spawn(server.run());
        while phones.tunnel().address().is_none() {
            println!("{:?}", phones.tunnel());
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let (cert, _) = identity(&dir.join("telefon")).unwrap();
        let code = phones.start_pairing().unwrap();
        let home = Ipv4Addr::new(10, 0, 2, 2);
        let link = invitation("", home, None, None, 47911, &cert, &code);
        std::fs::write(&file, link).unwrap();
        let end = Instant::now() + Duration::from_secs(600);
        while file.exists() && Instant::now() < end {
            let next = tokio::time::timeout(Duration::from_secs(1), received.recv()).await;
            if let Ok(Some(Input::Phone(_, order))) = next {
                println!("{order:?}, port {}", store.get().telefon_port);
                store.change(|s| s.telefon_port = 47912).unwrap();
            }
        }
        store.change(|s| s.telefon_tunel = false).unwrap();
        while phones.tunnel() != tunnel::State::Off {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        running.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn taken_port_is_told_in_the_application_language() {
        let held = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!("luna-port-{}", std::process::id()));
        let phones = Phones::open(&dir).unwrap();
        let (server, _inputs) = bare_server(phones.clone(), "telefon-port");
        server
            .store
            .change(|s| {
                s.jazyk = Lang::En;
                (s.telefon_adresa, s.telefon_port) = (Ipv4Addr::LOCALHOST, port);
            })
            .unwrap();
        let hud = server.hud.clone();
        let running = tokio::spawn(server.run());
        while hud.text().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(hud.text(), "The phone connection cannot be turned on");
        running.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invitation_has_everything_the_phone_needs() {
        let link = invitation(
            "PC-Doma_1",
            Ipv4Addr::new(192, 168, 1, 5),
            None,
            None,
            47800,
            b"x",
            "abc",
        );
        assert!(link.starts_with("jarvis://sparovat?v=1&a=192.168.1.5&n=pc-doma1&p=47800&o="));
        assert!(link.ends_with("&k=abc"));
        let away = Some(Ipv4Addr::new(100, 101, 7, 8));
        let away = invitation(
            "pc",
            Ipv4Addr::LOCALHOST,
            away,
            Some("pc.a.ts.net:443".into()),
            1,
            b"x",
            "abc",
        );
        assert!(
            away.contains("&p=1&m=100.101.7.8&t=pc.a.ts.net:443&o="),
            "{away}"
        );
        assert!(qrcode::QrCode::new(link).is_ok());
    }
}
