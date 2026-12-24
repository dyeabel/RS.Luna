//! Poslech na oslovení „Jarvisi“ bez držení klávesy.
//!
//! Zvuk z mikrofonu se dělí na promluvy podle hlasitosti a každou přepíše Hex
//! na tomto počítači. Bez oslovení se přepis hned zahodí, nikam se neukládá ani
//! neposílá. Výjimkou je chvíle po otázce od Jarvise, kdy stačí odpovědět.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use crate::{
    hex::{Hex, Voice},
    matcher::normalize,
    settings::{Settings, Store},
    supertonic::wav,
};

const FRAME: f32 = 0.03;
/// Ticho, kterým promluva končí.
const PAUSE: f32 = 0.7;
/// Kratší zvuk je klepnutí nebo kašel.
const SHORTEST: f32 = 0.25;
const LONGEST: f32 = 15.0;
/// Kus zvuku před první hlasitou chvílí, ať se neusekne začátek slova.
const BEFORE: f32 = 0.35;
/// Tišší zvuk se nebere jako řeč ani v úplném tichu.
const QUIET: f32 = 0.004;
/// Nejdelší rozhovor bez dalšího oslovení, ať ho donekonečna neprodlužuje třeba televize.
const LONGEST_TALK: Duration = Duration::from_secs(10 * 60);
/// Jak dlouho se po samotném „Jarvisi“ čeká na povel.
const AFTER_CALL: Duration = Duration::from_secs(8);

/// Co ví asistent a potřebuje vědět i poslech.
#[derive(Clone, Default)]
pub struct Ear(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// Jarvis se na něco zeptal, odpověď nemusí začínat oslovením.
    expecting: AtomicBool,
    /// Jarvis právě mluví a mikrofon ho může slyšet.
    speaking: AtomicBool,
    /// Jarvis přemýšlí nebo mluví, ticho uživatele se zatím nepočítá.
    busy: AtomicBool,
    /// Kolik sekund ticha rozhovor vydrží. 0 = oslovovat vždy.
    patience: AtomicU64,
    /// Rozhovor trvá i bez oslovení. Nastavuje poslech.
    open: AtomicBool,
    /// Kdy uživatel držel klávesu. Tu větu vyřizuje Hex sám.
    key: Mutex<Option<(Instant, Option<Instant>)>>,
}

impl Ear {
    pub fn update(&self, expecting: bool, speaking: bool, busy: bool, patience: u16) {
        self.0.expecting.store(expecting, Ordering::Relaxed);
        self.0.speaking.store(speaking, Ordering::Relaxed);
        self.0.busy.store(busy, Ordering::Relaxed);
        self.0.patience.store(patience.into(), Ordering::Relaxed);
    }

    #[cfg(test)]
    pub fn is_expecting(&self) -> bool {
        self.0.expecting.load(Ordering::Relaxed)
    }

    /// Slyší Jarvis právě i na věty bez oslovení?
    pub fn is_open(&self) -> bool {
        self.0.open.load(Ordering::Relaxed)
    }

    pub fn key(&self, down: bool) {
        let mut key = self.0.key.lock().unwrap();
        let now = Instant::now();
        *key = match *key {
            Some((since, _)) if !down => Some((since, Some(now))),
            _ => Some((now, None)),
        };
    }

    fn key_was_down(&self, since: Instant) -> bool {
        self.0
            .key
            .lock()
            .unwrap()
            .is_some_and(|(_, up)| up.is_none_or(|up| up + Duration::from_millis(300) > since))
    }
}

/// Rozhovor, který začalo oslovení a trvá, dokud se mluví.
#[derive(Default)]
struct Talk {
    /// Kdy naposledy zaznělo jméno a kdy se naposledy něco dělo.
    since: Option<(Instant, Instant)>,
}

impl Talk {
    fn start(&mut self, now: Instant) {
        self.since = Some((now, now));
    }

    fn stop(&mut self) {
        self.since = None;
    }

