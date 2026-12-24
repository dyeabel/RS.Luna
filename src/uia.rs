//! Čtení a ovládání oken přes UI Automation, viz [`crate::screen`].

use std::{thread::sleep, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        },
        System::Variant::VARIANT,
        UI::Accessibility::{
            CUIAutomation8, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
            IUIAutomationScrollItemPattern, IUIAutomationSelectionItemPattern,
            IUIAutomationTextPattern, IUIAutomationValuePattern, TreeScope_Subtree,
            UIA_BoundingRectanglePropertyId, UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId,
            UIA_DocumentControlTypeId, UIA_InvokePatternId, UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
            UIA_IsTextPatternAvailablePropertyId, UIA_NamePropertyId, UIA_ScrollItemPatternId,
            UIA_SelectionItemPatternId, UIA_TabItemControlTypeId, UIA_TextPatternId,
            UIA_ToggleToggleStatePropertyId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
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
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
                KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_WHEEL,
                MOUSEINPUT, SendInput, VK_CONTROL,
            },
            WindowsAndMessaging::{
                EnumChildWindows, GA_ROOTOWNER, GetAncestor, GetClassNameW, GetForegroundWindow,
                GetWindowRect, GetWindowThreadProcessId, PostMessageW, SetCursorPos, WM_CHAR,
                WindowFromPoint,
            },
        },
    },
    core::BOOL,
};

use crate::screen::{Element, Kind, View, is_browser, names_page};

/// Obří stránky se dál nečtou.
const MOST: i32 = 3000;

fn kind(id: UIA_CONTROLTYPE_ID) -> Option<Kind> {
    Some(match id.0 {
        50000 | 50031 => Kind::Button,
        50005 => Kind::Link,
        50004 => Kind::Field,
        50002 | 50013 => Kind::Check,
        50003 => Kind::Choice,
        50007 | 50011 | 50024 | 50029 => Kind::Item,
        50019 => Kind::Tab,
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

/// Jméno programu, kterému okno patří.
pub fn app_of(window: isize) -> Result<String> {
    let pid = pid_of(window);
    ensure!(pid != 0, "okno už neexistuje");
    let path = crate::closing::exe_path(pid).context("nevidím, čí je okno vepředu")?;
    let name = path.file_stem().unwrap_or_default();
    Ok(name.to_string_lossy().to_lowercase())
}

pub fn front() -> Result<(isize, String)> {
    // SAFETY: bez parametrů, vrátí okno nebo nulu.
    let window = unsafe { GetForegroundWindow() } as isize;
    ensure!(window != 0, "vepředu není žádné okno");
    Ok((window, app_of(window)?))
}

/// Prvky okna i s ukazateli, aby na ně šlo hned kliknout.
fn elements(window: isize, page: bool) -> Result<Vec<(Element, IUIAutomationElement)>> {
    let uia = automation()?;
    // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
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
        ] {
            request.AddProperty(property)?;
        }
        let mut root = uia.ElementFromHandle(HWND(window as _))?;
        // Z prohlížeče jen stránka. Názvy ostatních karet a adresa jsou soukromé.
        if page {
            let page = uia.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_DocumentControlTypeId.0),
            )?;
            let pages = root.FindAllBuildCache(TreeScope_Subtree, &page, &request)?;
            let shown = (0..pages.Length()?)
                .filter_map(|i| pages.GetElement(i).ok())
                .find(|p| !p.CachedIsOffscreen().is_ok_and(|o| o.as_bool()));
            let Some(page) = shown else {
                return Ok(Vec::new());
            };
            root = page;
        }
        let all =
            root.FindAllBuildCache(TreeScope_Subtree, &uia.ControlViewCondition()?, &request)?;
        let mut found: Vec<(Element, IUIAutomationElement)> = Vec::new();
        for i in 0..all.Length()?.min(MOST) {
            let e = all.GetElement(i)?;
            let Ok(id) = e.CachedControlType() else {
                continue;
            };
            let Some(kind) = kind(id) else {
                continue;
            };
            let name = e.CachedName().map(text_of).unwrap_or_default();
            let secret = e.CachedIsPassword().is_ok_and(|p| p.as_bool());
            let value = if secret {
                String::new()
            } else {
                e.GetCachedPropertyValue(UIA_ValueValuePropertyId)
                    .ok()
                    .and_then(|v| BSTR::try_from(&v).ok())
                    .map(text_of)
                    .unwrap_or_default()
            };
            let checked = e
                .GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId)
                .ok()
                .and_then(|v| i32::try_from(&v).ok())
                == Some(1);
            let area = e.CachedBoundingRectangle().unwrap_or_default();
            let empty = area.right <= area.left || area.bottom <= area.top;
            if (name.trim().is_empty() && kind == Kind::Text) || empty {
                continue;
            }
            // Text uvnitř odkazu nebo nadpisu už zazněl jako jeho název.
            if kind == Kind::Text
                && found
                    .last()
                    .is_some_and(|(last, _)| last.name.contains(name.trim()))
            {
                continue;
            }
            found.push((
                Element {
                    kind,
                    name: name.trim().to_string(),
                    value,
                    secret,
                    visible: !e.CachedIsOffscreen().is_ok_and(|o| o.as_bool()),
                    enabled: e.CachedIsEnabled().is_ok_and(|o| o.as_bool()),
                    checked,
                    at: (
                        i32::midpoint(area.left, area.right),
                        i32::midpoint(area.top, area.bottom),
                    ),
                },
                e,
            ));
        }
        Ok(found)
    }
}

