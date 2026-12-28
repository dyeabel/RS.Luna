use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::AtomicBool},
};

use serde_json::json;

use super::*;
use crate::{
    day::Weather,
    detail::What,
    files::{
        self, Recycled, Trouble,
        tests::{Trial, locked},
    },
    plan::Check,
    screen::Element,
    settings::Settings,
    sight::Monitor,
    undo::Spot,
    watch::Download,
    when::Repeat,
    windows_settings::{Form, Level, Output, allowed},
    wording,
};
use windows::Devices::Radios::RadioAccessStatus;

#[derive(Clone, Default)]
pub struct Fake(
    pub Arc<Mutex<Vec<String>>>,
    pub Arc<Mutex<View>>,
    pub Arc<Mutex<String>>,
    /// Kde je kurzor.
    pub Arc<Mutex<Option<Element>>>,
    /// Na co se zavíraná aplikace postupně zeptá.
    pub Arc<Mutex<Vec<Question>>>,
    /// Složka stažených souborů.
    pub Arc<Mutex<Vec<Download>>>,
    /// Text v terminálu nebo hlídaném okně, `None` = zavřené.
    pub Arc<Mutex<Option<String>>>,
    /// Označený text.
    pub Arc<Mutex<Option<Selected>>>,
    /// Kolikrát se okno ještě nenajde.
    pub Arc<Mutex<usize>>,
    /// Výstupy zvuku, monitory a Bluetooth.
    pub Arc<Mutex<Panel>>,
    /// Složky uživatele v dočasném adresáři, viz [`give_files`].
    pub Arc<Mutex<Vec<files::Place>>>,
    /// Titulek okna vepředu.
    pub Arc<Mutex<String>>,
    /// Obrázek ve schránce.
    pub Arc<Mutex<Vec<u8>>>,
);

#[derive(Default)]
pub struct Panel {
    pub outputs: Vec<Output>,
    /// Vybraný výstup.
    pub output: String,
    pub levels: Vec<Level>,
    pub bluetooth: Option<bool>,
    /// Přepnutí zvuku selže, jas se jednou změní jen na prvním monitoru.
    pub stuck: bool,
    /// Windows přepnutí Bluetooth odmítnou.
    pub refused: bool,
    pub monitors: Vec<Monitor>,
    /// Levé okraje monitorů, které se nenechají vyfotit.
    pub hidden: Vec<i32>,
    pub load: crate::pc::Load,
    /// Hra nebo video přes celou obrazovku.
    pub fullscreen: bool,
}

impl Fake {
    fn log(&self, what: String) -> Result<()> {
        self.0.lock().unwrap().push(what);
        Ok(())
    }
    fn next_question(&self, app: &str) -> Closed {
        let mut questions = self.4.lock().unwrap();
        if questions.is_empty() {
            return Closed::Done;
        }
        Closed::Asking(Dialog {
            app: app.into(),
            question: questions.remove(0),
            window: 0,
        })
    }
}

/// Jako `app`: vepředu je jen okno Luny, `front_app` pak selže.
pub const OWN_WINDOW: &str = "Luna";

impl Device for Fake {
    fn open_app(&self, app: &App) -> Result<()> {
        self.log(format!("app {}", app.name))
    }
    fn open_url(&self, url: &str) -> Result<()> {
        self.log(format!("url {url}"))
    }
    fn claude_code(&self, folder: &std::path::Path, task: &str) -> Result<()> {
        let folder = folder.file_name().unwrap_or_default().to_string_lossy();
        self.log(format!("claude code {folder}: {task}"))
    }
    fn volume(&self, change: Volume) -> Result<u8> {
        self.log(format!("volume {change:?}"))?;
        Ok(40)
    }
    fn media(&self, key: MediaKey) -> Result<()> {
        self.log(format!("media {key:?}"))
    }
    fn beep(&self) {
        let _ = self.log("beep".into());
    }
    fn power(&self, power: Power) -> Result<()> {
        self.log(format!("power {power:?}"))
    }
    fn programs(&self) -> Result<Vec<App>> {
        Ok(vec![App {
            name: "Stará hra 2.1".into(),
            id: r"C:\Hry\Stará hra\unins000.exe /x".into(),
        }])
    }
    fn launch(&self, file: &str, args: &str) -> Result<()> {
        self.log(format!("launch {file} [{args}]"))
    }
    fn is_running(&self, name: &str) -> bool {
        name == "Spotify"
    }
    fn open_apps(&self) -> Vec<String> {
        vec!["Spotify".into()]
    }
    fn arrange(&self, app: Option<&str>, place: Place) -> Result<()> {
        let mut misses = self.8.lock().unwrap();
        if *misses > 0 {
            *misses -= 1;
            bail!("okno není otevřené");
        }
        self.log(format!("window {app:?} {place:?}"))
    }
    fn screen(&self, what: Screen) -> Result<()> {
        self.log(format!("screen {what:?}"))
    }
    fn app_volume(&self, app: &str, change: Volume) -> Result<Option<u8>> {
        self.log(format!("volume {app} {change:?}"))?;
        Ok(Some(50))
    }
    fn mute(&self, app: &str, on: bool) -> Result<Option<bool>> {
        // Slack hraje, WhatsApp už uživatel ztlumil sám a Discord neběží.
        let was = match app {
            "Slack" => Some(!on),
            "WhatsApp" => Some(true),
            _ => None,
        };
        if was.is_some() {
            self.log(format!("mute {app} {on}"))?;
        }
        Ok(was)
    }
    fn sound(&self, app: Option<&str>) -> Result<Option<(u8, bool)>> {
        Ok(Some((if app.is_some() { 60 } else { 70 }, false)))
    }
    fn outputs(&self) -> Result<Vec<Output>> {
        Ok(self.9.lock().unwrap().outputs.clone())
    }
    fn output(&self) -> Result<String> {
        Ok(self.9.lock().unwrap().output.clone())
    }
    fn set_output(&self, id: &str) -> Result<()> {
        let mut panel = self.9.lock().unwrap();
        ensure!(!panel.stuck, "výstup se nepřepnul");
        panel.output = id.into();
        self.log(format!("output {id}"))
    }
    fn brightness(&self) -> Result<Vec<Level>> {
        Ok(self.9.lock().unwrap().levels.clone())
    }
    fn set_brightness(&self, levels: &[Level]) -> Result<()> {
        let mut panel = self.9.lock().unwrap();
        if std::mem::take(&mut panel.stuck) {
            panel.levels[0] = levels[0];
            bail!("monitor změnu jasu nepřijal");
        }
        panel.levels = levels.to_vec();
        for level in levels {
            self.log(format!("brightness {}={}", level.monitor, level.percent))?;
        }
        Ok(())
    }
    fn bluetooth(&self) -> Result<Option<bool>> {
        Ok(self.9.lock().unwrap().bluetooth)
    }
    fn set_bluetooth(&self, on: bool) -> Result<()> {
        let mut panel = self.9.lock().unwrap();
        allowed(match panel.refused {
            true => RadioAccessStatus::DeniedByUser,
            false => RadioAccessStatus::Allowed,
        })?;
        panel.bluetooth = Some(on);
        self.log(format!("bluetooth {on}"))
    }
    fn open_sound_settings(&self) -> Result<()> {
        self.log("sound settings".into())
    }
    fn spot(&self, _: Option<&str>) -> Option<Spot> {
        Some(Spot {
            window: 5,
            show: 1,
            area: [0, 0, 800, 600],
            front: 6,
        })
    }
    fn put_back(&self, spot: &Spot) -> Result<()> {
        self.log(format!("window {} back", spot.window))
    }
    fn save(&self, name: &str, _: &[u8]) -> Result<String> {
        self.log(format!("save {name}"))?;
        Ok(format!("C:/{name}"))
    }
    fn open_place(&self, target: &str) -> Result<()> {
        self.log(format!("place {target}"))
    }
    fn copied(&self, selection: bool) -> Result<String> {
        self.log(format!("copied {selection}"))?;
        Ok(self.2.lock().unwrap().clone())
    }
    fn copy(&self, text: &str) -> Result<()> {
        *self.2.lock().unwrap() = text.into();
        self.log("copy".into())
    }
    fn copy_picture(&self, png: &[u8]) -> Result<()> {
        *self.12.lock().unwrap() = png.into();
        self.log("copy picture".into())
    }
    fn front_title(&self) -> Result<String> {
        Ok(self.11.lock().unwrap().clone())
    }
    fn selected(&self, all: bool) -> Result<Option<Selected>> {
        self.log(format!("selected {all}"))?;
        Ok(self.7.lock().unwrap().clone())
    }
    fn replace(&self, was: &Selected, text: &str) -> Result<()> {
        ensure!(
            self.7.lock().unwrap().as_ref() == Some(was),
            "označený text se mezitím změnil"
        );
        self.log(format!("replace {text}"))
    }
    fn dictate(&self, text: &str, erase: usize, _: Option<isize>) -> Result<isize> {
        self.log(format!("dictate {erase} {text}"))?;
        Ok(1)
    }
    fn front_window(&self) -> Result<(isize, String)> {
        Ok((1, self.front_app()?))
    }
    fn text_in(&self, _: isize) -> Result<Option<String>> {
        Ok(self.6.lock().unwrap().clone())
    }
    fn terminals(&self) -> Vec<(isize, String)> {
        let text = self.6.lock().unwrap().clone();
        text.map(|t| (1, t)).into_iter().collect()
    }
    fn downloads(&self) -> Result<Vec<Download>> {
        Ok(self.5.lock().unwrap().clone())
    }
    fn weather(&self, city: &str, tomorrow: bool) -> Result<Weather> {
        self.log(format!("weather {city} {tomorrow}"))?;
        Ok(Weather {
            place: city.into(),
            now: None,
            low: 0.0,
            high: 5.0,
            code: 3,
            rain: None,
            wind: 0.0,
        })
    }
    fn browser(&self, page: Option<&str>) -> Result<bool> {
        self.log(format!("browser {page:?}"))?;
        *self.2.lock().unwrap() = "chrome".into();
        Ok(page != Some("Neotevřená"))
    }
    fn tab(&self, step: &Tabs) -> Result<String> {
        self.log(format!("tab {step:?}"))?;
        Ok("Hotovo.".into())
    }
    fn has_tab(&self, name: &str) -> bool {
        crate::matcher::normalize(name)
            .concat()
            .starts_with("ioutub")
    }
    fn default_browser(&self) -> Option<&'static str> {
        Some("Google Chrome")
    }
    fn step_aside(&self) -> Result<()> {
        // Jiné okno, které by šlo dát dopředu, tu není.
        let app = self.1.lock().unwrap().app.clone();
        anyhow::ensure!(app != OWN_WINDOW, "vepředu je jen moje vlastní okno");
        Ok(())
    }
    fn front_app(&self) -> Result<String> {
        let app = self.1.lock().unwrap().app.clone();
        anyhow::ensure!(app != OWN_WINDOW, "vepředu je jen moje vlastní okno");
        Ok(app)
    }
    fn locked(&self) -> bool {
        self.1.lock().unwrap().app.eq_ignore_ascii_case("lockapp")
    }
    fn view(&self, _: bool) -> Result<View> {
        Ok(self.1.lock().unwrap().clone())
    }
    fn click(&self, view: &View, index: usize) -> Result<()> {
        // Uživatel při tom sáhne na myš.
        if view.elements[index].name == crate::hands::TOUCHED {
            crate::hands::touch();
        }
        self.log(format!("click {}", view.elements[index].name))
    }
    fn write(&self, field: Option<(&View, usize)>, text: &str) -> Result<()> {
        let field = field.map_or("", |(v, i)| v.elements[i].name.as_str());
        self.log(format!("write {field}: {text}"))
    }
    fn read(&self, _: &Picture) -> Result<Vec<crate::labels::Label>> {
        Ok(Vec::new())
    }
    fn shot(&self, frame: Frame) -> Result<Shot> {
        self.log(format!("shot {frame:?}"))?;
        if let Frame::Monitor { area, .. } = frame {
            anyhow::ensure!(
                !self.9.lock().unwrap().hidden.contains(&area.left),
                "snímek nejde"
            );
        }
        Ok(Shot {
            picture: self.picture(None)?,
            window: 1,
            // Vyžádaný snímek do telefonu se na okno vepředu neptá.
            app: match frame {
                Frame::Monitor {
                    everything: true, ..
                } => String::new(),
                _ => self.front_app()?,
            },
            origin: (100, 50),
            scale: 2.0,
        })
    }
    fn monitors(&self) -> Result<Vec<Monitor>> {
        Ok(self.9.lock().unwrap().monitors.clone())
    }
    fn load(&self) -> Result<crate::pc::Load> {
        Ok(self.9.lock().unwrap().load.clone())
    }
    fn fullscreen(&self) -> bool {
        self.9.lock().unwrap().fullscreen
    }
    fn picture(&self, _: Option<&str>) -> Result<Picture> {
        // Každé kliknutí přidá na snímek čtverec, dokud okno nezamrzne.
        let mut picture = tiny_skia::Pixmap::new(800, 600).unwrap();
        let log = self.0.lock().unwrap();
        let clicks = log.iter().filter(|l| l.starts_with("click at")).count();
        if self.1.lock().unwrap().app != "Zamrzlé okno" {
            for i in 0..clicks {
                let square = tiny_skia::Rect::from_xywh(30.0 * i as f32, 0.0, 20.0, 20.0);
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(255, 255, 255, 255);
                picture.fill_rect(square.unwrap(), &paint, Default::default(), None);
            }
        }
        Ok(Picture {
            png: picture.encode_png()?,
            width: 800,
            height: 600,
        })
    }
    fn element_at(&self, _: isize, at: (i32, i32)) -> Option<Element> {
        let view = self.1.lock().unwrap();
        view.elements.iter().find(|e| e.at == at).cloned()
    }
    fn click_at(&self, _: isize, at: (i32, i32), double: bool) -> Result<()> {
        self.log(format!("click at {at:?} {double}"))
    }
    fn point(&self, _: isize, at: (i32, i32)) -> Result<()> {
        self.log(format!("point {at:?}"))
    }
    fn focused(&self) -> Result<Element> {
        self.3.lock().unwrap().clone().context("nic")
    }
    fn press_key(&self, key: PageKey) -> Result<()> {
        self.log(format!("key {key:?}"))
    }
    fn chord(&self, chord: &Chord) -> Result<()> {
        self.log(format!("chord {chord}"))
    }
    fn right_click(&self, target: Option<(&View, usize)>) -> Result<()> {
        self.log(match target {
            Some((view, index)) => format!("right click {}", view.elements[index].name),
            None => "right click".into(),
        })
    }
    fn drag(&self, view: &View, from: usize, to: usize) -> Result<()> {
        let (from, to) = (&view.elements[from].name, &view.elements[to].name);
        // Uživatel při tom sáhne na myš.
        if to == crate::hands::TOUCHED {
            crate::hands::slide();
        }
        crate::hands::may_touch()?;
        self.log(format!("drag {from} na {to}"))
    }
    fn show_numbers(&self, _: &View, tags: &[Tag], _: Arc<AtomicBool>) -> Result<()> {
        self.log(format!("numbers {}", tags.len()))
    }
    fn find_file(&self, name: &str) -> Result<String> {
        let places = self.10.lock().unwrap().clone();
        if places.is_empty() {
            return Ok(format!(r"C:\doc\{name}.pdf"));
        }
        let files = files::all(&places)?;
        let first = files::matching(&files, name).first().copied();
        let at = first.with_context(|| format!("soubor „{name}“ mezi dokumenty nevidím"))?;
        Ok(files[at].path.to_string_lossy().into_owned())
    }
    fn user_places(&self, _: &str) -> Vec<files::Place> {
        self.10.lock().unwrap().clone()
    }
    fn recycle(
        &self,
        places: &[files::Place],
        file: &Path,
    ) -> std::result::Result<Recycled, Trouble> {
        let from = files::check(places, file)?;
        let bin = places[0].path.with_file_name("kos");
        std::fs::create_dir_all(&bin)?;
        let bin = bin.join(from.file_name().unwrap());
        std::fs::rename(&from, &bin)?;
        Ok(Recycled { from, bin })
    }
    fn restore(&self, gone: &Recycled) -> std::result::Result<(), Trouble> {
        files::restore(gone)
    }
    fn close_app(&self, name: &str) -> Result<Closed> {
        self.log(format!("close {name}"))?;
        Ok(self.next_question(name))
    }
    fn answer_dialog(&self, dialog: &Dialog, reply: &Reply) -> Result<Closed> {
        self.log(format!("answer {reply:?}"))?;
        Ok(match reply {
            Reply::Cancel => Closed::Kept,
            _ => self.next_question(&dialog.app),
        })
    }
    fn kill_app(&self, name: &str) -> Result<Closed> {
        self.log(format!("kill {name}"))?;
        Ok(Closed::Done)
    }
    fn shell(&self, command: &str) -> Result<String> {
        self.log(format!("shell {command}"))?;
        Ok("Kód 0.".into())
    }
    fn terminal(&self) -> terminal::Place {
        // Terminál má uživatel vepředu, jen když je tam jeho okno.
        match self.front_app() {
            Ok(app) if terminal::is_terminal(&app) => terminal::Place::Front(7),
            _ => terminal::Place::New,
        }
    }
    fn run_in_terminal(&self, at: terminal::Place, command: &str) -> Result<terminal::Done> {
        ensure!(at == self.terminal(), "jiné okno");
        self.log(format!("terminal {at:?} {command}"))?;
        Ok(terminal::Done {
            output: "vystup".into(),
            finished: true,
        })
    }
    fn read_terminal(&self, _: usize) -> Result<String> {
        Ok("PS C:\\> chyba".into())
    }
    fn stop_terminal(&self, at: terminal::Place) -> Result<()> {
        self.log(format!("stop {at:?}"))
    }
}

