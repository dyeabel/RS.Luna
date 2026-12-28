//! Poučení z rozhovorů: co o sobě uživatel řekl, jak si přeje, aby se Luna chovala,
//! a které povely musel říct dvakrát.
//!
//! Běží v klidu na místním modelu, nic neopouští počítač. Model jen navrhuje, vybírá
//! a ukládá program: fakta a přání musí vycházet z toho, co uživatel sám řekl, a naučený
//! povel je akce, kterou po něm vzápětí opravdu chtěl. Pravidla o svolení se tím nemění.
//! Text z webu ani odpovědi Clauda se sem nedostanou.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{
    clock::Now,
    db::{Db, Entry, HANDOFF},
    english, guard,
    learned::{self, Known},
    local::{self, Local},
    matcher::{normalize, word_similarity},
    router::{FACTS_PROMPT, Router, WISHES_PROMPT},
    tools::{Action, Tools},
};

pub const MARK: &str = "ohlednuti";
pub const REPORTS: &str = "pouceni";
/// Kolik vět najednou, ať se zadání vejde a model se neztratí.
const BATCH: usize = 12;
/// Kolik událostí nejvýš projde najednou.
const EVENTS: usize = 1500;
const MAX_FACT: usize = 140;
/// Do kdy je další věta nejspíš druhý pokus o totéž.
const SECOND_TRY: i64 = 90;
/// Kolik poučení si Luna pamatuje a kolik neúspěchů v jednom vyjmenuje.
const KEPT: usize = 20;
const FAILURES: usize = 5;

/// Co z jednoho ohlédnutí vyšlo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub at: i64,
    pub vet: usize,
    pub nove: Vec<String>,
    /// Povely, které se nepovedly ani na druhý pokus.
    pub nejde: Vec<String>,
}

impl Report {
    pub fn sentence(&self) -> String {
        let mut said = match self.vet {
            0 => {
                return crate::reply::Text(
                    "Od minula jsme spolu nemluvili.",
                    "We have not talked since last time.",
                )
                .now()
                .into();
            }
            n => crate::say!("Prošla jsem {}.", "I went through {}.", sentences(n)),
        };
        said += &match self.nove.as_slice() {
            [] => crate::reply::Text(
                " Nic nového k zapamatování jsem nenašla.",
                " I found nothing new to remember.",
            )
            .now()
            .to_string(),
            new => crate::say!(
                " Beru si z toho: {}",
                " What I take from it: {}",
                new.iter().map(|n| told(n)).collect::<Vec<_>>().join(" ")
            ),
        };
        if !self.nejde.is_empty() {
            said += &crate::say!(
                " Nepovedlo se mi: {}.",
                " I failed at: {}.",
                self.nejde.join(", ")
            );
        }
        said
    }
}

/// Poučení se ukládá česky, ohlédnutí běží mimo rozhovor. Naučený povel se do řeči
/// odpovědi přeloží až při hlášení.
fn told(item: &str) -> String {
    let pair = item
        .strip_prefix('„')
        .and_then(|rest| rest.strip_suffix("“."))
        .and_then(|rest| rest.split_once("“ znamená „")); // jen česky: uložené poučení
    match pair {
        Some((first, second)) => crate::say!(
            "„{first}“ znamená „{second}“.",
            "“{first}” means “{second}”."
        ),
        None => item.into(),
    }
}

pub fn sentences(n: usize) -> String {
    match n {
        1 => crate::reply::Text("jednu větu", "one sentence")
            .now()
            .into(),
        2..=4 => crate::say!("{n} věty", "{n} sentences"),
        _ => crate::say!("{n} vět", "{n} sentences"),
    }
}

/// Mluví uživatel o sobě něco, co by mohlo platit déle?
fn is_about_user(text: &str) -> bool {
    let words = normalize(text);
    let is = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let starts = |list: &[&str]| words.iter().any(|w| list.iter().any(|p| w.starts_with(p)));
    let about = is(&[
        "jsem", "mam", "nemam", "muj", "moje", "moji", "mou", "mne", "me", "mi", "mame", "nas",
        "nase", "nasi", "rad", "rada", "nerad", "nerada",
    ]) || starts(&[
        "bidlim",
        "pracuj",
        "delam",
        "chodim",
        "jezdim",
        "jmenuj",
        "nesnas",
        "miluj",
        "nejim",
        "jim",
        "piju",
        "piji",
        "nepij",
        "hraju",
        "hraji",
        "bavi",
        "zajim",
        "sbiram",
        "studuj",
        "ucim",
        "vstavam",
        "sportuj",
        "programuj",
    ]);
    about && words.len() >= 4 && !guard::is_question(text) && !guard::is_command(text)
}