/// Kde je v prohlížeči stránka, bez adresy a ostatních karet: vlevo, nahoře, vpravo, dole.
pub fn page_area(window: isize) -> Result<[i32; 4]> {
    let uia = automation()?;
    // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
    unsafe {
        let page = uia.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_DocumentControlTypeId.0),
        )?;
        let window = uia.ElementFromHandle(HWND(window as _))?;
        // Prohlížeč začne stránku popisovat, až když se někdo zeptá.
        for _ in 0..12 {
            let pages = window.FindAll(TreeScope_Subtree, &page)?;
            let shown = (0..pages.Length()?)
                .filter_map(|i| pages.GetElement(i).ok())
                .find(|p| !p.CurrentIsOffscreen().is_ok_and(|o| o.as_bool()));
            if let Some(shown) = shown {
                let area = shown.CurrentBoundingRectangle()?;
                return Ok([area.left, area.top, area.right, area.bottom]);
            }
            sleep(Duration::from_millis(250));
        }
        bail!("stránku v prohlížeči nevidím")
    }
}

/// Karty prohlížeče, na které se dá přepnout. Karty uvnitř stránky mezi ně nepatří.
fn tabs(window: isize) -> Result<Vec<(String, IUIAutomationSelectionItemPattern)>> {
    let uia = automation()?;
    // SAFETY: běžná COM volání, neplatné okno vrátí chybu.
    unsafe {
        let request = uia.CreateCacheRequest()?;
        request.AddProperty(UIA_NamePropertyId)?;
        request.AddPattern(UIA_SelectionItemPatternId)?;
        let tab = uia.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TabItemControlTypeId.0),
        )?;
        let window = uia.ElementFromHandle(HWND(window as _))?;
        let found = window.FindAllBuildCache(TreeScope_Subtree, &tab, &request)?;
        let walker = uia.ControlViewWalker()?;
        let in_page = |tab: &IUIAutomationElement| {
            let mut at = walker.GetParentElement(tab).ok();
            while let Some(parent) = at {
                if parent.CurrentControlType() == Ok(UIA_DocumentControlTypeId) {
                    return true;
                }
                at = walker.GetParentElement(&parent).ok();
            }
            false
        };
        Ok((0..found.Length()?.min(200))
            .filter_map(|i| found.GetElement(i).ok())
            .filter(|tab| !in_page(tab))
            .filter_map(|tab| {
                let name = tab.CachedName().map(text_of).ok()?;
                let pick = tab.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok()?;
                Some((name, pick))
            })
            .collect())
    }
}