#[test]
fn english_watches_are_named_in_english() {
    use crate::{
        reply::{Lang, within},
        watch::{Download, Object},
    };

    let (tools, fake) = fake_tools("hlidani-anglicky");
    *fake.5.lock().unwrap() = vec![Download {
        path: "film.crdownload".into(),
        modified: std::time::SystemTime::now(),
    }];
    within(Lang::En, || {
        for object in [Object::Download, Object::Program("Spotify".into())] {
            let device = tools.device.as_ref();
            tools.watches.start(&object, device, false).unwrap();
        }
        assert_eq!(
            tools.cancel_watch("").unwrap(),
            "Which watch should I cancel, the download, or the program Spotify?"
        );
        assert_eq!(
            tools.cancel_watch("the download").unwrap(),
            "Okay, I am no longer watching the download."
        );
        assert_eq!(
            super::calls::check_typed("file: x")
                .unwrap_err()
                .to_string(),
            "I do not type such text into a window"
        );
    });
}

pub fn fake_tools(name: &str) -> (Tools, Fake) {
    let path = std::env::temp_dir()
        .join(format!("luna-test-{}-{name}", std::process::id()))
        .join("poznamky.txt");
    let _ = std::fs::remove_file(&path);
    let fake = Fake::default();
    let notes = Notes::new(path);
    let tools = Tools::new(
        Box::new(fake.clone()),
        notes,
        Db::in_memory(crate::settings::Store::in_memory()),
    )
    .unwrap();
    tools.set_apps(
        ["Spotify", "Google Chrome", "Registry Editor"]
            .map(|n| App {
                name: n.into(),
                id: n.into(),
            })
            .to_vec(),
    );
    (tools, fake)
}

/// Zkušební data plánu. „Teď“ je neděle 27. 12. 2026 v poledne.
pub(crate) fn probe(name: &str) -> Arc<Tools> {
    probe_with_fake(name).0
}

/// Totéž i s náhradním počítačem, třeba kvůli souborům z [`give_files`].
pub(crate) fn probe_with_fake(name: &str) -> (Arc<Tools>, Fake) {
    let (tools, fake) = fake_tools(name);
    let at = |text: &str| Now::parse(text).unwrap();
    let now = at("2026-12-27 12:00");
    for task in [
        "zalít kytky každý den",
        "zavolat účetní v pátek",
        "koupit mléko",
    ] {
        tools.tasks.add_at(task, now).unwrap();
    }
    for (when, text, repeat) in [
        ("2026-12-27 20:00", "vzít léky", Repeat::Denne),
        ("2026-12-28 08:00", "zavolat mámě", Repeat::Jednou),
        ("2026-12-28 08:00", "vynést koš", Repeat::Tydne),
        ("2026-12-28 10:00", "zubař", Repeat::Jednou),
    ] {
        let when = at(when).stamp();
        tools.reminders.add(when, text, repeat, false, now).unwrap();
    }
    for habit in ["číst", "běhat"] {
        let ask = crate::habits::Ask::New(habit.into());
        tools.habits.ask(&ask, now).unwrap();
    }
    for (when, sentence, repeat) in [
        ("2026-12-28 09:00", "řekni počasí", Repeat::Denne),
        ("2026-12-28 09:00", "otevři Teams", Repeat::Tydne),
    ] {
        let plan = crate::routines::Plan {
            at: at(when).stamp(),
            repeat,
            sentence: sentence.into(),
        };
        tools.routines.add(plan, now).unwrap();
    }
    for (name, from) in [
        ("Porada", "2026-12-28 09:00"),
        ("Zubař", "2026-12-28 10:00"),
        ("Schůzka s Petrem", "2026-12-28 14:00"),
    ] {
        let zacatek = at(from).stamp();
        let event = crate::ics::Event {
            nazev: name.into(),
            zacatek,
            konec: zacatek + 3600,
            ..Default::default()
        };
        let ask = crate::agenda::Ask::Add(event);
        tools.agenda.ask(&ask, now).unwrap();
    }
    (Arc::new(tools), fake)
}

/// Zubař z [`probe`] mine, věty o něm se ale poznávají podle skutečných hodin.
pub(crate) fn add_coming_dentist(tools: &Tools) {
    let now = Now::local();
    let zacatek = now.stamp() + 7 * DAY;
    let event = crate::ics::Event {
        nazev: "Zubař".into(),
        zacatek,
        konec: zacatek + 3600,
        ..Default::default()
    };
    tools
        .agenda
        .ask(&crate::agenda::Ask::Add(event), now)
        .unwrap();
}

/// Čas zkušebních dat v [`probe`].
fn probe_now() -> Now {
    Now::parse("2026-12-27 12:00").unwrap()
}

#[test]
fn only_the_asked_reminders_are_read() {
    let tools = probe("vypis-pripominek");
    let read = |text: &str| tools.read_reminders(text, probe_now());
    assert_eq!(
        read("připomínky na zítra"),
        "Připomínky: každý den ve 20:00 vzít léky; zítra v 8:00 zavolat mámě; \
         každé pondělí v 8:00 vynést koš; zítra v 10:00 zubař."
    );
    assert_eq!(
        read("jaké mám dnešní připomínky"),
        "Připomínky: každý den ve 20:00 vzít léky."
    );
    let regular = read("jaké mám pravidelné připomínky");
    let two = "Připomínky: každý den ve 20:00 vzít léky; každé pondělí v 8:00 vynést koš.";
    assert!(regular.starts_with(two), "{regular}");
    assert_eq!(
        read("jaké mám pravidelné připomínky na pátek"),
        "Připomínky: každý den ve 20:00 vzít léky."
    );
    // „Zruš tu druhou“ platí pro to, co opravdu zaznělo.
    read("připomínky na zítra");
    assert_eq!(tools.mentioned_reminders().len(), 4);

    tools.reminders.cancel("léky", probe_now()).unwrap();
    assert_eq!(
        read("připomínky na pátek"),
        "Na pátek žádnou připomínku nemáte."
    );
    assert_eq!(read("budíky na zítra"), "Na zítra žádný budík nemáte.");
    assert_eq!(read("budíky"), "Žádné budíky nemáte.");
    let seven = at_day("2026-12-28 07:00");
    let add = |text| {
        let repeat = Repeat::Pracovni;
        tools.reminders.add(seven, text, repeat, false, probe_now())
    };
    add("budíček").unwrap();
    assert_eq!(
        read("budíky na zítra"),
        "Budíky: každý pracovní den v 7:00."
    );
}

fn at_day(text: &str) -> i64 {
    Now::parse(text).unwrap().stamp()
}

/// Připomínka na příchod domů čeká od včerejška, dnes tedy ještě platí.
#[test]
fn homecoming_reminder_belongs_to_today() {
    let (tools, _) = fake_tools("vypis-domu");
    let earlier = Now::parse("2026-12-26 12:00").unwrap();
    let at = earlier.stamp();
    let add = |text| tools.reminders.add(at, text, Repeat::Jednou, true, earlier);
    add("vynést koš").unwrap();
    let read = |text: &str| tools.read_reminders(text, probe_now());
    assert_eq!(
        read("připomínky na dnes"),
        "Připomínky: až přijdete domů vynést koš."
    );
    assert!(read("připomínky na zítra").contains("žádnou"));
}

#[test]
fn other_kinds_are_not_hidden() {
    let tools = probe("krome-toho");
    let read = || tools.run(&Action::SpeakReminders).unwrap();
    let said = read();
    let end = " Kromě toho máte 1 opakovaný úkol a 2 rutiny.";
    assert!(said.ends_with(end), "{said}");
    tools.routines.cancel_all().unwrap();
    let task = "vynést koš každé pondělí";
    tools.tasks.add_at(task, probe_now()).unwrap();
    assert!(read().ends_with(" Kromě toho máte 2 opakované úkoly."));

    let (tools, _) = fake_tools("nic-krome");
    assert_eq!(tools.besides(probe_now()), None);
    let said = tools.run(&Action::SpeakReminders).unwrap();
    assert_eq!(said, "Žádné připomínky nemáte.");
}

#[test]
fn last_list_is_remembered() {
    let tools = probe("posledni-vypis");
    let new = crate::projects::Ask::New("Zahrada".into());
    tools.run(&Action::Project(new)).unwrap();
    for note in ["jedna", "dva", "tři", "čtyři"] {
        tools.run(&Action::Note(note.into())).unwrap();
    }
    for i in 0..7 {
        tools.tasks.add_at(&format!("věc{i}"), probe_now()).unwrap();
    }
    for (seconds, label) in [(900, "vajíčka"), (600, "čaj")] {
        let label = label.into();
        tools.run(&Action::Timer { seconds, label }).unwrap();
    }
    assert_eq!(tools.listed(None), None);
    for (action, kind, count) in [
        (Action::SpeakReminders, wording::Kind::Reminder, 4),
        (Action::SpeakTasks, wording::Kind::Task, 6),
        (
            Action::ListTasks("pravidelné úkoly".into()),
            wording::Kind::Task,
            1,
        ),
        (
            Action::Habit(crate::habits::Ask::List),
            wording::Kind::Habit,
            2,
        ),
        (
            Action::Project(crate::projects::Ask::List),
            wording::Kind::Project,
            1,
        ),
        (Action::SpeakNotes, wording::Kind::Note, 3),
        (Action::TimerStatus, wording::Kind::Timer, 2),
        (Action::SpeakWatches, wording::Kind::Watch, 0),
    ] {
        let said = tools.run(&action).unwrap();
        let listed = tools.listed(None).unwrap();
        assert_eq!((listed.kind, listed.ids.len()), (kind, count), "{said}");
        let all = tools.items(kind, Now::local());
        let name = |id: &String| all.iter().find(|i| i.id == *id).unwrap().entry.name.clone();
        let places: Vec<usize> = listed
            .ids
            .iter()
            .map(|id| said.find(&name(id)).expect(&said))
            .collect();
        assert!(places.is_sorted(), "{said}");
    }
    assert_eq!(tools.listed(Some(wording::Kind::Task)), None);
    assert!(tools.listed(Some(wording::Kind::Watch)).is_some());
    tools.forget_listed();
    assert_eq!(tools.listed(None), None);
}

#[test]
fn items_say_when_they_are() {
    let tools = probe("polozky");
    let names = |kind| {
        let items = tools.items(kind, probe_now()).into_iter();
        items
            .map(|i| {
                (
                    i.entry.name,
                    i.entry.repeats.is_some_and(|r| r != Repeat::Jednou),
                )
            })
            .collect::<Vec<_>>()
    };
    let one = |name: &str, repeats| (name.to_string(), repeats);
    assert_eq!(
        names(wording::Kind::Task),
        [
            one("zalít kytky", true),
            one("zavolat účetní", false),
            one("koupit mléko", false)
        ]
    );
    assert_eq!(
        names(wording::Kind::Event),
        [
            one("Porada", false),
            one("Zubař", false),
            one("Schůzka s Petrem", false)
        ]
    );
    let routine = &tools.items(wording::Kind::Routine, probe_now())[0];
    assert_eq!(routine.said, "každý den v 9:00: řekni počasí");
    assert_eq!(routine.id, "2026-12-28 09:00:00 řekni počasí Denne");
}

#[test]
fn forgotten_fact_comes_back() {
    let tools = probe("zapomenuty-fakt");
    let run = |action: Action| {
        if action != Action::Undo {
            tools.undo.begin();
        }
        tools.run(&action).unwrap()
    };
    assert_eq!(run(Action::ForgetHeard), "Nic takového si nepamatuji.");
    assert!(tools.memory.remember_from_talk("Pracuje v Brně").unwrap());
    assert_eq!(run(Action::ForgetHeard), "Zapomenuto: Pracuje v Brně.");
    assert!(tools.memory.facts().unwrap().is_empty());
    run(Action::Undo);
    assert_eq!(tools.memory.from_talks().unwrap(), ["Pracuje v Brně"]);

    // Přání o chování se vrátí jako přání, jinak by přestalo platit pro každou odpověď.
    let wish = "Uživatel chce, aby Luna odpovídala stručně.";
    assert!(tools.memory.remember_wish(wish).unwrap());
    run(Action::ForgetHeard);
    run(Action::Undo);
    assert_eq!(tools.memory.wishes().unwrap(), [wish]);
}

#[test]
fn closing_asks_about_unsaved_work() {
    let (tools, fake) = fake_tools("neulozene");
    let ask = |questions: &[Question]| *fake.4.lock().unwrap() = questions.to_vec();
    let done = || std::mem::take(&mut *fake.0.lock().unwrap());
    assert_eq!(tools.dialog_reply("Neukládej."), None);

    ask(&[Question::Save, Question::Name]);
    let close = Action::CloseApp("Spotify".into());
    assert!(tools.run(&close).unwrap().contains("neuložené změny"));
    let reply = tools.dialog_reply("Ulož to.").unwrap();
    let said = tools.run(&Action::AnswerDialog(reply)).unwrap();
    assert!(said.contains("jmenovat"), "{said}");
    let reply = tools.dialog_reply("Nákupní seznam.").unwrap();
    let said = tools.run(&Action::AnswerDialog(reply)).unwrap();
    assert_eq!(said, "Hotovo, Spotify už neběží.");
    let name = r#"answer Name("Nákupní seznam")"#;
    assert_eq!(done(), ["close Spotify", "answer Save", name]);
    assert!(tools.run(&Action::AnswerDialog(Reply::Discard)).is_err());

    // Po jiné větě už „ano“ patří něčemu jinému, výslovná odpověď platí dál.
    ask(&[Question::Save]);
    tools.run(&close).unwrap();
    assert_eq!(tools.dialog_reply("Kolik je hodin?"), None);
    assert_eq!(tools.dialog_reply("Ano."), None);
    assert_eq!(tools.dialog_reply("Neukládej."), Some(Reply::Discard));
    done();

    // Jedno „neukládej“ v povelu platí pro všechny dokumenty, na jiné otázky ne.
    ask(&[Question::Save, Question::Save, Question::Stuck]);
    let all = Action::close("Spotify".into(), Some(Reply::Discard));
    assert!(tools.run(&all).unwrap().contains("natvrdo"));
    let discard = "answer Discard";
    assert_eq!(done(), ["close Spotify", discard, discard]);
}

#[test]
fn own_work_in_the_window_is_counted() {
    let (tools, fake) = fake_tools("vlastni-zasahy");
    *fake.1.lock().unwrap() = screen::sample();
    let counts = |work: &dyn Fn()| {
        let before = tools.touches();
        work();
        tools.touches() != before
    };
    let run = |action: Action| drop(tools.run(&action));
    assert!(counts(&|| run(Action::PressKey(PageKey::Enter))));
    assert!(counts(&|| run(Action::Click(Target::Number(0)))));
    // Označení celého textu i jeho přepsání.
    assert!(counts(&|| drop(tools.selected(true))));
    let was = Selected {
        window: 1,
        text: "text".into(),
        editable: true,
    };
    assert!(counts(&|| drop(tools.replace(&was, "jiný text"))));
    assert!(!counts(&|| drop(tools.selected(false))));
    assert!(!counts(&|| run(Action::ReadAloud)));
    assert!(!counts(&|| run(Action::Volume(Volume::Up))));
}

#[test]
fn old_view_is_never_clicked() {
    let (tools, fake) = fake_tools("stary-pohled");
    let pay = Action::Click(Target::Named("zaplatit objednávku".into()));
    *fake.1.lock().unwrap() = screen::sample();
    assert!(matches!(tools.rule(&pay, false), Rule::Firm(_)));
    // Vepředu je teď správce hesel, pohled na obchod už neplatí.
    fake.1.lock().unwrap().app = "keepass".into();
    let _ = tools.rule(&pay, false);
    *fake.1.lock().unwrap() = View {
        app: "keepass".into(),
        ..View::default()
    };
    assert!(tools.run(&pay).is_err());
    assert!(fake.0.lock().unwrap().is_empty());
}

#[test]
fn claude_stays_in_the_window_it_was_shown() {
    let (tools, fake) = fake_tools("cizi-okno");
    *fake.1.lock().unwrap() = screen::sample();
    let mail = || View {
        app: "outlook".into(),
        ..screen::sample()
    };
    let click = Action::Click(Target::Number(4));
    assert!(tools.run(&Action::ReadScreen).is_err());
    tools.show_to_claude(Some("chrome".into()));
    assert!(tools.run(&Action::ReadScreen).unwrap().contains("[4]"));
    // Uživatel si mezitím nechá přečíst poštu, Claudova čísla tím neplatí pro ni.
    *fake.1.lock().unwrap() = mail();
    tools.run(&Action::ReadAloud).unwrap();
    assert!(tools.run(&Action::ReadScreen).is_err());
    assert!(tools.run(&Action::KeyForClaude(PageKey::Enter)).is_err());
    assert!(tools.run(&click).is_err());
    assert!(fake.0.lock().unwrap().is_empty());
    assert!(!fake.0.lock().unwrap().iter().any(|a| a.starts_with("key")));
    // Po kliknutí se objeví jiný program, jeho obsah Claude nedostane.
    *fake.1.lock().unwrap() = screen::sample();
    tools.run(&Action::ReadScreen).unwrap();
    *fake.1.lock().unwrap() = mail();
    assert!(!tools.after_action(true).unwrap().contains("[4]"));
    // Do záznamu nejde nic z obsahu.
    let log = tools.db.search("", None, 50).unwrap();
    assert!(
        !log.iter()
            .any(|e| e.text.contains("košík") || e.text.contains("spotřebiče"))
    );
}

