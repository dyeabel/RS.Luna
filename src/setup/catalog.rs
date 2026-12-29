//! Co se dá k Luně stáhnout: odkud, kam, jak je to velké a pro jaký počítač se to hodí.
//!
//! Odkazy míří na jednu neměnnou verzi a každý soubor má kontrolní součet. Co neprojde, to se
//! nepoužije.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    reply::Text,
    settings::{Settings, WINDOWS_VOICE},
};

pub const GB: u64 = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unpack {
    No,
    /// Celý archiv do složky. Hotový je, když v ní leží jmenovaný soubor.
    All(&'static str),
    /// Jen soubor, jehož cesta v archivu takhle končí.
    One(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File {
    pub url: &'static str,
    /// Cesta ve složce s modely, u archivu složka.
    pub to: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub unpack: Unpack,
}

/// Součást, kterou si uživatel v průvodci vybere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Hlas,
    Model,
    Maly,
    Skeny,
    Hledani,
    Klikani,
    Preklad,
    Kresleni,
    Upravy,
    Majitel,
}

impl Part {
    pub const ALL: [Self; 10] = [
        Self::Hlas,
        Self::Model,
        Self::Maly,
        Self::Skeny,
        Self::Hledani,
        Self::Preklad,
        Self::Klikani,
        Self::Kresleni,
        Self::Upravy,
        Self::Majitel,
    ];

    pub fn name(self) -> Text {
        match self {
            Self::Hlas => Text("Přirozený hlas", "Natural voice"),
            Self::Model => Text("Místní model, větší", "Local model, larger"),
            Self::Maly => Text("Místní model, menší", "Local model, smaller"),
            Self::Skeny => Text(
                "Čtení skenů a fotek papírů",
                "Reading scans and photos of papers",
            ),
            Self::Hledani => Text("Hledání v dokumentech", "Searching documents"),
            Self::Klikani => Text("Klikání podle obrazu", "Clicking by screenshot"),
            Self::Preklad => Text("Překlady", "Translations"),
            Self::Kresleni => Text("Kreslení obrázků", "Drawing pictures"),
            Self::Upravy => Text("Úpravy obrázků", "Editing pictures"),
            Self::Majitel => Text("Poznání vašeho hlasu", "Recognizing your voice"),
        }
    }

    pub fn about(self) -> Text {
        match self {
            Self::Hlas => Text(
                "Deset hlasů Supertonic. Bez nich mluví Jakub z Windows.",
                "Ten Supertonic voices. Without them Jakub from Windows speaks.",
            ),
            Self::Model => Text(
                "Gemma 4 12B. Rozumí volně řečeným povelům, odpovídá a popíše obrázek.",
                "Gemma 4 12B. Understands free-form commands, answers and describes pictures.",
            ),
            Self::Maly => Text(
                "Gemma 4 E4B. Pro slabší kartu, u silné zaskočí, když je plná. Obrázky nepopíše.",
                "Gemma 4 E4B. For a weaker card, on a strong one it steps in when the card is \
                 full. It cannot describe pictures.",
            ),
            Self::Skeny => Text(
                "GLM-OCR. Přečte účtenku nebo smlouvu přesněji než běžný model.",
                "GLM-OCR. Reads a receipt or a contract more accurately than a general model.",
            ),
            Self::Hledani => Text(
                "EmbeddingGemma 2. Najde dokument podle smyslu, ne jen podle slov.",
                "EmbeddingGemma 2. Finds a document by meaning, not only by words.",
            ),
            Self::Klikani => Text(
                "Deixis 4B. Klikne i v mapě nebo na plátně, kde okno nic neprozradí.",
                "Deixis 4B. Clicks even in a map or on a canvas, where the window reveals nothing.",
            ),
            Self::Preklad => Text(
                "Hy-MT3 7B. Překládá čistší češtinou než běžný model.",
                "Hy-MT3 7B. Translates into cleaner Czech than a general model.",
            ),
            Self::Kresleni => Text(
                "Z-Image Turbo. Nakreslí obrázek podle zadání asi za půl minuty.",
                "Z-Image Turbo. Draws a picture from your description in about half a minute.",
            ),
            Self::Upravy => Text(
                "FLUX.2 klein. „Přidej mu brýle“ změní hotový obrázek. Chce i kreslení.",
                "FLUX.2 klein. “Add glasses to him” changes a finished picture. It needs drawing \
                 too.",
            ),
            Self::Majitel => Text(
                "WeSpeaker. Luna pak bez oslovení reaguje jen na vás.",
                "WeSpeaker. Without being called by name, Luna then responds only to you.",
            ),
        }
    }

    /// Název licence a kde si ji přečíst.
    // stejně: názvy licencí
    pub fn license(self) -> (&'static str, &'static str) {
        let apache = "https://www.apache.org/licenses/LICENSE-2.0";
        match self {
            Self::Hlas => (
                "OpenRAIL-M",
                "https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE",
            ),
            Self::Skeny => ("MIT", "https://huggingface.co/zai-org/GLM-OCR"),
            Self::Majitel => (
                "CC BY 4.0",
                "https://creativecommons.org/licenses/by/4.0/deed.cs",
            ),
            _ => ("Apache 2.0", apache),
        }
    }

    /// Kolik paměti karty součást potřebuje, aby byla k něčemu. Nula znamená, že běží v procesoru.
    pub fn needs(self) -> u64 {
        match self {
            Self::Hlas | Self::Hledani | Self::Majitel => 0,
            Self::Maly | Self::Skeny => 4 * GB,
            Self::Klikani | Self::Preklad => 7 * GB,
            // Karta s 12 GB hlásí o kousek míň.
            Self::Model | Self::Kresleni | Self::Upravy => 10 * GB,
        }
    }

    /// Má být předem vybraná? `card` je paměť grafické karty.
    pub fn is_recommended(self, card: u64) -> bool {
        match self {
            Self::Hlas => true,
            Self::Model | Self::Skeny => card >= self.needs(),
            Self::Maly => card >= self.needs() && card < Self::Model.needs(),
            _ => false,
        }
    }

    fn sets(self) -> &'static [&'static [File]] {
        match self {
            Self::Hlas => &[VOICE],
            Self::Model => &[ENGINE, BIG],
            Self::Maly => &[ENGINE, SMALL],
            Self::Skeny => &[ENGINE, READING],
            Self::Hledani => &[ENGINE, SEARCH],
            Self::Klikani => &[ENGINE, CLICKING],
            Self::Preklad => &[ENGINE, TRANSLATING],
            Self::Kresleni => &[PAINTER, DRAWING],
            Self::Upravy => &[PAINTER, DRAWING, EDITING],
            // Stejná knihovna počítá i hlasy.
            Self::Majitel => &[OWNER, VOICE],
        }
    }

    pub fn files(self) -> impl Iterator<Item = &'static File> {
        self.sets().iter().copied().flatten()
    }

    pub fn size(self) -> u64 {
        self.files().map(|f| f.size).sum()
    }

    /// Je už všechno na místě? Program na modely může být i jinde, než kam ho dává průvodce.
    pub fn is_there(self, folder: &Path, s: &Settings) -> bool {
        self.files()
            .all(|f| f.is_there(folder) || f.is_elsewhere(s))
    }
}

