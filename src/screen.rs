//! Co je v okně vepředu: tlačítka, odkazy, pole a text. Klikání a psaní do nich.
//!
//! Obsah se čte přes rozhraní Windows pro čtečky obrazovky, takže nejde o snímky.

use anyhow::{Result, bail};

use crate::{
    guard,
    matcher::{is_garbled, normalize, word_similarity},
    reply::Text,
    say,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Element {
    pub kind: Kind,
    pub name: String,
    pub value: String,
    /// Pole s heslem. Jeho obsah se nikdy nečte ani nevyplňuje.
    pub secret: bool,
    /// Je na obrazovce, nebo se k němu musí posunout?
    pub visible: bool,
    pub enabled: bool,
    pub checked: bool,
    /// Vybraná položka nebo otevřená záložka.
    pub chosen: bool,
    /// Rozbalená, nebo sbalená nabídka.
    pub open: Option<bool>,
    /// Je v něm kurzor.
    pub focused: bool,
    pub heading: bool,
    pub part: Part,
    /// Střed na obrazovce v bodech.
    pub at: (i32, i32),
    /// Levý horní roh na obrazovce v bodech.
    pub corner: (i32, i32),
}

/// Kam prvek patří. V jiných programech než v prohlížeči je všechno `Page`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Part {
    #[default]
    Page,
    /// Záložky, adresa a tlačítka prohlížeče.
    Frame,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Kind {
    Button,
    Link,
    Field,
    Check,
    Choice,
    Item,
    Tab,
    Slider,
    Image,
    #[default]
    Text,
}

impl Kind {
    /// Dá se na to kliknout, u `field` do toho psát?
    pub fn is_target(self, field: bool) -> bool {
        self != Self::Text && (!field || matches!(self, Self::Field | Self::Choice))
    }

    /// Výpis pro modely bere českou podobu, věty pro uživatele `now()`.
    pub fn name(self) -> Text {
        match self {
            Self::Button => Text("tlačítko", "button"),
            Self::Link => Text("odkaz", "link"),
            Self::Field => Text("pole", "field"),
            Self::Check => Text("zaškrtávátko", "checkbox"),
            Self::Choice => Text("výběr", "drop-down list"),
            Self::Item => Text("položka", "item"),
            Self::Tab => Text("záložka", "tab"),
            Self::Slider => Text("posuvník", "slider"),
            Self::Image => Text("obrázek", "image"),
            Self::Text => Text("text", "text"),
        }
    }
}

/// Obsah okna v jednu chvíli.
#[derive(Debug, Clone, Default)]
pub struct View {
    pub window: isize,
    /// Jméno programu bez přípony, malými písmeny.
    pub app: String,
    pub elements: Vec<Element>,
    /// Kolik procent stránky je nad horním okrajem.
    pub scrolled: Option<u8>,
    /// Programy, které mají otevřené jiné okno.
    pub others: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub enum Found {
    One(usize),
    Several(Vec<String>),
    None,
}

/// Kolik znaků stránky dostane Claude najednou.
const PAGE: usize = 14_000;
/// Kolik jich dostane místní model, aby odpověděl do pár vteřin.
pub const PAGE_FOR_LOCAL: usize = 6000;
const ALOUD: usize = 700;

impl View {
    /// Najde prvek podle toho, jak ho uživatel nazval.
    pub fn find(&self, said: &str, wanted: impl Fn(Kind) -> bool) -> Found {
        match self.alike(said, wanted)[..] {
            [] => Found::None,
            [one] => Found::One(one),
            ref more => Found::Several(
                more.iter()
                    .take(3)
                    .map(|i| short(&self.elements[*i].name, 60))
                    .collect(),
            ),
        }
    }

    /// Prvky, které uživatel mohl myslet, nejlepší první. Víc jich je, jen když se jmenují
    /// různě a žádný nesedí líp.
    pub fn alike(&self, said: &str, wanted: impl Fn(Kind) -> bool) -> Vec<usize> {
        let said = normalize(said);
        if said.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<(f64, usize, Vec<String>)> = self
            .elements
            .iter()
            .enumerate()
            .filter(|(_, e)| wanted(e.kind) && e.enabled)
            .filter_map(|(i, e)| {
                let name = normalize(&e.name);
                let same = |a: &str, b: &str| {
                    word_similarity(a, b) > 0.0
                        || (a.len() >= 5 && b.len() >= 5 && a.get(..4) == b.get(..4))
                };
                if name.is_empty() || !said.iter().all(|w| name.iter().any(|n| same(w, n))) {
                    return None;
                }
                let exact = f64::from(u8::from(name == said));
                let share = said.len() as f64 / name.len() as f64;
                let shown = f64::from(u8::from(e.visible)) * 0.05;
                Some((exact + share + shown, i, name))
            })
            .collect();
        // Co je na stránce, má přednost před stejně pojmenovanou záložkou nebo tlačítkem lišty.
        if hits.iter().any(|h| self.elements[h.1].part == Part::Page) {
            hits.retain(|h| self.elements[h.1].part == Part::Page);
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let Some((best, first, name)) = hits.first() else {
            return Vec::new();
        };
        let mut others: Vec<&(f64, usize, Vec<String>)> = hits
            .iter()
            .filter(|(score, _, n)| best - score < 0.1 && n != name)
            .collect();
        others.dedup_by(|a, b| a.2 == b.2);
        let others = others.into_iter().map(|o| o.1);
        [*first].into_iter().chain(others).collect()
    }

    /// Adresní řádek prohlížeče: číslo ve výpisu a co v něm je.
    pub fn address_bar(&self) -> Option<(usize, &str)> {
        let mut all = self.elements.iter().enumerate();
        all.find(|(_, e)| e.part == Part::Frame && e.kind == Kind::Field)
            .map(|(i, e)| (i, e.value.as_str()))
    }

    /// Záložky prohlížeče v pořadí, jak jsou vedle sebe: číslo ve výpisu a prvek.
    pub fn tabs(&self) -> impl Iterator<Item = (usize, &Element)> {
        let all = self.elements.iter().enumerate();
        all.filter(|(_, e)| e.part == Part::Frame && e.kind == Kind::Tab)
    }

    /// Kolikátá je záložka s číslem z výpisu, bez čísla ta otevřená, a jak se jmenuje.
    pub fn tab_order(&self, number: Option<usize>) -> Option<(usize, String)> {
        let mut tabs = self.tabs().enumerate();
        let (at, (_, tab)) = tabs.find(|(_, (i, tab))| match number {
            Some(number) => *i == number,
            None => tab.chosen,
        })?;
        Some((at, tab.name.clone()))
    }

    /// Očíslovaný výpis pro Clauda. Čísla platí jen pro tento pohled.
    pub fn listing(&self) -> String {
        self.listing_in(PAGE)
    }

    /// Výpis okna do `most` znaků. Nejdřív to, co je vidět, teprve pak zbytek stránky.
    // jen česky: výpis pro modely
    pub fn listing_in(&self, most: usize) -> String {
        let mut out = format!("Okno: {}\n", self.app);
        if !self.others.is_empty() {
            out += &format!("Další otevřená okna: {}\n", self.others.join(", "));
        }
        self.list_frame(&mut out);
        let on_page = |e: &Element| e.part == Part::Page;
        let shown = |e: &Element| on_page(e) && e.visible;
        let first = self.elements.iter().position(shown);
        let last = self.elements.iter().rposition(shown);
        let hidden = |e: &Element| on_page(e) && !e.visible;
        let end = self.elements.len();
        for (title, range, wanted) in [
            ("Na obrazovce:", 0..end, &shown as &dyn Fn(&Element) -> bool),
            ("Níž, teď mimo obrazovku:", last.unwrap_or(0)..end, &hidden),
            (
                "Výš nebo jinde, teď mimo obrazovku:",
                0..last.unwrap_or(0),
                &hidden,
            ),
        ] {
            let lines = self.lines(range, wanted);
            if lines.is_empty() || (first.is_some() && out.chars().count() + 80 > most) {
                continue;
            }
            out += title;
            out.push('\n');
            for line in lines {
                if out.chars().count() + line.chars().count() > most {
                    out += "… zbytek se nevešel, posuň stránku.\n";
                    break;
                }
                out += &line;
                out.push('\n');
            }
        }
        out
    }

    /// Adresa, záložky a tlačítka prohlížeče.
    // jen česky: výpis pro modely
    fn list_frame(&self, out: &mut String) {
        let frame = || {
            let all = self.elements.iter().enumerate();
            all.filter(|(_, e)| e.part == Part::Frame)
        };
        if let Some((i, url)) = self.address_bar() {
            *out += &format!("Adresa: [{i}] {}\n", address(url));
        }
        if self.tabs().next().is_some() {
            *out += "Záložky:\n";
        }
        for (i, tab) in self.tabs().take(60) {
            let name = short(&tab.name, 80);
            let open = if tab.chosen { " (otevřená)" } else { "" };
            *out += &format!("[{i}] záložka „{name}“{open}\n");
        }
        let bar: Vec<String> = frame()
            .filter(|(_, e)| e.visible && matches!(e.kind, Kind::Button | Kind::Item | Kind::Link))
            .filter(|(_, e)| !e.name.is_empty() && e.enabled && !is_vault(&e.name))
            .take(40)
            .map(|(i, e)| format!("[{i}] {}", short(&e.name, 40)))
            .collect();
        if !bar.is_empty() {
            *out += &format!("Lišta prohlížeče: {}\n", bar.join(", "));
        }
        if let Some(percent) = self.scrolled {
            *out += &format!("Stránka je posunutá na {percent} %.\n");
        }
    }

    fn lines(
        &self,
        range: std::ops::Range<usize>,
        wanted: &dyn Fn(&Element) -> bool,
    ) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut in_text = false;
        for i in range {
            let e = &self.elements[i];
            if !wanted(e) {
                continue;
            }
            let plain = e.kind == Kind::Text && !e.heading;
            // Věta rozdělená na kousky zůstane na jednom řádku.
            if plain
                && in_text
                && let Some(last) = lines.last_mut()
                && last.chars().count() + e.name.chars().count() < 500
            {
                last.push(' ');
                *last += &join_prices(&short(&e.name, 500));
                continue;
            }
            in_text = plain;
            lines.push(line(i, e));
        }
        lines
    }

    /// Souvislý text z obrazovky k přečtení nahlas.
    pub fn aloud(&self) -> String {
        let mut out = String::new();
        for e in &self.elements {
            // Krátké útržky jsou popisky a nabídky, ne obsah.
            if e.kind != Kind::Text
                || e.part != Part::Page
                || !e.visible
                || e.name.split_whitespace().count() < 4
            {
                continue;
            }
            out += e.name.trim();
            out.push_str(if e.name.trim_end().ends_with(['.', '!', '?', ':']) {
                " "
            } else {
                ". "
            });
            if out.chars().count() > ALOUD {
                break;
            }
        }
        out.trim().to_string()
    }
}

/// „3 890 Kč“ → „3890 Kč“. Místní model jinak čte jen poslední trojici číslic.
// jen česky: výpis pro modely
fn join_prices(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let digits = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit());
    let is_group = |w: &str| {
        let whole = w.split([',', '.']).next().unwrap_or_default();
        whole.len() == 3 && digits(whole)
    };
    let mut out = String::with_capacity(text.len());
    for (i, word) in words.iter().enumerate() {
        let before = i.checked_sub(1).map(|p| words[p]);
        let end = (i..words.len()).find(|&n| !is_group(words[n]));
        let price = end.is_some_and(|n| {
            ["Kč", "CZK", "€", "EUR", "$", "USD", "korun", "zł", "£"]
                .iter()
                .any(|c| words[n].starts_with(c))
        });
        let joins = is_group(word)
            && price
            && before.is_some_and(|b| digits(b) && b.len() <= 3 && !b.starts_with('0'));
        if i > 0 && !joins {
            out.push(' ');
        }
        out += word;
    }
    out
}

// jen česky: výpis pro modely
fn line(i: usize, e: &Element) -> String {
    let mut line = match e.kind {
        Kind::Text if e.heading => format!("# {}", short(&e.name, 300)),
        Kind::Text => join_prices(&short(&e.name, 500)),
        // Odkaz, který je jen ikona, prozradí aspoň jeho cíl.
        Kind::Link if e.name.is_empty() => {
            format!("[{i}] odkaz bez názvu na {}", address(&e.value))
        }
        _ => {
            let name = join_prices(&short(&e.name, 160));
            format!("[{i}] {} „{name}“", e.kind.name().0)
        }
    };
    if e.secret {
        line += " (heslo, vyplňuje jen uživatel)";
    } else if matches!(e.kind, Kind::Field | Kind::Choice) && is_private_field(e) {
        line += " (soukromé, vyplňuje jen uživatel)";
    } else if !e.value.is_empty()
        && e.value != e.name
        && !matches!(e.kind, Kind::Link | Kind::Text | Kind::Image)
    {
        line += &format!(" = „{}“", short(&e.value, 120));
    }
    for (is, note) in [
        (e.checked, " (zaškrtnuto)"),
        (e.chosen, " (vybráno)"),
        (e.open == Some(true), " (rozbaleno)"),
        (e.open == Some(false), " (sbaleno)"),
        (e.focused && e.kind != Kind::Text, " (tady je kurzor)"),
        (!e.enabled && e.kind != Kind::Text, " (neaktivní)"),
    ] {
        if is {
            line += note;
        }
    }
    line
}

/// Adresa bez přihlašovacích klíčů, které v ní weby občas nosí.
pub fn address(url: &str) -> String {
    let (url, fragment) = url.split_once('#').unwrap_or((url, ""));
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let secret = |name: &str, value: &str| {
        let name = name.to_lowercase();
        value.chars().count() > 40
            || [
                "token", "key", "code", "sess", "auth", "sig", "pass", "secret", "sid", "ticket",
            ]
            .iter()
            .any(|n| name.contains(n))
    };
    let (scheme, rest) = path.split_once("://").unwrap_or(("", path));
    let mut parts = rest.split('/');
    // Před zavináčem bývá jméno a heslo.
    let host = parts.next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let mut out = match scheme {
        "" => host.to_string(),
        scheme => format!("{scheme}://{host}"),
    };
    for part in parts {
        let long = part.chars().count() > 40 && !part.contains(['-', '_', '.', '%']);
        out.push('/');
        out += if long { "…" } else { part };
    }
    for (i, pair) in query.split('&').filter(|p| !p.is_empty()).enumerate() {
        out.push(if i == 0 { '?' } else { '&' });
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        out += &short(name, 40);
        if !value.is_empty() {
            out.push('=');
            out += if secret(name, value) { "…" } else { value };
        }
    }
    if !fragment.is_empty() && fragment.len() <= 40 && !fragment.contains('=') {
        out += &format!("#{fragment}");
    }
    short(&out, 300)
}

/// Správce hesel nebo peněženka v liště prohlížeče.
pub fn is_vault(name: &str) -> bool {
    let name = normalize(name).concat();
    [
        "1passvord",
        "bitvarden",
        "keepass",
        "lastpass",
        "dashlane",
        "enpass",
        "protonpass",
        "nordpass",
        "keeper",
        "penezenk",
        "vallet",
        "metamask",
        "spravcehesel",
    ]
    .iter()
    .any(|v| name.contains(v))
}

pub fn short(text: &str, most: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= most {
        return text;
    }
    text.chars().take(most).chain(['…']).collect()
}

/// Co se stane po kliknutí, soudě podle názvu.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub enum Risk {
    None,
    /// Odešle, zveřejní nebo potvrdí něco za uživatele.
    Commits,
    /// Stojí peníze nebo maže.
    Severe,
}

