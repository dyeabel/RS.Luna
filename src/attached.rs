//! Co uživatel poslal z telefonu spolu s větou: fotky, soubory, text nebo odkaz.
//!
//! Čte to místní model. Claude dostane přílohu, jen když k tomu uživatel svolí. Obsah je jen
//! materiál, povel je vždy věta uživatele.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{
    Url,
    dns::{Addrs, Name, Resolve, Resolving},
    redirect,
};

use crate::{document, matcher::normalize, router::Router, scan, sight, translating};

pub const MOST_PHOTOS: usize = 4;
pub const MOST_FILES: usize = 4;
pub const LONGEST_TEXT: usize = 100_000;
/// Kolik znaků přečte místní model najednou a kolik takových částí nejvýš.
const PART: usize = 7000;
const PARTS: usize = 8;
/// Na zvláštním PDF by se čtení mohlo zaseknout.
const READING: std::time::Duration = std::time::Duration::from_secs(40);
/// Překlad je stejně dlouhý jako vstup a obojí se musí modelu vejít do paměti.
const LONGEST_REWRITE: usize = 3500;
const LARGEST_PAGE: usize = 3 * 1024 * 1024;

#[derive(Clone, PartialEq)]
pub struct File {
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Attached {
    pub files: Vec<File>,
    /// Snímky JPEG, telefon je předem zmenší. Strany dokumentů jsou PNG.
    pub photos: Vec<Vec<u8>>,
    /// Fotky jsou strany naskenovaného PDF.
    pub scanned: bool,
    /// Vložený text, nebo jediný odkaz.
    pub text: String,
    /// Co se nepřečetlo celé. Uživatel to má vědět.
    pub partial: String,
    /// Přišla s dřívější větou, tahle se na ni jen ptá.
    pub remembered: bool,
}

impl std::fmt::Debug for Attached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let length = self.text.chars().count();
        let (files, photos) = (self.files.len(), self.photos.len());
        write!(
            f,
            "Attached({files} souborů, {photos} fotek, {length} znaků)" // jen česky: jen pro ladění
        )
    }
}

/// Co se má s přílohou stát.
#[derive(Debug, PartialEq)]
pub enum Wish {
    /// Otevřít odkaz na počítači.
    Open(String),
    /// Uložit soubory nebo fotky do stažených a otevřít je.
    Show,
    /// Dát text do schránky počítače.
    Copy,
    Note,
    /// Uložit soubory nebo fotky do stažených.
    Save,
    /// Odpovědět na otázku nebo text zpracovat.
    Ask,
}

impl Attached {
    pub fn link(&self) -> Option<&str> {
        let link = self.text.trim();
        let is_web = ["https://", "http://"].iter().any(|s| link.starts_with(s));
        let whole = is_web && !link.contains(char::is_whitespace);
        (whole && Url::parse(link).is_ok_and(|u| u.has_host())).then_some(link)
    }

