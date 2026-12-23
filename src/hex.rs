//! Hlasový vstup přes běžící aplikaci Hex a její příkazovou řádku.
//!
//! `hex dictation stop --print` vrátí přepis na stdout místo vložení do okna.

use std::{
    path::PathBuf,
    process::{Command, Output},
};

use anyhow::{Context, Result, bail};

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

    pub fn check(&self) -> Result<()> {
        ok(&self.run(&["status"])?)
    }

    pub fn start(&self) -> Result<()> {
        ok(&self.run(&["dictation", "start"])?)
    }

    /// Ukončí nahrávání a vrátí přepis. `None`, když nebyla slyšet řeč.
    pub fn stop(&self) -> Result<Option<String>> {
        let out = self.run(&["dictation", "stop", "--print"])?;
        if out.status.code() == Some(4) {
            return Ok(None);
        }
        ok(&out)?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!text.is_empty()).then_some(text))
    }

    fn run(&self, args: &[&str]) -> Result<Output> {
        Command::new(&self.exe).args(args).output().with_context(|| {
            format!("Hex nejde spustit ({}). Je nainstalovaný?", self.exe.display())
        })
    }
}

fn ok(out: &Output) -> Result<()> {
    match out.status.code() {
        Some(0) => Ok(()),
        Some(3) => bail!("Hex neběží, nejdřív ho spusťte"),
        code => bail!(
            "Hex skončil s kódem {}: {}",
            code.map_or("?".into(), |c| c.to_string()),
            String::from_utf8_lossy(&out.stderr).trim()
        ),
    }
}