/// Stojí to peníze?
pub fn costs(name: &str) -> bool {
    normalize(name).iter().any(|w| {
        [
            "zaplat", "platb", "platit", "uhrad", "koupit", "kupit", "nakoupit", "objedn",
            "dokonc", "pokladn", "prevod", "prevest", "podepsat", "podepis", "predplat", "vsadit",
            "prodat", "dobit", "prispet", "daruj", "darovat", "purchas", "subscri", "donat",
        ]
        .iter()
        .any(|s| w.starts_with(s))
            || [
                "kup", "kupte", "kupuji", "buy", "bui", "pay", "pai", "order", "checkout",
                "transfer", "sell",
            ]
            .contains(&w.as_str())
    })
}

/// Číslo platební karty nebo účtu, ať je v poli s jakýmkoli názvem.
pub fn is_card_or_account(text: &str) -> bool {
    let plain: String = text.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    let digits: Vec<u32> = plain.chars().filter_map(|c| c.to_digit(10)).collect();
    if digits.len() == plain.len() && (13..=19).contains(&digits.len()) {
        // Luhnova kontrolní číslice, kterou mají všechny karty.
        let sum: u32 = digits
            .iter()
            .rev()
            .enumerate()
            .map(|(i, d)| match i % 2 {
                0 => *d,
                _ => d * 2 / 10 + d * 2 % 10,
            })
            .sum();
        return sum.is_multiple_of(10);
    }
    let letters = plain.chars().take_while(char::is_ascii_uppercase).count();
    letters == 2 && plain.len() >= 15 && plain.is_ascii() && digits.len() + 6 >= plain.len()
}

