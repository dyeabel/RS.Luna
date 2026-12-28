//! Stisk kláves přes standardní Windows `SendInput`. Do hry se nijak nezasahuje.

use std::time::Duration;

use anyhow::{Result, bail};

use crate::{keys::Key, profile::Profile};

#[derive(Debug, PartialEq)]
pub enum Sent {
    Yes,
    /// V popředí je jiné okno, nic se nestisklo.
    WrongWindow(String),
}

/// Stiskne kombinaci, ale jen když je hra právě v popředí.
pub fn send_to_game(profile: &Profile, keys: &[Key], hold_ms: u64) -> Result<Sent> {
    let window = foreground_process().unwrap_or_default();
    if !profile.processes.contains(&window) {
        return Ok(Sent::WrongWindow(window));
    }
    press(keys, Duration::from_millis(hold_ms))?;
    Ok(Sent::Yes)
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::{mem::size_of, thread::sleep};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VSC_TO_VK_EX,
                MapVirtualKeyW, SendInput,
            },
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
    };

    /// Mezera mezi modifikátorem a klávesou, aby hra stihla modifikátor zaregistrovat.
    const CHORD_GAP: Duration = Duration::from_millis(15);

    /// Název programu v popředí malými písmeny, např. `hra.exe`.
    pub fn foreground_process() -> Option<String> {
        // SAFETY: handle se zavře ve všech větvích a buffer má předanou délku.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
            if pid == 0 {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(process);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            path.rsplit('\\').next().map(str::to_lowercase)
        }
    }

    fn key_event(key: Key, up: bool) -> Result<()> {
        let mut flags = KEYEVENTF_SCANCODE;
        if key.extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: key.scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        // SAFETY: předává se jeden platný INPUT a jeho skutečná velikost.
        if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } != 1 {
            bail!(crate::say!(
                "Windows stisk odmítl: {}",
                "Windows refused the key press: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn press(keys: &[Key], hold: Duration) -> Result<()> {
        let mut result = Ok(());
        let mut down = 0;
        for (i, key) in keys.iter().enumerate() {
            if i > 0 {
                sleep(CHORD_GAP);
            }
            result = key_event(*key, false);
            if result.is_err() {
                break;
            }
            down += 1;
        }
        if result.is_ok() {
            sleep(hold);
        }
        // Uvolnit vše stisknuté i po chybě, jinak by ve hře zůstal držený třeba Ctrl.
        for key in keys[..down].iter().rev() {
            let released = key_event(*key, true);
            if result.is_ok() {
                result = released;
            }
        }
        result
    }

    /// Běží v popředí hra, video nebo prezentace na celé obrazovce?
    pub fn is_fullscreen() -> bool {
        use windows_sys::Win32::UI::Shell::{
            QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
            SHQueryUserNotificationState,
        };
        let mut state = 0;
        // SAFETY: funkce jen vyplní předané číslo.
        let result = unsafe { SHQueryUserNotificationState(&mut state) };
        result == 0
            && matches!(
                state,
                QUNS_BUSY | QUNS_PRESENTATION_MODE | QUNS_RUNNING_D3D_FULL_SCREEN
            )
    }

    /// Klávesa, kterou uživatel drží při mluvení. Jen se čte její stav, nikomu se nebere.
    pub struct PushToTalk(i32);

    impl PushToTalk {
        pub fn new(key: Key) -> Result<Self> {
            let scan = u32::from(key.scan) | if key.extended { 0xE000 } else { 0 };
            // SAFETY: funkce jen převádí číslo podle rozložení klávesnice.
            match unsafe { MapVirtualKeyW(scan, MAPVK_VSC_TO_VK_EX) } {
                0 => bail!(crate::say!(
                    "tuhle klávesu Windows nezná",
                    "Windows does not know this key"
                )),
                vk => Ok(Self(vk as i32)),
            }
        }

        pub fn is_down(&self) -> bool {
            // SAFETY: čte stav klávesy, nemá vedlejší účinky.
            unsafe { GetAsyncKeyState(self.0) < 0 }
        }
    }
}

#[cfg(not(windows))]
mod os {
    use super::*;

    pub fn foreground_process() -> Option<String> {
        None
    }
    pub fn is_fullscreen() -> bool {
        false
    }
    pub fn press(_: &[Key], _: Duration) -> Result<()> {
        bail!(crate::say!(
            "stisk kláves zatím umí jen Windows",
            "key presses work only on Windows so far"
        ))
    }
    pub struct PushToTalk;
    impl PushToTalk {
        pub fn new(_: Key) -> Result<Self> {
            bail!(crate::say!(
                "poslech zatím umí jen Windows",
                "listening works only on Windows so far"
            ))
        }
        pub fn is_down(&self) -> bool {
            false
        }
    }
}

pub use os::{PushToTalk, foreground_process, is_fullscreen, press};
