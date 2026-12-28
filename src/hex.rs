//! Hlasový vstup přes běžící aplikaci Hex a její příkazovou řádku.
//!
//! `hex dictation stop --print` vrátí přepis na stdout místo vložení do okna.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread::sleep,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};

use crate::{input::PushToTalk, shell};

/// Kód, kterým příkazová řádka Hexu říká, že aplikace neběží.
const NOT_RUNNING: i32 = 3;
/// Jak dlouho se čeká na přepis a jak dlouho na cokoli ostatního. Zamrzlý Hex by jinak Lunu
/// ohlušil, zatímco zvuk z mikrofonu by se dál hromadil.
const WRITING: Duration = Duration::from_secs(60);
const ANSWER: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Voice {
    /// Uživatel stiskl klávesu a začíná mluvit.
    KeyDown,
    /// Zaznělo jen „Luno“, povel teprve přijde.
    Called,
    Transcribing,
    /// Takhle věta zatím zní, uživatel ale možná ještě nedomluvil. Dá se podle ní jen chystat.
    Likely(String),
    Text(String),
    /// Věta bez oslovení uprostřed rozhovoru. Může navazovat na předchozí.
    More(String),
    Silence,
    Failed(String),
}

/// Nahrává, dokud je klávesa dole. Skončí, až `on` vrátí `false`.
///
/// `anonymous`: diktování přes Hex by větu nechalo v jeho historii, proto se nahraje tady
/// a Hex ji jen přepíše.
pub fn listen(
    hex: &Hex,
    key: impl Fn() -> Option<PushToTalk>,
    anonymous: impl Fn() -> bool,
    mut on: impl FnMut(Voice) -> bool,
) {
    let pause = || sleep(Duration::from_millis(10));
    loop {
        // Klávesa se může v nastavení změnit, proto se zjišťuje pokaždé znovu.
        let key = loop {
            match key() {
                Some(key) if key.is_down() => break key,
                _ => pause(),
            }
        };
        if !on(Voice::KeyDown) {
            return;
        }
        let own = anonymous();
        let started = if own {
            crate::wake::Recording::start().map(Some)
        } else {
            hex.start().map(|()| None)
        };
        while key.is_down() {
            pause();
        }
        let heard = match started {
            Err(e) => Voice::Failed(format!("{e:#}")),
            Ok(recording) => {
                on(Voice::Transcribing);
                let text = match recording {
                    Some(recording) => recording.transcribe(hex),
                    None => hex.stop(),
                };
                match text {
                    Ok(Some(text)) => Voice::Text(text),
                    Ok(None) => Voice::Silence,
                    Err(e) => Voice::Failed(format!("{e:#}")),
                }
            }
        };
        if !on(heard) {
            return;
        }
    }
}

#[derive(Clone)]
pub struct Hex {
    exe: PathBuf,
}

