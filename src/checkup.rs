//! „Luno, zkontroluj se“: projde všechno, na čem Luna závisí, a poradí, co s tím.

use std::{path::Path, sync::Arc, time::Duration};

use tokio::time::{Instant, timeout};

use crate::{
    hex::Hex,
    mail,
    phone::Phones,
    router::{Phase, Router},
    settings::Settings,
    tools::Tools,
    wake::{Ear, Microphone},
};

const LONGEST: Duration = Duration::from_secs(15);
/// Spuštění bez hlasu je úmysl, ne chyba.
pub const QUIET: &str = "spuštěná jsem bez hlasu";

/// Čtyřgigabajtový model se z pomalejšího disku čte i půl minuty.
const LOADING: Duration = Duration::from_secs(60);
/// Tak dlouho z mikrofonu nesmí jít úplné ticho. I tichá místnost trochu šumí.
const MUTE: Duration = Duration::from_secs(20);
const GB: u64 = 1 << 30;

#[derive(Debug, Clone, PartialEq)]
enum State {
    Good,
    /// Vypnuté nebo nepřipojené schválně, uživatele to zajímat nemusí.
    Off,
    /// Co je špatně a co s tím může uživatel udělat.
    Bad(&'static str),
}

/// Jedna prověřená věc.
#[derive(Debug, Clone)]
pub struct Finding {
    about: &'static str,
    text: String,
    state: State,
}

fn good(about: &'static str, text: impl Into<String>) -> Finding {
    let text = text.into();
    let state = State::Good;
    Finding { about, text, state }
}

fn off(about: &'static str, text: impl Into<String>) -> Finding {
    let state = State::Off;
    Finding {
        state,
        ..good(about, text)
    }
}

fn bad(about: &'static str, text: impl Into<String>, advice: &'static str) -> Finding {
    let state = State::Bad(advice);
    Finding {
        state,
        ..good(about, text)
    }
}

/// Všechno, co se má prověřit.
pub struct Parts {
    pub settings: Settings,
    pub tools: Arc<Tools>,
    pub router: Router,
    pub ear: Ear,
    pub phones: Phones,
    pub hex: Option<Hex>,
    /// Co je s hlasem Luny. `None`, když mluví, jak má.
    pub voice: Option<String>,
    /// Je Claude dostupný? `None`, když není přihlášený.
    pub claude: Option<Result<(), String>>,
}

/// Prověří všechno najednou, trvá to tak dlouho jako nejpomalejší část.
pub async fn run(parts: Parts) -> Vec<Finding> {
    let Parts {
        settings: s,
        tools,
        router,
        ear,
        phones,
        hex,
        voice,
        claude,
    } = parts;
    let written = async {
        let hex = hex?;
        let checked = crate::reply::spawn_blocking(move || hex.check());
        Some(match timeout(LONGEST, checked).await {
            Ok(Ok(done)) => done.map_err(|e| format!("{e:#}")),
            _ => Err("Hex neodpovídá".into()),
        })
    };
    let posted = async {
        let login = tools.proton.login()?;
        Some(match timeout(LONGEST, mail::unread(&login, 1)).await {
            Ok(done) => done.map(drop).map_err(|e| format!("{e:#}")),
            Err(_) => Err("Bridge neodpovídá".into()),
        })
    };
    let coded = async {
        if !crate::claude_code::ClaudeCode::is_on(&s) {
            return None;
        }
        Some(
            tools
                .claude_code
                .ready()
                .await
                .map_err(|e| format!("{e:#}")),
        )
    };
    let (written, posted, coded, model) = tokio::join!(written, posted, coded, model(&s, &router));
    let mut all = vec![microphone(&s, &ear.microphone(), ear.silent_for())];
    all.extend(written.map(|done| match done {
        Ok(()) => good("Přepis řeči", "Hex běží a má model"),
        Err(e) => bad("Přepis řeči", e, "Spusťte Hex, bez něj vám nerozumím."),
    }));
    all.push(match voice {
        _ if !s.hlas => off("Můj hlas", "vypnutý v nastavení"),
        None => good("Můj hlas", "mluví"),
        Some(e) if e == QUIET => off("Můj hlas", QUIET),
        Some(e) => bad(
            "Můj hlas",
            e,
            "Zkuste v nastavení vybrat hlas znovu nebo mě restartujte.",
        ),
    });
    all.push(model);
    all.push(files(&s));
    all.push(match claude {
        Some(Ok(())) => good("Claude", "připojený"),
        Some(Err(e)) => bad(
            "Claude",
            e,
            "Místní povely fungují dál. Zkontrolujte internet a přihlášení.",
        ),
        None => bad(
            "Claude",
            "nejsem k němu přihlášená",
            "Místní povely fungují i bez něj, přihlášení popisuje návod k instalaci.",
        ),
    });
    all.extend(coded.map(|done| match done {
        Ok(()) => good("Claude Code", "přihlášený k předplatnému"),
        Err(e) => bad(
            "Claude Code",
            e,
            "V terminálu spusťte claude auth login. Do té doby jde programování přes placené API.",
        ),
    }));
    all.push(phone(&s, &phones));
    all.push(calendar(
        tools.proton.has_calendar(),
        &tools.proton.status().calendar,
    ));
    all.push(match posted {
        None => off("Pošta z Protonu", "nepřipojená"),
        Some(Ok(())) => good("Pošta z Protonu", "připojená"),
        Some(Err(e)) => bad(
            "Pošta z Protonu",
            e,
            "Spusťte Proton Mail Bridge, případně poštu v Přehledu připojte znovu.",
        ),
    });
    all.push(match tools.backup.status() {
        _ if s.zaloh == 0 => off("Záloha", "vypnutá v nastavení"),
        Ok(text) => good("Záloha", text),
        Err(e) => bad(
            "Záloha",
            e,
            "Zkontrolujte v nastavení složku na zálohy a řekněte: zálohuj paměť.",
        ),
    });
    #[cfg(windows)]
    all.push(disks(
        crate::pc::disks()
            .iter()
            .map(|d| (d.letter, d.free, d.total)),
    ));
    all
}

fn microphone(s: &Settings, state: &Microphone, silent: Duration) -> Finding {
    let about = "Mikrofon";
    match state {
        _ if !s.poslouchat_osloveni => off(about, "poslouchám jen s drženou klávesou"),
        Microphone::Works if silent < MUTE => good(about, "slyším"),
        Microphone::Works => bad(
            about,
            "je připojený, ale nejde z něj žádný zvuk",
            "Nejspíš je ztlumený, zkontrolujte tlačítko na něm a nastavení zvuku ve Windows.",
        ),
        Microphone::Broken(e) => bad(
            about,
            e.clone(),
            "Připojte ho nebo ho ve Windows nastavte jako výchozí a povolte k němu přístup.",
        ),
        Microphone::Off => off(about, "zatím neposlouchám"),
    }
}

async fn model(s: &Settings, router: &Router) -> Finding {
    let about = "Místní model";
    if !router.is_enabled() {
        return off(about, "vypnutý v nastavení");
    }
    let start = Instant::now();
    router.wake();
    while router.phase() == Phase::Loading && start.elapsed() < LOADING {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    match router.phase() {
        Phase::Ready if router.is_small() && !s.mistni_model_maly.is_empty() => {
            good(about, "běží menší, na větší teď není na kartě dost místa")
        }
        Phase::Ready => good(about, "běží"),
        // Ve hře nebo když kartu potřebuje jiný program, se schválně nenačítá.
        Phase::Off => off(about, "teď není v paměti karty"),
        Phase::Loading | Phase::Failed => bad(
            about,
            "nejde načíst",
            "Zavřete programy, které zabírají grafickou kartu, a zkuste to za minutu znovu.",
        ),
    }
}

/// Soubory modelů mohl někdo přesunout, pozná se to jinak až při použití.
fn files(s: &Settings) -> Finding {
    let about = "Soubory modelů";
    let missing: Vec<&str> = [
        ("běžný model", &s.mistni_model_soubor),
        ("program pro modely", &s.mistni_model_server),
        ("popis obrázků", &s.mistni_model_obraz),
        ("menší model", &s.mistni_model_maly),
        ("vývoj", &s.mistni_model_vyvoj),
        ("čtení skenů", &s.cteni_model),
        ("čtení skenů", &s.cteni_obraz),
        ("klikání", &s.klikani_model),
        ("klikání", &s.klikani_obraz),
        ("překlady", &s.preklad_model),
        ("hledání podle významu", &s.hledani_model),
        ("kreslení", &s.obrazky_program),
        ("kreslení", &s.obrazky_slozka),
        ("úpravy obrázků", &s.obrazky_upravy),
    ]
    .into_iter()
    .filter(|(_, path)| !path.is_empty() && !Path::new(path).exists())
    .map(|(name, _)| name)
    .collect();
    if missing.is_empty() {
        return good(about, "všechny na svém místě");
    }
    let mut names = missing;
    names.dedup();
    bad(
        about,
        format!("chybí {}", names.join(", ")),
        "Připojte disk, na kterém jsou, nebo v nastavení opravte cestu.",
    )
}

fn phone(s: &Settings, phones: &Phones) -> Finding {
    let about = "Telefon";
    if !s.telefon {
        return off(about, "spojení je vypnuté");
    }
    if let Some(e) = phones.problem() {
        return bad(
            about,
            e,
            "Port nejspíš drží jiný program, v nastavení telefonu zvolte jiný.",
        );
    }
    let away = s.telefon_mimo_domov && crate::vpn::find().is_none();
    match phones.list().len() {
        0 => off(about, "žádný není spárovaný"),
        _ if away => bad(
            about,
            "doma funguje, ale mimo domov se nepřipojí, VPN na počítači neběží",
            "Zapněte ji, nebo v Přehledu vypněte „I mimo domov“.",
        ),
        _ if let crate::tunnel::State::Failed(e) = phones.tunnel() => bad(
            about,
            format!("doma funguje, ale z internetu ne: {e}"),
            "Zkontrolujte na počítači Tailscale, nebo v Přehledu vypněte „Z internetu bez VPN“.",
        ),
        _ if let crate::tunnel::State::Allow(_) = phones.tunnel() => bad(
            about,
            "doma funguje, z internetu ještě ne, Funnel není povolený",
            "V Přehledu u telefonu klikněte na „Povolit Funnel“.",
        ),
        n => good(
            about,
            format!("spojení je zapnuté, spárovaných telefonů: {n}"),
        ),
    }
}

fn calendar(is_set: bool, status: &str) -> Finding {
    let about = "Kalendář z Protonu";
    match status.strip_prefix("Nejde to: ") {
        _ if !is_set => off(about, "nepřipojený"),
        Some(e) => bad(
            about,
            e,
            "Události ze zálohy zůstávají. Jestli jste odkaz v Protonu zrušili, vložte v Přehledu nový.",
        ),
        None => good(
            about,
            if status.is_empty() {
                "připojený"
            } else {
                status
            },
        ),
    }
}

/// Písmeno, volné a celkové bajty každého disku.
fn disks(all: impl Iterator<Item = (char, u64, u64)>) -> Finding {
    let low: Vec<String> = all
        .filter(|(_, free, total)| *free < 10 * GB && free * 20 < *total)
        .map(|(letter, free, _)| format!("na disku {letter} zbývá {} GB", free / GB))
        .collect();
    if low.is_empty() {
        return good("Místo na discích", "stačí");
    }
    bad(
        "Místo na discích",
        low.join(", "),
        "Uvolněte místo, jinak se nemusí uložit záloha ani obrázky.",
    )
}

/// Celý výsledek do okna, řádek na každou věc.
pub fn written(all: &[Finding]) -> String {
    let line = |f: &Finding| {
        let (mark, advice) = match f.state {
            State::Good => ("✓", String::new()),
            State::Off => ("–", String::new()),
            State::Bad(advice) => ("✗", format!(". {advice}")),
        };
        format!(
            "{mark} {}: {}{advice}",
            f.about,
            f.text.trim_end_matches('.')
        )
    };
    all.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Co Luna řekne nahlas: jen to, co nefunguje.
pub fn spoken(all: &[Finding]) -> String {
    const MOST: usize = 3;
    let wrong: Vec<_> = all
        .iter()
        .filter_map(|f| match f.state {
            State::Bad(advice) => Some((f, advice)),
            _ => None,
        })
        .collect();
    let count = match wrong.len() {
        0 => return "Prošla jsem všechno a funguju, jak mám.".into(),
        1 => "Jedna věc nefunguje.".to_string(),
        n @ 2..=4 => format!("{n} věci nefungují."),
        n => format!("{n} věcí nefunguje."),
    };
    let mut said = count;
    for (f, advice) in wrong.iter().take(MOST) {
        said += &format!(" {}: {}. {advice}", f.about, f.text.trim_end_matches('.'));
    }
    if wrong.len() > MOST {
        said += " Zbytek najdete v okně.";
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_wrong_is_said() {
        let mut all = vec![good("Mikrofon", "slyším"), off("Telefon", "vypnutý")];
        assert_eq!(spoken(&all), "Prošla jsem všechno a funguju, jak mám.");
        all.push(bad("Záloha", "disk je plný.", "Uvolněte místo."));
        assert_eq!(
            spoken(&all),
            "Jedna věc nefunguje. Záloha: disk je plný. Uvolněte místo."
        );
        assert_eq!(
            written(&all),
            "✓ Mikrofon: slyším\n– Telefon: vypnutý\n✗ Záloha: disk je plný. Uvolněte místo."
        );
        for _ in 0..4 {
            all.push(bad("Hex", "neběží", "Spusťte ho."));
        }
        let said = spoken(&all);
        assert!(said.starts_with("5 věcí nefunguje.") && said.ends_with("v okně."));
        assert_eq!(said.matches("neběží").count(), 2);
    }

    #[test]
    fn each_part_is_judged() {
        let s = Settings::default();
        let is_bad = |f: Finding| matches!(f.state, State::Bad(_));
        let moment = Duration::from_secs(1);
        assert!(!is_bad(microphone(&s, &Microphone::Works, moment)));
        assert!(is_bad(microphone(&s, &Microphone::Works, MUTE)));
        let broken = Microphone::Broken("žádný není připojený".into());
        assert!(is_bad(microphone(&s, &broken, moment)));
        let quiet = Settings {
            poslouchat_osloveni: false,
            ..Settings::default()
        };
        assert!(!is_bad(microphone(&quiet, &broken, moment)));

        assert!(!is_bad(files(&Settings {
            mistni_model_server: String::new(),
            mistni_model_soubor: String::new(),
            mistni_model_obraz: String::new(),
            ..Settings::default()
        })));
        let lost = files(&Settings {
            mistni_model_server: String::new(),
            mistni_model_soubor: String::new(),
            mistni_model_obraz: String::new(),
            klikani_model: "Q:/neni/model.gguf".into(),
            klikani_obraz: "Q:/neni/obraz.gguf".into(),
            ..Settings::default()
        });
        assert_eq!(lost.text, "chybí klikání");

        assert!(!is_bad(calendar(false, "")));
        assert!(!is_bad(calendar(true, "Staženo v 10:00, událostí: 3")));
        assert!(is_bad(calendar(true, "Nejde to: Proton není dostupný")));
        assert!(!is_bad(disks([('Z', 23 * GB, 500 * GB)].into_iter())));
        assert!(!is_bad(disks([('D', 8 * GB, 100 * GB)].into_iter())));
        assert!(is_bad(disks([('Z', 3 * GB, 500 * GB)].into_iter())));
    }

    #[tokio::test]
    async fn everything_is_checked_at_once() {
        let (tools, _) = crate::tools::tests::fake_tools("kontrola");
        let all = run(Parts {
            settings: Settings {
                mistni_model: false,
                ..Settings::default()
            },
            router: Router::new(tools.db.store(), || true),
            tools: Arc::new(tools),
            ear: Ear::default(),
            phones: Phones::default(),
            hex: None,
            voice: None,
            claude: Some(Err("internet nejde".into())),
        })
        .await;
        let text = written(&all);
        assert!(text.contains("✗ Claude: internet nejde"), "{text}");
        assert!(text.contains("– Pošta z Protonu: nepřipojená"), "{text}");
        assert!(all.len() >= 9, "{text}");
    }
}