    /// Jak o příloze mluvit ve 4. pádě.
    pub fn name(&self) -> &'static str {
        match self.files.len() {
            0 => {}
            1 => return "soubor",
            _ => return "soubory",
        }
        match (self.photos.len(), self.link()) {
            (0, Some(_)) => "odkaz",
            (0, None) => "text",
            (1, _) => "fotku",
            _ => "fotky",
        }
    }

    /// Věta, kterou uživatel nemusel říkat, protože je z přílohy jasná.
    // jen česky: věta za uživatele, čte ji rozpoznávání
    pub fn question(&self) -> &'static str {
        if !self.files.is_empty() {
            let reads = self.files.iter().all(|f| document::is_readable(&f.name));
            return if reads {
                "Shrň to"
            } else {
                "Ulož to do počítače"
            };
        }
        match (self.photos.len(), self.link()) {
            (0, Some(_)) => "Otevři to na počítači",
            (0, None) => "Shrň to",
            (1, _) => "Co je na fotce?",
            _ => "Co je na fotkách?",
        }
    }

    pub fn wish(&self, text: &str) -> Wish {
        match self.czech_wish(text) {
            Wish::Ask => self.english_wish(text),
            wish => wish,
        }
    }

    /// Anglické prosby jen celé od slovesa, „what does the note say“ nic neukládá. Jen tady,
    /// ať se „save it“ jinde nepřevádí.
    fn english_wish(&self, text: &str) -> Wish {
        let words = crate::english::plain(&text.split_whitespace().collect::<Vec<_>>());
        let polite = [
            "please", "can", "could", "you", "luna", "luno", "and", "now",
        ];
        let mut words = words
            .iter()
            .map(String::as_str)
            .skip_while(|w| polite.contains(w));
        let Some(verb) = words.next() else {
            return Wish::Ask;
        };
        let rest: Vec<&str> = words.collect();
        let has = |any: &[&str]| rest.iter().any(|w| any.contains(w));
        if has(&["not", "don't", "dont", "never"]) || rest.len() > 9 {
            return Wish::Ask;
        }
        // Výtah, překlad ani vysvětlení nejsou sdílený text sám.
        let derived = |w: &&str| {
            ["summar", "translat", "expla"]
                .iter()
                .any(|stem| w.starts_with(stem))
        };
        if rest.iter().any(derived) || rewrites(&normalize(text)) {
            return Wish::Ask;
        }
        let note = has(&["note", "notes"]);
        let clipboard = has(&["clipboard"]);
        let aside = note || clipboard;
        let file = !self.photos.is_empty() || !self.files.is_empty();
        match (verb, self.link()) {
            ("open", _) if file && !aside => Wish::Show,
            ("save" | "store" | "download" | "keep", _) if file && !aside => Wish::Save,
            _ if file => Wish::Ask,
            ("open" | "show" | "play", Some(link)) if !aside => Wish::Open(link.into()),
            ("copy", _) => Wish::Copy,
            ("put", _) if clipboard => Wish::Copy,
            ("save" | "add" | "put" | "write", _) if note => Wish::Note,
            _ => Wish::Ask,
        }
    }

    fn czech_wish(&self, text: &str) -> Wish {
        let words = normalize(text);
        let has = |starts: &[&str]| {
            let known = |w: &String| starts.iter().any(|s| w.starts_with(s));
            words.iter().any(known)
        };
        if crate::matcher::is_negated(text) || words.len() > 10 {
            return Wish::Ask;
        }
        if !self.photos.is_empty() || !self.files.is_empty() {
            let note = has(&["poznamk", "poznamek", "schrank", "schranc"]);
            return if has(&["otevri", "otevrit"]) {
                Wish::Show
            } else if has(&["uloz", "schovej", "stahni"]) && !note {
                Wish::Save
            } else {
                Wish::Ask
            };
        }
        if let Some(link) = self.link()
            && has(&["otevri", "otevrit", "pust", "spust", "ukaz"])
        {
            return Wish::Open(link.into());
        }
        if rewrites(&words) || has(&["shrn", "visvetl"]) {
            return Wish::Ask;
        }
        if has(&["schrank", "schranc", "zkopir"]) {
            return Wish::Copy;
        }
        if has(&["poznamk", "poznamek", "poznamenej"]) && !has(&["co", "jak", "kolik"]) {
            return Wish::Note;
        }
        Wish::Ask
    }

    /// Přečte soubory a stránku za odkazem. Místní model i Claude pak dostanou totéž.
    pub async fn prepare(&mut self) -> Result<()> {
        if let Some(link) = self.link().map(String::from) {
            let text = page(&link).await?;
            self.text = format!("{link}\n{text}");
        }
        // Jméno pomůže, jen když je potřeba soubory rozlišit.
        let several = self.files.len() > 1 || !self.text.is_empty();
        for file in std::mem::take(&mut self.files) {
            let name = file.name.clone();
            let read = crate::reply::spawn_blocking(move || document::read(&file.name, &file.data));
            let read = tokio::time::timeout(READING, read).await.context(
                crate::reply::Text("čtení trvá moc dlouho", "reading takes too long").now(),
            )???;
            if let Some(all) = read.all_pages {
                let pages = read.pages.len();
                self.partial = crate::say!(
                    "Viděla jsem jen první {pages} strany z {all}.",
                    "I only saw the first {pages} pages of {all}."
                );
            }
            self.scanned |= !read.pages.is_empty() && name.to_lowercase().ends_with(".pdf");
            self.photos.extend(read.pages);
            if !read.text.trim().is_empty() {
                if several {
                    self.text += &format!("\nSoubor {name}:\n");
                }
                self.text += read.text.trim();
            }
        }
        if self.photos.len() > document::MOST_PAGES {
            self.photos.truncate(document::MOST_PAGES);
            self.partial = crate::reply::Text(
                "Všechno se mi najednou nevešlo, viděla jsem jen začátek.",
                "It did not all fit at once, I only saw the beginning.",
            )
            .now()
            .into();
        }
        self.text = self.text.trim().into();
        if let Some((end, _)) = self.text.char_indices().nth(LONGEST_TEXT) {
            self.text.truncate(end);
            self.partial = crate::reply::Text(
                "Je to moc dlouhé, přečetla jsem jen začátek.",
                "It is too long, I only read the beginning.",
            )
            .now()
            .into();
        }
        ensure!(
            !self.photos.is_empty() || !self.text.is_empty(),
            crate::reply::Text("nic v tom není", "there is nothing in it").now()
        );
        Ok(())
    }

    /// Odpoví místní model, po [`Self::prepare`]. `Err` je důvod, proč na to nestačil.
    pub async fn answer(&self, router: &Router, asked: &str) -> Result<String, &'static str> {
        let photos: Vec<_> = self
            .photos
            .iter()
            .map(|p| sight::data_url(kind(p), p))
            .collect();
        // Model dostane větu, jak zazněla.
        let (wants_text, verbatim, _) = reading(asked, "");
        let paper = if self.scanned || !photos.is_empty() && wants_text {
            scan::read(router, &photos).await
        } else {
            None
        };
        if let Some(paper) = &paper
            && verbatim
        {
            return Ok(paper.clone());
        }
        let written = paper.as_deref().unwrap_or(&self.text);
        if (paper.is_some() || self.photos.is_empty())
            && (1..=TRANSLATED).contains(&written.chars().count())
            && let Some(to) = reading(asked, written).2
        {
            match router.translate(written, to).await {
                Ok(Some(done)) => return Ok(done),
                Ok(None) => {}
                Err(e) => crate::problem!("překlad: {e:#}"; "translation: {e:#}"),
            }
        }
        router.loaded().await;
        if self.photos.is_empty() {
            let read = read(router, asked, &self.text).await;
            return read.ok_or("místní model text nezpracoval"); // jen česky: důvod předání Claudovi
        }
        let text = match &paper {
            Some(paper) => format!("{}\n{paper}", self.text).trim().to_string(),
            None => self.text.clone(),
        };
        // Ze skenu stačí přepsaný text, je přesnější než pohled na stranu.
        if self.scanned && paper.is_some() {
            let read = read(router, asked, &text).await;
            return read.ok_or("místní model text nezpracoval"); // jen česky: důvod předání Claudovi
        }
        // Bez obrázků by model odpověděl jen podle přiloženého textu.
        if !router.can_see() {
            return Err("místní model teď fotky nevidí"); // jen česky: důvod předání Claudovi
        }
        if text.chars().count() > PART {
            return Err("textu k fotkám je na místní model moc"); // jen česky: důvod předání Claudovi
        }
        let seen = router.see(&photos, &text, asked).await;
        seen.ok_or("místní model to z fotky nepoznal") // jen česky: důvod předání Claudovi
    }
}

