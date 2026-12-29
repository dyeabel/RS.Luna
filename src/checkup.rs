//! „Luno, zkontroluj se“: projde všechno, na čem Luna závisí, a poradí, co s tím.

use std::{path::Path, sync::Arc, time::Duration};

use tokio::time::{Instant, timeout};

use crate::{
    hex::Hex,
    mail,
    phone::Phones,
    proton::Progress,
    reply::{Lang, Later, within},
    router::{Phase, Router},
    settings::Settings,
    tools::Tools,
    wake::{Ear, Microphone},
};

const LONGEST: Duration = Duration::from_secs(15);
/// Spuštění bez hlasu je úmysl, ne chyba.
pub const QUIET: crate::reply::Text =
    crate::reply::Text("spuštěná jsem bez hlasu", "I was started without a voice");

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
    pub voice: Option<Later>,
    /// Je Claude dostupný? `None`, když není přihlášený.
    pub claude: Option<Result<(), Later>>,
}

/// Prověří všechno najednou, trvá to tak dlouho jako nejpomalejší část. Výsledek je dvakrát,
/// česky a anglicky: poznámka v okně má obě řeči.
pub async fn run(parts: Parts) -> [Vec<Finding>; 2] {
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
            Ok(Ok(done)) => done.map_err(|e| Later::new(|| format!("{e:#}"))),
            _ => Err(Later::new(|| {
                crate::reply::Text("Hex neodpovídá", "Hex is not responding")
                    .now()
                    .into()
            })),
        })
    };
    let posted = async {
        let login = tools.proton.login()?;
        Some(match timeout(LONGEST, mail::unread(&login, 1)).await {
            Ok(done) => done.map(drop).map_err(|e| Later::new(|| format!("{e:#}"))),
            Err(_) => Err(Later::new(|| {
                crate::reply::Text("Bridge neodpovídá", "Bridge is not responding")
                    .now()
                    .into()
            })),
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
                .map_err(|e| Later::new(|| format!("{e:#}"))),
        )
    };
    let (written, posted, coded, ()) = tokio::join!(written, posted, coded, load(&router));
    let judged = || {
        let mut all = vec![microphone(&s, &ear.microphone(), ear.silent_for())];
        all.extend(written.as_ref().map(|done| {
            match done {
                Ok(()) => good(
                    crate::reply::Text("Přepis řeči", "Speech transcription").now(),
                    crate::reply::Text("Hex běží a má model", "Hex is running and has a model")
                        .now(),
                ),
                Err(e) => bad(
                    crate::reply::Text("Přepis řeči", "Speech transcription").now(),
                    e.now(),
                    crate::reply::Text(
                        "Spusťte Hex, bez něj vám nerozumím.",
                        "Start Hex, I do not understand you without it.",
                    )
                    .now(),
                ),
            }
        }));
        all.push(match &voice {
            _ if !s.hlas => off(
                crate::reply::Text("Můj hlas", "My voice").now(),
                crate::reply::Text("vypnutý v nastavení", "turned off in settings").now(),
            ),
            None => good(
                crate::reply::Text("Můj hlas", "My voice").now(),
                crate::reply::Text("mluví", "speaking").now(),
            ),
            Some(e) if e.now() == QUIET.now() => off(
                crate::reply::Text("Můj hlas", "My voice").now(),
                QUIET.now(),
            ),
            Some(e) => bad(
                crate::reply::Text("Můj hlas", "My voice").now(),
                e.now(),
                crate::reply::Text(
                    "Zkuste v nastavení vybrat hlas znovu nebo mě restartujte.",
                    "Try choosing the voice again in settings, or restart me.",
                )
                .now(),
            ),
        });
        all.push(model(&s, &router));
        all.push(files(&s));
        all.push(match &claude {
            Some(Ok(())) => good("Claude", crate::reply::Text("připojený", "connected").now()),
            Some(Err(e)) => bad(
                "Claude",
                e.now(),
                crate::reply::Text(
                    "Místní povely fungují dál. Zkontrolujte internet a přihlášení.",
                    "Local commands still work. Check the internet and the sign-in.",
                )
                .now(),
            ),
            None => bad(
                "Claude",
                crate::reply::Text("nejsem k němu přihlášená", "I am not signed in to it").now(),
                crate::reply::Text(
                    "Místní povely fungují i bez něj, přihlášení popisuje návod k instalaci.",
                    "Local commands work without it, the installation guide describes signing in.",
                )
                .now(),
            ),
        });
        all.extend(coded.as_ref().map(|done| match done {
        Ok(()) => good("Claude Code", crate::reply::Text("přihlášený k předplatnému", "signed in to the subscription").now()),
        Err(e) => bad(
            "Claude Code",
            e.now(),
            crate::reply::Text("V terminálu spusťte claude auth login. Do té doby jde programování přes placené API.", "Run claude auth login in a terminal. Until then programming goes through the paid API.").now(),
        ),
    }));
        all.push(phone(&s, &phones));
        all.push(calendar(
            tools.proton.has_calendar(),
            &tools.proton.status().calendar,
        ));
        all.push(match &posted {
            None => off(
                crate::reply::Text("Pošta z Protonu", "Proton Mail").now(),
                crate::reply::Text("nepřipojená", "not connected").now(),
            ),
            Some(Ok(())) => good(
                crate::reply::Text("Pošta z Protonu", "Proton Mail").now(),
                crate::reply::Text("připojená", "connected").now(),
            ),
            Some(Err(e)) => bad(
                crate::reply::Text("Pošta z Protonu", "Proton Mail").now(),
                e.now(),
                crate::reply::Text(
                    "Spusťte Proton Mail Bridge, případně poštu v Přehledu připojte znovu.",
                    "Start Proton Mail Bridge, or connect the mail again in Overview.",
                )
                .now(),
            ),
        });
        all.push(match tools.backup.status() {
            _ if s.zaloh == 0 => off(
                crate::reply::Text("Záloha", "Backup").now(),
                crate::reply::Text("vypnutá v nastavení", "turned off in settings").now(),
            ),
            Ok(text) => good(crate::reply::Text("Záloha", "Backup").now(), text),
            Err(e) => bad(
                crate::reply::Text("Záloha", "Backup").now(),
                e,
                crate::reply::Text(
                    "Zkontrolujte v nastavení složku na zálohy a řekněte: zálohuj paměť.",
                    "Check the backup folder in settings and say: zálohuj paměť.",
                )
                .now(),
            ),
        });
        #[cfg(windows)]
        all.push(disks(
            crate::pc::disks()
                .iter()
                .map(|d| (d.letter, d.free, d.total)),
        ));
        all
    };
    [Lang::Cs, Lang::En].map(|lang| within(lang, judged))
}

