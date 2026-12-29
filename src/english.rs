//! Anglické věty. Berou se tak, jak zazněly: model dostane anglickou větu, anglicky odpoví
//! a do češtiny se nic nepřevádí. Česky se čtou jen časy a pojistky, protože ty mají pevná
//! pravidla, a jejich převod uživatel nikde neuvidí.

/// Přidává se k pokynům modelu, když uživatel mluví anglicky.
pub const ORDER: &str = "Uživatel teď mluví anglicky. Odpověz přirozenou angličtinou, nic \
     nepřekládej do češtiny. Ostatní pravidla platí dál.";

/// Slova, která čeština nemá a bez kterých se anglická věta obejde málokdy.
const ENGLISH: &[&str] = &[
    "the",
    "is",
    "are",
    "was",
    "were",
    "am",
    "be",
    "been",
    "what",
    "what's",
    "who",
    "who's",
    "where",
    "when",
    "why",
    "how",
    "which",
    "whose",
    "my",
    "your",
    "his",
    "her",
    "our",
    "their",
    "i'm",
    "i'll",
    "i'd",
    "i've",
    "it's",
    "that's",
    "there's",
    "let's",
    "you",
    "he",
    "she",
    "we",
    "they",
    "this",
    "that",
    "these",
    "those",
    "there",
    "of",
    "for",
    "with",
    "from",
    "about",
    "into",
    "and",
    "or",
    "but",
    "not",
    "don't",
    "dont",
    "doesn't",
    "didn't",
    "can't",
    "won't",
    "never",
    "please",
    "could",
    "would",
    "should",
    "will",
    "can",
    "did",
    "does",
    "have",
    "has",
    "had",
    "in",
    "at",
    "an",
    "it",
    "me",
    "thank",
    "thanks",
    "hello",
    "good",
    "morning",
    "tomorrow",
    "today",
    "yesterday",
    "tonight",
    "every",
    "all",
    "some",
    "any",
    "much",
    "many",
    "more",
    "tell",
    "remind",
    "want",
    "need",
    "like",
    "make",
    "give",
    "show",
    "draw",
    "paint",
    "add",
    "take",
    "set",
    "turn",
    "too",
    "very",
    "back",
    "next",
    "previous",
];

/// Z anglických slov tahle v české větě nic neznamenají: buď jsou i česká, nebo je Češi
/// do vět míchají.
const SHARED: &[&str] = &[
    "in", "me", "set", "next", "previous", "like", "show", "back", "add", "can", "all",
];