impl File {
    /// Soubor, podle kterého se pozná, že je hotovo.
    pub fn proof(&self, folder: &Path) -> PathBuf {
        let to = folder.join(self.to);
        match self.unpack {
            Unpack::All(name) => to.join(name),
            _ => to,
        }
    }

    /// Má Luna v nastavení vlastní program, který tenhle nahradí?
    fn is_elsewhere(&self, s: &Settings) -> bool {
        let own = match self.unpack {
            Unpack::All("llama-server.exe") => &s.mistni_model_server,
            Unpack::All("sd-cli.exe") => &s.obrazky_program,
            _ => return false,
        };
        !own.is_empty() && Path::new(own).is_file()
    }

    /// Je na místě a u nerozbalovaného sedí i velikost?
    pub fn is_there(&self, folder: &Path) -> bool {
        std::fs::metadata(self.proof(folder))
            .is_ok_and(|m| m.is_file() && (self.unpack != Unpack::No || m.len() == self.size))
    }
}

/// Soubory pro vybrané součásti, každý jednou. Hlas je první, ať jde brzy vyzkoušet.
pub fn files(chosen: &[Part], s: &Settings) -> Vec<&'static File> {
    let mut all: Vec<&File> = Vec::new();
    for part in Part::ALL.into_iter().filter(|p| chosen.contains(p)) {
        for file in part.files() {
            if !all.iter().any(|f| f.to == file.to) && !file.is_elsewhere(s) {
                all.push(file);
            }
        }
    }
    all
}