fn microphone(s: &Settings, state: &Microphone, silent: Duration) -> Finding {
    let about = crate::reply::Text("Mikrofon", "Microphone").now();
    match state {
        _ if !s.poslouchat_osloveni => off(
            about,
            crate::reply::Text(
                "poslouchám jen s drženou klávesou",
                "I listen only while the key is held",
            )
            .now(),
        ),
        Microphone::Works if silent < MUTE => {
            good(about, crate::reply::Text("slyším", "I can hear").now())
        }
        Microphone::Works => bad(
            about,
            crate::reply::Text(
                "je připojený, ale nejde z něj žádný zvuk",
                "it is connected, but no sound comes from it",
            )
            .now(),
            crate::reply::Text(
                "Nejspíš je ztlumený, zkontrolujte tlačítko na něm a nastavení zvuku ve Windows.",
                "It is probably muted, check its button and the sound settings in Windows.",
            )
            .now(),
        ),
        Microphone::Broken(e) => bad(
            about,
            e.now(),
            crate::reply::Text(
                "Připojte ho nebo ho ve Windows nastavte jako výchozí a povolte k němu přístup.",
                "Connect it, or set it as the default in Windows and allow access to it.",
            )
            .now(),
        ),
        Microphone::Off => off(
            about,
            crate::reply::Text("zatím neposlouchám", "I am not listening yet").now(),
        ),
    }
}