impl Hex {
    /// Bez zadané cesty zkusí správce instalací Hexu a pak PATH.
    pub fn new(exe: Option<PathBuf>) -> Self {
        let exe = exe.unwrap_or_else(|| {
            // Konzolový program se na Windows jmenuje hex.com; `hex` by Rust hledal jen jako .exe.
            std::env::var_os("APPDATA")
                .map(|dir| PathBuf::from(dir).join(r"hex\bin\hex.com"))
                .filter(|path| path.exists())
                .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "hex.com" } else { "hex" }))
        });
        Self { exe }
    }

    /// Ověří, že Hex běží, má stažený model a poslouchá.
    pub fn check(&self) -> Result<()> {
        let out = self.run(&["status", "--json"])?;
        ok(&out)?;
        check_status(&serde_json::from_slice(&out.stdout).context(crate::say!(
            "nečekaná odpověď Hexu",
            "unexpected answer from Hex"
        ))?)
    }

    pub fn is_installed(&self) -> bool {
        self.run(&["--version"])
            .is_ok_and(|out| out.status.success())
    }

    /// Má stažený model řeči, který je v něm vybraný?
    pub fn has_model(&self) -> Result<bool> {
        let out = self.run(&["status", "--json"])?;
        ok(&out)?;
        let status: serde_json::Value = serde_json::from_slice(&out.stdout).context(
            crate::say!("nečekaná odpověď Hexu", "unexpected answer from Hex"),
        )?;
        Ok(status["model"]["installed"] != false)
    }

    /// Stáhne model řeči a přepne na něj. Trvá to podle rychlosti internetu.
    pub fn get_model(&self, model: &str) -> Result<()> {
        ok(&self.wait(&["model", "install", model], Duration::MAX)?)
    }

    /// Je vypnutý, i když nainstalovaný?
    pub fn is_off(&self) -> bool {
        let status = self.run(&["status", "--json"]);
        status.is_ok_and(|out| out.status.code() == Some(NOT_RUNNING))
    }

    /// Spustí Hex a počká, až začne odpovídat.
    pub fn open(&self) -> Result<()> {
        // Spuštěný Hex by zděděný výstup držel otevřený a čekalo by se na jeho konec.
        let status = Command::new(&self.exe)
            .arg("start")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context(crate::say!("Hex nejde spustit", "Hex cannot be started"))?;
        ensure!(
            status.success(),
            crate::say!(
                "Hex se nepodařilo spustit ({status})",
                "Hex could not be started ({status})"
            )
        );
        Ok(())
    }

    pub fn start(&self) -> Result<()> {
        ok(&self.run(&["dictation", "start"])?)
    }

    /// Ukončí nahrávání a vrátí přepis. `None`, když nebyla slyšet řeč.
    pub fn stop(&self) -> Result<Option<String>> {
        let out = self.wait(&["dictation", "stop", "--print"], WRITING)?;
        if out.status.code() == Some(4) {
            return Ok(None);
        }
        ok(&out)?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!text.is_empty()).then_some(text))
    }

    /// Nahrává nebo přepisuje právě něco pro jinou aplikaci?
    pub fn is_busy(&self) -> bool {
        let status = self
            .run(&["status", "--json"])
            .ok()
            .and_then(|out| serde_json::from_slice::<serde_json::Value>(&out.stdout).ok());
        status.is_some_and(|s| s["capture"]["state"] != "idle" || s["capture"]["pending_jobs"] != 0)
    }

    /// Přepíše zvukový soubor. `None`, když v něm není řeč.
    pub fn transcribe(&self, file: &Path) -> Result<Option<String>> {
        let file = file.as_os_str();
        let args = ["transcribe", "--language", "cs"].map(OsStr::new);
        let out = self.wait(&[&args[..], &[file]].concat(), WRITING)?;
        if out.status.code() == Some(4) {
            return Ok(None);
        }
        ok(&out)?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!text.is_empty()).then_some(text))
    }

    /// Napoví modelu řeči výrazy z profilu. Už přidané výrazy ničemu nevadí.
    pub fn teach(&self, terms: &[String]) -> Result<()> {
        for term in terms {
            ok(&self.run(&["vocabulary", "add", term])?)
                .with_context(|| crate::say!("výraz „{term}“", "the term “{term}”"))?;
        }
        ok(&self.run(&["settings", "set", "vocabulary_boost", "strong"])?)
    }

    fn run(&self, args: &[&str]) -> Result<Output> {
        self.wait(args, ANSWER)
    }

    fn wait(&self, args: &[impl AsRef<OsStr>], limit: Duration) -> Result<Output> {
        shell::finish(Command::new(&self.exe).args(args), limit)
            .with_context(|| {
                crate::say!(
                    "Hex nejde spustit ({}). Je nainstalovaný?",
                    "Hex cannot be started ({}). Is it installed?",
                    self.exe.display()
                )
            })?
            .context(crate::say!(
                "Hex neodpovídá, zkuste ho ukončit a znovu spustit",
                "Hex is not responding, try closing it and starting it again"
            ))
    }
}

fn check_status(status: &serde_json::Value) -> Result<()> {
    let model = &status["model"];
    if model["installed"] == false {
        bail!(crate::say!(
            "Hex ještě nemá stažený model řeči {}",
            "Hex has not downloaded the speech model {} yet",
            model["name"].as_str().unwrap_or("?")
        ));
    }
    if status["listener"]["running"] == false {
        bail!(crate::say!(
            "Hex neposlouchá, zapněte ho v jeho okně nebo u hodin",
            "Hex is not listening, turn it on in its window or in the tray"
        ));
    }
    Ok(())
}

fn ok(out: &Output) -> Result<()> {
    match out.status.code() {
        Some(0) => Ok(()),
        Some(NOT_RUNNING) => bail!(crate::say!(
            "Hex neběží, nejdřív ho spusťte",
            "Hex is not running, start it first"
        )),
        code => bail!(crate::say!(
            "Hex skončil s kódem {}: {}",
            "Hex ended with code {}: {}",
            code.map_or("?".into(), |c| c.to_string()),
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::check_status;
    use serde_json::json;

    #[test]
    fn reports_why_hex_is_not_ready() {
        let status = |installed, running| json!({"model": {"name": "Parakeet v3", "installed": installed}, "listener": {"running": running}});
        assert!(check_status(&status(true, true)).is_ok());
        assert!(
            check_status(&status(false, false))
                .unwrap_err()
                .to_string()
                .contains("model")
        );
        assert!(
            check_status(&status(true, false))
                .unwrap_err()
                .to_string()
                .contains("neposlouchá")
        );
    }
}
