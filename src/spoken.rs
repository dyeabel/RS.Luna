//! Přepis čísel, časů, jednotek a zkratek na slova.
//!
//! Neuronový hlas číslice nečte spolehlivě: z „22:45“ i „7 °C“ udělá nesmysl.

const UNITS: [&str; 20] = [
    "nula",
    "jedna",
    "dva",
    "tři",
    "čtyři",
    "pět",
    "šest",
    "sedm",
    "osm",
    "devět",
    "deset",
    "jedenáct",
    "dvanáct",
    "třináct",
    "čtrnáct",
    "patnáct",
    "šestnáct",
    "sedmnáct",
    "osmnáct",
    "devatenáct",
];
const TENS: [&str; 10] = [
    "",
    "",
    "dvacet",
    "třicet",
    "čtyřicet",
    "padesát",
    "šedesát",
    "sedmdesát",
    "osmdesát",
    "devadesát",
];
const HUNDREDS: [&str; 10] = [
    "",
    "sto",
    "dvě stě",
    "tři sta",
    "čtyři sta",
    "pět set",
    "šest set",
    "sedm set",
    "osm set",
    "devět set",
];
/// Řadové číslovky ve 2. pádě, jak se čtou v datu.
const ORDINALS: [&str; 20] = [
    "nultého",
    "prvního",
    "druhého",
    "třetího",
    "čtvrtého",
    "pátého",
    "šestého",
    "sedmého",
    "osmého",
    "devátého",
    "desátého",
    "jedenáctého",
    "dvanáctého",
    "třináctého",
    "čtrnáctého",
    "patnáctého",
    "šestnáctého",
    "sedmnáctého",
    "osmnáctého",
    "devatenáctého",
];
const ORDINAL_TENS: [&str; 10] = [
    "",
    "",
    "dvacátého",
    "třicátého",
    "čtyřicátého",
    "padesátého",
    "šedesátého",
    "sedmdesátého",
    "osmdesátého",
    "devadesátého",
];
const MONTHS: [&str; 12] = [
    "ledna",
    "února",
    "března",
    "dubna",
    "května",
    "června",
    "července",
    "srpna",
    "září",
    "října",
    "listopadu",
    "prosince",
];

#[derive(Clone, Copy, PartialEq)]
enum Gender {
    He,
    She,
    It,
}
use Gender::{He, It, She};

/// Značka a její tvary: 1, 2 až 4, 5 a víc. Druhý tvar slouží i pro desetinná čísla.
const MEASURES: &[(&str, [&str; 3], Gender)] = &[
    (
        "°C",
        ["stupeň Celsia", "stupně Celsia", "stupňů Celsia"],
        He,
    ),
    ("°", ["stupeň", "stupně", "stupňů"], He),
    ("%", ["procento", "procenta", "procent"], It),
    ("Kč", ["koruna", "koruny", "korun"], She),
    ("$", ["dolar", "dolary", "dolarů"], He),
    ("€", ["euro", "eura", "eur"], It),
    (
        "km/h",
        [
            "kilometr za hodinu",
            "kilometry za hodinu",
            "kilometrů za hodinu",
        ],
        He,
    ),
    (
        "m/s",
        ["metr za sekundu", "metry za sekundu", "metrů za sekundu"],
        He,
    ),
    ("km", ["kilometr", "kilometry", "kilometrů"], He),
    ("cm", ["centimetr", "centimetry", "centimetrů"], He),
    ("mm", ["milimetr", "milimetry", "milimetrů"], He),
    ("m", ["metr", "metry", "metrů"], He),
    ("kg", ["kilogram", "kilogramy", "kilogramů"], He),
    ("g", ["gram", "gramy", "gramů"], He),
    ("ml", ["mililitr", "mililitry", "mililitrů"], He),
    ("l", ["litr", "litry", "litrů"], He),
    ("TB", ["terabajt", "terabajty", "terabajtů"], He),
    ("GB", ["gigabajt", "gigabajty", "gigabajtů"], He),
    ("MB", ["megabajt", "megabajty", "megabajtů"], He),
    ("kB", ["kilobajt", "kilobajty", "kilobajtů"], He),
    ("GHz", ["gigahertz", "gigahertze", "gigahertzů"], He),
    ("MHz", ["megahertz", "megahertze", "megahertzů"], He),
    ("Hz", ["hertz", "hertze", "hertzů"], He),
    (
        "kWh",
        ["kilowatthodina", "kilowatthodiny", "kilowatthodin"],
        She,
    ),
    ("kW", ["kilowatt", "kilowatty", "kilowattů"], He),
    ("W", ["watt", "watty", "wattů"], He),
    ("V", ["volt", "volty", "voltů"], He),
    ("ms", ["milisekunda", "milisekundy", "milisekund"], She),
    ("min", ["minuta", "minuty", "minut"], She),
    ("h", ["hodina", "hodiny", "hodin"], She),
    ("s", ["sekunda", "sekundy", "sekund"], She),
];

