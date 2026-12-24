//! Hlasové odpovědi. Běží celé na tomto počítači.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow, bail};
use tokio::sync::oneshot;

use crate::{
    settings::{Settings, Store, WINDOWS_VOICE},
    spoken::in_words,
    supertonic::{Supertonic, wav},
};

#[derive(Default)]
struct Shared {
    /// Zvýší se při každém přerušení, takže starší věty ve frontě už nezazní.
    generation: AtomicU64,
    /// Věty ve frontě a ta, která právě zní.
    waiting: AtomicU64,
    current: Mutex<Option<String>>,
    /// Proč vybraný hlas nemluví. Přečte se jednou.
    problem: Mutex<Option<String>>,
}

pub struct Speaker {
    queue: mpsc::Sender<Job>,
    shared: Arc<Shared>,
    store: Store,
}

enum Job {
    /// Říct u počítače, pokud mezitím nepřišlo přerušení.
    Say(u64, String),
    /// Namluvit pro telefon.
    Record(String, oneshot::Sender<Vec<u8>>),
}

/// Stejný hlas, ale zvuk místo přehrání vrátí.
#[derive(Clone)]
pub struct Narrator(mpsc::Sender<Job>);

impl Narrator {
    pub async fn record(&self, text: &str) -> Option<Vec<u8>> {
        let (done, wav) = oneshot::channel();
        self.0.send(Job::Record(text.into(), done)).ok()?;
        wav.await.ok()
    }
}

/// Namluví text do WAV stejně, jako by ho řekl Jarvis.
pub fn to_wav(store: &Store, text: &str) -> Result<Vec<u8>> {
    Voices::new().synthesize(text, &store.get())
}

/// Tiché pípnutí: Jarvis slyšel své jméno a čeká na povel.
pub fn chime() {
    let rate = 44100;
    let samples: Vec<f32> = (0..rate / 8)
        .map(|i| {
            let t = i as f32 / rate as f32;
            let fade = (t * 80.0).min(1.0) * (1.0 - t * 8.0).max(0.0);
            (t * 880.0 * std::f32::consts::TAU).sin() * fade * 0.15
        })
        .collect();
    thread::spawn(move || os::play(&wav(&samples, rate), || true));
}

const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Hlas podle nastavení. Když neuronový hlas selže, promluví ten z Windows.
struct Voices {
    windows: Result<os::Voice>,
    neural: Option<Supertonic>,
    /// Složka, kterou nešlo načíst, a kdy. Znovu se zkusí po chvíli.
    broken: Option<(PathBuf, Instant)>,
    problem: Option<String>,
}

impl Voices {
    fn new() -> Self {
        Self {
            windows: os::Voice::new(),
            neural: None,
            broken: None,
            problem: None,
        }
    }

    fn neural(&mut self, s: &Settings) -> Option<&mut Supertonic> {
        if s.hlas_jmeno == WINDOWS_VOICE {
            return None;
        }
        let dir = s.voice_dir();
        if let Some((broken, at)) = &self.broken
            && *broken == dir
            && at.elapsed() < RETRY_AFTER
        {
            return None;
        }
        if self.neural.as_ref().is_none_or(|n| n.dir() != dir) {
            match Supertonic::load(&dir) {
                Ok(mut voice) => {
                    // První výpočet je pomalejší, ať na něj uživatel nečeká.
                    let _ = voice.synthesize("Dobrý den.", &s.hlas_jmeno, 1.0);
                    self.neural = Some(voice);
                    self.broken = None;
                }
                Err(e) => {
                    // Stejnou chybu stačí ukázat jednou.
                    if self.broken.as_ref().is_none_or(|(d, _)| *d != dir) {
                        self.report(format!("hlas {} nejde načíst: {e:#}", s.hlas_jmeno));
                    }
                    self.broken = Some((dir, Instant::now()));
                    return None;
                }
            }
        }
        self.neural.as_mut()
    }

