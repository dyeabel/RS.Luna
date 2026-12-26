//! Co Luna ví o počítači, na kterém běží: vybavení, místo na discích a co je otevřené.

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

/// Grafická karta a její vlastní paměť, ta největší v počítači.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub name: String,
    pub memory: u64,
}

/// Paměť karty zapisuje do registru ovladač každého výrobce.
pub fn card() -> Option<Card> {
    const CARDS: &str =
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let read = |i: u32| {
        let key = format!(r"{CARDS}\{i:04}");
        let memory = machine_value(&key, "HardwareInformation.qwMemorySize")?;
        let name = machine_value(&key, "DriverDesc")?;
        let name: Vec<u16> = name
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .take_while(|c| *c != 0)
            .collect();
        Some(Card {
            name: String::from_utf16_lossy(&name),
            memory: u64::from_le_bytes(memory.get(..8)?.try_into().ok()?),
        })
    };
    (0..16).filter_map(read).max_by_key(|c| c.memory)
}

fn machine_value(key: &str, name: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_ANY, RegGetValueW};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let mut data = vec![0u8; 512];
    let mut size = data.len() as u32;
    // SAFETY: názvy jsou ukončené nulou a zapíše se nejvýš velikost pole.
    let code = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_ANY,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    data.truncate(size as usize);
    (code == 0).then_some(data)
}

/// Je disk rychlý, bez otáčejících se ploten? `None`, když to neprozradí.
pub fn is_fast(letter: char) -> Option<bool> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY,
                PropertyStandardQuery, STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty,
            },
        },
    };
    let path: Vec<u16> = format!(r"\\.\{letter}:")
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: disk se otevírá jen na dotaz, vstup i výstup mají správný typ a velikost.
    unsafe {
        let disk = CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if disk == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut query: STORAGE_PROPERTY_QUERY = std::mem::zeroed();
        query.PropertyId = StorageDeviceSeekPenaltyProperty;
        query.QueryType = PropertyStandardQuery;
        let mut found: DEVICE_SEEK_PENALTY_DESCRIPTOR = std::mem::zeroed();
        let mut size = 0;
        let done = DeviceIoControl(
            disk,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of_val(&query) as u32,
            (&raw mut found).cast(),
            size_of_val(&found) as u32,
            &mut size,
            std::ptr::null_mut(),
        );
        CloseHandle(disk);
        (done != 0).then_some(!found.IncursSeekPenalty)
    }
}

/// Kolik má počítač paměti RAM.
pub fn ram() -> u64 {
    let what = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram());
    System::new_with_specifics(what).map_or(0, |s| s.total_memory())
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