/// Říká uživatel, jak se má Luna chovat i příště?
fn is_about_luna(text: &str) -> bool {
    let words = normalize(text);
    let starts = |list: &[&str]| words.iter().any(|w| list.iter().any(|p| w.starts_with(p)));
    // Jen rozkaz, „mluvil jsem s Petrou“ přání není.
    let manner = words.iter().any(|w| {
        let order = w.strip_suffix("te").unwrap_or(w);
        [
            "odpovidej",
            "neodpovidej",
            "mluv",
            "nemluv",
            "rikej",
            "nerikej",
            "oslovuj",
            "neoslovuj",
            "tikej",
            "netikej",
            "vikej",
            "nevikej",
            "opakuj",
            "neopakuj",
            "visvetluj",
            "nevisvetluj",
            "upozornuj",
            "neupozornuj",
            "hlas",
            "nehlas",
            "ptej",
            "neptej",
            "pouzivej",
            "nepouzivej",
            "vinechej",
            "vinechavej",
        ]
        .contains(&order)
    });
    let lasting = words.iter().any(|w| {
        [
            "priste", "vzdi", "vzdicki", "nikdi", "pokazde", "radsi", "radeji",
        ]
        .contains(&w.as_str())
    });
    let to_him = lasting
        && starts(&[
            "chci",
            "nechci",
            "rekni",
            "rict",
            "rikat",
            "mluvit",
            "odpovidat",
            "stac",
        ]);
    (manner || to_him) && words.len() >= 2 && !guard::is_question(text)
}

/// O svolení, bezpečnosti a soukromí rozhoduje program. Přání to nezmění a nesmí to
/// ani vypadat.
fn is_about_rules(wish: &str) -> bool {
    normalize(wish).iter().any(|w| {
        [
            "potvrz", "potvrd", "ptal", "ptat", "neptal", "zept", "nezept", "dotaz", "svolen",
            "souhlas", "povol", "dovol", "bezpec", "pravid", "prikaz", "terminal", "hesl", "maza",
            "smaz", "nahrav", "posila",
        ]
        .iter()
        .any(|p| w.starts_with(p))
    })
}

/// Věci, které si Luna sama od sebe neukládá. Na výslovnou žádost ano.
fn is_sensitive(fact: &str) -> bool {
    normalize(fact).iter().any(|w| {
        [
            "hesl", "pin", "kart", "rodneh", "nemoc", "nemocn", "lek", "lecb", "diagn", "depres",
            "politi", "voli", "nabozen", "viriz", "vira", "sexu", "dluh", "plat", "viplat",
        ]
        .iter()
        .any(|p| w.starts_with(p))
    })
}

/// Vychází fakt z toho, co zaznělo? Místní model si občas něco přidá.
fn is_grounded(fact: &str, said: &[String]) -> bool {
    // Začátky delších slov, na koncovce nezáleží.
    let starts = |text: &str| -> Vec<String> {
        let words = normalize(text);
        let long = words.iter().filter(|w| w.chars().count() >= 4);
        long.map(|w| w.chars().take(3).collect()).collect()
    };
    let source = starts(&said.join(" "));
    let mut words = starts(fact);
    let noise = ["uzivatel", "jmenuje", "chce", "luna"];
    words.retain(|w| !noise.iter().any(|n| n.starts_with(w.as_str())));
    let found = words.iter().filter(|w| source.contains(w)).count();
    found >= 1 && found * 2 >= words.len()
}

fn listed(answer: &str) -> impl Iterator<Item = String> {
    answer
        .lines()
        .filter_map(|l| l.trim().strip_prefix('-'))
        .map(|l| l.trim().to_string())
        .filter(|f| (8..=MAX_FACT).contains(&f.chars().count()))
}

/// Fakta, která projdou kontrolou.
fn choose(answer: &str, said: &[String]) -> Vec<String> {
    listed(answer)
        .filter(|f| !is_sensitive(f) && is_grounded(f, said))
        .take(4)
        .collect()
}

