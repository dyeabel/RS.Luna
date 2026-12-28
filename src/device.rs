//! Zásahy do počítače. Trait je tu proto, aby testy nic doopravdy neotevíraly.

use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use anyhow::Result;

use crate::{
    apps::App,
    clipboard::Selected,
    closing::Closed,
    day::Weather,
    dialog::{Dialog, Reply},
    files::{self, Recycled, Trouble},
    labels::Label,
    numbers::Tag,
    pc::Load,
    screen::{Element, View},
    sight::{Frame, Monitor, Picture, Shot},
    terminal,
    tools::{Chord, MediaKey, PageKey, Place, Power, Screen, Tabs, Volume},
    undo::Spot,
    watch::Download,
    windows_settings::{Level, Output},
};

pub trait Device: Send + Sync {
    fn open_app(&self, app: &App) -> Result<()>;
    fn open_url(&self, url: &str) -> Result<()>;
    /// Otevře Claude Code v okně nad složkou s kódem.
    fn claude_code(&self, folder: &std::path::Path, task: &str) -> Result<()>;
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
    /// Programy s otevřeným oknem.
    fn open_apps(&self) -> Vec<String>;
    /// Přepne na okno nebo ho přesune. Bez jména to v popředí.
    fn arrange(&self, app: Option<&str>, place: Place) -> Result<()>;
    fn screen(&self, what: Screen) -> Result<()>;
    /// Hlasitost jedné aplikace. `None`, když zrovna nehraje.
    fn app_volume(&self, app: &str, change: Volume) -> Result<Option<u8>>;
    /// Vypne nebo zapne zvuk aplikace. Vrátí, jestli byl vypnutý, `None`, když nehrála.
    fn mute(&self, app: &str, on: bool) -> Result<Option<bool>>;
    /// Hlasitost v procentech a jestli je zvuk vypnutý, případně jen u jedné aplikace.
    fn sound(&self, app: Option<&str>) -> Result<Option<(u8, bool)>>;
    /// Připojené výstupy zvuku.
    fn outputs(&self) -> Result<Vec<Output>>;
    /// ID výstupu, do kterého zvuk jde.
    fn output(&self) -> Result<String>;
    fn set_output(&self, id: &str) -> Result<()>;
    /// Jas monitorů, které ho dovolí číst po kabelu.
    fn brightness(&self) -> Result<Vec<Level>>;
    fn set_brightness(&self, levels: &[Level]) -> Result<()>;
    /// Je Bluetooth zapnutý? `None`, když ho počítač nemá.
    fn bluetooth(&self) -> Result<Option<bool>>;
    fn set_bluetooth(&self, on: bool) -> Result<()>;
    fn open_sound_settings(&self) -> Result<()>;
    /// Kde je okno a co je vepředu. Bez jména to vepředu.
    fn spot(&self, app: Option<&str>) -> Option<Spot>;
    fn put_back(&self, spot: &Spot) -> Result<()>;
    fn weather(&self, city: &str, tomorrow: bool) -> Result<Weather>;
    /// Text ze schránky, případně nejdřív zkopírovaný z označení v okně vepředu.
    fn copied(&self, selection: bool) -> Result<String>;
    fn copy(&self, text: &str) -> Result<()>;
    /// Dá obrázek PNG do schránky.
    fn copy_picture(&self, png: &[u8]) -> Result<()>;
    /// Titulek okna vepředu. Prázdný u vlastního okna.
    fn front_title(&self) -> Result<String>;
    /// Označený text v okně vepředu. `all`: nejdřív označit celé pole, ve kterém je kurzor.
    fn selected(&self, all: bool) -> Result<Option<Selected>>;
    /// Vloží text místo toho, co bylo označené. Výsledek zůstane i ve schránce.
    fn replace(&self, was: &Selected, text: &str) -> Result<()>;
    /// Smaže `erase` znaků před kurzorem a napíše text. Vrátí okno, do kterého psal.
    /// Mazat jde jen v okně `last`.
    fn dictate(&self, text: &str, erase: usize, last: Option<isize>) -> Result<isize>;
    /// Okno vepředu a jméno jeho programu.
    fn front_window(&self) -> Result<(isize, String)>;
    /// Text okna, i když není vepředu. `None`, když už neexistuje.
    fn text_in(&self, window: isize) -> Result<Option<String>>;
    /// Otevřené terminály a jejich text, vrchní první. Ten s Lunou mezi nimi není.
    fn terminals(&self) -> Vec<(isize, String)>;
    /// Soubory ve složce stažených.
    fn downloads(&self) -> Result<Vec<Download>>;
    /// Jméno programu v okně vepředu.
    fn front_app(&self) -> Result<String>;
    /// Zamčený počítač. Na rozdíl od `front_app` oknem nehýbe.
    fn locked(&self) -> bool;
    /// Obsah okna vepředu. `settle`: počkat, až se po předchozí akci ustálí.
    fn view(&self, settle: bool) -> Result<View>;
    /// Dá dopředu prohlížeč, případně i kartu s danou stránkou. `false`, když otevřená není.
    fn browser(&self, page: Option<&str>) -> Result<bool>;
    /// Přepne, otevře nebo zavře záložku prohlížeče.
    fn tab(&self, step: &Tabs) -> Result<String>;
    /// Je otevřená záložka s takovým názvem?
    fn has_tab(&self, name: &str) -> bool;
    /// Výchozí prohlížeč názvem z nabídky Start.
    fn default_browser(&self) -> Option<&'static str>;
    /// Když je vepředu okno, ve kterém Luna běží, dá dopředu to pod ním.
    fn step_aside(&self) -> Result<()>;
    fn click(&self, view: &View, index: usize) -> Result<()>;
    fn write(&self, field: Option<(&View, usize)>, text: &str) -> Result<()>;
    fn shot(&self, frame: Frame) -> Result<Shot>;
    /// Připojené monitory, první ten s oknem v popředí.
    fn monitors(&self) -> Result<Vec<Monitor>>;
    /// Zátěž procesoru a paměti, i po programech. Měří se zlomek vteřiny.
    fn load(&self) -> Result<Load>;
    /// Běží v popředí něco přes celou obrazovku?
    fn fullscreen(&self) -> bool;
    /// Nápisy na snímku.
    fn read(&self, picture: &Picture) -> Result<Vec<Label>>;
    /// Obrázek ze schránky nebo ze souboru.
    fn picture(&self, file: Option<&str>) -> Result<Picture>;
    /// Prvek okna na místě obrazovky, když tam nějaký pojmenovaný je.
    fn element_at(&self, window: isize, at: (i32, i32)) -> Option<Element>;
    fn click_at(&self, window: isize, at: (i32, i32), double: bool) -> Result<()>;
    /// Najede myší na místo v okně, ale neklikne.
    fn point(&self, window: isize, at: (i32, i32)) -> Result<()>;
    fn press_key(&self, key: PageKey) -> Result<()>;
    fn chord(&self, chord: &Chord) -> Result<()>;
    /// Bez prvku tam, kde je myš, jen když je nad oknem vepředu.
    fn right_click(&self, target: Option<(&View, usize)>) -> Result<()>;
    /// Přetáhne jeden prvek pohledu na druhý.
    fn drag(&self, view: &View, from: usize, to: usize) -> Result<()>;
    /// Ukáže čísla u prvků pohledu, dokud platí `open`.
    fn show_numbers(&self, view: &View, tags: &[Tag], open: Arc<AtomicBool>) -> Result<()>;
    /// Prvek, který stisk klávesy dostane.
    fn focused(&self) -> Result<Element>;
    /// Cesta k dokumentu podle slov v názvu.
    fn find_file(&self, name: &str) -> Result<String>;
    /// Složky, ve kterých smí Luna se soubory hýbat, a k nim složka z nastavení.
    fn user_places(&self, extra: &str) -> Vec<files::Place>;
    fn recycle(
        &self,
        places: &[files::Place],
        file: &Path,
    ) -> std::result::Result<Recycled, Trouble>;
    fn restore(&self, gone: &Recycled) -> std::result::Result<(), Trouble>;
    /// Složka nebo dokument, nikdy program.
    fn open_place(&self, target: &str) -> Result<()>;
    /// Uloží soubor do stažených a vrátí jeho cestu.
    fn save(&self, name: &str, data: &[u8]) -> Result<String>;
    /// Zavře okna aplikace a ukončí ji, může se přitom zeptat na uložení.
    fn close_app(&self, name: &str) -> Result<Closed>;
    /// Odpoví na dialog, na který zavírání narazilo.
    fn answer_dialog(&self, dialog: &Dialog, reply: &Reply) -> Result<Closed>;
    /// Ukončí aplikaci natvrdo, neuložená práce se ztratí.
    fn kill_app(&self, name: &str) -> Result<Closed>;
    fn shell(&self, command: &str) -> Result<String>;
    /// Kam by teď šel příkaz pro terminál.
    fn terminal(&self) -> terminal::Place;
    fn run_in_terminal(&self, place: terminal::Place, command: &str) -> Result<terminal::Done>;
    /// Konec textu v terminálu, bez hesel a klíčů.
    fn read_terminal(&self, most: usize) -> Result<String>;
    fn stop_terminal(&self, place: terminal::Place) -> Result<()>;
}