/// Krátká česká slova bez háčků. Jediné stačí, aby věta byla česká.
const CZECH: &[&str] = &[
    "na", "je", "jsou", "co", "jak", "mi", "se", "si", "ze", "ve", "v", "z", "s", "k", "u", "od",
    "po", "za", "pod", "nad", "pri", "mam", "mas", "ma", "chci", "jsem", "jsi", "kdo", "kde",
    "kdy", "kolik", "proc", "tak", "ale", "nebo", "uz", "tu", "tenhle", "tohle", "toho", "prosim",
    "dej", "udelej", "pust", "vypni", "zapni", "otevri", "zavri", "najdi", "ukaz", "napis",
    "pridej", "nakresli", "zitra", "dnes", "ho", "ji", "mu", "slovo", "znamena", "prelozit",
    "rekne", "anglicky", "cesky", "luno",
];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('’', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Mluví uživatel anglicky? „Close Spotify“ říkají i Češi, celá anglická věta to není.
pub fn is_english(text: &str) -> bool {
    let words = words(text);
    if is_czech_among(&words) {
        return false;
    }
    let known = words.iter().filter(|w| ENGLISH.contains(&w.as_str()));
    let own = known.clone().any(|w| !SHARED.contains(&w.as_str()));
    // V dlouhé větě by jediné anglické slovo mohlo být z názvu.
    own && known.count() * 6 >= words.len()
}

/// Je to anglický popis i bez spojek, třeba „red fox“? Rozhoduje kontrola pravopisu.
pub fn is_plain(what: &str) -> bool {
    let words = words(what);
    !words.is_empty()
        && !is_czech_among(&words)
        && words
            .iter()
            .all(|w| w.is_ascii() && crate::spelling::is_known_in_english(w))
        // „Pile“ i „on“ zná i čeština, jedno slovo jen anglické rozhodne.
        && words.iter().any(|w| crate::spelling::is_only_english(w))
}

/// Je na větě vidět čeština? Pro hlas, který větu bez poznávacích znamení čte jako tu předchozí.
pub fn is_czech(text: &str) -> bool {
    is_czech_among(&words(text))
}

fn is_czech_among(words: &[String]) -> bool {
    words
        .iter()
        .any(|w| w.chars().any(|c| "ěščřžýáíéúůňťď".contains(c)) || CZECH.contains(&w.as_str()))
}

/// Anglická slovesa povelů, základní tvar.
const VERBS: &[&str] = &[
    "open",
    "close",
    "quit",
    "start",
    "launch",
    "stop",
    "play",
    "pause",
    "mute",
    "unmute",
    "turn",
    "set",
    "put",
    "lock",
    "shut",
    "restart",
    "reboot",
    "delete",
    "remove",
    "uninstall",
    "switch",
    "minimize",
    "maximize",
    "click",
    "scroll",
    "send",
    "write",
    "type",
    "cancel",
    "skip",
    "hide",
    "show",
    "kill",
    "run",
    "install",
    "move",
    "copy",
    "rename",
    "make",
    "take",
    "add",
    "search",
    "find",
    "create",
    "download",
    "call",
    "tell",
    "remind",
    "wake",
    "let",
    "notify",
    "draw",
    "book",
    "screenshot",
    "shutdown",
    "refresh",
    "reload",
    "resume",
    "list",
    "read",
    "mark",
    "tick",
    "check",
    "clear",
    "undo",
    "reset",
    "postpone",
    "snooze",
    "reschedule",
    "schedule",
    "assign",
    "track",
    "forget",
    "remember",
    "press",
    "paste",
    "save",
    "select",
    "brighten",
    "dim",
    "lower",
    "raise",
    "pair",
    "revoke",
    "end",
    "clean",
    "drag",
    "cut",
    "convert",
    "google",
    "go",
    "reopen",
    "focus",
    "back",
    "reduce",
    "increase",
    "change",
    "minimise",
    "snap",
    "review",
    "summarize",
    "summarise",
    "translate",
    "fix",
    "dictate",
    "continue",
    "ask",
    "talk",
    "replace",
    "attach",
    "connect",
];

/// Za „and“ bývají z názvu a z obsahu: „Google Chrome“, „go to the post office“.
const LOOSE_VERBS: &[&str] = &[
    "go",
    "back",
    "google",
    "review",
    "change",
    "cut",
    "focus",
    "reduce",
    "increase",
    "convert",
    "reopen",
    "summarize",
    "summarise",
    "translate",
    "fix",
    "dictate",
    "continue",
    "ask",
    "talk",
    "replace",
    "attach",
    "connect",
];

/// Začíná těmito slovy další povel? U [`LOOSE_VERBS`] jen celý pevný („go back a track“).
pub fn starts_order(said: &[&str]) -> bool {
    said.first().is_some_and(|first| {
        is_verb(first)
            && (!LOOSE_VERBS.contains(&words(first).concat().as_str())
                || crate::mixed::templates::is_fixed_order(said))
    })
}

/// Je slovo anglický povel v základním tvaru?
pub fn is_verb(word: &str) -> bool {
    VERBS.contains(&words(word).concat().as_str())
}

/// S těmihle je odklad v pořádku, právě kvůli němu se říkají.
const LATER: &[&str] = &[
    "remind",
    "wake",
    "tell",
    "let",
    "notify",
    "set",
    "start",
    "call",
    "add",
    "book",
    "show",
    "list",
    "read",
    "schedule",
    "remember",
    "postpone",
    "snooze",
    "reschedule",
];

/// Druhy položek, u kterých den a hodina v povelu určují, kterou uživatel myslí.
const NAMED: &[&str] = &[
    "task",
    "reminder",
    "meeting",
    "event",
    "appointment",
    "alarm",
    "timer",
    "routine",
    "habit",
    "note",
];

/// „later“, „before“, „in a minute“, „in a while“: odklad, který český čas nezná.
fn is_put_off(words: &[String]) -> bool {
    words.iter().any(|w| w == "later" || w == "before") || in_a_moment(words)
}

fn in_a_moment(words: &[String]) -> bool {
    words
        .windows(3)
        .any(|w| w[0] == "in" && w[1] == "a" && (w[2] == "minute" || w[2] == "while"))
}

/// Anglický odklad za českým povelem. „later“ se čte jen na konci a za hraním a hledáním
/// se nečte ani „before“, uprostřed věty bývají z názvu.
fn is_put_off_after_czech(text: &str, words: &[String]) -> bool {
    const POLITE: &[&str] = &["please", "prosím", "prosim", "luna", "luno"];
    let last = words.iter().rfind(|w| !POLITE.contains(&w.as_str()));
    let titled = || {
        crate::matcher::normalize(text).iter().any(|w| {
            [
                "pust", "poust", "prehraj", "zahraj", "hraj", "najd", "hled", "vihled",
            ]
            .iter()
            .any(|verb| w.starts_with(verb))
        })
    };
    last.is_some_and(|w| w == "later")
        || in_a_moment(words)
        || words.iter().any(|w| w == "before") && !titled()
}

/// „in five minutes“: doba od teď, odklad i u jmenované položky.
fn in_a_span(words: &[String]) -> bool {
    let read = Reader {
        plain: words.to_vec(),
    };
    (0..words.len()).any(|i| read.at(i) == "in" && read.span(i + 1).is_some())
}

/// Zápor, odklad, podmínka nebo víc povelů, které malý model přehlédne.
pub fn is_risky(text: &str) -> bool {
    let words = words(text);
    // „Zavři Spotify at ten“: povel je český, odklad anglický.
    if crate::guard::acts_now(text) && (waits(text) || is_put_off_after_czech(text, &words)) {
        return true;
    }
    // Tyhle celé věty říkají „don't“, „until“ nebo den, a přece platí hned.
    let template = crate::mixed::templates::find(text);
    if template.as_deref().is_some_and(|czech| {
        [
            "to si nepamatuj",
            "neruš mě",
            "soustředím se",
            "najdi na webu",
            "najdi v telefonu na internetu",
            // „When I say …“ nic nedělá hned a „when did I last …“ se jen ptá.
            "když řeknu",
            "kdy jsem naposledy",
            // Na tohle Luna jen odpoví, že nic odloženého sama neprovede.
            "až se to stáhne",
        ]
        .iter()
        .any(|wish| czech.starts_with(wish))
    }) {
        return false;
    }
    let all = &words[..];
    let is = |i: usize, any: &[&str]| words.get(i).is_some_and(|w| any.contains(&w.as_str()));
    // „Next song“ je povel i bez slovesa.
    // „Go“ a „back“ jsou povely jen na začátku, uvnitř bývají z názvu („Before You Go“).
    let opening = words
        .iter()
        .position(|w| !["please", "luna", "luno", "hey"].contains(&w.as_str()));
    let ordered = |range: &[String]| {
        range.iter().enumerate().any(|(i, w)| {
            VERBS.contains(&w.as_str())
                && (!["go", "back"].contains(&w.as_str()) || Some(i) == opening)
        }) || range.windows(2).any(|w| {
            ["next", "previous"].contains(&w[0].as_str())
                && ["song", "track"].contains(&w[1].as_str())
        })
    };
    // „Remind me to buy milk and call mum“: za prvním slovesem je obsah, ne další povely.
    let first = words.iter().position(|w| VERBS.contains(&w.as_str()));
    let content = first.filter(|&i| is(i, &["remind", "add", "write", "type", "send"]));
    let words = &words[..content.map_or(words.len(), |i| i + 1)];
    let is = |i: usize, any: &[&str]| words.get(i).is_some_and(|w| any.contains(&w.as_str()));
    if !ordered(words) {
        return false;
    }
    // „could you not close“, „mute the sound, not the music“, „close Spotify? no“
    let negative = (0..words.len()).any(|i| {
        is(i, &["don't", "dont", "never"])
            || is(i, &["do"]) && is(i + 1, &["not"])
            || is(i, &["not"]) && is(i + 1, VERBS)
    }) || text
        .split(',')
        .skip(1)
        .any(|part| self::words(part).first().is_some_and(|w| w == "not"))
        || words.last().is_some_and(|w| w == "no");
    // „Close Word and save it“ je jedno zavření.
    let one_close = template
        .as_deref()
        .is_some_and(|czech| czech.ends_with(" a ulož to"));
    let follows = |from: usize| {
        let rest: Vec<&str> = all[from..].iter().map(String::as_str).collect();
        starts_order(&rest)
    };
    // „Every day at seven mute the sound and open Spotify“ je celé jedna rutina.
    let routine = template.as_deref().is_some_and(|czech| {
        czech.starts_with("každ")
            && matches!(
                crate::routines::request(czech, crate::clock::Now::local()),
                Some(crate::routines::Request::Add(_))
            )
    });
    let joined = !one_close
        && !routine
        && (1..words.len())
            .any(|i| is(i, &["and", "then"]) && ordered(&words[..i]) && follows(i + 1));
    // Co má počkat, nesmí se stát hned: „in five minutes shut down the computer“.
    let first = words.iter().find(|w| VERBS.contains(&w.as_str()));
    let later = first.is_some_and(|w| LATER.contains(&w.as_str()));
    // „Delete the meeting tomorrow“: den určuje položku, odklad to není.
    let named = first.is_some_and(|w| ["delete", "remove", "cancel", "move"].contains(&w.as_str()))
        && all
            .iter()
            .any(|w| NAMED.contains(&w.trim_end_matches("'s").trim_end_matches('s')));
    // „Every day at seven mute the sound“ nic nedělá hned, zakládá rutinu.
    // Ani „create a project … by the end of March“ nic nedělá hned, je to termín.
    // Rutina, kterou české povely nezaloží („every month“), by zbyla na model, a ten ji udělá hned.
    let records = template.is_some_and(|czech| {
        // Tyhle jen zapisují, „create“ a „make“ tak platí jako „add“ a „set“.
        [
            "přidej úkol",
            "přidej důležitý úkol",
            "přidej návyk",
            "přidej do kalendáře",
            "dej do kalendáře",
            "dej mi to do kalendáře",
            "připomeň",
            "nastav budík",
            "poznamenej si",
            "založ projekt",
        ]
        .iter()
        .any(|order| czech.starts_with(order))
            || czech.ends_with("dej to do kalendáře")
            || routine
    });
    let delayed =
        !later && !records && (is_put_off(all) || if named { in_a_span(all) } else { waits(text) });
    let conditional = !later
        && (0..words.len()).any(|i| is(i, &["when", "if", "until", "once", "unless", "after"]));
    negative || joined || delayed || conditional
}

/// „Don't close Spotify“: stačí nic neudělat.
pub fn is_refusal(text: &str) -> bool {
    let words = words(text);
    let rest = match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["don't" | "dont" | "never", ..] => &words[1..],
        ["please", "don't" | "dont", ..] | ["do", "not", ..] => &words[2..],
        _ => return false,
    };
    rest.len() <= 5
        && rest
            .first()
            .is_some_and(|w| w != "forget" && VERBS.contains(&w.as_str()))
        && rest.iter().filter(|w| VERBS.contains(&w.as_str())).count() == 1
}

