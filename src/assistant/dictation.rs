//! Diktování: každou další větu Luna napíše tam, kde je kurzor.
//!
//! Píše jen to, co zaznělo bez oslovení. „Luno, …“ zůstává povelem i uprostřed diktátu.
//! Obsah se nikam nezapisuje.
//!
//! Opravit jde jen to, co Luna v tomhle okně sama napsala a na co od té doby nikdo nesáhl.
//! Kurzor je na konci, proto se smaže a napíše znovu všechno od opravovaného místa.

use super::*;
use crate::{dictionary, hands::Typing, reply::Text};

const CHANGED: Text = Text(
    "V okně se mezitím něco změnilo, radši nic nepřepisuji.",
    "Something changed in the window in the meantime, so I will not rewrite anything.",
);
const NOTHING: Text = Text(
    "V tomhle okně jsem zatím nic nenapsala.",
    "I have not typed anything in this window yet.",
);

/// Po takovém tichu diktování skončí samo.
const LIMIT: Duration = Duration::from_secs(3 * 60);

/// Než se okno po přepnutí dostane dopředu.
#[cfg(not(test))]
const SETTLE: Duration = Duration::from_millis(300);
#[cfg(test)]
const SETTLE: Duration = Duration::ZERO;

/// Okno, které uživatel jmenoval. Píše se do něj, i když mezitím klikne jinam.
struct Target {
    name: String,
    /// Program okna. Aplikace jich může mít víc, třeba nový dokument.
    program: String,
}

pub(super) struct Dictation {
    target: Option<Target>,
    /// Kam šla poslední věta.
    window: Option<isize>,
    /// Napsané kusy, aby šly po jednom smazat a opravit.
    pieces: Vec<String>,
    /// Stojí první kus na začátku řádku?
    fresh_line: bool,
    count: usize,
    /// Sáhl od posledního zápisu do okna někdo jiný? Pak se nic nepřepisuje.
    touched: bool,
    /// [`Tools::touches`] při posledním zápisu.
    touches: u64,
    typing: Option<Typing>,
    /// Klávesa na mluvení pro [`Typing::watch`].
    key: u16,
    until: Instant,
}

#[derive(Debug, PartialEq)]
pub(super) enum Said {
    End,
    Erase,
    /// Smaže tolik posledních slov.
    EraseWords(usize),
    Replace {
        old: String,
        new: String,
        /// Nové slovo zaznělo v sedmém pádě a do věty se teprve musí vyskloňovat.
        inflect: bool,
    },
    /// Text, `\n` jsou konce řádků.
    Write(String),
}

/// Rozliší diktovaný text a povely k němu.
pub(super) fn parse(text: &str) -> Said {
    let words = normalize(text);
    let joined = words.join(" ");
    if is_end(text) {
        return Said::End;
    }
    if english_words(text) == "delete that" {
        return Said::Erase;
    }
    if [
        "smaz to",
        "smaz posledni vetu",
        "smaz tu vetu",
        "skrtni to",
        "skrtni posledni vetu",
        "skrtni tu vetu",
    ]
    .contains(&joined.as_str())
    {
        return Said::Erase;
    }
    if let Some(edit) = english_edit(text).or_else(|| edit(text, &words)) {
        return edit;
    }
    // „Nový řádek“ je povel, jen když stojí sám mezi čárkami nebo tečkami.
    let mut out = String::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let end = rest
            .find([',', '.', '!', '?', ';', ':'])
            .map_or(rest.len(), |i| i + 1);
        let (part, after) = rest.split_at(end);
        let lines = match (
            normalize(part).join(" ").as_str(),
            english_words(part).as_str(),
        ) {
            ("novi radek" | "dalsi radek", _) | (_, "new line") => 1,
            ("novi odstavec" | "dalsi odstavec", _) | (_, "new paragraph") => 2,
            _ => 0,
        };
        if lines > 0 {
            let kept = out.trim_end().trim_end_matches(',').len();
            out.truncate(kept);
            out.extend(std::iter::repeat_n('\n', lines));
            rest = after.trim_start();
        } else {
            out += part;
            let gap = after.len() - after.trim_start().len();
            out += &after[..gap];
            rest = &after[gap..];
        }
    }
    Said::Write(out)
}

