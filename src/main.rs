use std::{
    io::{BufRead, Write},
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand};
use jarvis::{
    engine::{Engine, Outcome},
    hex::Hex,
    input::{PushToTalk, Sent, foreground_process, send_to_game},
    keys::parse_key,
    matcher::Intent,
    profile::Profile,
};

/// Jarvis: hlasové povely pro hry (prototyp)
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Zkontroluje profil a vypíše povely
    Zkontroluj { profil: PathBuf },
    /// Povely psané na klávesnici, bez mikrofonu
    Text {
        profil: PathBuf,
        /// Opravdu stisknout klávesy; po každém povelu počká, až přepnete do hry
        #[arg(long)]
        stiskni: bool,
    },
    /// Přidá fráze z profilu do slovníku Hexu, aby je líp rozpoznal
    Slovnik {
        profil: PathBuf,
        /// Cesta k hex.com, pokud ho Jarvis nenajde sám
        #[arg(long)]
        hex: Option<PathBuf>,
    },
    /// Poslouchá přes Hex, dokud držíte klávesu
    Poslouchej(Listen),
}

#[derive(Args)]
struct Listen {
    profil: PathBuf,
    /// Klávesa, kterou držíte při mluvení. V Hexu ani ve hře nesmí dělat nic jiného.
    #[arg(long, default_value = "RCtrl")]
    klavesa: String,
    /// Jen vypisovat, nic nestisknout
    #[arg(long)]
    nanecisto: bool,
    /// Cesta k hex.com, pokud ho Jarvis nenajde sám
    #[arg(long)]
    hex: Option<PathBuf>,
}

#[derive(Clone, Copy)]
enum Mode {
    DryRun,
    Send,
    /// Povel přišel z terminálu, takže hra ještě není v popředí.
    WaitForGame,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Cmd::Zkontroluj { profil } => print_profile(&Profile::load(&profil)?),
        Cmd::Text { profil, stiskni } => text_loop(
            profil,
            if stiskni {
                Mode::WaitForGame
            } else {
                Mode::DryRun
            },
        )?,
        Cmd::Slovnik { profil, hex } => {
            let terms = Profile::load(&profil)?.vocabulary();
            Hex::new(hex).teach(&terms)?;
            println!(
                "Do slovníku Hexu přidáno {} výrazů, síla nápovědy: strong.",
                terms.len()
            );
        }
        Cmd::Poslouchej(args) => listen(args)?,
    }
    Ok(())
}

fn print_profile(profile: &Profile) {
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

fn text_loop(path: PathBuf, mode: Mode) -> Result<()> {
    let mut engine = Engine::new(Profile::load(&path)?);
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

fn listen(args: Listen) -> Result<()> {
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
    let ptt = PushToTalk::new(key)?;
    let hex = Hex::new(args.hex);
    hex.check()?;

    print_profile(&engine.profile);
    println!("\nDržte {} a mluvte. Konec je Ctrl+C.", args.klavesa);
    let mode = if args.nanecisto {
        Mode::DryRun
    } else {
        Mode::Send
    };
    loop {
        wait_until(|| ptt.is_down());
        if let Err(e) = hex.start() {
            println!("! {e:#}");
            wait_until(|| !ptt.is_down());
            continue;
        }
        println!("● poslouchám");
        wait_until(|| !ptt.is_down());

        let released = Instant::now();
        match hex.stop() {
            Ok(Some(text)) => {
                println!("„{text}“ (přepis {} ms)", released.elapsed().as_millis());
                run_command(&mut engine, &text, mode);
            }
            Ok(None) => println!("  nic jsem neslyšel"),
            Err(e) => println!("! {e:#}"),
        }
    }
}

fn wait_until(condition: impl Fn() -> bool) {
    while !condition() {
        sleep(Duration::from_millis(10));
    }
}

fn run_command(engine: &mut Engine, text: &str, mode: Mode) {
    let outcome = engine.handle(text, Instant::now());
    let label = |i: usize| engine.profile.actions[i].label.as_str();
    match outcome {
        Outcome::Press(plan) => {
            let a = &engine.profile.actions[plan.action];
            let what = format!("{} [{}]", a.label, a.keys_text);
            if matches!(mode, Mode::WaitForGame) {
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
                    let note = if matches!(mode, Mode::DryRun) {
                        " (nanečisto)"
                    } else {
                        ""
                    };
                    println!("✔ {what}{note}");
                    engine.done(&plan);
                }
                Ok(Sent::WrongWindow(w)) => {
                    println!("✘ {what}: v popředí není hra, ale „{w}“. Nic jsem nestiskl.")
                }
                Err(e) => println!("✘ {what}: {e:#}"),
            }
        }
        Outcome::AlreadySet { action, on } => println!(
            "= {}: stav už je „{}“. Pokud ne, řekněte povel se slovem „znovu“.",
            label(action),
            if on { "zapnuto" } else { "vypnuto" }
        ),
        Outcome::NeedsConfirmation { action } => {
            println!(
                "? {}: opravdu? Řekněte „ano“ nebo „potvrzuji“ (8 s).",
                label(action)
            )
        }
        Outcome::Cancelled => println!("  dobře, nic nedělám"),
        Outcome::Unsure(candidates) => {
            println!("? nejsem si jistý. Mysleli jste:");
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
        }
        Outcome::Unknown => println!("  takový povel neznám"),
    }
}
