//! Diktování: každou další větu Jarvis napíše tam, kde je kurzor.
//!
//! Píše jen to, co zaznělo bez oslovení. „Jarvisi, …“ zůstává povelem i uprostřed diktátu.
//! Obsah se nikam nezapisuje.

use super::*;

/// Po takovém tichu diktování skončí samo.
const LIMIT: Duration = Duration::from_secs(3 * 60);

pub(super) struct Dictation {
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
    pub(super) fn start_dictation(&mut self) {
        if self.phone.is_some() {
            return self.finish("Diktovat do oken jde jen u počítače.");
        }
        if !self.store.get().poslouchat_osloveni {
            return self
                .finish("K diktování musím poslouchat i bez klávesy. Zapnete to v nastavení.");
        }
        self.dictation = Some(Dictation {
            window: None,
            pieces: Vec::new(),
            fresh_line: true,
            count: 0,
            until: Instant::now() + LIMIT,
        });
        self.finish("Diktujte. Skončíte slovy konec diktování.");
    }

    pub(super) fn is_dictating(&self) -> bool {
        self.dictation.is_some()
    }

    pub(super) fn end_dictation(&mut self) {
        match self.dictation.take() {
            Some(done) if done.count > 0 => self.finish("Diktování končí."),
            Some(_) => self.finish("Diktování končí, nic jsem nenapsal."),
            None => self.finish("Teď nic nediktujete."),
        }
    }

    /// Po delším tichu nesmí Jarvis psát, co si lidé v místnosti povídají.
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
            let window = tools.front_window()?;
            let same = d.window == Some(window);
            if !same {
                d.pieces.clear();
                d.fresh_line = true;
            }
            let result = match said {
                Said::Write(text) => {
                    let begins = d.fresh_line || text.starts_with('\n');
                    let text = if begins { text } else { format!(" {text}") };
                    let written = tools.dictate(&text, 0, None);
                    if let Ok(window) = written {
                        d.window = Some(window);
                        d.pieces.push(text.chars().count());
                        d.fresh_line = text.ends_with('\n');
                        d.count += 1;
                    }
                    written.map(|_| text.trim().replace('\n', " "))
                }
                _ => match d.pieces.pop() {
                    Some(length) => {
                        d.fresh_line = d.pieces.is_empty();
                        let gone = tools.dictate("", length, d.window);
                        gone.map(|_| "Smazáno".to_string())
                    }
                    None => Err(anyhow::anyhow!("v tomhle okně jsem nic nenapsal")),
                },
            };
            anyhow::Ok((d, result))
        })
        .await;
        match done {
            Ok(Ok((d, result))) => {
                self.dictation = Some(d);
                match result {
                    Ok(shown) => self.hud.set(State::Done, &shown),
                    Err(e) => self.fail(&format!("{e:#}")),
                }
            }
            Ok(Err(e)) => {
                self.fail(&format!("{e:#}"));
                self.speak("Nevidím okno, do kterého bych psal. Diktování končí.");
            }
            Err(_) => self.fail("vnitřní chyba"),
        }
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
