//! Kdo má v ruce myš a klávesnici. Když na ně uživatel sáhne, zatímco Luna pracuje v okně,
//! přestane na cokoli klikat a psát.
//!
//! Windows u každého pohybu řeknou, ze kterého zařízení přišel. Co poslal program, tedy i Luna
//! sama, žádné zařízení nemá. Poslouchá se jen po dobu práce v okně, nic se nezapisuje a vstup
//! se nikomu nebere.

use crate::{reply::Text, say};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};

/// Co Luna řekne, když jí uživatel vezme myš.
pub const YOURS: Text = Text(
    "Ovládání je vaše, dál už na nic nesahám.",
    "The controls are yours, I won’t touch anything else.",
);
/// Po začátku práce a po svolení může ruka z myši teprve odcházet.
const LEAVING: Duration = Duration::from_millis(700);
/// Kolik se myš musí za [`WINDOW`] posunout. Drcnutí do stolu je méně.
const ENOUGH: i32 = 40;
const WINDOW: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Touch {
    Move(i32),
    /// Tlačítko myši.
    Press,
    Wheel,
    Key {
        virtual_key: u16,
        /// Číslo klávesy jako u [`Typing::watch`].
        scan: u16,
    },
}

#[derive(Default)]
struct State {
    /// Od kdy se dotyk počítá. `None`: Luna zrovna nic neovládá nebo čeká na svolení.
    since: Option<Instant>,
    moved: Option<(Instant, i32)>,
    taken: bool,
    /// Hlídá se jen zásah do textu. Hodnota je klávesa na mluvení, která jím není.
    typing: Option<u16>,
}

impl Touch {
    /// Mohl tím uživatel změnit text nebo posunout kurzor?
    fn is_edit(self, ignored: u16) -> bool {
        match self {
            Self::Move(_) | Self::Wheel => false,
            Self::Press => true,
            // Samotný Shift, Ctrl, Alt a klávesa Windows nic nenapíšou.
            Self::Key { virtual_key, scan } => {
                scan != ignored && !matches!(virtual_key, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
            }
        }
    }
}

impl State {
    fn see(&mut self, touch: Touch, now: Instant) {
        if let Some(ignored) = self.typing {
            self.taken |= touch.is_edit(ignored);
            return;
        }
        let Some(since) = self.since else {
            return;
        };
        let by = match touch {
            Touch::Press | Touch::Wheel | Touch::Key { .. } => ENOUGH,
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
            .then(|| os::Listener::start(Arc::clone(&state), true))
            .flatten();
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

    /// Nechá ruku z myši nejdřív odejít. Potom se počítá každý pohyb, i ten hned na začátku.
    pub fn arm_after_leaving(&self) {
        self.arm();
        std::thread::sleep(LEAVING);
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
        move |work| held(state, work)
    }

    /// Totéž hned a na tomhle vlákně.
    pub fn during<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        held(Arc::clone(&self.state), work)
    }

    #[cfg(test)]
    pub fn take(&self) {
        self.state.lock().unwrap().taken = true;
    }

    /// Stisk tlačítka myši; na rozdíl od [`Hands::take`] se počítá, jen když se dotyk hlídá.
    #[cfg(test)]
    pub fn press(&self) {
        self.state.lock().unwrap().see(Touch::Press, Instant::now());
    }
}

/// Hlídá, jestli uživatel mezi dvěma nadiktovanými větami sám nesáhl do textu.
pub struct Typing {
    state: Shared,
    #[cfg(windows)]
    listener: Option<os::Listener>,
}

impl Typing {
    /// `ignored` je klávesa na mluvení: scan kód, u rozšířené klávesy s 0xE000.
    pub fn watch(ignored: u16) -> Self {
        let state = Arc::new(Mutex::new(State {
            typing: Some(ignored),
            ..State::default()
        }));
        Self {
            #[cfg(windows)]
            listener: (!cfg!(test))
                .then(|| os::Listener::start(Arc::clone(&state), false))
                .flatten(),
            state,
        }
    }

    /// Bez vlastního posluchače se to poznat nedá, a tak platí, že ano.
    pub fn touched(&self) -> bool {
        #[cfg(windows)]
        if !cfg!(test) && !self.listener.as_ref().is_some_and(os::Listener::is_last) {
            return true;
        }
        self.state.lock().unwrap().taken
    }