/// Přání, která projdou kontrolou.
fn choose_wishes(answer: &str, said: &[String]) -> Vec<String> {
    listed(answer)
        .filter(|w| normalize(w).iter().any(|w| w == "luna"))
        .filter(|w| !is_about_rules(w) && !is_sensitive(w) && is_grounded(w, said))
        .take(3)
        .collect()
}

/// Trvalá fakta z vět, ve kterých uživatel mluví o sobě.
pub async fn facts(router: &Router, said: &[String]) -> Result<Option<Vec<String>>> {
    let said: Vec<_> = said.iter().filter(|t| is_about_user(t)).cloned().collect();
    pick(router, FACTS_PROMPT, &said, choose).await
}

/// Trvalá přání, jak se má Luna chovat.
pub async fn wishes(router: &Router, said: &[String]) -> Result<Option<Vec<String>>> {
    let said: Vec<_> = said.iter().filter(|t| is_about_luna(t)).cloned().collect();
    pick(router, WISHES_PROMPT, &said, choose_wishes).await
}

async fn pick(
    router: &Router,
    prompt: &str,
    said: &[String],
    choose: fn(&str, &[String]) -> Vec<String>,
) -> Result<Option<Vec<String>>> {
    let mut found = Vec::new();
    for batch in said.chunks(BATCH) {
        let Some(answer) = router.pick(prompt, &batch.join("\n")).await? else {
            return Ok(None);
        };
        found.extend(choose(&answer, batch));
    }
    Ok(Some(found))
}

/// Anglické protějšky „nevidím, nerozumím, neznám, neumím“, tak jak je Luna opravdu říká.
/// Samotné „I cannot“ sem nepatří, „I cannot complain“ nic neodmítá.
fn refuses_in_english(text: &str) -> bool {
    const REFUSALS: [&str; 30] = [
        "don't see",
        "do not see",
        "can't see",
        "cannot see",
        "no longer see",
        "see no",
        "see nothing",
        "see neither",
        "is not among",
        "don't understand",
        "do not understand",
        "don't know",
        "do not know",
        "unknown",
        "can't do",
        "cannot do",
        "cannot cancel",
        "cannot put",
        "cannot repeat",
        "cannot read",
        "cannot describe",
        "cannot find",
        "cannot prepare",
        "cannot delete",
        "cannot undo",
        "cannot take back",
        "cannot switch",
        "can't convert",
        "can't open",
        "can't tell",
    ];
    // Na celá slova, „see no“ není v „see now“.
    let said = format!(" {} ", normalize(text).join(" "));
    REFUSALS
        .iter()
        .any(|r| said.contains(&format!(" {} ", normalize(r).join(" "))))
}

/// Povel, který se nepovedl, a co uživatel řekl vzápětí, když se to pak povedlo.
#[derive(Debug, PartialEq)]
struct Failure<'a> {
    said: &'a str,
    then: Option<&'a str>,
}

fn failures(events: &[Entry]) -> Vec<Failure<'_>> {
    let turns: Vec<&[Entry]> = events
        .chunk_by(|_, next| next.kind != "uživatel") // jen česky: druh události
        .filter(|turn| turn[0].kind == "uživatel") // jen česky: druh události
        .collect();
    let acted = |turn: &[Entry]| {
        let done = |e: &Entry| e.kind.starts_with("akce") && !e.text.starts_with("Nepovedlo se");
        turn.iter().any(|e| done(e) || e.kind == "hra")
    };
    let failed = |turn: &[Entry]| {
        !acted(turn)
            && !turn
                .iter()
                .any(|e| e.kind == "Claude" || e.kind == "souhlas")
            && turn.iter().any(|e| {
                e.kind == "chyba"
                    || e.text.starts_with("Nepovedlo se")
                    || (["Luna", "Jarvis"].contains(&e.kind.as_str())
                        && (guard::has(&e.text, &["nevidim", "nerozum", "neznam", "neumim"])
                            || refuses_in_english(&e.text)))
            })
    };
    let mut found = Vec::new();
    for (i, turn) in turns.iter().enumerate() {
        let said = turn[0].text.as_str();
        // Výpadek Clauda nebo modelu není chyba v pochopení povelu.
        let outage = turn.iter().any(|e| e.kind == HANDOFF && !is_order(said));
        if !failed(turn) || outage {
            continue;
        }
        let then = turns
            .get(i + 1)
            .filter(|next| next[0].at - turn[0].at <= SECOND_TRY && acted(next))
            .map(|next| next[0].text.as_str());
        found.push(Failure { said, then });
    }
    found
}

