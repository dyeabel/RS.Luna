//! Pojistky před místním modelem.
//!
//! Malý model snadno přehlédne zápor, druhý úkol nebo odklad. Takové věty proto
//! pozná program a předá je Claudovi. Zbytečné předání stojí haléře, špatně
//! provedený povel vadí víc.

use crate::{
    clock::Now,
    english,
    matcher::normalize,
    tasks::Category,
    when,
    wording::{self, Kind, Verb},
};

/// Začátky slovesných tvarů, kterými se dávají povely (bez diakritiky, y → i).
const VERBS: &[&str] = &[
    "otevr", "otevi", "otvir", "spust", "spoust", "zapn", "zapin", "vipn", "vipin", "zavr",
    "zavir", "zesil", "zesl", "ztis", "ztlum", "stis", "uber", "prid", "pust", "poust", "zastav",
    "pozastav", "stopn", "prepn", "prepin", "presk", "nastav", "dej", "dav", "hod", "nahod",
    "napis", "zapis", "poznam", "zaznam", "posli", "posil", "najd", "hled", "rekn", "smaz", "maz",
    "zavol", "vol", "ber", "hraj", "hrej", "men", "zmen", "rus", "zrus", "delej", "udelej", "umlc",
    "restart", "vrat", "vrac", "odpocit", "spocit", "secti", "pridav", "upozorn", "pripom",
    "prehraj", "prehrav",
];

/// Slova, která mohou stát v žádosti o samotný časovač.
const TIMER_VERBS: &[&str] = &[
    "dej", "nastav", "spust", "zapn", "odpocit", "upozorn", "pripom", "rekn", "udelej", "hod",
    "zavol",
];

fn is_verb(token: &str) -> bool {
    // „hodina“, „hodně“, „volná“ a „hraje“ jen začínají stejně jako „hoď“, „volej“ a „hraj“.
    VERBS.iter().any(|v| token.starts_with(v))
        && !["hodin", "hodn", "voln", "hraje"]
            .iter()
            .any(|w| token.starts_with(w))
}

/// Slovesa povelů, která v běžné řeči nic nespustí a [`VERBS`] je nepotřebuje.
const COMMANDS: &[&str] = &[
    "ukonc",
    "zamkn",
    "minimaliz",
    "maximaliz",
    "schov",
    "ukaz",
    "vifot",
    "posun",
    "presun",
    "mrkn",
    "vihled",
    "umlc",
    "odtlum",
];

/// Začíná věta povelem? „Dobře, zavři ho“ ano, „ano, v pátek“ ne.
pub fn is_command(text: &str) -> bool {
    normalize(text)
        .iter()
        .take(4)
        .any(|w| is_verb(w) || COMMANDS.iter().any(|c| w.starts_with(c)))
}

/// Jediný krátký povel, po kterém už není co dodat.
pub fn is_plain_command(text: &str) -> bool {
    is_command(text)
        && !is_question(text)
        && !is_risky(text)
        && split(text).is_none()
        && normalize(text).len() <= 8
        && !normalize(text).iter().any(|w| w == "a")
}

fn is_negative(token: &str) -> bool {
    matches!(
        token,
        "ne" | "nechci" | "nechte" | "nech" | "nechme" | "nikdi" | "zadni" | "zadnou" | "zadne"
    ) || token.strip_prefix("ne").is_some_and(is_verb)
}

fn is_time_unit(token: &str) -> bool {
    [
        "vterin", "sekund", "second", "minut", "hodin", "hour", "chvil", "ctvrt", "pul",
        "pulhodin", "okamzik",
    ]
    .iter()
    .any(|u| token.starts_with(u))
}

/// Končí věta tím, kam až stránku posunout? „Sjeď až dolů“ ano, „až nahoru přijde Petr“
/// a „až po filmu“ jsou odklad.
fn is_page_end(rest: &[String]) -> bool {
    const PLACE: &[&str] = &[
        "uplne", "uplni", "dolu", "nahoru", "na", "konec", "spodek", "zacatek", "vrch", "stranki",
    ];
    rest.iter().all(|w| PLACE.contains(&w.as_str()))
        && rest
            .last()
            .is_some_and(|w| matches!(w.as_str(), "dolu" | "nahoru" | "stranki"))
}

/// Dá první povel ve větě něco udělat hned? U záznamu, hledání a budíku den nebo hodina
/// povel neodkládá, patří k obsahu.
pub fn acts_now(text: &str) -> bool {
    const DATED: &[&str] = &[
        "nastav", "upozorn", "pripom", "rekn", "dej", "odpocit", "prid", "poznam", "zaznam",
        "ukaz", "zobraz", "posun", "presun", "zmen", "zrus", "smaz",
    ];
    let words = normalize(text);
    let first = words.iter().find(|w| is_verb(w) || is_order(w));
    first.is_some_and(|w| !is_form_of(WRITING, w) && !DATED.iter().any(|d| w.starts_with(d)))
}

/// Má větu dostat rovnou Claude?
pub fn is_risky(text: &str) -> bool {
    let words = normalize(text);
    // „zesil a přepni na další“
    let joined = words.iter().enumerate().any(|(i, w)| {
        matches!(w.as_str(), "a" | "pak" | "potom" | "nasledne")
            && words[..i].iter().any(|w| is_verb(w))
            && words[i + 1..].iter().any(|w| is_verb(w))
    });
    joined || is_put_off(text)
}

