//! Celé anglické věty o úkolech, připomínkách, kalendáři, časovačích a spol. převedené na
//! český povel, takže platí stejná pravidla a stejné otázky. Obsah (`{x}`) zůstává doslova.
//!
//! Zápis vzoru: `a|b` jedno z nich, `(a|b)` nepovinné slovo, `{k}` druh, `{s}` výběr, `{t}`
//! čas, `{w}` čas, před kterým smí stát „for“, `{m}` „meeting“ nebo „appointment“ (zůstane v názvu), `{x}` a `{y}` obsah. Vzor musí
//! pokrýt celou větu a platí první, který sedí. `{t}` hned za obsahem musí mít vlastní
//! anglické slovo („on Friday“, „at nine“), holý den a doba patří k obsahu.

use crate::english;

pub(crate) const TEMPLATES: &[(&str, &str)] = &[
    // Úkoly
    (
        "add|create|make (a|an|the|my) (new) important task (to) {x} {t}",
        "přidej důležitý úkol {x} {t}",
    ),
    (
        "add|create|make (a|an|the|my) (new) important task (to) {x}",
        "přidej důležitý úkol {x}",
    ),
    (
        "add|create|make (a|an|the|my) (new) task (to) {x} {t}",
        "přidej úkol {x} {t}",
    ),
    (
        "add|create|make (a|an|the|my) (new) task (to) {x}",
        "přidej úkol {x}",
    ),
    ("add {x} to|on (the|my) to-do|todo list", "přidej úkol {x}"),
    ("tick|check off (the|my) (task) {x}", "odškrtni {x}"),
    ("mark (the|my) task {x} as done", "odškrtni {x}"),
    ("mark (the|my) {x} task as done", "odškrtni {x}"),
    (
        "postpone|snooze|move|reschedule (the|my) task {x} to {t}",
        "odlož úkol {x} na {t}",
    ),
    (
        "set (the|my) {x} task to high priority",
        "nastav úkolu {x} vysokou prioritu",
    ),
    (
        "set (the|my) {x} task to low priority",
        "nastav úkolu {x} nízkou prioritu",
    ),
    ("overdue tasks", "úkoly po termínu"),
    ("what work tasks do i have", "jaké mám pracovní úkoly"),
    // Návyky, projekty, měření, poznámky
    (
        "add|create|make (a|an|the|my) (new) habit {x} {t}",
        "přidej návyk {x} {t}",
    ),
    (
        "add|create|make (a|an|the|my) (new) habit {x}",
        "přidej návyk {x}",
    ),
    ("i did (my|the) habit {x}", "splnil jsem návyk {x}"),
    ("how are my habits", "jak jsem na tom s návyky"),
    (
        "add|create|make|start (a|an|the|my) (new) project {x} {t}",
        "založ projekt {x} {t}",
    ),
    (
        "add|create|make|start (a|an|the|my) (new) project {x}",
        "založ projekt {x}",
    ),
    (
        "how is (the|my) project {x} going",
        "jak je na tom projekt {x}",
    ),
    (
        "assign (the|my) task {x} to (the|my) project {y}",
        "přiřaď úkol {x} k projektu {y}",
    ),
    ("start tracking (time) on {x}", "začni měřit čas na {x}"),
    ("stop tracking", "přestaň měřit"),
    (
        "how much time did i spend on {x} {t}",
        "kolik času jsem {t} strávil na {x}",
    ),
    (
        "how much time did i spend on {x}",
        "kolik času jsem strávil na {x}",
    ),
    ("make|take (a|an) note {x}", "poznamenej si {x}"),
    // Připomínky
    (
        "remind me when i get home to|about {x}",
        "připomeň mi až přijdu domů {x}",
    ),
    // „me“ a „to“ si české čtení připomínky samo odebere.
    ("remind me {t} to {x}", "připomeň me {t} to {x}"),
    ("remind me {t} about {x}", "připomeň me {t} about {x}"),
    ("remind me to {x} {t}", "připomeň me {t} to {x}"),
    ("remind me about {x} {t}", "připomeň me {t} about {x}"),
    ("remind me to {x}", "připomeň me to {x}"),
    ("remind me about {x}", "připomeň me about {x}"),
    (
        "add|create|make|set (a|an) reminder (for) {t} to|about {x}",
        "připomeň mi {t} {x}",
    ),
    (
        "add|create|make|set (a|an) reminder to|about|for {x} {t}",
        "připomeň mi {t} {x}",
    ),
    // Bez „for“, „set a reminder for an hour“ text nemá.
    (
        "add|create|make|set (a|an) reminder to|about {x}",
        "připomeň mi {x}",
    ),
    (
        "postpone|snooze|move|reschedule (the|my) reminder {x} to {t}",
        "odlož připomínku {x} na {t}",
    ),
    (
        "postpone|snooze|move|reschedule (the|my) {x} reminder to {t}",
        "odlož připomínku {x} na {t}",
    ),
    (
        "delete|remove|cancel (the|my) reminder about|for|to {x}",
        "zruš připomínku {x}",
    ),
    // Kalendář
    (
        "add|schedule|create|make|set (up) (a|an) (new) event {x} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) event {x} {w}",
        "přidej do kalendáře {t} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {m}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} {w}",
        "přidej do kalendáře {t} {m}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} {x} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {m} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} {x} {w}",
        "přidej do kalendáře {t} {m} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) {x} {m} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {x} {m}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) {x} {m} {w}",
        "přidej do kalendáře {t} {x} {m}",
    ),
    (
        "move|reschedule|postpone (the|my) meeting|appointment with {x} to {t}",
        "přesuň schůzku s {x} na {t}",
    ),
    (
        "cancel|delete|remove (the|my) meeting|appointment with {x} {t}",
        "zruš schůzku s {x} {t}",
    ),
    (
        "cancel|delete|remove (the|my) meeting|appointment with {x}",
        "zruš schůzku s {x}",
    ),
    ("what's on (the|my) calendar {t}", "co mám {t} v kalendáři"),
    ("what is on (the|my) calendar {t}", "co mám {t} v kalendáři"),
    ("what's my schedule {t}", "co mám {t} v plánu"),
    ("what is my schedule {t}", "co mám {t} v plánu"),
    ("what do i have {t}", "co mám {t} v plánu"),
    ("am i free {t}", "mám {t} volno"),
    ("when is (the|my) {x} appointment", "kdy mám {x}"),
    // Rutiny
    (
        "postpone|snooze|move|reschedule (the|my) routine {x} to {t}",
        "odlož rutinu {x} na {t}",
    ),
    (
        "cancel|delete|remove (the|my) weather routine",
        "zruš rutinu s počasím",
    ),
    // Časovače, budíky, stopky
    (
        "set|start|create|make (a|an|the) timer {t}",
        "nastav časovač {t}",
    ),
    (
        "set|start|create|make (a|an) {t} timer",
        "nastav časovač {t}",
    ),
    ("cancel|stop (the|my) timer", "zruš časovač"),
    ("let me know {t}", "dej mi vědět {t}"),
    ("how much time is left", "kolik zbývá"),
    (
        "set|create|make|add (a|an|the) alarm {t}",
        "nastav budík {t}",
    ),
    (
        "cancel|delete|remove (the|my) {t} alarm",
        "zruš mi budík na {t}",
    ),
    ("start (the) stopwatch", "spusť stopky"),
    ("stop (the) stopwatch", "zastav stopky"),
    ("resume (the) stopwatch", "pokračuj ve stopkách"),
    ("reset (the) stopwatch", "vynuluj stopky"),
    ("what's on (the) stopwatch", "kolik je na stopkách"),
    ("what is on (the) stopwatch", "kolik je na stopkách"),
    // Hlídání
    (
        "tell|let|notify me (know) when (the) build (is) finishes|completes|done",
        "řekni mi, až doběhne sestavení",
    ),
    (
        "tell|let|notify me (know) when (the) download (is) finishes|completes|done",
        "ozvi se, až se to stáhne",
    ),
    (
        "tell|let|notify me (know) when {x} closes|finishes|exits",
        "upozorni mě, až skončí {x}",
    ),
    ("what are you watching", "co hlídáš"),
    ("stop watching", "přestaň hlídat"),
    // Vrácení
    ("undo that", "vrať to zpátky"),
    ("undo (the) last change", "zruš poslední změnu"),
    // Mazání a výpisy všech druhů
    ("delete|remove|cancel (the) {s} one", "zruš tu {s}"),
    ("delete|remove (the|my) {s} {k}", "smaž {s} {k}"),
    ("cancel (the|my) {s} {k}", "zruš {s} {k}"),
    ("delete|remove (the|my) {k} {s}", "smaž {k} {s}"),
    ("cancel (the|my) {k} {s}", "zruš {k} {s}"),
    ("clear (all) (of) (the|my) {k}", "smaž všechny {k}"),
    // Den a hodina za druhem nejsou název.
    ("delete|remove (the|my) {k} {t}", "smaž {k} {t}"),
    ("cancel (the|my) {k} {t}", "zruš {k} {t}"),
    ("delete|remove (the|my) {k} {x}", "smaž {k} {x}"),
    ("cancel (the|my) {k} {x}", "zruš {k} {x}"),
    ("delete|remove (the|my) {x} {k}", "smaž {k} {x}"),
    ("cancel (the|my) {x} {k}", "zruš {k} {x}"),
    ("delete|remove (the|my|a|an) {k}", "smaž {k}"),
    ("cancel (the|my|a|an) {k}", "zruš {k}"),
    ("show (me) (the|my) to-do|todo list", "jaké mám úkoly"),
    ("list|show|read (me) (the|my) {k}", "jaké mám {k}"),
    ("tell me my {k}", "jaké mám {k}"),
    ("what are my {k} for {t}", "jaké mám {k} na {t}"),
    ("what are my {k}", "jaké mám {k}"),
    ("what {k} do i have for {t}", "jaké mám {k} na {t}"),
    ("what {k} do i have", "jaké mám {k}"),
];

