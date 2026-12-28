//! Povely k úkolům, návykům, projektům a měření času.

use super::*;
use crate::{
    agenda::Ask,
    clock::DAY,
    habits, projects,
    reminders::{self, Moved},
    tasks::{self, Category, Filter},
    tracking::{self, Range},
    when,
    wording::{self, Kind},
};

/// Věta po slovech: jak zazněla a jak se porovnává. Vycpávka na začátku je pryč.
struct Words<'a> {
    raw: Vec<&'a str>,
    plain: Vec<String>,
}

impl<'a> Words<'a> {
    fn new(text: &'a str) -> Self {
        let mut raw: Vec<&str> = text.split_whitespace().collect();
        let mut plain: Vec<String> = raw.iter().map(|w| normalize(w).concat()).collect();
        let lead = plain
            .iter()
            .take_while(|w| {
                [
                    "luno", "luna", "hej", "prosim", "te", "tak", "hele", "no", "a", "ok", "dobre",
                    "ted", "muzes", "mi",
                ]
                .contains(&w.as_str())
            })
            .count();
        raw.drain(..lead);
        plain.drain(..lead);
        let kept = before_courtesy(&raw);
        raw.truncate(kept);
        plain.truncate(kept);
        Self { raw, plain }
    }

    /// „Odlož opakovaný úkol účetní“ → „odlož úkol účetní“
    fn without_repeating(&self) -> Self {
        let (mut raw, mut plain) = (self.raw.clone(), self.plain.clone());
        if let Some(at) = (0..2).find(|i| wording::is_repeating(self.at(*i))) {
            let to = at + 1 + usize::from(self.is(at + 1, &["se"]));
            if self.at(to).starts_with("ukol") {
                raw.drain(at..to);
                plain.drain(at..to);
            }
        }
        Self { raw, plain }
    }

    fn at(&self, i: usize) -> &str {
        self.plain.get(i).map_or("", String::as_str)
    }

    fn is(&self, i: usize, any: &[&str]) -> bool {
        any.contains(&self.at(i))
    }

    /// Kolik slov od `i` patří do seznamu.
    fn skip(&self, i: usize, any: &[&str]) -> usize {
        i + self.plain[i.min(self.plain.len())..]
            .iter()
            .take_while(|w| any.contains(&w.as_str()))
            .count()
    }

    fn find(&self, from: usize, any: &[&str]) -> Option<usize> {
        (from..self.plain.len()).find(|i| self.is(*i, any))
    }

    /// Původní znění od slova `from` po slovo `to`.
    fn text(&self, from: usize, to: usize) -> Option<String> {
        let words = self.raw.get(from..to.min(self.raw.len()))?;
        let text = tidy(words);
        let text = text
            .trim_matches(['„', '“', '"', ',', ':', ' '])
            .to_string();
        (!text.is_empty()).then_some(text)
    }

    fn rest(&self, from: usize) -> Option<String> {
        self.text(from, self.raw.len())
    }

    /// Celá věta začíná těmito slovy; vrátí, kde pokračuje.
    fn starts(&self, phrase: &str) -> Option<usize> {
        let phrase = normalize(phrase);
        let same = phrase.iter().enumerate().all(|(i, w)| self.at(i) == w);
        same.then_some(phrase.len())
    }
}

const ADD: &[&str] = &[
    "pridej", "pridat", "zapis", "dej", "novi", "vitvor", "zaloz", "zacni",
];
const TASK: &[&str] = &["ukol", "ukolu", "ukoli", "ukolek"];
const HABIT: &[&str] = &["navik", "naviku", "naviki", "zvik"];

pub(super) fn planning(text: &str) -> Option<Local> {
    let w = Words::new(text);
    if w.plain.len() > 40 {
        return None;
    }
    let action = habit(&w)
        .or_else(|| project(&w))
        .or_else(|| time(&w))
        .or_else(|| task(&w))?;
    // „Na web a na faktury“, ale „Dům a zahrada“ je jeden název.
    if let Action::Time(tracking::Ask::Start(what)) = &action
        && let [_, others @ ..] = &wording::split_names(what)[..]
        && others.iter().any(|w| w.starts_with("na "))
    {
        return Some(Local::Say(say!(
            "Měřit umím jen jednu věc najednou. Kterou?",
            "I can track only one thing at a time. Which one?"
        )));
    }
    // „Nepřidávej úkol“; název „nezapomenout na…“ ale vadit nesmí.
    let refuses = w
        .plain
        .first()
        .is_some_and(|w| w.starts_with("ne") && w != "nej");
    (!refuses).then_some(Local::Do(action))
}