/// Co věta chce s textem na fotce nebo v příloze: přečíst ho, opsat slovo od slova a do jaké
/// řeči přeložit `written`. Přepis a překlad poznávají jen české povely.
pub(crate) fn reading(asked: &str, written: &str) -> (bool, bool, Option<&'static str>) {
    let order = crate::mixed::to_czech(asked);
    let order = order.as_deref().unwrap_or(asked);
    (
        scan::wants_text(order),
        scan::is_verbatim(order),
        translating::target(order, written),
    )
}

/// Delší text by se modelu na překlady nevešel do paměti.
const TRANSLATED: usize = 6000;

/// Fotky z telefonu jsou JPEG, strany dokumentů PNG.
pub fn kind(photo: &[u8]) -> &'static str {
    if photo.starts_with(b"\x89PNG") {
        "image/png"
    } else {
        "image/jpeg"
    }
}

/// Mluví věta o souboru nebo textu, který uživatel poslal před chvílí?
pub fn is_about_file(text: &str) -> bool {
    let words = normalize(text);
    let inside = ["v", "ve", "z", "ze", "podle", "in", "from"];
    let named = [
        "soubor", "dokument", "pdf", "tabul", "text", "clank", "clanc", "smlouv", "priloh", "file",
        "document", "table", "article", "contract", "attach",
    ];
    let is_named = |w: &String| named.iter().any(|n| w.starts_with(n));
    words.iter().enumerate().any(|(at, word)| {
        inside.contains(&word.as_str()) && words[at + 1..].iter().take(2).any(is_named)
            // „What does the file say“
            || is_named(word) && words.get(at + 1).is_some_and(|w| w == "sai" || w == "sais")
    })
}

