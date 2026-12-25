//! Čtení pošty přes Proton Mail Bridge na tomhle počítači.
//!
//! Umí jen číst: jiné příkazy než v [`Ask`] poslat nejde a označit zprávu za přečtenou taky ne.
//! Obsah zpráv zpracovává jen místní model, ke Claudovi ani do záznamu nejde.

use std::{fmt, net::Ipv4Addr, sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow, bail, ensure};
use mail_parser::MessageParser;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        self, ClientConfig, DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature},
        pki_types::{CertificateDer, ServerName, UnixTime},
    },
};

use crate::{
    clock::Now,
    matcher::{normalize, word_similarity},
    proton::PORT,
    router::Router,
    tools::Tools,
};

pub mod planning;

const NOT_CONNECTED: &str = "Poštu zatím nemám připojenou. Připojíte ji v mém okně, na záložce \
    Přehled v kartě Proton.";
const TIMEOUT: Duration = Duration::from_secs(30);
/// Kolik posledních zpráv se prohledá podle odesílatele.
const RECENT: u32 = 100;
/// Kolik ze zprávy se stáhne. Přílohy bývají až za textem.
const PART: usize = 400_000;
const LARGEST: usize = 8 << 20;
/// Kolik znaků zprávy dostane model a kolik se přečte nahlas.
const FOR_MODEL: usize = 8000;
const ALOUD: usize = 1500;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Login {
    pub jmeno: String,
    heslo: String,
    pub port: u16,
    /// Otisk certifikátu Bridge. Prázdný se doplní při prvním spojení.
    #[serde(default)]
    pub otisk: String,
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Login({})", self.port)
    }
}

impl Login {
    pub fn new(user: &str, password: &str, port: u16) -> Result<Self> {
        let (user, password) = (user.trim(), password.trim());
        ensure!(
            !user.is_empty() && !password.is_empty(),
            "chybí jméno nebo heslo"
        );
        let plain = |s: &str| s.chars().all(|c| c.is_ascii() && !c.is_ascii_control());
        ensure!(
            plain(user) && plain(password),
            "jméno a heslo opište z Bridge, z údajů pro IMAP"
        );
        Ok(Self {
            jmeno: user.into(),
            heslo: password.into(),
            port: if port == 0 { PORT } else { port },
            otisk: String::new(),
        })
    }
}

/// Všechno, co smí do Bridge odejít.
enum Ask<'a> {
    StartTls,
    Login(&'a Login),
    /// Otevře doručenou poštu jen ke čtení.
    Examine,
    Unread,
    /// Hlavičky, podle pořadí nebo podle trvalých čísel.
    Headers(String, bool),
    Body(u32),
    Logout,
}

impl Ask<'_> {
    fn line(&self) -> String {
        let quoted = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        match self {
            Self::StartTls => "STARTTLS".into(),
            Self::Login(login) => {
                format!("LOGIN {} {}", quoted(&login.jmeno), quoted(&login.heslo))
            }
            Self::Examine => "EXAMINE INBOX".into(),
            Self::Unread => "UID SEARCH UNSEEN".into(),
            Self::Headers(range, by_uid) => format!(
                "{}FETCH {range} (UID BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)])",
                if *by_uid { "UID " } else { "" }
            ),
            Self::Body(uid) => format!("UID FETCH {uid} (UID BODY.PEEK[]<0.{PART}>)"),
            Self::Logout => "LOGOUT".into(),
        }
    }
}

/// Jedna odpověď serveru: text a data, která v něm byla.
#[derive(Default)]
struct Reply {
    text: String,
    data: Vec<u8>,
}

impl Reply {
    fn uid(&self) -> Option<u32> {
        let rest = self.text.split("UID ").nth(1)?;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    }
}

