//! Cesta k Luně z internetu bez VPN a bez veřejné adresy: Tailscale Funnel. Tailscale jen
//! předává šifrované spojení, certifikát drží Luna a obsah nikdo po cestě nepřečte.
//!
//! Program běží, jen dokud běží Luna a uživatel to chce. Do nastavení Tailscale se nic
//! nezapisuje, takže s ním cesta zmizí.

use std::{convert::Infallible, path::PathBuf, process::Stdio, time::Duration};

use anyhow::{Context, Result, bail, ensure};

use crate::reply::Later;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::Command,
    sync::mpsc,
};

/// Port, na kterém je Luna z internetu vidět. Funnel jiné než 443, 8443 a 10000 neumí.
const PORT: u16 = 443;
const SIGN_IN: &str = "https://login.tailscale.com/";

#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Off,
    Opening,
    /// Funnel musí uživatel jednou povolit na této stránce.
    Allow(String),
    /// Jméno a port, na kterých je Luna vidět.
    Open(String),
    Failed(Later),
}

impl State {
    pub fn address(self) -> Option<String> {
        match self {
            Self::Open(address) => Some(address),
            _ => None,
        }
    }
}

fn program() -> Option<PathBuf> {
    let folder = std::env::var_os("ProgramFiles")?;
    let file = PathBuf::from(folder).join("Tailscale/tailscale.exe");
    file.is_file().then_some(file)
}

fn command(program: &PathBuf, args: &[&str]) -> Command {
    let mut command = std::process::Command::new(program);
    crate::watchdog::without_console(&mut command).args(args);
    let mut command = Command::from(command);
    command.stdin(Stdio::null()).kill_on_drop(true);
    command
}

/// Chyby spojení čte prověrka svou řečí, viz [`Later`].
fn later(say: impl Fn() -> String) -> Later {
    Later::new(say)
}

/// Jméno počítače, jak ho zná internet.
fn name(status: &Value) -> Result<String> {
    ensure!(
        status["BackendState"] == "Running",
        later(|| crate::say!(
            "Tailscale na počítači není přihlášený nebo je vypnutý",
            "Tailscale on the computer is not signed in or is turned off"
        ))
    );
    let name = status["Self"]["DNSName"].as_str().unwrap_or_default();
    let name = name.trim_end_matches('.').to_lowercase();
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    ensure!(
        name.contains('.') && name.chars().all(plain),
        later(|| crate::say!(
            "Tailscale nedal počítači jméno, zapněte v něm MagicDNS",
            "Tailscale gave the computer no name, turn on MagicDNS in it"
        ))
    );
    Ok(name)
}

/// Co znamená řádek, který program vypsal.
fn understand(line: &str, address: &str) -> Option<State> {
    let line = line.trim();
    if line.starts_with(SIGN_IN) {
        Some(State::Allow(line.into()))
    } else if line.starts_with("Available on the internet") {
        Some(State::Open(address.into()))
    } else {
        None
    }
}

fn read(from: impl AsyncRead + Unpin + Send + 'static, lines: mpsc::Sender<String>) {
    // bez odpovědi: drží spojení z internetu
    tokio::spawn(async move {
        let mut from = BufReader::new(from).lines();
        while let Ok(Some(line)) = from.next_line().await {
            if lines.send(line).await.is_err() {
                break;
            }
        }
    });
}

/// Vede spojení z internetu na `port` tohoto počítače. Vrátí se, jen když to přestane jít.
pub async fn open(port: u16, tell: impl Fn(State)) -> Result<Infallible> {
    let program = program().context(later(|| {
        crate::say!(
            "na počítači není Tailscale",
            "there is no Tailscale on the computer"
        )
    }))?;
    let status = command(&program, &["status", "--json"]).output();
    let status = tokio::time::timeout(Duration::from_secs(15), status)
        .await
        .context(later(|| {
            crate::say!("Tailscale neodpovídá", "Tailscale is not responding")
        }))??;
    let status = serde_json::from_slice(&status.stdout).context(later(|| {
        crate::say!(
            "Tailscale na počítači neběží",
            "Tailscale is not running on the computer"
        )
    }))?;
    let address = format!("{}:{PORT}", name(&status)?);

    let (from, to) = (format!("--tcp={PORT}"), format!("tcp://127.0.0.1:{port}"));
    let mut child = command(&program, &["funnel", "--proxy-protocol=1", &from, &to])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(later(|| {
            crate::say!("Tailscale nejde spustit", "Tailscale cannot be started")
        }))?;
    #[cfg(windows)]
    let job = child.raw_handle().map(|handle| {
        // SAFETY: handle patří `child`, který tu zůstává po celou dobu.
        crate::job::Job::with(unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(handle) })
    });
    #[cfg(windows)]
    let _job = match job {
        Some(Ok(job)) => job,
        // Kdyby Luna spadla, zůstala by cesta otevřená. To radši žádná.
        _ => bail!(later(|| crate::say!(
            "Tailscale nejde svázat s Lunou",
            "Tailscale cannot be tied to Luna"
        ))),
    };
    let (lines, mut said) = mpsc::channel(16);
    read(
        child.stdout.take().context(later(|| {
            crate::say!("chybí výstup", "the output is missing")
        }))?,
        lines.clone(),
    );
    read(
        child.stderr.take().context(later(|| {
            crate::say!("chybí výstup", "the output is missing")
        }))?,
        lines,
    );
    let mut last = String::new();
    while let Some(line) = said.recv().await {
        if let Some(state) = understand(&line, &address) {
            tell(state);
        }
        if !line.trim().is_empty() {
            last = line.trim().into();
        }
    }
    let _ = child.wait().await;
    bail!(later(|| crate::say!(
        "Tailscale Funnel skončil: {last}",
        "Tailscale Funnel ended: {last}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn output_of_tailscale_is_understood() {
        let address = "pc.tail1.ts.net:443";
        for (line, state) in [
            (
                "         https://login.tailscale.com/f/funnel?node=abc",
                Some(State::Allow(
                    "https://login.tailscale.com/f/funnel?node=abc".into(),
                )),
            ),
            (
                "Available on the internet:",
                Some(State::Open(address.into())),
            ),
            ("Funnel is not enabled on your tailnet.", None),
            ("https://zly.example.com/f/funnel", None),
            ("|--> tcp://127.0.0.1:47899", None),
        ] {
            assert_eq!(understand(line, address), state, "{line}");
        }
    }

    #[test]
    fn name_comes_only_from_running_tailscale() {
        let status =
            |state: &str, name: &str| json!({ "BackendState": state, "Self": { "DNSName": name } });
        assert_eq!(
            name(&status("Running", "PC.tail1.ts.net.")).unwrap(),
            "pc.tail1.ts.net"
        );
        for wrong in [
            status("NeedsLogin", "pc.tail1.ts.net."),
            status("Running", ""),
            status("Running", "pc&k=x.ts.net"),
            json!({}),
        ] {
            assert!(name(&wrong).is_err());
        }
    }
}