/// „Odlož úkol účetní o týden“, „posuň schůzku o hodinu“, „přesuň rutinu počasí na zítra“:
/// odložení patří tomu, co je jmenované. Bez druhu zůstane připomínkám.
pub(super) fn postpone(text: &str, tools: &Tools, now: Now) -> Option<Local> {
    let w = Words::new(text);
    if w.plain.len() > 40 {
        return None;
    }
    moved(&w, now, || super::agenda::agenda(text, tools, now))
}

/// Kam se odkládá a která slova za druhem to neřeknou, tedy název.
struct Destination {
    name: Vec<usize>,
    /// `None`, když ten čas už minul.
    to: Option<Moved>,
}

/// „zítra v deset“, „na pátek“. Nic jiného než čas v tom být nesmí.
fn time_of(words: &[&str], alarm: bool, now: Now) -> Option<Option<Moved>> {
    // „Na zítra na devět“ i holé „na devět“: poslední „na“ uvozuje hodinu.
    time_in(words, alarm, now).or_else(|| {
        let at = words.iter().rposition(|w| normalize(w).concat() == "na")?;
        let mut words = words.to_vec();
        words[at] = "v";
        time_in(&words, alarm, now)
    })
}

fn time_in(words: &[&str], alarm: bool, now: Now) -> Option<Option<Moved>> {
    // „Do pátku“ a „do konce týdne“ čte jen termín úkolu.
    if words.first().is_some_and(|w| normalize(w).concat() == "do") {
        let said = tasks::read(&format!("x {}", words.join(" ")), now);
        if said.text == "x"
            && said.every.is_none()
            && let Some(day) = said.due
        {
            return Some(Some(match said.hour {
                Some((h, m)) => Moved::At(day * DAY + i64::from(h) * 3600 + i64::from(m) * 60),
                None => Moved::Day(day * DAY),
            }));
        }
    }
    let said = words.join(" ");
    let found = when::details(&said, now, alarm);
    let other = |w: &String| !["na", "do"].contains(&normalize(w).concat().as_str());
    if found.rest.iter().any(other) {
        return None;
    }
    let day = |at: i64| at.div_euclid(DAY) * DAY;
    Some(match found.found {
        when::Found::At(at) if at.repeat != when::Repeat::Jednou => return None,
        // Hodina bez dne nechá věci její den a čte se jako u jmenovaného dne.
        when::Found::At(_) if found.day.is_none() && found.clock.is_some() => {
            // jen česky: čte se znovu jako čas
            match when::details(&format!("zítra {said}"), now, alarm).found {
                when::Found::At(at) => Some(Moved::Clock(at.at.rem_euclid(DAY))),
                _ => return None,
            }
        }
        when::Found::At(at) if found.timed => Some(Moved::At(at.at)),
        when::Found::At(at) => Some(Moved::Day(day(at.at))),
        when::Found::Past => None,
        when::Found::Nothing => Some(Moved::Day(found.day? * DAY)),
        when::Found::Unsupported => return None,
    })
}

/// „o hodinu“, „o dva týdny“. S hodinou („o den v deset“) to délka není.
fn length_of(words: &[&str], now: Now) -> Option<i64> {
    let found = when::details(&format!("za {}", words.join(" ")), now, false);
    if !found.rest.is_empty() || found.clock.is_some() || found.part.is_some() {
        return None;
    }
    match found.found {
        when::Found::At(at) if found.timed => Some(at.at - now.stamp()),
        _ => Some((found.day? - now.stamp().div_euclid(DAY)) * DAY),
    }
}

