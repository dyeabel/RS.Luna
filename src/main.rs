mod game;

use std::{path::PathBuf, sync::Arc};

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use jarvis::{
    assistant::{Assistant, read_lines, read_voice},
    brain::{self, Brain},
    device,
    games::Games,
    hex::Hex,
    hud::{Hud, State},
    input::is_fullscreen,
    memory::Memory,
    notes::Notes,
    profile::Profile,
    router::{Router, Talk},
    settings::Store,
    speech::{self, Speaker},
    spending::Spending,
    tools::Tools,
    tray,
};

/// Jarvis: hlasový asistent a povely pro hry
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Asistent: rozhovor, ovládání počítače, paměť a povely her ze složky profily
    Asistent(Assist),
    /// Ukáže, co by místní model udělal s větami ze vstupu, nic neprovede
    Model {
        /// Složka s nastavením asistenta
        #[arg(long, default_value = "data")]
        data: PathBuf,
    },
    /// Namluví text do souboru WAV hlasem z nastavení
    Hlas {
        text: String,
        soubor: PathBuf,
        /// Složka s nastavením asistenta
        #[arg(long, default_value = "data")]
        data: PathBuf,
    },
    /// Hra: poslouchá přes Hex, dokud držíte klávesu
    Poslouchej(game::Listen),
    /// Hra: povely psané na klávesnici, bez mikrofonu
    Text {
        profil: PathBuf,
        /// Opravdu stisknout klávesy; po každém povelu počká, až přepnete do hry
        #[arg(long)]
        stiskni: bool,
    },
    /// Hra: zkontroluje profil a vypíše povely
    Zkontroluj { profil: PathBuf },
    /// Hra: přidá fráze z profilu do slovníku Hexu, aby je líp rozpoznal
    Slovnik {
        profil: PathBuf,
        /// Cesta k hex.com, pokud ho Jarvis nenajde sám
        #[arg(long)]
        hex: Option<PathBuf>,
    },
}

#[derive(Args)]
struct Assist {
    /// Psát místo mluvení
    #[arg(long)]
    text: bool,
    /// Odpovědi jen vypisovat, nečíst nahlas
    #[arg(long)]
    potichu: bool,
    /// Bez ukazatele v rohu obrazovky
    #[arg(long)]
    bez_hudu: bool,
    /// Složka s nastavením a pamětí asistenta
    #[arg(long, default_value = "data")]
    data: PathBuf,
    /// Složka s profily her
    #[arg(long, default_value = "profily")]
    profily: PathBuf,
    /// Cesta k hex.com, pokud ho Jarvis nenajde sám
    #[arg(long)]
    hex: Option<PathBuf>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Cmd::Asistent(args) => assistant(args)?,
        Cmd::Model { data } => {
            let router = Router::new(Store::open(&data.join("nastaveni.toml"))?, || false);
            let talk = Talk {
                history: Vec::new(),
                facts: Memory::open(data.join("pamet.txt"))?.facts(),
            };
            tokio::runtime::Runtime::new()?.block_on(async {
                for line in std::io::stdin().lines() {
                    let line = line?;
                    println!("{line}\t{:?}", router.decide(&line, &talk).await);
                }
                anyhow::Ok(())
            })?;
        }
        Cmd::Hlas { text, soubor, data } => {
            let store = Store::open(&data.join("nastaveni.toml"))?;
            std::fs::write(soubor, speech::to_wav(&store, &text)?)?;
        }
        Cmd::Poslouchej(args) => game::listen(args)?,
        Cmd::Text { profil, stiskni } => game::text(&profil, stiskni)?,
        Cmd::Zkontroluj { profil } => game::print_profile(&Profile::load(&profil)?),
        Cmd::Slovnik { profil, hex } => {
            let terms = Profile::load(&profil)?.vocabulary();
            Hex::new(hex).teach(&terms)?;
            println!(
                "Do slovníku Hexu přidáno {} výrazů, síla nápovědy: strong.",
                terms.len()
            );
        }
    }
    Ok(())
}

fn assistant(args: Assist) -> Result<()> {
    let store = Store::open(&args.data.join("nastaveni.toml"))?;
    let memory = Memory::open(args.data.join("pamet.txt"))?;
    let spending = Spending::open(args.data.join("utrata.json"))?;
    let tools = Arc::new(Tools::new(
        Box::new(device::Windows),
        memory,
        Notes::new(args.data.join("poznamky.txt")),
    ));
    let apps = Arc::clone(&tools);
    std::thread::spawn(move || apps.load_apps());

    let games = Games::new(args.profily, store.clone());
    let in_front = games.clone();
    let router = Router::new(store.clone(), move || {
        is_fullscreen() || in_front.playing().is_some()
    });
    let client = anthropic::Client::from_env();
    let brain = match client.clone() {
        Ok(client) => Some(Brain::new(
            client,
            store.clone(),
            spending.clone(),
            Arc::clone(&tools),
        )),
        Err(e) => {
            println!("! přihlášení ke Claude je špatně nastavené: {e}");
            None
        }
    };
    let speaker = if args.potichu {
        None
    } else {
        Speaker::start(store.clone())
            .inspect_err(|e| println!("! hlas nefunguje: {e:#}"))
            .ok()
    };
    // Vstup se ověří dřív, než se objeví HUD, který by tvrdil, že je Jarvis připravený.
    let (tx, inputs) = tokio::sync::mpsc::unbounded_channel();
    if args.text {
        println!("Pište, konec je Ctrl+Z a Enter.");
        read_lines(tx.clone());
    } else {
        let hex = Hex::new(args.hex);
        hex.check()?;
        println!(
            "Držte {} a mluvte, stiskem Jarvise i přerušíte. Konec je Ctrl+C.",
            store.get().klavesa
        );
        read_voice(hex, store.clone(), tx.clone());
    }
    println!("Nastavení je v nabídce ikony Jarvise u hodin.");
    let hud = if args.bez_hudu {
        Hud::off()
    } else {
        Hud::start(store.clone())
    };
    games.watch(hud.clone());
    tray::start(
        store.clone(),
        spending.clone(),
        router.clone(),
        games.clone(),
        hud.clone(),
        tx,
    );
    tokio::runtime::Runtime::new()?.block_on(async {
        // Hned po startu se pozná, jestli model funguje.
        router.wake();
        if let Ok(client) = client {
            let (hud, model) = (hud.clone(), store.get().model);
            tokio::spawn(async move {
                match brain::check(&client, &model).await {
                    Ok(()) => {
                        println!("Claude je připojený ({model}).");
                        hud.set(State::Done, "Jarvis je připravený");
                    }
                    Err(e) => {
                        println!("! {e}\n  Místní povely fungují i bez něj.");
                        hud.set(State::Error, &e.to_string());
                    }
                }
            });
        }
        Assistant::new(tools, brain, speaker, hud, store, spending, router, games)
            .run(inputs)
            .await
    })
}
