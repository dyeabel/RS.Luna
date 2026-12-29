//! Co dostal Claude a proč. Uživatel podle toho pozná, co by šlo vyřídit na počítači.
//!
//! Počítá se ze záznamu, který nikam neodchází.

use anyhow::Result;

use crate::{
    clock::{DAY, Now},
    db::{Db, HANDOFF},
    matcher::normalize,
    reply::Text,
};

/// Kolik týdnů zpátky přehled v okně ukazuje.
pub const WEEKS: usize = 4;
/// Kolik různých vět se u důvodu ukáže.
const EXAMPLES: usize = 3;
/// Delší příklad by se špatně poslouchal i četl.
const SHOWN: usize = 90;

#[derive(Debug, PartialEq)]
pub enum Advice {
    /// Povel jde naučit větou „když řeknu…“.
    Teach,
    Note(Text),
}

#[derive(Debug, PartialEq)]
pub struct Reason {
    pub why: String,
    pub count: usize,
    /// Věty a kolikrát zazněly, nejčastější a potom nejnovější napřed.
    pub examples: Vec<(String, usize)>,
}

#[derive(Debug, PartialEq)]
pub struct Overview {
    pub sentences: usize,
    pub total: usize,
    /// Kolik procent vět dostal Claude po týdnech, nejstarší první. `None` = nic nezaznělo.
    pub weeks: Vec<Option<usize>>,
    /// Nejčastější důvody napřed.
    pub reasons: Vec<Reason>,
}

pub fn overview(db: &Db, now: Now, weeks: usize) -> Result<Overview> {
    let all = db.asked_since(now.stamp() - weeks as i64 * 7 * DAY)?;
    let mut said = vec![(0, 0); weeks];
    let mut reasons: Vec<Reason> = Vec::new();
    for entry in &all {
        let ago = (now.stamp() - entry.at).max(0) / (7 * DAY);
        let week = &mut said[weeks - 1 - (ago as usize).min(weeks - 1)];
        if entry.kind != HANDOFF {
            week.0 += 1;
            continue;
        }
        week.1 += 1;
        let (why, text) = entry.text.split_once(": ").unwrap_or((&entry.text, ""));
        let i = reasons.iter().position(|r| r.why == why);
        let i = i.unwrap_or_else(|| {
            reasons.push(Reason {
                why: why.into(),
                count: 0,
                examples: Vec::new(),
            });
            reasons.len() - 1
        });
        let reason = &mut reasons[i];
        reason.count += 1;
        let words = normalize(text);
        match reason
            .examples
            .iter_mut()
            .find(|(t, _)| normalize(t) == words)
        {
            Some((_, n)) => *n += 1,
            None if words.is_empty() => {}
            None => reason.examples.push((text.into(), 1)),
        }
    }
    for reason in &mut reasons {
        reason.examples.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        reason.examples.truncate(EXAMPLES);
    }
    reasons.sort_by_key(|r| std::cmp::Reverse(r.count));
    let share =
        |(said, claude): &(usize, usize)| (*said > 0).then(|| (claude * 100 / said).min(100));
    Ok(Overview {
        sentences: said.iter().map(|(n, _)| n).sum(),
        total: said.iter().map(|(_, n)| n).sum(),
        weeks: said.iter().map(share).collect(),
        reasons,
    })
}

/// Co s tím jde udělat, aby to příště Claude dostat nemusel.
// jen česky: klíče jsou důvody ze záznamu, rady mají obě řeči
pub fn advice(why: &str) -> Option<Advice> {
    Some(match why {
        "nejasný povel"
        | "složitější povel"
        | "víc úkolů najednou"
        | "aplikaci v nabídce Start nevidím" => Advice::Teach,
        "potřebuje internet nebo víc kroků" => Advice::Note(Text(
            "Čerstvé zprávy a hledání na webu umí jen Claude.",
            "Only Claude can get fresh news and search the web.",
        )),
        "místní model je vypnutý" => Advice::Note(Text(
            "Místní model zapnete v Nastavení.",
            "Turn on the local model in Settings.",
        )),
        "odpovědi má na starosti Claude" => Advice::Note(Text(
            "V Nastavení jde povolit, aby odpovídal i místní model.",
            "In Settings you can let the local model answer too.",
        )),
        "místní model selhal" | "místní model není v paměti karty" => Advice::Note(Text(
            "Když se to opakuje, řekněte „zkontroluj se“.",
            "If it keeps happening, say “check yourself”.",
        )),
        "minule jsem se v tom spletla" => Advice::Note(Text(
            "Opravili jste mě, tak se na to rovnou ptám Clauda.",
            "You corrected me, so I ask Claude about it right away.",
        )),
        _ => return None,
    })
}

/// Začátek věty, kterou se povel naučí. Zbytek dopíše uživatel.
pub fn lesson(said: &str) -> String {
    crate::say!(
        "Když řeknu „{}“, ",
        "When I say “{}”, ",
        said.trim_end_matches(['.', '!', '?', ' '])
    )
}