const REWRITE: [&str; 13] = [
    "preloz",
    "prelozi",
    "oprav",
    "uprav",
    "prepis",
    "zkrat",
    "vilepsi",
    "zjednodus",
    "translat",
    // „rewrit“ po `normalize`, které z W dělá V.
    "revrit",
    "shorten",
    "proofread",
    "simplif",
];

/// Chce pokyn text přeložit, opravit nebo přepsat?
fn rewrites(words: &[String]) -> bool {
    // „fix“ a „correct“ jen celé a jako povel: „fixní poplatek“ ani „is the total correct“ nic
    // nepřepisují. shortcut: povel se pozná podle slova před slovesem, „complete and correct“
    // projde jako přepis; jiný rozbor až by to někomu vadilo.
    let before = [
        "please", "iou", "and", "then", "to", "just", "also", "me", "luna", "luno",
    ];
    words.iter().enumerate().any(|(at, w)| {
        REWRITE.iter().any(|s| w.starts_with(s))
            || ["fix", "correct"].contains(&w.as_str())
                && (at == 0 || before.contains(&words[at - 1].as_str()))
    })
}

/// Dlouhý text přečte po částech a z výtahů odpoví.
// jen česky: zadání modelu
async fn read(router: &Router, asked: &str, text: &str) -> Option<String> {
    let letters: Vec<char> = text.chars().collect();
    let rewrite = rewrites(&normalize(asked));
    if rewrite && letters.len() > LONGEST_REWRITE {
        return None;
    }
    // Anglická odpověď se musí říct, překlad a opravu určuje sám pokyn.
    let english = if rewrite {
        String::new()
    } else {
        crate::router::reply_order()
    };
    if letters.len() <= PART {
        return router.rework(&format!("{asked}{english}"), text).await;
    }
    if letters.len() > PART * PARTS {
        return None;
    }
    let order = format!(
        "Tohle je jen část delšího textu. Vypiš z ní několika větami to podstatné pro pokyn „{asked}“. \
         Když v ní k tomu nic není, napiš jen slovo NIC."
    );
    let mut notes = Vec::new();
    for part in letters.chunks(PART) {
        let part: String = part.iter().collect();
        let note = router.rework(&order, &part).await?;
        if normalize(&note) != ["nic"] {
            notes.push(note);
        }
    }
    if notes.is_empty() {
        return Some(
            crate::reply::Text(
                "O tom v tom textu nic není.",
                "The text says nothing about that.",
            )
            .now()
            .into(),
        );
    }
    let order =
        format!("Text jsou poznámky z jednotlivých částí jednoho dokumentu. {asked}{english}"); // jen česky: zadání modelu
    router.rework(&order, &notes.join("\n\n")).await
}