/// Dá dopředu prohlížeč, případně i kartu s danou stránkou. `false`, když otevřená není.
pub fn browser(page: Option<&str>) -> Result<bool> {
    let open: Vec<_> = crate::closing::on_taskbar()
        .into_iter()
        .filter(|w| is_browser(&w.app))
        .collect();
    let first = open.first().context("žádný prohlížeč není otevřený")?;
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
                let (_, pick) = tabs.into_iter().find(|(name, _)| names_page(page, name))?;
                Some((w.window, pick))
            });
            let Some((window, pick)) = tab else {
                return Ok(false);
            };
            // SAFETY: běžné COM volání nad živým prvkem.
            unsafe { pick.Select()? };
            window
        }
    };
    crate::window::bring(window as _)?;
    sleep(Duration::from_millis(400));
    Ok(true)
}

/// Přečte okno vepředu.
pub fn view() -> Result<View> {
    let (window, app) = front()?;
    crate::screen::check_app(&app, false)?;
    view_of(window, app)
}

fn view_of(window: isize, app: String) -> Result<View> {
    let mut found = elements(window, is_browser(&app))?;
    // Prohlížeč začne stránku popisovat, až když se někdo zeptá.
    for _ in 0..12 {
        if !is_browser(&app) || found.len() > 3 {
            break;
        }
        sleep(Duration::from_millis(250));
        found = elements(window, is_browser(&app))?;
    }
    Ok(View {
        window,
        app,
        elements: found.into_iter().map(|(e, _)| e).collect(),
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
        "Windows vstup odmítl, okno možná běží jako správce"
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
    // SAFETY: funkce jen čtou, neplatné okno vrátí nulu.
    unsafe {
        let there = WindowFromPoint(Point { x, y });
        !there.is_null()
            && GetAncestor(there, GA_ROOTOWNER) == GetAncestor(window as _, GA_ROOTOWNER)
    }
}

/// Klikne na prvek z pohledu. Najde ho znovu, stránka se mezitím mohla změnit.
pub fn click(view: &View, index: usize) -> Result<()> {
    let wanted = view.elements.get(index).context("takový prvek tu není")?;
    ensure!(app_of(view.window)? == view.app, "okno se mezitím změnilo");
    if crate::window::bring(view.window as _)? {
        sleep(Duration::from_millis(250));
    }
    let same = |e: &Element| e.kind == wanted.kind && e.name == wanted.name;
    // Kolikátý stejně pojmenovaný to byl, třeba druhé „Přidat do košíku“.
    let order = view.elements[..index].iter().filter(|e| same(e)).count();
    let total = view.elements.iter().filter(|e| same(e)).count();
    let now = elements(view.window, is_browser(&view.app))?;
    let mut alike: Vec<_> = now.into_iter().filter(|(e, _)| same(e)).collect();
    if alike.len() != total {
        bail!("stránka se mezitím změnila, podívám se znovu");
    }
    let (found, element) = alike.swap_remove(order);
    ensure!(found.enabled, "ten prvek teď nejde použít");
    // SAFETY: běžná COM volání nad živým prvkem.
    let at = unsafe {
        if !found.visible
            && let Ok(scroll) = element
                .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
        {
            scroll.ScrollIntoView()?;
            sleep(Duration::from_millis(350));
        }
        let mut point = POINT::default();
        match element.GetClickablePoint(&mut point) {
            Ok(ok) if ok.as_bool() => (point.x, point.y),
            _ => {
                let area = element.CurrentBoundingRectangle()?;
                (
                    i32::midpoint(area.left, area.right),
                    i32::midpoint(area.top, area.bottom),
                )
            }
        }
    };
    press_mouse(view.window, at, false)
}

fn press_mouse(window: isize, at: (i32, i32), double: bool) -> Result<()> {
    ensure!(belongs(window, at), "to místo zakrývá jiné okno");
    // SAFETY: jen posune kurzor.
    unsafe { SetCursorPos(at.0, at.1) };
    // Stránky reagují i na najetí myší, třeba rozbalením nabídky.
    sleep(Duration::from_millis(80));
    for _ in 0..=u8::from(double) {
        send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0), mouse(MOUSEEVENTF_LEFTUP, 0)])?;
        sleep(Duration::from_millis(60));
    }
    Ok(())
}