/// Slova malými písmeny a bez interpunkce. Anglická diktovaná věta se nepřevádí, povelem je
/// jen celá z krátkého seznamu.
fn english_words(text: &str) -> String {
    let raw: Vec<&str> = text.split_whitespace().collect();
    crate::english::plain(&raw).join(" ")
}

/// „Delete the last two words“, „replace X with Y“. Jedno slovo za jedno, bez skloňování.
fn english_edit(text: &str) -> Option<Said> {
    let said = english_words(text);
    let words: Vec<&str> = said.split(' ').collect();
    if let ["delete", rest @ ..] = &words[..] {
        let rest = rest.strip_prefix(&["the"]).unwrap_or(rest);
        let ["last", rest @ ..] = rest else {
            return None;
        };
        let rest: Vec<String> = rest.iter().map(|w| w.to_string()).collect();
        let (count, used) = crate::english::number(&rest).unwrap_or((1, 0));
        let ends = matches!(&rest[used..], [w] if w == "word" || w == "words");
        return (ends && count > 0).then_some(Said::EraseWords(count as usize));
    }
    let (old, new) = match &words[..] {
        ["replace", _, "with", _] | ["correct", _, "to", _] => (1, 3),
        ["instead", "of", _, "write", _] => (2, 4),
        _ => return None,
    };
    if ["it", "that", "this", "them"].contains(&words[old]) {
        return None;
    }
    let spoken: Vec<&str> = text.split_whitespace().map(bare).collect();
    (spoken.len() == words.len()).then(|| Said::Replace {
        old: spoken[old].into(),
        new: spoken[new].into(),
        inflect: false,
    })
}

/// Oprava jen celou větou, která nic jiného neříká. Všechno ostatní je diktovaný text.
fn edit(text: &str, words: &[String]) -> Option<Said> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if let ["smaz", "posledni" | "poslednich", rest @ ..] = &words[..] {
        let rest: Vec<String> = rest.iter().map(|w| w.to_string()).collect();
        let (count, used) = when::number(&rest).unwrap_or((1, 0));
        let ends = matches!(&rest[used..], [w] if ["slovo", "slova", "slov"].contains(&w.as_str()));
        return (ends && count > 0).then_some(Said::EraseWords(count as usize));
    }
    let spoken: Vec<&str> = text.split_whitespace().map(bare).collect();
    // Slovo s pomlčkou uvnitř je jedno, samotná pomlčka žádné.
    if spoken.len() != words.len() {
        return None;
    }
    let (old, new, inflect) = match &words[..] {
        ["misto", _, "napis", _] => (1, 3, false),
        ["oprav", _, "na", _] => (1, 3, false),
        ["nahrad", _, _] => (1, 2, true),
        _ => return None,
    };
    // „Místo toho napiš zprávu“ neříká, které slovo je špatně.
    if ["to", "toho", "tohle", "tohoto", "ho"].contains(&words[old]) {
        return None;
    }
    Some(Said::Replace {
        old: spoken[old].into(),
        new: spoken[new].into(),
        inflect,
    })
}

/// Slovo bez čárek, teček a uvozovek kolem.
fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

pub(super) fn is_end(text: &str) -> bool {
    if ["stop dictation", "end dictation"].contains(&english_words(text).as_str()) {
        return true;
    }
    let words = normalize(text);
    let has = |starts: &[&str]| {
        words
            .iter()
            .any(|w| starts.iter().any(|s| w.starts_with(s)))
    };
    words.len() <= 4
        && (has(&[
            "konec", "ukonci", "vipni", "prestan", "stop", "dost", "hotovo",
        ]) && has(&["dikt", "psat", "psani"]))
        || wake::is_goodbye(text)
}

