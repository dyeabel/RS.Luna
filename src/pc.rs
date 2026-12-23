//! Co Jarvis ví o počítači, na kterém běží: vybavení, místo na discích a co je otevřené.

use anyhow::Result;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
use windows_sys::Win32::{
    Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW},
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
};

const FIXED: u32 = 3;
const GB: f64 = (1u64 << 30) as f64;

pub struct Disk {
    pub letter: char,
    pub free: u64,
    pub total: u64,
}

impl Disk {
    pub fn percent_free(&self) -> u64 {
        self.free * 100 / self.total.max(1)
    }
}

/// Pevné disky. Síťové by při výpadku sítě zdržely.
pub fn disks() -> Vec<Disk> {
    // SAFETY: funkce jen čtou, cesty končí nulou a výstupy mají správný typ.
    unsafe {
        let present = GetLogicalDrives();
        (0..26u8)
            .filter(|i| present & (1 << i) != 0)
            .filter_map(|i| {
                let letter = char::from(b'A' + i);
                let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
                let (mut free, mut total) = (0u64, 0u64);
                (GetDriveTypeW(root.as_ptr()) == FIXED
                    && GetDiskFreeSpaceExW(
                        root.as_ptr(),
                        &mut free,
                        &mut total,
                        std::ptr::null_mut(),
                    ) != 0
                    && total > 0)
                    .then_some(Disk {
                        letter,
                        free,
                        total,
                    })
            })
            .collect()
    }
}

pub fn disks_spoken() -> String {
    let list: Vec<_> = disks()
        .iter()
        .map(|d| {
            format!(
                "na disku {} je volných {:.0} z {:.0} gigabajtů",
                d.letter,
                d.free as f64 / GB,
                d.total as f64 / GB
            )
        })
        .collect();
    let mut text = list.join(", ");
    if let Some(first) = text.get(..1) {
        text = first.to_uppercase() + &text[1..];
    }
    text + "."
}

fn graphics() -> Vec<String> {
    let mut found = Vec::new();
    for i in 0.. {
        // SAFETY: struktura je obyčejná data a má vyplněnou velikost.
        let mut device: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        // SAFETY: viz výše.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut device, 0) } == 0 {
            break;
        }
        let length = device.DeviceString.iter().position(|c| *c == 0);
        let name = String::from_utf16_lossy(&device.DeviceString[..length.unwrap_or(0)]);
        if !name.is_empty() && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

pub fn hardware() -> Result<String> {
    let what = RefreshKind::nothing()
        .with_cpu(CpuRefreshKind::nothing())
        .with_memory(MemoryRefreshKind::nothing().with_ram());
    let system = System::new_with_specifics(what)?;
    let cpu = system.cpus().first().map_or("", |c| c.brand().trim());
    Ok(format!(
        "Procesor {cpu}, paměť {:.0} gigabajtů, grafika {}, systém {}.",
        system.total_memory() as f64 / GB,
        graphics().join(" a "),
        System::long_os_version().unwrap_or_else(|_| "Windows".into()),
    ))
}

/// Programy s otevřeným oknem, navrchu ten v popředí.
///
/// Titulky oken sem schválně nepatří: prozradily by otevřenou stránku nebo dokument
/// a výsledek může dostat i Claude.
pub fn windows_spoken() -> String {
    let programs = crate::closing::open_programs();
    match programs.len() {
        0 => "Otevřené okno nevidím žádné.".into(),
        1..=8 => format!("Otevřené máte: {}.", programs.join(", ")),
        n => format!(
            "Otevřených programů je {n}, navrchu {}.",
            programs[..6].join(", ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_is_described() {
        let disks = disks();
        assert!(disks.iter().any(|d| d.letter == 'C' && d.total > d.free));
        assert!(disks_spoken().starts_with("Na disku"));
        let hardware = hardware().unwrap();
        assert!(!hardware.contains("Procesor ,"), "{hardware}");
        // Na sestavovacím stroji nemusí být žádné okno.
        assert!(!windows_spoken().is_empty());
    }
}
