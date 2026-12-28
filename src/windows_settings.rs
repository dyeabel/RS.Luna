//! Výstup zvuku, jas monitoru a Bluetooth ve Windows.

use crate::{
    matcher::normalize,
    tasks::{self, Hit},
};

/// Připojený výstup zvuku.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub form: Form,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Headphones,
    Speakers,
    Other,
}

/// Jas jednoho monitoru.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    /// Pořadí mezi připojenými.
    pub monitor: usize,
    pub percent: u8,
}

/// Druh výstupu z jednoho slova bez diakritiky, česky i jak ho píšou Windows.
fn form_of(word: &str) -> Option<Form> {
    let is = |starts: &[&str]| starts.iter().any(|s| word.starts_with(s));
    if is(&["sluch", "headphone", "headset"]) {
        return Some(Form::Headphones);
    }
    is(&["reprodukt", "speaker"]).then_some(Form::Speakers)
}

/// Druh výstupu, když jméno neříká nic jiného: „sluchátka“ ano, „sluchátka Arctis“ ne.
pub fn form(said: &str) -> Option<Form> {
    match &normalize(said)[..] {
        [word] => form_of(word),
        _ => None,
    }
}

/// Najde výstup podle druhu, pak podle slov ve jménu.
pub fn pick(said: &str, outputs: &[Output]) -> Hit {
    // Celé jméno, které uživatel vybral z otázky.
    if let Some(at) = outputs.iter().position(|o| o.name == said) {
        return Hit::One(at);
    }
    let (forms, rest): (Vec<String>, Vec<String>) = normalize(said)
        .into_iter()
        .partition(|w| form_of(w).is_some());
    let fits = |output: &Output| {
        let named: Vec<Form> = normalize(&output.name)
            .iter()
            .filter_map(|w| form_of(w))
            .collect();
        let is = |form: Form| output.form == form || named.contains(&form);
        forms.iter().filter_map(|w| form_of(w)).all(is)
    };
    let mut hits: Vec<usize> = (0..outputs.len()).filter(|i| fits(&outputs[*i])).collect();
    if !rest.is_empty() {
        let names: Vec<String> = hits.iter().map(|i| outputs[*i].name.clone()).collect();
        hits = match tasks::pick(&rest.join(" "), &names) {
            Hit::None => Vec::new(),
            Hit::One(at) => vec![hits[at]],
            Hit::Many(all) => all.into_iter().map(|at| hits[at]).collect(),
        };
    }
    match hits[..] {
        [] => Hit::None,
        [only] => Hit::One(only),
        _ => Hit::Many(hits),
    }
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };

    use anyhow::{Context, Result, bail, ensure};
    use windows::{
        Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
        Win32::{
            Foundation::PROPERTYKEY,
            Media::Audio::{
                DEVICE_STATE_ACTIVE, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
                PKEY_AudioEndpoint_FormFactor, eConsole, eMultimedia, eRender,
            },
            System::Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                STGM_READ,
            },
        },
        core::{BSTR, GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR},
    };
    use windows_sys::Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::{HANDLE, LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
    };

    use super::*;
    use crate::{say, tools::Told};

    /// PKEY_Device_FriendlyName
    const NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    /// Přepnutí výchozího výstupu Windows veřejně nenabízejí, volá se objekt, který používá
    /// jejich vlastní nastavení zvuku.
    const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    /// Kolikátá je v tabulce rozhraní funkce `SetDefaultEndpoint`.
    const SET_DEFAULT: usize = 13;

    fn devices() -> Result<IMMDeviceEnumerator> {
        // SAFETY: běžná COM volání, opakovaná inicializace na stejném vlákně nevadí.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Ok(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?)
        }
    }

    fn id(device: &IMMDevice) -> Result<String> {
        // SAFETY: řetězec je ukončený nulou, patří nám a po přečtení se uvolní.
        unsafe {
            let raw = device.GetId()?;
            let id = raw.to_string();
            CoTaskMemFree(Some(raw.0 as *const c_void));
            Ok(id?)
        }
    }

    pub fn outputs() -> Result<Vec<Output>> {
        let mut found = Vec::new();
        // SAFETY: běžná COM volání, ukazatele spravuje knihovna windows.
        unsafe {
            let all = devices()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for at in 0..all.GetCount()? {
                let device = all.Item(at)?;
                let about = device.OpenPropertyStore(STGM_READ)?;
                let name = BSTR::try_from(&about.GetValue(&NAME)?)?;
                let form = about.GetValue(&PKEY_AudioEndpoint_FormFactor)?;
                found.push(Output {
                    id: id(&device)?,
                    name: String::from_utf16_lossy(&name),
                    form: match u32::try_from(&form) {
                        Ok(1) => Form::Speakers,
                        // Sluchátka a sluchátka s mikrofonem.
                        Ok(3 | 5) => Form::Headphones,
                        _ => Form::Other,
                    },
                });
            }
        }
        Ok(found)
    }

    pub fn output() -> Result<String> {
        // SAFETY: běžné COM volání, ukazatel spravuje knihovna windows.
        id(&unsafe { devices()?.GetDefaultAudioEndpoint(eRender, eConsole)? })
    }

    pub fn set_output(wanted: &str) -> Result<()> {
        type SetDefault = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
        devices()?;
        let name = HSTRING::from(wanted);
        // SAFETY: rozhraní vrátil objekt sám, takže tabulka jeho funkcí má pevné pořadí.
        // `config` drží objekt naživu po celou dobu volání.
        unsafe {
            let policy: IUnknown = CoCreateInstance(&POLICY, None, CLSCTX_ALL)?;
            let mut raw = null_mut();
            policy.query(&POLICY_CONFIG, &mut raw).ok()?;
            ensure!(
                !raw.is_null(),
                say!(
                    "Windows přepnutí zvuku nenabízejí",
                    "Windows does not offer switching the sound"
                )
            );
            let config = IUnknown::from_raw(raw);
            let table = *(raw as *const *const *const c_void);
            let set: SetDefault = std::mem::transmute(*table.add(SET_DEFAULT));
            for role in [eConsole, eMultimedia] {
                set(config.as_raw(), PCWSTR(name.as_ptr()), role).ok()?;
            }
        }
        ensure!(
            output()? == wanted,
            say!(
                "výstup zvuku zůstal, jaký byl",
                "the sound output stayed as it was"
            )
        );
        Ok(())
    }

    /// Z rozsahu monitoru na procenta. `None`, když žádný rozsah nemá.
    pub(super) fn to_percent(low: u32, now: u32, high: u32) -> Option<u8> {
        let range = high.checked_sub(low).filter(|r| *r > 0)?;
        let above = now.clamp(low, high) - low;
        Some((f64::from(above) * 100.0 / f64::from(range)).round() as u8)
    }

    pub(super) fn from_percent(low: u32, percent: u8, high: u32) -> u32 {
        let range = f64::from(high.saturating_sub(low));
        low + (range * f64::from(percent) / 100.0).round() as u32
    }

    /// Projde fyzické monitory. Pořadí mají i ty, které jas číst nedovolí.
    fn each_monitor(mut work: impl FnMut(usize, HANDLE)) {
        unsafe extern "system" fn add(
            display: HMONITOR,
            _: HDC,
            _: *mut RECT,
            list: LPARAM,
        ) -> windows_sys::core::BOOL {
            // SAFETY: ukazatel na vektor předává volání níž a po celý výčet platí.
            unsafe { (*(list as *mut Vec<HMONITOR>)).push(display) };
            1
        }
        let mut displays: Vec<HMONITOR> = Vec::new();
        // SAFETY: vektor žije po celou dobu výčtu, ten běží na tomto vlákně.
        unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), &raw mut displays as LPARAM) };
        let mut at = 0;
        for display in displays {
            let mut count = 0;
            // SAFETY: pole má přesně tolik míst, kolik Windows ohlásily, a uvolní se vždy.
            unsafe {
                if GetNumberOfPhysicalMonitorsFromHMONITOR(display, &mut count) == 0 {
                    continue;
                }
                let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
                if GetPhysicalMonitorsFromHMONITOR(display, count, monitors.as_mut_ptr()) != 0 {
                    for (i, monitor) in monitors.iter().enumerate() {
                        work(at + i, monitor.hPhysicalMonitor);
                    }
                    DestroyPhysicalMonitors(count, monitors.as_ptr());
                }
            }
            at += count as usize;
        }
    }

    /// Nejnižší, dnešní a nejvyšší jas, jak je zná monitor.
    fn range(monitor: HANDLE) -> Option<(u32, u32, u32)> {
        let (mut low, mut now, mut high) = (0, 0, 0);
        // SAFETY: ukazatele na místní čísla, monitor je otevřený.
        let read = unsafe { GetMonitorBrightness(monitor, &mut low, &mut now, &mut high) };
        (read != 0).then_some((low, now, high))
    }

    pub fn brightness() -> Result<Vec<Level>> {
        let mut levels = Vec::new();
        each_monitor(|at, monitor| {
            let percent = range(monitor).and_then(|(low, now, high)| to_percent(low, now, high));
            levels.extend(percent.map(|percent| Level {
                monitor: at,
                percent,
            }));
        });
        Ok(levels)
    }

    pub fn set_brightness(levels: &[Level]) -> Result<()> {
        let mut done = 0;
        each_monitor(|at, monitor| {
            let Some(level) = levels.iter().find(|l| l.monitor == at) else {
                return;
            };
            let Some((low, _, high)) = range(monitor) else {
                return;
            };
            let raw = from_percent(low, level.percent, high);
            // SAFETY: monitor je otevřený a hodnota je z jeho rozsahu.
            done += usize::from(unsafe { SetMonitorBrightness(monitor, raw) } != 0);
        });
        if done < levels.len() {
            bail!(say!(
                "monitor změnu jasu nepřijal",
                "the monitor did not accept the brightness change"
            ));
        }
        Ok(())
    }

    fn radio() -> Result<Option<Radio>> {
        // SAFETY: běžná příprava COM na tomto vlákně.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for radio in Radio::GetRadiosAsync()?.join()? {
            if radio.Kind()? == RadioKind::Bluetooth {
                return Ok(Some(radio));
            }
        }
        Ok(None)
    }

    pub fn bluetooth() -> Result<Option<bool>> {
        let Some(radio) = radio()? else {
            return Ok(None);
        };
        Ok(Some(radio.State()? == RadioState::On))
    }

    pub fn set_bluetooth(on: bool) -> Result<()> {
        let radio = radio()?
            .with_context(|| say!("počítač Bluetooth nemá", "the computer has no Bluetooth"))?;
        allowed(Radio::RequestAccessAsync()?.join()?)?;
        let state = if on { RadioState::On } else { RadioState::Off };
        allowed(radio.SetStateAsync(state)?.join()?)
    }

    /// Odmítnutí Windows nehlásí jako chybu, jen jako hodnotu.
    pub fn allowed(status: RadioAccessStatus) -> Result<()> {
        if status != RadioAccessStatus::Allowed {
            bail!(Told(say!(
                "Windows přepnout Bluetooth nedovolily, nic jsem nezměnila.",
                "Windows did not allow switching Bluetooth, I changed nothing."
            )));
        }
        Ok(())
    }
}