/// Povely, které smí stát za „every …“, a samy se jinde po slovech převádějí.
pub(crate) const INNER: &[(&str, &str)] = &[
    ("tell me the weather", "řekni počasí"),
    ("mute (the) sound|volume", "ztlum zvuk"),
    ("open {x}", "otevři {x}"),
];

const KINDS: &[(&str, &str)] = &[
    ("task", "úkol"),
    ("tasks", "úkoly"),
    ("reminder", "připomínku"),
    ("reminders", "připomínky"),
    ("habit", "návyk"),
    ("habits", "návyky"),
    ("routine", "rutinu"),
    ("routines", "rutiny"),
    ("note", "poznámku"),
    ("notes", "poznámky"),
    ("project", "projekt"),
    ("projects", "projekty"),
    ("event", "událost"),
    ("events", "události"),
    ("meeting", "schůzku"),
    ("meetings", "schůzky"),
    ("appointment", "schůzku"),
    ("appointments", "schůzky"),
    ("timer", "časovač"),
    ("timers", "časovače"),
    ("alarm", "budík"),
    ("alarms", "budíky"),
];

struct Said<'a> {
    raw: Vec<&'a str>,
    /// Malými písmeny a bez interpunkce na krajích.
    plain: Vec<String>,
}

type Captured = Vec<(&'static str, String)>;

impl Said<'_> {
    fn at(&self, i: usize) -> &str {
        self.plain.get(i).map_or("", String::as_str)
    }

    /// Přeskočí zdvořilosti, které stojí mimo obsah.
    fn skip(&self, mut i: usize) -> usize {
        loop {
            match (self.at(i), self.at(i + 1)) {
                ("please", _) => i += 1,
                ("for", "me") => i += 2,
                _ => return i,
            }
        }
    }

    /// Vyplní vzor od slova `i`. `after_content`: ve vzoru už byl obsah.
    fn fill(&self, tokens: &[&'static str], i: usize, after_content: bool) -> Option<Captured> {
        let len = self.plain.len();
        let Some((&token, rest)) = tokens.split_first() else {
            // Za obsahem už nic nepřebývá: „close the window for me“ je celé text.
            let end = if after_content { i } else { self.skip(i) };
            return (end == len).then(Vec::new);
        };
        let next = |j| self.fill(rest, j, after_content);
        let capture = |name, value: String, j| {
            let mut done = self.fill(rest, j, after_content || name == "{x}")?;
            done.push((name, value));
            Some(done)
        };
        let i = self.skip(i);
        if let Some(optional) = token.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            let taken = optional.split('|').any(|w| w == self.at(i));
            return taken.then(|| next(i + 1)).flatten().or_else(|| next(i));
        }
        match token {
            "{k}" => {
                let (_, czech) = KINDS.iter().find(|(english, _)| *english == self.at(i))?;
                capture(token, (*czech).into(), i + 1)
            }
            "{s}" => (i + 1..=len.min(i + 4))
                .rev()
                .find_map(|j| capture(token, selection(&self.plain[i..j])?, j)),
            "{t}" => (i + 1..=len)
                .rev()
                .find_map(|j| capture(token, english::when(&self.raw[i..j])?, j)),
            // „A meeting reminder“ není schůzka.
            // „For an hour“ je doba, „for Friday at three“ čas s „for“ navíc.
            "{w}" => (i + 1..=len).rev().find_map(|j| {
                let when = english::when(&self.raw[i..j]).or_else(|| {
                    (self.at(i) == "for")
                        .then(|| english::when(&self.raw[i + 1..j]))
                        .flatten()
                })?;
                capture("{t}", when, j)
            }),
            "{m}" => (["meeting", "appointment"].contains(&self.at(i)) && !is_kind(self.at(i + 1)))
                .then(|| capture(token, self.at(i).into(), i + 1))
                .flatten(),
            "{x}" | "{y}" => (i + 1..=len).find_map(|j| {
                if rest.first() == Some(&"{t}") && !self.is_time_apart(j, false)
                    || rest.first() == Some(&"{w}") && !self.is_time_apart(j, true)
                    || rest.first() == Some(&"{m}") && !self.is_modifier(i, j)
                {
                    return None;
                }
                let content = self.raw[i..j].join(" ");
                let content = content.trim_matches([',', '.', ':', ';', '!', '?', ' ']);
                // Samý člen není jméno: „delete the reminder“ nehledá „the“.
                let named = self.plain[i..j]
                    .iter()
                    .any(|w| !["a", "an", "the", "my"].contains(&w.as_str()));
                (named && !content.is_empty())
                    .then(|| capture(token, content.into(), j))
                    .flatten()
            }),
            word => word
                .split('|')
                .any(|w| w == self.at(i))
                .then(|| next(i + 1))
                .flatten(),
        }
    }

    /// Je za obsahem od slova `j` opravdu čas? „Study for two days“ a „buy a ticket for
    /// Friday“ jsou celé obsah: za „for“ a „until“, holý den ani doba bez vlastního slova.
    fn is_time_apart(&self, j: usize, led_by_for: bool) -> bool {
        let bound = |k| ["for", "until"].contains(&self.at(k));
        let mut from = self.skip(j);
        if led_by_for && self.at(from) == "for" {
            from += 1;
        }
        from < self.raw.len()
            && !bound(from)
            && !bound(j - 1)
            && english::time(&self.raw[from..].join(" ")).is_some()
    }

    /// „Dentist appointment“ je název, „an alarm for the meeting“ schůzku nezakládá.
    fn is_modifier(&self, i: usize, j: usize) -> bool {
        const LINKS: &[&str] = &[
            "for", "to", "before", "after", "about", "of", "at", "a", "an", "the",
        ];
        !self.plain[i..j]
            .iter()
            .any(|w| LINKS.contains(&w.as_str()) || is_kind(w))
    }

    /// Stojí v obsahu od slova `from` další povel? „Smaž úkol a otevři Spotify.“
    fn orders_more(&self, content: &str) -> bool {
        let words: Vec<&str> = content.split_whitespace().collect();
        words.windows(2).any(|w| {
            ["and", "then"].contains(&w[0].to_lowercase().as_str()) && english::is_verb(w[1])
        })
    }
}