struct Session<S> {
    stream: BufReader<S>,
    count: u32,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Session<S> {
    fn new(stream: S) -> Self {
        Self {
            stream: BufReader::new(stream),
            count: 0,
        }
    }

    async fn reply(&mut self) -> Result<Reply> {
        let mut reply = Reply::default();
        loop {
            let mut line = Vec::new();
            (&mut self.stream)
                .take(LARGEST as u64)
                .read_until(b'\n', &mut line)
                .await?;
            ensure!(line.ends_with(b"\n"), "Bridge ukončil spojení");
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);
            reply.text += line;
            let size = line
                .strip_suffix('}')
                .and_then(|l| l.rsplit_once('{'))
                .and_then(|(_, n)| n.parse::<usize>().ok());
            let Some(size) = size else {
                return Ok(reply);
            };
            ensure!(size + reply.data.len() <= LARGEST, "odpověď je moc velká");
            let from = reply.data.len();
            reply.data.resize(from + size, 0);
            self.stream.read_exact(&mut reply.data[from..]).await?;
        }
    }

    async fn ask(&mut self, ask: &Ask<'_>) -> Result<Vec<Reply>> {
        self.count += 1;
        let tag = format!("a{} ", self.count);
        let line = format!("{tag}{}\r\n", ask.line());
        self.stream.get_mut().write_all(line.as_bytes()).await?;
        self.stream.get_mut().flush().await?;
        let mut all = Vec::new();
        let mut size = 0;
        loop {
            let reply = self.reply().await?;
            if let Some(done) = reply.text.strip_prefix(&tag) {
                // Odpověď serveru může opakovat, co dostal, takže se nevypisuje.
                let ok = done.to_ascii_uppercase().starts_with("OK");
                return match (ok, ask) {
                    (true, _) => Ok(all),
                    (_, Ask::Login(_)) => bail!("Bridge přihlášení odmítl, zkontrolujte heslo"),
                    _ => bail!("Bridge požadavek odmítl"),
                };
            }
            size += reply.text.len() + reply.data.len();
            ensure!(size <= LARGEST, "odpověď je moc velká");
            all.push(reply);
        }
    }
}

/// Bridge má vlastní certifikát, takže se hlídá, že je pořád tentýž.
#[derive(Debug)]
struct Pinned {
    print: String,
    provider: Arc<CryptoProvider>,
}

fn print_of(cert: &CertificateDer) -> String {
    let hash = Sha256::digest(cert.as_ref());
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if self.print.is_empty() || self.print == print_of(cert) {
            return Ok(ServerCertVerified::assertion());
        }
        Err(rustls::Error::InvalidCertificate(
            rustls::CertificateError::ApplicationVerificationFailure,
        ))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.provider.signature_verification_algorithms;
        verify_tls12_signature(message, cert, dss, known)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, cert, dss, known)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

type Secure = tokio_rustls::client::TlsStream<TcpStream>;

/// Připojí se k Bridge a přihlásí. Heslo odejde až po zašifrování spojení.
async fn connect(login: &Login) -> Result<(Session<Secure>, String)> {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, login.port))
        .await
        .map_err(|_| anyhow!("Proton Mail Bridge neběží nebo má jiný port"))?;
    let mut session = Session::new(stream);
    let hello = tokio::time::timeout(Duration::from_secs(5), session.reply()).await;
    let hello = hello.map_err(|_| anyhow!("v Bridge zvolte pro IMAP připojení STARTTLS"))??;
    ensure!(hello.text.starts_with("* OK"), "na tom portu není pošta");
    session.ask(&Ask::StartTls).await?;
    ensure!(
        session.stream.buffer().is_empty(),
        "Bridge poslal nečekaná data"
    );
    let provider = Arc::new(aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned {
            print: login.otisk.clone(),
            provider,
        }))
        .with_no_client_auth();
    let name = ServerName::try_from("127.0.0.1")?;
    let secure = TlsConnector::from(Arc::new(config))
        .connect(name, session.stream.into_inner())
        .await
        .context("Bridge má jiný certifikát než dřív, uložte přihlášení v nastavení znovu")?;
    let certs = secure.get_ref().1.peer_certificates();
    let print = certs
        .and_then(|c| c.first())
        .map(print_of)
        .context("Bridge nemá certifikát")?;
    let mut session = Session::new(secure);
    session.ask(&Ask::Login(login)).await?;
    Ok((session, print))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Letter {
    pub uid: u32,
    pub from: String,
    pub address: String,
    pub subject: String,
    /// Den odeslání od roku 1970.
    pub sent: Option<i64>,
}