    /// `active`: Jarvis pracuje nebo mluví, případně zrovna mluví uživatel.
    fn is_open(&mut self, now: Instant, active: bool, patience: Duration) -> bool {
        let Some((named, last)) = &mut self.since else {
            return false;
        };
        if active {
            *last = now;
        }
        if now - *last > patience || patience.is_zero() || now - *named > LONGEST_TALK {
            self.since = None;
        }
        self.since.is_some()
    }
}

/// „Dost“, „stačí“, „to je vše, děkuji“: konec rozhovoru.
pub fn is_goodbye(text: &str) -> bool {
    let words = normalize(text);
    let core: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| {
            ![
                "jarvisi", "jarvis", "jarvise", "dekuji", "dekuju", "diki", "dik", "prosim", "uz",
                "tak", "ok", "dobre", "dobra", "no", "a", "ti", "te", "pro", "dnesek", "zatim",
                "moc",
            ]
            .contains(w)
        })
        .collect();
    [
        "dost",
        "staci",
        "to staci",
        "to bi stacilo",
        "stacilo",
        "to je vse",
        "to je vsechno",
        "to bude vse",
        "to je ode me vse",
        "vse",
        "konec",
        "konec rozhovoru",
        "ukonci rozhovor",
        "prestan poslouchat",
        "neposlouchej",
        "muzes prestat poslouchat",
        "nic nepotrebuji",
        "nic dalsiho",
        "na shledanou",
        "nashledanou",
        "sbohem",
        "dobrou noc",
    ]
    .contains(&core.join(" ").as_str())
}

/// Samotné citoslovce během rozhovoru není požadavek.
fn is_murmur(text: &str) -> bool {
    normalize(text).iter().all(|w| {
        [
            "hm", "hmm", "mhm", "ehm", "em", "eh", "aha", "ach", "jo", "no", "jasne", "ok", "okej",
            "uf", "hele", "tak", "a", "e",
        ]
        .contains(&w.as_str())
    })
}

/// Rozdělí proud zvuku na promluvy.
pub struct Segmenter {
    rate: f32,
    frame: Vec<f32>,
    before: VecDeque<f32>,
    speech: Vec<f32>,
    /// Odhad hluku v místnosti.
    noise: f32,
    loud: f32,
    silent: f32,
    active: bool,
}