pub fn is_question(text: &str) -> bool {
    const ASKS: &[&str] = &[
        "what", "what's", "who", "who's", "where", "why", "how", "which", "whose", "is", "are",
        "was", "were", "does", "did", "will", "should",
    ];
    let words = words(text);
    let first = words.first().map_or("", String::as_str);
    is_english(text)
        && (ASKS.contains(&first)
            // „When did the war end“ se ptá, „when it ends, close it“ ne.
            || matches!(first, "when" | "do")
                && words
                    .get(1)
                    .is_some_and(|w| ["is", "are", "was", "were", "did", "does", "do", "will", "i", "we", "you"].contains(&w.as_str())))
}

/// Věta s českým časem a jestli kvůli němu má něco počkat.
pub struct Timed {
    pub text: String,
    pub waits: bool,
    /// Čas pokryl všechna slova.
    pub whole: bool,
}

const DAYS: [(&str, &str, &str); 7] = [
    ("monday", "v pondělí", "každé pondělí"),
    ("tuesday", "v úterý", "každé úterý"),
    ("wednesday", "ve středu", "každou středu"),
    ("thursday", "ve čtvrtek", "každý čtvrtek"),
    ("friday", "v pátek", "každý pátek"),
    ("saturday", "v sobotu", "každou sobotu"),
    ("sunday", "v neděli", "každou neděli"),
];
const MONTHS: [(&str, &str); 12] = [
    ("january", "ledna"),
    ("february", "února"),
    ("march", "března"),
    ("april", "dubna"),
    ("may", "května"),
    ("june", "června"),
    ("july", "července"),
    ("august", "srpna"),
    ("september", "září"),
    ("october", "října"),
    ("november", "listopadu"),
    ("december", "prosince"),
];
/// Dny po „do“ a jako přívlastek, v pořadí [`DAYS`].
const DAY_FORMS: [(&str, &str); 7] = [
    ("pondělí", "pondělní"),
    ("úterý", "úterní"),
    ("středy", "středeční"),
    ("čtvrtka", "čtvrteční"),
    ("pátku", "páteční"),
    ("soboty", "sobotní"),
    ("neděle", "nedělní"),
];
const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const ORDINALS: [&str; 31] = [
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
    "twenty-first",
    "twenty-second",
    "twenty-third",
    "twenty-fourth",
    "twenty-fifth",
    "twenty-sixth",
    "twenty-seventh",
    "twenty-eighth",
    "twenty-ninth",
    "thirtieth",
    "thirty-first",
];

/// Číslo a kolik slov zabralo: „25“, „twenty five“, „twenty-five“.
pub(crate) fn number(words: &[String]) -> Option<(u32, usize)> {
    let at = |i: usize| words.get(i).map_or("", String::as_str);
    let word = at(0);
    if let Ok(n) = word.parse() {
        return Some((n, 1));
    }
    if let Some(n) = ONES.iter().position(|o| *o == word) {
        return Some((n as u32, 1));
    }
    let (tens, rest) = word.split_once('-').unwrap_or((word, ""));
    let tens = (TENS.iter().position(|t| *t == tens)? as u32 + 2) * 10;
    let unit = |w: &str| {
        ONES[1..10]
            .iter()
            .position(|o| *o == w)
            .map(|n| n as u32 + 1)
    };
    Some(match (unit(rest), unit(at(1))) {
        (Some(unit), _) => (tens + unit, 1),
        (None, Some(unit)) if rest.is_empty() => (tens + unit, 2),
        _ => (tens, 1),
    })
}

/// Hodina a minuty z „19:00“ nebo „6:00 ráno“.
fn hour_of(said: &str) -> Option<(u32, u32)> {
    let (hour, rest) = said.split_once(':')?;
    Some((hour.parse().ok()?, rest.get(..2)?.parse().ok()?))
}

/// Opakování jedním slovem a česky; prázdné čtení času neumí.
const ADVERBS: [(&str, &str); 8] = [
    ("daily", "každý den"),
    ("weekly", "každý týden"),
    ("monthly", "každý měsíc"),
    ("yearly", "každý rok"),
    ("annually", "každý rok"),
    ("hourly", ""),
    ("nightly", ""),
    ("fortnightly", ""),
];

/// „Mondays“: den v množném čísle je opakování.
fn is_plural_day(word: &str) -> bool {
    word.strip_suffix('s')
        .is_some_and(|w| DAYS.iter().any(|(d, ..)| *d == w))
}

/// Opakování zůstalo ve slovech: „every other Monday“, „on weekends“, „call Petr weekly“.
fn says_repeat(plain: Vec<String>) -> bool {
    let read = Reader { plain };
    let period = |i: usize| {
        let word = read.at(i).trim_end_matches('s');
        DAYS.iter().any(|(day, ..)| *day == word)
            || [
                "day",
                "week",
                "month",
                "year",
                "hour",
                "minute",
                "weekend",
                "weekday",
                "morning",
                "afternoon",
                "evening",
                "night",
            ]
            .contains(&word)
    };
    (0..read.plain.len()).any(|i| {
        let word = read.at(i);
        let nth = match read.at(i + 1) {
            "other" | "last" => Some((0, 1)),
            _ => read.number(i + 1).or_else(|| read.ordinal(i + 1)),
        };
        ["every", "each"].contains(&word)
            && (period(i + 1) || nth.is_some_and(|(_, len)| period(i + 1 + len)))
            || is_plural_day(word)
            || word == "weekends"
            || ADVERBS.iter().any(|(a, _)| *a == word) && read.is_adverb(i)
    })
}

struct Reader {
    /// Slova malými písmeny a bez interpunkce.
    plain: Vec<String>,
}

impl Reader {
    fn at(&self, i: usize) -> &str {
        self.plain.get(i).map_or("", String::as_str)
    }

    fn number(&self, i: usize) -> Option<(u32, usize)> {
        number(self.plain.get(i..)?)
    }

    /// „Call Petr weekly“ a „a daily meeting“ se opakují, „the weekly report“ je jméno.
    fn is_adverb(&self, i: usize) -> bool {
        const AFTER: &[&str] = &[
            "at", "on", "to", "about", "in", "from", "until", "till", "by", "for", "please", "and",
            "starting", "before", "after", "today", "tonight", "tomorrow", "every",
        ];
        const ARTICLES: &[&str] = &[
            "the", "a", "an", "my", "our", "your", "his", "her", "their", "this", "that",
        ];
        const ITEMS: &[&str] = &[
            "meeting",
            "appointment",
            "event",
            "reminder",
            "alarm",
            "task",
            "call",
        ];
        let prev = i.checked_sub(1).map_or("", |i| self.at(i));
        let next = self.at(i + 1);
        match ARTICLES.contains(&prev) {
            true => ["a", "an"].contains(&prev) && ITEMS.contains(&next),
            false => {
                prev == "me"
                    || next.is_empty()
                    || AFTER.contains(&next)
                    || self.number(i + 1).is_some()
            }
        }
    }

    /// „Monday, Wednesday and Friday“ od slova `from`: české opakování a kde výčet končí.
    fn days_listed(&self, raw: &[&str], from: usize) -> Option<(String, usize)> {
        let day = |i: usize| {
            DAYS.iter()
                .find(|(d, ..)| *d == self.at(i).trim_end_matches('s'))
        };
        let (mut said, mut end) = (vec![day(from)?.2.to_string()], from + 1);
        loop {
            let joint = usize::from(self.at(end) == "and");
            let listed = joint == 1 || raw[end - 1].ends_with(',');
            let Some(next) = listed.then(|| day(end + joint)).flatten() else {
                break;
            };
            let bare = next.1.split_once(' ').map_or(next.1, |(_, day)| day);
            said.push(bare.into());
            end += joint + 1;
        }
        let last = said.pop().unwrap_or_default();
        let days = match said.is_empty() {
            true => last,
            false => format!("{} a {last}", said.join(", ")),
        };
        Some((days, end))
    }