/// Klikne na místo na obrazovce, které patří danému oknu.
pub fn click_at(window: isize, at: (i32, i32), double: bool) -> Result<()> {
    automation()?;
    if crate::window::bring(window as _)? {
        sleep(Duration::from_millis(250));
    }
    press_mouse(window, at, double)
}

/// Pojmenovaný prvek na místě obrazovky, i když klik zachytí až jeho popisek nebo ikona.
pub fn element_at(window: isize, (x, y): (i32, i32)) -> Result<Element> {
    ensure!(belongs(window, (x, y)), "to místo zakrývá jiné okno");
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
                    value: String::new(),
                    secret: e.CurrentIsPassword().is_ok_and(|p| p.as_bool()),
                    visible: true,
                    enabled: e.CurrentIsEnabled().is_ok_and(|p| p.as_bool()),
                    checked: false,
                    at: (x, y),
                });
            }
            e = walker.GetParentElement(&e)?;
        }
    }
    bail!("na tom místě není nic pojmenovaného")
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
        ensure!(page.is_err(), "tohle okno je stránka, ne dialog");
    }
    let all = elements(window, false)?;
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
        let field = crate::dialog::file_name(&elements).context("pole na jméno tu není")?;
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
    let index = choose(&elements).context("dialog se mezitím změnil")?;
    // SAFETY: běžná COM volání nad živým prvkem.
    unsafe {
        handles[index]
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .context("tlačítko nejde stisknout")?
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
            checked: false,
            at: (0, 0),
        })
    }
}

/// Napíše text tam, kde je kurzor, nebo do pole z pohledu.
pub fn write(field: Option<(&View, usize)>, text: &str) -> Result<()> {
    if let Some((view, index)) = field {
        click(view, index)?;
        sleep(Duration::from_millis(150));
        if !view.elements[index].value.is_empty() {
            crate::window::press(&[VK_CONTROL, u16::from(b'A')]);
        }
    }
    // Název pole rozhoduje i tady, kurzor může být v čísle karty.
    let focused = focused().context("nevidím, kam bych psal")?;
    ensure!(
        !crate::screen::is_private_field(&focused),
        "hesla a platební údaje nevyplňuji"
    );
    // Konec řádku by mohl zprávu rovnou odeslat.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    type_text(&text, || Ok(()))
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
        ensure!(front == window, "vepředu je mezitím jiné okno");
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
            ensure!(sent != 0, "do terminálu teď psát nejde");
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
            .context("text v terminálu nevidím")?;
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
        ensure!(GetWindowRect(window as _, &mut area) != 0, "okno zmizelo");
        let at = (
            i32::midpoint(area.left, area.right),
            i32::midpoint(area.top, area.bottom),
        );
        ensure!(belongs(window, at), "okno zakrývá jiné");
        SetCursorPos(at.0, at.1);
    }
    send(&[mouse(MOUSEEVENTF_WHEEL, steps * 120)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Found;

    #[test]
    #[ignore = "čte karty otevřeného prohlížeče, vypíše jen počty"]
    fn browser_tabs_are_found() {
        for w in crate::closing::on_taskbar()
            .iter()
            .filter(|w| is_browser(&w.app))
        {
            let start = std::time::Instant::now();
            let tabs = tabs(w.window).unwrap();
            let named = tabs.iter().filter(|(n, _)| !n.trim().is_empty()).count();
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

    /// Potřebuje otevřenou zkušební stránku a hýbe myší, proto jen na vyžádání:
    /// `JARVIS_STRANKA=1 cargo test page_is_read_and_used -- --ignored`
    #[test]
    #[ignore = "hýbe myší"]
    fn page_is_read_and_used() {
        let window = crate::closing::find_window("Jarvis zkouska").expect("stránka není otevřená");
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
        assert!(!view.listing().to_lowercase().contains("adresní řádek"));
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
}
