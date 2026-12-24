//! Ikona u hodin s nabídkou. HUD propouští kliknutí, takže se ovládá odsud.

use std::{
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};

use anyhow::{Result, bail};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{
            NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE,
            NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
        },
        WindowsAndMessaging::*,
    },
};

use crate::{
    assistant::Input,
    autostart,
    games::Games,
    hud::{Hud, State, icon},
    phone::Server,
    router::{Phase, Router},
    settings::{Corner, Settings, Store, WINDOWS_VOICE},
    spending::{Spending, decimal},
};

const CALLBACK: u32 = WM_APP + 1;
const OPEN_MENU: u32 = WM_APP + 2;
const ADD_AGAIN: u32 = WM_APP + 3;

/// Zpráva, kterou Windows ohlásí nový hlavní panel (po pádu Průzkumníka).
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

#[derive(Debug, Clone, PartialEq)]
enum Command {
    NewConversation,
    ToggleAnonymous,
    ToggleWake,
    Conversation(u16),
    Pause(f32),
    ToggleLog,
    ToggleLearning,
    ToggleVoice,
    Voice(&'static str),
    Speed(f64),
    Key(&'static str),
    ToggleHud,
    ToggleText,
    Corner(Corner),
    Size(f32),
    Limit(f64),
    ToggleModel,
    ToggleAnswers,
    ToggleGames,
    ToggleTerminal,
    TogglePhone,
    PairPhone,
    RemovePhone(String),
    ToggleStartup,
    OpenFile,
    Quit,
}

enum Item {
    Label(String),
    Line,
    Entry {
        text: String,
        checked: bool,
        command: Command,
    },
    Sub {
        text: String,
        items: Vec<Item>,
    },
}

fn menu(
    s: &Settings,
    spent: f64,
    phase: &str,
    games: &str,
    startup: bool,
    phones: &[(String, String)],
) -> Vec<Item> {
    let entry = |text: &str, checked: bool, command: Command| Item::Entry {
        text: text.into(),
        checked,
        command,
    };
    let sub = |text: &str, items: Vec<Item>| Item::Sub {
        text: text.into(),
        items,
    };
    let mut keys: Vec<Item> = [
        ("Pravý Ctrl", "RCtrl"),
        ("Pravý Shift", "RShift"),
        ("F9", "F9"),
        ("F13", "F13"),
        ("Scroll Lock", "ScrollLock"),
    ]
    .map(|(text, key)| entry(text, s.klavesa.eq_ignore_ascii_case(key), Command::Key(key)))
    .into();
    keys.push(Item::Label("Jinou zadáte v souboru".into()));
    vec![
        Item::Label(format!("Jarvis: držte {} a mluvte", s.klavesa)),
        entry("Nová konverzace", false, Command::NewConversation),
        Item::Line,
        entry(
            "Poslouchat na „Jarvisi“",
            s.poslouchat_osloveni,
            Command::ToggleWake,
        ),
        sub(
            "Poslouchat dál bez oslovení",
            [
                ("Ne, vždy oslovit", 0),
                ("15 sekund ticha", 15),
                ("30 sekund ticha", 30),
                ("1 minutu ticha", 60),
            ]
            .map(|(text, v)| entry(text, s.rozhovor_sekund == v, Command::Conversation(v)))
            .into(),
        ),
        sub(
            "Čekat na dokončení myšlenky",
            [
                ("Ne, odpovídat hned", 0.0),
                ("Krátce (1 s)", 1.0),
                ("Déle (2 s)", 2.0),
                ("Dlouho (3 s)", 3.0),
            ]
            .map(|(text, v)| entry(text, s.pauza_sekund == v, Command::Pause(v)))
            .into(),
        ),
        entry("Hlasové odpovědi", s.hlas, Command::ToggleVoice),
        sub(
            "Hlas",
            [
                ("Mužský M5", "M5"),
                ("Ženský F5", "F5"),
                ("Jakub z Windows", WINDOWS_VOICE),
            ]
            .map(|(text, name)| entry(text, s.hlas_jmeno == name, Command::Voice(name)))
            .into_iter()
            .chain([Item::Label("Další zadáte v souboru".into())])
            .collect(),
        ),
        sub(
            "Rychlost řeči",
            [
                ("Pomalá", 0.9),
                ("Běžná", 1.0),
                ("Svižná", 1.15),
                ("Rychlá", 1.4),
            ]
            .map(|(text, v)| entry(text, (s.rychlost_reci - v).abs() < 0.01, Command::Speed(v)))
            .into(),
        ),
        sub("Klávesa pro mluvení", keys),
        Item::Line,
        entry("Ukazatel na obrazovce", s.hud, Command::ToggleHud),
        entry("Text v ukazateli", s.hud_text, Command::ToggleText),
        sub(
            "Umístění",
            Corner::ALL
                .map(|c| {
                    let text = match c {
                        Corner::VpravoDole => "Vpravo dole",
                        Corner::VlevoDole => "Vlevo dole",
                        Corner::VpravoNahore => "Vpravo nahoře",
                        Corner::VlevoNahore => "Vlevo nahoře",
                    };
                    entry(text, s.hud_umisteni == c, Command::Corner(c))
                })
                .into(),
        ),
        sub(
            "Velikost",
            [
                ("Malá", 0.8),
                ("Běžná", 1.0),
                ("Velká", 1.3),
                ("Největší", 1.7),
            ]
            .map(|(text, v)| entry(text, (s.hud_velikost - v).abs() < 0.01, Command::Size(v)))
            .into(),
        ),
        Item::Line,
        entry("Místní model", s.mistni_model, Command::ToggleModel),
        entry(
            "Na otázky odpovídá místní model",
            s.mistni_model_odpovida,
            Command::ToggleAnswers,
        ),
        Item::Label(phase.into()),
        entry("Herní povely", s.herni_povely, Command::ToggleGames),
        entry(
            "Příkazy v terminálu (na potvrzení)",
            s.terminal,
            Command::ToggleTerminal,
        ),
        Item::Label(games.into()),
        sub(
            "Telefon",
            [
                entry("Spojení v domácí síti", s.telefon, Command::TogglePhone),
                entry("Spárovat telefon…", false, Command::PairPhone),
            ]
            .into_iter()
            .chain(phones.iter().map(|(id, name)| {
                entry(
                    &format!("Odebrat {name}"),
                    false,
                    Command::RemovePhone(id.clone()),
                )
            }))
            .collect(),
        ),
        Item::Line,
        Item::Label(if s.limit_mesicne > 0.0 {
            format!(
                "Claude tento měsíc: {} $ z {} $",
                decimal(spent),
                s.limit_mesicne
            )
        } else {
            format!("Claude tento měsíc: {} $", decimal(spent))
        }),
        sub(
            "Měsíční limit",
            [
                ("5 $", 5.0),
                ("10 $", 10.0),
                ("20 $", 20.0),
                ("50 $", 50.0),
                ("Bez limitu", 0.0),
            ]
            .map(|(text, v)| entry(text, (s.limit_mesicne - v).abs() < 0.01, Command::Limit(v)))
            .into(),
        ),
        Item::Line,
        entry(
            "Anonymní režim, nic neukládat",
            s.anonymni,
            Command::ToggleAnonymous,
        ),
        entry("Zapisovat, co se dělo", s.zaznam, Command::ToggleLog),
        entry("Učit se z rozhovorů", s.uceni, Command::ToggleLearning),
        entry(
            "Spouštět po přihlášení do Windows",
            startup,
            Command::ToggleStartup,
        ),
        entry("Otevřít soubor s nastavením", false, Command::OpenFile),
        entry("Ukončit Jarvise", false, Command::Quit),
    ]
}

fn describe(phase: Phase, (local, claude): (u32, u32)) -> String {
    let phase = match phase {
        Phase::Off => "není v paměti karty",
        Phase::Loading => "načítá se",
        Phase::Ready => "připravený v paměti karty",
        Phase::Failed => "nejde spustit",
    };
    format!("  {phase}; od spuštění {local}× místně, {claude}× Claude")
}

/// Použije volbu z nabídky na nastavení. Ostatní volby nastavení nemění.
fn apply(command: &Command, s: &mut Settings) {
    match command {
        Command::ToggleVoice => s.hlas = !s.hlas,
        Command::ToggleWake => s.poslouchat_osloveni = !s.poslouchat_osloveni,
        Command::ToggleLog => s.zaznam = !s.zaznam,
        Command::ToggleLearning => s.uceni = !s.uceni,
        Command::Conversation(v) => s.rozhovor_sekund = *v,
        Command::Pause(v) => s.pauza_sekund = *v,
        Command::Voice(name) => s.hlas_jmeno = (*name).into(),
        Command::Speed(v) => s.rychlost_reci = *v,
        Command::Key(key) => s.klavesa = (*key).into(),
        Command::ToggleHud => s.hud = !s.hud,
        Command::ToggleText => s.hud_text = !s.hud_text,
        Command::Corner(c) => s.hud_umisteni = *c,
        Command::Size(v) => s.hud_velikost = *v,
        Command::Limit(v) => s.limit_mesicne = *v,
        Command::ToggleModel => s.mistni_model = !s.mistni_model,
        Command::ToggleAnswers => s.mistni_model_odpovida = !s.mistni_model_odpovida,
        Command::ToggleGames => s.herni_povely = !s.herni_povely,
        Command::ToggleTerminal => s.terminal = !s.terminal,
        Command::TogglePhone => s.telefon = !s.telefon,
        Command::NewConversation
        | Command::ToggleAnonymous
        | Command::PairPhone
        | Command::RemovePhone(_)
        | Command::ToggleStartup
        | Command::OpenFile
        | Command::Quit => {}
    }
}

pub fn start(
    store: Store,
    spending: Spending,
    router: Router,
    games: Games,
    hud: Hud,
    startup: String,
    phone: Server,
) {
    thread::spawn(move || {
        if let Err(e) = run(&store, &spending, &router, &games, &hud, &startup, &phone) {
            eprintln!("! ikona u hodin: {e:#}");
        }
    });
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Zprávy mohou přijít mimo frontu, proto se jen přepošlou do smyčky.
    // SAFETY: hwnd je okno, kterému zpráva právě přišla.
    unsafe {
        if msg == CALLBACK {
            if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                PostMessageW(hwnd, OPEN_MENU, 0, 0);
            }
            return 0;
        }
        if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
            PostMessageW(hwnd, ADD_AGAIN, 0, 0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

fn run(
    store: &Store,
    spending: &Spending,
    router: &Router,
    games: &Games,
    hud: &Hud,
    startup: &str,
    phone: &Server,
) -> Result<()> {
    // SAFETY: okno, ikonu i nabídku vytváří a používá jen toto vlákno.
    unsafe {
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Ordering::Relaxed,
        );
        let class = wide("JarvisTray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            wc.hInstance,
            null(),
        );
        if hwnd.is_null() {
            bail!("okno nejde vytvořit: {}", std::io::Error::last_os_error());
        }
        let mut pixels = icon(32);
        let mask = [0u8; 32 * 32 / 8];
        // Ikona chce pořadí barev BGRA.
        pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p.swap(0, 2));
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: CALLBACK,
            hIcon: CreateIcon(wc.hInstance, 32, 32, 1, 32, mask.as_ptr(), pixels.as_ptr()),
            ..std::mem::zeroed()
        };
        let tip = wide("Jarvis");
        data.szTip[..tip.len()].copy_from_slice(&tip);
        if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
            bail!("Windows ikonu nepřidal");
        }
        // Jednou za sekundu se zkontroluje, zda uživatel neupravil soubor.
        SetTimer(hwnd, 1, 1000, None);

        let mut last_error = String::new();
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                WM_TIMER => {
                    show_notices(&data);
                    match store.reload() {
                        Ok(changed) => {
                            last_error.clear();
                            if changed {
                                hud.set(State::Done, "Nastavení načteno");
                            }
                        }
                        Err(e) => {
                            let text = format!("{e:#}");
                            if text != last_error {
                                eprintln!("! {text}");
                                hud.set(State::Error, "V souboru s nastavením je chyba");
                                last_error = text;
                            }
                        }
                    }
                }
                ADD_AGAIN => {
                    Shell_NotifyIconW(NIM_ADD, &data);
                }
                OPEN_MENU => match choose(
                    hwnd,
                    &menu(
                        &store.get(),
                        spending.this_month(),
                        &describe(router.phase(), router.handled()),
                        &games.status(),
                        autostart::is_on(),
                        &phone.phones.list(),
                    ),
                ) {
                    None => {}
                    Some(Command::Quit) => {
                        Shell_NotifyIconW(NIM_DELETE, &data);
                        let _ = phone.inputs.send(Input::Quit);
                        return Ok(());
                    }
                    Some(Command::NewConversation) => {
                        let _ = phone.inputs.send(Input::NewConversation);
                    }
                    Some(Command::ToggleAnonymous) => {
                        let _ = phone.inputs.send(Input::Anonymous(!store.is_anonymous()));
                    }
                    Some(Command::PairPhone) => {
                        if let Err(e) = phone.show_code() {
                            eprintln!("! párování telefonu: {e:#}");
                            hud.set(State::Error, &format!("{e:#}"));
                        }
                    }
                    Some(Command::RemovePhone(id)) => match phone.phones.remove(&id) {
                        Ok(()) => hud.set(State::Done, "Telefon už nemá přístup"),
                        Err(e) => {
                            eprintln!("! {e:#}");
                            hud.set(State::Error, "Seznam telefonů nejde uložit");
                        }
                    },
                    Some(Command::ToggleStartup) => {
                        let on = !autostart::is_on();
                        match autostart::set(on.then_some(startup)) {
                            Ok(()) if on => hud.set(State::Done, "Spustím se po přihlášení"),
                            Ok(()) => hud.set(State::Done, "Po přihlášení se nespustím"),
                            Err(e) => {
                                eprintln!("! {e:#}");
                                hud.set(State::Error, "Spouštění nejde nastavit");
                            }
                        }
                    }
                    Some(Command::OpenFile) => {
                        if let Some(path) = store.path() {
                            // Poznámkový blok je vždy po ruce, .toml často nemá přiřazený program.
                            let file =
                                wide(&format!("\"{}\"", std::path::absolute(path)?.display()));
                            ShellExecuteW(
                                null_mut(),
                                null(),
                                wide("notepad.exe").as_ptr(),
                                file.as_ptr(),
                                null(),
                                SW_SHOWNORMAL,
                            );
                        }
                    }
                    Some(command) => match store.change(|s| apply(&command, s)) {
                        Ok(()) => {
                            hud.set(State::Done, "Nastavení uloženo");
                            if matches!(command, Command::Voice(_) | Command::Speed(_)) {
                                let _ = phone.inputs.send(Input::TryVoice);
                            }
                        }
                        Err(e) => {
                            eprintln!("! {e:#}");
                            hud.set(State::Error, "Nastavení nejde uložit");
                        }
                    },
                },
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    Ok(())
}

/// Oznámení, která čekají na vlákno s ikonou.
static NOTICES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Pošle text do oznámení Windows.
pub fn notify(text: &str) {
    NOTICES.lock().unwrap().push(text.into());
}

fn show_notices(icon: &NOTIFYICONDATAW) {
    let notices = std::mem::take(&mut *NOTICES.lock().unwrap());
    if notices.is_empty() {
        return;
    }
    let mut data = *icon;
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
    let copy = |to: &mut [u16], text: &str| {
        // Poslední znak zůstává nula.
        let room = to.len() - 1;
        for (to, c) in to[..room].iter_mut().zip(text.encode_utf16()) {
            *to = c;
        }
    };
    copy(&mut data.szInfoTitle, "Jarvis");
    copy(&mut data.szInfo, &notices.join("\n"));
    // SAFETY: struktura je kopie té, se kterou se ikona přidala.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

/// Ukáže nabídku u kurzoru a počká na volbu.
unsafe fn choose(hwnd: HWND, items: &[Item]) -> Option<Command> {
    unsafe fn fill(menu: HMENU, items: &[Item], commands: &mut Vec<Command>) {
        // SAFETY: nabídka je platná a texty žijí po dobu volání, Windows si je kopíruje.
        unsafe {
            for item in items {
                match item {
                    Item::Line => AppendMenuW(menu, MF_SEPARATOR, 0, null()),
                    Item::Label(text) => {
                        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, wide(text).as_ptr())
                    }
                    Item::Entry {
                        text,
                        checked,
                        command,
                    } => {
                        commands.push(command.clone());
                        let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 };
                        AppendMenuW(menu, flags, commands.len(), wide(text).as_ptr())
                    }
                    Item::Sub { text, items } => {
                        let sub = CreatePopupMenu();
                        fill(sub, items, commands);
                        AppendMenuW(
                            menu,
                            MF_STRING | MF_POPUP,
                            sub as usize,
                            wide(text).as_ptr(),
                        )
                    }
                };
            }
        }
    }
    let mut commands = Vec::new();
    // SAFETY: hwnd patří tomuto vláknu, podnabídky se uvolní spolu s hlavní nabídkou.
    let picked = unsafe {
        let menu = CreatePopupMenu();
        fill(menu, items, &mut commands);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Bez toho by nabídka po kliknutí jinam nezmizela.
        SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        picked
    };
    commands
        .into_iter()
        .nth(usize::try_from(picked).ok()?.checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(items: &[Item]) -> Vec<(bool, Command)> {
        items
            .iter()
            .flat_map(|i| match i {
                Item::Entry {
                    checked, command, ..
                } => vec![(*checked, command.clone())],
                Item::Sub { items, .. } => entries(items),
                _ => Vec::new(),
            })
            .collect()
    }

    /// Každá volba po použití platí, jde uložit a v nabídce je zaškrtnutá.
    #[test]
    fn every_choice_is_applied_and_checked() {
        for (checked, command) in entries(&menu(&Settings::default(), 1.0, "", "", false, &[])) {
            let store = Store::in_memory();
            store.change(|s| apply(&command, s)).unwrap();
            let after = entries(&menu(&store.get(), 1.0, "", "", false, &[]))
                .into_iter()
                .find(|(_, c)| *c == command)
                .unwrap()
                .0;
            match command {
                Command::ToggleVoice
                | Command::ToggleWake
                | Command::ToggleLog
                | Command::ToggleLearning
                | Command::ToggleHud
                | Command::ToggleText
                | Command::ToggleModel
                | Command::ToggleAnswers
                | Command::ToggleGames
                | Command::ToggleTerminal
                | Command::TogglePhone => {
                    assert_ne!(checked, after)
                }
                Command::NewConversation
                | Command::ToggleAnonymous
                | Command::PairPhone
                | Command::ToggleStartup
                | Command::OpenFile
                | Command::Quit => assert!(!after),
                _ => assert!(after, "{command:?}"),
            }
        }
    }
}
