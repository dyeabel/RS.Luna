//! Hlasové odpovědi. Běží celé na tomto počítači.

use std::{
    collections::VecDeque,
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
    english,
    reply::{Lang, Later},
    settings::{Settings, Store, WINDOWS_VOICE},
    spoken::{in_english_words, in_words},
    supertonic::{Supertonic, wav},
    watchdog::vital,
};

/// Po kolika sekundách se měří hlasitost toho, co Luna říká.
const LEVEL: f32 = 0.03;
/// Za jak dlouho nejvýš se hlas z reproduktorů objeví v mikrofonu.
const ECHO: Duration = Duration::from_millis(450);
/// O kolik se po vyrušení vrátí, aby navázal srozumitelně.
const BACK: Duration = Duration::from_millis(400);
/// Jak dlouho si pamatuje, co řekl. Podle toho se pozná vlastní hlas v přepisu.
const REMEMBER: Duration = Duration::from_secs(20);

/// Co o hlasu Luny potřebuje vědět poslech. Když mluví uživatel, Luna počká.
#[derive(Clone, Default)]
pub struct Stage(Arc<Mutex<Playing>>);

#[derive(Default)]
struct Playing {
    /// Do kdy má Luna mlčet. Lhůta, ne přepínač: kdyby poslech skončil, hlas neoněmí.
    held: Option<Instant>,
    /// Začátek a hlasitost posledních vět.
    sounds: VecDeque<(Instant, Vec<f32>)>,
    said: VecDeque<(Instant, String)>,
}

impl Stage {
    pub fn hold(&self, time: Duration) {
        self.0.lock().unwrap().held = Some(Instant::now() + time);
    }

    pub fn release(&self) {
        self.0.lock().unwrap().held = None;
    }

    /// Mluví právě uživatel?
    pub fn is_held(&self) -> bool {
        let held = self.0.lock().unwrap().held;
        held.is_some_and(|until| until > Instant::now())
    }

    /// Jak hlasitě Luna zněla těsně před okamžikem `at`.
    pub fn loudness(&self, at: Instant) -> f32 {
        let playing = self.0.lock().unwrap();
        let mut loudest = 0.0_f32;
        for (start, levels) in &playing.sounds {
            let index =
                |at: Instant| (at.saturating_duration_since(*start).as_secs_f32() / LEVEL) as usize;
            let end = if at < *start { 0 } else { index(at) + 1 };
            let from = at.checked_sub(ECHO).map_or(0, index);
            for level in levels.iter().take(end).skip(from) {
                loudest = loudest.max(*level);
            }
        }
        loudest
    }

