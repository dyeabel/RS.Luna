//! Čtení a ovládání oken přes UI Automation, viz [`crate::screen`].

use std::{thread::sleep, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        },
        System::Variant::VARIANT,
        UI::Accessibility::{
            CUIAutomation8, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationCondition,
            IUIAutomationElement, IUIAutomationElementArray, IUIAutomationInvokePattern,
            IUIAutomationScrollItemPattern, IUIAutomationSelectionItemPattern,
            IUIAutomationTextPattern, IUIAutomationTextRange, IUIAutomationValuePattern,
            TreeScope_Children, TreeScope_Subtree, UIA_BoundingRectanglePropertyId,
            UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
            UIA_ExpandCollapseExpandCollapseStatePropertyId, UIA_HasKeyboardFocusPropertyId,
            UIA_HeadingLevelPropertyId, UIA_InvokePatternId, UIA_IsEnabledPropertyId,
            UIA_IsInvokePatternAvailablePropertyId, UIA_IsOffscreenPropertyId,
            UIA_IsPasswordPropertyId, UIA_IsReadOnlyAttributeId,
            UIA_IsTextPatternAvailablePropertyId, UIA_NamePropertyId, UIA_PROPERTY_ID,
            UIA_ScrollItemPatternId, UIA_ScrollVerticalScrollPercentPropertyId,
            UIA_SelectionItemIsSelectedPropertyId, UIA_SelectionItemPatternId,
            UIA_TabItemControlTypeId, UIA_TextPatternId, UIA_ToggleToggleStatePropertyId,
            UIA_ValueIsReadOnlyPropertyId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
        },
    },
    core::BSTR,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND as Handle, LPARAM, POINT as Point},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
                KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
                MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT,
                SendInput, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_F1, VK_LWIN, VK_MENU,
                VK_RETURN, VK_SHIFT,
            },
            WindowsAndMessaging::{
                EnumChildWindows, GA_ROOTOWNER, GetAncestor, GetClassNameW, GetCursorPos,
                GetForegroundWindow, GetSystemMetrics, GetWindowRect, GetWindowTextW,
                GetWindowThreadProcessId, IsWindow, PostMessageW, SM_SWAPBUTTON, SetCursorPos,
                WM_CHAR, WindowFromPoint,
            },
        },
    },
    core::BOOL,
};

use crate::{
    clipboard::Selected,
    closing::Shown,
    say,
    screen::{Element, Kind, Part, View, is_browser, is_vault, names_page},
    tools::{Chord, Pressed, Tabs, Which},
};

/// Víc prvků mimo obrazovku se z obří stránky nečte. Co je vidět, se čte vždycky.
const MOST: usize = 3000;

fn kind(id: UIA_CONTROLTYPE_ID) -> Option<Kind> {
    Some(match id.0 {
        50000 | 50031 => Kind::Button,
        50005 => Kind::Link,
        50004 => Kind::Field,
        50002 | 50013 => Kind::Check,
        50003 => Kind::Choice,
        50007 | 50011 | 50024 | 50029 => Kind::Item,
        50019 => Kind::Tab,
        50015 | 50016 => Kind::Slider,
        50006 => Kind::Image,
        50020 => Kind::Text,
        _ => return None,
    })
}

fn text_of(text: BSTR) -> String {
    String::from_utf16_lossy(&text)
}

fn automation() -> Result<IUIAutomation> {
    // SAFETY: běžná COM volání, ukazatele spravuje knihovna windows.
    unsafe {
        // Bez toho by polohy na displeji se zvětšením neseděly s myší.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        Ok(CoCreateInstance(
            &CUIAutomation8,
            None,
            CLSCTX_INPROC_SERVER,
        )?)
    }
}

/// Proces, kterému okno opravdu patří, nebo nula.
pub fn pid_of(window: isize) -> u32 {
    let mut pid = 0;
    // SAFETY: neplatné okno vrátí nulu.
    unsafe { GetWindowThreadProcessId(window as _, &mut pid) };
    let hosted = crate::closing::exe_path(pid).is_some_and(|path| {
        path.file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case("applicationframehost"))
    });
    if !hosted {
        return pid;
    }
    // Rám drží Windows, aplikace z Microsoft Store (i Nastavení) je v něm jako vnitřní okno.
    let mut inner = (pid, 0u32);
    unsafe extern "system" fn look(child: Handle, inner: LPARAM) -> BOOL {
        // SAFETY: `inner` ukazuje na dvojici, která přečká celé procházení.
        let inner = unsafe { &mut *(inner as *mut (u32, u32)) };
        let mut pid = 0;
        // SAFETY: neplatné okno vrátí nulu.
        unsafe { GetWindowThreadProcessId(child, &mut pid) };
        if pid != 0 && pid != inner.0 {
            inner.1 = pid;
            return 0;
        }
        1
    }
    // SAFETY: funkce se volá jen během procházení.
    unsafe { EnumChildWindows(window as _, Some(look), &raw mut inner as LPARAM) };
    if inner.1 == 0 { pid } else { inner.1 }
}

/// Do vlastního okna Luna neklikne ani nenapíše. Odsouhlasil by si tak vlastní otázky.
pub fn not_own() -> Result<()> {
    // SAFETY: bez parametrů.
    let front = unsafe { GetForegroundWindow() } as isize;
    ensure!(
        front == 0 || pid_of(front) != std::process::id(),
        say!("vlastní okno neovládám", "I don’t control my own window")
    );
    Ok(())
}

/// Jméno programu, kterému okno patří.
pub fn app_of(window: isize) -> Result<String> {
    let pid = pid_of(window);
    ensure!(
        pid != 0,
        say!("okno už neexistuje", "the window no longer exists")
    );
    ensure!(
        pid != std::process::id(),
        say!("vlastní okno neovládám", "I don’t control my own window")
    );
    let path = crate::closing::exe_path(pid).with_context(|| {
        say!(
            "nevidím, čí je okno vepředu",
            "I can’t tell whose window is in front"
        )
    })?;
    let name = path.file_stem().unwrap_or_default();
    Ok(name.to_string_lossy().to_lowercase())
}

/// Okno, které má uživatel před sebou. Píše-li zrovna do okna Luny, myslí to pod ním,
/// a to se dá dopředu.
pub fn front() -> Result<(isize, String)> {
    // SAFETY: bez parametrů, vrátí okno nebo nulu.
    let mut window = unsafe { GetForegroundWindow() } as isize;
    ensure!(
        window != 0,
        say!("vepředu není žádné okno", "there is no window in front")
    );
    if pid_of(window) == std::process::id() {
        window = under_own().with_context(|| {
            say!(
                "vepředu je jen moje vlastní okno",
                "only my own window is in front"
            )
        })?;
        crate::window::bring(window as _)?;
        sleep(Duration::from_millis(300));
    }
    Ok((window, app_of(window)?))
}

/// Totéž okno jako [`front`], jen se s ním nehýbe. `0`, když žádné není.
pub fn front_unmoved() -> isize {
    // SAFETY: bez parametrů, vrátí okno nebo nulu.
    let window = unsafe { GetForegroundWindow() } as isize;
    if window != 0 && pid_of(window) == std::process::id() {
        return under_own().unwrap_or(0);
    }
    window
}

fn under_own() -> Option<isize> {
    let mut shown = crate::closing::on_taskbar().into_iter();
    shown.find(|w| !w.minimized).map(|w| w.window)
}

type Raw = (Element, IUIAutomationElement);