/// `Err` je slovo, od kterého čas použít nejde; k názvu nepatří ani ono, ani zbytek.
fn destination(w: &Words, from: usize, kind: Kind, now: Now) -> Result<Destination, usize> {
    let alarm = kind == Kind::Alarm;
    let count = w.raw.len();
    let name = |skip: std::ops::Range<usize>| (from..count).filter(|i| !skip.contains(i)).collect();
    // „Za dva dny“ je čas od teď, ne délka, o kterou posunout.
    for i in (from..count).rev().filter(|i| w.is(*i, &["o"])) {
        for end in (i + 2..=count.min(i + 5)).rev() {
            if let Some(by) = length_of(&w.raw[i + 1..end], now) {
                // „O hodinu později“, „o den dřív“
                let (by, end) = match w.at(end) {
                    "pozdeji" | "dal" => (by, end + 1),
                    "driv" | "drive" => (-by, end + 1),
                    _ => (by, end),
                };
                // „O dva dny v deset“ neříká, na kdy, a hodina do názvu nepatří.
                let after = when::details(&w.raw[end..].join(" "), now, false);
                if after.clock.is_some() || after.part.is_some() {
                    return Err(i);
                }
                return Ok(Destination {
                    name: name(i..end),
                    to: Some(Moved::By(by)),
                });
            }
        }
    }
    // První „na“ nebo „do“, od kterého je zbytek celý časem, jinak nejdelší takový konec.
    let prepositions = (from..count).filter(|i| w.is(*i, &["na", "do"]));
    // Konec hned za „na“ nebo „do“ ne, předložka by zůstala v názvu.
    let bare = (from..count).filter(|i| *i == from || !w.is(*i - 1, &["na", "do"]));
    let read = |i: usize| time_of(&w.raw[i..], alarm, now).map(|to| (i, to));
    let found = prepositions.chain(bare).find_map(read).map(|(at, to)| {
        // „Zítra na devět“ je jeden čas, ne „zítra“ v názvu a k němu hodina. Beze jména ale den
        // vybírá, kterou věc posunout; úkol se podle něj nevybírá.
        let named =
            || kind == Kind::Task || reminders::names_something(&w.raw[from..at].join(" "), now);
        let whole = (matches!(to, Some(Moved::Clock(_))) && named()).then(|| {
            let mut starts = (from..at).filter(|j| *j == from || !w.is(*j - 1, &["na", "do"]));
            starts.find_map(read)
        });
        let (at, to) = whole.flatten().unwrap_or((at, to));
        Destination {
            name: name(at..count),
            to,
        }
    });
    // Nepřečtené datum začíná předložkou.
    found.ok_or_else(|| {
        let mut back = (from..count).rev();
        back.find(|i| w.is(*i, &["na", "do", "o", "za"]))
            .unwrap_or(count)
    })
}