/// Zápor, odklad nebo podmínka
fn is_put_off(text: &str) -> bool {
    if english::is_risky(text) {
        return true;
    }
    let words = normalize(text);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    // „to už je hodně, ne“ se jen ptá na souhlas.
    let tag = words.len() > 2 && words.last() == Some(&"ne") && !words.iter().any(|w| is_verb(w));
    let checked = &words[..words.len() - usize::from(tag)];
    // „nechci žádný časovač“, „neotvírej“
    if checked.iter().any(|w| is_negative(w)) {
        return true;
    }
    // „za hodinu ztiš zvuk“, „až to dohraje, vypni zvuk“, „za hodinu zamkni počítač“
    let is_told = |w: &str| is_verb(w) || is_order(w);
    let after_a_while = words
        .iter()
        .enumerate()
        .any(|(i, w)| *w == "za" && words[i + 1..].iter().take(4).any(|w| is_time_unit(w)));
    let delayed = after_a_while
        && words
            .iter()
            .any(|w| is_told(w) && !TIMER_VERBS.iter().any(|t| w.starts_with(t)));
    // Bez „prosím“ a „teď“ na konci, stejně jako v pravidlech posunu.
    let bare = crate::local::command_words(text);
    let conditional = bare.iter().enumerate().any(|(i, w)| match w.as_str() {
        "az" => !is_page_end(&bare[i + 1..]),
        w => matches!(w, "kdiz" | "jestli" | "pokud"),
    });
    delayed || (conditional && words.iter().any(|w| is_told(w)))
}

/// Celé tvary rozkazu, před kterými se věta dělí. Začátky slov jako [`VERBS`] by chytily
/// i „menší“ nebo „Rusko“. Tvary na -te pozná [`is_order`].
const ORDERS: &[&str] = &[
    "otevri",
    "spust",
    "zapni",
    "vipni",
    "zavri",
    "ukonci",
    "zesil",
    "zeslab",
    "ztis",
    "ztlum",
    "odtlum",
    "uber",
    "pridej",
    "stahni",
    "pust",
    "zastav",
    "pozastav",
    "vinuluj",
    "prehraj",
    "preskoc",
    "nastav",
    "restartuj",
    "odinstaluj",
    "prepni",
    "skoc",
    "jdi",
    "prejdi",
    "dej",
    "hod",
    "prichit",
    "posun",
    "presun",
    "minimalizuj",
    "zminimalizuj",
    "maximalizuj",
    "roztahni",
    "schovej",
    "skrij",
    "ukaz",
    "zobraz",
    "zamkni",
    "vifot",
    "udelej",
    "vrat",
    "zrus",
    "smaz",
    "prejmenuj",
    "odskrtni",
    "zaloz",
    "vitvor",
    "obnov",
    "precti",
    "sjed",
    "vijed",
    "skroluj",
    "klikni",
    "klepni",
    "rozklikni",
    "zaskrtni",
    "stiskni",
    "zmackni",
    "uloz",
    "kopiruj",
    "zkopiruj",
    "vloz",
    "vijmi",
    "oznac",
    "viber",
    "pretahni",
    "ocisluj",
    "zvis",
    "sniz",
    "zesvetli",
    "ztmav",
];

/// Rozkazy, za kterými je text nebo hledaný výraz. Co následuje, k nim patří až do konce věty.
const WRITING: &[&str] = &[
    "napis",
    "napsat",
    "vepis",
    "vloz",
    "zadej",
    "zapis",
    "poznamenej",
    "zaznamenej",
    "hledej",
    "najdi",
    "vihledej",
    "vigoogli",
    "vigoogluj",
    "vigugli",
    "pripomen",
    "zapamatuj",
    "nadiktuj",
    "preloz",
    "nakresli",
];

/// Je slovo z `list`, nebo jeho tvar na -te? „Otevři“ → „otevřete“, „ztlum“ → „ztlumte“.
pub fn is_form_of(list: &[&str], word: &str) -> bool {
    let has = |w: &str| list.contains(&w);
    has(word)
        || word.strip_suffix("te").is_some_and(has)
        || word
            .strip_suffix("ete")
            .is_some_and(|w| has(&format!("{w}i")))
}

pub fn is_order(word: &str) -> bool {
    is_form_of(ORDERS, word)
}

/// Začíná povel slovesem psaní nebo hledání?
pub fn is_writing(text: &str) -> bool {
    let words = crate::local::command_words(text);
    words.first().is_some_and(|w| is_form_of(WRITING, w))
}

fn closes(part: &str) -> bool {
    let words = crate::local::command_words(part);
    let verb = words.first();
    verb.is_some_and(|w| is_form_of(&["zavri", "ukonci", "vipni"], w))
}

/// „Zvuk do sluchátek“ a „jas na 40 procent“ jsou povely i bez slovesa.
fn is_verbless(part: &str) -> bool {
    let words = crate::local::command_words(part);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    matches!(words[..], ["zvuk", "do", ..] | ["jas", "na", ..])
}

/// Totéž za jiným povelem. „Jas na fotkách“ a „zvuk do prezentace“ patří spíš k názvu úkolu.
fn is_verbless_next(rest: &str) -> bool {
    let words = crate::local::command_words(rest);
    match &words[..] {
        [jas, na, percent @ ..] if jas == "jas" && na == "na" => {
            percent.first().is_some_and(|w| w == "sto") || crate::when::number(percent).is_some()
        }
        [zvuk, to, name, ..] if zvuk == "zvuk" && to == "do" => {
            crate::windows_settings::form(name).is_some()
        }
        _ => false,
    }
}

/// Je slovo, jak zaznělo, rozkaz? Na rozdíl od [`is_order`] i takový, který Luna neumí
/// („vyluxuj“), a ne podstatné jméno, které tak vypadá jen bez háčků a čárek („výběr“).
// jen česky: slova k rozpoznání
fn is_imperative(said: &str) -> bool {
    const NOUNS: &[&str] = &["výběr", "nápis", "zápis", "hod", "posun", "přesun"];
    let lower = said.to_lowercase();
    let lower = lower.trim_matches(|c: char| !c.is_alphanumeric());
    let word = normalize(said).concat();
    // „Můj“ a „hnůj“ rozkaz nejsou.
    if NOUNS.contains(&lower) || lower.ends_with("ůj") || word == "napsat" {
        return false;
    }
    let ends = |end: &str| word.strip_suffix("te").unwrap_or(&word).ends_with(end);
    is_order(&word)
        || is_form_of(WRITING, &word)
        || is_form_of(&["posli", "rekni"], &word)
        || ends("uj") && !["muj", "tvuj", "svuj"].contains(&word.as_str())
        || ends("ej") && is_verb(&word)
}