/// Adresa na internetu. Odkaz ani přesměrování nesmí Lunu poslat do domácí sítě.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_broadcast()
                || a == 0
                || a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => is_public(ip.into()),
            // Přidělené veřejné adresy jsou jen 2000::/3, 2002::/16 v sobě nese adresu IPv4.
            None => ip.segments()[0] & 0xe000 == 0x2000 && ip.segments()[0] != 0x2002,
        },
    }
}

fn is_allowed(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let public = match bare.parse::<IpAddr>() {
        Ok(ip) => is_public(ip),
        Err(_) => bare.parse::<Ipv6Addr>().is_err() && !bare.is_empty(),
    };
    public && ["http", "https"].contains(&url.scheme())
}

struct OnlyPublic;

impl Resolve for OnlyPublic {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|a| is_public(a.ip()))
                .collect();
            if found.is_empty() {
                return Err(crate::reply::Text(
                    "adresa není na internetu",
                    "the address is not on the internet",
                )
                .now()
                .into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Stáhne stránku a vrátí její text.
pub async fn page(link: &str) -> Result<String> {
    let url = Url::parse(link)?;
    ensure!(
        is_allowed(&url),
        crate::reply::Text(
            "adresa není na internetu",
            "the address is not on the internet"
        )
        .now()
    );
    let follow = redirect::Policy::custom(|to| match to.previous().len() {
        0..=5 if is_allowed(to.url()) => to.follow(),
        _ => to.error(crate::reply::Text("nečekané přesměrování", "unexpected redirect").now()),
    });
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .dns_resolver(std::sync::Arc::new(OnlyPublic))
        // Přes proxy by se cílová adresa neověřila.
        .no_proxy()
        .redirect(follow)
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .build()?;
    let mut answer = http.get(url).send().await?.error_for_status()?;
    let kind = answer
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|k| k.to_str().ok())
        .unwrap_or("text/html")
        .to_lowercase();
    let is_html = kind.contains("html");
    ensure!(
        is_html || kind.starts_with("text/plain"),
        crate::reply::Text("není to stránka", "it is not a web page").now()
    );
    let mut data = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        data.extend_from_slice(&chunk);
        if data.len() > LARGEST_PAGE {
            bail!(crate::reply::Text("stránka je moc velká", "the page is too big").now());
        }
    }
    let data = String::from_utf8_lossy(&data);
    let text = if is_html {
        readable(&data)
    } else {
        data.into()
    };
    // Stránky, které vykreslí až skript, mají v souboru jen pár slov.
    ensure!(
        text.chars().count() >= 200,
        crate::reply::Text(
            "na stránce není čitelný text",
            "there is no readable text on the page"
        )
        .now()
    );
    Ok(text.chars().take(LONGEST_TEXT).collect())
}

/// Text stránky bez nabídek, skriptů a patičky.
pub(crate) fn readable(html: &str) -> String {
    // Stejně dlouhé jako původní, takže místa v obou sedí.
    let lower = html.to_ascii_lowercase();
    let between = |tag: &str| {
        let from = lower.find(&format!("<{tag}"))?;
        let to = lower.rfind(&format!("</{tag}"))?;
        (from < to).then(|| plain(&html[from..to], &lower[from..to]))
    };
    let title = between("title").unwrap_or_default();
    let text = ["article", "main"]
        .iter()
        .filter_map(|t| between(t))
        .find(|t| t.chars().count() >= 400)
        .unwrap_or_else(|| {
            let from = lower.find("<body").unwrap_or(0);
            plain(&html[from..], &lower[from..])
        });
    format!("{title}\n{text}").trim().into()
}

