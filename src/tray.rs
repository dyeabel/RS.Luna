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
            NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::*,
    },
};

use crate::{
    assistant::Input,
    gui::{Parts, Tab, Window},
    hud::{State, icon},
    settings::Settings,
};

const CALLBACK: u32 = WM_APP + 1;
const OPEN_MENU: u32 = WM_APP + 2;
const ADD_AGAIN: u32 = WM_APP + 3;
const OPEN_WINDOW: u32 = WM_APP + 4;
const QUIT: u32 = WM_APP + 5;
const CLASS: &str = "JarvisTray";

/// Zpráva, kterou Windows ohlásí nový hlavní panel (po pádu Průzkumníka).
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

#[derive(Debug, Clone, PartialEq)]
enum Command {
    Open(Tab),
    NewConversation,
    ToggleAnonymous,
    ToggleWake,
    ToggleVoice,
    Quit,
}

enum Item {
    Label(String),
    Line,
    Entry {
        text: &'static str,
        checked: bool,
        command: Command,
    },
}

/// Jen to, co se hodí mít na dvě kliknutí. Zbytek je v okně.
fn menu(s: &Settings) -> Vec<Item> {
    let entry = |text, checked, command| Item::Entry {
        text,
        checked,
        command,
    };
    vec![
        entry("Otevřít Lunu", false, Command::Open(Tab::Talk)),
        entry("Nastavení", false, Command::Open(Tab::Settings)),
        entry("Přehled", false, Command::Open(Tab::Overview)),
        Item::Line,
        entry("Nová konverzace", false, Command::NewConversation),
        entry(
            "Poslouchat na „Luno“",
            s.poslouchat_osloveni,
            Command::ToggleWake,
        ),
        entry("Hlasové odpovědi", s.hlas, Command::ToggleVoice),
        entry(
            "Anonymní režim, nic neukládat",
            s.anonymni,
            Command::ToggleAnonymous,
        ),
        Item::Line,
        Item::Label(format!("Mluvit jde i s {}", s.klavesa)),
        entry("Ukončit Lunu", false, Command::Quit),
    ]
}

pub fn start(window: Window) {
    // bez odpovědi: nabídka u hodin
    thread::spawn(move || {
        if let Err(e) = run(&window) {
            crate::problem!("ikona u hodin: {e:#}");
        }
    });
}

/// Druhé spuštění jen otevře okno prvního. Vrátí `false`, když žádné nenašlo.
pub fn open_running() -> bool {
    // SAFETY: názvy jsou ukončené nulou, zpráva nenese ukazatel.
    unsafe {
        let window = FindWindowW(wide(CLASS).as_ptr(), null());
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        // Bez svolení by Windows nechaly okno jen blikat na hlavním panelu.
        AllowSetForegroundWindow(pid);
        !window.is_null() && PostMessageW(window, OPEN_WINDOW, 0, 0) != 0
    }
}

/// Požádá běžící Lunu, ať skončí jako po „Ukončit Lunu“. Posílá to instalace nové verze.
pub fn quit_running() -> bool {
    // SAFETY: název je ukončený nulou, zpráva nenese ukazatel.
    unsafe {
        let window = FindWindowW(wide(CLASS).as_ptr(), null());
        !window.is_null() && PostMessageW(window, QUIT, 0, 0) != 0
    }
}

/// Luna se nespustila a vlastní okno ještě nemá, důvod ukáže okno Windows.
pub fn startup_failed(why: &str) {
    // SAFETY: oba texty jsou ukončené nulou a přežijí volání.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(why).as_ptr(),
            wide("Luna se nespustila").as_ptr(),
            MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Zprávy mohou přijít mimo frontu, proto se jen přepošlou do smyčky.
    // SAFETY: hwnd je okno, kterému zpráva právě přišla.
    unsafe {
        if msg == CALLBACK {
            match l as u32 {
                WM_LBUTTONUP => PostMessageW(hwnd, OPEN_WINDOW, 0, 0),
                WM_RBUTTONUP => PostMessageW(hwnd, OPEN_MENU, 0, 0),
                _ => 0,
            };
            return 0;
        }
        if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
            PostMessageW(hwnd, ADD_AGAIN, 0, 0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

fn run(window: &Window) -> Result<()> {
    let Parts {
        store, hud, phone, ..
    } = &window.parts;
    // SAFETY: okno, ikonu i nabídku vytváří a používá jen toto vlákno.
    unsafe {
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Ordering::Relaxed,
        );
        let class = wide(CLASS);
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
        let tip = wide("Luna");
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
                                crate::problem!("{text}");
                                hud.set(State::Error, "V souboru s nastavením je chyba");
                                last_error = text;
                            }
                        }
                    }
                }
                ADD_AGAIN => {
                    Shell_NotifyIconW(NIM_ADD, &data);
                }
                OPEN_WINDOW => window.open(Tab::Talk),
                QUIT => {
                    Shell_NotifyIconW(NIM_DELETE, &data);
                    let _ = phone.inputs.send(Input::Quit);
                    return Ok(());
                }
                OPEN_MENU => match choose(hwnd, &menu(&store.get())) {
                    None => {}
                    Some(Command::Open(tab)) => window.open(tab),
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
                    Some(command @ (Command::ToggleWake | Command::ToggleVoice)) => {
                        let done = store.change(|s| match command {
                            Command::ToggleWake => s.poslouchat_osloveni = !s.poslouchat_osloveni,
                            _ => s.hlas = !s.hlas,
                        });
                        match done {
                            Ok(()) => hud.set(State::Done, "Nastavení uloženo"),
                            Err(e) => {
                                crate::problem!("{e:#}");
                                hud.set(State::Error, "Nastavení nejde uložit");
                            }
                        }
                    }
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
    copy(&mut data.szInfoTitle, "Luna");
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