    /// Co Luna řekla v posledních vteřinách.
    pub fn said(&self) -> String {
        let playing = self.0.lock().unwrap();
        let recent = playing
            .said
            .iter()
            .filter(|(at, _)| at.elapsed() < REMEMBER);
        recent
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn begin(&self, text: &str, levels: Vec<f32>, at: Instant) {
        let mut playing = self.0.lock().unwrap();
        playing.sounds.push_back((at, levels));
        playing.said.push_back((at, text.into()));
        while playing.sounds.len() > 3 {
            playing.sounds.pop_front();
        }
        while playing.said.len() > 8 {
            playing.said.pop_front();
        }
    }

    /// Ztichl dřív, než větu dořekl.
    fn end(&self) {
        if let Some((start, levels)) = self.0.lock().unwrap().sounds.back_mut() {
            levels.truncate((start.elapsed().as_secs_f32() / LEVEL) as usize + 1);
        }
    }
}

#[derive(Default)]
struct Shared {
    /// Zvýší se při každém přerušení, takže starší věty ve frontě už nezazní.
    generation: AtomicU64,
    /// Věty ve frontě a ta, která právě zní.
    waiting: AtomicU64,
    current: Mutex<Option<String>>,
    /// Proč vybraný hlas nemluví. Přečte se jednou.
    problem: Mutex<Option<Later>>,
    /// Kdy od posledního ztišení dostal první větu a kdy začala znít.
    first: Mutex<(Option<Instant>, Option<Instant>)>,
}

pub struct Speaker {
    queue: mpsc::Sender<Job>,
    shared: Arc<Shared>,
    store: Store,
    stage: Stage,
}

enum Job {
    /// Říct u počítače, pokud mezitím nepřišlo přerušení. Bez řeči se pozná z textu.
    Say(u64, String, Option<Lang>),
    /// Namluvit pro telefon.
    Record(String, Option<Lang>, oneshot::Sender<Vec<u8>>),
}

/// Stejný hlas, ale zvuk místo přehrání vrátí.
#[derive(Clone)]
pub struct Narrator(mpsc::Sender<Job>);

impl Narrator {
    pub async fn record(&self, text: &str, lang: Option<Lang>) -> Option<Vec<u8>> {
        let (done, wav) = oneshot::channel();
        self.0.send(Job::Record(text.into(), lang, done)).ok()?;
        wav.await.ok()
    }
}

/// Namluví text do WAV stejně, jako by ho řekla Luna.
pub fn to_wav(store: &Store, text: &str) -> Result<Vec<u8>> {
    Voices::new().synthesize(text, None, &store.get())
}

/// Přehraje hotový zvuk a počká, než dozní.
pub fn play(wav: &[u8]) {
    let _turn = SOUND.lock();
    os::play(wav, || true);
}

/// Windows přehrají jen jeden zvuk naráz, druhý by ten první uťal.
static SOUND: Mutex<()> = Mutex::new(());

/// Tiché cinknutí nahoru, když Luna začne poslouchat, a dolů, když přestane.
/// Dokud mluví, neozve se.
pub fn chime(starts: bool) {
    ring(tones(if starts {
        [660.0, 880.0]
    } else {
        [740.0, 494.0]
    }));
}

/// Tlumené ťuknutí, že Luna na odpovědi ještě pracuje.
pub fn pulse() {
    ring(knock());
}

fn ring(sound: Vec<u8>) {
    // bez odpovědi: jen přehraje zvuk
    thread::spawn(move || {
        if let Ok(_turn) = SOUND.try_lock() {
            os::play(&sound, || true);
        }
    });
}

fn tones(pitches: [f32; 2]) -> Vec<u8> {
    const RATE: u32 = 44100;
    const EACH: f32 = 0.09;
    let samples: Vec<f32> = pitches
        .iter()
        .flat_map(|pitch| {
            (0..(RATE as f32 * EACH) as usize).map(move |i| {
                let t = i as f32 / RATE as f32;
                let fade = (t * 120.0).min(1.0) * (1.0 - t / EACH);
                (t * pitch * std::f32::consts::TAU).sin() * fade * 0.12
            })
        })
        .collect();
    wav(&samples, RATE)
}

/// Hluboký tón, který měkce nastoupí i dozní. Musí být kratší než slovo, jinak by ho poslech
/// z mikrofonu bral jako řeč.
pub(crate) fn knock() -> Vec<u8> {
    const RATE: u32 = 44100;
    const LENGTH: f32 = 0.16;
    let samples: Vec<f32> = (0..(RATE as f32 * LENGTH) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let swell = (t / LENGTH * std::f32::consts::PI).sin().powi(2);
            let tone = |pitch: f32| (t * pitch * std::f32::consts::TAU).sin();
            (tone(392.0) + 0.3 * tone(784.0)) * swell * 0.06
        })
        .collect();
    wav(&samples, RATE)
}

/// Kdy při čekání na odpověď ťuknout.
#[derive(Default)]
pub struct Pulse {
    /// Kdy ťuknout příště a za jak dlouho potom.
    next: Option<(Instant, Duration)>,
}

impl Pulse {
    /// Rychlá odpověď přijde dřív, než by se ozvalo.
    const FIRST: Duration = Duration::from_secs(1);
    const EVERY: Duration = Duration::from_secs(4);
    /// Při dlouhém čekání se ozývá čím dál řidčeji.
    const RAREST: Duration = Duration::from_secs(15);

