//! Přilinkuje OpenSSL staticky, ať Luna ke spuštění nepotřebuje jejich DLL.

use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/luna.ico");
    println!("cargo:rerun-if-env-changed=OPENSSL_INCLUDE_DIR");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let include = env::var("OPENSSL_INCLUDE_DIR").expect("chybí .cargo/config.toml");
    // Knihovna musí mít stejné běhové prostředí C jako zbytek programu.
    let features = env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default();
    let runtime = if features.split(',').any(|f| f == "crt-static") {
        "MT"
    } else {
        "MD"
    };
    let library =
        Path::new(&include).with_file_name(format!("lib/VC/x64/{runtime}/libcrypto_static.lib"));
    assert!(
        library.is_file(),
        "Chybí {}. Nainstalujte OpenSSL: winget install ShiningLight.OpenSSL.Dev",
        library.display()
    );
    let resource = Path::new(&env::var("OUT_DIR").unwrap()).join("ikona.res");
    fs::write(
        &resource,
        icon_resource(&fs::read("assets/luna.ico").unwrap()),
    )
    .unwrap();
    println!("cargo:rustc-link-arg-bins={}", resource.display());
    // SQLCipher hledá knihovnu pod názvem, který jinak patří k DLL.
    let out = env::var("OUT_DIR").unwrap();
    fs::copy(&library, Path::new(&out).join("libcrypto.lib")).unwrap();
    println!("cargo:rustc-link-search=native={out}");
    for system in ["advapi32", "crypt32", "user32", "ws2_32"] {
        println!("cargo:rustc-link-lib={system}");
    }
}

/// Převede .ico na zdroje Windows (.res), aby soubor programu měl ikonu.
fn icon_resource(ico: &[u8]) -> Vec<u8> {
    const ICON: u16 = 3;
    const GROUP: u16 = 14;
    fn add(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes());
        for number in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0x1010, 0, 0, 0, 0, 0] {
            out.extend(number.to_le_bytes());
        }
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let mut out = Vec::new();
    add(&mut out, 0, 0, &[]);
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for id in 1..=count {
        let entry = 6 + 16 * (id as usize - 1);
        let (length, start) = (number(entry + 8), number(entry + 12));
        add(&mut out, ICON, id, &ico[start..start + length]);
        group.extend(&ico[entry..entry + 12]);
        group.extend(id.to_le_bytes());
    }
    add(&mut out, GROUP, 1, &group);
    out
}