/// Co se o každém prvku načte najednou.
fn request(uia: &IUIAutomation) -> Result<IUIAutomationCacheRequest> {
    // SAFETY: běžná COM volání.
    unsafe {
        let request = uia.CreateCacheRequest()?;
        for property in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_ValueValuePropertyId,
            UIA_ToggleToggleStatePropertyId,
            UIA_SelectionItemIsSelectedPropertyId,
            UIA_ExpandCollapseExpandCollapseStatePropertyId,
            UIA_HasKeyboardFocusPropertyId,
            UIA_HeadingLevelPropertyId,
            UIA_IsInvokePatternAvailablePropertyId,
            UIA_ScrollVerticalScrollPercentPropertyId,
        ] {
            request.AddProperty(property)?;
        }
        Ok(request)
    }
}

fn cached<T: for<'a> TryFrom<&'a VARIANT>>(
    e: &IUIAutomationElement,
    property: UIA_PROPERTY_ID,
) -> Option<T> {
    // SAFETY: vlastnost, která načtená není, vrátí chybu.
    let value = unsafe { e.GetCachedPropertyValue(property) }.ok()?;
    T::try_from(&value).ok()
}

/// Popis prvku a jeho plocha. `None`, když na něm nic není.
fn describe(e: &IUIAutomationElement, part: Part) -> Option<(Element, RECT)> {
    // SAFETY: čtou se jen načtené vlastnosti.
    unsafe {
        let clickable = || cached::<bool>(e, UIA_IsInvokePatternAvailablePropertyId) == Some(true);
        let known = kind(e.CachedControlType().ok()?);
        // Weby dělají tlačítka i z obyčejných oblastí, poznají se jen podle toho, že reagují.
        let kind = known.or_else(|| clickable().then_some(Kind::Button))?;
        let name = e.CachedName().map(text_of).unwrap_or_default();
        let secret = e.CachedIsPassword().is_ok_and(|p| p.as_bool());
        let value = match secret {
            true => None,
            false => cached::<BSTR>(e, UIA_ValueValuePropertyId),
        };
        let area = e.CachedBoundingRectangle().unwrap_or_default();
        let empty = area.right <= area.left || area.bottom <= area.top;
        if empty || (name.trim().is_empty() && matches!(kind, Kind::Text | Kind::Image)) {
            return None;
        }
        let element = Element {
            kind,
            name: match kind {
                Kind::Tab => tab_name(name.trim()).into(),
                _ => name.trim().into(),
            },
            value: value.map(text_of).unwrap_or_default(),
            secret,
            visible: !e.CachedIsOffscreen().is_ok_and(|o| o.as_bool()),
            enabled: e.CachedIsEnabled().is_ok_and(|o| o.as_bool()),
            checked: cached::<i32>(e, UIA_ToggleToggleStatePropertyId) == Some(1),
            chosen: cached::<bool>(e, UIA_SelectionItemIsSelectedPropertyId) == Some(true),
            open: match cached::<i32>(e, UIA_ExpandCollapseExpandCollapseStatePropertyId) {
                Some(0) => Some(false),
                Some(1) => Some(true),
                _ => None,
            },
            focused: cached::<bool>(e, UIA_HasKeyboardFocusPropertyId) == Some(true),
            // Úrovně nadpisů začínají za hodnotou „není nadpis“.
            heading: cached::<i32>(e, UIA_HeadingLevelPropertyId).is_some_and(|l| l > 80050),
            part,
            at: (
                i32::midpoint(area.left, area.right),
                i32::midpoint(area.top, area.bottom),
            ),
            corner: (area.left, area.top),
        };
        Some((element, area))
    }
}

/// „Seznam – Využití paměti – 120 MB“ → „Seznam“
fn tab_name(name: &str) -> &str {
    // jen česky: přípony názvů karet, podle kterých se poznávají
    let memory = [
        " - Memory usage",
        " – Memory usage",
        " - Využití paměti",
        " – Využití paměti",
        " - Paměť",
        " – Paměť",
    ];
    let end = memory.iter().filter_map(|m| name.find(m)).min();
    name[..end.unwrap_or(name.len())].trim()
}

fn collect(all: &IUIAutomationElementArray, part: Part) -> Result<Vec<Raw>> {
    let mut found: Vec<Raw> = Vec::new();
    // Reagující oblast bez názvu dostane jméno podle prvního textu, který je v ní.
    let mut unnamed: Option<(usize, RECT)> = None;
    // SAFETY: běžná COM volání.
    unsafe {
        for i in 0..all.Length()? {
            let e = all.GetElement(i)?;
            let Some((mut element, area)) = describe(&e, part) else {
                continue;
            };
            if !element.visible && found.len() > MOST {
                continue;
            }
            if matches!(element.kind, Kind::Text | Kind::Image) {
                if let Some((at, around)) = unnamed.take()
                    && area.left >= around.left
                    && area.right <= around.right
                    && area.top >= around.top
                    && area.bottom <= around.bottom
                {
                    found[at].0.name = std::mem::take(&mut element.name);
                    continue;
                }
                // Text uvnitř odkazu nebo nadpisu už zazněl jako jeho název.
                if found
                    .last()
                    .is_some_and(|(last, _)| last.name.contains(&element.name))
                {
                    continue;
                }
            } else {
                // Položka seznamu jen obaluje odkaz se stejným názvem.
                if found.last().is_some_and(|(last, _)| {
                    last.kind == Kind::Item && !last.name.is_empty() && last.name == element.name
                }) {
                    found.pop();
                }
                let small = area.bottom - area.top < 400;
                unnamed = (element.name.is_empty() && small && element.kind != Kind::Field)
                    .then_some((found.len(), area));
            }
            found.push((element, e));
        }
    }
    // Oblast, která se jmenovat nedá, by byla jen „tlačítko bez názvu“.
    // SAFETY: čtou se jen načtené vlastnosti.
    found.retain(|(e, raw)| {
        !e.name.is_empty() || unsafe { raw.CachedControlType() }.is_ok_and(|t| kind(t).is_some())
    });
    Ok(found)
}

fn is_window_button(name: &str) -> bool {
    // jen česky: názvy tlačítek okna, podle kterých se poznávají
    [
        "Minimize",
        "Maximize",
        "Restore",
        "Close",
        "Minimalizovat",
        "Maximalizovat",
        "Obnovit z maximalizace",
        "Zavřít",
    ]
    .contains(&name)
}

