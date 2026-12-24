//! Přilinkuje OpenSSL staticky, ať Jarvis ke spuštění nepotřebuje jeho DLL.

use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=OPENSSL_INCLUDE_DIR");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let include = env::var("OPENSSL_INCLUDE_DIR").expect("chybí .cargo/config.toml");
    let library = Path::new(&include).with_file_name("lib/VC/x64/MD/libcrypto_static.lib");
    assert!(
        library.is_file(),
        "Chybí {}. Nainstalujte OpenSSL: winget install ShiningLight.OpenSSL.Dev",
        library.display()
    );
    // SQLCipher hledá knihovnu pod názvem, který jinak patří k DLL.
    let out = env::var("OUT_DIR").unwrap();
    fs::copy(&library, Path::new(&out).join("libcrypto.lib")).unwrap();
    println!("cargo:rustc-link-search=native={out}");
    for system in ["advapi32", "crypt32", "user32", "ws2_32"] {
        println!("cargo:rustc-link-lib={system}");
    }
}
