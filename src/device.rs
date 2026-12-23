//! Zásahy do počítače. Trait je tu proto, aby testy nic doopravdy neotevíraly.

use anyhow::Result;

use crate::{
    apps::App,
    closing::Closed,
    tools::{MediaKey, Power, Volume},
};

pub trait Device: Send + Sync {
    fn open_app(&self, app: &App) -> Result<()>;
    fn open_url(&self, url: &str) -> Result<()>;
    /// Vrátí výslednou hlasitost v procentech.
    fn volume(&self, change: Volume) -> Result<u8>;
    fn media(&self, key: MediaKey) -> Result<()>;
    /// Krátké systémové pípnutí.
    fn beep(&self);
    /// Řádně vypne nebo restartuje Windows. Programy se neukládanou prací to mohou zastavit.
    fn power(&self, power: Power) -> Result<()>;
    /// Nainstalované programy s odinstalačním příkazem místo ID.
    fn programs(&self) -> Result<Vec<App>>;
    /// Spustí odinstalátor, ten se dál ptá sám.
    fn launch(&self, file: &str, args: &str) -> Result<()>;
    fn is_running(&self, name: &str) -> bool;
    /// Zavře okna aplikace a ukončí ji, může se přitom zeptat na uložení.
    fn close_app(&self, name: &str) -> Result<Closed>;
    fn shell(&self, command: &str) -> Result<String>;
}

#[cfg(windows)]
pub use win::Windows;

#[cfg(windows)]
mod win {
    use std::ptr::{null, null_mut};

    use anyhow::bail;
    use windows::Win32::{
        Media::Audio::{
            Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
            eRender,
        },
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    };
    use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
            VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
        },
        Shell::ShellExecuteW,
        WindowsAndMessaging::{MB_ICONASTERISK, SW_SHOWNORMAL},
    };

    use super::*;

    pub struct Windows;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn shell_open(target: &str, args: &str) -> Result<()> {
        let (file, args) = (wide(target), wide(args));
        // SAFETY: řetězce jsou ukončené nulou a žijí po celou dobu volání.
        let code = unsafe {
            ShellExecuteW(
                null_mut(),
                null(),
                file.as_ptr(),
                args.as_ptr(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (code as isize) <= 32 {
            bail!("Windows to nedokázal otevřít (kód {})", code as isize);
        }
        Ok(())
    }

    impl Device for Windows {
        fn open_app(&self, app: &App) -> Result<()> {
            shell_open(&format!(r"shell:AppsFolder\{}", app.id), "")
        }

        fn open_url(&self, url: &str) -> Result<()> {
            shell_open(url, "")
        }

        fn volume(&self, change: Volume) -> Result<u8> {
            // SAFETY: běžná COM volání, ukazatele spravuje knihovna windows.
            unsafe {
                // Opakovaná inicializace na stejném vlákně nevadí.
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let endpoint: IAudioEndpointVolume = devices
                    .GetDefaultAudioEndpoint(eRender, eConsole)?
                    .Activate(CLSCTX_ALL, None)?;
                let level = endpoint.GetMasterVolumeLevelScalar()?;
                let target = match change {
                    Volume::Up => Some(level + 0.1),
                    Volume::Down => Some(level - 0.1),
                    Volume::Set(percent) => Some(f32::from(percent) / 100.0),
                    Volume::Mute => {
                        endpoint.SetMute(true, std::ptr::null())?;
                        None
                    }
                    Volume::Unmute => {
                        endpoint.SetMute(false, std::ptr::null())?;
                        None
                    }
                };
                if let Some(target) = target {
                    endpoint
                        .SetMasterVolumeLevelScalar(target.clamp(0.0, 1.0), std::ptr::null())?;
                }
                Ok((endpoint.GetMasterVolumeLevelScalar()? * 100.0).round() as u8)
            }
        }

        fn power(&self, power: Power) -> Result<()> {
            // Bez /f, ať se neztratí rozdělaná práce.
            let how = match power {
                Power::Shutdown => "/s",
                Power::Restart => "/r",
            };
            let status = std::process::Command::new("shutdown.exe")
                .args([how, "/t", "0"])
                .status()?;
            if !status.success() {
                bail!("Windows vypnutí odmítl ({status})");
            }
            Ok(())
        }

        fn programs(&self) -> Result<Vec<App>> {
            crate::apps::programs()
        }

        fn launch(&self, file: &str, args: &str) -> Result<()> {
            shell_open(file, args)
        }

        fn is_running(&self, name: &str) -> bool {
            crate::closing::is_running(name)
        }

        fn close_app(&self, name: &str) -> Result<Closed> {
            crate::closing::close(name)
        }

        fn shell(&self, command: &str) -> Result<String> {
            crate::shell::run(command)
        }

        fn beep(&self) {
            // SAFETY: jen přehraje systémový zvuk.
            unsafe { MessageBeep(MB_ICONASTERISK) };
        }

        fn media(&self, key: MediaKey) -> Result<()> {
            let vk = match key {
                MediaKey::PlayPause => VK_MEDIA_PLAY_PAUSE,
                MediaKey::Next => VK_MEDIA_NEXT_TRACK,
                MediaKey::Previous => VK_MEDIA_PREV_TRACK,
            };
            let event = |flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let events = [event(0), event(KEYEVENTF_KEYUP)];
            // SAFETY: pole dvou platných událostí a jejich skutečná velikost.
            let sent = unsafe { SendInput(2, events.as_ptr(), size_of::<INPUT>() as i32) };
            if sent != 2 {
                bail!("Windows klávesu odmítl");
            }
            Ok(())
        }
    }
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;

    #[test]
    fn installed_programs_have_usable_uninstallers() {
        let programs = Windows.programs().unwrap();
        assert!(!programs.is_empty());
        let usable = programs
            .iter()
            .filter(|p| crate::shell::split(&p.id).is_some())
            .count();
        assert!(
            usable * 10 >= programs.len() * 9,
            "{usable}/{}",
            programs.len()
        );
    }
}