#[cfg(all(windows, test))]
mod tests {
    use super::{
        win::{from_percent, to_percent},
        *,
    };
    use crate::{device::Device, tools::Told};
    use windows::Devices::Radios::RadioAccessStatus;

    #[test]
    fn refused_radio_is_an_error() {
        assert!(allowed(RadioAccessStatus::Allowed).is_ok());
        for status in [
            RadioAccessStatus::DeniedByUser,
            RadioAccessStatus::DeniedBySystem,
            RadioAccessStatus::Unspecified,
        ] {
            let problem = allowed(status).unwrap_err();
            assert_eq!(
                problem.downcast_ref::<Told>().unwrap().0,
                "Windows přepnout Bluetooth nedovolily, nic jsem nezměnila." // jen česky: zkouška
            );
        }
    }

    /// Rozsah jasu si určuje monitor, na nule začínat nemusí.
    #[test]
    fn monitor_range_is_percent() {
        for (low, high, raw, percent) in [
            (0, 100, 40, 40),
            (0, 255, 255, 100),
            (20, 120, 20, 0),
            (20, 120, 70, 50),
        ] {
            assert_eq!(to_percent(low, raw, high), Some(percent), "{low}-{high}");
            assert_eq!(from_percent(low, percent, high), raw, "{low}-{high}");
        }
        // Monitor bez rozsahu jas neřídí.
        assert_eq!(to_percent(0, 0, 0), None);
    }

    #[test]
    #[ignore = "čte zařízení počítače"] // jen česky: zkouška
    fn reads_real_devices() {
        let outputs = crate::device::Windows.outputs().unwrap();
        let current = crate::device::Windows.output().unwrap();
        assert!(outputs.iter().any(|o| o.id == current), "{outputs:?}");
        let levels = crate::device::Windows.brightness().unwrap();
        assert!(levels.iter().all(|l| l.percent <= 100), "{levels:?}");
        let bluetooth = crate::device::Windows.bluetooth().unwrap();
        println!("{outputs:#?}\n{levels:?}\nBluetooth: {bluetooth:?}");
    }
}