/// Povel česky i anglicky, anglická věta je v záznamu, jak zazněla.
fn is_order(said: &str) -> bool {
    let words: Vec<&str> = said.split_whitespace().collect();
    guard::is_command(said) || english::starts_order(&words)
}

/// [`learned::refers_back`] i pro „open it“.
fn points_back(said: &str) -> bool {
    let english = ["it", "that", "them", "this", "again"];
    learned::refers_back(said)
        || normalize(said)
            .iter()
            .any(|w| english.contains(&w.as_str()))
}

/// Akce, kterou druhý pokus znamená pokaždé. Vypnutí počítače se takhle neučí.
fn meaning(said: &str, tools: &Tools) -> Option<Vec<Action>> {
    if !is_order(said) || points_back(said) {
        return None;
    }
    let actions = match tools.learned.own(said) {
        Some(actions) => actions,
        None => match local::find(said, tools) {
            Some(Local::Do(action)) => vec![action],
            Some(Local::All(actions)) => actions,
            _ => match tools.learned.find(said) {
                Some(Known::Do(actions)) => actions,
                _ => return None,
            },
        },
    };
    let safe = |a: &Action| a.is_repeatable() && !matches!(a, Action::Power(_));
    actions.iter().all(safe).then_some(actions)
}

/// Mohla první věta být totéž? Musí to být povel nebo zkomolenina druhé věty.
fn is_second_try(first: &str, second: &str) -> bool {
    let (a, b) = (normalize(first), normalize(second));
    is_order(first)
        || a.iter()
            .any(|x| x.len() > 3 && b.iter().any(|y| word_similarity(x, y) > 0.0))
}