impl Letter {
    fn read(reply: &Reply) -> Option<Self> {
        let message = MessageParser::default().parse(&reply.data)?;
        let from = message.from().and_then(|a| a.first());
        let address = from.and_then(|a| a.address()).unwrap_or_default();
        let name = from.and_then(|a| a.name()).unwrap_or(address);
        let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(Self {
            uid: reply.uid()?,
            from: clean(name),
            address: address.into(),
            subject: clean(message.subject().unwrap_or("bez předmětu")),
            sent: message
                .date()
                .map(|d| Now::days(d.year.into(), d.month.into(), d.day.into())),
        })
    }

    fn spoken(&self) -> String {
        format!("{}: {}", self.from, self.subject)
    }
}

pub struct Found {
    /// Od nejnovější.
    pub letters: Vec<Letter>,
    pub count: usize,
    /// Otisk certifikátu, se kterým spojení proběhlo.
    pub print: String,
}

async fn limited<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    let done = tokio::time::timeout(TIMEOUT, work).await;
    done.unwrap_or_else(|_| bail!("Bridge neodpovídá"))
}

fn letters(replies: &[Reply]) -> Vec<Letter> {
    let mut all: Vec<Letter> = replies.iter().filter_map(Letter::read).collect();
    all.sort_by_key(|l| std::cmp::Reverse(l.uid));
    all
}

/// Nepřečtené zprávy v doručené poště, nejvýš `most` nejnovějších.
pub async fn unread(login: &Login, most: usize) -> Result<Found> {
    limited(async {
        let (mut session, print) = connect(login).await?;
        session.ask(&Ask::Examine).await?;
        let found = session.ask(&Ask::Unread).await?;
        let mut ids: Vec<u32> = found
            .iter()
            .filter_map(|r| r.text.strip_prefix("* SEARCH"))
            .flat_map(str::split_whitespace)
            .filter_map(|n| n.parse().ok())
            .collect();
        ids.sort_unstable();
        let count = ids.len();
        let newest: Vec<String> = ids.iter().rev().take(most).map(u32::to_string).collect();
        let mut all = Vec::new();
        if !newest.is_empty() {
            let ask = Ask::Headers(newest.join(","), true);
            all = letters(&session.ask(&ask).await?);
        }
        let _ = session.ask(&Ask::Logout).await;
        Ok(Found {
            letters: all,
            count,
            print,
        })
    })
    .await
}

/// Nejnovější zpráva, případně od někoho, i s textem.
async fn newest(login: &Login, from: Option<&str>) -> Result<(Option<(Letter, String)>, String)> {
    limited(async {
        let (mut session, print) = connect(login).await?;
        let opened = session.ask(&Ask::Examine).await?;
        let count = opened.iter().find_map(|r| {
            let rest = r.text.strip_prefix("* ")?.strip_suffix(" EXISTS")?;
            rest.parse::<u32>().ok()
        });
        let count = count.unwrap_or(0);
        if count == 0 {
            return Ok((None, print));
        }
        let first = match from {
            Some(_) => count.saturating_sub(RECENT - 1).max(1),
            None => count,
        };
        let ask = Ask::Headers(format!("{first}:{count}"), false);
        let all = letters(&session.ask(&ask).await?);
        let hit = all
            .into_iter()
            .find(|l| from.is_none_or(|name| is_from(l, name)));
        let Some(letter) = hit else {
            return Ok((None, print));
        };
        let body = session.ask(&Ask::Body(letter.uid)).await?;
        let _ = session.ask(&Ask::Logout).await;
        let data = body.iter().find(|r| !r.data.is_empty());
        let text = data.map_or(String::new(), |r| text_of(&r.data));
        Ok((Some((letter, text)), print))
    })
    .await
}

/// „od Petra“, „od pana Nováka“, „z Alzy“
fn is_from(letter: &Letter, name: &str) -> bool {
    let words = normalize(&format!("{} {}", letter.from, letter.address));
    let wanted = normalize(name);
    let titles = ["pan", "pana", "pani", "firmi", "banki"];
    let wanted: Vec<&String> = wanted
        .iter()
        .filter(|w| !titles.contains(&w.as_str()))
        .collect();
    !wanted.is_empty()
        && wanted.iter().all(|w| {
            words.iter().any(|t| {
                let stem = w.len().min(t.len()).saturating_sub(1).max(3);
                word_similarity(w, t) > 0.0
                    || (w.len().abs_diff(t.len()) <= 3
                        && w.get(..stem).is_some_and(|s| t.starts_with(s)))
            })
        })
}

