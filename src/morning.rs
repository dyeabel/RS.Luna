//! Ranní přehled: Luna ho řekne sama, když uživatel ráno poprvé usedne k počítači.

use std::{
    ops::Range,
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::Result;

use crate::{clock::Now, db::Db};

const TABLE: &str = "ranni_prehled";
const HOURS: Range<u16> = 4..12;
/// Po tak dlouhé pauze je další stisk klávesy příchod, ne pokračování noční práce.
const NIGHT: i64 = 3 * 60 * 60;
/// Chvíle na usazení, než Luna začne mluvit.
const SETTLE: Duration = Duration::from_secs(20);
/// Do prázdné místnosti se nemluví.
const HERE: i64 = 60;

pub struct Morning {
    db: Db,
    /// Kdy se uživatel naposledy něčeho dotkl a kdy přišel, pokud ještě nic neslyšel.
    seen: Mutex<(Option<i64>, Option<Instant>)>,
    /// Den posledního přehledu a týden, ve kterém naposledy zazněla zmínka o souhrnu.
    said: Mutex<Vec<String>>,
    /// Zkouška si o přehled řekne bez ohledu na hodiny.
    #[cfg(test)]
    arrived: std::sync::atomic::AtomicBool,
}

fn day(now: Now) -> String {
    format!("{}-{:02}-{:02}", now.year, now.month, now.day)
}

/// Pondělí toho týdne.
fn week(now: Now) -> String {
    let back = (i64::from(now.weekday) + 6) % 7;
    day(Now::from_stamp(now.stamp() - back * crate::clock::DAY))
}

impl Morning {
    pub fn open(db: Db) -> Result<Self> {
        let mut said: Vec<String> = db.load(TABLE)?;
        said.resize(2, String::new());
        Ok(Self {
            db,
            seen: Mutex::default(),
            said: Mutex::new(said),
            #[cfg(test)]
            arrived: Default::default(),
        })
    }

    /// Má teď přehled zaznít? Volá se pravidelně, `idle` = jak dlouho se nikdo ničeho nedotkl.
    pub fn is_due(&self, now: Now, idle: Duration) -> bool {
        #[cfg(test)]
        if self
            .arrived
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return true;
        }
        self.is_due_at(now, idle, Instant::now())
    }

    fn is_due_at(&self, now: Now, idle: Duration, at: Instant) -> bool {
        let idle = idle.as_secs() as i64;
        let touched = now.stamp() - idle;
        let mut seen = self.seen.lock().unwrap();
        // Rozdíl dvou dotyků počítá i uspání počítače.
        if seen.0.is_none_or(|before| touched - before >= NIGHT) {
            // Kdo přišel před ránem nebo odpoledne, dobré ráno slyšet nemá.
            seen.1 = HOURS.contains(&now.hour).then_some(at);
        }
        seen.0 = Some(touched);
        HOURS.contains(&now.hour)
            && idle < HERE
            && seen.1.is_some_and(|came| at - came >= SETTLE)
            && self.said.lock().unwrap()[0] != day(now)
    }

    #[cfg(test)]
    pub fn arrive(&self) {
        self.arrived
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Přehled dnes zazněl, ať už sám, nebo na požádání.
    pub fn done(&self, now: Now) {
        self.keep(0, day(now));
    }

    /// Je to první přehled v tomhle týdnu?
    pub fn is_new_week(&self, now: Now) -> bool {
        let new = self.said.lock().unwrap()[1] != week(now);
        if new {
            self.keep(1, week(now));
        }
        new
    }

    fn keep(&self, at: usize, what: String) {
        let mut said = self.said.lock().unwrap();
        said[at] = what;
        if let Err(e) = self.db.save(TABLE, &said) {
            crate::problem!("ranní přehled: {e:#}"; "morning briefing: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Store;

    #[test]
    fn it_is_said_once_after_the_night() {
        let db = Db::in_memory(Store::in_memory());
        let morning = Morning::open(db.clone()).unwrap();
        let start = Instant::now();
        let check = |time: &str, idle: u64, after: u64| {
            morning.is_due_at(
                Now::parse(time).unwrap(),
                Duration::from_secs(idle),
                start + Duration::from_secs(after),
            )
        };
        // Práce přes půlnoc až do rána není příchod.
        assert!(!check("2026-12-28 02:00", 0, 0));
        assert!(!check("2026-12-28 03:59", 0, 3600));
        assert!(!check("2026-12-28 04:30", 0, 5000));
        morning.done(Now::parse("2026-12-27 08:00").unwrap());
        assert!(!check("2026-12-28 08:00", 4 * 3600, 21_600));
        // Ráno se dotkl klávesnice, za chvíli přehled zazní.
        assert!(!check("2026-12-28 08:10", 2, 22_200));
        assert!(check("2026-12-28 08:11", 2, 22_260));
        // Zase odešel.
        assert!(!check("2026-12-28 08:15", 240, 22_500));
        let now = Now::parse("2026-12-28 08:16").unwrap();
        morning.done(now);
        assert!(!check("2026-12-28 08:20", 0, 22_800));
        // Druhý den znovu, i po restartu, ale ne odpoledne.
        let morning = Morning::open(db).unwrap();
        let at = |time: &str, after: u64| {
            morning.is_due_at(
                Now::parse(time).unwrap(),
                Duration::ZERO,
                start + Duration::from_secs(after),
            )
        };
        assert!(!at("2026-12-28 09:00", 30_000) && !at("2026-12-28 09:10", 30_600));
        assert!(!at("2026-12-29 13:00", 90_000) && !at("2026-12-29 13:10", 90_600));
        assert!(!at("2026-12-30 07:00", 180_000) && at("2026-12-30 07:01", 180_060));
    }

    #[test]
    fn week_is_mentioned_once() {
        let db = Db::in_memory(Store::in_memory());
        let morning = Morning::open(db).unwrap();
        let at = |day: &str| morning.is_new_week(Now::parse(&format!("{day} 08:00")).unwrap());
        // 27. 12. 2026 je neděle.
        assert!(at("2026-12-21") && !at("2026-12-27"));
        assert!(at("2026-12-28") && !at("2026-12-30"));
    }
}