impl Segmenter {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate as f32,
            frame: Vec::new(),
            before: VecDeque::new(),
            speech: Vec::new(),
            noise: QUIET,
            loud: 0.0,
            silent: 0.0,
            active: false,
        }
    }

    /// Vrátí promluvu, která právě skončila.
    pub fn push(&mut self, samples: &[f32]) -> Option<Vec<f32>> {
        let size = (self.rate * FRAME) as usize;
        let mut done = None;
        for &sample in samples {
            self.frame.push(sample);
            if self.frame.len() == size {
                let frame = std::mem::take(&mut self.frame);
                done = self.step(&frame).or(done);
            }
        }
        done
    }

    fn step(&mut self, frame: &[f32]) -> Option<Vec<f32>> {
        let level = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
        let is_loud = level > QUIET.max(self.noise * 3.0);
        // Hluk klesá rychle a roste pomalu, takže ho řeč s pauzami nezvedne.
        self.noise = if level < self.noise {
            self.noise * 0.7 + level * 0.3
        } else {
            (self.noise * 1.002).max(1e-5)
        };
        if !self.active {
            self.before.extend(frame);
            let keep = (self.rate * BEFORE) as usize;
            self.before.drain(..self.before.len().saturating_sub(keep));
            if !is_loud {
                return None;
            }
            self.active = true;
            self.speech.extend(self.before.drain(..));
            (self.loud, self.silent) = (FRAME, 0.0);
            return None;
        }
        self.speech.extend(frame);
        if is_loud {
            self.loud += FRAME;
            self.silent = 0.0;
        } else {
            self.silent += FRAME;
        }
        if self.silent >= PAUSE || self.speech.len() as f32 > LONGEST * self.rate {
            return self.cut();
        }
        None
    }

    /// Ukončí rozdělanou promluvu, i když ještě neskončila.
    pub fn cut(&mut self) -> Option<Vec<f32>> {
        self.active = false;
        let speech = std::mem::take(&mut self.speech);
        (self.loud >= SHORTEST).then_some(speech)
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

/// Najde oslovení a vrátí, co se má udělat. Prázdný text znamená jen zavolání.
///
/// Přepis jméno komolí: „Žarvi si“, „Jarves“, „Hej jar, vy si otevři…“.
pub fn addressed(text: &str) -> Option<String> {
    // Oslovení může začínat kteroukoli větu promluvy.
    let mut start = 0;
    loop {
        if let Some(rest) = after_name(&text[start..]) {
            return Some(rest);
        }
        match text[start..].find(['.', '!', '?']) {
            Some(end) if start + end + 1 < text.len() => start += end + 1,
            _ => break,
        }
    }
    // „Kolik je hodin, Jarvisi?“
    let words: Vec<&str> = text.split_whitespace().collect();
    let (last, rest) = words.split_last()?;
    (rest.len() <= 8 && !rest.is_empty() && distance(&letters(last)) == Some(0))
        .then(|| rest.join(" ").trim_end_matches(',').to_string())
}

/// Slovo zhruba podle výslovnosti: „Jarvese“, „Yarvessy“ i „Ярвиси“ jsou „jarvisi“.
fn letters(word: &str) -> String {
    // Krátké slovo bez souvislostí přepíše Hex občas azbukou.
    let latin: String = word
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'я' => "ja",
            'а' => "a",
            'р' => "r",
            'в' => "v",
            'и' | 'ы' | 'й' | 'е' | 'э' => "i",
            'с' => "s",
            'ж' => "z",
            'д' => "d",
            'х' => "h",
            _ => "",
        })
        .collect();
    let plain = if latin.is_empty() {
        normalize(word).concat()
    } else {
        latin
    };
    let mut out = String::new();
    for c in plain.chars() {
        let c = if matches!(c, 'e' | 'y') { 'i' } else { c };
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    for (from, to) in [("ia", "ja"), ("dza", "ja"), ("dja", "ja"), ("za", "ja")] {
        if let Some(rest) = out.strip_prefix(from) {
            return format!("{to}{rest}");
        }
    }
    out
}

/// Kolik písmen se liší od jména. `None`, když to jméno není.
fn distance(letters: &str) -> Option<usize> {
    // „Barvi si“ není Jarvis, přestože se liší jen prvním písmenem.
    let name = ["hij", "hi", "i"]
        .iter()
        .find_map(|p| letters.strip_prefix(p).filter(|r| r.starts_with("ja")))
        .or_else(|| letters.strip_prefix("hi").filter(|r| r.starts_with("ar")))
        .unwrap_or(letters);
    if !name.starts_with(['j', 'a', 'g', 'c']) {
        return None;
    }
    // „Jarvise“ a „Jarvisy“ zní po úpravě jako „jarvisi“.
    [
        "jarvis",
        "jarvisi",
        "jarvisovi",
        "jarvisim",
        "jarvisu",
        "jarvisku",
        "arvis",
    ]
    .iter()
    .filter(|n| n.starts_with('j') || letters.starts_with("hi"))
    .map(|n| strsim::osa_distance(name, n))
    .min()
    .filter(|d| *d <= 1)
}