    /// „24th“, „the 24th of“, „twenty fourth“
    fn ordinal(&self, i: usize) -> Option<(u32, usize)> {
        let word = self.at(i);
        let two = format!("{word}-{}", self.at(i + 1));
        let spoken = |w: &str| ORDINALS.iter().position(|o| *o == w).map(|n| n as u32 + 1);
        if let Some(n) = spoken(&two) {
            return Some((n, 2));
        }
        let written = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|end| word.strip_suffix(end)?.parse().ok());
        written.or_else(|| spoken(word)).map(|n| (n, 1))
    }

    fn month(&self, i: usize) -> Option<&'static str> {
        MONTHS
            .iter()
            .find(|(m, _)| *m == self.at(i))
            .map(|(_, czech)| *czech)
    }

    /// Hodina za „at“: česky a kolik slov zabrala.
    fn clock(&self, i: usize) -> Option<(String, usize)> {
        match self.at(i) {
            "noon" => return Some(("v poledne".into(), 1)),
            "midnight" => return Some(("o půlnoci".into(), 1)),
            _ => {}
        }
        let half = |hour: u32, minute: u32, len: usize| {
            let (pm, extra) = match (self.at(i + len), self.at(i + len + 1)) {
                ("am" | "a.m", _) => (Some(false), 1),
                ("pm" | "p.m", _) => (Some(true), 1),
                ("a", "m") => (Some(false), 2),
                ("p", "m") => (Some(true), 2),
                ("o'clock", _) => (None, 1),
                _ => (None, 0),
            };
            if hour > 24 || minute > 59 {
                return None;
            }
            // Bez „am“ a „pm“ si nejbližší takovou hodinu vybere české čtení času.
            let hour = match pm {
                Some(true) if hour < 12 => hour + 12,
                Some(false) if hour == 12 => 0,
                _ => hour,
            };
            let said = match pm {
                Some(false) => format!("v {hour}:{minute:02} ráno"),
                _ => format!("v {hour}:{minute:02}"),
            };
            Some((said, len + extra))
        };
        // „half past two“, „quarter to three“, „ten past six“
        let start = i + usize::from(self.at(i) == "a");
        let part = match self.at(start) {
            "half" => Some((30, 1)),
            "quarter" => Some((15, 1)),
            _ => self.number(start),
        };
        if let Some((minutes, len)) = part
            && let way @ ("past" | "to") = self.at(start + len)
            && let Some((hour @ 1..=12, n)) = self.number(start + len + 1)
        {
            let len = start - i + len + 1 + n;
            return match way {
                "past" => half(hour, minutes, len),
                _ => half(
                    if hour == 1 { 12 } else { hour - 1 },
                    60_u32.checked_sub(minutes)?,
                    len,
                ),
            };
        }
        // „7:30pm“ i „7pm“
        let word = self.at(i);
        let (digits, glued) = ["am", "pm"]
            .iter()
            .find_map(|end| word.strip_suffix(end).map(|d| (d, *end)))
            .unwrap_or((word, ""));
        if let Some((h, m)) = digits.split_once(':').or(digits.split_once('.'))
            && let (Ok(h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>())
            && h <= 24
        {
            let h = if glued == "pm" && h < 12 { h + 12 } else { h };
            return half(h, m, 1);
        }
        if let ("am" | "pm", Ok(h)) = (glued, digits.parse::<u32>()) {
            let h = if glued == "pm" && h < 12 { h + 12 } else { h };
            return half(h, 0, 1);
        }
        let (hour, len) = self.number(i)?;
        match self.number(i + len) {
            Some((minute @ 10..=59, n)) => half(hour, minute, len + n),
            _ => half(hour, 0, len),
        }
    }

    /// „from December 28 to 30“
    fn dates(&self, i: usize) -> Option<(String, usize)> {
        let day = |i| self.ordinal(i).or_else(|| self.number(i));
        let month = self.month(i + 1)?;
        let (first, len) = day(i + 2)?;
        let to = i + 2 + len;
        if !["to", "until"].contains(&self.at(to)) {
            return None;
        }
        let (last, n) = day(to + 1)?;
        Some((format!("od {first}. do {last}. {month}"), to + 1 + n - i))
    }

    /// „from nine to eleven“. Jen za dnem: „rate films from one to ten“ hodiny nejsou.
    fn hours(&self, i: usize) -> Option<(String, usize)> {
        let to = (i + 2..i + 5).find(|&j| ["to", "until", "till"].contains(&self.at(j)))?;
        // „Nine to eleven“ by celé četlo jako za devět minut jedenáct.
        let start = Reader {
            plain: self.plain.get(i + 1..to)?.to_vec(),
        };
        let (from, taken) = start.clock(0)?;
        let (till, n) = self.clock(to + 1)?;
        let mut from = from.strip_prefix("v ")?.to_string();
        let mut till = till.strip_prefix("v ")?.to_string();
        if let (Some((mut a, am)), Some((mut b, bm))) = (hour_of(&from), hour_of(&till)) {
            let marked = |w: &String| w.ends_with("am") || w.ends_with("pm") || w.ends_with(".m");
            let start_marked = start.plain.iter().any(|w| marked(w) || w == "m");
            let end = to + 1 + n;
            let evening = (self.at(end), self.at(end + 1)) == ("in", "the")
                && ["afternoon", "evening"].contains(&self.at(end + 2));
            let pm = (to + 1..end).any(|k| ["p", "p.m"].contains(&self.at(k)))
                || (to + 1..end).any(|k| self.at(k).ends_with("pm"));
            if evening && b < 12 {
                b += 12;
                till = format!("{b}:{bm:02}");
            }
            // „From 7 to 9 pm“: odpolední je i začátek, „10 to 2 pm“ začíná dopoledne.
            if (pm || evening) && !start_marked && a < 12 && (a % 12, am) < (b % 12, bm) {
                a += 12;
                from = format!("{a}:{am:02}");
            }
            // Delší rozsah by české čtení o dvanáct hodin zkrátilo.
            if (b * 60 + bm).saturating_sub(a * 60 + am) > 12 * 60 {
                return None;
            }
        }
        (taken == to - i - 1).then(|| (format!("od {from} do {till}"), to + 1 + n - i))
    }

    /// Doba za „in“: „half an hour“, „twenty minutes“, „an hour and a half“
    fn span(&self, i: usize) -> Option<(String, usize)> {
        let unit = |w: &str| {
            Some(match w.trim_end_matches('s') {
                "second" => "sekund",
                "minute" => "minut",
                "hour" => "hodin",
                "day" => "dní",
                "week" => "týdnů",
                "month" => "měsíců",
                _ => return None,
            })
        };
        let hour = |i: usize| (self.at(i) == "hour").then_some(());
        match (self.at(i), self.at(i + 1), self.at(i + 2)) {
            ("half", "an", _) => return hour(i + 2).map(|()| ("za půl hodiny".into(), 3)),
            ("a", "quarter", "of") => {
                return hour(i + 4).map(|()| ("za čtvrt hodiny".into(), 5));
            }
            ("three", "quarters", "of") => {
                return hour(i + 4).map(|()| ("za tři čtvrtě hodiny".into(), 5));
            }
            _ => {}
        }
        let (n, len) = match self.at(i) {
            "a" | "an" => (1, 1),
            "a-couple-of" => (2, 1),
            _ => self.number(i)?,
        };
        let name = unit(self.at(i + len))?;
        let end = i + len + 1;
        if name == "hodin"
            && (self.at(end), self.at(end + 1), self.at(end + 2)) == ("and", "a", "half")
        {
            return Some((format!("za {} minut", n * 60 + 30), len + 4));
        }
        Some((format!("za {n} {name}"), len + 1))
    }
}

/// Přepíše anglický čas ve větě na český, ostatních slov se nedotkne. `None`: žádný v ní není.
///
/// V české větě bez anglického povelu jen nezaměnitelné obraty: „že by 10 lístků“ hodina není.
pub fn time(text: &str) -> Option<Timed> {
    let free = !is_czech_sentence(text);
    read_time(text, free, free, true, true)
}