/// Druh, který má vlastní povely. Schůzky a události ne.
fn is_kind(word: &str) -> bool {
    KINDS.iter().any(|(english, czech)| {
        *english == word && !["schůz", "událos"].iter().any(|s| czech.starts_with(s))
    })
}

/// Číslo slovem, jak ho říká česká věta: „první dvě“, „číslo dvě“.
fn counted(number: u32) -> Option<&'static str> {
    const WORDS: [&str; 10] = [
        "jedna", "dvě", "tři", "čtyři", "pět", "šest", "sedm", "osm", "devět", "deset",
    ];
    WORDS.get(number.checked_sub(1)? as usize).copied()
}

/// „first two“, „number two“, „Monday's“, „all recurring“
fn selection(words: &[String]) -> Option<String> {
    let mut words: Vec<&str> = words.iter().map(String::as_str).collect();
    // „All of my reminders“ je totéž co „all reminders“.
    if words.first() == Some(&"all") {
        words.retain(|w| !["of", "my", "the"].contains(w));
    }
    Some(match words[..] {
        ["all", "recurring" | "repeating"] => "všechny opakované".into(),
        ["recurring" | "repeating"] => "opakované".into(),
        [order @ ("first" | "last"), count] => {
            let (count, _) = english::number(&[count.to_string()])?;
            format!("{} {}", english::choice(order)?, counted(count)?)
        }
        ["number", number] => {
            let (number, _) = english::number(&[number.to_string()])?;
            format!("číslo {}", counted(number)?)
        }
        // „Monday's“, „tomorrow's“
        [day] if day.ends_with("'s") => english::when(&[day])?,
        _ => english::choice(&words.join(" "))?,
    })
}

