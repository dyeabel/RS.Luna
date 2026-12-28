//! Řeč odpovědi a věty v obou řečech.
//!
//! Řeč drží rozhovor: kde se odpovídá, běží práce uvnitř [`scope`] nebo [`within`] a věty
//! se píšou přes [`crate::say!`] nebo [`Text`]. Mimo rozhovor je to čeština.

use std::{cell::Cell, future::Future};

use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;

use crate::{
    english,
    matcher::normalize,
    mixed,
    wording::{self, Verb},
};

/// Řeč odpovědi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Cs,
    En,
}

tokio::task_local! {
    static LANG: Cell<Lang>;
}

pub fn current() -> Lang {
    LANG.try_with(Cell::get).unwrap_or_default()
}

/// Změní řeč rozhovoru. Mimo [`scope`] a [`within`] nedělá nic.
pub fn set(lang: Lang) {
    let _ = LANG.try_with(|current| current.set(lang));
}

pub fn within<R>(lang: Lang, work: impl FnOnce() -> R) -> R {
    LANG.sync_scope(Cell::new(lang), work)
}

pub async fn scope<F: Future>(lang: Lang, work: F) -> F::Output {
    LANG.scope(Cell::new(lang), work).await
}

/// [`tokio::spawn`], který nese současnou řeč.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    // bez odpovědi: tudy řeč nese sama
    tokio::spawn(scope(current(), future))
}

/// [`tokio::task::spawn_blocking`], který nese současnou řeč.
pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let lang = current();
    // bez odpovědi: tudy řeč nese sama
    tokio::task::spawn_blocking(move || within(lang, work))
}

// jen česky: písmena, podle kterých se čeština pozná
const DIACRITICS: &str = "áčďéěíňóřšťúůýž";

/// Ve které řeči se na větu odpoví.
pub fn language(text: &str) -> Lang {
    // České sloveso nebo druh rozhoduje, i když je zbytek anglicky: „delete připomínku“.
    let czech = normalize(text).iter().any(|word| {
        [Verb::Add, Verb::List, Verb::Remove]
            .into_iter()
            .any(|verb| wording::is(verb, word))
            // „Timer“ zná i angličtina.
            || !matches!(word.as_str(), "timer" | "timers") && wording::kind_of(word).is_some()
    });
    // Za povelem stojí člen, anglický druh nebo jméno, žádné české slovo s diakritikou.
    let ordered = || {
        mixed::word_after_order(text)
            .is_some_and(|word| !word.to_lowercase().chars().any(|c| DIACRITICS.contains(c)))
    };
    if !czech && (english::is_english(text) || ordered() || mixed::templates::find(text).is_some())
    {
        Lang::En
    } else {
        Lang::Cs
    }
}

/// Věta v řeči odpovědi: `say!("Smazáno: {x}.", "Deleted: {x}.")`.
#[macro_export]
macro_rules! say {
    ($cs:literal, $en:literal $($rest:tt)*) => {
        match $crate::reply::current() {
            $crate::reply::Lang::Cs => format!($cs $($rest)*),
            $crate::reply::Lang::En => format!($en $($rest)*),
        }
    };
}

/// Stálá věta v obou řečech, česky a anglicky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Text(pub &'static str, pub &'static str);

impl Text {
    pub fn now(&self) -> &'static str {
        match current() {
            Lang::Cs => self.0,
            Lang::En => self.1,
        }
    }
}

