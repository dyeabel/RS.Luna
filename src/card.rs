//! Volná paměť grafické karty. Umí to jen ovladač NVIDIA, jinde se vrátí `None`.

/// Kolik bajtů paměti karty je volných.
#[cfg(windows)]
pub fn free() -> Option<u64> {
    use std::{ffi::c_void, ptr::null_mut, sync::OnceLock};
    use windows_sys::{
        Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        },
        core::PCSTR,
    };

    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        total: u64,
        free: u64,
        used: u64,
    }
    type Init = unsafe extern "C" fn() -> i32;
    type Handle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
    type Info = unsafe extern "C" fn(*mut c_void, *mut Memory) -> i32;

    /// Funkce na dotaz a karta, které se ptát. Ovladač se načte jen jednou.
    static CARD: OnceLock<Option<(Info, usize)>> = OnceLock::new();
    let (info, card) = (*CARD.get_or_init(|| {
        let name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
        // SAFETY: knihovna je z System32 a zůstává načtená do konce programu. Podpisy funkcí
        // odpovídají nvml.h, ukazatele platí po dobu volání.
        unsafe {
            let library = LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let find = |name: &'static [u8]| GetProcAddress(library, name.as_ptr() as PCSTR);
            let init: Init = std::mem::transmute(find(b"nvmlInit_v2\0")?);
            let handle: Handle = std::mem::transmute(find(b"nvmlDeviceGetHandleByIndex_v2\0")?);
            let info: Info = std::mem::transmute(find(b"nvmlDeviceGetMemoryInfo\0")?);
            let mut card = null_mut();
            (init() == 0 && handle(0, &mut card) == 0).then_some((info, card as usize))
        }
    }))?;
    let mut memory = Memory::default();
    // SAFETY: karta je platná, dokud je knihovna načtená, a struktura má tvar nvmlMemory_t.
    (unsafe { info(card as *mut c_void, &mut memory) } == 0).then_some(memory.free)
}

#[cfg(not(windows))]
pub fn free() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "vypíše volnou paměť karty tohoto počítače"]
    fn free_memory_is_known() {
        println!("volno: {} MB", super::free().unwrap() >> 20);
    }
}