/// `calendar` zkusí datum události, kterému odložení nerozumí.
fn moved(w: &Words, now: Now, calendar: impl FnOnce() -> Option<Local>) -> Option<Local> {
    const VERBS: &[&str] = &[
        "odloz", "odlozte", "presun", "presunte", "posun", "posunte", "preloz", "prelozte",
    ];
    if !w.is(0, VERBS) {
        return None;
    }
    let at = (1..=3).find(|i| wording::kind_of(w.at(*i)).is_some())?;
    let (kind, _) = wording::kind_of(w.at(at))?;
    // „Posuň okno s úkoly“ o úkolu není.
    let selects = |i: usize| {
        let word = w.plain[i].clone();
        wording::is_small(&word)
            || wording::is_repeating(&word)
            || kind == Kind::Task && word == "termin"
            || wording::Selection::read(&[word], now).names.is_empty()
    };
    if !(1..at).all(selects) {
        return None;
    }
    let found = destination(w, at + 1, kind, now);
    // Nepoužitelný čas k názvu nepatří a odpověď se připojí místo něj.
    let end = found.as_ref().err().copied().unwrap_or(w.raw.len());
    let words = match &found {
        Ok(found) => found.name.clone(),
        Err(end) => (at + 1..*end).collect(),
    };
    let words: Vec<&str> = words.iter().map(|i| w.raw[*i]).collect();
    let name = tidy(&words)
        .trim_matches(['„', '“', '"', ',', ':', ' '])
        .to_string();
    // Bez jména patří „odlož připomínku“ té poslední ohlášené, viz [`reminders::request`].
    // Vybírat se dá i jen přívlastkem: „zítřejší“, „ranní“, „první“.
    let picks = |i: usize| {
        let said = wording::Selection::read(&[w.plain[i].clone()], now);
        let (day, part) = said.timed();
        day || part || !said.order.is_empty()
    };
    if name.is_empty() && matches!(kind, Kind::Reminder | Kind::Alarm) && !(1..at).any(picks) {
        return None;
    }
    let sentence = || tidy(&w.raw[..end]);
    let ask = |question, sentence| Some(Local::AskWhen { question, sentence });
    // Odpověď se připojí za větu bez času, který v ní nešel použít.
    let without_time = |name: &str| format!("{} {name}", tidy(&w.raw[..=at])).trim().to_string();
    let Ok(Destination { to, .. }) = found else {
        // „Přelož připomínku do angličtiny“ není odložení.
        let translates = w.is(0, &["preloz", "prelozte"]);
        // „Přesuň úkol do projektu“ nebo „do práce“ není o čase.
        let files = |i: usize| {
            let word = w.at(i);
            word.starts_with("projekt")
                || word.starts_with("kategori")
                || Category::named(word).is_some()
        };
        let postpones = match kind {
            Kind::Reminder | Kind::Alarm | Kind::Routine | Kind::Event => true,
            Kind::Task => !(end..w.raw.len()).any(files),
            _ => false,
        };
        if translates || !postpones {
            return None;
        }
        // Délku s hodinou („o den v deset“) kalendář nezkouší, zapsal by z ní jiný čas.
        let calendar = (kind == Kind::Event && !w.is(end, &["o"])).then(calendar);
        return calendar
            .flatten()
            .or_else(|| ask(TO_WHEN.now(), sentence()));
    };
    // Úkol hodinu nemá, v tu hodinu se tedy připomene.
    let remind = |at| Action::Remind {
        at,
        text: say!("úkol {name}", "task {name}"),
        repeat: when::Repeat::Jednou,
        home: false,
    };
    let action = match (kind, to) {
        (Kind::Task, _) if name.is_empty() => {
            return Some(Local::Say(say!(
                "Který úkol mám odložit?",
                "Which task should I postpone?"
            )));
        }
        (Kind::Task, Some(Moved::At(at))) => remind(at),
        (Kind::Task, Some(Moved::Clock(clock))) => {
            let today = now.stamp().div_euclid(DAY) * DAY + clock;
            remind(if today > now.stamp() {
                today
            } else {
                today + DAY
            })
        }
        (Kind::Task, Some(Moved::Day(day))) => {
            let day = Now::from_stamp(day);
            Action::EditTask {
                task: name,
                change: format!("termín {}. {}. {}", day.day, day.month, day.year), // jen česky: čte `edit_id`
            }
        }
        // Úkol hodinu nemá, s ní se bude připomínat.
        (Kind::Task, Some(Moved::By(by))) if by != 0 && by % DAY == 0 => {
            let earlier = if by < 0 { " dřív" } else { "" }; // jen česky: změnu čte `edit_id`
            Action::EditTask {
                task: name,
                change: format!("termín o {} dní{earlier}", (by / DAY).abs()), // jen česky: čte `edit_id`
            }
        }
        // Připomínka za hodinu by byla pravý opak toho, co zaznělo.
        (Kind::Task, Some(Moved::By(by))) if by < 0 => {
            return ask(TO_WHEN.now(), without_time(&name));
        }
        // Na den nebo hodinu událost přesouvá kalendář.
        (Kind::Event, Some(Moved::By(by))) => {
            // „Zítřejší“ před druhem je den; pořadí a jiný přívlastek zůstanou v názvu.
            let (mut day, mut words) = (None, Vec::new());
            for i in 1..at {
                match reminders::day_named(w.at(i)) {
                    Some(said) => day = when::details(said, now, false).day,
                    None if wording::is_small(w.at(i)) || wording::is_repeating(w.at(i)) => {}
                    None => words.push(w.raw[i]),
                }
            }
            // „Schůzka“ bývá v názvu události, „událost“ ne.
            if !w.at(at).starts_with("udalost") {
                words.push(w.raw[at]);
            }
            words.push(&name);
            let query = words.join(" ").trim().to_string();
            if query.is_empty() {
                return Some(Local::Say(say!(
                    "Kterou událost mám odložit?",
                    "Which event should I move?"
                )));
            }
            Action::Calendar(Ask::Shift(query, by, day))
        }
        (Kind::Reminder | Kind::Alarm | Kind::Routine, None) => {
            return ask(super::agenda::PAST.now(), without_time(&name));
        }
        (Kind::Routine, Some(to)) => Action::MoveRoutine { which: name, to },
        (Kind::Reminder | Kind::Alarm, Some(to)) => {
            // „Zítřejší“ před druhem vybírá, „budík“ se hledá jako slovo.
            let chosen = (1..at).filter_map(|i| {
                reminders::day_named(w.at(i)).or_else(|| picks(i).then(|| w.raw[i]))
            });
            let mut which: Vec<&str> = chosen.collect();
            which.extend((kind == Kind::Alarm).then_some("budík")); // jen česky: hledá se jako slovo
            which.push(&name);
            Action::MoveReminder {
                which: which.join(" ").trim().to_string(),
                to,
            }
        }
        _ => return None,
    };
    Some(Local::Do(action))
}

const TO_WHEN: Text = Text("Na kdy to mám odložit?", "When should I move it to?");

/// Změna nebo smazání úkolu, který věta jmenuje hned za slovesem.
pub(super) fn change(text: &str) -> Option<Local> {
    let w = Words::new(text);
    if w.plain.len() > 40 {
        return None;
    }
    change_task(&w).map(Local::Do)
}

