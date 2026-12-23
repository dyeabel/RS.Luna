//! Hlasové odpovědi přes český hlas Windows. Běží celé na tomto počítači.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;

use crate::settings::Store;

#[derive(Default)]
struct Shared {
    /// Zvýší se při každém přerušení, takže starší věty ve frontě už nezazní.
    generation: AtomicU64,
    /// Věty ve frontě a ta, která právě zní.
    waiting: AtomicU64,
    current: Mutex<Option<String>>,
}

pub struct Speaker {
    queue: mpsc::Sender<(u64, String)>,
    shared: Arc<Shared>,
    store: Store,
}

impl Speaker {
    pub fn start(store: Store) -> Result<Self> {
        let (queue, sentences) = mpsc::channel::<(u64, String)>();
        let shared = Arc::new(Shared::default());
        let (ready, started) = mpsc::channel();
        let state = Arc::clone(&shared);
        let settings = store.clone();
        thread::spawn(move || {
            let voice = match os::Voice::new() {
                Ok(voice) => {
                    let _ = ready.send(Ok(()));
                    voice
                }
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            for (generation, text) in sentences {
                let valid = || state.generation.load(Ordering::SeqCst) == generation;
                if valid() {
                    let s = settings.get();
                    match voice.synthesize(&text, s.rychlost_reci, s.vyska_hlasu) {
                        Ok(wav) if valid() => {
                            *state.current.lock().unwrap() = Some(text);
                            voice.play(&wav, valid);
                            *state.current.lock().unwrap() = None;
                        }
                        Ok(_) => {}
                        Err(e) => eprintln!("! hlas: {e:#}"),
                    }
                }
                state.waiting.fetch_sub(1, Ordering::SeqCst);
            }
        });
        started.recv()??;
        Ok(Self {
            queue,
            shared,
            store,
        })
    }

    pub fn say(&self, text: &str) {
        if !self.store.get().hlas {
            return;
        }
        self.shared.waiting.fetch_add(1, Ordering::SeqCst);
        let generation = self.shared.generation.load(Ordering::SeqCst);
        if self.queue.send((generation, text.to_string())).is_err() {
            self.shared.waiting.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Okamžitě ztichne a zahodí vše, co mělo teprve zaznít.
    pub fn stop(&self) {
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn is_busy(&self) -> bool {
        self.shared.waiting.load(Ordering::SeqCst) > 0
    }

    pub fn current(&self) -> Option<String> {
        self.shared.current.lock().unwrap().clone()
    }
}

/// Délka zvuku podle hlavičky WAV.
fn duration(wav: &[u8]) -> Option<Duration> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(wav.get(i..i + 4)?.try_into().ok()?));
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut byte_rate) = (12, 0);
    while let (Some(id), Some(size)) = (wav.get(at..at + 4), u32_at(at + 4)) {
        match id {
            b"fmt " => byte_rate = u32_at(at + 16)?,
            b"data" if byte_rate > 0 => {
                let size = (size as usize).min(wav.len() - at - 8);
                return Some(Duration::from_secs_f64(size as f64 / f64::from(byte_rate)));
            }
            _ => {}
        }
        at = at.checked_add(8 + size as usize + (size as usize & 1))?;
    }
    None
}

fn wait(length: Duration, valid: impl Fn() -> bool) {
    let end = Instant::now() + length;
    while valid() && Instant::now() < end {
        thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(windows)]
mod os {
    use std::ptr::{null, null_mut};

    use anyhow::{Context, Result, bail};
    use windows::{
        Media::SpeechSynthesis::SpeechSynthesizer, Storage::Streams::DataReader, core::HSTRING,
    };
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    use super::{duration, wait};

    pub struct Voice(SpeechSynthesizer);

    impl Voice {
        pub fn new() -> Result<Self> {
            let synth = SpeechSynthesizer::new()?;
            let czech = SpeechSynthesizer::AllVoices()?.into_iter().find(|v| {
                v.Language()
                    .is_ok_and(|l| l.to_string_lossy().starts_with("cs"))
            });
            let Some(czech) = czech else {
                bail!("ve Windows chybí český hlas (Nastavení › Čas a jazyk › Řeč)");
            };
            synth.SetVoice(&czech)?;
            Ok(Self(synth))
        }

        pub fn synthesize(&self, text: &str, rate: f64, pitch: f64) -> Result<Vec<u8>> {
            self.0.Options()?.SetSpeakingRate(rate)?;
            self.0.Options()?.SetAudioPitch(pitch)?;
            let stream = self
                .0
                .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
                .join()?;
            let size = u32::try_from(stream.Size()?).context("příliš dlouhý text")?;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
            reader.LoadAsync(size)?.join()?;
            let mut wav = vec![0; size as usize];
            reader.ReadBytes(&mut wav)?;
            Ok(wav)
        }

        pub fn play(&self, wav: &[u8], valid: impl Fn() -> bool) {
            let Some(length) = duration(wav) else { return };
            // SAFETY: přehrávání se před návratem zastaví, `wav` tedy žije po celou dobu.
            unsafe {
                PlaySoundW(
                    wav.as_ptr().cast(),
                    null_mut(),
                    SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
                );
                wait(length, valid);
                PlaySoundW(null(), null_mut(), 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod os {
    pub struct Voice;
    impl Voice {
        pub fn new() -> anyhow::Result<Self> {
            anyhow::bail!("hlas zatím umí jen Windows")
        }
        pub fn synthesize(&self, _: &str, _: f64, _: f64) -> anyhow::Result<Vec<u8>> {
            Ok(Vec::new())
        }
        pub fn play(&self, _: &[u8], _: impl Fn() -> bool) {}
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_czech_without_playing_it() {
        // Na počítači bez českého hlasu není co ověřovat.
        let Ok(voice) = os::Voice::new() else { return };
        let length =
            |rate| duration(&voice.synthesize("Dobrý večer, pane.", rate, 0.9).unwrap()).unwrap();
        assert!(length(0.8) > length(1.6));
        let length = length(1.0);
        assert!((0.5..4.0).contains(&length.as_secs_f64()), "{length:?}");
        assert!(duration(b"RIFF").is_none());
    }
}