pub fn risk(name: &str) -> Risk {
    // Anglická slova celá, „post“ by jinak bylo i v „postel“.
    let words = normalize(name);
    let has = |starts: &[&str], whole: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)) || whole.contains(&w.as_str()))
    };
    if costs(name)
        || has(
            &[
                "smaz", "vimaz", "odstran", "zlikvid", "formatov", "deaktiv", "delet", "viprazdn",
                "zahod", "discard",
            ],
            &["remove", "erase", "empti", "trash"],
        )
    {
        return Risk::Severe;
    }
    let vague = [
        "ok",
        "ano",
        "ies",
        "yes",
        "dalsi",
        "next",
        "continue",
        "pokracovat",
    ];
    if words.is_empty()
        || has(
            &[
                "odesl", "poslat", "posli", "publik", "zverej", "sdil", "potvr", "souhlas",
                "prijm", "povol", "registr", "vitvorit", "zaloz", "prihlas", "odhlas", "odebr",
                "zrus", "uloz", "rezerv", "reset", "vipnout", "vipni", "nahr", "odpoved", "stahn",
                "instal", "submit", "publish", "confirm", "accept", "agree", "allow", "register",
            ],
            &[
                "send", "post", "share", "sign", "log", "login", "save", "upload", "reply",
                "repli", "download", "tweet",
            ],
        )
        || (words.len() == 1 && vague.contains(&words[0].as_str()))
    {
        return Risk::Commits;
    }
    Risk::None
}

