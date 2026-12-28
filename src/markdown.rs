//! Formátování odpovědí. Stejný text má dvě podoby: pro oči se značkami a pro hlas bez nich.
//!
//! Rozumí jen tomu, co do rozhovoru patří: tučné, kurzíva, kód, odkazy, nadpisy, seznamy,
//! citace a tabulky. Čemu nerozumí, nechá, jak to je.

use serde::Serialize;

/// Kousek řádku v jednom stylu.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Span {
    #[serde(rename = "t")]
    pub text: String,
    #[serde(rename = "b", skip_serializing_if = "is_off")]
    pub bold: bool,
    #[serde(rename = "i", skip_serializing_if = "is_off")]
    pub italic: bool,
    #[serde(rename = "k", skip_serializing_if = "is_off")]
    pub code: bool,
    /// Jen webová adresa, nic jiného se z odpovědi otevřít nedá.
    #[serde(rename = "url", skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

fn is_off(on: &bool) -> bool {
    !on
}

pub type Line = Vec<Span>;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "druh", rename_all = "snake_case")]
pub enum Block {
    Odstavec {
        radek: Line,
    },
    Nadpis {
        radek: Line,
    },
    /// `znak` je odrážka nebo číslo s tečkou.
    Polozka {
        uroven: u8,
        znak: String,
        radek: Line,
    },
    Citace {
        radek: Line,
    },
    Kod {
        text: String,
    },
    /// První řádek je záhlaví.
    Tabulka {
        radky: Vec<Vec<Line>>,
    },
    /// Prázdný řádek mezi odstavci.
    Mezera,
}