    /// `waits`: uživatel čeká a je ticho. Vrátí `true`, když se má ťuknout.
    pub fn update(&mut self, waits: bool, now: Instant) -> bool {
        if !waits {
            self.next = None;
            return false;
        }
        let (at, then) = *self.next.get_or_insert((now + Self::FIRST, Self::EVERY));
        if now < at {
            return false;
        }
        self.next = Some((now + then, (then * 3 / 2).min(Self::RAREST)));
        true
    }
}

const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Hlas podle nastavení. Když neuronový hlas selže, promluví ten z Windows.
struct Voices {
    windows: Result<os::Voice>,
    neural: Option<Supertonic>,
    /// Zněla poslední věta anglicky?
    english: bool,
    /// Složka, kterou nešlo načíst, a kdy. Znovu se zkusí po chvíli.
    broken: Option<(PathBuf, Instant)>,
    problem: Option<Later>,
}

impl Voices {
    fn new() -> Self {
        Self {
            windows: os::Voice::new(),
            neural: None,
            english: false,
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
                    let _ = voice.synthesize("Dobrý den.", "cs", &s.hlas_jmeno, 1.0); // jen česky: zahřátí hlasu
                    self.neural = Some(voice);
                    self.broken = None;
                }
                Err(e) => {
                    // Stejnou chybu stačí ukázat jednou.
                    if self.broken.as_ref().is_none_or(|(d, _)| *d != dir) {
                        self.report(Later::new(|| {
                            crate::say!(
                                "hlas {} nejde načíst: {e:#}",
                                "the voice {} cannot be loaded: {e:#}",
                                s.hlas_jmeno
                            )
                        }));
                    }
                    self.broken = Some((dir, Instant::now()));
                    return None;
                }
            }
        }
        self.neural.as_mut()
    }

    fn report(&mut self, problem: Later) {
        let [cs, en] = [Lang::Cs, Lang::En]
            .map(|lang| crate::reply::within(lang, || problem.now().to_string()));
        // jiné údaje: tatáž chyba v každé řeči
        crate::problem!(
            "{cs}\n  Mluví náhradní hlas z Windows.";
            "{en}\n  A backup Windows voice is speaking."
        );
        self.problem = Some(problem);
    }

    fn synthesize(&mut self, text: &str, lang: Option<Lang>, s: &Settings) -> Result<Vec<u8>> {
        let (english, spoken) = reading(self.english, text, lang);
        self.english = english;
        if let Some(voice) = self.neural(s) {
            // Výrobce doporučuje jako běžnou rychlost 1,05.
            let speed = (s.rychlost_reci as f32 * 1.05).clamp(0.7, 2.0);
            let code = if english { "en" } else { "cs" };
            let done = voice.synthesize(&spoken, code, &s.hlas_jmeno, speed);
            match done {
                Ok(wav) => return Ok(wav),
                Err(e) => self.report(Later::new(|| {
                    crate::say!(
                        "hlas {} selhal: {e:#}",
                        "the voice {} failed: {e:#}",
                        s.hlas_jmeno
                    )
                })),
            }
        }
        match &self.windows {
            Ok(voice) => voice.synthesize(text, english, s.rychlost_reci, s.vyska_hlasu),
            Err(e) => bail!("{e:#}"),
        }
    }
}

