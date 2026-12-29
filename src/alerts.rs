//! Co Luna řekne sama od sebe: dochází disk nebo baterie, dlouhé sezení.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::say;

/// Po takové přestávce se sezení počítá znovu.
const BREAK: Duration = Duration::from_secs(5 * 60);
const SITTING: Duration = Duration::from_secs(2 * 60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const GB: u64 = 1 << 30;

/// Stav počítače v jednu chvíli.
#[derive(Debug, Clone, Default)]
pub struct Status {
    /// Písmeno, volné a celkové bajty.
    pub disks: Vec<(char, u64, u64)>,
    /// Procenta, jen když se nenabíjí.
    pub battery: Option<u8>,
    /// Jak dlouho se nikdo nedotkl klávesnice ani myši.
    pub idle: Duration,
}

/// Čeho se upozornění týká.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum About {
    Battery,
    Disk,
    Sitting,
}

#[derive(Default)]
pub struct Alerts {
    said: HashMap<String, Instant>,
    sitting_since: Option<Instant>,
}

impl Alerts {
    /// Vrátí nejvýš jedno upozornění, ostatní počkají na příště. `quiet` = hra, film nebo
    /// rozdělaný rozhovor; čas sezení běží dál, ale nic nezazní.
    pub fn check(&mut self, now: Instant, status: &Status, quiet: bool) -> Option<(About, String)> {
        if status.idle >= BREAK {
            self.sitting_since = None;
        } else {
            self.sitting_since.get_or_insert(now);
        }
        if status.battery.is_none_or(|b| b > 25) {
            self.said.remove("baterie");
        }
        // Do prázdné místnosti nemá smysl mluvit.
        if quiet || status.idle >= BREAK {
            return None;
        }
        if let Some(percent) = status.battery.filter(|b| *b <= 15)
            && self.first(now, "baterie")
        {
            let text = say!(
                "Baterie má už jen {percent} procent, připojte nabíječku.",
                "The battery is down to {percent} percent, plug in the charger."
            );
            return Some((About::Battery, text));
        }
        for (letter, free, total) in &status.disks {
            if *free < 10 * GB && free * 20 < *total && self.first(now, &format!("disk {letter}")) {
                let left = free / GB;
                let text = say!(
                    "Na disku {letter} dochází místo, zbývá {left} gigabajtů.",
                    "Drive {letter} is running out of space, {left} gigabytes are left."
                );
                return Some((About::Disk, text));
            }
        }
        if self
            .sitting_since
            .is_some_and(|s| now.duration_since(s) >= SITTING)
        {
            self.sitting_since = Some(now);
            let text = say!(
                "Sedíte tu už dvě hodiny v kuse. Krátké protažení by neškodilo.",
                "You have been sitting here for two hours straight. A short stretch would do you good."
            );
            return Some((About::Sitting, text));
        }
        None
    }

    /// Stejná věc se připomene nejdřív za den.
    fn first(&mut self, now: Instant, what: &str) -> bool {
        let new = self
            .said
            .get(what)
            .is_none_or(|at| now.duration_since(*at) >= DAY);
        if new {
            self.said.insert(what.into(), now);
        }
        new
    }
}

/// Jak dlouho se nikdo nedotkl klávesnice ani myši.
#[cfg(windows)]
pub fn idle() -> Duration {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: funkce jen vyplní předanou strukturu.
    let idle = unsafe {
        match GetLastInputInfo(&mut input) {
            0 => 0,
            _ => GetTickCount().wrapping_sub(input.dwTime),
        }
    };
    Duration::from_millis(idle.into())
}

#[cfg(not(windows))]
pub fn idle() -> Duration {
    Duration::ZERO
}

#[cfg(windows)]
pub fn status() -> Status {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: funkce jen vyplní předanou strukturu, nuly jsou v ní platné.
    let power = unsafe {
        let mut power: SYSTEM_POWER_STATUS = std::mem::zeroed();
        (GetSystemPowerStatus(&mut power) != 0).then_some(power)
    };
    Status {
        disks: crate::pc::disks()
            .iter()
            .map(|d| (d.letter, d.free, d.total))
            .collect(),
        // 0 = běží z baterie; 255 = stolní počítač bez baterie.
        battery: power
            .filter(|p| p.ACLineStatus == 0 && p.BatteryLifePercent <= 100)
            .map(|p| p.BatteryLifePercent),
        idle: idle(),
    }
}

#[cfg(not(windows))]
pub fn status() -> Status {
    Status::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn important_things_are_said_once_and_not_during_a_game() {
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        let mut alerts = Alerts::default();
        let full = Status {
            disks: vec![('C', 3 * GB, 500 * GB), ('D', 9 * GB, 20 * GB)],
            battery: Some(12),
            idle: Duration::ZERO,
        };
        assert_eq!(alerts.check(at(0), &full, true), None);
        assert!(
            alerts
                .check(at(1), &full, false)
                .unwrap()
                .1
                .contains("12 procent")
        );
        assert!(
            alerts
                .check(at(2), &full, false)
                .unwrap()
                .1
                .contains("disku C")
        );
        assert_eq!(alerts.check(at(3), &full, false), None);
        // Po nabití se slabá baterie ohlásí znovu.
        let fine = Status::default();
        assert_eq!(alerts.check(at(4), &fine, false), None);
        assert!(
            alerts
                .check(at(5), &full, false)
                .unwrap()
                .1
                .contains("Baterie")
        );
    }

    #[test]
    fn long_sitting_is_noticed_and_a_break_resets_it() {
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        let (here, away) = (
            Status::default(),
            Status {
                idle: BREAK,
                ..Status::default()
            },
        );
        let mut alerts = Alerts::default();
        assert_eq!(alerts.check(at(0), &here, false), None);
        assert_eq!(alerts.check(at(119), &here, false), None);
        assert!(
            alerts
                .check(at(121), &here, false)
                .unwrap()
                .1
                .contains("dvě hodiny")
        );
        assert_eq!(alerts.check(at(122), &here, false), None);
        assert_eq!(alerts.check(at(200), &away, false), None);
        assert_eq!(alerts.check(at(260), &here, false), None);
        assert!(alerts.check(at(381), &here, false).is_some());
    }

    #[test]
    fn this_computer_has_a_status() {
        let now = status();
        assert!(!cfg!(windows) || !now.disks.is_empty());
    }
}