/// Pole, která vyplňuje jen uživatel: hesla, karty, doklady.
pub fn is_private_field(e: &Element) -> bool {
    let words = normalize(&e.name);
    let has = |parts: &[&str]| words.iter().any(|w| parts.iter().any(|p| w.starts_with(p)));
    e.secret
        || is_card_or_account(&e.value)
        // „SMS kód“ a „security code“ ano, slevový kód a PSČ ne.
        || (has(&["kod", "code"])
            && !has(&[
                "slev", "kupon", "coupon", "promo", "disc", "darkov", "gift", "psc", "post", "zip",
                "zem", "countr", "predvol", "area", "zdroj", "source",
            ]))
        || has(&[
            "hesl",
            "securit",
            "platnost",
            "expir",
            "csc",
            "ccv",
            "passw",
            "passcode",
            "cvc",
            "cvv",
            "iban",
            "kart",
            "card",
            "rodne",
            "pasu",
            "obcansk",
            "pin",
            "otp",
            "bezpecnostn",
            "ucet",
            "uctu",
            "account",
            "token",
        ])
}

/// Je v poli vyplněný údaj, který z počítače nesmí? Odkaz „Code“ nebo „Účet“ jím není.
pub fn holds_private(e: &Element) -> bool {
    matches!(e.kind, Kind::Field | Kind::Choice) && !e.value.is_empty() && is_private_field(e)
}

