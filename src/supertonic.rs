//! Hlas Supertonic 3 přes ONNX Runtime, jen na procesoru.
//!
//! Postup výpočtu odpovídá ukázce výrobce (MIT, github.com/supertone-inc/supertonic).

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Context, Result, anyhow, ensure};
use ort::{environment::Environment, session::Session, value::Tensor};
use serde::{Deserialize, de::DeserializeOwned};
use unicode_normalization::UnicodeNormalization;

/// Víc kroků znamená lepší zvuk a delší čekání.
const STEPS: usize = 8;
/// Hře i zbytku počítače musí zůstat volná jádra.
const THREADS: usize = 4;
/// Delší text model nezvládá spolehlivě.
const MAX_CHARS: usize = 280;

#[derive(Deserialize)]
struct Config {
    ae: Audio,
    ttl: Latent,
}

#[derive(Deserialize)]
struct Audio {
    sample_rate: usize,
    base_chunk_size: usize,
}

#[derive(Deserialize)]
struct Latent {
    chunk_compress_factor: usize,
    latent_dim: usize,
}

#[derive(Deserialize)]
struct Style {
    style_ttl: Part,
    style_dp: Part,
}

#[derive(Deserialize)]
struct Part {
    data: Vec<Vec<Vec<f32>>>,
    dims: Vec<usize>,
}

impl Part {
    fn tensor(&self) -> Result<Tensor<f32>> {
        tensor(
            &self.dims,
            self.data.iter().flatten().flatten().copied().collect(),
        )
    }
}

pub struct Supertonic {
    dir: PathBuf,
    config: Config,
    /// Číslo znaku pro model, -1 znamená neznámý.
    index: Vec<i64>,
    duration: Session,
    encoder: Session,
    estimator: Session,
    vocoder: Session,
    styles: HashMap<String, Style>,
}

fn json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    serde_json::from_str(&text).with_context(|| path.display().to_string())
}

fn tensor<T: ort::value::PrimitiveTensorElementType + std::fmt::Debug + Clone + 'static>(
    shape: &[usize],
    data: Vec<T>,
) -> Result<Tensor<T>> {
    Tensor::from_array((shape.to_vec(), data)).map_err(|e| anyhow!("{e}"))
}

/// Knihovna, která počítá modely ONNX. Leží ve složce s hlasy.
///
/// V programu smí být jen jednou, proto ji hlas Luny i poznávání uživatele sdílejí.
pub fn environment(dir: &Path) -> Result<Environment> {
    static SHARED: Mutex<Option<Environment>> = Mutex::new(None);
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(ready) = &*shared {
        return Ok(ready.clone());
    }
    let new = open(dir)?;
    *shared = Some(new.clone());
    Ok(new)
}

fn open(dir: &Path) -> Result<Environment> {
    let library = dir.join(if cfg!(windows) {
        "onnxruntime.dll"
    } else {
        "libonnxruntime.so"
    });
    ensure!(
        library.is_file(),
        crate::reply::Later::new(|| crate::say!("chybí {}", "{} is missing", library.display()))
    );
    ort::init_from(&library)
        .map_err(|e| anyhow!("{e}"))?
        // Sestavení od Microsoftu jinak hlásí údaje o použití.
        .with_telemetry(false)
        .build()
        .map_err(|e| anyhow!("{e}"))
}

