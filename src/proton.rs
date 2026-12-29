//! Propojení s Protonem: kalendář přes sdílený odkaz a pošta přes Proton Mail Bridge.
//!
//! Obojí jen ke čtení. Odkaz i heslo jsou jen v šifrované databázi a nikam se nevypisují.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{Url, redirect};
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::Db,
    ics::Event,
    mail::{self, Letter},
    reply::{self, Text},
    say,
    tools::Tools,
};

const TABLE: &str = "proton";
/// Proton sdílený kalendář stejně obnovuje jen po hodinách.
const REFRESH: Duration = Duration::from_secs(60 * 60);
const RETRY: Duration = Duration::from_secs(10 * 60);
const LARGEST: usize = 8 << 20;
/// Jak dlouho po přečtení zprávy znamená „to“ právě ji.
const RECENT: Duration = Duration::from_secs(5 * 60);
pub const PORT: u16 = 1143;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// Odkaz obsahuje klíč, kdo ho má, kalendář přečte.
    pub kalendar: String,
    pub posta: Option<mail::Login>,
}

/// Jak na tom jedna část propojení je.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Progress {
    #[default]
    Idle,
    Downloading,
    Trying,
    Connected,
    /// Důvod v jazyce aplikace.
    Failed(String),
    /// Kdy se kalendář stáhl a kolik v něm bylo událostí.
    Downloaded {
        at: String,
        count: usize,
    },
}

impl Progress {
    /// Stav slovy, prázdný, dokud se nic nedělo.
    pub fn said(&self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Downloading => Text("Stahuji", "Downloading").now().into(),
            Self::Trying => Text("Zkouším přihlášení", "Trying to sign in").now().into(),
            Self::Connected => Text("Pošta je připojená", "The mail is connected")
                .now()
                .into(),
            Self::Failed(why) => say!("Nejde to: {why}", "It does not work: {why}"),
            Self::Downloaded { at, count } => {
                let events = reply::count(*count, "event", "events");
                // jiné údaje: anglický počet má tvar jednotného čísla
                say!(
                    "Staženo v {at}, událostí: {count}",
                    "Downloaded at {at}, {events}"
                )
            }
        }
    }
}

/// Jak na tom propojení je, pro okno s nastavením a prověrku.
#[derive(Clone, Default)]
pub struct Status {
    pub calendar: Progress,
    pub mail: Progress,
}

pub struct Proton {
    db: Db,
    account: Mutex<Account>,
    status: Mutex<Status>,
    next: Mutex<Instant>,
    /// Přihlášení k poště se má vyzkoušet.
    untried: AtomicBool,
    busy: AtomicBool,
    /// Zpráva, kterou Luna naposledy četla. Jen v paměti programu.
    recent: Mutex<Option<(Instant, Letter, String)>>,
}

impl Proton {
    pub fn open(db: Db) -> Result<Self> {
        let account: Vec<Account> = db.load(TABLE)?;
        Ok(Self {
            account: Mutex::new(account.into_iter().next().unwrap_or_default()),
            status: Mutex::default(),
            next: Mutex::new(Instant::now() + Duration::from_secs(20)),
            untried: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            recent: Mutex::default(),
            db,
        })
    }

    pub fn has_calendar(&self) -> bool {
        !self.account.lock().unwrap().kalendar.is_empty()
    }

    pub fn remember(&self, letter: &Letter, text: &str) {
        let recent = (Instant::now(), letter.clone(), text.to_string());
        *self.recent.lock().unwrap() = Some(recent);
    }

    /// Naposledy čtená zpráva, dokud se o ní dá mluvit jako o „tom“.
    pub fn recent(&self) -> Option<(Letter, String)> {
        let recent = self.recent.lock().unwrap();
        let fresh = recent.as_ref().filter(|(at, ..)| at.elapsed() < RECENT)?;
        Some((fresh.1.clone(), fresh.2.clone()))
    }