fn apply(said: &Said, from: usize, pattern: &'static str, czech: &str) -> Option<String> {
    let tokens: Vec<&str> = pattern.split(' ').collect();
    let captured = said.fill(&tokens, from, false)?;
    let kind = captured.iter().find(|(name, _)| *name == "{k}");
    let many = kind.is_some_and(|(_, kind)| {
        KINDS
            .iter()
            .any(|(english, czech)| czech == kind && english.ends_with('s'))
    });
    // „Clear the alarm“ nesmí smazat všechny.
    if kind.is_some() && !many && czech.contains("všechny") {
        return None;
    }
    // Úkolu, návyku ani projektu holé „next week“ termín nedá, v názvu zůstane, jak zaznělo.
    let undated = ["přidej", "založ"].iter().any(|v| czech.starts_with(v))
        && czech.ends_with("{x} {t}")
        && captured
            .iter()
            .any(|(name, value)| *name == "{t}" && value == "příští týden");
    if undated {
        return None;
    }
    let listed = many || czech.starts_with("odškrtni");
    let mut out = czech.to_string();
    for (name, value) in captured {
        let value = match name {
            // Připomínka smí mít v textu víc povelů, jinde by druhý povel zmizel v názvu.
            "{x}" | "{y}" if !czech.starts_with("připomeň") && said.orders_more(&value) => {
                return None;
            }
            "{x}" if listed => value.replace(" and ", " a "),
            // „Odlož úkol na“ a „v pátek“ dají „na pátek“.
            "{t}" if czech.contains("na {t}") => ["na ", "ve ", "v "]
                .iter()
                .find_map(|lead| value.strip_prefix(lead))
                .map_or(value.clone(), str::to_string),
            _ => value,
        };
        out = out.replace(name, &value);
    }
    // Budík se hledá podle hodiny, jak ji říká čeština: „na 7“.
    if out.starts_with("zruš mi budík") {
        out = out.replace(":00", "");
    }
    Some(out)
}

