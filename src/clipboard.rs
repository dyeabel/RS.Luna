//! Práce s textem ve schránce nebo označeným v okně: shrnout, přeložit, opravit.

use crate::matcher::{is_negated, normalize};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    /// Přečíst text tak, jak je.
    Read,
    /// Odpověď nahlas.
    Say,
    /// Nový text zpátky do schránky.
    Replace,
}

/// Kde text je.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Source {
    Clipboard,
    /// Označený v okně vepředu.
    Selection,
    /// Celé pole, do kterého uživatel píše.
    Field,
    /// Uživatel místo neřekl: co je označené, jinak schránka.
    Here,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Job {
    pub source: Source,
    pub outcome: Outcome,
}

impl Job {
    /// Kolik znaků zvládne místní model. Výsledek překladu je stejně dlouhý jako vstup
    /// a obojí se musí vejít do jeho paměti.
    pub fn limit(self) -> usize {
        match self.outcome {
            Outcome::Replace => 3500,
            Outcome::Say => 7000,
            Outcome::Read => 1500,
        }
    }
}

/// Text označený v okně.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    pub window: isize,
    pub text: String,
    /// Jde ho tam přepsat?
    pub editable: bool,
}

/// `fresh` = v rozhovoru zatím nic nezaznělo, takže „shrň to“ nemůže mluvit o odpovědi.
pub fn job(text: &str, fresh: bool) -> Option<Job> {
    let words = normalize(text);
    if words.len() > 25 || is_negated(text) {
        return None;
    }
    // „Opravdu“ není „oprav“.
    let starts = |list: &[&str]| {
        words
            .iter()
            .any(|w| !w.starts_with("opravd") && list.iter().any(|s| w.starts_with(s)))
    };
    let selection = starts(&["oznacen", "vibran"]);
    let clipboard = starts(&["schrank", "schranc", "zkopirov"]);
    // „Oprav, co jsem napsal“
    let typed = !selection
        && !clipboard
        && (words.windows(2).any(|w| {
            w[0] == "jsem"
                && ["napsal", "nadiktoval", "psal"]
                    .iter()
                    .any(|s| w[1].starts_with(s))
        }) || words.windows(2).any(|w| {
            ["v", "tom"].contains(&w[0].as_str()) && ["poli", "policku"].contains(&w[1].as_str())
        }));
    let named = selection || clipboard || typed;
    // Bez zmínky o schránce jen jasný rozkaz, „kdy mi to opraví“ schránku přepsat nesmí.
    let order = words
        .iter()
        .find(|w| !["luno", "luna", "prosim", "muzes", "mi"].contains(&w.as_str()));
    let bare = fresh
        && words.len() <= 6
        && words.iter().any(|w| w == "to" || w == "tohle")
        && order.is_some_and(|w| {
            [
                "shrn",
                "preloz",
                "prelozit",
                "oprav",
                "opravit",
                "uprav",
                "prepis",
                "zkrat",
                "vilepsi",
                "visvetli",
                "visvetlit",
                "shrnout",
                "prepsat",
                "upravit",
                "zkratit",
                "vilepsit",
                "zjednodus",
                "rozved",
            ]
            .contains(&w.as_str())
        });
    if !named && !bare {
        return None;
    }
    let outcome = if starts(&[
        "preloz",
        "prelozi",
        "oprav",
        "uprav",
        "prepis",
        "prepsa",
        "zkrat",
        "vilepsi",
        "zjednodus",
        "rozved",
    ]) || (named && starts(&["odpove", "odepis", "formaln", "zdvoril"]))
    {
        Outcome::Replace
    } else if starts(&["shrn", "visvetl"]) || (named && starts(&["cem", "znamen", "rika"])) {
        Outcome::Say
    } else if named && starts(&["prect", "co"]) && words.len() <= 7 {
        Outcome::Read
    } else {
        return None;
    };
    let source = match () {
        () if selection => Source::Selection,
        () if clipboard => Source::Clipboard,
        // Mluvit o tom, co kdo napsal, jde i bez okna.
        () if typed && outcome != Outcome::Replace => return None,
        () if typed => Source::Field,
        () => Source::Here,
    };
    Some(Job { source, outcome })
}

#[cfg(windows)]
mod win {
    use std::{ptr, thread::sleep, time::Duration};

    use crate::say;
    use anyhow::{Context, Result, bail, ensure};
    use windows_sys::{
        Win32::{
            Foundation::GlobalFree,
            System::{
                DataExchange::{
                    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                    SetClipboardData,
                },
                Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            },
            UI::Input::KeyboardAndMouse::VK_CONTROL,
        },
        w,
    };

    /// Text ve formátu UTF-16.
    const TEXT: u32 = 13;

    pub struct Open;