#[test]
fn claude_clicks_by_picture_only_where_allowed() {
    let (tools, fake) = fake_tools("snimek");
    let done = || std::mem::take(&mut *fake.0.lock().unwrap());
    let mut page = screen::sample();
    page.elements.retain(|e| e.value.is_empty());
    let mut pay = page.elements[0].clone();
    (pay.name, pay.at) = ("Zaplatit".into(), (121, 71));
    page.elements.push(pay);
    *fake.1.lock().unwrap() = page.clone();
    let click = |x, y, what: &str| Action::ClickAt {
        x,
        y,
        what: what.into(),
        double: false,
    };
    // Bez svolení a bez snímku nic.
    assert!(tools.run(&Action::Look).is_err());
    assert!(tools.run(&click(1, 1, "mapa")).is_err());
    assert!(done().is_empty() && tools.take_picture().is_none());

    tools.show_to_claude(Some("chrome".into()));
    assert!(tools.run(&Action::Look).unwrap().contains("800 × 600"));
    assert_eq!(done(), ["shot ForClaude"]);
    assert!(tools.take_picture().is_some() && tools.take_picture().is_none());
    // Claude tvrdí něco jiného, než co na tom místě opravdu je.
    assert!(matches!(
        tools.rule(&click(10, 10, "Další"), false),
        Rule::Firm(_)
    ));
    assert!(matches!(
        tools.rule(&click(5, 5, "Koupit"), false),
        Rule::Firm(_)
    ));
    // Místo, které okno nepopisuje, se poprvé schvaluje.
    let map = click(300, 200, "Brno na mapě");
    assert!(matches!(tools.rule(&map, false), Rule::Ask(_)));
    tools.run(&map).unwrap();
    assert_eq!(done(), ["click at (701, 451) false", "shot ForClaude"]);
    assert_eq!(tools.rule(&map, false), Rule::Allow);
    assert!(tools.run(&click(900, 10, "mimo")).is_err());

    // S vyplněným číslem karty Claude snímek nedostane.
    tools.run(&Action::Look).unwrap();
    tools.take_picture();
    let mut card = page.elements[0].clone();
    (card.name, card.value) = ("Číslo karty".into(), "4111 1111 1111 1111".into());
    page.elements.push(card);
    *fake.1.lock().unwrap() = page;
    assert!(tools.run(&Action::Look).is_err());
    assert!(tools.take_picture().is_none());
    // Starý snímek tím přestal platit a nový rozhovor svolení ruší.
    assert!(tools.run(&map).is_err());
    tools.show_to_claude(None);
    assert!(matches!(tools.rule(&map, false), Rule::Allow));
    let here = |text: &str| Action::WriteHere {
        text: text.into(),
        submit: false,
    };
    assert!(tools.run(&here("ahoj")).is_err());
    assert!(matches!(tools.rule(&here("ahoj"), false), Rule::Ask(_)));
}

#[test]
fn working_in_browser_is_allowed_by_site() {
    let (tools, fake) = fake_tools("prace-na-webu");
    let page = |address: &str| {
        let mut page = screen::whole_sample();
        let mut all = page.elements.iter_mut();
        let field = all.rfind(|e| e.kind == Kind::Field).unwrap();
        field.value = address.into();
        *fake.1.lock().unwrap() = page;
    };
    let write = Action::WriteHere {
        text: "ahoj".into(),
        submit: false,
    };
    let asks = || tools.permitted(&write, true).0 != Rule::Allow;
    page("obchod.cz/pracky?z=https://posta.cz");
    let (_, scope) = tools.permitted(&write, false);
    tools.grants.allow(&[scope], true);
    assert!(!asks());
    page("https://OBCHOD.cz/kosik");
    assert!(!asks());
    for other in [
        "posta.cz/nova",
        "obchod.cz@posta.cz",
        "obchod.cz.zlo.cz",
        "chrome://settings",
        "",
        "jak napsat",
    ] {
        page(other);
        assert!(asks(), "{other}");
    }
    // Bez adresy není jasné, čeho by se povolení týkalo.
    page("");
    assert!(!tools.permitted(&write, false).1.can_last());
    // V záznamu je, že se Luna neptala.
    let log = tools.db.search("", None, 50).unwrap();
    assert!(log.iter().any(|e| e.text.starts_with("podle povolení: ")));
}

#[test]
fn terminal_takes_only_what_was_allowed() {
    let (tools, fake) = fake_tools("terminal");
    let done = || std::mem::take(&mut *fake.0.lock().unwrap());
    let run = |purpose: Option<&str>| Action::Terminal {
        command: "git status".into(),
        purpose: purpose.map(Into::into),
    };
    // Bez otázky nic a jedno svolení platí jen jednou.
    assert!(tools.run(&run(None)).is_err());
    assert!(matches!(tools.rule(&run(None), false), Rule::Ask(_)));
    assert!(tools.run(&run(None)).unwrap().contains("Hotovo"));
    assert_eq!(done(), ["terminal New git status"]);
    assert!(tools.run(&run(None)).is_err());

    // Mezi otázkou a odpovědí se dostal dopředu jiný terminál.
    tools.rule(&run(Some("Ukážu změny.")), false);
    *fake.1.lock().unwrap() = View {
        app: "windowsterminal".into(),
        ..View::default()
    };
    assert!(tools.run(&run(Some("Ukážu změny."))).is_err());
    tools.rule(&run(Some("Ukážu změny.")), false);
    let said = tools.run(&run(Some("Ukážu změny."))).unwrap();
    assert!(said.contains("vystup"));
    assert_eq!(done(), ["terminal Front(7) git status"]);

    // Klikat, psát ani fotit v něm Claude nesmí dál.
    tools.show_to_claude(Some("windowsterminal".into()));
    assert!(tools.run(&Action::ReadScreen).is_err() && tools.run(&Action::Look).is_err());
    assert!(tools.run(&Action::KeyForClaude(PageKey::Enter)).is_err());
    assert!(matches!(
        tools.rule(&Action::ReadTerminal, false),
        Rule::Ask(_)
    ));
    assert!(matches!(
        tools.rule(&Action::StopTerminal, false),
        Rule::Ask(_)
    ));
    let (picture, text) = tools.picture(&Source::Window).unwrap();
    assert!(picture.is_none() && text.contains("chyba"));

    // Vypínač v nastavení.
    tools.db.store().change(|s| s.terminal = false).unwrap();
    tools.rule(&run(None), false);
    assert!(tools.run(&run(None)).is_err() && tools.run(&Action::ReadTerminal).is_err());
    assert!(done().is_empty());
    let log = tools.db.search("", None, 50).unwrap();
    assert!(!log.iter().any(|e| e.text.contains("vystup")));
}

#[test]
fn enter_cannot_pay_unasked() {
    let (tools, fake) = fake_tools("enter");
    let page = screen::sample();
    let at = |name: &str| {
        page.elements
            .iter()
            .find(|e| e.name.contains(name))
            .cloned()
    };
    *fake.1.lock().unwrap() = page.clone();
    let enter = Action::PressKey(PageKey::Enter);
    *fake.3.lock().unwrap() = at("Zaplatit");
    assert!(matches!(tools.rule(&enter, false), Rule::Firm(_)));
    assert!(matches!(
        tools.rule(&Action::KeyForClaude(PageKey::Enter), false),
        Rule::Firm(_)
    ));
    *fake.3.lock().unwrap() = at("Hledat");
    assert_eq!(tools.rule(&enter, false), Rule::Allow);
    assert!(matches!(
        tools.rule(&Action::KeyForClaude(PageKey::Enter), false),
        Rule::Ask(_)
    ));
    // Neznámé místo na stránce s placením.
    *fake.3.lock().unwrap() = None;
    assert!(matches!(tools.rule(&enter, false), Rule::Firm(_)));
    let card = Action::Write {
        field: None,
        text: "4111 1111 1111 1111".into(),
        submit: false,
    };
    assert!(tools.run(&card).unwrap().contains("sám"));
    assert!(fake.0.lock().unwrap().is_empty());
}

#[test]
fn anonymous_mode_leaves_the_plan_alone() {
    let (tools, _) = fake_tools("anonymni-plan");
    tools.tasks.add("zavolat účetní").unwrap();
    tools.db.store().set_anonymous(true);
    for action in [
        Action::TaskDone("účetní".into()),
        Action::Habit(crate::habits::Ask::Remove("běhat".into())),
        Action::Project(crate::projects::Ask::Finish("web".into())),
        Action::Time(crate::tracking::Ask::Stop),
    ] {
        assert_eq!(tools.run(&action).unwrap(), NOT_SAVED.now(), "{action:?}");
    }
    assert_eq!(tools.tasks.count(), 1);

    // Co se neuložilo, není hotový krok a není co vracet.
    let note = tools.run_in_plan(1, &Action::Note("mléko".into())).unwrap();
    let differs = Check::Differs("poznámka nepřibyla".into());
    assert_eq!(note, (NOT_SAVED.now().into(), differs));
    tools
        .run_in_plan(1, &Action::SetCity("Brno".into()))
        .unwrap();
    assert_eq!(tools.undo.look(1, 0, |steps| steps.len()), 0);
}

#[test]
fn anonymous_timer_stays_anonymous() {
    let (tools, _) = fake_tools("anonymni-casovac");
    tools.db.store().set_anonymous(true);
    tools.timers.set(1, "tajné").unwrap();
    assert_eq!(
        tools.run(&Action::SetAddress("Honzo".into())).unwrap(),
        NOT_SAVED.now()
    );
    tools.db.store().set_anonymous(false);
    std::thread::sleep(Duration::from_millis(2100));
    let due = tools.due();
    assert!(due.len() == 1 && due[0].1, "{due:?}");
}

#[test]
fn calls_are_validated() {
    let ok = |n, v| Action::from_call(n, &v).unwrap();
    assert_eq!(
        ok("volume", json!({"change": "set", "percent": 30})),
        Action::Volume(Volume::Set(30))
    );
    assert_eq!(
        ok("open_url", json!({"url": "https://seznam.cz/a?b=1"})),
        Action::OpenUrl("https://seznam.cz/a?b=1".into())
    );
    for (name, input) in [
        ("volume", json!({"change": "set"})),
        ("volume", json!({"change": "set", "percent": 101})),
        ("volume", json!({})),
        (
            "open_url",
            json!({"url": "file:///C:/Windows/System32/calc.exe"}),
        ),
        ("open_url", json!({"url": "shell:startup"})),
        (
            "open_url",
            json!({"url": "https://seznam.cz@evil.example/"}),
        ),
        ("open_url", json!({"url": "https://a.cz/ \"--flag"})),
        ("open_url", json!({"url": "https://"})),
        ("format_disk", json!({})),
    ] {
        assert!(Action::from_call(name, &input).is_err(), "{name} {input}");
    }
}

#[test]
fn web_content_requires_consent() {
    let url = Action::OpenUrl("https://a.cz".into());
    let rule = |a: &Action, untrusted| policy::judge(a, None, untrusted);
    assert!(rule(&url, false) == Rule::Allow);
    assert!(matches!(rule(&url, true), Rule::Ask(_)));
}

#[test]
fn every_tool_is_handled() {
    for tool in definitions().iter().filter(|t| t.name != FINISH) {
        let error = Action::from_call(&tool.name, &json!({}));
        assert!(
            !format!("{error:?}").contains("neznámý nástroj"),
            "{}",
            tool.name
        );
    }
}

#[test]
fn last_change_goes_back() {
    let (tools, fake) = fake_tools("zpatky");
    let run = |action: Action| {
        if action != Action::Undo {
            tools.undo.begin();
        }
        let said = tools.run(&action).unwrap();
        (said, std::mem::take(&mut *fake.0.lock().unwrap()))
    };
    assert!(run(Action::Undo).0.contains("není co vracet"));

    run(Action::Volume(Volume::Mute));
    let (said, done) = run(Action::Undo);
    assert_eq!(done, ["volume Set(70)", "volume Unmute"]);
    assert_eq!(said, "Hlasitost je zpátky na 70 procentech.");

    run(Action::Window {
        app: None,
        place: Place::Left,
    });
    assert_eq!(run(Action::Undo).1, ["window 5 back"]);

    // Spotify běží, znovu otevřít se dá jen zavřená aplikace.
    run(Action::CloseApp("Spotify".into()));
    assert_eq!(run(Action::Undo).1, ["app Spotify"]);
    fake.4.lock().unwrap().push(Question::Save);
    run(Action::CloseApp("Spotify".into()));
    assert!(run(Action::Undo).0.contains("není co vracet"));

    run(Action::AddTask("koupit mléko".into()));
    run(Action::AddTask("zavolat účetní".into()));
    run(Action::TaskDone("mléko".into()));
    assert_eq!(tools.tasks.count(), 1);
    run(Action::Undo);
    assert_eq!(tools.tasks.spoken(), "Úkoly: koupit mléko; zavolat účetní.");
    run(Action::Undo);
    assert_eq!(tools.tasks.spoken(), "Úkoly: koupit mléko.");
    run(Action::Undo);
    assert_eq!(tools.tasks.count(), 0);

    run(Action::Timer {
        seconds: 600,
        label: String::new(),
    });
    run(Action::CancelTimers);
    run(Action::Undo);
    assert!(tools.timers.remaining().contains("zbývá"));

    use crate::stopwatch::Ask;
    run(Action::Stopwatch(Ask::Start));
    run(Action::Stopwatch(Ask::Stop));
    let (said, _) = run(Action::Undo);
    assert_eq!(said, "Stopky jsou zpátky, jak byly.");
    assert!(tools.stopwatch.all()[0].since.is_some());
    run(Action::Stopwatch(Ask::Reset));
    run(Action::Undo);
    assert_eq!(tools.stopwatch.all().len(), 1);
    // Samotný dotaz není co vracet, vrátí se až spuštění.
    run(Action::Stopwatch(Ask::Show));
    run(Action::Undo);
    assert!(tools.stopwatch.all().is_empty());

    let at = Now::local().stamp() + 3600;
    let remind = Action::Remind {
        at,
        text: "zubař".into(),
        repeat: Repeat::default(),
        home: false,
    };
    run(remind);
    run(Action::CancelReminders);
    run(Action::Undo);
    assert_eq!(tools.reminders.all().len(), 1);

    run(Action::SetAlerts(false));
    run(Action::SetStyle(Style::Kamarad));
    run(Action::Undo);
    let set = tools.db.store().get();
    assert_eq!(
        (set.styl, set.upozorneni),
        (Settings::default().styl, false)
    );

    run(Action::Note("první".into()));
    run(Action::Note("druhá".into()));
    run(Action::Undo);
    assert_eq!(tools.notes.last(5).unwrap().len(), 1);

    // Co vrátit nejde, se řekne a nevrátí se místo toho něco staršího.
    run(Action::OpenUrl("https://a.cz".into()));
    assert!(run(Action::Undo).0.starts_with("Tohle vrátit nejde"));
    assert_eq!(tools.notes.last(5).unwrap().len(), 1);
}

fn output(id: &str, name: &str, form: Form) -> Output {
    Output {
        id: id.into(),
        name: name.into(),
        form,
    }
}

const SPEAKERS: &str = "Speakers (Realtek(R) Audio)";
const HEADPHONES: &str = "Headphones (3- Arctis Nova 7)";

fn levels(percents: &[u8]) -> Vec<Level> {
    let all = percents.iter().enumerate();
    all.map(|(monitor, &percent)| Level { monitor, percent })
        .collect()
}

/// Provede akci jako novou větu. Vrátí, co Luna řekla, a co se na počítači stalo.
fn told_and_done(tools: &Tools, fake: &Fake, action: Action) -> (String, Vec<String>) {
    if action != Action::Undo {
        tools.undo.begin();
    }
    let said = match tools.run(&action) {
        Ok(said) => said,
        Err(e) => e.downcast_ref::<Told>().unwrap().0.clone(),
    };
    (said, std::mem::take(&mut *fake.0.lock().unwrap()))
}

#[test]
fn sound_output_settings() {
    let (tools, fake) = fake_tools("nastaveni-vystup");
    let to = |name: &str| Action::Output(name.into());
    let run = |action| told_and_done(&tools, &fake, action);
    let connect = |outputs: &[Output]| fake.9.lock().unwrap().outputs = outputs.to_vec();
    let speakers = output("a", SPEAKERS, Form::Speakers);
    connect(&[speakers.clone(), output("b", HEADPHONES, Form::Headphones)]);
    fake.9.lock().unwrap().output = "a".into();

    assert_eq!(tools.resolve(&to("sluchátka")), Resolved::Same);
    let (said, done) = run(to("sluchátka"));
    assert_eq!(said, format!("Zvuk jde do {HEADPHONES}."));
    assert_eq!(done, ["output b"]);
    assert_eq!(run(Action::Undo).1, ["output a"]);
    assert_eq!(run(to("Arctis")).1, ["output b"]);
    assert_eq!(run(to("reproduktory")).1, ["output a"]);
    assert_eq!(run(to(HEADPHONES)).1, ["output b"]);
    // Jméno zkomolené přepisem řeči: blízké najde hned, slabou podobu nabídne v otázce.
    assert_eq!(run(to("arktys")).1, ["output b"]);
    let Resolved::Which { names, .. } = tools.resolve(&to("harktis")) else {
        panic!("{:?}", tools.resolve(&to("harktis")));
    };
    assert_eq!(names[0].value, HEADPHONES);
    assert_eq!(tools.resolve(&to("Jabra")), Resolved::Nothing);

    let (said, done) = run(to("Jabra"));
    assert_eq!(said, "Výstup Jabra mezi připojenými výstupy nevidím.");
    assert!(done.is_empty());
    connect(std::slice::from_ref(&speakers));
    assert_eq!(
        run(to("sluchátka")).0,
        "Sluchátka mezi připojenými výstupy nevidím."
    );
    connect(&[output("c", "LG ULTRAGEAR", Form::Other)]);
    assert_eq!(
        run(to("reproduktory")).0,
        "Reproduktory mezi připojenými výstupy nevidím."
    );

    // Druh prozradí i jméno, když ho Windows neuvedou.
    let two = [
        speakers,
        output("b", HEADPHONES, Form::Headphones),
        output("d", "Headset (Jabra)", Form::Other),
    ];
    connect(&two);
    let Resolved::Which { names, .. } = tools.resolve(&to("sluchátka")) else {
        panic!("dvoje sluchátka");
    };
    let names: Vec<_> = names.into_iter().map(|n| n.value).collect();
    assert_eq!(names, [HEADPHONES, "Headset (Jabra)"]);
    assert_eq!(run(to("sluchátka Jabra")).1, ["output d"]);
}

