//! Co přinese den: svátek, počasí a ranní přehled.

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use crate::{
    clock::{DAY, Now},
    matcher::normalize,
};

/// Řádek na měsíc, dny oddělené středníkem. V závorce je svátek beze jména.
const NAMES: &str = include_str!("../model/jmeniny.txt");

fn entry(month: u16, day: u16) -> &'static str {
    NAMES
        .lines()
        .nth(usize::from(month) - 1)
        .and_then(|l| l.split(';').nth(usize::from(day) - 1))
        .unwrap_or_default()
}

/// Velikonoční neděle ve dnech od roku 1970.
fn easter(year: i64) -> i64 {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    Now::days(year, (n / 31) as u32, (n % 31 + 1) as u32)
}

/// Státní svátek, kdy se nechodí do práce.
pub fn holiday(at: Now) -> Option<&'static str> {
    let fixed = match (at.month, at.day) {
        (1, 1) => "Nový rok",
        (5, 1) => "Svátek práce",
        (5, 8) => "Den vítězství",
        (7, 5) => "Den Cyrila a Metoděje",
        (7, 6) => "Den upálení mistra Jana Husa",
        (9, 28) => "Den české státnosti",
        (10, 28) => "Den vzniku Československa",
        (11, 17) => "Den boje za svobodu a demokracii",
        (12, 24) => "Štědrý den",
        (12, 25) => "1. svátek vánoční",
        (12, 26) => "2. svátek vánoční",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed);
    }
    match at.stamp().div_euclid(DAY) - easter(at.year.into()) {
        -2 => Some("Velký pátek"),
        1 => Some("Velikonoční pondělí"),
        _ => None,
    }
}

/// „svátek má Jan“
pub fn name_day(at: Now) -> Option<String> {
    let names: Vec<&str> = entry(at.month, at.day).split(", ").take(2).collect();
    match names[..] {
        [one] if !one.is_empty() && !one.starts_with('[') => Some(format!("svátek má {one}")),
        [one, two] => Some(format!("svátek má {one} a {two}")),
        _ => None,
    }
}

/// Odpoví na „kdo má zítra svátek“ a „kdy má svátek Petra“.
pub fn name_day_answer(text: &str, now: Now) -> Option<String> {
    let words = normalize(text);
    if words.len() > 7 || !words.iter().any(|w| w == "svatek" || w == "jmenini") {
        return None;
    }
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("kdi") {
        let name = words.last()?;
        for (month, line) in (1u16..).zip(NAMES.lines()) {
            for (day, names) in (1u16..).zip(line.split(';')) {
                let hit = names.split(", ").find(|n| normalize(n).concat() == *name);
                if let Some(hit) = hit {
                    let at = Now { month, day, ..now };
                    return Some(format!("{hit} má svátek {}.", at.day_and_month()));
                }
            }
        }
        return None;
    }
    let ask = has("kdo") || has("jaki") || has("je");
    let (shift, when) = match () {
        () if has("zitra") => (1, "Zítra"),
        () if has("pozitri") => (2, "Pozítří"),
        () if has("vcera") => (-1, "Včera"),
        () if has("dnes") || has("dneska") || words.len() <= 3 => (0, "Dnes"),
        () => return None,
    };
    if !ask {
        return None;
    }
    let at = Now::from_stamp(now.stamp() + shift * DAY);
    Some(match (name_day(at), holiday(at)) {
        (Some(name), Some(day)) => format!("{when} {name} a je {day}."),
        (Some(name), None) => format!("{when} {name}."),
        (None, Some(day)) => format!("{when} je {day}."),
        (None, None) => format!("{when} v kalendáři žádné jméno není."),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    pub place: String,
    /// Teď venku, jen pro dnešek.
    pub now: Option<f64>,
    pub low: f64,
    pub high: f64,
    pub code: u64,
    /// Procenta, model ji nemusí znát.
    pub rain: Option<f64>,
    pub wind: f64,
}

impl Weather {
    pub fn spoken(&self, tomorrow: bool) -> String {
        let sky = sky(self.code);
        let day = if tomorrow { "zítra" } else { "dnes" };
        let mut out = format!(
            "{}: {day} {sky}, {} až {} stupňů",
            self.place,
            self.low.round() as i64,
            self.high.round() as i64
        );
        if let Some(now) = self.now.filter(|_| !tomorrow) {
            out += &format!(", teď {}", now.round() as i64);
        }
        if let Some(rain) = self.rain.filter(|r| *r >= 30.0) {
            out += &format!(". Srážky na {} procent", rain.round() as i64);
        }
        if self.wind >= 40.0 {
            out += &format!(". Vítr až {} kilometrů za hodinu", self.wind.round() as i64);
        }
        out + "."
    }
}

fn sky(code: u64) -> &'static str {
    match code {
        0 => "jasno",
        1 => "skoro jasno",
        2 => "polojasno",
        3 => "zataženo",
        45 | 48 => "mlha",
        51 | 53 | 55 => "mrholení",
        56 | 57 | 66 | 67 => "mrznoucí déšť",
        61 | 80 => "slabý déšť",
        63 | 81 => "déšť",
        65 | 82 => "silný déšť",
        71 | 77 | 85 => "slabé sněžení",
        73 => "sněžení",
        75 | 86 => "silné sněžení",
        95..=99 => "bouřky",
        _ => "proměnlivo",
    }
}

/// Předpověď z Open-Meteo. Ven jde jen název města a jeho poloha.
pub async fn weather(city: &str, tomorrow: bool) -> Result<Weather> {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()?;
    let get = async |url: &str, query: &[(&str, &str)]| -> Result<Value> {
        let url = reqwest::Url::parse_with_params(url, query)?;
        let answer = http.get(url).send().await.context("počasí teď nezjistím")?;
        Ok(answer.error_for_status()?.json().await?)
    };
    let found = get(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", city), ("count", "1"), ("language", "cs")],
    )
    .await?;
    let place = &found["results"][0];
    ensure!(place["latitude"].is_number(), "město „{city}“ neznám");
    let (lat, lon) = (
        place["latitude"].to_string(),
        place["longitude"].to_string(),
    );
    let forecast = get(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", &lat),
            ("longitude", &lon),
            ("current", "temperature_2m"),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max",
            ),
            ("timezone", "auto"),
            ("forecast_days", "2"),
        ],
    )
    .await?;
    read(&forecast, place["name"].as_str().unwrap_or(city), tomorrow)
}