fn after_name(sentence: &str) -> Option<String> {
    let words: Vec<&str> = sentence.split_whitespace().collect();
    // „Hej“, „prosím tě“, „dobrý den“
    let from = words
        .iter()
        .take(3)
        .take_while(|w| {
            [
                "hej",
                "hei",
                "ahoj",
                "ok",
                "okej",
                "haló",
                "halo",
                "hele",
                "no",
                "tak",
                "prosím",
                "tě",
                "poslyš",
                "poslouchej",
                "dobrý",
                "den",
                "ráno",
                "večer",
                "čau",
                "nazdar",
                "milý",
                "můj",
                "a",
            ]
            .contains(&w.to_lowercase().trim_matches(|c: char| !c.is_alphabetic()))
        })
        .count();
    // Jméno rozdělené až do tří slov. Přednost má nejpřesnější a nejdelší shoda.
    let found = (1..=3)
        .filter(|n| from + n <= words.len())
        .filter_map(|n| {
            let joined = words[from..from + n].concat();
            // „Zařve si“ zní podobně, ale Hex by ř ve jméně nenapsal.
            if joined.contains(['ř', 'Ř']) {
                return None;
            }
            let distance = distance(&letters(&joined))?;
            // „Zarvi to sem“: se Z na začátku musí zbytek jména sedět přesně.
            (distance == 0 || !joined.to_lowercase().starts_with(['z', 'ž']))
                .then_some((distance, n))
        })
        .min_by_key(|(d, n)| (*d, 3 - n));
    let Some((_, length)) = found else {
        // „Jarvisist lum zvuk“: jméno srostlé s povelem.
        let word = words.get(from)?.to_lowercase();
        let tail = word
            .strip_prefix("jarvisi")
            .or_else(|| word.strip_prefix("jarvis"))?;
        let rest = words[from + 1..].join(" ");
        return Some(format!("{tail}{rest}"));
    };
    let mut rest = &words[from + length..];
    // „Jarvis si otevři“ je „Jarvisi, otevři“.
    if rest
        .first()
        .is_some_and(|w| ["si", "i"].contains(&letters(w).as_str()))
    {
        rest = &rest[1..];
    }
    let rest = rest.join(" ");
    Some(rest.trim_matches([',', ' ', '.', '!']).to_string())
}

fn transcribe(hex: &Hex, speech: &[f32], rate: u32) -> anyhow::Result<Option<String>> {
    transcribe_wav(hex, &wav(speech, rate))
}

/// Přepíše promluvu. Dočasný soubor hned zmizí.
pub fn transcribe_wav(hex: &Hex, wav: &[u8]) -> anyhow::Result<Option<String>> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    struct Temporary(PathBuf);
    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let name = format!("jarvis-promluva-{}-{number}.wav", std::process::id());
    let file = Temporary(std::env::temp_dir().join(name));
    std::fs::write(&file.0, wav)?;
    hex.transcribe(&file.0)
}

/// Vlastní nahrávka z mikrofonu, která po přepisu nikde nezůstane.
pub struct Recording {
    #[cfg(windows)]
    stream: cpal::Stream,
    #[cfg(windows)]
    rate: u32,
    #[cfg(windows)]
    sound: mpsc::Receiver<Vec<f32>>,
}

#[cfg(windows)]
impl Recording {
    pub fn start() -> anyhow::Result<Self> {
        let (stream, rate, sound) = microphone()?;
        Ok(Self {
            stream,
            rate,
            sound,
        })
    }

    pub fn transcribe(self, hex: &Hex) -> anyhow::Result<Option<String>> {
        let speech: Vec<f32> = self.sound.try_iter().flatten().collect();
        drop(self.stream);
        // Jen ťuknutí na klávesu.
        if speech.len() < self.rate as usize / 4 {
            return Ok(None);
        }
        transcribe(hex, &speech, self.rate)
    }
}

#[cfg(not(windows))]
impl Recording {
    pub fn start() -> anyhow::Result<Self> {
        anyhow::bail!("nahrávání tu nefunguje")
    }

    pub fn transcribe(self, _: &Hex) -> anyhow::Result<Option<String>> {
        Ok(None)
    }
}

/// Rozhoduje, které promluvy patří Jarvisovi.
struct Listener<F> {
    hex: Hex,
    ear: Ear,
    on: F,
    segments: Segmenter,
    rate: u32,
    since: Instant,
    /// Zněl během promluvy hlas Jarvise?
    echo: bool,
    called: Option<Instant>,
    talk: Talk,
    last_error: String,
    /// Vypisovat i to, co Jarvisovi nepatří. Jen pro zkoušení nahrávek.
    verbose: bool,
}