impl Assistant {
    /// Bez jména se píše tam, kde je kurzor.
    pub(super) async fn start_dictation(&mut self, app: Option<String>) {
        if self.phone.is_some() {
            return self.finish(&say!(
                "Diktovat do oken jde jen u počítače.",
                "Dictating into windows only works at the computer."
            ));
        }
        if !self.store.get().poslouchat_osloveni {
            return self.finish(&say!(
                "K diktování musím poslouchat i bez klávesy. Zapnete to v nastavení.",
                "To dictate I have to listen without the key too. You can turn it on in settings."
            ));
        }
        let key = parse_key(&self.store.get().klavesa).map_or(0, |k| k.scan_code());
        let mut target = None;
        let mut said = say!(
            "Diktujte. Skončíte slovy konec diktování.",
            "Go ahead. Say end dictation to finish."
        );
        if let Some(app) = app {
            let (tools, name) = (Arc::clone(&self.tools), app.clone());
            let shown = crate::reply::spawn_blocking(move || {
                let (name, opened) = tools.show_for_dictation(&name)?;
                // Okno se dopředu dostane až za okamžik.
                std::thread::sleep(SETTLE);
                anyhow::Ok((name, opened, tools.front()?.1))
            });
            match shown.await {
                Ok(Ok((name, opened, program))) => {
                    said = if opened {
                        say!(
                            "Otevřela jsem {name}. Klikněte, kam mám psát, a diktujte.",
                            "I opened {name}. Click where I should type and dictate."
                        )
                    } else {
                        say!(
                            "Píšu do {name}, diktujte. Skončíte slovy konec diktování.",
                            "Typing into {name}, go ahead. Say end dictation to finish."
                        )
                    };
                    target = Some(Target { name, program });
                }
                Ok(Err(e)) => {
                    crate::problem!("diktování: {e:#}"; "dictation: {e:#}");
                    said = say!(
                        "Okno {app} jsem nenašla. Klikněte, kam mám psát, a diktujte.",
                        "I did not find the {app} window. Click where I should type and dictate."
                    );
                }
                Err(_) => return self.fail(INTERNAL.now()),
            }
        }
        self.dictation = Some(Dictation::new(target, key, self.tools.touches()));
        self.finish(&said);
    }

    pub(super) fn is_dictating(&self) -> bool {
        self.dictation.is_some()
    }

    pub(super) fn end_dictation(&mut self) {
        match self.dictation.take() {
            Some(done) if done.count > 0 => {
                self.finish(&say!("Diktování končí.", "Dictation is over."));
            }
            Some(_) => self.finish(&say!(
                "Diktování končí, nic jsem nenapsala.",
                "Dictation is over, I did not type anything."
            )),
            None => self.finish(&say!(
                "Teď nic nediktujete.",
                "You are not dictating anything now."
            )),
        }
    }

    /// Po delším tichu nesmí Luna psát, co si lidé v místnosti povídají.
    pub(super) fn watch_dictation(&mut self) {
        let talking = self.ear.is_user_talking();
        if let Some(d) = &mut self.dictation {
            if talking {
                d.until = Instant::now() + LIMIT;
            } else if d.until < Instant::now() {
                self.end_dictation();
            }
        }
    }

    pub(super) async fn dictate(&mut self, text: &str) {
        let Some(mut d) = self.dictation.take() else {
            return;
        };
        d.until = Instant::now() + LIMIT;
        if wake::is_murmur(text) {
            self.dictation = Some(d);
            return self.settle();
        }
        let said = parse(text);
        if said == Said::End {
            self.dictation = Some(d);
            return self.end_dictation();
        }
        let tools = Arc::clone(&self.tools);
        let done = crate::reply::spawn_blocking(move || {
            let result = d.write(&tools, said);
            (d, result)
        })
        .await;
        let Ok((d, result)) = done else {
            self.fail(INTERNAL.now());
            return self.speak(&say!(
                "Omlouvám se, diktování skončilo chybou.",
                "Sorry, dictation ended with an error."
            ));
        };
        // Chyba diktování nekončí, další věty by se jinak braly jako povely.
        self.dictation = Some(d);
        match result {
            Ok(Done::Shown(text)) => self.hud.set(State::Done, &text),
            Ok(Done::Told(text)) => {
                self.hud.set(State::Done, &text);
                self.speak(&text);
            }
            Err(e) => {
                self.fail(&format!("{e:#}"));
                self.speak(&say!(
                    "Tohle jsem nenapsala: {e}.",
                    "I did not type this: {e}."
                ));
            }
        }
    }
}