fn plain(html: &str, lower: &str) -> String {
    const SKIPPED: &[&str] = &[
        "script", "style", "noscript", "svg", "nav", "footer", "form", "aside", "template",
        "iframe", "select", "button",
    ];
    const INLINE: &[&str] = &[
        "a", "b", "i", "em", "strong", "span", "u", "small", "sup", "sub", "mark", "code", "abbr",
        "time", "font", "wbr",
    ];
    let mut out = String::new();
    let mut at = 0;
    while let Some(next) = lower[at..].find('<').map(|n| at + n) {
        // Zalomení ve zdroji stránky nic neznamená, řádky dělají značky.
        out += &entities(&html[at..next]).replace(['\r', '\n'], " ");
        let rest = &lower[next..];
        if rest.starts_with("<!--") {
            at = rest.find("-->").map_or(lower.len(), |n| next + n + 3);
            continue;
        }
        let name: String = rest[1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '/')
            .collect();
        // „a < b“ není značka.
        if name.is_empty() && !rest.starts_with("<!") {
            out.push('<');
            at = next + 1;
            continue;
        }
        let from = if SKIPPED.contains(&name.as_str()) {
            let end = rest.find(&format!("</{name}"));
            end.map_or(lower.len(), |n| next + n)
        } else {
            next
        };
        if !INLINE.contains(&name.trim_matches('/')) {
            out.push('\n');
        }
        at = lower[from..]
            .find('>')
            .map_or(lower.len(), |n| from + n + 1);
    }
    out += &entities(&html[at..]).replace(['\r', '\n'], " ");
    let lines = out.lines().map(|l| {
        let words: Vec<_> = l.split_whitespace().collect();
        words.join(" ")
    });
    let lines: Vec<_> = lines.filter(|l| !l.is_empty()).collect();
    lines.join("\n")
}