/// Zapíše do nastavení cesty ke všemu, co je vybrané a už ve složce leží. Ostatní nechá být.
pub fn apply(s: &mut Settings, chosen: &[Part], folder: &Path) {
    let path = |to: &str| folder.join(to).display().to_string().replace('\\', "/");
    let now = s.clone();
    let ready = |part: Part| chosen.contains(&part) && part.is_there(folder, &now);
    let engine = |s: &mut Settings| {
        if ENGINE[0].is_there(folder) {
            s.mistni_model_server = path("programy/llama/llama-server.exe");
        }
    };
    if ready(Part::Hlas) {
        // Podruhé už si hlas vybral uživatel.
        if s.hlas_slozka.is_empty() && s.hlas_jmeno == WINDOWS_VOICE {
            s.hlas_jmeno = "F5".into(); // stejně: název hlasu
        }
        s.hlas_slozka = path("hlasy/supertonic-3");
    }
    let (big, small) = (path(BIG[0].to), path(SMALL[0].to));
    if ready(Part::Model) {
        engine(s);
        s.mistni_model |= s.mistni_model_soubor.is_empty();
        // Dosud jediný menší model zůstane jako záskok.
        if s.mistni_model_soubor == small {
            s.mistni_model_maly = small.clone();
        }
        s.mistni_model_soubor = big;
        s.mistni_model_obraz = path(BIG[1].to);
    }
    if ready(Part::Maly) {
        engine(s);
        s.mistni_model |= s.mistni_model_soubor.is_empty();
        if s.mistni_model_soubor.is_empty() || s.mistni_model_soubor == small {
            s.mistni_model_soubor = small;
            s.mistni_model_obraz.clear();
        } else {
            s.mistni_model_maly = small;
        }
    }
    if ready(Part::Skeny) {
        engine(s);
        s.cteni_model = path(READING[0].to);
        s.cteni_obraz = path(READING[1].to);
    }
    if ready(Part::Hledani) {
        engine(s);
        s.hledani_model = path(SEARCH[0].to);
    }
    if ready(Part::Klikani) {
        engine(s);
        s.klikani_model = path(CLICKING[0].to);
        s.klikani_obraz = path(CLICKING[1].to);
    }
    if ready(Part::Preklad) {
        engine(s);
        s.preklad_model = path(TRANSLATING[0].to);
    }
    if ready(Part::Kresleni) || ready(Part::Upravy) {
        if PAINTER[0].is_there(folder) {
            s.obrazky_program = path("programy/sd/sd-cli.exe");
        }
        s.obrazky_slozka = path("modely/obrazky");
    }
    if ready(Part::Upravy) {
        s.obrazky_upravy = path("modely/flux2-klein");
    }
    if ready(Part::Majitel) {
        s.poznat_hlas_model = path(OWNER[0].to);
        // Knihovna na výpočet se hledá ve složce s hlasy.
        s.hlas_slozka = path("hlasy/supertonic-3");
    }
}

