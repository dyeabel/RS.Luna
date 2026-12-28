//! Povely ke kalendáři.

use super::*;
use crate::{
    agenda::{Ask, Timing, day_words, timing},
    clock::DAY,
    tools::nothing_on,
};

/// Slova, kterými lidé události říkají. Úkol ani připomínka to nejsou.
const EVENT: &[&str] = &[
    "schuzk", "schuzek", "udalost", "porada", "poradu", "poradi", "porade", "meeting", "mitink",
    "jednani", "rezervac",
];
const ADD: &[&str] = &[
    "pridej",
    "pridat",
    "zapis",
    "zapsat",
    "dej",
    "hod",
    "uloz",
    "naplanuj",
    "naplanovat",
    "vitvor",
    "zaloz",
    "napis",
    "zanes",
    "poznamenej",
];
/// Slova kolem události, která do názvu nepatří.
const FILLER: &[&str] = &[
    "luno",
    "luna",
    "prosim",
    "mi",
    "me",
    "si",
    "to",
    "ze",
    "mam",
    "mame",
    "do",
    "v",
    "kalendare",
    "kalendari",
    "novou",
    "novi",
    "udalost",
    "udalosti",
    "a",
    "muzes",
    "tam",
    "bude",
    "budu",
    "jeste",
    "at",
    "je",
    "termin",
    "budeme",
    "",
];

fn is_event(word: &str) -> bool {
    EVENT.iter().any(|e| word.starts_with(e))
}

fn plain(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| normalize(w).concat())
        .collect()
}

