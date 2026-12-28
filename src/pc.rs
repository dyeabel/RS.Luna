//! Co Luna ví o počítači, na kterém běží: vybavení, místo na discích a co je otevřené.

use std::collections::HashMap;

use crate::{reply::Text, say};
use anyhow::Result;
use sysinfo::{
    CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System,
};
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
            say!(
                "na disku {} je volných {:.0} z {:.0} gigabajtů",
                "drive {} has {:.0} of {:.0} gigabytes free",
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
    Ok(say!(
        "Procesor {cpu}, paměť {:.0} gigabajtů, grafika {}, systém {}.",
        "Processor {cpu}, memory {:.0} gigabytes, graphics {}, system {}.",
        system.total_memory() as f64 / GB,
        graphics().join(Text(" a ", " and ").now()),
        System::long_os_version().unwrap_or_else(|_| "Windows".into()),
    ))
}

/// Zátěž počítače v jednu chvíli.
#[derive(Debug, Default, Clone)]
pub struct Load {
    /// Vytížení procesoru v procentech.
    pub cpu: f32,
    pub used: u64,
    pub total: u64,
    /// Proces: jméno programu, procenta celého procesoru a paměť v bajtech.
    pub by_program: Vec<(String, f32, u64)>,
}

/// Vytížení procesu se počítá mezi dvěma vzorky a první vzorek nového procesu základ teprve
/// zakládá, proto jsou tři. Trvá to zlomek vteřiny.
pub fn load() -> Result<Load> {
    let what = ProcessRefreshKind::nothing().with_cpu().with_memory();
    let mut system = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_usage())
            .with_memory(MemoryRefreshKind::nothing().with_ram()),
    )?;
    for _ in 0..2 {
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    }
    system.refresh_cpu_usage();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    // Procesu se počítají jádra, celý počítač je sto procent.
    let cores = system.cpus().len().max(1) as f32;
    let by_program = system
        .processes()
        .iter()
        // Nula je nečinnost systému.
        .filter(|(pid, _)| pid.as_u32() != 0)
        .map(|(_, p)| {
            let name = p.name().to_string_lossy();
            let end = name.len().saturating_sub(4);
            let stem = match name.get(end..) {
                Some(exe) if exe.eq_ignore_ascii_case(".exe") => &name[..end],
                _ => &name,
            };
            let program = crate::closing::program_name(stem);
            (program, p.cpu_usage() / cores, p.memory())
        })
        .collect();
    Ok(Load {
        cpu: system.global_cpu_usage(),
        used: system.used_memory(),
        total: system.total_memory(),
        by_program,
    })
}

/// Program, který zabírá aspoň čtvrtinu procesoru, jinak aspoň čtvrtinu paměti. Procesy
/// jednoho programu se sčítají.
pub fn heaviest(load: &Load) -> Option<String> {
    let mut programs: HashMap<&str, (f32, u64)> = HashMap::new();
    for (name, cpu, memory) in &load.by_program {
        let sum = programs.entry(name).or_default();
        sum.0 += cpu;
        sum.1 += memory;
    }
    let busy = programs.iter().max_by(|a, b| a.1.0.total_cmp(&b.1.0));
    let big = programs.iter().max_by_key(|p| p.1.1);
    busy.filter(|p| p.1.0 >= 25.0)
        .or(big.filter(|p| load.total > 0 && p.1.1 >= load.total.div_ceil(4)))
        .map(|p| p.0.to_string())
}

/// Programy s otevřeným oknem, navrchu ten v popředí.
///
/// Titulky oken sem schválně nepatří: prozradily by otevřenou stránku nebo dokument
/// a výsledek může dostat i Claude.
pub fn windows_spoken() -> String {
    let programs = crate::closing::open_programs();
    match programs.len() {
        0 => say!(
            "Otevřené okno nevidím žádné.",
            "I don't see any open window."
        ),
        1..=8 => say!(
            "Otevřené máte: {}.",
            "You have open: {}.",
            programs.join(", ")
        ),
        n => say!(
            "Otevřených programů je {n}, navrchu {}.",
            "There are {n} programs open, on top {}.",
            programs[..6].join(", ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_program_is_seen() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let exe = std::env::current_exe().unwrap();
        let own = crate::closing::program_name(&exe.file_stem().unwrap().to_string_lossy());
        let cores = std::thread::available_parallelism().unwrap().get() as f32;
        let stop = AtomicBool::new(false);
        let load = std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        std::hint::spin_loop();
                    }
                });
            }
            let load = load();
            stop.store(true, Ordering::Relaxed);
            load
        })
        .unwrap();
        let programs = load.by_program.iter().filter(|(name, ..)| *name == own);
        let share: f32 = programs.map(|(_, cpu, _)| cpu).sum();
        assert!(share > 50.0 / cores, "{share}");
    }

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