impl Supertonic {
    /// Ve složce jsou `onnx`, `voice_styles` a `onnxruntime.dll`.
    pub fn load(dir: &Path) -> Result<Self> {
        let environment = environment(dir)?;
        let session = |name: &str| -> Result<Session> {
            let path = dir.join("onnx").join(name);
            Session::builder(&environment)
                .map_err(|e| anyhow!("{e}"))?
                .with_intra_threads(THREADS)
                .map_err(|e| anyhow!("{e}"))?
                .commit_from_file(&path)
                .map_err(|e| anyhow!("{}: {e}", path.display()))
        };
        Ok(Self {
            config: json(&dir.join("onnx/tts.json"))?,
            index: json(&dir.join("onnx/unicode_indexer.json"))?,
            duration: session("duration_predictor.onnx")?,
            encoder: session("text_encoder.onnx")?,
            estimator: session("vector_estimator.onnx")?,
            vocoder: session("vocoder.onnx")?,
            styles: HashMap::new(),
            dir: dir.to_path_buf(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Vrátí WAV. `voice` je název souboru ve `voice_styles`, třeba `M5`.
    /// `language`: značka jazyka, kterým se text čte, „cs“ nebo „en“.
    pub fn synthesize(
        &mut self,
        text: &str,
        language: &str,
        voice: &str,
        speed: f32,
    ) -> Result<Vec<u8>> {
        if !self.styles.contains_key(voice) {
            let path = self.dir.join("voice_styles").join(format!("{voice}.json"));
            self.styles.insert(voice.into(), json(&path)?);
        }
        let rate = self.config.ae.sample_rate;
        let mut samples = Vec::new();
        for part in split(text) {
            samples.extend(self.infer(&part, language, voice, speed)?);
            samples.extend(std::iter::repeat_n(0.0, rate / 5));
        }
        Ok(wav(&samples, rate as u32))
    }

    fn infer(&mut self, text: &str, language: &str, voice: &str, speed: f32) -> Result<Vec<f32>> {
        let ids: Vec<i64> = format!("<{language}>{text}</{language}>")
            .nfkd()
            .filter_map(|c| self.index.get(c as usize).copied())
            .filter(|id| *id >= 0)
            .collect();
        let length = ids.len();
        let ids = tensor(&[1, length], ids)?;
        let text_mask = tensor(&[1, 1, length], vec![1.0f32; length])?;
        let style = &self.styles[voice];
        let (style_ttl, style_dp) = (style.style_ttl.tensor()?, style.style_dp.tensor()?);

        let seconds = {
            let out = self
                .duration
                .run(ort::inputs! { "text_ids" => &ids, "style_dp" => &style_dp, "text_mask" => &text_mask })
                .map_err(|e| anyhow!("{e}"))?;
            let (_, data) = out["duration"]
                .try_extract_tensor::<f32>()
                .map_err(|e| anyhow!("{e}"))?;
            data[0] / speed
        };
        ensure!(
            (0.0..120.0).contains(&seconds),
            crate::say!("nesmyslná délka {seconds}", "nonsensical length {seconds}")
        );

        let encoded = {
            let out = self
                .encoder
                .run(ort::inputs! { "text_ids" => &ids, "style_ttl" => &style_ttl, "text_mask" => &text_mask })
                .map_err(|e| anyhow!("{e}"))?;
            let (shape, data) = out["text_emb"]
                .try_extract_tensor::<f32>()
                .map_err(|e| anyhow!("{e}"))?;
            let shape: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
            tensor(&shape, data.to_vec())?
        };

        let wanted = (seconds * self.config.ae.sample_rate as f32) as usize;
        let factor = self.config.ttl.chunk_compress_factor;
        let frames = wanted
            .div_ceil(self.config.ae.base_chunk_size * factor)
            .max(1);
        let shape = [1, self.config.ttl.latent_dim * factor, frames];
        let mut latent = noise(shape[1] * frames);
        let mask = tensor(&[1, 1, frames], vec![1.0f32; frames])?;
        let total = tensor(&[1], vec![STEPS as f32])?;
        for step in 0..STEPS {
            let noisy = tensor(&shape, latent)?;
            let current = tensor(&[1], vec![step as f32])?;
            let out = self
                .estimator
                .run(ort::inputs! {
                    "noisy_latent" => &noisy,
                    "text_emb" => &encoded,
                    "style_ttl" => &style_ttl,
                    "latent_mask" => &mask,
                    "text_mask" => &text_mask,
                    "current_step" => &current,
                    "total_step" => &total
                })
                .map_err(|e| anyhow!("{e}"))?;
            latent = out["denoised_latent"]
                .try_extract_tensor::<f32>()
                .map_err(|e| anyhow!("{e}"))?
                .1
                .to_vec();
        }

        let latent = tensor(&shape, latent)?;
        let out = self
            .vocoder
            .run(ort::inputs! { "latent" => &latent })
            .map_err(|e| anyhow!("{e}"))?;
        let (_, samples) = out["wav_tts"]
            .try_extract_tensor::<f32>()
            .map_err(|e| anyhow!("{e}"))?;
        Ok(samples[..wanted.min(samples.len())].to_vec())
    }
}

/// Text po kouscích, které model zvládne, s koncovou interpunkcí.
fn split(text: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match parts.last_mut() {
            Some(last)
                if last.chars().count() + word.chars().count() < MAX_CHARS
                    // Za polovinou se dělí raději u čárky než uprostřed myšlenky.
                    && !(last.chars().count() > MAX_CHARS / 2 && last.ends_with([',', ';', '.'])) =>
            {
                last.push(' ');
                last.push_str(word);
            }
            _ => parts.push(word.into()),
        }
    }
    for part in &mut parts {
        if !part.ends_with(['.', '!', '?', ',', ';', ':', '…', '"', ')']) {
            part.push('.');
        }
    }
    parts
}

/// Normální rozdělení, z něhož model zvuk postupně vytváří.
fn noise(count: usize) -> Vec<f32> {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let mut state = RandomState::new().build_hasher().finish() | 1;
    let mut uniform = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        ((state >> 40) as f32 + 0.5) / (1u32 << 24) as f32
    };
    (0..count)
        .map(|_| (-2.0 * uniform().ln()).sqrt() * (std::f32::consts::TAU * uniform()).cos())
        .collect()
}

pub fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    for s in samples {
        out.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_split_and_nothing_is_lost() {
        let text = "Jedna dvě tři čtyři pět, šest sedm. ".repeat(30);
        let parts = split(&text);
        assert!(parts.len() > 2);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_CHARS));
        assert_eq!(parts.join(" "), text.trim());
        assert_eq!(split("Ahoj"), ["Ahoj."]);
        assert!(split("  ").is_empty());
    }

    #[test]
    fn noise_is_normal() {
        let n = noise(20_000);
        let mean = n.iter().sum::<f32>() / n.len() as f32;
        let spread = n.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n.len() as f32;
        assert!(
            mean.abs() < 0.05 && (spread - 1.0).abs() < 0.06,
            "{mean} {spread}"
        );
        assert_eq!(wav(&n, 44100).len(), 44 + 40_000);
    }
}