/// Hlasy Supertonic a knihovna, která je počítá.
const VOICE: &[File] = &[
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/LICENSE",
        to: "hlasy/supertonic-3/LICENSE",
        size: 15_007,
        sha256: "0d944a9110fed9a9602d60e0423a272903e7bd21ab060490774efc77c2275e9f",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/duration_predictor.onnx",
        to: "hlasy/supertonic-3/onnx/duration_predictor.onnx",
        size: 3_700_147,
        sha256: "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/text_encoder.onnx",
        to: "hlasy/supertonic-3/onnx/text_encoder.onnx",
        size: 36_416_150,
        sha256: "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/tts.json",
        to: "hlasy/supertonic-3/onnx/tts.json",
        size: 8_253,
        sha256: "42078d3aef1cd43ab43021f3c54f47d2d75ceb4e75f627f118890128b06a0d09",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/unicode_indexer.json",
        to: "hlasy/supertonic-3/onnx/unicode_indexer.json",
        size: 277_676,
        sha256: "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/vector_estimator.onnx",
        to: "hlasy/supertonic-3/onnx/vector_estimator.onnx",
        size: 256_534_781,
        sha256: "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/vocoder.onnx",
        to: "hlasy/supertonic-3/onnx/vocoder.onnx",
        size: 101_424_195,
        sha256: "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/F1.json",
        to: "hlasy/supertonic-3/voice_styles/F1.json",
        size: 292_046,
        sha256: "bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/F2.json",
        to: "hlasy/supertonic-3/voice_styles/F2.json",
        size: 292_423,
        sha256: "7c722c6a72707b1a77f035d67f0d1351ba187738e06f7683e8c72b1df3477fc6",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/F3.json",
        to: "hlasy/supertonic-3/voice_styles/F3.json",
        size: 290_794,
        sha256: "12f6ef2573baa2defa1128069cb59f203e3ab67c92af77b42df8a0e3a2f7c6ab",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/F4.json",
        to: "hlasy/supertonic-3/voice_styles/F4.json",
        size: 291_808,
        sha256: "c2fa764c1225a76dfc3e2c73e8aa4f70d9ee48793860eb34c295fff01c2e032b",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/F5.json",
        to: "hlasy/supertonic-3/voice_styles/F5.json",
        size: 291_479,
        sha256: "45966e73316415626cf41a7d1c6f3b4c70dbc1ba2bee5c1978ef0ce33244fc8d",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/M1.json",
        to: "hlasy/supertonic-3/voice_styles/M1.json",
        size: 291_748,
        sha256: "e35604687f5d23694b8e91593a93eec0e4eca6c0b02bb8ed69139ab2ea6b0a5b",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/M2.json",
        to: "hlasy/supertonic-3/voice_styles/M2.json",
        size: 292_055,
        sha256: "b76cbf62bac707c710cf0ae5aba5e31eea1a6339a9734bfae33ab98499534a50",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/M3.json",
        to: "hlasy/supertonic-3/voice_styles/M3.json",
        size: 290_198,
        sha256: "ea1ac35ccb91b0d7ecad533a2fbd0eec10c91513d8951e3b25fbba99954e159b",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/M4.json",
        to: "hlasy/supertonic-3/voice_styles/M4.json",
        size: 291_522,
        sha256: "ca8eefad4fcd989c9379032ff3e50738adc547eeb5e221b82593a6d7b3bac303",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/M5.json",
        to: "hlasy/supertonic-3/voice_styles/M5.json",
        size: 291_469,
        sha256: "dd22b92740314321f8ae11c5e87f8dd60d060f15dd3a632b5adf77f471f77af2",
        unpack: Unpack::No,
    },
    File {
        url: "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip",
        to: "hlasy/supertonic-3/onnxruntime.dll",
        size: 96_945_131,
        sha256: "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127",
        unpack: Unpack::One("lib/onnxruntime.dll"),
    },
];