/// Anglicky, nebo česky, a co přesně dostane neuronový hlas. Řeč věty programu je známá,
/// u věty modelu (`None`) se pozná z textu; krátká, ze které poznat nejde, se čte jako ta před ní.
fn reading(before: bool, text: &str, lang: Option<Lang>) -> (bool, String) {
    let english = match lang {
        Some(lang) => lang == Lang::En,
        None => english::is_english(text) || before && !english::is_czech(text),
    };
    let spoken = match (english, lang) {
        (false, _) => in_words(text),
        (true, Some(_)) => in_english_words(text),
        (true, None) => text.into(),
    };
    (english, spoken)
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
        vital("hlas", move || {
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
                let (generation, text, lang) = match job {
                    Job::Say(generation, text, lang) => (generation, text, lang),
                    Job::Record(text, lang, done) => {
                        match voices.synthesize(&text, lang, &settings.get()) {
                            Ok(wav) => drop(done.send(wav)),
                            Err(e) => crate::problem!("hlas: {e:#}"; "voice: {e:#}"),
                        }
                        continue;
                    }
                };
                let valid = || state.generation.load(Ordering::SeqCst) == generation;
                let wav = valid()
                    .then(|| voices.synthesize(&text, lang, &settings.get()))
                    .and_then(|r| {
                        r.inspect_err(|e| crate::problem!("hlas: {e:#}"; "voice: {e:#}"))
                            .ok()
                    })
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

        let stage = Stage::default();
        let (state, on) = (Arc::clone(&shared), stage.clone());
        vital("hlas", move || {
            for (generation, text, mut wav) in playing {
                let valid = || state.generation.load(Ordering::SeqCst) == generation;
                loop {
                    while valid() && on.is_held() {
                        thread::sleep(Duration::from_millis(15));
                    }
                    if !valid() {
                        break;
                    }
                    let turn = SOUND.lock().unwrap_or_else(|e| e.into_inner());
                    *state.current.lock().unwrap() = Some(text.clone());
                    let start = Instant::now();
                    on.begin(&text, levels(&wav), start);
                    state.first.lock().unwrap().1.get_or_insert(start);
                    os::play(&wav, || valid() && !on.is_held());
                    let played = start.elapsed();
                    on.end();
                    drop(turn);
                    *state.current.lock().unwrap() = None;
                    // Uživatel do toho promluvil. Když nic nechtěl, Luna větu dořekne.
                    match rest(&wav, played.saturating_sub(BACK)) {
                        Some(left) if duration(&wav).is_some_and(|all| played < all) => wav = left,
                        _ => break,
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
            stage,
        })
    }

    pub fn stage(&self) -> Stage {
        self.stage.clone()
    }

    pub fn narrator(&self) -> Narrator {
        Narrator(self.queue.clone())
    }

    /// Věta modelu, řeč se pozná z textu.
    pub fn say(&self, text: &str) {
        self.queue(text, None);
    }

    /// Věta programu ve známé řeči.
    pub fn say_in(&self, text: &str, lang: Lang) {
        self.queue(text, Some(lang));
    }

    fn queue(&self, text: &str, lang: Option<Lang>) {
        let mut first = self.shared.first.lock().unwrap();
        first.0.get_or_insert_with(Instant::now);
        drop(first);
        if !self.store.get().hlas {
            return;
        }
        self.shared.waiting.fetch_add(1, Ordering::SeqCst);
        let generation = self.shared.generation.load(Ordering::SeqCst);
        let job = Job::Say(generation, text.into(), lang);
        if self.queue.send(job).is_err() {
            self.shared.waiting.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Okamžitě ztichne a zahodí vše, co mělo teprve zaznít.
    pub fn stop(&self) {
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        *self.shared.first.lock().unwrap() = (None, None);
    }

    /// Kdy od posledního ztišení dostal první větu a kdy začala znít.
    pub fn first(&self) -> (Option<Instant>, Option<Instant>) {
        *self.shared.first.lock().unwrap()
    }

    pub fn is_busy(&self) -> bool {
        self.shared.waiting.load(Ordering::SeqCst) > 0
    }

    /// Potíž s vybraným hlasem, kterou má uživatel vidět.
    pub fn problem(&self) -> Option<String> {
        let problem = self.shared.problem.lock().unwrap().take();
        problem.map(|p| p.now().into())
    }

    pub fn current(&self) -> Option<String> {
        self.shared.current.lock().unwrap().clone()
    }
}

/// Kde ve WAV začíná zvuk, kolik má bajtů a kolik jich je na sekundu.
fn layout(wav: &[u8]) -> Option<(usize, usize, u32)> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(wav.get(i..i + 4)?.try_into().ok()?));
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut byte_rate) = (12, 0);
    while let (Some(id), Some(size)) = (wav.get(at..at + 4), u32_at(at + 4)) {
        match id {
            b"fmt " => byte_rate = u32_at(at + 16)?,
            b"data" if byte_rate > 0 => {
                return Some((at + 8, (size as usize).min(wav.len() - at - 8), byte_rate));
            }
            _ => {}
        }
        at = at.checked_add(8 + size as usize + (size as usize & 1))?;
    }
    None
}

fn duration(wav: &[u8]) -> Option<Duration> {
    let (_, size, byte_rate) = layout(wav)?;
    Some(Duration::from_secs_f64(size as f64 / f64::from(byte_rate)))
}

/// Zbytek zvuku od daného místa. Oba hlasy dávají jeden kanál po 16 bitech.
fn rest(wav: &[u8], from: Duration) -> Option<Vec<u8>> {
    let (start, size, byte_rate) = layout(wav)?;
    let skip = (from.as_secs_f64() * f64::from(byte_rate)) as usize & !3;
    let sound = wav.get(start + skip.min(size)..start + size)?;
    let mut out = wav[..start].to_vec();
    out[start - 4..].copy_from_slice(&(sound.len() as u32).to_le_bytes());
    out.extend(sound);
    let whole = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&whole.to_le_bytes());
    Some(out)
}

fn levels(wav: &[u8]) -> Vec<f32> {
    let Some((start, size, byte_rate)) = layout(wav) else {
        return Vec::new();
    };
    let step = ((byte_rate as f32 * LEVEL) as usize & !1).max(2);
    wav[start..start + size]
        .chunks(step)
        .map(|part| {
            let samples = part.as_chunks::<2>().0;
            let power: f32 = samples
                .iter()
                .map(|b| (f32::from(i16::from_le_bytes(*b)) / 32768.0).powi(2))
                .sum();
            (power / samples.len().max(1) as f32).sqrt()
        })
        .collect()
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
        Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation},
        Storage::Streams::DataReader,
        core::HSTRING,
    };
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    use super::{duration, wait};

    pub struct Voice {
        synth: SpeechSynthesizer,
        czech: VoiceInformation,
        english: Option<VoiceInformation>,
    }

    impl Voice {
        pub fn new() -> Result<Self> {
            let synth = SpeechSynthesizer::new()?;
            let find = |code: &str| {
                let voices = SpeechSynthesizer::AllVoices()?.into_iter();
                anyhow::Ok(voices.into_iter().find(|v| {
                    v.Language()
                        .is_ok_and(|l| l.to_string_lossy().starts_with(code))
                }))
            };
            let Some(czech) = find("cs")? else {
                bail!(crate::say!(
                    "ve Windows chybí český hlas (Nastavení › Čas a jazyk › Řeč)",
                    "Windows has no Czech voice (Nastavení › Čas a jazyk › Řeč)"
                ));
            };
            synth.SetVoice(&czech)?;
            Ok(Self {
                synth,
                czech,
                english: find("en")?,
            })
        }

        pub fn synthesize(
            &self,
            text: &str,
            english: bool,
            rate: f64,
            pitch: f64,
        ) -> Result<Vec<u8>> {
            // Bez anglického hlasu ve Windows čte český.
            let voice = self.english.as_ref().filter(|_| english);
            self.synth.SetVoice(voice.unwrap_or(&self.czech))?;
            self.synth.Options()?.SetSpeakingRate(rate)?;
            self.synth.Options()?.SetAudioPitch(pitch)?;
            let stream = self
                .synth
                .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
                .join()?;
            let size = u32::try_from(stream.Size()?)
                .context(crate::say!("příliš dlouhý text", "the text is too long"))?;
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
            anyhow::bail!(crate::say!(
                "hlas zatím umí jen Windows",
                "the voice works only on Windows so far"
            ))
        }
        pub fn synthesize(&self, _: &str, _: bool, _: f64, _: f64) -> anyhow::Result<Vec<u8>> {
            Ok(Vec::new())
        }
    }
    pub fn play(_: &[u8], _: impl Fn() -> bool) {}
}

