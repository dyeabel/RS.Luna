//! Diktování: každou další větu Luna napíše tam, kde je kurzor.
//!
//! Píše jen to, co zaznělo bez oslovení. „Luno, …“ zůstává povelem i uprostřed diktátu.
//! Obsah se nikam nezapisuje.

use anyhow::Context;

use super::*;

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
    /// Délky napsaných kusů, aby šly po jednom smazat.
    pieces: Vec<usize>,
    /// Končí napsané novým řádkem?
    fresh_line: bool,
    count: usize,
    until: Instant,
}

#[derive(Debug, PartialEq)]
pub(super) enum Said {
    End,
    Erase,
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
    // „Nový řádek“ je povel, jen když stojí sám mezi čárkami nebo tečkami.
    let mut out = String::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let end = rest
            .find([',', '.', '!', '?', ';', ':'])
            .map_or(rest.len(), |i| i + 1);
        let (part, after) = rest.split_at(end);
        let lines = match normalize(part).join(" ").as_str() {
            "novi radek" | "dalsi radek" => 1,
            "novi odstavec" | "dalsi odstavec" => 2,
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

pub(super) fn is_end(text: &str) -> bool {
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
            return self.finish("Diktovat do oken jde jen u počítače.");
        }
        if !self.store.get().poslouchat_osloveni {
            return self
                .finish("K diktování musím poslouchat i bez klávesy. Zapnete to v nastavení.");
        }
        let mut target = None;
        let mut said = "Diktujte. Skončíte slovy konec diktování.".to_string();
        if let Some(app) = app {
            let (tools, name) = (Arc::clone(&self.tools), app.clone());
            let shown = tokio::task::spawn_blocking(move || {
                let (name, opened) = tools.show_for_dictation(&name)?;
                // Okno se dopředu dostane až za okamžik.
                std::thread::sleep(SETTLE);
                anyhow::Ok((name, opened, tools.front()?.1))
            });
            match shown.await {
                Ok(Ok((name, opened, program))) => {
                    said = if opened {
                        format!("Otevřela jsem {name}. Klikněte, kam mám psát, a diktujte.")
                    } else {
                        format!("Píšu do {name}, diktujte. Skončíte slovy konec diktování.")
                    };
                    target = Some(Target { name, program });
                }
                Ok(Err(e)) => {
                    crate::problem!("diktování: {e:#}");
                    said = format!("Okno {app} jsem nenašla. Klikněte, kam mám psát, a diktujte.");
                }
                Err(_) => return self.fail("vnitřní chyba"),
            }
        }
        self.dictation = Some(Dictation {
            target,
            window: None,
            pieces: Vec::new(),
            fresh_line: true,
            count: 0,
            until: Instant::now() + LIMIT,
        });
        self.finish(&said);
    }

    pub(super) fn is_dictating(&self) -> bool {
        self.dictation.is_some()
    }

    pub(super) fn end_dictation(&mut self) {
        match self.dictation.take() {
            Some(done) if done.count > 0 => self.finish("Diktování končí."),
            Some(_) => self.finish("Diktování končí, nic jsem nenapsala."),
            None => self.finish("Teď nic nediktujete."),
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
        let done = tokio::task::spawn_blocking(move || {
            let result = d.write(&tools, said);
            (d, result)
        })
        .await;
        let Ok((d, result)) = done else {
            self.fail("vnitřní chyba");
            return self.speak("Omlouvám se, diktování skončilo chybou.");
        };
        // Chyba diktování nekončí, další věty by se jinak braly jako povely.
        self.dictation = Some(d);
        match result {
            Ok(shown) => self.hud.set(State::Done, &shown),
            Err(e) => {
                self.fail(&format!("{e:#}"));
                self.speak(&format!("Tohle jsem nenapsala: {e}."));
            }
        }
    }
}

impl Dictation {
    /// Napíše nebo smaže text a vrátí, co ukázat na obrazovce.
    fn write(&mut self, tools: &Tools, said: Said) -> Result<String> {
        let (mut window, program) = tools.front()?;
        if let Some(target) = self.target.as_ref().filter(|t| t.program != program) {
            tools.show_for_dictation(&target.name)?;
            std::thread::sleep(SETTLE);
            let front = tools.front()?;
            anyhow::ensure!(
                front.1 == target.program,
                "okno {} se nepodařilo dát dopředu",
                target.name
            );
            window = front.0;
        }
        if self.window != Some(window) {
            self.pieces.clear();
            self.fresh_line = true;
        }
        let Said::Write(text) = said else {
            let length = self
                .pieces
                .pop()
                .context("v tomhle okně jsem nic nenapsala")?;
            self.fresh_line = self.pieces.is_empty();
            tools.dictate("", length, self.window)?;
            return Ok("Smazáno".into());
        };
        let begins = self.fresh_line || text.starts_with('\n');
        let text = if begins { text } else { format!(" {text}") };
        self.window = Some(tools.dictate(&text, 0, None)?);
        self.pieces.push(text.chars().count());
        self.fresh_line = text.ends_with('\n');
        self.count += 1;
        Ok(text.trim().replace('\n', " "))
    }
}

#[cfg(test)]
mod dictation_tests {
    use super::*;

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
}