/// Začíná část rozkazem? Před ním smí být jen vata: „ještě ztlum“, „prosím tě zavři“.
fn starts_with_order<'a>(mut words: impl Iterator<Item = &'a str>) -> bool {
    const FILLERS: &[&str] = &[
        "mi", "prosim", "te", "jeste", "taky", "take", "rovnou", "hned", "ted",
    ];
    words
        .find(|w| !FILLERS.contains(&normalize(w).concat().as_str()))
        .is_some_and(is_imperative)
}

/// Část věty, která něco zakládá, mění nebo ruší. Všechno za slovesem si bere jako název,
/// dokud nezazní další rozkaz.
struct Item {
    /// Připomínka: „připomeň mi v osm, vypni troubu“. Za čárkou je teprve její text.
    reminds: bool,
    /// Název sám začal rozkazem, další rozkaz tedy patří k němu: „úkol vypni troubu a zavři okna“.
    has_order: bool,
    /// Věc se zakládá a zatím zazněl jen druh, název teprve přijde.
    unnamed: bool,
}

fn item(part: &str) -> Option<Item> {
    const VERBS: &[&str] = &["pridat", "naplanuj", "odloz"];
    let reminding = |w: &str| {
        ["pripomen", "upozorn", "vzbud", "probud"]
            .iter()
            .any(|s| w.starts_with(s))
    };
    let measuring = |w: &str| is_form_of(&["zacni", "mer"], w);
    let words = crate::local::command_words(part);
    // „Zítra v osm mi připomeň…“ má před slovesem čas.
    let at = match wording::verb_of(&words) {
        Some(_) => 0,
        None => words.iter().position(|w| {
            is_verb(w)
                || is_order(w)
                || is_form_of(WRITING, w)
                || is_form_of(VERBS, w)
                || reminding(w)
                || measuring(w)
        })?,
    };
    let (verb, rest) = words[at..].split_first()?;
    let has = |word: &str| rest.iter().any(|w| w == word);
    let is_kind = |w: &String| wording::kind_of(w).is_some() || w.starts_with("kalendar");
    let reminds = reminding(verb) || is_form_of(&["dej"], verb) && has("vedet");
    let is_item = if reminds {
        when::find(part, Now::local(), false).0 != when::Found::Nothing
    } else if measuring(verb) {
        has("merit") || has("cas")
    } else if is_form_of(
        &["napis", "vepis", "zapis", "poznamenej", "zaznamenej"],
        verb,
    ) {
        // Dál ve větě je druh věci součást textu: „zapiš si, že mám schůzku“.
        let small = |w: &&String| {
            matches!(
                w.as_str(),
                "si" | "do" | "na" | "k" | "novou" | "novi" | "nove"
            )
        };
        rest.iter().find(|w| !small(w)).is_some_and(is_kind)
    } else {
        let verb = wording::verb_of(&words[at..]);
        (matches!(verb, Some(Verb::Add | Verb::Remove)) || is_form_of(VERBS, &words[at]))
            && rest.iter().any(is_kind)
    };
    let adds = wording::verb_of(&words[at..]) == Some(Verb::Add)
        || is_form_of(WRITING, verb)
        || is_form_of(&["pridat", "naplanuj"], verb);
    // „Pracovní úkol“ název nemá, v „úkol nákup“ je kategorie názvem.
    let before_kind = |w: &String| rest.iter().take_while(|r| !is_kind(r)).any(|r| r == w);
    // Ani den, hodina a priorita název nejsou.
    let says_no_name = |w: &String| {
        is_kind(w)
            || wording::is_small(w)
            || wording::is_repeating(w)
            || ["si", "do", "k", "mezi", "novou", "novi", "nove"].contains(&w.as_str())
            || w.starts_with("priorit")
            || crate::reminders::day_named(w).is_some()
            || crate::tasks::is_property(w, Now::local())
            || Category::named(w).is_some() && before_kind(w)
    };
    // Budík, časovač a událost (i „do kalendáře“) název nepotřebují.
    let needs_name = || {
        let kind = rest.iter().find_map(|w| wording::kind_of(w));
        kind.is_some_and(|(k, _)| !matches!(k, Kind::Alarm | Kind::Timer | Kind::Event))
    };
    // Datum a hodina o více slovech se přečtou jen vcelku.
    let unnamed = || {
        let left = when::details(&rest.join(" "), Now::local(), false).rest;
        left.iter().all(says_no_name)
    };
    is_item.then(|| Item {
        reminds,
        unnamed: adds && !reminds && needs_name() && unnamed(),
        has_order: part
            .split_whitespace()
            .skip_while(|w| normalize(w).concat() != *verb)
            .skip(1)
            .any(is_imperative),
    })
}

/// Jsou to opravdu samostatné povely, a ne název s „a“? Každá další část začíná rozkazem,
/// „zavolat Petrovi“ patří k úkolu před ní.
pub fn is_chain(parts: &[String]) -> bool {
    let is_told =
        |part: &String| starts_with_order(part.split_whitespace()) || is_verbless_next(part);
    parts.len() > 1 && parts[1..].iter().all(is_told)
}