/// Lišta prohlížeče: všechno kromě stránky.
fn frame(uia: &IUIAutomation, window: isize) -> Result<Vec<Raw>> {
    fn walk(
        at: &IUIAutomationElement,
        depth: u8,
        all: &IUIAutomationCondition,
        request: &IUIAutomationCacheRequest,
        found: &mut Vec<Raw>,
    ) -> Result<()> {
        // SAFETY: běžná COM volání nad živým prvkem.
        unsafe {
            let children = at.FindAllBuildCache(TreeScope_Children, all, request)?;
            for i in 0..children.Length()? {
                let child = children.GetElement(i)?;
                let kind = child.CachedControlType().unwrap_or_default();
                if kind == UIA_DocumentControlTypeId || found.len() > 400 {
                    continue;
                }
                // Křížkem okna by se zavřel celý prohlížeč.
                if kind.0 == 50037 {
                    continue;
                }
                if let Some((element, _)) =
                    describe(&child, Part::Frame).filter(|(e, _)| !is_window_button(&e.name))
                {
                    found.push((element, child.clone()));
                }
                // V záložce je jen její zavírací křížek.
                if depth > 0 && kind != UIA_TabItemControlTypeId {
                    let _ = walk(&child, depth - 1, all, request, found);
                }
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
    unsafe {
        let root = uia.ElementFromHandle(HWND(window as _))?;
        let all = uia.ControlViewCondition()?;
        walk(&root, 16, &all, &request(uia)?, &mut found)?;
    }
    Ok(found)
}

/// Stránka v prohlížeči. Vedle ní může být otevřený postranní panel, stránka je ta největší.
fn page(uia: &IUIAutomation, window: isize) -> Result<Option<IUIAutomationElement>> {
    // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
    unsafe {
        let document = uia.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_DocumentControlTypeId.0),
        )?;
        let root = uia.ElementFromHandle(HWND(window as _))?;
        let pages = root.FindAllBuildCache(TreeScope_Subtree, &document, &request(uia)?)?;
        let size = |p: &IUIAutomationElement| {
            let area = p.CachedBoundingRectangle().unwrap_or_default();
            i64::from(area.right - area.left) * i64::from(area.bottom - area.top)
        };
        // Při stejné velikosti platí první, vnořené rámy jsou až za ní.
        Ok((0..pages.Length()?)
            .rev()
            .filter_map(|i| pages.GetElement(i).ok())
            .filter(|p| !p.CachedIsOffscreen().is_ok_and(|o| o.as_bool()))
            .max_by_key(size))
    }
}

/// Prvky okna i s ukazateli, aby na ně šlo hned kliknout, a posunutí stránky.
fn read(window: isize, browser: bool) -> Result<(Vec<Raw>, Option<u8>)> {
    let uia = automation()?;
    // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
    unsafe {
        let (request, all) = (request(&uia)?, uia.ControlViewCondition()?);
        if !browser {
            let root = uia.ElementFromHandle(HWND(window as _))?;
            let all = root.FindAllBuildCache(TreeScope_Subtree, &all, &request)?;
            return Ok((collect(&all, Part::Page)?, None));
        }
        let mut found = frame(&uia, window)?;
        let Some(page) = page(&uia, window)? else {
            return Ok((found, None));
        };
        let scrolled = cached::<f64>(&page, UIA_ScrollVerticalScrollPercentPropertyId)
            .filter(|p| (0.0..=100.0).contains(p))
            .map(|p| p.round() as u8);
        let all = page.FindAllBuildCache(TreeScope_Subtree, &all, &request)?;
        found.extend(collect(&all, Part::Page)?);
        Ok((found, scrolled))
    }
}

/// Záložky prohlížeče, na které se dá přepnout.
fn tabs(window: isize) -> Result<Vec<Raw>> {
    let mut found = frame(&automation()?, window)?;
    found.retain(|(e, _)| e.kind == Kind::Tab);
    Ok(found)
}

/// Přepne záložku bez myši.
fn pick(tab: &IUIAutomationElement) -> Result<()> {
    // SAFETY: běžná COM volání nad živým prvkem.
    unsafe {
        tab.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?
            .Select()?;
    }
    Ok(())
}

/// Okna prohlížečů, nejdřív to, které měl uživatel vepředu naposledy.
fn browsers() -> Vec<Shown> {
    let mut open = crate::closing::on_taskbar();
    open.retain(|w| is_browser(&w.app));
    open
}

/// Přepne, otevře nebo zavře záložku. Vrátí větu pro uživatele.
pub fn tab(step: &Tabs) -> Result<String> {
    let open = browsers();
    let window = open
        .first()
        .with_context(|| say!("žádný prohlížeč není otevřený", "no browser is open"))?
        .window;
    let tabs = tabs(window)?;
    ensure!(
        !tabs.is_empty(),
        say!(
            "záložky v prohlížeči nevidím",
            "I can’t see the tabs in the browser"
        )
    );
    let now = tabs.iter().position(|(t, _)| t.chosen).unwrap_or(0);
    let find = |which: &Which| -> Result<(isize, IUIAutomationElement)> {
        let count = tabs.len();
        let at = match which {
            Which::Next => (now + 1) % count,
            Which::Previous => (now + count - 1) % count,
            Which::Last => count - 1,
            Which::At(at) => {
                ensure!(
                    *at < count,
                    "{}",
                    say!(
                        "tolik záložek otevřených není, je jich {count}",
                        "there aren’t that many tabs open, there are {count}"
                    )
                );
                *at
            }
            Which::Named(name) => {
                let named = |tabs: &[Raw]| tabs.iter().position(|(t, _)| names_page(name, &t.name));
                match named(&tabs) {
                    Some(at) => at,
                    // Může být v jiném okně prohlížeče.
                    None => {
                        return open
                            .iter()
                            .skip(1)
                            .take(5)
                            .find_map(|w| {
                                let mut tabs = self::tabs(w.window).ok()?;
                                let at = named(&tabs)?;
                                Some((w.window, tabs.swap_remove(at).1))
                            })
                            .with_context(|| {
                                say!(
                                    "záložku „{name}“ otevřenou nevidím",
                                    "I don’t see an open tab “{name}”"
                                )
                            });
                    }
                }
            }
        };
        Ok((window, tabs[at].1.clone()))
    };
    let keys = |window: isize, keys: &[u16]| -> Result<()> {
        crate::window::bring(window as _)?;
        sleep(Duration::from_millis(250));
        ensure!(
            front()?.0 == window,
            say!(
                "prohlížeč se nedostal dopředu",
                "the browser did not come to the front"
            )
        );
        crate::window::press(keys);
        sleep(Duration::from_millis(400));
        Ok(())
    };
    match step {
        Tabs::List => {
            let names: Vec<_> = tabs
                .iter()
                .map(|(t, _)| crate::screen::short(&t.name, 50))
                .collect();
            let shown = names[..names.len().min(8)].join("; ");
            let more = match names.len().saturating_sub(8) {
                0 => String::new(),
                n => say!(
                    " a další, celkem je jich {}",
                    " and more, {} in total",
                    n + 8
                ),
            };
            return Ok(say!(
                "Máte otevřené: {shown}{more}.",
                "You have open: {shown}{more}."
            ));
        }
        Tabs::Go(which) => {
            let (window, tab) = find(which)?;
            pick(&tab)?;
            crate::window::bring(window as _)?;
            sleep(Duration::from_millis(400));
        }
        Tabs::New => keys(window, &[VK_CONTROL, u16::from(b'T')])?,
        Tabs::Reopen => keys(window, &[VK_CONTROL, VK_SHIFT, u16::from(b'T')])?,
        Tabs::Close(which) => {
            let window = match which {
                Some(which) => {
                    let (window, tab) = find(which)?;
                    pick(&tab)?;
                    sleep(Duration::from_millis(200));
                    window
                }
                None => window,
            };
            // S poslední záložkou by zmizel celý prohlížeč.
            ensure!(
                self::tabs(window)?.len() > 1,
                say!(
                    "je to poslední záložka, zavřel by se celý prohlížeč",
                    "it is the last tab, the whole browser would close"
                )
            );
            keys(window, &[VK_CONTROL, u16::from(b'W')])?;
        }
    }
    Ok(crate::tools::DONE.now().into())
}

/// Dá dopředu prohlížeč, případně i kartu s danou stránkou. `false`, když otevřená není.
pub fn browser(page: Option<&str>) -> Result<bool> {
    let open = browsers();
    let first = open
        .first()
        .with_context(|| say!("žádný prohlížeč není otevřený", "no browser is open"))?;
    let shown = match page {
        None => Some(first),
        Some(page) => open.iter().find(|w| names_page(page, &w.title)),
    };
    let window = match (shown, page) {
        (Some(shown), _) => shown.window,
        (None, page) => {
            let page = page.unwrap_or_default();
            let tab = open.iter().take(5).find_map(|w| {
                let tabs = tabs(w.window).ok()?;
                let (_, tab) = tabs.into_iter().find(|(t, _)| names_page(page, &t.name))?;
                Some((w.window, tab))
            });
            let Some((window, tab)) = tab else {
                return Ok(false);
            };
            pick(&tab)?;
            window
        }
    };
    crate::window::bring(window as _)?;
    sleep(Duration::from_millis(400));
    Ok(true)
}

/// Je otevřená záložka s takovým názvem?
pub fn has_tab(name: &str) -> bool {
    browsers().iter().take(5).any(|w| {
        names_page(name, &w.title)
            || tabs(w.window).is_ok_and(|tabs| tabs.iter().any(|(t, _)| names_page(name, &t.name)))
    })
}

/// Přečte okno vepředu.
pub fn view() -> Result<View> {
    let (window, app) = front()?;
    crate::screen::check_app(&app, false)?;
    view_of(window, app)
}

fn view_of(window: isize, app: String) -> Result<View> {
    let browser = is_browser(&app);
    if browser {
        // Okénko správce hesel patří prohlížeči, jeho obsah ale nikomu.
        let mut title = [0u16; 256];
        // SAFETY: funkce zapíše nejvýš délku pole.
        let length = unsafe { GetWindowTextW(window as _, title.as_mut_ptr(), 256) };
        let title = String::from_utf16_lossy(&title[..length.max(0) as usize]);
        ensure!(
            !is_vault(&title),
            say!(
                "ve správci hesel nic neovládám",
                "I don’t control anything in a password manager"
            )
        );
    }
    let (mut found, mut scrolled) = read(window, browser)?;
    // Prohlížeč začne stránku popisovat, až když se někdo zeptá.
    for _ in 0..12 {
        let page = found.iter().filter(|(e, _)| e.part == Part::Page).count();
        if !browser || page > 3 {
            break;
        }
        sleep(Duration::from_millis(250));
        (found, scrolled) = read(window, browser)?;
    }
    let mut others: Vec<String> = Vec::new();
    for w in crate::closing::on_taskbar() {
        if w.window != window && !others.contains(&w.app) && others.len() < 15 {
            others.push(w.app);
        }
    }
    Ok(View {
        window,
        app,
        elements: found.into_iter().map(|(e, _)| e).collect(),
        scrolled,
        others,
    })
}

/// Pohled na stejné okno, až se po akci ustálí.
pub fn settled() -> Result<View> {
    let mut last = usize::MAX;
    for _ in 0..8 {
        sleep(Duration::from_millis(400));
        let now = view()?;
        if now.elements.len() == last {
            return Ok(now);
        }
        last = now.elements.len();
    }
    view()
}

fn send(inputs: &[INPUT]) -> Result<()> {
    crate::hands::may_touch()?;
    send_always(inputs)
}

/// I když si uživatel vzal ovládání. Jen na puštění toho, co Luna sama drží.
fn send_always(inputs: &[INPUT]) -> Result<()> {
    // SAFETY: pole je platné po dobu volání a velikost prvku odpovídá.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    ensure!(
        sent as usize == inputs.len(),
        say!(
            "Windows vstup odmítl, okno možná běží jako správce",
            "Windows refused the input, the window may be running as administrator"
        )
    );
    Ok(())
}