    impl Open {
        pub fn new() -> Result<Self> {
            // Schránku může mít na okamžik otevřenou jiný program.
            for _ in 0..10 {
                // SAFETY: bez okna patří otevření tomuto vláknu, zavře ho `drop`.
                if unsafe { OpenClipboard(ptr::null_mut()) } != 0 {
                    return Ok(Self);
                }
                sleep(Duration::from_millis(30));
            }
            bail!(say!(
                "schránku teď používá jiný program",
                "another program is using the clipboard right now"
            ))
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: otevřelo ji toto vlákno.
            unsafe { CloseClipboard() };
        }
    }

    /// Otevře schránku ke čtení, pokud v ní není nic tajného.
    pub fn open() -> Result<Open> {
        let open = Open::new()?;
        // Správci hesel tak značí, co nemají jiné programy číst.
        for name in [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("Clipboard Viewer Ignore"),
        ] {
            // SAFETY: jméno je řetězec ukončený nulou.
            let hidden = unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(name)) };
            ensure!(
                hidden == 0,
                say!(
                    "ve schránce je heslo nebo jiný chráněný údaj, ten nečtu",
                    "the clipboard holds a password or other protected data, I don’t read that"
                )
            );
        }
        Ok(open)
    }

    /// Prázdný text, když ve schránce žádný není.
    pub fn read() -> Result<String> {
        let _open = open()?;
        // SAFETY: paměť patří schránce a je platná, dokud je otevřená. Čte se nejvýš
        // její skutečná velikost.
        unsafe {
            let handle = GetClipboardData(TEXT);
            if handle.is_null() {
                return Ok(String::new());
            }
            let data = GlobalLock(handle).cast::<u16>();
            if data.is_null() {
                return Ok(String::new());
            }
            let all = std::slice::from_raw_parts(data, GlobalSize(handle) / 2);
            let end = all.iter().position(|c| *c == 0).unwrap_or(all.len());
            let text = String::from_utf16_lossy(&all[..end]);
            GlobalUnlock(handle);
            Ok(text)
        }
    }

    pub fn write(text: &str) -> Result<()> {
        let data: Vec<u16> = text
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .encode_utf16()
            .chain([0])
            .collect();
        let _open = Open::new()?;
        // SAFETY: přidělená paměť má velikost dat a po úspěchu patří schránce.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
            ensure!(
                !memory.is_null(),
                say!(
                    "na text nezbyla paměť",
                    "there is no memory left for the text"
                )
            );
            let target = GlobalLock(memory).cast::<u16>();
            if target.is_null() {
                GlobalFree(memory);
                bail!(say!(
                    "na text nezbyla paměť",
                    "there is no memory left for the text"
                ));
            }
            ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
            GlobalUnlock(memory);
            EmptyClipboard();
            if SetClipboardData(TEXT, memory).is_null() {
                GlobalFree(memory);
                bail!(say!(
                    "do schránky se nepodařilo zapsat",
                    "writing to the clipboard failed"
                ));
            }
        }
        Ok(())
    }

    /// Bez hlavičky souboru, jak obrázek chtějí starší programy.
    const DIB: u32 = 8;

    /// Obrázek PNG tak, aby ho vzaly nové i starší programy.
    pub fn write_picture(png: &[u8]) -> Result<()> {
        let map = tiny_skia::Pixmap::decode_png(png)
            .with_context(|| say!("obrázek nejde přečíst", "the picture can’t be read"))?;
        let (width, height) = (map.width(), map.height());
        // BITMAPINFOHEADER: velikost, šířka, výška, jedna rovina, 32 bitů, zbytek nuly.
        let mut dib = Vec::new();
        for field in [40, width, height, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            dib.extend_from_slice(&field.to_le_bytes());
        }
        // Řádky jdou odspodu a barvy v pořadí modrá, zelená, červená.
        for row in map.data().chunks_exact(width as usize * 4).rev() {
            for pixel in row.as_chunks::<4>().0 {
                dib.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
        }
        // SAFETY: jméno je řetězec ukončený nulou.
        let own = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        let _open = Open::new()?;
        // SAFETY: schránka je otevřená tímto vláknem.
        unsafe { EmptyClipboard() };
        for (format, data) in [(own, png), (DIB, &dib[..])] {
            // SAFETY: přidělená paměť má velikost dat a po úspěchu patří schránce.
            unsafe {
                let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
                ensure!(
                    !memory.is_null(),
                    say!(
                        "na obrázek nezbyla paměť",
                        "there is no memory left for the picture"
                    )
                );
                let target = GlobalLock(memory).cast::<u8>();
                if target.is_null() {
                    GlobalFree(memory);
                    bail!(say!(
                        "na obrázek nezbyla paměť",
                        "there is no memory left for the picture"
                    ));
                }
                ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
                GlobalUnlock(memory);
                if SetClipboardData(format, memory).is_null() {
                    GlobalFree(memory);
                    bail!(say!(
                        "do schránky se nepodařilo zapsat",
                        "writing to the clipboard failed"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Zkopíruje, co je v okně vepředu označené.
    pub fn copy_selection() -> Result<()> {
        // SAFETY: bez parametrů.
        let number = || unsafe { GetClipboardSequenceNumber() };
        let before = number();
        crate::window::press(&[VK_CONTROL, u16::from(b'C')]);
        for _ in 0..20 {
            sleep(Duration::from_millis(40));
            if number() != before {
                // Program může zapisovat ve víc krocích.
                sleep(Duration::from_millis(60));
                return Ok(());
            }
        }
        bail!(say!(
            "v okně vepředu není nic označené",
            "nothing is selected in the window in front"
        ))
    }

    #[cfg(test)]
    mod tests {
        use windows_sys::Win32::System::StationsAndDesktops::{
            CreateWindowStationW, SetProcessWindowStation,
        };

        use super::*;

        #[test]
        #[ignore = "přepíná stanici oken celého procesu"]
        fn picture_reaches_the_clipboard() {
            // SAFETY: stanice beze jména a s výchozími právy, platí do konce procesu.
            unsafe {
                let station = CreateWindowStationW(ptr::null(), 0, 0x37F, ptr::null());
                assert!(!station.is_null());
                assert!(SetProcessWindowStation(station) != 0);
            }
            let map = tiny_skia::Pixmap::new(3, 2).unwrap();
            write_picture(&map.encode_png().unwrap()).unwrap();
            // SAFETY: jen dotaz na formát.
            assert!(unsafe { IsClipboardFormatAvailable(DIB) } != 0);
        }

        /// Schránka patří stanici oken. S vlastní stanicí se té uživatelovy nedotkne,
        /// platí ale pro celý proces, takže se test pouští samostatně.
        #[test]
        #[ignore = "přepíná stanici oken celého procesu"]
        fn text_survives_the_clipboard() {
            // SAFETY: stanice beze jména a s výchozími právy, platí do konce procesu.
            unsafe {
                let station = CreateWindowStationW(ptr::null(), 0, 0x37F, ptr::null());
                assert!(!station.is_null());
                assert!(SetProcessWindowStation(station) != 0);
            }
            assert_eq!(read().unwrap(), "");
            write("Žluťoučký kůň\nněco €").unwrap();
            assert_eq!(read().unwrap(), "Žluťoučký kůň\r\nněco €");
        }
    }
}

#[cfg(windows)]
pub use win::{copy_selection, open, read, write, write_picture};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_about_the_clipboard_are_recognized() {
        let find = |t: &str, fresh| job(t, fresh).map(|j| (j.source, j.outcome));
        let read = Some((Source::Clipboard, Outcome::Read));
        let say = Some((Source::Clipboard, Outcome::Say));
        let replace = Some((Source::Clipboard, Outcome::Replace));
        let here = |outcome| Some((Source::Here, outcome));
        for (text, want) in [
            ("Přečti mi schránku.", read),
            ("Co mám ve schránce?", read),
            ("Shrň mi, co jsem zkopíroval", say),
            ("O čem je ten text ve schránce", say),
            ("Přelož text ve schránce do angličtiny", replace),
            (
                "Oprav chyby v označeném textu",
                Some((Source::Selection, Outcome::Replace)),
            ),
            (
                "Oprav chyby v tom, co jsem napsal",
                Some((Source::Field, Outcome::Replace)),
            ),
            ("Co jsem napsal včera do poznámek", None),
            (
                "Vysvětli mi označený text",
                Some((Source::Selection, Outcome::Say)),
            ),
            (
                "Napiš zdvořilou odpověď na zprávu, co mám ve schránce",
                replace,
            ),
            ("Neopravuj ten text ve schránce", None),
            ("Shrň mi druhou světovou válku", None),
            ("Kolik stojí schránka na dopisy", None),
        ] {
            assert_eq!(find(text, false), want, "{text}");
        }
        // „To“ je schránka, jen když nemůže jít o předchozí odpověď.
        assert_eq!(
            find("Přelož to do angličtiny", true),
            here(Outcome::Replace)
        );
        assert_eq!(find("Přepiš to slušněji", true), here(Outcome::Replace));
        assert_eq!(find("Přelož to do angličtiny", false), None);
        assert_eq!(find("Shrň to", true), here(Outcome::Say));
        for text in [
            "Zesil to",
            "Je to opravdu pravda?",
            "Kdy mi to opraví?",
            "Opravdu mám text ve schránce?",
        ] {
            assert_eq!(find(text, true), None, "{text}");
        }
    }
}