    pub fn login(&self) -> Option<mail::Login> {
        self.account.lock().unwrap().posta.clone()
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn change(&self, change: impl FnOnce(&mut Account)) -> Result<()> {
        let mut account = self.account.lock().unwrap();
        let mut next = account.clone();
        change(&mut next);
        match next == Account::default() {
            true => self.db.erase(TABLE)?,
            false => self.db.save(TABLE, std::slice::from_ref(&next))?,
        }
        *account = next;
        Ok(())
    }

    pub fn set_calendar(&self, link: &str) -> Result<()> {
        let link = checked(link)?;
        self.change(|a| a.kalendar = link.into())?;
        self.status.lock().unwrap().calendar = Progress::Downloading;
        *self.next.lock().unwrap() = Instant::now();
        Ok(())
    }

    /// Zapomene odkaz. Stažené události smaže volající.
    pub fn forget_calendar(&self) -> Result<()> {
        self.status.lock().unwrap().calendar = Progress::Idle;
        self.change(|a| a.kalendar.clear())
    }

    pub fn set_mail(&self, user: &str, password: &str, port: u16) -> Result<()> {
        let login = mail::Login::new(user, password, port)?;
        self.change(|a| a.posta = Some(login))?;
        self.status.lock().unwrap().mail = Progress::Trying;
        self.untried.store(true, Ordering::Relaxed);
        Ok(())
    }

    pub fn forget_mail(&self) -> Result<()> {
        self.status.lock().unwrap().mail = Progress::Idle;
        self.change(|a| a.posta = None)
    }

    /// Zapamatuje si certifikát Bridge z prvního spojení.
    pub fn trust(&self, used: &mail::Login, print: &str) {
        if used.otisk == print {
            return;
        }
        let trusted = self.change(|a| {
            // Přihlášení se mezitím mohlo změnit.
            if let Some(login) = a.posta.as_mut().filter(|l| *l == used) {
                login.otisk = print.into();
            }
        });
        if let Err(e) = trusted {
            crate::problem!(
                "certifikát Bridge nejde uložit: {e:#}";
                "the Bridge certificate cannot be saved: {e:#}"
            );
        }
    }

    /// Občas stáhne kalendář a vyzkouší nové přihlášení k poště.
    pub fn tick(&self, tools: &Arc<Tools>) {
        // V anonymním režimu by se stažené události ukládaly.
        if self.db.is_anonymous() || self.busy.load(Ordering::Relaxed) {
            return;
        }
        let link = self.account.lock().unwrap().kalendar.clone();
        let calendar = !link.is_empty() && *self.next.lock().unwrap() <= Instant::now();
        let mail = self.untried.swap(false, Ordering::Relaxed);
        if !calendar && !mail {
            return;
        }
        self.busy.store(true, Ordering::Relaxed);
        let tools = Arc::clone(tools);
        crate::reply::spawn(async move {
            let proton = &tools.proton;
            if calendar {
                let done = fetch(&link).await;
                proton.fetched(&tools, &link, done);
            }
            if mail && let Some(login) = proton.login() {
                let said = match mail::unread(&login, 1).await {
                    Ok(found) => {
                        proton.trust(&login, &found.print);
                        Progress::Connected
                    }
                    Err(e) => Progress::Failed(format!("{e:#}")),
                };
                if proton.login().is_some() {
                    proton.status.lock().unwrap().mail = said;
                }
            }
            proton.busy.store(false, Ordering::Relaxed);
        });
    }

    fn fetched(&self, tools: &Tools, link: &str, done: Result<Vec<Event>>) {
        // Uživatel mohl kalendář mezitím odpojit.
        if self.account.lock().unwrap().kalendar != link {
            return;
        }
        let count = done.as_ref().map_or(0, Vec::len);
        let done = done.and_then(|events| tools.agenda.set_foreign(events));
        let (said, wait) = match done {
            Ok(()) => {
                let at = Now::local().time();
                (Progress::Downloaded { at, count }, REFRESH)
            }
            Err(e) => {
                crate::problem!("kalendář z Protonu: {e:#}"; "calendar from Proton: {e:#}");
                (Progress::Failed(format!("{e:#}")), RETRY)
            }
        };
        self.status.lock().unwrap().calendar = said;
        *self.next.lock().unwrap() = Instant::now() + wait;
    }
}

fn is_proton(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let known = ["proton.me", "protonmail.com"];
    url.scheme() == "https"
        && known
            .iter()
            .any(|k| host == *k || host.ends_with(&format!(".{k}")))
}

fn checked(link: &str) -> Result<&str> {
    let link = link.trim();
    let url = Url::parse(link).ok().filter(is_proton);
    ensure!(
        url.is_some(),
        crate::reply::Text(
            "tohle není odkaz na kalendář z Protonu, má začínat https://calendar.proton.me",
            "this is not a Proton calendar link, it should start with https://calendar.proton.me"
        )
        .now()
    );
    Ok(link)
}

async fn fetch(link: &str) -> Result<Vec<Event>> {
    let follow = redirect::Policy::custom(|to| match to.previous().len() {
        0..=3 if is_proton(to.url()) => to.follow(),
        _ => to.stop(),
    });
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(follow)
        .build()?;
    // Odkaz je tajný a chyba by ho vypsala.
    let quiet = |e: reqwest::Error| match e.status() {
        Some(status) => anyhow::anyhow!(crate::say!(
            "Proton odpověděl {}",
            "Proton answered {}",
            status.as_u16()
        )),
        None => anyhow::anyhow!(e.without_url())
            .context(crate::reply::Text("Proton není dostupný", "Proton is not available").now()),
    };
    let answer = http.get(checked(link)?).send().await.map_err(quiet)?;
    let mut answer = answer.error_for_status().map_err(quiet)?;
    let mut data = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(quiet)? {
        data.extend_from_slice(&chunk);
        if data.len() > LARGEST {
            bail!(crate::reply::Text("kalendář je moc velký", "the calendar is too big").now());
        }
    }
    let text = String::from_utf8(data).context(
        crate::reply::Text("odpověď není kalendář", "the response is not a calendar").now(),
    )?;
    // Stránka s chybou by jinak smazala, co už je stažené.
    ensure!(
        text.contains("BEGIN:VCALENDAR"),
        crate::reply::Text("odpověď není kalendář", "the response is not a calendar").now()
    );
    Ok(crate::ics::read(&text, crate::clock::local_of))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::Store, tools::tests::fake_tools};