/// „Zesil a přepni na další“ rozdělí na jednotlivé povely, může jich být i víc, než kolik
/// jich Luna naráz udělá. Když si jistý není, vrátí `None`.
pub fn split(text: &str) -> Option<Vec<String>> {
    let mut words: Vec<String> = text.split_whitespace().map(Into::into).collect();
    let plain = |w: &String| match w.to_lowercase().contains("viber") {
        // Aplikace Viber by se po převodu pletla s rozkazem „vyber“.
        true => String::new(),
        false => normalize(w).concat(),
    };
    let plain: Vec<String> = words.iter().map(plain).collect();
    if plain.iter().any(|w| is_negative(w)) {
        return None;
    }
    let is = |at: usize, what: fn(&str) -> bool| plain.get(at).is_some_and(|w| what(w));
    let is_then = |w: &str| matches!(w, "pak" | "potom" | "nasledne" | "then");
    let mut parts = Vec::new();
    let (mut start, mut at) = (0, 1);
    while at < words.len() {
        let joint = is(at, |w| {
            matches!(w, "a" | "pak" | "potom" | "nasledne" | "and")
        });
        if !joint && !words[at - 1].ends_with(',') {
            at += 1;
            continue;
        }
        let then = joint && is(at + 1, is_then);
        let next = at + usize::from(joint) + usize::from(then);
        let pronoun =
            joint && is(next, |w| matches!(w, "ho" | "ji" | "to")) && is(next + 1, is_order);
        let order = pronoun
            || is(next, is_order)
            || words
                .get(next..)
                .is_some_and(|w| is_verbless_next(&w.join(" ")));
        let before = &plain[start..at];
        let part = words[start..at].join(" ");
        let item = item(&part);
        let begins = match &item {
            Some(item) => {
                let told = words.get(next + usize::from(pronoun)..).unwrap_or_default();
                (joint || !item.reminds && !item.unnamed)
                    && !item.has_order
                    && starts_with_order(told.iter().map(String::as_str))
            }
            None if before.iter().any(|w| is_verb(w)) => {
                order || (joint && (then || is(next, is_verb)))
            }
            // „Odškrtni koupit chleba a zavolat Petrovi“ je jeden úkol.
            None => order && (before.iter().any(|w| is_order(w)) || is_verbless(&part)),
        };
        // „Zavři Word a ulož to“ říká, co s neuloženou prací.
        let saves = is(next + usize::from(pronoun), |w| is_form_of(&["uloz"], w)) && closes(&part);
        if !begins || saves {
            at += 1;
            continue;
        }
        if item.is_none() && is_writing(&part) {
            break;
        }
        parts.push(part);
        if pronoun {
            // „Pak ho dej doleva“ → „dej ho doleva“, pravidla čekají sloveso na začátku.
            words.swap(next, next + 1);
            if let Some(verb) = words[next].strip_suffix(',') {
                words[next] = verb.into();
                words[next + 1].push(',');
            }
        }
        (start, at) = (next, next + 1);
    }
    if parts.is_empty() {
        return None;
    }
    parts.push(words.get(start..)?.join(" "));
    for part in &mut parts {
        part.truncate(part.trim_end_matches(',').len());
    }
    // Odklad nebo podmínka v kterékoli části už je na Clauda.
    let is_unclear = |p: &String| match item(p) {
        // „Koupit mléko a zavolat mámě“ je název, ne dva povely.
        Some(_) => is_put_off(p),
        None => is_risky(p),
    };
    (!parts.iter().any(|p| p.is_empty() || is_unclear(p))).then_some(parts)
}

/// „Ne, zavři poslední dvě záložky“ → „zavři poslední dvě záložky“. Odmítá se to předchozí,
/// za čárkou je nový povel.
pub fn after_no(text: &str) -> Option<&str> {
    let (no, rest) = text.trim_start().split_once(',')?;
    let rest = rest.trim();
    (normalize(no) == ["ne"] && is_command(rest) && !is_negative(normalize(rest).first()?))
        .then_some(rest)
}

/// Prostý zákaz „nevypínej to“: stačí nic neudělat.
pub fn is_refusal(text: &str) -> bool {
    if english::is_refusal(text) {
        return true;
    }
    let words = normalize(text);
    let forbidden = |w: &String| w.strip_prefix("ne").is_some_and(is_verb);
    words.len() <= 4
        && words.iter().any(forbidden)
        && !is_question(text)
        && !words.iter().any(|w| is_verb(w) && !forbidden(w))
}

pub fn is_question(text: &str) -> bool {
    text.trim_end().ends_with('?')
        || english::is_question(text)
        || normalize(text).iter().take(3).any(|w| {
            [
                "co", "kdo", "kde", "kdi", "kam", "jak", "proc", "kolik", "ktery", "kteri",
                "ktera", "ktere", "cim", "ceho", "komu", "koho", "odkud", "jaky", "jaki", "jaka",
                "jake", "kterem", "kterou", "ktereho", "jakem", "jakou", "jakeho",
            ]
            .contains(&w.as_str())
        })
}

/// „Zeptej se Clauda na…“ vrátí otázku. Prázdná znamená tu předchozí.
pub fn for_claude(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = words.iter().map(|w| normalize(w).concat()).collect();
    let name = plain.iter().take(5).position(|w| {
        ["claud", "klaud", "klod", "cloud", "kloud"]
            .iter()
            .any(|n| w.starts_with(n))
    })?;
    let asked = plain[..name]
        .iter()
        .any(|w| ["zeptej", "zeptat", "at", "nech", "pouzij", "poptej"].contains(&w.as_str()));
    // „Ask Claude“ jen na začátku po oslovení, „why did you ask Claude“ prosba není.
    const POLITE: &[&str] = &[
        // Po [`normalize`] je z „y“ „i“: „hey“, „you“.
        "please", "luna", "luno", "hei", "ok", "okay", "can", "could", "would", "iou",
    ];
    let start = plain.iter().position(|w| !POLITE.contains(&w.as_str()))?;
    let english = start + 1 == name && plain[start] == "ask";
    (asked || english).then(|| words[name + 1..].join(" "))
}

/// Směr hlasitosti, když je z věty jasný. Model si ho občas splete.
/// `Some(true)` znamená zesílit.
pub fn louder(text: &str) -> Option<bool> {
    let words = normalize(text);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    // „je to potichu“ je stížnost a chce opak, „dej to potichu“ je povel.
    let complaint = words
        .iter()
        .any(|w| matches!(w.as_str(), "je" | "moc" | "hraje"));
    let up = has(&["zesil", "prid", "hlasiteji"]) || (complaint && has(&["potichu", "tich"]));
    let down = has(&["uber", "zesl", "ztis", "stis", "tiseji", "potiseji"])
        || (complaint && has(&["nahlas", "hlasite"]) && !has(&["prid", "hlasiteji"]));
    (up != down).then_some(up)
}

/// Chce uživatel něco zavřít nebo odstranit? Model si to občas splete s otevřením.
pub fn is_closing(text: &str) -> bool {
    normalize(text).iter().any(|w| {
        [
            "ukonc", "zavr", "zavir", "vipn", "vipin", "zastav", "odinstal", "odstran", "smaz",
            "maz", "zabij", "sesti", "zrus", "shod", "zhas",
        ]
        .iter()
        .any(|v| w.starts_with(v))
    })
}

