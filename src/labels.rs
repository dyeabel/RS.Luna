//! Nápisy v okně a místa, kde jsou. Text ze snímku přečte Windows samy, k tomu se přidají
//! prvky, které okno pojmenuje pro čtečky obrazovky. Podle nápisu se ví, kde na snímku hledat.

use crate::{
    matcher::normalize,
    screen::{Element, Kind, short},
    sight::Shot,
};

/// Víc nápisů by místnímu modelu zabralo celou paměť.
pub const MOST: usize = 400;

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    /// Střed v bodech snímku.
    pub at: (u32, u32),
    /// Tlačítko, ikona nebo jiný prvek, o kterém řeklo samo okno. Kliknout jde rovnou na něj.
    pub is_control: bool,
}

/// Slovo přečtené ze snímku.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// Řádek textu na snímku bývá celá nabídka vedle sebe: „File  Edit  View“. Kde je mezera
/// větší než mezi slovy, začíná jiný nápis.
pub fn split(lines: &[Vec<Word>]) -> Vec<Label> {
    let is_apart = |a: &Word, b: &Word| b.left - (a.left + a.width) > 0.8 * a.height.max(b.height);
    let mut found = Vec::new();
    for part in lines
        .iter()
        .flat_map(|line| line.chunk_by(|a, b| !is_apart(a, b)))
    {
        let text: Vec<&str> = part.iter().map(|w| w.text.as_str()).collect();
        let text = text.join(" ");
        if text.chars().filter(|c| c.is_alphabetic()).count() < 2 {
            continue;
        }
        let edge = |of: fn(&Word) -> f32, pick: fn(f32, f32) -> f32| {
            part.iter().map(of).reduce(pick).unwrap_or_default()
        };
        let (left, right) = (
            edge(|w| w.left, f32::min),
            edge(|w| w.left + w.width, f32::max),
        );
        let (top, bottom) = (
            edge(|w| w.top, f32::min),
            edge(|w| w.top + w.height, f32::max),
        );
        found.push(Label {
            text: short(&text, 60),
            at: (((left + right) / 2.0) as u32, ((top + bottom) / 2.0) as u32),
            is_control: false,
        });
    }
    found
}

/// Spojí nápisy ze snímku s tím, co o sobě řeklo okno. To zná i ikony bez textu.
pub fn join(read: Vec<Label>, elements: &[Element], shot: &Shot) -> Vec<Label> {
    let named = elements
        .iter()
        .filter(|e| e.visible && e.enabled && !e.secret && !e.name.trim().is_empty());
    let mut all: Vec<Label> = named
        .filter_map(|e| {
            Some(Label {
                text: short(e.name.trim(), 60),
                at: shot.find(e.at)?,
                is_control: e.kind != Kind::Text,
            })
        })
        .collect();
    let known = all.len();
    for label in read {
        let is_same = |l: &Label| {
            l.at.0.abs_diff(label.at.0) < 150
                && l.at.1.abs_diff(label.at.1) < 20
                && normalize(&l.text) == normalize(&label.text)
        };
        if !all[..known].iter().any(is_same) {
            all.push(label);
        }
    }
    all.truncate(MOST);
    all
}

/// Název bez klávesové zkratky: „Undo (Ctrl+Z)“, „Text — T“.
fn plain(text: &str) -> &str {
    let text = text.split(" (").next().unwrap_or(text);
    match text.rsplit_once(" — ") {
        Some((name, key)) if key.chars().count() == 1 || key.contains('+') => name,
        _ => text,
    }
}

/// Nápis, který zní přesně tak, jak ho uživatel řekl, a není pochyb, který to je.
pub fn exact<'a>(labels: &'a [Label], what: &str) -> Option<&'a Label> {
    let mut wanted = normalize(what);
    let kinds = [
        "tlacitko", "odkaz", "polozku", "zalozku", "nabidku", "nastroj", "ikonu",
    ];
    if wanted.len() > 1 && kinds.contains(&wanted[0].as_str()) {
        wanted.remove(0);
    }
    let same: Vec<&Label> = labels
        .iter()
        .filter(|l| !wanted.is_empty() && normalize(plain(&l.text)) == wanted)
        .collect();
    // Tlačítko mívá stejně pojmenovaný i text uvnitř a stejně se jmenuje třeba nadpis.
    let mut controls = same.iter().filter(|l| l.is_control);
    match (controls.next(), controls.next()) {
        (Some(only), None) => Some(only),
        (None, _) if same.len() == 1 => Some(same[0]),
        _ => None,
    }
}