pub fn is_search(e: &Element) -> bool {
    normalize(&e.name).iter().any(|w| {
        ["hled", "vihled", "search", "find", "najd", "naj"]
            .iter()
            .any(|s| w.starts_with(s))
    })
}

/// Jsou to slova, která řekl sám uživatel? Text podstrčený stránkou jimi není.
pub fn is_from_user(text: &str, sentence: &str) -> bool {
    let sentence = normalize(sentence);
    let words = normalize(text);
    !words.is_empty()
        && words.iter().all(|w| {
            sentence.iter().any(|s| {
                s == w
                    || (w.len() >= 5
                        && s.len() >= 5
                        && w.get(..w.len() - 2) == s.get(..w.len() - 2))
            })
        })
}

/// Příkazová řádka by obešla pravidla pro příkazy, správce hesel má hesla v textu.
const CLOSED: &[&str] = &[
    // Aplikace z Microsoft Store, u které se nepodařilo zjistit, čí je.
    "applicationframehost",
    "sechealthui",
    "securityhealthsystray",
    "useraccountcontrolsettings",
    "msconfig",
    "control",
    "powershell_ise",
    "kitty",
    "warp",
    "tabby",
    "hyper",
    "mobaxterm",
    "ttermpro",
    "securecrt",
    "conemu",
    "conemu64",
    "procexp",
    "procexp64",
    "systeminformer",
    "windowsterminal",
    "openconsole",
    "conhost",
    "cmd",
    "powershell",
    "pwsh",
    "mintty",
    "wezterm",
    "alacritty",
    "putty",
    "regedit",
    "mmc",
    "taskmgr",
    "1password",
    "bitwarden",
    "keepass",
    "keepassxc",
    "dashlane",
    "lastpass",
    "enpass",
    "protonpass",
    "credentialuibroker",
    "consent",
    "securityhealth",
    "systemsettings",
    "luna",
    "jarvis",
    "logonui",
    "lockapp",
];
/// Tady by Claude mohl řídit jiného agenta nebo psát do vestavěného terminálu.
const CLOSED_TO_CLAUDE: &[&str] = &[
    "claude",
    "explorer",
    "chatgpt",
    "codex",
    "code",
    "code - insiders",
    "vscodium",
    "cursor",
    "windsurf",
    "zed",
    "devenv",
    "idea64",
    "rustrover64",
    "pycharm64",
    "webstorm64",
    "phpstorm64",
    "clion64",
    "goland64",
    "rider64",
    "studio64",
];