/// Název v prvním pádě a s velkým písmenem: „schůzku s Petrem“ → „Schůzka s Petrem“.
fn title(words: &[String]) -> String {
    let bare = |w: &String| FILLER.contains(&normalize(w).concat().as_str());
    let is_verb = |w: &String| ADD.contains(&normalize(w).concat().as_str());
    let from = words.iter().take_while(|w| bare(w) || is_verb(w)).count();
    let mut kept: Vec<String> = words[from..].to_vec();
    // „…, dej to do kalendáře“ může stát i na konci.
    if let Some(at) = kept.iter().position(is_verb)
        && kept[at..].iter().all(|w| bare(w) || is_verb(w))
    {
        kept.truncate(at);
    }
    let calendar = |w: &String| normalize(w).concat().starts_with("kalendar");
    if let Some(at) = kept.iter().position(calendar) {
        kept.remove(at);
        if at > 0 && ["do", "v"].contains(&normalize(&kept[at - 1]).concat().as_str()) {
            kept.remove(at - 1);
        }
    }
    let text = kept.join(" ");
    let text = text.trim_matches(['.', ',', '!', '?', ' ', '„', '“']);
    let mut words: Vec<&str> = text.split(' ').collect();
    // jen česky: slova k rozpoznání
    let forms = [
        ("schuzku", "schůzka"),
        ("poradu", "porada"),
        ("rezervaci", "rezervace"),
        ("navstevu", "návštěva"),
        ("oslavu", "oslava"),
        ("zkousku", "zkouška"),
        ("prohlidku", "prohlídka"),
        ("dovolenou", "dovolená"),
        ("zubare", "zubař"),
        ("doktora", "doktor"),
        ("kadernika", "kadeřník"),
        ("holice", "holič"),
    ];
    let first = normalize(words[0]).concat();
    if let Some((_, form)) = forms.iter().find(|(f, _)| *f == first) {
        words[0] = form;
    }
    let text = words.join(" ");
    let mut chars = text.chars();
    chars
        .next()
        .map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

fn read(said: String) -> Option<Local> {
    let note = "(přečetla jsem kalendář)".into(); // jen česky: poznámka pro záznam a Clauda
    Some(Local::Private {
        said,
        note,
        content: false,
    })
}

pub const WHAT: Text = Text(
    "Co mám do kalendáře zapsat?",
    "What should I put in the calendar?",
);

pub(super) const PAST: Text = Text(
    "Ten čas už minul. Na kdy to má být?",
    "That time has already passed. When should it be?",
);

/// Přidá událost ze slov uživatele, i když je poznal až model.
pub fn new_event(text: &str, now: Now) -> Option<Local> {
    let (timing, rest) = timing(text, now);
    let name = title(&rest);
    let ask = |question| {
        let sentence = format!("přidej do kalendáře {name}"); // jen česky: povel
        Some(Local::AskWhen { question, sentence })
    };
    match timing {
        // Chybí název i čas: na dvě věci se ptá formulář.
        _ if name.is_empty() => {
            let sentence = text.trim_end_matches(['.', '!']).to_string();
            // „Dej to do kalendáře“ může název najít v rozhovoru, formulář otevře až on.
            let one = matches!(timing, Timing::At(_)) || crate::learned::refers_back(text);
            Some(match one {
                true => Local::AskWhen {
                    question: WHAT.now(),
                    sentence,
                },
                false => Local::form(About::Event, WHAT.now(), sentence),
            })
        }
        Timing::At(slot) => Some(Local::Do(Action::Calendar(Ask::Add(slot.event(&name))))),
        Timing::Past => ask(PAST.now()),
        Timing::Unsupported => ask(Text(
            "Tohle opakování neumím, jen každý den, týden, měsíc nebo rok. Na kdy to má být?",
            "I cannot repeat it like that, only daily, weekly, monthly or yearly. When should it be?",
        )
        .now()),
        Timing::Missing => ask(crate::reminders::WHEN.now()),
    }
}

/// Dny, na které se uživatel ptá: „zítra“, „tento týden“, „o víkendu“. Bez dne příští týden.
fn days(text: &str, now: Now) -> (i64, i64) {
    let today = now.stamp().div_euclid(DAY);
    let words = plain(text);
    let pair = |a: &[&str], b: &str| {
        words
            .windows(2)
            .any(|w| a.contains(&w[0].as_str()) && w[1].starts_with(b))
    };
    // Kolik dní zbývá do neděle.
    let sunday = (7 - i64::from(now.weekday)) % 7;
    if words.iter().any(|w| w.starts_with("vikend")) {
        let saturday = today + (sunday - 1).max(0);
        let sunday = today + sunday;
        return match pair(&["pristi"], "vikend") {
            true => (sunday + 6, sunday + 7),
            false => (saturday, sunday),
        };
    }
    if pair(&["pristi", "dalsi"], "tid") {
        return (today + sunday + 1, today + sunday + 7);
    }
    if pair(&["tento", "tenhle", "tenle"], "tid") {
        return (today, today + sunday);
    }
    if pair(&["tento", "tenhle"], "mesic") {
        let last = Now::days_in(now.year.into(), now.month.into());
        return (today, today + i64::from(last) - i64::from(now.day));
    }
    match crate::when::details(text, now, false).day {
        Some(day) => (day, day),
        None => (today, today + 7),
    }
}

/// Přečte kalendář pro dny z věty, i když ji poznal až model.
pub fn read_days(text: &str, tools: &Tools, now: Now) -> Option<Local> {
    let (from, to) = days(text, now);
    Some(read_range(from, to, tools, now))
}

/// Výpis událostí jednoho dne nebo jen těch opakovaných.
pub(super) fn list(asked: &Listing, text: &str, tools: &Tools, now: Now) -> Option<Local> {
    if !asked.repeating {
        return match asked.day {
            Some(day) => Some(read_range(day, day, tools, now)),
            None => read_days(text, tools, now),
        };
    }
    let mut items = match asked.day {
        Some(day) => tools.events(day, day, now),
        None => tools.items(Kind::Event, now),
    };
    items.retain(|item| item.entry.repeats.is_some());
    let (many, one) = match plain(text).iter().any(|w| w.starts_with("schuz")) {
        true => (Text("schůzky", "meetings"), Text("schůzku", "meetings")),
        false => (Text("události", "events"), Text("událost", "events")),
    };
    let (many, one) = (many.now(), one.now());
    let said = match asked.day {
        _ if !items.is_empty() => {
            let said = items.iter().map(|i| i.said.clone()).collect();
            reminders::enumerate(&say!("Pravidelné {many}", "Repeating {many}"), said)
        }
        Some(day) => nothing_on(
            day,
            &say!("žádnou pravidelnou {one}", "repeating {one}"),
            now,
        ),
        None => say!("Pravidelné {many} nemáte.", "You have no repeating {many}."),
    };
    items.truncate(reminders::SPOKEN);
    Some(Local::Events { said, items })
}

fn read_range(from: i64, to: i64, tools: &Tools, now: Now) -> Local {
    let mut said = tools.agenda.spoken(from, to, now);
    let mut items = tools.events(from, to, now);
    // Víc jich `Agenda::spoken` nevyjmenuje.
    items.truncate(12);
    let reminders = tools.reminders.on(from, to);
    let reminders: Vec<String> = reminders
        .into_iter()
        .filter(|(at, _)| *at > now.stamp())
        .take(8)
        .map(|(at, what)| {
            let day = match from == to {
                true => String::new(),
                false => format!("{} ", day_words(at.div_euclid(DAY), now)),
            };
            let time = Now::from_stamp(at).time();
            say!("{day}v {time} {what}", "{day}at {time} {what}")
        })
        .collect();
    if !reminders.is_empty() {
        let list = reminders.join("; ");
        said += &say!(" Připomínky: {list}.", " Reminders: {list}.");
    }
    Local::Events { said, items }
}

/// Ptá se věta na jiný den než dnešek a ne přímo na připomínky?
pub fn is_about_other_day(text: &str, now: Now) -> bool {
    let words = plain(text);
    let has = |lead: &str| words.iter().any(|w| w.starts_with(lead));
    let day = crate::when::details(text, now, false).day;
    !has("pripom")
        && (has("tid") || has("vikend") || day.is_some_and(|d| d != now.stamp().div_euclid(DAY)))
}

/// „Co mám v sobotu“ řečené v sobotu. Samotné připomínky by zamlčely kalendář a úkoly.
pub fn is_about_today(text: &str, now: Now) -> bool {
    let words = plain(text);
    let day = crate::when::details(text, now, false).day;
    words.iter().any(|w| w == "co")
        && !words.iter().any(|w| w.starts_with("pripom"))
        && day == Some(now.stamp().div_euclid(DAY))
}

pub(super) fn agenda(text: &str, tools: &Tools, now: Now) -> Option<Local> {
    let mut words = plain(text);
    let lead = words
        .iter()
        .take_while(|w| {
            [
                "luno", "luna", "hej", "prosim", "a", "tak", "muzes", "mi", "",
            ]
            .contains(&w.as_str())
        })
        .count();
    words.drain(..lead);
    let has = |any: &[&str]| words.iter().any(|w| any.iter().any(|a| w.starts_with(a)));
    let first = words.first()?.as_str();
    if words.len() > 40 || first.starts_with("ne") || has(&["pripomen", "upozorn", "ukol"]) {
        return None;
    }
    let calendar = has(&["kalendar"]);
    let event = words.iter().any(|w| is_event(w));
    let joined = format!(" {} ", words.join(" "));
    let said = |any: &[&str]| any.iter().any(|a| joined.contains(&format!(" {a} ")));

    if calendar && has(&["export", "stahn"]) || said(&["uloz kalendar", "dej kalendar do souboru"])
    {
        return Some(Local::Do(Action::Calendar(Ask::Export)));
    }
    // „Přidej do kalendáře zítra v devět poradu“, „naplánuj schůzku s Petrem“
    let adds = ADD.contains(&first);
    if (adds && event && words.iter().take(4).any(|w| is_event(w)))
        || (said(&["do kalendare"]) && words.iter().any(|w| ADD.contains(&w.as_str())))
    {
        return new_event(text, now);
    }
    let about = |from: usize| {
        let rest: Vec<&str> = text.split_whitespace().skip(lead + from).collect();
        let (timing, rest) = timing(&rest.join(" "), now);
        let rest = rest.iter().filter(|w| {
            let w = normalize(w).concat();
            ![
                "z",
                "ze",
                "v",
                "kalendare",
                "kalendari",
                "udalost",
                "tu",
                "mi",
                "prosim",
                "jen",
                "tuhle",
            ]
            .contains(&w.as_str())
        });
        let rest: Vec<&str> = rest.map(String::as_str).collect();
        (timing, tidy(&rest))
    };
    // Bez slova „kalendář“ nebo „schůzka“ jen to, co v kalendáři opravdu je.
    let known = |name: &str| !tools.agenda.find(name, now).is_empty();
    if ["zrus", "smaz", "vimaz", "odeber"].contains(&first) {
        let (timing, name) = about(1);
        if name.is_empty() || !(calendar || event || known(&name)) {
            return None;
        }
        let day = match timing {
            Timing::At(slot) => Some(slot.day),
            _ => None,
        };
        return Some(Local::Do(Action::Calendar(Ask::Remove(name, day))));
    }
    if ["presun", "preloz", "posun", "odloz"].contains(&first) {
        let (timing, name) = about(1);
        let Timing::At(slot) = timing else {
            return None;
        };
        let known = known(&name) || (event && !name.is_empty());
        return known.then_some(Local::Do(Action::Calendar(Ask::Move(name, slot))));
    }
    // „Mám v pátek volno?“, „kdy mám zítra volno“
    if said(&["volno"]) && said(&["mam", "mame"]) && ["mam", "mame", "kdy", "kdi"].contains(&first)
    {
        let found = crate::when::details(text, now, false);
        let clock = match found.found {
            crate::when::Found::At(at) if found.timed => Some(at.at.rem_euclid(DAY)),
            _ => None,
        };
        let today = now.stamp().div_euclid(DAY);
        return read(tools.agenda.free(found.day.unwrap_or(today), clock, now));
    }
    if ["kdy", "kdi"].contains(&first)
        && [
            "mam", "mame", "jdu", "jdeme", "jedu", "jedeme", "zacina", "je",
        ]
        .contains(&words.get(1)?.as_str())
    {
        let skip = 2 + usize::from(words.get(2).is_some_and(|w| w == "jit" || w == "jet"));
        let name: Vec<&str> = text.split_whitespace().skip(lead + skip).collect();
        let name: Vec<&str> = name
            .into_iter()
            .filter(|w| {
                !["k", "ke", "na", "do", "ta", "tu"].contains(&normalize(w).concat().as_str())
            })
            .collect();
        let hits = tools.agenda.find(&tidy(&name), now);
        if let Some(item) = hits.first() {
            let day = day_words(item.start.div_euclid(DAY), now);
            let time = match item.all_day {
                true => String::new(),
                false => {
                    let time = Now::from_stamp(item.start).time();
                    say!(" v {time}", " at {time}")
                }
            };
            let title = item.title();
            return read(say!(
                "{title} máte {day}{time}.",
                "You have {title} {day}{time}."
            ));
        }
        if !(calendar || event) {
            return None;
        }
        let name = tidy(&name);
        return read(say!(
            "V kalendáři „{name}“ nevidím.",
            "I do not see “{name}” in the calendar."
        ));
    }
    let asks = [
        "co", "jake", "jaki", "jaka", "mam", "mame", "precti", "ukaz", "kolik", "je", "vipis",
    ]
    .contains(&first);
    let is_order = ["precti", "ukaz", "vipis"].contains(&first);
    let plans = said(&["v planu", "na programu", "za program"]);
    let other = is_about_other_day(text, now);
    // Dnešek má vlastní přehled i s počasím a úkoly.
    if asks && (calendar || event && (said(&["mam", "mame"]) || is_order))
        || first == "co" && other && (plans || said(&["me ceka", "nas ceka"]))
    {
        return read_days(text, tools, now);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{tools::tests::fake_tools, when::tests::now};

    /// Dnes je středa 23. prosince 2026, 10:00.
    fn said(text: &str, tools: &Tools) -> String {
        match agenda(text, tools, now()) {
            None => "nic".into(),
            Some(Local::Private { said, .. } | Local::Events { said, .. }) => said,
            Some(Local::AskWhen { question, sentence }) => format!("{question} [{sentence}]"),
            Some(Local::Do(Action::Calendar(ask))) => match ask {
                Ask::Add(e) => format!(
                    "+ {} | {}{}",
                    e.nazev,
                    &Now::from_stamp(e.zacatek).written()[5..16],
                    if e.cely_den { " den" } else { "" }
                ),
                Ask::Remove(name, day) => format!("- {name} | {}", day.is_some()),
                Ask::Move(name, slot) => {
                    format!(
                        "> {name} | {}",
                        &Now::from_stamp(slot.start()).written()[5..16]
                    )
                }
                Ask::Shift(name, by, _) => format!("> {name} | o {by}"),
                Ask::Export => "soubor".into(),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn calendar_sentences_are_understood() {
        let (tools, _) = fake_tools("kalendar-vety");
        for (text, expected) in [
            (
                "přidej do kalendáře schůzku s Petrem v úterý ve dvě",
                "+ Schůzka s Petrem | 12-29 14:00",
            ),
            (
                "přidej do kalendáře nájem každého patnáctého",
                "Tohle opakování neumím, jen každý den, týden, měsíc nebo rok. Na kdy to má být? \
                 [přidej do kalendáře Nájem]",
            ),
            (
                "Luno, zapiš mi do kalendáře zubaře na pátek v deset.",
                "+ Zubař | 12-25 10:00",
            ),
            (
                "v pondělí od devíti do jedenácti mám poradu, dej to do kalendáře",
                "+ Porada | 12-28 09:00",
            ),
            (
                "naplánuj schůzku s Janou zítra v půl třetí",
                "+ Schůzka s Janou | 12-24 14:30",
            ),
            (
                "dej do kalendáře dovolenou od 28. do 30. prosince",
                "+ Dovolená | 12-28 00:00 den",
            ),
            (
                "přidej do kalendáře schůzku s Petrem",
                "Na kdy to má být? [přidej do kalendáře Schůzka s Petrem]",
            ),
            (
                "přidej do kalendáře Schůzka s Petrem zítra v osm",
                "+ Schůzka s Petrem | 12-24 08:00",
            ),
            ("zruš schůzku s Petrem", "- schůzku s Petrem | false"),
            ("smaž z kalendáře zubaře", "- zubaře | false"),
            ("zruš v pondělí poradu", "- poradu | true"),
            (
                "přesuň schůzku s Petrem na pátek v deset",
                "> schůzku s Petrem | 12-25 10:00",
            ),
            ("exportuj kalendář", "soubor"),
            ("co mám v kalendáři zítra", "Zítra v kalendáři nic nemáte."),
            (
                "jaké mám schůzky tento týden",
                "V té době v kalendáři nic nemáte.",
            ),
            (
                "mám něco v kalendáři v pátek?",
                "Pozítří v kalendáři nic nemáte.",
            ),
            ("co mám zítra v plánu", "Zítra v kalendáři nic nemáte."),
            ("mám v pátek volno?", "Pozítří máte volno."),
            (
                "kdy mám schůzku s Petrem",
                "V kalendáři „schůzku s Petrem“ nevidím.",
            ),
            // Tohle kalendář není.
            ("přidej úkol poslat výkaz", "nic"),
            ("připomeň mi zítra v osm schůzku", "nic"),
            ("kdy mám narozeniny", "nic"),
            ("kdy je svátek práce", "nic"),
            ("zruš budík", "nic"),
            ("co mám v plánu", "nic"),
            ("co mám dnes v plánu", "nic"),
            ("co je to porada", "nic"),
            ("posuň okno doprava", "nic"),
            ("dej to nahlas", "nic"),
            ("poraď mi s večeří", "nic"),
            ("nepřidávej nic do kalendáře", "nic"),
            ("otevři kalendář", "nic"),
        ] {
            assert_eq!(said(text, &tools), expected, "{text}");
        }
    }

    #[test]
    fn another_day_tells_reminders_too() {
        use crate::when::Repeat;
        let (tools, _) = fake_tools("agenda-pripominky");
        let today = now().stamp().div_euclid(DAY);
        let add = |day: i64, what: &str, repeat| {
            let at = (today + day) * DAY + 9 * 3600;
            tools.reminders.add(at, what, repeat, false, now()).unwrap();
        };
        add(1, "zubař", Repeat::Jednou);
        add(2, "léky", Repeat::Denne);
        let said = |text: &str| match read_days(text, &tools, now()).unwrap() {
            Local::Events { said, .. } => said,
            other => panic!("{other:?}"),
        };
        let tomorrow = said("co mám zítra");
        assert!(
            tomorrow.ends_with("Připomínky: v 9:00 zubař."),
            "{tomorrow}"
        );
        let later = said("co mám pozítří");
        assert!(later.ends_with("Připomínky: v 9:00 léky."), "{later}");
        assert!(is_about_other_day("co mám pozítří", now()));
        assert!(!is_about_other_day("co mě dnes čeká", now()));
        assert!(!is_about_other_day("jaké připomínky mám na zítra", now()));
        assert!(is_about_today("co mám ve středu", now()));
        assert!(is_about_today("co mám dneska", now()));
        assert!(!is_about_today("co mám ve čtvrtek", now()));
        assert!(!is_about_today("jaké mám připomínky", now()));
        assert!(!is_about_today("co mi máš dnes připomenout", now()));
    }

    #[test]
    fn asked_days_are_counted() {
        let today = now().stamp().div_euclid(DAY);
        for (text, from, to) in [
            ("co mám tento týden", 0, 4),
            ("co mám příští týden v kalendáři", 5, 11),
            ("co mám o víkendu v kalendáři", 3, 4),
            ("co mám v kalendáři v lednu", 0, 7),
            ("co mám v kalendáři v pondělí", 5, 5),
        ] {
            assert_eq!(days(text, now()), (today + from, today + to), "{text}");
        }
    }
}
