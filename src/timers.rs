//! Časovače. Žijí jen v paměti, takže ukončením Jarvise zaniknou.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};

const MAX: usize = 20;
const LONGEST: u32 = 24 * 3600;

struct Timer {
    ends: Instant,
    seconds: u32,
    label: String,
}

#[derive(Default)]
pub struct Timers(Mutex<Vec<Timer>>);

impl Timers {
    pub fn set(&self, seconds: u32, label: &str) -> Result<String> {
        ensure!(
            (1..=LONGEST).contains(&seconds),
            "časovač může být nejvýš na 24 hodin"
        );
        let mut timers = self.0.lock().unwrap();
        ensure!(timers.len() < MAX, "běží už příliš mnoho časovačů");
        timers.push(Timer {
            ends: Instant::now() + Duration::from_secs(seconds.into()),
            seconds,
            label: label.trim().to_string(),
        });
        Ok(format!("Časovač na {} běží.", spoken(seconds)))
    }

    /// Vyjme časovače, které právě doběhly, a vrátí, co se má oznámit.
    pub fn due(&self) -> Vec<String> {
        let mut done = Vec::new();
        self.0.lock().unwrap().retain(|t| {
            let ended = t.ends <= Instant::now();
            if ended {
                let what = if t.label.is_empty() {
                    String::new()
                } else {
                    format!(
                        " Zadání bylo: {}.",
                        t.label.trim_end_matches(['.', '!', '?'])
                    )
                };
                done.push(format!("Časovač na {} skončil.{what}", spoken(t.seconds)));
            }
            !ended
        });
        done
    }

    pub fn cancel(&self) -> String {
        let mut timers = self.0.lock().unwrap();
        let count = timers.len();
        timers.clear();
        match count {
            0 => "Žádný časovač neběží.".into(),
            1 => "Časovač je zrušený.".into(),
            _ => "Všechny časovače jsou zrušené.".into(),
        }
    }

    pub fn remaining(&self) -> String {
        let timers = self.0.lock().unwrap();
        match timers.iter().map(|t| t.ends).min() {
            None => "Žádný časovač neběží.".into(),
            Some(ends) => {
                let left = ends
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .ceil() as u32;
                format!("Do konce časovače zbývá {}.", spoken(left))
            }
        }
    }
}

/// Doba ve 4. pádě: „2 hodiny a 5 minut“.
fn spoken(seconds: u32) -> String {
    let part = |n: u32, one: &str, few: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        2..=4 => Some(format!("{n} {few}")),
        _ => Some(format!("{n} {many}")),
    };
    let parts: Vec<_> = [
        part(seconds / 3600, "hodinu", "hodiny", "hodin"),
        part(seconds / 60 % 60, "minutu", "minuty", "minut"),
        part(seconds % 60, "sekundu", "sekundy", "sekund"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        "0 sekund".into()
    } else {
        parts.join(" a ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_sound_right() {
        assert_eq!(spoken(3600), "1 hodinu");
        assert_eq!(spoken(7500), "2 hodiny a 5 minut");
        assert_eq!(spoken(90), "1 minutu a 30 sekund");
    }

    #[test]
    fn runs_out_once() {
        let timers = Timers::default();
        assert!(timers.set(0, "").is_err());
        assert!(timers.set(LONGEST + 1, "").is_err());
        timers.set(60, "vypnout troubu.").unwrap();
        timers.set(600, "").unwrap();
        assert!(timers.due().is_empty());
        assert!(timers.remaining().contains("1 minutu"));
        timers.0.lock().unwrap()[0].ends = Instant::now();
        assert_eq!(
            timers.due(),
            ["Časovač na 1 minutu skončil. Zadání bylo: vypnout troubu."]
        );
        assert!(timers.due().is_empty());
        assert_eq!(timers.cancel(), "Časovač je zrušený.");
        assert!(timers.remaining().contains("neběží"));
    }
}
