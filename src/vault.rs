//! Klíč k databázi. V souboru leží zašifrovaný účtem Windows, jinde nebo pod jiným účtem ho
//! nahradí záchranný klíč, který si uživatel opíše.

use std::{fmt, path::Path};

use anyhow::{Context, Result, ensure};

/// Název souboru s klíčem vedle databáze i v záloze.
pub const FILE: &str = "jarvis.klic";

#[derive(Clone, PartialEq)]
pub struct Key([u8; 32]);

/// Do výpisu ani do chyb klíč nepatří.
impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(…)")
    }
}

impl Key {
    pub fn random() -> Result<Self> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes)
            .map_err(|e| anyhow::anyhow!(crate::say!("náhodný klíč: {e}", "random key: {e}")))?;
        Ok(Self(bytes))
    }

    /// Klíč ze souboru, `None` když soubor není.
    pub fn load(path: &Path) -> Result<Option<Self>> {
        let sealed = match std::fs::read(path) {
            Ok(sealed) => sealed,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(e).with_context(|| crate::say!("klíč {}", "key {}", path.display()));
            }
        };
        let bytes = dpapi(&sealed, false).with_context(|| {
            crate::say!(
                "Klíč {} patří jinému účtu Windows. Zadejte záchranný klíč příkazem „luna klic“", "The key {} belongs to another Windows account. Enter the recovery key with the command “luna klic”",
                path.display()
            )
        })?;
        let bytes = bytes.try_into().ok().context(crate::say!(
            "klíč má špatnou délku",
            "the key has the wrong length"
        ))?;
        Ok(Some(Self(bytes)))
    }

    /// Uloží klíč tak, aby ho přečetl jen tento účet Windows.
    pub fn save(&self, path: &Path) -> Result<()> {
        let new = path.with_extension("tmp");
        std::fs::write(&new, dpapi(&self.0, true)?)?;
        std::fs::rename(new, path).with_context(|| crate::say!("klíč {}", "key {}", path.display()))
    }

    /// Záchranný klíč opsaný člověkem. Mezery, pomlčky a velikost písmen nevadí.
    pub fn parse(text: &str) -> Result<Self> {
        let digits: Vec<u8> = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()
            .context(crate::say!(
                "záchranný klíč má jen číslice a písmena a až f",
                "the recovery key has only digits and the letters a to f"
            ))?;
        ensure!(
            digits.len() == 64,
            crate::say!(
                "záchranný klíč má 16 skupin po 4 znacích",
                "the recovery key has 16 groups of 4 characters"
            )
        );
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
            *byte = pair[0] << 4 | pair[1];
        }
        Ok(Self(bytes))
    }

    /// Záchranný klíč k opsání: 16 skupin po 4 znacích.
    pub fn rescue(&self) -> String {
        let groups: Vec<String> = self
            .0
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[a, b]| format!("{a:02x}{b:02x}"))
            .collect();
        groups.join("-")
    }

    /// Zápis pro `PRAGMA key` a `ATTACH … KEY`. Náhodný klíč se už z hesla neodvozuje.
    pub(crate) fn sql(&self) -> String {
        format!("\"x'{}'\"", self.rescue().replace('-', ""))
    }
}

/// Zašifruje nebo rozšifruje data klíčem přihlášeného účtu Windows.
#[cfg(windows)]
fn dpapi(data: &[u8], seal: bool) -> std::io::Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let quiet = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: vstup se jen čte a oba bloky přežijí volání. Výstup přidělí Windows a po
    // zkopírování se uvolní.
    unsafe {
        let done = if seal {
            CryptProtectData(&input, null(), null(), null(), null(), quiet, &mut output)
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                quiet,
                &mut output,
            )
        };
        if done == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(not(windows))]
fn dpapi(_: &[u8], _: bool) -> std::io::Result<Vec<u8>> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_sealed_and_can_be_typed_back() {
        let key = Key::random().unwrap();
        let path = std::env::temp_dir().join(format!("luna-klic-{}", std::process::id()));
        assert!(Key::load(&path).unwrap().is_none());
        key.save(&path).unwrap();
        assert!(Key::load(&path).unwrap() == Some(key.clone()));
        let sealed = std::fs::read(&path).unwrap();
        assert!(!sealed.windows(32).any(|w| w == key.0));
        std::fs::write(&path, b"cizi").unwrap();
        assert!(Key::load(&path).is_err());
        std::fs::remove_file(path).unwrap();

        let typed = key.rescue().to_uppercase().replace('-', " ");
        assert!(Key::parse(&typed).unwrap() == key);
        assert!(Key::parse("12ab").is_err());
        assert!(Key::parse("zz").is_err());
        assert!(!format!("{key:?}").contains(&key.rescue()[..4]));
    }
}
