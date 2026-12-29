mod game;

use std::{path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use luna::{
    assistant::{Assistant, Input, read_lines, read_voice},
    autostart, backup,
    brain::{self, Brain},
    clock::Now,
    db::{self, Db},
    device,
    games::Games,
    gui::{self, Parts, Tab, Window},
    hex::{Hex, Voice},
    hud::{Hud, State},
    input::is_fullscreen,
    knowledge::Knowledge,
    learned::Learned,
    memory::Memory,
    notes::Notes,
    phone::{self, Phones},
    profile::Profile,
    reflection,
    reply::{Lang, Text, within},
    router::{Router, Talk},
    screen::{Element, Kind},
    settings::{self, Store},
    setup::{self, place},
    speech::{self, Speaker},
    spending::Spending,
    tools::Tools,
    tray, vault,
    wake::{self, Ear},
    watchdog,
};

/// Luna: hlasová asistentka a povely pro hry
#[derive(Parser)]
struct Cli {
    /// Bez příkazu se spustí asistent na pozadí a otevře svoje okno
    #[command(subcommand)]
    command: Option<Cmd>,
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
    /// Propojení s Claude Desktop, spouští ho Claude Desktop sám
    Mcp,
    /// Namluví text do souboru WAV hlasem z nastavení
    Hlas {
        text: String,
        soubor: PathBuf,
        /// Složka s nastavením asistenta
        #[arg(long, default_value = "data")]
        data: PathBuf,
    },
    /// Ukáže záchranný klíč k databázi. Když uložený klíč patří jinému účtu Windows, zeptá se na něj
    Klic {
        /// Složka s nastavením asistenta
        #[arg(long, default_value = "data")]
        data: PathBuf,
    },
    /// Vrátí paměť ze zálohy, dosavadní databázi odloží stranou
    Obnov {
        /// Složka jedné zálohy, jinak nejnovější
        zaloha: Option<PathBuf>,
        /// Složka s nastavením asistenta
        #[arg(long, default_value = "data")]
        data: PathBuf,
    },
    /// Průvodce celým nastavením. Zároveň nainstaluje Lunu, když ještě nainstalovaná není
    #[cfg(windows)]
    Pruvodce {
        /// Složka s nastavením asistenta
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Odinstaluje Lunu, na data a modely se zeptá
    #[cfg(windows)]
    Odinstaluj {
        /// Složka, ze které se Luna odinstaluje
        #[arg(long, hide = true)]
        odkud: Option<PathBuf>,
    },
    /// Ukáže, co by poslech na oslovení slyšel v nahrávkách WAV (16 bitů, mono)
    Usi { soubory: Vec<PathBuf> },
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
        /// Cesta k hex.com, pokud ho Luna nenajde sama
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
    /// Cesta k hex.com, pokud ho Luna nenajde sama
    #[arg(long)]
    hex: Option<PathBuf>,
    /// Spustit bez okna; chyby jsou v data/luna.log
    #[arg(long)]
    na_pozadi: bool,
    /// Běží na pozadí, okno se samo neotevírá
    #[arg(long, hide = true)]
    pockej: bool,
    /// Otevřít okno i při spuštění na pozadí
    #[arg(long, hide = true)]
    okno: bool,
    /// Jen hlídá Lunu na pozadí a po pádu ji spustí znovu
    #[arg(long, hide = true)]
    hlidej: bool,
    /// Proč Luna naposledy spadla
    #[arg(long, hide = true)]
    po_padu: Option<String>,
}

/// Spustí asistenta znovu bez okna konzole. Programy, které volá, pak okno také neukážou.
fn start_hidden(args: &Assist) -> Result<()> {
    std::fs::create_dir_all(&args.data)?;
    background(args, "--hlidej")?.spawn()?;
    Ok(())
}

/// Hlídač na pozadí. Zápis chyb nese jen chyby, co se dělo, je v databázi a jde to vypnout.
fn watch_over(args: &Assist) -> Result<()> {
    watchdog::run(&args.data, |log, why| {
        let mut command = background(args, "--pockej")?;
        if let Some(why) = why {
            command.arg("--po-padu").arg(why);
        }
        Ok(command.stderr(log).spawn()?)
    })
}

/// Stejný Luna bez okna konzole, v dané roli.
fn background(args: &Assist, role: &str) -> Result<std::process::Command> {
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command
        .args(["asistent", role, "--data"])
        .arg(&args.data)
        .arg("--profily")
        .arg(&args.profily)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    for (flag, on) in [
        ("--potichu", args.potichu),
        ("--bez-hudu", args.bez_hudu),
        // Po pádu se okno samo otevírat nemá.
        ("--okno", args.okno && args.po_padu.is_none()),
    ] {
        if on {
            command.arg(flag);
        }
    }
    if let Some(hex) = &args.hex {
        command.arg("--hex").arg(hex);
    }
    watchdog::without_console(&mut command);
    Ok(command)
}

/// Spuštění dvojklikem. Data nejsou vedle programu, ale v některé složce nad ním.
fn start_from_icon() -> Result<()> {
    let program = std::env::current_exe()?;
    let here = std::env::current_dir()?;
    let home = std::iter::once(here.as_path())
        .chain(program.ancestors().skip(1))
        .find(|dir| dir.join("data/nastaveni.toml").is_file() || dir.join("profily").is_dir());
    // Stažený soubor nemá kolem sebe nic, co by k Luně patřilo. Nabídne se k instalaci.
    #[cfg(windows)]
    if home.is_none() || setup::is_installer(&program) {
        return in_window(&default_data(), install);
    }
    #[cfg(windows)]
    if let Some(home) = home.filter(|h| setup::is_unfinished(&h.join("data"))) {
        let data = home.join("data");
        return in_window(&data, || wizard(&data));
    }
    let home = home.unwrap_or(&here);
    assistant(Assist {
        text: false,
        potichu: false,
        bez_hudu: false,
        data: home.join("data"),
        profily: home.join("profily"),
        hex: None,
        na_pozadi: true,
        pockej: false,
        okno: true,
        hlidej: false,
        po_padu: None,
    })
}

/// Jazyk aplikace podle složky s daty, i když v ní nastavení ještě není.
fn language(data: &std::path::Path) -> Lang {
    settings::language(&data.join("nastaveni.toml"))
}

/// Otevře nastavení. Nově založené si hned zapíše jazyk, aby se s Windows už neměnil.
fn open_settings(data: &std::path::Path) -> Result<Store> {
    let file = data.join("nastaveni.toml");
    let (is_new, jazyk) = (!file.exists(), settings::language(&file));
    let store = Store::open(&file)?;
    if is_new {
        store.change(|s| s.jazyk = jazyk)?;
    }
    Ok(store)
}

/// Průvodce bez konzole, v jazyce aplikace podle složky s daty. Co se nepovede, ukáže okno
/// Windows.
#[cfg(windows)]
fn in_window(data: &std::path::Path, work: impl FnOnce() -> Result<()>) -> Result<()> {
    if std::env::var_os(setup::HIDDEN).is_none() {
        // Skrytou konzoli pak zdědí i Hex a ostatní pomocníci, jinak by jejich okna problikávala.
        let mut again = std::process::Command::new(std::env::current_exe()?);
        again
            .args(std::env::args_os().skip(1))
            .env(setup::HIDDEN, "1");
        watchdog::without_console(&mut again).spawn()?;
        return Ok(());
    }
    within(language(data), || {
        let done = work();
        if let Err(e) = &done {
            tray::startup_failed(&format!("{e:#}"));
        }
        done
    })
}

/// Složka s daty nainstalované Luny, jinak místo, kam se nainstaluje.
#[cfg(windows)]
fn default_data() -> PathBuf {
    let home = place::installed().unwrap_or_else(place::default_home);
    home.join("data")
}

#[cfg(windows)]
fn install() -> Result<()> {
    let home = place::installed().unwrap_or_else(place::default_home);
    let data = home.join("data");
    gui::wizard::open(gui::wizard::Start {
        language: language(&data),
        data,
        home,
        installs: true,
    })
}

/// Průvodce Lunou, která už na místě je.
#[cfg(windows)]
fn wizard(data: &std::path::Path) -> Result<()> {
    let data = std::path::absolute(data)?;
    gui::wizard::open(gui::wizard::Start {
        home: data
            .parent()
            .with_context(|| {
                let missing = Text(
                    "složka s daty nikam nepatří",
                    "the data folder is not inside any folder",
                );
                within(language(&data), || missing.now())
            })?
            .into(),
        language: language(&data),
        data,
        installs: false,
    })
}

fn main() -> Result<()> {
    let command = match Cli::parse().command {
        Some(command) => command,
        None => return start_from_icon(),
    };
    match command {
        Cmd::Asistent(args) => {
            let hidden = args.pockej || args.hlidej;
            let jazyk = language(&args.data);
            // Chyba při startu vzniká v jazyce aplikace, hlavní smyčka si drží vlastní řeč.
            let done = within(jazyk, || assistant(args));
            // Bez konzole by uživatel nevěděl, proč se Luna neukázala.
            #[cfg(windows)]
            if hidden && let Err(e) = &done {
                within(jazyk, || tray::startup_failed(&format!("{e:#}")));
            }
            done?;
        }
        #[cfg(windows)]
        Cmd::Pruvodce { data } => {
            let beside = std::env::current_exe()?.with_file_name("data");
            match data.or_else(|| beside.is_dir().then_some(beside)) {
                Some(data) => in_window(&data, || wizard(&data))?,
                None => in_window(&default_data(), install)?,
            }
        }
        #[cfg(windows)]
        Cmd::Odinstaluj { odkud } => {
            let home = odkud.or_else(place::installed);
            let data = home.as_ref().map_or_else(default_data, |h| h.join("data"));
            in_window(&data, || {
                let home = home.context(
                    Text(
                        "Luna není nainstalovaná, není co odinstalovat.",
                        "Luna is not installed, there is nothing to uninstall.",
                    )
                    .now(),
                )?;
                if place::move_out(&home)? {
                    return Ok(());
                }
                gui::wizard::open_uninstaller(home)
            })?
        }
        Cmd::Model { data } => {
            let store = open_settings(&data)?;
            let router = Router::new(store.clone(), || false);
            let db = Db::open(&data.join("jarvis.db"), store.clone())?;
            let memory = Memory::new(db.clone())?;
            let (learned, knowledge) = (Learned::open(db.clone())?, Knowledge::open(db.clone())?);
            tokio::runtime::Runtime::new()?.block_on(async {
                for line in std::io::stdin().lines() {
                    let line = line?;
                    // „fakta: věta | věta“ a „prani: věta | věta“ ukáže, co by si z nich
                    // zapamatoval, „totez: věta | věta“ jestli je bere jako jedno přání.
                    let lesson = ["fakta: ", "prani: ", "totez: "]
                        .iter()
                        .find_map(|p| Some((*p, line.strip_prefix(p)?)));
                    if let Some((what, said)) = lesson {
                        let said: Vec<String> = said.split(" | ").map(Into::into).collect();
                        let kept = match what {
                            "fakta: " => format!("{:?}", reflection::facts(&router, &said).await?),
                            "prani: " => format!("{:?}", reflection::wishes(&router, &said).await?),
                            _ => format!("{:?}", router.is_same(&said[0], &said[1]).await?),
                        };
                        println!("{line}\t{kept}");
                        continue;
                    }
                    // „obraz: C:\\cesta.png | otázka“ popíše obrázek.
                    if let Some((file, asked)) = line
                        .strip_prefix("obraz: ")
                        .and_then(|l| l.split_once(" | "))
                    {
                        let picture = luna::sight::decode(&std::fs::read(file)?)?;
                        println!(
                            "{line}\t{:?}",
                            router.see(&[picture.url()], "", asked).await
                        );
                        continue;
                    }
                    // „priloha: C:\\fotka.jpg | otázka“, stejně i odkaz nebo jiný soubor.
                    if let Some((what, asked)) = line
                        .strip_prefix("priloha: ")
                        .and_then(|l| l.split_once(" | "))
                    {
                        let mut attached = luna::attached::Attached::default();
                        match what {
                            link if link.starts_with("http") => attached.text = link.into(),
                            photo if photo.ends_with(".jpg") => {
                                attached.photos.push(std::fs::read(photo)?);
                            }
                            file => attached.files.push(luna::attached::File {
                                name: luna::places::file_name(file),
                                data: std::fs::read(file)?,
                            }),
                        }
                        let start = std::time::Instant::now();
                        attached.prepare().await?;
                        let said = attached.answer(&router, asked).await;
                        println!(
                            "{line}\t{:.1?}\t{said:?} {}",
                            start.elapsed(),
                            attached.partial
                        );
                        continue;
                    }
                    // „druh: věta“ ukáže, který zvláštní nástroj věta potřebuje.
                    if let Some(asked) = line.strip_prefix("druh: ") {
                        let start = std::time::Instant::now();
                        let kind = router.kind(asked).await;
                        let took = start.elapsed().as_millis();
                        // Poznala by to Luna už podle slov?
                        let words = luna::drawing::wanted(asked).is_some()
                            || luna::sight::wanted(asked).is_some()
                            || luna::library::wanted(asked).is_some()
                            || luna::clipboard::job(asked, true).is_some()
                            || luna::mail::wanted(asked).is_some()
                            || luna::steps::is_for(asked);
                        let whole = match kind {
                            luna::router::Need::Nic => None,
                            _ => Some(router.decide(asked, &Talk::default()).await),
                        };
                        println!("{asked}\t{kind:?}\t{took}\t{words}\t{whole:?}");
                        continue;
                    }
                    // „zmailu: soubor.txt“ navrhne úkol. Dělá se, jako by zpráva přišla dnes.
                    if let Some(file) = line.strip_prefix("zmailu: ") {
                        let text = std::fs::read_to_string(file)?;
                        let start = std::time::Instant::now();
                        let (letter, text) = text.split_once('\n').unwrap_or((&text, ""));
                        let today = luna::clock::Now::local().stamp() / luna::clock::DAY;
                        let asked = luna::mail::planning::asked(today, letter, text);
                        let read = router.plan_from_mail(&asked).await;
                        println!("{line}\t{:.1?}\t{read:?}", start.elapsed());
                        continue;
                    }
                    // „mail: soubor.txt“ shrne zprávu, „dulezite: soubor.txt“ vybere ze seznamu.
                    if let Some((what, file)) = line.split_once(": ")
                        && ["mail", "dulezite"].contains(&what)
                    {
                        let text = std::fs::read_to_string(file)?;
                        let start = std::time::Instant::now();
                        let said = if what == "mail" {
                            router.sum_up_mail(&text).await
                        } else {
                            let list: Vec<String> = text.lines().map(String::from).collect();
                            let picked = router.important_mails(&list).await;
                            picked.map(|p| format!("{p:?}"))
                        };
                        println!("{line}\t{:.1?}\t{said:?}", start.elapsed());
                        continue;
                    }
                    // „platno: přání“ ukáže postup podle snímku.
                    if let Some(asked) = line.strip_prefix("platno: ") {
                        let start = std::time::Instant::now();
                        let plan = router.plan(asked).await;
                        println!("{line}\t{:.1?}\t{plan:?}", start.elapsed());
                        continue;
                    }
                    // „klik: C:\\okno.png | co“ ukáže, kam by se podle snímku kliklo. Místo toho může
                    // být soubor s takovými řádky, modely se pak vystřídají jen jednou.
                    if let Some(task) = line.strip_prefix("klik: ") {
                        let tasks = match task.contains(" | ") {
                            true => task.to_string(),
                            false => std::fs::read_to_string(task)?,
                        };
                        try_clicks(&router, &tasks).await?;
                        continue;
                    }
                    // „preloz: povel | text“ přeloží modelem na překlady.
                    if let Some((order, text)) = line
                        .strip_prefix("preloz: ")
                        .and_then(|l| l.split_once(" | "))
                    {
                        let to = luna::translating::target(order, text);
                        let start = std::time::Instant::now();
                        let said = router
                            .translate(text, to.context("to není překlad")?) // jen česky: vývojářský příkaz
                            .await?;
                        println!("{line}\t{to:?}\t{:.1?}\t{said:?}", start.elapsed());
                        continue;
                    }
                    // „namet: obrázek“ je zadání bez kreslení.
                    if let Some(text) = line.strip_prefix("namet: ") {
                        let wish = luna::drawing::wanted(text).context("to není obrázek")?; // jen česky: vývojářský příkaz
                        let start = std::time::Instant::now();
                        let prompt = router.picture_prompt(&wish.what, &[], &[]).await;
                        let (took, czech, english) =
                            (start.elapsed(), prompt.czech, prompt.english);
                        println!("{text}\t{:.2}\t{czech}\t{english}", took.as_secs_f32());
                        continue;
                    }
                    // „fakt: otázka“ odpoví podle Wikipedie a ukáže, z kterého článku.
                    if let Some(question) = line.strip_prefix("fakt: ") {
                        use luna::encyclopedia;
                        let start = std::time::Instant::now();
                        router.loaded().await;
                        let topic = match encyclopedia::is_factual(question) {
                            true => router.article(question).await,
                            false => None,
                        };
                        let mut page = match &topic {
                            // Wikipedie rychlý sled dotazů odmítá.
                            Some(topic) => {
                                let wait =
                                    |s| tokio::time::sleep(std::time::Duration::from_secs(s));
                                wait(3).await;
                                let mut found = encyclopedia::find(topic).await;
                                if found.is_err() {
                                    wait(25).await;
                                    found = encyclopedia::find(topic).await;
                                }
                                match found {
                                    Ok(page) => page,
                                    Err(e) => {
                                        println!("{question}\t0\tchyba\t{e:#}\t-");
                                        continue;
                                    }
                                }
                            }
                            None => None,
                        };
                        let mut said = match &page {
                            Some(page) => router.answer_from(page, question).await,
                            None => encyclopedia::Reading::Doubtful,
                        };
                        if let (Some(topic), Some(first), encyclopedia::Reading::Silent) =
                            (&topic, &page, &said)
                        {
                            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                            if let Ok(Some(other)) = encyclopedia::find_other(topic, first).await {
                                said = router.answer_from(&other, question).await;
                                page = Some(other);
                            }
                        }
                        println!(
                            "{question}\t{:.2}\t{}\t{}\t{}",
                            start.elapsed().as_secs_f32(),
                            topic.map_or("-".into(), |t| format!(
                                "{} ({})",
                                t.title,
                                t.words.join(", ")
                            )),
                            page.map_or("-".into(), |p| p.title),
                            match &said {
                                encyclopedia::Reading::Answer(said) => said,
                                _ => "-",
                            }
                        );
                        continue;
                    }
                    // „zmen: co na něm je => anglické zadání => věta“ ukáže, co věta s posledním
                    // obrázkem udělá.
                    if let Some(all) = line.strip_prefix("zmen: ") {
                        let parts: Vec<&str> = all.split(" => ").collect();
                        let [czech, english, said] = parts[..] else {
                            anyhow::bail!("čekám tři části"); // jen česky: vývojářský příkaz
                        };
                        let last = luna::drawing::Prompt {
                            czech: czech.into(),
                            english: english.into(),
                            main: Vec::new(),
                        };
                        let start = std::time::Instant::now();
                        let change = match luna::drawing::may_change(said, true) {
                            true => router.change(&last, said).await,
                            false => None,
                        };
                        println!("{said}\t{:.2}\t{change:?}", start.elapsed().as_secs_f32());
                        continue;
                    }
                    // „je: soubor.png => hippo / rhino“ zeptá se, jestli to na obrázku je.
                    if let Some((file, what)) =
                        line.strip_prefix("je: ").and_then(|l| l.split_once(" => "))
                    {
                        let picture = luna::sight::data_url("image/png", &std::fs::read(file)?);
                        let main: Vec<String> = what.split(" / ").map(String::from).collect();
                        let start = std::time::Instant::now();
                        let seen = router.shows(&picture, &main).await;
                        let took = start.elapsed().as_secs_f32();
                        println!("{file}\t{what}\t{took:.1}\t{seen:?}");
                        continue;
                    }
                    // „kresli: přání“ nakreslí obrázek vedle nastavení.
                    if let Some(wish) = line.strip_prefix("kresli: ") {
                        let wish = luna::drawing::wanted(wish).context("to není obrázek")?; // jen česky: vývojářský příkaz
                        let start = std::time::Instant::now();
                        let settings = store.get();
                        let prompt = router.picture_prompt(&wish.what, &[], &[]).await;
                        let asked = start.elapsed();
                        let (size, progress) = (wish.size, luna::drawing::Progress::default());
                        let picture = luna::drawing::draw(
                            &router,
                            &settings,
                            &prompt.english,
                            size,
                            7,
                            &progress,
                        );
                        let picture = picture.await?;
                        let path = std::env::temp_dir().join(luna::drawing::name(&wish.what));
                        std::fs::write(&path, picture)?;
                        let (all, path) = (start.elapsed(), path.display());
                        println!("{line}\t{asked:.1?}\t{all:.1?}\t{prompt:?}\t{path}");
                        continue;
                    }
                    // „dokumenty: otázka“ doplní otisky do paměti a odpoví.
                    if let Some(asked) = line.strip_prefix("dokumenty: ") {
                        let start = std::time::Instant::now();
                        let left = luna::library::refresh(&db, &router).await?;
                        let ready = start.elapsed();
                        let said = luna::library::answer(&db, &router, asked).await?;
                        println!(
                            "{line}\t{ready:.1?} (zbývá {left})\t{:.1?}\t{said}",
                            start.elapsed()
                        );
                        continue;
                    }
                    // „vyvoj: otázka“ odpoví jako na otázku z programování, i s kódem z projektu.
                    if let Some(asked) = line.strip_prefix("vyvoj: ") {
                        let start = std::time::Instant::now();
                        let code = luna::dev::from_projects(&store.get().vyvoj_slozka, asked)?
                            .map(|c| c.text);
                        let said = router
                            .develop(asked, code.as_deref(), &Talk::default(), |_| {})
                            .await;
                        println!(
                            "{line}\t{:.1?}\t{:?}\n{}",
                            start.elapsed(),
                            router.used(),
                            said.unwrap_or_default()
                        );
                        continue;
                    }
                    // „okno: C:\\cesta.txt | otázka“ odpoví podle textu okna.
                    if let Some((file, asked)) = line
                        .strip_prefix("okno: ")
                        .and_then(|l| l.split_once(" | "))
                    {
                        let text = std::fs::read_to_string(file)?;
                        println!("{line}\t{:?}", router.see(&[], &text, asked).await);
                        continue;
                    }
                    // „krok: C:\\vypis.txt | přání | hotové kroky“ vybere krok v okně.
                    if let Some(rest) = line.strip_prefix("krok: ") {
                        let parts: Vec<&str> = rest.split(" | ").collect();
                        let page = std::fs::read_to_string(parts[0])?;
                        let done: Vec<String> = parts[2..].iter().map(|d| d.to_string()).collect();
                        router.wake();
                        println!("{line}\t{:?}", router.step(parts[1], &done, &page).await);
                        continue;
                    }
                    if db::is_recall(&line) && !line.starts_with("navaz: ") {
                        println!("{line}\t{:?}", db.recall(&line, Now::local())?);
                        continue;
                    }
                    // „předtím => odpověď => věta“ vyzkouší navazující větu, s „navaz: “ jen
                    // ukáže, jak ji model doplní.
                    let only_completed = line.starts_with("navaz: ");
                    let talked = line.trim_start_matches("navaz: ");
                    let mut parts: Vec<&str> = talked.split(" => ").collect();
                    let said = parts.pop().unwrap_or_default().to_string();
                    let history = parts
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|[asked, said]| (asked.to_string(), said.to_string()))
                        .collect();
                    let line = said;
                    let talk = Talk {
                        topics: Vec::new(),
                        history,
                        facts: memory.relevant(&line)?,
                        examples: learned.similar(&line),
                        known: knowledge.related(&line)?,
                        ..Talk::default()
                    };
                    let start = std::time::Instant::now();
                    let full = router.complete_sentence(&line, &talk).await;
                    if only_completed {
                        let took = start.elapsed().as_secs_f32();
                        println!("{line}\t{took:.2}\t{}", full.as_deref().unwrap_or("="));
                        continue;
                    }
                    // Stejně jako v asistentovi dostane model povel česky.
                    let whole = full.as_deref().unwrap_or(&line);
                    let czech = luna::mixed::to_czech(whole);
                    let said = czech.as_deref().unwrap_or(whole);
                    println!("{line}\t{:?}", router.decide(said, &talk).await);
                }
                anyhow::Ok(())
            })?;
        }
        #[cfg(windows)]
        Cmd::Mcp => tokio::runtime::Runtime::new()?.block_on(luna::desktop::serve())?,
        #[cfg(not(windows))]
        Cmd::Mcp => anyhow::bail!("jen ve Windows"),
        Cmd::Hlas { text, soubor, data } => {
            let store = open_settings(&data)?;
            std::fs::write(soubor, speech::to_wav(&store, &text)?)?;
        }
        Cmd::Klic { data } => match vault::Key::load(&data.join(vault::FILE)) {
            Ok(Some(key)) => println!(
                "Záchranný klíč, opište si ho mimo tento počítač:\n{}",
                key.rescue()
            ),
            _ => {
                backup::replace_key(&data, &ask_key()?)?;
                println!("Klíč je uložený, můžete spustit Lunu.");
            }
        },
        Cmd::Obnov { zaloha, data } => {
            #[cfg(windows)]
            anyhow::ensure!(
                autostart::is_first(),
                within(language(&data), || Text(
                    "Nejdřív ukončete Lunu.",
                    "Quit Luna first."
                )
                .now())
            );
            let from = match zaloha {
                Some(from) => from,
                None => backup::folder_in(&data)
                    .and_then(|f| Some(backup::all(&f).pop()?.1))
                    .with_context(|| {
                        let none = Text(
                            "Žádnou zálohu jsem nenašla, zadejte její složku.",
                            "I found no backup, give me its folder.",
                        );
                        within(language(&data), || none.now())
                    })?,
            };
            let aside = backup::restore(&data, &from, Now::local(), ask_key)?;
            println!(
                "Obnoveno z {}. Předchozí databáze je v {}.",
                from.display(),
                aside.display()
            );
        }
        Cmd::Usi { soubory } => {
            for file in soubory {
                let data = std::fs::read(&file)?;
                anyhow::ensure!(data.len() > 44, "{} není WAV", file.display()); // jen česky: vývojářský příkaz
                let rate = u32::from_le_bytes(data[24..28].try_into()?);
                let samples: Vec<f32> = data[44..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                    .collect();
                println!("{}", file.display());
                wake::replay(Hex::new(None), &samples, rate, |v| {
                    match v {
                        Voice::Called => println!("  oslovení, čeká na povel"),
                        Voice::Text(text) | Voice::More(text) => println!("  povel: {text}"),
                        _ => {}
                    }
                    true
                });
            }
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

fn ask_key() -> Result<String> {
    println!("Napište záchranný klíč a stiskněte Enter:");
    let mut typed = String::new();
    std::io::stdin().read_line(&mut typed)?;
    Ok(typed)
}

fn assistant(args: Assist) -> Result<()> {
    #[cfg(windows)]
    if args.na_pozadi && autostart::is_running() {
        // Druhý hlídač by tomu prvnímu vzal zápis chyb.
        tray::open_running();
        return Ok(());
    }
    if args.na_pozadi {
        return start_hidden(&args);
    }
    if args.hlidej {
        return watch_over(&args);
    }
    if args.pockej {
        watchdog::is_watched();
    }
    #[cfg(windows)]
    if !args.text && !autostart::is_first() {
        tray::open_running();
        let running = Text(
            "Luna už běží, najdete ji v ikoně u hodin.",
            "Luna is already running, you will find her icon by the clock.",
        );
        anyhow::bail!(within(language(&args.data), || running.now()));
    }
    #[cfg(windows)]
    let startup = autostart::command(&args.data, &args.profily)?;
    #[cfg(windows)]
    if !args.text
        && let Err(e) = autostart::take_over(&startup)
    {
        luna::problem!("spouštění po přihlášení: {e}"; "starting at sign-in: {e}");
    }
    let store = open_settings(&args.data)?;
    let spending = Spending::open(args.data.join("utrata.json"))?;
    let tools = Arc::new(Tools::new(
        Box::new(device::Windows),
        Notes::new(args.data.join("poznamky.txt")),
        Db::open(&args.data.join("jarvis.db"), store.clone())?,
    )?);
    tools.memory.import(&args.data.join("pamet.txt"))?;
    let apps = Arc::clone(&tools);
    // bez odpovědi: jen načte seznam aplikací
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
            luna::problem!(
                "přihlášení ke Claudovi je špatně nastavené: {e}";
                "signing in to Claude is set up wrong: {e}"
            );
            None
        }
    };
    let speaker = if args.potichu {
        None
    } else {
        Speaker::start(store.clone())
            .inspect_err(|e| {
                luna::problem!(
                    "hlas nefunguje: {e:#}";
                    "the voice does not work: {e:#}"
                )
            })
            .ok()
    };
    // Vstup se ověří dřív, než se objeví HUD, který by tvrdil, že je Luna připravená.
    let ear = Ear::new(speaker.as_ref().map(Speaker::stage).unwrap_or_default());
    ear.recognise(tools.db.load(luna::voiceprint::LIST)?.pop());
    let hex_path = args.hex.clone();
    let phones = Phones::open(&args.data)?;
    let voice = speaker.as_ref().map(Speaker::narrator);
    let (tx, inputs) = tokio::sync::mpsc::unbounded_channel();
    let restarted = tx.clone();
    if args.text {
        println!("Pište, konec je Ctrl+Z a Enter.");
        read_lines(tx.clone());
    } else {
        let s = store.get();
        if s.poslouchat_osloveni {
            println!("Řekněte „Luno“ a povel. Mikrofon zpracovává jen tento počítač.");
        }
        println!(
            "Držet a mluvit jde i s {}, stiskem Lunu přerušíte. Konec je Ctrl+C.",
            s.klavesa
        );
        let (hex, store, ear, tx) = (Hex::new(args.hex), store.clone(), ear.clone(), tx.clone());
        // Po přihlášení Hex ještě běžet nemusí a psát jde i bez něj.
        let mut patience: i32 = if args.pockej { 12 } else { 0 };
        // Jen jednou, ať Luna neotvírá Hex, který uživatel schválně zavřel.
        let mut opens = true;
        // bez odpovědi: spouštění programu
        std::thread::spawn(move || {
            while let Err(e) = hex.check() {
                // Po přihlášení se možná zrovna spouští sám.
                if opens && patience <= 10 && store.get().spoustet_hex && hex.is_off() {
                    opens = false;
                    match hex.open() {
                        Ok(()) => {
                            luna::note!("Spustila jsem Hex."; "I have started Hex.");
                            continue;
                        }
                        Err(e) => luna::problem!("{e:#}"),
                    }
                }
                if patience == 0 {
                    luna::problem!(
                        "{e:#} Zatím můžete psát, hlas se připojí sám.";
                        "{e:#} You can type for now, the voice will connect by itself."
                    );
                }
                patience -= 1;
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
            read_voice(hex, store, ear, tx);
        });
    }
    println!("Okno s rozhovorem a nastavením otevřete ikonou Luny u hodin.");
    let phone_hex = Arc::new(Hex::new(hex_path));
    let checked_hex = (*phone_hex).clone();
    let hud = if args.bez_hudu {
        Hud::off()
    } else {
        Hud::start(store.clone())
    };
    games.watch(hud.clone());
    let phone = phone::Server {
        phones: phones.clone(),
        store: store.clone(),
        inputs: tx.clone(),
        hud: hud.clone(),
        hex: phone_hex,
        tools: Arc::clone(&tools),
        voice,
    };
    let feed = luna::feed::shared();
    luna::history::show_last(&tools.db, &feed);
    #[cfg(windows)]
    let window = Window::new(Parts {
        store: store.clone(),
        spending: spending.clone(),
        router: router.clone(),
        games: games.clone(),
        hud: hud.clone(),
        phone: phone.clone(),
        tools: Arc::clone(&tools),
        feed: feed.clone(),
        ear: ear.clone(),
        startup,
    });
    #[cfg(windows)]
    let talk_window = window.clone();
    #[cfg(windows)]
    let bubble_window = window.clone();
    #[cfg(windows)]
    hud.on_click(move || bubble_window.open(Tab::Talk));
    tray::start(window.clone());
    #[cfg(windows)]
    if args.okno || !(args.pockej || args.text) {
        window.open(Tab::Talk);
    }
    tokio::runtime::Runtime::new()?.block_on(async {
        // Hned po startu se pozná, jestli model funguje.
        router.wake();
        let pairing = phone.clone();
        // bez odpovědi: server pro telefon
        tokio::spawn(phone.run());
        #[cfg(windows)]
        // bez odpovědi: server pro Claude Desktop
        tokio::spawn(luna::desktop::listen(
            store.clone(),
            Arc::clone(&tools),
            restarted.clone(),
        ));
        if let Ok(client) = client {
            let (hud, model) = (hud.clone(), store.get().model);
            // Hlásí se sama, jazykem aplikace.
            let lang = store.get().jazyk;
            // bez odpovědi: spouštění programu
            tokio::spawn(luna::reply::scope(lang, async move {
                match brain::check(&client, &model).await {
                    Ok(()) => {
                        luna::note!(
                            "Claude je připojený ({model}).";
                            "Claude is connected ({model})."
                        );
                        let ready = Text("Luna je připravená", "Luna is ready");
                        hud.set(State::Done, ready.now());
                    }
                    Err(e) => {
                        luna::problem!(
                            "{e}. Místní povely fungují i bez Clauda.";
                            "{e}. Local commands work without Claude too."
                        );
                        hud.set(State::Error, &e.to_string());
                    }
                }
            }));
        }
        if let Some(why) = args.po_padu {
            let _ = restarted.send(Input::Restarted(why));
        }
        let _ = restarted.send(Input::Unfinished);
        let mut assistant =
            Assistant::new(tools, brain, speaker, hud, store, spending, router, games);
        assistant.ear = ear;
        assistant.feed = feed;
        assistant.phones = phones;
        assistant.hex = Some(checked_hex);
        assistant.quiet = args.potichu;
        assistant.show_window = Some(Box::new(move || talk_window.open(Tab::Talk)));
        assistant.show_code = Some(Box::new(move || pairing.show_code()));
        #[cfg(windows)]
        luna::duck::start(&args.data);
        let done = assistant.run(inputs).await;
        luna::duck::lift();
        done
    })
}

/// Prvky, které by o sobě řeklo živé okno. Leží vedle obrázku v souboru .json.
fn named_in(file: &str) -> Result<Vec<Element>> {
    let path = std::path::Path::new(file).with_extension("json");
    let Ok(json) = std::fs::read(path) else {
        return Ok(Vec::new());
    };
    let known: Vec<serde_json::Value> = serde_json::from_slice(&json)?;
    let known = known.iter().filter(|e| e["pristupne"] == true);
    let elements = known.map(|e| {
        let edge = |i: usize| e["okno"][i].as_i64().unwrap_or_default() as i32;
        Element {
            kind: match e["druh"].as_str().unwrap_or_default() {
                "a" | "link" => Kind::Link,
                "input" | "textarea" | "textbox" | "searchbox" => Kind::Field,
                "img" => Kind::Image,
                _ => Kind::Button,
            },
            name: e["jmeno"].as_str().unwrap_or_default().into(),
            visible: true,
            enabled: true,
            at: ((edge(0) + edge(2)) / 2, (edge(1) + edge(3)) / 2),
            ..Element::default()
        }
    });
    Ok(elements.collect())
}

/// Ukáže, kam by se na snímcích kliklo a podle kterého nápisu.
async fn try_clicks(router: &Router, tasks: &str) -> Result<()> {
    let mut ready = Vec::new();
    for (file, what) in tasks.lines().filter_map(|l| l.split_once(" | ")) {
        let start = std::time::Instant::now();
        let picture = luna::sight::open(&std::fs::read(file)?)?;
        let read = luna::labels::split(&luna::labels::read(&picture)?);
        let shot = luna::sight::Shot {
            picture: picture.clone(),
            window: 0,
            app: String::new(),
            origin: (0, 0),
            scale: 1.0,
        };
        let labels = luna::labels::join(read, &named_in(file)?, &shot);
        let exact = luna::labels::exact(&labels, what).cloned();
        let near = match exact {
            Some(_) => None,
            None => router.label(what, &labels).await.map(|i| labels[i].clone()),
        };
        ready.push((file, what, picture, exact, near, start.elapsed()));
    }
    let locator = router.locator().await?;
    for (file, what, picture, exact, near, before) in ready {
        let start = std::time::Instant::now();
        let at = match &exact {
            Some(label) => Some(label.at),
            None if near.as_ref().is_some_and(|l| l.is_control) => near.as_ref().map(|l| l.at),
            None => {
                locator
                    .find(&picture, what, near.as_ref().map(|l| l.at))
                    .await?
            }
        };
        let (label, took) = (exact.or(near).map(|l| l.text), before + start.elapsed());
        println!("{file} | {what}\t{took:.1?}\t{at:?}\t{label:?}");
    }
    Ok(())
}