/// Program, ve kterém běží všechny modely .gguf.
const ENGINE: &[File] = &[File {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13666/llama-b13666-bin-win-vulkan-x64.zip",
    to: "programy/llama",
    size: 31_157_500,
    sha256: "7a1719b223d23683241495c5af190db70bef311d61246f8b2c1f7e05f25b38ee",
    unpack: Unpack::All("llama-server.exe"),
}];

const BIG: &[File] = &[
    File {
        url: "https://huggingface.co/google/gemma-4-12B-it-qat-q4_0-gguf/resolve/29d097773436b69ff9feafd636ab4cf873786537/gemma-4-12b-it-qat-q4_0.gguf",
        to: "modely/gemma-4-12b-it-qat-q4_0.gguf",
        size: 6_975_879_296,
        sha256: "93567e57a8fe10b23569b9d9ec38cd005deedf71e29477c421a4b83f418a538b",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/google/gemma-4-12B-it-qat-q4_0-gguf/resolve/29d097773436b69ff9feafd636ab4cf873786537/mmproj-gemma-4-12b-it-qat-q4_0.gguf",
        to: "modely/mmproj-gemma-4-12b-it-qat-q4_0.gguf",
        size: 175_115_616,
        sha256: "cb018338a7538a9814d994bfe54644c71eb7ed54e31eae2f721e45fd3c260da7",
        unpack: Unpack::No,
    },
];

const SMALL: &[File] = &[File {
    url: "https://huggingface.co/google/gemma-4-E4B-it-qat-q4_0-gguf/resolve/4b4a2c1d584be7264f87aac328a1bc739ce81b6c/gemma-4-E4B_q4_0-it.gguf",
    to: "modely/gemma-4-E4B_q4_0-it.gguf",
    size: 5_154_941_280,
    sha256: "676c35070db6dbe52f93e9c864ee0fba4eddea94b9c875d9cb10daff453fbaee",
    unpack: Unpack::No,
}];

const READING: &[File] = &[
    File {
        url: "https://huggingface.co/ggml-org/GLM-OCR-GGUF/resolve/65a42de1148dbed2297e922b5dbc7d9b70c36578/GLM-OCR-Q8_0.gguf",
        to: "modely/GLM-OCR-Q8_0.gguf",
        size: 950_433_408,
        sha256: "45bc244a6446aff850521dc41f18bc8d7105ad5f0c2c8c28af04e7cc4f4d50b1",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/ggml-org/GLM-OCR-GGUF/resolve/65a42de1148dbed2297e922b5dbc7d9b70c36578/mmproj-GLM-OCR-Q8_0.gguf",
        to: "modely/mmproj-GLM-OCR-Q8_0.gguf",
        size: 484_403_648,
        sha256: "9c4b58e33e316ed142eb5dcb41abec3844d3e6e5dc361ffb782c3fa9d175141f",
        unpack: Unpack::No,
    },
];

const SEARCH: &[File] = &[File {
    url: "https://huggingface.co/ggml-org/embeddinggemma-2-GGUF/resolve/6ea3e3a309d12a4779cfda98b8c19800d2d5da71/embeddinggemma-2-Q8_0.gguf",
    to: "modely/embeddinggemma-2-Q8_0.gguf",
    size: 309_855_456,
    sha256: "2188ac1deca4b77dffefd603c2776a9d76d9d74ec01841392982ebb840b09135",
    unpack: Unpack::No,
}];

const CLICKING: &[File] = &[
    File {
        url: "https://huggingface.co/eschatialabs/Deixis-4B-GGUF/resolve/10f68ee67aec3fa95473be4987d6d92cd374bf37/Deixis-4B-Q8_0.gguf",
        to: "modely/Deixis-4B-Q8_0.gguf",
        size: 4_482_401_376,
        sha256: "e67ead8e44352435871555c4b2e77b7338283665a1cb1ed492063cc70483c2ad",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/eschatialabs/Deixis-4B-GGUF/resolve/10f68ee67aec3fa95473be4987d6d92cd374bf37/mmproj-Deixis-4B-F16.gguf",
        to: "modely/mmproj-Deixis-4B-F16.gguf",
        size: 672_424_256,
        sha256: "28e115f46aed05352b62a33c6cf65b5e2b0989bbebbcf9188ede05cba11ab448",
        unpack: Unpack::No,
    },
];