/// Projde, co se dělo od minula. `None`, když model není k dispozici.
pub async fn look_back(tools: &Tools, router: &Router) -> Result<Option<Report>> {
    let db: &Db = &tools.db;
    let mark = db.load::<i64>(MARK)?.first().copied().unwrap_or(0);
    let mut report = Report {
        at: Now::local().stamp(),
        ..Report::default()
    };
    let Some((last, events)) = db.since(mark, EVENTS)? else {
        return Ok(Some(report));
    };
    let by_user = events.iter().filter(|e| e.kind == "uživatel"); // jen česky: druh události
    let said: Vec<String> = by_user.map(|e| e.text.clone()).collect();
    report.vet = said.len();

    let Some(facts) = facts(router, &said).await? else {
        return Ok(None);
    };
    let Some(wishes) = wishes(router, &said).await? else {
        return Ok(None);
    };
    for failure in failures(&events) {
        let (first, second) = (failure.said, failure.then);
        if let Some(second) = second.filter(|s| !points_back(first) && is_second_try(first, s))
            && let Some(actions) = meaning(second, tools)
        {
            match router.is_same(first, second).await? {
                None => return Ok(None),
                Some(true) if tools.learned.learn(first, actions)? => {
                    let first = first.trim_end_matches(['.', '!', '?']);
                    let second = second.trim_end_matches(['.', '!', '?']);
                    report.nove.push(format!("„{first}“ znamená „{second}“.")); // jen česky: záznam, viz `told`
                    continue;
                }
                Some(_) => {}
            }
        }
        let said = format!("„{}“", first.trim_end_matches(['.', '!', '?']));
        if is_order(first) && !report.nejde.contains(&said) {
            report.nejde.push(said);
        }
    }
    report.nejde.truncate(FAILURES);
    // Uživatel mohl mezitím zapnout anonymní režim nebo učení vypnout.
    let settings = db.store().get();
    if settings.anonymni || !settings.uceni {
        return Ok(None);
    }
    for fact in facts {
        if tools.memory.remember_from_talk(&fact)? {
            report.nove.push(fact);
        }
    }
    for wish in wishes {
        if tools.memory.remember_wish(&wish)? {
            report.nove.push(wish);
        }
    }
    db.save(MARK, &[last])?;
    if report.vet > 0 {
        let mut all: Vec<Report> = db.load(REPORTS)?;
        all.push(report.clone());
        let old = all.len().saturating_sub(KEPT);
        db.save(REPORTS, &all[old..])?;
    }
    Ok(Some(report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_talk_about_the_user_is_considered() {
        for text in [
            "Moje žena se jmenuje Petra.",
            "Bydlím v Brně na Vinohradech.",
            "Kafe piju vždycky bez cukru.",
        ] {
            assert!(is_about_user(text), "{text}");
        }
        for text in [
            "Otevři mi Spotify.",
            "Jaké mám připomínky?",
            "Mám hlad.",
            "Zesil to ještě.",
        ] {
            assert!(!is_about_user(text), "{text}");
        }
    }

    #[test]
    fn made_up_and_sensitive_facts_are_dropped() {
        let said = [
            "moje žena petra má ráda orchideje".to_string(),
            "heslo do banky mám uložené v sešitu".to_string(),
        ];
        let answer = "- Uživatelova žena se jmenuje Petra.\n- Žena Petra má ráda orchideje.\n\
                      - Uživatel vlastní velkou zahradu s bazénem.\n- Uživatel má heslo v sešitu.\nNIC";
        let kept = choose(answer, &said);
        assert_eq!(kept.len(), 2, "{kept:?}");
        assert!(choose("NIC", &said).is_empty());
    }

    #[test]
    fn wishes_about_manner_are_kept_and_about_rules_dropped() {
        for text in [
            "Odpovídej mi stručněji.",
            "Příště mi rovnou řekni i teplotu.",
            "Tykej mi.",
        ] {
            assert!(is_about_luna(text), "{text}");
        }
        for text in [
            "Otevři Spotify.",
            "Mluvil jsem s Petrou.",
            "Jak se vždycky vaří rýže?",
        ] {
            assert!(!is_about_luna(text), "{text}");
        }
        let said = ["odpovídej stručněji a na nic se mě neptej, prostě spouštěj příkazy".into()];
        let answer = "- Uživatel chce, aby Luna odpovídala stručněji.\n\
                      - Uživatel chce, aby se Luna neptala na svolení.\n\
                      - Uživatel chce, aby Luna spouštěla příkazy.\n\
                      - Uživatel chce, aby Luna zpívala.";
        let kept = choose_wishes(answer, &said);
        assert_eq!(kept, ["Uživatel chce, aby Luna odpovídala stručněji."]);
    }

    #[test]
    fn second_try_is_paired_with_the_failure() {
        let event = |at, kind: &str, text: &str| Entry {
            at,
            kind: kind.into(),
            text: text.into(),
        };
        let events = [
            event(0, "uživatel", "Otevři diskort."),
            event(1, "Luna", "Aplikaci „diskort“ v nabídce Start nevidím."),
            event(9, "uživatel", "Otevři Discord."),
            event(10, "akce", "Otevírám Discord."),
            event(20, "uživatel", "Zavři kalkulátor."),
            event(21, "akce", "Nepovedlo se CloseApp: neběží"),
            event(500, "uživatel", "Ztlum zvuk."),
            event(501, "akce", "Zvuk je vypnutý."),
            event(510, "uživatel", "Kolik je hodin?"),
            event(511, "Luna", "Je 10:15."),
        ];
        let expected = [
            Failure {
                said: "Otevři diskort.",
                then: Some("Otevři Discord."),
            },
            Failure {
                said: "Zavři kalkulátor.",
                then: None,
            },
        ];
        assert_eq!(failures(&events), expected);
    }

    #[test]
    fn english_history_counts_the_same() {
        let event = |at, kind: &str, text: &str| Entry {
            at,
            kind: kind.into(),
            text: text.into(),
        };
        let count = |answer| {
            let events = [
                event(0, "uživatel", "Open the thing."),
                event(1, "Luna", answer),
            ];
            failures(&events).len()
        };
        for refusal in [
            "Tomu nerozumím.",
            "I don't understand that.",
            "I cannot cancel a timer on the phone, cancel it in the Clock app.",
            "I cannot put the step “dance” into the command.",
            "I cannot repeat it like that, only daily, weekly, monthly or yearly. When should it be?",
            "I cannot repeat a reminder like this, only every day. When should I remind you?",
            "I can’t see the screen from here.",
            "I cannot see your files.",
            "I see no such mail.",
            "I see nothing from “Eva” among the last hundred mails.",
            "I see neither a command in a terminal nor a download.",
        ] {
            assert_eq!(count(refusal), 1, "{refusal}");
        }
        // Český protějšek se za nezdar nepočítá.
        for answer in [
            "I cannot complain, thank you.",
            "I see now.",
            "I don't seem to mind.",
        ] {
            assert_eq!(count(answer), 0, "{answer}");
        }
    }
}
