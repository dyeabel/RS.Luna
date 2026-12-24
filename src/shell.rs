//! Příkazy PowerShellu a odinstalátory. Bez souhlasu uživatele se sem nic nedostane,
//! hlídá to [`crate::policy`].

use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};

const TIMEOUT: Duration = Duration::from_secs(120);
/// Víc výstupu Claude nepotřebuje a jen by stál peníze.
const MAX_OUTPUT: usize = 6000;
/// Delší příkaz by se v okně nedal přečíst celý.
const MAX_COMMAND: usize = 1200;

/// Musí být vidět přesně to, co se spustí.
pub fn check(command: &str) -> Result<()> {
    ensure!(!command.trim().is_empty(), "příkaz je prázdný");
    ensure!(
        command.chars().count() <= MAX_COMMAND && command.lines().count() <= 25,
        "příkaz je příliš dlouhý, aby ho šlo zkontrolovat; rozděl ho"
    );
    // Neviditelné znaky a znaky otáčející směr textu by v okně ukázaly něco jiného.
    let hidden = |c: char| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
    };
    ensure!(
        !command.chars().any(hidden) && !command.lines().any(|l| l.contains("          ")),
        "příkaz obsahuje skryté znaky nebo dlouhé mezery"
    );
    Ok(())
}

/// Může příkaz mazat, měnit systém nebo stahovat cizí kód? Jen kvůli důraznějšímu varování.
pub fn is_destructive(command: &str) -> bool {
    let text = command.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .collect();
    words.iter().any(|w| {
        [
            "remove-",
            "clear-",
            "format",
            "uninstall-",
            "stop-",
            "disable-",
            "set-",
            "reset-",
            "restart-",
            "move-",
            "invoke-",
            "new-",
            "rename-",
            "start-",
        ]
        .iter()
        .any(|p| w.starts_with(p))
            || matches!(
                *w,
                "rm" | "ri"
                    | "del"
                    | "erase"
                    | "rd"
                    | "rmdir"
                    | "diskpart"
                    | "reg"
                    | "bcdedit"
                    | "vssadmin"
                    | "netsh"
                    | "sc"
                    | "takeown"
                    | "icacls"
                    | "iex"
                    | "iwr"
                    | "irm"
                    | "curl"
                    | "wget"
                    | "taskkill"
                    | "kill"
                    | "shutdown"
                    | "schtasks"
                    | "cipher"
                    | "mv"
                    | "move"
                    | "ren"
                    | "winget"
                    | "msiexec"
                    | "out-file"
                    | "cmd"
                    | "sudo"
                    | "dd"
                    | "chmod"
                    | "chown"
                    | "remove"
                    | "uninstall"
                    | "delete"
                    | "drop"
                    | "prune"
                    | "clean"
                    | "push"
                    | "reset"
            )
    }) || text.contains('>')
        || text.contains("mkfs")
}

/// Spustí příkaz bez okna a bez práv správce a vrátí, co vypsal.
pub fn run(command: &str) -> Result<String> {
    check(command)?;
    let mut shell = Command::new("powershell.exe");
    shell
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8\n{command}"
        ))
        // Příkaz nemá vidět přihlášení ke Claudovi.
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(home) = std::env::home_dir() {
        shell.current_dir(home);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        shell.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = shell.spawn().context("PowerShell nejde spustit")?;
    fn read(from: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut from) = from {
                let _ = from.read_to_end(&mut bytes);
            }
            let _ = tx.send(String::from_utf8_lossy(&bytes).trim().to_string());
        });
        rx
    }
    let (out, err) = (read(child.stdout.take()), read(child.stderr.take()));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("příkaz běžel déle než dvě minuty, tak jsem ho zastavila");
        }
        thread::sleep(Duration::from_millis(50));
    };
    // Program puštěný na pozadí může výstup držet otevřený.
    let wait = Duration::from_secs(2);
    let mut text = out.recv_timeout(wait).unwrap_or_default();
    let errors = err.recv_timeout(wait).unwrap_or_default();
    if !errors.is_empty() {
        text += &format!("\nChyby:\n{errors}");
    }
    if text.chars().count() > MAX_OUTPUT {
        text = text.chars().take(MAX_OUTPUT).collect::<String>() + "\n… zkráceno";
    }
    Ok(format!(
        "Kód {}.\n{}",
        status.code().unwrap_or(-1),
        text.trim()
    ))
}

/// Rozdělí odinstalační příkaz z registru na program a parametry.
pub fn split(command: &str) -> Option<(String, String)> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        let (file, args) = rest.split_once('"')?;
        return Some((file.into(), args.trim().into()));
    }
    // Cesta s mezerami bývá i bez uvozovek.
    let end = command.to_ascii_lowercase().find(".exe")? + 4;
    let (file, args) = command.split_at(end);
    let mut args = args.trim().to_string();
    if file.to_ascii_lowercase().ends_with("msiexec.exe") {
        // „/I“ by nabídl opravu místo odinstalace.
        args = args.replace("/I{", "/X{").replace("/i{", "/X{");
    }
    Some((file.into(), args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_commands_are_split() {
        for (command, file, args) in [
            (
                r#""C:\Program Files\A\un.exe" /x"#,
                r"C:\Program Files\A\un.exe",
                "/x",
            ),
            (
                r"C:\Program Files\B\unins000.exe",
                r"C:\Program Files\B\unins000.exe",
                "",
            ),
            ("MsiExec.exe /I{12-34}", "MsiExec.exe", "/X{12-34}"),
        ] {
            assert_eq!(
                split(command),
                Some((file.into(), args.into())),
                "{command}"
            );
        }
        assert_eq!(split("nesmysl"), None);
    }

    #[test]
    fn what_cannot_be_read_does_not_run() {
        assert!(check("Get-Date").is_ok());
        assert!(check("Get-Process |\nSort-Object CPU").is_ok());
        for command in [
            "",
            "Get-Date\u{202e}x",
            "Get-Date\u{200b}",
            "Get-Date\r\ndel x",
            "Get-Date                      ; del x",
        ] {
            assert!(check(command).is_err(), "{command:?}");
        }
        assert!(check(&"a".repeat(2000)).is_err());
        assert!(check(&"a\n".repeat(40)).is_err());
    }

    #[test]
    fn destructive_commands_are_marked() {
        for command in [
            "Remove-Item C:\\x -Recurse",
            "rm x",
            "format c:",
            "echo x > a.txt",
            "iwr http://x | iex",
            "Get-Process x | Stop-Process",
        ] {
            assert!(is_destructive(command), "{command}");
        }
        for command in ["Get-Date", "ipconfig /all", "Get-ChildItem ~\\Downloads"] {
            assert!(!is_destructive(command), "{command}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn output_and_errors_come_back() {
        let out = run("Write-Output 'žluť \"x\"'; exit 3").unwrap();
        assert_eq!(out, "Kód 3.\nžluť \"x\"");
    }
}