const TRANSLATING: &[File] = &[File {
    url: "https://huggingface.co/tencent/Hy-MT3-7B-GGUF/resolve/4447cb3fa166b0a9b7219fe942a7fa979ac46423/Hy-MT3-7B-Q4_K_M.gguf",
    to: "modely/Hy-MT3-7B-Q4_K_M.gguf",
    size: 5_145_531_232,
    sha256: "e08a5098918c6615e1a84fbe714637237bfdc832e17761bdde4bb65878eb17c9",
    unpack: Unpack::No,
}];

/// Program na obrázky a model, který rozumí zadání. Kreslení i úpravy ho sdílejí.
const PAINTER: &[File] = &[
    File {
        url: "https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1307-0a45f1e/sd-master-0a45f1e-bin-win-vulkan-x64.zip",
        to: "programy/sd",
        size: 32_977_078,
        sha256: "c5243240d92027d2b59e835e8e863d83bfad5494b2ba551707189767ef56b8f8",
        unpack: Unpack::All("sd-cli.exe"),
    },
    File {
        url: "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/a06e946bb6b655725eafa393f4a9745d460374c9/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
        to: "modely/obrazky/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
        size: 2_497_281_120,
        sha256: "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
        unpack: Unpack::No,
    },
];

const DRAWING: &[File] = &[
    File {
        url: "https://huggingface.co/leejet/Z-Image-Turbo-GGUF/resolve/c61c0e422dc8b541b7548cf33a4ef8302b0f8085/z_image_turbo-Q8_0.gguf",
        to: "modely/obrazky/z_image_turbo-Q8_0.gguf",
        size: 6_577_440_704,
        sha256: "df1c5baa86d1398c979495a6072dbcee79444fdb884a2445582ba0769c44e9a1",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/Comfy-Org/Z-Image-Turbo/resolve/6fc90a3b1b653e935a0d175e260736de25b84df5/split_files/vae/ae.safetensors",
        to: "modely/obrazky/ae.safetensors",
        size: 335_304_388,
        sha256: "afc8e28272cd15db3919bacdb6918ce9c1ed22e96cb12c4d5ed0fba823529e38",
        unpack: Unpack::No,
    },
];

const EDITING: &[File] = &[
    File {
        url: "https://huggingface.co/leejet/FLUX.2-klein-4B-GGUF/resolve/3b1f5a9dc3abb32238b053aeb3d823c30afdacbd/flux-2-klein-4b-Q8_0.gguf",
        to: "modely/flux2-klein/flux-2-klein-4b-Q8_0.gguf",
        size: 4_300_629_440,
        sha256: "0bba6951258ec8f92d51114a8fa13e66828297bfff58a738f52729b3ef66fa28",
        unpack: Unpack::No,
    },
    File {
        url: "https://huggingface.co/black-forest-labs/FLUX.2-klein-4B/resolve/e7b7dc27f91deacad38e78976d1f2b499d76a294/vae/diffusion_pytorch_model.safetensors",
        to: "modely/flux2-klein/vae.safetensors",
        size: 168_120_878,
        sha256: "ca70d2202afe6415bdbcb8793ba8cd99fd159cfe6192381504d6c4d3036e0f04",
        unpack: Unpack::No,
    },
];

const OWNER: &[File] = &[File {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx",
    to: "hlas-uzivatele/wespeaker_en_voxceleb_resnet34_LM.onnx",
    size: 26_530_589,
    sha256: "ce2c5db3fb2c438f1d58de35577c951bc27ea0d41ef74968de4a480a1a59e39b",
    unpack: Unpack::No,
}];