fn task(w: &Words) -> Option<Action> {
    if w.is(0, ADD) {
        let mut at = w.skip(1, &["si", "me", "novi", "mezi", "do", "mi", "jeste"]);
        // „Přidej důležitý pracovní úkol …“
        let mut extra = String::new();
        let mut repeats = false;
        while !w.is(at, TASK) {
            let word = w.at(at);
            if wording::is_repeating(word) {
                repeats = true;
                at += 1 + usize::from(w.is(at + 1, &["se"]));
                continue;
            }
            if let Some(c) = Category::named(word) {
                // Změnu čte `edit_id` česky.
                let name = crate::reply::within(crate::reply::Lang::Cs, || c.name());
                extra += &format!(", kategorie {name}");
            } else if ["dulezit", "urgentn", "nalehav"]
                .iter()
                .any(|s| word.starts_with(s))
            {
                extra += ", důležité"; // jen česky: čte se znovu jako povel
            } else {
                return None;
            }
            at += 1;
        }
        let text = w.rest(at + 1)?;
        let now = Now::local();
        // „Dej mi úkoly na zítra“ chce výpis. „Pravidelný úkol“, u kterého nezaznělo, jak
        // často, by se zapsal jako jednorázový.
        if tasks::is_property(&text, now) && !w.is(at + 1, &["projekt"])
            || tasks::has_more_days(&text, now)
            || repeats && tasks::read(&text, now).every.is_none()
        {
            return None;
        }
        return Some(Action::AddTask(text + &extra));
    }
    change_task(w).or_else(|| list_tasks(w))
}

/// „Přidej nový úkol“: chybí název i termín. `head`: slova před slovem „úkol“. Jiný přívlastek
/// než důležitost formulář neumí, takovou větu vyřídí někdo jiný.
pub(super) fn empty_task(head: &[&str]) -> Option<Local> {
    let head = head.join(" ");
    let w = Words::new(&head);
    let mut important = false;
    for word in &w.plain {
        let word = word.as_str();
        if ["dulezit", "urgentn", "nalehav"]
            .iter()
            .any(|s| word.starts_with(s))
        {
            important = true;
        } else if !ADD.contains(&word)
            && ![
                "si", "me", "novi", "mezi", "do", "mi", "jeste", "nastav", "udelej",
            ]
            .contains(&word)
        {
            return None;
        }
    }
    let sentence = match important {
        true => super::ADD_IMPORTANT_TASK,
        false => super::ADD_TASK,
    };
    let question = Text("Jaký úkol mám přidat?", "What task should I add?").now();
    let mut local = Local::form(About::Task, question, sentence.into());
    if let Local::Form { form, .. } = &mut local {
        let field = form.fields.iter_mut().find(|f| f.key == "dulezity");
        if let Some(field) = field.filter(|_| important) {
            field.value = Some(crate::form::Value::Yes(true));
        }
    }
    Some(local)
}

fn change_task(w: &Words) -> Option<Action> {
    let w = &w.without_repeating();
    // „Připoj k úkolu účetní soubor faktura“, „přilož fakturu k úkolu účetní“
    if w.is(0, &["pripoj", "priloz", "pripni"]) {
        let at = w.find(1, &["ukolu"])?;
        let kind = &["soubor", "dokument", "prilohu", "obrazek", "fotku"];
        let (task, file) = match w.find(at + 1, kind) {
            Some(file) => (w.text(at + 1, file)?, w.rest(file + 1)?),
            None => (
                w.rest(at + 1)?,
                w.text(w.skip(1, kind), at - usize::from(at > 1))?,
            ),
        };
        return Some(Action::Attach { task, file });
    }
    if w.is(0, &["smaz", "zrus", "vimaz"]) && w.is(1, &["ukol"]) {
        return Some(Action::EditTask {
            task: w.rest(2)?,
            change: "smazat".into(),
        });
    }
    // „Úkolu účetní dej vysokou prioritu“, „nastav úkolu účetní termín do pátku“
    if w.is(0, &["nastav", "dej", "zmen"]) && w.is(1, &["ukolu", "u"]) {
        let from = if w.is(1, &["u"]) { 3 } else { 2 };
        let property = w.find(
            from + 1,
            &[
                "prioritu",
                "termin",
                "kategorii",
                "projekt",
                "visokou",
                "nizkou",
                "beznou",
                "opakovani",
            ],
        )?;
        // „kategorii na práci“, „termín na pátek“
        let kind = w.at(property).to_string();
        let mut rest = w.rest(property)?;
        if ["opakovani", "termin"].contains(&kind.as_str()) {
            rest = w.rest(property + 1)?;
        }
        return Some(Action::EditTask {
            task: w.text(from, property)?,
            change: rest,
        });
    }
    // „Odlož úkol účetní na pátek“
    if let Some(Local::Do(action @ Action::EditTask { .. })) = moved(w, Now::local(), || None) {
        return Some(action);
    }
    if w.is(0, &["prirad", "zarad"]) && w.is(1, &["ukol"]) {
        let at = w.find(3, &["projektu", "kategorie"])?;
        return Some(Action::EditTask {
            task: w.text(2, at - 1)?,
            change: w.rest(at)?,
        });
    }
    // „Úkol účetní je důležitý“, „úkol účetní nespěchá“
    if w.is(0, &["ukol"]) && w.plain.len() >= 3 {
        let last = w.at(w.plain.len() - 1);
        let is = w.at(w.plain.len() - 2) == "je";
        let change = match last {
            "nespecha" => "nespěchá", // jen česky: změnu čte `edit_id`
            "dulezite" | "duleziti" | "urgentni" | "nalehavi" if is => "důležité", // jen česky: totéž
            _ => return None,
        };
        let to = w.plain.len() - 1 - usize::from(is);
        return Some(Action::EditTask {
            task: w.text(1, to)?,
            change: change.into(),
        });
    }
    None
}

