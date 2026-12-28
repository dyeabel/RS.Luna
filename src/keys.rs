//! Převod názvů kláves na hardwarové scan kódy.
//!
//! Hry často čtou fyzickou pozici klávesy, ne znak. Názvy proto odpovídají
//! pozicím na americké klávesnici: na českém QWERTZ je `Y` klávesa s popiskem Z.

use anyhow::{Result, bail};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub scan: u16,
    /// Rozšířená klávesa (prefix E0): šipky, pravý Ctrl/Alt, Insert…
    pub extended: bool,
}

impl Key {
    pub fn is_modifier(self) -> bool {
        matches!(self.scan, 0x1D | 0x2A | 0x36 | 0x38)
            || (self.extended && matches!(self.scan, 0x5B | 0x5C))
    }

    /// Jedno číslo, rozšířená klávesa má navíc 0xE000.
    pub fn scan_code(self) -> u16 {
        self.scan | if self.extended { 0xE000 } else { 0 }
    }
}

pub fn parse_key(name: &str) -> Result<Key> {
    let upper = name.trim().to_ascii_uppercase();
    let normal = |scan| Key {
        scan,
        extended: false,
    };
    let ext = |scan| Key {
        scan,
        extended: true,
    };

    const ROWS: [(&str, u16); 4] = [
        ("1234567890", 0x02),
        ("QWERTYUIOP", 0x10),
        ("ASDFGHJKL", 0x1E),
        ("ZXCVBNM", 0x2C),
    ];
    if upper.len() == 1 {
        for (row, first) in ROWS {
            if let Some(i) = row.find(upper.as_str()) {
                return Ok(normal(first + i as u16));
            }
        }
    }
    if let Some(n) = upper
        .strip_prefix("NUM")
        .and_then(|n| n.parse::<usize>().ok())
    {
        const NUMPAD: [u16; 10] = [0x52, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49];
        if let Some(&scan) = NUMPAD.get(n) {
            return Ok(normal(scan));
        }
    }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        match n {
            1..=10 => return Ok(normal(0x3A + n)),
            11 | 12 => return Ok(normal(0x57 + n - 11)),
            13..=23 => return Ok(normal(0x64 + n - 13)),
            24 => return Ok(normal(0x76)),
            _ => {}
        }
    }

    Ok(match upper.as_str() {
        "CTRL" | "LCTRL" => normal(0x1D),
        "RCTRL" => ext(0x1D),
        "SHIFT" | "LSHIFT" => normal(0x2A),
        "RSHIFT" => normal(0x36),
        "ALT" | "LALT" => normal(0x38),
        "RALT" | "ALTGR" => ext(0x38),
        "ESC" | "ESCAPE" => normal(0x01),
        "BACKSPACE" => normal(0x0E),
        "TAB" => normal(0x0F),
        "ENTER" => normal(0x1C),
        "NUMENTER" => ext(0x1C),
        "SPACE" | "MEZERNIK" => normal(0x39),
        "CAPSLOCK" => normal(0x3A),
        "SCROLLLOCK" => normal(0x46),
        "MINUS" => normal(0x0C),
        "EQUALS" => normal(0x0D),
        "LBRACKET" => normal(0x1A),
        "RBRACKET" => normal(0x1B),
        "SEMICOLON" => normal(0x27),
        "APOSTROPHE" => normal(0x28),
        "GRAVE" => normal(0x29),
        "BACKSLASH" => normal(0x2B),
        "COMMA" => normal(0x33),
        "PERIOD" => normal(0x34),
        "SLASH" => normal(0x35),
        "NUMMULTIPLY" => normal(0x37),
        "NUMMINUS" => normal(0x4A),
        "NUMPLUS" => normal(0x4E),
        "NUMPERIOD" => normal(0x53),
        "NUMDIVIDE" => ext(0x35),
        "HOME" => ext(0x47),
        "UP" => ext(0x48),
        "PAGEUP" => ext(0x49),
        "LEFT" => ext(0x4B),
        "RIGHT" => ext(0x4D),
        "END" => ext(0x4F),
        "DOWN" => ext(0x50),
        "PAGEDOWN" => ext(0x51),
        "INSERT" => ext(0x52),
        "DELETE" => ext(0x53),
        _ => bail!(crate::say!(
            "neznámá klávesa „{name}“",
            "unknown key “{name}”"
        )),
    })
}

/// `LCtrl+LShift+S`: libovolně modifikátorů a právě jedna hlavní klávesa na konci.
/// Samotný modifikátor (např. `LAlt`) je také platný.
pub fn parse_chord(text: &str) -> Result<Vec<Key>> {
    let keys = text.split('+').map(parse_key).collect::<Result<Vec<_>>>()?;
    for (i, key) in keys.iter().enumerate() {
        if keys[..i].contains(key) {
            bail!(crate::say!(
                "klávesa se v „{text}“ opakuje",
                "a key repeats in “{text}”"
            ));
        }
        if i + 1 < keys.len() && !key.is_modifier() {
            bail!(crate::say!(
                "v „{text}“ musí být modifikátory před hlavní klávesou",
                "in “{text}” the modifiers must come before the main key"
            ));
        }
    }
    Ok(keys)
}

/// Jak se klávesa jmenuje.
pub fn key_name(key: &str) -> &str {
    match key {
        "RCtrl" => crate::reply::Text("Pravý Ctrl", "Right Ctrl").now(),
        "RShift" => crate::reply::Text("Pravý Shift", "Right Shift").now(),
        "ScrollLock" => "Scroll Lock",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_function_keys() {
        let scan = |n| parse_key(n).unwrap().scan;
        assert_eq!(scan("a"), 0x1E);
        assert_eq!(scan("S"), 0x1F);
        assert_eq!(scan("M"), 0x32);
        assert_eq!(scan("1"), 0x02);
        assert_eq!(scan("0"), 0x0B);
        assert_eq!(scan("F"), 0x21);
        assert_eq!(scan("F1"), 0x3B);
        assert_eq!(scan("F10"), 0x44);
        assert_eq!(scan("F12"), 0x58);
        assert_eq!(scan("F13"), 0x64);
        assert_eq!(scan("Num5"), 0x4C);
    }

    #[test]
    fn extended_keys_differ_from_plain_ones() {
        assert_ne!(parse_key("RCtrl").unwrap(), parse_key("LCtrl").unwrap());
        assert!(parse_key("Up").unwrap().extended);
        assert!(!parse_key("Num8").unwrap().extended);
    }

    #[test]
    fn chords() {
        assert_eq!(parse_chord("LCtrl + S").unwrap().len(), 2);
        assert_eq!(parse_chord("LAlt").unwrap().len(), 1);
        for bad in ["", "S+LCtrl", "LCtrl+LCtrl", "LCtrl+", "Foo", "F25", "A+B"] {
            assert!(parse_chord(bad).is_err(), "{bad} mělo selhat");
        }
    }
}