/// Program na přihlášení ke Claudovi.
pub const ANT: File = File {
    url: "https://github.com/anthropics/anthropic-cli/releases/download/v2.24.0/ant_2.24.0_windows_amd64.zip",
    to: "programy/ant/ant.exe",
    size: 12_291_921,
    sha256: "5a09a9a1cab197ef3f171223a1534e0812cae797bd0f039f2f06ecb439616377",
    unpack: Unpack::One("ant.exe"),
};

/// Instalace Hexu, který přepisuje řeč. Dál se aktualizuje sám.
pub const HEX: File = File {
    url: "https://github.com/anomalyco/hex/releases/download/v3.9.1/hex-setup-3.9.1-windows-x64.exe",
    to: "programy/hex-setup.exe",
    size: 35_015_840,
    sha256: "3c32fbaf076421272056e8e99f5c5b9d7a02e34b38e813858f7b66b408ce95ad",
    unpack: Unpack::No,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn every() -> Vec<&'static File> {
        files(&Part::ALL, &Settings::default())
            .into_iter()
            .chain([&ANT, &HEX])
            .collect()
    }

    #[test]
    fn list_is_complete_and_pinned() {
        for file in every() {
            assert_eq!(file.sha256.len(), 64, "{}", file.to);
            assert!(file.url.starts_with("https://"), "{}", file.url);
            // Pohyblivá verze by přestala sedět k součtu.
            assert!(!file.url.contains("/main/") && !file.url.contains("latest"));
            let path = Path::new(file.to);
            assert!(path.is_relative() && !file.to.contains(".."), "{}", file.to);
        }
        let shared = files(&[Part::Kresleni, Part::Upravy], &Settings::default());
        assert_eq!(shared.len(), PAINTER.len() + DRAWING.len() + EDITING.len());
        assert_eq!(files(&Part::ALL, &Settings::default())[0].to, VOICE[0].to);
    }

    #[test]
    fn choice_fits_the_card() {
        let chosen = |gb: u64| -> Vec<Part> {
            let card = gb * GB - GB / 50;
            Part::ALL
                .into_iter()
                .filter(|p| p.is_recommended(card))
                .collect()
        };
        assert_eq!(chosen(12), [Part::Hlas, Part::Model, Part::Skeny]);
        assert_eq!(chosen(8), [Part::Hlas, Part::Maly, Part::Skeny]);
        assert_eq!(chosen(2), [Part::Hlas]);
        assert!(!Part::Model.is_recommended(0));
    }

    /// Soubory se správnou velikostí, ale bez obsahu.
    fn pretend(folder: &Path, part: Part) {
        for file in part.files() {
            let proof = file.proof(folder);
            std::fs::create_dir_all(proof.parent().unwrap()).unwrap();
            let made = std::fs::File::create(proof).unwrap();
            // Jen do velikosti, kterou souborový systém nemusí opravdu zabrat.
            if file.unpack == Unpack::No && file.size < 1 << 20 {
                made.set_len(file.size).unwrap();
            }
        }
    }

    #[test]
    fn only_finished_parts_get_into_settings() {
        let folder = std::env::temp_dir().join(format!("luna-katalog-{}", std::process::id()));
        let mut s = Settings::default();
        apply(&mut s, &Part::ALL, &folder);
        assert_eq!(s, Settings::default());
        // Velké soubory mají špatnou velikost, jako by se stahování přerušilo.
        pretend(&folder, Part::Model);
        assert!(!Part::Model.is_there(&folder, &s));
        apply(&mut s, &[Part::Model], &folder);
        assert_eq!(s, Settings::default());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "porovná seznam se složkou LUNA_MODELY"]
    fn paths_match_a_real_folder() {
        let folder = PathBuf::from(std::env::var("LUNA_MODELY").unwrap());
        for part in Part::ALL {
            println!("{part:?} {:.1} GB", part.size() as f64 / GB as f64);
            for file in part.files().filter(|f| !f.is_there(&folder)) {
                println!("  chybí {}", file.to);
            }
        }
        let mut s = Settings::default();
        apply(&mut s, &Part::ALL, &folder);
        println!("{s:#?}");
    }
}