pub fn short(text: &str) -> String {
    let text = text.trim_end_matches(['.', ' ']);
    if text.chars().count() <= SHOWN {
        return text.into();
    }
    let kept: String = text.chars().take(SHOWN).collect();
    format!("{}…", kept.trim_end())
}

/// Důvody předání v obou řečech. V záznamu jsou česky, přeloží se až při vyslovení.
const REASONS: &[crate::reply::Text] = &[
    crate::reply::Text("nejasný povel", "an unclear command"),
    crate::reply::Text("složitější povel", "a more complex command"),
    crate::reply::Text("víc úkolů najednou", "several tasks at once"),
    crate::reply::Text(
        "aplikaci v nabídce Start nevidím",
        "I do not see the app in the Start menu",
    ),
    crate::reply::Text(
        "potřebuje internet nebo víc kroků",
        "it needs the internet or more steps",
    ),
    crate::reply::Text("místní model je vypnutý", "the local model is off"),
    crate::reply::Text(
        "odpovědi má na starosti Claude",
        "answers are handled by Claude",
    ),
    crate::reply::Text("místní model selhal", "the local model failed"),
    crate::reply::Text(
        "místní model není v paměti karty",
        "the local model is not in the card memory",
    ),
    crate::reply::Text("minule jsem se v tom spletla", "I got it wrong last time"),
    crate::reply::Text("místní model si není jistý", "the local model is not sure"),
    crate::reply::Text("potřebuje vidět obrazovku", "it needs to see the screen"),
    crate::reply::Text(
        "místní model tvrdil, že to neumím",
        "the local model said I cannot do it",
    ),
    crate::reply::Text(
        "rada zasahující do systému",
        "advice that changes the system",
    ),
    crate::reply::Text("dlouhá odpověď", "a long answer"),
    crate::reply::Text("má se text zpracovat", "a text is to be processed"),
    crate::reply::Text("úkol na více kroků", "a task with more steps"),
    crate::reply::Text(
        "příkaz pro terminál připraví Claude",
        "Claude prepares terminal commands",
    ),
    crate::reply::Text("diagram popíše Claude", "Claude describes the diagram"),
    crate::reply::Text(
        "stránka není otevřená, najde ji Claude",
        "the page is not open, Claude finds it",
    ),
    crate::reply::Text(
        "ve Wikipedii jsem to nenašla",
        "I did not find it in Wikipedia",
    ),
    crate::reply::Text("Claude Code neodpověděl", "Claude Code did not answer"),
    crate::reply::Text(
        "místní model na vývoj neodpověděl",
        "the local development model did not answer",
    ),
    crate::reply::Text(
        "obrázek se nepodařilo získat",
        "the picture could not be obtained",
    ),
    crate::reply::Text(
        "místní model to z obrázku nepoznal",
        "the local model could not tell from the picture",
    ),
    crate::reply::Text("text se nepodařilo přečíst", "the text could not be read"),
    crate::reply::Text(
        "text ve schránce je na místní model dlouhý",
        "the clipboard text is too long for the local model",
    ),
    crate::reply::Text(
        "místní model text nezpracoval",
        "the local model did not process the text",
    ),
    crate::reply::Text(
        "text se nepodařilo přepsat",
        "the text could not be rewritten",
    ),
    crate::reply::Text(
        "výsledek se nepodařilo dát do schránky",
        "the result could not be put in the clipboard",
    ),
    crate::reply::Text("přál jste si to", "you asked for it"),
    crate::reply::Text("odpověď na jeho otázku", "an answer to its question"),
    crate::reply::Text("potřebuje projít záznam", "the records need to be searched"),
    crate::reply::Text(
        "místní model teď fotky nevidí",
        "the local model cannot see photos now",
    ),
    crate::reply::Text(
        "textu k fotkám je na místní model moc",
        "too much text with the photos for the local model",
    ),
    crate::reply::Text(
        "místní model to z fotky nepoznal",
        "the local model could not tell from the photo",
    ),
    crate::reply::Text("příloha z telefonu", "an attachment from the phone"),
    crate::reply::Text(
        "na snímku to místní model nevidí",
        "the local model does not see it in the screenshot",
    ),
    crate::reply::Text(
        "kroky v okně umějí jen levé tlačítko",
        "steps in a window can only use the left button",
    ),
    crate::reply::Text("okno se nepodařilo přečíst", "the window could not be read"),
    crate::reply::Text(
        "místní model se v okně zasekl",
        "the local model got stuck in the window",
    ),
    crate::reply::Text(
        "na místní model je to moc kroků",
        "too many steps for the local model",
    ),
    crate::reply::Text(
        "adresu stránky musí najít Claude",
        "Claude has to find the page address",
    ),
    crate::reply::Text("neplatný krok", "an invalid step"),
    crate::reply::Text(
        "práci v okně místní model nezvládl",
        "the local model could not manage the work in the window",
    ),
    crate::reply::Text(
        "krok se nepodařilo posoudit",
        "the step could not be judged",
    ),
    crate::steps::LOST,
    crate::steps::BROKEN,
];