/// Text zprávy bez citací předchozích zpráv a bez odkazů.
fn text_of(data: &[u8]) -> String {
    let Some(message) = MessageParser::default().parse(data) else {
        return String::new();
    };
    let text = message.body_text(0).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // Pod podpisem a pod citací už nic nového není.
        if line == "--" || line.starts_with("-----Original") || line.starts_with("-------- ") {
            break;
        }
        if line.starts_with('>') || line.is_empty() {
            continue;
        }
        let words = line.split_whitespace();
        let words = words.filter(|w| !w.contains("http://") && !w.contains("https://"));
        let line = words.collect::<Vec<_>>().join(" ");
        if line.chars().any(char::is_alphanumeric) {
            out.push(line);
        }
    }
    out.join("\n")
}

/// Co chce uživatel o poště vědět.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    New,
    Important,
    Read(Option<String>),
    Sum(Option<String>),
    /// „Co psal Petr?“ Bez slova o poště, takže to může být i něco jiného.
    Said(String),
}

impl Wish {
    /// Je z věty jisté, že jde o vlastní poštu?
    fn is_sure(&self) -> bool {
        matches!(self, Self::New | Self::Important)
    }
}

fn is_mail(word: &str) -> bool {
    ["mail", "mejl", "email", "emejl"]
        .iter()
        .any(|m| word.starts_with(m))
        || ["posta", "postu", "poste", "posti"].contains(&word)
}

pub fn wanted(text: &str) -> Option<Wish> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
    let skip = ["luno", "luna", "hej", "prosim", "a", "tak", "muzes", ""];
    let lead = words
        .iter()
        .take_while(|w| skip.contains(&w.as_str()))
        .count();
    let (raw, words) = (&raw[lead..], &words[lead..]);
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.iter().any(|a| w.starts_with(a)));
    let mail = words.iter().any(|w| is_mail(w));
    let first = words[0].as_str();
    // Co je na obrazovce, čte někdo jiný. Psát poštu Luna neumí.
    let here = [
        "tenhle", "tento", "tuhle", "tuto", "otevr", "obrazov", "okn", "vibran", "oznacen",
    ];
    let write = [
        "napis", "posli", "poslat", "odepis", "odpov", "smaz", "zalozk", "adres", "nastav",
    ];
    if has(&here) || has(&write) {
        return None;
    }
    let who = |from: usize| {
        let name: Vec<&str> = raw[from..]
            .iter()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| !w.is_empty())
            .collect();
        (!name.is_empty() && name.len() <= 3).then(|| name.join(" "))
    };
    let from = words
        .iter()
        .position(|w| w == "od")
        .and_then(|i| who(i + 1));
    if mail && (first.starts_with("shrn") || first.starts_with("zesumarizuj")) {
        return Some(Wish::Sum(from));
    }
    if mail && (first.starts_with("precti") || first.starts_with("precist")) {
        return Some(
            match has(&["nov", "neprect"]) && from.is_none() && has(&["maili", "mejli", "emaili"]) {
                true => Wish::New,
                false => Wish::Read(from),
            },
        );
    }
    let came = has(&["prisel", "prisl", "dorazil"]);
    if has(&["dulezit", "nalehav"])
        && (mail || (came && has(&["neco"])))
        && (came || has(&["mam", "je"]))
    {
        return Some(Wish::Important);
    }
    let asks = [
        "mam",
        "mame",
        "prisel",
        "prisla",
        "prislo",
        "prisli",
        "je",
        "jsou",
        "kolik",
        "co",
        "jake",
        "zkontroluj",
        "podivej",
        "koukni",
        "nemam",
    ];
    if mail && asks.contains(&first) {
        if let Some(from) = from {
            return Some(Wish::Sum(Some(from)));
        }
        let fresh = came
            || has(&["nov", "neprect"])
            || ["zkontroluj", "podivej", "koukni"].contains(&first);
        return fresh.then_some(Wish::New);
    }
    // „Co mi psal Petr?“, „co psala paní Nováková“
    if first == "co" {
        let at = words
            .iter()
            .position(|w| ["psal", "psala", "napsal", "napsala", "pise"].contains(&w.as_str()))?;
        let between = &words[1..at];
        if at <= 3
            && between
                .iter()
                .all(|w| ["mi", "nam", "to"].contains(&w.as_str()))
        {
            return who(at + 1).map(Wish::Said);
        }
    }
    None
}