/// Anglický počet: „1 reminder“, „3 reminders“.
pub fn count(n: usize, one: &str, many: &str) -> String {
    let word = if n == 1 { one } else { many };
    format!("{n} {word}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deleted() -> String {
        let x = "koš";
        say!("Smazáno: {x}.", "Deleted: {x}.")
    }

    #[tokio::test]
    async fn czech_is_the_default() {
        const DONE: Text = Text("Hotovo.", "Done.");
        assert_eq!(deleted(), "Smazáno: koš.");
        set(Lang::En);
        assert_eq!(current(), Lang::Cs, "mimo rozhovor se řeč nemění");
        assert_eq!(within(Lang::En, deleted), "Deleted: koš.");
        assert_eq!(within(Lang::En, || DONE.now()), "Done.");
        scope(Lang::En, async {
            assert_eq!(deleted(), "Deleted: koš.");
            assert_eq!(spawn(async { deleted() }).await.unwrap(), "Deleted: koš.");
            assert_eq!(spawn_blocking(deleted).await.unwrap(), "Deleted: koš.");
            // Vedlejší úloha má svou řeč.
            spawn(async { set(Lang::Cs) }).await.unwrap();
            assert_eq!(current(), Lang::En);
            set(Lang::Cs);
            assert_eq!(deleted(), "Smazáno: koš.");
        })
        .await;
        assert_eq!(current(), Lang::Cs);
        assert_eq!(serde_json::to_string(&Lang::En).unwrap(), "\"en\"");
    }

    #[test]
    fn language_follows_the_sentence() {
        for text in [
            "delete the reminder koš",
            "delete the reminders koš and léky",
            "could you please delete the reminder koš",
            "cancel the meeting with Petr",
            "cancel the timer",
            "what time is it",
        ] {
            assert_eq!(language(text), Lang::En, "{text}");
        }
        for text in [
            "smaž připomínku koš",
            "smaž ten reminder",
            "delete připomínku koš",
            "delete rutinu počasí",
            "zavři Spotify",
            "ok",
        ] {
            assert_eq!(language(text), Lang::Cs, "{text}");
        }
    }

    /// Soubory, které ještě čekají na převod.
    const LEFT: &[&str] = &[
        "agenda",
        "apps",
        "assistant",
        "assistant/aside",
        "assistant/attached",
        "assistant/choice",
        "assistant/decide",
        "assistant/dictation",
        "assistant/entry",
        "assistant/errand",
        "assistant/figures",
        "assistant/filling",
        "assistant/handover",
        "assistant/hear",
        "assistant/idle",
        "assistant/recap",
        "assistant/screens",
        "assistant/trial",
        "attached",
        "backup",
        "brain",
        "calc",
        "chart",
        "chart/data",
        "checkup",
        "claude_code",
        "clipboard",
        "clock",
        "closing",
        "consent",
        "context",
        "day",
        "db",
        "desktop",
        "detail",
        "dev",
        "device",
        "diagram",
        "dialog",
        "dictionary",
        "document",
        "doing",
        "drawing",
        "encyclopedia",
        "files",
        "focus",
        "form",
        "game",
        "games",
        "guard",
        "habits",
        "handoffs",
        "hands",
        "hex",
        "history",
        "input",
        "keys",
        "learned",
        "library",
        "local",
        "local/agenda",
        "local/planning",
        "local/settings",
        "local/window",
        "mail",
        "mail/planning",
        "markdown",
        "mcp",
        "memory",
        "notes",
        "on_phone",
        "pace",
        "pc",
        "phone",
        "phone/past",
        "phone/planning",
        "places",
        "plan",
        "policy",
        "profile",
        "projects",
        "proton",
        "recollect",
        "reflection",
        "reminders",
        "router",
        "routines",
        "screen",
        "shell",
        "sight",
        "speech",
        "spending",
        "steps",
        "stopwatch",
        "supertonic",
        "tasks",
        "tasks/reading",
        "terminal",
        "timers",
        "tools",
        "tools/filing",
        "tools/items",
        "tools/look",
        "tools/perform",
        "tools/undoing",
        "tools/which",
        "tracking",
        "translating",
        "tunnel",
        "uia",
        "undo",
        "vault",
        "voiceprint",
        "watch",
        "week",
        "window",
        "windows_settings",
        "wording",
    ];

    /// Soubory, které anglické věty nepotřebují, a proč. `*` na konci bere i podsložku.
    const CZECH_ONLY: &[(&str, &str)] = &[
        ("gui*", "okno, angličtina přijde v části 8"),
        ("setup*", "průvodce, angličtina přijde v části 8"),
        ("settings", "nastavení, část 8"),
        ("autostart", "spouštění s Windows, část 8"),
        ("tray", "nabídka u hodin, část 8"),
        ("watchdog", "upozornění Windows, část 8"),
        ("main", "spouštění programu, část 8"),
        ("hud", "ukazatel, část 8"),
        ("alerts", "upozornění Windows, část 8"),
        ("morning", "upozornění Windows, část 8"),
        ("spoken", "slova pro hlas"),
        ("mixed", "slova k rozpoznání"),
        ("mixed/templates", "slova k rozpoznání"),
        ("english", "slova k rozpoznání"),
        ("spelling", "slova k rozpoznání"),
        ("misheard", "slova k rozpoznání"),
        ("wake", "slova k rozpoznání"),
        ("tuning", "slova k rozpoznání"),
        ("tools/calls", "slova k rozpoznání"),
    ];

    #[derive(Debug, PartialEq)]
    enum Token {
        Word(String),
        Punct(char),
        Text(String),
        Comment(String),
    }

    /// Zdroj v Rustu po slovech, s čísly řádků.
    fn tokens(source: &str) -> Vec<(usize, Token)> {
        let c: Vec<char> = source.chars().collect();
        let at = |i: usize| c.get(i).copied().unwrap_or('\0');
        let (mut out, mut i, mut line) = (Vec::new(), 0, 1);
        while i < c.len() {
            let (start, from) = (line, i);
            let token = if at(i) == '/' && at(i + 1) == '/' {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                Some(Token::Comment(c[from..i].iter().collect()))
            } else if at(i) == '/' && at(i + 1) == '*' {
                let mut depth = 0;
                while i < c.len() {
                    if at(i) == '/' && at(i + 1) == '*' {
                        (depth, i) = (depth + 1, i + 2);
                    } else if at(i) == '*' && at(i + 1) == '/' {
                        (depth, i) = (depth - 1, i + 2);
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                None
            } else if at(i) == '"' {
                i += 1;
                while i < c.len() && c[i] != '"' {
                    i += 1 + usize::from(c[i] == '\\');
                }
                i += 1;
                Some(Token::Text(c[from + 1..i - 1].iter().collect()))
            } else if at(i) == '\'' {
                // Znak přeskočit, u doby života jen apostrof.
                if at(i + 1) == '\\' {
                    i += 3;
                    while i < c.len() && c[i] != '\'' {
                        i += 1;
                    }
                    i += 1;
                } else {
                    i += if at(i + 2) == '\'' { 3 } else { 1 };
                }
                None
            } else if at(i).is_alphanumeric() || at(i) == '_' {
                while at(i).is_alphanumeric() || at(i) == '_' {
                    i += 1;
                }
                let word: String = c[from..i].iter().collect();
                let hashes = (i..).take_while(|j| at(*j) == '#').count();
                if matches!(word.as_str(), "r" | "br" | "cr") && at(i + hashes) == '"' {
                    i += hashes + 1;
                    let body = i;
                    while i < c.len() && !(c[i] == '"' && (1..=hashes).all(|n| at(i + n) == '#')) {
                        i += 1;
                    }
                    let text = c[body..i.min(c.len())].iter().collect();
                    i += 1 + hashes;
                    Some(Token::Text(text))
                } else {
                    Some(Token::Word(word))
                }
            } else {
                i += 1;
                (!c[from].is_whitespace()).then(|| Token::Punct(c[from]))
            };
            line += c[from..i.min(c.len())]
                .iter()
                .filter(|c| **c == '\n')
                .count();
            out.extend(token.map(|t| (start, t)));
        }
        out
    }

    /// Index za položkou, která začíná na `from`: za její složenou závorkou nebo středníkem.
    fn item_end(tokens: &[(usize, Token)], from: usize) -> usize {
        let mut depth = 0;
        for (i, (_, token)) in tokens.iter().enumerate().skip(from) {
            match token {
                Token::Punct('{' | '(' | '[') => depth += 1,
                Token::Punct(c @ ('}' | ')' | ']')) => {
                    depth -= 1;
                    if depth == 0 && *c == '}' {
                        // `const X: T = T { .. };` končí až středníkem.
                        let semi = tokens.get(i + 1).map(|t| &t.1) == Some(&Token::Punct(';'));
                        return i + 1 + usize::from(semi);
                    }
                }
                Token::Punct(';') if depth == 0 => return i + 1,
                _ => {}
            }
        }
        tokens.len()
    }

    fn needs_english(text: &str) -> bool {
        text.to_lowercase().chars().any(|c| DIACRITICS.contains(c))
            || text.starts_with(char::is_uppercase) && text.ends_with(['.', '?', '!'])
    }

    /// Řádky a znění vět bez angličtiny a moduly, které jsou jen pro zkoušky.
    fn unpaired(source: &str) -> (Vec<(usize, String)>, Vec<String>) {
        let all = tokens(source);
        let marked: Vec<usize> = all
            .iter()
            .filter(|(_, t)| matches!(t, Token::Comment(c) if c.starts_with("// jen česky:")))
            .map(|(line, _)| *line)
            .collect();
        let code: Vec<(usize, Token)> = all
            .into_iter()
            .filter(|(_, t)| !matches!(t, Token::Comment(_)))
            .collect();
        let word = |i: usize| match code.get(i).map(|t| &t.1) {
            Some(Token::Word(w)) => w.as_str(),
            _ => "",
        };
        let punct = |i: usize, c: char| code.get(i).is_some_and(|t| t.1 == Token::Punct(c));
        let (mut found, mut modules) = (Vec::new(), Vec::new());
        // Otevřené závorky a u každé, jestli v ní věty nevadí.
        let mut open: Vec<bool> = Vec::new();
        let mut i = 0;
        while i < code.len() {
            let line = code[i].0;
            // `#[cfg(test)]`
            if punct(i, '#') && word(i + 2) == "cfg" && word(i + 4) == "test" {
                let item = i + 7;
                let end = item_end(&code, item);
                let public = usize::from(word(item) == "pub");
                if word(item + public) == "mod" && punct(item + public + 2, ';') {
                    modules.push(word(item + public + 1).to_string());
                }
                i = end;
                continue;
            }
            // Značka na řádku před položkou ji vyjme celou.
            let first = i == 0 || code[i - 1].0 < line;
            if first && marked.contains(&(line - 1)) {
                let items = ["const", "static", "fn", "match"];
                if (i..code.len())
                    .take_while(|j| code[*j].0 == line)
                    .any(|j| items.contains(&word(j)))
                {
                    i = item_end(&code, i);
                    continue;
                }
            }
            match &code[i].1 {
                Token::Punct('(' | '[' | '{') => {
                    let macro_name = if i >= 2 && punct(i - 1, '!') {
                        word(i - 2)
                    } else {
                        ""
                    };
                    let free = matches!(macro_name, "say" | "problem" | "note" | "println")
                        || i >= 1 && word(i - 1) == "Text";
                    open.push(free || open.last() == Some(&true));
                }
                Token::Punct(')' | ']' | '}') => {
                    open.pop();
                }
                Token::Text(text)
                    if open.last() != Some(&true)
                        && !marked.contains(&line)
                        && needs_english(text) =>
                {
                    found.push((line, text.clone()));
                }
                _ => {}
            }
            i += 1;
        }
        (found, modules)
    }

    /// Řádky, na kterých startuje úloha nebo vlákno bez řeči a bez značky.
    fn bare_spawns(source: &str) -> Vec<usize> {
        let all = tokens(source);
        let marked: Vec<usize> = all
            .iter()
            .filter(|(_, t)| {
                matches!(t, Token::Comment(c) if c.strip_prefix("// bez odpovědi:")
                    .is_some_and(|why| !why.trim().is_empty()))
            })
            .map(|(line, _)| *line)
            .collect();
        let code: Vec<(usize, Token)> = all
            .into_iter()
            .filter(|(_, t)| !matches!(t, Token::Comment(_)))
            .collect();
        let word = |i: usize| match code.get(i).map(|t| &t.1) {
            Some(Token::Word(w)) => w.as_str(),
            _ => "",
        };
        let punct = |i: usize, c: char| code.get(i).is_some_and(|t| t.1 == Token::Punct(c));
        // Slovo před `::`, které stojí před `i`.
        let path = |i: usize| match i >= 3 && punct(i - 1, ':') && punct(i - 2, ':') {
            true => word(i - 3),
            false => "",
        };
        let mut found = Vec::new();
        let mut i = 0;
        while i < code.len() {
            let line = code[i].0;
            if punct(i, '#') && word(i + 2) == "cfg" && word(i + 4) == "test" {
                i = item_end(&code, i + 7);
                continue;
            }
            let bare = match word(i) {
                "spawn" => matches!(path(i), "tokio" | "thread" | "task"),
                "scope" => path(i) == "thread",
                "spawn_blocking" => path(i) != "reply" && (i == 0 || word(i - 1) != "fn"),
                _ => false,
            };
            if bare && punct(i + 1, '(') && !marked.contains(&line) && !marked.contains(&(line - 1))
            {
                found.push(line);
            }
            i += 1;
        }
        found
    }

    #[test]
    fn scanner_sees_bare_spawns() {
        let source = r##"
            fn a() {
                tokio::spawn(x);
                crate::reply::spawn(x);
                reply::spawn_blocking(x);
                tokio::task::spawn_blocking(x);
                // bez odpovědi: zkouška
                std::thread::spawn(x);
                thread::scope(x);
                // bez odpovědi:
                spawn_blocking(x);
            }
            #[cfg(test)]
            mod tests {
                fn b() {
                    tokio::spawn(x);
                }
            }
        "##;
        assert_eq!(bare_spawns(source), [3, 6, 9, 11]);
    }

    #[test]
    fn replies_keep_their_language_across_tasks() {
        let found: Vec<String> = sources()
            .iter()
            .flat_map(|(name, source)| {
                bare_spawns(source)
                    .into_iter()
                    .map(move |line| format!("src/{name}.rs:{line}"))
            })
            .collect();
        assert!(
            found.is_empty(),
            "bez řeči a bez značky „// bez odpovědi:“:\n{}",
            found.join("\n")
        );
    }

    /// Všechny zdroje v `src` mimo zkoušky: jméno bez přípony a obsah.
    fn sources() -> Vec<(String, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut folders, mut files) = (vec![root.clone()], Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let name = path.strip_prefix(&root).unwrap().with_extension("");
                    let name = name.to_string_lossy().replace('\\', "/");
                    files.push((name, std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        files.sort();
        // Moduly `#[cfg(test)] mod x;` jsou celé zkouška.
        let tests: Vec<String> = files
            .iter()
            .flat_map(|(name, source)| {
                let folder = name.clone();
                unpaired(source)
                    .1
                    .into_iter()
                    .map(move |module| match folder.as_str() {
                        "lib" | "main" => module,
                        folder => format!("{folder}/{module}"),
                    })
            })
            .collect();
        files.retain(|(name, _)| !tests.contains(name));
        files
    }

    #[test]
    fn scanner_sees_what_it_should() {
        let source = r##"
            const A: &str = "Žába";
            const B: Text = Text("Žába", "Frog");
            // jen česky: zkouška
            const C: [&str; 2] = [
                "Žába",
                "čáp",
            ];
            fn d(c: char) -> &'static str {
                let _ = (c == '"', say!("Ano, {x}.", "Yes, {x}."), crate::note!("Šum"));
                let _ = "Řeč"; // jen česky: zkouška
                let _ = r#"Done."#;
                "bez hacku."
            }
            #[cfg(test)]
            mod tests;
            #[cfg(test)]
            mod more {
                const E: &str = "Žába";
            }
        "##;
        let (found, modules) = unpaired(source);
        let found: Vec<_> = found
            .iter()
            .map(|(line, text)| (*line, text.as_str()))
            .collect();
        assert_eq!(found, [(2, "Žába"), (12, "Done.")]);
        assert_eq!(modules, ["tests"]);
    }

    #[test]
    fn every_reply_has_english() {
        let mut missing = Vec::new();
        let mut done = LEFT.to_vec();
        for (name, source) in sources() {
            let czech_only = CZECH_ONLY
                .iter()
                .any(|(file, _)| match file.strip_suffix('*') {
                    Some(stem) => name == stem || name.starts_with(&format!("{stem}/")),
                    None => name == *file,
                });
            if czech_only {
                continue;
            }
            let (found, _) = unpaired(&source);
            if LEFT.contains(&name.as_str()) {
                if !found.is_empty() {
                    done.retain(|left| *left != name);
                }
                continue;
            }
            missing.extend(
                found
                    .iter()
                    .map(|(line, text)| format!("src/{name}.rs:{line}: {text}")),
            );
        }
        assert!(
            missing.is_empty(),
            "bez angličtiny:\n{}",
            missing.join("\n")
        );
        assert!(done.is_empty(), "v LEFT už nemají co dělat: {done:?}");
    }
}