/// Důvod předání v současné řeči.
pub fn reason(why: &str) -> &str {
    REASONS.iter().find(|r| r.0 == why).map_or(why, |r| r.now())
}

/// „Proč se ptáš Clauda?“ Odpovídá za poslední týden.
pub fn spoken(db: &Db, now: Now) -> Result<String> {
    let week = overview(db, now, 1)?;
    if week.total == 0 {
        return Ok(crate::reply::Text(
            "Poslední týden jsem si se vším poradila bez Clauda.",
            "Last week I managed everything without Claude.",
        )
        .now()
        .into());
    }
    let list: Vec<_> = week
        .reasons
        .iter()
        .take(3)
        .map(|r| {
            let example = r.examples.first();
            let example = example
                .map(|(text, _)| crate::say!(", třeba „{}“", ", for example “{}”", short(text)));
            crate::say!(
                "{}krát {}{}",
                "{}× {}{}",
                r.count,
                reason(&r.why),
                example.unwrap_or_default()
            )
        })
        .collect();
    let more = match week
        .reasons
        .iter()
        .any(|r| advice(&r.why) == Some(Advice::Teach))
    {
        true => crate::reply::Text(
            " Nejasné povely mě můžete naučit, jsou v okně na záložce Přehled.",
            " You can teach me the unclear commands, they are in the window on the Overview tab.",
        )
        .now(),
        false => "",
    };
    Ok(crate::say!(
        "Za poslední týden jste řekl {} vět a Claude pomáhal {}krát. {}.{more}",
        "In the last week you said {} sentences and Claude helped {}×. {}.{more}",
        week.sentences,
        week.total,
        list.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{learned, settings::Store};

    #[test]
    fn handoffs_are_counted_by_reason() {
        let db = Db::in_memory(Store::in_memory());
        let now = Now::local();
        assert!(spoken(&db, now).unwrap().contains("bez Clauda"));
        for text in ["jak je venku", "Co je nového?", "co je nového"] {
            db.record("uživatel", text);
            db.record(HANDOFF, &format!("potřebuje internet: {text}"));
        }
        db.record("uživatel", "zesil");
        let old = now.stamp() - 9 * DAY;
        db.record_at(old, "uživatel", "hoď to tam");
        db.record_at(old, HANDOFF, "nejasný povel: hoď to tam");
        let said = spoken(&db, now).unwrap();
        assert!(
            said.contains("4 vět") && said.contains("3krát potřebuje internet"),
            "{said}"
        );
        assert!(
            said.contains("nového") && !said.contains("nejasný"),
            "{said}"
        );
        // Otázka na minulost je neukazuje dvakrát.
        let recalled = db.recall("co jsme dneska řešili", now).unwrap().unwrap();
        assert!(!recalled.contains("internet"), "{recalled}");

        let month = overview(&db, now, WEEKS).unwrap();
        assert_eq!((month.sentences, month.total), (5, 4));
        assert_eq!(month.weeks, [None, None, Some(100), Some(75)]);
        assert_eq!(month.reasons[0].examples[0].1, 2);
        assert_eq!(advice(&month.reasons[1].why), Some(Advice::Teach));
    }

    /// Důvod, který v tabulce chybí, by se anglicky přečetl česky.
    #[test]
    fn every_reason_has_english() {
        let sources = [
            include_str!("steps.rs"),
            include_str!("router.rs"),
            include_str!("attached.rs"),
            include_str!("assistant/attached.rs"),
            include_str!("assistant/decide.rs"),
            include_str!("assistant/hear.rs"),
        ];
        let signs = [
            "Err(\"",
            "ok_or(\"",
            "map_err(|_| \"",
            "Claude(\"",
            "jen česky: důvod",
        ];
        let found: Vec<&str> = sources
            .iter()
            .flat_map(|source| {
                source
                    .lines()
                    .take_while(|line| !line.starts_with("#[cfg(test)]"))
                    .filter(|line| signs.iter().any(|sign| line.contains(sign)))
                    .filter_map(|line| line.rsplit('"').nth(1))
            })
            .collect();
        assert!(found.len() > 50, "{found:?}");
        let mut missing: Vec<_> = found
            .into_iter()
            .chain([
                crate::router::UNSURE,
                crate::steps::LOST.0,
                crate::steps::BROKEN.0,
            ])
            .filter(|why| !REASONS.iter().any(|r| r.0 == *why))
            .collect();
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn unclear_order_can_be_taught() {
        let start = lesson("Hoď to tam.");
        let (phrase, rest) = learned::lesson(&format!("{start}otevři Discord")).unwrap();
        assert_eq!(
            (phrase.as_str(), rest.as_str()),
            ("Hoď to tam", "otevři Discord")
        );
        let start = crate::reply::within(crate::reply::Lang::En, || lesson("Hoď to tam."));
        let taught = learned::lesson(&format!("{start}open Discord"));
        let (phrase, rest) = taught.unwrap();
        assert_eq!(phrase, "Hoď to tam");
        assert!(rest.ends_with("Discord"), "{rest}");
        assert_eq!(short(&"a".repeat(200)).chars().count(), SHOWN + 1);
    }
}