/// Slova, která by česky čtený hlas zkomolil.
const SOUNDS: &[(&str, &str)] = &[
    ("Claude", "Klód"),
    ("Claud", "Klód"),
    ("Spotify", "Spotifaj"),
    ("YouTube", "Jútúb"),
    ("Google", "Gúgl"),
    ("Windows", "Vindous"),
    ("např.", "například"),
    ("atd.", "a tak dále"),
    ("apod.", "a podobně"),
    ("tzv.", "takzvaný"),
    ("tj.", "to je"),
    ("cca", "přibližně"),
];

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Plain,
    /// „do pěti minut“
    Of,
    /// „po dvaceti minutách“
    At,
}

pub fn in_words(text: &str) -> String {
    let mut text = text.replace(['\u{a0}', '\u{202f}'], " ").replace('−', "-");
    for (from, to) in SOUNDS {
        text = text.replace(from, to);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let before = at.checked_sub(1).map(|i| chars[i]);
        let after = chars.get(at + 1).copied();
        let digit_after = after.is_some_and(|c| c.is_ascii_digit());
        if c.is_ascii_digit() {
            if before.is_some_and(char::is_alphabetic) {
                out.push(' ');
            }
            let (words, next) = number(&chars, at, &out);
            out.push_str(&words);
            at = next;
            if chars.get(at).is_some_and(|c| c.is_alphabetic()) {
                out.push(' ');
            }
            continue;
        }
        if matches!(c, '$' | '€')
            && digit_after
            && let Some((words, next)) = money_first(&chars, at, &out)
        {
            out.push_str(&words);
            at = next;
            continue;
        }
        if c.is_alphabetic() && !before.is_some_and(char::is_alphanumeric) {
            let word: String = chars[at..]
                .iter()
                .take_while(|c| c.is_alphabetic())
                .collect();
            at += word.chars().count();
            out.push_str(&spell(&word).unwrap_or(word));
            continue;
        }
        match c {
            '-' if digit_after && !before.is_some_and(char::is_alphanumeric) => {
                out.push_str("mínus ");
            }
            '+' => out.push_str(" plus "),
            '=' => out.push_str(" je "),
            '×' => out.push_str(" krát "),
            '÷' => out.push_str(" děleno "),
            '&' => out.push_str(" a "),
            '~' | '≈' => out.push_str(" přibližně "),
            '*' if digit_after || before == Some(' ') && after == Some(' ') => {
                out.push_str(" krát ");
            }
            '*' | '`' | '_' | '#' => {}
            '/' if digit_after => out.push_str(" lomeno "),
            c => out.push(c),
        }
        at += 1;
    }
    let mut text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for mark in [",", ".", "!", "?", ";", ":"] {
        text = text.replace(&format!(" {mark}"), mark);
    }
    text
}

