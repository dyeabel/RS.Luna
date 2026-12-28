//! Místní datum a čas ve tvaru, který dobře zní nahlas.

use anyhow::{Context, Result, ensure};

use crate::reply::{self, Lang, Text};

/// Den v sekundách.
pub const DAY: i64 = 86_400;

const DAYS: [Text; 7] = [
    Text("neděle", "Sunday"),
    Text("pondělí", "Monday"),
    Text("úterý", "Tuesday"),
    Text("středa", "Wednesday"),
    Text("čtvrtek", "Thursday"),
    Text("pátek", "Friday"),
    Text("sobota", "Saturday"),
];
const MONTHS: [Text; 12] = [
    Text("ledna", "January"),
    Text("února", "February"),
    Text("března", "March"),
    Text("dubna", "April"),
    Text("května", "May"),
    Text("června", "June"),
    Text("července", "July"),
    Text("srpna", "August"),
    Text("září", "September"),
    Text("října", "October"),
    Text("listopadu", "November"),
    Text("prosince", "December"),
];

#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    /// 0 = neděle
    pub weekday: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

/// Světový čas ve stejných sekundách jako [`Now::stamp`].
pub fn utc() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_secs() as i64)
}

/// Převede světový čas na místní, i s letním časem v tom dni.
#[cfg(windows)]
pub fn local_of(utc: i64) -> i64 {
    use windows_sys::Win32::{
        Foundation::SYSTEMTIME, System::Time::SystemTimeToTzSpecificLocalTime,
    };
    let t = Now::from_stamp(utc);
    let from = SYSTEMTIME {
        wYear: t.year,
        wMonth: t.month,
        wDayOfWeek: t.weekday,
        wDay: t.day,
        wHour: t.hour,
        wMinute: t.minute,
        wSecond: t.second,
        wMilliseconds: 0,
    };
    let mut to = from;
    // SAFETY: obě struktury platí po celé volání, prázdné pásmo znamená nastavení počítače.
    let done = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &from, &mut to) };
    if done == 0 {
        return utc;
    }
    Now::days(to.wYear.into(), to.wMonth.into(), to.wDay.into()) * DAY
        + i64::from(to.wHour) * 3600
        + i64::from(to.wMinute) * 60
        + i64::from(to.wSecond)
}

#[cfg(not(windows))]
pub fn local_of(utc: i64) -> i64 {
    utc
}

impl Now {
    #[cfg(windows)]
    pub fn local() -> Self {
        use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
        // SAFETY: GetLocalTime jen vyplní předanou strukturu.
        let t: SYSTEMTIME = unsafe {
            let mut t = std::mem::zeroed();
            GetLocalTime(&mut t);
            t
        };
        Self {
            year: t.wYear,
            month: t.wMonth,
            day: t.wDay,
            weekday: t.wDayOfWeek,
            hour: t.wHour,
            minute: t.wMinute,
            second: t.wSecond,
        }
    }