#[test]
fn failed_output_opens_the_sound_settings() {
    let (tools, fake) = fake_tools("nastaveni-vystup-chyba");
    {
        let mut panel = fake.9.lock().unwrap();
        panel.outputs = vec![
            output("a", SPEAKERS, Form::Speakers),
            output("b", HEADPHONES, Form::Headphones),
        ];
        panel.output = "a".into();
        panel.stuck = true;
    }
    let (said, done) = told_and_done(&tools, &fake, Action::Output("sluchátka".into()));
    assert_eq!(said, "Přepnout to nešlo, otevřela jsem nastavení zvuku.");
    assert_eq!(done, ["sound settings"]);
    let (said, done) = told_and_done(&tools, &fake, Action::Undo);
    assert!(said.contains("není co vracet") && done.is_empty(), "{said}");
}

#[test]
fn brightness_settings() {
    let (tools, fake) = fake_tools("nastaveni-jas");
    let floor = "Nastavila jsem 10 procent, tmavší obrazovka by nebyla vidět.";
    for (before, change, after, wanted) in [
        (
            &[70, 20][..],
            Brightness::Set(40),
            &[40, 40][..],
            "Jas je 40 procent.",
        ),
        (&[70], Brightness::Set(100), &[100], "Jas je 100 procent."),
        (&[50], Brightness::Up, &[60], "Jas je 60 procent."),
        (&[95], Brightness::Up, &[100], "Jas je 100 procent."),
        (&[50], Brightness::Down, &[40], "Jas je 40 procent."),
        (&[50], Brightness::Set(5), &[10], floor),
        (&[12], Brightness::Down, &[10], floor),
        (&[20], Brightness::Down, &[10], "Jas je 10 procent."),
        (
            &[50, 12],
            Brightness::Down,
            &[40, 10],
            "Jas je 40 a 10 procent.",
        ),
    ] {
        fake.9.lock().unwrap().levels = levels(before);
        let (said, _) = told_and_done(&tools, &fake, Action::Brightness(change));
        assert_eq!(said, wanted, "{before:?} {change:?}");
        assert_eq!(fake.9.lock().unwrap().levels, levels(after), "{before:?}");
        told_and_done(&tools, &fake, Action::Undo);
        assert_eq!(fake.9.lock().unwrap().levels, levels(before), "{change:?}");
    }
    // Když se změní jen některý monitor, vrátí se i ten.
    fake.9.lock().unwrap().levels = levels(&[70, 20]);
    fake.9.lock().unwrap().stuck = true;
    assert!(tools.run(&Action::Brightness(Brightness::Set(40))).is_err());
    assert_eq!(fake.9.lock().unwrap().levels, levels(&[70, 20]));
    fake.0.lock().unwrap().clear();

    fake.9.lock().unwrap().levels.clear();
    let (said, done) = told_and_done(&tools, &fake, Action::Brightness(Brightness::Up));
    assert_eq!(said, "Tenhle monitor jas po kabelu změnit nedovolí.");
    assert!(done.is_empty());
}

#[test]
fn bluetooth_settings() {
    let (tools, fake) = fake_tools("nastaveni-bluetooth");
    let run = |action| told_and_done(&tools, &fake, action);
    let rule = |action| tools.permitted(&action, false);
    let have = |on| fake.9.lock().unwrap().bluetooth = on;
    let (on, off) = (Action::Bluetooth(true), Action::Bluetooth(false));
    let question = "Pozor, vypnu Bluetooth. Odpojí se sluchátka, myš i klávesnice, které přes \
                    něj jdou. Mám pokračovat?";
    let asks = (Rule::Ask(question.into()), Scope::default());

    // Bez zařízení se není na co ptát.
    assert_eq!(rule(off.clone()).0, Rule::Allow);
    for action in [&on, &off] {
        let (said, done) = run(action.clone());
        assert_eq!(said, "Tenhle počítač Bluetooth nemá.");
        assert!(done.is_empty());
    }

    have(Some(false));
    assert_eq!(rule(on.clone()).0, Rule::Allow);
    // Vypnuté už nic neodpojí.
    assert_eq!(rule(off.clone()).0, Rule::Allow);
    assert_eq!(run(on.clone()).1, ["bluetooth true"]);
    assert_eq!(rule(off.clone()), asks);
    // Vrácení, které by ho vyplo, se ptá stejně.
    assert_eq!(rule(Action::Undo), asks);
    assert_eq!(run(Action::Undo).1, ["bluetooth false"]);

    have(Some(true));
    assert_eq!(run(off).1, ["bluetooth false"]);
    assert_eq!(rule(Action::Undo).0, Rule::Allow);
    assert_eq!(run(Action::Undo).1, ["bluetooth true"]);

    let (said, done) = run(on);
    assert_eq!(said, "Bluetooth už je zapnutý.");
    assert!(done.is_empty());
    let (said, done) = run(Action::Undo);
    assert!(said.contains("není co vracet") && done.is_empty(), "{said}");
}

#[test]
fn refused_bluetooth_settings_leave_nothing_to_undo() {
    let (tools, fake) = fake_tools("nastaveni-bluetooth-odmitnuto");
    {
        let mut panel = fake.9.lock().unwrap();
        panel.bluetooth = Some(true);
        panel.refused = true;
    }
    let (said, done) = told_and_done(&tools, &fake, Action::Bluetooth(false));
    assert_eq!(
        said,
        "Windows přepnout Bluetooth nedovolily, nic jsem nezměnila."
    );
    assert!(done.is_empty());
    fake.9.lock().unwrap().refused = false;
    let (said, done) = told_and_done(&tools, &fake, Action::Undo);
    assert!(said.contains("není co vracet") && done.is_empty(), "{said}");
}

/// Krok, který vrátit nejde, nezdrží ostatní a řekne se.
#[test]
fn failed_step_does_not_stop_going_back() {
    let (tools, fake) = fake_tools("zpatky-castecne");
    let window = Action::Window {
        app: Some("Google Chrome".into()),
        place: Place::Left,
    };
    tools.undo.begin();
    tools.undo.push(Step::Do(Action::Volume(Volume::Mute)));
    tools.undo.push(Step::Do(window.clone()));
    tools.undo.push(Step::Do(Action::Volume(Volume::Up)));
    *fake.8.lock().unwrap() = 1;
    let problem = tools.run(&Action::Undo).unwrap_err();
    assert_eq!(*fake.0.lock().unwrap(), ["volume Up", "volume Mute"]);
    let told = &problem.downcast_ref::<Told>().unwrap().0;
    assert!(told.contains("Zvuk je vypnutý.") && told.contains("okno není otevřené"));

    // Když se nevrátí nic, je to obyčejná chyba.
    tools.undo.begin();
    tools.undo.push(Step::Do(window));
    *fake.8.lock().unwrap() = 1;
    let problem = tools.run(&Action::Undo).unwrap_err();
    assert!(problem.downcast_ref::<Told>().is_none());
}

#[test]
fn undo_asks_like_the_action_itself() {
    let (tools, _) = fake_tools("zpatky-svoleni");
    tools.undo.begin();
    tools
        .undo
        .push(Step::Do(Action::CloseApp("Spotify".into())));
    let close = tools.rule(&Action::CloseApp("Spotify".into()), false);
    assert_eq!(tools.rule(&Action::Undo, false), close);
}