/// Chce uživatel text zpracovat, ne jen přečíst? „Shrň mi poznámky“ je na Clauda.
pub fn is_rework(text: &str) -> bool {
    normalize(text).iter().any(|w| {
        [
            "shrn", "preloz", "prelozi", "porovn", "naplanu", "prepis", "vilepsi", "uprav",
        ]
        .iter()
        .any(|p| w.starts_with(p))
    })
}

/// Začíná některé slovo věty jedním z `starts`, i s předponou? „Vygoogluj“ má v sobě „goog“.
pub fn has(text: &str, starts: &[&str]) -> bool {
    normalize(text).iter().any(|w| {
        let bare = w.strip_prefix("vi").unwrap_or(w);
        starts
            .iter()
            .any(|s| w.starts_with(s) || bare.starts_with(s))
    })
}

/// Tvrdí odpověď, že Luna něco neumí? Místní model nezná všechny jeho nástroje, takže
/// se mu to nevěří a větu dostane Claude, který je má.
pub fn denies_ability(answer: &str) -> bool {
    let said = format!(" {} ", normalize(answer).join(" "));
    [
        " neumim",
        " nedokazu",
        " nemohu",
        " nemuzu",
        " nejsem schop",
        " nejsem navrz",
        " nejsem vibav",
        " nemam schopnost",
        " nemam moznost",
        " nemam pristup",
        " nemam funkci",
        " nemam nastroj",
        " muzu pouze",
        " mohu pouze",
        " umim jen ",
        " umim pouze",
        " muzu jen ",
        " jsem jen ",
        " jsem pouze ",
    ]
    .iter()
    .any(|p| said.contains(p))
}

/// „Ahoj, jak se máš“, „nudím se“
pub fn is_small_talk(text: &str) -> bool {
    let words = normalize(text);
    words.len() <= 8
        && !is_command(text)
        && words.iter().any(|w| {
            [
                "ahoj", "nazdar", "cau", "zdravim", "nudim", "povidej", "novinki",
            ]
            .contains(&w.as_str())
        })
        || [
            "jak se mas",
            "co je noveho",
            "dobri den",
            "dobri vecer",
            "jsem zpatki",
            "uz jsem tu",
        ]
        .iter()
        .any(|p| words.join(" ").contains(p))
}

/// Počasí jinde než doma nebo jindy než dnes a zítra: „o víkendu na Šumavě“.
pub fn elsewhere(text: &str) -> bool {
    const DAYS: [&str; 11] = [
        "vikend", "tiden", "tidn", "pozitri", "pondel", "uter", "stred", "ctvrt", "patek", "sobot",
        "nedel",
    ];
    let words = normalize(text);
    words.iter().any(|w| DAYS.iter().any(|d| w.starts_with(d)))
        || words.windows(2).any(|p| {
            ["v", "ve", "na"].contains(&p[0].as_str())
                && ![
                    "sebe", "zitra", "zitrek", "dnes", "dnesek", "noci", "sobe", "to", "co", "me",
                ]
                .contains(&p[1].as_str())
        })
}

/// „Uvolni mi místo“, „co zabírá místo“: samotné číslo o disku nepomůže.
pub fn is_cleanup(text: &str) -> bool {
    normalize(text).iter().any(|w| {
        ["uvoln", "vicist", "uklid", "smaz", "zabir"]
            .iter()
            .any(|p| w.starts_with(p))
    })
}

/// Převod měn potřebuje dnešní kurz. „Tisíc korun děleno třemi“ ne.
pub fn is_currency(text: &str) -> bool {
    normalize(text).iter().any(|w| {
        ["eur", "dolar", "libr", "zlot", "kurz", "bitcoin", "frank"]
            .iter()
            .any(|p| w.starts_with(p))
    })
}

/// Mluví věta o odebrání programu?
pub fn is_uninstall(text: &str) -> bool {
    normalize(text).iter().any(|w| {
        [
            "odinstal", "odstran", "odeber", "sundej", "smaz", "zbav", "viho",
        ]
        .iter()
        .any(|p| w.starts_with(p))
    })
}

/// Text poznámky z věty, která o ni výslovně žádá: „zapiš si, že…“.
pub fn note(text: &str) -> Option<String> {
    let mut words = text.split_whitespace().peekable();
    let plain = |w: &str| normalize(w).concat();
    let skip = ["luno", "luna", "prosim", "te", "hej"];
    while words
        .peek()
        .is_some_and(|w| skip.contains(&plain(w).as_str()))
    {
        words.next();
    }
    let verb = plain(words.next()?);
    if !["poznamenej", "zapis", "poznac", "napis"].contains(&verb.as_str()) {
        return None;
    }
    while words
        .peek()
        .is_some_and(|w| ["si", "ze", "mi", "prosim"].contains(&plain(w).as_str()))
    {
        words.next();
    }
    let rest = words.collect::<Vec<_>>().join(" ");
    (!rest.is_empty()).then_some(rest)
}

/// „Kolik bude za hodinu?“, „za jak dlouho…“
pub fn asks_how_much(text: &str) -> bool {
    let asks = ["kolik", "kdy", "jak", "kolikateho"].map(|w| normalize(w).concat());
    normalize(text).iter().any(|w| asks.contains(w))
}