fn read(forecast: &Value, place: &str, tomorrow: bool) -> Result<Weather> {
    let day = |name: &str| forecast["daily"][name][usize::from(tomorrow)].as_f64();
    let need = |name: &str| day(name).context("předpověď je neúplná");
    Ok(Weather {
        place: place.into(),
        now: forecast["current"]["temperature_2m"].as_f64(),
        low: need("temperature_2m_min")?,
        high: need("temperature_2m_max")?,
        code: need("weather_code")? as u64,
        rain: day("precipitation_probability_max"),
        wind: day("wind_speed_10m_max").unwrap_or(0.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Now {
        Now::parse(text).unwrap()
    }

    #[test]
    fn calendar_is_complete() {
        for month in 1..=12u16 {
            let line = NAMES.lines().nth(usize::from(month) - 1).unwrap();
            let days = Now::days_in(2028, month.into()) as usize;
            assert_eq!(line.split(';').count(), days, "{month}");
        }
        for (day, name) in [
            ("2026-04-24", "Jiří"),
            ("2026-07-26", "Anna"),
            ("2026-09-28", "Václav"),
        ] {
            let at = at(&format!("{day} 08:00"));
            assert_eq!(entry(at.month, at.day), name);
        }
    }

    #[test]
    fn holidays_and_name_days_are_answered() {
        let now = at("2026-12-24 08:00");
        let ask = |t| name_day_answer(t, now);
        assert_eq!(
            ask("Kdo má dnes svátek?").unwrap(),
            "Dnes svátek má Adam a Eva a je Štědrý den."
        );
        assert_eq!(
            ask("Kdy má svátek Petra?").unwrap(),
            "Petra má svátek 17. srpna."
        );
        assert!(ask("co je to svátek práce a kdy vznikl v české republice").is_none());
        assert_eq!(holiday(at("2026-04-03 08:00")), Some("Velký pátek"));
        assert_eq!(holiday(at("2027-03-29 08:00")), Some("Velikonoční pondělí"));
        assert_eq!(holiday(at("2026-04-07 08:00")), None);
    }

    #[test]
    fn forecast_is_read_and_spoken() {
        let forecast = serde_json::json!({
            "current": {"temperature_2m": 1.4},
            "daily": {
                "weather_code": [71, 3],
                "temperature_2m_max": [2.6, 5.0], "temperature_2m_min": [-3.2, 0.1],
                "precipitation_probability_max": [80, null], "wind_speed_10m_max": [12.0, 45.0],
            }
        });
        assert_eq!(
            read(&forecast, "Brno", false).unwrap().spoken(false),
            "Brno: dnes slabé sněžení, -3 až 3 stupňů, teď 1. Srážky na 80 procent."
        );
        assert_eq!(
            read(&forecast, "Brno", true).unwrap().spoken(true),
            "Brno: zítra zataženo, 0 až 5 stupňů. Vítr až 45 kilometrů za hodinu."
        );
        assert!(read(&serde_json::json!({}), "Brno", false).is_err());
    }

    /// Opravdový dotaz do internetu, jen na vyžádání.
    #[tokio::test]
    #[ignore = "potřebuje internet"]
    async fn real_forecast() {
        println!("{}", weather("Praha", false).await.unwrap().spoken(false));
        assert!(weather("Qxzvw", false).await.is_err());
    }
}