/// Text rozdělený na odstavce, seznamy a další části.
pub fn parse(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !matches!(out.last(), None | Some(Block::Mezera)) {
                out.push(Block::Mezera);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("```") {
            // „```text```“ na jednom řádku.
            if let Some(code) = rest.strip_suffix("```") {
                out.push(Block::Kod { text: code.into() });
                continue;
            }
            let mut code = Vec::new();
            for line in lines.by_ref() {
                if line.trim_start().starts_with("```") {
                    break;
                }
                code.push(line);
            }
            out.push(Block::Kod {
                text: code.join("\n"),
            });
            continue;
        }
        if is_row(trimmed) {
            let mut rows = vec![cells(trimmed)];
            while let Some(next) = lines.next_if(|l| is_row(l.trim())) {
                rows.push(cells(next.trim()));
            }
            // Druhý řádek jen odděluje záhlaví.
            rows.retain(|row| !row.iter().all(|c| is_divider(c)));
            out.push(Block::Tabulka {
                radky: rows
                    .iter()
                    .map(|row| row.iter().map(|c| spans(c)).collect())
                    .collect(),
            });
            continue;
        }
        if trimmed.len() >= 3 && trimmed.chars().all(|c| matches!(c, '-' | '*' | '_')) {
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            out.push(Block::Nadpis {
                radek: spans(trimmed[hashes..].trim()),
            });
            continue;
        }
        if let Some((mark, rest)) = item(trimmed) {
            let indent = line.len() - line.trim_start().len();
            out.push(Block::Polozka {
                uroven: (indent / 2).min(3) as u8,
                znak: mark,
                radek: spans(rest),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            out.push(Block::Citace { radek: spans(rest) });
            continue;
        }
        out.push(Block::Odstavec {
            radek: spans(trimmed),
        });
    }
    while out.last() == Some(&Block::Mezera) {
        out.pop();
    }
    out
}

/// Odrážka nebo číslo na začátku řádku. „5. ledna“ položka seznamu není.
fn item(line: &str) -> Option<(String, &str)> {
    for mark in ["- ", "* ", "• "] {
        if let Some(rest) = line.strip_prefix(mark) {
            return Some(("•".into(), rest.trim()));
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = line[digits..].strip_prefix([')', '.'])?.strip_prefix(' ')?;
    let starts = rest.trim_start().chars().next()?;
    ((1..=2).contains(&digits) && !starts.is_lowercase() && !starts.is_ascii_digit())
        .then(|| (format!("{}.", &line[..digits]), rest.trim()))
}

fn is_row(line: &str) -> bool {
    line.len() > 2 && line.starts_with('|') && line.ends_with('|')
}

fn cells(line: &str) -> Vec<String> {
    line.trim_matches('|')
        .split('|')
        .map(|c| c.trim().to_string())
        .collect()
}

fn is_divider(cell: &str) -> bool {
    !cell.is_empty() && cell.chars().all(|c| matches!(c, '-' | ':'))
}

/// Rozdělí řádek podle stylů.
pub fn spans(text: &str) -> Line {
    let mut out = Line::new();
    let (mut bold, mut italic) = (false, false);
    let mut plain = String::new();
    let mut at = 0;
    let flush = |plain: &mut String, out: &mut Line, bold: bool, italic: bool| {
        if !plain.is_empty() {
            out.push(Span {
                text: std::mem::take(plain),
                bold,
                italic,
                ..Span::default()
            });
        }
    };
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let before = text[..at].chars().next_back();
        if c == '\\' && rest[1..].starts_with(['*', '_', '`', '#', '[', ']', '|', '\\', '-', '.']) {
            plain.push_str(&rest[1..2]);
            at += 2;
            continue;
        }
        if c == '`'
            && let Some(end) = rest[1..].find('`').filter(|e| *e > 0)
        {
            flush(&mut plain, &mut out, bold, italic);
            out.push(Span {
                text: rest[1..=end].into(),
                code: true,
                ..Span::default()
            });
            at += end + 2;
            continue;
        }
        if let Some((label, url, length)) = link(rest) {
            flush(&mut plain, &mut out, bold, italic);
            out.push(Span {
                text: label,
                bold,
                italic,
                code: false,
                link: Some(url),
            });
            at += length;
            continue;
        }
        if let Some(mark) = ["**", "__"].into_iter().find(|m| rest.starts_with(m))
            && toggles(rest, mark, before, bold)
        {
            flush(&mut plain, &mut out, bold, italic);
            bold = !bold;
            at += 2;
            continue;
        }
        if let Some(mark) = ["*", "_"].into_iter().find(|m| rest.starts_with(m))
            && !rest[1..].starts_with(mark)
            && toggles(rest, mark, before, italic)
        {
            flush(&mut plain, &mut out, bold, italic);
            italic = !italic;
            at += 1;
            continue;
        }
        plain.push(c);
        at += c.len_utf8();
    }
    flush(&mut plain, &mut out, bold, italic);
    out
}

/// Zapíná nebo vypíná značka styl? „2 * 3“ ani „muj_soubor“ stylem nejsou.
fn toggles(rest: &str, mark: &str, before: Option<char>, on: bool) -> bool {
    let after = rest[mark.len()..].chars().next();
    let inside_word = mark.starts_with('_')
        && before.is_some_and(char::is_alphanumeric)
        && after.is_some_and(char::is_alphanumeric);
    if inside_word {
        return false;
    }
    if on {
        return before.is_some_and(|c| !c.is_whitespace());
    }
    let opens =
        after.is_some_and(|c| !c.is_whitespace()) && before.is_none_or(|c| !c.is_alphanumeric());
    let inner = &rest[mark.len()..];
    opens
        && inner
            .match_indices(mark)
            .any(|(i, _)| i > 0 && !inner[..i].ends_with(char::is_whitespace))
}

/// Odkaz na začátku textu: popis, adresa a délka zápisu.
fn link(rest: &str) -> Option<(String, String, usize)> {
    let is_web = |url: &str| {
        let host = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"));
        host.is_some_and(|h| h.starts_with(char::is_alphanumeric))
            && !url.contains(char::is_whitespace)
    };
    if let Some(inner) = rest.strip_prefix('[') {
        let end = inner.find("](")?;
        let (label, after) = (&inner[..end], &inner[end + 2..]);
        let close = after.find(')')?;
        let url = &after[..close];
        return (!label.is_empty() && !label.contains('[') && is_web(url))
            .then(|| (label.into(), url.into(), end + close + 4));
    }
    if !rest.starts_with("http") {
        return None;
    }
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let url = rest[..end].trim_end_matches(['.', ',', ')', '!', '?', ';', ':', '*', '“', '"']);
    is_web(url).then(|| (url.into(), url.into(), url.len()))
}

fn join(line: &[Span], speak: bool) -> String {
    let text: String = line
        .iter()
        .map(|s| match &s.link {
            // Adresu nikdo poslouchat nechce.
            Some(url) if speak && *url == s.text => "odkaz",
            _ => s.text.as_str(),
        })
        .collect();
    let clean: String = match speak {
        true => text
            .chars()
            .filter(|c| !matches!(c, '*' | '`' | '_' | '#'))
            .collect(),
        false => text,
    };
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Položka seznamu a nadpis bez tečky by v řeči splynuly s další větou.
fn closed(text: String) -> String {
    match text.chars().next_back() {
        Some(c) if c.is_alphanumeric() || matches!(c, ')' | '“' | '"' | '%') => text + ".",
        _ => text,
    }
}

fn flat(text: &str, speak: bool) -> String {
    let blocks = parse(text);
    let mut out: Vec<String> = Vec::new();
    for block in &blocks {
        out.push(match block {
            Block::Odstavec { radek } | Block::Citace { radek } => join(radek, speak),
            Block::Nadpis { radek } | Block::Polozka { radek, .. } => closed(join(radek, speak)),
            Block::Kod { .. } if speak => crate::reply::Text(
                "Kód vidíte v rozhovoru.",
                "You can see the code in the conversation.",
            )
            .now()
            .into(),
            Block::Tabulka { .. } if speak => crate::reply::Text(
                "Tabulku vidíte v rozhovoru.",
                "You can see the table in the conversation.",
            )
            .now()
            .into(),
            Block::Kod { text } => text.split_whitespace().collect::<Vec<_>>().join(" "),
            Block::Tabulka { radky } => {
                let rows = radky.iter().map(|row| {
                    let cells: Vec<String> = row.iter().map(|c| join(c, false)).collect();
                    closed(cells.join(", "))
                });
                rows.collect::<Vec<_>>().join(" ")
            }
            Block::Mezera => continue,
        });
    }
    out.retain(|s| s.chars().any(char::is_alphanumeric));
    out.join(" ")
}

/// Odpověď jako souvislý text, třeba do záznamu a na obrazovku do rohu.
pub fn plain(text: &str) -> String {
    flat(text, false)
}

/// Odpověď k přečtení nahlas. Kód a tabulky se nečtou, jen se na ně upozorní.
pub fn spoken(text: &str) -> String {
    flat(text, true)
}

/// Je v textu nějaké formátování, nebo stačí obyčejný řádek?
pub fn is_formatted(blocks: &[Block]) -> bool {
    let styled = |line: &Line| {
        line.iter()
            .any(|s| s.bold || s.italic || s.code || s.link.is_some())
    };
    match blocks {
        [Block::Odstavec { radek }] => styled(radek),
        _ => true,
    }
}

/// Skládá přicházející text do kusů, které jde hned ukázat i přečíst: vět, položek seznamu,
/// celých tabulek a celých bloků kódu.
///
/// Kus, který má začínat na novém řádku, začíná znakem `\n`.
#[derive(Default)]
pub struct Pieces {
    text: String,
    /// Kolik konců řádků předchází dalšímu kusu.
    breaks: usize,
    /// Už něco vyšlo?
    begun: bool,
}

impl Pieces {
    pub fn push(&mut self, text: &str) -> Vec<String> {
        self.text.push_str(text);
        let mut out = Vec::new();
        while let Some(end) = self.boundary() {
            let rest = self.text.split_off(end);
            let piece = std::mem::replace(&mut self.text, rest);
            out.extend(self.release(&piece));
        }
        out
    }

    pub fn finish(&mut self) -> Option<String> {
        let last = std::mem::take(&mut self.text);
        self.release(&last)
    }

    fn release(&mut self, piece: &str) -> Option<String> {
        let ends = piece.len() - piece.trim_end_matches('\n').len();
        let body = piece.trim_matches('\n').trim_end();
        // Odsazení na začátku řádku rozlišuje vnořené položky.
        let body = match self.breaks > 0 || !self.begun {
            true => body,
            false => body.trim_start(),
        };
        if !body.chars().any(char::is_alphanumeric) {
            self.breaks += piece.matches('\n').count();
            return None;
        }
        let leading = piece.len() - piece.trim_start_matches('\n').len();
        let breaks = match self.begun {
            true => (self.breaks + leading).min(2),
            false => 0,
        };
        self.begun = true;
        self.breaks = ends;
        Some("\n".repeat(breaks) + body)
    }

    fn boundary(&self) -> Option<usize> {
        let text = &self.text;
        let start = text.len() - text.trim_start_matches(['\n', ' ']).len();
        let body = &text[start..];
        if body.starts_with("```") {
            let first = body.find('\n')?;
            let close = first + body[first..].find("\n```")? + 1;
            return Some(start + close + body[close..].find('\n')? + 1);
        }
        // Nedopsaný začátek bloku kódu.
        if body.starts_with('`') && body.len() < 3 {
            return None;
        }
        if body.starts_with('|') {
            // Tabulka končí prvním řádkem, který do ní nepatří.
            let mut end = 0;
            for line in body.split_inclusive('\n') {
                if !line.starts_with('|') {
                    return Some(start + end);
                }
                end += line.len();
            }
            return None;
        }
        self.sentence(start)
    }

    /// Konec věty: interpunkce a mezera, po které následuje velké písmeno.
    /// Díky tomu se nerozdělí „23. prosince“ ani „např. zítra“.
    fn sentence(&self, start: usize) -> Option<usize> {
        let chars: Vec<(usize, char)> = self.text[start..].char_indices().collect();
        let line = self.text[start..].lines().next().unwrap_or_default();
        // Číslo položky seznamu větou není.
        let skip = item(line).map_or(0, |(_, rest)| line.len() - rest.len());
        for (i, &(at, c)) in chars.iter().enumerate() {
            if c == '\n' {
                return Some(start + at + 1);
            }
            if at < skip || !matches!(c, '.' | '!' | '?' | '…') {
                continue;
            }
            let mut j = i + 1;
            while chars
                .get(j)
                .is_some_and(|(_, c)| matches!(c, '“' | '"' | ')' | '.' | '!' | '?' | '*' | '_'))
            {
                j += 1;
            }
            let after_digit = c == '.' && i > 0 && chars[i - 1].1.is_ascii_digit();
            if let (Some((space, ' ')), Some((next, n))) = (chars.get(j), chars.get(j + 1))
                && (n.is_uppercase() || matches!(n, '„' | '"' | '*' | '[' | '`'))
                && !after_digit
                && is_balanced(&self.text[start..start + space])
            {
                return Some(start + next);
            }
        }
        None
    }
}

/// Není rozdělený tučný text, kód ani odkaz?
fn is_balanced(text: &str) -> bool {
    text.matches("**").count().is_multiple_of(2)
        && text.matches('`').count().is_multiple_of(2)
        && text
            .rfind('[')
            .is_none_or(|open| text[open..].contains(']'))
}

/// Rozdělí hotovou odpověď na kusy.
pub fn pieces(text: &str) -> Vec<String> {
    let mut parts = Pieces::default();
    let mut out = parts.push(text);
    out.extend(parts.finish());
    out
}

/// Připojí další kus za rozdělanou odpověď.
pub fn add(answer: &str, piece: &str) -> String {
    let gap = match answer.is_empty() || piece.starts_with('\n') {
        true => "",
        false => " ",
    };
    format!("{answer}{gap}{piece}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str) -> Span {
        Span {
            text: text.into(),
            ..Span::default()
        }
    }

    fn bold(text: &str) -> Span {
        Span {
            bold: true,
            ..span(text)
        }
    }

    #[test]
    fn styles_are_told_from_ordinary_marks() {
        let code = Span {
            code: true,
            ..span("git status")
        };
        let italic = Span {
            italic: true,
            ..span("málo")
        };
        let web = Span {
            link: Some("https://www.rust-lang.org".into()),
            ..span("Rust")
        };
        for (text, expected) in [
            ("**Pozor** na to", vec![bold("Pozor"), span(" na to")]),
            (
                "Spusťte `git status`.",
                vec![span("Spusťte "), code, span(".")],
            ),
            ("Je toho *málo*", vec![span("Je toho "), italic]),
            (
                "[Rust](https://www.rust-lang.org) umí",
                vec![web, span(" umí")],
            ),
        ] {
            assert_eq!(spans(text), expected, "{text}");
        }
        for text in [
            "2 * 3 * 4",
            "soubor muj_dlouhy_nazev.txt",
            "neuzavřené **tučné",
            "cena 5* hotelu",
            "[x](javascript:alert)",
            "[poznámka] v závorce",
        ] {
            assert_eq!(spans(text), [span(text)], "{text}");
        }
        assert_eq!(spans(r"\*hvězdička\*"), [span("*hvězdička*")]);
        let bare = spans("Viz https://a.cz/b.");
        assert_eq!(bare[1].link.as_deref(), Some("https://a.cz/b"));
        assert_eq!(bare[2], span("."));
    }

    const ANSWER: &str = "Tady je postup. Trvá **pět minut**.\n\n## Co udělat\n\
        1. Otevřete okno. Pak počkejte.\n2. Zavřete ho\n   - i s rámem\n\n\
        ```powershell\ngit status\ngit push\n```\n| Co | Kolik |\n|---|---|\n| káva | 60 Kč |\n\
        5. ledna je volno. Hotovo.";

    #[test]
    fn pieces_come_whole_and_join_back() {
        // Text přichází po kouscích libovolné délky.
        for step in [1, 3, 7, 1000] {
            let mut parts = Pieces::default();
            let mut out = Vec::new();
            let chars: Vec<char> = ANSWER.chars().collect();
            for chunk in chars.chunks(step) {
                out.extend(parts.push(&chunk.iter().collect::<String>()));
            }
            out.extend(parts.finish());
            assert_eq!(
                out,
                [
                    "Tady je postup.",
                    "Trvá **pět minut**.",
                    "\n\n## Co udělat",
                    "\n1. Otevřete okno.",
                    "Pak počkejte.",
                    "\n2. Zavřete ho",
                    "\n   - i s rámem",
                    "\n\n```powershell\ngit status\ngit push\n```",
                    "\n| Co | Kolik |\n|---|---|\n| káva | 60 Kč |",
                    "\n5. ledna je volno.",
                    "Hotovo.",
                ],
                "po {step}"
            );
            let joined = out.iter().fold(String::new(), |all, p| add(&all, p));
            assert_eq!(parse(&joined), parse(ANSWER), "po {step}");
        }
    }

    #[test]
    fn voice_gets_only_words() {
        assert_eq!(
            spoken(ANSWER),
            "Tady je postup. Trvá pět minut. Co udělat. Otevřete okno. Pak počkejte. Zavřete ho. \
             i s rámem. Kód vidíte v rozhovoru. Tabulku vidíte v rozhovoru. \
             5. ledna je volno. Hotovo."
        );
        assert!(plain(ANSWER).contains("git status git push Co, Kolik. káva, 60 Kč. 5. ledna"));
        assert_eq!(
            spoken("Viz https://a.cz/b nebo [web](https://a.cz)."),
            "Viz odkaz nebo web."
        );
        assert_eq!(spoken(" --- "), "");
        assert_eq!(spoken("**Ano**"), "Ano");
    }

    #[test]
    fn plain_answer_needs_no_formatting() {
        assert!(!is_formatted(&parse("Je 14:32.")));
        assert!(is_formatted(&parse("Je **14:32**.")));
        assert!(is_formatted(&parse("- mléko\n- chléb")));
        assert!(parse("\n\n").is_empty());
    }

    #[test]
    fn odd_input_does_not_panic() {
        for text in [
            "|", "||", "|||", "```", "``` ```", "`", "**", "[](", "1.", "1. ", "\\", "# ", "ž*č*",
        ] {
            let _ = (parse(text), spoken(text), pieces(text));
        }
    }
}