/// Mluví věta o době („za deset minut“), a ne o hodině na ciferníku („v osm“)?
pub fn is_duration(text: &str) -> bool {
    let words = normalize(text);
    let clock = words.windows(2).any(|w| {
        matches!(w[0].as_str(), "v" | "ve") && w[1].starts_with(|c: char| c.is_ascii_digit())
    });
    !clock && words.iter().any(|w| is_time_unit(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denied_abilities_are_noticed() {
        for answer in [
            "Nemám schopnost přímo ovládat webový prohlížeč ani navigovat na konkrétní stránky.",
            "Můžu pouze vykonávat omezené akce v aplikacích.",
            "To bohužel neumím.",
            "Nemohu se podívat na vaši obrazovku.",
        ] {
            assert!(denies_ability(answer), "{answer}");
        }
        for answer in [
            "Rádo se stalo.",
            "Led je lehčí než voda, proto plave.",
            "Umím ovládat prohlížeč i okna.",
        ] {
            assert!(!denies_ability(answer), "{answer}");
        }
    }

    #[test]
    fn notes_and_uninstalling_must_be_asked_for() {
        assert_eq!(
            note("Luno, zapiš si, že auto má servis v pátek.").unwrap(),
            "auto má servis v pátek."
        );
        assert_eq!(note("zapiš si"), None);
        assert_eq!(note("v pátek mám zubaře"), None);
        assert!(is_uninstall("sundej mi ten Skype"));
        assert!(!is_uninstall("ukonči Steam"));
    }

    #[test]
    fn volume_direction_is_checked() {
        for (text, up) in [
            ("je to moc potichu", Some(true)),
            ("je to moc nahlas", Some(false)),
            ("uber trochu na hlasitosti", Some(false)),
            ("přidej na hlasitosti", Some(true)),
            ("je to moc nahlas uber", Some(false)),
            ("je to potichu přidej", Some(true)),
            ("dej to víc nahlas", None),
            ("bolí mě uši", None),
        ] {
            assert_eq!(louder(text), up, "{text}");
        }
    }

    #[test]
    fn closing_is_not_opening() {
        for text in [
            "ukonči steam",
            "zavři word",
            "Vypni Spotify",
            "odinstaluj hru",
        ] {
            assert!(is_closing(text), "{text}");
        }
        assert!(!is_closing("otevři steam"));
    }

    #[test]
    fn two_commands_are_split() {
        let parts = |a: &str, b: &str| Some(vec![a.to_string(), b.to_string()]);
        assert_eq!(
            split("Otevři Word a pak ztlum zvuk"),
            parts("Otevři Word", "ztlum zvuk")
        );
        assert_eq!(
            split("zesil a přepni na další"),
            parts("zesil", "přepni na další")
        );
        for text in [
            "kup mléko a chleba",
            "zesil a za hodinu to vypni",
            "nezesiluj a otevři word",
            "udělej poznámku koupit mléko a chleba",
        ] {
            assert_eq!(split(text), None, "{text}");
        }
    }

    #[test]
    fn more_commands_are_split() {
        for (text, wanted) in [
            (
                "Otevři Word, dej ho doleva a ztlum hudbu",
                &["Otevři Word", "dej ho doleva", "ztlum hudbu"][..],
            ),
            (
                "zesil a přepni a otevři word",
                &["zesil", "přepni", "otevři word"],
            ),
            // Zájmeno před rozkazem se dá za něj, pravidla začínají slovesem.
            (
                "otevři Word, pak ho dej doleva, potom ztiš zvuk",
                &["otevři Word", "dej ho doleva", "ztiš zvuk"],
            ),
            (
                "otevři Word, a pak ho dej doleva a následně ztiš zvuk.",
                &["otevři Word", "dej ho doleva", "ztiš zvuk."],
            ),
            (
                "otevři Word, udělej snímek obrazovky a ztlum hudbu",
                &["otevři Word", "udělej snímek obrazovky", "ztlum hudbu"],
            ),
            (
                "maximalizuj okno a ztlum zvuk",
                &["maximalizuj okno", "ztlum zvuk"],
            ),
            ("ztlum zvuk a očísluj to", &["ztlum zvuk", "očísluj to"]),
            (
                "přejmenuj fakturu na x a ztlum zvuk",
                &["přejmenuj fakturu na x", "ztlum zvuk"],
            ),
            (
                "ztlum zvuk a přejmenuj fakturu na x",
                &["ztlum zvuk", "přejmenuj fakturu na x"],
            ),
            ("ztlum zvuk, očísluj to", &["ztlum zvuk", "očísluj to"]),
            (
                "obnov stránku a ztlum zvuk",
                &["obnov stránku", "ztlum zvuk"],
            ),
            (
                "Přepni na Chrome a obnov stránku",
                &["Přepni na Chrome", "obnov stránku"],
            ),
            (
                "Přepni na Chrome a přečti stránku",
                &["Přepni na Chrome", "přečti stránku"],
            ),
            (
                "odškrtni účetní a ztlum zvuk",
                &["odškrtni účetní", "ztlum zvuk"],
            ),
            (
                "otevři Chrome a roztáhni ho",
                &["otevři Chrome", "roztáhni ho"],
            ),
            (
                "Klikni na Další a ztlum zvuk",
                &["Klikni na Další", "ztlum zvuk"],
            ),
            ("ztlum zvuk a sjeď dolů", &["ztlum zvuk", "sjeď dolů"]),
            // „Až na konec“ říká kam, ne kdy.
            (
                "sjeď až na konec stránky a ztlum zvuk",
                &["sjeď až na konec stránky", "ztlum zvuk"],
            ),
            (
                "jdi až úplně nahoru, ztlum zvuk",
                &["jdi až úplně nahoru", "ztlum zvuk"],
            ),
            (
                "sjeď až úplně na konec stránky a ztlum zvuk",
                &["sjeď až úplně na konec stránky", "ztlum zvuk"],
            ),
            (
                "sjeď až dolů prosím a ztlum zvuk",
                &["sjeď až dolů prosím", "ztlum zvuk"],
            ),
            (
                "Otevřete Word, klikněte na Další a přečtěte stránku",
                &["Otevřete Word", "klikněte na Další", "přečtěte stránku"],
            ),
            // Název úkolu se nerozdělí, ani když není ve větě první.
            (
                "ztlum zvuk, odškrtni koupit chleba a zavolat Petrovi",
                &["ztlum zvuk", "odškrtni koupit chleba a zavolat Petrovi"],
            ),
        ] {
            let parts = split(text).unwrap_or_default();
            assert_eq!(parts, wanted, "{text}");
        }
        for text in [
            "nezesiluj, otevři word a ztiš zvuk",
            "zesil, otevři word a za hodinu to vypni",
            "za hodinu zamkni počítač a ztlum zvuk",
            "za hodinu zamkni počítač, ztlum zvuk",
            "za deset minut minimalizuj okno a pak vypni zvuk",
            "když se to stáhne, zamkni počítač a ztlum zvuk",
            "zamkni počítač až po filmu a ztlum zvuk",
            "zamkni počítač až na konec filmu a ztlum zvuk",
            "napiš do poznámek koupit mléko a zavolat Petrovi",
            "Luno, napiš do poznámek koupit mléko a zavolat Petrovi",
            "zapiš koupit mléko, otevři okno a zavolej Petrovi",
            "odškrtni koupit chleba a zavolat Petrovi",
            "klikni na hotel a rezervuj mi pokoj",
            "najdi na webu jak otevřít okno a zavři ho",
            "vepiš sem dej vědět a vypni zvuk",
            "vložte sem pošli mi to a zavolej",
            "napsat sem zavolej mi a dej vědět",
            "zadej na webu jak zavřít okno a zavři ho",
            "vygůgli na webu zavřít okno a otevři ho",
        ] {
            assert_eq!(split(text), None, "{text}");
        }
    }

    #[test]
    fn item_leaves_the_second_command() {
        for (text, wanted) in [
            (
                "připomeň mi zítra v osm mléko a ztlum zvuk",
                &["připomeň mi zítra v osm mléko", "ztlum zvuk"][..],
            ),
            (
                "Luno, začni měřit čas na web a otevři Teams",
                &["Luno, začni měřit čas na web", "otevři Teams"],
            ),
            (
                "napiš do poznámek koupit mléko a otevři Spotify",
                &["napiš do poznámek koupit mléko", "otevři Spotify"],
            ),
            (
                "přidej úkol koupit mléko a zavolat mámě a ztlum zvuk",
                &["přidej úkol koupit mléko a zavolat mámě", "ztlum zvuk"],
            ),
            (
                "přidej úkol koupit mléko a napiš Petrovi",
                &["přidej úkol koupit mléko", "napiš Petrovi"],
            ),
            (
                "přidej úkol koupit mléko a vyluxuj obývák",
                &["přidej úkol koupit mléko", "vyluxuj obývák"],
            ),
            (
                "přidej úkol koupit mléko a ještě ztlum zvuk",
                &["přidej úkol koupit mléko", "ještě ztlum zvuk"],
            ),
            (
                "přidej úkol koupit mléko a prosím ztlum zvuk",
                &["přidej úkol koupit mléko", "prosím ztlum zvuk"],
            ),
            // „Nákup“ je kategorie, ale za druhem je to název.
            (
                "přidej úkol nákup, zavolej mámě",
                &["přidej úkol nákup", "zavolej mámě"],
            ),
            // Budík, schůzka ani událost název nepotřebují.
            (
                "nastav budík zítra v sedm, vypni počítač",
                &["nastav budík zítra v sedm", "vypni počítač"],
            ),
            (
                "přidej schůzku zítra v deset, pusť hudbu",
                &["přidej schůzku zítra v deset", "pusť hudbu"],
            ),
            (
                "přidej do kalendáře zítra v deset, pusť hudbu",
                &["přidej do kalendáře zítra v deset", "pusť hudbu"],
            ),
            (
                "přidej úkol koupit mléko a potom mi pusť hudbu",
                &["přidej úkol koupit mléko", "mi pusť hudbu"],
            ),
        ] {
            let parts = split(text).unwrap_or_default();
            assert_eq!(parts, wanted, "{text}");
            assert!(is_chain(&parts), "{text}");
        }
        for text in [
            // Bez času se teprve zeptá kdy.
            "připomeň mi koupit mléko a ztlum zvuk",
            // Věc ještě nemá název, je jím to, co následuje za čárkou.
            "zapiš do poznámek, zavři Teams",
            "zapiš si poznámku, vypni počítač",
            "přidej úkol, zkontroluj pneumatiky",
            // Den ani priorita název nejsou.
            "přidej úkol na zítra, zkontroluj pneumatiky",
            "přidej úkol na zítra v osm, zkontroluj pneumatiky",
            "přidej důležitý úkol, zavolej mámě",
            "přidej úkol s vysokou prioritou, zavolej mámě",
            "přidej důležitý pracovní úkol, zavolej mámě",
            "přidej zítřejší úkol, zavolej mámě",
            // Druh věci je až v textu, který se má napsat.
            "napiš sem že úkol je hotový a vypni zvuk",
            "zapiš si, že mám v pátek schůzku a zavolej Petrovi",
            "přidej úkol umýt můj a tvůj hrnek",
            "přidej úkol koupit hlínu a hnůj",
            "přidej úkol upravit kontrast a jas na 40 procent",
        ] {
            assert_eq!(split(text), None, "{text}");
        }
        let parts = |parts: &[&str]| parts.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert!(!is_chain(&parts(&["ztlum zvuk"])));
        assert!(!is_chain(&parts(&["zesil", "zavolat Petrovi"])));
        assert!(!is_chain(&parts(&[
            "zesil",
            "ztlum zvuk",
            "zavolat Petrovi"
        ])));
    }

    /// Pravidla pro zvuk a jas by jinak druhý povel spolkla.
    #[test]
    fn settings_leave_the_second_command() {
        for (text, wanted) in [
            (
                "přepni zvuk na sluchátka a zesvětli obrazovku",
                ["přepni zvuk na sluchátka", "zesvětli obrazovku"],
            ),
            (
                "otevři Chrome a zesvětli obrazovku",
                ["otevři Chrome", "zesvětli obrazovku"],
            ),
            (
                "ztmav obrazovku a ztlum zvuk",
                ["ztmav obrazovku", "ztlum zvuk"],
            ),
            (
                "zvuk do sluchátek a zesvětli obrazovku",
                ["zvuk do sluchátek", "zesvětli obrazovku"],
            ),
            (
                "Luno, zvuk do sluchátek a sniž jas",
                ["Luno, zvuk do sluchátek", "sniž jas"],
            ),
            (
                "jas na 40 procent a ztlum zvuk",
                ["jas na 40 procent", "ztlum zvuk"],
            ),
        ] {
            assert_eq!(split(text).unwrap_or_default(), wanted, "{text}");
            assert_eq!(crate::local::settings::find(text), None, "{text}");
        }
        // Bez slovesa může být i ten druhý.
        for (text, wanted) in [
            (
                "přepni zvuk na sluchátka, jas na 40",
                ["přepni zvuk na sluchátka", "jas na 40"],
            ),
            (
                "přepni zvuk na sluchátka a jas na čtyřicet procent",
                ["přepni zvuk na sluchátka", "jas na čtyřicet procent"],
            ),
            (
                "ztlum zvuk a ještě jas na sto",
                ["ztlum zvuk", "ještě jas na sto"],
            ),
            (
                "jas na 40, zvuk do sluchátek",
                ["jas na 40", "zvuk do sluchátek"],
            ),
            (
                "Luno, zvuk do reproduktorů a pak jas na 40",
                ["Luno, zvuk do reproduktorů", "jas na 40"],
            ),
        ] {
            assert_eq!(split(text).unwrap_or_default(), wanted, "{text}");
        }
        for text in [
            "Zvuk je slabý a zesil ho",
            "Luno, jas na 40",
            "přidej úkol vybrat obraz a zvuk do prezentace",
            "přidej úkol upravit kontrast a jas na fotkách",
            "najdi na webu monitor, jas na 40 procent",
        ] {
            assert_eq!(split(text), None, "{text}");
        }
    }

    /// Uložit při zavírání je odpověď na otázku, ne Ctrl+S v okně, které zbude vepředu.
    #[test]
    fn saving_belongs_to_the_closing() {
        for text in [
            "zavři vort a ulož to",
            "zavři Word, ulož to",
            "Luno, ukonči Word a pak ulož změny",
            "zavřete Word a uložte to",
            "vypni Word a to ulož",
        ] {
            assert_eq!(split(text), None, "{text}");
        }
        for (text, wanted) in [
            (
                "zavři Word a ulož to a ztlum zvuk",
                ["zavři Word a ulož to", "ztlum zvuk"],
            ),
            ("otevři Chrome a vlož to", ["otevři Chrome", "vlož to"]),
            ("klikni na Další a ulož to", ["klikni na Další", "ulož to"]),
        ] {
            assert_eq!(split(text).unwrap_or_default(), wanted, "{text}");
        }
    }

    #[test]
    fn nouns_do_not_split_a_sentence() {
        for text in [
            "otevři mapu Evropy, menší formát",
            "najdi na webu Rusko, volby",
            // Aplikace zní po převodu stejně jako rozkaz „vyber“.
            "otevři Chrome a Viber",
            "zavři Spotify a „Viber“",
        ] {
            assert_eq!(split(text), None, "{text}");
        }
        let parts = split("otevři Viber a vyber všechno").unwrap_or_default();
        assert_eq!(parts, ["otevři Viber", "vyber všechno"]);
    }

    #[test]
    fn refusals_questions_and_requests_for_claude() {
        assert!(is_refusal("nevypínej to"));
        assert!(!is_refusal("nevypínej to a zesil"));
        assert!(!is_refusal("proč nezapínáš zvuk"));
        assert!(is_question("a proč je nebe modré"));
        assert!(!is_question("za hodinu ztiš zvuk"));
        assert_eq!(
            for_claude("Zeptej se Clauda, proč prší").as_deref(),
            Some("proč prší")
        );
        assert_eq!(for_claude("zeptej se klóda").as_deref(), Some(""));
        assert_eq!(for_claude("kolik stojí Claude"), None);
        for (said, asked) in [
            (
                "ask Claude what I have in the Documents folder",
                "what I have in the Documents folder",
            ),
            (
                "Luna, please ask Claude what plant this is",
                "what plant this is",
            ),
            ("can you ask Claude", ""),
        ] {
            assert_eq!(for_claude(said).as_deref(), Some(asked), "{said}");
        }
        assert_eq!(for_claude("why did you ask Claude"), None);
        assert_eq!(for_claude("did Petr ask Claude about it"), None);
    }

    #[test]
    fn clock_time_is_not_a_duration() {
        assert!(is_duration("upozorni mě za čtvrt hodiny"));
        assert!(is_duration("minutku na šest minut"));
        assert!(!is_duration("v osm večer mě vzbuď"));
        assert!(!is_duration("v osm hodin mě vzbuď"));
    }

    #[test]
    fn traps_are_caught() {
        for text in [
            "neotvírej spotify",
            "nezapínej zvuk",
            "nevypínej to",
            "neber mi další písničku nech tuhle",
            "nechci žádný časovač",
            "zesil a přepni na další",
            "otevři word a pak ztlum zvuk",
            "za hodinu ztiš zvuk",
            "za deset minut vypni hudbu",
            "za hodinu zamkni počítač",
            "až to dohraje vypni zvuk",
            "až to dohraje, zamkni počítač",
            "zamkni počítač až po filmu",
            "zamkni počítač, až nahoru přijde Petr",
            "zamkni počítač až na konec filmu",
            "vypni zvuk až na konec, prosím",
            "až to dohraje, sjeď až dolů",
        ] {
            assert!(is_risky(text), "{text}");
        }
    }

    #[test]
    fn ordinary_commands_pass() {
        for text in [
            "skoro nic neslyším přidej",
            "nemusí to tak hulákat",
            "nevíš kolik je hodin",
            "za půl hodiny mi dej vědět",
            "upozorni mě za čtvrt hodiny",
            "připomeň mi za hodinu zavolat mámě",
            "udělej poznámku koupit mléko a chleba",
            "sečti dvě stě padesát a sto třicet sedm",
            "je to potichu a skoro to nehraje zesil",
            "otevři netflix",
            "něco mi pusť",
            "tahle písnička se mi nelíbí dej jinou",
            "sjeď až dolů",
            "posuň až nahoru",
            "sjeď až dolů na konec stránky",
            "sjeď až na úplný konec stránky, prosím",
        ] {
            assert!(!is_risky(text), "{text}");
        }
    }
}