/// [`time`] pro pole anglického okna: čas v něm je anglicky, i když je název český. „Today's“
/// a „Monday's“ tam patří k názvu a zůstanou.
pub(crate) fn typed_time(text: &str) -> Option<String> {
    read_time(text, true, true, true, false).map(|timed| timed.text)
}

/// [`typed_time`], jen když čas pokryl všechna slova.
pub(crate) fn typed_phrase(text: &str) -> Option<String> {
    let timed = read_time(text, true, true, true, false)?;
    timed.whole.then_some(timed.text)
}

/// [`time`] pro větu, ve které za časem stojí i obsah: „until six“, „by Friday“ ani „twice a
/// week“ v něm nepřepisuje.
pub(crate) fn word_time(text: &str) -> Option<Timed> {
    let free = !is_czech_sentence(text);
    read_time(text, free, free, false, true)
}

/// Má se kvůli anglickým slovům počkat? Jen pro pojistky: „at ten“ platí i v české větě.
pub fn waits(text: &str) -> bool {
    read_time(text, true, !is_czech_sentence(text), true, true).is_some_and(|t| t.waits)
}

fn is_czech_sentence(text: &str) -> bool {
    is_czech(text) && !crate::mixed::starts_in_english(text)
}

/// Celý úsek je čas: česky. Umí i holý den („Friday at nine“), „for seven“ a „10 minute“.
pub(crate) fn when(words: &[&str]) -> Option<String> {
    let text = words.join(" ");
    let text = text.trim_end_matches([',', '.', '!', '?']);
    if let Some(timed) = read_time(text, true, true, true, true)
        && timed.whole
    {
        return Some(timed.text);
    }
    let read = Reader {
        plain: plain(&text.split_whitespace().collect::<Vec<_>>()),
    };
    let len = read.plain.len();
    if let Some(day) = DAYS.iter().position(|(d, ..)| *d == read.at(0)) {
        let day = DAYS[day].1.to_string();
        let rest: Vec<&str> = text.split_whitespace().skip(1).collect();
        return match rest.is_empty() {
            true => Some(day),
            false => Some(format!("{day} {}", when(&rest)?)),
        };
    }
    if read.at(0) == "for" {
        let (clock, taken) = read.clock(1)?;
        let clock = clock.strip_prefix("v ")?;
        let clock = clock.strip_suffix(":00").unwrap_or(clock);
        return (taken + 1 == len).then(|| format!("na {clock}"));
    }
    let (span, taken) = read.span(0)?;
    let span = span.strip_prefix("za ")?;
    (taken == len).then(|| format!("na {span}"))
}

/// Slova malými písmeny a bez interpunkce na krajích.
pub(crate) fn plain(raw: &[&str]) -> Vec<String> {
    raw.iter()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
                .replace('’', "'")
        })
        .collect()
}

/// `at`: smí „at“ stát kdekoli, ne jen hned za anglickým dnem. `by`: smí „by“ znamenat hodinu.
/// `phrase`: čte se celý čas, viz [`phrase_time`]. `owned`: přepisuje i „today's“ a „Monday's“.
fn read_time(text: &str, at: bool, by: bool, phrase: bool, owned: bool) -> Option<Timed> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let read = Reader { plain: plain(&raw) };
    let day = |i: usize| {
        DAYS.iter()
            .find(|(d, ..)| *d == read.at(i).trim_end_matches('s'))
    };
    let day_at = |i: usize| DAYS.iter().position(|(d, ..)| *d == read.at(i));
    // „Monday's“
    let day_at_owned = |i: usize| {
        let day = read.at(i).strip_suffix("'s")?;
        DAYS.iter().position(|(d, ..)| *d == day)
    };
    let part = |w: &str| {
        Some(match w {
            "morning" => "ráno",
            "afternoon" => "odpoledne",
            "evening" => "večer",
            "night" => "večer",
            _ => return None,
        })
    };
    let mut out: Vec<String> = Vec::new();
    let mut waits = false;
    let mut left = false;
    // Předchozí slovo patřilo k anglickému času: „tomorrow at nine“
    let mut after_time = false;
    let mut i = 0;
    while i < raw.len() {
        let (word, next) = (read.at(i), read.at(i + 1));
        // Česky, kolik slov to nahradí, a jestli to znamená počkat.
        let found: Option<(String, usize, bool)> = match word {
            "in" if next == "the" => part(read.at(i + 2)).map(|p| (p.into(), 3, true)),
            "in" if part(next).is_some() => part(next).map(|p| (p.into(), 2, true)),
            "in" => read.span(i + 1).map(|(t, n)| (t, n + 1, true)),
            "at" if !at && !after_time => None,
            "by" if !by => None,
            "by" if phrase
                && (next, read.at(i + 2), read.at(i + 3)) == ("the", "end", "of")
                && read.month(i + 4).is_some() =>
            {
                read.month(i + 4)
                    .map(|m| (format!("do konce {m}"), 5, true))
            }
            "by" if phrase && day_at(i + 1).is_some() => {
                day_at(i + 1).map(|d| (format!("do {}", DAY_FORMS[d].0), 2, true))
            }
            // Doba a konec nejsou odklad.
            "until" if at && phrase => read.clock(i + 1).map(|(t, n)| {
                let t = match t.as_str() {
                    "o půlnoci" => "půlnoci",
                    t => t.split_once(' ').map_or(t, |(_, hour)| hour),
                };
                (format!("do {t}"), n + 1, false)
            }),
            "for" if at && phrase => read.span(i + 1).and_then(|(t, n)| {
                let t = t.strip_prefix("za ")?;
                let one = match t {
                    "1 sekund" => "sekundu",
                    "1 minut" => "minutu",
                    "1 hodin" => "hodinu",
                    "1 dní" => "den",
                    "1 týdnů" => "týden",
                    "1 měsíců" => "měsíc",
                    t => t,
                };
                Some((format!("na {one}"), n + 1, false))
            }),
            // V české větě jsou tahle slova z obsahu: „send Monday's report“.
            "tomorrow's" if at && phrase && owned => Some(("zítřejší".into(), 1, false)),
            "today's" if at && phrase && owned => Some(("dnešní".into(), 1, false)),
            _ if at && phrase && owned && day_at_owned(i).is_some() => {
                day_at_owned(i).map(|d| (DAY_FORMS[d].1.into(), 1, false))
            }
            "once" | "twice" if at && phrase && (next, read.at(i + 2)) == ("a", "week") => {
                let times = if word == "once" { "jednou" } else { "dvakrát" };
                Some((format!("{times} týdně"), 3, false))
            }
            _ if at
                && phrase
                && read.number(i).is_some_and(|(_, n)| {
                    (read.at(i + n), read.at(i + n + 1), read.at(i + n + 2))
                        == ("times", "a", "week")
                }) =>
            {
                read.number(i).map(|(count, n)| {
                    let count = match count {
                        1 => "jednou".into(),
                        2 => "dvakrát".into(),
                        3 => "třikrát".into(),
                        4 => "čtyřikrát".into(),
                        5 => "pětkrát".into(),
                        6 => "šestkrát".into(),
                        7 => "sedmkrát".into(),
                        n => format!("{n}krát"),
                    };
                    (format!("{count} týdně"), n + 3, false)
                })
            }
            _ if at
                && phrase
                && read
                    .number(i)
                    .is_some_and(|(_, n)| read.at(i + n) == "o'clock") =>
            {
                read.clock(i).map(|(t, n)| (t, n, false))
            }
            "at" if next == "night" => Some(("večer".into(), 2, true)),
            "at" | "by" => read.clock(i + 1).map(|(t, n)| (t, n + 1, true)),
            "a" if phrase && (next, read.at(i + 2)) == ("week", "on") => {
                day(i + 3).map(|d| (format!("za týden {}", d.1), 4, true))
            }
            "from" if at && phrase => read
                .dates(i)
                .or_else(|| after_time.then(|| read.hours(i)).flatten())
                .map(|(t, n)| (t, n, true)),
            "tomorrow" => Some(("zítra".into(), 1, true)),
            "today" => Some(("dnes".into(), 1, false)),
            "tonight" => Some(("dnes večer".into(), 1, true)),
            "the" if (next, read.at(i + 2), read.at(i + 3)) == ("day", "after", "tomorrow") => {
                Some(("pozítří".into(), 4, true))
            }
            // „tomorrow morning“, „on Friday evening“
            _ if part(word).is_some()
                && i > 0
                && (["tomorrow", "this"].contains(&read.at(i - 1)) || day(i - 1).is_some()) =>
            {
                part(word).map(|p| (p.into(), 1, true))
            }
            "this" if part(next).is_some() => Some(("dnes".into(), 1, true)),
            "on" if is_plural_day(next) => read
                .days_listed(&raw, i + 1)
                .map(|(days, end)| (days, end - i, true)),
            "on" if day(i + 1).is_some() => day(i + 1).map(|d| (d.1.into(), 2, true)),
            "next" if at && phrase && next == "week" => Some(("příští týden".into(), 2, true)),
            "next" if day(i + 1).is_some() => day(i + 1).map(|d| {
                (
                    format!("příští {}", d.1.split_once(' ').unwrap().1),
                    2,
                    true,
                )
            }),
            "every" | "each" => match next {
                "day" => Some(("každý den".into(), 2, true)),
                "weekday" => Some(("každý všední den".into(), 2, true)),
                "week" => Some(("každý týden".into(), 2, true)),
                "month" => Some(("každý měsíc".into(), 2, true)),
                "year" => Some(("každý rok".into(), 2, true)),
                "hour" => Some(("každou hodinu".into(), 2, true)),
                // „Every other Monday“ obden není, takové opakování si vezme model.
                "other" => (read.at(i + 2) == "day").then(|| ("každý druhý den".into(), 3, true)),
                "morning" | "afternoon" | "evening" | "night" => {
                    part(next).map(|p| (format!("každý den {p}"), 2, true))
                }
                // „Every Monday and Wednesday“, „every Monday, Wednesday and Friday“
                _ => read
                    .days_listed(&raw, i + 1)
                    .map(|(days, end)| (days, end - i, true)),
            },
            // „Twice daily“ se česky neřekne jedním opakováním, to si vezme model.
            _ if at
                && phrase
                && !["once", "twice", "times"].contains(&read.at(i.wrapping_sub(1)))
                && ADVERBS
                    .iter()
                    .any(|(a, czech)| *a == word && !czech.is_empty())
                && read.is_adverb(i) =>
            {
                ADVERBS
                    .iter()
                    .find(|(a, _)| *a == word)
                    .map(|(_, czech)| ((*czech).into(), 1, true))
            }
            // „on December 24th“, „on the 24th of December“
            "on" => {
                let the = usize::from(next == "the");
                let from = i + 1 + the;
                if let (Some(month), Some((n, len))) = (
                    read.month(from),
                    read.ordinal(from + 1).or_else(|| read.number(from + 1)),
                ) {
                    Some((format!("{n}. {month}"), 2 + the + len, true))
                } else if let Some((n, len)) = read.ordinal(from) {
                    let of = usize::from(read.at(from + len) == "of");
                    read.month(from + len + of)
                        .map(|m| (format!("{n}. {m}"), 2 + the + len + of, true))
                } else {
                    None
                }
            }
            _ => None,
        };
        after_time = found.is_some();
        match found {
            Some((czech, taken, later)) => {
                out.push(czech);
                waits |= later;
                i += taken;
            }
            None => {
                left = true;
                out.push(raw[i].into());
                i += 1;
            }
        }
    }
    let text = out.join(" ");
    let whole = !left;
    (text != raw.join(" ")).then_some(Timed { text, waits, whole })
}