/// Probudí místní model a počká, až se rozhodne, jestli se načte.
async fn load(router: &Router) {
    if !router.is_enabled() {
        return;
    }
    let start = Instant::now();
    router.wake();
    while router.phase() == Phase::Loading && start.elapsed() < LOADING {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn model(s: &Settings, router: &Router) -> Finding {
    let about = crate::reply::Text("Místní model", "Local model").now();
    if !router.is_enabled() {
        return off(
            about,
            crate::reply::Text("vypnutý v nastavení", "turned off in settings").now(),
        );
    }
    match router.phase() {
        Phase::Ready if router.is_small() && !s.mistni_model_maly.is_empty() => {
            good(about, crate::reply::Text("běží menší, na větší teď není na kartě dost místa", "a smaller one is running, there is not enough room on the card for the larger one now").now())
        }
        Phase::Ready => good(about, crate::reply::Text("běží", "running").now()),
        // Ve hře nebo když kartu potřebuje jiný program, se schválně nenačítá.
        Phase::Off => off(about, crate::reply::Text("teď není v paměti karty", "it is not in the card memory now").now()),
        Phase::Loading | Phase::Failed => bad(
            about,
            crate::reply::Text("nejde načíst", "it cannot be loaded").now(),
            crate::reply::Text("Zavřete programy, které zabírají grafickou kartu, a zkuste to za minutu znovu.", "Close the programs that take up the graphics card and try again in a minute.").now(),
        ),
    }
}

/// Soubory modelů mohl někdo přesunout, pozná se to jinak až při použití.
fn files(s: &Settings) -> Finding {
    let about = crate::reply::Text("Soubory modelů", "Model files").now();
    let missing: Vec<&str> = [
        (
            crate::reply::Text("běžný model", "the regular model").now(),
            &s.mistni_model_soubor,
        ),
        (
            crate::reply::Text("program pro modely", "the model server").now(),
            &s.mistni_model_server,
        ),
        (
            crate::reply::Text("popis obrázků", "picture description").now(),
            &s.mistni_model_obraz,
        ),
        (
            crate::reply::Text("menší model", "the smaller model").now(),
            &s.mistni_model_maly,
        ),
        (
            crate::reply::Text("vývoj", "development").now(),
            &s.mistni_model_vyvoj,
        ),
        (
            crate::reply::Text("čtení skenů", "reading scans").now(),
            &s.cteni_model,
        ),
        (
            crate::reply::Text("čtení skenů", "reading scans").now(),
            &s.cteni_obraz,
        ),
        (
            crate::reply::Text("klikání", "clicking").now(),
            &s.klikani_model,
        ),
        (
            crate::reply::Text("klikání", "clicking").now(),
            &s.klikani_obraz,
        ),
        (
            crate::reply::Text("překlady", "translations").now(),
            &s.preklad_model,
        ),
        (
            crate::reply::Text("hledání podle významu", "search by meaning").now(),
            &s.hledani_model,
        ),
        (
            crate::reply::Text("kreslení", "drawing").now(),
            &s.obrazky_program,
        ),
        (
            crate::reply::Text("kreslení", "drawing").now(),
            &s.obrazky_slozka,
        ),
        (
            crate::reply::Text("úpravy obrázků", "picture editing").now(),
            &s.obrazky_upravy,
        ),
    ]
    .into_iter()
    .filter(|(_, path)| !path.is_empty() && !Path::new(path).exists())
    .map(|(name, _)| name)
    .collect();
    if missing.is_empty() {
        return good(
            about,
            crate::reply::Text("všechny na svém místě", "all in place").now(),
        );
    }
    let mut names = missing;
    names.dedup();
    bad(
        about,
        crate::say!("chybí {}", "missing: {}", names.join(", ")),
        crate::reply::Text(
            "Připojte disk, na kterém jsou, nebo v nastavení opravte cestu.",
            "Connect the drive they are on, or fix the path in settings.",
        )
        .now(),
    )
}

fn phone(s: &Settings, phones: &Phones) -> Finding {
    let about = crate::reply::Text("Telefon", "Phone").now();
    if !s.telefon {
        return off(
            about,
            crate::reply::Text("spojení je vypnuté", "the connection is off").now(),
        );
    }
    if let Some(e) = phones.problem() {
        return bad(
            about,
            e,
            crate::reply::Text("Port nejspíš drží jiný program, v nastavení telefonu zvolte jiný.", "Another program is probably holding the port, choose another one in the phone settings.").now(),
        );
    }
    let away = s.telefon_mimo_domov && crate::vpn::find().is_none();
    match phones.list().len() {
        0 => off(about, crate::reply::Text("žádný není spárovaný", "none is paired").now()),
        _ if away => bad(
            about,
            crate::reply::Text("doma funguje, ale mimo domov se nepřipojí, VPN na počítači neběží", "it works at home, but will not connect away from home, the VPN is not running on the computer").now(),
            crate::reply::Text("Zapněte ji, nebo v Přehledu vypněte „I mimo domov“.", "Turn it on, or turn off “Away from home too” in Overview.").now(),
        ),
        _ if let crate::tunnel::State::Failed(e) = phones.tunnel() => bad(
            about,
            crate::say!("doma funguje, ale z internetu ne: {e}", "it works at home, but not from the internet: {e}"),
            crate::reply::Text("Zkontrolujte na počítači Tailscale, nebo v Přehledu vypněte „Z internetu bez VPN“.", "Check Tailscale on the computer, or turn off “From the internet without a VPN” in Overview.").now(),
        ),
        _ if let crate::tunnel::State::Allow(_) = phones.tunnel() => bad(
            about,
            crate::reply::Text("doma funguje, z internetu ještě ne, Funnel není povolený", "it works at home, not from the internet yet, Funnel is not allowed").now(),
            crate::reply::Text("V Přehledu u telefonu klikněte na „Povolit Funnel“.", "In Overview, next to the phone, click “Allow Funnel”.").now(),
        ),
        n => good(
            about,
            crate::say!("spojení je zapnuté, spárovaných telefonů: {n}", "the connection is on, paired phones: {n}"),
        ),
    }
}

fn calendar(is_set: bool, status: &Progress) -> Finding {
    let about = crate::reply::Text("Kalendář z Protonu", "Proton Calendar").now();
    match status {
        _ if !is_set => off(about, crate::reply::Text("nepřipojený", "not connected").now()),
        Progress::Failed(e) => bad(
            about,
            e,
            crate::reply::Text("Události ze zálohy zůstávají. Jestli jste odkaz v Protonu zrušili, vložte v Přehledu nový.", "Events from the backup remain. If you cancelled the link in Proton, paste a new one in Overview.").now(),
        ),
        Progress::Idle => good(about, crate::reply::Text("připojený", "connected").now()),
        status => good(about, status.said()),
    }
}

/// Písmeno, volné a celkové bajty každého disku.
fn disks(all: impl Iterator<Item = (char, u64, u64)>) -> Finding {
    let low: Vec<String> = all
        .filter(|(_, free, total)| *free < 10 * GB && free * 20 < *total)
        .map(|(letter, free, _)| {
            crate::say!(
                "na disku {letter} zbývá {} GB",
                "{} GB left on drive {letter}",
                free / GB
            )
        })
        .collect();
    if low.is_empty() {
        return good(
            crate::reply::Text("Místo na discích", "Disk space").now(),
            crate::reply::Text("stačí", "enough").now(),
        );
    }
    bad(
        crate::reply::Text("Místo na discích", "Disk space").now(),
        low.join(", "),
        crate::reply::Text(
            "Uvolněte místo, jinak se nemusí uložit záloha ani obrázky.",
            "Free up some space, otherwise the backup and pictures may not be saved.",
        )
        .now(),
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
        0 => {
            return crate::reply::Text(
                "Prošla jsem všechno a funguju, jak mám.",
                "I checked everything and I work as I should.",
            )
            .now()
            .into();
        }
        1 => crate::reply::Text("Jedna věc nefunguje.", "One thing is not working.")
            .now()
            .to_string(),
        n @ 2..=4 => crate::say!("{n} věci nefungují.", "{n} things are not working."),
        n => crate::say!("{n} věcí nefunguje.", "{n} things are not working."),
    };
    let mut said = count;
    for (f, advice) in wrong.iter().take(MOST) {
        said += &format!(" {}: {}. {advice}", f.about, f.text.trim_end_matches('.'));
    }
    if wrong.len() > MOST {
        said += crate::reply::Text(
            " Zbytek najdete v okně.",
            " You will find the rest in the window.",
        )
        .now();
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
        let broken = Microphone::Broken(crate::reply::Later::new(|| {
            crate::say!("žádný není připojený", "none is connected")
        }));
        // Důvod z vlákna na pozadí zazní řečí prověrky.
        let english =
            crate::reply::within(crate::reply::Lang::En, || microphone(&s, &broken, moment));
        assert_eq!(english.text, "none is connected");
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

        let downloaded = Progress::Downloaded {
            at: "10:00".into(),
            count: 3,
        };
        assert!(!is_bad(calendar(false, &Progress::Idle)));
        assert!(!is_bad(calendar(true, &downloaded)));
        let failed = calendar(true, &Progress::Failed("Proton není dostupný".into()));
        assert_eq!(failed.text, "Proton není dostupný");
        assert!(is_bad(failed));
        assert!(!is_bad(disks([('Z', 23 * GB, 500 * GB)].into_iter())));
        assert!(!is_bad(disks([('D', 8 * GB, 100 * GB)].into_iter())));
        assert!(is_bad(disks([('Z', 3 * GB, 500 * GB)].into_iter())));
    }

    #[tokio::test]
    async fn everything_is_checked_at_once() {
        let (tools, _) = crate::tools::tests::fake_tools("kontrola");
        let [all, english] = run(Parts {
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
            claude: Some(Err(crate::reply::Later::new(|| "internet nejde".into()))),
        })
        .await;
        let text = written(&all);
        // Poznámka v okně má obě řeči, i když prověrka běžela v jedné.
        let english = written(&english);
        assert!(
            english.contains("– Proton Mail: not connected"),
            "{english}"
        );
        assert!(text.contains("✗ Claude: internet nejde"), "{text}");
        assert!(text.contains("– Pošta z Protonu: nepřipojená"), "{text}");
        assert!(all.len() >= 9, "{text}");
    }
}