impl<F: FnMut(Voice) -> bool> Listener<F> {
    /// Vrátí `false`, když už nikdo neposlouchá.
    fn feed(&mut self, samples: &[f32]) -> bool {
        let speaking = self.ear.0.speaking.load(Ordering::Relaxed);
        let was_active = self.segments.is_active();
        let mut done = self.segments.push(samples);
        // Jarvis domluvil: odpověď uživatele nesmí splynout s jeho hlasem.
        if done.is_none() && self.echo && !speaking {
            done = self.segments.cut();
            if done.is_none() {
                self.echo = false;
            }
        }
        if self.segments.is_active() && !was_active {
            self.since = Instant::now();
            self.echo = speaking;
        }
        self.echo |= speaking && self.segments.is_active();
        if let Some(speech) = done {
            let echo = std::mem::take(&mut self.echo);
            if !self.judge(&speech, echo) {
                return false;
            }
        }
        let busy = self.ear.0.busy.load(Ordering::Relaxed);
        let patience = Duration::from_secs(self.ear.0.patience.load(Ordering::Relaxed));
        let active = busy || (self.segments.is_active() && !self.echo);
        let open = self.talk.is_open(Instant::now(), active, patience);
        self.ear.0.open.store(open, Ordering::Relaxed);
        if self.called.is_some_and(|at| at.elapsed() > AFTER_CALL) && !self.segments.is_active() {
            self.called = None;
            return (self.on)(Voice::Silence);
        }
        true
    }

    fn judge(&mut self, speech: &[f32], echo: bool) -> bool {
        if self.ear.key_was_down(self.since) || self.hex.is_busy() {
            return true;
        }
        let text = match transcribe(&self.hex, speech, self.rate) {
            Ok(Some(text)) => text,
            Ok(None) => return true,
            Err(e) => {
                let error = format!("{e:#}");
                if error != self.last_error {
                    eprintln!("! poslech: {error}");
                    self.last_error = error;
                }
                return true;
            }
        };
        self.last_error.clear();
        let expected = self.called.is_some() || self.ear.0.expecting.load(Ordering::Relaxed);
        let heard = match addressed(&text) {
            Some(rest) => {
                self.talk.start(Instant::now());
                rest
            }
            // Vlastní hlas z reproduktorů nesmí nic povolit ani odpovědět.
            None if expected && !echo => text,
            None if self.ear.is_open() && !echo && !is_murmur(&text) => text,
            None => {
                if self.verbose {
                    println!("  (nechává být: {text})");
                }
                return true;
            }
        };
        if heard.is_empty() {
            self.called = Some(Instant::now());
            return (self.on)(Voice::Called);
        }
        self.called = None;
        if is_goodbye(&heard) {
            self.talk.stop();
            self.ear.0.open.store(false, Ordering::Relaxed);
        }
        (self.on)(Voice::KeyDown) && (self.on)(Voice::Text(heard))
    }
}

/// Co by poslech udělal s nahrávkou. Pro vyzkoušení bez mikrofonu.
pub fn replay(hex: Hex, samples: &[f32], rate: u32, on: impl FnMut(Voice) -> bool) {
    let ear = Ear::default();
    ear.update(false, false, false, Settings::default().rozhovor_sekund);
    let mut listener = Listener {
        hex,
        ear,
        on,
        segments: Segmenter::new(rate),
        rate,
        since: Instant::now(),
        echo: false,
        called: None,
        talk: Talk::default(),
        last_error: String::new(),
        verbose: true,
    };
    for part in samples.chunks(rate as usize / 100) {
        listener.feed(part);
    }
    listener.feed(&vec![0.0; rate as usize]);
}