fn list_tasks(w: &Words) -> Option<Action> {
    let asks = w.is(
        0,
        &[
            "jake",
            "ktere",
            "co",
            "precti",
            "ukaz",
            "vipis",
            "rekni",
            "ukoli",
            "seznam",
            "mam",
            "dulezite",
            "pracovni",
            "osobni",
            "opakovane",
            "moje",
        ],
    );
    let about = w.plain.iter().any(|p| p.starts_with("ukol")) || w.find(0, &["terminu"]).is_some();
    if asks && about {
        let words = w.rest(0)?;
        let filter = Filter::read(&words)?;
        return Some(match filter.is_empty() {
            true => Action::SpeakTasks,
            false => Action::ListTasks(words),
        });
    }
    None
}

fn habit(w: &Words) -> Option<Action> {
    let at = w.find(0, HABIT)?;
    let name = || w.rest(at + 1);
    // „Mám zvyk chodit pozdě spát“ nic neodškrtává.
    let done = ["splnen", "splnil", "hotov", "odskrtn"];
    let says_done = (0..at).any(|i| done.iter().any(|d| w.at(i).starts_with(d)));
    if w.is(0, &["mam"]) && !says_done {
        return None;
    }
    let ask = if w.is(0, ADD) && at <= 3 {
        habits::Ask::New(name()?)
    } else if w.is(0, &["smaz", "zrus", "vimaz"]) && at == 1 {
        habits::Ask::Remove(name()?)
    } else if w.is(
        0,
        &[
            "splnil", "splnila", "splneno", "odskrtni", "splnen", "zapis", "mam",
        ],
    ) && at <= 4
    {
        habits::Ask::Mark(name()?)
    } else if w.is(
        0,
        &[
            "jak", "jake", "co", "ukaz", "precti", "moje", "naviki", "rekni",
        ],
    ) && at + 1 >= w.plain.len()
    {
        habits::Ask::List
    } else {
        return None;
    };
    Some(Action::Habit(ask))
}

fn project(w: &Words) -> Option<Action> {
    let at = w.find(0, &["projekt", "projekti", "projektech", "projektu"])?;
    let name = || w.rest(at + 1);
    let ask = if w.is(0, &["zaloz", "vitvor", "pridej", "novi"])
        && at <= 2
        && w.is(at, &["projekt", "projekti"])
        // „Přidej úkol projekt Luna dokončit“
        && !w.is(at - 1, TASK)
    {
        projects::Ask::New(name()?)
    } else if w.is(0, &["dokonci", "uzavri", "ukonci"]) && at == 1 {
        projects::Ask::Finish(name()?)
    } else if w.is(0, &["projekt"]) && w.is(w.plain.len() - 1, &["hotovi", "dokonceni"]) {
        let end = w.plain.len() - 1;
        projects::Ask::Finish(w.text(1, w.find(1, &["je"]).unwrap_or(end))?)
    } else if w.is(0, &["jak", "stav", "ukaz"]) && at + 1 < w.plain.len() {
        // „Jak je na tom projekt Luna“, „jak pokračuje projekt Luna“
        let known = [
            "je",
            "na",
            "tom",
            "to",
            "s",
            "pokracuje",
            "vipada",
            "mi",
            "se",
            "dari",
        ];
        if (1..at).any(|i| !w.is(i, &known)) {
            return None;
        }
        projects::Ask::Status(name()?)
    } else if w.is(
        0,
        &[
            "jake", "ukaz", "precti", "moje", "projekti", "seznam", "prehled", "co",
        ],
    ) && at + 1 == w.plain.len()
        && at <= 3
    {
        projects::Ask::List
    } else {
        return None;
    };
    Some(Action::Project(ask))
}

