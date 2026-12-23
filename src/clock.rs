//! Místní datum a čas ve tvaru, který dobře zní nahlas.

const DAYS: [&str; 7] = [
    "neděle",
    "pondělí",
    "úterý",
    "středa",
    "čtvrtek",
    "pátek",
    "sobota",
];
const MONTHS: [&str; 12] = [
    "ledna",
    "února",
    "března",
    "dubna",
    "května",
    "června",
    "července",
    "srpna",
    "září",
    "října",
    "listopadu",
    "prosince",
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
        }
    }

    pub fn time(self) -> String {
        format!("{}:{:02}", self.hour, self.minute)
    }

    pub fn date(self) -> String {
        format!(
            "{} {}. {} {}",
            DAYS[usize::from(self.weekday) % 7],
            self.day,
            MONTHS[(usize::from(self.month).max(1) - 1) % 12],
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
        };
        assert_eq!(now.time(), "9:05");
        assert_eq!(now.date(), "středa 23. prosince 2026");
        assert!(Now::local().year >= 1970);
    }
}