    #[test]
    fn only_a_link_from_proton_is_taken() {
        let link = "https://calendar.proton.me/api/calendar/v1/url/abc/calendar.ics?CacheKey=x";
        assert!(checked(&format!(" {link} ")).is_ok());
        for link in [
            "http://calendar.proton.me/x.ics",
            "https://proton.me.example.com/x.ics",
            "https://notproton.me/x.ics",
            "file:///c:/x.ics",
            "",
        ] {
            assert!(checked(link).is_err(), "{link}");
        }
    }

    #[test]
    fn account_is_kept_and_forgotten() {
        let proton = Proton::open(Db::in_memory(Store::in_memory())).unwrap();
        proton.set_calendar("https://calendar.proton.me/a").unwrap();
        proton.set_mail("jan@proton.me", "tajne", PORT).unwrap();
        let again = Proton::open(proton.db.clone()).unwrap();
        assert!(again.has_calendar());
        let login = again.login().unwrap();
        again.trust(&login, "otisk");
        assert_eq!(again.login().unwrap().otisk, "otisk");
        // Heslo se nesmí dostat ani do výpisu chyby.
        assert!(!format!("{login:?}").contains("tajne"));
        again.forget_mail().unwrap();
        again.forget_calendar().unwrap();
        assert!(again.db.load::<Account>(TABLE).unwrap().is_empty());
    }

    #[test]
    fn events_of_a_removed_calendar_are_not_stored() {
        let (tools, _) = fake_tools("proton-odpojeny");
        let events = || Ok(vec![Event::default()]);
        let link = "https://calendar.proton.me/a";
        tools.proton.fetched(&tools, link, events());
        assert!(!tools.agenda.has_foreign());
        tools.proton.set_calendar(link).unwrap();
        tools.proton.fetched(&tools, link, events());
        assert!(tools.agenda.has_foreign());
    }
}