    fn report(&mut self, problem: String) {
        eprintln!("! {problem}\n  Mluví náhradní hlas z Windows.");
        self.problem = Some(problem);
    }

    fn synthesize(&mut self, text: &str, s: &Settings) -> Result<Vec<u8>> {
        if let Some(voice) = self.neural(s) {
            // Výrobce doporučuje jako běžnou rychlost 1,05.
            let speed = (s.rychlost_reci as f32 * 1.05).clamp(0.7, 2.0);
            match voice.synthesize(&in_words(text), &s.hlas_jmeno, speed) {
                Ok(wav) => return Ok(wav),
                Err(e) => self.report(format!("hlas {} selhal: {e:#}", s.hlas_jmeno)),
            }
        }
        match &self.windows {
            Ok(voice) => voice.synthesize(text, s.rychlost_reci, s.vyska_hlasu),
            Err(e) => bail!("{e:#}"),
        }
    }
}

impl Speaker {
    pub fn start(store: Store) -> Result<Self> {
        let (queue, sentences) = mpsc::channel::<Job>();
        // Další věta se počítá, zatímco předchozí zní, aby mezi nimi nebyla pauza.
        let (prepared, playing) = mpsc::sync_channel::<(u64, String, Vec<u8>)>(1);
        let shared = Arc::new(Shared::default());
        let (ready, started) = mpsc::channel();

        let state = Arc::clone(&shared);
        let settings = store.clone();
        thread::spawn(move || {
            let mut voices = Voices::new();
            if let Err(e) = &voices.windows {
                let e = anyhow!("{e:#}");
                if voices.neural(&settings.get()).is_none() {
                    let _ = ready.send(Err(e));
                    return;
                }
            }
            let _ = ready.send(Ok(()));
            voices.neural(&settings.get());
            *state.problem.lock().unwrap() = voices.problem.take();
            for job in sentences {
                let (generation, text) = match job {
                    Job::Say(generation, text) => (generation, text),
                    Job::Record(text, done) => {
                        match voices.synthesize(&text, &settings.get()) {
                            Ok(wav) => drop(done.send(wav)),
                            Err(e) => eprintln!("! hlas: {e:#}"),
                        }
                        continue;
                    }
                };
                let valid = || state.generation.load(Ordering::SeqCst) == generation;
                let wav = valid()
                    .then(|| voices.synthesize(&text, &settings.get()))
                    .and_then(|r| r.inspect_err(|e| eprintln!("! hlas: {e:#}")).ok())
                    .filter(|_| valid());
                if let Some(problem) = voices.problem.take() {
                    *state.problem.lock().unwrap() = Some(problem);
                }
                let sent = wav.is_some_and(|wav| prepared.send((generation, text, wav)).is_ok());
                if !sent {
                    state.waiting.fetch_sub(1, Ordering::SeqCst);
                }
            }
        });

        let state = Arc::clone(&shared);
        thread::spawn(move || {
            for (generation, text, wav) in playing {
                let valid = || state.generation.load(Ordering::SeqCst) == generation;
                if valid() {
                    *state.current.lock().unwrap() = Some(text);
                    os::play(&wav, valid);
                    *state.current.lock().unwrap() = None;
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

    pub fn narrator(&self) -> Narrator {
        Narrator(self.queue.clone())
    }

    pub fn say(&self, text: &str) {
        if !self.store.get().hlas {
            return;
        }
        self.shared.waiting.fetch_add(1, Ordering::SeqCst);
        let generation = self.shared.generation.load(Ordering::SeqCst);
        if self.queue.send(Job::Say(generation, text.into())).is_err() {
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

    /// Potíž s vybraným hlasem, kterou má uživatel vidět.
    pub fn problem(&self) -> Option<String> {
        self.shared.problem.lock().unwrap().take()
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
    }

    pub fn play(wav: &[u8], valid: impl Fn() -> bool) {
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
    }
    pub fn play(_: &[u8], _: impl Fn() -> bool) {}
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