    #[cfg(test)]
    pub fn touch(&self) {
        self.state.lock().unwrap().taken = true;
    }
}

/// Windows mají na celý program jediného posluchače, nový nahradí předchozího.
#[cfg(any(windows, test))]
#[derive(Default)]
struct Listeners {
    last: u64,
    /// Kolik žije posluchačů, kteří hlídají práci v okně.
    hands: usize,
}

#[cfg(any(windows, test))]
impl Listeners {
    /// Číslo nového posluchače. Hlídání psaní ustoupí hlídání práce v okně, to je důležitější.
    fn start(&mut self, hands: bool) -> Option<u64> {
        if hands {
            self.hands += 1;
        } else if self.hands > 0 {
            return None;
        }
        self.last += 1;
        Some(self.last)
    }

    fn is_last(&self, id: u64) -> bool {
        self.last == id
    }

    /// Má se poslech ve Windows zrušit? Jen když ho mezitím nepřevzal někdo jiný.
    fn end(&mut self, id: u64, hands: bool) -> bool {
        if hands {
            self.hands -= 1;
        }
        self.is_last(id)
    }
}

thread_local! {
    static HELD: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

fn held<T>(state: Shared, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let before = HELD.replace(Some(state));
    let done = may_touch().and_then(|()| work());
    HELD.set(before);
    done
}

/// Smí se dál klikat a psát? Mimo [`Hands::hold`] a [`Hands::during`] vždycky.
pub fn may_touch() -> Result<()> {
    let taken = HELD.with_borrow(|h| h.as_ref().is_some_and(|s| s.lock().unwrap().taken));
    ensure!(
        !taken,
        say!(
            "uživatel si vzal myš nebo klávesnici",
            "you took over the mouse or keyboard"
        )
    );
    Ok(())
}

/// Prvek, po jehož stisku ve zkoušce uživatel sáhne na myš.
#[cfg(test)]
pub const TOUCHED: &str = "Sáhnutí na myš";

#[cfg(test)]
pub fn touch() {
    HELD.with_borrow(|h| h.as_ref().unwrap().lock().unwrap().taken = true);
}

/// Uživatel myší jen pohne, bez stisku.
#[cfg(test)]
pub fn slide() {
    let see = |s: &Shared| s.lock().unwrap().see(Touch::Move(ENOUGH), Instant::now());
    HELD.with_borrow(|h| see(h.as_ref().unwrap()));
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

    /// Pod tímhle zámkem se posluchači ve Windows přihlašují i odhlašují.
    static LISTENERS: Mutex<Listeners> = Mutex::new(Listeners { last: 0, hands: 0 });

    /// Stisk tlačítka. Puštění se nepočítá.
    const PRESSED: u16 = 0x1 | 0x4 | 0x10 | 0x40 | 0x100;
    const WHEEL: u16 = 0x400 | 0x800;
    /// Hlasitost a přehrávání nejsou zásah do práce.
    const MEDIA: std::ops::RangeInclusive<u16> = 0xAD..=0xB3;

    /// Kolik vstupu od programů dorazilo, aby zkouška poznala, že se vůbec poslouchá.
    #[cfg(test)]
    pub static FROM_PROGRAMS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    /// Vlákno s neviditelným oknem, kterému Windows hlásí pohyby.
    pub struct Listener {
        thread: u32,
        id: u64,
        handle: Option<JoinHandle<()>>,
    }

    impl Listener {
        /// `hands`: hlídá se práce v okně, ne psaní. `None`, když se poslouchat nedá.
        pub fn start(state: Shared, hands: bool) -> Option<Self> {
            let (ready, started) = mpsc::channel();
            // bez odpovědi: jen poslouchá myš a klávesnici
            let handle = std::thread::spawn(move || listen(&state, hands, &ready));
            let started = started.recv().context("vlákno skončilo").flatten(); // jen česky: do logu
            let started = started.inspect_err(|e| {
                crate::problem!(
                    "sáhnutí na myš nepoznám: {e:#}";
                    "I cannot tell when the mouse is touched: {e:#}"
                )
            });
            let (thread, id) = started.ok().flatten()?;
            Some(Self {
                thread,
                id,
                handle: Some(handle),
            })
        }

        /// Hlásí Windows vstup pořád tomuhle posluchači?
        pub fn is_last(&self) -> bool {
            LISTENERS.lock().unwrap().is_last(self.id)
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

    /// Ohlásí číslo vlákna a posluchače, nebo `None`, když musí ustoupit jinému.
    fn listen(state: &Shared, hands: bool, ready: &mpsc::Sender<Result<Option<(u32, u64)>>>) {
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
            if window.is_null() {
                let _ = ready.send(Err(std::io::Error::last_os_error().into()));
                return;
            }
            let mut listeners = LISTENERS.lock().unwrap();
            let id = listeners.start(hands);
            let refused = id.filter(|_| !register(RIDEV_INPUTSINK, window));
            if let Some(refused) = refused {
                let _ = ready.send(Err(std::io::Error::last_os_error().into()));
                listeners.end(refused, hands);
            }
            drop(listeners);
            let Some(id) = id.filter(|_| refused.is_none()) else {
                let _ = ready.send(Ok(None));
                DestroyWindow(window);
                return;
            };
            let _ = ready.send(Ok(Some((GetCurrentThreadId(), id))));
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                if message.message == WM_INPUT
                    && let Ok(Some(touch)) = read(message.lParam as HRAWINPUT)
                {
                    state.lock().unwrap().see(touch, Instant::now());
                }
                DispatchMessageW(&message);
            }
            let mut listeners = LISTENERS.lock().unwrap();
            if listeners.end(id, hands) {
                register(RIDEV_REMOVE, std::ptr::null_mut());
            }
            drop(listeners);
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
                bail!("vstup nejde přečíst"); // jen česky: do logu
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
                    } else if mouse.Anonymous.Anonymous.usButtonFlags & WHEEL != 0 {
                        Some(Touch::Wheel)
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
                    let extended = if key.Flags & 2 != 0 { 0xE000 } else { 0 };
                    (pressed && !MEDIA.contains(&key.VKey)).then_some(Touch::Key {
                        virtual_key: key.VKey,
                        scan: key.MakeCode | extended,
                    })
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

    #[test]
    fn talk_key_is_not_an_edit() {
        const TALK: u16 = 0xE01D;
        let touched = |touch: Touch| {
            let typing = Typing::watch(TALK);
            typing.state.lock().unwrap().see(touch, Instant::now());
            typing.touched()
        };
        let key = |virtual_key, scan| Touch::Key { virtual_key, scan };
        // Ctrl, Shift, Alt a obě klávesy Windows samy text nemění.
        for (virtual_key, scan) in [
            (0x11, 0x1D),
            (0x10, 0x2A),
            (0x12, 0x38),
            (0x5B, 0xE05B),
            (0x5C, 0xE05C),
        ] {
            assert!(!touched(key(virtual_key, scan)), "{virtual_key:x}");
        }
        assert!(!touched(key(0x11, TALK)));
        assert!(!touched(Touch::Wheel));
        assert!(!touched(Touch::Move(500)));
        assert!(touched(key(0x41, 0x1E)));
        assert!(touched(key(0x08, 0x0E)));
        assert!(touched(Touch::Press));
        // Na mluvení může být i obyčejná klávesa. Šipka se stejným číslem je jiná.
        let typing = Typing::watch(0x4B);
        let see = |touch| typing.state.lock().unwrap().see(touch, Instant::now());
        see(key(0x64, 0x4B));
        assert!(!typing.touched());
        see(key(0x25, 0xE04B));
        assert!(typing.touched());
    }

    #[test]
    fn typing_never_silences_the_hands() {
        let mut all = Listeners::default();
        assert_eq!(all.start(true), Some(1));
        assert_eq!(all.start(false), None);
        assert!(all.end(1, true));
        assert_eq!(all.start(false), Some(2));
        assert_eq!(all.start(true), Some(3));
        assert!(!all.is_last(2));
        assert!(!all.end(2, false));
        assert!(all.end(3, true));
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
        let listener = os::Listener::start(Arc::clone(&state), true).unwrap();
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