/// Anglická odpověď na výběr jako česká: „the second one“ → „druhou“.
pub fn choice(text: &str) -> Option<String> {
    let mut words = words(text);
    words.retain(|w| !["please", "luna", "luno", "the"].contains(&w.as_str()));
    // „Cancel the second one“: holé „cancel“ a „yes“ mají svůj význam.
    if words.len() > 1 && ["cancel", "delete", "remove", "yes"].contains(&words[0].as_str()) {
        words.remove(0);
    }
    // „The second one“ ano, v „number one“ je to samo číslo.
    if words.len() > 1 && words.last().is_some_and(|w| w == "one") && words != ["number", "one"] {
        words.pop();
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    Some(match words[..] {
        ["first"] => "první".into(),
        ["second"] => "druhou".into(),
        ["third"] => "třetí".into(),
        ["fourth"] => "čtvrtou".into(),
        ["fifth"] => "pátou".into(),
        ["last"] => "poslední".into(),
        ["both"] | ["both", "of", "them"] => "obě".into(),
        ["all"] | ["all", "of", "them"] => "všechny".into(),
        ["neither"] | ["none"] | ["none", "of", "them"] => "žádnou".into(),
        ["number", number] => {
            let n = number
                .parse()
                .ok()
                .or_else(|| ONES.iter().position(|o| *o == number))?;
            format!("číslo {n}")
        }
        _ => return None,
    })
}

/// Krátká odpověď na výběr bez anglických slov okolo: „The Gmail one.“ → „Gmail“, „At nine.“ →
/// „v 9:00“. `None`, když není co ubrat, nebo je to otázka či zápor.
pub fn short_answer(text: &str) -> Option<String> {
    const AROUND: &[&str] = &[
        "yes", "the", "that", "one", "please", "tab", "option", "reminder", "about",
    ];
    const NOT: &[&str] = &["no", "not", "don't", "dont"];
    if text.trim_end().ends_with('?') || words(text).iter().any(|w| NOT.contains(&w.as_str())) {
        return None;
    }
    // Čas napřed, ať z „at one“ zůstane hodina.
    let timed = time(text);
    let raw: Vec<&str> = timed
        .as_ref()
        .map_or(text, |t| &t.text)
        .split_whitespace()
        .collect();
    let said = plain(&raw);
    let kept: Vec<&str> = (0..raw.len())
        .filter(|&i| {
            // „Number one“ je číslo.
            !AROUND.contains(&said[i].as_str())
                || said[i] == "one" && i > 0 && said[i - 1] == "number"
        })
        .map(|i| raw[i])
        .collect();
    let short = kept.join(" ");
    (!short.is_empty() && short != text).then_some(short)
}

/// Zůstalo po převodu času opakování, které nikdo nepřečetl: „every other Monday“, „every two
/// weeks“, „every weekend“? „Every other day“ i „daily“ převod čte.
pub(crate) fn has_unread_repeat(text: &str) -> bool {
    let timed = time(text);
    let raw: Vec<&str> = timed
        .as_ref()
        .map_or(text, |t| &t.text)
        .split_whitespace()
        .collect();
    says_repeat(plain(&raw))
}

/// Uložené jméno, ve kterém opakování zůstalo slovy: „take pills daily“.
pub(crate) fn keeps_repeat(name: &str) -> bool {
    says_repeat(plain(&name.split_whitespace().collect::<Vec<_>>()))
}

/// Zbyly ve slovech hodiny: „from nine to eleven“, „between 9 and 11“, „9-11“, „until midnight“?
/// I rozsah, jehož konec si už vzal čas: „from nine to“.
pub(crate) fn has_hours(text: &str) -> bool {
    let digit = |w: &str| w.starts_with(|c: char| c.is_ascii_digit());
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        match word.split_once(['-', '–']) {
            Some((a, b)) if digit(a) && digit(b) => words.extend([a, "to", b]),
            _ => words.push(word),
        }
    }
    let read = Reader {
        plain: plain(&words),
    };
    // Hodina, která končí těsně před slovem `i`.
    let before = |i: usize| {
        (i.saturating_sub(3)..i).find_map(|from| {
            let start = Reader {
                plain: read.plain[from..i].to_vec(),
            };
            let (said, taken) = start.clock(0)?;
            (taken == i - from).then_some(said)
        })
    };
    (0..read.plain.len()).any(|i| {
        let after = read.clock(i + 1).map(|(said, _)| said);
        match read.at(i) {
            "until" | "till" => after.is_some(),
            joint @ ("to" | "and") => {
                (joint == "to" || read.plain[..i].iter().any(|w| w == "between"))
                    // „One to one“ rozsah není.
                    && before(i).is_some_and(|from| {
                        i + 1 == read.plain.len() || after.is_some_and(|till| till != from)
                    })
            }
            _ => false,
        }
    })
}

