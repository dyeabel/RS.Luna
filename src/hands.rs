//! Kdo má v ruce myš a klávesnici. Když na ně uživatel sáhne, zatímco Luna pracuje v okně,
//! přestane na cokoli klikat a psát.
//!
//! Windows u každého pohybu řeknou, ze kterého zařízení přišel. Co poslal program, tedy i Luna
//! sama, žádné zařízení nemá. Poslouchá se jen po dobu práce v okně, nic se nezapisuje a vstup
//! se nikomu nebere.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};

/// Co Luna řekne, když jí uživatel vezme myš.
pub const YOURS: &str = "Ovládání je vaše, dál už na nic nesahám.";
/// Po začátku práce a po svolení může ruka z myši teprve odcházet.
const LEAVING: Duration = Duration::from_millis(700);
/// Kolik se myš musí za [`WINDOW`] posunout. Drcnutí do stolu je méně.
const ENOUGH: i32 = 40;
const WINDOW: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Touch {
    Move(i32),
    /// Klávesa, tlačítko nebo kolečko.
    Press,
}

#[derive(Default)]
struct State {
    /// Od kdy se dotyk počítá. `None`: Luna zrovna nic neovládá nebo čeká na svolení.
    since: Option<Instant>,
    moved: Option<(Instant, i32)>,
    taken: bool,
}

impl State {
    fn see(&mut self, touch: Touch, now: Instant) {
        let Some(since) = self.since else {
            return;
        };
        let by = match touch {
            Touch::Press => ENOUGH,
            Touch::Move(_) if now.duration_since(since) < LEAVING => return,
            Touch::Move(by) => by,
        };
        let moved = self
            .moved
            .filter(|(start, _)| now.duration_since(*start) <= WINDOW);
        let (start, sum) = moved.unwrap_or((now, 0));
        self.moved = Some((start, sum.saturating_add(by)));
        self.taken |= sum.saturating_add(by) >= ENOUGH;
    }
}

type Shared = Arc<Mutex<State>>;

/// Hlídání po dobu jedné práce v okně. Se zahozením skončí.
pub struct Hands {
    state: Shared,
    #[cfg(windows)]
    _listener: Option<os::Listener>,
}

impl Hands {
    /// `on`: má se vůbec hlídat?
    pub fn watch(on: bool) -> Self {
        let state = Shared::default();
        #[cfg(windows)]
        let listener = (on && !cfg!(test))
            .then(|| os::Listener::start(Arc::clone(&state)))
            .and_then(|started| {
                started
                    .inspect_err(|e| crate::problem!("sáhnutí na myš nepoznám: {e:#}"))
                    .ok()
            });
        #[cfg(not(windows))]
        let _ = on;
        Self {
            state,
            #[cfg(windows)]
            _listener: listener,
        }
    }

    /// Luna jde něco udělat, odteď se dotyk počítá.
    pub fn arm(&self) {
        self.state
            .lock()
            .unwrap()
            .since
            .get_or_insert_with(Instant::now);
    }

    /// Luna čeká na svolení a uživatel si může dělat, co chce.
    pub fn rest(&self) {
        let mut state = self.state.lock().unwrap();
        (state.since, state.moved) = (None, None);
    }

    pub fn taken(&self) -> bool {
        self.state.lock().unwrap().taken
    }

    /// Provede práci tak, že se po dotyku zastaví i uprostřed.
    pub fn hold<T>(&self) -> impl FnOnce(Box<dyn FnOnce() -> Result<T>>) -> Result<T> + use<T> {
        let state = Arc::clone(&self.state);
        move |work| {
            HELD.set(Some(state));
            let done = may_touch().and_then(|()| work());
            HELD.set(None);
            done
        }
    }

    #[cfg(test)]
    pub fn take(&self) {
        self.state.lock().unwrap().taken = true;
    }
}

