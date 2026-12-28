//! Výpočet výrazu, který sestavil místní model. Počítá program, ne model.

use crate::{
    reply::{self, Lang, Text},
    say,
};

/// Věta s výsledkem. Zopakuje i zadání, aby bylo poznat špatné porozumění.
pub fn answer(expression: &str) -> Option<String> {
    // Samotné číslo není výpočet.
    if !expression.contains(['+', '*', '/']) && !expression.trim_start_matches('-').contains('-') {
        return None;
    }
    let value = evaluate(expression)?;
    let spoken: String = expression
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '+' => " plus ".into(),
            '-' => say!(" mínus ", " minus "),
            '*' => say!(" krát ", " times "),
            '/' => say!(" děleno ", " divided by "),
            '.' => say!(",", "."),
            c => c.to_string(),
        })
        .collect();
    Some(say!("{} je {}.", "{} is {}.", spoken.trim(), number(value)))
}

fn number(value: f64) -> String {
    let rounded = (value * 1e4).round() / 1e4;
    let text = format!(
        "{}{}",
        if rounded == value {
            ""
        } else {
            Text("přibližně ", "approximately ").now()
        },
        rounded
    );
    let text = match reply::current() {
        Lang::Cs => text.replace('.', ","),
        Lang::En => text,
    };
    text.replace('-', Text("mínus ", "minus ").now())
}

pub fn evaluate(expression: &str) -> Option<f64> {
    let chars: Vec<char> = expression.chars().filter(|c| !c.is_whitespace()).collect();
    let mut parser = Parser {
        chars: &chars,
        at: 0,
    };
    let value = parser.sum(0)?;
    (parser.at == chars.len() && value.is_finite() && value.abs() < 1e15).then_some(value)
}

struct Parser<'a> {
    chars: &'a [char],
    at: usize,
}

impl Parser<'_> {
    fn take(&mut self, wanted: char) -> bool {
        let found = self.chars.get(self.at) == Some(&wanted);
        self.at += usize::from(found);
        found
    }

    fn sum(&mut self, depth: u8) -> Option<f64> {
        let mut value = self.product(depth)?;
        loop {
            if self.take('+') {
                value += self.product(depth)?;
            } else if self.take('-') {
                value -= self.product(depth)?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self, depth: u8) -> Option<f64> {
        let mut value = self.factor(depth)?;
        loop {
            if self.take('*') {
                value *= self.factor(depth)?;
            } else if self.take('/') {
                value /= self.factor(depth)?;
            } else {
                return Some(value);
            }
        }
    }

    fn factor(&mut self, depth: u8) -> Option<f64> {
        if depth > 30 {
            return None;
        }
        if self.take('-') {
            return Some(-self.factor(depth + 1)?);
        }
        if self.take('(') {
            let value = self.sum(depth + 1)?;
            return self.take(')').then_some(value);
        }
        let start = self.at;
        while self
            .chars
            .get(self.at)
            .is_some_and(|c| c.is_ascii_digit() || *c == '.')
        {
            self.at += 1;
        }
        self.chars[start..self.at]
            .iter()
            .collect::<String>()
            .parse()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_and_repeats_the_question() {
        assert_eq!(answer("12*15").unwrap(), "12 krát 15 je 180.");
        assert_eq!(
            answer("800*20/100").unwrap(),
            "800 krát 20 děleno 100 je 160."
        );
        assert_eq!(answer("10/3").unwrap(), "10 děleno 3 je přibližně 3,3333.");
        assert_eq!(answer("3-10").unwrap(), "3 mínus 10 je mínus 7.");
        assert_eq!(evaluate("2+3*(4-1)"), Some(11.0));
        assert_eq!(evaluate("0.1*30"), Some(3.0));
    }

    #[test]
    fn nonsense_is_refused() {
        for text in ["", "5", "-5", "5/0", "2+", "(2+3", "2 3+", "1..2+1", "*3"] {
            assert_eq!(answer(text), None, "{text}");
        }
        assert_eq!(evaluate(&"(".repeat(1000)), None);
    }
}