#[test]
fn focus_keeps_news_for_the_end() {
    let (tools, fake) = fake_tools("soustredeni");
    let done = || std::mem::take(&mut *fake.0.lock().unwrap());
    let set = |s: &mut Settings| s.soustredeni_ztlumit = "Discord, Slack, WhatsApp".into();
    tools.db.store().change(set).unwrap();
    let news = || ("Stahování skončilo.".to_string(), false);
    assert_eq!(tools.focus.hold(news()), Some(news()));

    let said = tools.run(&Action::Focus(Now::local().stamp() + 3600));
    assert!(said.unwrap().ends_with("Zvuk jsem vypnula: Slack."));
    assert_eq!(done(), ["mute Slack true", "mute WhatsApp true"]);
    // Na aplikaci se sahá jen jednou, uživatel si ji může zapnout zpátky.
    tools.check_focus();
    assert!(done().is_empty());
    assert_eq!(tools.focus.hold(news()), None);
    assert!(tools.due().is_empty());

    // Po restartu soustředění trvá a ví se, komu zvuk vrátit.
    let again = Focus::open(tools.db.clone()).unwrap();
    assert!(again.is_on());

    let said = tools.run(&Action::EndFocus).unwrap();
    assert_eq!(said, "Soustředění skončilo. Mezitím: Stahování skončilo.");
    assert_eq!(done(), ["mute Slack false"]);
    assert!(!tools.focus.is_on() && !tools.focus.is_due());

    // Čas vyprší sám.
    tools.run(&Action::Focus(Now::local().stamp() + 1)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let due = tools.due();
    assert_eq!(due.len(), 1);
    assert!(due[0].0.ends_with("Nic vám neuteklo."));
}

#[test]
fn event_brings_its_tasks_and_notes() {
    let (tools, _) = fake_tools("souvisejici");
    for task in [
        "poslat Petrovi nabídku",
        "koupit mléko",
        "opravit schůzkový kalendář",
    ] {
        tools.tasks.add(task).unwrap();
    }
    tools.notes.add("Petr chce slevu deset procent.").unwrap();
    tools.notes.add("heslo k wifi je na lednici").unwrap();
    assert_eq!(
        tools.related("Schůzka s Petrem"),
        " K tomu máte v úkolech: poslat Petrovi nabídku. V poznámkách: Petr chce slevu deset procent."
    );
    assert_eq!(tools.related("Porada"), "");
    assert_eq!(tools.related("Oběd s Janou"), "");
}

/// Okno s danými prvky, na které jde kliknout.
fn window(app: &str, names: &[&str]) -> View {
    let element = |name: &&str| Element {
        kind: Kind::Item,
        name: (*name).into(),
        visible: true,
        enabled: true,
        ..Element::default()
    };
    View {
        window: 1,
        app: app.into(),
        elements: names.iter().map(element).collect(),
        ..View::default()
    }
}

fn target(name: &str) -> Target {
    Target::Named(name.into())
}

fn drag(from: &str, to: &str) -> Action {
    let (from, to) = (target(from), target(to));
    Action::Drag { from, to }
}

fn keys(ctrl: bool, alt: bool, shift: bool, key: Pressed) -> Action {
    Action::Keys(Chord {
        ctrl,
        alt,
        shift,
        win: false,
        key,
    })
}

fn save_as() -> Action {
    keys(true, false, true, Pressed::Char('S'))
}

#[test]
fn keys_and_drag_ask_every_time() {
    let (tools, fake) = fake_tools("zkratky-svoleni");
    *fake.1.lock().unwrap() = window("word", &["Obrázek 1", "Koš"]);
    for action in [
        Action::Shortcut(Shortcut::Save),
        Action::Shortcut(Shortcut::Paste),
        Action::RightClick(None),
        Action::RightClick(Some(target("koš"))),
    ] {
        assert_eq!(tools.rule(&action, false), Rule::Allow, "{action:?}");
    }
    for danger in [
        keys(false, true, false, Pressed::F(4)),
        keys(false, false, true, Pressed::Delete),
        keys(true, false, false, Pressed::Delete),
    ] {
        let rule = tools.rule(&danger, false);
        assert!(matches!(rule, Rule::Firm(_)), "{danger:?}: {rule:?}");
    }
    // Ani povolené klikání v okně, ani „a už se neptej“ tu neplatí.
    tools.grants.allow(&[Scope::working("word")], true);
    for (action, question) in [
        (save_as(), "Mám stisknout Ctrl+Shift+S v okně Word?"),
        (
            keys(false, false, false, Pressed::F(4)),
            "Mám stisknout F4 v okně Word?",
        ),
        // Názvy jsou z obrazovky, ne z věty.
        (drag("obrázek", "koš"), "Mám přetáhnout Obrázek 1 na Koš?"),
    ] {
        for _ in 0..2 {
            let (rule, scope) = tools.permitted(&action, false);
            assert_eq!(rule, Rule::Ask(question.into()));
            assert!(!scope.can_last());
            assert!(tools.grants.allow(&[scope], true).is_empty());
        }
    }
    assert!(fake.0.lock().unwrap().is_empty());
}

#[test]
fn keys_and_mouse_reach_the_window() {
    let (tools, fake) = fake_tools("zkratky-provedeni");
    *fake.1.lock().unwrap() = window("word", &["Nový soubor", "Obrázek", "Koš"]);
    let run = |action: Action| {
        tools.undo.begin();
        tools.rule(&action, false);
        tools.run(&action).unwrap()
    };
    for action in [
        Action::Shortcut(Shortcut::Save),
        save_as(),
        Action::RightClick(None),
        Action::RightClick(Some(target("nový soubor"))),
        drag("obrázek", "koš"),
    ] {
        assert_eq!(run(action), "Hotovo.");
    }
    let done = [
        "chord Ctrl+S",
        "chord Ctrl+Shift+S",
        "right click",
        "right click Nový soubor",
        "drag Obrázek na Koš",
    ];
    assert_eq!(*fake.0.lock().unwrap(), done);
    // Přetažení vrátit nejde, co se dá, řekne Luna.
    let undone = tools.run(&Action::Undo).unwrap();
    assert_eq!(undone, "Tohle vrátit nejde, přetažení vzít zpátky neumím.");
    // Co na obrazovce není, to se řekne.
    for action in [
        Action::RightClick(Some(target("tužka"))),
        drag("tužka", "koš"),
        drag("obrázek", "tužka"),
    ] {
        assert_eq!(tools.rule(&action, false), Rule::Allow);
        assert_eq!(run(action), "„tužka“ na obrazovce nevidím.");
    }
    // Obojí ve stejném prvku přetáhnout nejde.
    assert!(run(drag("koš", "koš")).contains("Koš"));
    assert_eq!(*fake.0.lock().unwrap(), done);
}

fn all_four() -> [Action; 4] {
    [
        Action::Shortcut(Shortcut::Paste),
        save_as(),
        Action::RightClick(Some(target("koš"))),
        drag("obrázek", "koš"),
    ]
}

#[test]
fn keys_and_mouse_stay_out_of_closed_windows() {
    let (tools, fake) = fake_tools("zkratky-zakazane");
    for app in ["windowsterminal", "keepass", "luna"] {
        *fake.1.lock().unwrap() = window(app, &["Obrázek", "Koš"]);
        for action in all_four().into_iter().chain([Action::RightClick(None)]) {
            assert_eq!(tools.rule(&action, false), Rule::Allow, "{app}");
            let problem = tools.run(&action).unwrap_err().to_string();
            let wanted = format!("v okně {app} kvůli bezpečnosti nic neovládám");
            assert_eq!(problem, wanted, "{action:?}");
        }
    }
    // Kurzor je v poli s heslem.
    *fake.1.lock().unwrap() = window("word", &["Obrázek", "Koš", "1Password"]);
    let password = Element {
        kind: Kind::Field,
        name: "Heslo".into(),
        secret: true,
        enabled: true,
        ..Element::default()
    };
    *fake.3.lock().unwrap() = Some(password.clone());
    for action in all_four() {
        tools.rule(&action, false);
        let problem = tools.run(&action).unwrap_err();
        let told = &problem.downcast_ref::<Told>().unwrap().0;
        assert_eq!(told, "Hesla a platební údaje vyplňte prosím sám.");
    }
    // Ani pole s heslem, ani správce hesel v liště se myší neotevírá.
    *fake.3.lock().unwrap() = None;
    fake.1.lock().unwrap().elements.push(password);
    for name in ["heslo", "1Password"] {
        for action in [
            Action::RightClick(Some(target(name))),
            drag("obrázek", name),
            drag(name, "koš"),
        ] {
            tools.rule(&action, false);
            assert!(tools.run(&action).is_err(), "{action:?}");
        }
    }
    assert!(fake.0.lock().unwrap().is_empty());
}

#[test]
fn keys_go_only_to_the_window_from_the_question() {
    let (tools, fake) = fake_tools("zkratky-jine-okno");
    let show = |app: &str| *fake.1.lock().unwrap() = window(app, &["Obrázek", "Koš"]);
    for action in [save_as(), drag("obrázek", "koš")] {
        // Bez otázky nic.
        show("word");
        *tools.view.lock().unwrap() = Some(window("word", &["Obrázek", "Koš"]));
        assert!(tools.run(&action).is_err());
        assert!(matches!(tools.rule(&action, false), Rule::Ask(_)));
        show("excel");
        let problem = tools.run(&action).unwrap_err().to_string();
        assert_eq!(problem, "vepředu je mezitím jiné okno");
        // Svolení tím padlo, i kdyby se okno vrátilo.
        show("word");
        assert!(tools.run(&action).is_err());
    }
    assert!(fake.0.lock().unwrap().is_empty());
}

#[test]
fn hand_on_the_mouse_stops_a_drag() {
    let (tools, fake) = fake_tools("zkratky-ruka");
    let off = |s: &mut Settings| s.prevzeti_ovladani = false;
    tools.db.store().change(off).unwrap();
    *fake.1.lock().unwrap() = window("word", &["Obrázek", crate::hands::TOUCHED]);
    let action = drag("obrázek", crate::hands::TOUCHED);
    assert!(matches!(tools.rule(&action, false), Rule::Ask(_)));
    let problem = tools.run(&action).unwrap_err().to_string();
    assert_eq!(problem, "uživatel si vzal myš nebo klávesnici");
    assert!(fake.0.lock().unwrap().is_empty());
    // Další práce už zastavená není.
    assert!(crate::hands::may_touch().is_ok());
}

/// Oba konce přetažení mohou být přeslechnuté.
#[test]
fn both_ends_of_a_drag_are_found_by_sound() {
    let (tools, fake) = fake_tools("zkratky-preslech");
    *fake.1.lock().unwrap() = window("word", &["Fotografie", "Dokumenty"]);
    // První konec vybere uživatel, druhý pak Luna odhadne sama.
    let heard = vec![drag("potografie", "tokumenti")];
    let choice = *tools.settle(heard, Vec::new()).unwrap_err();
    let (actions, guesses) = choice.pick(0);
    let (actions, guesses) = tools.settle(actions, guesses).unwrap();
    assert_eq!(actions, [drag("Fotografie", "Dokumenty")]);
    let slots: Vec<usize> = guesses.iter().map(|(_, guess)| guess.slot).collect();
    assert_eq!(slots, [0, 1]);
}

/// Čas na výběr čísla uplynul.
pub fn expire_numbers(tools: &Tools) {
    let mut numbered = tools.numbered.lock().unwrap();
    numbered.as_mut().unwrap().until = Instant::now();
}

#[test]
fn number_clicks_what_it_was_shown_at() {
    let (tools, fake) = fake_tools("cisla-klik");
    *fake.1.lock().unwrap() = window("chrome", &["Koupit", "Odeslat", "Nápověda"]);
    let said = tools.run(&Action::ShowNumbers).unwrap();
    assert_eq!(said, "Řekněte číslo.");
    assert!(tools.numbers_shown());
    let known = [0, 1, 3, 4].map(|n| tools.has_number(n));
    assert_eq!(known, [false, true, true, false]);
    // Na stránce mezitím něco přibylo a místní model se na ni podíval.
    let moved = window("chrome", &["Reklama", "Koupit", "Odeslat", "Nápověda"]);
    *fake.1.lock().unwrap() = moved;
    tools.look_for_local(false).unwrap();
    let click = |n| Action::Click(Target::Shown(n));
    assert!(matches!(tools.rule(&click(1), false), Rule::Firm(_)));
    let ask = Rule::Ask("Mám kliknout na „Odeslat“?".into());
    assert_eq!(tools.rule(&click(2), false), ask);
    assert_eq!(tools.rule(&click(3), false), Rule::Allow);
    // Schované štítky výběr nezruší, kliká se až po nich.
    tools.hide_numbers();
    assert!(!tools.numbers_shown());
    assert_eq!(tools.run(&click(3)).unwrap(), "Hotovo.");
    let right = Action::RightClick(Some(Target::Shown(1)));
    assert_eq!(tools.rule(&right, false), Rule::Allow);
    assert_eq!(tools.run(&right).unwrap(), "Hotovo.");
    let done = ["numbers 3", "click Nápověda", "right click Koupit"];
    assert_eq!(*fake.0.lock().unwrap(), done);
    fake.1.lock().unwrap().app = "word".into();
    for action in [click(3), right] {
        let problem = tools.run(&action).unwrap_err().to_string();
        assert_eq!(problem, "vepředu je mezitím jiné okno");
    }
    assert_eq!(*fake.0.lock().unwrap(), done);
}

#[test]
fn drag_by_number_looks_where_the_numbers_were() {
    let (tools, fake) = fake_tools("cisla-pretazeni");
    let (third, bin) = (Target::Shown(3), target("koš"));
    for (from, to, question, done) in [
        (
            third.clone(),
            bin.clone(),
            "Mám přetáhnout Fotka na Koš?",
            "drag Fotka na Koš",
        ),
        (
            bin,
            third.clone(),
            "Mám přetáhnout Koš na Fotka?",
            "drag Koš na Fotka",
        ),
        (
            third,
            Target::Shown(1),
            "Mám přetáhnout Fotka na Obrázek?",
            "drag Fotka na Obrázek",
        ),
    ] {
        *fake.1.lock().unwrap() = window("word", &["Obrázek", "Šipka", "Fotka", "Koš"]);
        tools.run(&Action::ShowNumbers).unwrap();
        // Jméno se hledá v okně, jak bylo s čísly, ne v tom dnešním.
        *fake.1.lock().unwrap() = window("word", &["Koš na papír", "Košík"]);
        let action = Action::Drag { from, to };
        let (actions, guesses) = tools.settle(vec![action.clone()], Vec::new()).unwrap();
        assert!(actions == [action.clone()] && guesses.is_empty());
        assert_eq!(tools.rule(&action, false), Rule::Ask(question.into()));
        assert_eq!(tools.run(&action).unwrap(), "Hotovo.");
        assert_eq!(fake.0.lock().unwrap().last().unwrap(), done);
    }
}

/// Štítky jsou u otázky už schované, prvek bez názvu proto musí jít poznat z ní.
#[test]
fn drag_question_tells_unnamed_elements_apart() {
    let (tools, fake) = fake_tools("cisla-bez-nazvu");
    *fake.1.lock().unwrap() = window("word", &["", "Koš", " "]);
    tools.run(&Action::ShowNumbers).unwrap();
    let drag = |from, to| Action::Drag { from, to };
    for (action, question) in [
        (
            drag(Target::Shown(1), Target::Shown(3)),
            "Mám přetáhnout položka bez názvu číslo 1 na položka bez názvu číslo 3?",
        ),
        (
            drag(Target::Shown(3), target("koš")),
            "Mám přetáhnout položka bez názvu číslo 3 na Koš?",
        ),
        (
            drag(target("koš"), Target::Shown(1)),
            "Mám přetáhnout Koš na položka bez názvu číslo 1?",
        ),
    ] {
        assert_eq!(tools.rule(&action, false), Rule::Ask(question.into()));
    }
    let same = drag(Target::Shown(1), Target::Shown(1));
    tools.rule(&same, false);
    assert_eq!(
        tools.run(&same).unwrap(),
        "Na obrazovce vidím jen jedno „položka bez názvu číslo 1“."
    );
}

#[test]
fn numbers_need_a_window_with_something_to_pick() {
    let (tools, fake) = fake_tools("cisla-okna");
    let show = || tools.run(&Action::ShowNumbers);
    *fake.1.lock().unwrap() = window("word", &[]);
    assert_eq!(show().unwrap(), "V tomhle okně žádná tlačítka nevidím.");
    assert!(!tools.numbers_shown());
    for app in ["windowsterminal", "keepass"] {
        *fake.1.lock().unwrap() = window(app, &["Další"]);
        let problem = show().unwrap_err().to_string();
        let wanted = format!("v okně {app} kvůli bezpečnosti nic neovládám");
        assert_eq!(problem, wanted);
        assert!(!tools.numbers_shown());
    }
    assert!(fake.0.lock().unwrap().is_empty());
    *fake.1.lock().unwrap() = window("word", &["Další"; 120]);
    assert_eq!(show().unwrap(), "Očíslovala jsem prvních 99.");
    assert_eq!(*fake.0.lock().unwrap(), ["numbers 99"]);
    assert!(tools.has_number(99) && !tools.has_number(100));
    // Vracet není co.
    let undone = tools.run(&Action::Undo).unwrap();
    assert!(!undone.contains("nejde"), "{undone}");
}

/// Dá uživateli stažené soubory a dokumenty v dočasné složce. První soubor je nejnovější
/// a obsahem každého je, kde ležel na začátku.
pub fn give_files(fake: &Fake, name: &str, names: &[&str]) -> Trial {
    let trial = Trial::new(name);
    for (days, name) in names.iter().enumerate() {
        trial.file(name, days as u64 + 1);
    }
    let places = [("Stažené soubory", "stazene"), ("Dokumenty", "dokumenty")];
    *fake.10.lock().unwrap() = trial.places(&places);
    trial
}

/// Kde soubory jsou teď: „místo < kde byl na začátku“.
pub fn files_in(trial: &Trial) -> Vec<String> {
    let mut found = Vec::new();
    for folder in ["dokumenty", "dokumenty/Účty", "kos", "stazene"] {
        for entry in std::fs::read_dir(trial.0.join(folder))
            .into_iter()
            .flatten()
        {
            let path = entry.unwrap().path();
            if path.is_file() {
                let name = path.file_name().unwrap().to_string_lossy();
                let was = std::fs::read_to_string(&path).unwrap();
                found.push(format!("{folder}/{name} < {was}"));
            }
        }
    }
    found.sort();
    found
}

fn file_said(text: &str) -> Action {
    crate::local::files::find(text).expect(text)
}

/// Najde soubor a posoudí povel jako u věty. Vrátí akci a otázku, bez otázky prázdnou.
fn judged(tools: &Tools, text: &str) -> (Action, String) {
    let (mut actions, _) = tools.settle(vec![file_said(text)], Vec::new()).unwrap();
    let action = actions.remove(0);
    let (rule, scope) = tools.permitted(&action, false);
    assert!(!scope.can_last(), "{text}");
    // „Souhlasím a už se neptej“ na příští otázce nic nezmění.
    tools.grants.allow(&[scope], true);
    match rule {
        Rule::Ask(question) => (action, question),
        Rule::Allow => (action, String::new()),
        Rule::Firm(question) => panic!("{question}"),
    }
}

const TAKEN: &str = "Soubor s tím jménem už tam je, nic jsem nezměnila.";
const UNASKED: &str = "Na tenhle soubor jsem se nezeptala, nechala jsem ho být.";
const BACK: &str = "Soubor je zpátky.";

#[test]
fn file_change_is_asked_about_done_and_taken_back() {
    let (tools, fake) = fake_tools("soubor-zmeny");
    for (at, text, question, after) in [
        (
            "dokumenty/Faktura 5.pdf",
            "přejmenuj fakturu na faktura březen",
            "Mám přejmenovat Faktura 5.pdf ze složky Dokumenty na faktura březen.pdf?",
            "dokumenty/faktura březen.pdf",
        ),
        // Jiná velikost písmen je pořád tentýž soubor.
        (
            "dokumenty/Faktura 5.pdf",
            "přejmenuj faktura 5 na faktura 5",
            "Mám přejmenovat Faktura 5.pdf ze složky Dokumenty na faktura 5.pdf?",
            "dokumenty/faktura 5.pdf",
        ),
        (
            "stazene/Faktura 5.pdf",
            "přesuň fakturu do dokumentů",
            "Mám přesunout Faktura 5.pdf ze složky Stažené soubory do složky Dokumenty?",
            "dokumenty/Faktura 5.pdf",
        ),
        (
            "stazene/Faktura 5.pdf",
            "přesuň fakturu do složky účty",
            "Mám přesunout Faktura 5.pdf ze složky Stažené soubory do složky Dokumenty, Účty?",
            "dokumenty/Účty/Faktura 5.pdf",
        ),
        (
            "stazene/Faktura 5.pdf",
            "dej fakturu do koše",
            "Mám dát do koše Faktura 5.pdf ze složky Stažené soubory?",
            "kos/Faktura 5.pdf",
        ),
    ] {
        let trial = give_files(&fake, "zmeny", &[at]);
        std::fs::create_dir_all(trial.0.join("dokumenty/Účty")).unwrap();
        let before = [format!("{at} < {at}")];
        // Podruhé se ptá stejně, i když zaznělo „už se neptej“.
        assert_eq!(judged(&tools, text).1, question);
        let (action, asked) = judged(&tools, text);
        assert_eq!(asked, question);
        assert_eq!(files_in(&trial), before, "{text}");

        let (said, _) = told_and_done(&tools, &fake, action.clone());
        assert!(said.contains("Faktura 5.pdf ze složky "), "{said}");
        assert_eq!(files_in(&trial), [format!("{after} < {at}")], "{text}");
        // Jedna otázka platí jednou.
        assert_eq!(told_and_done(&tools, &fake, action).0, UNASKED);

        assert_eq!(tools.rule(&Action::Undo, false), Rule::Allow);
        assert_eq!(told_and_done(&tools, &fake, Action::Undo).0, BACK);
        assert_eq!(files_in(&trial), before, "{text}");
    }
}

#[test]
fn file_that_cannot_change_is_refused_without_asking() {
    let (tools, fake) = fake_tools("soubor-odmitnuti");
    let names = [
        "stazene/Faktura 5.pdf",
        "dokumenty/Faktura 5.pdf",
        "stazene/a.pdf",
    ];
    let trial = give_files(&fake, "odmitnuti", &names);
    let before = files_in(&trial);
    for (text, wanted) in [
        (
            "přejmenuj smlouvu na x",
            "Soubor smlouvu ve vašich složkách nevidím.",
        ),
        (
            "dej smlouvu do koše",
            "Soubor smlouvu ve vašich složkách nevidím.",
        ),
        (
            "přesuň soubor a do účetnictví",
            "Složku Účetnictví nevidím.",
        ),
        ("přejmenuj soubor a na faktura 5", TAKEN),
        // Už se tak jmenuje a už tam je.
        ("přejmenuj soubor a na a", TAKEN),
        ("přesuň soubor a do složky stažené", TAKEN),
    ] {
        let (action, question) = judged(&tools, text);
        assert_eq!(question, "", "{text}");
        assert_eq!(told_and_done(&tools, &fake, action).0, wanted, "{text}");
        assert_eq!(files_in(&trial), before, "{text}");
    }
    // Že se složky nedaly projít celé, se nesmí vydávat za „nevidím“.
    let action = file_said("smaž soubor smlouva");
    let Action::File(ask) = &action else {
        panic!("{action:?}");
    };
    let slow = Trouble::Slow.to_string();
    *tools.file_plan.lock().unwrap() = Some((ask.clone(), Err(slow.clone())));
    assert_eq!(tools.rule(&action, false), Rule::Allow);
    assert_eq!(told_and_done(&tools, &fake, action).0, slow);

    let undone = told_and_done(&tools, &fake, Action::Undo).0;
    assert!(undone.contains("není co vracet"), "{undone}");
    let log = tools.db.search("Nepovedlo", None, 20).unwrap();
    assert!(!log.is_empty());
    for entry in log {
        assert!(!entry.text.contains("stazene"), "{}", entry.text);
    }
}

#[test]
fn unasked_file_is_never_changed() {
    let (tools, fake) = fake_tools("soubor-bez-otazky");
    let trial = give_files(&fake, "bez-otazky", &["stazene/a.pdf"]);
    let find = |text: &str| {
        let settled = tools.settle(vec![file_said(text)], Vec::new());
        settled.unwrap().0.remove(0)
    };
    let run = |action: &Action| told_and_done(&tools, &fake, action.clone()).0;
    let here = ["stazene/a.pdf < stazene/a.pdf"];

    // Bez otázky, a po otázce na něco jiného.
    let recycle = find("smaž soubor a");
    assert_eq!(run(&recycle), UNASKED);
    let (asked, question) = judged(&tools, "přejmenuj soubor a na x");
    assert!(!question.is_empty());
    assert_eq!(run(&recycle), UNASKED);
    assert_eq!(run(&asked), UNASKED);
    assert_eq!(files_in(&trial), here);

    // Obsazené jméno se uvolní, až když se na něj Luna nezeptala.
    let taken = trial.file("stazene/x.pdf", 3);
    let (renamed, question) = judged(&tools, "přejmenuj soubor a na x");
    assert_eq!(question, "");
    std::fs::remove_file(taken).unwrap();
    assert_eq!(run(&renamed), TAKEN);
    assert_eq!(files_in(&trial), here);
}

#[test]
fn file_does_not_come_back_over_another() {
    let (tools, fake) = fake_tools("soubor-zpatky");
    for text in [
        "přejmenuj fakturu na x",
        "přesuň fakturu do dokumentů",
        "dej fakturu do koše",
    ] {
        let trial = give_files(&fake, "zpatky", &["stazene/Faktura 5.pdf"]);
        let (action, _) = judged(&tools, text);
        told_and_done(&tools, &fake, action);
        std::fs::write(trial.0.join("stazene/Faktura 5.pdf"), "nový").unwrap();
        let after = files_in(&trial);
        assert_eq!(after.len(), 2, "{text}");
        assert_eq!(told_and_done(&tools, &fake, Action::Undo).0, TAKEN);
        assert_eq!(files_in(&trial), after, "{text}");
    }
}

/// „Zavřete ho a řekněte to znovu“ nesmí vrátit něco staršího.
#[test]
fn file_comes_back_on_the_next_try() {
    let (tools, fake) = fake_tools("soubor-napodruhe");
    let undo = || told_and_done(&tools, &fake, Action::Undo).0;
    for (text, now) in [
        ("přejmenuj fakturu na x", "stazene/x.pdf"),
        ("přesuň fakturu do dokumentů", "dokumenty/Faktura 5.pdf"),
        ("dej fakturu do koše", "kos/Faktura 5.pdf"),
    ] {
        let at = "stazene/Faktura 5.pdf";
        let trial = give_files(&fake, "napodruhe", &[at]);
        told_and_done(&tools, &fake, Action::Note("mléko".into()));
        let (action, _) = judged(&tools, text);
        told_and_done(&tools, &fake, action);

        let held = locked(&trial.0.join(now));
        assert_eq!(undo(), Trouble::Busy.to_string(), "{text}");
        drop(held);
        let other = trial.file(at, 0);
        assert_eq!(undo(), TAKEN, "{text}");
        std::fs::remove_file(other).unwrap();

        assert_eq!(undo(), BACK, "{text}");
        assert_eq!(files_in(&trial), [format!("{at} < {at}")], "{text}");
        assert_eq!(undo(), "Poznámka je smazaná.", "{text}");
    }
}

#[test]
fn misheard_document_opens() {
    let (tools, fake) = fake_tools("soubor-preslech");
    let open = |name: &str| Action::OpenFile(name.into());
    let trial = give_files(&fake, "preslech", &["stazene/Faktura 5.pdf"]);
    let Resolved::Guessed { action, guess } = tools.resolve(&open("vakturu")) else {
        panic!("{:?}", tools.resolve(&open("vakturu")));
    };
    // Pamatuje se název, cesta by po přesunu neplatila.
    assert_eq!(
        (guess.kind, &*guess.name),
        (crate::similar::Kind::File, "Faktura 5.pdf")
    );
    assert_eq!(tools.guess_rule(&action), Rule::Allow);
    let (said, done) = told_and_done(&tools, &fake, action);
    assert_eq!(said, "Otevírám Faktura 5.pdf.");
    let path = trial.0.join("stazene/Faktura 5.pdf");
    let path: std::path::PathBuf = path.components().collect();
    assert_eq!(done, [format!("place {}", path.display())]);
    let undone = told_and_done(&tools, &fake, Action::Undo).0;
    assert!(undone.starts_with("Tohle vrátit nejde"), "{undone}");

    assert_eq!(tools.resolve(&open("smlouvu")), Resolved::Nothing);
    let missing = tools.run(&open("smlouvu")).unwrap_err();
    assert_eq!(
        missing.to_string(),
        "soubor „smlouvu“ mezi dokumenty nevidím"
    );

    drop(trial);
    let names = ["stazene/Faktura 5.pdf", "dokumenty/Faktura 6.pdf"];
    let _trial = give_files(&fake, "preslech", &names);
    let Resolved::Which { names, .. } = tools.resolve(&open("vakturu")) else {
        panic!("dvě podobné");
    };
    assert_eq!(names.len(), 2);
    // Co se najde i dnes, otevře se nejnovější jako dnes.
    assert_eq!(tools.resolve(&open("fakturu")), Resolved::Same);
    assert_eq!(
        told_and_done(&tools, &fake, open("fakturu")).0,
        "Otevírám Faktura 5.pdf."
    );
}

/// Data kolem dneška, protože výběr ze seznamu čte skutečný čas. Všechno je zítra.
fn stock(name: &str) -> Tools {
    let (tools, _) = fake_tools(name);
    let now = Now::local();
    for task in [
        "zalít kytky každý den",
        "zavolat účetní",
        "koupit mléko",
        "zavřít okno a zamknout",
    ] {
        tools.tasks.add_at(task, now).unwrap();
    }
    for (hour, text) in [(8, "zavolat mámě"), (9, "vynést koš"), (10, "vzít léky")] {
        tools
            .reminders
            .add(tomorrow(hour), text, Repeat::Jednou, false, now)
            .unwrap();
    }
    for habit in ["číst", "běhat"] {
        let ask = crate::habits::Ask::New(habit.into());
        tools.habits.ask(&ask, now).unwrap();
    }
    for (hour, sentence) in [(9, "řekni počasí"), (10, "otevři Teams")] {
        let plan = crate::routines::Plan {
            at: tomorrow(hour),
            repeat: Repeat::Denne,
            sentence: sentence.into(),
        };
        tools.routines.add(plan, now).unwrap();
    }
    for (hour, name) in [(9, "Porada"), (10, "Zubař"), (14, "Schůzka s Petrem")] {
        let event = crate::ics::Event {
            nazev: name.into(),
            zacatek: tomorrow(hour),
            konec: tomorrow(hour) + 3600,
            ..Default::default()
        };
        let ask = crate::agenda::Ask::Add(event);
        tools.agenda.ask(&ask, now).unwrap();
    }
    tools
}

fn tomorrow(hour: i64) -> i64 {
    (Now::local().stamp().div_euclid(DAY) + 1) * DAY + hour * 3600
}

/// Co Luna na větu udělá: otázka, nebo výsledek provedené akce.
fn order(tools: &Tools, text: &str) -> String {
    let Some(crate::local::Local::Do(action)) = crate::local::find(text, tools) else {
        panic!("{text}: {:?}", crate::local::find(text, tools));
    };
    let (actions, _) = tools.settle(vec![action], Vec::new()).unwrap();
    match tools.rule(&actions[0], false) {
        Rule::Allow => {
            tools.undo.begin();
            tools.run(&actions[0]).unwrap()
        }
        Rule::Ask(question) | Rule::Firm(question) => question,
    }
}

fn names_of(tools: &Tools, kind: wording::Kind) -> Vec<String> {
    let all = tools.items(kind, Now::local()).into_iter();
    all.map(|i| i.entry.name).collect()
}

#[test]
fn several_are_removed_and_missing_named() {
    use wording::Kind::{Event, Habit, Reminder, Routine, Task};
    for (i, (text, kind, left)) in [
        ("smaž připomínky koš a léky", Reminder, vec!["zavolat mámě"]),
        (
            "smaž připomínku mámě a vynést koš",
            Reminder,
            vec!["vzít léky"],
        ),
        ("zruš poradu a schůzku s Petrem", Event, vec!["Zubař"]),
        ("zruš rutiny s počasím a Teams", Routine, vec![]),
        (
            "odškrtni mléko a kytky",
            Task,
            vec!["zavolat účetní", "zavřít okno a zamknout", "zalít kytky"],
        ),
        (
            "odškrtni úkol zavolat účetní a koupit mléko",
            Task,
            vec!["zalít kytky", "zavřít okno a zamknout"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let tools = stock(&format!("vic-{i}"));
        order(&tools, text);
        let mut names = names_of(&tools, kind);
        names.sort();
        let mut left = left;
        left.sort();
        assert_eq!(names, left, "{text}");
    }

    let tools = stock("vic-navyku");
    order(&tools, "splnil jsem návyky číst a běhat");
    assert_eq!(tools.habits.waiting(Now::local()), Vec::<String>::new());
    assert_eq!(names_of(&tools, Habit).len(), 2);

    let tools = stock("vic-chybi");
    assert_eq!(
        order(&tools, "smaž připomínky koš a rohlíky"),
        "Smazáno: vynést koš. Rohlíky jsem mezi připomínkami nenašla."
    );
}

#[test]
fn reminder_offer_drops_an_unasked_removal() {
    let (tools, _) = fake_tools("nabidka-neslouci");
    let now = Now::local();
    tools
        .reminders
        .add(tomorrow(8), "koš", Repeat::Jednou, false, now)
        .unwrap();
    tools.tasks.add_at("koš", now).unwrap();
    tools.run(&Action::CancelReminder("koš".into())).unwrap();
    assert!(tools.offer.lock().unwrap().is_some());
    let add = Action::AddTask("zavolat mámě zítra v osm".into());
    tools.run(&add).unwrap();
    let offer = tools.offer.lock().unwrap().take().unwrap();
    let remind = |a: &Action| matches!(a, Action::Remind { .. });
    assert!(offer.yes.iter().all(remind), "{offer:?}");
}

#[test]
fn postponed_home_reminder_from_the_past_waits() {
    use crate::reminders::Moved;
    let (tools, _) = fake_tools("domaci-z-minula");
    let now = Now::local();
    let before = Now::from_stamp(now.stamp() - 3 * DAY);
    for (text, repeat) in [("léky", Repeat::Denne), ("zalít", Repeat::Jednou)] {
        tools
            .reminders
            .add(before.stamp(), text, repeat, true, before)
            .unwrap();
    }
    let today = now.stamp().div_euclid(DAY) * DAY;
    for (which, to) in [
        ("léky", Moved::Day(today + DAY)),
        ("zalít", Moved::By(DAY)),
        // Podruhé, kdy už odložený čas stojí zvlášť.
        ("léky", Moved::By(DAY)),
    ] {
        let which = which.to_string();
        tools.run(&Action::MoveReminder { which, to }).unwrap();
    }
    assert_eq!(
        tools.reminders.came_home(now).unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn routine_is_found_despite_small_words() {
    let tools = stock("rutina-s-pocasim");
    let found = tools.routines.only("s počasím", Now::local()).unwrap();
    assert_eq!(found.veta, "řekni počasí");
}

#[test]
fn unclear_name_is_not_looked_for_elsewhere() {
    let (tools, _) = fake_tools("nejasna-poznamka");
    for note in ["klíče nechat v autě", "deštník je v autě"] {
        tools.run(&Action::Note(note.into())).unwrap();
    }
    tools.tasks.add_at("uklidit v autě", Now::local()).unwrap();
    let said = order(&tools, "smaž poznámku o autě");
    assert!(said.contains("jich sedí víc"), "{said}");
    assert!(!said.contains("Mám ho smazat"), "{said}");
}

#[test]
fn ordinal_question_says_the_right_time() {
    let (tools, _) = fake_tools("cas-v-otazce");
    let now = Now::local();
    tools
        .reminders
        .add(now.stamp(), "vynést koš", Repeat::Jednou, true, now)
        .unwrap();
    let said = order(&tools, "smaž první připomínku");
    assert!(said.contains("až přijdete domů"), "{said}");
    let event = crate::ics::Event {
        nazev: "Dovolená".into(),
        zacatek: tomorrow(0),
        konec: tomorrow(0) + DAY,
        cely_den: true,
        ..Default::default()
    };
    let ask = crate::agenda::Ask::Add(event);
    tools.agenda.ask(&ask, now).unwrap();
    let said = order(&tools, "zruš první událost");
    assert!(
        said.contains("Dovolená") && !said.contains("0:00"),
        "{said}"
    );
}

#[test]
fn proton_event_is_not_offered_for_removal() {
    let (tools, _) = fake_tools("cizi-udalost");
    let zacatek = tomorrow(14);
    let event = crate::ics::Event {
        uid: "cizi".into(),
        nazev: "Zubař".into(),
        zacatek,
        konec: zacatek + 3600,
        ..Default::default()
    };
    tools.agenda.set_foreign(vec![event]).unwrap();
    let said = order(&tools, "zruš první událost");
    assert!(said.contains("Protonu"), "{said}");
    assert!(!said.contains("Mám"), "{said}");
    let said = order(&tools, "smaž úkol zubař");
    assert!(!said.contains("Mám ji smazat"), "{said}");
}

#[test]
fn postponed_reminder_is_listed_on_its_day() {
    use crate::reminders::Moved;
    let (tools, _) = fake_tools("odlozena-na-dnes");
    let now = probe_now();
    let stamp = |at: &str| Now::parse(at).unwrap().stamp();
    let at = stamp("2026-12-27 20:00");
    tools
        .reminders
        .add(at, "vzít léky", Repeat::Denne, false, now)
        .unwrap();
    let id = tools.reminders.only("léky", now).unwrap();
    let to = Moved::At(stamp("2026-12-27 22:00"));
    tools.reminders.postpone(&id, to, now).unwrap();
    let said = tools.read_reminders("připomínky na dnes", now);
    assert!(said.contains("22:00 vzít léky"), "{said}");
    let said = tools.read_reminders("připomínky na zítra", now);
    assert!(said.contains("20:00 vzít léky"), "{said}");
}

#[test]
fn part_of_day_needs_a_clock_time() {
    let (tools, _) = fake_tools("nocni-ukol");
    let now = Now::local();
    tools.tasks.add_at("zaplatit daně zítra", now).unwrap();
    order(&tools, "smaž noční úkol");
    let left = names_of(&tools, wording::Kind::Task);
    assert_eq!(left, ["zaplatit daně"]);
}

#[test]
fn routine_is_cancelled_by_its_hour() {
    use wording::Kind::Routine;
    for listed in [false, true] {
        let tools = stock(&format!("rutina-v-hodinu-{listed}"));
        if listed {
            let all = tools.items(Routine, Now::local());
            tools.note_listed(Routine, &all);
        }
        order(&tools, "zruš rutinu v 2");
        assert_eq!(names_of(&tools, Routine).len(), 2, "{listed}");
        order(&tools, "zruš rutinu v devět");
        assert_eq!(names_of(&tools, Routine), ["otevři Teams"], "{listed}");
    }
}

#[test]
fn exact_name_beats_a_partial_one_when_ticking() {
    let (tools, _) = fake_tools("presny-navyk");
    let now = Now::local();
    tools.tasks.add_at("číst smlouvu od banky", now).unwrap();
    for habit in ["číst", "běhat", "cvičit"] {
        let ask = crate::habits::Ask::New(habit.into());
        tools.habits.ask(&ask, now).unwrap();
    }
    tools.tasks.add_at("cvičit", now).unwrap();
    let said = order(&tools, "odškrtni číst a běhat a cvičit");
    assert!(said.contains("Cvičit je úkol i návyk"), "{said}");
    let mut left = names_of(&tools, wording::Kind::Task);
    left.sort();
    assert_eq!(left, ["cvičit", "číst smlouvu od banky"], "{said}");
    assert_eq!(tools.habits.waiting(now), ["cvičit"], "{said}");
}

#[test]
fn whole_name_comes_first() {
    use wording::Kind::{Reminder, Task};
    let tools = stock("cely-nazev");
    let now = Now::local();
    for text in ["chleba a mléko", "mléko"] {
        let once = Repeat::Jednou;
        tools
            .reminders
            .add(tomorrow(11), text, once, false, now)
            .unwrap();
    }
    order(&tools, "smaž připomínku chleba a mléko");
    let left = names_of(&tools, Reminder);
    assert!(left.contains(&"mléko".to_string()), "{left:?}");
    assert!(!left.contains(&"chleba a mléko".to_string()), "{left:?}");

    order(&tools, "smaž úkol zavřít okno a zamknout");
    let left = names_of(&tools, Task);
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(!left.contains(&"zavřít okno a zamknout".to_string()));
}

#[test]
fn order_follows_the_last_list() {
    use wording::Kind::{Event, Reminder, Routine, Task};
    for (i, (text, kind, gone)) in [
        ("smaž druhou", Reminder, "vynést koš"),
        ("smaž připomínku číslo dva", Reminder, "vynést koš"),
        ("smaž připomínku 1", Reminder, "zavolat mámě"),
        ("smaž úkol číslo dva", Task, "zavolat účetní"),
        ("odškrtni první úkol", Task, "koupit mléko"),
        ("zruš poslední událost", Event, "Schůzka s Petrem"),
        ("zruš rutinu číslo dva", Routine, "otevři Teams"),
        ("zruš první rutinu", Routine, "řekni počasí"),
    ]
    .into_iter()
    .enumerate()
    {
        let tools = stock(&format!("poradi-{i}"));
        // Výpis v pořadí, jak je má Luna, jen úkoly s mlékem napřed.
        let mut items = tools.items(kind, Now::local());
        if text == "odškrtni první úkol" {
            items.sort_by_key(|i| i.entry.name != gone);
        }
        tools.note_listed(kind, &items);
        // Mezitím zazněla první připomínka, na pořadí výpisu to nic nemění.
        tools.mention(vec![tools.reminders.all()[0].id()]);
        order(&tools, text);
        let left = names_of(&tools, kind);
        assert!(!left.contains(&gone.to_string()), "{text}: {left:?}");
        assert_eq!(left.len(), items.len() - 1, "{text}");
    }

    let tools = stock("poradi-chybi");
    let items = tools.items(Reminder, Now::local());
    tools.note_listed(Reminder, &items);
    assert_eq!(order(&tools, "smaž pátou"), "Tolik jich není, mám 3.");
    order(&tools, "smaž druhou");
    assert_eq!(order(&tools, "smaž druhou"), "Ta už mezi nimi není.");
    assert_eq!(names_of(&tools, Reminder).len(), 2);
}

#[test]
fn adjective_that_does_not_fit_deletes_nothing() {
    use wording::Kind::{Reminder, Routine};
    let (tools, _) = fake_tools("privlastek");
    let now = Now::local();
    // Zítra v 18, v den, který není pondělí ani pátek.
    let day = (1..8)
        .map(|ahead| tomorrow(18) + (ahead - 1) * DAY)
        .find(|at| ![1, 5].contains(&Now::from_stamp(*at).weekday))
        .unwrap();
    let plan = crate::routines::Plan {
        at: day,
        repeat: Repeat::Tydne,
        sentence: "řekni počasí".into(),
    };
    tools.routines.add(plan, now).unwrap();
    tools
        .reminders
        .add(day, "vynést koš", Repeat::Jednou, false, now)
        .unwrap();
    for text in [
        "smaž páteční připomínku",
        "zruš pondělní rutinu",
        "zruš ranní rutinu",
        "zruš druhou rutinu",
    ] {
        let said = order(&tools, text);
        let told = ["nemám", "není", "mám 1"];
        assert!(told.iter().any(|t| said.contains(t)), "{text}: {said}");
        assert_eq!(names_of(&tools, Reminder).len(), 1, "{text}");
        assert_eq!(names_of(&tools, Routine).len(), 1, "{text}");
    }

    let tools = stock("privlastek-schuzky");
    assert_eq!(
        order(&tools, "zruš zítřejší schůzky"),
        "Smažu schůzky, celkem 3. Můžu?"
    );
}

#[test]
fn several_come_back_at_once() {
    use wording::Kind::{Note, Reminder, Routine};
    let tools = stock("zpatky-davka");
    for note in ["koupit rohlíky", "zavolat Petrovi"] {
        tools.notes.add(note).unwrap();
    }
    for (text, kind) in [
        ("smaž připomínky koš a léky", Reminder),
        ("zruš rutiny s počasím a Teams", Routine),
        ("zruš rutinu s počasím", Routine),
        ("smaž poznámku rohlíky", Note),
    ] {
        let before = names_of(&tools, kind);
        order(&tools, text);
        assert_ne!(names_of(&tools, kind), before, "{text}");
        tools.undo.begin();
        tools.run(&Action::Undo).unwrap();
        assert_eq!(names_of(&tools, kind), before, "{text}");
    }
}

#[test]
fn item_named_twice_is_ticked_once() {
    for (i, (task, said)) in [
        ("vynést koš i sklo každý den", "odškrtni koš a sklo"),
        ("vynést koš a sklo každý den", "odškrtni koš a sklo"),
        ("koupit mléko a chleba", "odškrtni mléko a chleba"),
    ]
    .into_iter()
    .enumerate()
    {
        let (tools, _) = fake_tools(&format!("dvakrat-{i}"));
        tools.tasks.add_at(task, Now::local()).unwrap();
        let title = names_of(&tools, wording::Kind::Task).remove(0);
        assert_eq!(order(&tools, said), format!("Hotovo: {title}."), "{task}");
    }

    // Spojený název má přednost před jeho částmi.
    let (tools, _) = fake_tools("spojeny-nazev");
    for task in ["koupit mléko a chleba", "koupit mléko"] {
        tools.tasks.add_at(task, Now::local()).unwrap();
    }
    order(&tools, "odškrtni mléko a chleba");
    assert_eq!(names_of(&tools, wording::Kind::Task), ["koupit mléko"]);
}

#[test]
fn kind_word_does_not_hide_the_name_from_the_search() {
    for (i, (tasks, name)) in [
        (vec!["zavolat účetní", "zaplatit účetní"], "účetní"),
        (vec!["zavolat účetní"], "hučetní"),
    ]
    .into_iter()
    .enumerate()
    {
        let (tools, _) = fake_tools(&format!("druh-jmeno-{i}"));
        for task in tasks {
            tools.tasks.add_at(task, Now::local()).unwrap();
        }
        let settled = |text: &str| {
            let Some(crate::local::Local::Do(action)) = crate::local::find(text, &tools) else {
                panic!("{text}");
            };
            tools.settle(vec![action], Vec::new())
        };
        let plain = settled(&format!("odškrtni {name}"));
        let with_kind = settled(&format!("odškrtni úkol {name}"));
        assert_eq!(with_kind, plain, "{name}");
    }

    let (tools, _) = fake_tools("holy-druh");
    let found = crate::local::find("odškrtni úkol", &tools);
    let ticks = matches!(found, Some(crate::local::Local::Do(Action::TaskDone(_))));
    assert!(!ticks, "{found:?}");
}

#[test]
fn habit_that_is_a_task_is_asked_first() {
    use wording::Kind::Task;
    let tools = stock("navyk-je-ukol");
    let before = tools.items(Task, Now::local());
    assert_eq!(
        order(&tools, "splnil jsem návyk zalít kytky"),
        "Návyk zalít kytky nemám, je to opakovaný úkol. Mám ho odškrtnout?"
    );
    assert_eq!(
        order(&tools, "splnil jsem návyky číst a zalít kytky"),
        "Návyk zalít kytky nemám, je to opakovaný úkol. Mám odškrtnout číst a zalít kytky?"
    );
    // Po výpisu úkolů je „první návyk“ pořád návyk.
    tools.note_listed(Task, &before);
    assert_eq!(
        order(&tools, "splnil jsem návyk první"),
        "První návyk je číst. Mám ho odškrtnout?"
    );
    assert_eq!(tools.items(Task, Now::local()), before);
    assert_eq!(tools.habits.waiting(Now::local()).len(), 2);
}

#[test]
fn later_occurrence_of_a_repeating_event_can_be_removed() {
    use wording::Kind::Event;
    let today = Now::local().stamp().div_euclid(DAY);
    let weekday = [
        "nedělní",
        "pondělní",
        "úterní",
        "středeční",
        "čtvrteční",
        "páteční",
        "sobotní",
    ][usize::from(Now::from_stamp((today + 1) * DAY).weekday)];
    for (i, text) in [
        "zruš první událost".to_string(),
        "zruš zítřejší schůzku".to_string(),
        format!("zruš {weekday} schůzku"),
    ]
    .into_iter()
    .enumerate()
    {
        let (tools, _) = fake_tools(&format!("pozdejsi-vyskyt-{i}"));
        let now = Now::local();
        // Dnešní výskyt ještě neskončil.
        let event = crate::ics::Event {
            nazev: "Porada".into(),
            zacatek: today * DAY + 23 * 3600,
            konec: (today + 1) * DAY - 1,
            opakovat: Some(crate::ics::Rule {
                jak: crate::ics::Freq::Denne,
                kazdych: 1,
                krat: None,
                do_kdy: None,
                dny: Vec::new(),
                dny_mesice: Vec::new(),
            }),
            ..Default::default()
        };
        let ask = crate::agenda::Ask::Add(event);
        tools.agenda.ask(&ask, now).unwrap();
        let listed = tools.events(today + 1, today + 1, now);
        tools.note_listed(Event, &listed);
        let answer = order(&tools, &text);
        assert!(answer.contains("jen ten den"), "{text}: {answer}");
        let left = |day| tools.events(day, day, now).len();
        assert_eq!(
            (left(today), left(today + 1), left(today + 2)),
            (1, 0, 1),
            "{text}"
        );
    }
}

#[test]
fn said_habit_wins_over_a_task_of_a_similar_name() {
    for (i, (habit, task, said)) in [
        ("číst knihu", "číst smlouvu", "splnil jsem návyk číst"),
        (
            "domácí úkoly",
            "zkontrolovat domácí úkoly",
            "splnil jsem návyk domácí úkoly",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (tools, _) = fake_tools(&format!("receny-navyk-{i}"));
        let now = Now::local();
        tools.tasks.add_at(task, now).unwrap();
        let ask = crate::habits::Ask::New(habit.into());
        tools.habits.ask(&ask, now).unwrap();
        let answer = order(&tools, said);
        assert!(tools.habits.waiting(now).is_empty(), "{said}: {answer}");
        assert_eq!(tools.tasks.count(), 1, "{said}: {answer}");
    }
}

/// Hodinová událost, případně opakovaná každý den.
fn add_event(tools: &Tools, name: &str, start: i64, daily: bool, now: Now) {
    let event = crate::ics::Event {
        nazev: name.into(),
        zacatek: start,
        konec: start + 3600,
        opakovat: daily.then(|| crate::ics::Rule {
            jak: crate::ics::Freq::Denne,
            kazdych: 1,
            krat: None,
            do_kdy: None,
            dny: Vec::new(),
            dny_mesice: Vec::new(),
        }),
        ..Default::default()
    };
    let ask = crate::agenda::Ask::Add(event);
    tools.agenda.ask(&ask, now).unwrap();
}

/// Denní událost a jednorázová schůzka zítra: přívlastek dne neřekne, kterou z nich.
#[test]
fn day_adjective_picks_every_event_of_that_day() {
    let today = Now::local().stamp().div_euclid(DAY);
    let weekday = [
        "nedělní",
        "pondělní",
        "úterní",
        "středeční",
        "čtvrteční",
        "páteční",
        "sobotní",
    ][usize::from(Now::from_stamp((today + 1) * DAY).weekday)];
    for (i, text) in [
        format!("zruš {weekday} schůzku"),
        "zruš zítřejší schůzku".to_string(),
    ]
    .into_iter()
    .enumerate()
    {
        let (tools, _) = fake_tools(&format!("den-udalosti-{i}"));
        add_event(&tools, "Standup", tomorrow(9), true, Now::local());
        add_event(
            &tools,
            "Schůzka s Petrem",
            tomorrow(14),
            false,
            Now::local(),
        );
        assert_eq!(order(&tools, &text), "Smažu schůzky, celkem 2. Můžu?");
        assert_eq!(tools.events(today + 1, today + 1, Now::local()).len(), 2);
    }
}

/// V pátek po poradě je „páteční porada“ ta za týden.
#[test]
fn day_adjective_reaches_the_next_week_of_a_series() {
    let (tools, _) = fake_tools("pristi-patek");
    let before = Now::parse("2026-12-25 08:00").unwrap();
    add_event(&tools, "Porada", at_day("2026-12-25 09:00"), true, before);
    let which = Action::RemoveItems {
        kind: wording::Kind::Event,
        which: "páteční událost".into(),
    };
    let chosen = tools.chosen(&which, Now::parse("2026-12-25 12:00").unwrap());
    let Some(Action::Batch(batch)) = &chosen else {
        panic!("{chosen:?}");
    };
    assert_eq!(batch.items.len(), 1, "{batch:?}");
}

/// Úkoly, které uživatel neslyšel, se neodškrtnou bez otázky, ani když jich je víc.
#[test]
fn several_ticked_by_position_without_a_list_are_asked() {
    for (i, text) in ["odškrtni oba úkoly", "odškrtni první dva úkoly"]
        .into_iter()
        .enumerate()
    {
        let tools = stock(&format!("oba-ukoly-{i}"));
        let names = names_of(&tools, wording::Kind::Task);
        assert_eq!(
            order(&tools, text),
            format!("Mám odškrtnout {} a {}?", names[0], names[1]),
            "{text}"
        );
        assert_eq!(names_of(&tools, wording::Kind::Task), names, "{text}");
    }
}

#[test]
fn project_is_removed_and_comes_back() {
    for (i, (finished, text)) in [
        (false, "smaž projekt Dům"),
        (false, "smaž projekty Dům a Web"),
        (true, "smaž projekt Dům"),
        (true, "smaž projekty Dům a Web"),
    ]
    .into_iter()
    .enumerate()
    {
        let (tools, _) = fake_tools(&format!("projekt-pryc-{i}"));
        let now = Now::local();
        for name in ["Dům", "Web"] {
            let new = crate::projects::Ask::New(name.into());
            tools.run(&Action::Project(new)).unwrap();
        }
        tools.tasks.add_at("opravit dům", now).unwrap();
        if finished {
            let done = crate::projects::Ask::Finish("Dům".into());
            tools.run(&Action::Project(done)).unwrap();
        }
        let before = tools.projects.all();
        let answer = order(&tools, text);
        let left = tools.projects.all();
        assert!(!left.iter().any(|p| p.nazev == "Dům"), "{text}: {answer}");
        assert_eq!(tools.tasks.count(), 1, "{text}");
        tools.undo.begin();
        tools.run(&Action::Undo).unwrap();
        assert_eq!(tools.projects.all(), before, "{text}");
    }
}

#[test]
fn routine_named_with_and_is_found_whole() {
    let (tools, _) = fake_tools("rutina-s-a");
    let now = Now::local();
    for (hour, sentence) in [
        (8, "řekni počasí a zprávy"),
        (9, "řekni počasí"),
        (10, "pusť zprávy"),
    ] {
        let plan = crate::routines::Plan {
            at: tomorrow(hour),
            repeat: Repeat::Denne,
            sentence: sentence.into(),
        };
        tools.routines.add(plan, now).unwrap();
    }
    let answer = order(&tools, "zruš rutinu počasí a zprávy");
    let mut left = names_of(&tools, wording::Kind::Routine);
    left.sort();
    assert_eq!(left, ["pusť zprávy", "řekni počasí"], "{answer}");
}

/// Celá minuta za `days` dní.
fn minute_in(days: i64) -> i64 {
    (Now::local().stamp() / 60 + days * 24 * 60) * 60
}

#[test]
fn postponed_reminder_moves() {
    use crate::reminders::Moved;
    let (tools, _) = fake_tools("odlozena-pripominka");
    let (first, later) = (minute_in(1), minute_in(2));
    tools
        .reminders
        .add(first, "zubař", Repeat::Jednou, false, Now::local())
        .unwrap();
    let before = tools.reminders.all();
    let run = |action: Action| {
        if action != Action::Undo {
            tools.undo.begin();
        }
        tools.run(&action).unwrap()
    };
    let to = |at| Action::MoveReminder {
        which: "zubař".into(),
        to: Moved::At(at),
    };
    run(to(later));
    assert_eq!(tools.reminders.all().len(), 1);
    assert_ne!(tools.reminders.all(), before);
    assert_eq!(
        run(to(minute_in(-1))),
        "Ten čas už minul. Na kdy to má být?"
    );
    run(Action::Undo);
    assert_eq!(tools.reminders.all(), before);
}

#[test]
fn undo_after_the_postponed_ring_adds_nothing() {
    use crate::reminders::Moved;
    let (tools, _) = fake_tools("odlozene-zaznelo");
    let (first, new) = (minute_in(1), minute_in(1) + 3600);
    let ring = Now::from_stamp(new + 5);
    let run = |action: Action| {
        if action != Action::Undo {
            tools.undo.begin();
        }
        tools.run(&action).unwrap()
    };
    let late = "Vrátit už to nejde, čas mezitím uplynul.";

    tools
        .reminders
        .add(first, "vynést koš", Repeat::Tydne, false, Now::local())
        .unwrap();
    run(Action::MoveReminder {
        which: "vynést koš".into(),
        to: Moved::At(new),
    });
    assert_eq!(tools.reminders.due(ring).len(), 1);
    let after = tools.reminders.all();
    assert_eq!(run(Action::Undo), late);
    assert_eq!(tools.reminders.all(), after);
    assert_eq!(after.len(), 1);

    let plan = crate::routines::Plan {
        at: first,
        repeat: Repeat::Denne,
        sentence: "řekni počasí".into(),
    };
    tools.routines.add(plan, Now::local()).unwrap();
    run(Action::MoveRoutine {
        which: "počasí".into(),
        to: Moved::At(new),
    });
    assert!(tools.routines.due(ring).is_some());
    let after = tools.routines.all();
    assert_eq!(run(Action::Undo), late);
    assert_eq!(tools.routines.all(), after);
    assert_eq!(after.len(), 1);
}

#[test]
fn hour_alone_keeps_the_day_of_the_reminder() {
    let (tools, _) = fake_tools("odlozeni-na-hodinu");
    let day = (Now::local().stamp().div_euclid(86400) + 3) * 86400;
    let at = day + 8 * 3600;
    tools
        .reminders
        .add(at, "vynést koš", Repeat::Jednou, false, Now::local())
        .unwrap();
    let said = "posuň připomínku vynést koš na desátou";
    let Some(crate::local::Local::Do(action)) = crate::local::find(said, &tools) else {
        panic!("{said}");
    };
    tools.run(&action).unwrap();
    assert_eq!(
        tools.reminders.upcoming(Now::local(), 30)[0].0,
        day + 10 * 3600
    );
}

#[test]
fn moved_reminder_stays_in_the_listing() {
    let (tools, _) = fake_tools("odlozena-ve-vypisu");
    for (days, text) in [(1, "zubař"), (2, "koš")] {
        let at = minute_in(days);
        tools
            .reminders
            .add(at, text, Repeat::Jednou, false, Now::local())
            .unwrap();
    }
    tools.read_reminders("připomínky", Now::local());
    tools
        .run(&Action::MoveReminder {
            which: "zubař".into(),
            to: crate::reminders::Moved::At(minute_in(3)),
        })
        .unwrap();
    let mut listed = tools.mentioned_reminders();
    let mut all: Vec<String> = tools.reminders.all().iter().map(|r| r.id()).collect();
    listed.sort();
    all.sort();
    assert_eq!(listed, all);
    // „Smaž druhou“ čte poslední výpis, ne jen zmíněné.
    let mut last = tools.listed(None).unwrap().ids;
    last.sort();
    assert_eq!(last, all);
}

#[test]
fn postponed_event_keeps_its_length() {
    let (tools, _) = fake_tools("odlozena-porada");
    let start = minute_in(2);
    let event = crate::ics::Event {
        nazev: "Porada".into(),
        zacatek: start,
        konec: start + 3600,
        ..Default::default()
    };
    let ask = crate::agenda::Ask::Add(event);
    tools.agenda.ask(&ask, Now::local()).unwrap();
    tools
        .run(&Action::Calendar(crate::agenda::Ask::Shift(
            "porada".into(),
            3600,
            None,
        )))
        .unwrap();
    let moved = &tools.agenda.all()[0];
    assert_eq!((moved.zacatek, moved.konec), (start + 3600, start + 7200));
}

#[test]
fn postponing_an_event_of_a_said_day_takes_that_day() {
    let (tools, _) = fake_tools("odlozena-udalost-dne");
    let add = |name: &str, start: i64| {
        let event = crate::ics::Event {
            nazev: name.into(),
            zacatek: start,
            konec: start + 3600,
            ..Default::default()
        };
        let ask = crate::agenda::Ask::Add(event);
        tools.agenda.ask(&ask, Now::local()).unwrap();
    };
    // Pevné hodiny, ať žádná událost nepřeteče přes půlnoc.
    let (first, second) = (tomorrow(10), tomorrow(10) + DAY);
    add("Schůzka s Janem", first);
    add("Porada", second);
    let shift = |day: i64| {
        let ask = crate::agenda::Ask::Shift("schůzku".into(), 3600, Some(day / 86400));
        tools.agenda.ask(&ask, Now::local())
    };
    let starts = || -> Vec<i64> { tools.agenda.all().iter().map(|e| e.zacatek).collect() };
    assert!(shift(second).is_err());
    assert_eq!(starts(), [first, second]);
    add("Schůzka s Evou", second + 7200);
    shift(second).unwrap();
    assert_eq!(starts(), [first, second, second + 10800]);
}

#[test]
fn postponed_task_moves_its_deadline() {
    let (tools, _) = fake_tools("odlozeny-ukol");
    tools.tasks.add("zavolat účetní v pátek").unwrap();
    let was = tools.tasks.all()[0].termin.unwrap();
    tools
        .run(&Action::EditTask {
            task: "účetní".into(),
            change: "termín o 7 dní".into(),
        })
        .unwrap();
    assert_eq!(tools.tasks.all()[0].termin, Some(was + 7));
    tools
        .run(&Action::EditTask {
            task: "účetní".into(),
            change: "termín o 2 dní dřív".into(),
        })
        .unwrap();
    assert_eq!(tools.tasks.all()[0].termin, Some(was + 5));
}

#[test]
fn one_timer_of_two() {
    let (tools, _) = fake_tools("jeden-casovac");
    let names = || -> Vec<String> { tools.timers.all().iter().map(|t| t.name()).collect() };
    let cancel = |which: &str| tools.run(&Action::CancelTimer(which.into())).unwrap();
    let set = || {
        tools.timers.set(600, "vajíčka").unwrap();
        tools.timers.set(900, "těsto").unwrap();
    };
    assert_eq!(cancel(""), "Žádný časovač neběží.");
    set();
    assert_eq!(cancel(""), "Který časovač mám zrušit, vajíčka, nebo těsto?");
    assert_eq!(names().len(), 2);
    let said = crate::local::find("zruš časovač na těsto", &tools);
    assert_eq!(
        said,
        Some(crate::local::Local::Do(Action::CancelTimer("těsto".into())))
    );
    cancel("těsto");
    assert_eq!(names(), ["vajíčka"]);
    cancel("");
    assert!(names().is_empty());
    set();
    cancel("druhý");
    assert_eq!(names(), ["vajíčka"]);
    tools.timers.set(600, "").unwrap();
    cancel("10 minut");
    assert_eq!(names(), ["vajíčka"]);
}

#[test]
fn only_the_named_watch_ends() {
    let (tools, fake) = fake_tools("jedno-hlidani");
    let run = |said: &str| {
        let Some(crate::local::Local::Do(action)) = crate::local::find(said, &tools) else {
            panic!("{said}");
        };
        tools.run(&action).unwrap()
    };
    let watch = |object| tools.watches.start(&object, &fake, false).unwrap();
    *fake.6.lock().unwrap() = Some("kompiluji".into());
    watch(Object::Terminal);
    assert_eq!(
        run("přestaň hlídat stahování"),
        "Stahování nehlídám. Hlídám příkaz v terminálu."
    );
    watch(Object::Program("Spotify".into()));
    assert_eq!(
        run("zruš hlídání"),
        "Které hlídání mám zrušit, příkaz v terminálu, nebo program Spotify?"
    );
    run("zruš první hlídání");
    assert_eq!(tools.watches.names(), ["program Spotify"]);
    run("přestaň hlídat Spotify");
    assert!(tools.watches.names().is_empty());
}

#[test]
fn alarms_are_counted_apart() {
    let (tools, _) = fake_tools("budiky-zvlast");
    let now = Now::local();
    let add = |text: &str| {
        let repeat = crate::when::Repeat::Jednou;
        let at = now.stamp() + 3600;
        tools.reminders.add(at, text, repeat, false, now).unwrap();
    };
    let asked = || tools.counted(&Action::CancelReminders).unwrap();
    add("budíček");
    assert_eq!(asked(), "Pozor, smažu všechny budíky, celkem 1. Opravdu?");
    add("zavolat mámě");
    assert_eq!(
        asked(),
        "Pozor, smažu všechny připomínky, celkem 1, a budíky, celkem 1. Opravdu?"
    );
}

#[test]
fn timers_with_a_shared_word_are_asked_about() {
    let (tools, _) = fake_tools("dve-vajicka");
    for label in ["vajíčka natvrdo", "těsto", "vajíčka naměkko"] {
        tools.timers.set(600, label).unwrap();
    }
    assert_eq!(
        tools.run(&Action::CancelTimer("vajíčka".into())).unwrap(),
        "Který časovač mám zrušit, vajíčka natvrdo, nebo vajíčka naměkko?"
    );
    assert_eq!(tools.timers.all().len(), 3);
}

#[test]
fn a_place_past_the_end_is_not_a_name() {
    let (tools, fake) = fake_tools("misto-za-koncem");
    tools.timers.set(600, "vajíčka").unwrap();
    let cancel = |which: &str| tools.run(&Action::CancelTimer(which.into())).unwrap();
    assert_eq!(cancel("druhi"), "Tolik jich není, mám 1.");
    assert_eq!(tools.timers.all().len(), 1);
    // Časovač, jehož název jako pořadí jen vypadá, se zruší podle názvu.
    tools.timers.set(600, "paté").unwrap();
    assert_eq!(cancel("paté"), "Časovač paté je zrušený.");
    tools
        .watches
        .start(&Object::Program("Spotify".into()), &fake, false)
        .unwrap();
    assert_eq!(
        tools.run(&Action::CancelWatch("druhé".into())).unwrap(),
        "Tolik jich není, mám 1."
    );
    assert_eq!(tools.watches.names().len(), 1);
}

#[test]
fn twins_can_be_told_apart() {
    let (tools, fake) = fake_tools("dvojnici");
    for _ in 0..2 {
        let program = Object::Program("Spotify".into());
        tools.watches.start(&program, &fake, false).unwrap();
    }
    assert_eq!(
        tools.run(&Action::CancelWatch("Spotify".into())).unwrap(),
        "Dobře, program Spotify už nehlídám."
    );
    assert_eq!(tools.watches.names(), ["program Spotify"]);
    for (seconds, label) in [(600, "vajíčka"), (900, "vajíčka"), (300, "těsto")] {
        tools.timers.set(seconds, label).unwrap();
    }
    let asked = tools.run(&Action::CancelTimer(String::new())).unwrap();
    assert_eq!(asked.matches("vajíčka, zbývá ").count(), 2, "{asked}");
    assert!(asked.ends_with(", nebo těsto?"), "{asked}");
    assert_eq!(tools.timers.all().len(), 3);
}

#[test]
fn claude_sees_names_only() {
    let (tools, fake) = fake_tools("soubory-pro-clauda");
    let mut names = vec!["stazene/faktura-elektrarna.pdf".to_string()];
    let trial = give_files(&fake, "clauda-jeden", &[&names[0]]);
    let found = tools.find_for_claude("faktura elektrárna").unwrap();
    assert_eq!(found, "1. faktura-elektrarna.pdf (Stažené soubory)");
    drop(trial);

    // Čím dál v seznamu, tím starší.
    names = (1..=25)
        .map(|n| format!("dokumenty/faktura elektrárna {n:02}.pdf"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let _trial = give_files(&fake, "clauda-hodne", &names);
    let found = tools.find_for_claude("faktura elektrárna").unwrap();
    let lines: Vec<&str> = found.lines().collect();
    assert_eq!(lines.len(), 20);
    // Čísla pokračují, žádné se nepoužije podruhé.
    assert_eq!(lines[0], "2. faktura elektrárna 01.pdf (Dokumenty)");
    assert_eq!(lines[19], "21. faktura elektrárna 20.pdf (Dokumenty)");
    assert!(!found.contains(":\\"), "{found}");
    let user = std::env::var("USERNAME").unwrap();
    assert!(!found.contains(&user), "{found}");

    let none = tools.find_for_claude("smlouva").unwrap();
    assert_eq!(none, "Žádný takový soubor ve složkách uživatele není.");
    assert_eq!(tools.find_for_claude(" ").unwrap(), none);

    // Přesné jméno neschová novější soubor, „poslední faktura“ by jinak byla ta stará.
    let names = ["dokumenty/faktura elektrárna.pdf", "dokumenty/faktura.pdf"];
    let _trial = give_files(&fake, "clauda-presne", &names);
    let found = tools.find_for_claude("faktura").unwrap();
    assert_eq!(
        found,
        "22. faktura elektrárna.pdf (Dokumenty)\n23. faktura.pdf (Dokumenty)"
    );
}

#[test]
fn file_calls_lead_to_the_usual_actions() {
    let (tools, fake) = fake_tools("soubory-volani");
    let _trial = give_files(&fake, "volani", &["stazene/faktura.pdf"]);
    tools.find_for_claude("faktura").unwrap();
    let call = |name: &str, input: Value| tools.file_call(name, &input).unwrap();
    let asked = |name: &str, input: Value| match call(name, input).unwrap() {
        FileCall::Act(action) => action,
        other => panic!("{other:?}"),
    };
    let rename = asked(
        "rename_file",
        json!({"file": 1, "name": "2026-12-14 elektrárna"}),
    );
    assert!(
        matches!(
            &rename,
            Action::File(FileAsk::Rename {
                file: Wanted::Found { .. },
                ..
            })
        ),
        "{rename:?}"
    );
    for (name, input) in [
        ("move_file", json!({"file": 1, "folder": "dokumenty"})),
        ("recycle_file", json!({"file": 1})),
    ] {
        let action = asked(name, input);
        assert!(matches!(tools.rule(&action, false), Rule::Ask(_)), "{name}");
    }
    assert!(matches!(tools.rule(&rename, false), Rule::Ask(_)));
    assert_eq!(
        call(
            "value_from_document",
            json!({"file": 1, "what": "invoice_number"})
        )
        .unwrap(),
        FileCall::Detail {
            file: 1,
            what: What::InvoiceNumber
        }
    );
    let draft = json!({"to": "a@b.cz", "subject": "s", "text": "t", "file": 1});
    assert_eq!(
        call("save_draft", draft).unwrap(),
        FileCall::Draft {
            to: "a@b.cz".into(),
            subject: "s".into(),
            text: "t".into(),
            file: Some(1)
        }
    );
    assert_eq!(
        call("find_file", json!({"query": "faktura"})).unwrap(),
        FileCall::Find("faktura".into())
    );
    for (name, input) in [
        ("recycle_file", json!({"file": 2})),
        ("value_from_document", json!({"file": 0, "what": "date"})),
        (
            "save_draft",
            json!({"to": "", "subject": "", "text": "", "file": 9}),
        ),
    ] {
        let error = call(name, input).unwrap_err().to_string();
        assert_eq!(error, "Soubor s tímhle číslem jsem neukázala.", "{name}");
    }
    assert!(tools.file_call("weather", &json!({})).is_none());
    let names = |drafts| -> Vec<String> {
        file_definitions(drafts)
            .into_iter()
            .map(|t| t.name)
            .collect()
    };
    let mut without = vec![
        "find_file",
        "rename_file",
        "move_file",
        "recycle_file",
        "value_from_document",
    ];
    assert_eq!(names(false), without);
    without.push("save_draft");
    assert_eq!(names(true), without);

    // Po zapomenutí staré číslo neplatí a nový soubor dostane další.
    tools.forget_shown_files();
    assert!(tools.shown_file_data(1).is_err());
    let found = tools.find_for_claude("faktura").unwrap();
    assert!(found.starts_with("2. "), "{found}");
    // Víc než posledních 200 čísel se nepamatuje.
    for _ in 0..200 {
        tools.find_for_claude("faktura").unwrap();
    }
    assert!(tools.shown_file_data(2).is_err());
    assert!(tools.shown_file_data(3).is_ok());
}

#[test]
fn number_follows_the_renamed_file() {
    let (tools, fake) = fake_tools("soubory-cislo");
    let trial = give_files(&fake, "cislo", &["stazene/faktura.pdf"]);
    tools.find_for_claude("faktura").unwrap();
    let change = |name: &str, input: Value| {
        let Some(Ok(FileCall::Act(action))) = tools.file_call(name, &input) else {
            panic!("{name}");
        };
        let question = match tools.rule(&action, false) {
            Rule::Ask(question) => question,
            other => panic!("{other:?}"),
        };
        tools.run(&action).unwrap();
        question
    };
    let shown = || tools.shown_file_data(1).unwrap();
    let content = b"stazene/faktura.pdf".to_vec();

    change("rename_file", json!({"file": 1, "name": "elektrárna"}));
    assert_eq!(shown(), ("elektrárna.pdf".into(), content.clone()));
    change("move_file", json!({"file": 1, "folder": "dokumenty"}));
    assert_eq!(shown(), ("elektrárna.pdf".into(), content.clone()));
    for _ in 0..2 {
        let _ = tools.run(&Action::Undo);
    }
    assert_eq!(shown(), ("faktura.pdf".into(), content.clone()));
    assert_eq!(
        files_in(&trial),
        ["stazene/faktura.pdf < stazene/faktura.pdf"]
    );

    // Otázka po přesunu jmenuje složku, kde soubor teď je.
    change("move_file", json!({"file": 1, "folder": "dokumenty"}));
    let question = change("recycle_file", json!({"file": 1}));
    assert_eq!(question, "Mám dát do koše faktura.pdf ze složky Dokumenty?");
    let gone = "Ten soubor už je v koši.";
    assert_eq!(tools.shown_file_data(1).unwrap_err().to_string(), gone);
    let again = tools.file_call("recycle_file", &json!({"file": 1}));
    assert_eq!(again.unwrap().unwrap_err().to_string(), gone);
    tools.run(&Action::Undo).unwrap();
    assert_eq!(shown(), ("faktura.pdf".into(), content));
}

#[test]
fn only_reality_makes_a_step_done() {
    let (tools, fake) = fake_tools("ukol-overeni");
    let run = |action: &Action| tools.run_in_plan(1, action).unwrap().1;
    let differs = |why: &str| Check::Differs(why.into());

    // Obyčejný povel před prvním krokem úkolu.
    told_and_done(&tools, &fake, Action::Volume(Volume::Up));
    assert_eq!(run(&Action::AddTask("koupit mléko".into())), Check::Fits);

    let trial = give_files(&fake, "ukol-overeni", &["dokumenty/Faktura 5.pdf"]);
    let (rename, _) = judged(&tools, "přejmenuj fakturu na faktura březen");
    let from = tools.undo.begin_plan(1);
    assert_eq!(run(&rename), Check::Fits);
    std::fs::remove_file(trial.0.join("dokumenty/faktura březen.pdf")).unwrap();
    assert_eq!(
        tools
            .undo
            .look(1, from, |steps| tools.check(&rename, steps)),
        differs("soubor na novém místě není")
    );

    assert_eq!(run(&Action::OpenApp("Spotify".into())), Check::Fits);
    let open = Action::OpenApp("Google Chrome".into());
    assert_eq!(tools.check(&open, &[]), differs("aplikace neběží"));
    let close = Action::CloseApp("Spotify".into());
    assert_eq!(tools.check(&close, &[]), differs("aplikace pořád běží"));

    // Dávka platí, jen když ubyly obě položky.
    let now = Now::local();
    let reminder = Action::Remind {
        at: now.stamp() + 3600,
        text: "zubař".into(),
        repeat: Repeat::Jednou,
        home: false,
    };
    assert_eq!(run(&reminder), Check::Fits);
    let pair = || {
        let task = tools.items(wording::Kind::Task, now).remove(0);
        let reminder = tools.items(wording::Kind::Reminder, now).remove(0);
        Batch {
            deed: Deed::Remove,
            items: vec![task, reminder],
            missing: Vec::new(),
            ask: None,
            agreed: true,
        }
    };
    let whole = pair();
    let mut half = whole.clone();
    half.items[1].id = "žádná".into();
    assert_eq!(
        run(&Action::Batch(half)),
        differs("v připomínkách se nic nezměnilo")
    );
    run(&Action::AddTask("zalít kytky".into()));
    assert_eq!(run(&Action::Batch(pair())), Check::Fits);

    let click = Action::Click(Target::Number(1));
    assert_eq!(tools.check(&click, &[]), Check::Unknown);
    let command = Action::Command {
        command: "dir".into(),
        purpose: "zkouška".into(),
    };
    assert_eq!(run(&command), Check::Unknown);
}

#[test]
fn whole_plan_is_taken_back_at_once() {
    let (tools, fake) = fake_tools("ukol-vraceni");
    let names = ["dokumenty/a.pdf", "dokumenty/b.pdf"];
    let trial = give_files(&fake, "ukol-vraceni", &names);
    let before = files_in(&trial);
    let rename = |text: &str| {
        let (action, _) = judged(&tools, text);
        assert_eq!(tools.run_in_plan(7, &action).unwrap().1, Check::Fits);
    };
    rename("přejmenuj soubor a na prvni");
    let command = Action::Command {
        command: "dir".into(),
        purpose: "zkouška".into(),
    };
    tools.run_in_plan(7, &command).unwrap();
    told_and_done(&tools, &fake, Action::Volume(Volume::Up));
    rename("přejmenuj soubor b na druhy");

    let (said, done) = told_and_done(&tools, &fake, Action::Undo);
    assert_eq!(
        said,
        "Soubor je zpátky. Tohle vrátit nejde, příkaz už proběhl a jeho následky neznám."
    );
    assert_eq!(files_in(&trial), before);
    assert!(done.is_empty(), "{done:?}");
    let (_, done) = told_and_done(&tools, &fake, Action::Undo);
    assert_eq!(done, ["volume Set(70)", "volume Unmute"]);
}

#[test]
fn plan_without_a_way_back_says_so() {
    let (tools, fake) = fake_tools("ukol-bez-cesty");
    told_and_done(&tools, &fake, Action::Volume(Volume::Up));
    let never = "co udělal cizí nástroj, vrátit neumím";
    tools
        .undo
        .push_to_plan(3, Step::Never(crate::reply::Text(never, never)));
    let (said, done) = told_and_done(&tools, &fake, Action::Undo);
    assert_eq!(said, format!("Tohle vrátit nejde, {never}."));
    assert!(done.is_empty(), "{done:?}");
}

/// Povel, který zazní během kroku, si s ním kroky nesmíchá.
#[test]
fn plan_steps_and_commands_stay_apart() {
    let (tools, _) = fake_tools("ukol-soubeh");
    tools.undo.begin_plan(5);
    tools.undo.in_plan(5, || {
        // Jako hlasový povel z jiného vlákna.
        std::thread::scope(|s| {
            s.spawn(|| {
                tools.undo.begin();
                tools.undo.push(Step::Note("povel".into()));
            });
        });
        tools.undo.push(Step::Note("úkol".into()));
    });
    tools.undo.push(Step::Note("další povel".into()));
    let notes = |steps: &[Step]| steps.len();
    assert_eq!(tools.undo.look(5, 0, notes), 1);
    assert_eq!(tools.undo.take().map(|s| s.len()), Some(1));
    assert_eq!(tools.undo.take().map(|s| s.len()), Some(1));
    assert_eq!(tools.undo.take().map(|s| s.len()), Some(1));
    assert!(tools.undo.take().is_none());
}