pub fn check_app(app: &str, claude: bool) -> Result<()> {
    let is = |list: &[&str]| list.contains(&app);
    if is(CLOSED) || app.starts_with("1password") || app.starts_with("keepass") {
        bail!(say!(
            "v okně {app} kvůli bezpečnosti nic neovládám",
            "for safety I don’t control anything in the {app} window"
        ));
    }
    if claude && is(CLOSED_TO_CLAUDE) {
        bail!(say!(
            "okno {app} smí ovládat jen uživatel sám",
            "only you may control the {app} window"
        ));
    }
    Ok(())
}

pub fn is_browser(app: &str) -> bool {
    [
        "chrome", "msedge", "brave", "firefox", "opera", "vivaldi", "chromium",
    ]
    .contains(&app)
}

/// Je to stránka, kterou uživatel jmenoval? Přepis řeči jména webů často rozdělí.
pub fn names_page(said: &str, title: &str) -> bool {
    let garbled = is_garbled(said, title);
    let (said, title) = (normalize(said), normalize(title));
    let (joined, whole) = (said.concat(), title.concat());
    !said.is_empty()
        && (said
            .iter()
            .all(|w| title.iter().any(|t| word_similarity(w, t) > 0.0))
            || (joined.len() >= 5 && whole.contains(&joined))
            || garbled)
}

/// Potřebuje věta vidět, co je na obrazovce? Takovou místní model nevyřídí.
pub fn is_about(text: &str) -> bool {
    let words = normalize(text);
    let joined = words.join(" ");
    let click = guard::has(
        text,
        &[
            "sjed", "scrol", "skrol", "klikn", "klepn", "rozklikn", "odklikn", "zaskrtn", "vipln",
        ],
    );
    let here = [
        "na obrazovce",
        "na strance",
        "na teto strance",
        "na tehle strance",
        "na tomhle webu",
        "na tom webu",
        "na tomto webu",
        "na tech strankach",
        "na techto strankach",
        "v tomhle okne",
        "v tomto okne",
        "v tom okne",
        "tuhle stranku",
        "tu stranku",
        "tuto stranku",
        "ten clanek",
        "tenhle clanek",
        "tento clanek",
        "ten formular",
        "na co se divam",
        "co vidis",
    ];
    click || here.iter().any(|h| joined.contains(h))
}

#[cfg(test)]
pub fn sample() -> View {
    let element = |kind, name: &str| Element {
        kind,
        name: name.into(),
        visible: true,
        enabled: true,
        ..Element::default()
    };
    View {
        window: 1,
        app: "chrome".into(),
        elements: vec![
            element(Kind::Field, "Hledat v obchodě"),
            element(Kind::Link, "Pračky a sušičky"),
            element(Kind::Link, "Pračky předem plněné"),
            element(Kind::Text, "Vybrali jsme pro vás nejlepší spotřebiče roku."),
            element(Kind::Button, "Přidat do košíku"),
            element(Kind::Button, "Zaplatit objednávku"),
            Element {
                secret: true,
                value: "tajne".into(),
                ..element(Kind::Field, "Heslo")
            },
            element(Kind::Button, "Odeslat"),
        ],
        ..View::default()
    }
}

