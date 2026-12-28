//! Příkazy pro povely ve hrách.

use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use clap::Args;
use luna::{
    engine::{Engine, Outcome},
    hex::{self, Hex, Voice},
    hud::{Hud, State},
    input::{PushToTalk, Sent, foreground_process, send_to_game},
    keys::parse_key,
    matcher::Intent,
    profile::Profile,
    settings::Store,
};

#[derive(Args)]
pub struct Listen {
    profil: PathBuf,
    /// Klávesa, kterou držíte při mluvení. V Hexu ani ve hře nesmí dělat nic jiného.
    #[arg(long, default_value = "RCtrl")]
    klavesa: String,
    /// Jen vypisovat, nic nestisknout
    #[arg(long)]
    nanecisto: bool,
    /// Bez ukazatele v rohu obrazovky
    #[arg(long)]
    bez_hudu: bool,
    /// Cesta k hex.com, pokud ho Luna nenajde sama
    #[arg(long)]
    hex: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    DryRun,
    Send,
    /// Povel přišel z terminálu, takže hra ještě není v popředí.
    WaitForGame,
}

// jen česky: příkazová řádka
pub fn print_profile(profile: &Profile) {
    println!("{} (okno: {})", profile.name, profile.processes.join(", "));
    for a in &profile.actions {
        let phrases: Vec<_> = a.phrases.iter().map(|p| p.text.as_str()).collect();
        let confirm = if a.confirm { "  [s potvrzením]" } else { "" };
        println!(
            "  {:<16} {:<14} {}{confirm}",
            a.label,
            a.keys_text,
            phrases.join(" | ")
        );
    }
}

pub fn text(path: &Path, send: bool) -> Result<()> {
    let mode = if send {
        Mode::WaitForGame
    } else {
        Mode::DryRun
    };
    let mut engine = Engine::new(Profile::load(path)?);
    print_profile(&engine.profile);
    println!("\nPište povely, konec je Ctrl+C.");
    let mut lines = std::io::stdin().lock().lines();
    loop {
        print!("> ");
        std::io::stdout().flush()?;
        let Some(line) = lines.next() else {
            return Ok(());
        };
        run_command(&mut engine, &line?, mode);
    }
}

// jen česky: příkazová řádka
pub fn listen(args: Listen) -> Result<()> {
    let mut engine = Engine::new(Profile::load(&args.profil)?);
    let key = parse_key(&args.klavesa)?;
    // Držená klávesa by se s kombinací smíchala, nebo by povel sám spustil nahrávání.
    if let Some(a) = engine
        .profile
        .actions
        .iter()
        .find(|a| a.keys.contains(&key))
    {
        bail!(
            "klávesu {} používá povel „{}“, zvolte jinou přes --klavesa",
            args.klavesa,
            a.label
        );
    }
    PushToTalk::new(key)?;
    let hex = Hex::new(args.hex);
    hex.check()?;
    let hud = if args.bez_hudu {
        Hud::off()
    } else {
        Hud::start(Store::open(Path::new("data/nastaveni.toml"))?)
    };

    print_profile(&engine.profile);
    println!("\nDržte {} a mluvte. Konec je Ctrl+C.", args.klavesa);
    let mode = if args.nanecisto {
        Mode::DryRun
    } else {
        Mode::Send
    };
    hex::listen(
        &hex,
        || PushToTalk::new(key).ok(),
        || false,
        |voice| {
            let (state, shown) = match voice {
                Voice::KeyDown | Voice::Called => (State::Listening, String::new()),
                Voice::Transcribing => (State::Working, String::new()),
                Voice::Likely(_) => return true,
                Voice::Text(text) | Voice::More(text) => {
                    println!("„{text}“");
                    run_command(&mut engine, &text, mode)
                }
                Voice::Silence => {
                    println!("  nic jsem neslyšela");
                    (State::Idle, String::new())
                }
                Voice::Failed(e) => {
                    println!("! {e}");
                    (State::Error, e)
                }
            };
            hud.set(state, &shown);
            true
        },
    );
    Ok(())
}

fn wait_until(condition: impl Fn() -> bool) {
    while !condition() {
        sleep(Duration::from_millis(10));
    }
}

/// Provede povel, vypíše výsledek a vrátí, co má ukázat HUD.
// jen česky: příkazová řádka a ukazatel, část 8
fn run_command(engine: &mut Engine, text: &str, mode: Mode) -> (State, String) {
    let outcome = engine.handle(text, Instant::now());
    let label = |i: usize| engine.profile.actions[i].label.clone();
    match outcome {
        Outcome::Press(plan) => {
            let a = &engine.profile.actions[plan.action];
            let (name, what) = (a.label.clone(), format!("{} [{}]", a.label, a.keys_text));
            if mode == Mode::WaitForGame {
                println!("  přepněte do hry (10 s)…");
                let deadline = Instant::now() + Duration::from_secs(10);
                wait_until(|| {
                    Instant::now() > deadline
                        || foreground_process()
                            .is_some_and(|p| engine.profile.processes.contains(&p))
                });
            }
            let sent = match mode {
                Mode::DryRun => Ok(Sent::Yes),
                _ => send_to_game(&engine.profile, &a.keys, a.hold_ms),
            };
            match sent {
                Ok(Sent::Yes) => {
                    println!(
                        "✔ {what}{}",
                        if mode == Mode::DryRun {
                            " (nanečisto)"
                        } else {
                            ""
                        }
                    );
                    engine.done(&plan);
                    (State::Done, name)
                }
                Ok(Sent::WrongWindow(w)) => {
                    println!("✘ {what}: v popředí není hra, ale „{w}“. Nic jsem nestiskla.");
                    (State::Error, format!("{name}: v popředí není hra"))
                }
                Err(e) => {
                    println!("✘ {what}: {e:#}");
                    (State::Error, format!("{name}: {e:#}"))
                }
            }
        }
        Outcome::AlreadySet { action, on } => {
            let state = if on { "zapnuto" } else { "vypnuto" };
            println!(
                "= {}: stav už je „{state}“. Pokud ne, řekněte povel se slovem „znovu“.",
                label(action)
            );
            (State::Done, format!("{}: už je {state}", label(action)))
        }
        Outcome::NeedsConfirmation { action } => {
            println!(
                "? {}: opravdu? Řekněte „souhlasím“ nebo „ano“ (8 s).",
                label(action)
            );
            (State::Confirm, label(action))
        }
        Outcome::Cancelled => {
            println!("  dobře, nic nedělám");
            (State::Idle, String::new())
        }
        Outcome::Unsure(candidates) => {
            println!("? nejsem si jistá. Mysleli jste:");
            for c in candidates {
                let direction = match c.intent {
                    Intent::On => ", zapnout",
                    Intent::Off => ", vypnout",
                    Intent::Press => "",
                };
                println!(
                    "    „{}“ ({}{direction}, shoda {:.0} %)",
                    c.phrase,
                    label(c.action),
                    c.score * 100.0
                );
            }
            (State::Error, format!("Nejsem si jistý: {text}"))
        }
        Outcome::Unknown => {
            println!("  takový povel neznám");
            (State::Error, format!("Neznám: {text}"))
        }
    }
}