thread_local! {
    static HELD: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

/// Smí se dál klikat a psát? Mimo [`Hands::hold`] vždycky.
pub fn may_touch() -> Result<()> {
    let taken = HELD.with_borrow(|h| h.as_ref().is_some_and(|s| s.lock().unwrap().taken));
    ensure!(!taken, "uživatel si vzal myš nebo klávesnici");
    Ok(())
}

/// Prvek, po jehož stisku ve zkoušce uživatel sáhne na myš.
#[cfg(test)]
pub const TOUCHED: &str = "Sáhnutí na myš";

#[cfg(test)]
pub fn touch() {
    HELD.with_borrow(|h| h.as_ref().unwrap().lock().unwrap().taken = true);
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::{mem::size_of, sync::mpsc, thread::JoinHandle};

    use anyhow::{Context, bail};
    use windows_sys::{
        Win32::{
            System::Threading::GetCurrentThreadId,
            UI::{
                Input::{
                    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
                    RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
                    RegisterRawInputDevices,
                },
                WindowsAndMessaging::{
                    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE,
                    MSG, PostThreadMessageW, WM_INPUT, WM_QUIT,
                },
            },
        },
        w,
    };

    /// Stisk tlačítka nebo kolečko. Puštění se nepočítá.
    const PRESSED: u16 = 0x1 | 0x4 | 0x10 | 0x40 | 0x100 | 0x400 | 0x800;
    /// Hlasitost a přehrávání nejsou zásah do práce.
    const MEDIA: std::ops::RangeInclusive<u16> = 0xAD..=0xB3;

    /// Kolik vstupu od programů dorazilo, aby zkouška poznala, že se vůbec poslouchá.
    #[cfg(test)]
    pub static FROM_PROGRAMS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    /// Vlákno s neviditelným oknem, kterému Windows hlásí pohyby.
    pub struct Listener {
        thread: u32,
        handle: Option<JoinHandle<()>>,
    }

    impl Listener {
        pub fn start(state: Shared) -> Result<Self> {
            let (ready, started) = mpsc::channel();
            let handle = std::thread::spawn(move || listen(&state, &ready));
            let thread = started.recv().context("vlákno skončilo")??;
            Ok(Self {
                thread,
                handle: Some(handle),
            })
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // SAFETY: jen pošle zprávu vláknu, které už okno a frontu zpráv má.
            unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn register(flags: u32, window: windows_sys::Win32::Foundation::HWND) -> bool {
        // Myš a klávesnice podle tabulek USB.
        let devices = [2, 6].map(|usage| RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: usage,
            dwFlags: flags,
            hwndTarget: window,
        });
        // SAFETY: pole je platné po dobu volání a velikost prvku odpovídá.
        unsafe {
            RegisterRawInputDevices(
                devices.as_ptr(),
                devices.len() as u32,
                size_of::<RAWINPUTDEVICE>() as u32,
            ) != 0
        }
    }

    fn listen(state: &Shared, ready: &mpsc::Sender<Result<u32>>) {
        // SAFETY: okno patří tomuhle vláknu a na konci se zruší, struktury mají správné velikosti.
        unsafe {
            let window = CreateWindowExW(
                0,
                w!("STATIC"),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if window.is_null() || !register(RIDEV_INPUTSINK, window) {
                let _ = ready.send(Err(std::io::Error::last_os_error().into()));
                return;
            }
            let _ = ready.send(Ok(GetCurrentThreadId()));
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                if message.message == WM_INPUT
                    && let Ok(Some(touch)) = read(message.lParam as HRAWINPUT)
                {
                    state.lock().unwrap().see(touch, Instant::now());
                }
                DispatchMessageW(&message);
            }
            register(RIDEV_REMOVE, std::ptr::null_mut());
            DestroyWindow(window);
        }
    }

    /// Dotyk skutečného zařízení. Vstup od programů žádné zařízení nemá.
    fn read(input: HRAWINPUT) -> Result<Option<Touch>> {
        // SAFETY: velikost se předává a čte se jen ta část, kterou určuje druh vstupu.
        unsafe {
            let mut raw: RAWINPUT = std::mem::zeroed();
            let mut size = size_of::<RAWINPUT>() as u32;
            let read = GetRawInputData(
                input,
                RID_INPUT,
                (&raw mut raw).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if read == u32::MAX || read == 0 {
                bail!("vstup nejde přečíst");
            }
            if raw.header.hDevice.is_null() {
                #[cfg(test)]
                FROM_PROGRAMS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return Ok(None);
            }
            Ok(match raw.header.dwType {
                RIM_TYPEMOUSE => {
                    let mouse = raw.data.mouse;
                    if mouse.Anonymous.Anonymous.usButtonFlags & PRESSED != 0 {
                        Some(Touch::Press)
                    } else if mouse.usFlags & 1 != 0 {
                        // Tablet hlásí místo, ne posun.
                        Some(Touch::Move(4))
                    } else {
                        let by = mouse.lLastX.saturating_abs();
                        let by = by.saturating_add(mouse.lLastY.saturating_abs());
                        (by > 0).then_some(Touch::Move(by))
                    }
                }
                RIM_TYPEKEYBOARD => {
                    let key = raw.data.keyboard;
                    let pressed = key.Flags & 1 == 0 && key.VKey != 0xFF;
                    (pressed && !MEDIA.contains(&key.VKey)).then_some(Touch::Press)
                }
                _ => None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_on_the_mouse_is_told_from_a_bump() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let taken = |touches: &[(u64, Touch)]| {
            let mut state = State {
                since: Some(start),
                ..State::default()
            };
            touches.iter().for_each(|(ms, t)| state.see(*t, at(*ms)));
            state.taken
        };
        // Ruka po povelu z myši teprve odchází, klávesa platí hned.
        assert!(!taken(&[(100, Touch::Move(500))]));
        assert!(taken(&[(100, Touch::Press)]));
        assert!(taken(&[(1000, Touch::Move(25)), (1100, Touch::Move(25))]));
        // Drcnutí do stolu a chvění čidla.
        assert!(!taken(&[(1000, Touch::Move(12))]));
        let shaking: Vec<_> = (0..100).map(|i| (1000 + i * 50, Touch::Move(2))).collect();
        assert!(!taken(&shaking));
    }

    #[test]
    fn touch_counts_only_during_work() {
        let hands = Hands::watch(true);
        let press = || {
            let mut state = hands.state.lock().unwrap();
            state.see(Touch::Press, Instant::now());
        };
        press();
        hands.arm();
        hands.rest();
        press();
        assert!(!hands.taken());
        assert_eq!(hands.hold()(Box::new(|| Ok(1))).unwrap(), 1);
        hands.arm();
        press();
        assert!(hands.taken());
        assert!(hands.hold::<()>()(Box::new(|| panic!("nemá se spustit"))).is_err());
        // Jednotlivé povely mimo hlídanou práci fungují dál.
        assert!(may_touch().is_ok());
    }

    /// Opravdové Windows: pohyb od programu se nepočítá. Myš se pohne o bod tam a zpátky.
    #[cfg(windows)]
    #[test]
    #[ignore = "hýbe myší"]
    fn own_movement_is_not_a_hand() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
        };
        let state = Shared::default();
        let listener = os::Listener::start(Arc::clone(&state)).unwrap();
        state.lock().unwrap().since = Some(Instant::now() - LEAVING);
        for i in 0..100 {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: if i % 2 == 0 { 1 } else { -1 },
                        dy: 0,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_MOVE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            // SAFETY: předává se jeden platný INPUT a jeho skutečná velikost.
            unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
        }
        std::thread::sleep(Duration::from_millis(300));
        let own = os::FROM_PROGRAMS.load(std::sync::atomic::Ordering::Relaxed);
        println!("od programu: {own}, {:?}", state.lock().unwrap().moved);
        assert!(own > 0, "nic nedorazilo");
        // S LUNA_TEST_MYS se počká na skutečnou ruku.
        if std::env::var_os("LUNA_TEST_MYS").is_some() {
            for _ in 0..600 {
                if state.lock().unwrap().taken {
                    println!("ruka poznána");
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("nikdo na myš nesáhl");
        }
        assert!(!state.lock().unwrap().taken);
        drop(listener);
    }
}