fn time(w: &Words) -> Option<Action> {
    use tracking::Ask;
    // jen česky: slova k rozpoznání
    let start = [
        "začni měřit čas na",
        "začni měřit čas",
        "začni měřit",
        "spusť měření času na",
        "spusť měření času",
        "spusť měření",
        "měř čas na",
        "měř mi čas na",
        "měř čas",
        "začínám pracovat na",
        "začal jsem pracovat na",
        "začala jsem pracovat na",
    ];
    let started = start.iter().find_map(|p| {
        w.starts(p)
            .map(|at| (at, p.contains("čas") || p.contains("pracovat"))) // jen česky: slova k rozpoznání
    });
    if let Some((at, sure)) = started {
        // „Spusť měření rychlosti internetu“ o čase není.
        if !sure && at < w.plain.len() && !w.is(at, &["na", "projekt", "projektu"]) {
            return None;
        }
        let at = w.skip(at, &["na", "projekt", "projektu"]);
        return Some(Action::Time(Ask::Start(w.rest(at).unwrap_or_default())));
    }
    let whole = |phrases: &[&str]| {
        phrases
            .iter()
            .any(|p| w.starts(p).is_some_and(|n| n == w.plain.len()))
    };
    // jen česky: slova k rozpoznání
    if whole(&[
        "přestaň měřit",
        "přestaň měřit čas",
        "zastav měření",
        "zastav měření času",
        "ukonči měření",
        "ukonči měření času",
        "konec měření",
        "konec měření času",
        "zastav čas",
        "vypni měření času",
    ]) {
        return Some(Action::Time(Ask::Stop));
    }
    // jen česky: slova k rozpoznání
    if whole(&[
        "co teď měříš",
        "co měříš",
        "co se měří",
        "měříš čas",
        "jak dlouho už pracuju",
        "jak dlouho už pracuji",
        "jak dlouho pracuju",
    ]) {
        return Some(Action::Time(Ask::Now));
    }
    // „Kolik času jsem dnes strávil na Luně“, „kolik hodin jsem tento týden pracoval“
    let asks = w.is(0, &["kolik"]) && w.is(1, &["casu", "hodin"])
        || w.is(0, &["na"]) && w.is(1, &["cem"])
        || w.is(0, &["prehled"]) && w.is(1, &["casu"]);
    if !asks {
        return None;
    }
    let verbs = [
        "stravil",
        "stravila",
        "pracoval",
        "pracovala",
        "venoval",
        "venovala",
        "odpracoval",
        "odpracovala",
        "delal",
        "delala",
    ];
    let verb = w.find(2, &verbs);
    if verb.is_none() && !w.is(0, &["prehled"]) {
        return None;
    }
    let range = [
        (&["dnes", "dneska"][..], Range::Dnes),
        (&["tiden"][..], Range::Tyden),
        (&["mesic"][..], Range::Mesic),
    ];
    let kdy = range
        .iter()
        .find(|(words, _)| w.find(2, words).is_some())
        .map_or(Range::Tyden, |(_, r)| *r);
    let time = [
        "dnes", "dneska", "tento", "tenhle", "tiden", "mesic", "za", "jsem", "uz", "casu", "praci",
        "tim", "v", "tomto",
    ];
    let about = verb.and_then(|v| w.find(v + 1, &["na", "nad", "projektu"]));
    let named = about.map(|at| {
        let from = w.skip(at, &["na", "nad", "projektu", "projektem"]);
        let to = (from..w.plain.len())
            .find(|i| w.is(*i, &time))
            .unwrap_or(w.plain.len());
        from..to
    });
    let co = named.clone().and_then(|n| w.text(n.start, n.end));
    // Něco, čemu nerozumím, posoudí model.
    let known = |i: usize| {
        w.is(i, &time)
            || w.is(i, &verbs)
            || w.is(i, &["na", "nad", "cem", "si", "projektu", "projektem"])
    };
    let inside = |i: &usize| named.as_ref().is_some_and(|n| n.contains(i));
    let past = w.find(
        2,
        &[
            "vcera",
            "predevcirem",
            "minuli",
            "minulem",
            "loni",
            "lonskem",
        ],
    );
    if past.is_some() || (2..w.plain.len()).any(|i| !inside(&i) && !known(i)) {
        return None;
    }
    Some(Action::Time(Ask::Report { co, kdy }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(text: &str) -> Option<Action> {
        planning(text).map(|l| match l {
            Local::Do(action) => action,
            other => panic!("{other:?}"),
        })
    }

    fn edit(task: &str, change: &str) -> Option<Action> {
        Some(Action::EditTask {
            task: task.into(),
            change: change.into(),
        })
    }

    #[test]
    fn tasks_are_understood_with_their_properties() {
        let add = |text: &str| Some(Action::AddTask(text.into()));
        assert_eq!(
            action("Luno, přidej úkol zavolat účetní."),
            add("zavolat účetní")
        );
        assert_eq!(
            action("Přidej důležitý pracovní úkol poslat nabídku do pátku"),
            add("poslat nabídku do pátku, důležité, kategorie práce")
        );
        assert_eq!(action("přidej do úkolů koupit mléko"), add("koupit mléko"));
        assert_eq!(action("jaké mám úkoly"), Some(Action::SpeakTasks));
        for text in [
            "jaké mám pracovní úkoly",
            "co mám po termínu",
            "úkoly na dnes",
        ] {
            assert_eq!(action(text), Some(Action::ListTasks(text.into())), "{text}");
        }
        assert_eq!(
            action("nastav úkolu účetní vysokou prioritu"),
            edit("účetní", "vysokou prioritu")
        );
        assert_eq!(
            action("nastav úkolu zavolat účetní termín do pátku"),
            edit("zavolat účetní", "do pátku")
        );
        assert_eq!(
            action("zařaď úkol účetní do kategorie finance"),
            edit("účetní", "kategorie finance")
        );
        assert_eq!(
            action("přiřaď úkol účetní k projektu Nový web"),
            edit("účetní", "projektu Nový web")
        );
        assert_eq!(
            action("úkol účetní je důležitý"),
            edit("účetní", "důležité")
        );
        assert_eq!(action("smaž úkol účetní"), edit("účetní", "smazat"));
        let attach = |task: &str, file: &str| {
            Some(Action::Attach {
                task: task.into(),
                file: file.into(),
            })
        };
        assert_eq!(
            action("připoj k úkolu účetní soubor faktura leden"),
            attach("účetní", "faktura leden")
        );
        assert_eq!(
            action("přilož fakturu k úkolu účetní"),
            attach("účetní", "fakturu")
        );
        for text in [
            "jaké úkoly mi dal Petr",
            "co je to úkol",
            "nepřidávej úkol",
            "dej mi vodu",
            "kolik času jsem včera strávil na Luně",
            "kolik času jsem minulý týden strávil na Luně",
            "kolik hodin strávil Armstrong na Měsíci",
            "mám zvyk chodit pozdě spát",
            "spusť měření rychlosti internetu",
        ] {
            assert_eq!(action(text), None, "{text}");
        }
    }

    /// Změna, kterou věta popíše, se u úkolu opravdu pozná.
    #[test]
    fn spoken_changes_are_readable() {
        for text in [
            "nastav úkolu účetní vysokou prioritu",
            "nastav úkolu účetní termín do pátku",
            "nastav úkolu účetní kategorii práce",
            "zařaď úkol účetní do kategorie finance",
            "přiřaď úkol účetní k projektu Nový web",
            "odlož úkol účetní na zítra",
            "úkol účetní nespěchá",
        ] {
            let Some(Action::EditTask { task, change }) = action(text) else {
                panic!("{text}");
            };
            assert_eq!(task, "účetní", "{text}");
            assert!(
                tasks::Said::default().property(&change, Now::local()),
                "{text}: {change}"
            );
        }
    }

    #[test]
    fn habits_projects_and_time_are_understood() {
        use habits::Ask as H;
        use projects::Ask as P;
        use tracking::Ask as T;
        for (text, wanted) in [
            (
                "přidej návyk běhat třikrát týdně",
                Action::Habit(H::New("běhat třikrát týdně".into())),
            ),
            (
                "splnil jsem návyk běhání",
                Action::Habit(H::Mark("běhání".into())),
            ),
            (
                "odškrtni návyk cvičit",
                Action::Habit(H::Mark("cvičit".into())),
            ),
            ("jak jsem na tom s návyky", Action::Habit(H::List)),
            ("smaž návyk běhat", Action::Habit(H::Remove("běhat".into()))),
            (
                "založ projekt Nový web do konce března",
                Action::Project(P::New("Nový web do konce března".into())),
            ),
            (
                "jak je na tom projekt Luna?",
                Action::Project(P::Status("Luna".into())),
            ),
            ("jaké mám projekty", Action::Project(P::List)),
            (
                "projekt Luna je hotový",
                Action::Project(P::Finish("Luna".into())),
            ),
            (
                "začni měřit čas na projektu Luna",
                Action::Time(T::Start("Luna".into())),
            ),
            (
                "začínám pracovat na fakturách",
                Action::Time(T::Start("fakturách".into())),
            ),
            ("přestaň měřit čas", Action::Time(T::Stop)),
            (
                "kolik času jsem dnes strávil na Luně",
                Action::Time(T::Report {
                    co: Some("Luně".into()),
                    kdy: Range::Dnes,
                }),
            ),
            (
                "kolik hodin jsem tento měsíc pracoval",
                Action::Time(T::Report {
                    co: None,
                    kdy: Range::Mesic,
                }),
            ),
            (
                "na čem jsem tento týden pracoval",
                Action::Time(T::Report {
                    co: None,
                    kdy: Range::Tyden,
                }),
            ),
        ] {
            assert_eq!(action(text), Some(wanted), "{text}");
        }
        for text in [
            "kolik času zbývá do Vánoc",
            "kolik hodin má den",
            "jak dlouho se vaří vejce",
            "co je projekt Manhattan",
            "otevři složku projekty",
            "začni od začátku",
            "jak se zbavit zlozvyku",
        ] {
            assert_eq!(action(text), None, "{text}");
        }
    }
}