#[cfg(windows)]
pub use win::Windows;

#[cfg(windows)]
mod win {
    use std::ptr::{null, null_mut};

    use anyhow::bail;
    use windows::Win32::{
        Media::Audio::{
            Endpoints::IAudioEndpointVolume, IAudioSessionControl2, IAudioSessionManager2,
            IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
        },
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    };
    use windows::core::Interface;
    use windows_sys::Win32::System::{Diagnostics::Debug::MessageBeep, Shutdown::LockWorkStation};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL,
            VK_END, VK_ESCAPE, VK_F5, VK_HOME, VK_LEFT, VK_LWIN, VK_MEDIA_NEXT_TRACK,
            VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MENU, VK_RETURN, VK_SNAPSHOT, VK_TAB,
        },
        Shell::ShellExecuteW,
        WindowsAndMessaging::{MB_ICONASTERISK, SW_SHOWNORMAL},
    };

    use super::*;
    use crate::say;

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
            bail!(say!(
                "Windows to nedokázal otevřít (kód {})",
                "Windows could not open it (code {})",
                code as isize
            ));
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
                bail!(say!(
                    "Windows vypnutí odmítl ({status})",
                    "Windows refused to shut down ({status})"
                ));
            }
            Ok(())
        }

        fn claude_code(&self, folder: &std::path::Path, task: &str) -> Result<()> {
            crate::claude_code::window(folder, task)
        }

        fn programs(&self) -> Result<Vec<App>> {
            crate::apps::programs()
        }

        fn launch(&self, file: &str, args: &str) -> Result<()> {
            shell_open(file, args)
        }

        fn arrange(&self, app: Option<&str>, place: Place) -> Result<()> {
            crate::window::arrange(app, place)
        }

        fn screen(&self, what: Screen) -> Result<()> {
            match what {
                Screen::Desktop => crate::window::press(&[VK_LWIN, u16::from(b'D')]),
                // Snímek ukládá samo Windows do Obrázky\Snímky obrazovky.
                Screen::Screenshot => crate::window::press(&[VK_LWIN, VK_SNAPSHOT]),
                Screen::Lock => {
                    // SAFETY: funkce nemá parametry.
                    if unsafe { LockWorkStation() } == 0 {
                        bail!(say!(
                            "Windows počítač nezamkl",
                            "Windows did not lock the computer"
                        ));
                    }
                }
            }
            Ok(())
        }

        fn app_volume(&self, app: &str, change: Volume) -> Result<Option<u8>> {
            // Počítá se s hlasitostí, jakou nastavil uživatel.
            crate::duck::lift();
            let ids = crate::closing::process_ids(app);
            let mut result = None;
            // SAFETY: běžná COM volání, ukazatele spravuje knihovna windows.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let manager: IAudioSessionManager2 = devices
                    .GetDefaultAudioEndpoint(eRender, eConsole)?
                    .Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
                for i in 0..sessions.GetCount()? {
                    let session = sessions.GetSession(i)?;
                    let owner: IAudioSessionControl2 = session.cast()?;
                    if !ids.contains(&owner.GetProcessId().unwrap_or(0)) {
                        continue;
                    }
                    let volume: ISimpleAudioVolume = session.cast()?;
                    let level = volume.GetMasterVolume()?;
                    let target = match change {
                        Volume::Up => level + 0.2,
                        Volume::Down => level - 0.2,
                        Volume::Set(percent) => f32::from(percent) / 100.0,
                        Volume::Mute | Volume::Unmute => {
                            volume.SetMute(change == Volume::Mute, std::ptr::null())?;
                            level
                        }
                    };
                    let target = target.clamp(0.0, 1.0);
                    volume.SetMasterVolume(target, std::ptr::null())?;
                    result = Some((target * 100.0).round() as u8);
                }
            }
            Ok(result)
        }

        fn mute(&self, app: &str, on: bool) -> Result<Option<bool>> {
            let ids = crate::closing::process_ids(app);
            let mut was = None;
            if ids.is_empty() {
                return Ok(was);
            }
            // SAFETY: běžná COM volání, ukazatele spravuje knihovna windows.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let manager: IAudioSessionManager2 = devices
                    .GetDefaultAudioEndpoint(eRender, eConsole)?
                    .Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
                for i in 0..sessions.GetCount()? {
                    let session = sessions.GetSession(i)?;
                    let owner: IAudioSessionControl2 = session.cast()?;
                    if ids.contains(&owner.GetProcessId().unwrap_or(0)) {
                        let volume: ISimpleAudioVolume = session.cast()?;
                        let muted = volume.GetMute()?.as_bool();
                        was = Some(was.unwrap_or(true) && muted);
                        volume.SetMute(on, std::ptr::null())?;
                    }
                }
            }
            Ok(was)
        }

        fn sound(&self, app: Option<&str>) -> Result<Option<(u8, bool)>> {
            if app.is_some() {
                crate::duck::lift();
            }
            let ids = app.map(crate::closing::process_ids);
            let percent = |level: f32| (level * 100.0).round() as u8;
            // SAFETY: běžná COM volání, ukazatele spravuje knihovna windows.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let speakers = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let Some(ids) = ids else {
                    let all: IAudioEndpointVolume = speakers.Activate(CLSCTX_ALL, None)?;
                    let level = all.GetMasterVolumeLevelScalar()?;
                    return Ok(Some((percent(level), all.GetMute()?.as_bool())));
                };
                let manager: IAudioSessionManager2 = speakers.Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
                for i in 0..sessions.GetCount()? {
                    let session = sessions.GetSession(i)?;
                    let owner: IAudioSessionControl2 = session.cast()?;
                    if ids.contains(&owner.GetProcessId().unwrap_or(0)) {
                        let volume: ISimpleAudioVolume = session.cast()?;
                        let level = volume.GetMasterVolume()?;
                        return Ok(Some((percent(level), volume.GetMute()?.as_bool())));
                    }
                }
            }
            Ok(None)
        }

        fn outputs(&self) -> Result<Vec<Output>> {
            crate::windows_settings::outputs()
        }

        fn output(&self) -> Result<String> {
            crate::windows_settings::output()
        }

        fn set_output(&self, id: &str) -> Result<()> {
            crate::windows_settings::set_output(id)
        }

        fn brightness(&self) -> Result<Vec<Level>> {
            crate::windows_settings::brightness()
        }

        fn set_brightness(&self, levels: &[Level]) -> Result<()> {
            crate::windows_settings::set_brightness(levels)
        }

        fn bluetooth(&self) -> Result<Option<bool>> {
            crate::windows_settings::bluetooth()
        }

        fn set_bluetooth(&self, on: bool) -> Result<()> {
            crate::windows_settings::set_bluetooth(on)
        }

        fn open_sound_settings(&self) -> Result<()> {
            shell_open("ms-settings:sound", "")
        }

        fn spot(&self, app: Option<&str>) -> Option<Spot> {
            crate::window::spot(app)
        }

        fn put_back(&self, spot: &Spot) -> Result<()> {
            crate::window::put_back(spot)
        }

        fn copied(&self, selection: bool) -> Result<String> {
            if selection {
                // V příkazové řádce by Ctrl+C přerušilo běžící program.
                crate::screen::check_app(&self.front_app()?, false)?;
                crate::clipboard::copy_selection()?;
            }
            crate::clipboard::read()
        }

        fn copy(&self, text: &str) -> Result<()> {
            crate::clipboard::write(text)
        }

        fn copy_picture(&self, png: &[u8]) -> Result<()> {
            crate::clipboard::write_picture(png)
        }

        fn front_title(&self) -> Result<String> {
            let mut text = [0u16; 512];
            let mut pid = 0;
            // SAFETY: vyrovnávací paměť má ohlášenou velikost, zaniklé okno vrátí nulu.
            let length = unsafe {
                let window = GetForegroundWindow();
                GetWindowThreadProcessId(window, &mut pid);
                // Název vlastního okna Windows berou zprávou oknu, to by mohlo čekat.
                if pid == std::process::id() {
                    return Ok(String::new());
                }
                GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32)
            };
            Ok(String::from_utf16_lossy(&text[..length.max(0) as usize]))
        }

        fn selected(&self, all: bool) -> Result<Option<Selected>> {
            crate::screen::check_app(&self.front_app()?, false)?;
            crate::uia::selected(all)
        }

        fn replace(&self, was: &Selected, text: &str) -> Result<()> {
            crate::screen::check_app(&self.front_app()?, false)?;
            crate::uia::replace(was, text)
        }

        fn dictate(&self, text: &str, erase: usize, last: Option<isize>) -> Result<isize> {
            crate::uia::dictate(text, erase, last)
        }

        fn front_window(&self) -> Result<(isize, String)> {
            crate::uia::front()
        }

        fn text_in(&self, window: isize) -> Result<Option<String>> {
            crate::uia::text_in(window)
        }

        fn terminals(&self) -> Vec<(isize, String)> {
            terminal::all()
        }

        fn downloads(&self) -> Result<Vec<Download>> {
            crate::places::downloads()
        }

        fn weather(&self, city: &str, tomorrow: bool) -> Result<Weather> {
            // Akce běží na vlákně vedle hlavní smyčky, takže smí počkat.
            tokio::runtime::Handle::try_current()?.block_on(crate::day::weather(city, tomorrow))
        }

        fn front_app(&self) -> Result<String> {
            Ok(crate::uia::front()?.1)
        }

        fn locked(&self) -> bool {
            let front = crate::input::foreground_process();
            front.is_none_or(|app| app == "lockapp.exe")
        }

        fn browser(&self, page: Option<&str>) -> Result<bool> {
            crate::uia::browser(page)
        }

        fn tab(&self, step: &Tabs) -> Result<String> {
            crate::uia::tab(step)
        }

        fn has_tab(&self, name: &str) -> bool {
            crate::uia::has_tab(name)
        }

        fn default_browser(&self) -> Option<&'static str> {
            crate::autostart::default_browser()
        }

        fn step_aside(&self) -> Result<()> {
            terminal::step_aside()
        }

        fn view(&self, settle: bool) -> Result<View> {
            if settle {
                crate::uia::settled()
            } else {
                crate::uia::view()
            }
        }

        fn click(&self, view: &View, index: usize) -> Result<()> {
            crate::uia::click(view, index)
        }

        fn write(&self, field: Option<(&View, usize)>, text: &str) -> Result<()> {
            crate::uia::write(field, text)
        }

        fn shot(&self, frame: Frame) -> Result<Shot> {
            crate::sight::shot(frame)
        }
        fn monitors(&self) -> Result<Vec<Monitor>> {
            crate::sight::monitors()
        }

        fn load(&self) -> Result<Load> {
            crate::pc::load()
        }

        fn fullscreen(&self) -> bool {
            crate::input::is_fullscreen()
        }

        fn read(&self, picture: &Picture) -> Result<Vec<Label>> {
            Ok(crate::labels::split(&crate::labels::read(picture)?))
        }

        fn picture(&self, file: Option<&str>) -> Result<Picture> {
            match file {
                None => crate::sight::clipboard(),
                Some(path) => crate::sight::decode(&std::fs::read(path)?),
            }
        }

        fn element_at(&self, window: isize, at: (i32, i32)) -> Option<Element> {
            crate::uia::element_at(window, at).ok()
        }

        fn click_at(&self, window: isize, at: (i32, i32), double: bool) -> Result<()> {
            crate::uia::click_at(window, at, double)
        }

        fn point(&self, window: isize, at: (i32, i32)) -> Result<()> {
            crate::uia::point(window, at)
        }

        fn focused(&self) -> Result<Element> {
            crate::uia::focused()
        }

        fn press_key(&self, key: PageKey) -> Result<()> {
            let keys: &[u16] = match key {
                PageKey::Down => return crate::uia::scroll(-6),
                PageKey::Up => return crate::uia::scroll(6),
                PageKey::Top => &[VK_CONTROL, VK_HOME],
                PageKey::Bottom => &[VK_CONTROL, VK_END],
                PageKey::Enter => &[VK_RETURN],
                PageKey::Escape => &[VK_ESCAPE],
                PageKey::Tab => &[VK_TAB],
                PageKey::Back => &[VK_MENU, VK_LEFT],
                PageKey::Reload => &[VK_F5],
            };
            crate::uia::front()?;
            crate::uia::not_own()?;
            crate::window::press(keys);
            Ok(())
        }

        fn chord(&self, chord: &Chord) -> Result<()> {
            crate::uia::chord(chord)
        }

        fn right_click(&self, target: Option<(&View, usize)>) -> Result<()> {
            crate::uia::right_click(target)
        }

        fn drag(&self, view: &View, from: usize, to: usize) -> Result<()> {
            crate::uia::drag(view, from, to)
        }

        fn show_numbers(&self, view: &View, tags: &[Tag], open: Arc<AtomicBool>) -> Result<()> {
            crate::hud::show_numbers(view.window, tags.to_vec(), open);
            Ok(())
        }

        fn find_file(&self, name: &str) -> Result<String> {
            crate::places::find_file(name)
        }

        fn user_places(&self, extra: &str) -> Vec<files::Place> {
            files::user_places(extra)
        }

        fn recycle(
            &self,
            places: &[files::Place],
            file: &Path,
        ) -> std::result::Result<Recycled, Trouble> {
            files::recycle(places, file)
        }

        fn restore(&self, gone: &Recycled) -> std::result::Result<(), Trouble> {
            files::restore(gone)
        }

        fn save(&self, name: &str, data: &[u8]) -> Result<String> {
            let folder = crate::places::downloads_folder()?;
            let path = crate::places::save(&folder, name, data)?;
            Ok(path.to_string_lossy().into())
        }

        fn open_place(&self, target: &str) -> Result<()> {
            let safe = target.starts_with("shell:") || crate::places::is_safe_file(target);
            if !safe {
                bail!(say!(
                    "tohle není složka ani dokument",
                    "this is not a folder or a document"
                ));
            }
            shell_open(target, "")
        }

        fn is_running(&self, name: &str) -> bool {
            crate::closing::is_running(name)
        }

        fn open_apps(&self) -> Vec<String> {
            crate::closing::open_programs()
        }

        fn close_app(&self, name: &str) -> Result<Closed> {
            crate::closing::close(name)
        }

        fn answer_dialog(&self, dialog: &Dialog, reply: &Reply) -> Result<Closed> {
            crate::closing::answer(dialog, reply)
        }

        fn kill_app(&self, name: &str) -> Result<Closed> {
            crate::closing::kill(name)
        }

        fn shell(&self, command: &str) -> Result<String> {
            crate::shell::run(command)
        }

        fn terminal(&self) -> terminal::Place {
            terminal::place()
        }

        fn run_in_terminal(&self, place: terminal::Place, command: &str) -> Result<terminal::Done> {
            terminal::run(place, command)
        }

        fn read_terminal(&self, most: usize) -> Result<String> {
            terminal::read(most)
        }

        fn stop_terminal(&self, place: terminal::Place) -> Result<()> {
            terminal::stop(place)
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
                bail!(say!("Windows klávesu odmítl", "Windows refused the key"));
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