const EN_ONES: [&str; 20] = [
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
const EN_TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
/// Značky z [`MEASURES`] anglicky: jeden a víc.
const EN_MEASURES: &[(&str, &str, &str)] = &[
    ("°C", "degree Celsius", "degrees Celsius"),
    ("°", "degree", "degrees"),
    ("%", "percent", "percent"),
    ("Kč", "Czech crown", "Czech crowns"),
    ("$", "dollar", "dollars"),
    ("€", "euro", "euros"),
    ("km/h", "kilometer per hour", "kilometers per hour"),
    ("m/s", "meter per second", "meters per second"),
    ("km", "kilometer", "kilometers"),
    ("cm", "centimeter", "centimeters"),
    ("mm", "millimeter", "millimeters"),
    ("m", "meter", "meters"),
    ("kg", "kilogram", "kilograms"),
    ("g", "gram", "grams"),
    ("ml", "milliliter", "milliliters"),
    ("l", "liter", "liters"),
    ("TB", "terabyte", "terabytes"),
    ("GB", "gigabyte", "gigabytes"),
    ("MB", "megabyte", "megabytes"),
    ("kB", "kilobyte", "kilobytes"),
    ("GHz", "gigahertz", "gigahertz"),
    ("MHz", "megahertz", "megahertz"),
    ("Hz", "hertz", "hertz"),
    ("kWh", "kilowatt hour", "kilowatt hours"),
    ("kW", "kilowatt", "kilowatts"),
    ("W", "watt", "watts"),
    ("V", "volt", "volts"),
    ("ms", "millisecond", "milliseconds"),
    ("min", "minute", "minutes"),
    ("h", "hour", "hours"),
    ("s", "second", "seconds"),
];

/// Totéž co [`in_words`] pro anglickou větu.
pub fn in_english_words(text: &str) -> String {
    let text = text.replace(['\u{a0}', '\u{202f}'], " ").replace('−', "-");
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let before = at.checked_sub(1).map(|i| chars[i]);
        let digit_after = chars.get(at + 1).is_some_and(char::is_ascii_digit);
        if c.is_ascii_digit() {
            if before.is_some_and(char::is_alphabetic) {
                out.push(' ');
            }
            let (words, next) = english_number(&chars, at);
            out.push_str(&words);
            at = next;
            if chars.get(at).is_some_and(|c| c.is_alphabetic()) {
                out.push(' ');
            }
            continue;
        }
        // „$20“ se čte „twenty dollars“.
        if matches!(c, '$' | '€') && digit_after {
            let mut end = at + 1;
            while chars.get(end).is_some_and(|c| {
                c.is_ascii_digit()
                    || matches!(c, ',' | '.')
                        && chars.get(end + 1).is_some_and(char::is_ascii_digit)
            }) {
                end += 1;
            }
            let mut moved: Vec<char> = chars[at + 1..end].to_vec();
            moved.push(c);
            let (words, used) = english_number(&moved, 0);
            if used == moved.len() {
                out.push_str(&words);
                at = end;
                continue;
            }
        }
        match c {
            '-' if digit_after && !before.is_some_and(char::is_alphanumeric) => {
                out.push_str("minus ");
            }
            '+' => out.push_str(" plus "),
            '=' => out.push_str(" equals "),
            '×' => out.push_str(" times "),
            '÷' => out.push_str(" divided by "),
            '&' => out.push_str(" and "),
            '~' | '≈' => out.push_str(" about "),
            '*' if digit_after => out.push_str(" times "),
            '*' | '`' | '_' | '#' => {}
            '/' if digit_after => out.push_str(" over "),
            c => out.push(c),
        }
        at += 1;
    }
    let mut text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for mark in [",", ".", "!", "?", ";", ":"] {
        text = text.replace(&format!(" {mark}"), mark);
    }
    text
}

/// Jako [`number`], anglicky.
fn english_number(chars: &[char], at: usize) -> (String, usize) {
    let get = |i: usize| chars.get(i).copied();
    let mut whole = digits(chars, at);
    let mut end = at + whole.len();
    // „1,300,000“ je jedno číslo.
    if whole.len() <= 3 && !whole.starts_with('0') {
        while get(end) == Some(',') && digits(chars, end + 1).len() == 3 {
            whole += &digits(chars, end + 1);
            end += 4;
        }
    }
    let Some(n) = whole.parse::<u64>().ok().filter(|n| {
        *n < 1_000_000_000_000
            && (whole.len() == 1 || !whole.starts_with('0') || get(end) == Some(':'))
    }) else {
        return (english_one_by_one(&whole), end);
    };

    // 22:45
    if get(end) == Some(':') && n <= 24 {
        let minutes = digits(chars, end + 1);
        if minutes.len() == 2
            && let Ok(m @ 0..60) = minutes.parse::<u64>()
        {
            let hour = english_cardinal(n);
            let words = match m {
                0 => format!("{hour} o'clock"),
                1..10 => format!("{hour} oh {}", english_cardinal(m)),
                _ => format!("{hour} {}", english_cardinal(m)),
            };
            return (words, end + 3);
        }
    }

    // 1st, 22nd
    let suffix: String = chars[end..].iter().take(2).collect();
    if matches!(suffix.as_str(), "st" | "nd" | "rd" | "th")
        && !get(end + 2).is_some_and(char::is_alphanumeric)
    {
        return (english_ordinal(n), end + 2);
    }

    let mut words = english_cardinal(n);
    let fraction = digits(chars, end + 1);
    let is_decimal = get(end) == Some('.') && !fraction.is_empty();
    if is_decimal {
        words += &format!(" point {}", english_one_by_one(&fraction));
        end += 1 + fraction.len();
    } else if matches!(get(end), Some('-' | '–'))
        && get(end + 1).is_some_and(|c| c.is_ascii_digit())
    {
        let (rest, next) = english_number(chars, end + 1);
        return (format!("{words} to {rest}"), next);
    }

    // „1990s“ nejsou sekundy.
    if let Some((sign, next)) =
        measure(chars, end).filter(|(sign, _)| *sign != "s" || get(end) == Some(' '))
        && let Some((_, one, many)) = EN_MEASURES.iter().find(|(s, ..)| *s == sign)
    {
        let unit = if n == 1 && !is_decimal { one } else { many };
        words += &format!(" {unit}");
        end = next;
    }
    (words, end)
}