/// Totéž u věty, kterou jako otázku na poštu poznal až model.
pub fn meant(text: &str) -> Wish {
    let words: Vec<&str> = text.split_whitespace().collect();
    let from = words.iter().position(|w| w.eq_ignore_ascii_case("od"));
    let name = from.and_then(|i| words.get(i + 1)).map(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        w.to_string()
    });
    wanted(text).unwrap_or(match name {
        Some(name) if !name.is_empty() => Wish::Sum(Some(name)),
        _ => Wish::New,
    })
}

fn how_many(count: usize) -> String {
    match count {
        1 => "Máte jeden nepřečtený mail".into(),
        2..=4 => format!("Máte {count} nepřečtené maily"),
        _ => format!("Máte {count} nepřečtených mailů"),
    }
}

fn shortened(text: &str, most: usize) -> String {
    let mut out: String = text.chars().take(most).collect();
    if out.len() < text.len() {
        out += "…";
    }
    out
}

/// Odpověď na otázku k poště. `None`, když o poštu nešlo.
pub async fn answer(tools: &Tools, router: &Router, wish: &Wish) -> Option<String> {
    let Some(login) = tools.proton.login() else {
        return wish.is_sure().then(|| NOT_CONNECTED.into());
    };
    let done = match wish {
        Wish::New | Wish::Important => unread(&login, 15)
            .await
            .map(|f| (f.print.clone(), Some(f), None)),
        Wish::Read(from) | Wish::Sum(from) => {
            let found = newest(&login, from.as_deref()).await;
            found.map(|(letter, print)| (print, None, letter))
        }
        Wish::Said(name) => {
            let found = newest(&login, Some(name)).await;
            found.map(|(letter, print)| (print, None, letter))
        }
    };
    let (print, found, letter) = match done {
        Ok(done) => done,
        // Bez slova o poště by chyba Bridge byla nečekaná.
        Err(_) if matches!(wish, Wish::Said(_)) => return None,
        Err(e) => return Some(format!("K poště se teď nedostanu: {e:#}.")),
    };
    tools.proton.trust(&login, &print);
    if let Some(found) = found {
        return Some(said_unread(router, &found, *wish == Wish::Important).await);
    }
    let Some((letter, text)) = letter else {
        return match wish {
            Wish::Said(_) => None,
            Wish::Read(Some(name)) | Wish::Sum(Some(name)) => Some(format!(
                "Od „{name}“ mezi posledními sto maily nic nevidím."
            )),
            _ => Some("Schránka je prázdná.".into()),
        };
    };
    tools.proton.remember(&letter, &text);
    let lead = format!("{}, předmět {}.", letter.from, letter.subject);
    if text.is_empty() {
        return Some(format!("{lead} Text v něm nevidím."));
    }
    let sum = match wish {
        Wish::Read(_) => None,
        // Krátkou zprávu je lepší slyšet celou.
        _ if text.chars().count() < 300 => None,
        _ => router.sum_up_mail(&shortened(&text, FOR_MODEL)).await,
    };
    let body = sum.unwrap_or_else(|| shortened(&text, ALOUD));
    Some(format!("{lead} {body}"))
}

async fn said_unread(router: &Router, found: &Found, important: bool) -> String {
    let all = &found.letters;
    if all.is_empty() {
        return "Žádný nepřečtený mail nemáte.".into();
    }
    if important {
        let list: Vec<String> = all.iter().map(Letter::spoken).collect();
        return match router.important_mails(&list).await {
            Some(picked) if picked.is_empty() => format!(
                "{}, ale nic z toho nevypadá důležitě.",
                how_many(found.count)
            ),
            Some(picked) => {
                let picked = picked.iter().filter_map(|i| all.get(*i));
                let picked: Vec<String> = picked.map(Letter::spoken).collect();
                format!("Důležitě vypadá: {}.", picked.join("; "))
            }
            None => plain_list(found),
        };
    }
    plain_list(found)
}