fn matching(said: &Said, from: usize, table: &[(&'static str, &str)]) -> Option<String> {
    table
        .iter()
        .find_map(|(pattern, czech)| apply(said, from, pattern, czech))
}

/// „Add a task buy milk to my to-do list“: kam úkol patří, říká už „task“, do názvu seznam
/// nepatří. Jen hned za „task“, na konci věty nebo před časem.
fn drop_list(said: &mut Said, from: usize) {
    if !["add", "create", "make"].contains(&said.at(from)) {
        return;
    }
    let kind = (from + 1..said.raw.len())
        .find(|&i| !["a", "an", "the", "my", "new", "important"].contains(&said.at(i)));
    let Some(task) = kind.filter(|&i| said.at(i) == "task") else {
        return;
    };
    let list = (task + 1..said.raw.len()).find_map(|i| {
        let name = i + 1 + usize::from(["my", "the"].contains(&said.at(i + 1)));
        (["to", "on"].contains(&said.at(i))
            && ["to-do", "todo"].contains(&said.at(name))
            && said.at(name + 1) == "list")
            .then_some(i..name + 2)
    });
    if let Some(list) = list.filter(|list| {
        list.start == task + 1
            || list.end == said.raw.len()
            || english::when(&said.raw[list.end..]).is_some()
    }) {
        said.raw.drain(list.clone());
        said.plain.drain(list);
    }
}

/// Celá anglická věta → český povel s nedotčeným obsahem.
pub fn find(text: &str) -> Option<String> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let plain = raw
        .iter()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
                .replace('’', "'")
        })
        .collect();
    let mut said = Said { raw, plain };
    while said.plain.last().is_some_and(|w| w == "please") {
        said.raw.pop();
        said.plain.pop();
    }
    let mut from = 0;
    loop {
        match (said.at(from), said.at(from + 1)) {
            ("please" | "luna" | "luno" | "hey" | "ok" | "okay", _) => from += 1,
            ("can" | "could" | "would", "you") => from += 2,
            _ => break,
        }
    }
    drop_list(&mut said, from);
    if said.at(from) != "every" {
        return matching(&said, from, TEMPLATES);
    }
    // „Every weekday at eight tell me the weather“: čas a za ním povel se vzorem.
    (from + 2..said.raw.len()).rev().find_map(|to| {
        let time = english::when(&said.raw[from..to])?;
        let inner = matching(&said, to, TEMPLATES).or_else(|| matching(&said, to, INNER))?;
        Some(format!("{time} {inner}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::Now, local, tools::Action, tools::tests::probe};

    #[test]
    fn content_is_not_translated() {
        let tools = probe("obsah-anglicky");
        let done = |text: &str| match local::find(text, &tools) {
            Some(local::Local::Do(action)) => action,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(
            done("add a task delete the old list"),
            Action::AddTask("delete the old list".into())
        );
        let reminder = done("remind me tomorrow at nine to close the window for me");
        assert!(
            matches!(&reminder, Action::Remind { text, .. } if text == "close the window for me"),
            "{reminder:?}"
        );
        let Action::AddTask(task) = done("add a task call my mother by Friday") else {
            panic!("úkol");
        };
        let now = Now::parse("2026-12-27 12:00").unwrap();
        tools.tasks.add_at(&task, now).unwrap();
        let added = tools.tasks.all().pop().unwrap();
        assert_eq!(added.title(), "call my mother");
        let friday = Now::parse("2027-01-01 00:00").unwrap().stamp();
        assert!(
            added
                .due_words(friday.div_euclid(crate::clock::DAY))
                .contains("dnes")
        );
        assert_eq!(
            find("make a note buy light bulbs").as_deref(),
            Some("poznamenej si buy light bulbs")
        );
        // Holý den a doba za obsahem k němu patří, i s českým „v“ a „na“ uvnitř.
        for title in [
            "study for two days",
            "study for two hours",
            "buy a ticket for Friday",
            "talk about Monday",
            "zavolat Anna v práci",
            "umýt okna v kuchyni",
            "objednat vana na chatu",
            "review the plan next week",
        ] {
            let Action::AddTask(task) = done(&format!("add a task {title}")) else {
                panic!("{title}");
            };
            tools.tasks.add_at(&task, now).unwrap();
            assert_eq!(tools.tasks.all().pop().unwrap().title(), title);
        }
        let reminder = done("remind me tomorrow at nine to send Monday's report");
        assert!(
            matches!(&reminder, Action::Remind { text, .. } if text == "send Monday's report"),
            "{reminder:?}"
        );
        let reminder = done("remind me tomorrow at nine to prepare the next week plan");
        assert!(
            matches!(&reminder, Action::Remind { text, .. } if text == "prepare the next week plan"),
            "{reminder:?}"
        );
        // Doba za obsahem z něj nedělá připomínku za hodinu: na čas se Luna zeptá.
        for text in [
            "remind me to practice for an hour",
            "set a reminder to practice for an hour",
        ] {
            let found = local::find(text, &tools);
            assert!(
                !matches!(found, Some(local::Local::Do(_))),
                "{text}: {found:?}"
            );
            assert!(
                find(text).is_some_and(|czech| czech.ends_with("practice for an hour")),
                "{text}: {:?}",
                find(text)
            );
        }
    }

    #[test]
    fn calendar_takes_events_and_meetings_without_with() {
        for (said, czech) in [
            (
                "add an event concert on Friday at seven",
                "přidej do kalendáře v pátek v 7:00 concert",
            ),
            (
                "schedule a meeting tomorrow at two",
                "přidej do kalendáře zítra v 2:00 meeting",
            ),
            (
                "add an appointment to my calendar on Friday",
                "přidej do kalendáře v pátek appointment",
            ),
            (
                "add a dentist appointment on Friday",
                "přidej do kalendáře v pátek dentist appointment",
            ),
            (
                "create a meeting about budget on Monday at ten",
                "přidej do kalendáře v pondělí v 10:00 meeting about budget",
            ),
            (
                "schedule a meeting for Friday at three",
                "přidej do kalendáře v pátek v 3:00 meeting",
            ),
            (
                "add an appointment for Friday at three",
                "přidej do kalendáře v pátek v 3:00 appointment",
            ),
            (
                "add an event concert for Friday at seven",
                "přidej do kalendáře v pátek v 7:00 concert",
            ),
            (
                "schedule a meeting for tomorrow at two",
                "přidej do kalendáře zítra v 2:00 meeting",
            ),
            (
                "add an event drinks for two at seven",
                "přidej do kalendáře v 7:00 drinks for two",
            ),
            (
                "set up a meeting tomorrow at two",
                "přidej do kalendáře zítra v 2:00 meeting",
            ),
            (
                "set up an appointment on Friday",
                "přidej do kalendáře v pátek appointment",
            ),
            (
                "set up a dentist appointment on Friday",
                "přidej do kalendáře v pátek dentist appointment",
            ),
            (
                "schedule a new meeting tomorrow",
                "přidej do kalendáře zítra meeting",
            ),
            (
                "add a new event concert on Friday",
                "přidej do kalendáře v pátek concert",
            ),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
        // Budík ani časovač kvůli schůzce schůzkou nejsou.
        for text in [
            "set an alarm for the meeting tomorrow at nine",
            "set a timer for the meeting in five minutes",
            "set a meeting reminder tomorrow at nine",
        ] {
            let czech = find(text);
            assert!(
                !czech.as_deref().is_some_and(|c| c.contains("do kalendáře")),
                "{text}: {czech:?}"
            );
        }
    }

    #[test]
    fn a_bare_kind_has_no_name() {
        for (said, czech) in [
            ("delete the reminder", "smaž připomínku"),
            ("delete a reminder", "smaž připomínku"),
            ("delete an alarm", "smaž budík"),
            ("delete the task", "smaž úkol"),
            ("remove my task", "smaž úkol"),
            ("cancel the reminder", "zruš připomínku"),
            ("cancel a meeting", "zruš schůzku"),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
        assert_eq!(find("set the task to high priority"), None);
    }

    #[test]
    fn task_title_has_no_linking_words() {
        for (said, czech) in [
            ("add a task to buy milk", "přidej úkol buy milk"),
            (
                "add a task buy milk to my to-do list",
                "přidej úkol buy milk",
            ),
            (
                "add a new task to do the dishes by Friday",
                "přidej úkol do the dishes do pátku",
            ),
            (
                "add an important task to call mum to the todo list",
                "přidej důležitý úkol call mum",
            ),
            (
                "add a task buy milk on the to-do list by Friday",
                "přidej úkol buy milk do pátku",
            ),
            (
                "add a task to my to-do list to buy milk",
                "přidej úkol buy milk",
            ),
            // Seznam uprostřed názvu a „task“ v obsahu k povelu nepatří.
            (
                "add a task copy notes to my to-do list from Trello",
                "přidej úkol copy notes to my to-do list from Trello",
            ),
            (
                "add finish the task to my to-do list",
                "přidej úkol finish the task",
            ),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
    }

    #[test]
    fn all_my_means_all() {
        for text in ["delete all my tasks", "delete all of the tasks"] {
            assert_eq!(find(text).as_deref(), Some("smaž všechny úkoly"), "{text}");
        }
    }

    #[test]
    fn politeness_is_ignored() {
        for (polite, plain) in [
            (
                "could you please delete the reminder about zubař",
                "delete the reminder about zubař",
            ),
            ("can you show me my tasks", "show my tasks"),
            ("add a task for me, buy milk", "add a task buy milk"),
        ] {
            let wanted = find(plain);
            assert!(wanted.is_some(), "{plain}");
            assert_eq!(find(polite), wanted, "{polite}");
        }
    }

    #[test]
    fn whole_sentence_must_fit() {
        for text in [
            "list je na stole",
            "set ručníků",
            "plan the trip",
            "clear the alarm",
            "delete the old list and open Spotify",
            "add a task buy milk, then open Spotify",
            "every day do something odd",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
    }
}