/// Stejná stránka i s lištou prohlížeče, třemi záložkami a kusem mimo obrazovku.
#[cfg(test)]
pub fn whole_sample() -> View {
    let mut view = sample();
    let frame = |kind, name: &str| Element {
        kind,
        name: name.into(),
        visible: true,
        enabled: true,
        part: Part::Frame,
        ..Element::default()
    };
    view.elements.extend([
        frame(Kind::Tab, "Seznam – najdu tam, co neznám"),
        Element {
            chosen: true,
            ..frame(Kind::Tab, "Obchod se spotřebiči")
        },
        frame(Kind::Tab, "Zaplatit objednávku"),
        Element {
            value: "obchod.cz/pracky?razeni=cena&token=abc".into(),
            ..frame(Kind::Field, "Adresní řádek a vyhledávač")
        },
        frame(Kind::Button, "Zpět"),
        frame(Kind::Button, "1Password"),
        Element {
            kind: Kind::Link,
            name: "Obchodní podmínky".into(),
            enabled: true,
            ..Element::default()
        },
    ]);
    view.scrolled = Some(20);
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_is_known_by_its_name() {
        for (said, title) in [
            (
                "Crunchyroll",
                "Watch Popular Anime - Crunchyroll – Google Chrome",
            ),
            ("crunchy roll", "Crunchyroll"),
            ("You Tube", "(3) YouTube"),
            ("Seznam zprávy", "Seznam Zprávy: hlavní události"),
        ] {
            assert!(names_page(said, title), "{said}");
        }
        for (said, title) in [
            ("", "YouTube"),
            ("Crunchyroll", "Seznam"),
            ("Seznam zprávy", "Seznam"),
        ] {
            assert!(!names_page(said, title), "{said}");
        }
    }

    #[test]
    fn whole_browser_is_listed() {
        let view = whole_sample();
        let listing = view.listing();
        for part in [
            "Adresa: [11] obchod.cz/pracky?razeni=cena&token=…",
            "[9] záložka „Obchod se spotřebiči“ (otevřená)",
            "Lišta prohlížeče: [12] Zpět\n",
            "posunutá na 20 %",
            "[1] odkaz „Pračky a sušičky“",
            "Níž, teď mimo obrazovku:\n[14] odkaz „Obchodní podmínky“",
        ] {
            assert!(listing.contains(part), "{part}\n{listing}");
        }
        assert!(!listing.contains("1Password"));
        // Tlačítko na stránce má přednost před stejně pojmenovanou záložkou.
        let click = |said| view.find(said, |k| k != Kind::Text);
        assert_eq!(click("zaplatit objednávku"), Found::One(5));
        assert_eq!(click("zpět"), Found::One(12));
    }

    #[test]
    fn what_is_visible_comes_first() {
        let mut view = sample();
        let far = Element {
            name: "Dávno odrolovaný odstavec, který nikoho nezajímá.".into(),
            ..Element::default()
        };
        // Dlouhá stránka posunutá ke konci.
        let long = vec![far; 2000];
        view.elements = long.into_iter().chain(view.elements).collect();
        let listing = view.listing_in(PAGE_FOR_LOCAL);
        assert!(listing.contains("[2004] tlačítko „Přidat do košíku“"));
        assert!(listing.find("košíku") < listing.find("odrolovaný"));
        assert!(listing.chars().count() < PAGE_FOR_LOCAL + 100);
    }

    #[test]
    fn prices_stay_whole() {
        for (text, joined) in [
            ("Cena 3 890 Kč", "Cena 3890 Kč"),
            ("1\u{a0}290\u{a0}000,50 Kč bez DPH", "1290000,50 Kč bez DPH"),
            ("volejte 602 123 456", "volejte 602 123 456"),
            ("5 kusů za 890 Kč", "5 kusů za 890 Kč"),
        ] {
            assert_eq!(join_prices(text), joined);
        }
    }

    #[test]
    fn address_hides_keys() {
        for (url, shown) in [
            ("seznam.cz", "seznam.cz"),
            ("https://jan:heslo@web.cz/a", "https://web.cz/a"),
            (
                "youtube.com/watch?v=dQw4w9WgXcQ&t=10",
                "youtube.com/watch?v=dQw4w9WgXcQ&t=10",
            ),
            (
                "web.cz/cb?access_token=x1&q=a#id_token=abc",
                "web.cz/cb?access_token=…&q=a",
            ),
        ] {
            assert_eq!(address(url), shown);
        }
        let code = |kind, value: &str| Element {
            kind,
            name: "Security code".into(),
            value: value.into(),
            ..Element::default()
        };
        assert!(!holds_private(&code(Kind::Link, "https://github.com/a/b")));
        assert!(!holds_private(&code(Kind::Field, "")));
        assert!(holds_private(&code(Kind::Field, "123")));
        assert!(is_vault("1Password – Správce hesel") && !is_vault("Obnovit"));
    }

    #[test]
    fn elements_are_found_by_spoken_name() {
        let view = sample();
        let click = |said| view.find(said, |k| k != Kind::Text);
        assert_eq!(click("přidat do košíku"), Found::One(4));
        assert_eq!(click("košík"), Found::One(4));
        assert_eq!(click("sušičky"), Found::One(1));
        assert!(matches!(click("pračky"), Found::Several(names) if names.len() == 2));
        assert_eq!(click("lednice"), Found::None);
        assert_eq!(view.find("hledat", |k| k == Kind::Field), Found::One(0));
    }

    #[test]
    fn secrets_never_leave_and_risks_are_known() {
        let view = sample();
        let listing = view.listing();
        assert!(!listing.contains("tajne") && listing.contains("[4] tlačítko „Přidat do košíku“"));
        assert!(is_private_field(&view.elements[6]) && !is_private_field(&view.elements[0]));
        for name in [
            "Zaplatit objednávku",
            "Koupit hned",
            "Smazat účet",
            "Buy now",
            "Dokončit",
        ] {
            assert_eq!(risk(name), Risk::Severe, "{name}");
        }
        for name in ["Odeslat", "OK", "", "Přijmout vše", "Sign in", "Zveřejnit"] {
            assert_eq!(risk(name), Risk::Commits, "{name}");
        }
        for name in ["Přidat do košíku", "Postel", "Další strana", "Pračky"] {
            assert_eq!(risk(name), Risk::None, "{name}");
        }
    }

    #[test]
    fn dangerous_windows_are_closed() {
        for app in ["windowsterminal", "powershell", "1password", "keepassxc"] {
            assert!(check_app(app, false).is_err(), "{app}");
        }
        assert!(check_app("code", false).is_ok() && check_app("code", true).is_err());
        assert!(check_app("chrome", true).is_ok());
    }

    #[test]
    fn cards_and_codes_are_private_under_any_name() {
        let field = |name: &str, value: &str| Element {
            kind: Kind::Field,
            name: name.into(),
            value: value.into(),
            visible: true,
            enabled: true,
            ..Element::default()
        };
        for (name, value) in [
            ("Číslo karty", ""),
            ("Security code", ""),
            ("Platnost do", ""),
            ("Expiry date", ""),
            ("SMS kód", ""),
            ("Pole", "4111 1111 1111 1111"),
            ("Pole", "CZ65 0800 0000 1920 0014 5399"),
        ] {
            assert!(is_private_field(&field(name, value)), "{name} {value}");
            let view = View {
                elements: vec![field(name, value)],
                ..View::default()
            };
            assert!(value.is_empty() || !view.listing().contains(value));
        }
        for (name, value) in [
            ("Slevový kód", "LETO"),
            ("PSČ, poštovní kód", "60200"),
            ("Hledat", "Pračka Samsung WW90"),
            ("Telefon", "+420 777 123 456"),
        ] {
            assert!(!is_private_field(&field(name, value)), "{name}");
        }
        for name in [
            "Uhradit",
            "Kup teď",
            "Přejít k pokladně",
            "Vyprázdnit koš",
            "Zahodit",
            "Empty trash",
        ] {
            assert_eq!(risk(name), Risk::Severe, "{name}");
        }
        assert_eq!(risk("Další"), Risk::Commits);
        assert_eq!(
            (risk("Zadat kupón"), risk("Další fotky stolu")),
            (Risk::None, Risk::None)
        );
    }

    #[test]
    fn typed_text_must_come_from_the_user() {
        let said = "najdi tady levnou pračku do osmi tisíc";
        assert!(is_from_user("levnou pračku", said) && is_from_user("levná pračka", said));
        assert!(!is_from_user("bydlí v Brně", said) && !is_from_user("", said));
        assert!(is_about("klikni na ten druhý odkaz") && is_about("shrň mi tuhle stránku"));
        assert!(!is_about("otevři stránku seznam cz") && !is_about("kolik je hodin"));
    }
}