fn english_one_by_one(digits: &str) -> String {
    digits
        .chars()
        .filter_map(|c| EN_ONES.get(c.to_digit(10)? as usize).copied())
        .collect::<Vec<_>>()
        .join(" ")
}

fn english_cardinal(n: u64) -> String {
    for (size, name) in [
        (1_000_000_000, "billion"),
        (1_000_000, "million"),
        (1000, "thousand"),
        (100, "hundred"),
    ] {
        if n >= size {
            let mut words = format!("{} {name}", english_cardinal(n / size));
            if !n.is_multiple_of(size) {
                words += &format!(" {}", english_cardinal(n % size));
            }
            return words;
        }
    }
    let n = n as usize;
    match (n / 10, n % 10) {
        _ if n < 20 => EN_ONES[n].into(),
        (tens, 0) => EN_TENS[tens].into(),
        (tens, ones) => format!("{} {}", EN_TENS[tens], EN_ONES[ones]),
    }
}

fn english_ordinal(n: u64) -> String {
    let words = english_cardinal(n);
    let (head, last) = words
        .rsplit_once(' ')
        .map_or(("", words.as_str()), |(h, l)| (h, l));
    let last = match last {
        "one" => "first".into(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        tens => match tens.strip_suffix('y') {
            Some(stem) => format!("{stem}ieth"),
            None => format!("{tens}th"),
        },
    };
    format!("{head} {last}").trim_start().into()
}

/// Zkratka po písmenech: „RTX“ → „er té iks“.
fn spell(word: &str) -> Option<String> {
    const SPOKEN: &[&str] = &["USB", "API", "CPU", "GPU", "USA", "EU", "OSN", "SSD", "ČR"];
    match word {
        "AI" => return Some("éj áj".into()),
        "IT" => return Some("áj tý".into()),
        _ => {}
    }
    let short = (2..=5).contains(&word.chars().count());
    let silent = !word.contains(|c: char| "AEIOUYÁÉÍÓÚŮÝĚ".contains(c));
    if !short || !word.chars().all(char::is_uppercase) || !(silent || SPOKEN.contains(&word)) {
        return None;
    }
    let letters: Option<Vec<&str>> = word
        .chars()
        .map(|c| {
            Some(match c {
                'A' => "á",
                'B' => "bé",
                'C' => "cé",
                'Č' => "čé",
                'D' => "dé",
                'E' => "é",
                'F' => "ef",
                'G' => "gé",
                'H' => "há",
                'I' => "í",
                'J' => "jé",
                'K' => "ká",
                'L' => "el",
                'M' => "em",
                'N' => "en",
                'O' => "ó",
                'P' => "pé",
                'Q' => "kvé",
                'R' => "er",
                'Ř' => "eř",
                'S' => "es",
                'Š' => "eš",
                'T' => "té",
                'U' => "ú",
                'V' => "vé",
                'W' => "dvojité vé",
                'X' => "iks",
                'Z' => "zet",
                'Ž' => "žet",
                _ => return None,
            })
        })
        .collect();
    Some(letters?.join(" "))
}

fn money_first(chars: &[char], at: usize, said: &str) -> Option<(String, usize)> {
    let mut end = at + 1;
    while chars.get(end).is_some_and(|c| {
        c.is_ascii_digit()
            || (*c == ',' || *c == '.') && chars.get(end + 1).is_some_and(char::is_ascii_digit)
    }) {
        end += 1;
    }
    let mut moved: Vec<char> = chars[at + 1..end].to_vec();
    moved.push(chars[at]);
    let (words, used) = number(&moved, 0, said);
    (used == moved.len()).then_some((words, end))
}

fn digits(chars: &[char], at: usize) -> String {
    chars[at.min(chars.len())..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .collect()
}

/// Přečte číslo začínající na `at` i s tím, co k němu patří. Vrátí slova a konec.
fn number(chars: &[char], at: usize, said: &str) -> (String, usize) {
    let get = |i: usize| chars.get(i).copied();
    let mut whole = digits(chars, at);
    let mut end = at + whole.len();
    // „2 400“ je jedno číslo.
    if whole.len() <= 3 && !whole.starts_with('0') {
        while get(end) == Some(' ') && digits(chars, end + 1).len() == 3 {
            whole += &digits(chars, end + 1);
            end += 4;
        }
    }
    let Some(n) = whole.parse::<u64>().ok().filter(|n| {
        *n < 1_000_000_000_000
            && (whole.len() == 1 || !whole.starts_with('0') || get(end) == Some(':'))
    }) else {
        return (one_by_one(&whole), end);
    };

    // 22:45
    if get(end) == Some(':') && n <= 24 {
        let minutes = digits(chars, end + 1);
        if minutes.len() == 2
            && let Ok(m @ 0..60) = minutes.parse::<u64>()
        {
            let mut words = with_measure(n, "h", Case::Plain);
            if m > 0 {
                words += &format!(" {}", with_measure(m, "min", Case::Plain));
            }
            return (words, end + 3);
        }
    }

    // 23. 12. 2026 a 23. prosince
    if get(end) == Some('.') && (1..=99).contains(&n) {
        let next = end + 1 + usize::from(get(end + 1) == Some(' '));
        let month = digits(chars, next);
        if n <= 31
            && let Ok(m @ 1..=12) = month.parse::<usize>()
            && get(next + month.len()) == Some('.')
        {
            let mut end = next + month.len() + 1;
            let mut words = format!("{} {}", ordinal(n), MONTHS[m - 1]);
            let year_at = end + usize::from(get(end) == Some(' '));
            let year = digits(chars, year_at);
            if year.len() == 4 {
                words += &format!(" {}", self::year(year.parse().unwrap_or(0)));
                end = year_at + 4;
            } else if get(end).is_none() {
                words.push('.');
            }
            return (words, end);
        }
        let word: String = chars[next.min(chars.len())..]
            .iter()
            .take_while(|c| c.is_alphabetic())
            .collect();
        if get(end + 1) == Some(' ') && word.chars().next().is_some_and(char::is_lowercase) {
            return (ordinal_for(n, &word, last_word(said)), end + 1);
        }
    }

    let mut case = match last_word(said) {
        "do" | "od" | "bez" | "z" | "ze" | "u" | "kolem" | "okolo" | "během" => Case::Of,
        "s" | "se" | "k" | "ke" => Case::At,
        _ => Case::Plain,
    };

    // 3,5 i 5.6
    let fraction = digits(chars, end + 1);
    let dot = get(end) == Some('.');
    if (get(end) == Some(',') || dot) && !fraction.is_empty() {
        end += 1 + fraction.len();
        let decimals = if fraction.starts_with('0') || fraction.len() > 2 {
            one_by_one(&fraction)
        } else {
            cardinal(fraction.parse().unwrap_or(0), He)
        };
        let point = match (dot, n) {
            (true, _) => "tečka",
            (_, 0 | 1) => "celá",
            (_, 2..=4) => "celé",
            _ => "celých",
        };
        let whole = if dot {
            cardinal(n, He)
        } else {
            cardinal(n, She)
        };
        let mut words = format!("{whole} {point} {decimals}");
        if let Some((sign, next)) = measure(chars, end) {
            words += &format!(" {}", part_of(sign));
            end = next;
        }
        return (words, end);
    }

    // 10–15
    if matches!(get(end), Some('-' | '–')) && get(end + 1).is_some_and(|c| c.is_ascii_digit()) {
        let (rest, next) = number(chars, end + 1, said);
        return (format!("{} až {rest}", cardinal_in(n, He, case)), next);
    }

    if let Some((sign, next)) = measure(chars, end) {
        return (with_measure(n, sign, case), next);
    }

    let word: String = chars[end..]
        .iter()
        .skip_while(|c| **c == ' ')
        .take_while(|c| c.is_alphabetic())
        .collect();
    if ["ách", "ích", "ech", "ám", "ům", "ami"]
        .iter()
        .any(|e| word.ends_with(e))
    {
        case = Case::At;
    }
    let year_before = matches!(last_word(said), "roce" | "roku" | "rok" | "roky" | "léta")
        || MONTHS.contains(&last_word(said));
    if year_before && case == Case::Plain && whole.len() == 4 {
        return (year(n), end);
    }
    let feminine = [
        "hodin", "minut", "sekund", "vteřin", "korun", "stran", "položk", "poznámk", "osob",
    ]
    .iter()
    .any(|w| word.starts_with(w));
    if n == 1 {
        let one = match (case, word.chars().last()) {
            (Case::Of, Some('y' | 'i')) => "jedné",
            (Case::Of, Some(_)) => "jednoho",
            (_, Some('u')) => "jednu",
            (_, Some('a')) | (_, None) => "jedna",
            (_, Some('o' | 'e' | 'í')) => "jedno",
            _ if feminine => "jedna",
            _ if word.chars().count() < 3 => "jedna",
            _ => "jeden",
        };
        return (one.into(), end);
    }
    let gender = if feminine {
        She
    } else if word.ends_with('a') && word.chars().count() > 2 {
        It
    } else {
        He
    };
    (cardinal_in(n, gender, case), end)
}

fn last_word(said: &str) -> &str {
    said.split_whitespace().next_back().unwrap_or_default()
}

fn one_by_one(digits: &str) -> String {
    digits
        .chars()
        .filter_map(|c| UNITS.get(c.to_digit(10)? as usize).copied())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Značka jednotky na `at`, případně za mezerou.
fn measure(chars: &[char], at: usize) -> Option<(&'static str, usize)> {
    let at = at + usize::from(chars.get(at) == Some(&' '));
    MEASURES
        .iter()
        .map(|(sign, ..)| (*sign, at + sign.chars().count()))
        .filter(|(sign, end)| {
            chars.get(at..*end).is_some_and(|c| c.iter().copied().eq(sign.chars()))
                // „5 m“ jsou metry, „5 mužů“ ne. Předložka „s“ jednotka není.
                && !chars.get(*end).is_some_and(|c| c.is_alphanumeric())
                && !(matches!(*sign, "s" | "V") && chars.get(*end) == Some(&' '))
        })
        .max_by_key(|(sign, _)| sign.len())
}

fn forms(sign: &str) -> ([&'static str; 3], Gender) {
    MEASURES
        .iter()
        .find(|(s, ..)| *s == sign)
        .map(|(_, forms, gender)| (*forms, *gender))
        .expect("známá jednotka")
}

/// 2. pád jednotného čísla, který patří k desetinným číslům: „pět celých dva metru“.
fn part_of(sign: &str) -> String {
    let (forms, gender) = forms(sign);
    let (first, rest) = forms[0].split_once(' ').unwrap_or((forms[0], ""));
    if gender != He || first == "stupeň" {
        return forms[1].into();
    }
    format!("{first}u {rest}").trim_end().into()
}

fn with_measure(n: u64, sign: &str, case: Case) -> String {
    let (forms, gender) = forms(sign);
    if n == 1 {
        let one = match gender {
            He => "jeden",
            She => "jedna",
            It => "jedno",
        };
        return format!("{one} {}", forms[0]);
    }
    let form = match n {
        2..=4 if case == Case::Plain => forms[1],
        _ => forms[2],
    };
    format!("{} {form}", cardinal_in(n, gender, case))
}

/// Skloňuje se jen do sta, větší čísla lidé v řeči často nechávají v 1. pádě.
fn cardinal_in(n: u64, gender: Gender, case: Case) -> String {
    if case == Case::Plain || !(2..100).contains(&n) {
        return cardinal(n, gender);
    }
    let small = |n: u64| match (n, case) {
        (1, _) => "jedné".to_string(),
        (2, _) => "dvou".into(),
        (3, Case::Of) => "tří".into(),
        (3, _) => "třech".into(),
        (4, Case::Of) => "čtyř".into(),
        (4, _) => "čtyřech".into(),
        (9, _) => "devíti".into(),
        (10, _) => "deseti".into(),
        (n, _) => format!("{}i", UNITS[n as usize]),
    };
    if n < 20 {
        return small(n);
    }
    let tens = format!("{}i", TENS[n as usize / 10]);
    if n.is_multiple_of(10) {
        tens
    } else {
        format!("{tens} {}", small(n % 10))
    }
}

fn cardinal(n: u64, gender: Gender) -> String {
    let mut parts: Vec<String> = Vec::new();
    let scales: [(u64, [&str; 3], Gender); 3] = [
        (1_000_000_000, ["miliarda", "miliardy", "miliard"], She),
        (1_000_000, ["milion", "miliony", "milionů"], He),
        (1000, ["tisíc", "tisíce", "tisíc"], He),
    ];
    let mut rest = n;
    for (size, forms, gender) in scales {
        let count = rest / size;
        rest %= size;
        match count {
            0 => {}
            1 => parts.push(forms[0].into()),
            2..=4 => parts.push(format!("{} {}", below_thousand(count, gender), forms[1])),
            _ => parts.push(format!("{} {}", below_thousand(count, gender), forms[2])),
        }
    }
    if rest > 0 || n == 0 {
        parts.push(below_thousand(rest, gender));
    }
    parts.join(" ")
}

fn below_thousand(n: u64, gender: Gender) -> String {
    let mut parts = Vec::new();
    if n >= 100 {
        parts.push(HUNDREDS[n as usize / 100]);
    }
    let mut rest = n % 100;
    if rest >= 20 {
        parts.push(TENS[rest as usize / 10]);
        rest %= 10;
    }
    // „dvě hodiny“, ale „dvacet dva hodin“
    if rest == 2 && gender != He && !(20..100).contains(&(n % 100)) {
        parts.push("dvě");
    } else if rest > 0 || n == 0 {
        parts.push(UNITS[rest as usize]);
    }
    parts.join(" ")
}

fn year(n: u64) -> String {
    if !(1100..2000).contains(&n) {
        return cardinal(n, He);
    }
    let hundreds = format!("{} set", UNITS[n as usize / 100]);
    match n % 100 {
        0 => hundreds,
        rest => format!("{hundreds} {}", below_thousand(rest, He)),
    }
}

/// 2. pád: „dvacátého třetího“.
fn ordinal(n: u64) -> String {
    let n = n as usize;
    match (n / 10, n % 10) {
        _ if n < 20 => ORDINALS[n].into(),
        (tens, 0) => ORDINAL_TENS[tens].into(),
        (tens, ones) => format!("{} {}", ORDINAL_TENS[tens], ORDINALS[ones]),
    }
}

fn ordinal_for(n: u64, next: &str, before: &str) -> String {
    let genitive = ordinal(n);
    if MONTHS.contains(&next) {
        return genitive;
    }
    let hard = match next.chars().last() {
        _ if next == "století" && matches!(before, "v" | "ve") => "ém",
        _ if next == "století" => "é",
        Some('a') => "á",
        Some('o' | 'e') => "é",
        _ => "ý",
    };
    genitive
        .split(' ')
        .map(|w| match w.strip_suffix("ého") {
            Some(stem) => format!("{stem}{hard}"),
            None => w.trim_end_matches("ho").to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{in_english_words, in_words};

    fn check(cases: &[(&str, &str)]) {
        for (text, expected) in cases {
            assert_eq!(in_words(text), *expected, "{text}");
        }
    }

    #[test]
    fn times_and_dates() {
        check(&[
            ("Je 22:45.", "Je dvacet dva hodin čtyřicet pět minut."),
            ("Je 2:05.", "Je dvě hodiny pět minut."),
            ("Je 8:00.", "Je osm hodin."),
            ("Je 01:01.", "Je jedna hodina jedna minuta."),
            (
                "Dnes je středa 23. prosince 2026.",
                "Dnes je středa dvacátého třetího prosince dva tisíce dvacet šest.",
            ),
            (
                "Stalo se to 1. 9. 1939.",
                "Stalo se to prvního září devatenáct set třicet devět.",
            ),
            (
                "Narodil se v roce 1998.",
                "Narodil se v roce devatenáct set devadesát osm.",
            ),
            ("Bylo to v 18. století.", "Bylo to v osmnáctém století."),
            ("Skončil na 3. místě.", "Skončil na třetí místě."),
        ]);
    }

    #[test]
    fn numbers_and_grammar() {
        check(&[
            ("Časovač na 1 minutu běží.", "Časovač na jednu minutu běží."),
            (
                "Časovač na 2 hodiny a 5 minut běží.",
                "Časovač na dvě hodiny a pět minut běží.",
            ),
            ("Přijde do 5 minut.", "Přijde do pěti minut."),
            ("Po 20 minutách.", "Po dvaceti minutách."),
            (
                "2400 krát 15 děleno 100 je 360.",
                "dva tisíce čtyři sta krát patnáct děleno sto je tři sta šedesát.",
            ),
            (
                "Má 1 300 000 obyvatel.",
                "Má milion tři sta tisíc obyvatel.",
            ),
            ("Vyšlo 3,3333.", "Vyšlo tři celé tři tři tři tři."),
            (
                "Vyšlo 0,5 a 7,05.",
                "Vyšlo nula celá pět a sedm celých nula pět.",
            ),
            ("Je to 10–15 minut.", "Je to deset až patnáct minut."),
            ("Výsledek je mínus 7.", "Výsledek je mínus sedm."),
            ("Kód je 0042.", "Kód je nula nula čtyři dva."),
            ("Napočítal 5.", "Napočítal pět."),
            ("Bez čísel, prosím!", "Bez čísel, prosím!"),
        ]);
    }

    #[test]
    fn units_and_abbreviations() {
        check(&[
            ("Venku je 7 °C.", "Venku je sedm stupňů Celsia."),
            ("Venku je -3°C.", "Venku je mínus tři stupně Celsia."),
            ("Hlasitost 50 %.", "Hlasitost padesát procent."),
            ("Hlasitost je 21 %.", "Hlasitost je dvacet jedna procent."),
            (
                "Stálo to 1,25 $ z 20 $.",
                "Stálo to jedna celá dvacet pět dolaru z dvaceti dolarů.",
            ),
            ("Stojí $20.", "Stojí dvacet dolarů."),
            ("Jede 90 km/h.", "Jede devadesát kilometrů za hodinu."),
            (
                "Volné jsou 2 GB z 32 GB.",
                "Volné jsou dva gigabajty z třiceti dvou gigabajtů.",
            ),
            ("Ušel 5 m s mužem.", "Ušel pět metrů s mužem."),
            (
                "Karta RTX 4070 a USB.",
                "Karta er té iks čtyři tisíce sedmdesát a ú es bé.",
            ),
            ("Zeptám se Clauda, Claude ví.", "Zeptám se Klóda, Klód ví."),
            (
                "Rychlost 3,5 km/h.",
                "Rychlost tři celé pět kilometru za hodinu.",
            ),
        ]);
    }

    #[test]
    fn english_numbers_are_words() {
        for (text, expected) in [
            ("22:45", "twenty two forty five"),
            ("7 °C", "seven degrees Celsius"),
            ("30 %", "thirty percent"),
            ("10 minutes", "ten minutes"),
            ("It is 8:00.", "It is eight o'clock."),
            (
                "At 8:05, 1 km away.",
                "At eight oh five, one kilometer away.",
            ),
            (
                "-3°C and 2.5 GB",
                "minus three degrees Celsius and two point five gigabytes",
            ),
            (
                "$20 or 1,300,000",
                "twenty dollars or one million three hundred thousand",
            ),
            ("10–15 min", "ten to fifteen minutes"),
            ("Code 0042", "Code zero zero four two"),
            ("2 × 3 = 6", "two times three equals six"),
            ("5 men, 5 m", "five men, five meters"),
            (
                "The 1st and 22nd, 20th",
                "The first and twenty second, twentieth",
            ),
        ] {
            assert_eq!(in_english_words(text), expected, "{text}");
        }
    }
}