pub(crate) fn is_weekday(word: &str) -> bool {
    DAYS.iter().any(|(d, ..)| *d == word)
}

/// „5“, „24.“, „24th“, „fifth“
pub(crate) fn is_day_number(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit()) || ORDINALS.contains(&word)
}

pub(crate) fn is_month(word: &str) -> bool {
    MONTHS.iter().any(|(m, _)| *m == word)
}

/// Jen den nebo datum bez dalších slov: „For Monday“, „the 5th of May“.
pub(crate) fn is_date(text: &str) -> bool {
    const AROUND: &[&str] = &["for", "on", "next", "this", "the", "of"];
    let read = Reader {
        plain: plain(&text.split_whitespace().collect::<Vec<_>>()),
    };
    (0..read.plain.len()).all(|i| {
        let word = read.at(i);
        AROUND.contains(&word)
            || DAYS.iter().any(|(d, ..)| *d == word)
            || MONTHS.iter().any(|(m, _)| *m == word)
            || read.ordinal(i).is_some()
            || read.number(i).is_some()
    })
}

/// „Draw me a hippo with glasses“ → „a hippo with glasses“. Prázdné: ještě jednou totéž.
pub fn picture(text: &str) -> Option<String> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = raw.iter().map(|w| words(w).concat()).collect();
    let is = |i: usize, any: &[&str]| plain.get(i).is_some_and(|w| any.contains(&w.as_str()));
    const PICTURE: &[&str] = &[
        "picture",
        "image",
        "drawing",
        "illustration",
        "painting",
        "sketch",
        "photo",
        "poster",
        "wallpaper",
        "logo",
        "icon",
    ];
    let mut at = 0;
    while is(
        at,
        &[
            "luna", "please", "can", "could", "you", "now", "ok", "okay", "hey", "and",
        ],
    ) {
        at += 1;
    }
    let draws = is(at, &["draw", "paint", "sketch"]);
    let makes = is(at, &["generate", "create", "make"]);
    let wants = is(at, &["i"]) && is(at + 1, &["want", "need"])
        || is(at, &["i'd"]) && is(at + 1, &["like"])
        || is(at, &["i"]) && is(at + 1, &["would"]) && is(at + 2, &["like"]);
    if !draws && !makes && !wants {
        return None;
    }
    at += 1 + usize::from(wants) + usize::from(wants && is(at + 1, &["would"]));
    while is(at, &["me", "us", "please"]) {
        at += 1;
    }
    if is(at, &["it", "that", "another", "one"]) && is(raw.len() - 1, &["again", "another", "one"])
    {
        return Some(String::new());
    }
    // „A nice picture of…“: přívlastek k obrázku patří do zadání, tak zůstane.
    let named = (at..plain.len().min(at + 5)).find(|&i| is(i, PICTURE));
    // Graf a diagram kreslí Claude, ne model obrázků: „a flow chart“, „a diagram of …“.
    const FIGURE: &[&str] = &[
        "chart",
        "graph",
        "diagram",
        "flowchart",
        "schema",
        "schematic",
    ];
    if named.is_none() && (at..at + 4).any(|i| is(i, FIGURE)) {
        return None;
    }
    let of = named.filter(|&i| is(i + 1, &["of", "with", "showing"]));
    // „Make the picture smaller“ ani „I want the photo“ není nové kreslení.
    if !draws && of.is_none() {
        return None;
    }
    let from = match of {
        Some(i) if i <= at + 1 => i + 2,
        _ => at,
    };
    let what = raw[from.min(raw.len())..].join(" ");
    let what = what.trim_end_matches(['.', '!', '?']);
    let what = what.strip_suffix(" please").unwrap_or(what);
    (!what.is_empty()).then(|| what.trim_end_matches(',').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_told_apart() {
        for text in [
            "what time is it",
            "shut down the computer at ten",
            "Remind me tomorrow at nine to call the dentist.",
            "it's too loud",
            "draw me a hippo",
            "don't close Spotify",
            "Thank you very much!",
            "and what about tomorrow?",
        ] {
            assert!(is_english(text), "{text}");
        }
        for text in [
            "",
            "close Spotify",
            "next song",
            "stop",
            "skipni tenhle song",
            "pust mi the wall od pink floyd",
            "co znamena the last of us",
            "zapni can you feel the love tonight",
            "nastav timer na deset minut",
            "to do",
            "set",
            "Otevři The Witcher",
            "Spotify",
        ] {
            assert!(!is_english(text), "{text}");
        }
    }

    #[test]
    fn time_words_inside_a_reminder_stay() {
        for (said, kept) in [
            (
                "remind me on Friday that the shop is open until six",
                "until six",
            ),
            (
                "remind me tomorrow that I swim twice a week",
                "twice a week",
            ),
            (
                "remind me at five that the offer ends next week",
                "next week",
            ),
            ("remind me that the invoice is due by Friday", "by Friday"),
            (
                "remind me tomorrow that the parking is paid for two hours",
                "for two hours",
            ),
        ] {
            let czech = crate::mixed::to_czech(said).unwrap();
            assert!(czech.contains(kept), "{said}: {czech}");
        }
    }

    #[test]
    fn times_are_read() {
        for (text, expected) in [
            ("call mum tomorrow at nine", "call mum zítra v 9:00"),
            ("on Friday at half past two", "v pátek v 2:30"),
            ("at quarter to three pm", "v 14:45"),
            ("at seven thirty in the evening", "v 7:30 večer"),
            ("at 7:30 pm", "v 19:30"),
            ("at 7pm", "v 19:00"),
            ("at 6 am", "v 6:00 ráno"),
            (
                "in half an hour check the oven",
                "za půl hodiny check the oven",
            ),
            ("in an hour and a half", "za 90 minut"),
            ("in twenty five minutes", "za 25 minut"),
            ("in two weeks", "za 2 týdnů"),
            ("every Monday at eight", "každé pondělí v 8:00"),
            ("every weekday at noon", "každý všední den v poledne"),
            ("every morning", "každý den ráno"),
            ("next Friday", "příští pátek"),
            ("every month", "každý měsíc"),
            ("every other day at eight", "každý druhý den v 8:00"),
            ("on December 24th at six", "24. prosince v 6:00"),
            ("on the twenty fourth of December", "24. prosince"),
            ("tomorrow morning", "zítra ráno"),
            ("the day after tomorrow", "pozítří"),
            ("by Friday", "do pátku"),
            ("by the end of March", "do konce března"),
            ("until three", "do 3:00"),
            ("for an hour", "na hodinu"),
            ("for ten minutes", "na 10 minut"),
            ("three times a week", "třikrát týdně"),
            ("tomorrow's", "zítřejší"),
            ("Monday's", "pondělní"),
            ("seven o'clock", "v 7:00"),
            ("at 7 p.m.", "v 19:00"),
        ] {
            assert_eq!(time(text).map(|t| t.text).as_deref(), Some(expected));
        }
        for text in [
            "look at the picture",
            "in the kitchen",
            "may I",
            "on the table",
            "at home",
        ] {
            assert!(time(text).is_none(), "{text}");
        }
    }

    #[test]
    fn czech_sentence_keeps_its_words() {
        for text in [
            "připomeň mi zítra, že by 10 lístků stačilo",
            "že by ten lístek stačil",
            "řekni Petrovi at 5 minut počká",
            "zavři Spotify at ten",
            "připomeň mi send Monday's report",
            "připomeň mi send today's and tomorrow's report",
            "připomeň mi train three times a week",
            "připomeň mi call once a week",
            "připomeň mi fix the seven o'clock alarm",
            "připomeň mi zítra v devět send next week agenda",
            "přidej úkol review the plan next week",
        ] {
            assert!(time(text).is_none(), "{text}");
        }
        for (text, expected) in [
            (
                "připomeň mi call mum tomorrow at nine",
                "připomeň mi call mum zítra v 9:00",
            ),
            (
                "připomeň mi on Friday at ten",
                "připomeň mi v pátek v 10:00",
            ),
            (
                "připomeň mi tomorrow morning at six",
                "připomeň mi zítra ráno v 6:00",
            ),
            (
                "připomeň mi in five minutes čaj",
                "připomeň mi za 5 minut čaj",
            ),
            // Povel je anglický, české je jen jméno.
            (
                "remind me by 10 to call zubař",
                "remind me v 10:00 to call zubař",
            ),
        ] {
            assert_eq!(time(text).map(|t| t.text).as_deref(), Some(expected));
        }
    }

    #[test]
    fn mixed_delay_is_still_seen() {
        for text in [
            "zavři Spotify at ten",
            "vypni počítač in five minutes",
            "close it at 10",
            "close okno by ten",
        ] {
            assert!(waits(text), "{text}");
            assert!(is_risky(text), "{text}");
        }
        assert!(!waits("připomeň mi zítra, že by 10 lístků stačilo"));
        // Den u záznamu není odklad povelu.
        for text in [
            "zavři Spotify",
            "zavři okno, že by 10 lidí stačilo",
            "připomeň mi call mum tomorrow at nine",
            "přidej úkol koupit milk tomorrow",
            "zapiš schůzku on Friday at ten",
        ] {
            assert!(!is_risky(text), "{text}");
        }
    }

    #[test]
    fn guards_know_english() {
        for text in [
            "in five minutes shut down the computer",
            "shut down the computer at ten",
            "never restart the computer",
            "close Spotify at ten",
            "turn off the music and open Word",
            "close Spotify when the song ends",
            "please do not delete it",
        ] {
            assert!(is_risky(text), "{text}");
        }
        for text in [
            "shut down the computer",
            "set a timer for ten minutes",
            "remind me tomorrow at nine to call the dentist",
            "what is the weather in Prague",
            "close Spotify please",
            "remind me to buy milk and call mum",
        ] {
            assert!(!is_risky(text), "{text}");
        }
        assert!(is_refusal("don't close Spotify"));
        assert!(!is_refusal("don't close it but open Word"));
        // „Nezapomeň“ je prosba, ne zákaz.
        for text in [
            "Don't forget the milk",
            "don't forget to buy milk",
            "please don't forget that I am vegetarian",
            "never forget my birthday",
        ] {
            assert!(!is_refusal(text), "{text}");
        }
        assert!(is_question("when did the war end"));
        assert!(!is_question("when it ends close it"));
        assert!(!is_question("do Brna"));
    }

    #[test]
    fn english_guards_miss_nothing() {
        for text in [
            "shutdown the computer at ten",
            "shutdown the computer in five minutes",
            "don't shutdown the computer",
            "turn off the computer later",
            "lock the computer later",
            "mute before the meeting",
            "mute the sound, not the music",
            "don't refresh the page",
            "could you not close Spotify",
            "close Spotify? no",
            "close Spotify in a minute",
            "next song in a minute",
            "vypni počítač in five minutes",
            "zavři Spotify at ten",
            "zamkni počítač later",
            "zamkni počítač later please",
            "zamkni počítač later, Luno",
            "vypni počítač in a while",
            "zavři Spotify before the meeting",
            "cancel the alarm in five minutes",
            "delete the reminder later",
            // Posílání, psaní do cizího programu a Claude Code.
            "don't run Claude Code on it",
            "run Claude Code on it later",
            "fix the bug in the Luna project in Claude Code in an hour",
            "don't write to Claude to fix the tests",
            "write to Claude to fix the tests later",
            "don't send me the second screen",
            "send me the left monitor in five minutes",
            "don't search the web on my phone for a vánočka recipe",
            "open it in Claude Desktop later",
            "don't play Queen on my phone on Spotify",
            "don't set an alarm on my phone for seven every weekday",
        ] {
            assert!(is_risky(text), "{text}");
        }
        for text in [
            "can you close Spotify",
            "what are my tasks for tomorrow",
            "delete tomorrow's reminders",
            "move the meeting with Petr to Friday",
            "cancel the meeting on Friday",
            "close Spotify",
            "don't remember",
        ] {
            assert_eq!(is_risky(text), text == "don't remember", "{text}");
        }
        // Za českým hraním a hledáním je „before“ z názvu.
        for text in [
            "pusť Before You Go",
            "najdi písničku Before Sunrise",
            "zavři Spotify please",
        ] {
            assert!(!is_risky(text), "{text}");
        }
    }

    /// Výjimka z odkladu platí jen pro to, z čeho české povely opravdu založí rutinu.
    #[test]
    fn only_a_real_routine_is_not_a_delay() {
        for text in [
            "every month open Teams",
            "every year open Teams",
            "every hour open Teams",
            "every other day at eight open Teams",
        ] {
            assert!(is_risky(text), "{text}");
        }
        for text in [
            "every day at seven mute the sound",
            "every week open Teams",
            "every Monday at nine open Teams",
        ] {
            assert!(!is_risky(text), "{text}");
        }
    }

    #[test]
    fn every_english_verb_is_guarded() {
        for verb in crate::mixed::english_verbs() {
            assert!(VERBS.contains(&verb), "{verb}");
        }
        // Vzor začíná povelem, otázkou, nebo oznámením o sobě.
        #[rustfmt::skip]
        const OTHER: &[&str] = &[
            "what", "what's", "how", "am", "when", "i", "overdue", "whose", "louder", "quieter",
            "full", "next", "previous", "brightness", "system", "don't", "dont", "do", "end",
            "will", "good", "weekly", "new", "ask", "be", "talk", "my", "quiet", "that's", "right",
            // Výpisy a schůzka řečená jménem, jako „overdue“.
            "tasks", "recurring", "repeating", "meeting", "appointment",
            "why", "did", "are", "which", "look",
            "chart", "habit", "time", "enough", "shush", "nothing", "plan", "only",
        ];
        use crate::mixed::templates::{INNER, TEMPLATES};
        for (pattern, _) in TEMPLATES.iter().chain(INNER) {
            for first in pattern.split(' ').next().unwrap().split('|') {
                assert!(
                    OTHER.contains(&first) || VERBS.contains(&first),
                    "{pattern}"
                );
            }
        }
    }

    #[test]
    fn plain_description_is_told_from_czech() {
        // Bez anglické kontroly pravopisu ve Windows to poznat nejde.
        if !is_plain("red fox") {
            return;
        }
        assert!(is_plain("a cat sleeping on a pile of books, no people"));
        for czech in [
            "kolo",
            "drak nad Prahou",
            "robot",
            "liska v lese",
            "motor a led",
        ] {
            assert!(!is_plain(czech), "{czech}");
        }
    }

    #[test]
    fn pictures_are_recognized() {
        for (text, expected) in [
            ("draw me a hippo with glasses", Some("a hippo with glasses")),
            (
                "Luna, please paint a sunset over Prague.",
                Some("a sunset over Prague"),
            ),
            ("generate a picture of a red fox", Some("a red fox")),
            ("can you make an image of a castle please", Some("a castle")),
            ("I want a picture of a dragon", Some("a dragon")),
            ("draw it again", Some("")),
            ("make the picture smaller", None),
            ("make a note", None),
            ("I want a pizza", None),
            ("I would like a coffee", None),
            (
                "I would like a picture of a hippo in winter",
                Some("a hippo in winter"),
            ),
            ("create a new folder", None),
        ] {
            assert_eq!(picture(text).as_deref(), expected, "{text}");
        }
    }
}
