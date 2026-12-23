//! Náhradní „hra“: okno, které vypisuje přijaté klávesy se scan kódy.
//! Spuštění: cargo run --example key_probe [sekund]

#[cfg(windows)]
fn main() {
    use std::{io::Write, ptr::null};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    };

    unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let dir = if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
                    "dolů  "
                } else {
                    "nahoru"
                };
                println!(
                    "{dir} scan=0x{:02X} ext={} vk=0x{w:02X}",
                    (l >> 16) & 0xFF,
                    (l >> 24) & 1
                );
                let _ = std::io::stdout().flush();
                0
            }
            WM_DESTROY | WM_TIMER => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(h, msg, w, l) },
        }
    }

    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (class, title) = (wide("JarvisKeyProbe"), wide("Jarvis: testovací okno"));
    // SAFETY: řetězce žijí po celou dobu a okno patří tomuto vláknu.
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: class.as_ptr(),
            hbrBackground: 6 as _,
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            200,
            200,
            420,
            160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            wc.hInstance,
            null(),
        );
        SetForegroundWindow(hwnd);
        if let Some(s) = std::env::args().nth(1).and_then(|s| s.parse::<u32>().ok()) {
            SetTimer(hwnd, 1, s * 1000, None);
        }
        println!(
            "okno připraveno, v popředí: {}",
            GetForegroundWindow() == hwnd
        );
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