fn plain_list(found: &Found) -> String {
    let list: Vec<String> = found.letters.iter().take(6).map(Letter::spoken).collect();
    let lead = match found.count > list.len() {
        true => ". Nejnovější:",
        false => ":",
    };
    format!("{}{lead} {}.", how_many(found.count), list.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;

    #[test]
    fn only_reading_can_be_asked_for() {
        let login = Login::new("jan@proton.me", "a\"b\\c", 0).unwrap();
        assert_eq!(login.port, PORT);
        for ask in [
            Ask::StartTls,
            Ask::Login(&login),
            Ask::Examine,
            Ask::Unread,
            Ask::Headers("1:5".into(), false),
            Ask::Headers("7".into(), true),
            Ask::Body(7),
            Ask::Logout,
        ] {
            let line = ask.line();
            let verb = line.trim_start_matches("UID ").split(' ').next().unwrap();
            let known = ["STARTTLS", "LOGIN", "EXAMINE", "SEARCH", "FETCH", "LOGOUT"];
            assert!(known.contains(&verb), "{line}");
            // BODY bez PEEK by zprávu označil za přečtenou.
            assert_eq!(
                line.matches("BODY").count(),
                line.matches("BODY.PEEK").count()
            );
            assert!(!line.contains(['\r', '\n']));
        }
        assert_eq!(
            Ask::Login(&login).line(),
            r#"LOGIN "jan@proton.me" "a\"b\\c""#
        );
        // Příkaz navíc nejde propašovat ani přes heslo.
        assert!(Login::new("jan", "x\r\na2 DELETE INBOX", 0).is_err());
    }

    #[test]
    fn mail_questions_are_recognised() {
        let some = |s: &str| Some(s.to_string());
        for (text, expected) in [
            ("mám nové maily?", Some(Wish::New)),
            ("Luno, přišel mi nějaký mail?", Some(Wish::New)),
            ("kolik mám nepřečtených mailů", Some(Wish::New)),
            ("zkontroluj poštu", Some(Wish::New)),
            ("přišlo mi něco důležitého?", Some(Wish::Important)),
            ("mám v poště něco důležitého", Some(Wish::Important)),
            ("přečti mi poslední mail", Some(Wish::Read(None))),
            ("přečti mail od Petra", Some(Wish::Read(some("Petra")))),
            (
                "shrň mi mail od paní Novákové",
                Some(Wish::Sum(some("paní Novákové"))),
            ),
            ("co mi psal Petr?", Some(Wish::Said("Petr".into()))),
            ("napiš mail Petrovi", None),
            ("přečti tenhle mail", None),
            ("shrň otevřený mail", None),
            ("otevři mail", None),
            ("co je to email", None),
            ("jaké jsou nové filmy", None),
            ("co je nového", None),
            ("přišlo jaro", None),
            ("co jsem psal včera", None),
            ("kde je nejbližší pošta", None),
        ] {
            assert_eq!(wanted(text), expected, "{text}");
        }
    }

    #[test]
    fn sender_is_found_in_any_case() {
        let letter = |from: &str, address: &str| Letter {
            uid: 1,
            from: from.into(),
            address: address.into(),
            subject: String::new(),
            sent: None,
        };
        let petr = letter("Petr Novák", "petr@firma.cz");
        for name in ["Petr", "Petra", "pana Nováka", "Petra Nováka"] {
            assert!(is_from(&petr, name), "{name}");
        }
        for name in ["Pavla", "Jana Nováka", "pan"] {
            assert!(!is_from(&petr, name), "{name}");
        }
        assert!(is_from(&letter("Alza.cz", "info@alza.cz"), "Alzy"));
    }

    const LETTER: &str = "From: =?UTF-8?Q?Petr_Nov=C3=A1k?= <petr@firma.cz>\r\n\
        Subject: =?UTF-8?B?UMWZw61sacWh?= dlouho\r\n\
        Date: Wed, 23 Dec 2026 09:00:00 +0100\r\n\
        Content-Type: text/plain; charset=utf-8\r\n\r\n\
        Ahoj,\r\nsejdeme se v pátek? https://firma.cz/x\r\n\r\n> stará zpráva\r\n--\r\nPetr\r\n";

    #[test]
    fn text_is_without_quotes_and_links() {
        assert_eq!(text_of(LETTER.as_bytes()), "Ahoj,\nsejdeme se v pátek?");
    }

    fn server_config() -> rustls::ServerConfig {
        let about = rcgen::CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
        let pair = rcgen::KeyPair::generate().unwrap();
        let cert = about.self_signed(&pair).unwrap().der().clone();
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(pair.serialize_der());
        rustls::ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .unwrap()
    }

    /// Falešný Bridge. Vrátí port a všechno, co mu klient poslal.
    async fn bridge(sessions: usize) -> (u16, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let acceptor = TlsAcceptor::from(Arc::new(server_config()));
        let work = tokio::spawn(async move {
            let mut said = Vec::new();
            for _ in 0..sessions {
                let (stream, _) = listener.accept().await.unwrap();
                let mut stream = BufReader::new(stream);
                stream
                    .get_mut()
                    .write_all(b"* OK Bridge\r\n")
                    .await
                    .unwrap();
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                assert_eq!(line, "a1 STARTTLS\r\n");
                stream.get_mut().write_all(b"a1 OK\r\n").await.unwrap();
                let Ok(stream) = acceptor.accept(stream.into_inner()).await else {
                    continue;
                };
                let mut stream = BufReader::new(stream);
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        break;
                    }
                    let (tag, ask) = line.trim_end().split_once(' ').unwrap();
                    let head = LETTER.split("Content-Type").next().unwrap();
                    let fetched = |data: &str| {
                        let size = data.len();
                        format!("* 3 FETCH (BODY[] {{{size}}}\r\n{data} UID 42)\r\n")
                    };
                    let answer = match ask {
                        a if a.contains("SEARCH") => "* SEARCH 42 7\r\n".into(),
                        a if a.contains("HEADER") => fetched(head),
                        a if a.contains("FETCH") => fetched(LETTER),
                        a if a.starts_with("EXAMINE") => "* 3 EXISTS\r\n* 0 RECENT\r\n".into(),
                        a if a.contains("spatne") => {
                            let answer = format!("{tag} NO spatne\r\n");
                            stream.get_mut().write_all(answer.as_bytes()).await.unwrap();
                            continue;
                        }
                        _ => String::new(),
                    };
                    let answer = format!("{answer}{tag} OK\r\n");
                    stream.get_mut().write_all(answer.as_bytes()).await.unwrap();
                    stream.get_mut().flush().await.unwrap();
                    said.push(ask.to_string());
                }
            }
            said
        });
        (port, work)
    }

    #[tokio::test]
    async fn mail_is_read_over_a_pinned_connection() {
        let (port, work) = bridge(4).await;
        let mut login = Login::new("jan", "heslo", port).unwrap();
        let found = unread(&login, 5).await.unwrap();
        assert_eq!(found.count, 2);
        assert_eq!(found.letters[0].spoken(), "Petr Novák: Příliš dlouho");
        login.otisk = found.print;
        let (letter, _) = newest(&login, Some("Petra")).await.unwrap();
        let (letter, text) = letter.unwrap();
        assert_eq!((letter.uid, &text[..5]), (42, "Ahoj,"));
        // Špatné heslo se v chybě neopakuje.
        let wrong = Login::new("jan", "spatne", port).unwrap();
        let e = format!("{:#}", unread(&wrong, 5).await.err().unwrap());
        assert!(e.contains("odmítl") && !e.contains("spatne"), "{e}");
        // Cizí program na stejném portu heslo nedostane.
        login.otisk = "00".into();
        let e = format!("{:#}", unread(&login, 5).await.err().unwrap());
        assert!(e.contains("jiný certifikát"), "{e}");
        let said = work.await.unwrap();
        assert_eq!(said.iter().filter(|a| a.starts_with("LOGIN")).count(), 2);
        assert!(
            !said
                .iter()
                .any(|a| a.contains("STORE") || a.contains("SELECT"))
        );
    }
}