    #[cfg(not(windows))]
    pub fn local() -> Self {
        Self {
            year: 1970,
            month: 1,
            day: 1,
            weekday: 4,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }

    /// Dny od 1. 1. 1970 (gregoriánský kalendář).
    pub fn days(year: i64, month: u32, day: u32) -> i64 {
        // Rok začíná březnem, přestupný den je tak vždy poslední.
        let year = year - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let month = i64::from((month + 9) % 12);
        let of_year = (153 * month + 2) / 5 + i64::from(day) - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    pub fn days_in(year: i64, month: u32) -> u32 {
        let next = if month == 12 {
            Self::days(year + 1, 1, 1)
        } else {
            Self::days(year, month + 1, 1)
        };
        (next - Self::days(year, month, 1)) as u32
    }

    /// Sekundy místního času. Dají se porovnávat a sčítat, přechod na letní čas nevadí.
    pub fn stamp(self) -> i64 {
        Self::days(self.year.into(), self.month.into(), self.day.into()) * DAY
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
    }

    pub fn from_stamp(stamp: i64) -> Self {
        let (days, seconds) = (stamp.div_euclid(DAY), stamp.rem_euclid(DAY));
        let shifted = days + 719_468;
        let era = shifted.div_euclid(146_097);
        let of_era = shifted.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let day = of_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        Self {
            year: (year + era * 400 + i64::from(month <= 2)) as u16,
            month: month as u16,
            day: day as u16,
            weekday: (days + 4).rem_euclid(7) as u16,
            hour: (seconds / 3600) as u16,
            minute: (seconds / 60 % 60) as u16,
            second: (seconds % 60) as u16,
        }
    }

    /// Čte „2026-12-24 08:00“, sekundy jsou nepovinné.
    pub fn parse(text: &str) -> Result<Self> {
        let parts: Vec<u32> = text
            .split(['-', ' ', ':', 'T'])
            .map(str::parse)
            .collect::<Result<_, _>>()
            .with_context(|| {
                crate::say!(
                    "„{text}“ není datum a čas",
                    "“{text}” is not a date and time"
                )
            })?;
        let (&[year, month, day, hour, minute] | &[year, month, day, hour, minute, _]) =
            parts.as_slice()
        else {
            anyhow::bail!(crate::say!(
                "„{text}“ není datum a čas",
                "“{text}” is not a date and time"
            ))
        };
        let second = parts.get(5).copied().unwrap_or(0);
        ensure!(
            (1970..3000).contains(&year)
                && (1..=12).contains(&month)
                && (1..=Self::days_in(year.into(), month)).contains(&day)
                && hour < 24
                && minute < 60
                && second < 60,
            crate::say!(
                "„{text}“ není platné datum a čas",
                "“{text}” is not a valid date and time"
            )
        );
        Ok(Self::from_stamp(
            Self::days(year.into(), month, day) * DAY
                + i64::from(hour * 3600 + minute * 60 + second),
        ))
    }

    /// Tvar do souboru, který přečte [`Now::parse`].
    pub fn written(self) -> String {
        format!(
            "{}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// Den v týdnu ve 4. pádě: „středu“.
    pub fn weekday_4(self) -> &'static str {
        let day = usize::from(self.weekday % 7);
        match (reply::current(), day) {
            (Lang::Cs, 0) => Text("neděli", "Sunday").now(),
            (Lang::Cs, 3) => Text("středu", "Wednesday").now(),
            (Lang::Cs, 6) => Text("sobotu", "Saturday").now(),
            _ => DAYS[day].now(),
        }
    }

    pub fn day_and_month(self) -> String {
        let month = MONTHS[(usize::from(self.month).max(1) - 1) % 12].now();
        match reply::current() {
            Lang::Cs => format!("{}. {month}", self.day),
            Lang::En => format!("{} {month}", self.day),
        }
    }

    pub fn time(self) -> String {
        format!("{}:{:02}", self.hour, self.minute)
    }

    pub fn date(self) -> String {
        format!(
            "{} {} {}",
            DAYS[usize::from(self.weekday) % 7].now(),
            self.day_and_month(),
            self.year
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Now;

    #[test]
    fn czech_format() {
        let now = Now {
            year: 2026,
            month: 12,
            day: 23,
            weekday: 3,
            hour: 9,
            minute: 5,
            second: 0,
        };
        assert_eq!(now.time(), "9:05");
        assert_eq!(now.date(), "středa 23. prosince 2026");
        assert!(Now::local().year >= 1970);
    }

    #[test]
    fn calendar_survives_the_round_trip() {
        for (text, weekday) in [
            ("1970-01-01 00:00:00", 4),
            ("2024-02-29 23:59:59", 4),
            ("2026-12-23 09:05:00", 3),
            ("2100-03-01 12:00:00", 1),
        ] {
            let now = Now::parse(text).unwrap();
            assert_eq!((now.written().as_str(), now.weekday), (text, weekday));
        }
        for text in [
            "2026-02-29 08:00",
            "2026-13-01 08:00",
            "zítra",
            "2026-12-24 24:00",
        ] {
            assert!(Now::parse(text).is_err(), "{text}");
        }
    }
}