pub(crate) fn entities(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        rest = &rest[at..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let letter = end.and_then(|end| {
            let name = &rest[1..end];
            Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "ndash" | "mdash" => '–',
                "hellip" => '…',
                "bdquo" => '„',
                "ldquo" => '“',
                "rdquo" => '”',
                "lsquo" => '‘',
                "rsquo" => '’',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            })
        });
        match (letter, end) {
            (Some(letter), Some(end)) => {
                out.push(letter);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// Fotky z požadavku telefonu. Nic jiného než JPEG se dál nepustí.
pub fn photos(encoded: &[String]) -> Result<Vec<Vec<u8>>> {
    use base64::{Engine, prelude::BASE64_STANDARD};
    ensure!(
        encoded.len() <= MOST_PHOTOS,
        crate::reply::Text("fotek je moc najednou", "too many photos at once").now()
    );
    encoded
        .iter()
        .map(|photo| {
            let data = BASE64_STANDARD
                .decode(photo)
                .context(crate::reply::Text("fotka je poškozená", "the photo is damaged").now())?;
            ensure!(
                data.starts_with(&[0xFF, 0xD8, 0xFF]),
                crate::reply::Text("fotka není JPEG", "the photo is not a JPEG").now()
            );
            Ok(data)
        })
        .collect()
}

pub fn file(name: &str, encoded: &str) -> Result<File> {
    use base64::{Engine, prelude::BASE64_STANDARD};
    let data = BASE64_STANDARD
        .decode(encoded)
        .context(crate::reply::Text("soubor je poškozený", "the file is damaged").now())?;
    ensure!(
        !data.is_empty(),
        crate::reply::Text("soubor je prázdný", "the file is empty").now()
    );
    let name = crate::places::file_name(name);
    Ok(File { name, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Attached {
        Attached {
            text: text.into(),
            ..Attached::default()
        }
    }

    #[test]
    fn a_fix_is_told_from_an_adjective() {
        for (asked, wanted) in [
            ("Fix the typos", true),
            ("Correct this", true),
            ("Can you fix it?", true),
            ("Please correct it", true),
            ("Check it and correct it", true),
            ("Rewrite this more politely", true),
            ("Oprav to", true),
            ("Jaký je ve smlouvě fixní poplatek?", false),
            ("What is the fixed fee?", false),
            ("Is the total correct?", false),
            ("Is this the correct address?", false),
        ] {
            assert_eq!(rewrites(&normalize(asked)), wanted, "{asked}");
        }
    }

    #[test]
    fn wishes_are_told_apart() {
        let photo = Attached {
            photos: vec![vec![0xFF, 0xD8, 0xFF]],
            ..Attached::default()
        };
        let file = |name: &str| Attached {
            files: vec![super::file(name, "QQ==").unwrap()],
            ..Attached::default()
        };
        let (pdf, song) = (file("smlouva.pdf"), file("song.flp"));
        let link = text(" https://www.idnes.cz/zpravy?a=1 ");
        let note = text("Sejdeme se v pět u kina. https://a.cz");
        assert_eq!(link.link(), Some("https://www.idnes.cz/zpravy?a=1"));
        assert_eq!((note.link(), text("file:///C:/a").link()), (None, None));
        assert_eq!(text("https://").link(), None);
        let open = || Wish::Open("https://www.idnes.cz/zpravy?a=1".into());
        for (attached, said, wish) in [
            (&link, link.question(), open()),
            (&link, "otevři to", open()),
            (&link, "shrň ten článek", Wish::Ask),
            (&link, "dej to do schránky", Wish::Copy),
            (&link, "neotvírej to, jen mi řekni, co tam je", Wish::Ask),
            (&note, "otevři to", Wish::Ask),
            (&note, "zkopíruj to do schránky počítače", Wish::Copy),
            (&note, "ulož to do poznámek", Wish::Note),
            (&note, "kdy se máme sejít?", Wish::Ask),
            (
                &note,
                "přelož to do angličtiny a dej do schránky",
                Wish::Ask,
            ),
            (&note, note.question(), Wish::Ask),
            (&photo, photo.question(), Wish::Ask),
            (&photo, "ulož to", Wish::Save),
            (&photo, "poznáš tu kytku?", Wish::Ask),
            (&pdf, pdf.question(), Wish::Ask),
            (&pdf, "kolik mám podle toho zaplatit?", Wish::Ask),
            (&pdf, "otevři to na počítači", Wish::Show),
            (&pdf, "ulož mi to do počítače", Wish::Save),
            (&song, song.question(), Wish::Save),
            (&photo, "save it", Wish::Save),
            (&photo, "Save it to the computer.", Wish::Save),
            (&pdf, "open it on the computer", Wish::Show),
            (&link, "Can you open it?", open()),
            (&note, "copy that", Wish::Copy),
            (&note, "put it in the computer's clipboard", Wish::Copy),
            (&note, "Save it to notes.", Wish::Note),
            (&note, "don't copy that", Wish::Ask),
            (&note, "what does the note say?", Wish::Ask),
            (&photo, "what is in the photo?", Wish::Ask),
            (&photo, "save it to notes", Wish::Ask),
            (&note, "save a summary of this to my notes", Wish::Ask),
            (&note, "add a short summary to the notes", Wish::Ask),
            (&note, "copy a summary of it", Wish::Ask),
            (&note, "copy an explanation of it", Wish::Ask),
        ] {
            assert_eq!(attached.wish(said), wish, "{said}");
        }
    }

    #[test]
    fn next_question_may_be_about_the_same_file() {
        for text in [
            "a co je v tom souboru o ceně?",
            "Kolik je podle smlouvy pokuta",
            "najdi v tabulce Brno",
            "what does the file say about the price?",
            "find Brno in the table",
        ] {
            assert!(is_about_file(text), "{text}");
        }
        for text in [
            "najdi soubor smlouva",
            "kolik je hodin",
            "otevři dokumenty",
            "open my documents",
        ] {
            assert!(!is_about_file(text), "{text}");
        }
    }

    #[tokio::test]
    async fn files_are_read_before_the_model_sees_them() {
        let mut attached = Attached {
            files: vec![file("a.txt", "QWhvag==").unwrap()],
            ..Attached::default()
        };
        attached.prepare().await.unwrap();
        assert_eq!((attached.text.as_str(), attached.files.len()), ("Ahoj", 0));
        let mut unknown = Attached {
            files: vec![file("a.exe", "TVoA").unwrap()],
            ..Attached::default()
        };
        assert!(unknown.prepare().await.is_err());
    }

    #[test]
    fn page_is_reduced_to_its_text() {
        let filler = "Dlouhá věta o ničem, která jen zabírá místo. ".repeat(10);
        let html = format!(
            "<html><head><title>Zpr&aacute;vy &amp; po&#269;as&#x00ED;</title><style>a{{}}</style></head>\
             <BODY><nav>Domů <a>Sport</a></nav><article><h1>Nadpis</h1><p>První <b>tučná</b>\n věta.</p>\
             <script>if (a < b) alert('zle')</script><!-- skryté --><p>2 < 3 &nbsp; platí</p>\
             <p>{filler}</p></article><footer>Patička</footer></BODY></html>"
        );
        let text = readable(&html);
        assert!(
            text.starts_with(
                "Zpr&aacute;vy & počasí\nNadpis\nPrvní tučná věta.\n2 < 3 platí\nDlouhá"
            ),
            "{text}"
        );
        for hidden in ["Sport", "alert", "skryté", "Patička", "{}"] {
            assert!(!text.contains(hidden), "{hidden}");
        }
        // Neuzavřené značky a znaky mimo ASCII.
        for broken in [
            "<p",
            "<script>č",
            "&",
            "&#xFFFFFFFF;ž",
            "<",
            "<!--ř",
            "ěš<p>&ě;",
        ] {
            readable(broken);
        }
    }

    #[test]
    fn links_do_not_reach_the_home_network() {
        for address in [
            "https://seznam.cz/a",
            "http://8.8.8.8",
            "http://[2a00:1450::1]/",
        ] {
            assert!(is_allowed(&address.parse().unwrap()), "{address}");
        }
        for address in [
            "http://192.168.1.1/",
            "http://127.0.0.1:8080",
            "http://10.1.2.3",
            "http://169.254.169.254/",
            "http://100.64.0.1",
            "http://0.0.0.0",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://[::ffff:192.168.1.1]/",
            "http://2130706433/",
            "ftp://seznam.cz",
        ] {
            assert!(!is_allowed(&address.parse().unwrap()), "{address}");
        }
    }

    #[tokio::test]
    async fn names_from_the_home_network_are_refused() {
        let error = page("http://localhost:1/").await.unwrap_err();
        assert!(
            format!("{error:?}").contains("není na internetu"),
            "{error:?}"
        );
    }

    #[test]
    fn only_photos_get_through() {
        assert_eq!(photos(&["/9j/".into()]).unwrap(), [[0xFF, 0xD8, 0xFF]]);
        assert!(photos(&["iVBORw0K".into()]).is_err());
        assert!(photos(&["?".into()]).is_err());
        assert!(photos(&vec!["/9j/".to_string(); 5]).is_err());
    }

    /// `LUNA_STRANKA=https://… cargo test real_page -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "čte stránku z internetu"]
    async fn real_page_is_readable() {
        let text = page(&std::env::var("LUNA_STRANKA").unwrap()).await.unwrap();
        println!(
            "{} znaků\n{}",
            text.chars().count(),
            text.chars().take(1500).collect::<String>()
        );
    }
}
