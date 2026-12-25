//! Co dostal Claude a proč. Uživatel podle toho pozná, co by šlo vyřídit na počítači.
//!
//! Počítá se ze záznamu, který nikam neodchází.

use anyhow::Result;

use crate::{
    clock::{DAY, Now},
    db::{Db, HANDOFF},
    matcher::normalize,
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
    Note(&'static str),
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
pub fn advice(why: &str) -> Option<Advice> {
    Some(match why {
        "nejasný povel"
        | "složitější povel"
        | "víc úkolů najednou"
        | "aplikaci v nabídce Start nevidím" => Advice::Teach,
        "potřebuje internet nebo víc kroků" => {
            Advice::Note("Čerstvé zprávy a hledání na webu umí jen Claude.")
        }
        "místní model je vypnutý" => Advice::Note("Místní model zapnete v Nastavení."),
        "odpovědi má na starosti Claude" => {
            Advice::Note("V Nastavení jde povolit, aby odpovídal i místní model.")
        }
        "místní model selhal" | "místní model není v paměti karty" => {
            Advice::Note("Když se to opakuje, řekněte „zkontroluj se“.")
        }
        "minule jsem se v tom spletla" => {
            Advice::Note("Opravili jste mě, tak se na to rovnou ptám Clauda.")
        }
        _ => return None,
    })
}

/// Začátek věty, kterou se povel naučí. Zbytek dopíše uživatel.
pub fn lesson(said: &str) -> String {
    format!(
        "Když řeknu „{}“, ",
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

/// „Proč se ptáš Clauda?“ Odpovídá za poslední týden.
pub fn spoken(db: &Db, now: Now) -> Result<String> {
    let week = overview(db, now, 1)?;
    if week.total == 0 {
        return Ok("Poslední týden jsem si se vším poradila bez Clauda.".into());
    }
    let list: Vec<_> = week
        .reasons
        .iter()
        .take(3)
        .map(|r| {
            let example = r.examples.first();
            let example = example.map(|(text, _)| format!(", třeba „{}“", short(text)));
            format!("{}krát {}{}", r.count, r.why, example.unwrap_or_default())
        })
        .collect();
    let more = match week
        .reasons
        .iter()
        .any(|r| advice(&r.why) == Some(Advice::Teach))
    {
        true => " Nejasné povely mě můžete naučit, jsou v okně na záložce Přehled.",
        false => "",
    };
    Ok(format!(
        "Za poslední týden jste řekl {} vět a Claude pomáhal {}krát. {}.{more}",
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

    #[test]
    fn unclear_order_can_be_taught() {
        let start = lesson("Hoď to tam.");
        let (phrase, rest) = learned::lesson(&format!("{start}otevři Discord")).unwrap();
        assert_eq!(
            (phrase.as_str(), rest.as_str()),
            ("Hoď to tam", "otevři Discord")
        );
        assert_eq!(short(&"a".repeat(200)).chars().count(), SHOWN + 1);
    }
}