#[cfg(windows)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_sentence_with_a_czech_name_stays_english() {
        let said = |before, text, lang| reading(before, text, lang);
        let (english, spoken) = said(false, "Deleted: vynést koš.", Some(Lang::En));
        assert_eq!((english, spoken.as_str()), (true, "Deleted: vynést koš."));
        assert_eq!(
            said(true, "You have 2 reminders.", Some(Lang::En)).1,
            "You have two reminders."
        );
        // „Hotovo.“ hned po anglické větě čte český hlas.
        assert!(!said(true, "Hotovo.", Some(Lang::Cs)).0);
        // Bez řeči rozhoduje text jako dřív.
        assert!(said(false, "The weather is nice today.", None).0);
        assert!(!said(false, "Deleted: vynést koš.", None).0);
        assert!(said(true, "OK.", None).0);
        assert!(!said(false, "OK.", None).0);
    }

    #[test]
    fn chime_is_too_short_to_be_heard_as_speech() {
        let sound = tones([660.0, 880.0]);
        assert!(duration(&sound).unwrap() < Duration::from_millis(200));
        assert!(levels(&sound).iter().all(|l| *l < 0.1));
    }

    #[test]
    fn pulse_is_quiet_and_comes_only_with_waiting() {
        let sound = knock();
        assert!(duration(&sound).unwrap() < Duration::from_millis(200));
        assert!(levels(&sound).iter().all(|l| *l < 0.05));

        let start = Instant::now();
        let mut pulse = Pulse::default();
        let mut at = |waits: bool, ms: u64| pulse.update(waits, start + Duration::from_millis(ms));
        // Rychlá odpověď je bez zvuku.
        assert!(!at(true, 0) && !at(true, 900) && !at(false, 950));
        let beats: Vec<u64> = (1000..45_000)
            .step_by(50)
            .filter(|ms| at(true, *ms))
            .collect();
        assert_eq!(beats, [2000, 6000, 12_000, 21_000, 34_500]);
        // Po větě uprostřed odpovědi se čeká znovu od začátku.
        assert!(!at(false, 45_000) && !at(true, 45_050) && !at(true, 46_000) && at(true, 46_050));
    }

    #[test]
    fn interrupted_sentence_goes_on_where_it_stopped() {
        let tone: Vec<f32> = (0..32000)
            .map(|i| {
                if i < 16000 {
                    0.0
                } else {
                    (i as f32 * 0.2).sin() * 0.5
                }
            })
            .collect();
        let sound = wav(&tone, 16000);
        assert_eq!(duration(&sound), Some(Duration::from_secs(2)));
        let left = rest(&sound, Duration::from_millis(1500)).unwrap();
        assert_eq!(duration(&left), Some(Duration::from_millis(500)));
        assert_eq!(left[44..], sound[44 + 48000..]);
        assert_eq!(rest(&sound, Duration::from_secs(9)).unwrap().len(), 44);

        // V první vteřině je ticho, ve druhé tón. Dozvuk ještě chvíli platí.
        let (stage, start) = (Stage::default(), Instant::now());
        stage.begin("Dobrý den.", levels(&sound), start);
        let at = |ms| stage.loudness(start + Duration::from_millis(ms));
        assert!(at(900) < 0.01, "{}", at(900));
        assert!((0.3..0.4).contains(&at(1200)), "{}", at(1200));
        assert!(at(2200) > 0.3 && at(2700) < 0.01);
        assert_eq!(stage.said(), "Dobrý den.");

        assert!(!stage.is_held());
        stage.hold(Duration::from_secs(5));
        assert!(stage.is_held());
        stage.release();
        assert!(!stage.is_held());
    }

    #[test]
    fn synthesizes_czech_without_playing_it() {
        // Na počítači bez českého hlasu není co ověřovat.
        let Ok(voice) = os::Voice::new() else { return };
        let length = |rate| {
            duration(
                &voice
                    .synthesize("Dobrý večer, pane.", false, rate, 0.9)
                    .unwrap(),
            )
            .unwrap()
        };
        assert!(length(0.8) > length(1.6));
        let length = length(1.0);
        assert!((0.5..4.0).contains(&length.as_secs_f64()), "{length:?}");
        assert!(duration(b"RIFF").is_none());
    }
}