/// Poslouchá, dokud `on` nevrátí `false`. Mikrofon drží jen se zapnutým nastavením.
#[cfg(windows)]
pub fn listen(hex: &Hex, store: &Store, ear: &Ear, mut on: impl FnMut(Voice) -> bool) {
    let mut last_error = String::new();
    loop {
        if store.get().poslouchat_osloveni {
            match microphone() {
                Ok((stream, rate, sound)) => {
                    last_error.clear();
                    let mut listener = Listener {
                        hex: hex.clone(),
                        ear: ear.clone(),
                        on: &mut on,
                        segments: Segmenter::new(rate),
                        rate,
                        since: Instant::now(),
                        echo: false,
                        called: None,
                        talk: Talk::default(),
                        last_error: String::new(),
                        verbose: false,
                    };
                    // Kanál se zavře, když mikrofon zmizí.
                    while store.get().poslouchat_osloveni {
                        match sound.recv_timeout(Duration::from_secs(3)) {
                            Ok(samples) if listener.feed(&samples) => {}
                            Ok(_) => return,
                            Err(_) => break,
                        }
                    }
                    drop(stream);
                }
                Err(e) => {
                    let error = format!("{e:#}");
                    if error != last_error {
                        eprintln!("! mikrofon pro oslovení: {error}");
                        last_error = error;
                    }
                    std::thread::sleep(Duration::from_secs(3));
                }
            }
        }
        ear.0.open.store(false, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(not(windows))]
pub fn listen(_: &Hex, _: &Store, _: &Ear, _: impl FnMut(Voice) -> bool) {}

#[cfg(windows)]
fn microphone() -> anyhow::Result<(cpal::Stream, u32, mpsc::Receiver<Vec<f32>>)> {
    use anyhow::{Context, bail};
    use cpal::{
        ErrorKind, FromSample, SampleFormat, SizedSample,
        traits::{DeviceTrait, HostTrait, StreamTrait},
    };

    fn open<T: SizedSample>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
    ) -> anyhow::Result<(cpal::Stream, mpsc::Receiver<Vec<f32>>)>
    where
        f32: FromSample<T>,
    {
        let (sound, sounds) = mpsc::channel();
        let sound = Arc::new(Mutex::new(Some(sound)));
        let (sender, channels) = (Arc::clone(&sound), usize::from(config.channels));
        let stream = device.build_input_stream(
            config,
            move |data: &[T], _: &_| {
                let mono = data
                    .chunks(channels)
                    .map(|c| c.iter().map(|s| f32::from_sample_(*s)).sum::<f32>() / channels as f32)
                    .collect();
                if let Some(sound) = &*sender.lock().unwrap() {
                    let _ = sound.send(mono);
                }
            },
            move |e: cpal::Error| {
                if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                    sound.lock().unwrap().take();
                }
            },
            None,
        )?;
        Ok((stream, sounds))
    }

    let device = cpal::default_host()
        .default_input_device()
        .context("žádný není připojený")?;
    let supported = device.default_input_config()?;
    let (format, config) = (supported.sample_format(), supported.config());
    let rate = config.sample_rate;
    let (stream, sounds) = match format {
        SampleFormat::F32 => open::<f32>(&device, config)?,
        SampleFormat::I16 => open::<i16>(&device, config)?,
        SampleFormat::I32 => open::<i32>(&device, config)?,
        other => bail!("neznámý formát zvuku {other}"),
    };
    stream.play()?;
    Ok((stream, rate, sounds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_is_found_even_when_garbled() {
        for (text, rest) in [
            ("Jarvisi, kolik je hodin?", "kolik je hodin?"),
            ("Jarvis, je kolik je hodin?", "je kolik je hodin?"),
            ("Žarvi si kolik je hodin.", "kolik je hodin"),
            ("Hej jar, vy si otevři kalkulačku.", "otevři kalkulačku"),
            ("Hej Jarvis si otevři kalkulačku.", "otevři kalkulačku"),
            ("Džarvisi, zesil!", "zesil"),
            ("Jarves", ""),
            ("Jarvisi.", ""),
            ("Jarvise, zesil.", "zesil"),
            ("Jarvisovi, zesil.", "zesil"),
            ("Jarvisku, zesil.", "zesil"),
            ("Džárvisi, zesil.", "zesil"),
            ("Prosím tě, Jarvisi, zesil.", "zesil"),
            ("Dobrý den, Jarvisi.", ""),
            ("Jar vessy.", ""),
            ("Jarve se.", ""),
            ("Ярвесе.", ""),
            ("Yarves.", ""),
            ("Hejarvis jest slum zvuk.", "jest slum zvuk"),
            ("Hei, Jarvisist lum Zwuk", "stlum Zwuk"),
            ("Bylo to fajn. Jarvisi, ztlum zvuk.", "ztlum zvuk"),
            ("Kolik je hodin, Jarvisi?", "Kolik je hodin"),
        ] {
            assert_eq!(addressed(text).as_deref(), Some(rest), "{text}");
        }
    }

    #[test]
    fn ordinary_talk_is_ignored() {
        for text in [
            "Včera jsme byli v kině a bylo to fajn.",
            "Barvi si vlasy, jak chceš.",
            "Na jaře si otevřu okno.",
            "Jarda si koupil auto.",
            "Ten film s Jarvisem se mi líbil.",
            "Zarvi to sem.",
            "Zařve si a jde domů.",
            "Jarní úklid je hotový.",
            "Harvard je škola.",
            "Její auto stojí venku.",
            "Já rád vařím.",
            "Džíny si vezmu zítra.",
            "Jaro je tady.",
            "Tak jaro už je tady.",
            "Prosím tě, zavři dveře.",
            "Jarda s Jarkou jedou domů.",
            "Službu dělá Jarmila.",
            "",
            "...",
        ] {
            assert_eq!(addressed(text), None, "{text}");
        }
    }

    fn tone(seconds: f32, level: f32) -> Vec<f32> {
        (0..(seconds * 16000.0) as usize)
            .map(|i| (i as f32 * 0.2).sin() * level)
            .collect()
    }

    #[test]
    fn speech_is_cut_at_pauses() {
        let mut s = Segmenter::new(16000);
        let mut found = Vec::new();
        for (seconds, level) in [
            (1.0, 0.001),
            (1.2, 0.1),
            (0.4, 0.001), // krátká pauza větu nedělí
            (0.8, 0.1),
            (1.0, 0.001),
            (0.1, 0.3), // klepnutí
            (1.0, 0.001),
            (1.0, 0.1),
            (1.0, 0.001),
        ] {
            for part in tone(seconds, level).chunks(160) {
                found.extend(s.push(part).map(|p| p.len() as f32 / 16000.0));
            }
        }
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            (3.0..3.8).contains(&found[0]) && (1.8..2.4).contains(&found[1]),
            "{found:?}"
        );
    }

    #[test]
    fn steady_noise_stops_being_speech() {
        let mut s = Segmenter::new(16000);
        for part in tone(60.0, 0.02).chunks(160) {
            s.push(part);
        }
        assert!(!s.is_active());
    }

    #[test]
    fn conversation_lasts_until_silence_or_goodbye() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let patience = Duration::from_secs(30);
        let mut talk = Talk::default();
        assert!(!talk.is_open(at(0), true, patience));
        talk.start(at(0));
        assert!(talk.is_open(at(29), false, patience));
        // Dlouhá odpověď Jarvise se do ticha nepočítá.
        assert!(talk.is_open(at(29), true, patience));
        assert!(talk.is_open(at(58), false, patience));
        assert!(!talk.is_open(at(60), false, patience));
        assert!(!talk.is_open(at(61), true, patience));

        talk.start(at(100));
        assert!(!talk.is_open(at(101), true, Duration::ZERO));
        talk.start(at(100));
        for s in (100..=700).step_by(20) {
            assert!(talk.is_open(at(s), true, patience), "{s}");
        }
        assert!(!talk.is_open(at(701), true, patience));
        talk.start(at(800));
        talk.stop();
        assert!(!talk.is_open(at(801), true, patience));
    }

    #[test]
    fn goodbye_ends_the_conversation() {
        for text in [
            "Dost.",
            "Jarvisi, stačí.",
            "To je vše, děkuji.",
            "Díky, to je všechno.",
            "Tak to už stačí.",
            "Na shledanou.",
        ] {
            assert!(is_goodbye(text), "{text}");
        }
        for text in [
            "Díky.",
            "Stačí mi pět minut.",
            "Kolik je hodin?",
            "To je dost drahé.",
            "",
        ] {
            assert!(!is_goodbye(text), "{text}");
        }
        assert!(is_murmur("Hmm, no jo."));
        assert!(!is_murmur("No tak kolik?"));
    }

    #[test]
    fn key_press_owns_its_sentence() {
        let ear = Ear::default();
        let start = Instant::now();
        assert!(!ear.key_was_down(start));
        ear.key(true);
        assert!(ear.key_was_down(Instant::now()));
        ear.key(false);
        assert!(ear.key_was_down(start));
        assert!(!ear.key_was_down(Instant::now() + Duration::from_secs(1)));
    }
}