enum Done {
    /// Ukáže se na obrazovce.
    Shown(String),
    /// Luna to řekne.
    Told(String),
}

impl Dictation {
    fn new(target: Option<Target>, key: u16, touches: u64) -> Self {
        Self {
            target,
            window: None,
            pieces: Vec::new(),
            fresh_line: true,
            count: 0,
            touched: false,
            touches,
            typing: None,
            key,
            until: Instant::now() + LIMIT,
        }
    }

    /// Napíše nebo smaže text a vrátí, co ukázat na obrazovce.
    fn write(&mut self, tools: &Tools, said: Said) -> Result<Done> {
        let (mut window, program) = tools.front()?;
        if let Some(target) = self.target.as_ref().filter(|t| t.program != program) {
            tools.show_for_dictation(&target.name)?;
            std::thread::sleep(SETTLE);
            let front = tools.front()?;
            anyhow::ensure!(
                front.1 == target.program,
                "{}",
                say!(
                    "okno {} se nepodařilo dát dopředu",
                    "the {} window could not be brought to the front",
                    target.name
                )
            );
            window = front.0;
        }
        if self.window != Some(window) {
            self.pieces.clear();
            self.fresh_line = true;
        }
        self.touched |=
            tools.touches() != self.touches || self.typing.as_ref().is_some_and(Typing::touched);
        let mut pieces = self.pieces.clone();
        match said {
            Said::Write(text) => {
                let fresh = pieces.last().map_or(self.fresh_line, |p| p.ends_with('\n'));
                if self.touched {
                    // Co je v okně teď, Luna neví. Opravovat půjde až to, co napíše odteď.
                    pieces.clear();
                    self.pieces.clear();
                    self.fresh_line = fresh;
                    self.typing = None;
                }
                let shown = text.trim().replace('\n', " ");
                let begins = fresh || text.starts_with('\n');
                pieces.push(if begins { text } else { format!(" {text}") });
                self.put(tools, pieces)?;
                self.count += 1;
                return Ok(Done::Shown(shown));
            }
            Said::Erase | Said::EraseWords(_) if pieces.is_empty() => {
                return Ok(Done::Told(NOTHING.now().into()));
            }
            _ if self.touched && !pieces.is_empty() => return Ok(Done::Told(CHANGED.now().into())),
            Said::EraseWords(count) => {
                for _ in 0..count {
                    if pieces.is_empty() {
                        break;
                    }
                    erase_word(&mut pieces);
                }
            }
            Said::Replace { old, new, inflect } => {
                if let Err(told) = replace(&mut pieces, &old, &new, inflect) {
                    return Ok(Done::Told(told));
                }
                self.put(tools, pieces)?;
                return Ok(Done::Shown(say!("Opraveno", "Fixed")));
            }
            // Konec vyřídí už `dictate`.
            Said::Erase | Said::End => drop(pieces.pop()),
        }
        self.put(tools, pieces)?;
        Ok(Done::Shown(say!("Smazáno", "Deleted")))
    }

    /// Změní napsané na `pieces`: smaže a napíše jen to, co se od konce liší.
    fn put(&mut self, tools: &Tools, pieces: Vec<String>) -> Result<()> {
        let (old, new) = (self.pieces.concat(), pieces.concat());
        let same = old.chars().zip(new.chars()).take_while(|(a, b)| a == b);
        let same = same.count();
        let rest: String = new.chars().skip(same).collect();
        // Hlídá se i během psaní, první věta jinak hlídání ještě nemá.
        let key = self.key;
        let typing = self.typing.take().unwrap_or_else(|| Typing::watch(key));
        self.touches = tools.touches();
        let done = tools.dictate(&rest, old.chars().count() - same, self.window);
        // Po chybě může být napsaná jen část.
        self.touched = done.is_err() || typing.touched();
        // Windows mají posluchače jediného, starý musí skončit dřív, než začne nový.
        drop(typing);
        self.typing = Some(Typing::watch(key));
        self.window = Some(done?);
        self.pieces = pieces;
        Ok(())
    }
}

