//! Co je v okně vepředu: tlačítka, odkazy, pole a text. Klikání a psaní do nich.
//!
//! Obsah se čte přes rozhraní Windows pro čtečky obrazovky, takže nejde o snímky.

use anyhow::{Result, bail};

use crate::{
    guard,
    matcher::{normalize, word_similarity},
};

#[derive(Debug, Clone, PartialEq)]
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
    /// Střed na obrazovce v bodech.
    pub at: (i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Button,
    Link,
    Field,
    Check,
    Choice,
    Item,
    Tab,
    Text,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Button => "tlačítko",
            Self::Link => "odkaz",
            Self::Field => "pole",
            Self::Check => "zaškrtávátko",
            Self::Choice => "výběr",
            Self::Item => "položka",
            Self::Tab => "karta",
            Self::Text => "text",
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
}

#[derive(Debug, PartialEq)]
pub enum Found {
    One(usize),
    Several(Vec<String>),
    None,
}

/// Kolik znaků stránky dostane Claude najednou.
const PAGE: usize = 9000;
const ALOUD: usize = 700;

impl View {
    /// Najde prvek podle toho, jak ho uživatel nazval.
    pub fn find(&self, said: &str, wanted: impl Fn(Kind) -> bool) -> Found {
        let said = normalize(said);
        if said.is_empty() {
            return Found::None;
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
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let Some((best, first, name)) = hits.first() else {
            return Found::None;
        };
        let mut others: Vec<&(f64, usize, Vec<String>)> = hits
            .iter()
            .filter(|(score, _, n)| best - score < 0.1 && n != name)
            .collect();
        others.dedup_by(|a, b| a.2 == b.2);
        if others.is_empty() {
            return Found::One(*first);
        }
        let names = [*first].into_iter().chain(others.iter().map(|o| o.1));
        Found::Several(
            names
                .take(3)
                .map(|i| short(&self.elements[i].name, 60))
                .collect(),
        )
    }

    /// Očíslovaný výpis pro Clauda. Čísla platí jen pro tento pohled.
    pub fn listing(&self) -> String {
        let mut out = format!("Okno: {}\n", self.app);
        for (i, e) in self.elements.iter().enumerate() {
            let mut line = if e.kind == Kind::Text {
                short(&e.name, 400)
            } else {
                format!("[{i}] {} „{}“", e.kind.name(), short(&e.name, 120))
            };
            if e.secret {
                line += " (heslo, vyplňuje jen uživatel)";
            } else if is_private_field(e) {
                line += " (soukromé, vyplňuje jen uživatel)";
            } else if !e.value.is_empty() && e.value != e.name && e.kind != Kind::Link {
                line += &format!(" = „{}“", short(&e.value, 120));
            }
            if e.checked {
                line += " (zaškrtnuto)";
            }
            if !e.enabled {
                line += " (neaktivní)";
            }
            if !e.visible && e.kind != Kind::Text {
                line += " (mimo obrazovku)";
            }
            if out.chars().count() + line.chars().count() > PAGE {
                out += "… zbytek se nevešel, posuň stránku.";
                break;
            }
            out += &line;
            out.push('\n');
        }
        out
    }

    /// Souvislý text z obrazovky k přečtení nahlas.
    pub fn aloud(&self) -> String {
        let mut out = String::new();
        for e in &self.elements {
            // Krátké útržky jsou popisky a nabídky, ne obsah.
            if e.kind != Kind::Text || !e.visible || e.name.split_whitespace().count() < 4 {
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
        bail!("v okně {app} kvůli bezpečnosti nic neovládám");
    }
    if claude && is(CLOSED_TO_CLAUDE) {
        bail!("okno {app} smí ovládat jen uživatel sám");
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
    let (said, title) = (normalize(said), normalize(title));
    let (joined, whole) = (said.concat(), title.concat());
    !said.is_empty()
        && (said
            .iter()
            .all(|w| title.iter().any(|t| word_similarity(w, t) > 0.0))
            || (joined.len() >= 5 && whole.contains(&joined)))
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
        value: String::new(),
        secret: false,
        visible: true,
        enabled: true,
        checked: false,
        at: (0, 0),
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
    }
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
            secret: false,
            visible: true,
            enabled: true,
            checked: false,
            at: (0, 0),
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