fn mouse(flags: u32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Je na tom místě opravdu dané okno, a ne jiné přes něj?
pub fn belongs(window: isize, (x, y): (i32, i32)) -> bool {
    crate::hud::step_aside();
    // SAFETY: funkce jen čtou, neplatné okno vrátí nulu.
    unsafe {
        let there = WindowFromPoint(Point { x, y });
        !there.is_null()
            && GetAncestor(there, GA_ROOTOWNER) == GetAncestor(window as _, GA_ROOTOWNER)
    }
}

/// Najde prvek z pohledu znovu, stránka se mezitím mohla změnit. Jeho okno dá dopředu.
fn find_again(view: &View, index: usize) -> Result<Raw> {
    let wanted = view
        .elements
        .get(index)
        .with_context(|| say!("takový prvek tu není", "there is no such element here"))?;
    ensure!(
        app_of(view.window)? == view.app,
        say!(
            "okno se mezitím změnilo",
            "the window changed in the meantime"
        )
    );
    if crate::window::bring(view.window as _)? {
        sleep(Duration::from_millis(250));
    }
    let same =
        |e: &Element| e.kind == wanted.kind && e.name == wanted.name && e.part == wanted.part;
    // Kolikátý stejně pojmenovaný to byl, třeba druhé „Přidat do košíku“.
    let order = view.elements[..index].iter().filter(|e| same(e)).count();
    let total = view.elements.iter().filter(|e| same(e)).count();
    let (now, _) = read(view.window, is_browser(&view.app))?;
    let mut alike: Vec<_> = now.into_iter().filter(|(e, _)| same(e)).collect();
    let order = if alike.len() == total {
        order
    } else {
        // Stránka něco přidala nebo ubrala. Prvek na stejném místě je pořád ten stejný.
        let still = alike.iter().position(|(e, _)| e.at == wanted.at);
        still.with_context(|| {
            say!(
                "stránka se mezitím změnila, podívám se znovu",
                "the page changed in the meantime, I will look again"
            )
        })?
    };
    let (found, element) = alike.swap_remove(order);
    ensure!(
        found.enabled,
        say!(
            "ten prvek teď nejde použít",
            "that element can’t be used right now"
        )
    );
    Ok((found, element))
}

/// Kam na prvek kliknout. Co je mimo obrazovku, na ni posune.
fn point_of((found, element): &Raw) -> Result<(i32, i32)> {
    // SAFETY: běžná COM volání nad živým prvkem.
    unsafe {
        if !found.visible
            && let Ok(scroll) = element
                .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
        {
            scroll.ScrollIntoView()?;
            sleep(Duration::from_millis(350));
        }
        let mut point = POINT::default();
        match element.GetClickablePoint(&mut point) {
            Ok(ok) if ok.as_bool() => Ok((point.x, point.y)),
            _ => {
                let area = element.CurrentBoundingRectangle()?;
                Ok((
                    i32::midpoint(area.left, area.right),
                    i32::midpoint(area.top, area.bottom),
                ))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Button {
    Left,
    Right,
}

impl Button {
    /// Stisk a puštění podle toho, jestli má uživatel tlačítka myši ve Windows prohozená.
    fn now(self) -> [u32; 2] {
        // SAFETY: funkce jen čte nastavení.
        self.flags(unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0)
    }

    /// Windows prohodí i poslaný vstup, prohozené se proto posílá opačné tlačítko.
    fn flags(self, swapped: bool) -> [u32; 2] {
        match (self == Self::Left) != swapped {
            true => [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP],
            false => [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP],
        }
    }
}

/// Klikne na prvek z pohledu.
pub fn click(view: &View, index: usize) -> Result<()> {
    let found = find_again(view, index)?;
    if found.0.part == Part::Frame && found.0.kind == Kind::Tab {
        return pick(&found.1);
    }
    press_mouse(view.window, point_of(&found)?, Button::Left, false)
}

/// Klikne pravým tlačítkem na prvek z pohledu, nebo tam, kde je myš.
pub fn right_click(target: Option<(&View, usize)>) -> Result<()> {
    if let Some((view, index)) = target {
        let at = point_of(&find_again(view, index)?)?;
        return press_mouse(view.window, at, Button::Right, false);
    }
    automation()?;
    let (window, _) = front()?;
    let mut at = Point { x: 0, y: 0 };
    // SAFETY: funkce jen vyplní předanou strukturu.
    ensure!(
        unsafe { GetCursorPos(&mut at) } != 0,
        say!("nevidím, kde je myš", "I can’t see where the mouse is")
    );
    ensure!(
        belongs(window, (at.x, at.y)),
        say!("myš je nad jiným oknem", "the mouse is over another window")
    );
    press_mouse(window, (at.x, at.y), Button::Right, false)
}

/// Přetáhne jeden prvek na druhý. Levé tlačítko pustí, ať to dopadne jakkoli.
pub fn drag(view: &View, from: usize, to: usize) -> Result<()> {
    let (from, to) = (find_again(view, from)?, find_again(view, to)?);
    // Posunutím k jednomu by druhý odjel.
    ensure!(
        from.0.visible && to.0.visible,
        say!(
            "oba konce přetažení musí být na obrazovce vidět",
            "both ends of the drag must be visible on the screen"
        )
    );
    let (from, to) = (point_of(&from)?, point_of(&to)?);
    for at in [from, to] {
        ensure!(
            belongs(view.window, at),
            say!(
                "to místo zakrývá jiné okno",
                "another window covers that place"
            )
        );
    }
    let place = |(x, y): (i32, i32)| {
        // SAFETY: jen posune kurzor.
        ensure!(
            unsafe { SetCursorPos(x, y) } != 0,
            say!("myš nejde posunout", "the mouse can’t be moved")
        );
        Ok(())
    };
    carry(from, to, Button::Left.now(), place, send_always)
}

/// Samotné přetažení. `place` posune kurzor, `push` pošle vstup.
fn carry(
    from: (i32, i32),
    to: (i32, i32),
    [down, up]: [u32; 2],
    place: impl Fn((i32, i32)) -> Result<()>,
    push: impl Fn(&[INPUT]) -> Result<()>,
) -> Result<()> {
    const STEPS: i32 = 25;
    let go = |at: (i32, i32), pause: u64| {
        crate::hands::may_touch()?;
        place(at)?;
        sleep(Duration::from_millis(pause));
        Ok(())
    };
    go(from, 80)?;
    crate::hands::may_touch()?;
    push(&[mouse(down, 0)])?;
    let moved = (1..=STEPS)
        .try_for_each(|i| {
            let part = |a: i32, b: i32| a + (b - a) * i / STEPS;
            go((part(from.0, to.0), part(from.1, to.1)), 20)
        })
        // Cíl se na příjem musí stihnout připravit.
        .and_then(|()| go(to, 200))
        // Ruka mohla myší pohnout i při tom čekání, a drcnutí se jako ruka nepočítá.
        .and_then(|()| go(to, 0));
    if moved.is_err() {
        // Bez zrušení by se věc pustila tam, kde zrovna je myš, třeba do cizí složky.
        let _ = push(&[key(VK_ESCAPE, 0), key(VK_ESCAPE, KEYEVENTF_KEYUP)]);
        sleep(Duration::from_millis(50));
    }
    let released = push(&[mouse(up, 0)]);
    moved.and(released)
}

fn key(code: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Klávesy zkratky v pořadí, jak se mačkají.
fn codes(chord: &Chord) -> Vec<u16> {
    let held = [
        (chord.ctrl, VK_CONTROL),
        (chord.alt, VK_MENU),
        (chord.shift, VK_SHIFT),
        (chord.win, VK_LWIN),
    ];
    let mut codes: Vec<u16> = held.iter().filter(|(on, _)| *on).map(|(_, k)| *k).collect();
    codes.push(match chord.key {
        // Písmena a číslice mají ve Windows stejná čísla jako v ASCII.
        Pressed::Char(c) => c.to_ascii_uppercase() as u16,
        Pressed::F(number) => VK_F1 + u16::from(number) - 1,
        Pressed::Delete => VK_DELETE,
    });
    codes
}

/// Stiskne zkratku v okně vepředu a všechny klávesy zase pustí, i když se stisk nepovede.
pub fn chord(chord: &Chord) -> Result<()> {
    front()?;
    not_own()?;
    let codes = codes(chord);
    // Bez toho by se Delete při drženém Shiftu bral jako tečka na číselné klávesnici.
    let extra = |code: u16| {
        if code == VK_DELETE {
            KEYEVENTF_EXTENDEDKEY
        } else {
            0
        }
    };
    let down: Vec<INPUT> = codes.iter().map(|c| key(*c, extra(*c))).collect();
    let up = codes.iter().rev();
    let up: Vec<INPUT> = up.map(|c| key(*c, extra(*c) | KEYEVENTF_KEYUP)).collect();
    let pressed = send(&down);
    let released = send_always(&up);
    pressed.and(released)
}

fn press_mouse(window: isize, at: (i32, i32), button: Button, double: bool) -> Result<()> {
    ensure!(
        belongs(window, at),
        say!(
            "to místo zakrývá jiné okno",
            "another window covers that place"
        )
    );
    crate::hands::may_touch()?;
    // SAFETY: jen posune kurzor.
    unsafe { SetCursorPos(at.0, at.1) };
    // Stránky reagují i na najetí myší, třeba rozbalením nabídky.
    sleep(Duration::from_millis(80));
    for _ in 0..=u8::from(double) {
        send(&button.now().map(|flags| mouse(flags, 0)))?;
        sleep(Duration::from_millis(60));
    }
    Ok(())
}

/// Ukáže myší místo v okně vepředu.
pub fn point(window: isize, at: (i32, i32)) -> Result<()> {
    ensure!(
        front()?.0 == window,
        say!(
            "vepředu je mezitím jiné okno",
            "another window is in front now"
        )
    );
    ensure!(
        belongs(window, at),
        say!(
            "to místo zakrývá jiné okno",
            "another window covers that place"
        )
    );
    // SAFETY: jen posune kurzor.
    ensure!(
        unsafe { SetCursorPos(at.0, at.1) } != 0,
        say!("myš nejde posunout", "the mouse can’t be moved")
    );
    Ok(())
}

/// Klikne na místo na obrazovce, které patří danému oknu.
pub fn click_at(window: isize, at: (i32, i32), double: bool) -> Result<()> {
    automation()?;
    app_of(window)?;
    if crate::window::bring(window as _)? {
        sleep(Duration::from_millis(250));
    }
    press_mouse(window, at, Button::Left, double)
}

/// Pojmenovaný prvek na místě obrazovky, i když klik zachytí až jeho popisek nebo ikona.
pub fn element_at(window: isize, (x, y): (i32, i32)) -> Result<Element> {
    ensure!(
        belongs(window, (x, y)),
        say!(
            "to místo zakrývá jiné okno",
            "another window covers that place"
        )
    );
    let uia = automation()?;
    // SAFETY: běžná COM volání.
    unsafe {
        let walker = uia.ControlViewWalker()?;
        let mut e = uia.ElementFromPoint(POINT { x, y })?;
        for _ in 0..4 {
            let kind = kind(e.CurrentControlType()?).filter(|k| *k != Kind::Text);
            let name = e.CurrentName().map(text_of).unwrap_or_default();
            if let Some(kind) = kind
                && !name.trim().is_empty()
            {
                return Ok(Element {
                    kind,
                    name: name.trim().into(),
                    secret: e.CurrentIsPassword().is_ok_and(|p| p.as_bool()),
                    visible: true,
                    enabled: e.CurrentIsEnabled().is_ok_and(|p| p.as_bool()),
                    at: (x, y),
                    corner: (x, y),
                    ..Element::default()
                });
            }
            e = walker.GetParentElement(&e)?;
        }
    }
    bail!(say!(
        "na tom místě není nic pojmenovaného",
        "there is nothing with a name at that place"
    ))
}

/// Prvky dialogu. Stránka v prohlížeči by se za něj mohla vydávat, proto se vynechá.
pub fn dialog(window: isize) -> Result<Vec<Element>> {
    Ok(dialog_parts(window)?.into_iter().map(|(e, _)| e).collect())
}

fn dialog_parts(window: isize) -> Result<Vec<(Element, IUIAutomationElement)>> {
    if is_browser(&app_of(window)?) {
        let uia = automation()?;
        // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
        let page = unsafe {
            let kind = uia.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_DocumentControlTypeId.0),
            )?;
            uia.ElementFromHandle(HWND(window as _))?
                .FindFirst(TreeScope_Subtree, &kind)
        };
        ensure!(
            page.is_err(),
            say!(
                "tohle okno je stránka, ne dialog",
                "this window is a page, not a dialog"
            )
        );
    }
    let (all, _) = read(window, false)?;
    Ok(all.into_iter().filter(|(e, _)| e.visible).collect())
}

/// Stiskne v dialogu tlačítko, které vybere `choose`, a předtím vyplní jméno souboru.
/// Nehýbe myší, takže nevadí ani okno pod jiným.
pub fn answer(
    window: isize,
    name: Option<&str>,
    choose: impl Fn(&[Element]) -> Option<usize>,
) -> Result<()> {
    if let Some(name) = name {
        let parts = dialog_parts(window)?;
        let (elements, handles): (Vec<_>, Vec<_>) = parts.into_iter().unzip();
        let field = crate::dialog::file_name(&elements)
            .with_context(|| say!("pole na jméno tu není", "there is no name field here"))?;
        // SAFETY: běžná COM volání nad živým prvkem.
        unsafe {
            handles[field]
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?
                .SetValue(&BSTR::from(name))?;
        }
        sleep(Duration::from_millis(150));
    }
    let parts = dialog_parts(window)?;
    let (elements, handles): (Vec<_>, Vec<_>) = parts.into_iter().unzip();
    let index = choose(&elements).with_context(|| {
        say!(
            "dialog se mezitím změnil",
            "the dialog changed in the meantime"
        )
    })?;
    // SAFETY: běžná COM volání nad živým prvkem.
    unsafe {
        handles[index]
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .with_context(|| say!("tlačítko nejde stisknout", "the button can’t be pressed"))?
            .Invoke()?;
    }
    Ok(())
}

/// Prvek, který dostane stisk klávesy.
pub fn focused() -> Result<Element> {
    let uia = automation()?;
    // SAFETY: běžná COM volání.
    unsafe {
        let e = uia.GetFocusedElement()?;
        let secret = e.CurrentIsPassword()?.as_bool();
        let value = match secret {
            true => String::new(),
            false => e
                .GetCurrentPropertyValue(UIA_ValueValuePropertyId)
                .ok()
                .and_then(|v| BSTR::try_from(&v).ok())
                .map(text_of)
                .unwrap_or_default(),
        };
        Ok(Element {
            kind: kind(e.CurrentControlType()?).unwrap_or(Kind::Text),
            name: e.CurrentName().map(text_of).unwrap_or_default(),
            value,
            secret,
            visible: true,
            enabled: true,
            ..Element::default()
        })
    }
}

/// Napíše text tam, kde je kurzor, nebo do pole z pohledu.
pub fn write(field: Option<(&View, usize)>, text: &str) -> Result<()> {
    if let Some((view, index)) = field {
        click(view, index)?;
        sleep(Duration::from_millis(150));
        crate::hands::may_touch()?;
        if !view.elements[index].value.is_empty() {
            crate::window::press(&[VK_CONTROL, u16::from(b'A')]);
        }
    }
    front()?;
    // Název pole rozhoduje i tady, kurzor může být v čísle karty.
    let focused = focused()
        .with_context(|| say!("nevidím, kam bych psala", "I can’t see where I would type"))?;
    ensure!(
        !crate::screen::is_private_field(&focused),
        say!(
            "hesla a platební údaje nevyplňuji",
            "I don’t fill in passwords or payment details"
        )
    );
    // Konec řádku by mohl zprávu rovnou odeslat.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    type_text(&text, not_own)
}

/// Jde text v téhle oblasti přepsat?
fn is_editable(e: &IUIAutomationElement, range: &IUIAutomationTextRange) -> bool {
    // SAFETY: běžná COM volání, vlastnost, která chybí, vrátí jiný typ.
    unsafe {
        if let Ok(value) = range.GetAttributeValue(UIA_IsReadOnlyAttributeId)
            && let Ok(fixed) = bool::try_from(&value)
        {
            return !fixed;
        }
        let fixed = e.GetCurrentPropertyValueEx(UIA_ValueIsReadOnlyPropertyId, true);
        fixed.is_ok_and(|v| bool::try_from(&v).is_ok_and(|fixed| !fixed))
    }
}

/// Označený text v poli nebo na stránce, kde je kurzor. `None`, když označené nic není nebo
/// to program neprozradí.
pub fn selected(all: bool) -> Result<Option<Selected>> {
    let (window, app) = front()?;
    ensure!(
        !is_vault(&app),
        say!(
            "do správce hesel se nedívám",
            "I don’t look into a password manager"
        )
    );
    // V příkazové řádce by vložený text mohl něco spustit. Číst se z ní dá.
    let writable = crate::screen::check_app(&app, false).is_ok();
    ensure!(
        !crate::screen::is_private_field(&focused()?),
        say!(
            "s hesly a platebními údaji nepracuji",
            "I don’t work with passwords or payment details"
        )
    );
    let uia = automation()?;
    // SAFETY: běžná COM volání.
    unsafe {
        let e = uia.GetFocusedElement()?;
        let Ok(pattern) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        else {
            return Ok(None);
        };
        if all {
            // Ctrl+A by mimo textové pole označilo třeba soubory.
            if !writable || !is_editable(&e, &pattern.DocumentRange()?) {
                return Ok(None);
            }
            not_own()?;
            crate::window::press(&[VK_CONTROL, u16::from(b'A')]);
            sleep(Duration::from_millis(200));
        }
        let ranges = pattern.GetSelection()?;
        if ranges.Length()? != 1 {
            return Ok(None);
        }
        let range = ranges.GetElement(0)?;
        let text = text_of(range.GetText(-1)?)
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        Ok((!text.trim().is_empty()).then(|| Selected {
            window,
            text,
            editable: writable && is_editable(&e, &range),
        }))
    }
}

/// Vloží text místo označeného. Když se mezitím označení nebo okno změnilo, neudělá nic.
pub fn replace(was: &Selected, text: &str) -> Result<()> {
    ensure!(
        was.editable,
        say!("tenhle text přepsat nejde", "this text can’t be rewritten")
    );
    ensure!(
        selected(false)?.as_ref() == Some(was),
        say!(
            "označený text se mezitím změnil",
            "the selected text changed in the meantime"
        )
    );
    crate::clipboard::write(text)?;
    not_own()?;
    crate::window::press(&[VK_CONTROL, u16::from(b'V')]);
    for _ in 0..10 {
        sleep(Duration::from_millis(100));
        if selected(false)?.as_ref() != Some(was) {
            return Ok(());
        }
    }
    bail!(say!(
        "okno text nepřijalo",
        "the window did not accept the text"
    ))
}

/// Napíše nadiktovaný text tam, kde je kurzor. Konec řádku je Shift+Enter, samotný Enter by
/// v chatu zprávu odeslal.
pub fn dictate(text: &str, erase: usize, last: Option<isize>) -> Result<isize> {
    let (window, app) = front()?;
    crate::screen::check_app(&app, false)?;
    ensure!(
        !crate::screen::is_private_field(
            &focused().with_context(|| say!(
                "nevidím, kam bych psala",
                "I can’t see where I would type"
            ))?
        ),
        say!(
            "hesla a platební údaje nevyplňuji",
            "I don’t fill in passwords or payment details"
        )
    );
    let is_front = || {
        not_own()?;
        // SAFETY: bez parametrů.
        let front = unsafe { GetForegroundWindow() } as isize;
        ensure!(
            front == window,
            say!(
                "vepředu je mezitím jiné okno",
                "another window is in front now"
            )
        );
        Ok(())
    };
    ensure!(
        erase == 0 || last == Some(window),
        say!(
            "v tomhle okně jsem nic nenapsala",
            "I haven’t typed anything in this window"
        )
    );
    for _ in 0..erase {
        is_front()?;
        crate::window::press(&[VK_BACK]);
    }
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            is_front()?;
            crate::window::press(&[VK_SHIFT, VK_RETURN]);
        }
        type_text(line, is_front)?;
    }
    Ok(window)
}

/// Text okna, i když není vepředu. `None`, když už neexistuje.
pub fn text_in(window: isize) -> Result<Option<String>> {
    // SAFETY: neplatné okno vrátí nulu.
    if unsafe { IsWindow(window as _) } == 0 {
        return Ok(None);
    }
    let app = app_of(window)?;
    if crate::terminal::is_terminal(&app) {
        return terminal_text(window).map(Some);
    }
    crate::screen::check_app(&app, false)?;
    let view = view_of(window, app)?;
    let lines: Vec<String> = view
        .elements
        .iter()
        .filter(|e| !crate::screen::is_private_field(e))
        .map(|e| format!("{} {}", e.name, e.value))
        .collect();
    Ok(Some(lines.join("\n")))
}

/// Napíše znaky. Před každou částí se zeptá, jestli může pokračovat.
fn type_text(text: &str, may: impl Fn() -> Result<()>) -> Result<()> {
    let key = |unit: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    for part in text.encode_utf16().collect::<Vec<_>>().chunks(20) {
        may()?;
        let keys: Vec<INPUT> = part
            .iter()
            .flat_map(|u| [key(*u, 0), key(*u, KEYEVENTF_KEYUP)])
            .collect();
        send(&keys)?;
        sleep(Duration::from_millis(15));
    }
    Ok(())
}

/// Napíše příkaz do terminálu, jen dokud je vepředu.
pub fn type_into(window: isize, text: &str) -> Result<()> {
    let is_front = || {
        // SAFETY: bez parametrů.
        let front = unsafe { GetForegroundWindow() } as isize;
        ensure!(
            front == window,
            say!(
                "vepředu je mezitím jiné okno",
                "another window is in front now"
            )
        );
        Ok(())
    };
    let mut class = [0u16; 64];
    // SAFETY: pole má délku, kterou funkce dostane.
    let length = unsafe { GetClassNameW(window as _, class.as_mut_ptr(), class.len() as i32) };
    if String::from_utf16_lossy(&class[..length.max(0) as usize]) != "ConsoleWindowClass" {
        return type_text(text, is_front);
    }
    // Klasická konzole znaky bez klávesy nebere, zprávu se znakem ano.
    is_front()?;
    for unit in text.encode_utf16() {
        // Bez puštění by konzole stejná písmena za sebou sloučila a jedno přidala.
        for state in [1, 0xC000_0001] {
            // SAFETY: zpráva nenese žádný ukazatel, neplatné okno ji odmítne.
            let sent = unsafe { PostMessageW(window as _, WM_CHAR, usize::from(unit), state) };
            ensure!(
                sent != 0,
                say!(
                    "do terminálu teď psát nejde",
                    "I can’t type into the terminal right now"
                )
            );
        }
    }
    Ok(())
}

/// Všechno, co je v okně terminálu, i odrolované.
pub fn terminal_text(window: isize) -> Result<String> {
    let uia = automation()?;
    // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
    unsafe {
        let has_text = uia
            .CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &VARIANT::from(true))?;
        let root = uia.ElementFromHandle(HWND(window as _))?;
        let all = root.FindAll(TreeScope_Subtree, &has_text)?;
        let parts: Vec<IUIAutomationElement> = (0..all.Length()?)
            .filter_map(|i| all.GetElement(i).ok())
            .filter(|e| !e.CurrentIsOffscreen().is_ok_and(|o| o.as_bool()))
            .collect();
        // V rozděleném okně se píše do té části, kde je kurzor.
        let part = parts
            .iter()
            .find(|e| e.CurrentHasKeyboardFocus().is_ok_and(|f| f.as_bool()))
            .or(parts.first())
            .with_context(|| {
                say!(
                    "text v terminálu nevidím",
                    "I can’t see the text in the terminal"
                )
            })?;
        let pattern: IUIAutomationTextPattern = part.GetCurrentPatternAs(UIA_TextPatternId)?;
        Ok(text_of(pattern.DocumentRange()?.GetText(-1)?))
    }
}

/// Posune obsah okna kolečkem, záporně dolů.
pub fn scroll(steps: i32) -> Result<()> {
    let (window, _) = front()?;
    automation()?;
    // SAFETY: funkce vyplní předanou strukturu, kurzor se jen posune.
    unsafe {
        let mut area = std::mem::zeroed();
        ensure!(
            GetWindowRect(window as _, &mut area) != 0,
            say!("okno zmizelo", "the window disappeared")
        );
        let at = (
            i32::midpoint(area.left, area.right),
            i32::midpoint(area.top, area.bottom),
        );
        ensure!(
            belongs(window, at),
            say!("okno zakrývá jiné", "another window covers this one")
        );
        SetCursorPos(at.0, at.1);
    }
    send(&[mouse(MOUSEEVENTF_WHEEL, steps * 120)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Found;

    /// Ruka na myši přetažení zruší dřív, než se tlačítko pustí. Myší se nehýbe.
    #[test]
    fn hand_cancels_a_drag_until_the_release() {
        use std::cell::{Cell, RefCell};
        // Uživatel pohne myší, když je kurzor po `touched`. posunutí.
        let drag = |touched: usize| {
            let (moves, sent) = (Cell::new(0), RefCell::new(Vec::new()));
            let last = Cell::new((0, 0));
            let place = |at| {
                last.set(at);
                moves.set(moves.get() + 1);
                if moves.get() == touched {
                    crate::hands::slide();
                }
                Ok(())
            };
            let push = |inputs: &[INPUT]| {
                sent.borrow_mut().extend(inputs.iter().map(|i| {
                    // SAFETY: platná je ta část, kterou určuje druh vstupu.
                    unsafe {
                        match i.r#type {
                            INPUT_MOUSE => ("mouse", i.Anonymous.mi.dwFlags),
                            _ => ("key", u32::from(i.Anonymous.ki.wVk)),
                        }
                    }
                }));
                Ok(())
            };
            let hands = crate::hands::Hands::watch(true);
            hands.arm_after_leaving();
            let done = hands.during(|| carry((0, 0), (250, 500), [2, 4], place, push));
            (done.is_ok(), sent.into_inner(), last.get())
        };
        let (down, up) = (("mouse", 2), ("mouse", 4));
        let escape = ("key", 0x1B);
        assert_eq!(drag(0), (true, vec![down, up], (250, 500)));
        // Než se věc chytí, není co rušit.
        assert_eq!(drag(1), (false, vec![], (0, 0)));
        // Uprostřed cesty a při posledním čekání nad cílem.
        for touched in [10, 27] {
            let (done, sent, _) = drag(touched);
            assert!(!done, "{touched}");
            assert_eq!(sent, [down, escape, escape, up], "{touched}");
        }
    }

    /// Levák má tlačítka ve Windows prohozená, „pravým“ mu nesmí nic stisknout.
    #[test]
    fn swapped_buttons_are_sent_the_other_way() {
        let (left, right) = ([2, 4], [8, 16]);
        assert_eq!(Button::Left.flags(false), left);
        assert_eq!(Button::Right.flags(false), right);
        assert_eq!(Button::Left.flags(true), right);
        assert_eq!(Button::Right.flags(true), left);
    }

    /// Čísla kláves podle dokumentace Windows. Nic se nemačká.
    #[test]
    fn chord_holds_its_keys_first() {
        let chord = |ctrl, alt, shift, win, key| Chord {
            ctrl,
            alt,
            shift,
            win,
            key,
        };
        for (chord, wanted) in [
            (
                chord(true, false, true, false, Pressed::Char('S')),
                &[0x11, 0x10, 0x53][..],
            ),
            (
                chord(false, true, false, false, Pressed::F(4)),
                &[0x12, 0x73],
            ),
            (
                chord(false, false, false, true, Pressed::Char('1')),
                &[0x5B, 0x31],
            ),
            (
                chord(false, false, true, false, Pressed::Delete),
                &[0x10, 0x2E],
            ),
            (chord(false, false, false, false, Pressed::F(12)), &[0x7B]),
        ] {
            assert_eq!(codes(&chord), wanted, "{chord}");
        }
    }

    #[test]
    #[ignore = "čte karty otevřeného prohlížeče, vypíše jen počty"]
    fn browser_tabs_are_found() {
        for w in crate::closing::on_taskbar()
            .iter()
            .filter(|w| is_browser(&w.app))
        {
            let start = std::time::Instant::now();
            let tabs = tabs(w.window).unwrap();
            let named = tabs.iter().filter(|(t, _)| !t.name.is_empty()).count();
            println!(
                "{}: {} karet, {named} se jménem, {:?}",
                w.app,
                tabs.len(),
                start.elapsed()
            );
        }
    }

    #[test]
    #[ignore = "potřebuje otevřené Nastavení Windows"]
    fn store_app_is_recognised() {
        let window = crate::closing::find_window("Nastavení")
            .or_else(|| crate::closing::find_window("Settings"))
            .expect("Nastavení není otevřené");
        assert_eq!(app_of(window as isize).unwrap(), "systemsettings");
    }

    /// Uloží výpis okna, jehož název obsahuje LUNA_OKNO, do souboru LUNA_VYPIS.
    #[test]
    #[ignore = "čte zvolené okno"]
    fn window_is_listed() {
        let name = std::env::var("LUNA_OKNO").unwrap();
        let open = crate::closing::on_taskbar();
        let window = open.iter().find(|w| w.title.contains(&name)).unwrap();
        let start = std::time::Instant::now();
        let view = view_of(window.window, window.app.clone()).unwrap();
        println!("{} prvků za {:?}", view.elements.len(), start.elapsed());
        let most = crate::screen::PAGE_FOR_LOCAL;
        std::fs::write(std::env::var("LUNA_VYPIS").unwrap(), view.listing_in(most)).unwrap();
    }

    /// Potřebuje vlastní okno Edge se třemi záložkami. Nehýbe myší ani ho nedává dopředu.
    #[test]
    #[ignore = "potřebuje otevřenou zkušební stránku"]
    fn whole_browser_is_read_and_tabs_switch() {
        let window = || {
            let open = crate::closing::on_taskbar();
            let mine = open.iter().find(|w| w.title.contains("Luna zkouska"));
            mine.expect("stránka není otevřená").window
        };
        let window = window();
        let start = std::time::Instant::now();
        let view = view_of(window, app_of(window).unwrap()).unwrap();
        println!("{:?}\n{}", start.elapsed(), view.listing());
        assert!(view.tabs().count() == 3 && view.tabs().any(|(_, t)| t.chosen));
        for name in ["Luna zkouska B", "Luna zkouska C", "Luna zkouska A"] {
            let view = view_of(window, "msedge".into()).unwrap();
            let (at, _) = view
                .tabs()
                .find(|(_, t)| names_page(name, &t.name))
                .unwrap();
            let now = tabs(window).unwrap();
            let order = view.tab_order(Some(at)).unwrap().0;
            pick(&now[order].1).unwrap();
            sleep(Duration::from_millis(500));
            let view = view_of(window, "msedge".into()).unwrap();
            assert!(names_page(name, &view.tab_order(None).unwrap().1), "{name}");
            assert!(
                view.listing().contains(&format!("Obsah {name}")),
                "{}",
                view.listing()
            );
        }
    }

    /// Potřebuje otevřenou zkušební stránku a hýbe myší, proto jen na vyžádání:
    /// `LUNA_STRANKA=1 cargo test page_is_read_and_used -- --ignored`
    #[test]
    #[ignore = "hýbe myší"]
    fn page_is_read_and_used() {
        let window = crate::closing::find_window("Luna zkouska").expect("stránka není otevřená");
        let window = window as isize;
        let app = app_of(window).unwrap();
        let look = || {
            sleep(Duration::from_millis(700));
            view_of(window, app.clone()).unwrap()
        };
        let find = |v: &View, name: &str| match v.find(name, |k| k != Kind::Text) {
            Found::One(i) => i,
            other => panic!("{name}: {other:?}\n{}", v.listing()),
        };
        let view = look();
        println!("{}", view.listing());
        assert!(!view.listing().contains("tajneheslo"));
        click(&view, find(&view, "přidat do košíku")).unwrap();
        let view = look();
        assert!(view.listing().contains("V košíku: 1"), "{}", view.listing());
        write(Some((&view, find(&view, "hledat"))), "Žluťoučký stůl 100 %").unwrap();
        let view = look();
        assert!(
            view.listing().contains("Žluťoučký stůl 100 %"),
            "{}",
            view.listing()
        );
        assert!(write(Some((&view, find(&view, "heslo"))), "x").is_err());
        // Číslo karty se neukáže a nepřepíše ani pod nevinným názvem.
        assert!(!view.listing().contains("4111"));
        assert!(write(Some((&view, find(&view, "platba"))), "x").is_err());
        assert!(write(Some((&view, find(&view, "security code"))), "x").is_err());
        assert!(crate::screen::is_private_field(&focused().unwrap()));
        click(&view, find(&view, "hledat")).unwrap();
        assert!(crate::screen::is_search(&focused().unwrap()));
        let far = find(&view, "úplně dole");
        assert!(!view.elements[far].visible);
        click(&view, far).unwrap();
        assert!(look().listing().contains("Dole kliknuto"));
        println!("{}", look().aloud());
    }

    /// Pole v okně „Luna zkouska“ vepředu se přepíše a nadiktuje se do něj.
    #[test]
    #[ignore = "píše do okna vepředu"]
    fn field_is_edited_and_dictated() {
        let ours = || {
            let mut title = [0u16; 200];
            // SAFETY: délka odpovídá poli.
            let length = unsafe {
                GetWindowTextW(
                    GetForegroundWindow(),
                    title.as_mut_ptr(),
                    title.len() as i32,
                )
            };
            String::from_utf16_lossy(&title[..length.max(0) as usize]).contains("Luna zkouska")
        };
        let waited = (0..50).any(|_| {
            sleep(Duration::from_millis(200));
            ours()
        });
        assert!(waited, "zkušební okno není vepředu");
        sleep(Duration::from_secs(1));
        let kept = crate::clipboard::read().unwrap_or_default();
        let result = std::panic::catch_unwind(|| {
            let all = || {
                assert!(ours());
                selected(true).unwrap().expect("text není vidět")
            };
            let was = all();
            assert!(
                was.editable && was.text.contains("tak uz to poslete"),
                "{was:?}"
            );
            replace(&was, "Pošlete to, prosím.").unwrap();
            assert!(replace(&was, "podruhé").is_err());
            sleep(Duration::from_millis(300));
            assert_eq!(all().text.trim_end(), "Pošlete to, prosím.");
            let key = |key: u16| {
                assert!(ours());
                crate::window::press(&[VK_CONTROL, key]);
                sleep(Duration::from_millis(300));
            };
            // Ctrl+End zruší označení.
            key(0x23);
            assert_eq!(selected(false).unwrap(), None);
            let window = dictate("\nŽluťoučký kůň.", 0, None).unwrap();
            dictate(" Navíc", 0, None).unwrap();
            dictate("", 6, Some(window)).unwrap();
            assert!(dictate("", 1, Some(window + 1)).is_err());
            sleep(Duration::from_millis(500));
            assert_eq!(all().text.trim_end(), "Pošlete to, prosím.\nŽluťoučký kůň.");
            key(0x23);
            assert!(text_in(window).unwrap().unwrap().contains("Žluťoučký"));
        });
        let _ = crate::clipboard::write(&kept);
        assert!(result.is_ok());
    }
}