/// Smaže poslední slovo i s mezerou před ním. Konec řádku před slovem zůstane.
fn erase_word(pieces: &mut Vec<String>) {
    while let Some(last) = pieces.last_mut() {
        let text = last.trim_end();
        let word = text.split_whitespace().next_back().unwrap_or_default();
        let is_word = !bare(word).is_empty();
        let kept = text[..text.len() - word.len()].trim_end_matches(' ').len();
        last.truncate(kept);
        if last.is_empty() {
            pieces.pop();
        }
        if is_word {
            return;
        }
    }
}

/// Vymění poslední výskyt slova. Chyba je věta, kterou Luna řekne.
fn replace(
    pieces: &mut [String],
    old: &str,
    new: &str,
    inflect: bool,
) -> std::result::Result<(), String> {
    let wanted = old.to_lowercase();
    let found = pieces.iter_mut().rev().find_map(|piece| {
        let mut words = piece.split_whitespace().rev().map(bare);
        let word = words.find(|w| w.to_lowercase() == wanted)?;
        let at = word.as_ptr() as usize - piece.as_ptr() as usize;
        let range = at..at + word.len();
        Some((piece, range))
    });
    let Some((piece, range)) = found else {
        return Err(say!(
            "Slovo {old} jsem v tomhle diktování nenapsala.",
            "I did not type the word {old} in this dictation."
        ));
    };
    let is_capital = |w: &str| w.chars().next().is_some_and(char::is_uppercase);
    let mut word = new.to_string();
    if inflect {
        let forms = dictionary::noun_forms(new);
        let like = |w: &str| {
            if is_capital(new) {
                capital(w)
            } else {
                w.into()
            }
        };
        let Some(fitting) = fitting(&wanted, &forms) else {
            let base = forms.first().map_or(new.into(), |f| like(&f[0]));
            return Err(say!(
                "Řekněte to prosím takhle: místo {old} napiš {base}.",
                "Please say it like this: instead of {old} write {base}."
            ));
        };
        word = like(&fitting);
    }
    if is_capital(&piece[range.clone()]) {
        word = capital(&word);
    }
    piece.replace_range(range, &word);
    Ok(())
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

/// Tvar nového slova ve stejném pádě, jako je ve větě `old`. Koncovka se přenese jen mezi slovy,
/// která se skloňují stejně, jinak `None`.
fn fitting(old: &str, new: &[Vec<String>]) -> Option<String> {
    let last = |word: &str| normalize(word).concat().chars().last();
    let is_alive = |forms: &[String]| forms.iter().any(|f| f.ends_with("ovi"));
    let mut found: Vec<String> = Vec::new();
    for was in dictionary::noun_forms(old) {
        for now in new {
            if last(&was[0]) != last(&now[0]) || is_alive(&was) != is_alive(now) {
                continue;
            }
            if was[0] == old {
                found.push(now[0].clone());
                continue;
            }
            let same = old.chars().zip(was[0].chars()).take_while(|(a, b)| a == b);
            let same: usize = same.map(|(c, _)| c.len_utf8()).sum();
            let stem = now[0].strip_suffix(&was[0][same..]);
            let form = stem.map(|stem| format!("{stem}{}", &old[same..]));
            found.extend(form.filter(|f| now.contains(f)));
        }
    }
    found.sort();
    found.dedup();
    found.pop().filter(|_| found.is_empty())
}

#[cfg(test)]
mod dictation_tests {
    use super::*;
    use crate::{
        screen,
        tools::{
            Volume,
            tests::{Fake, fake_tools},
        },
    };

    const CHANGED: &str = "V okně se mezitím něco změnilo, radši nic nepřepisuji.";

    struct Typed {
        dictation: Dictation,
        tools: Tools,
        fake: Fake,
    }

    impl Typed {
        /// Diktování, ve kterém už zazněly tyhle věty.
        fn new(name: &str, sentences: &[&str]) -> Self {
            let (tools, fake) = fake_tools(name);
            let dictation = Dictation::new(None, 0, tools.touches());
            let mut typed = Self {
                dictation,
                tools,
                fake,
            };
            for text in sentences {
                typed.say(text);
            }
            typed
        }

        /// Co Luna ukáže nebo řekne a co se v okně stalo.
        fn say(&mut self, text: &str) -> (String, Vec<String>) {
            self.fake.0.lock().unwrap().clear();
            let said = match self.dictation.write(&self.tools, parse(text)) {
                Ok(Done::Shown(_)) => String::new(),
                Ok(Done::Told(text)) => text,
                Err(e) => format!("chyba: {e:#}"),
            };
            let done = std::mem::take(&mut *self.fake.0.lock().unwrap());
            (said, done)
        }

        #[track_caller]
        fn types(&mut self, text: &str, expected: &str) {
            let (said, done) = self.say(text);
            assert_eq!((said.as_str(), done), ("", vec![expected.into()]), "{text}");
        }

        #[track_caller]
        fn refuses(&mut self, text: &str, expected: &str) {
            let (said, done) = self.say(text);
            assert_eq!((said.as_str(), done), (expected, vec![]), "{text}");
        }
    }

    #[test]
    fn edits_are_told_from_the_text() {
        let write = |t: &str| Said::Write(t.into());
        let replace = |old: &str, new: &str, inflect| Said::Replace {
            old: old.into(),
            new: new.into(),
            inflect,
        };
        for (text, expected) in [
            ("Smaž poslední slovo.", Said::EraseWords(1)),
            ("smaž poslední dvě slova", Said::EraseWords(2)),
            ("smaž posledních pět slov", Said::EraseWords(5)),
            ("smaž posledních deset slov", Said::EraseWords(10)),
            ("smaž posledních 12 slov", Said::EraseWords(12)),
            (
                "Místo pondělí napiš úterý.",
                replace("pondělí", "úterý", false),
            ),
            (
                "Oprav pondělí na úterý.",
                replace("pondělí", "úterý", false),
            ),
            ("Nahraď pondělí úterým.", replace("pondělí", "úterým", true)),
            (
                "Smaž poslední slovo ve smlouvě.",
                write("Smaž poslední slovo ve smlouvě."),
            ),
            (
                "Smaž posledních nula slov.",
                write("Smaž posledních nula slov."),
            ),
            (
                "Místo toho přijď v úterý.",
                write("Místo toho přijď v úterý."),
            ),
            (
                "Místo toho napiš zprávu.",
                write("Místo toho napiš zprávu."),
            ),
            ("Oprav to do úterka.", write("Oprav to do úterka.")),
            ("Oprav to na úterý.", write("Oprav to na úterý.")),
            (
                "Nahraď starý kabel novým kusem.",
                write("Nahraď starý kabel novým kusem."),
            ),
            ("Smaž to.", Said::Erase),
        ] {
            assert_eq!(parse(text), expected, "{text}");
        }
    }

    #[test]
    fn edits_type_only_the_end() {
        let mut d = Typed::new("oprava-konce", &["V pondělí přijdu, ano."]);
        d.types(
            "Místo pondělí napiš úterý.",
            "dictate 20 úterý přijdu, ano.",
        );
        d.types("Smaž to.", "dictate 20 ");

        // Poslední výskyt, s tečkou a velkým písmenem.
        let mut d = Typed::new("oprava-vyskyt", &["Pondělí, pak pondělí."]);
        d.types("Oprav pondělí na úterý.", "dictate 8 úterý.");
        d.types("Oprav pondělí na úterý.", "dictate 19 Úterý, pak úterý.");

        // Oprava ve starší větě nechá hranice vět.
        let mut d = Typed::new("oprava-starsi", &["V pondělí ano.", "Děkuji."]);
        d.types(
            "Místo pondělí napiš úterý.",
            "dictate 20 úterý ano. Děkuji.",
        );
        d.types("Smaž to.", "dictate 8 ");
        d.types("Smaž to.", "dictate 12 ");
        d.types("Znovu.", "dictate 0 Znovu.");

        let mut d = Typed::new("mazani-slov", &["Dobrý den."]);
        d.types("Smaž poslední slovo.", "dictate 5 ");
        d.types("Smaž posledních deset slov.", "dictate 5 ");
        d.types("Ahoj.", "dictate 0 Ahoj.");

        // Přes hranici vět i řádků.
        let text = "Dobrý den, nový odstavec, posílám fakturu.";
        let mut d = Typed::new("mazani-radku", &[text, "Děkuji."]);
        d.types("Smaž poslední tři slova.", "dictate 24 ");
        d.types("Prosím.", "dictate 0 Prosím.");
        d.types("Smaž poslední dvě slova.", "dictate 13 ");

        const NOTHING: &str = "V tomhle okně jsem zatím nic nenapsala.";
        let mut d = Typed::new("mazani-niceho", &[]);
        d.refuses("Smaž poslední dvě slova.", NOTHING);
        d.refuses("Smaž to.", NOTHING);

        let mut d = Typed::new("oprava-chybi", &["Přijdu v úterý.", "Pondělky nemám rád."]);
        d.refuses(
            "Místo pondělí napiš středa.",
            "Slovo pondělí jsem v tomhle diktování nenapsala.",
        );
    }

    #[test]
    fn user_edit_blocks_changes() {
        let mut d = Typed::new("zasah", &["V pondělí přijdu."]);
        d.dictation.typing.as_ref().unwrap().touch();
        for text in [
            "Smaž to.",
            "Smaž poslední slovo.",
            "Místo pondělí napiš úterý.",
            "Nahraď pondělí úterým.",
        ] {
            d.refuses(text, CHANGED);
        }
        d.types("Děkuji.", "dictate 0  Děkuji.");
        d.types("Smaž to.", "dictate 8 ");
        // Starší věta už Luně nepatří, další se od ní ale oddělí.
        assert!(d.say("Smaž to.").1.is_empty());
        d.types("Ahoj.", "dictate 0  Ahoj.");
    }

    #[test]
    fn nothing_is_rewritten_after_a_failure() {
        let mut d = Typed::new("chyba-psani", &["V pondělí přijdu."]);
        assert!(d.say("4111 1111 1111 1111").0.starts_with("chyba"));
        // Psaní mohlo skončit v půlce, délka napsaného je nejistá.
        d.refuses("Smaž to.", CHANGED);
        d.types("Děkuji.", "dictate 0  Děkuji.");
        d.types("Smaž to.", "dictate 8 ");
    }

    #[test]
    fn own_clicks_block_changes() {
        let click = Action::Click(crate::tools::Target::Named("Přidat do košíku".into()));
        let shot = crate::sight::Shot {
            picture: crate::sight::Picture {
                png: Vec::new(),
                width: 1,
                height: 1,
            },
            window: 1,
            app: "chrome".into(),
            origin: (0, 0),
            scale: 1.0,
        };
        let clicks: [&dyn Fn(&Tools); 3] = [
            &|tools| drop(tools.run(&click)),
            &|tools| drop(tools.run_for("akce Clauda", &click)),
            &|tools| assert!(tools.click_pointed(&shot, (1, 1), false).is_ok()),
        ];
        for (i, work) in clicks.iter().enumerate() {
            let mut d = Typed::new(&format!("klik-{i}"), &[]);
            *d.fake.1.lock().unwrap() = screen::sample();
            d.say("V pondělí přijdu.");
            work(&d.tools);
            d.refuses("Smaž to.", CHANGED);
            d.refuses("Smaž poslední slovo.", CHANGED);
            d.refuses("Místo pondělí napiš úterý.", CHANGED);
            d.types("Děkuji.", "dictate 0  Děkuji.");
            d.types("Smaž to.", "dictate 8 ");
        }
        let mut d = Typed::new("klik-hlasitost", &["V pondělí přijdu."]);
        d.tools.run(&Action::Volume(Volume::Up)).unwrap();
        d.types("Smaž to.", "dictate 17 ");
    }

    #[test]
    fn replaced_word_fits_the_sentence() {
        for (sentence, edit, expected) in [
            (
                "V pondělí přijdu.",
                "Nahraď pondělí úterým.",
                "dictate 15 úterý přijdu.",
            ),
            (
                "Posílám fakturu.",
                "Nahraď fakturu smlouvou.",
                "dictate 8 smlouvu.",
            ),
            (
                "Fakturu mám.",
                "Nahraď fakturu smlouvou.",
                "dictate 12 Smlouvu mám.",
            ),
            ("Do pátku.", "Nahraď pátku čtvrtkem.", "dictate 6 čtvrtku."),
            ("Vidím hrad.", "Nahraď hrad obchodem.", "dictate 5 obchod."),
        ] {
            let mut d = Typed::new("sklonovani", &[sentence]);
            d.types(edit, expected);
        }
        for (sentence, edit, expected) in [
            // Jiné zakončení, životnost a slovo, které slovník nezná.
            (
                "V pondělí přijdu.",
                "Nahraď pondělí středou.",
                "Řekněte to prosím takhle: místo pondělí napiš středa.",
            ),
            (
                "Vidím hrad.",
                "Nahraď hrad medvědem.",
                "Řekněte to prosím takhle: místo hrad napiš medvěd.",
            ),
            (
                "Volal Xyzqw.",
                "Nahraď Xyzqw Qwxyzem.",
                "Řekněte to prosím takhle: místo Xyzqw napiš Qwxyzem.",
            ),
        ] {
            let mut d = Typed::new("sklonovani-nejiste", &[sentence]);
            d.refuses(edit, expected);
        }
    }

    #[test]
    fn commands_are_told_from_the_text() {
        let write = |t: &str| Said::Write(t.into());
        for (text, expected) in [
            ("Dobrý den, pane Nováku.", write("Dobrý den, pane Nováku.")),
            ("Nový řádek.", write("\n")),
            (
                "Dobrý den, nový odstavec, posílám fakturu.",
                write("Dobrý den\n\nposílám fakturu."),
            ),
            (
                "Přidej nový řádek do tabulky.",
                write("Přidej nový řádek do tabulky."),
            ),
            ("Smaž to.", Said::Erase),
            ("Smaž to do pátku.", write("Smaž to do pátku.")),
            ("Konec diktování.", Said::End),
            ("Přestaň psát.", Said::End),
            ("Dost.", Said::End),
            ("Konec roku se blíží.", write("Konec roku se blíží.")),
        ] {
            assert_eq!(parse(text), expected, "{text}");
        }
    }

    #[test]
    fn dictation_is_edited_in_english() {
        let write = |t: &str| Said::Write(t.into());
        let replace = |old: &str, new: &str| Said::Replace {
            old: old.into(),
            new: new.into(),
            inflect: false,
        };
        for (text, expected) in [
            ("New line.", write("\n")),
            ("Hello, new paragraph, see you.", write("Hello\n\nsee you.")),
            ("Delete that.", Said::Erase),
            ("delete the last word", Said::EraseWords(1)),
            ("delete the last two words", Said::EraseWords(2)),
            ("Stop dictation.", Said::End),
            ("end dictation", Said::End),
            ("Replace Monday with Friday.", replace("Monday", "Friday")),
            (
                "instead of Monday write Friday",
                replace("Monday", "Friday"),
            ),
            ("correct Monday to Friday", replace("Monday", "Friday")),
            ("please delete that file", write("please delete that file")),
            (
                "the new line of products",
                write("the new line of products"),
            ),
            (
                "instead of that write more",
                write("instead of that write more"),
            ),
            ("We stop dictation here.", write("We stop dictation here.")),
        ] {
            assert_eq!(parse(text), expected, "{text}");
        }
    }
}
