//! Přepínání a skládání oken na obrazovce.

use anyhow::{Context, Result, bail};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    },
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_MENU,
        },
        WindowsAndMessaging::{
            GetForegroundWindow, GetWindowPlacement, GetWindowRect, IsIconic, IsWindow,
            SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SWP_NOZORDER,
            SetForegroundWindow, SetWindowPos, ShowWindow, WINDOWPLACEMENT,
        },
    },
};

use crate::{say, tools::Place, undo::Spot};

/// Stiskne klávesy naráz a zase je pustí.
pub fn press(keys: &[u16]) {
    let input = |key: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let down = keys.iter().map(|k| input(*k, 0));
    let up = keys.iter().rev().map(|k| input(*k, KEYEVENTF_KEYUP));
    let all: Vec<INPUT> = down.chain(up).collect();
    // SAFETY: pole je platné po dobu volání a velikost prvku odpovídá.
    unsafe { SendInput(all.len() as u32, all.as_ptr(), size_of::<INPUT>() as i32) };
}

fn focus(window: HWND) -> bool {
    // Windows dovolí vzít si popředí jen tomu, kdo naposledy dostal vstup.
    // Samotný Alt by otevřel nabídku a spolkl první kliknutí, prázdná klávesa tomu zabrání.
    press(&[VK_MENU, 0xE8]);
    // SAFETY: neplatné okno funkce odmítnou.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window) != 0
    }
}

/// Dá okno dopředu. Vrátí `false`, když už tam bylo.
pub fn bring(window: HWND) -> Result<bool> {
    // SAFETY: bez parametrů.
    if unsafe { GetForegroundWindow() } == window {
        return Ok(false);
    }
    if !focus(window) {
        bail!(say!(
            "okno se nepodařilo dát dopředu",
            "the window could not be brought to the front"
        ));
    }
    Ok(true)
}

/// Polovina obrazovky, na které okno je.
fn half(window: HWND, left: bool) -> Result<RECT> {
    // SAFETY: struktura je obyčejná data s vyplněnou velikostí.
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    // SAFETY: viz výše.
    let known = unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    };
    if known == 0 {
        bail!(say!(
            "obrazovku okna nevidím",
            "I can’t see the window’s screen"
        ));
    }
    let mut area = info.rcWork;
    let middle = i32::midpoint(area.left, area.right);
    if left {
        area.right = middle;
    } else {
        area.left = middle;
    }
    Ok(area)
}

fn snap(window: HWND, left: bool) -> Result<()> {
    let area = half(window, left)?;
    // SAFETY: neplatné okno funkce odmítnou, výstupy mají správnou velikost.
    unsafe {
        ShowWindow(window, SW_RESTORE);
        // Okna mají kolem sebe neviditelný okraj, bez opravy by mezi nimi byla mezera.
        let (mut outer, mut inner): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        let known = GetWindowRect(window, &mut outer) != 0
            && DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&raw mut inner).cast(),
                size_of::<RECT>() as u32,
            ) == 0;
        if !known {
            inner = outer;
        }
        let x = area.left - (inner.left - outer.left);
        let y = area.top - (inner.top - outer.top);
        let right = area.right + (outer.right - inner.right);
        let bottom = area.bottom + (outer.bottom - inner.bottom);
        let window_after = std::ptr::null_mut();
        if SetWindowPos(
            window,
            window_after,
            x,
            y,
            right - x,
            bottom - y,
            SWP_NOZORDER,
        ) == 0
        {
            bail!(say!(
                "okno se nenechá přesunout, možná běží jako správce",
                "the window won’t move, it may be running as administrator"
            ));
        }
    }
    Ok(())
}

/// Kde okno je. Bez jména to v popředí.
pub fn spot(app: Option<&str>) -> Option<Spot> {
    // SAFETY: bez parametrů, struktury jsou obyčejná data a neplatné okno funkce odmítnou.
    unsafe {
        let front = GetForegroundWindow();
        let window = match app {
            Some(name) => crate::closing::find_window(name)?,
            None => front,
        };
        let mut place: WINDOWPLACEMENT = std::mem::zeroed();
        place.length = size_of::<WINDOWPLACEMENT>() as u32;
        let mut area: RECT = std::mem::zeroed();
        if GetWindowPlacement(window, &mut place) == 0 || GetWindowRect(window, &mut area) == 0 {
            return None;
        }
        // U zmenšeného okna je skutečné místo jen v umístění.
        if place.showCmd == SW_SHOWMINIMIZED as u32 {
            area = place.rcNormalPosition;
        }
        Some(Spot {
            window: window as isize,
            show: place.showCmd,
            area: [area.left, area.top, area.right, area.bottom],
            front: front as isize,
        })
    }
}

pub fn put_back(spot: &Spot) -> Result<()> {
    let window = spot.window as HWND;
    // SAFETY: neplatné okno funkce odmítnou.
    unsafe {
        if IsWindow(window) == 0 {
            bail!(say!(
                "to okno už neexistuje",
                "that window no longer exists"
            ));
        }
        match spot.show as i32 {
            SW_SHOWMAXIMIZED => {
                ShowWindow(window, SW_MAXIMIZE);
            }
            SW_SHOWMINIMIZED => {
                ShowWindow(window, SW_MINIMIZE);
            }
            _ => {
                ShowWindow(window, SW_RESTORE);
                let [left, top, right, bottom] = spot.area;
                let after = std::ptr::null_mut();
                let (width, height) = (right - left, bottom - top);
                if SetWindowPos(window, after, left, top, width, height, SWP_NOZORDER) == 0 {
                    bail!(say!(
                        "okno se nenechá přesunout, možná běží jako správce",
                        "the window won’t move, it may be running as administrator"
                    ));
                }
            }
        }
        let front = spot.front as HWND;
        if IsWindow(front) != 0 {
            focus(front);
        }
    }
    Ok(())
}

/// Bez jména platí okno v popředí.
pub fn arrange(app: Option<&str>, place: Place) -> Result<()> {
    let window = match app {
        Some(name) => crate::closing::find_window(name)
            .with_context(|| say!("{name} nemá otevřené okno", "{name} has no open window"))?,
        // SAFETY: bez parametrů, vrátí okno nebo nulu.
        None => unsafe { GetForegroundWindow() },
    };
    if window.is_null() {
        bail!(say!(
            "žádné okno není v popředí",
            "no window is in the foreground"
        ));
    }
    // SAFETY: neplatné okno funkce odmítne.
    unsafe {
        match place {
            Place::Front => {
                if !focus(window) {
                    bail!(say!(
                        "okno se nepodařilo dát dopředu",
                        "the window could not be brought to the front"
                    ));
                }
            }
            Place::Minimized => {
                ShowWindow(window, SW_MINIMIZE);
            }
            Place::Maximized => {
                ShowWindow(window, SW_MAXIMIZE);
                focus(window);
            }
            Place::Left | Place::Right => {
                snap(window, place == Place::Left)?;
                focus(window);
            }
        }
    }
    Ok(())
}