#[cfg(windows)]
pub use win::read;

#[cfg(windows)]
mod win {
    use anyhow::Result;
    use windows::{
        Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
            BitmapTransform, ColorManagementMode, ExifOrientationMode,
        },
        Media::Ocr::OcrEngine,
        Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };

    use super::Word;
    use crate::sight::Picture;

    /// Řádky textu na obrázku. Čte je Windows v počítači, nikam se nic neposílá.
    pub fn read(picture: &Picture) -> Result<Vec<Vec<Word>>> {
        // SAFETY: běžná příprava COM na tomto vlákně.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(&picture.png)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        // Drobné písmo v malém okně se zvětšené čte líp.
        let zoom = match picture.width.max(picture.height) {
            ..=2000 => 2,
            _ => 1,
        };
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(picture.width * zoom)?;
        transform.SetScaledHeight(picture.height * zoom)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Cubic)?;
        let bitmap = BitmapDecoder::CreateAsync(&stream)?
            .join()?
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let zoom = zoom as f32;
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let mut lines = Vec::new();
        for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let area = word.BoundingRect()?;
                words.push(Word {
                    text: String::from_utf16_lossy(&word.Text()?),
                    left: area.X / zoom,
                    top: area.Y / zoom,
                    width: area.Width / zoom,
                    height: area.Height / zoom,
                });
            }
            lines.push(words);
        }
        Ok(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sight::Picture;

    fn word(text: &str, left: f32, width: f32) -> Word {
        Word {
            text: text.into(),
            left,
            top: 100.0,
            width,
            height: 20.0,
        }
    }

    fn label(text: &str, x: u32, y: u32) -> Label {
        Label {
            text: text.into(),
            at: (x, y),
            is_control: false,
        }
    }

    #[test]
    fn menu_on_one_line_is_more_labels() {
        let line = vec![
            word("Uložit", 0.0, 60.0),
            word("jako", 66.0, 40.0),
            word("Upravit", 140.0, 60.0),
            word("|", 230.0, 4.0),
        ];
        let found = split(&[line]);
        assert_eq!(
            found,
            [label("Uložit jako", 53, 110), label("Upravit", 170, 110)]
        );
    }

    #[test]
    fn window_names_what_the_picture_cannot() {
        let shot = Shot {
            picture: Picture {
                png: Vec::new(),
                width: 500,
                height: 400,
            },
            window: 1,
            app: "figma".into(),
            origin: (1000, 50),
            scale: 2.0,
        };
        let element = |name: &str, at| Element {
            name: name.into(),
            visible: true,
            enabled: true,
            kind: Kind::Button,
            at,
            ..Element::default()
        };
        let mut secret = element("Heslo", (1100, 150));
        secret.secret = true;
        let elements = [
            element("Přiblížit", (1200, 250)),
            element("Uložit", (1400, 250)),
            element("Mimo okno", (10, 10)),
            secret,
        ];
        let read = vec![label("Uložit", 210, 101), label("Uložit", 210, 300)];
        let control = |text, x, y| Label {
            is_control: true,
            ..label(text, x, y)
        };
        let all = join(read, &elements, &shot);
        assert_eq!(
            all,
            [
                control("Přiblížit", 100, 100),
                control("Uložit", 200, 100),
                label("Uložit", 210, 300),
            ]
        );
        assert_eq!(exact(&all, "tlačítko přiblížit"), Some(&all[0]));
        // Tlačítko má přednost před nadpisem, dvě stejná už nerozhodnou, část jména nestačí.
        assert_eq!(exact(&all, "Uložit"), Some(&all[1]));
        assert_eq!(exact(&all, "přiblížit mapu"), None);
        let twice = [control("Uložit", 1, 1), control("Uložit", 9, 9)];
        assert_eq!(exact(&twice, "Uložit"), None);
        assert_eq!(
            exact(&[label("Uložit", 1, 1), label("Uložit", 9, 9)], "Uložit"),
            None
        );
        // Klávesová zkratka v názvu nevadí.
        let keys = [
            control("Undo (Ctrl+Z)", 1, 1),
            control("Text — T", 9, 9),
            control("Barva — Žlutá", 5, 5),
        ];
        assert_eq!(exact(&keys, "undo"), Some(&keys[0]));
        assert_eq!(exact(&keys, "nástroj text"), Some(&keys[1]));
        assert_eq!(exact(&keys, "barva"), None);
    }
}
